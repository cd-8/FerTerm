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
//! What a profile runs is a program, an SSH connection, a Telnet connection
//! or a serial port. An SSH connection is the system's `ssh` run as a
//! program with the arguments that the profile comes to
//! ([`Ssh::command_line`]): there is no SSH client in FerTerm, and so no
//! keys, passwords or host keys of its own either. A Telnet connection and a
//! serial port are not programs, and have the shape of one for a pane all the
//! same: what is typed goes to them and what they send is shown. A pane
//! does not tell the four apart, except for the few things that only a
//! program has, and the conversions that only a serial port has.
//!
//! This file and the two that describe a connection, `telnet` and `serial`,
//! use the `serial` module's settings and newline conversions as plain
//! values, so that a profile says what a port is opened with in the words
//! that the port takes. That is all they use of it: nothing here opens a
//! port or makes a connection, and `app` does both.
//!
//! Its parts, by what each one knows:
//!
//! - `ssh`: a connection, and the arguments of `ssh` that make it.
//! - `telnet`: where a Telnet connection goes.
//! - `serial`: a serial port, and how what goes through it is treated.
//! - `login`: what a profile sends in answer to what its program prints, as a
//!   script of steps, and the matcher that follows one.
//! - `quick`: what is typed as a place to connect to: SSH, Telnet or a COM
//!   port.
//! - `detect`: which shells the machine has. Asks the machine through a
//!   [`Machine`] and has no other notion of it.
//! - `windows`: the Windows machine, which the registry, the environment
//!   and the file system are asked of.
//! - `catalog`: the profiles there are to choose from, the shells that are
//!   found among them only once they are asked for, and the serial ports
//!   that are there whenever the list is.
//! - `title`: whether a title is only the name of the program that a profile
//!   runs, which is what a console reports before the program sets one of
//!   its own.
//!
//! This file is the profile itself. Nothing here starts a process or knows
//! of a terminal: `app` makes of a profile what it runs.

mod catalog;
mod detect;
mod login;
mod quick;
mod serial;
mod ssh;
mod telnet;
mod title;
#[cfg(windows)]
mod windows;

use std::ffi::OsString;
use std::path::PathBuf;
use std::time::Duration;

pub use self::catalog::{Catalog, Detect};
pub use self::login::{LoginStep, Script};
pub use self::quick::parse as quick_connect;
pub use self::serial::Serial;
pub use self::ssh::Ssh;
pub use self::telnet::Telnet;
#[cfg(windows)]
pub use self::windows::{detect, serial_ports, ssh_program};

/// A tab colour or any other: red, green and blue.
pub type Rgb = [u8; 3];

/// What stands between the group of a profile and its name where a list shows
/// both: a single right-pointing angle quotation mark.
const GROUP_MARK: char = '\u{203a}';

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
    /// The group the config file lists it in, if it names one: the profiles
    /// of a group are listed together, with the group before their names.
    pub group: Option<String>,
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
    /// Whether the tab of its pane shows the title that the program sets.
    /// If not, the tab keeps the name of the profile, whatever is set.
    pub dynamic_title: bool,
    /// What becomes of its pane when the program has ended.
    pub on_exit: OnExit,
    /// What it sends, in answer to what its program prints, once it has
    /// started: see [`LoginStep`]. Plain text, and no place for a secret.
    pub login_script: Vec<LoginStep>,
}

/// What a profile runs.
///
/// One more kind of what runs is one more variant, and `Run::invocation`,
/// `Run::is_connection`, `Run::target` and `Profile::describe` are where a
/// variant is told.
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
    /// A Telnet connection, made by FerTerm itself.
    Telnet(Telnet),
    /// A serial port, opened by FerTerm itself.
    Serial(Serial),
}

/// What to run: a program and its arguments.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Invocation {
    pub program: OsString,
    pub args: Vec<OsString>,
}

impl Run {
    /// What starts it, if it is started as a program: for a program that is
    /// itself, and for an SSH connection `ssh`, where the machine has it,
    /// with the arguments of the connection. A Telnet connection and a
    /// serial port are not started as programs, and have none.
    pub fn invocation(&self) -> Option<Invocation> {
        match self {
            Run::Program { program, args } => Some(Invocation {
                program: program.clone(),
                args: args.clone(),
            }),
            Run::Ssh(ssh) => Some(Invocation {
                program: ssh_program(),
                args: ssh.command_line(),
            }),
            Run::Telnet(_) | Run::Serial(_) => None,
        }
    }

    /// What to call what is started, for the user to be told that it
    /// cannot be: the program, or where the connection goes.
    pub fn starts(&self) -> OsString {
        match (self.invocation(), self) {
            (Some(invocation), _) => invocation.program,
            (None, Run::Telnet(telnet)) => telnet.target().into(),
            (None, Run::Serial(serial)) => serial.target().into(),
            (None, _) => OsString::new(),
        }
    }

    /// Whether it is a connection to somewhere, which ends when the
    /// connection does, and not a program that its user closes. A
    /// connection that has dropped is one to make again, and any key does.
    /// A serial port is one too: the cable can be pulled.
    pub fn is_connection(&self) -> bool {
        !matches!(self, Run::Program { .. })
    }

