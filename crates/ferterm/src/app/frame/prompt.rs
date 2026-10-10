//! The prompt's line of text, as the cells that show it.

use ferterm_core::{Cell, Size, Terminal};

/// Lays a line of text out in cells.
///
/// How many cells a character takes is the core's knowledge. So the text is
/// printed in a terminal of one row that nothing else sees, and its cells are
/// read back.
pub struct PromptLine {
    /// One row, wide enough that what is printed in it never wraps.
    terminal: Terminal,
    /// What is printed in the terminal. Kept only to use its memory again.
    printed: String,
}

impl PromptLine {
    pub fn new() -> PromptLine {
        PromptLine {
            terminal: Terminal::with_scrollback(Size::new(1, 1), 0),
            printed: String::new(),
        }
    }

    /// Lays `text` out for a row of `width` cells. Returns the cells of that
    /// row and the column of the cursor in it, which is the cell after the
    /// last character.
    ///
    /// Text too long for the row loses its start, so that its end and the
    /// cursor stay in view. Control characters are left out, so that
    /// whatever `text` holds can only ever become characters in cells. A
    /// double-width character takes two cells; where the start of the row
    /// cuts one in half, the half left is blank.
    pub fn lay_out(&mut self, text: &str, width: u16) -> (&[Cell], u16) {
        // No more characters than the row has cells can show in it. With two
        // columns for each, since each may be double-width, and one more for
        // the cursor, the line cannot wrap.
        let limit = width.min(u16::MAX / 2);
        self.terminal.resize(Size::new(2 * limit + 1, 1));

        // A character without a width of its own counts here and then takes
        // no cell, so text full of those is cut shorter than it had to be.
        let shown = |c: &char| !c.is_control();
        let backwards = text.char_indices().rev().filter(|(_, c)| shown(c));
        let start = backwards.take(usize::from(limit)).last();
        let tail = start.map_or("", |(start, _)| &text[start..]);

        // Back to the first column and rid of the line before, then the text.
        self.printed.clear();
        self.printed.push_str("\r\x1b[2K");
        self.printed.extend(tail.chars().filter(shown));
        self.terminal.advance(self.printed.as_bytes());

        // The cursor is in the last column when the text does not fit before
        // it, and the row is the cells that end there.
        let cursor = self.terminal.cursor().col;
        let col = cursor.min(width.saturating_sub(1));
        let first = usize::from(cursor - col);
        let cells = &self.terminal.row(0)[first..][..usize::from(width)];
        (cells, col)
    }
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

    /// The row `text` makes at `width` cells, and the cursor's column.
    fn lay_out(text: &str, width: u16) -> (String, u16) {
        let mut line = PromptLine::new();
        let (cells, cursor) = line.lay_out(text, width);
        assert_eq!(cells.len(), usize::from(width));
        (text_of(cells), cursor)
    }

    #[test]
    fn text_starts_the_row_and_the_cursor_follows_it() {
        assert_eq!(lay_out("/abc", 8), ("/abc    ".into(), 4));
        assert_eq!(lay_out("", 3), ("   ".into(), 0));
    }

    #[test]
    fn the_cells_are_plain() {
        let mut line = PromptLine::new();
        let (cells, _) = line.lay_out("/abc", 8);
        for cell in cells {
            assert_eq!((cell.fg, cell.bg), (Color::Default, Color::Default));
            assert!(cell.attrs.is_empty());
        }
    }

    #[test]
    fn text_too_long_for_the_row_loses_its_start() {
        assert_eq!(lay_out("abcd", 5), ("abcd ".into(), 4));
        assert_eq!(lay_out("abcde", 5), ("bcde ".into(), 4));
        assert_eq!(lay_out("abcdefghij", 5), ("ghij ".into(), 4));
        let long = "x".repeat(100_000) + "end";
        assert_eq!(lay_out(&long, 6), ("xxend ".into(), 5));
    }

    #[test]
    fn a_double_width_character_takes_two_cells() {
        assert_eq!(lay_out("a\u{4e16}b", 6), ("a\u{4e16}_b  ".into(), 4));
        // Six cells of text and the cursor, in a row of five and of four.
        let wide = "\u{4e16}\u{754c}\u{4e16}";
        assert_eq!(lay_out(wide, 5), ("\u{754c}_\u{4e16}_ ".into(), 4));
        assert_eq!(lay_out(wide, 4), ("_\u{4e16}_ ".into(), 3));
    }

    #[test]
    fn control_characters_are_left_out() {
        // What would clear the screen, change the colour, move the cursor,
        // ring the bell and set the title, were it printed as it is.
        let text = "a\x1b[2J\x1b[31mb\r\n\tc\u{9b}5D\x07d\x1b]0;title\x07\x7f\0";
        let (row, cursor) = lay_out(text, 30);
        assert_eq!(row.trim_end(), "a[2J[31mbc5Dd]0;title");
        assert_eq!(usize::from(cursor), row.trim_end().len());

        let mut line = PromptLine::new();
        let (cells, _) = line.lay_out(text, 30);
        assert!(cells.iter().all(|cell| cell.fg == Color::Default));
        assert!(line.terminal.title().is_empty());
    }

    #[test]
    fn control_characters_do_not_count_toward_what_fits() {
        assert_eq!(
            lay_out("ab\x1b\x1b\x1b\x1bcd\x07\x07", 5),
            ("abcd ".into(), 4)
        );
    }

    #[test]
    fn a_line_leaves_nothing_of_the_line_before() {
        let mut line = PromptLine::new();
        line.lay_out("a long line of text", 8);
        let (cells, cursor) = line.lay_out("/x", 8);
        assert_eq!((text_of(cells).as_str(), cursor), ("/x      ", 2));
        let (cells, cursor) = line.lay_out("/x", 3);
        assert_eq!((text_of(cells).as_str(), cursor), ("/x ", 2));
        let (cells, cursor) = line.lay_out("/xyz", 40);
        assert_eq!((text_of(cells).trim_end(), cursor), ("/xyz", 4));
    }

    #[test]
    fn a_row_of_any_width_can_be_laid_out() {
        assert_eq!(lay_out("abc", 1), (" ".into(), 0));
        assert_eq!(lay_out("\u{4e16}", 1), (" ".into(), 0));
        assert_eq!(lay_out("abc", 0), (String::new(), 0));
        let (row, cursor) = lay_out("abc", u16::MAX);
        assert_eq!((row.trim_end(), cursor), ("abc", 3));
        let wide = "\u{4e16}".repeat(40_000);
        let (row, cursor) = lay_out(&wide, u16::MAX);
        assert_eq!(cursor, u16::MAX - 1);
        assert!(row.ends_with("\u{4e16}_ "));
    }
}
