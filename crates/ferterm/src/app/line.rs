//! A line of text as the cells that show it.

use std::fmt::Write;

use ferterm_core::{Cell, Size, Terminal};

/// What stands for the end of a text that was cut off.
const ELLIPSIS: char = '\u{2026}';

/// Lays a line of text out in the cells of one row: from its start, for a
/// text that is read from the left, or with its end in view, for one that is
/// being typed.
///
/// How many cells a character takes is the core's knowledge. So the text is
/// printed in a terminal of one row that nothing else sees, and its cells are
/// read back.
///
/// Either way a double-width character takes two cells, and control
/// characters are left out, so that whatever a text holds can only ever
/// become characters in cells. The cells are plain: no colours, no
/// attributes.
pub struct Line {
    /// One row, wide enough that what is printed in it never wraps.
    terminal: Terminal,
    /// What is printed in the terminal. Kept only to use its memory again.
    printed: String,
}

impl Line {
    pub fn new() -> Line {
        Line {
            terminal: Terminal::with_scrollback(Size::new(1, 1), 0),
            printed: String::new(),
        }
    }

    /// Lays `text` out from the first cell of a row of `width` cells.
    /// Returns the cells it takes there, which are `width` at most and none
    /// for no text.
    ///
    /// Text too long for the row loses its end, and an ellipsis in its last
    /// cell says so. Where that would cut a double-width character in half,
    /// the character goes as a whole.
    pub fn start(&mut self, text: &str, width: u16) -> &[Cell] {
        // One character more than the row has cells tells whether the text
        // is cut. With two columns for each and one for the cursor, the line
        // cannot wrap.
        let limit = width.min(u16::MAX / 2 - 1) + 1;
        self.terminal.resize(Size::new(2 * limit + 1, 1));
        let mut shown = text.chars().filter(|&c| is_shown(c));
        self.print(shown.by_ref().take(usize::from(limit)));
        let taken = self.terminal.cursor().col;
        // A character without a width of its own takes no cell, so text may
        // go on although the row is not full.
        let whole = shown.next().is_none() && taken <= width;
        if whole || width == 0 {
            return &self.terminal.row(0)[..usize::from(taken.min(width))];
        }

        // The ellipsis goes in the last cell, or right after the text if
        // that ends sooner. Printed there, it clears the other half of a
        // double-width character it lands on.
        let last = taken.min(width - 1);
        self.printed.clear();
        let _ = write!(self.printed, "\x1b[{}G{ELLIPSIS}", last + 1);
        self.terminal.advance(self.printed.as_bytes());
        &self.terminal.row(0)[..=usize::from(last)]
    }

    /// Lays `text` out for a row of `width` cells with its end in view.
    /// Returns the cells of that row and the column of the cursor in it,
    /// which is the cell after the last character.
    ///
    /// Text too long for the row loses its start, so that its end and the
    /// cursor stay in view. Where the start of the row cuts a double-width
    /// character in half, the half left is blank.
    pub fn end(&mut self, text: &str, width: u16) -> (&[Cell], u16) {
        // No more characters than the row has cells can show in it. With two
        // columns for each, since each may be double-width, and one more for
        // the cursor, the line cannot wrap.
        let limit = width.min(u16::MAX / 2);
        self.terminal.resize(Size::new(2 * limit + 1, 1));

        // A character without a width of its own counts here and then takes
        // no cell, so text full of those is cut shorter than it had to be.
        let backwards = text.char_indices().rev().filter(|&(_, c)| is_shown(c));
        let start = backwards.take(usize::from(limit)).last();
        let tail = start.map_or("", |(start, _)| &text[start..]);
        self.print(tail.chars().filter(|&c| is_shown(c)));

        // The cursor is in the last column when the text does not fit before
        // it, and the row is the cells that end there.
        let cursor = self.terminal.cursor().col;
        let col = cursor.min(width.saturating_sub(1));
        let first = usize::from(cursor - col);
        let cells = &self.terminal.row(0)[first..][..usize::from(width)];
        (cells, col)
    }

    /// Prints `text` at the start of the row, in place of what was there. It
    /// must be free of control characters and short enough not to wrap.
    fn print(&mut self, text: impl Iterator<Item = char>) {
        // Back to the first column and rid of the line before, then the text.
        self.printed.clear();
        self.printed.push_str("\r\x1b[2K");
        self.printed.extend(text);
        self.terminal.advance(self.printed.as_bytes());
    }
}

