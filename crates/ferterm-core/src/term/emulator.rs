//! What each control function does to the screen.
//!
//! This is the terminal as a program sees it: a cursor that prints and moves,
//! a region that scrolls, tab stops, character sets and modes. The functions
//! are named for what they do. Which bytes ask for them is the business of
//! `dispatch`.
//!
//! Rows and columns are counted from zero throughout. Arguments that point off
//! the screen are brought back onto it, so no function here can fail.

use std::mem;
use std::ops::Range;

use unicode_width::UnicodeWidthChar;

use super::charset::{Charset, Charsets};
use super::mouse::{MouseMode, MouseModes};
use super::screen::Screen;
use super::sgr::Pen;
use super::tabs::TabStops;
use super::{Cursor, CursorShape, Progress, ProgressState};
use crate::{Cell, MouseReporting, Size};

/// The state that control functions act on, and the functions themselves.
pub(super) struct Emulator {
    screen: Screen,
    cursor: Position,
    region: Region,
    tabs: TabStops,
    charsets: Charsets,
    pen: Pen,
    modes: Modes,
    shape: CursorShape,
    /// Whether the cursor was asked to blink.
    blinking: bool,
    /// What save-cursor last stored, for the main page and for the alternate
    /// page.
    saved: [Option<SavedCursor>; 2],
    /// The character printed most recently, which `repeat` prints again.
    last_printed: Option<char>,
    title: String,
    /// The directory the shell last reported, if it did.
    working_directory: Option<String>,
    progress: Option<Progress>,
    /// Whether the bell rang since it was last taken.
    bell: bool,
    /// Bytes waiting to be sent to the child. Made only from the terminal's
    /// own state: nothing the child wrote is ever copied into them.
    replies: Vec<u8>,
}

/// The most reply bytes that are held for the child. Answers that would not
/// fit are dropped, so output that asks questions without end cannot make the
/// queue grow without end.
const REPLY_LIMIT: usize = 1024;

/// The longest title that is kept, in characters.
const TITLE_LIMIT: usize = 1024;

/// Where the cursor is on the page in use. Always on the page.
#[derive(Clone, Copy, Debug, Default)]
struct Position {
    row: usize,
    col: usize,
    /// Set by printing in the last column. The cursor stays on that column,
    /// and the next character printed goes to the start of the next line
    /// instead. Anything else that places the cursor clears it.
    wrap_pending: bool,
}

impl Position {
    /// Where this position is once its page has become `rows` by `cols` and
    /// the lines on it have moved down by `shift` rows.
    fn after_resize(self, shift: isize, rows: usize, cols: usize) -> Self {
        Self {
            row: self.row.saturating_add_signed(shift).min(rows - 1),
            col: self.col.min(cols - 1),
            wrap_pending: false,
        }
    }
}

/// What save-cursor stores and restore-cursor brings back.
#[derive(Clone, Copy, Debug, Default)]
struct SavedCursor {
    position: Position,
    pen: Pen,
    charsets: Charsets,
    origin: bool,
}

/// The rows that scroll: `top..=bottom`.
#[derive(Clone, Copy, Debug)]
struct Region {
    top: usize,
    bottom: usize,
}

impl Region {
    fn contains(&self, row: usize) -> bool {
        (self.top..=self.bottom).contains(&row)
    }
}

struct Modes {
    /// Printing past the last column continues on the next line.
    autowrap: bool,
    /// Row addresses count from the top of the scroll region and the cursor
    /// cannot be addressed out of it.
    origin: bool,
    /// Printing pushes the rest of the line right instead of overwriting it.
    insert: bool,
    cursor_visible: bool,
    application_cursor_keys: bool,
    bracketed_paste: bool,
    /// The terminal tells the child when its window gains or loses focus.
    focus_reporting: bool,
    /// On the alternate screen, with no mouse reporting, the wheel stands in
    /// for the arrow keys.
    alternate_scroll: bool,
    mouse: MouseModes,
}

