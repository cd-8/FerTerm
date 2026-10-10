//! Splits and tabs: which panes exist, in which tab, and which cells of the
//! window's grid each one takes.
//!
//! Nothing here needs a shell, a terminal or a window. Panes are only named,
//! by the [`PaneId`]s that whoever spawns them hands out.
//!
//! Its parts, by what each one knows:
//!
//! - `splits`: the panes of one tab, the splits that arrange them, and the
//!   cells that gives each pane in a grid.

mod splits;

use super::area::Area;
use super::pane::PaneId;
use crate::command::Axis;

/// Where the panes of a tab go in a grid, and the lines between them.
///
/// The areas of the panes and of the separators tile the grid: every cell of
/// it is in exactly one of them. This is how the cells are shared out:
///
/// - A split gives one row or one column of cells to its separator, as vim
///   and tmux do, and divides the rest between its two sides in half. Of an
///   odd number, the side above or on the left gets the one more.
/// - Where that would leave a side too small for every pane in it to have a
///   cell, and the other side can spare some, the line moves by as much as
///   it takes. So every pane has a cell whenever the grid has room for that.
/// - Where the grid has no room for that, panes are left out. Room is given
///   from the top left: the side of a split above or on the left is fitted
///   first, and the other side gets what is over. If that is not a cell or
///   more next to a separator, the other side is left out and the first side
///   takes it all.
///
/// A layout follows from the panes, their splits and the size of the grid
/// and from nothing else: the same three always give the same layout, and a
/// grid that grows and shrinks back gives back the layout it had.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Layout {
    /// The panes that have room, each with the cells it takes, which are
    /// never none: a pane without room is not listed. A split's side above
    /// or on the left comes before its other side.
    pub panes: Vec<(PaneId, Area)>,
    /// The lines between panes. A split whose second side is left out has
    /// none.
    pub separators: Vec<Separator>,
}

impl Layout {
    /// The cells `pane` takes, or `None` if it takes none: it is not one of
    /// the panes laid out, or the grid has no room for it.
    pub fn area(&self, pane: PaneId) -> Option<Area> {
        let placed = self.panes.iter().find(|(placed, _)| *placed == pane);
        placed.map(|&(_, area)| area)
    }
}

/// The cells between the two sides of a split, where a line is to be drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Separator {
    /// One row of cells if `axis` is horizontal, one column if it is
    /// vertical, as long as the two sides it is between.
    pub area: Area,
    /// The way the line runs, which is the axis of the split.
    pub axis: Axis,
}

/// What the tests of this module and of its parts start from.
#[cfg(test)]
mod testing {
    use ferterm_core::Size;

    use super::*;
    use crate::command::Direction;

    /// Draws `layout` as text, a string for each row of `grid`. A cell of a
    /// pane shows the pane's number, in base 36 to keep it to one character,
    /// and a cell of a separator shows `|` or `-`.
    ///
    /// Fails the test unless the layout tiles the grid with areas that have
    /// cells, lists no pane twice, and has separators one cell thick.
    pub fn picture(layout: &Layout, grid: Size) -> Vec<String> {
        let mut cells = vec![vec![None; usize::from(grid.cols)]; usize::from(grid.rows)];
        let mut paint = |area: Area, mark: char| {
            assert!(area.cols > 0 && area.rows > 0, "{area:?} has no cells");
            let (left, top) = (usize::from(area.col), usize::from(area.row));
            for row in top..top + usize::from(area.rows) {
                for col in left..left + usize::from(area.cols) {
                    let cell = cells.get_mut(row).and_then(|cells| cells.get_mut(col));
                    let cell = cell.unwrap_or_else(|| panic!("{area:?} leaves {grid:?}"));
                    let taken = cell.replace(mark);
                    assert_eq!(taken, None, "column {col} of row {row} is taken twice");
                }
            }
        };
        for (index, &(pane, area)) in layout.panes.iter().enumerate() {
            let earlier = &layout.panes[..index];
            assert!(
                earlier.iter().all(|&(other, _)| other != pane),
                "{pane:?} is listed twice"
            );
            paint(area, char::from_digit(pane.0 % 36, 36).unwrap());
        }
        for separator in &layout.separators {
            let (thickness, mark) = match separator.axis {
                Axis::Horizontal => (separator.area.rows, '-'),
                Axis::Vertical => (separator.area.cols, '|'),
            };
            assert_eq!(thickness, 1, "{separator:?}");
            paint(separator.area, mark);
        }
        let mark = |cell: Option<char>| cell.expect("a cell is left over");
        let text = |row: Vec<Option<char>>| row.into_iter().map(mark).collect();
        cells.into_iter().map(text).collect()
    }

    /// The pane that `layout` shows next to `pane` in `direction`, level
    /// with its top left corner: the one with the cell that is past the
    /// separator there. `None` if that is past the edge of the grid, if the
    /// cell is a separator's, or if `pane` is not shown.
    pub fn beside(layout: &Layout, pane: PaneId, direction: Direction) -> Option<PaneId> {
        let from = layout.area(pane)?;
        let (left, top) = (i32::from(from.col), i32::from(from.row));
        let (col, row) = match direction {
            Direction::Left => (left - 2, top),
            Direction::Up => (left, top - 2),
            Direction::Right => (left + i32::from(from.cols) + 1, top),
            Direction::Down => (left, top + i32::from(from.rows) + 1),
        };
        let shown = layout.panes.iter().find(|(_, area)| {
            let cols = i32::from(area.col)..i32::from(area.col) + i32::from(area.cols);
            let rows = i32::from(area.row)..i32::from(area.row) + i32::from(area.rows);
            cols.contains(&col) && rows.contains(&row)
        });
        shown.map(|&(pane, _)| pane)
    }

    /// Numbers that look random and are the same every time.
    pub struct Dice(pub u64);

    impl Dice {
        /// A number from 0 to `sides - 1`.
        pub fn roll(&mut self, sides: u64) -> u64 {
            self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1);
            (self.0 >> 33) % sides
        }

        /// One of `choices`.
        pub fn pick<T: Copy>(&mut self, choices: &[T]) -> T {
            choices[self.roll(choices.len() as u64) as usize]
        }
    }
}
