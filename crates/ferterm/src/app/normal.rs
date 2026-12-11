//! Normal mode and visual mode: a cursor that goes anywhere in what the
//! terminal holds, a selection that stretches to it, and a search.
//!
//! Nothing here needs a window or a shell. A [`Normal`] is shown the
//! terminal as it is at each call and changes only itself. What takes more
//! than that it hands back for its owner to do: how far to scroll the view,
//! the text to copy, the overlay to draw.
//!
//! Its parts, by what each one knows:
//!
//! - `motion`: where each motion leads, and with that what a position, a
//!   line of text and a word are.
//! - `search`: the next occurrence from the cursor, and those in view.
//! - `view`: which lines are on show, and so where on the screen a point is.
//!
//! # The cursor stays in view
//!
//! Whatever moves the cursor, the view then scrolls by the least that shows
//! the cursor's line: [`Normal::reveal`] says how far. A scroll command is
//! the other way round, the view moves and the cursor goes along
//! ([`Normal::scroll`]). Either way the cursor is never left outside the
//! view.
//!
//! # Places stay with their text
//!
//! The cursor and the start of a selection are points on numbered lines
//! (`Terminal::lines`), so they stay on the same text while output arrives.
//! Output that would scroll the cursor's line out of a view on the live
//! screen makes `reveal` ask for the view to stay with the cursor instead;
//! from then on the terminal holds the view on those lines by itself.
//!
//! A line's number stops being good when the line leaves. What then becomes
//! of a place on it, which is never an error:
//!
//! - A point on a line that left from the front, because scrollback was full
//!   or was cleared, stands for the first cell still held. A point on a row
//!   that a shrinking screen cut off the bottom stands for the last cell
//!   held. These are the cells `Terminal::text` reads such points as, so a
//!   selection goes on covering exactly what is left of it.
//! - A selection of which nothing is left, both its ends being off the same
//!   end of what is held, is dropped: visual mode is normal mode again.
//! - When no line that was held is held any more, there is nothing near to
//!   stand for anything. That is so after the shell changed to or from the
//!   alternate screen, after it reset the terminal, and after more output
//!   than scrollback keeps. The selection is dropped and the cursor starts
//!   over on the shell's cursor, as it does on entering normal mode.
//! - A column that a narrower grid no longer has stands for the last column.
//! - The search keeps no place at all, only what to look for.
//!
//! This is noticed whenever a `Normal` is shown the terminal. Show it after
//! every batch of output and after every resize, which `reveal` is for:
//! rows that a shrink cut off give their numbers to the rows a later change
//! adds, and a place kept across both would be on one of those.

mod motion;
mod search;
mod view;

use ferterm_core::{Key, Mods, Point, Span, Terminal};

pub use self::motion::{position, text_line};
pub use self::search::Direction;
use self::search::Search;
pub use self::view::{Scroll, View};
use super::frame::{HighlightKind, Overlay};
use super::keys::CHORD;
use crate::command::{Motion, ScrollAmount};

/// What a selection is made of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Selection {
    /// The characters from where it was started to the cursor, both
    /// included, whichever of the two comes first.
    Chars,
    /// Whole lines of text, from the one it was started on to the one the
    /// cursor is on. A line that wraps over several rows is one line.
    Lines,
}

/// The state of normal mode, and of visual mode, which is normal mode with a
/// selection.
///
/// Every method that takes the terminal wants the one terminal this is
/// about, as it is at that moment.
pub struct Normal {
    /// Where the cursor is: a position on a line held, as of the last time
    /// the terminal was shown.
    cursor: Point,
    /// The column that moving up and down aims for: the one the cursor was
    /// last put in by anything else.
    column: u16,
    /// Where the selection was started and what it is made of. `None`
    /// outside visual mode.
    selection: Option<(Point, Selection)>,
    /// What `n` and `N` look for: the last search that was accepted.
    search: Option<Search>,
    /// Whether the occurrences of `search` are drawn highlighted.
    matches_shown: bool,
    /// The search being typed, if one is.
    prompt: Option<Prompt>,
    /// The end of `Terminal::lines` when the terminal was last shown. Lines
    /// are numbered upwards and a number is not used twice, so once the
    /// oldest line held has reached this number, none of the lines held
    /// then is left.
    held_end: u64,
}

/// A search that is being typed.
struct Prompt {
    direction: Direction,
    text: String,
}

impl Normal {
    /// Normal mode as it is entered from insert mode: the cursor is on the
    /// shell's cursor, and there is no selection and no search.
    ///
    /// When the view is scrolled back so far that the shell's cursor is
    /// below it, the cursor starts in that cursor's column on the bottom
    /// row instead, where it is in view.
    pub fn enter(terminal: &Terminal) -> Normal {
        let cursor = shell_cursor(terminal);
        Normal {
            cursor,
            column: cursor.col,
            selection: None,
            search: None,
            matches_shown: false,
            prompt: None,
            held_end: terminal.lines().end,
        }
    }

    /// Moves the cursor. `motion` documents where each motion leads.
    pub fn move_cursor(&mut self, motion: Motion, terminal: &Terminal) {
        self.anchor(terminal);
        self.cursor = motion::destination(motion, self.cursor, self.column, terminal);
        if !matches!(motion, Motion::Up | Motion::Down) {
            self.column = self.cursor.col;
        }
    }

    /// Moves the cursor for a scroll command and returns how far the view
    /// is to be scrolled, for `Pane::scroll`. The cursor is in view once
    /// that is done.
    ///
    /// The rules are vim's:
    ///
    /// - By a line (`ctrl+e`, `ctrl+y`) the cursor stays on its line. Only
    ///   when that line leaves the view does it go to the nearest row
    ///   still in view, in the same column.
    /// - By half a page (`ctrl+d`, `ctrl+u`) or a page (`ctrl+f`, `ctrl+b`)
    ///   the cursor moves as many lines as the view was asked to, so it
    ///   keeps its place on the screen. Where the view stops short, at the
    ///   oldest line or at the live screen, the cursor still goes the whole
    ///   way, as far as the first or last line held: a page down on the
    ///   last page ends on the last line.
    /// - By everything (`scroll_to_top`, `scroll_to_bottom`) it is as by
    ///   pages that go on to the end: the view is at the oldest line or at
    ///   the live screen, and the cursor on the first line held or the last.
    pub fn scroll(&mut self, scroll: Scroll, amount: ScrollAmount, terminal: &Terminal) -> i32 {
        self.anchor(terminal);
        let lines = scroll.lines(amount, terminal.size().rows);
        let (view, moved) = View::of(terminal).scrolled(lines);
        let line = match amount {
            ScrollAmount::Line => {
                let in_view = view.lines();
                self.cursor.line.clamp(in_view.start, in_view.end - 1)
            }
            ScrollAmount::HalfPage | ScrollAmount::Page | ScrollAmount::All => {
                let held = terminal.lines();
                let line = self.cursor.line.saturating_add_signed(-i64::from(lines));
                line.clamp(held.start, held.end - 1)
            }
        };
        self.cursor = motion::position(Point::new(line, self.column), terminal);
        moved
    }

    /// How far the view has to scroll for the cursor to be in it, for
    /// `Pane::scroll`: the least that shows the cursor's line, and zero
    /// when it is in view.
    ///
    /// Call this after anything that can have moved the cursor, and after
    /// anything that changed the terminal, which is also when lines that
    /// have left are noticed.
    pub fn reveal(&mut self, terminal: &Terminal) -> i32 {
        self.anchor(terminal);
        View::of(terminal).scroll_to(self.cursor.line)
    }

