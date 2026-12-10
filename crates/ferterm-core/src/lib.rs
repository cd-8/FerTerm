//! Terminal emulation with no I/O: bytes from the child process go in, a grid of
//! cells comes out.
//!
//! Nothing in this crate touches the OS, a window or a font, and nothing in it
//! calls outward. It is deterministic: a recorded byte stream always produces the
//! same grid, which is how it is tested.

mod cell;
mod key;
mod mouse;
mod size;
mod term;

pub use cell::{Attrs, Cell, Color};
pub use key::{Key, Mods};
pub use mouse::{MouseButton, MouseEvent, MouseKind, MouseReporting};
pub use size::Size;
pub use term::{Cursor, CursorShape, Damage, Point, Progress, ProgressState, Span, Terminal};
