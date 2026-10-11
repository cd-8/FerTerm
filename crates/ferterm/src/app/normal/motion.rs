//! Where the motions of normal mode take the cursor.
//!
//! # Positions
//!
//! The cursor is a grid cursor, as in the vi modes of other terminals: it
//! may stand on any cell of any line the terminal holds, also on the blank
//! cells after the end of a line's text and on lines with nothing on them.
//! Where vim would keep it on the text, this takes a rule away instead of
//! adding one: moving up or down never changes the column.
//!
//! A double-width character is one position, its first cell. The cursor
//! never stands on the second.
//!
//! # Rows and lines of text
//!
//! A line too long for the terminal's width goes on in the next row. The
//! rows it takes up are one line of text, and that is what "line" means in
//! line start, in line end and in a selection by lines, so that `0 v $ y`
//! copies a long command whole. Left and right go on from one such row to
//! the next as well, but never over a line break. Up and down move by rows:
//! on a grid, that is what is above and below.
//!
//! Line end is the last character of the line of text and not the last cell
//! of its row, since what follows that character is padding. On a line with
//! nothing on it, it is the first cell.
//!
//! # Words
//!
//! Words are vim's small words: a run of letters, digits and underscores, or
//! a run of other characters that are not blank. Blanks and line breaks lie
//! between words and belong to none, while a word that runs on from one row
//! into the next is still one word. Unlike in vim, a line with nothing on it
//! is not a word: a terminal has too many of those. A motion that finds no
//! word to go to leaves the cursor where it is.
//!
//! # The far ends
//!
//! Top is the first cell of the oldest line held. Bottom is the first cell
//! of the newest line with anything on it: the rows below a shell's prompt
//! are often blank, and they are not where the output ends.

use std::borrow::Cow;
use std::ops::RangeInclusive;

use ferterm_core::{Attrs, Cell, Point, Terminal};

use crate::command::Motion;

/// Where `motion` takes a cursor that stands on `from`, by the rules this
/// module describes.
///
/// `from` is a position on a line that `terminal` holds, and so is the
/// result. `column` is the column that moving up and down aims for: the one
/// the cursor was last put in by anything else, so that it comes back to it
/// after a row where a double-width character kept it a cell to the left.
pub fn destination(motion: Motion, from: Point, column: u16, terminal: &Terminal) -> Point {
    let held = terminal.lines();
    match motion {
        Motion::Left => neighbour(from, terminal, Walker::backward),
        Motion::Right => neighbour(from, terminal, Walker::forward),
        Motion::Up => {
            let line = from.line.saturating_sub(1).max(held.start);
            position(Point::new(line, column), terminal)
        }
        Motion::Down => {
            let line = from.line.saturating_add(1).min(held.end - 1);
            position(Point::new(line, column), terminal)
        }
        Motion::WordForward => next_word(from, terminal),
        Motion::WordBackward => word_edge(from, terminal, Walker::backward),
        Motion::WordEnd => word_edge(from, terminal, Walker::forward),
        Motion::LineStart => Point::new(*text_line(from.line, terminal).start(), 0),
        Motion::LineEnd => last_character(*text_line(from.line, terminal).end(), terminal),
        Motion::Top => Point::new(held.start, 0),
        Motion::Bottom => {
            let has_text = |line: &u64| terminal.line(*line).iter().any(|cell| !is_blank(cell));
            let newest = held.clone().rev().find(has_text);
            Point::new(newest.unwrap_or(held.start), 0)
        }
    }
}

/// The position that the cell at `point` belongs to: the cell itself, or the
/// one before it when it is the second half of a double-width character. A
/// column past the last one stands for the last.
pub fn position(point: Point, terminal: &Terminal) -> Point {
    let cells = terminal.line(point.line);
    let col = usize::from(point.col).min(cells.len() - 1);
    let second_half = col > 0 && cells[col].attrs.contains(Attrs::WIDE_SPACER);
    Point::new(point.line, (col - usize::from(second_half)) as u16)
}

