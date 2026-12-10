//! The profiles of the config file, as the file writes them.
//!
//! A `[[profiles]]` table is a profile: what to run in a pane, where, with
//! which variables, and what to do when it has ended. These are the file's
//! own terms and no more: strings as written, and the checks that the file
//! itself can make. That a host is one that `ssh` can be asked for is for
//! the app, which turns these into the profiles that panes are started
//! with; [`Warning::profile`] is how it says so in the file's place.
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
    /// The words the file has for each, in the order of the variants.
    pub(super) const WORDS: &'static [&'static str] = &["close", "keep", "auto", "reconnect"];

    /// The one that `word` names.
    pub(super) fn from_word(word: &str) -> Option<OnExit> {
        match word {
            "close" => Some(OnExit::Close),
            "keep" => Some(OnExit::Keep),
            "auto" => Some(OnExit::Auto),
            "reconnect" => Some(OnExit::Reconnect),
            _ => None,
        }
    }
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
    /// What becomes of its pane when the program has ended. `None` is what
    /// `[shell]` says.
    pub on_exit: Option<OnExit>,
    /// What a connection needs. Not used by a program profile.
    pub ssh: Connection,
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

/// A string setting that is left empty is one that is not set.
fn given(text: String) -> Option<String> {
    (!text.is_empty()).then_some(text)
}

/// The words for what a `[[profiles]]` table has for `type`.
pub(super) const KINDS: &[&str] = &["local", "ssh"];

/// The keys that only a connection has, which a program profile that has
/// them is warned of.
pub(super) const SSH_ONLY: &[&str] = &[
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
];

/// The key that only a program profile has.
pub(super) const PROGRAM_ONLY: &[&str] = &["program"];

/// The keys of a `[[profiles]]` table, in the order the example file lists
/// them.
pub(super) const PROFILE: Keys = &[
    ("name", Takes::Text(|s, name| s.row().name = name)),
    (
        "type",
        Takes::OneOf(KINDS, |s, word| {
            s.row().kind = if word == "ssh" {
                Kind::Ssh
            } else {
                Kind::Program
            };
        }),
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
        "on_exit",
        Takes::OneOf(OnExit::WORDS, |s, word| {
            s.row().on_exit = OnExit::from_word(word);
        }),
    ),
    ("host", Takes::Text(|s, host| s.row().ssh.host = host)),
    (
        "port",
        Takes::Count(1..=65535, |s, port| s.row().ssh.port = Some(port as u16)),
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
    fn the_words_for_what_happens_on_exit_are_the_variants() {
        let all = [OnExit::Close, OnExit::Keep, OnExit::Auto, OnExit::Reconnect];
        assert_eq!(OnExit::WORDS.len(), all.len());
        for (word, exit) in OnExit::WORDS.iter().zip(all) {
            assert_eq!(OnExit::from_word(word), Some(exit), "{word}");
        }
        assert_eq!(OnExit::from_word("Close"), None);
        assert_eq!(OnExit::from_word(""), None);
        assert_eq!(OnExit::default(), OnExit::Auto);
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
                "type",
                "program",
                "args",
                "directory",
                "env",
                "tab_color",
                "color_scheme",
                "on_exit",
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
    fn a_key_is_for_one_kind_or_for_both() {
        let names: Vec<&str> = PROFILE.iter().map(|(name, _)| *name).collect();
        for name in SSH_ONLY.iter().chain(PROGRAM_ONLY) {
            assert!(names.contains(name), "{name}");
        }
        for name in SSH_ONLY {
            assert!(!PROGRAM_ONLY.contains(name), "{name}");
        }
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
                Takes::Flag(set) => set(&mut settings, true),
                Takes::Pairs(set) => set(&mut settings, vec![("A".to_owned(), "b".to_owned())]),
                Takes::Tint(set) => set(&mut settings, [1, 2, 3]),
                Takes::OneOf(words, set) => set(&mut settings, words[words.len() - 1]),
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
