//! A rectangle of cells.

use ferterm_core::Size;

/// A rectangle of cells within the window's grid, such as the part of it a
/// pane takes up. Columns and rows are counted from 0 at the top left of the
/// grid.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Area {
    /// The leftmost column.
    pub col: u16,
    /// The top row.
    pub row: u16,
    pub cols: u16,
    pub rows: u16,
}

impl Area {
    pub const fn new(col: u16, row: u16, cols: u16, rows: u16) -> Self {
        Self {
            col,
            row,
            cols,
            rows,
        }
    }

    /// The whole of a grid of `size` cells.
    pub const fn of(size: Size) -> Self {
        Self::new(0, 0, size.cols, size.rows)
    }

    /// How many cells it is across and down.
    pub const fn size(&self) -> Size {
        Size::new(self.cols, self.rows)
    }
}
