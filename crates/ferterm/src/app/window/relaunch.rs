//! Another window: the program started again, as a process of its own.
//!
//! A window is a program here, with its own shells and its own tabs, and
//! the new one is not the old one's: nothing is shared and nothing waits.
//! The new one keeps going when the old one is closed, and the other way
//! round.

use std::env;
use std::ffi::OsString;
use std::io;
use std::path::Path;
use std::process::{Command, Stdio};

/// What the command line of the new window is: the config file this
/// program was started with, if it was started with one, so that both run
/// on the same settings. Without, the new one finds the file where this one
/// did.
///
/// It is told not to open the tabs of the last run again, which are this
/// window's, and then it has no tabs of its own to write down either.
fn arguments(config: Option<&Path>) -> Vec<OsString> {
    let mut arguments = Vec::new();
    if let Some(file) = config {
        arguments.push(OsString::from("--config"));
        arguments.push(file.into());
    }
    arguments.push(OsString::from("--no-restore"));
    arguments
}

/// Starts the program that is running, again, in a window of its own, and
/// returns without waiting for it. `config` is the file this one was
/// started with, if any.
///
/// What the new window has to say about its start is its own to show, in its
/// window: it is given no console.
///
/// # Errors
///
/// Returns the reason the system gives if the executable cannot be found
/// or started.
pub fn start(config: Option<&Path>) -> io::Result<()> {
    start_program(&env::current_exe()?, config)
}

/// As [`start`], for the executable at `program`.
fn start_program(program: &Path, config: Option<&Path>) -> io::Result<()> {
    let mut command = Command::new(program);
    command
        .args(arguments(config))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;

        // Not the console of this program if it has one, and not its
        // Ctrl+C: the new window is in no way this one's.
        const DETACHED_PROCESS: u32 = 0x0000_0008;
        const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
        command.creation_flags(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP);
    }
    // The handle is not kept: the process is not waited for, and there is
    // nothing to do with it that is this one's to do.
    command.spawn().map(drop)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_new_window_is_given_the_config_file_this_one_was_started_with() {
        let file = Path::new(r"C:\Users\ada\work.toml");
        assert_eq!(
            arguments(Some(file)),
            [
                OsString::from("--config"),
                file.into(),
                OsString::from("--no-restore")
            ]
        );
    }

    #[test]
    fn without_a_config_file_it_is_given_only_what_keeps_it_from_opening_the_old_tabs() {
        assert_eq!(arguments(None), [OsString::from("--no-restore")]);
    }

    /// A path with blanks in it is one argument: the system quotes it.
    #[test]
    fn a_path_is_one_argument_whatever_is_in_it() {
        let file = Path::new(r"C:\My Files\a b.toml");
        assert_eq!(arguments(Some(file)).len(), 3);
    }

    #[test]
    fn a_program_that_is_not_there_is_an_error_to_report() {
        let missing = Path::new("no-such-program-for-ferterm.exe");
        let error = start_program(missing, None).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::NotFound);
    }
}