    /// Starts a selection of `kind` at the cursor. If there is one already,
    /// it stays where it was started and is made of `kind` from now on.
    pub fn select(&mut self, kind: Selection) {
        let start = self.selection.map_or(self.cursor, |(start, _)| start);
        self.selection = Some((start, kind));
    }

    /// Selects whole lines, from the oldest line the terminal holds to the
    /// newest one with anything on it, as visual mode by lines does, and
    /// leaves the cursor on that last line. A selection that was started
    /// before is replaced. What is selected is everything there is to
    /// copy: the scrollback and the screen, without the blank rows below
    /// the last of the text.
    pub fn select_all(&mut self, terminal: &Terminal) {
        self.move_cursor(Motion::Top, terminal);
        self.selection = None;
        self.select(Selection::Lines);
        self.move_cursor(Motion::Bottom, terminal);
    }

    /// Drops the selection, if there is one.
    pub fn deselect(&mut self) {
        self.selection = None;
    }

    /// What the selection is made of, or `None` if there is none.
    pub fn selection(&self) -> Option<Selection> {
        self.selection.map(|(_, kind)| kind)
    }

    /// The text of the selection as copying should give it
    /// (`Terminal::text`), or `None` if there is no selection. The text of
    /// a selection by lines ends with a line break.
    pub fn selected_text(&mut self, terminal: &Terminal) -> Option<String> {
        self.anchor(terminal);
        let mut text = terminal.text(self.selected(terminal)?);
        if self.selection() == Some(Selection::Lines) {
            text.push('\n');
        }
        Some(text)
    }

    /// Opens a prompt to type a search in. Until it closes, key presses
    /// belong to [`Normal::prompt_key`].
    pub fn open_prompt(&mut self, direction: Direction) {
        self.prompt = Some(Prompt {
            direction,
            text: String::new(),
        });
    }

    /// True while a prompt is open.
    pub fn is_prompting(&self) -> bool {
        self.prompt.is_some()
    }

    /// Takes a key press for the open prompt. Does nothing without one.
    ///
    /// A character is added to what is typed, and Backspace takes the last
    /// one away or, with none left, closes the prompt. Escape closes it.
    /// Enter closes it and searches for what was typed, which moves the
    /// cursor as [`Normal::next_match`] does; with nothing typed it searches
    /// for the same as the last search, in the direction of this prompt.
    /// Other keys and chords do nothing.
    pub fn prompt_key(&mut self, key: Key, mods: Mods, terminal: &Terminal) {
        let Some(prompt) = &mut self.prompt else {
            return;
        };
        match key {
            Key::Char(c) if !mods.intersects(CHORD) => {
                self.prompt_text(c.encode_utf8(&mut [0; 4]));
            }
            Key::Backspace => {
                if prompt.text.pop().is_none() {
                    self.prompt = None;
                }
            }
            Key::Escape => self.prompt = None,
            Key::Enter => self.accept_prompt(terminal),
            _ => {}
        }
    }

    /// Adds `text` to what is typed in the open prompt, leaving out control
    /// characters. Does nothing without a prompt.
    pub fn prompt_text(&mut self, text: &str) {
        if let Some(prompt) = &mut self.prompt {
            let typed = text.chars().filter(|c| !c.is_control());
            prompt.text.extend(typed);
        }
    }

    /// Moves the cursor to the next occurrence of the last search, in that
    /// search's direction, and shows the occurrences highlighted. Past the
    /// last one the search goes round to the first. With no occurrence the
    /// cursor stays, and without a search nothing happens.
    pub fn next_match(&mut self, terminal: &Terminal) {
        self.jump(false, terminal);
    }

    /// As [`Normal::next_match`], against the search's direction.
    pub fn previous_match(&mut self, terminal: &Terminal) {
        self.jump(true, terminal);
    }

    /// Drops what is half done: the selection and an open prompt. The
    /// occurrences of the search are no longer highlighted, but the search
    /// is remembered, and the next jump to a match shows them again.
    pub fn cancel(&mut self) {
        self.selection = None;
        self.prompt = None;
        self.matches_shown = false;
    }

    /// Makes `overlay` what the window should show over the terminal: the
    /// cursor, the selection and the occurrences of the search as far as
    /// they are in view, and the prompt.
    ///
    /// This looks through the rows in view and no more. Its result is good
    /// until this `Normal`, the terminal's content, its size or its
    /// viewport changes. The memory `overlay` holds is used again.
    pub fn overlay(&mut self, terminal: &Terminal, overlay: &mut Overlay) {
        self.anchor(terminal);
        let view = View::of(terminal);
        overlay.cursor = view.cell(self.cursor);
        overlay.highlights.clear();
        if let Some(span) = self.selected(terminal) {
            view.highlight(span, HighlightKind::Selection, &mut overlay.highlights);
        }
        if let Some(search) = self.search.as_ref().filter(|_| self.matches_shown) {
            search.highlight(self.cursor, &view, terminal, &mut overlay.highlights);
        }
        match &self.prompt {
            Some(prompt) => {
                let shown = overlay.prompt.get_or_insert_default();
                shown.clear();
                shown.push(prompt.direction.sign());
                shown.push_str(&prompt.text);
            }
            None => overlay.prompt = None,
        }
    }

    /// The cells the selection covers, from the first to the last.
    fn selected(&self, terminal: &Terminal) -> Option<Span> {
        let (from, kind) = self.selection?;
        let (start, end) = (from.min(self.cursor), from.max(self.cursor));
        Some(match kind {
            Selection::Chars => Span { start, end },
            Selection::Lines => {
                let first = *motion::text_line(start.line, terminal).start();
                let last = *motion::text_line(end.line, terminal).end();
                Span {
                    start: Point::new(first, 0),
                    end: Point::new(last, terminal.size().cols - 1),
                }
            }
        })
    }

    /// Closes the prompt and searches for what was typed in it.
    fn accept_prompt(&mut self, terminal: &Terminal) {
        let Some(Prompt { direction, text }) = self.prompt.take() else {
            return;
        };
        if !text.is_empty() {
            self.search = Some(Search {
                needle: text,
                direction,
            });
        } else if let Some(search) = &mut self.search {
            search.direction = direction;
        }
        self.jump(false, terminal);
    }

    /// Shows the occurrences of the search and moves the cursor to the next
    /// one, against the search's direction if `reversed`.
    fn jump(&mut self, reversed: bool, terminal: &Terminal) {
        self.anchor(terminal);
        let Some(search) = &self.search else {
            return;
        };
        self.matches_shown = true;
        if let Some(found) = search.jump(reversed, self.cursor, terminal) {
            self.cursor = found;
            self.column = found.col;
        }
    }

    /// Brings the cursor and the selection in line with the lines that
    /// `terminal` holds now, as the module documentation describes. Every
    /// method that uses them starts here, so that nothing ever works with a
    /// place on a line that has left.
    fn anchor(&mut self, terminal: &Terminal) {
        let held = terminal.lines();
        let none_left = held.start >= self.held_end;
        self.held_end = held.end;
        if none_left {
            self.selection = None;
            self.cursor = shell_cursor(terminal);
            self.column = self.cursor.col;
            return;
        }

        if let Some((from, _)) = self.selection {
            let (first, last) = (from.min(self.cursor), from.max(self.cursor));
            if last.line < held.start || first.line >= held.end {
                self.selection = None;
            }
        }
        if let Some((from, _)) = &mut self.selection {
            *from = within_reach(*from, terminal);
        }
        let cursor = within_reach(self.cursor, terminal);
        if cursor.line != self.cursor.line {
            self.column = cursor.col;
        }
        self.cursor = motion::position(cursor, terminal);
    }
}