/// Whether `c` is laid out. A control character is not: printed in a
/// terminal it would do something instead of showing.
fn is_shown(c: char) -> bool {
    !c.is_control()
}

#[cfg(test)]
mod tests {
    use ferterm_core::{Attrs, Color};

    use super::*;

    /// What `cells` show, a character to a cell, with `_` for the second
    /// half of a double-width character.
    fn text_of(cells: &[Cell]) -> String {
        let shown = |cell: &Cell| {
            if cell.attrs.contains(Attrs::WIDE_SPACER) {
                '_'
            } else {
                cell.ch
            }
        };
        cells.iter().map(shown).collect()
    }

    /// What the start of `text` comes to in a row of `width` cells.
    fn start(text: &str, width: u16) -> String {
        let mut line = Line::new();
        let cells = line.start(text, width);
        assert!(cells.len() <= usize::from(width));
        text_of(cells)
    }

    /// The row `text` makes at `width` cells with its end in view, and the
    /// cursor's column.
    fn end(text: &str, width: u16) -> (String, u16) {
        let mut line = Line::new();
        let (cells, cursor) = line.end(text, width);
        assert_eq!(cells.len(), usize::from(width));
        (text_of(cells), cursor)
    }

    #[test]
    fn text_that_fits_is_laid_out_whole_from_the_first_cell() {
        assert_eq!(start("FerTerm", 20), "FerTerm");
        assert_eq!(start("FerTerm", 7), "FerTerm");
        assert_eq!(start("a b", 3), "a b");
        assert_eq!(start("", 5), "");
    }

    #[test]
    fn text_too_long_for_the_row_ends_in_an_ellipsis() {
        assert_eq!(start("FerTerm", 6), "FerTe\u{2026}");
        assert_eq!(start("FerTerm", 2), "F\u{2026}");
        assert_eq!(start("FerTerm", 1), "\u{2026}");
        assert_eq!(start("FerTerm", 0), "");
        let long = "x".repeat(100_000);
        assert_eq!(start(&long, 4), "xxx\u{2026}");
    }

    #[test]
    fn the_ellipsis_never_leaves_half_a_double_width_character() {
        // Two cells each: the text takes six.
        let wide = "\u{4e16}\u{754c}\u{4e16}";
        assert_eq!(start(wide, 6), "\u{4e16}_\u{754c}_\u{4e16}_");
        // The ellipsis lands on the first half of the last character, whose
        // second half is outside the row.
        assert_eq!(start(wide, 5), "\u{4e16}_\u{754c}_\u{2026}");
        // And here on the second half of the one before: that one goes.
        assert_eq!(start(wide, 4), "\u{4e16}_ \u{2026}");
        assert_eq!(start(wide, 2), " \u{2026}");
        assert_eq!(start(wide, 1), "\u{2026}");
        assert_eq!(start("a\u{4e16}b", 4), "a\u{4e16}_b");
        assert_eq!(start("a\u{4e16}b", 3), "a \u{2026}");
    }

    #[test]
    fn the_start_of_a_line_is_free_of_control_characters() {
        // What would clear the screen, change the colour, move the cursor,
        // ring the bell and set the title, were it printed as it is.
        let text = "a\x1b[2J\x1b[31mb\r\n\tc\u{9b}5D\x07d\x1b]0;title\x07\x7f\0";
        assert_eq!(start(text, 30), "a[2J[31mbc5Dd]0;title");
        assert_eq!(start(text, 4), "a[2\u{2026}");
        // They do not count toward what fits.
        assert_eq!(start("ab\x1b\x1b\x1b\x1bcd\x07\x07", 4), "abcd");

        let mut line = Line::new();
        let cells = line.start(text, 30);
        assert!(cells.iter().all(|cell| cell.fg == Color::Default));
        assert!(line.terminal.title().is_empty());
    }

    #[test]
    fn a_start_leaves_nothing_of_the_line_before() {
        let mut line = Line::new();
        line.start("a long line of text", 8);
        assert_eq!(text_of(line.start("xy", 8)), "xy");
        line.end("another long line of text", 12);
        assert_eq!(text_of(line.start("xyz", 2)), "x\u{2026}");
        assert_eq!(text_of(line.start("xyz", 40)), "xyz");
    }

