//! The profiles of the config file, as the file writes them.
//!
//! A `[[profiles]]` table is a profile: what to run in a pane, where, with
//! which variables, and what to do when it has ended; or a Telnet
//! connection, or a serial port. These are the file's own terms and no more:
//! strings as written, and the checks that the file itself can make. That a
//! host is one that `ssh` can be asked for, and that a frame is one that a
//! serial port has, is for the app, which turns these into the profiles that
//! panes are started with; [`Warning::profile`] is how it says so in the
//! file's place.
//!
//! Some keys are for one kind of profile or for a few: [`KEY_KINDS`] says
//! which, and a key that a profile does not have is warned of and ignored.
//! The same name can mean two things: `port` is a number for an SSH or a
//! Telnet connection and the name of the port for a serial one, and which it
//! is, is known only once the table's `type` has been read.
//!
//! [`Warning::profile`]: super::Warning::profile

use super::layout::{Keys, Takes};
use super::settings::{Rgb, Settings};

/// What becomes of a pane when its program has ended.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum OnExit {
    /// The pane closes.
    Close,
    /// The pane stays, with a line that says the program ended, and a key
    /// starts it again.
    Keep,
    /// The pane closes if the program ended with the code 0, and stays if
    /// it did not. A connection stays whatever the code.
    #[default]
    Auto,
    /// The program is started again at once, unless it ended soon after it
    /// was started.
    Reconnect,
}

impl OnExit {
    /// Every one, in the order of the words of the file.
    pub(super) const ALL: [OnExit; 4] =
        [OnExit::Close, OnExit::Keep, OnExit::Auto, OnExit::Reconnect];

    /// The words the file has for each, in the order of [`OnExit::ALL`].
    pub(super) const WORDS: &'static [&'static str] = &["close", "keep", "auto", "reconnect"];
}

/// The line of the file that a thing is on, counted from one, for a
/// warning about it. `None` for a thing that no file holds.
///
/// Two of them are always equal, so that two things differ by what they
/// are and not by where in the file they were written.
#[derive(Clone, Copy, Debug, Default)]
pub struct Place(pub Option<usize>);

impl PartialEq for Place {
    fn eq(&self, _: &Place) -> bool {
        true
    }
}

impl Eq for Place {}

/// What a profile runs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Kind {
    /// A program of this machine: `program` and `args`.
    #[default]
    Program,
    /// A connection through the system's `ssh`: the keys of
    /// [`Profile::ssh`], and `args` as more arguments for `ssh`.
    Ssh,
    /// A Telnet connection: the `host` and the `port` of [`Profile::ssh`],
    /// which are the only keys of a connection that it has.
    Telnet,
    /// A serial port: the keys of [`Profile::serial`].
    Serial,
}

/// A profile as the file has it.
///
/// Every profile in the settings that were loaded has a name that no other
/// has, ignoring case, and what its kind needs: a program, or a host.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Profile {
    /// The line the profile starts on.
    pub place: Place,
    /// What the profile is called. At least one character that is not a
    /// blank.
    pub name: String,
    /// The group the profile is listed in, as "Work" or "Lab": profiles of a
    /// group are listed together, under its name. `None` is no group. In a
    /// profile that was read it has at least one character that is not a
    /// blank, and none around it: a group that is empty or only blanks is
    /// warned of and left out.
    pub group: Option<String>,
    pub kind: Kind,
    /// The executable of a program profile: a path, or a file name to
    /// search for the way the platform does.
    pub program: Option<String>,
    /// The arguments of the program, one each; or, for a connection, more
    /// arguments for `ssh`.
    pub args: Vec<String>,
    /// The directory the program starts in. `None` is the directory that
    /// FerTerm was started in.
    pub directory: Option<String>,
    /// The variables it has on top of those it inherits, as name and value.
    /// No name is empty or has an `=` or a NUL character in it, and no
    /// value has a NUL character.
    pub env: Vec<(String, String)>,
    /// The colour of its tab.
    pub tab_color: Option<Rgb>,
    /// The colour scheme of its panes, by name.
    pub color_scheme: Option<String>,
    /// Whether the tab of its pane shows the title that the program sets.
    /// `None` is the usual, which is that it does.
    pub dynamic_title: Option<bool>,
    /// What becomes of its pane when the program has ended. `None` is what
    /// `[shell]` says.
    pub on_exit: Option<OnExit>,
    /// What to send in answer to what the program prints, once it has
    /// started, step by step. Plain text, as the file has it.
    pub login_script: Vec<LoginStep>,
    /// What a connection needs. Not used by a program profile. Of a Telnet
    /// connection, which is only a host and a port, they are the `host` and
    /// the `port`.
    pub ssh: Connection,
    /// What a serial port needs. Not used by any other kind.
    pub serial: Serial,
}

