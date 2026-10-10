//! The command line.
//!
//! ```text
//! ferterm                          the user's shell
//! ferterm -e <program> [args...]   that program instead
//! ```

use std::ffi::OsString;
use std::fmt;

use crate::pty::Shell;

/// The command line is not one of the forms this program has. Displays as
/// the line that lists them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UsageError;

impl fmt::Display for UsageError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("usage: ferterm [-e <program> [args...]]")
    }
}

impl std::error::Error for UsageError {}

/// The program to run in the terminal, as asked for by `args`, the command
/// line without the program's own name.
///
/// With no arguments it is [`Shell::platform_default`]. After `-e` comes a
/// program and its arguments: everything that follows belongs to it, also
/// what looks like an option of this program. Both run in the directory the
/// terminal was started in.
pub fn shell(args: impl IntoIterator<Item = OsString>) -> Result<Shell, UsageError> {
    let mut args = args.into_iter();
    match args.next() {
        None => Ok(Shell::platform_default()),
        Some(option) if option == "-e" => Ok(Shell {
            program: args.next().ok_or(UsageError)?,
            args: args.collect(),
            cwd: None,
        }),
        Some(_) => Err(UsageError),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(args: &[&str]) -> Result<Shell, UsageError> {
        shell(args.iter().map(OsString::from))
    }

    #[test]
    fn no_arguments_run_the_default_shell() {
        assert_eq!(parse(&[]), Ok(Shell::platform_default()));
    }

    #[test]
    fn a_program_follows_dash_e() {
        let shell = parse(&["-e", "cmd.exe"]).unwrap();
        assert_eq!(shell.program, "cmd.exe");
        assert!(shell.args.is_empty());
        assert_eq!(shell.cwd, None);
    }

    #[test]
    fn everything_after_the_program_is_its_arguments() {
        let shell = parse(&["-e", "cmd.exe", "/k", "dir /b", "-e", "--help", ""]).unwrap();
        assert_eq!(shell.program, "cmd.exe");
        assert_eq!(shell.args, ["/k", "dir /b", "-e", "--help", ""]);
    }

    #[test]
    fn dash_e_needs_a_program() {
        assert_eq!(parse(&["-e"]), Err(UsageError));
    }

    #[test]
    fn anything_else_is_a_usage_error() {
        for args in [
            &["--help"][..],
            &["-h"],
            &["cmd.exe"],
            &["-x", "-e", "cmd.exe"],
            &[""],
        ] {
            assert_eq!(parse(args), Err(UsageError), "{args:?}");
        }
    }

    #[test]
    fn the_error_is_one_line_of_usage() {
        let message = UsageError.to_string();
        assert!(message.starts_with("usage: ferterm"));
        assert_eq!(message.lines().count(), 1);
    }
}
