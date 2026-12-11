//! What the mouse does in the panes, worked out without a window or a
//! shell.
//!
//! The window turns what the pointer does into [`Event`]s, in the cells of
//! the grid, and the session acts on them. What the session needs to know
//! that is neither of those is here, in parts that know nothing of each
//! other:
//!
//! - `selection`: the text that a press, a drag and the clicks that follow
//!   each other mark, by characters, by words or by lines.
//! - `wheel`: how the turns of a wheel, a whole notch or a part of one,
//!   become steps.
//! - `program`: whether a press, a motion or the wheel is for the program in
//!   a pane or for FerTerm, by what the program has asked for.
//!
//! A terminal never hears of the mouse unless its program asked to: that
//! is for the session to see to, with what `program` says. Whatever it does
//! not hand on is FerTerm's, which is to select, to scroll, to paste, to
//! open an address and to move the lines between the panes.

mod program;
mod selection;
mod wheel;

pub use self::program::{WheelUse, owns, reports_motion, wheel_use};
pub use self::selection::{Marking, Unit};
pub use self::wheel::Wheel;

use ferterm_core::MouseKind;

/// A cell of the grid that the panes share, as a pointer is over it: its
/// column and row, counted from 0 at the top-left cell of the grid.
///
/// A pointer that is held down and dragged out of the window is over cells
/// that are not on the grid, which have a column or row below 0 or past
/// the last one. It is where the pointer is that matters then, and so
/// the cell is not made to fit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Place {
    pub col: i32,
    pub row: i32,
}

impl Place {
    pub const fn new(col: i32, row: i32) -> Place {
        Place { col, row }
    }
}

/// What the mouse did in the panes, and where.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Event {
    pub kind: MouseKind,
    /// The cell the pointer is over.
    pub at: Place,
    /// For a press, how many presses of the button there have been in a
    /// row, close to each other in time and in place: 1, 2 or 3, and then
    /// 1 again. 1 for anything else.
    pub clicks: u8,
}

/// The shape that the pointer should have over the panes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PointerShape {
    /// Over a pane whose program has the mouse: its own to say, so the
    /// plain arrow.
    Arrow,
    /// Over text, which a press selects.
    Text,
    /// Over an address that a click with Ctrl held opens.
    Link,
    /// Over a line between panes that has panes on its left and right, which a
    /// drag moves sideways.
    ResizeAcross,
    /// Over a line between panes that has panes above and below it, which a
    /// drag moves up and down.
    ResizeDown,
}
