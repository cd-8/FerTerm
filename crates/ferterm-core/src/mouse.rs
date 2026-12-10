//! Mouse events, independent of any windowing library, and what a child
//! process can ask to be told of them.

use crate::Mods;

/// A mouse button that a program can be told about.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MouseButton {
    Left,
    Middle,
    Right,
}

/// What the mouse did.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MouseKind {
    /// A button went down.
    Press(MouseButton),
    /// A button came up.
    Release(MouseButton),
    /// The pointer moved to another cell, with the button that is held down,
    /// if one is. The caller sends one for each cell the pointer comes to,
    /// not for each step it takes within a cell.
    Motion(Option<MouseButton>),
    /// The wheel turned one notch away from the user.
    WheelUp,
    /// The wheel turned one notch toward the user.
    WheelDown,
    /// The wheel was tilted to the left.
    WheelLeft,
    /// The wheel was tilted to the right.
    WheelRight,
}

/// Something the mouse did, and where, to be sent to a child that asked to
/// be told. See `Terminal::encode_mouse`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct MouseEvent {
    pub kind: MouseKind,
    /// The column of the cell the pointer is over, counted from 0 at the left
    /// of the screen.
    pub col: u16,
    /// The row of the cell the pointer is over, counted from 0 at the top of
    /// the screen.
    pub row: u16,
    /// The modifier keys held.
    pub mods: Mods,
}

/// Which mouse events the child has asked to be told of. Each level also
/// reports what the one before it does, so levels can be compared: a program
/// that asks for more than one gets the largest.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum MouseReporting {
    /// None: the mouse belongs to the terminal.
    #[default]
    Off,
    /// Button presses, and nothing else, not even which modifier keys are
    /// held. Mode 9, the oldest.
    Presses,
    /// Button presses and releases, and the wheel. Mode 1000.
    Clicks,
    /// As `Clicks`, and the pointer moving while a button is held. Mode
    /// 1002.
    Drags,
    /// As `Drags`, and the pointer moving with no button held. Mode 1003.
    Motion,
}