/// The rows that make up the line of text which the row numbered `line` is
/// part of: the row itself, unless the text wrapped onto it or on from it.
pub fn text_line(line: u64, terminal: &Terminal) -> RangeInclusive<u64> {
    let held = terminal.lines();
    let line = line.clamp(held.start, held.end - 1);
    let (mut first, mut last) = (line, line);
    while first > held.start && terminal.line_wrapped(first - 1) {
        first -= 1;
    }
    while last + 1 < held.end && terminal.line_wrapped(last) {
        last += 1;
    }
    first..=last
}

/// What a cell is to the word motions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Class {
    Blank,
    /// A letter, a digit or an underscore.
    Word,
    /// Anything else that can be seen.
    Punctuation,
}

/// True for a cell with nothing to see in it. The second half of a
/// double-width character is not one: it is part of that character.
fn is_blank(cell: &Cell) -> bool {
    cell.ch.is_whitespace() && !cell.attrs.contains(Attrs::WIDE_SPACER)
}

/// What a step from one position to the next passes over.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    /// Nothing: the two positions follow each other in one line of text,
    /// though they may be on different rows.
    Within,
    /// A line break.
    Break,
}

/// A position that can step to the one after it and the one before it in
/// reading order, from the first cell held to the last.
struct Walker<'a> {
    terminal: &'a Terminal,
    /// The numbers of the first line held and of the last.
    first: u64,
    last: u64,
    line: u64,
    /// The cells of `line`, read once for all the steps along it.
    cells: Cow<'a, [Cell]>,
    col: usize,
}

impl<'a> Walker<'a> {
    /// A walker on the position that `point` belongs to. A point on a line
    /// that is not held stands for the nearest line that is.
    fn at(point: Point, terminal: &'a Terminal) -> Self {
        let held = terminal.lines();
        let line = point.line.clamp(held.start, held.end - 1);
        let point = position(Point::new(line, point.col), terminal);
        Walker {
            terminal,
            first: held.start,
            last: held.end - 1,
            line,
            cells: terminal.line(line),
            col: usize::from(point.col),
        }
    }

    fn point(&self) -> Point {
        Point::new(self.line, self.col as u16)
    }

    fn class(&self) -> Class {
        let cell = &self.cells[self.col];
        if is_blank(cell) {
            Class::Blank
        } else if cell.ch.is_alphanumeric() || cell.ch == '_' {
            Class::Word
        } else {
            Class::Punctuation
        }
    }

    /// Moves to the next position and says what was passed over. At the last
    /// position held it stays and returns `None`.
    fn forward(&mut self) -> Option<Step> {
        let width = if self.cells[self.col].attrs.contains(Attrs::WIDE) {
            2
        } else {
            1
        };
        if self.col + width < self.cells.len() {
            self.col += width;
            return Some(Step::Within);
        }
        if self.line == self.last {
            return None;
        }
        let wrapped = self.terminal.line_wrapped(self.line);
        self.line += 1;
        self.cells = self.terminal.line(self.line);
        self.col = 0;
        Some(if wrapped { Step::Within } else { Step::Break })
    }

    /// Moves to the position before and says what was passed over. At the
    /// first position held it stays and returns `None`.
    fn backward(&mut self) -> Option<Step> {
        if self.col > 0 {
            self.col = self.position_at(self.col - 1);
            return Some(Step::Within);
        }
        if self.line == self.first {
            return None;
        }
        self.line -= 1;
        self.cells = self.terminal.line(self.line);
        self.col = self.position_at(self.cells.len() - 1);
        let wrapped = self.terminal.line_wrapped(self.line);
        Some(if wrapped { Step::Within } else { Step::Break })
    }

    /// The column of the position that the cell in column `col` of this line
    /// belongs to.
    fn position_at(&self, col: usize) -> usize {
        let second_half = col > 0 && self.cells[col].attrs.contains(Attrs::WIDE_SPACER);
        col - usize::from(second_half)
    }
}