impl Default for Modes {
    fn default() -> Self {
        Self {
            autowrap: true,
            origin: false,
            insert: false,
            cursor_visible: true,
            application_cursor_keys: false,
            bracketed_paste: false,
            focus_reporting: false,
            alternate_scroll: true,
            mouse: MouseModes::default(),
        }
    }
}

/// A switch the child can turn on and off.
#[derive(Clone, Copy, Debug)]
pub(super) enum Mode {
    /// The cursor keys send their application sequences.
    ApplicationCursorKeys,
    /// Row addresses count from the top of the scroll region.
    Origin,
    /// Printing past the last column continues on the next line.
    AutoWrap,
    CursorVisible,
    /// Pasted text is to be wrapped in markers.
    BracketedPaste,
    /// The child is told when the window gains or loses focus.
    FocusReporting,
    /// The wheel stands in for the arrow keys on the alternate screen.
    AlternateScroll,
    /// The child is told of the mouse, in one of the ways there are.
    Mouse(MouseMode),
    /// Printing inserts instead of overwriting.
    Insert,
    /// Drawing happens on the alternate page.
    AlternateScreen(AlternateScreen),
}

/// What a program wants done besides the switch itself when it moves to the
/// alternate page and back.
#[derive(Clone, Copy, Debug)]
pub(super) enum AlternateScreen {
    /// Nothing else.
    Plain,
    /// The alternate page is erased when it is left.
    ErasedOnExit,
    /// The cursor is saved and the alternate page erased on the way in, and
    /// the cursor is restored on the way out.
    WithSavedCursor,
}

impl Emulator {
    /// A blank terminal that keeps at most `scrollback` lines of history.
    pub fn new(size: Size, scrollback: usize) -> Self {
        Self::on(Screen::new(size.cols.into(), size.rows.into(), scrollback))
    }

    /// A terminal in its initial state that draws on `screen`.
    fn on(screen: Screen) -> Self {
        Self {
            cursor: Position::default(),
            region: Region {
                top: 0,
                bottom: screen.rows() - 1,
            },
            tabs: TabStops::new(screen.cols()),
            charsets: Charsets::default(),
            pen: Pen::default(),
            modes: Modes::default(),
            shape: CursorShape::default(),
            blinking: true,
            saved: [None; 2],
            last_printed: None,
            title: String::new(),
            working_directory: None,
            progress: None,
            bell: false,
            replies: Vec::new(),
            screen,
        }
    }

    /// Returns everything to the state of a new terminal of the same size,
    /// scrollback included. Replies already queued and a bell not yet taken
    /// are kept, as things that already happened, and the lines are numbered
    /// after those that were there.
    pub fn reset(&mut self) {
        *self = Self {
            replies: mem::take(&mut self.replies),
            bell: self.bell,
            ..Self::on(self.screen.successor())
        };
    }

    pub fn screen(&self) -> &Screen {
        &self.screen
    }

    pub fn screen_mut(&mut self) -> &mut Screen {
        &mut self.screen
    }

    pub fn size(&self) -> Size {
        Size::new(self.screen.cols() as u16, self.screen.rows() as u16)
    }

    /// The cursor as the viewport shows it.
    pub fn cursor(&self) -> Cursor {
        let last = self.screen.rows() - 1;
        let row = self.cursor.row + self.screen.offset();
        Cursor {
            col: self.cursor.col as u16,
            row: row.min(last) as u16,
            visible: self.modes.cursor_visible && row <= last,
            shape: self.shape,
            blinking: self.blinking,
        }
    }