/// The position of the shell's cursor, or, while that is below the view, the
/// one in its column on the bottom row of the view.
fn shell_cursor(terminal: &Terminal) -> Point {
    let cursor = terminal.cursor();
    let point = View::of(terminal).point(cursor.col, cursor.row);
    motion::position(point, terminal)
}

/// The cell that stands for `point` among the lines `terminal` holds, which
/// is the one `Terminal::text` reads it as: the first cell held if its line
/// has left from the front, the last if its line is past the end, and
/// otherwise the nearest cell on its line.
pub fn within_reach(point: Point, terminal: &Terminal) -> Point {
    let held = terminal.lines();
    let last_col = terminal.size().cols - 1;
    if point.line < held.start {
        Point::new(held.start, 0)
    } else if point.line >= held.end {
        Point::new(held.end - 1, last_col)
    } else {
        Point::new(point.line, point.col.min(last_col))
    }
}

/// What the tests of this module and of its parts start from.
#[cfg(test)]
mod testing {
    use ferterm_core::{Size, Terminal};

    /// A terminal of the given size that has received `output`.
    pub fn terminal(cols: u16, rows: u16, output: &str) -> Terminal {
        let mut terminal = Terminal::new(Size::new(cols, rows));
        terminal.advance(output.as_bytes());
        terminal
    }

    /// A terminal that has printed `line-0` to `line-{count - 1}`, each on
    /// a line of its own, so that line number `n` holds `line-n`. The
    /// shell's cursor is after the last of them.
    pub fn numbered(cols: u16, rows: u16, count: u32) -> Terminal {
        let lines: Vec<String> = (0..count).map(|line| format!("line-{line}")).collect();
        terminal(cols, rows, &lines.join("\r\n"))
    }
}

#[cfg(test)]
mod tests {
    use std::ops::RangeInclusive;

    use ferterm_core::{Attrs, Size};

    use super::testing::{numbered, terminal};
    use super::*;
    use crate::app::frame::Highlight;
    use crate::app::frame::HighlightKind::{CurrentMatch, Match};
    use crate::command::Motion::{
        Bottom, Down, Left, LineEnd, LineStart, Right, Top, Up, WordBackward, WordEnd, WordForward,
    };
    use crate::command::ScrollAmount::{HalfPage, Line, Page};

    const NO_MODS: Mods = Mods::empty();

    /// A terminal with normal mode entered in it, driven the way a session
    /// drives the two: the view is scrolled by whatever normal mode asks
    /// for.
    struct Browsing {
        terminal: Terminal,
        normal: Normal,
    }

    impl Browsing {
        fn enter(terminal: Terminal) -> Browsing {
            let normal = Normal::enter(&terminal);
            Browsing { terminal, normal }
        }

        /// Lets normal mode do something, then scrolls the view to its
        /// cursor.
        fn act(&mut self, act: impl FnOnce(&mut Normal, &Terminal)) {
            act(&mut self.normal, &self.terminal);
            let lines = self.normal.reveal(&self.terminal);
            self.terminal.scroll_viewport(lines);
            self.check();
        }

        /// What must hold after anything at all: the cursor is a position
        /// on a line held, and it is in view.
        fn check(&mut self) {
            let (cursor, held) = (self.normal.cursor, self.terminal.lines());
            assert!(held.contains(&cursor.line), "{cursor:?} in {held:?}");
            let cells = self.terminal.line(cursor.line);
            let cell = cells.get(usize::from(cursor.col));
            let cell = cell.unwrap_or_else(|| panic!("{cursor:?} is off the grid"));
            assert!(!cell.attrs.contains(Attrs::WIDE_SPACER), "{cursor:?}");
            assert_eq!(self.normal.reveal(&self.terminal), 0, "out of view");
            assert!(self.overlay().cursor.is_some());
        }

        fn go(&mut self, motion: Motion) {
            self.act(|normal, terminal| normal.move_cursor(motion, terminal));
        }

        fn scroll(&mut self, scroll: Scroll, amount: ScrollAmount) {
            let lines = self.normal.scroll(scroll, amount, &self.terminal);
            self.terminal.scroll_viewport(lines);
            self.check();
        }

        /// The shell prints `output`.
        fn print(&mut self, output: &str) {
            self.terminal.advance(output.as_bytes());
            self.act(|_, _| {});
        }

        fn resize(&mut self, cols: u16, rows: u16) {
            self.terminal.resize(Size::new(cols, rows));
            self.act(|_, _| {});
        }

        fn key(&mut self, key: Key) {
            self.act(|normal, terminal| normal.prompt_key(key, NO_MODS, terminal));
        }

        /// Opens a prompt, types `text` in it and presses Enter.
        fn search(&mut self, direction: Direction, text: &str) {
            self.normal.open_prompt(direction);
            for c in text.chars() {
                self.key(Key::Char(c));
            }
            self.key(Key::Enter);
        }

        fn next_match(&mut self) {
            self.act(Normal::next_match);
        }

        fn previous_match(&mut self) {
            self.act(Normal::previous_match);
        }

        /// The cursor's line and column.
        fn cursor(&self) -> (u64, u16) {
            (self.normal.cursor.line, self.normal.cursor.col)
        }

        /// The number of the line on the top row of the view.
        fn top(&self) -> u64 {
            self.terminal.viewport_top()
        }

        fn overlay(&mut self) -> Overlay {
            let mut overlay = Overlay::default();
            self.normal.overlay(&self.terminal, &mut overlay);
            overlay
        }

        fn highlights(&mut self) -> Vec<Highlight> {
            self.overlay().highlights
        }

        fn text(&mut self) -> Option<String> {
            self.normal.selected_text(&self.terminal)
        }
    }

    fn run(row: u16, cols: RangeInclusive<u16>, kind: HighlightKind) -> Highlight {
        Highlight { row, cols, kind }
    }

    fn selected(row: u16, cols: RangeInclusive<u16>) -> Highlight {
        run(row, cols, HighlightKind::Selection)
    }

    // Entering, and moving.

    #[test]
    fn the_cursor_starts_on_the_shell_cursor() {
        let mut browsing = Browsing::enter(terminal(10, 4, "ab\r\ncd"));
        assert_eq!(browsing.cursor(), (1, 2));
        let expected = Overlay {
            cursor: Some((2, 1)),
            ..Overlay::default()
        };
        assert_eq!(browsing.overlay(), expected);
        assert_eq!(browsing.normal.selection(), None);
        assert!(!browsing.normal.is_prompting());
    }

    #[test]
    fn the_cursor_starts_on_the_bottom_row_when_the_shell_cursor_is_below_the_view() {
        // The shell's cursor is after `line-19`, five lines below the view.
        let mut terminal = numbered(10, 4, 20);
        terminal.scroll_viewport(5);
        let mut browsing = Browsing::enter(terminal);
        assert_eq!(browsing.cursor(), (14, 7));
        assert_eq!(browsing.overlay().cursor, Some((7, 3)));
        assert_eq!(browsing.top(), 11);
    }

    #[test]
    fn the_cursor_never_starts_on_the_second_half_of_a_character() {
        let browsing = Browsing::enter(terminal(10, 2, "a世\x1b[1;3H"));
        assert_eq!(browsing.terminal.cursor().col, 2);
        assert_eq!(browsing.cursor(), (0, 1));
    }

