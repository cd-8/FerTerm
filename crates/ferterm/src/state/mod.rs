//! What the program remembers from one run to the next that is neither a
//! setting nor a recording: the tabs that were open, how their panes were
//! arranged, what ran in each, and where the window was.
//!
//! This is the file and what is in it, and nothing of the running program:
//! the tabs of a window are described here in plain values ([`Saved`]), a
//! file holds one for each window that was open, and `app` makes that of
//! its own windows and its own windows of that. The file
//! lives in the folder that `config::state_dir` names, which the caller
//! looks up.
//!
//! - `saved`: the description of the tabs of a window.
//! - `format`: the lines of the file, and how they are written and read.
//! - `text`: the words of a line, and text in quotes.
//!
//! The file is small, a line for each tab and pane, and is written by hand
//! and read by hand like the program's other formats: there is no library
//! for it.
//!
//! # A file that is not good
//!
//! None of this can keep the program from starting. A file that is not
//! there, cannot be read, is too large, is not text, or is not a session at
//! all, is no tabs: [`load`] says `None`, and the program starts as it does
//! without one. What of a file is understood is used and the rest is left
//! out, as `format` says.
//!
//! # Writing
//!
//! [`save`] writes to a file of its own beside the real one and renames it
//! over that, so the file is always one that was written whole: a program
//! that is stopped half way, or a machine that loses power, leaves the last
//! session that was good.

mod format;
mod saved;
mod text;

#[cfg(test)]
mod tests;

use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};

pub use self::saved::{
    Axis, MAX_DEPTH, MAX_PANES, MAX_TABS, MAX_WINDOWS, Node, Pane, Program, Saved, Split, Tab,
    Window,
};

/// The name of the file within the folder of the program's state.
pub const FILE: &str = "session.txt";

/// The largest file that is read. A session of fifty tabs of a few panes
/// each is a few kilobytes.
const MAX_FILE_BYTES: u64 = 1024 * 1024;

/// The place of the file within `state_dir`.
pub fn file_in(state_dir: &Path) -> PathBuf {
    state_dir.join(FILE)
}

/// The windows of the session in the file at `path`, in the order they were
/// opened in, as far as they can be read. `None` if there is no file, or it
/// is no session of this program: it cannot be read, is larger than any is,
/// or is not UTF-8 text or lacks the first line that says what it is. A
/// session of no tabs is a session, of one window. A file that a program of
/// one window wrote is read as that window.
pub fn load(path: &Path) -> Option<Vec<Saved>> {
    let mut bytes = Vec::new();
    // One byte more than is allowed tells a file that is too large from one
    // that just fits, without reading whatever else there is of it.
    File::open(path)
        .ok()?
        .take(MAX_FILE_BYTES + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    if bytes.len() as u64 > MAX_FILE_BYTES {
        return None;
    }
    format::decode(std::str::from_utf8(&bytes).ok()?)
}

/// Writes `windows`, one for each window that is open, to the file at
/// `path`, with its folder made if it is not
/// there. The file that is there, if there is one, is replaced whole or
/// not at all.
///
/// # Errors
///
/// Returns the reason the system gives if the folder or the file cannot be
/// made or written. The file that was there is as it was then.
pub fn save(path: &Path, windows: &[Saved]) -> io::Result<()> {
    if let Some(folder) = path.parent().filter(|folder| !folder.as_os_str().is_empty()) {
        fs::create_dir_all(folder)?;
    }
    let beside = beside(path);
    fs::write(&beside, format::encode(windows))?;
    // On every platform that the program is for, a rename over a file
    // replaces it in one step.
    fs::rename(&beside, path).inspect_err(|_| {
        let _ = fs::remove_file(&beside);
    })
}

/// The file that the new content is written to before it is put in the
/// place of the old: beside it, so that the two are on one drive, and with
/// the number of this process in its name, so that two programs that save
/// at once do not write one file.
fn beside(path: &Path) -> PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_owned();
    name.push(format!(".{}.tmp", std::process::id()));
    path.with_file_name(name)
}