    /// Changes the screen size. The scroll region goes back to the whole
    /// screen.
    pub fn resize(&mut self, size: Size) {
        let (cols, rows) = (usize::from(size.cols).max(1), usize::from(size.rows).max(1));
        if (cols, rows) == (self.screen.cols(), self.screen.rows()) {
            return;
        }
        // How far the lines of the main page and of the alternate page moved.
        let shifts = self.screen.resize(cols, rows, self.cursor.row);
        self.cursor = self.cursor.after_resize(shifts[self.page()], rows, cols);
        for (saved, shift) in self.saved.iter_mut().zip(shifts) {
            if let Some(saved) = saved {
                saved.position = saved.position.after_resize(shift, rows, cols);
            }
        }
        self.region = Region {
            top: 0,
            bottom: rows - 1,
        };
        self.tabs.resize(cols);
    }

    /// The title the child gave the window; empty if it gave none.
    pub fn title(&self) -> &str {
        &self.title
    }

    /// Hands over the bytes waiting to be sent to the child.
    pub fn take_replies(&mut self) -> Vec<u8> {
        mem::take(&mut self.replies)
    }

    /// Whether the child asked for the application form of the cursor keys.
    pub fn application_cursor_keys(&self) -> bool {
        self.modes.application_cursor_keys
    }

    /// Whether the child asked for pasted text to be wrapped in markers.
    pub fn bracketed_paste(&self) -> bool {
        self.modes.bracketed_paste
    }

    /// Whether the child asked to be told when the window gains or loses
    /// focus.
    pub fn focus_reporting(&self) -> bool {
        self.modes.focus_reporting
    }

    /// Whether the wheel is to stand in for the arrow keys on the alternate
    /// screen.
    pub fn alternate_scroll(&self) -> bool {
        self.modes.alternate_scroll
    }

    /// Which mouse events the child asked to be told of, and in what form.
    pub fn mouse(&self) -> MouseModes {
        self.modes.mouse
    }

    /// Which mouse events the child asked to be told of.
    pub fn mouse_reporting(&self) -> MouseReporting {
        self.modes.mouse.reporting()
    }

    /// Index of the page in use: 0 for the main page, 1 for the alternate one.
    fn page(&self) -> usize {
        usize::from(self.screen.on_alt())
    }
}

/// Printing.
impl Emulator {
    /// Prints a character at the cursor. Control characters and characters
    /// that take no column of their own are dropped.
    pub fn print(&mut self, c: char) {
        let c = self.charsets.map(c);
        let width = match c {
            ' '..='~' => 1,
            _ => match c.width() {
                Some(width @ 1..) => width,
                _ => return,
            },
        };
        self.last_printed = Some(c);
        self.put(c, width);
    }

    /// Prints the most recently printed character `count` more times.
    pub fn repeat(&mut self, count: usize) {
        let Some(c) = self.last_printed else {
            return;
        };
        // More repeats than there are cells would only redraw the same screen.
        let count = count.min(self.screen.cols() * self.screen.rows());
        let width = c.width().unwrap_or(1);
        for _ in 0..count {
            self.put(c, width);
        }
    }

    /// Writes a printable character `width` columns wide and advances the
    /// cursor.
    fn put(&mut self, c: char, width: usize) {
        let cols = self.screen.cols();
        if width > cols {
            return;
        }
        if self.cursor.wrap_pending {
            self.wrap();
        }
        // The cursor is always on the page, so only a double-width character
        // can fail to fit in what is left of the row.
        if self.cursor.col + width > cols {
            if !self.modes.autowrap {
                return;
            }
            self.wrap();
        }

        let Position { row, col, .. } = self.cursor;
        let cell = self.pen.cell(c);
        let blank = self.blank();
        let insert = self.modes.insert;
        let line = self.screen.row_mut(row);
        if insert {
            line.insert_cells(col, width, blank);
        }
        if width == 1 {
            line.put(col, cell);
        } else {
            line.put_wide(col, cell);
        }

        if col + width < cols {
            self.cursor.col = col + width;
        } else {
            self.cursor.col = cols - 1;
            self.cursor.wrap_pending = self.modes.autowrap;
        }
    }