/// One of the two ways a walker steps: `Walker::forward` or
/// `Walker::backward`.
type Stepper<'a> = fn(&mut Walker<'a>) -> Option<Step>;

/// The position one `step` from `from` along its line of text, or `from`
/// where the line ends there.
fn neighbour<'a>(from: Point, terminal: &'a Terminal, step: Stepper<'a>) -> Point {
    let mut walker = Walker::at(from, terminal);
    match step(&mut walker) {
        Some(Step::Within) => walker.point(),
        Some(Step::Break) | None => from,
    }
}

/// The start of the first word that begins after `from`.
fn next_word(from: Point, terminal: &Terminal) -> Point {
    let mut walker = Walker::at(from, terminal);
    // The rest of the word the cursor is in, if it is in one, is passed
    // over first.
    let word = walker.class();
    let mut in_word = word != Class::Blank;
    while let Some(step) = walker.forward() {
        in_word &= step == Step::Within && walker.class() == word;
        if !in_word && walker.class() != Class::Blank {
            return walker.point();
        }
    }
    from
}

/// The far end, in the direction of `step`, of the word that the position
/// one `step` from `from` is in, or else of the first word after that.
/// Stepping forward this is the end of a word, and stepping backward the
/// start of one: of the word the cursor is in, unless it is there already.
fn word_edge<'a>(from: Point, terminal: &'a Terminal, step: Stepper<'a>) -> Point {
    let mut walker = Walker::at(from, terminal);
    loop {
        if step(&mut walker).is_none() {
            return from;
        }
        if walker.class() != Class::Blank {
            break;
        }
    }
    let word = walker.class();
    loop {
        let reached = walker.point();
        match step(&mut walker) {
            Some(Step::Within) if walker.class() == word => {}
            _ => return reached,
        }
    }
}

/// The position of the last character on the row numbered `line`, or its
/// first cell if there is nothing on it.
fn last_character(line: u64, terminal: &Terminal) -> Point {
    let cells = terminal.line(line);
    let col = cells.iter().rposition(|cell| !is_blank(cell)).unwrap_or(0);
    position(Point::new(line, col as u16), terminal)
}

#[cfg(test)]
mod tests {
    use super::super::testing::{numbered, terminal};
    use super::*;
    use crate::command::Motion::{
        Bottom, Down, Left, LineEnd, LineStart, Right, Top, Up, WordBackward, WordEnd, WordForward,
    };
    use ferterm_core::Size;

    /// Where `motion` leads from the given line and column, as line and
    /// column. Moving up and down aims for the column it starts in.
    fn go(terminal: &Terminal, motion: Motion, from: (u64, u16)) -> (u64, u16) {
        let from = Point::new(from.0, from.1);
        let to = destination(motion, from, from.col, terminal);
        (to.line, to.col)
    }

    /// The places `motion` leads to when it is repeated from `from` until it
    /// leads nowhere new.
    fn stops(terminal: &Terminal, motion: Motion, from: (u64, u16)) -> Vec<(u64, u16)> {
        let mut stops = Vec::new();
        let mut at = from;
        loop {
            let next = go(terminal, motion, at);
            if next == at {
                return stops;
            }
            assert!(stops.len() < 1000, "{motion:?} goes round in circles");
            stops.push(next);
            at = next;
        }
    }

    /// The columns of `stops`, which must all be on line 0.
    fn columns(stops: Vec<(u64, u16)>) -> Vec<u16> {
        assert!(stops.iter().all(|&(line, _)| line == 0), "{stops:?}");
        stops.into_iter().map(|(_, col)| col).collect()
    }

    #[test]
    fn left_and_right_move_a_cell_and_stop_at_the_ends_of_the_row() {
        let terminal = terminal(5, 2, "ab");
        // Also over the blank cells after the text.
        assert_eq!(columns(stops(&terminal, Right, (0, 0))), [1, 2, 3, 4]);
        assert_eq!(columns(stops(&terminal, Left, (0, 4))), [3, 2, 1, 0]);
        assert_eq!(go(&terminal, Right, (1, 4)), (1, 4));
        assert_eq!(go(&terminal, Left, (1, 0)), (1, 0));
    }

