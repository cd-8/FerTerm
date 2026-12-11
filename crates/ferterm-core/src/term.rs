//! The terminal state machine.
//!
//! `Terminal` is the only way in. Behind it, each submodule keeps one kind of
//! knowledge to itself:
//!
//! - `dispatch`: which bytes ask for which control function. The only user of
//!   the `vte` crate.
//! - `emulator`: what each control function does.
//! - `screen`: where lines live and which are on show: the two pages,
//!   scrollback, the viewport, damage.
//! - `row`: a line of cells, and how double-width characters stay whole.
//! - `scrollback`: the bounded history.
//! - `packed`: how a line of cells is kept small once it is in history.
//! - `line`: a line read the same way whether it is a row or packed.
//! - `sgr`, `charset`, `tabs`: the pen, the character sets, the tab stops.
//! - `input`: what keys and pastes send to the child.
//! - `mouse`: which mouse events the child asked to be told of, and what
//!   telling it of one sends.
//! - `osc`: what the text of the commands that report a working directory and
//!   progress says.
//! - `text`: the text that the lines hold, read across lines.

mod charset;
mod dispatch;
mod emulator;
mod input;
mod line;
mod mouse;
mod osc;
mod packed;
mod row;
mod screen;
mod scrollback;
mod sgr;
mod tabs;
mod text;

#[cfg(test)]
mod tests;

use std::borrow::Cow;
use std::mem;
use std::ops::Range;

use self::dispatch::Interpreter;
use self::emulator::Emulator;
use crate::{Cell, Key, Mods, MouseEvent, MouseReporting, Size};

/// How many lines of scrollback a terminal keeps unless told otherwise.
const DEFAULT_SCROLLBACK: usize = 10_000;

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
    /// Always less than `size().cols`.
    pub col: u16,
    /// Always less than `size().rows`, also when the cursor is not visible.
    pub row: u16,
    /// False when the shell hid the cursor, or when the viewport is scrolled
    /// into history and the cursor's row is off screen.
    pub visible: bool,
    pub shape: CursorShape,
    /// True when the cursor is to blink: the shell asked for a blinking shape,
    /// or for the default, which blinks. A terminal that was not asked starts
    /// with it true. The shape is the same either way.
    pub blinking: bool,
}

/// How far along the work of the program that is running is, as it told the
/// terminal.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Progress {
    pub state: ProgressState,
    /// From 0 to 100. With `Indeterminate` it means nothing and is not to be
    /// shown: it is the last percent reported, or 0.
    pub percent: u8,
}

/// What the work that `Progress` is about is doing.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ProgressState {
    /// Going on, as far as `percent` says.
    Normal,
    /// Failed, as far along as `percent` says.
    Error,
    /// Going on, with no telling how far it has to go.
    Indeterminate,
    /// Stopped, as far along as `percent` says, to go on when something is
    /// done.
    Paused,
}

/// A cell that stays the same cell while output arrives and the viewport
/// moves: a column of a numbered line. `Terminal::lines` tells how long a
/// line's number stays good.
///
/// Points are ordered the way text is read: by line, then by column.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Point {
    pub line: u64,
    pub col: u16,
}

impl Point {
    pub const fn new(line: u64, col: u16) -> Self {
        Self { line, col }
    }
}

/// A run of cells from `start` to `end`, both included, in the order text is
/// read: from `start` to the end of its line, the lines between, and the
/// line of `end` up to it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Span {
    pub start: Point,
    pub end: Point,
}

/// The viewport rows that changed since damage was last taken.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Damage {
    /// In increasing order, without repeats.
    rows: Vec<u16>,
}

impl Damage {
    /// True when nothing needs redrawing.
    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }

    /// The changed rows, top to bottom, each at most once.
    pub fn rows(&self) -> impl Iterator<Item = u16> + '_ {
        self.rows.iter().copied()
    }
}

