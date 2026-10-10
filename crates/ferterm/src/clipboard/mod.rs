//! Text in and out of the system clipboard.
//!
//! [`set_text`] puts text on the clipboard in place of whatever it held, and
//! [`get_text`] returns the text it holds:
//!
//! ```ignore
//! clipboard::set_text("copied from the terminal")?;
//! let pasted = clipboard::get_text()?;
//! ```
//!
//! What their caller can count on:
//!
//! - Line breaks. `set_text` takes `\n` and `\r\n` alike and stores what the
//!   platform's programs expect. `get_text` returns the text as the clipboard
//!   holds it, so its lines may end in `\r\n`, `\n` or `\r`.
//! - NUL characters do not reach the clipboard: `set_text` leaves them out,
//!   since they would end the text for whoever reads it.
//! - A clipboard without text, be it empty or holding a picture or files, is
//!   not an error. `get_text` returns an empty string.
//! - Another program may be using the clipboard at that very moment. Both
//!   functions wait for it, for some tens of milliseconds at most. Only if the
//!   clipboard is still not free then do they fail, with an error of the kind
//!   `ResourceBusy`.
//! - No window is needed, and the functions may be called from any thread.
//!
//! Each platform has its own implementation of the same functions, chosen at
//! compile time, and nothing platform-specific appears in their interface.
//! Supporting a new platform means adding a file next to `windows.rs` that
//! defines `set_text` and `get_text`.
//!
//! In test builds the two functions are a clipboard in memory instead (see
//! `fake.rs`). The real clipboard belongs to whoever is working at the
//! machine, so no test of the program can reach it through this module. The
//! platform's implementation has tests of its own.

#[cfg(windows)]
mod windows;
// Nothing copies or pastes yet. The allowances go when the app does.
#[cfg(all(windows, not(test)))]
#[allow(unused_imports)]
pub use windows::{get_text, set_text};

#[cfg(test)]
mod fake;
#[cfg(test)]
#[allow(unused_imports)]
pub use fake::{get_text, set_text};

#[cfg(not(windows))]
compile_error!(
    "ferterm::clipboard is only implemented for Windows so far; this platform has no clipboard backend yet"
);
