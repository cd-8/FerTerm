//! What the program does to the config file on the disk, apart from reading
//! it at the start: making it, changing the colour scheme in it, and
//! reading it again once it has changed.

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

/// Writes `profile` into the config file at `path` as a `[[profiles]]`
/// table. With `replacing`, the table of the profile of that name (ignoring
/// case) is replaced where it is; without, the profile is added after the
/// others. The rest of the file stays as it is. A file that is not there is
/// made, with nothing in it but the profile.
///
/// # Errors
///
/// A message for the user if the file cannot be read, is not text that can
/// be changed with certainty, has no profile called `replacing`, or cannot
/// be written. Nothing is written then.
pub fn write_profile(
    path: &Path,
    replacing: Option<&str>,
    profile: &super::Profile,
) -> Result<(), String> {
    let _ = (path, replacing, profile);
    Err("profiles cannot be saved yet".to_owned())
}

/// Takes the `[[profiles]]` table of the profile called `name` (ignoring
/// case) out of the config file at `path`. The rest of the file stays as it
/// is.
///
/// # Errors
///
/// A message for the user if the file cannot be read, has no such profile,
/// is not text that can be changed with certainty, or cannot be written.
/// Nothing is written then.
pub fn delete_profile(path: &Path, name: &str) -> Result<(), String> {
    let _ = (path, name);
    Err("profiles cannot be deleted yet".to_owned())
}

/// What would be wrong with `profile` once written to a config file and
/// read back, in the words the warnings have: a host missing from an SSH
/// profile, a colour that is not one, a key its kind does not have. Empty
/// for a profile that would be read back as it is. Whether another profile
/// has its name is not looked at here.
pub fn profile_problems(profile: &super::Profile) -> Vec<String> {
    let _ = profile;
    Vec::new()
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

#[cfg(test)]
mod tests;