/// One terminal screen with its scrollback.
///
/// Feed it the bytes the child process writes; read back rows of cells. It
/// performs no I/O. Bytes that the terminal itself must send to the child, such
/// as the answer to a cursor-position query, are queued until `take_replies`.
///
/// The viewport is the part that is shown: `size().rows` rows, normally the
/// live screen. `scroll_viewport` moves it back over scrollback. While it is
/// scrolled back it stays on the lines it shows as new output arrives, until
/// those lines fall off the far end of scrollback. Scrollback belongs to the
/// main screen: while the child uses the alternate screen, as full-screen
/// programs do, the viewport stays on the live screen.
///
/// Every line held also has a number that does not depend on where the
/// viewport is and that it keeps while output arrives: see `lines`. A place
/// to come back to later, such as the end of a selection, is a `Point` on a
/// numbered line.
pub struct Terminal {
    interpreter: Interpreter,
    emulator: Emulator,
    /// The cursor as of the last `take_damage`.
    drawn_cursor: Cursor,
}

impl Terminal {
    /// A blank terminal of the given size with the default scrollback limit
    /// of 10,000 lines. A size of zero columns or rows is treated as one.
    pub fn new(size: Size) -> Self {
        Self::with_scrollback(size, DEFAULT_SCROLLBACK)
    }

    /// A blank terminal of the given size that keeps at most `lines` lines of
    /// scrollback. With zero, nothing that scrolls off the screen is kept.
    pub fn with_scrollback(size: Size, lines: usize) -> Self {
        let emulator = Emulator::new(size, lines);
        Self {
            interpreter: Interpreter::new(),
            drawn_cursor: emulator.cursor(),
            emulator,
        }
    }

    /// Applies output from the child process. Never fails: malformed or
    /// unsupported sequences are ignored. A sequence may be split across calls
    /// at any byte.
    pub fn advance(&mut self, bytes: &[u8]) {
        self.interpreter.advance(&mut self.emulator, bytes);
    }

    /// Changes the grid size, keeping as much content as fits. A size of zero
    /// columns or rows is treated as one.
    ///
    /// Lines are not rewrapped. Narrowing cuts every line off at the new
    /// width, in scrollback too, and what is cut off does not come back.
    /// Removing rows drops the rows below the cursor first and then moves
    /// lines from the top into scrollback, so the cursor's row stays on
    /// screen. Adding rows brings lines back from scrollback, and adds blank
    /// rows at the bottom once scrollback is empty. The alternate screen has
    /// no scrollback: lines that leave its top are gone.
    pub fn resize(&mut self, size: Size) {
        self.emulator.resize(size);
    }

    /// The grid size. Never zero in either dimension.
    pub fn size(&self) -> Size {
        self.emulator.size()
    }

    /// The cells of viewport row `row`, where 0 is the top row currently
    /// shown. Always exactly `size().cols` long. A row below the viewport
    /// reads as blank.
    pub fn row(&self, row: u16) -> &[Cell] {
        self.emulator.screen().visible_row(row.into())
    }

    /// True when the line on viewport row `row` was too long for the row and
    /// continues on the row below, rather than ending with a line break. Text
    /// copied from two such rows belongs together without a newline between.
    pub fn row_wrapped(&self, row: u16) -> bool {
        self.emulator.screen().visible_row_wrapped(row.into())
    }

    /// The numbers of the lines held: scrollback, oldest first, then the
    /// rows of the live screen. Never empty.
    ///
    /// A line keeps its number for as long as it is held, whatever output
    /// arrives and wherever the viewport is, so a number can be kept to come
    /// back to the same line. Lines leave from the front, when scrollback is
    /// full or is cleared, and their numbers are never used again: a number
    /// below `lines().start` is that of a line that is gone. Only a screen
    /// made shorter loses lines at the end, the rows below the cursor, and
    /// the rows that are added there later take their numbers.
    ///
    /// A line in scrollback no longer changes, unless a resize cuts or pads
    /// it. A line on the live screen is a row that the child can still write
    /// to: its number stays with it as the screen scrolls, but not with text
    /// that the child moves from one row to another.
    ///
    /// The alternate screen has no scrollback: while the child uses it, the
    /// lines held are its rows alone, numbered after every line held before.
    /// When the main screen comes back, it and its scrollback are numbered
    /// anew in the same way, so no number from before a switch in either
    /// direction is in `lines()` after it. A full reset by the child renumbers
    /// likewise.
    pub fn lines(&self) -> Range<u64> {
        self.emulator.screen().lines()
    }