    #[test]
    fn a_move_scrolls_the_view_by_the_least_that_shows_the_cursor() {
        // The four rows show lines 16 to 19.
        let mut browsing = Browsing::enter(numbered(10, 4, 20));
        assert_eq!((browsing.cursor(), browsing.top()), ((19, 7), 16));
        for _ in 0..3 {
            browsing.go(Up);
        }
        assert_eq!((browsing.cursor(), browsing.top()), ((16, 7), 16));
        browsing.go(Up);
        assert_eq!((browsing.cursor(), browsing.top()), ((15, 7), 15));
        assert_eq!(browsing.overlay().cursor, Some((7, 0)));

        browsing.go(Top);
        assert_eq!((browsing.cursor(), browsing.top()), ((0, 0), 0));
        for _ in 0..4 {
            browsing.go(Down);
        }
        assert_eq!((browsing.cursor(), browsing.top()), ((4, 0), 1));
        assert_eq!(browsing.overlay().cursor, Some((0, 3)));

        browsing.go(Bottom);
        assert_eq!((browsing.cursor(), browsing.top()), ((19, 0), 16));
    }

    #[test]
    fn every_motion_moves_the_cursor() {
        // one two.
        // three
        let mut browsing = Browsing::enter(terminal(10, 3, "one two.\r\nthree"));
        assert_eq!(browsing.cursor(), (1, 5));
        let steps = [
            (Up, (0, 5)),
            (Left, (0, 4)),
            (WordBackward, (0, 0)),
            (WordEnd, (0, 2)),
            (WordForward, (0, 4)),
            (LineEnd, (0, 7)),
            (Right, (0, 8)),
            (Down, (1, 8)),
            (LineStart, (1, 0)),
            (Top, (0, 0)),
            (Bottom, (1, 0)),
        ];
        for (motion, expected) in steps {
            browsing.go(motion);
            assert_eq!(browsing.cursor(), expected, "after {motion:?}");
        }
    }

    #[test]
    fn moving_up_and_down_comes_back_to_the_column_it_left() {
        // The middle row has a character in columns 1 and 2.
        let mut browsing = Browsing::enter(terminal(8, 3, "abcdef\r\na世b\r\nabcdef"));
        for _ in 0..4 {
            browsing.go(Left);
        }
        assert_eq!(browsing.cursor(), (2, 2));
        browsing.go(Up);
        assert_eq!(browsing.cursor(), (1, 1));
        browsing.go(Up);
        assert_eq!(browsing.cursor(), (0, 2));
        browsing.go(Down);
        browsing.go(Down);
        assert_eq!(browsing.cursor(), (2, 2));

        // A move along the row is where up and down aim from then on.
        browsing.go(Up);
        browsing.go(Left);
        assert_eq!(browsing.cursor(), (1, 0));
        browsing.go(Down);
        assert_eq!(browsing.cursor(), (2, 0));
    }

    // Scrolling.

    #[test]
    fn scrolling_by_a_line_moves_the_cursor_only_to_keep_it_in_view() {
        // The four rows show lines 16 to 19, with the cursor on the last.
        let mut browsing = Browsing::enter(numbered(10, 4, 20));
        browsing.scroll(Scroll::Up, Line);
        assert_eq!((browsing.top(), browsing.cursor()), (15, (18, 7)));
        browsing.scroll(Scroll::Up, Line);
        assert_eq!((browsing.top(), browsing.cursor()), (14, (17, 7)));

        // Back down, the cursor's line stays in view and so does the cursor.
        browsing.scroll(Scroll::Down, Line);
        assert_eq!((browsing.top(), browsing.cursor()), (15, (17, 7)));
        browsing.scroll(Scroll::Down, Line);
        assert_eq!((browsing.top(), browsing.cursor()), (16, (17, 7)));
        // The live screen is as far down as the view goes.
        browsing.scroll(Scroll::Down, Line);
        assert_eq!((browsing.top(), browsing.cursor()), (16, (17, 7)));

        browsing.go(Up);
        browsing.scroll(Scroll::Down, Line);
        assert_eq!((browsing.top(), browsing.cursor()), (16, (16, 7)));
        browsing.go(Top);
        browsing.scroll(Scroll::Down, Line);
        assert_eq!((browsing.top(), browsing.cursor()), (1, (1, 0)));
        browsing.scroll(Scroll::Up, Line);
        browsing.scroll(Scroll::Up, Line);
        assert_eq!((browsing.top(), browsing.cursor()), (0, (1, 0)));
    }

    #[test]
    fn scrolling_by_half_a_page_or_a_page_takes_the_cursor_along() {
        // Six rows: half a page is three lines and a page is five. They
        // show lines 34 to 39.
        let mut browsing = Browsing::enter(numbered(10, 6, 40));
        browsing.go(Up);
        browsing.go(Up);
        assert_eq!((browsing.top(), browsing.cursor()), (34, (37, 7)));

        browsing.scroll(Scroll::Up, HalfPage);
        assert_eq!((browsing.top(), browsing.cursor()), (31, (34, 7)));
        browsing.scroll(Scroll::Up, Page);
        assert_eq!((browsing.top(), browsing.cursor()), (26, (29, 7)));
        browsing.scroll(Scroll::Down, Page);
        assert_eq!((browsing.top(), browsing.cursor()), (31, (34, 7)));
        browsing.scroll(Scroll::Down, HalfPage);
        assert_eq!((browsing.top(), browsing.cursor()), (34, (37, 7)));
        assert_eq!(browsing.overlay().cursor, Some((7, 3)));
    }

    #[test]
    fn the_cursor_goes_on_where_the_view_cannot() {
        let mut browsing = Browsing::enter(numbered(10, 6, 40));
        browsing.go(Up);
        browsing.go(Up);
        // On the live screen the view stays and the cursor reaches the
        // last line.
        browsing.scroll(Scroll::Down, HalfPage);
        assert_eq!((browsing.top(), browsing.cursor()), (34, (39, 7)));
        browsing.scroll(Scroll::Down, Page);
        assert_eq!((browsing.top(), browsing.cursor()), (34, (39, 7)));

        // Seven pages up from line 39 is line 4, and the view stops at 0.
        for _ in 0..7 {
            browsing.scroll(Scroll::Up, Page);
        }
        assert_eq!((browsing.top(), browsing.cursor()), (0, (4, 7)));
        browsing.scroll(Scroll::Up, HalfPage);
        assert_eq!((browsing.top(), browsing.cursor()), (0, (1, 7)));
        browsing.scroll(Scroll::Up, HalfPage);
        assert_eq!((browsing.top(), browsing.cursor()), (0, (0, 7)));
    }

    #[test]
    fn on_the_alternate_screen_a_scroll_moves_the_cursor_alone() {
        let mut terminal = numbered(10, 6, 40);
        terminal.advance(b"\x1b[?1049h\x1b[6;3H");
        let mut browsing = Browsing::enter(terminal);
        let top = browsing.top();
        assert_eq!(browsing.cursor(), (top + 5, 2));
        browsing.scroll(Scroll::Up, HalfPage);
        assert_eq!((browsing.top(), browsing.cursor()), (top, (top + 2, 2)));
        browsing.scroll(Scroll::Up, Line);
        assert_eq!((browsing.top(), browsing.cursor()), (top, (top + 2, 2)));
        browsing.scroll(Scroll::Up, Page);
        assert_eq!((browsing.top(), browsing.cursor()), (top, (top, 2)));
    }