    #[test]
    fn left_and_right_go_on_along_a_line_that_wrapped() {
        // `abcde`, `fg`: one line of text on two rows.
        let wrapped = terminal(5, 3, "abcdefg");
        assert_eq!(go(&wrapped, Right, (0, 4)), (1, 0));
        assert_eq!(go(&wrapped, Left, (1, 0)), (0, 4));
        // The text ends on the second row, which does not go on.
        assert_eq!(go(&wrapped, Right, (1, 4)), (1, 4));

        // The same rows as two lines of text.
        let broken = terminal(5, 3, "abcde\r\nfg");
        assert_eq!(go(&broken, Right, (0, 4)), (0, 4));
        assert_eq!(go(&broken, Left, (1, 0)), (1, 0));
    }

    #[test]
    fn a_double_width_character_is_one_position() {
        // `a` in column 0, `世` in 1 and 2, `b` in 3.
        let terminal = terminal(6, 2, "a世b\r\nwxyz");
        assert_eq!(columns(stops(&terminal, Right, (0, 0))), [1, 3, 4, 5]);
        assert_eq!(columns(stops(&terminal, Left, (0, 5))), [4, 3, 1, 0]);
        // Coming from the row below in the column of its second half.
        assert_eq!(go(&terminal, Up, (1, 2)), (0, 1));
        assert_eq!(go(&terminal, Up, (1, 1)), (0, 1));
        assert_eq!(go(&terminal, Up, (1, 3)), (0, 3));
    }

    #[test]
    fn a_double_width_character_at_the_end_of_a_row_is_stepped_over_whole() {
        // `ab世`, `界c`: the line wraps after a character in columns 2 and 3.
        let terminal = terminal(4, 2, "ab世界c");
        assert_eq!(go(&terminal, Right, (0, 2)), (1, 0));
        assert_eq!(go(&terminal, Right, (1, 0)), (1, 2));
        assert_eq!(go(&terminal, Left, (1, 0)), (0, 2));
        assert_eq!(go(&terminal, Left, (1, 2)), (1, 0));
    }

    #[test]
    fn up_and_down_keep_the_column_whatever_the_rows_hold() {
        let terminal = terminal(8, 4, "a long\r\n\r\nxy");
        assert_eq!(
            stops(&terminal, Down, (0, 5)),
            [(1, 5), (2, 5), (3, 5)],
            "down to the last line held"
        );
        assert_eq!(
            stops(&terminal, Up, (3, 5)),
            [(2, 5), (1, 5), (0, 5)],
            "up to the first line held"
        );
    }

    #[test]
    fn up_and_down_reach_into_scrollback_and_stop_at_its_ends() {
        // Lines 0 to 9, of which the screen shows 6 to 9.
        let terminal = numbered(10, 4, 10);
        assert_eq!(go(&terminal, Up, (6, 2)), (5, 2));
        assert_eq!(go(&terminal, Up, (0, 2)), (0, 2));
        assert_eq!(go(&terminal, Down, (9, 2)), (9, 2));
    }

    #[test]
    fn word_motions_follow_the_small_words_of_vim() {
        // ab cd_1  ef(gh)
        // 0123456789012345
        let terminal = terminal(20, 1, "ab cd_1  ef(gh)");
        assert_eq!(
            columns(stops(&terminal, WordForward, (0, 0))),
            [3, 9, 11, 12, 14]
        );
        assert_eq!(
            columns(stops(&terminal, WordEnd, (0, 0))),
            [1, 6, 10, 11, 13, 14]
        );
        assert_eq!(
            columns(stops(&terminal, WordBackward, (0, 14))),
            [12, 11, 9, 3, 0]
        );
        // From the middle of a word, and from between two words.
        assert_eq!(go(&terminal, WordForward, (0, 4)), (0, 9));
        assert_eq!(go(&terminal, WordEnd, (0, 4)), (0, 6));
        assert_eq!(go(&terminal, WordBackward, (0, 5)), (0, 3));
        assert_eq!(go(&terminal, WordForward, (0, 7)), (0, 9));
        assert_eq!(go(&terminal, WordEnd, (0, 7)), (0, 10));
        assert_eq!(go(&terminal, WordBackward, (0, 8)), (0, 3));
    }

