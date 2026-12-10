//! Profiles: what a tab can be opened with. A profile says what runs in a
//! pane and where, with which variables, and what becomes of the pane when
//! the program has ended.
//!
//! There are three kinds of them, and a pane has no use for telling them
//! apart:
//!
//! - those of the config file, written by the user;
//! - the shells that are found on the machine: PowerShell, the command
//!   prompt, every WSL distribution, Git Bash and the like;
//! - a connection typed into the list, `user@host:port`, which is a profile
//!   made on the spot.
//!
//! What a profile runs is a program, or an SSH connection. A connection is
//! the system's `ssh` run as a program with the arguments that the profile
//! comes to ([`Ssh::command_line`]): there is no SSH client in FerTerm, and
//! so no keys, passwords or host keys of its own either. Serial ports and
//! Telnet have a place in [`Run`], and a pane does not tell them apart from
//! a program either; nothing is added for them yet.
//!
//! Its parts, by what each one knows:
//!
//! - `ssh`: a connection, and the arguments of `ssh` that make it.
//! - `quick`: what is typed as a place to connect to.
//! - `detect`: which shells the machine has. Asks the machine through a
//!   [`Machine`] and has no other notion of it.
//! - `windows`: the Windows machine, which the registry, the environment
//!   and the file system are asked of.
//! - `catalog`: the profiles there are to choose from, the shells that are
//!   found among them only once they are asked for.
//!
//! This file is the profile itself. Nothing here starts a process or knows
//! of a terminal: `app` makes of a profile what it runs.

mod catalog;
mod detect;
mod quick;
mod ssh;
#[cfg(windows)]
mod windows;

use std::ffi::OsString;
use std::path::PathBuf;
use std::time::Duration;

pub use self::catalog::{Catalog, Detect};
pub use self::detect::{Hive, Machine, openssh, shells};
pub use self::quick::{Quick, parse as quick_connect};
pub use self::ssh::Ssh;
#[cfg(windows)]
pub use self::windows::{detect, ssh_program, this_machine};

/// A tab colour or any other: red, green and blue.
pub type Rgb = [u8; 3];

/// How long a program has to have run for `reconnect` to start it again
/// when it ends. One that ends sooner than this is more likely to end the
/// same way the next time than to be given a lasting connection, and is
/// kept as it is rather than restarted without end.
pub const RECONNECT_AFTER: Duration = Duration::from_secs(5);

/// What a pane can be started with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Profile {
    /// What the profile is called in the list and on the command line. Empty
    /// for what was not chosen from a list: the shell that a pane has when
    /// nothing else was asked for.
    pub name: String,
    /// What runs.
    pub run: Run,
    /// The directory it starts in. `None` is the directory of the program
    /// that starts it.
    pub directory: Option<PathBuf>,
    /// The variables it has on top of those it inherits, as name and value.
    pub env: Vec<(OsString, OsString)>,
    /// The colour of its tab, for the strip to use.
    pub tab_color: Option<Rgb>,
    /// The name of the colour scheme its panes are drawn in, for the
    /// window to use. Whether there is such a scheme is its business.
    pub color_scheme: Option<String>,
    /// What becomes of its pane when the program has ended.
    pub on_exit: OnExit,
}

/// What a profile runs.
///
/// A connection is a program with the arguments that make it: one more kind
/// of what runs is one more variant, and `Profile::describe` and
/// `Run::invocation` are where a variant is told.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Run {
    /// A program, by its path or by a name to be searched for, with its
    /// arguments.
    Program {
        program: OsString,
        args: Vec<OsString>,
    },
    /// A connection that the system's `ssh` makes.
    Ssh(Ssh),
}

/// What to run: a program and its arguments.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Invocation {
    pub program: OsString,
    pub args: Vec<OsString>,
}