    // Selecting.

    #[test]
    fn a_selection_by_characters_runs_from_where_it_started_to_the_cursor() {
        // one two
        // three
        // four
        let mut browsing = Browsing::enter(terminal(10, 4, "one two\r\nthree\r\nfour"));
        assert_eq!(browsing.text(), None);
        browsing.normal.select(Selection::Chars);
        assert_eq!(browsing.normal.selection(), Some(Selection::Chars));
        // The cursor is on the blank cell after `four`.
        assert_eq!(browsing.highlights(), [selected(2, 4..=4)]);
        assert_eq!(browsing.text().as_deref(), Some(""));

        browsing.go(Left);
        browsing.go(Left);
        assert_eq!(browsing.highlights(), [selected(2, 2..=4)]);
        assert_eq!(browsing.text().as_deref(), Some("ur"));

        // Over several rows: from the cursor to the end of its row, the
        // rows between, and the last row up to where the selection started.
        browsing.go(Up);
        browsing.go(Up);
        assert_eq!(
            browsing.highlights(),
            [selected(0, 2..=9), selected(1, 0..=9), selected(2, 0..=4)]
        );
        assert_eq!(browsing.text().as_deref(), Some("e two\nthree\nfour"));
        assert_eq!(browsing.overlay().cursor, Some((2, 0)));
    }

    #[test]
    fn a_selection_reads_the_same_from_either_end() {
        let mut browsing = Browsing::enter(terminal(10, 4, "one two\r\nthree\r\nfour"));
        browsing.go(Top);
        browsing.go(Right);
        browsing.normal.select(Selection::Chars);
        browsing.go(Down);
        browsing.go(Down);
        browsing.go(Right);
        assert_eq!(browsing.cursor(), (2, 2));
        assert_eq!(
            browsing.highlights(),
            [selected(0, 1..=9), selected(1, 0..=9), selected(2, 0..=2)]
        );
        assert_eq!(browsing.text().as_deref(), Some("ne two\nthree\nfou"));
    }

    #[test]
    fn a_selection_by_lines_takes_whole_lines_of_text() {
        // `abcde`, `fghij`, `kl` are one line of text; then `xy` and `z`.
        let mut browsing = Browsing::enter(terminal(5, 5, "abcdefghijkl\r\nxy\r\nz"));
        browsing.go(Up);
        assert_eq!(browsing.cursor(), (3, 1));
        browsing.normal.select(Selection::Lines);
        assert_eq!(browsing.normal.selection(), Some(Selection::Lines));
        assert_eq!(browsing.highlights(), [selected(3, 0..=4)]);
        assert_eq!(browsing.text().as_deref(), Some("xy\n"));

        // Onto the last row of the line that wrapped: all of its rows.
        browsing.go(Up);
        assert_eq!(
            browsing.highlights(),
            [0, 1, 2, 3].map(|row| selected(row, 0..=4))
        );
        assert_eq!(browsing.text().as_deref(), Some("abcdefghijkl\nxy\n"));

        // And from within it downwards.
        browsing.normal.deselect();
        browsing.go(Up);
        browsing.normal.select(Selection::Lines);
        assert_eq!(
            browsing.highlights(),
            [0, 1, 2].map(|row| selected(row, 0..=4))
        );
        assert_eq!(browsing.text().as_deref(), Some("abcdefghijkl\n"));
        browsing.go(Bottom);
        assert_eq!(browsing.text().as_deref(), Some("abcdefghijkl\nxy\nz\n"));
    }

    #[test]
    fn line_start_to_line_end_selects_a_wrapped_line_whole() {
        // What `0 v $ y` copies.
        let mut browsing = Browsing::enter(terminal(5, 5, "abcdefghijkl\r\nxy"));
        browsing.go(Up);
        browsing.go(Up);
        browsing.go(LineStart);
        browsing.normal.select(Selection::Chars);
        browsing.go(LineEnd);
        assert_eq!(browsing.cursor(), (2, 1));
        assert_eq!(browsing.text().as_deref(), Some("abcdefghijkl"));
    }

    #[test]
    fn selecting_again_keeps_the_start_and_changes_what_is_selected() {
        let mut browsing = Browsing::enter(terminal(10, 4, "one two\r\nthree\r\nfour"));
        browsing.go(Left);
        browsing.normal.select(Selection::Chars);
        browsing.go(Up);
        assert_eq!(browsing.text().as_deref(), Some("ee\nfour"));
        browsing.normal.select(Selection::Lines);
        assert_eq!(browsing.text().as_deref(), Some("three\nfour\n"));
        browsing.normal.select(Selection::Chars);
        assert_eq!(browsing.text().as_deref(), Some("ee\nfour"));
    }

    #[test]
    fn deselecting_and_cancelling_drop_the_selection() {
        let mut browsing = Browsing::enter(terminal(10, 4, "one two"));
        for drop in [Normal::deselect, Normal::cancel] {
            browsing.normal.select(Selection::Chars);
            browsing.go(Left);
            assert_eq!(browsing.highlights().len(), 1);
            drop(&mut browsing.normal);
            assert_eq!(browsing.normal.selection(), None);
            assert_eq!(browsing.highlights(), []);
            assert_eq!(browsing.text(), None);
        }
    }

    #[test]
    fn a_selection_is_highlighted_only_where_it_is_in_view() {
        // The four rows show lines 16 to 19.
        let mut browsing = Browsing::enter(numbered(10, 4, 20));
        browsing.normal.select(Selection::Chars);
        for _ in 0..6 {
            browsing.go(Up);
        }
        // The view went up three lines with the cursor: 13 to 16.
        assert_eq!(browsing.top(), 13);
        assert_eq!(
            browsing.highlights(),
            [
                selected(0, 7..=9),
                selected(1, 0..=9),
                selected(2, 0..=9),
                selected(3, 0..=9)
            ]
        );
        // All of it is copied, in view or not.
        let lines: Vec<String> = (13..=19).map(|line| format!("line-{line}")).collect();
        assert_eq!(browsing.text(), Some(lines.join("\n")[7..].to_owned()));
    }

    // Searching.

    #[test]
    fn the_prompt_shows_what_is_typed_after_its_sign() {
        let mut browsing = Browsing::enter(terminal(20, 3, "one two one\r\ntwo one"));
        browsing.normal.open_prompt(Direction::Forward);
        assert!(browsing.normal.is_prompting());
        assert_eq!(browsing.overlay().prompt.as_deref(), Some("/"));
        browsing.key(Key::Char('t'));
        browsing.key(Key::Char('w'));
        assert_eq!(browsing.overlay().prompt.as_deref(), Some("/tw"));
        browsing.act(|normal, _| normal.prompt_text("o o"));
        assert_eq!(browsing.overlay().prompt.as_deref(), Some("/two o"));

        browsing.normal.open_prompt(Direction::Backward);
        assert_eq!(browsing.overlay().prompt.as_deref(), Some("?"));
    }

    #[test]
    fn backspace_takes_a_character_away_and_then_closes_the_prompt() {
        let mut browsing = Browsing::enter(terminal(20, 3, "one two"));
        browsing.normal.open_prompt(Direction::Forward);
        browsing.key(Key::Char('t'));
        browsing.key(Key::Char('w'));
        browsing.key(Key::Backspace);
        assert_eq!(browsing.overlay().prompt.as_deref(), Some("/t"));
        browsing.key(Key::Backspace);
        assert_eq!(browsing.overlay().prompt.as_deref(), Some("/"));
        assert!(browsing.normal.is_prompting());
        browsing.key(Key::Backspace);
        assert!(!browsing.normal.is_prompting());
        assert_eq!(browsing.overlay().prompt, None);
    }