    #[test]
    fn the_start_of_a_line_fits_a_row_of_any_width() {
        assert_eq!(start("\u{4e16}", 1), "\u{2026}");
        assert_eq!(start("abc", u16::MAX), "abc");
        let wide = "\u{4e16}".repeat(40_000);
        let row = start(&wide, u16::MAX);
        assert_eq!(row.chars().count(), usize::from(u16::MAX));
        assert!(row.ends_with("\u{4e16}_\u{2026}"));
    }

    #[test]
    fn text_starts_the_row_and_the_cursor_follows_it() {
        assert_eq!(end("/abc", 8), ("/abc    ".into(), 4));
        assert_eq!(end("", 3), ("   ".into(), 0));
    }

    #[test]
    fn the_cells_are_plain() {
        let mut line = Line::new();
        let (cells, _) = line.end("/abc", 8);
        for cell in cells {
            assert_eq!((cell.fg, cell.bg), (Color::Default, Color::Default));
            assert!(cell.attrs.is_empty());
        }
        for cell in line.start("a title that is cut", 8) {
            assert_eq!((cell.fg, cell.bg), (Color::Default, Color::Default));
            assert!(cell.attrs.is_empty());
        }
    }

    #[test]
    fn text_too_long_for_the_row_loses_its_start() {
        assert_eq!(end("abcd", 5), ("abcd ".into(), 4));
        assert_eq!(end("abcde", 5), ("bcde ".into(), 4));
        assert_eq!(end("abcdefghij", 5), ("ghij ".into(), 4));
        let long = "x".repeat(100_000) + "end";
        assert_eq!(end(&long, 6), ("xxend ".into(), 5));
    }

    #[test]
    fn a_double_width_character_takes_two_cells() {
        assert_eq!(end("a\u{4e16}b", 6), ("a\u{4e16}_b  ".into(), 4));
        // Six cells of text and the cursor, in a row of five and of four.
        let wide = "\u{4e16}\u{754c}\u{4e16}";
        assert_eq!(end(wide, 5), ("\u{754c}_\u{4e16}_ ".into(), 4));
        assert_eq!(end(wide, 4), ("_\u{4e16}_ ".into(), 3));
    }

    #[test]
    fn control_characters_are_left_out() {
        // What would clear the screen, change the colour, move the cursor,
        // ring the bell and set the title, were it printed as it is.
        let text = "a\x1b[2J\x1b[31mb\r\n\tc\u{9b}5D\x07d\x1b]0;title\x07\x7f\0";
        let (row, cursor) = end(text, 30);
        assert_eq!(row.trim_end(), "a[2J[31mbc5Dd]0;title");
        assert_eq!(usize::from(cursor), row.trim_end().len());

        let mut line = Line::new();
        let (cells, _) = line.end(text, 30);
        assert!(cells.iter().all(|cell| cell.fg == Color::Default));
        assert!(line.terminal.title().is_empty());
    }

    #[test]
    fn control_characters_do_not_count_toward_what_fits() {
        assert_eq!(end("ab\x1b\x1b\x1b\x1bcd\x07\x07", 5), ("abcd ".into(), 4));
    }

    #[test]
    fn a_line_leaves_nothing_of_the_line_before() {
        let mut line = Line::new();
        line.end("a long line of text", 8);
        let (cells, cursor) = line.end("/x", 8);
        assert_eq!((text_of(cells).as_str(), cursor), ("/x      ", 2));
        let (cells, cursor) = line.end("/x", 3);
        assert_eq!((text_of(cells).as_str(), cursor), ("/x ", 2));
        line.start("a title cut short", 5);
        let (cells, cursor) = line.end("/xyz", 40);
        assert_eq!((text_of(cells).trim_end(), cursor), ("/xyz", 4));
    }

    #[test]
    fn a_row_of_any_width_can_be_laid_out() {
        assert_eq!(end("abc", 1), (" ".into(), 0));
        assert_eq!(end("\u{4e16}", 1), (" ".into(), 0));
        assert_eq!(end("abc", 0), (String::new(), 0));
        let (row, cursor) = end("abc", u16::MAX);
        assert_eq!((row.trim_end(), cursor), ("abc", 3));
        let wide = "\u{4e16}".repeat(40_000);
        let (row, cursor) = end(&wide, u16::MAX);
        assert_eq!(cursor, u16::MAX - 1);
        assert!(row.ends_with("\u{4e16}_ "));
    }
}
