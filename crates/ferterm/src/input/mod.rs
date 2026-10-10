//! Turns key presses into commands, according to the current mode.

mod press;

// Until `app` feeds key events to the keymap, these are named only from tests.
#[allow(unused_imports)]
pub use press::{KeyParseError, KeyPress};
