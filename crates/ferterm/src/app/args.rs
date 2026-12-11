//! The command line.
//!
//! ```text
//! ferterm                          the user's shell, set up by the config file
//! ferterm --config <file>          set up by that file instead
//! ferterm --profile <name>         the first tab opens with that profile
//! ferterm --cwd <directory>        the first pane starts in that directory
//! ferterm --play <recording>       that recording, played in place of a shell
//! ferterm -e <program> [args...]   that program in place of the shell
//! ferterm --no-restore             the tabs of the last run are not opened again
//! ```
//!
//! They go together, `-e` last: whatever follows it and its program belongs
//! to the program. With `--play` the window opens on the recording, and the
//! shell, or the program of `-e`, is what runs in every pane opened after;
//! `--profile` and `--cwd` are for a first pane that has a shell, and are
//! of no use beside `--play`.
//!
//! The tabs that were open when the program last ran are opened again
//! unless the settings say not to (`[session] restore`), and unless the
//! command line asks for something of its own for the first tab: any of
//! `--play`, `--profile`, `--cwd` and `-e`, or `--no-restore`, which asks
//! for nothing else. Such a window neither opens the tabs of the last run
//! nor writes down its own, so that it does not take their place. Another
//! window of the program is started with `--no-restore`.
//!
//! `--cwd` is what the installer's "Open in FerTerm" entry of the folder
//! menu gives the folder it was used on. A folder that is a drive's root
//! reaches the program as `C:"`, since the backslash before the closing
//! quote of `"C:\"` escapes it: the quote is dropped and the root is put
//! back.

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
    /// The name of the profile that the first tab is opened with, in place
    /// of the one that new tabs are opened with.
    pub profile: Option<String>,
    /// The directory that the first pane starts in, in place of the one
    /// its profile has. Whether it is one is not looked into here.
    pub cwd: Option<PathBuf>,
    /// The program to run in every pane, with its arguments, in place of
    /// the one the settings name. It runs in the directory the terminal was
    /// started in.
    pub shell: Option<Shell>,
    /// The tabs of the last run are not to be opened again, and the tabs
    /// of this one are not written down.
    pub no_restore: bool,
}

impl Args {
    /// Whether the command line leaves the first tab to the settings and to
    /// what the last run left: it asks for no recording, profile, folder or
    /// program of its own and for no fresh start. Only then are the tabs
    /// of the last run opened again, and the tabs of this run kept for the
    /// next.
    pub fn is_plain(&self) -> bool {
        let asked = self.play.is_some()
            || self.profile.is_some()
            || self.cwd.is_some()
            || self.shell.is_some();
        !(asked || self.no_restore)
    }
}

/// The command line is not one of the forms this program has. Displays as
/// the line that lists them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UsageError;

impl fmt::Display for UsageError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(
            "usage: ferterm [--config <file>] [--profile <name>] [--cwd <directory>] \
             [--play <recording>] [--no-restore] [-e <program> [args...]]",
        )
    }
}

impl std::error::Error for UsageError {}