    #[test]
    fn escape_closes_the_prompt_and_searches_for_nothing() {
        let mut browsing = Browsing::enter(terminal(20, 3, "one two one\r\ntwo one"));
        let before = browsing.cursor();
        browsing.normal.open_prompt(Direction::Backward);
        browsing.key(Key::Char('o'));
        browsing.key(Key::Escape);
        assert!(!browsing.normal.is_prompting());
        assert_eq!(browsing.cursor(), before);
        assert_eq!(browsing.highlights(), []);
        // Nor is there anything for `n` to look for.
        browsing.next_match();
        assert_eq!(browsing.cursor(), before);
    }

    #[test]
    fn only_typing_reaches_the_prompt() {
        let mut browsing = Browsing::enter(terminal(20, 3, "one"));
        browsing.normal.open_prompt(Direction::Forward);
        let chords = [Mods::CTRL, Mods::ALT, Mods::SUPER, Mods::CTRL | Mods::SHIFT];
        for mods in chords {
            browsing.act(|normal, terminal| normal.prompt_key(Key::Char('c'), mods, terminal));
        }
        for key in [Key::Up, Key::Tab, Key::Home, Key::Delete, Key::F(1)] {
            browsing.key(key);
        }
        browsing.act(|normal, _| normal.prompt_text("a\x1b[2J\r\n\x07b"));
        browsing.act(|normal, terminal| normal.prompt_key(Key::Char('C'), Mods::SHIFT, terminal));
        assert_eq!(browsing.overlay().prompt.as_deref(), Some("/a[2JbC"));

        // And nothing reaches a prompt that is not open.
        browsing.key(Key::Escape);
        browsing.key(Key::Char('x'));
        browsing.act(|normal, _| normal.prompt_text("x"));
        browsing.key(Key::Enter);
        assert_eq!(browsing.overlay().prompt, None);
        assert_eq!(browsing.highlights(), []);
    }

    #[test]
    fn accepting_a_search_jumps_to_the_nearest_match_and_shows_them_all() {
        // one two one
        // two one
        let mut browsing = Browsing::enter(terminal(20, 3, "one two one\r\ntwo one"));
        browsing.go(Top);
        browsing.search(Direction::Forward, "one");
        assert!(!browsing.normal.is_prompting());
        assert_eq!(browsing.cursor(), (0, 8));
        assert_eq!(
            browsing.highlights(),
            [
                run(0, 0..=2, Match),
                run(0, 8..=10, CurrentMatch),
                run(1, 4..=6, Match)
            ]
        );
        assert_eq!(browsing.overlay().prompt, None);

        browsing.search(Direction::Backward, "two");
        assert_eq!(browsing.cursor(), (0, 4));
        assert_eq!(
            browsing.highlights(),
            [run(0, 4..=6, CurrentMatch), run(1, 0..=2, Match)]
        );
    }

    #[test]
    fn next_and_previous_follow_the_direction_of_the_search_and_wrap() {
        let mut browsing = Browsing::enter(terminal(20, 3, "one two one\r\ntwo one"));
        browsing.go(Top);
        browsing.search(Direction::Forward, "one");
        let mut stops = Vec::new();
        for _ in 0..3 {
            browsing.next_match();
            stops.push(browsing.cursor());
        }
        assert_eq!(stops, [(1, 4), (0, 0), (0, 8)]);
        browsing.previous_match();
        assert_eq!(browsing.cursor(), (0, 0));
        browsing.previous_match();
        assert_eq!(browsing.cursor(), (1, 4));

        // After a backward search, next is towards the start.
        browsing.search(Direction::Backward, "one");
        assert_eq!(browsing.cursor(), (0, 8));
        browsing.next_match();
        assert_eq!(browsing.cursor(), (0, 0));
        browsing.next_match();
        assert_eq!(browsing.cursor(), (1, 4));
        browsing.previous_match();
        assert_eq!(browsing.cursor(), (0, 0));
    }

    #[test]
    fn the_current_match_is_the_one_the_cursor_is_on() {
        let mut browsing = Browsing::enter(terminal(20, 3, "one two one\r\ntwo one"));
        browsing.go(Top);
        browsing.search(Direction::Forward, "one");
        let current = |browsing: &mut Browsing| -> Vec<Highlight> {
            let runs = browsing.highlights();
            let current = runs.into_iter().filter(|run| run.kind == CurrentMatch);
            current.collect()
        };
        assert_eq!(current(&mut browsing), [run(0, 8..=10, CurrentMatch)]);
        browsing.go(Right);
        assert_eq!(current(&mut browsing), [run(0, 8..=10, CurrentMatch)]);
        browsing.go(Left);
        browsing.go(Left);
        assert_eq!(current(&mut browsing), []);
        assert_eq!(browsing.highlights().len(), 3);
        browsing.next_match();
        assert_eq!(current(&mut browsing), [run(0, 8..=10, CurrentMatch)]);
    }

    #[test]
    fn a_search_without_a_match_leaves_the_cursor() {
        let mut browsing = Browsing::enter(terminal(20, 3, "one two one\r\ntwo one"));
        let before = browsing.cursor();
        browsing.search(Direction::Forward, "three");
        assert_eq!(browsing.cursor(), before);
        assert_eq!(browsing.highlights(), []);
        browsing.next_match();
        browsing.previous_match();
        assert_eq!(browsing.cursor(), before);

        // It is still the search: what it looks for may yet be printed.
        browsing.print("\r\nthree");
        assert_eq!(browsing.highlights(), [run(2, 0..=4, Match)]);
        browsing.next_match();
        assert_eq!(browsing.cursor(), (2, 0));
    }

    #[test]
    fn a_jump_to_a_match_out_of_view_scrolls_to_it() {
        // The four rows show `line-26` to `line-29`.
        let mut browsing = Browsing::enter(numbered(10, 4, 30));
        browsing.search(Direction::Backward, "line-7");
        assert_eq!((browsing.cursor(), browsing.top()), ((7, 0), 7));
        assert_eq!(browsing.highlights(), [run(0, 0..=5, CurrentMatch)]);
        browsing.search(Direction::Forward, "line-2");
        assert_eq!((browsing.cursor(), browsing.top()), ((20, 0), 17));
        assert_eq!(
            browsing.highlights(),
            [run(3, 0..=5, CurrentMatch)],
            "the rows above show lines 17 to 19"
        );
    }

    #[test]
    fn cancelling_hides_the_matches_until_the_next_jump() {
        let mut browsing = Browsing::enter(terminal(20, 3, "one two one\r\ntwo one"));
        browsing.go(Top);
        browsing.search(Direction::Forward, "one");
        browsing.normal.cancel();
        assert_eq!(browsing.highlights(), []);
        assert_eq!(browsing.cursor(), (0, 8));

        browsing.next_match();
        assert_eq!(browsing.cursor(), (1, 4));
        assert_eq!(browsing.highlights().len(), 3);

        // Cancelling closes an open prompt too.
        browsing.normal.open_prompt(Direction::Forward);
        browsing.normal.cancel();
        assert!(!browsing.normal.is_prompting());
    }

