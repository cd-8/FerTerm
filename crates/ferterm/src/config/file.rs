//! What the program does to the config file on the disk, apart from reading
//! it at the start: making it, changing the colour scheme in it, writing and
//! deleting profiles in it, and reading it again once it has changed.

use std::fs;
use std::io::{self, Write};
use std::path::Path;

use super::edit;
use super::read;
use super::warning::Warning;
use super::{Settings, text_of};

/// The file that users copy from: every setting with what it takes. It is
/// what a config file made by the program starts as, so that the one that
/// is opened has all the keys to change in it.
const EXAMPLE: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../docs/config.example.toml"
));

/// Makes the config file at `path` from the example, with its folder, if
/// there is no file there. Returns whether it was made; a file that is
/// there already is not touched, whatever is in it.
///
/// # Errors
///
/// The folder or the file cannot be made.
pub fn create_from_example(path: &Path) -> io::Result<bool> {
    if let Some(folder) = path
        .parent()
        .filter(|folder| !folder.as_os_str().is_empty())
    {
        fs::create_dir_all(folder)?;
    }
    // `create_new` is the check that there is none and the making of it in
    // one, so that a file made by somebody else a moment ago is not lost.
    match fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
    {
        Ok(mut file) => {
            file.write_all(EXAMPLE.as_bytes())?;
            Ok(true)
        }
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => Ok(false),
        Err(error) => Err(error),
    }
}

/// Writes the colour scheme `name` into the config file at `path`, as
/// [`edit::set_color_scheme`] does to its text: the rest of the file stays
/// as it is. A file that is not there is made, with nothing in it but the
/// scheme.
///
/// The file is written where it is and not replaced by another, so that a
/// file that is a link to somewhere, as dotfiles often are, stays one.
///
/// # Errors
///
/// A message for the user if the file cannot be read, is not text that can
/// be changed with certainty, or cannot be written. Nothing is written
/// then.
pub fn write_color_scheme(path: &Path, name: &str) -> Result<(), String> {
    let text = text_of(path)?.unwrap_or_default();
    let changed = edit::set_color_scheme(&text, name)?;
    write_changed(path, &text, &changed)
}

/// Writes `profile` into the config file at `path` as a `[[profiles]]`
/// table, as [`edit::put_profile`] does to its text. With `replacing`, the
/// table of the profile of that name (ignoring case) is replaced where it
/// is, with its comments, and the profile may have another name, which no
/// other profile has; without, the profile is added after the others. The
/// rest of the file stays as it is. A file that is not there is made, with its
/// folder, and has nothing in it but the profile.
///
/// The file is written where it is and not replaced by another, so that a
/// file that is a link to somewhere stays one.
///
/// # Errors
///
/// A message for the user if the file cannot be read, is not text that can
/// be changed with certainty, has no profile called `replacing`, has another
/// profile with the name of this one, if `profile` would not be read back as
/// it is (see [`profile_problems`]), or if the file cannot be written.
/// Nothing is written then.
pub fn write_profile(
    path: &Path,
    replacing: Option<&str>,
    profile: &super::Profile,
) -> Result<(), String> {
    let text = text_of(path)?.unwrap_or_default();
    let changed = edit::put_profile(&text, replacing, profile)?;
    write_changed(path, &text, &changed)
}

/// Takes the `[[profiles]]` table of the profile called `name` (ignoring
/// case) out of the config file at `path`, and the blank line that
/// separated it, as [`edit::take_profile`] does to its text. The rest of the
/// file stays as it is.
///
/// # Errors
///
/// A message for the user if the file cannot be read or is not there, has
/// no such profile, is not text that can be changed with certainty, or cannot
/// be written. Nothing is written then.
pub fn delete_profile(path: &Path, name: &str) -> Result<(), String> {
    let Some(text) = text_of(path)? else {
        return Err(format!(
            "there is no profile called {name:?}: there is no file {}",
            path.display()
        ));
    };
    let changed = edit::take_profile(&text, name)?;
    write_changed(path, &text, &changed)
}

