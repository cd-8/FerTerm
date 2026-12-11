//! User settings and their defaults, read from a TOML file.
//!
//! [`load`] turns the file at a path into [`Settings`] and a list of
//! [`Warning`]s, and [`default_path`] says where the file is when the user
//! has not named one:
//!
//! ```ignore
//! let (settings, warnings) = match config::default_path() {
//!     Some(path) => config::load(&path),
//!     None => (Settings::default(), Vec::new()),
//! };
//! ```
//!
//! A file that the user did name is read with [`load_named`]. One place is
//! not a setting's default but the platform's: the folder for recordings,
//! which [`default_recordings_dir`] tells where the settings name none.
//! [`state_dir`] is the folder for whatever else the program keeps. Where a
//! folder called `data` is next to the executable, all three are in it.
//!
//! Loading cannot fail. Whatever is wrong with the file, down to there
//! being none, the program starts with settings it can use, and each thing
//! that was wrong is a warning to show the user. In particular a key this
//! version does not know is a warning and no more, so a file written for a
//! newer version still applies as far as this one understands it.
//!
//! The settings are plain values in this module's own terms: a colour is
//! three bytes, a key binding is its keys as the user wrote them and a
//! command. Turning them into a theme, a keymap, fonts and a shell is the
//! app's work, as is deciding where the warnings are shown.
//!
//! `docs/config.example.toml` is the file's reference: every key at its
//! default with what it takes. The tests hold it to the code.
//!
//! The parts, by what each knows:
//!
//! - `settings`: what can be set, and every default.
//! - `described`: every setting said for a person: what it does, what it is
//!   by default, and what the user's file sets it to.
//! - `layout`: the names of the file's tables and keys, what each takes and
//!   within which limits.
//! - `profile`: the `[[profiles]]` tables: what a profile is, and its keys.
//! - `read`: how a text becomes settings and warnings.
//! - `document`: TOML, and the crate that parses it.
//! - `path`: where each platform keeps the file, the recordings and the
//!   program's state, and where a portable program keeps them.
//! - `warning`: what a warning is and how it reads.

mod chrome;
pub mod described;
mod document;
pub mod edit;
mod file;
mod layout;
mod path;
mod profile;
mod read;
pub mod schemes;
mod settings;
mod warning;

use std::fs::File;
use std::io::{self, Read};
use std::path::Path;

pub use edit::Literal;
// The profile functions are used once the form that saves profiles is wired.
#[allow(unused_imports)]
pub use file::{
    create_from_example, delete_profile, profile_problems, read_text, reload, write_color_scheme,
    write_profile, write_setting,
};
pub use path::documents_dir;
pub use path::{default_path, default_recordings_dir};
pub use profile::{Kind, OnExit, Profile, Serial};
pub use path::state_dir;
pub use schemes::Scheme;
pub use settings::{
    Bell, BellMode, Binding, Colors, CursorStyle, Dock, Font, Mouse, Paste, Resolved, Rgb,
    RightClick, Settings, Shell, TabPosition, Tabs,
};
pub use warning::Warning;

/// The largest file that is read. A config file with every key set and a
/// comment on each is a few kilobytes.
const MAX_FILE_BYTES: u64 = 1024 * 1024;

/// Reads the settings from the file at `path`.
///
/// What the file does not set is at its default, and so is everything when
/// there is no file, which is not worth a warning. Each warning is about
/// something in the file that was not applied:
///
/// - The file cannot be read, is larger than 1 MiB, is not UTF-8 or is not
///   valid TOML: nothing in it applies, and one warning says why, and for
///   TOML where.
/// - A table or a key is unknown: it is ignored.
/// - A value is not what its key takes, or is beyond the key's limits:
///   the setting keeps its default.
///
/// Key bindings are checked only as far as this module can: that each
/// names a command. Whether its keys are valid notation and fit among the
/// other bindings is found out by the keymap they are applied to;
/// [`Warning::binding`] makes the warning for that.
///
/// A file that is there is read on a thread started for it, which this
/// waits for: TOML can be nested deeper than the caller's stack may hold.
pub fn load(path: &Path) -> (Settings, Vec<Warning>) {
    match text_of(path) {
        Ok(Some(text)) => read::read(&text),
        Ok(None) => (Settings::default(), Vec::new()),
        Err(problem) => unusable(problem),
    }
}

/// Reads the settings from a file that the user named, as [`load`] does
/// from the one at the default path, with one difference: that there is no
/// such file is worth a warning here, since the user said there was.
pub fn load_named(path: &Path) -> (Settings, Vec<Warning>) {
    match text_of(path) {
        Ok(Some(text)) => read::read(&text),
        Ok(None) => unusable(format!("there is no file {}", path.display())),
        Err(problem) => unusable(problem),
    }
}

/// What loading gives when nothing in the file applies: the defaults, and
/// one warning about the file as a whole that says why, which is `problem`.
fn unusable(problem: String) -> (Settings, Vec<Warning>) {
    let warning = Warning {
        line: None,
        key: String::new(),
        message: format!("{problem}; the defaults are used"),
    };
    (Settings::default(), vec![warning])
}

/// The text of the file at `path`, or `None` if there is no such file. The
/// error says, for the user, why a file that is there cannot be used.
fn text_of(path: &Path) -> Result<Option<String>, String> {
    let cannot_read = |error: io::Error| format!("cannot read {}: {error}", path.display());
    let file = match File::open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(cannot_read(error)),
    };
    // One byte more than is allowed tells a file that is too large from one
    // that just fits, without reading whatever else there is of it.
    let mut bytes = Vec::new();
    file.take(MAX_FILE_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(cannot_read)?;
    if bytes.len() as u64 > MAX_FILE_BYTES {
        return Err(format!(
            "{} is larger than {} MiB, which no config file is",
            path.display(),
            MAX_FILE_BYTES / (1024 * 1024)
        ));
    }
    String::from_utf8(bytes).map(Some).map_err(|_| {
        format!(
            "{} is not UTF-8 text; save it as UTF-8 (Windows PowerShell's `>` writes UTF-16)",
            path.display()
        )
    })
}

#[cfg(test)]
mod tests;