    /// Where it goes, as a person reads it: `me@host:22`, `host:23`,
    /// `COM3`; for a program, its path.
    pub fn target(&self) -> String {
        match self {
            Run::Program { program, .. } => program.to_string_lossy().into_owned(),
            Run::Ssh(ssh) => ssh.target(),
            Run::Telnet(telnet) => telnet.target(),
            Run::Serial(serial) => serial.target().to_owned(),
        }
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
            group: None,
            run,
            directory: None,
            env: Vec::new(),
            tab_color: None,
            color_scheme: None,
            dynamic_title: true,
            on_exit: OnExit::default(),
            login_script: Vec::new(),
        }
    }

    /// The connection that `ssh` is to make, called after where it goes.
    pub fn connecting(ssh: Ssh) -> Profile {
        Profile::connection(Run::Ssh(ssh))
    }

    /// The connection that `run` is, called after where it goes: that of
    /// `ssh`, a Telnet connection or a serial port.
    pub fn connection(run: Run) -> Profile {
        Profile {
            name: run.target(),
            ..Profile::running(run)
        }
    }

    /// What it is called in a list: its name, with its group before it,
    /// where it has one, as `Work › build`. A list that is typed into finds
    /// the group too, as it is a part of this.
    pub fn listed_as(&self) -> String {
        match self.group.as_deref().map(str::trim) {
            Some(group) if !group.is_empty() => format!("{group} {GROUP_MARK} {}", self.name),
            _ => self.name.clone(),
        }
    }

    /// What it runs, in a line for a list: for a connection, what makes it
    /// and where it goes, as `ssh me@host:22`, `telnet host:23` and `serial
    /// COM3 115200 8N1`, and for a program, its path and its arguments.
    pub fn describe(&self) -> String {
        match &self.run {
            Run::Program { program, args } => {
                let words = std::iter::once(program).chain(args);
                let words: Vec<_> = words.map(|word| word.to_string_lossy()).collect();
                words.join(" ")
            }
            Run::Ssh(ssh) => format!("ssh {}", ssh.target()),
            Run::Telnet(telnet) => format!("telnet {}", telnet.target()),
            Run::Serial(serial) => format!("serial {}", serial.line()),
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
    /// so that one that has dropped can be made again: that goes for an
    /// SSH connection, a Telnet connection and a serial port.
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
    fn a_list_shows_the_group_of_a_profile_before_its_name() {
        let build = Profile {
            name: "build".to_owned(),
            ..Profile::program("ssh", Vec::new())
        };
        assert_eq!(build.listed_as(), "build");
        let grouped = |group: &str| Profile {
            group: Some(group.to_owned()),
            ..build.clone()
        };
        assert_eq!(grouped("Work").listed_as(), "Work \u{203a} build");
        // A group of blanks is none.
        assert_eq!(grouped("  ").listed_as(), "build");
        assert_eq!(grouped("").listed_as(), "build");
    }

    #[test]
    fn a_program_runs_as_it_was_given() {
        let profile = Profile::program("cmd.exe", vec!["/k".into(), "ver".into()]);
        let run = profile.run.invocation().unwrap();
        assert_eq!(run.program, "cmd.exe");
        assert_eq!(run.args, ["/k", "ver"]);
    }

    #[test]
    fn a_connection_runs_ssh_with_the_arguments_that_make_it() {
        let ssh = Ssh {
            port: Some(2222),
            ..Ssh::to("host")
        };
        let command = Run::Ssh(ssh.clone()).invocation().unwrap();
        let program = command.program.to_string_lossy().to_lowercase();
        assert!(
            program == "ssh" || program.ends_with("ssh.exe"),
            "{program}"
        );
        assert_eq!(command.args, ssh.command_line());
    }

    fn telnet() -> Run {
        Run::Telnet(Telnet {
            port: 2323,
            ..Telnet::to("example.org")
        })
    }

    fn serial() -> Run {
        Run::Serial(Serial::on("COM3"))
    }

    #[test]
    fn a_telnet_connection_and_a_serial_port_are_connections_and_a_program_is_not() {
        assert!(!program().is_connection());
        for run in [connection(), telnet(), serial()] {
            assert!(run.is_connection(), "{run:?}");
        }
    }

    #[test]
    fn a_telnet_connection_and_a_serial_port_are_no_programs_to_start() {
        assert_eq!(telnet().invocation(), None);
        assert_eq!(serial().invocation(), None);
        assert_eq!(telnet().starts(), "example.org:2323");
        assert_eq!(serial().starts(), "COM3");
        assert_eq!(program().starts(), "cmd.exe");
    }

    #[test]
    fn a_telnet_connection_and_a_serial_port_are_described_by_where_they_go() {
        assert_eq!(
            Profile::running(telnet()).describe(),
            "telnet example.org:2323"
        );
        assert_eq!(
            Profile::running(serial()).describe(),
            "serial COM3 115200 8N1"
        );
    }

    #[test]
    fn a_connection_is_called_after_where_it_goes() {
        assert_eq!(Profile::connection(telnet()).name, "example.org:2323");
        assert_eq!(Profile::connection(serial()).name, "COM3");
        assert_eq!(Profile::connection(connection()).name, "host");
        assert_eq!(Profile::connection(telnet()).on_exit, OnExit::Auto);
    }

    #[test]
    fn under_auto_a_telnet_connection_and_a_serial_port_are_kept_whatever_the_code() {
        for run in [telnet(), serial()] {
            for code in [Some(0), Some(1), None] {
                assert_eq!(OnExit::Auto.then(&run, code, LONG), Then::Keep);
            }
        }
    }
}