    #[test]
    fn letters_and_digits_of_any_script_make_words() {
        // `é` and `ß` are letters; `世界` is two letters in four cells.
        let terminal = terminal(20, 1, "été+straße 世界x");
        assert_eq!(
            columns(stops(&terminal, WordForward, (0, 0))),
            [3, 4, 11],
            "words"
        );
        assert_eq!(
            columns(stops(&terminal, WordEnd, (0, 0))),
            [2, 3, 9, 15],
            "ends"
        );
    }

    #[test]
    fn a_line_break_separates_words_and_empty_lines_are_passed_over() {
        // Rows as wide as the grid, so that nothing blank lies between.
        let full = terminal(3, 2, "abc\r\ndef");
        assert_eq!(go(&full, WordForward, (0, 0)), (1, 0));
        assert_eq!(go(&full, WordEnd, (0, 0)), (0, 2));
        assert_eq!(go(&full, WordEnd, (0, 2)), (1, 2));
        assert_eq!(go(&full, WordBackward, (1, 2)), (1, 0));
        assert_eq!(go(&full, WordBackward, (1, 0)), (0, 0));

        let gap = terminal(6, 5, "one\r\n\r\n\r\n  two");
        assert_eq!(go(&gap, WordForward, (0, 1)), (3, 2));
        assert_eq!(go(&gap, WordEnd, (0, 2)), (3, 4));
        assert_eq!(go(&gap, WordBackward, (3, 2)), (0, 0));
        // From an empty line.
        assert_eq!(go(&gap, WordForward, (1, 4)), (3, 2));
        assert_eq!(go(&gap, WordBackward, (2, 0)), (0, 0));
    }

    #[test]
    fn a_word_that_wraps_is_one_word() {
        // `abc`, `def`, ` gh`: one line of text.
        let terminal = terminal(3, 3, "abcdef gh");
        assert_eq!(go(&terminal, WordForward, (0, 1)), (2, 1));
        assert_eq!(go(&terminal, WordEnd, (0, 1)), (1, 2));
        assert_eq!(go(&terminal, WordBackward, (1, 1)), (0, 0));
        assert_eq!(go(&terminal, WordBackward, (2, 1)), (0, 0));
    }

    #[test]
    fn word_motions_go_through_scrollback_as_through_the_screen() {
        // Four lines, of which the first two have scrolled off.
        let terminal = terminal(8, 2, "one two\r\nthree\r\nfour 世\r\nfive");
        assert_eq!(terminal.lines(), 0..4);
        assert_eq!(
            stops(&terminal, WordForward, (0, 0)),
            [(0, 4), (1, 0), (2, 0), (2, 5), (3, 0)]
        );
        assert_eq!(
            stops(&terminal, WordBackward, (3, 0)),
            [(2, 5), (2, 0), (1, 0), (0, 4), (0, 0)]
        );
        assert_eq!(
            stops(&terminal, WordEnd, (0, 0)),
            [(0, 2), (0, 6), (1, 4), (2, 3), (2, 5), (3, 3)]
        );
        assert_eq!(go(&terminal, LineEnd, (1, 0)), (1, 4));
    }

    #[test]
    fn a_word_motion_with_no_word_to_go_to_stays() {
        let terminal = terminal(8, 3, "  ab");
        assert_eq!(go(&terminal, WordForward, (0, 2)), (0, 2));
        assert_eq!(go(&terminal, WordEnd, (0, 3)), (0, 3));
        assert_eq!(go(&terminal, WordBackward, (0, 2)), (0, 2));
        assert_eq!(go(&terminal, WordBackward, (0, 0)), (0, 0));
        assert_eq!(go(&terminal, WordForward, (2, 7)), (2, 7));

        let blank = Terminal::new(Size::new(4, 2));
        for motion in [WordForward, WordEnd, WordBackward] {
            assert_eq!(go(&blank, motion, (1, 1)), (1, 1), "{motion:?}");
        }
    }