    /// Continues the line being printed on the next row.
    fn wrap(&mut self) {
        self.screen.row_mut(self.cursor.row).set_wrapped(true);
        self.cursor.col = 0;
        self.index();
    }

    /// Changes the colours and attributes of what is printed from now on,
    /// as the parameters of an SGR sequence say. Each item is a parameter
    /// followed by its sub-parameters.
    pub fn select_graphic_rendition<'a>(&mut self, params: impl IntoIterator<Item = &'a [u16]>) {
        self.pen.apply(params);
    }

    /// The cell that erased and newly exposed areas are filled with.
    fn blank(&self) -> Cell {
        self.pen.blank()
    }
}

/// Moving the cursor.
impl Emulator {
    /// Moves down a line, scrolling the region when the cursor is on its
    /// last row.
    pub fn index(&mut self) {
        self.cursor.wrap_pending = false;
        if self.cursor.row == self.region.bottom {
            self.scroll_up(1);
        } else if self.cursor.row + 1 < self.screen.rows() {
            self.cursor.row += 1;
        }
    }

    /// Moves up a line, scrolling the region when the cursor is on its first
    /// row.
    pub fn reverse_index(&mut self) {
        self.cursor.wrap_pending = false;
        if self.cursor.row == self.region.top {
            self.scroll_down(1);
        } else if self.cursor.row > 0 {
            self.cursor.row -= 1;
        }
    }

    /// Moves to the start of the next line, scrolling like `index`.
    pub fn next_line(&mut self) {
        self.carriage_return();
        self.index();
    }

    pub fn carriage_return(&mut self) {
        self.place(self.cursor.row, 0);
    }

    pub fn backspace(&mut self) {
        self.cursor_back(1);
    }

    /// Moves up, stopping at the top of the scroll region unless the cursor
    /// is already above it.
    pub fn cursor_up(&mut self, count: usize) {
        let Position { row, col, .. } = self.cursor;
        let limit = if row >= self.region.top {
            self.region.top
        } else {
            0
        };
        self.place(row.saturating_sub(count).max(limit), col);
    }

    /// Moves down, stopping at the bottom of the scroll region unless the
    /// cursor is already below it.
    pub fn cursor_down(&mut self, count: usize) {
        let Position { row, col, .. } = self.cursor;
        let limit = if row <= self.region.bottom {
            self.region.bottom
        } else {
            usize::MAX
        };
        self.place(row.saturating_add(count).min(limit), col);
    }

    pub fn cursor_forward(&mut self, count: usize) {
        self.place(self.cursor.row, self.cursor.col.saturating_add(count));
    }

    pub fn cursor_back(&mut self, count: usize) {
        self.place(self.cursor.row, self.cursor.col.saturating_sub(count));
    }

    /// Moves to `col` on the current row.
    pub fn set_column(&mut self, col: usize) {
        self.place(self.cursor.row, col);
    }

    /// Moves to an addressed row, keeping the column. See `goto`.
    pub fn set_row(&mut self, row: usize) {
        self.goto(row, self.cursor.col);
    }

    /// Moves to an addressed position. In origin mode `row` counts from the
    /// top of the scroll region and the cursor stays inside the region.
    pub fn goto(&mut self, row: usize, col: usize) {
        let row = if self.modes.origin {
            self.region.top.saturating_add(row).min(self.region.bottom)
        } else {
            row
        };
        self.place(row, col);
    }

    /// Moves forward to the `count`th next tab stop.
    pub fn tab(&mut self, count: usize) {
        for _ in 0..count {
            let next = self.tabs.next(self.cursor.col);
            if next == self.cursor.col {
                break;
            }
            self.cursor.col = next;
        }
    }

    /// Moves back to the `count`th previous tab stop.
    pub fn back_tab(&mut self, count: usize) {
        let mut col = self.cursor.col;
        for _ in 0..count {
            if col == 0 {
                break;
            }
            col = self.tabs.previous(col);
        }
        self.place(self.cursor.row, col);
    }

