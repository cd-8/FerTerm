//! A line within reach, read the same way wherever it is kept: on a page as
//! a row of cells, or packed in history.

use std::borrow::Cow;
use std::ops::Range;

use super::packed;
use super::row::{self, Row};
use crate::Cell;

/// One of the lines that a screen holds.
#[derive(Clone, Copy)]
pub(super) enum Line<'a> {
    Row(&'a Row),
    Packed(packed::Line<'a>),
}

impl<'a> Line<'a> {
    /// True when the line was too long for its row and continues on the
    /// next one, as opposed to ending with a line break.
    pub fn wrapped(&self) -> bool {
        match self {
            Line::Row(row) => row.wrapped(),
            Line::Packed(line) => line.wrapped(),
        }
    }

    /// The cells of the line, as many as the screen has columns. Those of a
    /// row are lent. A packed line has none to lend, so they are made for
    /// the caller to keep.
    pub fn cells(&self) -> Cow<'a, [Cell]> {
        match self {
            Line::Row(row) => Cow::Borrowed(row.cells()),
            Line::Packed(line) => {
                let mut row = Row::default();
                line.unpack(&mut row);
                Cow::Owned(row.into_cells())
            }
        }
    }

    /// The characters of the line's text that have a cell in `cols`, as
    /// `Row::chars` describes them.
    pub fn chars(&self, cols: Range<usize>) -> Chars<'a> {
        match self {
            Line::Row(row) => Chars::Row(row.chars(cols)),
            Line::Packed(line) => Chars::Packed(line.chars(cols)),
        }
    }
}

/// The characters in part of a line, left to right, each with the columns of
/// the cells it takes up: two for a double-width character.
#[derive(Clone)]
pub(super) enum Chars<'a> {
    Row(row::Chars<'a>),
    Packed(packed::Chars<'a>),
}

impl Chars<'_> {
    /// Passes over the characters before the first one that `wanted`
    /// accepts, which is then the next one read. Passes over them all when
    /// it accepts none.
    pub fn skip_until(&mut self, wanted: impl Fn(char) -> bool) {
        match self {
            Chars::Row(chars) => chars.skip_until(wanted),
            Chars::Packed(chars) => chars.skip_until(wanted),
        }
    }
}

impl Iterator for Chars<'_> {
    type Item = (char, Range<usize>);

    fn next(&mut self) -> Option<Self::Item> {
        match self {
            Chars::Row(chars) => chars.next(),
            Chars::Packed(chars) => chars.next(),
        }
    }
}
