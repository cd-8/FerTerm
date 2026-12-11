//! The profiles there are to choose from: those of the config file, the
//! shells that the machine has, and the serial ports that it has.
//!
//! The shells are looked for when they are first wanted, which is when the
//! list is opened or a profile is asked for by a name that the config file
//! does not have, and not before. Nothing is looked for if they are not
//! wanted, and what was found is kept for as long as the program runs: a
//! shell installed meanwhile is there at the next start.
//!
//! The serial ports are looked for every time the list is opened, and are
//! not kept: an adapter that is plugged in is there the next time the list
//! is, and one that is unplugged is gone from it. Looking costs a read of one
//! key of the registry.

use super::{OnExit, Profile, Run};

/// What looks for the shells of the machine, or for its serial ports: the
/// profiles of what it finds.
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
    /// What looks for the serial ports of the machine, each time the list is
    /// wanted. `None` where there is nothing to look with, or the config
    /// file says that nothing found on the machine is to be listed.
    ports: Option<Detect>,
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
            ports: None,
            on_exit,
        }
    }

    /// The same, with `ports` to look for the serial ports of the machine
    /// every time the list is wanted.
    pub fn with_ports(self, ports: Detect) -> Catalog {
        Catalog {
            ports: Some(ports),
            ..self
        }
    }

    /// Every profile, in the order of a list: those of the config file,
    /// then the shells that the machine has, and then its serial ports, but
    /// those that have the name of a profile of the file: the file's profile
    /// takes the place of such a shell or port.
    pub fn list(&mut self) -> Vec<Profile> {
        let mut all = self.own.clone();
        let own = self.own.len();
        let mut found = self.shells().to_vec();
        found.extend(self.ports());
        for profile in found {
            if !all[..own].iter().any(|own| same(&own.name, &profile.name)) {
                all.push(profile);
            }
        }
        all
    }

    /// The profiles of the config file, in the order it has them. Nothing is
    /// looked for on the machine.
    pub fn own_profiles(&self) -> &[Profile] {
        &self.own
    }

    /// The profile of the config file that is called `name`, without regard
    /// to case. Nothing is looked for on the machine.
    pub fn own(&self, name: &str) -> Option<&Profile> {
        self.own.iter().find(|profile| same(&profile.name, name))
    }

    /// The profile called `name`, without regard to case: a profile of the
    /// config file, or else a shell or a serial port of the machine.
    pub fn find(&mut self, name: &str) -> Option<Profile> {
        if let Some(own) = self.own.iter().find(|profile| same(&profile.name, name)) {
            return Some(own.clone());
        }
        let shell = self.shells().iter().find(|shell| same(&shell.name, name));
        match shell {
            Some(shell) => Some(shell.clone()),
            None => self.ports().into_iter().find(|port| same(&port.name, name)),
        }
    }

    /// The profile that connects as `run` says, which is a connection typed
    /// into the list: SSH, Telnet or a serial port.
    pub fn connect(&self, run: Run) -> Profile {
        Profile {
            on_exit: self.on_exit,
            ..Profile::connection(run)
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

    /// The serial ports that the machine has now, looked for now. None
    /// where they are not to be listed.
    fn ports(&self) -> Vec<Profile> {
        let found = self.ports.map(|ports| ports()).unwrap_or_default();
        let on_exit = self.on_exit;
        found
            .into_iter()
            .map(|port| Profile { on_exit, ..port })
            .collect()
    }
}

/// Whether two names are the same name: a name is asked for by a person.
fn same(one: &str, other: &str) -> bool {
    one.trim().to_lowercase() == other.trim().to_lowercase()
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use super::super::{Serial, Ssh};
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
    fn a_profile_of_the_file_is_found_by_its_name_without_looking_for_shells() {
        let own = vec![named("Work", "ssh.exe"), named("Git Bash", "my-bash.exe")];
        let catalog = Catalog::new(own, Some(shells), OnExit::Auto);
        assert_eq!(catalog.own("work").map(|p| p.name.as_str()), Some("Work"));
        assert_eq!(
            catalog.own(" GIT BASH ").map(Profile::describe),
            Some("my-bash.exe".into())
        );
        // A shell of the machine is not of the file, and is not looked for.
        assert_eq!(catalog.own("Command Prompt"), None);
        assert_eq!(LOOKS.get(), 0);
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
        let connected = catalog.connect(Run::Ssh(Ssh::to("host")));
        assert_eq!(connected.on_exit, OnExit::Keep);
        assert_eq!(connected.name, "host");
    }

    thread_local! {
        /// The serial ports that `ports` finds on this thread, which tests
        /// change to say that an adapter was plugged in or out.
        static PORTS: Cell<&'static [&'static str]> = const { Cell::new(&[]) };
        static PORT_LOOKS: Cell<usize> = const { Cell::new(0) };
    }

    fn ports() -> Vec<Profile> {
        PORT_LOOKS.set(PORT_LOOKS.get() + 1);
        let port = |port: &&str| Profile {
            name: format!("Serial {port}"),
            ..Profile::running(Run::Serial(Serial::on(*port)))
        };
        PORTS.get().iter().map(port).collect()
    }

    #[test]
    fn the_serial_ports_of_the_machine_come_last() {
        PORTS.set(&["COM3", "COM4"]);
        let own = vec![named("Work", "ssh.exe")];
        let mut catalog = Catalog::new(own, Some(shells), OnExit::Auto).with_ports(ports);
        assert_eq!(
            names(&catalog.list()),
            [
                "Work",
                "Command Prompt",
                "Git Bash",
                "Serial COM3",
                "Serial COM4"
            ]
        );
        let port = catalog.find("serial com4").unwrap();
        assert_eq!(port.describe(), "serial COM4 115200 8N1");
    }

    #[test]
    fn the_serial_ports_are_looked_for_every_time_the_list_is_wanted() {
        let before = PORT_LOOKS.get();
        PORTS.set(&["COM3"]);
        let mut catalog = Catalog::new(Vec::new(), None, OnExit::Auto).with_ports(ports);
        assert_eq!(PORT_LOOKS.get(), before);
        assert_eq!(names(&catalog.list()), ["Serial COM3"]);

        // An adapter was plugged in, and the one before was taken out.
        PORTS.set(&["COM5"]);
        assert_eq!(names(&catalog.list()), ["Serial COM5"]);
        assert_eq!(PORT_LOOKS.get(), before + 2);
        // A name that is a port is found by looking, and none is by none.
        assert!(catalog.find("Serial COM5").is_some());
        assert_eq!(catalog.find("Serial COM3"), None);
    }

    #[test]
    fn no_serial_ports_are_listed_where_there_is_nothing_to_find_them_with() {
        PORTS.set(&["COM3"]);
        let mut catalog = Catalog::new(vec![named("Work", "x")], None, OnExit::Auto);
        assert_eq!(names(&catalog.list()), ["Work"]);
        assert_eq!(catalog.find("Serial COM3"), None);
    }

    #[test]
    fn a_profile_of_the_file_takes_the_place_of_a_port_of_the_same_name() {
        PORTS.set(&["COM3", "COM4"]);
        let mine = Profile {
            name: "serial com3".to_owned(),
            ..Profile::running(Run::Serial(Serial::on("COM9")))
        };
        let mut catalog = Catalog::new(vec![mine], None, OnExit::Auto).with_ports(ports);
        let all = catalog.list();
        assert_eq!(names(&all), ["serial com3", "Serial COM4"]);
        assert_eq!(all[0].describe(), "serial COM9 115200 8N1");
    }

    #[test]
    fn the_ports_that_are_found_and_the_ports_that_are_typed_end_as_the_file_says_all_do() {
        PORTS.set(&["COM3"]);
        let mut catalog = Catalog::new(Vec::new(), None, OnExit::Reconnect).with_ports(ports);
        assert_eq!(catalog.list()[0].on_exit, OnExit::Reconnect);
        let typed = catalog.connect(Run::Serial(Serial::on("COM7")));
        assert_eq!(
            (typed.on_exit, typed.name.as_str()),
            (OnExit::Reconnect, "COM7")
        );
    }
}