    /// Puts a tab stop at the cursor's column.
    pub fn set_tab_stop(&mut self) {
        self.tabs.set(self.cursor.col);
    }

    /// Removes the tab stop at the cursor's column.
    pub fn clear_tab_stop(&mut self) {
        self.tabs.clear(self.cursor.col);
    }

    pub fn clear_all_tab_stops(&mut self) {
        self.tabs.clear_all();
    }

    /// Puts the cursor at the nearest position on the page.
    fn place(&mut self, row: usize, col: usize) {
        self.cursor = Position {
            row: row.min(self.screen.rows() - 1),
            col: col.min(self.screen.cols() - 1),
            wrap_pending: false,
        };
    }
}

/// Scrolling.
impl Emulator {
    /// Makes rows `top..=bottom` the scroll region and sends the cursor home.
    /// Without `bottom` the region reaches the last row. A region of fewer
    /// than two rows is refused.
    pub fn set_scroll_region(&mut self, top: usize, bottom: Option<usize>) {
        let last = self.screen.rows() - 1;
        let bottom = bottom.map_or(last, |bottom| bottom.min(last));
        if top < bottom {
            self.region = Region { top, bottom };
            self.goto(0, 0);
        }
    }

    /// Scrolls the region up by `count` lines. Lines leaving a region that
    /// covers the whole main page go into scrollback.
    pub fn scroll_up(&mut self, count: usize) {
        let blank = self.blank();
        self.screen
            .scroll_up(self.region.top, self.region.bottom, count, blank);
    }

    /// Scrolls the region down by `count` lines.
    pub fn scroll_down(&mut self, count: usize) {
        let blank = self.blank();
        self.screen
            .insert_lines(self.region.top, self.region.bottom, count, blank);
    }
}

/// Character sets.
impl Emulator {
    /// Puts `charset` in slot G0 (`slot` 0) or G1 (`slot` 1).
    pub fn designate_charset(&mut self, slot: usize, charset: Charset) {
        self.charsets.designate(slot, charset);
    }

    /// Prints with the G1 character set from now on.
    pub fn shift_out(&mut self) {
        self.charsets.shift_out();
    }

    /// Prints with the G0 character set from now on.
    pub fn shift_in(&mut self) {
        self.charsets.shift_in();
    }
}

/// How much of a line or of the screen an erase covers.
#[derive(Clone, Copy, Debug)]
pub(super) enum Extent {
    /// From the cursor to the end.
    ToEnd,
    /// From the start up to and including the cursor.
    ToStart,
    Whole,
}

/// Erasing, inserting and deleting. Cells and rows that become empty take the
/// blank cell; nothing here moves the cursor off its row.
impl Emulator {
    pub fn erase_display(&mut self, extent: Extent) {
        let (above, below) = (0..self.cursor.row, self.cursor.row + 1..self.screen.rows());
        match extent {
            Extent::ToEnd => self.erase_rows(below),
            Extent::ToStart => self.erase_rows(above),
            Extent::Whole => {
                self.erase_rows(above);
                self.erase_rows(below);
            }
        }
        self.erase_line(extent);
    }

    pub fn erase_line(&mut self, extent: Extent) {
        let Position { row, col, .. } = self.cursor;
        let cols = match extent {
            Extent::ToEnd => col..self.screen.cols(),
            Extent::ToStart => 0..col + 1,
            Extent::Whole => 0..self.screen.cols(),
        };
        self.erase(row, cols);
    }

    /// Erases `count` cells starting at the cursor.
    pub fn erase_chars(&mut self, count: usize) {
        let Position { row, col, .. } = self.cursor;
        self.erase(row, col..col.saturating_add(count));
    }