/// One step of a login script, as the file writes it: what to wait for in
/// what the program prints, and what to send when it comes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LoginStep {
    pub expect: String,
    pub send: String,
    /// Whether the step may never come.
    pub optional: bool,
}

/// The keys of a connection.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Connection {
    pub host: String,
    pub port: Option<u16>,
    pub user: Option<String>,
    pub identity_file: Option<String>,
    pub jump_host: Option<String>,
    pub local_forwards: Vec<String>,
    pub remote_forwards: Vec<String>,
    pub dynamic_forwards: Vec<String>,
    pub agent_forwarding: bool,
    pub x11: bool,
    pub keepalive: Option<u32>,
}

/// The keys of a serial port, as written: the words are those that the
/// `serial` module reads, which is for the app to do and to warn of.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Serial {
    /// The name of the port: `COM3`. Empty where there is none.
    pub port: String,
    /// The speed, in bits per second. `None` is the usual, 115200.
    pub baud: Option<u32>,
    /// The data bits, the parity and the stop bits in one, as in `8N1`.
    pub frame: Option<String>,
    /// The data bits, as a number written as text: `8`.
    pub data_bits: Option<String>,
    pub parity: Option<String>,
    /// The stop bits, as a number written as text: `1`, `1.5` or `2`.
    pub stop_bits: Option<String>,
    pub flow_control: Option<String>,
    /// What every new line that is typed is sent as, or `None` for as it is.
    pub input_newline: Option<String>,
    /// What is done to the new lines that arrive.
    pub output_newline: Option<String>,
    /// Whether what is typed is shown as well.
    pub local_echo: bool,
    /// Whether what arrives is shown as a hexadecimal dump.
    pub hex_output: bool,
}

impl Kind {
    /// Every one, in the order of the words of [`KINDS`].
    pub(super) const ALL: [Kind; 4] = [Kind::Program, Kind::Ssh, Kind::Telnet, Kind::Serial];

    /// The word that the file has for it, as `type` takes it.
    pub fn word(self) -> &'static str {
        match self {
            Kind::Program => KINDS[0],
            Kind::Ssh => KINDS[1],
            Kind::Telnet => KINDS[2],
            Kind::Serial => KINDS[3],
        }
    }
}

impl Settings {
    /// The profile that is being read. The reader starts one with every
    /// `[[profiles]]` table before the keys of that table are, so the last
    /// is the one; if there is none it starts one, rather than fail.
    pub(super) fn row(&mut self) -> &mut Profile {
        if self.profiles.is_empty() {
            self.profiles.push(Profile::default());
        }
        let last = self.profiles.len() - 1;
        &mut self.profiles[last]
    }
}

impl Settings {
    /// The step of a login script that is being read: the last step of the
    /// profile that is being read. The reader adds a step to the script
    /// before it reads the keys of its table, so the last is the one; if
    /// there is none it starts one, rather than fail.
    pub(super) fn step(&mut self) -> &mut LoginStep {
        let steps = &mut self.row().login_script;
        if steps.is_empty() {
            steps.push(LoginStep::default());
        }
        let last = steps.len() - 1;
        &mut steps[last]
    }
}

/// A string setting that is left empty is one that is not set.
fn given(text: String) -> Option<String> {
    (!text.is_empty()).then_some(text)
}

/// The words for what a `[[profiles]]` table has for `type`.
pub(super) const KINDS: &[&str] = &["local", "ssh", "telnet", "serial"];

/// The kinds of profile that have each key that not every kind has, as a
/// pair of the key and the kinds. A profile that has a key of one of these
/// and is not of one of its kinds is warned of the key, which is ignored.
/// The keys that are not here are every profile's.
pub(super) const KEY_KINDS: &[(&str, &[Kind])] = &[
    ("program", &[Kind::Program]),
    ("args", &[Kind::Program, Kind::Ssh]),
    ("directory", &[Kind::Program, Kind::Ssh]),
    ("env", &[Kind::Program, Kind::Ssh]),
    ("host", &[Kind::Ssh, Kind::Telnet]),
    ("port", &[Kind::Ssh, Kind::Telnet, Kind::Serial]),
    ("user", &[Kind::Ssh]),
    ("identity_file", &[Kind::Ssh]),
    ("jump_host", &[Kind::Ssh]),
    ("local_forwards", &[Kind::Ssh]),
    ("remote_forwards", &[Kind::Ssh]),
    ("dynamic_forwards", &[Kind::Ssh]),
    ("agent_forwarding", &[Kind::Ssh]),
    ("x11", &[Kind::Ssh]),
    ("keepalive", &[Kind::Ssh]),
    ("baud", &[Kind::Serial]),
    ("frame", &[Kind::Serial]),
    ("data_bits", &[Kind::Serial]),
    ("parity", &[Kind::Serial]),
    ("stop_bits", &[Kind::Serial]),
    ("flow_control", &[Kind::Serial]),
    ("input_newline", &[Kind::Serial]),
    ("output_newline", &[Kind::Serial]),
    ("local_echo", &[Kind::Serial]),
    ("hex_output", &[Kind::Serial]),
];