impl Run {
    /// What starts it. For a connection that is `ssh`, where the machine
    /// has it, with the arguments of the connection.
    pub fn invocation(&self) -> Invocation {
        match self {
            Run::Program { program, args } => Invocation {
                program: program.clone(),
                args: args.clone(),
            },
            Run::Ssh(ssh) => Invocation {
                program: ssh_program(),
                args: ssh.command_line(),
            },
        }
    }

    /// Whether it is a connection to somewhere, which ends when the
    /// connection does, and not a program that its user closes. A
    /// connection that has dropped is one to make again, and any key does.
    pub fn is_connection(&self) -> bool {
        matches!(self, Run::Ssh(_))
    }
}

impl Profile {
    /// A profile that runs `program` with `args` and nothing else asked
    /// for: no name, the directory of the program that starts it, the
    /// variables it inherits.
    pub fn program(program: impl Into<OsString>, args: Vec<OsString>) -> Profile {
        Profile::running(Run::Program {
            program: program.into(),
            args,
        })
    }

    /// A profile that runs `run` and nothing else asked for.
    pub fn running(run: Run) -> Profile {
        Profile {
            name: String::new(),
            run,
            directory: None,
            env: Vec::new(),
            tab_color: None,
            color_scheme: None,
            on_exit: OnExit::default(),
        }
    }

    /// The connection that `ssh` is to make, called after where it goes.
    pub fn connecting(ssh: Ssh) -> Profile {
        Profile {
            name: ssh.target(),
            ..Profile::running(Run::Ssh(ssh))
        }
    }

    /// What it runs, in a line for a list: for a connection, `ssh` and
    /// where it goes, as `ssh me@host:22`, and for a program, its path and
    /// its arguments.
    pub fn describe(&self) -> String {
        match &self.run {
            Run::Program { program, args } => {
                let words = std::iter::once(program).chain(args);
                let words: Vec<_> = words.map(|word| word.to_string_lossy()).collect();
                words.join(" ")
            }
            Run::Ssh(ssh) => format!("ssh {}", ssh.target()),
        }
    }
}

/// What becomes of a pane when its program has ended.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum OnExit {
    /// The pane closes.
    Close,
    /// The pane stays, with a line that says the program ended and how, and
    /// that a key starts it again.
    Keep,
    /// A program that ended well, with the code 0, closes the pane, and
    /// one that did not keeps it. A connection keeps it whatever the code,
    /// so that one that has dropped can be made again.
    #[default]
    Auto,
    /// The program is started again at once, as if the key that `Keep`
    /// waits for had been pressed. One that ended less than
    /// [`RECONNECT_AFTER`] after it started is kept instead.
    Reconnect,
}

/// What a pane is to do with a program that has ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Then {
    Close,
    Keep,
    Restart,
}

impl OnExit {
    /// What there is to do for a program of `run` that ended with `code`,
    /// which is `None` where it is not known, `ran` after it was started.
    pub fn then(self, run: &Run, code: Option<u32>, ran: Duration) -> Then {
        match self {
            OnExit::Close => Then::Close,
            OnExit::Keep => Then::Keep,
            OnExit::Auto if run.is_connection() => Then::Keep,
            OnExit::Auto if code == Some(0) => Then::Close,
            OnExit::Auto => Then::Keep,
            OnExit::Reconnect if ran < RECONNECT_AFTER => Then::Keep,
            OnExit::Reconnect => Then::Restart,
        }
    }