    /// Opens `count` blank cells at the cursor, pushing the rest of the line
    /// right.
    pub fn insert_chars(&mut self, count: usize) {
        let (Position { row, col, .. }, blank) = (self.cursor, self.blank());
        self.cursor.wrap_pending = false;
        self.screen.row_mut(row).insert_cells(col, count, blank);
    }

    /// Removes `count` cells at the cursor, pulling the rest of the line left.
    pub fn delete_chars(&mut self, count: usize) {
        let (Position { row, col, .. }, blank) = (self.cursor, self.blank());
        self.cursor.wrap_pending = false;
        self.screen.row_mut(row).delete_cells(col, count, blank);
    }

    /// Opens `count` blank lines at the cursor's row, pushing the lines below
    /// toward the bottom of the scroll region, and returns the cursor to the
    /// first column. Does nothing when the cursor is outside the region.
    pub fn insert_lines(&mut self, count: usize) {
        if self.region.contains(self.cursor.row) {
            let blank = self.blank();
            self.screen
                .insert_lines(self.cursor.row, self.region.bottom, count, blank);
            self.carriage_return();
        }
    }

    /// Removes `count` lines at the cursor's row, pulling up the lines below
    /// as far as the bottom of the scroll region, and returns the cursor to
    /// the first column. Does nothing when the cursor is outside the region.
    pub fn delete_lines(&mut self, count: usize) {
        if self.region.contains(self.cursor.row) {
            let blank = self.blank();
            self.screen
                .delete_lines(self.cursor.row, self.region.bottom, count, blank);
            self.carriage_return();
        }
    }

    /// Forgets the lines that have scrolled off the screen and brings the
    /// viewport back to the live screen. The whole viewport counts as
    /// changed.
    pub fn clear_scrollback(&mut self) {
        self.screen.clear_history();
    }

    fn erase_rows(&mut self, rows: Range<usize>) {
        for row in rows {
            self.erase(row, 0..self.screen.cols());
        }
    }

    fn erase(&mut self, row: usize, cols: Range<usize>) {
        let blank = self.blank();
        self.cursor.wrap_pending = false;
        self.screen.row_mut(row).erase(cols, blank);
    }
}

/// Modes, the two pages and the saved cursor.
impl Emulator {
    pub fn set_mode(&mut self, mode: Mode, on: bool) {
        match mode {
            Mode::ApplicationCursorKeys => self.modes.application_cursor_keys = on,
            Mode::Origin => {
                self.modes.origin = on;
                self.goto(0, 0);
            }
            Mode::AutoWrap => {
                self.modes.autowrap = on;
                self.cursor.wrap_pending = false;
            }
            Mode::CursorVisible => self.modes.cursor_visible = on,
            Mode::BracketedPaste => self.modes.bracketed_paste = on,
            Mode::FocusReporting => self.modes.focus_reporting = on,
            Mode::AlternateScroll => self.modes.alternate_scroll = on,
            Mode::Mouse(mode) => self.modes.mouse.set(mode, on),
            Mode::Insert => self.modes.insert = on,
            Mode::AlternateScreen(extras) => self.use_alternate_screen(on, extras),
        }
    }

    /// Moves drawing to the alternate page or back to the main one. The
    /// cursor stays where it is unless `extras` says otherwise. Does nothing,
    /// extras included, when drawing is already on the page asked for.
    fn use_alternate_screen(&mut self, alternate: bool, extras: AlternateScreen) {
        if alternate == self.screen.on_alt() {
            return;
        }
        if alternate {
            if let AlternateScreen::WithSavedCursor = extras {
                self.save_cursor();
            }
            self.screen.enter_alt(self.cursor.row);
            if let AlternateScreen::WithSavedCursor = extras {
                self.erase_display(Extent::Whole);
            }
        } else {
            if let AlternateScreen::ErasedOnExit = extras {
                self.erase_display(Extent::Whole);
            }
            self.screen.leave_alt();
            if let AlternateScreen::WithSavedCursor = extras {
                self.restore_cursor();
            }
        }
    }

