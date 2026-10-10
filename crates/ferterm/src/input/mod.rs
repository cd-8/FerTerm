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

pub use keymap::{Keymap, Outcome};
pub use press::KeyPress;

// The errors of binding a key and of parsing one. Nothing outside the tests
// names them until bindings are read from the config file (M6).
#[allow(unused_imports)]
pub use keymap::BindError;
#[allow(unused_imports)]
pub use press::KeyParseError;
