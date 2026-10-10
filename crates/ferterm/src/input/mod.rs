//! Turns key presses into commands, according to the current mode.
//!
//! The app makes a [`KeyPress`] from each key event and gives it to
//! [`Keymap::feed`] together with the current mode. The [`Outcome`] says
//! whether to run a command, wait for more keys, or treat the key as unbound,
//! which in insert mode means sending it to the shell.
//!
//! `Keymap::default()` holds the built-in bindings, which are listed in
//! `defaults.rs`.

mod defaults;
mod keymap;
mod press;

// Until `app` feeds key events to the keymap, these are named only from tests.
#[allow(unused_imports)]
pub use keymap::{BindError, Keymap, Outcome};
#[allow(unused_imports)]
pub use press::{KeyParseError, KeyPress};