    /// The word that the config file has for it.
    pub fn word(self) -> &'static str {
        match self {
            OnExit::Close => "close",
            OnExit::Keep => "keep",
            OnExit::Auto => "auto",
            OnExit::Reconnect => "reconnect",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn program() -> Run {
        Profile::program("cmd.exe", Vec::new()).run
    }

    fn connection() -> Run {
        Run::Ssh(Ssh::to("host"))
    }

    const LONG: Duration = RECONNECT_AFTER;
    const SHORT: Duration = Duration::from_millis(100);

    #[test]
    fn a_program_that_ended_well_closes_its_pane_under_auto() {
        let then = |code| OnExit::Auto.then(&program(), code, LONG);
        assert_eq!(then(Some(0)), Then::Close);
        assert_eq!(then(Some(1)), Then::Keep);
        assert_eq!(then(Some(0xC000_013A)), Then::Keep);
        assert_eq!(then(None), Then::Keep);
    }

    #[test]
    fn a_connection_is_kept_under_auto_whatever_the_code() {
        for code in [Some(0), Some(255), None] {
            assert_eq!(OnExit::Auto.then(&connection(), code, LONG), Then::Keep);
        }
    }

    #[test]
    fn close_and_keep_do_as_they_say_whatever_ended() {
        for run in [program(), connection()] {
            for code in [Some(0), Some(1), None] {
                for ran in [SHORT, LONG] {
                    assert_eq!(OnExit::Close.then(&run, code, ran), Then::Close);
                    assert_eq!(OnExit::Keep.then(&run, code, ran), Then::Keep);
                }
            }
        }
    }

    #[test]
    fn reconnect_starts_again_unless_it_ended_soon_after_it_started() {
        for run in [program(), connection()] {
            for code in [Some(0), Some(255), None] {
                assert_eq!(OnExit::Reconnect.then(&run, code, LONG), Then::Restart);
                assert_eq!(OnExit::Reconnect.then(&run, code, SHORT), Then::Keep);
            }
        }
        let just_short = RECONNECT_AFTER - Duration::from_millis(1);
        assert_eq!(
            OnExit::Reconnect.then(&program(), Some(1), just_short),
            Then::Keep
        );
    }

    #[test]
    fn auto_is_what_a_profile_has_unless_it_says_otherwise() {
        assert_eq!(OnExit::default(), OnExit::Auto);
        assert_eq!(
            Profile::program("cmd.exe", Vec::new()).on_exit,
            OnExit::Auto
        );
    }

    #[test]
    fn the_words_of_the_config_file_name_each_way() {
        let words: Vec<&str> = [OnExit::Close, OnExit::Keep, OnExit::Auto, OnExit::Reconnect]
            .into_iter()
            .map(OnExit::word)
            .collect();
        assert_eq!(words, ["close", "keep", "auto", "reconnect"]);
    }

    #[test]
    fn a_program_is_described_by_its_path_and_arguments() {
        let wsl = Profile::program("wsl.exe", vec!["-d".into(), "Ubuntu".into()]);
        assert_eq!(wsl.describe(), "wsl.exe -d Ubuntu");
        let bare = Profile::program(r"C:\Program Files\Git\bin\bash.exe", Vec::new());
        assert_eq!(bare.describe(), r"C:\Program Files\Git\bin\bash.exe");
    }

    #[test]
    fn a_connection_is_described_by_where_it_goes() {
        let ssh = Ssh {
            user: Some("me".into()),
            port: Some(22),
            ..Ssh::to("host")
        };
        let profile = Profile::connecting(ssh);
        assert_eq!(profile.describe(), "ssh me@host:22");
        assert_eq!(profile.name, "me@host:22");
    }

    #[test]
    fn a_program_runs_as_it_was_given() {
        let profile = Profile::program("cmd.exe", vec!["/k".into(), "ver".into()]);
        let run = profile.run.invocation();
        assert_eq!(run.program, "cmd.exe");
        assert_eq!(run.args, ["/k", "ver"]);
    }

    #[test]
    fn a_connection_runs_ssh_with_the_arguments_that_make_it() {
        let ssh = Ssh {
            port: Some(2222),
            ..Ssh::to("host")
        };
        let command = Run::Ssh(ssh.clone()).invocation();
        let program = command.program.to_string_lossy().to_lowercase();
        assert!(
            program == "ssh" || program.ends_with("ssh.exe"),
            "{program}"
        );
        assert_eq!(command.args, ssh.command_line());
    }
}
