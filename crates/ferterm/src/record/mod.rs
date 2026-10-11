//! Records what a terminal is fed and plays it back.
//!
//! What a terminal shows follows from what it was fed and from nothing
//! else: the output, and the sizes it was given, in the order they came. A
//! recording is that, each with the time since the recording started. Fed
//! to a new terminal up to some moment, it shows what the recorded terminal
//! showed at that moment, to the cell.
//!
//! - [`Recorder`] makes a recording while a terminal is fed. It is told
//!   what the terminal was just fed and never holds the caller up.
//! - [`Recording`] reads one back from a file that may be in any state.
//! - [`Player`] plays one into a terminal of its own, with pause, speed and
//!   seeking. It is driven with time that the caller counts.
//!
//! ```ignore
//! // Recording: beside the two places where a pane feeds its terminal.
//! let mut recorder = Recorder::start(&path, terminal.size(), wake)?;
//! terminal.advance(&chunk);
//! recorder.output(&chunk);
//! terminal.resize(size);
//! recorder.resize(size);
//! // Shown while it goes, and looked at again when `wake` was called.
//! let Status { state, bytes } = recorder.status();
//! // When the user ends it, or the pane goes.
//! let status = recorder.finish();
//!
//! // Playing.
//! let recording = Recording::open(&path)?;
//! let trouble = recording.problem().map(String::from);
//! let mut player = Player::new(recording, scrollback);
//! if player.advance(elapsed) {
//!     draw(player.terminal_mut());
//! }
//! sleep_for(player.due_in());
//! ```
//!
//! Keystrokes are never recorded. Nothing here takes them, and a file that
//! holds some does not give them back. What a shell printed of them, as
//! most do while a command is typed, is output like any other.
//!
//! The file is an asciicast, which asciinema and the programs around it
//! play, and files they made play here. `cast` says what is kept and what
//! those programs make of it.
//!
//! The parts, by what each knows:
//!
//! - `write`: the thread that writes, the queue to it, how large a file
//!   gets and when it is put on the disk.
//! - `read`: how a file that cannot be trusted is read within bounds.
//! - `play`: time, which is what is due when, speed and seeking.
//! - `cast`: the format of the file.
//! - `json`: the little JSON that the format is written in.

mod cast;
mod json;
mod play;
mod read;
mod write;

#[cfg(test)]
mod tests;

pub use self::{
    play::Player,
    read::Recording,
    write::{Recorder, State, Status},
};

// What a `Recording` hands out, an entry at a time. The app plays its
// recordings through a `Player`, which takes the entries itself, so only
// the tests here name these.
#[allow(unused_imports)]
pub use self::read::{Entry, Fed};