/// What would be wrong with `profile` once written to a config file and
/// read back, as lines for the user, which say which key is wrong where there
/// is one: a name that is empty or blank, no program for a profile that runs
/// one, no host for an SSH or Telnet profile, no port for a serial one, a
/// colour scheme that there is none of, a colour that is not one, a key that
/// its kind does not have, a group that is blank. Empty for a profile that
/// would be read back as it is.
///
/// This is what reading the file back would warn of, found by writing the
/// profile as a table of its own and reading that, as the file is read.
/// Whether another profile has the name is not looked at here; the writing
/// of the profile says. Nor is what only the app can tell, which reading a
/// file does not look at: that a host is one that `ssh` takes, or that a
/// serial frame, parity, flow control or newline is a word a serial port
/// has.
pub fn profile_problems(profile: &super::Profile) -> Vec<String> {
    edit::profile_problems(profile)
}

/// Writes `changed` to the file at `path`, where it is, with the folder of
/// the file made if there is none, unless it is what is there, `text`.
fn write_changed(path: &Path, text: &str, changed: &str) -> Result<(), String> {
    if changed == text {
        return Ok(());
    }
    if let Some(folder) = path
        .parent()
        .filter(|folder| !folder.as_os_str().is_empty())
    {
        fs::create_dir_all(folder)
            .map_err(|error| format!("cannot make {}: {error}", folder.display()))?;
    }
    fs::write(path, changed).map_err(|error| format!("cannot write {}: {error}", path.display()))
}

/// Reads the config file at `path` again, as it is now that it has been
/// changed.
///
/// What it gives is what [`super::load`] gives for the same file, but for a
/// file that cannot be used at all, which is not a file with the defaults
/// in it here: the settings that the program has stay as they are, and
/// the error is the one warning that says why. A file that cannot be used
/// is one that cannot be read, or is larger than a config file is, is
/// not UTF-8 text or is not TOML, and one that is not there. Something
/// that is wrong with one key is a warning as it is at the start, and the
/// rest of the file applies.
///
/// # Errors
///
/// The warning that the file cannot be used as a whole, as above.
pub fn reload(path: &Path) -> Result<(Settings, Vec<Warning>), Warning> {
    let whole = |message: String| Warning {
        line: None,
        key: String::new(),
        message,
    };
    match text_of(path) {
        Ok(Some(text)) => read::read_whole(&text),
        Ok(None) => Err(whole(format!(
            "there is no file {}; the settings are left as they are",
            path.display()
        ))),
        Err(problem) => Err(whole(format!(
            "{problem}; the settings are left as they are"
        ))),
    }
}

/// Sets the key `key` of the table at the path `table` in the config file at
/// `path` to `to`, as [`edit::set_value`] does to its text, or takes the key
/// out with `None`, as [`edit::remove_value`] does. The rest of the file
/// stays as it is. A file that is not there is made, with its folder, when
/// there is a value to put in it; taking a key out of it is nothing to do.
///
/// The file is written where it is and not replaced by another, so that a
/// file that is a link to somewhere stays one.
///
/// # Errors
///
/// A message for the user if the file cannot be read, is not text that can be
/// changed with certainty, or cannot be written. Nothing is written then.
pub fn write_setting(
    path: &Path,
    table: &str,
    key: &str,
    to: Option<&edit::Literal>,
) -> Result<(), String> {
    let text = text_of(path)?.unwrap_or_default();
    let changed = match to {
        Some(value) => edit::set_value(&text, table, key, value)?,
        None => edit::remove_value(&text, table, key)?,
    };
    write_changed(path, &text, &changed)
}

/// The text of the config file at `path`, or `None` if there is no such
/// file.
///
/// # Errors
///
/// A message for the user if the file cannot be read, is larger than a
/// config file is, or is not UTF-8 text.
pub fn read_text(path: &Path) -> Result<Option<String>, String> {
    text_of(path)
}

#[cfg(test)]
mod tests;