    /// Remembers the cursor's position, the pen, the character sets and
    /// origin mode. Each page has its own memory.
    pub fn save_cursor(&mut self) {
        self.saved[self.page()] = Some(SavedCursor {
            position: self.cursor,
            pen: self.pen,
            charsets: self.charsets,
            origin: self.modes.origin,
        });
    }

    /// Brings back what `save_cursor` remembered for the page in use. With
    /// nothing remembered, the cursor goes home and the rest to its defaults.
    pub fn restore_cursor(&mut self) {
        let saved = self.saved[self.page()].unwrap_or_default();
        self.pen = saved.pen;
        self.charsets = saved.charsets;
        self.modes.origin = saved.origin;
        self.place(saved.position.row, saved.position.col);
        self.cursor.wrap_pending = saved.position.wrap_pending && self.modes.autowrap;
    }

    /// Changes how the cursor is drawn: its shape, and whether it blinks.
    pub fn set_cursor_style(&mut self, shape: CursorShape, blinking: bool) {
        self.shape = shape;
        self.blinking = blinking;
    }

    /// Sets the window title. Control characters are left out, and a title
    /// of absurd length is cut short.
    pub fn set_title(&mut self, title: &str) {
        self.title.clear();
        self.title
            .extend(title.chars().filter(|c| !c.is_control()).take(TITLE_LIMIT));
    }

    /// Records the directory the shell says it is in. The caller has seen to
    /// it that this is a directory worth keeping: a path, not too long, with
    /// no control characters in it.
    pub fn set_working_directory(&mut self, directory: String) {
        self.working_directory = Some(directory);
    }

    /// The directory the shell last said it is in.
    pub fn working_directory(&self) -> Option<&str> {
        self.working_directory.as_deref()
    }

    /// Records how far along the work of the child is. `None` takes the
    /// indication away. `percent` is brought back to 100 if it is more.
    ///
    /// A report of an error or a pause that comes without a percent leaves
    /// the percent as it was, so that the indication of the work that failed
    /// or stopped still shows how far it had got. So does a report that the
    /// work is indeterminate, which has no percent to give.
    pub fn set_progress(&mut self, state: Option<ProgressState>, percent: u8) {
        let previous = self.progress.map_or(0, |progress| progress.percent);
        self.progress = state.map(|state| {
            let percent = match state {
                ProgressState::Normal => percent,
                ProgressState::Error | ProgressState::Paused if percent > 0 => percent,
                ProgressState::Error | ProgressState::Paused | ProgressState::Indeterminate => {
                    previous
                }
            };
            Progress {
                state,
                percent: percent.min(100),
            }
        });
    }

    pub fn progress(&self) -> Option<Progress> {
        self.progress
    }

    /// Records that the bell rang.
    pub fn ring_bell(&mut self) {
        self.bell = true;
    }

    /// Whether the bell rang since the last call.
    pub fn take_bell(&mut self) -> bool {
        mem::take(&mut self.bell)
    }
}

/// Answering the child.
impl Emulator {
    /// Tells the child that the terminal is working.
    pub fn report_status(&mut self) {
        self.reply(b"\x1b[0n");
    }

    /// Tells the child where the cursor is, counted the way `goto` counts.
    pub fn report_cursor_position(&mut self) {
        let top = if self.modes.origin {
            self.region.top
        } else {
            0
        };
        let row = self.cursor.row.saturating_sub(top) + 1;
        let col = self.cursor.col + 1;
        self.reply(format!("\x1b[{row};{col}R").as_bytes());
    }

    /// Tells the child what kind of terminal this is: a VT102.
    pub fn report_device_attributes(&mut self) {
        self.reply(b"\x1b[?6c");
    }

    fn reply(&mut self, bytes: &[u8]) {
        if self.replies.len() + bytes.len() <= REPLY_LIMIT {
            self.replies.extend_from_slice(bytes);
        }
    }
}
