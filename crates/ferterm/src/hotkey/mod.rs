//! A key press that the system hands to this program whichever program has
//! the keyboard: the global hotkey that shows and hides the window.
//!
//! [`Hotkey::new`] turns a key press, in the core's terms, into what the
//! system registers, or says why it cannot be one. [`listen`] registers it
//! and calls a function each time it is pressed:
//!
//! ```ignore
//! let hotkey = Hotkey::new(Key::Char('`'), Mods::CTRL)?;
//! let listener = hotkey::listen(hotkey, move || wake_the_event_loop())?;
//! // The hotkey is the program's until `listener` is dropped.
//! ```
//!
//! What their caller can count on:
//!
//! - A hotkey is taken from the other programs only for as long as the
//!   [`Listener`] lives. Nothing is registered unless [`listen`] is called.
//! - [`listen`] says whether the registration worked, which is when it
//!   returns: another program that has the same key already is the usual
//!   reason it does not.
//! - The function is called on a thread of its own, which sleeps in the
//!   system until a hotkey is pressed. Nothing polls and no timer runs, so
//!   an idle program costs nothing for having one. The function must not
//!   block, since a press that comes meanwhile waits for it.
//! - A key held down is one press: the system does not repeat it.
//! - A key that is no more than a character or a bare named key, such as
//!   `g` or `enter`, is refused: it would be taken from every program for
//!   anything typed. Function keys by themselves are allowed.
//!
//! Each platform has its own implementation, chosen at compile time, with
//! nothing platform-specific in the interface. Supporting a new platform
//! means adding a file next to `windows.rs` that defines [`Hotkey`],
//! [`Listener`] and [`listen`].
//!
//! The key a user writes is parsed, and so told apart from other notation,
//! by the app: this module does not know the notation of key bindings.

#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use windows::{Hotkey, Listener, listen};

#[cfg(not(windows))]
compile_error!(
    "ferterm::hotkey is only implemented for Windows so far; this platform has no global hotkeys yet"
);
