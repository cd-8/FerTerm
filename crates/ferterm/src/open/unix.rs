//! Linux, the BSDs and macOS: the desktop's own program for opening things
//! is run with the address.
//!
//! Not yet run on a real machine.

use std::io;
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
