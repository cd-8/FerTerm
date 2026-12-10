//! The command line.
//!
//! ```text
//! ferterm                          the user's shell, set up by the config file
//! ferterm --config <file>          set up by that file instead
//! ferterm --play <recording>       that recording, played in place of a shell
//! ferterm -e <program> [args...]   that program in place of the shell
//! ```
//!
//! They go together, `-e` last: whatever follows it and its program belongs
//! to the program. With `--play` the window opens on the recording, and the
//! shell, or the program of `-e`, is what runs in every pane opened after.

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
    /// The recording to play in the first pane, in place of running a shell
    /// there. It need not be in the folder that recordings are kept in.
    pub play: Option<PathBuf>,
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
        f.write_str(
            "usage: ferterm [--config <file>] [--play <recording>] [-e <program> [args...]]",
        )
    }
}

impl std::error::Error for UsageError {}

/// Reads `args`, the command line without the program's own name.
///
/// After `--config` and after `--play` comes the path of a file, and each
/// option is given once at most, in either order. After `-e` comes a
/// program and its arguments: everything that follows belongs to it, also
/// what looks like an option of this program.
pub fn parse(args: impl IntoIterator<Item = OsString>) -> Result<Args, UsageError> {
    let mut args = args.into_iter();
    let mut parsed = Args::default();
    while let Some(option) = args.next() {
        if option == "--config" && parsed.config.is_none() {
            parsed.config = Some(args.next().ok_or(UsageError)?.into());
        } else if option == "--play" && parsed.play.is_none() {
            parsed.play = Some(args.next().ok_or(UsageError)?.into());
        } else if option == "-e" {
            parsed.shell = Some(Shell {
                program: args.next().ok_or(UsageError)?,
                args: args.collect(),
                cwd: None,
                env: Vec::new(),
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
        assert_eq!((asked.config, asked.play, asked.shell), (None, None, None));
    }

    #[test]
    fn a_program_follows_dash_e() {
        let asked = parse(&["-e", "cmd.exe"]).unwrap();
        assert_eq!((asked.config, asked.play), (None, None));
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
        assert_eq!((asked.play, asked.shell), (None, None));
        // A path is taken as it is written, spaces and all.
        let asked = parse(&["--config", "my settings.toml"]).unwrap();
        assert_eq!(asked.config, Some(PathBuf::from("my settings.toml")));
    }

    #[test]
    fn a_recording_follows_dash_dash_play() {
        let asked = parse(&["--play", r"C:\casts\a demo.cast"]).unwrap();
        assert_eq!(asked.play, Some(PathBuf::from(r"C:\casts\a demo.cast")));
        assert_eq!((asked.config, asked.shell), (None, None));
        // Whatever it is called: what is in it is found out on playing it.
        let asked = parse(&["--play", "notes.txt"]).unwrap();
        assert_eq!(asked.play, Some(PathBuf::from("notes.txt")));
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
    fn the_options_go_together_in_either_order_before_the_program() {
        let one_way = [
            "--config",
            "mine.toml",
            "--play",
            "demo.cast",
            "-e",
            "cmd.exe",
        ];
        let other_way = [
            "--play",
            "demo.cast",
            "--config",
            "mine.toml",
            "-e",
            "cmd.exe",
        ];
        for args in [one_way, other_way] {
            let asked = parse(&args).unwrap();
            assert_eq!(asked.config, Some(PathBuf::from("mine.toml")), "{args:?}");
            assert_eq!(asked.play, Some(PathBuf::from("demo.cast")), "{args:?}");
            assert_eq!(asked.shell.unwrap().program, "cmd.exe", "{args:?}");
        }
        let asked = parse(&["--play", "demo.cast", "--config", "mine.toml"]).unwrap();
        assert_eq!(asked.shell, None);
        assert!(asked.config.is_some() && asked.play.is_some());
    }

    #[test]
    fn after_the_program_the_options_are_the_programs_own() {
        let asked = parse(&["-e", "cmd.exe", "--config", "theirs.toml"]).unwrap();
        assert_eq!(asked.config, None);
        assert_eq!(asked.shell.unwrap().args, ["--config", "theirs.toml"]);
        let asked = parse(&["-e", "cmd.exe", "--play", "theirs.cast"]).unwrap();
        assert_eq!(asked.play, None);
        assert_eq!(asked.shell.unwrap().args, ["--play", "theirs.cast"]);

        // The program itself may be called anything.
        assert_eq!(shell(&["-e", "--config"]).program, "--config");
        assert_eq!(shell(&["-e", "--play"]).program, "--play");
    }

    #[test]
    fn an_option_needs_what_follows_it() {
        for args in [
            &["-e"][..],
            &["--config"],
            &["--play"],
            &["--config", "mine.toml", "-e"],
            &["--config", "mine.toml", "--play"],
        ] {
            assert_eq!(parse(args), Err(UsageError), "{args:?}");
        }
    }

    #[test]
    fn anything_else_is_a_usage_error() {
        for args in [
            &["--help"][..],
            &["-h"],
            &["cmd.exe"],
            &["demo.cast"],
            &["-x", "-e", "cmd.exe"],
            &[""],
            &["--config=mine.toml"],
            &["--play=demo.cast"],
            &["--config", "mine.toml", "cmd.exe"],
            &["--config", "one.toml", "--config", "two.toml"],
            &["--play", "one.cast", "--play", "two.cast"],
            &["--play", "one.cast", "two.cast"],
            // What follows the option is its file, whatever it looks like.
            &["--config", "-e", "cmd.exe"],
            &["--play", "-e", "cmd.exe"],
        ] {
            assert_eq!(parse(args), Err(UsageError), "{args:?}");
        }
    }

    #[test]
    fn the_error_is_one_line_of_usage() {
        let message = UsageError.to_string();
        assert!(message.starts_with("usage: ferterm"));
        assert!(message.contains("--config") && message.contains("-e"));
        assert!(message.contains("--play <recording>"));
        assert_eq!(message.lines().count(), 1);
    }
}