    #[test]
    fn accepting_an_empty_prompt_repeats_the_last_search_its_own_way() {
        let mut browsing = Browsing::enter(terminal(20, 3, "one two one\r\ntwo one"));
        // With no search before it, there is nothing to repeat.
        browsing.search(Direction::Forward, "");
        assert_eq!(browsing.cursor(), (1, 7));
        assert_eq!(browsing.highlights(), []);

        browsing.search(Direction::Backward, "one");
        assert_eq!(browsing.cursor(), (1, 4));
        browsing.search(Direction::Backward, "");
        assert_eq!(browsing.cursor(), (0, 8));
        browsing.search(Direction::Forward, "");
        assert_eq!(browsing.cursor(), (1, 4));
        // The direction of the last prompt is the direction from now on.
        browsing.next_match();
        assert_eq!(browsing.cursor(), (0, 0));
    }

    #[test]
    fn a_search_moves_the_end_of_a_selection() {
        let mut browsing = Browsing::enter(terminal(20, 3, "one two one\r\ntwo one"));
        browsing.go(Top);
        browsing.normal.select(Selection::Chars);
        browsing.search(Direction::Forward, "two");
        assert_eq!(browsing.text().as_deref(), Some("one t"));
        browsing.next_match();
        assert_eq!(browsing.text().as_deref(), Some("one two one\nt"));
    }

    // Output that arrives, and lines that leave.

    #[test]
    fn output_changes_what_the_matches_in_view_are() {
        let mut browsing = Browsing::enter(terminal(20, 4, "one two"));
        browsing.search(Direction::Backward, "one");
        assert_eq!(browsing.highlights(), [run(0, 0..=2, CurrentMatch)]);
        browsing.print("\r\nmore ones");
        assert_eq!(
            browsing.highlights(),
            [run(0, 0..=2, CurrentMatch), run(1, 5..=7, Match)]
        );
        // The shell writes over the match the cursor is on.
        browsing.print("\x1b[1;1Hxyz");
        assert_eq!(browsing.highlights(), [run(1, 5..=7, Match)]);
        assert_eq!(browsing.cursor(), (0, 0));
    }

    #[test]
    fn the_cursor_and_the_selection_stay_on_their_text_while_output_arrives() {
        // The four rows show lines 16 to 19.
        let mut browsing = Browsing::enter(numbered(10, 4, 20));
        browsing.go(Up);
        browsing.normal.select(Selection::Chars);
        browsing.go(Up);
        browsing.go(LineStart);
        assert_eq!(browsing.text().as_deref(), Some("line-17\nline-18"));
        assert_eq!(browsing.overlay().cursor, Some((0, 1)));

        // One more line: the screen scrolls, and the text with it.
        browsing.print("\r\nline-20");
        assert_eq!(browsing.cursor(), (17, 0));
        assert_eq!(browsing.top(), 17);
        assert_eq!(browsing.overlay().cursor, Some((0, 0)));
        assert_eq!(
            browsing.highlights(),
            [selected(0, 0..=9), selected(1, 0..=7)]
        );

        // The next line would take the cursor's line out of view. The view
        // stays with the cursor instead, here and from then on.
        browsing.print("\r\nline-21");
        assert_eq!((browsing.cursor(), browsing.top()), ((17, 0), 17));
        browsing.print("\r\nline-22\r\nline-23\r\nline-24");
        assert_eq!((browsing.cursor(), browsing.top()), ((17, 0), 17));
        assert_eq!(
            browsing.highlights(),
            [selected(0, 0..=9), selected(1, 0..=7)]
        );
        assert_eq!(browsing.text().as_deref(), Some("line-17\nline-18"));
    }

    #[test]
    fn a_cursor_whose_line_has_left_moves_to_the_oldest_line_held() {
        // Two rows and two lines of scrollback: lines 0 to 3 are held.
        let mut terminal = Terminal::with_scrollback(Size::new(10, 2), 2);
        terminal.advance(b"line-0\r\nline-1\r\nline-2\r\nline-3");
        let mut browsing = Browsing::enter(terminal);
        browsing.go(Top);
        browsing.go(Down);
        browsing.go(LineEnd);
        assert_eq!((browsing.cursor(), browsing.top()), ((1, 5), 0));

        // `line-0` leaves, which is not the cursor's line.
        browsing.print("\r\nline-4");
        assert_eq!(browsing.terminal.lines(), 1..5);
        assert_eq!((browsing.cursor(), browsing.top()), ((1, 5), 1));
        // Now the cursor's line does.
        browsing.print("\r\nline-5");
        assert_eq!(browsing.terminal.lines(), 2..6);
        assert_eq!((browsing.cursor(), browsing.top()), ((2, 0), 2));
        // Moving up and down aims from where the cursor was put.
        browsing.go(Down);
        assert_eq!(browsing.cursor(), (3, 0));
    }

    #[test]
    fn a_selection_keeps_what_is_left_of_it_when_lines_leave() {
        let mut terminal = Terminal::with_scrollback(Size::new(10, 2), 2);
        terminal.advance(b"line-0\r\nline-1\r\nline-2\r\nline-3");
        let mut browsing = Browsing::enter(terminal);
        // From the end of `line-3` back to the `n` of `line-0`.
        browsing.normal.select(Selection::Chars);
        browsing.go(Top);
        browsing.go(Right);
        browsing.go(Right);
        let text = "ne-0\nline-1\nline-2\nline-3";
        assert_eq!(browsing.text().as_deref(), Some(text));

        // The end the cursor is on leaves.
        browsing.print("\r\nline-4");
        assert_eq!(browsing.normal.selection(), Some(Selection::Chars));
        assert_eq!(browsing.text().as_deref(), Some(&text[5..]));
        assert_eq!(browsing.cursor(), (1, 0));

        // The end it was started on leaves.
        browsing.normal.deselect();
        browsing.normal.select(Selection::Chars);
        browsing.go(Bottom);
        browsing.go(Right);
        let text = "line-1\nline-2\nline-3\nli";
        assert_eq!(browsing.text().as_deref(), Some(text));
        browsing.print("\r\nline-5");
        assert_eq!(browsing.terminal.lines(), 2..6);
        assert_eq!(browsing.text().as_deref(), Some("line-2\nline-3\nli"));
    }

    #[test]
    fn a_selection_with_nothing_left_of_it_is_dropped() {
        let mut terminal = Terminal::with_scrollback(Size::new(10, 2), 2);
        terminal.advance(b"line-0\r\nline-1\r\nline-2\r\nline-3");
        let mut browsing = Browsing::enter(terminal);
        browsing.go(Top);
        browsing.normal.select(Selection::Chars);
        browsing.go(Right);
        assert_eq!(browsing.text().as_deref(), Some("li"));

        browsing.print("\r\nline-4");
        assert_eq!(browsing.normal.selection(), None);
        assert_eq!(browsing.highlights(), []);
        assert_eq!(browsing.text(), None);
        assert_eq!(browsing.cursor(), (1, 0));
    }

    #[test]
    fn output_past_all_that_was_held_starts_the_cursor_over() {
        // Two rows and one line of scrollback.
        let mut terminal = Terminal::with_scrollback(Size::new(10, 2), 1);
        terminal.advance(b"line-0\r\nline-1\r\nline-2");
        let mut browsing = Browsing::enter(terminal);
        browsing.go(Top);
        browsing.normal.select(Selection::Lines);
        browsing.go(Down);
        assert_eq!(browsing.text().as_deref(), Some("line-0\nline-1\n"));

        browsing.print("\r\nline-3\r\nline-4\r\nline-5\r\nline-6");
        assert_eq!(browsing.terminal.lines(), 4..7);
        assert_eq!(browsing.normal.selection(), None);
        // The view was on the oldest line and still is, with the shell's
        // cursor below it.
        assert_eq!((browsing.cursor(), browsing.top()), ((5, 6), 4));
    }