    #[test]
    fn line_start_and_line_end_are_those_of_the_whole_line_of_text() {
        // `abcde`, `fghij`, `kl`: one line of text. Then `xy`.
        let terminal = terminal(5, 5, "abcdefghijkl\r\nxy");
        for from in [(0, 3), (1, 0), (2, 4)] {
            assert_eq!(go(&terminal, LineStart, from), (0, 0), "{from:?}");
            assert_eq!(go(&terminal, LineEnd, from), (2, 1), "{from:?}");
        }
        assert_eq!(go(&terminal, LineStart, (3, 1)), (3, 0));
        assert_eq!(go(&terminal, LineEnd, (3, 0)), (3, 1));
        assert_eq!(text_line(1, &terminal), 0..=2);
        assert_eq!(text_line(3, &terminal), 3..=3);
        assert_eq!(text_line(4, &terminal), 4..=4);
    }

    #[test]
    fn line_end_is_the_last_character_and_not_the_padding() {
        let terminal = terminal(8, 4, "ab  c  \r\n\r\na世");
        assert_eq!(go(&terminal, LineEnd, (0, 0)), (0, 4));
        assert_eq!(go(&terminal, LineEnd, (0, 7)), (0, 4));
        // Nothing on the line: its first cell.
        assert_eq!(go(&terminal, LineEnd, (1, 5)), (1, 0));
        // A double-width character: its first cell.
        assert_eq!(go(&terminal, LineEnd, (2, 0)), (2, 1));
    }

    #[test]
    fn a_line_of_text_stops_at_the_oldest_line_held() {
        // Six rows of one line of text, of which the first two have left.
        let mut terminal = Terminal::with_scrollback(Size::new(3, 2), 2);
        terminal.advance(b"abcdefghijklmnopqr");
        assert_eq!(terminal.lines(), 2..6);
        assert_eq!(text_line(4, &terminal), 2..=5);
        assert_eq!(go(&terminal, LineStart, (5, 1)), (2, 0));
        assert_eq!(go(&terminal, LineEnd, (2, 1)), (5, 2));
    }

    #[test]
    fn top_is_the_oldest_line_and_bottom_the_newest_with_text() {
        // Lines 0 to 4 have text; the screen is lines 3 to 8.
        let terminal = terminal(10, 6, "a\r\nb\r\nc\r\nd\r\n  e\r\n\r\n\r\n\r\n");
        assert_eq!(terminal.lines(), 0..9);
        assert_eq!(go(&terminal, Top, (7, 4)), (0, 0));
        assert_eq!(go(&terminal, Bottom, (1, 4)), (4, 0));
        assert_eq!(go(&terminal, Bottom, (8, 4)), (4, 0));
    }

    #[test]
    fn bottom_of_a_terminal_with_nothing_on_it_is_its_first_line() {
        let terminal = Terminal::new(Size::new(4, 3));
        assert_eq!(go(&terminal, Bottom, (2, 2)), (0, 0));
        assert_eq!(go(&terminal, Top, (2, 2)), (0, 0));
    }

    #[test]
    fn a_position_is_a_cell_on_the_grid_that_is_not_a_second_half() {
        let terminal = terminal(6, 1, "a世b");
        let col = |col: u16| position(Point::new(0, col), &terminal).col;
        assert_eq!([0, 1, 2, 3, 4, 5].map(col), [0, 1, 1, 3, 4, 5]);
        assert_eq!(col(6), 5);
        assert_eq!(col(u16::MAX), 5);
    }

    #[test]
    fn the_smallest_terminal_has_motions_too() {
        let terminal = terminal(1, 1, "a");
        for motion in [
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
        ] {
            assert_eq!(go(&terminal, motion, (0, 0)), (0, 0), "{motion:?}");
        }
    }
}
