//! The profiles there are to choose from: those of the config file, and the
//! shells that the machine has.
//!
//! The shells are looked for when they are first wanted, which is when the
//! list is opened or a profile is asked for by a name that the config file
//! does not have, and not before. Nothing is looked for if they are not
//! wanted, and what was found is kept for as long as the program runs: a
//! shell installed meanwhile is there at the next start.

use super::{OnExit, Profile, Ssh};

/// What looks for the shells of the machine.
pub type Detect = fn() -> Vec<Profile>;

/// The profiles of a window.
#[derive(Default)]
pub struct Catalog {
    /// Those of the config file, in the order it has them.
    own: Vec<Profile>,
    /// What looks for the shells of the machine. `None` where the config
    /// file says that they are not to be listed.
    detect: Option<Detect>,
    /// What was found, once it has been looked for.
    detected: Option<Vec<Profile>>,
    /// What becomes of a pane whose program has ended, for the profiles that
    /// the config file does not have: those that are found and those that
    /// are made of what is typed.
    on_exit: OnExit,
}

impl Catalog {
    /// The profiles `own`, and the shells that `detect` finds if there is a
    /// way to find them. `on_exit` is what becomes of the panes of all the
    /// profiles that are not `own`.
    pub fn new(own: Vec<Profile>, detect: Option<Detect>, on_exit: OnExit) -> Catalog {
        Catalog {
            own,
            detect,
            detected: None,
            on_exit,
        }
    }

    /// Every profile, in the order of a list: those of the config file,
    /// and after them the shells that the machine has, but those that have
    /// the name of a profile of the file: the file's profile takes the
    /// place of such a shell.
    pub fn list(&mut self) -> Vec<Profile> {
        let mut all = self.own.clone();
        let own = self.own.len();
        for shell in self.shells() {
            if !all[..own]
                .iter()
                .any(|profile| same(&profile.name, &shell.name))
            {
                all.push(shell.clone());
            }
        }
        all
    }

    /// The profile called `name`, without regard to case: a profile of the
    /// config file, or else a shell of the machine.
    pub fn find(&mut self, name: &str) -> Option<Profile> {
        if let Some(own) = self.own.iter().find(|profile| same(&profile.name, name)) {
            return Some(own.clone());
        }
        self.shells()
            .iter()
            .find(|shell| same(&shell.name, name))
            .cloned()
    }

    /// The profile that connects to `ssh`.
    pub fn connect(&self, ssh: Ssh) -> Profile {
        Profile {
            on_exit: self.on_exit,
            ..Profile::connecting(ssh)
        }
    }

    /// The shells that the machine has, looked for now if that has not been
    /// done. None where they are not to be listed.
    fn shells(&mut self) -> &[Profile] {
        if self.detected.is_none() {
            let found = self.detect.map(|detect| detect()).unwrap_or_default();
            let on_exit = self.on_exit;
            let found = found.into_iter().map(|shell| Profile { on_exit, ..shell });
            self.detected = Some(found.collect());
        }
        self.detected.as_deref().unwrap_or_default()
    }
}

/// Whether two names are the same name: a name is asked for by a person.
fn same(one: &str, other: &str) -> bool {
    one.trim().to_lowercase() == other.trim().to_lowercase()
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use super::*;

    fn named(name: &str, program: &str) -> Profile {
        Profile {
            name: name.to_owned(),
            ..Profile::program(program, Vec::new())
        }
    }

    thread_local! {
        /// How many times `shells` was called on this thread. Each test has
        /// a thread of its own, so tests that run at the same time do not
        /// count each other's looks.
        static LOOKS: Cell<usize> = const { Cell::new(0) };
    }

    fn shells() -> Vec<Profile> {
        LOOKS.set(LOOKS.get() + 1);
        vec![
            named("Command Prompt", "cmd.exe"),
            named("Git Bash", "bash.exe"),
        ]
    }

    fn names(profiles: &[Profile]) -> Vec<&str> {
        profiles
            .iter()
            .map(|profile| profile.name.as_str())
            .collect()
    }

    #[test]
    fn the_profiles_of_the_file_come_first_and_the_shells_of_the_machine_after() {
        let own = vec![named("Work", "ssh.exe"), named("Home", "ssh.exe")];
        let mut catalog = Catalog::new(own, Some(shells), OnExit::Auto);
        assert_eq!(
            names(&catalog.list()),
            ["Work", "Home", "Command Prompt", "Git Bash"]
        );
    }

    #[test]
    fn a_profile_of_the_file_takes_the_place_of_a_shell_of_the_same_name() {
        let own = vec![named("git bash", "my-bash.exe")];
        let mut catalog = Catalog::new(own, Some(shells), OnExit::Auto);
        let all = catalog.list();
        assert_eq!(names(&all), ["git bash", "Command Prompt"]);
        assert_eq!(all[0].describe(), "my-bash.exe");
    }

    #[test]
    fn no_shells_are_listed_where_there_is_nothing_to_find_them_with() {
        let mut catalog = Catalog::new(vec![named("Work", "x")], None, OnExit::Auto);
        assert_eq!(names(&catalog.list()), ["Work"]);
        assert_eq!(catalog.find("Git Bash"), None);
        assert_eq!(Catalog::default().list(), []);
    }

    #[test]
    fn a_profile_is_found_by_its_name_without_regard_to_case() {
        let mut catalog = Catalog::new(vec![named("Work", "ssh")], Some(shells), OnExit::Auto);
        assert_eq!(catalog.find("WORK").unwrap().describe(), "ssh");
        assert_eq!(catalog.find(" git bash ").unwrap().describe(), "bash.exe");
        assert_eq!(catalog.find("nothing"), None);
        assert_eq!(catalog.find(""), None);
    }

    #[test]
    fn the_shells_are_looked_for_when_wanted_and_once() {
        let before = LOOKS.get();
        let mut catalog = Catalog::new(vec![named("Work", "ssh")], Some(shells), OnExit::Auto);
        assert_eq!(LOOKS.get(), before);
        // A name the file has is found without looking.
        assert!(catalog.find("Work").is_some());
        assert_eq!(LOOKS.get(), before);
        catalog.list();
        catalog.list();
        catalog.find("Git Bash");
        assert_eq!(LOOKS.get(), before + 1);
    }

    #[test]
    fn what_is_found_and_what_is_typed_end_as_the_file_says_all_do() {
        let mut catalog = Catalog::new(Vec::new(), Some(shells), OnExit::Keep);
        assert!(
            catalog
                .list()
                .iter()
                .all(|profile| profile.on_exit == OnExit::Keep)
        );
        let connected = catalog.connect(Ssh::to("host"));
        assert_eq!(connected.on_exit, OnExit::Keep);
        assert_eq!(connected.name, "host");
    }
}
