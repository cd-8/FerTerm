//! Runs a child process attached to a pseudo-terminal.

use std::ffi::OsString;
use std::path::PathBuf;

#[cfg(windows)]
mod windows;

#[cfg(not(windows))]
compile_error!("ferterm::pty is only implemented for Windows (ConPTY) so far; this platform has no PTY backend yet");

/// The program a PTY runs, usually a shell.
///
/// [`Shell::platform_default`] picks the user's shell.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shell {
    /// The executable: a path, or a bare file name to be searched for the way the
    /// platform normally does (on Windows that includes `PATH`).
    pub program: OsString,
    /// Arguments passed after the program name. Each one reaches the child as a
    /// single argument, whatever spaces or quotes it contains.
    pub args: Vec<OsString>,
    /// The child's working directory. `None` means the parent's.
    pub cwd: Option<PathBuf>,
}
