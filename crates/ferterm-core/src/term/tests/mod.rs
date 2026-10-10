//! Tests of the terminal through its public interface: feed bytes, check the
//! grid.

mod damage;
mod editing;
mod erase;
mod history;
mod input;
mod modes;
mod movement;
mod printing;
mod replies;
mod resize;
mod robustness;
mod screens;
mod scrolling;
mod sgr;

use crate::{Attrs, Damage, Size, Terminal};

fn term(cols: u16, rows: u16) -> Terminal {
    Terminal::new(Size::new(cols, rows))
}

/// A terminal of the given size that has received `input`.
fn fed(cols: u16, rows: u16, input: &str) -> Terminal {
    let mut term = term(cols, rows);
    term.advance(input.as_bytes());
    term
}

/// The text on a viewport row, without trailing blanks. A double-width
/// character appears once.
fn line(term: &Terminal, row: u16) -> String {
    let text: String = term
        .row(row)
        .iter()
        .filter(|cell| !cell.attrs.contains(Attrs::WIDE_SPACER))
        .map(|cell| cell.ch)
        .collect();
    text.trim_end().to_string()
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
