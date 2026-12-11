//! The system's default sound, for the bell of a pane.
//!
//! [`sound`] plays it:
//!
//! ```ignore
//! beep::sound();
//! ```
//!
//! What their caller can count on:
//!
//! - It returns at once. The system plays the sound in its own time, and
//!   nothing waits for it to end.
//! - It cannot fail in a way that is anyone's to know of: a machine with no
//!   sound device, or with sounds turned off, is silent and nothing more.
//! - No window is needed, and it may be called from any thread.
//!
//! Each platform has its own way of making the sound, in a file of its own
//! that is chosen at compile time and defines `sound`. In test builds that
//! is a count in memory instead (see `fake.rs`): the sound belongs to
//! whoever is working at the machine, so no test of the program can make
//! one through this module.

#[cfg(windows)]
mod windows;
#[cfg(all(windows, not(test)))]
pub use windows::sound;

#[cfg(test)]
mod fake;
#[cfg(test)]
pub use fake::{sound, sounded};

#[cfg(not(windows))]
compile_error!("ferterm::beep has no sound to make on this platform yet");