    #[test]
    fn the_alternate_screen_drops_the_selection_and_starts_the_cursor_over() {
        // The four rows show lines 16 to 19.
        let mut browsing = Browsing::enter(numbered(10, 4, 20));
        browsing.go(Top);
        browsing.normal.select(Selection::Chars);
        browsing.go(Down);
        browsing.search(Direction::Forward, "line-5");
        assert_eq!(browsing.cursor(), (5, 0));

        // A full-screen program starts, and puts its cursor somewhere.
        browsing.print("\x1b[?1049h\x1b[2;4Hline-5");
        let held = browsing.terminal.lines();
        assert_eq!(held, 20..24);
        assert_eq!(browsing.normal.selection(), None);
        assert_eq!(browsing.cursor(), (21, 9));
        // The search has no place to lose.
        assert_eq!(browsing.highlights(), [run(1, 3..=8, Match)]);
        browsing.previous_match();
        assert_eq!(browsing.cursor(), (21, 3));

        // It ends: the main screen is back under new numbers.
        browsing.go(Top);
        browsing.normal.select(Selection::Lines);
        browsing.print("\x1b[?1049l");
        assert_eq!(browsing.terminal.lines(), 24..44);
        assert_eq!(browsing.normal.selection(), None);
        assert_eq!((browsing.cursor(), browsing.top()), ((43, 7), 40));
    }

    #[test]
    fn a_reset_drops_the_selection_and_starts_the_cursor_over() {
        let mut browsing = Browsing::enter(numbered(10, 4, 20));
        browsing.go(Top);
        browsing.normal.select(Selection::Chars);
        browsing.go(Down);
        browsing.print("\x1bcnew");
        let held = browsing.terminal.lines();
        assert_eq!(held.end - held.start, 4);
        assert_eq!(browsing.normal.selection(), None);
        assert_eq!(browsing.cursor(), (held.start, 3));
    }

    #[test]
    fn rows_cut_off_the_bottom_bring_the_cursor_to_the_last_line_held() {
        // Six rows with text on the first two, where the shell's cursor is.
        let mut browsing = Browsing::enter(terminal(10, 6, "one\r\ntwo"));
        browsing.go(Left);
        browsing.normal.select(Selection::Chars);
        for _ in 0..4 {
            browsing.go(Down);
        }
        assert_eq!(browsing.cursor(), (5, 2));
        assert_eq!(browsing.text().as_deref(), Some("o\n\n\n\n"));

        // The rows below the shell's cursor are the ones that go.
        browsing.resize(10, 3);
        assert_eq!(browsing.terminal.lines(), 0..3);
        assert_eq!(browsing.cursor(), (2, 9));
        assert_eq!(browsing.text().as_deref(), Some("o\n"));

        // With both its ends cut off, the selection goes too.
        browsing.normal.deselect();
        browsing.normal.select(Selection::Chars);
        browsing.resize(10, 2);
        assert_eq!(browsing.normal.selection(), None);
        assert_eq!(browsing.cursor(), (1, 9));
    }

    #[test]
    fn a_narrower_grid_brings_the_cursor_to_its_last_column() {
        let mut browsing = Browsing::enter(terminal(10, 3, "one two\r\nthree"));
        browsing.go(Top);
        browsing.go(LineEnd);
        browsing.normal.select(Selection::Chars);
        browsing.go(Down);
        assert_eq!(browsing.cursor(), (1, 6));
        browsing.resize(4, 3);
        assert_eq!(browsing.cursor(), (1, 3));
        assert_eq!(browsing.text().as_deref(), Some("\nthre"));
        assert_eq!(
            browsing.highlights(),
            [selected(0, 3..=3), selected(1, 0..=3)]
        );
    }

    #[test]
    fn a_view_made_shorter_scrolls_to_keep_the_cursor() {
        // The six rows show lines 34 to 39.
        let mut browsing = Browsing::enter(numbered(10, 6, 40));
        browsing.go(Top);
        for _ in 0..5 {
            browsing.go(Down);
        }
        assert_eq!((browsing.cursor(), browsing.top()), ((5, 0), 0));
        browsing.resize(10, 3);
        assert_eq!((browsing.cursor(), browsing.top()), ((5, 0), 3));
    }

    #[test]
    fn a_character_printed_under_the_cursor_moves_it_to_its_first_half() {
        let mut browsing = Browsing::enter(terminal(10, 2, "abcd"));
        browsing.go(Left);
        browsing.go(Left);
        assert_eq!(browsing.cursor(), (0, 2));
        browsing.print("\x1b[1;2H世");
        assert_eq!(browsing.cursor(), (0, 1));
    }

    /// Numbers that look random and are the same every time.
    struct Dice(u64);

    impl Dice {
        fn roll(&mut self, sides: u64) -> u64 {
            self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1);
            (self.0 >> 33) % sides
        }
    }

    #[test]
    fn nothing_a_shell_or_a_user_does_leaves_the_cursor_out_of_place() {
        let motions = [
            Left,
            Right,
            Up,
            Down,
            WordForward,
            WordBackward,
            WordEnd,
            LineStart,
            LineEnd,
            Top,
            Bottom,
        ];
        let outputs = [
            "\r\n",
            "word and (more) words\r\n",
            "a line that is longer than the grid is wide by some way",
            "世界 wide 文字\r\n",
            "\r\n\r\n\r\n\r\n\r\n\r\n\r\n",
            "\x1b[?1049h",
            "\x1b[?1049l",
            "\x1bc",
            "\x1b[2J\x1b[H",
            "\x1b[3J",
            "\x1b[5;3Hat a place",
            "\x1b[2K",
        ];
        let mut dice = Dice(7);
        for scrollback in [0, 3, 50] {
            let terminal = Terminal::with_scrollback(Size::new(12, 5), scrollback);
            let mut browsing = Browsing::enter(terminal);
            for _ in 0..3000 {
                match dice.roll(12) {
                    0..=3 => browsing.go(motions[dice.roll(11) as usize]),
                    4 => {
                        let scroll = [Scroll::Up, Scroll::Down][dice.roll(2) as usize];
                        let amount = [Line, HalfPage, Page][dice.roll(3) as usize];
                        browsing.scroll(scroll, amount);
                    }
                    5 => {
                        let kind = [Selection::Chars, Selection::Lines][dice.roll(2) as usize];
                        browsing.normal.select(kind);
                    }
                    6 => browsing.normal.deselect(),
                    7 => {
                        let direction = [Direction::Forward, Direction::Backward];
                        browsing.search(direction[dice.roll(2) as usize], "wor");
                    }
                    8 => browsing.next_match(),
                    9 => {
                        let (cols, rows) = (1 + dice.roll(14), 1 + dice.roll(7));
                        browsing.resize(cols as u16, rows as u16);
                    }
                    _ => browsing.print(outputs[dice.roll(12) as usize]),
                }
                // Whatever is selected can be read and drawn.
                let _ = browsing.text();
                let overlay = browsing.overlay();
                let rows = browsing.terminal.size().rows;
                assert!(overlay.highlights.iter().all(|run| run.row < rows));
            }
        }
    }
}
