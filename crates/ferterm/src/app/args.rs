//! The command line.
//!
//! ```text
//! ferterm                          the user's shell, set up by the config file
//! ferterm --config <file>          set up by that file instead
//! ferterm -e <program> [args...]   that program in place of the shell
//! ```
//!
//! The two go together, `--config` first: whatever follows `-e` and its
//! program belongs to the program.

use std::ffi::OsString;
use std::fmt;
use std::path::PathBuf;

use crate::pty::Shell;

/// What the command line asks for. Nothing, when there are no arguments.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Args {
    /// The config file to read in place of the one the platform has a place
    /// for.
    pub config: Option<PathBuf>,
    /// The program to run in every pane, with its arguments, in place of
    /// the one the settings name. It runs in the directory the terminal was
    /// started in.
    pub shell: Option<Shell>,
}

/// The command line is not one of the forms this program has. Displays as
/// the line that lists them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UsageError;

impl fmt::Display for UsageError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("usage: ferterm [--config <file>] [-e <program> [args...]]")
    }
}

impl std::error::Error for UsageError {}

/// Reads `args`, the command line without the program's own name.
///
/// After `--config` comes the path of a file, and the option is given once
/// at most. After `-e` comes a program and its arguments: everything that
/// follows belongs to it, also what looks like an option of this program.
pub fn parse(args: impl IntoIterator<Item = OsString>) -> Result<Args, UsageError> {
    let mut args = args.into_iter();
    let mut parsed = Args::default();
    while let Some(option) = args.next() {
        if option == "--config" && parsed.config.is_none() {
            parsed.config = Some(args.next().ok_or(UsageError)?.into());
        } else if option == "-e" {
            parsed.shell = Some(Shell {
                program: args.next().ok_or(UsageError)?,
                args: args.collect(),
                cwd: None,
            });
            break;
        } else {
            return Err(UsageError);
        }
    }
    Ok(parsed)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(args: &[&str]) -> Result<Args, UsageError> {
        super::parse(args.iter().map(OsString::from))
    }

    /// The program that `args` ask for.
    fn shell(args: &[&str]) -> Shell {
        let parsed = parse(args).unwrap();
        parsed.shell.expect("no program was asked for")
    }

    #[test]
    fn no_arguments_ask_for_nothing() {
        let asked = parse(&[]).unwrap();
        assert_eq!(asked, Args::default());
        assert_eq!((asked.config, asked.shell), (None, None));
    }

    #[test]
    fn a_program_follows_dash_e() {
        let asked = parse(&["-e", "cmd.exe"]).unwrap();
        assert_eq!(asked.config, None);
        let shell = asked.shell.unwrap();
        assert_eq!(shell.program, "cmd.exe");
        assert!(shell.args.is_empty());
        assert_eq!(shell.cwd, None);
    }

    #[test]
    fn everything_after_the_program_is_its_arguments() {
        let shell = shell(&["-e", "cmd.exe", "/k", "dir /b", "-e", "--help", ""]);
        assert_eq!(shell.program, "cmd.exe");
        assert_eq!(shell.args, ["/k", "dir /b", "-e", "--help", ""]);
    }

    #[test]
    fn a_file_follows_dash_dash_config() {
        let asked = parse(&["--config", r"C:\settings\mine.toml"]).unwrap();
        assert_eq!(asked.config, Some(PathBuf::from(r"C:\settings\mine.toml")));
        assert_eq!(asked.shell, None);
        // A path is taken as it is written, spaces and all.
        let asked = parse(&["--config", "my settings.toml"]).unwrap();
        assert_eq!(asked.config, Some(PathBuf::from("my settings.toml")));
    }

    #[test]
    fn the_config_file_comes_before_the_program() {
        let asked = parse(&["--config", "mine.toml", "-e", "cmd.exe", "/k", "ver"]).unwrap();
        assert_eq!(asked.config, Some(PathBuf::from("mine.toml")));
        let shell = asked.shell.unwrap();
        assert_eq!(shell.program, "cmd.exe");
        assert_eq!(shell.args, ["/k", "ver"]);
    }

    #[test]
    fn after_the_program_dash_dash_config_is_the_programs_own() {
        let asked = parse(&["-e", "cmd.exe", "--config", "theirs.toml"]).unwrap();
        assert_eq!(asked.config, None);
        assert_eq!(asked.shell.unwrap().args, ["--config", "theirs.toml"]);

        // The program itself may be called anything.
        assert_eq!(shell(&["-e", "--config"]).program, "--config");
    }

    #[test]
    fn an_option_needs_what_follows_it() {
        for args in [&["-e"][..], &["--config"], &["--config", "mine.toml", "-e"]] {
            assert_eq!(parse(args), Err(UsageError), "{args:?}");
        }
    }

    #[test]
    fn anything_else_is_a_usage_error() {
        for args in [
            &["--help"][..],
            &["-h"],
            &["cmd.exe"],
            &["-x", "-e", "cmd.exe"],
            &[""],
            &["--config=mine.toml"],
            &["--config", "mine.toml", "cmd.exe"],
            &["--config", "one.toml", "--config", "two.toml"],
            // What follows the option is its file, whatever it looks like.
            &["--config", "-e", "cmd.exe"],
        ] {
            assert_eq!(parse(args), Err(UsageError), "{args:?}");
        }
    }

    #[test]
    fn the_error_is_one_line_of_usage() {
        let message = UsageError.to_string();
        assert!(message.starts_with("usage: ferterm"));
        assert!(message.contains("--config") && message.contains("-e"));
        assert_eq!(message.lines().count(), 1);
    }
}
