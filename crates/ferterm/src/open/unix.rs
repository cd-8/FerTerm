//! Linux, the BSDs and macOS: the desktop's own program for opening things
//! is run with the address.
//!
//! Not yet run on a real machine.

use std::io;
use std::path::Path;
use std::process::{Command, Stdio};
use std::thread;

/// The program that opens what it is given in the user's choice of program
/// for it: `open` comes with macOS, and `xdg-open` with the desktops of the
/// others.
const OPENER: &str = if cfg!(target_os = "macos") {
    "/usr/bin/open"
} else {
    "xdg-open"
};

/// Hands `address` to the desktop to open. It must be an address of the
/// web: the opener runs or opens whatever else it is given, and reads what
/// starts with a `-` as an option.
///
/// Returns once the opener has been started, and fails if it cannot be,
/// as on a machine without a desktop. Whether it then finds a browser is
/// not waited for.
pub fn launch(address: &str) -> io::Result<()> {
    let mut opener = Command::new(OPENER)
        .arg(address)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    // It is over in a moment, and has to be waited for to be gone for
    // good. Without a thread to do that on, it stays until this program
    // ends.
    let reaper = thread::Builder::new().name("opener".into());
    let _ = reaper.spawn(move || {
        let _ = opener.wait();
    });
    Ok(())
}

/// Hands the config file at `path` to the desktop to open, if it is called
/// `.toml`, which is the program's own file and is opened in whatever the
/// user has chosen for such files. Any other file is not opened here: the
/// opener runs or opens a file as its name suggests, and there is no plain
/// editor that every desktop has. The error says so, for the user.
///
/// Returns once the opener has been started, as [`launch`] does.
pub fn launch_file(path: &Path) -> io::Result<()> {
    let is_toml = path
        .extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("toml"));
    if !is_toml {
        return Err(io::Error::other(
            "only a file called .toml is opened for you: open the config file in your editor yourself",
        ));
    }
    let mut opener = Command::new(OPENER)
        .arg(path)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    let reaper = thread::Builder::new().name("opener".into());
    let _ = reaper.spawn(move || {
        let _ = opener.wait();
    });
    Ok(())
}
