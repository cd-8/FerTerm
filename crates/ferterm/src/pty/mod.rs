//! Runs a child process attached to a pseudo-terminal.
//!
//! [`Pty::spawn`] starts the child and returns the two halves of the session:
//!
//! - [`Pty`] stays with the thread that owns the terminal. It writes the child's
//!   input and resizes the terminal, and tells the exit code of the child
//!   once that has exited. A write never blocks and never fails: input the
//!   child is slow to consume waits in memory, however much it is.
//!   Dropping the `Pty` ends the session, without blocking.
//! - [`PtyReader`] is the child's output. Reading blocks, so it is meant to be
//!   moved to a thread of its own. A read of zero bytes means the child has
//!   exited and all of its output has been read; there is no other exit signal.
//!
//! ```ignore
//! let (mut pty, mut reader) = Pty::spawn(&Shell::platform_default(), Size::new(80, 24))?;
//! thread::spawn(move || {
//!     let mut buf = [0; 4096];
//!     while let Ok(n @ 1..) = reader.read(&mut buf) {
//!         // hand buf[..n] to the terminal emulator
//!     }
//!     // the child has exited
//! });
//! pty.write_all(b"echo hello\r")?;
//! pty.resize(Size::new(120, 40))?;
//! ```
//!
//! Each platform has its own implementation of the same types, chosen at compile
//! time, and nothing platform-specific appears in their interface. Supporting a
//! new platform means adding a file next to `windows.rs` that defines `Pty`,
//! `PtyReader` and `Shell::platform_default`.

use std::ffi::OsString;
use std::path::PathBuf;

#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use windows::Pty;
// What `Pty::spawn` returns next to the `Pty`. Its user moves it to a thread
// and reads it, which takes no mention of its name.
#[cfg(windows)]
#[allow(unused_imports)]
pub use windows::PtyReader;

#[cfg(not(windows))]
compile_error!(
    "ferterm::pty is only implemented for Windows (ConPTY) so far; this platform has no PTY backend yet"
);

/// The program a PTY runs, usually a shell.
///
/// [`Shell::platform_default`] picks the user's shell.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shell {
    /// The executable: a path, or a bare file name to be searched for the way the
    /// platform normally does (on Windows that includes `PATH`).
    pub program: OsString,
    /// Arguments passed after the program name. Each one reaches the child as a
    /// single argument, whatever spaces or quotes it contains. (On Windows that
    /// holds for programs that split their command line the standard way; what
    /// follows `cmd.exe /c` is a known exception.)
    pub args: Vec<OsString>,
    /// The child's working directory. `None` means the parent's.
    pub cwd: Option<PathBuf>,
    /// Variables the child has on top of those it inherits, as name and
    /// value. One that the parent has too takes the value given here; on
    /// Windows names are matched without regard to case. Empty means the
    /// child has the parent's environment as it is.
    pub env: Vec<(OsString, OsString)>,
}