/// The kinds that have the key `name`, or `None` where every kind has it.
pub(super) fn kinds_with(name: &str) -> Option<&'static [Kind]> {
    KEY_KINDS
        .iter()
        .find(|(key, _)| *key == name)
        .map(|(_, kinds)| *kinds)
}

/// The kinds `kinds` as the words of a warning say them: "`type = \"ssh\"`",
/// "`type = \"ssh\"` or `type = \"telnet\"`".
pub(super) fn only(kinds: &[Kind]) -> String {
    let words: Vec<String> = kinds
        .iter()
        .map(|kind| format!("`type = \"{}\"`", kind.word()))
        .collect();
    match words.split_last() {
        Some((last, rest)) if !rest.is_empty() => format!("{} or {last}", rest.join(", ")),
        _ => words.join(""),
    }
}

/// The keys of a `[[profiles]]` table, in the order the example file lists
/// them.
pub(super) const PROFILE: Keys = &[
    ("name", Takes::Text(|s, name| s.row().name = name)),
    // As written: a group that is blank is told of, once the profile is read.
    (
        "group",
        Takes::Text(|s, group| s.row().group = Some(group)),
    ),
    (
        "type",
        Takes::Choice(KINDS, |s, word| s.row().kind = Kind::ALL[word]),
    ),
    (
        "program",
        Takes::Text(|s, program| s.row().program = given(program)),
    ),
    ("args", Takes::Texts(|s, args| s.row().args = args)),
    (
        "directory",
        Takes::Text(|s, directory| s.row().directory = given(directory)),
    ),
    ("env", Takes::Pairs(|s, pairs| s.row().env = pairs)),
    (
        "tab_color",
        Takes::Tint(|s, color| s.row().tab_color = Some(color)),
    ),
    (
        "color_scheme",
        Takes::Text(|s, name| s.row().color_scheme = given(name)),
    ),
    (
        "dynamic_title",
        Takes::Flag(|s, on| s.row().dynamic_title = Some(on)),
    ),
    (
        "on_exit",
        Takes::Choice(OnExit::WORDS, |s, word| {
            s.row().on_exit = Some(OnExit::ALL[word]);
        }),
    ),
    ("login_script", Takes::Steps(STEP)),
    ("host", Takes::Text(|s, host| s.row().ssh.host = host)),
    (
        "port",
        Takes::CountOrText(
            1..=65535,
            |s, port| s.row().ssh.port = Some(port as u16),
            |s, port| s.row().serial.port = port,
        ),
    ),
    (
        "user",
        Takes::Text(|s, user| s.row().ssh.user = given(user)),
    ),
    (
        "identity_file",
        Takes::Text(|s, path| s.row().ssh.identity_file = given(path)),
    ),
    (
        "jump_host",
        Takes::Text(|s, host| s.row().ssh.jump_host = given(host)),
    ),
    (
        "local_forwards",
        Takes::Texts(|s, forwards| s.row().ssh.local_forwards = forwards),
    ),
    (
        "remote_forwards",
        Takes::Texts(|s, forwards| s.row().ssh.remote_forwards = forwards),
    ),
    (
        "dynamic_forwards",
        Takes::Texts(|s, forwards| s.row().ssh.dynamic_forwards = forwards),
    ),
    (
        "agent_forwarding",
        Takes::Flag(|s, on| s.row().ssh.agent_forwarding = on),
    ),
    ("x11", Takes::Flag(|s, on| s.row().ssh.x11 = on)),
    (
        "keepalive",
        Takes::Count(1..=3600, |s, seconds| {
            s.row().ssh.keepalive = Some(seconds as u32);
        }),
    ),
    (
        "baud",
        Takes::Count(1..=4_294_967_295, |s, baud| {
            s.row().serial.baud = Some(baud as u32);
        }),
    ),
    (
        "frame",
        Takes::Text(|s, frame| s.row().serial.frame = given(frame)),
    ),
    (
        "data_bits",
        Takes::Count(5..=8, |s, bits| {
            s.row().serial.data_bits = Some(bits.to_string());
        }),
    ),
    (
        "parity",
        Takes::Text(|s, parity| s.row().serial.parity = given(parity)),
    ),
    (
        "stop_bits",
        Takes::Number(1.0..=2.0, |s, bits| {
            s.row().serial.stop_bits = Some(bits.to_string());
        }),
    ),
    (
        "flow_control",
        Takes::Text(|s, flow| s.row().serial.flow_control = given(flow)),
    ),
    (
        "input_newline",
        Takes::Text(|s, newline| s.row().serial.input_newline = given(newline)),
    ),
    (
        "output_newline",
        Takes::Text(|s, newline| s.row().serial.output_newline = given(newline)),
    ),
    (
        "local_echo",
        Takes::Flag(|s, echo| s.row().serial.local_echo = echo),
    ),
    (
        "hex_output",
        Takes::Flag(|s, hex| s.row().serial.hex_output = hex),
    ),
];