/// Reads `args`, the command line without the program's own name.
///
/// After `--config` and after `--play` comes the path of a file, after
/// `--profile` the name of a profile and after `--cwd` a directory, and each
/// option, `--no-restore` which takes nothing included, is given once at
/// most, in any order. After `-e` comes a program
/// and its arguments: everything that follows belongs to it, also what looks
/// like an option of this program.
pub fn parse(args: impl IntoIterator<Item = OsString>) -> Result<Args, UsageError> {
    let mut args = args.into_iter();
    let mut parsed = Args::default();
    while let Some(option) = args.next() {
        if option == "--config" && parsed.config.is_none() {
            parsed.config = Some(args.next().ok_or(UsageError)?.into());
        } else if option == "--play" && parsed.play.is_none() {
            parsed.play = Some(args.next().ok_or(UsageError)?.into());
        } else if option == "--profile" && parsed.profile.is_none() {
            let name = args.next().ok_or(UsageError)?;
            parsed.profile = Some(name.to_string_lossy().into_owned());
        } else if option == "--cwd" && parsed.cwd.is_none() {
            parsed.cwd = Some(directory(args.next().ok_or(UsageError)?));
        } else if option == "--no-restore" && !parsed.no_restore {
            parsed.no_restore = true;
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

/// The directory that `--cwd` is given, as it was meant.
///
/// A path that ends in a backslash and is put in quotes, as `"C:\"` is by
/// a menu of the shell, ends in `\"`, which is a quote that is part of the
/// argument and not its end: what arrives is the path without that
/// backslash and with the quote, and the end of the command line as its
/// end. The quote is dropped. What is left of a drive's root is `C:`, the
/// current directory of the drive, so the backslash that made it the root
/// is put back.
fn directory(arg: OsString) -> PathBuf {
    let Some(text) = arg.to_str().and_then(|text| text.strip_suffix('"')) else {
        return arg.into();
    };
    let mut path = text.to_owned();
    if matches!(path.as_bytes(), [letter, b':'] if letter.is_ascii_alphabetic()) {
        path.push('\\');
    }
    path.into()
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
        assert_eq!((asked.profile, asked.cwd), (None, None));
        assert!(!asked.no_restore);
    }

    #[test]
    fn dash_dash_no_restore_takes_nothing_and_is_given_once() {
        let asked = parse(&["--no-restore"]).unwrap();
        assert!(asked.no_restore);
        assert_eq!((asked.config, asked.play, asked.profile), (None, None, None));
        // With the others, before the program, in any order.
        let asked = parse(&["--config", "a.toml", "--no-restore", "-e", "cmd.exe"]).unwrap();
        assert!(asked.no_restore && asked.config.is_some() && asked.shell.is_some());
        // After the program it is the program's own.
        let asked = parse(&["-e", "cmd.exe", "--no-restore"]).unwrap();
        assert!(!asked.no_restore);
        assert_eq!(asked.shell.unwrap().args, ["--no-restore"]);
        assert_eq!(parse(&["--no-restore", "--no-restore"]), Err(UsageError));
        assert_eq!(parse(&["--no-restore=true"]), Err(UsageError));
    }

    #[test]
    fn only_a_command_line_that_asks_for_nothing_of_its_own_restores_and_writes_the_tabs() {
        for plain in [&[][..], &["--config", "a.toml"]] {
            assert!(parse(plain).unwrap().is_plain(), "{plain:?}");
        }
        for asked in [
            &["--no-restore"][..],
            &["--play", "a.cast"],
            &["--profile", "p"],
            &["--cwd", "C:\\x"],
            &["-e", "cmd.exe"],
            &["--config", "a.toml", "--cwd", "C:\\x"],
        ] {
            assert!(!parse(asked).unwrap().is_plain(), "{asked:?}");
        }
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
    fn a_name_follows_dash_dash_profile_and_a_directory_dash_dash_cwd() {
        let asked = parse(&[
            "--profile",
            "WSL: Ubuntu",
            "--cwd",
            r"C:\Users\me\my projects",
        ])
        .unwrap();
        assert_eq!(asked.profile.as_deref(), Some("WSL: Ubuntu"));
        assert_eq!(asked.cwd, Some(PathBuf::from(r"C:\Users\me\my projects")));
        assert_eq!((asked.config, asked.play, asked.shell), (None, None, None));
        // Whatever the name is: whether a profile has it is found out on
        // opening the tab.
        assert_eq!(
            parse(&["--profile", ""]).unwrap().profile.as_deref(),
            Some("")
        );
        // Together with the others, in any order, before the program.
        let asked = parse(&[
            "--cwd",
            "D:\\x",
            "--config",
            "a.toml",
            "--profile",
            "p",
            "-e",
            "cmd.exe",
            "--cwd",
        ])
        .unwrap();
        assert_eq!(asked.profile.as_deref(), Some("p"));
        assert_eq!(asked.cwd, Some(PathBuf::from("D:\\x")));
        assert_eq!(asked.shell.unwrap().args, ["--cwd"]);
    }

    #[test]
    fn a_folder_is_taken_with_or_without_a_backslash_at_its_end() {
        for (given, meant) in [
            (r"C:\Users\me", r"C:\Users\me"),
            (r"C:\Users\me\", r"C:\Users\me\"),
            (r"C:\", r"C:\"),
            (r"\\server\share\", r"\\server\share\"),
            ("relative", "relative"),
        ] {
            assert_eq!(
                parse(&["--cwd", given]).unwrap().cwd,
                Some(PathBuf::from(meant)),
                "{given}"
            );
        }
    }

    /// `"C:\"` on a command line is `C:"`: the backslash escapes the quote.
    #[test]
    fn the_quote_that_a_trailing_backslash_leaves_is_dropped_and_a_drives_root_put_back() {
        for (given, meant) in [
            ("C:\"", r"C:\"),
            ("d:\"", r"d:\"),
            // A folder of a drive loses its backslash, and needs none.
            ("C:\\Users\\me\"", r"C:\Users\me"),
            ("C:\\My Projects\"", r"C:\My Projects"),
            // One quote at most.
            ("C:\"\"", "C:\""),
        ] {
            assert_eq!(
                parse(&["--cwd", given]).unwrap().cwd,
                Some(PathBuf::from(meant)),
                "{given}"
            );
        }
        // A quote that is not at the end is part of the name.
        let inside = parse(&["--cwd", "a\"b"]).unwrap().cwd;
        assert_eq!(inside, Some(PathBuf::from("a\"b")));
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
            &["--profile"],
            &["--cwd"],
            &["--cwd", "C:\\", "--profile"],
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
            &["--profile", "one", "--profile", "two"],
            &["--cwd", "C:\\one", "--cwd", "C:\\two"],
            &["--profile=one"],
            &["--cwd=C:\\"],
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
        assert!(message.contains("--profile <name>") && message.contains("--cwd <directory>"));
        assert!(message.contains("--no-restore"));
        assert_eq!(message.lines().count(), 1);
    }
}
