//! Tests of the terminal through its public interface: feed bytes, check the
//! grid.

mod bell;
mod damage;
mod editing;
mod erase;
mod history;
mod input;
mod lines;
mod modes;
mod mouse;
mod movement;
mod printing;
mod progress;
mod replies;
mod resize;
mod robustness;
mod screens;
mod scrolling;
mod search;
mod sgr;
mod text;
mod working_directory;

use crate::{Attrs, Cell, Damage, Point, Size, Span, Terminal};

fn term(cols: u16, rows: u16) -> Terminal {
    Terminal::new(Size::new(cols, rows))
}

/// A terminal of the given size that has received `input`.
fn fed(cols: u16, rows: u16, input: &str) -> Terminal {
    let mut term = term(cols, rows);
    term.advance(input.as_bytes());
    term
}

/// The text in `cells`, without trailing blanks. A double-width character
/// appears once.
fn text_in(cells: &[Cell]) -> String {
    let text: String = cells
        .iter()
        .filter(|cell| !cell.attrs.contains(Attrs::WIDE_SPACER))
        .map(|cell| cell.ch)
        .collect();
    text.trim_end().to_string()
}

/// The text on a viewport row, as `text_in` gives it.
fn line(term: &Terminal, row: u16) -> String {
    text_in(term.row(row))
}

/// Checks that the viewport lies within the lines held and that its rows
/// read the same by row as by line number.
fn assert_rows_are_lines(term: &Terminal) {
    let (top, held) = (term.viewport_top(), term.lines());
    let bottom = top + u64::from(term.size().rows);
    assert!(held.start <= top && bottom <= held.end, "{top} in {held:?}");
    for row in 0..term.size().rows {
        let line = top + u64::from(row);
        assert_eq!(term.line(line), term.row(row), "row {row}");
        assert_eq!(term.line_wrapped(line), term.row_wrapped(row), "row {row}");
    }
}

/// The text of every viewport row, top to bottom.
fn lines(term: &Terminal) -> Vec<String> {
    (0..term.size().rows).map(|row| line(term, row)).collect()
}

/// The cursor's column and row.
fn at(term: &Terminal) -> (u16, u16) {
    let cursor = term.cursor();
    (cursor.col, cursor.row)
}
