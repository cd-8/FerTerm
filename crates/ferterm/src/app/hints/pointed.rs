//! The address that a cell is part of: what a click with Ctrl held opens.
//!
//! This reads the line of text that the cell is on, as hint mode does, and
//! no more than that: the rows that it wrapped over, a screenful past the
//! cell at the most. So it is cheap enough to ask for every time the
//! pointer comes to another cell.

use ferterm_core::{Point, Span, Terminal};

use super::{Kind, Line, scan};
use crate::open;

/// An address that is shown on the screen, and that the system is asked to
/// open.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Address {
    /// The cells it is shown in, which may be on several rows.
    pub span: Span,
    /// What is handed to the system: the address with its scheme, which is
    /// `https://` where the screen shows none.
    pub target: String,
}

/// The address of the web that `at` is a cell of, if it is part of one that
/// [`open::url`] opens: one that starts with `http://` or `https://`, or
/// that is written without a scheme and gets `https://`.
///
/// The text is read as hint mode reads it: a character that does not show
/// is a blank, and what an address wraps over is read as one line. Where
/// the line goes on past what is read of it, an address that touches that
/// end is not found, as it may not be whole.
pub fn address_at(terminal: &Terminal, at: Point) -> Option<Address> {
    let held = terminal.lines();
    if !held.contains(&at.line) {
        return None;
    }
    let rows = u64::from(terminal.size().rows);
    let reach = at.line.saturating_sub(rows).max(held.start)
        ..at.line.saturating_add(rows).saturating_add(1).min(held.end);
    let mut first = at.line;
    while first > reach.start && terminal.line_wrapped(first - 1) {
        first -= 1;
    }
    let mut last = at.line;
    while last + 1 < reach.end && terminal.line_wrapped(last) {
        last += 1;
    }
    let cut_start = first > held.start && terminal.line_wrapped(first - 1);
    let cut_end = last + 1 < held.end && terminal.line_wrapped(last);

    let mut line = Line::default();
    line.read(terminal, first, last);
    let whole = line.whole(cut_start, cut_end);
    let mut found = Vec::new();
    scan::scan(&line.chars, &mut found);
    found.into_iter().find_map(|found| {
        if found.kind != Kind::Url || found.chars.start < whole.start || found.chars.end > whole.end
        {
            return None;
        }
        let cells = &line.cells[found.chars.clone()];
        let span = Span {
            start: cells.first()?.start,
            end: cells.last()?.end,
        };
        if at < span.start || at > span.end {
            return None;
        }
        let chars = &line.chars[found.chars.start..][..found.target];
        let address: String = chars.iter().collect();
        let target = if found.bare {
            format!("https://{address}")
        } else {
            address
        };
        open::takes(&target).then_some(Address { span, target })
    })
}

#[cfg(test)]
mod tests {
    use ferterm_core::Size;

    use super::*;

    fn terminal(cols: u16, rows: u16, output: &str) -> Terminal {
        let mut terminal = Terminal::new(Size::new(cols, rows));
        terminal.advance(output.as_bytes());
        terminal
    }

    fn at(line: u64, col: u16) -> Point {
        Point::new(line, col)
    }

    fn address(terminal: &Terminal, line: u64, col: u16) -> Option<(Span, String)> {
        address_at(terminal, at(line, col)).map(|found| (found.span, found.target))
    }

    fn span(start: (u64, u16), end: (u64, u16)) -> Span {
        Span {
            start: at(start.0, start.1),
            end: at(end.0, end.1),
        }
    }

    #[test]
    fn a_cell_of_an_address_gives_the_address_and_the_cells_it_is_in() {
        let terminal = terminal(60, 3, "see https://example.com/a?b=1 for more");
        let expected = (
            span((0, 4), (0, 28)),
            "https://example.com/a?b=1".to_owned(),
        );
        for col in [4, 5, 12, 28] {
            assert_eq!(address(&terminal, 0, col), Some(expected.clone()), "{col}");
        }
        for col in [0, 3, 29, 30, 50] {
            assert_eq!(address(&terminal, 0, col), None, "{col}");
        }
    }

    #[test]
    fn an_address_without_a_scheme_is_opened_as_a_secure_one() {
        let terminal = terminal(60, 3, "try www.example.com now");
        assert_eq!(
            address(&terminal, 0, 8),
            Some((span((0, 4), (0, 18)), "https://www.example.com".to_owned()))
        );
    }

    #[test]
    fn an_address_that_wraps_over_rows_is_found_from_any_of_them() {
        let terminal = terminal(12, 4, "go https://example.com/long/path ok");
        let found = address(&terminal, 1, 3);
        assert_eq!(
            found.as_ref().map(|(_, target)| target.as_str()),
            Some("https://example.com/long/path")
        );
        assert_eq!(address(&terminal, 0, 5), found);
        assert_eq!(address(&terminal, 2, 5), found);
        assert_eq!(address(&terminal, 0, 1), None);
    }

    #[test]
    fn only_what_the_system_is_allowed_to_open_is_an_address() {
        let terminal = terminal(
            60,
            4,
            "file:///c/windows ftp://example.com/x src/main.rs:3:4",
        );
        for col in [2, 20, 40] {
            assert_eq!(address(&terminal, 0, col), None, "{col}");
        }
    }

    #[test]
    fn a_line_that_is_not_held_has_no_address() {
        let terminal = terminal(60, 3, "https://example.com");
        assert_eq!(address(&terminal, 7, 2), None);
        assert!(address(&terminal, 0, 2).is_some());
    }

    #[test]
    fn a_character_that_does_not_show_ends_what_is_before_it() {
        // Hidden text, as a shell can print, is not part of an address.
        let terminal = terminal(60, 3, "https://example.com/\x1b[8mevil\x1b[0m end");
        assert_eq!(
            address(&terminal, 0, 3),
            Some((span((0, 0), (0, 19)), "https://example.com/".to_owned()))
        );
        assert_eq!(address(&terminal, 0, 22), None);
    }
}
