//! The terminal state machine.

mod row;
mod screen;
mod scrollback;

use crate::{Cell, Key, Mods, Size};

/// How the cursor is drawn.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum CursorShape {
    #[default]
    Block,
    Underline,
    Bar,
}

/// Where the cursor is within the viewport and how to draw it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cursor {
    pub col: u16,
    pub row: u16,
    /// False when the shell hid the cursor, or when the viewport is scrolled
    /// into history and the cursor's row is off screen.
    pub visible: bool,
    pub shape: CursorShape,
}

/// The viewport rows that changed since damage was last taken.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Damage {}

impl Damage {
    /// True when nothing needs redrawing.
    pub fn is_empty(&self) -> bool {
        todo!()
    }

    /// The changed rows, top to bottom, each at most once.
    pub fn rows(&self) -> impl Iterator<Item = u16> + '_ {
        std::iter::empty()
    }
}

/// One terminal screen with its scrollback.
///
/// Feed it the bytes the child process writes; read back rows of cells. It
/// performs no I/O. Bytes that the terminal itself must send to the child, such
/// as the answer to a cursor-position query, are queued until `take_replies`.
pub struct Terminal {}

impl Terminal {
    /// A blank terminal of the given size with the default scrollback limit.
    pub fn new(size: Size) -> Self {
        todo!()
    }

    /// Applies output from the child process. Never fails: malformed or
    /// unsupported sequences are ignored. A sequence may be split across calls
    /// at any byte.
    pub fn advance(&mut self, bytes: &[u8]) {
        todo!()
    }

    /// Changes the grid size, keeping as much content as fits.
    pub fn resize(&mut self, size: Size) {
        todo!()
    }

    pub fn size(&self) -> Size {
        todo!()
    }

    /// The cells of viewport row `row`, where 0 is the top row currently
    /// shown. Always exactly `size().cols` long.
    pub fn row(&self, row: u16) -> &[Cell] {
        todo!()
    }

    pub fn cursor(&self) -> Cursor {
        todo!()
    }

    /// Returns the rows changed since the previous call and clears the record.
    pub fn take_damage(&mut self) -> Damage {
        todo!()
    }

    /// Returns the bytes queued for the child process and clears the queue.
    pub fn take_replies(&mut self) -> Vec<u8> {
        todo!()
    }

    /// The bytes a key press sends to the child process. Depends on the modes
    /// the child has set, such as application cursor keys. Empty when the key
    /// sends nothing.
    pub fn encode_key(&self, key: Key, mods: Mods) -> Vec<u8> {
        todo!()
    }

    /// The bytes that pasting `text` sends to the child process, wrapped in
    /// bracketed-paste markers when the child asked for them.
    pub fn encode_paste(&self, text: &str) -> Vec<u8> {
        todo!()
    }

    /// The window title set by the child process; empty if it never set one.
    pub fn title(&self) -> &str {
        todo!()
    }

    /// Moves the viewport through scrollback. Positive `lines` moves back into
    /// history, negative moves toward the live screen. Clamped at both ends.
    pub fn scroll_viewport(&mut self, lines: i32) {
        todo!()
    }

    /// Returns the viewport to the live screen.
    pub fn scroll_to_bottom(&mut self) {
        todo!()
    }
}