    /// The cells of the line numbered `line`. Always exactly `size().cols`
    /// long. A line that is not held reads as blank.
    ///
    /// Viewport row `row` shows line `viewport_top() + row`: the cells of
    /// that line are the cells of `row(row)`.
    ///
    /// The cells of a line on the live screen are lent. Scrollback does not
    /// keep its lines as cells, so those of a line in scrollback are made
    /// for the call and are the caller's own. That takes time and memory in
    /// step with the width of the grid, every time: keep what is returned
    /// for as long as the line is being read, and ask for no more lines than
    /// are needed.
    pub fn line(&self, line: u64) -> Cow<'_, [Cell]> {
        self.emulator.screen().line(line).cells()
    }

    /// What `row_wrapped` tells of a viewport row, for the line numbered
    /// `line`: true when its text continues on the next line rather than
    /// ending with a line break. False for a line that is not held.
    pub fn line_wrapped(&self, line: u64) -> bool {
        self.emulator.screen().line(line).wrapped()
    }

    /// The number of the line shown on viewport row 0. While the viewport is
    /// on the live screen, `viewport_top() + size().rows` is `lines().end`.
    pub fn viewport_top(&self) -> u64 {
        self.emulator.screen().viewport_top()
    }

    /// The text of a span, as copying it should give it.
    ///
    /// A double-width character is one character, and it is included whole
    /// when the span starts or ends on either half of it. Lines are joined
    /// with `\n`, except that a line that wrapped is joined to the next with
    /// nothing, the two being one line of text. The blank cells after the
    /// last character of a line that did not wrap are padding and are left
    /// out.
    ///
    /// Never fails. A point on a line that has left stands for the first
    /// cell held, and one past the last line for the last cell held. A column
    /// past the last one stands for the last, and a span whose start comes
    /// after its end is read as if the two were exchanged.
    pub fn text(&self, span: Span) -> String {
        text::text(self.emulator.screen(), span)
    }

    /// The characters of `text(span)`, one at a time and in the same order,
    /// each with the cells it is read from: both cells of a double-width
    /// character, and `None` for a `\n`, which stands for a line break and
    /// is in no cell.
    ///
    /// This is for looking for something in the text and then saying where
    /// on the screen it is. What runs from one character to another is
    /// shown by the span from the first cell of the one to the last cell
    /// of the other, and `text` of that span gives it back. Lines that
    /// wrapped follow each other with nothing between, so what is found
    /// may lie on several lines.
    ///
    /// The characters are read as they are asked for: stopping early costs
    /// no more than what was read.
    pub fn char_cells(&self, span: Span) -> impl Iterator<Item = (char, Option<Span>)> + '_ {
        text::char_cells(self.emulator.screen(), span)
    }

    /// Every occurrence of `needle` that starts on one of `lines`, in
    /// reading order. Each span runs from the first cell of the occurrence
    /// to its last, the second half of a double-width character included,
    /// so that `text` of it gives the needle back as it is written there.
    ///
    /// The search is by character: a double-width character is one. An
    /// occurrence may run on from a line that wrapped into the next, also
    /// past the end of `lines`, but never across a line break. Case is
    /// ignored unless the needle has an upper-case letter. Occurrences do
    /// not overlap: the search goes on after the end of each. An empty
    /// needle occurs nowhere, and lines that are not held have nothing in
    /// them.
    pub fn find(&self, needle: &str, lines: Range<u64>) -> Vec<Span> {
        text::find(self.emulator.screen(), needle, lines)
    }

    /// The cursor's place in the viewport.
    pub fn cursor(&self) -> Cursor {
        self.emulator.cursor()
    }

    /// Returns the rows changed since the previous call and clears the record.
    ///
    /// A row counts as changed when its cells may have changed, when the
    /// viewport moved, and when the cursor arrived on it, left it or changed
    /// its look, so redrawing these rows and the cursor is enough to bring
    /// the picture up to date. A new terminal and one that was just resized
    /// report every row.
    pub fn take_damage(&mut self) -> Damage {
        let cursor = self.cursor();
        let previous = mem::replace(&mut self.drawn_cursor, cursor);
        let screen = self.emulator.screen_mut();
        if cursor != previous {
            for cursor in [previous, cursor] {
                if cursor.visible {
                    screen.mark_visible(cursor.row.into());
                }
            }
        }
        Damage {
            rows: screen.take_dirty(),
        }
    }

    /// Returns the bytes queued for the child process and clears the queue.
    ///
    /// The queue holds answers to the few questions the terminal answers:
    /// whether it is there, where the cursor is, what kind of terminal it is.
    /// Text supplied by the child is never sent back to it. The queue is
    /// small; answers that do not fit because nobody took the earlier ones
    /// are dropped.
    pub fn take_replies(&mut self) -> Vec<u8> {
        self.emulator.take_replies()
    }

    /// The bytes a key press sends to the child process. Depends on the modes
    /// the child has set, such as application cursor keys. Empty when the key
    /// sends nothing.
    ///
    /// Follows xterm. Alt puts an escape before what the key would otherwise
    /// send, except on the keys that have a place for modifiers in their own
    /// sequence. A key pressed with Super sends nothing, and neither does a
    /// function key above F20.
    pub fn encode_key(&self, key: Key, mods: Mods) -> Vec<u8> {
        input::encode_key(key, mods, self.emulator.application_cursor_keys())
    }

    /// The bytes that pasting `text` sends to the child process, wrapped in
    /// bracketed-paste markers when the child asked for them.
    ///
    /// Line breaks are sent as carriage returns, as the Enter key is. The
    /// marker that ends a bracketed paste is removed wherever it occurs in
    /// `text`, so pasted text cannot end the paste early and pass the rest
    /// of itself off as typed.
    pub fn encode_paste(&self, text: &str) -> Vec<u8> {
        input::encode_paste(text, self.emulator.bracketed_paste())
    }

    /// Whether the child asked for pasted text to be wrapped in markers
    /// (`encode_paste` does so), which tells it a paste from typing. A child
    /// that has not would take each line of a paste as a command typed.
    pub fn bracketed_paste(&self) -> bool {
        self.emulator.bracketed_paste()
    }

    /// The bytes that tell the child of a mouse event. Empty when the child
    /// did not ask to be told of an event of this kind (see `mouse_reporting`,
    /// and `Off` asks for none), when the cell cannot be written in the form
    /// the child chose, and when Super is held: like a key pressed with Super,
    /// that belongs to the system around the terminal.
    ///
    /// Follows xterm. The child chooses how a report is written. The legacy
    /// form, `ESC [ M` and three bytes, cannot name a column or row past 223
    /// and says nothing of which button came up. SGR (mode 1006) and urxvt
    /// (mode 1015) write the numbers out and name any cell, and SGR also says
    /// which button came up and wins when both are on. Shift, Alt and Ctrl are
    /// part of a report, except where only presses are reported.
    ///
    /// Whether the mouse is the child's is for the caller to decide: when
    /// `mouse_reporting` is not `Off`, and, as xterm has it, while Shift is
    /// not held, which takes the mouse back to select text. The caller sends
    /// motion for each cell that the pointer comes to, not for each step. A
    /// cell off the screen is taken for the nearest one on it.
    pub fn encode_mouse(&self, event: MouseEvent) -> Vec<u8> {
        mouse::encode_mouse(event, self.emulator.mouse(), self.emulator.size())
    }

    /// Which mouse events the child asked to be told of, with modes 9, 1000,
    /// 1002 and 1003. When it asked for none, the mouse is the terminal's.
    pub fn mouse_reporting(&self) -> MouseReporting {
        self.emulator.mouse_reporting()
    }

    /// The bytes that tell the child that the window gained or lost focus, as
    /// `focused` says. Empty unless the child asked to be told (mode 1004).
    pub fn encode_focus(&self, focused: bool) -> Vec<u8> {
        match (self.emulator.focus_reporting(), focused) {
            (false, _) => Vec::new(),
            (true, true) => b"\x1b[I".to_vec(),
            (true, false) => b"\x1b[O".to_vec(),
        }
    }

    /// True while the child draws on the alternate screen, as full-screen
    /// programs do, and so has no scrollback to show.
    pub fn is_alternate_screen(&self) -> bool {
        self.emulator.screen().on_alt()
    }

    /// Whether the wheel may stand in for the up and down arrow keys while the
    /// child is on the alternate screen: true unless the child turned off mode
    /// 1007, and so true for a child that never said. A caller does this only
    /// when `is_alternate_screen` is true and `mouse_reporting` is `Off`, and
    /// sends the arrows that `encode_key` gives.
    pub fn alternate_scroll(&self) -> bool {
        self.emulator.alternate_scroll()
    }

    /// The window title set by the child process; empty if it never set one.
    /// Contains no control characters.
    pub fn title(&self) -> &str {
        self.emulator.title()
    }

    /// The directory that the shell last said it is in, as it wrote it, which
    /// is not yet a path of the system. `None` until a shell has said.
    ///
    /// OSC 7 gives the path of a `file://` URL, percent-decoded, so that
    /// `file://pc/C:/Users/me` gives `/C:/Users/me`. OSC 9;9, which ConEmu and
    /// Windows Terminal use and PowerShell prompts write, gives its path as
    /// written, without the quotes that it may be in: `"C:\Users\me"` gives
    /// `C:\Users\me`.
    ///
    /// A report is ignored, and the directory stays what it was, when it is
    /// empty, is not text once decoded, has a control character in it, is not
    /// of either form, or is too long for the terminal to take whole. The
    /// terminal takes about a kilobyte of a report, and less of one with many
    /// semicolons in it. A full reset forgets the directory.
    pub fn working_directory(&self) -> Option<&str> {
        self.emulator.working_directory()
    }

    /// How far along the work of the program is, as it told the terminal with
    /// OSC 9;4. `None` when it did not, and when it said that the work is
    /// over. A full reset takes it away.
    pub fn progress(&self) -> Option<Progress> {
        self.emulator.progress()
    }

    /// Whether the bell rang since the last call: the child wrote a BEL
    /// control character. The BEL that ends an operating system command is not
    /// a bell. However often it rang, it counts once, and a full reset does
    /// not take it back.
    pub fn take_bell(&mut self) -> bool {
        self.emulator.take_bell()
    }

    /// Moves the viewport through scrollback. Positive `lines` moves back into
    /// history, negative moves toward the live screen. Clamped at both ends.
    /// Does nothing while the child uses the alternate screen.
    pub fn scroll_viewport(&mut self, lines: i32) {
        self.emulator.screen_mut().scroll_viewport(lines);
    }

    /// Returns the viewport to the live screen.
    pub fn scroll_to_bottom(&mut self) {
        self.emulator.screen_mut().scroll_to_bottom();
    }

    /// Forgets the lines that have scrolled off the screen, as the child
    /// does with `CSI 3 J`, and returns the viewport to the live screen. The
    /// screen itself stays as it is. The numbers of the lines that went are
    /// not used again: see `lines`.
    ///
    /// Every row counts as changed, so that the next `take_damage` has the
    /// whole viewport drawn again.
    pub fn clear_scrollback(&mut self) {
        self.emulator.clear_scrollback();
    }
}