/// The keys of a step of `login_script`. `expect` and `send` are needed.
pub(super) const STEP: Keys = &[
    ("expect", Takes::Text(|s, text| s.step().expect = text)),
    ("send", Takes::Text(|s, text| s.step().send = text)),
    (
        "optional",
        Takes::Flag(|s, optional| s.step().optional = optional),
    ),
];

/// What is wrong with a variable of a profile, if anything.
pub(super) fn env_problem(name: &str, value: &str) -> Option<&'static str> {
    if name.is_empty() {
        Some("the name of a variable is empty")
    } else if name.contains('=') {
        Some("the name of a variable has an = in it")
    } else if name.contains('\0') || value.contains('\0') {
        Some("a variable has a NUL character in it")
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_words_for_what_happens_on_exit_are_the_variants_in_order() {
        assert_eq!(OnExit::WORDS.len(), OnExit::ALL.len());
        let expected = ["Close", "Keep", "Auto", "Reconnect"];
        for ((word, exit), name) in OnExit::WORDS.iter().zip(OnExit::ALL).zip(expected) {
            assert_eq!(format!("{exit:?}").to_lowercase(), *word, "{name}");
        }
        assert_eq!(OnExit::default(), OnExit::Auto);
        assert_eq!(KINDS.len(), Kind::ALL.len());
        assert_eq!(
            Kind::ALL,
            [Kind::Program, Kind::Ssh, Kind::Telnet, Kind::Serial]
        );
    }

    #[test]
    fn where_in_the_file_a_profile_is_does_not_make_it_another() {
        let one = Profile {
            place: Place(Some(3)),
            name: "a".to_owned(),
            ..Profile::default()
        };
        let moved = Profile {
            place: Place(Some(40)),
            ..one.clone()
        };
        assert_eq!(one, moved);
        let renamed = Profile {
            name: "b".to_owned(),
            ..one.clone()
        };
        assert_ne!(one, renamed);
    }

    #[test]
    fn the_names_of_the_keys_are_stable() {
        let names: Vec<&str> = PROFILE.iter().map(|(name, _)| *name).collect();
        assert_eq!(
            names,
            [
                "name",
                "group",
                "type",
                "program",
                "args",
                "directory",
                "env",
                "tab_color",
                "color_scheme",
                "dynamic_title",
                "on_exit",
                "login_script",
                "host",
                "port",
                "user",
                "identity_file",
                "jump_host",
                "local_forwards",
                "remote_forwards",
                "dynamic_forwards",
                "agent_forwarding",
                "x11",
                "keepalive",
                "baud",
                "frame",
                "data_bits",
                "parity",
                "stop_bits",
                "flow_control",
                "input_newline",
                "output_newline",
                "local_echo",
                "hex_output",
            ]
        );
        // Every key is a lower-case word, as those of the other tables are.
        for name in names {
            assert!(
                name.bytes()
                    .all(|b| b.is_ascii_lowercase() || b == b'_' || b.is_ascii_digit())
            );
        }
    }

    #[test]
    fn a_key_that_is_for_some_kinds_is_a_key_of_a_profile_and_is_named_once() {
        let names: Vec<&str> = PROFILE.iter().map(|(name, _)| *name).collect();
        for (i, (name, kinds)) in KEY_KINDS.iter().enumerate() {
            assert!(names.contains(name), "{name}");
            assert!(!kinds.is_empty(), "{name}");
            assert!(
                KEY_KINDS[..i].iter().all(|(other, _)| other != name),
                "{name}"
            );
        }
        // The keys of every kind are not among them.
        for name in [
            "name",
            "group",
            "type",
            "tab_color",
            "color_scheme",
            "dynamic_title",
            "on_exit",
        ] {
            assert_eq!(kinds_with(name), None, "{name}");
        }
    }

    #[test]
    fn every_kind_has_a_word_that_type_takes() {
        for (kind, word) in Kind::ALL.into_iter().zip(KINDS) {
            assert_eq!(kind.word(), *word);
        }
        assert_eq!(Kind::ALL.len(), KINDS.len());
    }

    #[test]
    fn the_kinds_a_key_is_for_are_named_as_a_warning_says_them() {
        assert_eq!(only(&[Kind::Ssh]), "`type = \"ssh\"`");
        assert_eq!(
            only(&[Kind::Ssh, Kind::Telnet]),
            "`type = \"ssh\"` or `type = \"telnet\"`"
        );
        assert_eq!(
            only(&[Kind::Ssh, Kind::Telnet, Kind::Serial]),
            "`type = \"ssh\"`, `type = \"telnet\"` or `type = \"serial\"`"
        );
    }

    #[test]
    fn what_a_row_is_set_to_goes_to_the_last_profile_and_to_no_other() {
        let mut settings = Settings::default();
        settings.profiles.push(Profile::default());
        settings.profiles.push(Profile::default());
        settings.row().name = "second".to_owned();
        assert_eq!(settings.profiles[0].name, "");
        assert_eq!(settings.profiles[1].name, "second");
        // Nothing to set on is not a reason to fail.
        let mut empty = Settings::default();
        empty.row().ssh.x11 = true;
        assert_eq!(empty.profiles.len(), 1);
    }

    #[test]
    fn every_key_of_a_row_sets_something_of_its_own() {
        // Set each key to a value that is not its default, one at a time,
        // and see that the profile differs from the default by that and
        // by nothing else, and that no two keys set the same thing.
        let mut seen: Vec<Profile> = Vec::new();
        for (name, takes) in PROFILE {
            let mut settings = Settings::default();
            match takes {
                Takes::Text(set) => set(&mut settings, "x".to_owned()),
                Takes::Texts(set) => set(&mut settings, vec!["x".to_owned()]),
                Takes::Count(limits, set) => set(&mut settings, *limits.end()),
                Takes::CountOrText(limits, set, _) => set(&mut settings, *limits.end()),
                Takes::Number(limits, set) => set(&mut settings, *limits.end()),
                Takes::Flag(set) => set(&mut settings, true),
                Takes::Pairs(set) => set(&mut settings, vec![("A".to_owned(), "b".to_owned())]),
                Takes::Tint(set) => set(&mut settings, [1, 2, 3]),
                Takes::Choice(words, set) => set(&mut settings, words.len() - 1),
                Takes::Steps(keys) => {
                    // The reader starts a step before it reads its keys.
                    settings.row().login_script.push(LoginStep::default());
                    for (_, key) in *keys {
                        match key {
                            Takes::Text(set) => set(&mut settings, "x".to_owned()),
                            Takes::Flag(set) => set(&mut settings, true),
                            _ => panic!("a step has a key this test has no value for"),
                        }
                    }
                }
                _ => panic!("`{name}` takes something this test has no value for"),
            }
            let [profile] = &settings.profiles[..] else {
                panic!("`{name}` did not set one profile");
            };
            assert_ne!(profile, &Profile::default(), "`{name}` set nothing");
            assert!(
                !seen.contains(profile),
                "`{name}` sets what another key does"
            );
            seen.push(profile.clone());
        }
        assert_eq!(seen.len(), PROFILE.len());
    }

    #[test]
    fn a_variable_is_usable_unless_it_could_not_be_passed_on() {
        assert_eq!(env_problem("PATH", "C:\\bin"), None);
        assert_eq!(env_problem("EMPTY_VALUE", ""), None);
        assert_eq!(
            env_problem("=C:", "x"),
            Some("the name of a variable has an = in it")
        );
        assert!(env_problem("", "x").unwrap().contains("empty"));
        assert!(env_problem("A=B", "x").unwrap().contains('='));
        assert!(env_problem("A\0", "x").unwrap().contains("NUL"));
        assert!(env_problem("A", "x\0").unwrap().contains("NUL"));
    }
}
