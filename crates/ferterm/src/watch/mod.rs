//! Telling the program when a file has been saved: the config file, which
//! is read again each time it is.
//!
//! [`watch`] starts a thread that sleeps in the system until something
//! changes in the folder of the file, and calls a function once the file
//! itself has changed:
//!
//! ```ignore
//! let watcher = watch::watch(&file, move || wake_the_event_loop())?;
//! // The function is called after each save until `watcher` is dropped.
//! ```
//!
//! What their caller can count on:
//!
//! - The function is called on a thread of its own, which sleeps in the
//!   system while nothing changes. Nothing polls and no timer runs, so an
//!   idle program costs nothing for having one. The function must not
//!   block, since a change that comes meanwhile waits for it.
//! - It is called once for a save, however many changes the system makes
//!   of it. An editor that writes a file does it in several steps, and one
//!   that replaces it, as most do, takes it away and puts another there.
//!   The function is called when the folder has been quiet for
//!   [`QUIET`], so it is the file that is read that is complete.
//! - It is called for the file and for nothing else in the folder. The
//!   system tells of a change to the folder, and not which file it was, so
//!   the file is looked at after one: it is a change if its size or the
//!   time it was last written is another than when last looked, or it is
//!   there where it was not or is no longer there.
//! - A file that is not there yet can be watched, if its folder is.
//! - The watching ends when the [`Watcher`] is dropped, which waits for
//!   the thread to end.
//!
//! The wait is the system's and the rest is not, and the rest is the
//! greater part: this file is what is to be done with each thing the
//! system says, which does not depend on the system, and is tested without
//! one. A platform has a file next to this one that defines [`Watcher`] and
//! [`watch`] by [`Source`], and nothing else.

use std::fs;
use std::path::Path;
use std::time::{Duration, Instant, SystemTime};

#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use windows::{Watcher, watch};

#[cfg(not(windows))]
compile_error!(
    "ferterm::watch is only implemented for Windows so far; this platform cannot read the \
     config file again when it is saved yet"
);

/// How long the folder has to be quiet before the file is looked at. An
/// editor's save is over in much less, and a person cannot save again in
/// that time, so one save is one call and a second is a second.
pub const QUIET: Duration = Duration::from_millis(100);

/// What the system says to a thread that waits for it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Event {
    /// Something changed in the folder.
    Changed,
    /// Nothing did for as long as the wait was for.
    Quiet,
    /// The watching is to end.
    Stop,
}

/// The system, as a thread that watches a file waits for it.
trait Source {
    /// Sleeps until the folder changes, the watching is to end, or `quiet`
    /// has passed without either, if there is a limit. It does not return
    /// early for nothing, and a change that came while the caller was not
    /// waiting is not lost: the wait returns for it at once.
    fn wait(&mut self, quiet: Option<Duration>) -> Event;
}

/// A function is a source of the events it is called for, which is what the
/// tests make of one.
impl<F: FnMut(Option<Duration>) -> Event> Source for F {
    fn wait(&mut self, quiet: Option<Duration>) -> Event {
        self(quiet)
    }
}

/// What to do next about the changes that were heard, when the last of
/// them was heard at `last` and it is `now`, and the folder is to be
/// quiet for `quiet`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Next {
    /// Nothing has changed: sleep until something does.
    Sleep,
    /// Something changed a moment ago: sleep until that much of `quiet`
    /// is left, unless something changes first.
    Wait(Duration),
    /// The folder has been quiet for long enough: look at the file.
    Look,
}

fn next(last: Option<Instant>, now: Instant, quiet: Duration) -> Next {
    let Some(last) = last else {
        return Next::Sleep;
    };
    let passed = now.saturating_duration_since(last);
    match quiet.checked_sub(passed) {
        Some(left) if !left.is_zero() => Next::Wait(left),
        _ => Next::Look,
    }
}

/// What a file looked like when it was looked at: what is compared to find
/// out whether it was changed. `None` where there was no file.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Look {
    len: u64,
    modified: Option<SystemTime>,
}

fn look_at(file: &Path) -> Option<Look> {
    let metadata = fs::metadata(file).ok()?;
    Some(Look {
        len: metadata.len(),
        modified: metadata.modified().ok(),
    })
}

/// Watches `file` through `source` until that says to stop, and calls
/// `changed` for each save, which is a change of the file that the folder
/// has been quiet for `quiet` after. The file was last looked at as `seen`,
/// which is what [`look_at`] gave before the system was asked to tell of
/// changes, so that none that comes after is taken for how the file was.
fn run(
    source: &mut impl Source,
    file: &Path,
    mut seen: Option<Look>,
    quiet: Duration,
    changed: &dyn Fn(),
) {
    // When the folder last changed, while that has not been looked into.
    let mut last = None;
    loop {
        let wait = match next(last, Instant::now(), quiet) {
            Next::Sleep => None,
            Next::Wait(left) => Some(left),
            Next::Look => {
                last = None;
                let now = look_at(file);
                if now != seen {
                    seen = now;
                    changed();
                }
                continue;
            }
        };
        match source.wait(wait) {
            Event::Changed => last = Some(Instant::now()),
            Event::Quiet => {}
            Event::Stop => return,
        }
    }
}

#[cfg(test)]
mod tests;
