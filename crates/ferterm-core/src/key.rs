//! Key presses, independent of any windowing library.

use bitflags::bitflags;

/// A key on the keyboard.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Key {
    /// A key that produces a character. Holds the character as typed, so Shift
    /// is already applied: Shift+a is `Char('A')`. `Mods` still reports
    /// `SHIFT` when it is held.
    Char(char),
    Enter,
    Tab,
    Backspace,
    Escape,
    Up,
    Down,
    Left,
    Right,
    Home,
    End,
    PageUp,
    PageDown,
    Insert,
    Delete,
    /// A function key, numbered from 1: `F(1)` is F1.
    F(u8),
}

bitflags! {
    /// The modifier keys held during a key press.
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
    pub struct Mods: u8 {
        const SHIFT = 1 << 0;
        const CTRL = 1 << 1;
        const ALT = 1 << 2;
        /// The Windows key, or Command on macOS.
        const SUPER = 1 << 3;
    }
}
