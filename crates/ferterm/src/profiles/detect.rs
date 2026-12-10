//! The shells that a machine has, as profiles: what a person opens a tab
//! with before having written a profile of their own.
//!
//! ```text
//! Windows PowerShell    PowerShell                Command Prompt
//! WSL                   WSL: Ubuntu               WSL: Debian
//! Git Bash              MSYS2 UCRT64              Cygwin
//! ```
//!
//! Nothing is started to find them out. Each is a place that a shell is
//! installed at, and is there if there is a file at that place, and the
//! places are the registry's word where an installer leaves one and the
//! usual ones otherwise. The machine is asked through [`Machine`]: what
//! this file knows is where to look and what to make of what it finds, and
//! the tests give it a machine of their own.
//!
//! Which shells there are is asked of the machine once, when the list of
//! profiles is first opened, and not before: that is a few dozen looks at
//! the file system and the registry, a millisecond when the system has
//! them to hand and more when it has not, which is no cost to pay on every
//! start for a list that is opened on some of them.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use super::{Profile, Run};

/// Where in the registry to look: the settings of the machine, or those of
/// the user.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hive {
    Machine,
    User,
}

/// What detection asks of the machine it is on.
pub trait Machine {
    /// The environment variable `name`.
    fn var(&self, name: &str) -> Option<OsString>;

    /// Whether `path` is a file, or something that a program is started
    /// from. A folder is not.
    fn is_file(&self, path: &Path) -> bool;

    /// The names of the folders in the folder `parent`.
    fn folders(&self, parent: &Path) -> Vec<OsString>;

    /// The text that the registry has for `value` of `key`, or for the key's
    /// default value where `value` is `None`.
    fn registry_text(&self, hive: Hive, key: &str, value: Option<&str>) -> Option<String>;

    /// The names of the keys inside the registry key `key`.
    fn registry_keys(&self, hive: Hive, key: &str) -> Vec<String>;
}

/// The registry key that the WSL distributions are under, in that of the
/// user.
const LXSS: &str = r"Software\Microsoft\Windows\CurrentVersion\Lxss";

/// The distributions that are there for Docker's own use.
const NOT_FOR_USERS: &str = "docker-desktop";

/// The environments of MSYS2, each with the name of its option of
/// `msys2_shell.cmd`.
const MSYS2: &[(&str, &str)] = &[
    ("MSYS", "-msys"),
    ("MINGW64", "-mingw64"),
    ("CLANG64", "-clang64"),
    ("UCRT64", "-ucrt64"),
];

/// Every shell that `machine` has that is known to be looked for, each as a
/// profile of its own, in the order a list should have them: the shells of
/// Windows, WSL, and then those that come with other tools. No two have the
/// same name.
pub fn shells(machine: &impl Machine) -> Vec<Profile> {
    let mut found = Vec::new();
    windows_powershell(machine, &mut found);
    powershell(machine, &mut found);
    command_prompt(machine, &mut found);
    wsl(machine, &mut found);
    git_bash(machine, &mut found);
    msys2(machine, &mut found);
    cygwin(machine, &mut found);
    let mut names: Vec<String> = Vec::new();
    for profile in &mut found {
        // Two installs of one thing have been given names that tell them
        // apart. This is for the ones that were not, whatever they are.
        while names.contains(&profile.name.to_lowercase()) {
            profile.name.push_str(" (2)");
        }
        names.push(profile.name.to_lowercase());
    }
    found
}

/// Where `ssh` is, if the machine has OpenSSH: the one that Windows comes
/// with, or else the first on the `PATH`. FerTerm connects through it.
pub fn openssh(machine: &impl Machine) -> Option<PathBuf> {
    let system = system32(machine)?.join("OpenSSH").join("ssh.exe");
    if machine.is_file(&system) {
        return Some(system);
    }
    on_path(machine, "ssh.exe").into_iter().next()
}

fn windows_powershell(machine: &impl Machine, found: &mut Vec<Profile>) {
    let Some(system) = system32(machine) else {
        return;
    };
    let program = system
        .join("WindowsPowerShell")
        .join("v1.0")
        .join("powershell.exe");
    if machine.is_file(&program) {
        found.push(named("Windows PowerShell", program, &["-nologo"]));
    }
}

/// PowerShell 7 and later, which is installed in a folder of its own and
/// not with Windows. Where an installer leaves it depends on how it was
/// installed, so every place is looked in, the registry's word first.
fn powershell(machine: &impl Machine, found: &mut Vec<Profile>) {
    const APP_PATH: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths\pwsh.exe";
    let mut places: Vec<PathBuf> = Vec::new();
    for hive in [Hive::Machine, Hive::User] {
        let registered = machine.registry_text(hive, APP_PATH, None);
        places.extend(registered.map(|path| PathBuf::from(path.trim_matches('"'))));
    }
    if let Some(local) = var_path(machine, "LOCALAPPDATA") {
        places.push(local.join("Microsoft").join("WindowsApps").join("pwsh.exe"));
    }
    for var in ["ProgramFiles", "ProgramFiles(x86)"] {
        let Some(folder) = var_path(machine, var).map(|files| files.join("PowerShell")) else {
            continue;
        };
        let mut versions = machine.folders(&folder);
        // The newest first: `7` before `6`, and a release before a preview.
        versions.sort_by(|one, other| other.cmp(one));
        versions.sort_by_key(|version| is_preview(version));
        places.extend(
            versions
                .iter()
                .map(|version| folder.join(version).join("pwsh.exe")),
        );
    }
    places.extend(on_path(machine, "pwsh.exe"));

    let (mut have_release, mut have_preview) = (false, false);
    let mut seen: Vec<String> = Vec::new();
    for place in places {
        let key = place.to_string_lossy().to_lowercase();
        if seen.contains(&key) || !machine.is_file(&place) {
            continue;
        }
        seen.push(key);
        let folder = place.parent().and_then(Path::file_name).unwrap_or_default();
        let folder = folder.to_string_lossy().into_owned();
        let name = if is_preview(OsString::from(&folder).as_os_str()) {
            if have_preview {
                continue;
            }
            have_preview = true;
            "PowerShell Preview".to_owned()
        } else if !have_release {
            have_release = true;
            "PowerShell".to_owned()
        } else {
            format!("PowerShell ({folder})")
        };
        found.push(named(&name, place, &["-nologo"]));
    }
}

/// Whether the folder of an installation is that of a preview.
fn is_preview(folder: &std::ffi::OsStr) -> bool {
    folder.to_string_lossy().to_lowercase().contains("preview")
}

fn command_prompt(machine: &impl Machine, found: &mut Vec<Profile>) {
    let comspec = var_path(machine, "ComSpec");
    let system = system32(machine).map(|system| system.join("cmd.exe"));
    let program = comspec
        .into_iter()
        .chain(system)
        .find(|path| machine.is_file(path));
    if let Some(program) = program {
        found.push(named("Command Prompt", program, &[]));
    }
}

/// WSL: one profile for the distribution that `wsl.exe` starts when it is
/// asked for none, and one for each that is installed, which is every one
/// the registry lists but Docker's own.
fn wsl(machine: &impl Machine, found: &mut Vec<Profile>) {
    let mut distributions = Vec::new();
    for key in machine.registry_keys(Hive::User, LXSS) {
        let path = format!(r"{LXSS}\{key}");
        let name = machine.registry_text(Hive::User, &path, Some("DistributionName"));
        let name = name.filter(|name| !name.is_empty());
        if let Some(name) = name.filter(|name| !name.to_lowercase().starts_with(NOT_FOR_USERS)) {
            distributions.push(name);
        }
    }
    if distributions.is_empty() {
        return;
    }
    let program = system32(machine)
        .map(|system| system.join("wsl.exe"))
        .filter(|path| machine.is_file(path))
        .unwrap_or_else(|| PathBuf::from("wsl.exe"));
    found.push(named("WSL", program.clone(), &[]));
    for name in distributions {
        let profile = named(&format!("WSL: {name}"), program.clone(), &["-d", &name]);
        found.push(profile);
    }
}

/// Git for Windows, wherever it was installed: the first is called Git Bash,
/// and any other is called that and where it is.
fn git_bash(machine: &impl Machine, found: &mut Vec<Profile>) {
    let mut roots: Vec<PathBuf> = Vec::new();
    for hive in [Hive::Machine, Hive::User] {
        let path = machine.registry_text(hive, r"SOFTWARE\GitForWindows", Some("InstallPath"));
        roots.extend(path.map(PathBuf::from));
    }
    roots.extend(var_path(machine, "ProgramFiles").map(|files| files.join("Git")));
    roots.extend(var_path(machine, "ProgramFiles(x86)").map(|files| files.join("Git")));
    roots.extend(var_path(machine, "LOCALAPPDATA").map(|local| local.join("Programs").join("Git")));
    bashes(machine, "Git Bash", roots, found);
}

/// MSYS2, which has a shell for each of its environments, started the way
/// its own `msys2_shell.cmd` starts them, in the terminal and in the
/// directory it is given.
fn msys2(machine: &impl Machine, found: &mut Vec<Profile>) {
    let mut roots = vec![PathBuf::from(r"C:\msys64")];
    // `C:` alone is the current folder of the drive, which is not a place
    // to join a name to.
    let drive = machine.var("SystemDrive").filter(|drive| !drive.is_empty());
    let on_drive = drive.map(|drive| drive.to_string_lossy().trim_end_matches('\\').to_owned());
    roots.extend(on_drive.map(|drive| PathBuf::from(format!(r"{drive}\msys64"))));
    let launcher = roots
        .into_iter()
        .map(|root| root.join("msys2_shell.cmd"))
        .find(|launcher| machine.is_file(launcher));
    let Some(launcher) = launcher else {
        return;
    };
    for (environment, option) in MSYS2 {
        let args = ["-defterm", "-here", "-no-start", option];
        found.push(named(
            &format!("MSYS2 {environment}"),
            launcher.clone(),
            &args,
        ));
    }
}

/// Cygwin, wherever its setup says it put the root.
fn cygwin(machine: &impl Machine, found: &mut Vec<Profile>) {
    let mut roots: Vec<PathBuf> = Vec::new();
    for key in [
        r"SOFTWARE\Cygwin\setup",
        r"SOFTWARE\WOW6432Node\Cygwin\setup",
    ] {
        let root = machine.registry_text(Hive::Machine, key, Some("rootdir"));
        // As the setup writes it, a path of the kernel's.
        let root = root.map(|root| root.strip_prefix(r"\??\").unwrap_or(&root).to_owned());
        roots.extend(root.map(PathBuf::from));
    }
    roots.extend([PathBuf::from(r"C:\cygwin64"), PathBuf::from(r"C:\cygwin")]);
    bashes(machine, "Cygwin", roots, found);
}

/// A profile for the `bin\bash.exe` of each of the `roots` that has one,
/// each started as a login shell. `name` is the name of the first, and the
/// others are told apart from it by their root.
fn bashes(machine: &impl Machine, name: &str, roots: Vec<PathBuf>, found: &mut Vec<Profile>) {
    let mut seen: Vec<String> = Vec::new();
    for root in roots {
        let program = root.join("bin").join("bash.exe");
        let key = program.to_string_lossy().to_lowercase();
        if seen.contains(&key) || !machine.is_file(&program) {
            continue;
        }
        let name = match seen.is_empty() {
            true => name.to_owned(),
            false => format!("{name} ({})", root.display()),
        };
        seen.push(key);
        found.push(named(&name, program, &["--login", "-i"]));
    }
}

/// A profile that has `name` and runs `program` with `args`.
fn named(name: &str, program: PathBuf, args: &[&str]) -> Profile {
    let run = Run::Program {
        program: program.into_os_string(),
        args: args.iter().map(OsString::from).collect(),
    };
    Profile {
        name: name.to_owned(),
        ..Profile::running(run)
    }
}

/// The value of an environment variable that is a path, where it is set to
/// something.
fn var_path(machine: &impl Machine, name: &str) -> Option<PathBuf> {
    machine
        .var(name)
        .filter(|path| !path.is_empty())
        .map(PathBuf::from)
}

/// The folder of the system's programs.
fn system32(machine: &impl Machine) -> Option<PathBuf> {
    let root = var_path(machine, "SystemRoot").or_else(|| var_path(machine, "windir"))?;
    Some(root.join("System32"))
}

/// Each place on the `PATH` that has a file called `file`, the first
/// first. Places that are not given in full are left out: they would lead
/// to a different file for every folder the program is started in.
fn on_path(machine: &impl Machine, file: &str) -> Vec<PathBuf> {
    let path = machine.var("PATH").unwrap_or_default();
    let folders = std::env::split_paths(&path).filter(|folder| folder.is_absolute());
    folders
        .map(|folder| folder.join(file))
        .filter(|candidate| machine.is_file(candidate))
        .collect()
}

#[cfg(test)]
pub(super) mod tests {
    use std::collections::{HashMap, HashSet};

    use super::*;

    /// A machine that is made of what a test says it has. Names are
    /// compared without regard to case, as Windows does.
    #[derive(Default)]
    pub struct FakeMachine {
        vars: HashMap<String, OsString>,
        files: HashSet<String>,
        folders: HashMap<String, Vec<OsString>>,
        registry: HashMap<(bool, String, String), String>,
        keys: HashMap<(bool, String), Vec<String>>,
    }

    fn lower(path: impl AsRef<Path>) -> String {
        path.as_ref().to_string_lossy().to_lowercase()
    }

    impl FakeMachine {
        /// A machine as plain as Windows is: its folders are in place and
        /// `ComSpec` is set, and it has the shells that come with it.
        pub fn windows() -> FakeMachine {
            let mut machine = FakeMachine::default();
            machine.set("SystemRoot", r"C:\Windows");
            machine.set("SystemDrive", "C:");
            machine.set("ComSpec", r"C:\Windows\System32\cmd.exe");
            machine.set("ProgramFiles", r"C:\Program Files");
            machine.set("ProgramFiles(x86)", r"C:\Program Files (x86)");
            machine.set("LOCALAPPDATA", r"C:\Users\me\AppData\Local");
            machine.set("PATH", r"C:\Windows\System32;C:\Windows");
            machine.file(r"C:\Windows\System32\cmd.exe");
            machine.file(r"C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe");
            machine
        }

        pub fn set(&mut self, name: &str, value: &str) {
            self.vars.insert(name.to_lowercase(), value.into());
        }

        pub fn file(&mut self, path: &str) {
            self.files.insert(lower(path));
        }

        pub fn folder(&mut self, parent: &str, names: &[&str]) {
            let names = names.iter().map(OsString::from).collect();
            self.folders.insert(lower(parent), names);
        }

        pub fn register(&mut self, hive: Hive, key: &str, value: Option<&str>, text: &str) {
            let place = (
                hive == Hive::User,
                key.to_lowercase(),
                value.unwrap_or("").to_lowercase(),
            );
            self.registry.insert(place, text.to_owned());
        }

        pub fn keys(&mut self, hive: Hive, key: &str, names: &[&str]) {
            let names = names.iter().map(|name| (*name).to_owned()).collect();
            self.keys
                .insert((hive == Hive::User, key.to_lowercase()), names);
        }

        /// A distribution of WSL that is installed, as the registry has it.
        pub fn distribution(&mut self, guid: &str, name: &str) {
            let mut keys = self
                .keys
                .remove(&(true, LXSS.to_lowercase()))
                .unwrap_or_default();
            keys.push(guid.to_owned());
            let key = format!(r"{LXSS}\{guid}");
            self.register(Hive::User, &key, Some("DistributionName"), name);
            self.keys(
                Hive::User,
                LXSS,
                &keys.iter().map(String::as_str).collect::<Vec<_>>(),
            );
        }
    }

    impl Machine for FakeMachine {
        fn var(&self, name: &str) -> Option<OsString> {
            self.vars.get(&name.to_lowercase()).cloned()
        }

        fn is_file(&self, path: &Path) -> bool {
            self.files.contains(&lower(path))
        }

        fn folders(&self, parent: &Path) -> Vec<OsString> {
            self.folders
                .get(&lower(parent))
                .cloned()
                .unwrap_or_default()
        }

        fn registry_text(&self, hive: Hive, key: &str, value: Option<&str>) -> Option<String> {
            let place = (
                hive == Hive::User,
                key.to_lowercase(),
                value.unwrap_or("").to_lowercase(),
            );
            self.registry.get(&place).cloned()
        }

        fn registry_keys(&self, hive: Hive, key: &str) -> Vec<String> {
            let place = (hive == Hive::User, key.to_lowercase());
            self.keys.get(&place).cloned().unwrap_or_default()
        }
    }

    /// The names of `profiles`, in order.
    fn names(profiles: &[Profile]) -> Vec<&str> {
        profiles
            .iter()
            .map(|profile| profile.name.as_str())
            .collect()
    }

    /// What `profile` runs, as one line.
    fn runs(profile: &Profile) -> String {
        profile.describe()
    }

    fn find<'a>(profiles: &'a [Profile], name: &str) -> &'a Profile {
        let found = profiles.iter().find(|profile| profile.name == name);
        found.unwrap_or_else(|| panic!("no profile is called {name}: {:?}", names(profiles)))
    }

    #[test]
    fn a_bare_windows_has_powershell_and_the_command_prompt() {
        let found = shells(&FakeMachine::windows());
        assert_eq!(names(&found), ["Windows PowerShell", "Command Prompt"]);
        assert_eq!(
            runs(&found[0]),
            r"C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe -nologo"
        );
        assert_eq!(runs(&found[1]), r"C:\Windows\System32\cmd.exe");
    }

    #[test]
    fn a_machine_with_nothing_has_no_shells() {
        assert!(shells(&FakeMachine::default()).is_empty());
    }

    #[test]
    fn the_shell_of_the_comspec_is_the_command_prompt() {
        let mut machine = FakeMachine::windows();
        machine.set("ComSpec", r"D:\Tools\mycmd.exe");
        // One that is not there is not used.
        assert_eq!(
            runs(find(&shells(&machine), "Command Prompt")),
            r"C:\Windows\System32\cmd.exe"
        );
        machine.file(r"D:\Tools\mycmd.exe");
        assert_eq!(
            runs(find(&shells(&machine), "Command Prompt")),
            r"D:\Tools\mycmd.exe"
        );
    }

    #[test]
    fn powershell_7_is_found_where_the_registry_says_first() {
        let mut machine = FakeMachine::windows();
        let key = r"SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths\pwsh.exe";
        machine.register(Hive::Machine, key, None, r#""D:\PS\pwsh.exe""#);
        machine.file(r"D:\PS\pwsh.exe");
        machine.folder(r"C:\Program Files\PowerShell", &["7"]);
        machine.file(r"C:\Program Files\PowerShell\7\pwsh.exe");
        let found = shells(&machine);
        assert_eq!(
            names(&found),
            [
                "Windows PowerShell",
                "PowerShell",
                "PowerShell (7)",
                "Command Prompt"
            ]
        );
        assert_eq!(runs(&found[1]), r"D:\PS\pwsh.exe -nologo");
    }

    #[test]
    fn powershell_7_is_found_in_the_places_installers_use() {
        let places = [
            (
                r"C:\Users\me\AppData\Local\Microsoft\WindowsApps\pwsh.exe",
                None,
            ),
            (
                r"C:\Program Files\PowerShell\7\pwsh.exe",
                Some(("C:\\Program Files\\PowerShell", "7")),
            ),
            (
                r"C:\Program Files (x86)\PowerShell\7\pwsh.exe",
                Some((r"C:\Program Files (x86)\PowerShell", "7")),
            ),
        ];
        for (file, folder) in places {
            let mut machine = FakeMachine::windows();
            machine.file(file);
            if let Some((parent, name)) = folder {
                machine.folder(parent, &[name]);
            }
            let found = shells(&machine);
            assert_eq!(runs(find(&found, "PowerShell")), format!("{file} -nologo"));
        }
        // And on the PATH.
        let mut machine = FakeMachine::windows();
        machine.set("PATH", r"C:\Windows;C:\tools\ps");
        machine.file(r"C:\tools\ps\pwsh.exe");
        assert_eq!(
            runs(find(&shells(&machine), "PowerShell")),
            r"C:\tools\ps\pwsh.exe -nologo"
        );
    }

    #[test]
    fn a_preview_is_a_profile_of_its_own_and_the_same_file_is_found_once() {
        let mut machine = FakeMachine::windows();
        machine.folder(r"C:\Program Files\PowerShell", &["7-preview", "7"]);
        machine.file(r"C:\Program Files\PowerShell\7\pwsh.exe");
        machine.file(r"C:\Program Files\PowerShell\7-preview\pwsh.exe");
        // Also on the PATH, in other letters.
        machine.set("PATH", r"C:\Windows;c:\program files\powershell\7");
        let found = shells(&machine);
        assert_eq!(
            names(&found),
            [
                "Windows PowerShell",
                "PowerShell",
                "PowerShell Preview",
                "Command Prompt"
            ]
        );
        assert!(runs(&found[1]).contains(r"\7\pwsh.exe"));
        assert!(runs(&found[2]).contains("7-preview"));
    }

    #[test]
    fn a_path_that_is_not_given_in_full_is_not_looked_in() {
        let mut machine = FakeMachine::windows();
        machine.set("PATH", r"bin;.;C:\Windows");
        machine.file(r"bin\pwsh.exe");
        machine.file(r"bin\ssh.exe");
        assert!(!names(&shells(&machine)).contains(&"PowerShell"));
        assert_eq!(openssh(&machine), None);
    }

    #[test]
    fn every_wsl_distribution_has_a_profile_but_dockers() {
        let mut machine = FakeMachine::windows();
        machine.file(r"C:\Windows\System32\wsl.exe");
        machine.distribution("{aaa}", "Ubuntu-22.04");
        machine.distribution("{bbb}", "docker-desktop");
        machine.distribution("{ccc}", "Debian");
        machine.distribution("{ddd}", "docker-desktop-data");
        let found = shells(&machine);
        assert_eq!(
            names(&found),
            [
                "Windows PowerShell",
                "Command Prompt",
                "WSL",
                "WSL: Ubuntu-22.04",
                "WSL: Debian"
            ]
        );
        assert_eq!(runs(&found[2]), r"C:\Windows\System32\wsl.exe");
        assert_eq!(
            runs(&found[3]),
            r"C:\Windows\System32\wsl.exe -d Ubuntu-22.04"
        );
        assert_eq!(runs(&found[4]), r"C:\Windows\System32\wsl.exe -d Debian");
    }

    #[test]
    fn wsl_is_nowhere_without_a_distribution() {
        let mut machine = FakeMachine::windows();
        machine.file(r"C:\Windows\System32\wsl.exe");
        assert!(!names(&shells(&machine)).contains(&"WSL"));
        machine.distribution("{aaa}", "docker-desktop");
        assert!(!names(&shells(&machine)).contains(&"WSL"));
        // A key with no name in it is not a distribution.
        machine.keys(Hive::User, LXSS, &["{zzz}", "{aaa}"]);
        assert!(!names(&shells(&machine)).contains(&"WSL"));
    }

    #[test]
    fn git_bash_is_found_where_it_was_installed() {
        let mut machine = FakeMachine::windows();
        machine.register(
            Hive::User,
            r"SOFTWARE\GitForWindows",
            Some("InstallPath"),
            r"D:\Git",
        );
        machine.file(r"D:\Git\bin\bash.exe");
        machine.file(r"C:\Program Files\Git\bin\bash.exe");
        machine.file(r"C:\Users\me\AppData\Local\Programs\Git\bin\bash.exe");
        let found = shells(&machine);
        assert_eq!(
            runs(find(&found, "Git Bash")),
            r"D:\Git\bin\bash.exe --login -i"
        );
        assert_eq!(
            runs(find(&found, r"Git Bash (C:\Program Files\Git)")),
            r"C:\Program Files\Git\bin\bash.exe --login -i"
        );
        assert!(names(&found).contains(&r"Git Bash (C:\Users\me\AppData\Local\Programs\Git)"));
        assert_eq!(
            found
                .iter()
                .filter(|profile| profile.name.starts_with("Git Bash"))
                .count(),
            3
        );
    }

    #[test]
    fn git_bash_is_found_in_the_usual_places_without_the_registry() {
        for root in [
            r"C:\Program Files\Git",
            r"C:\Program Files (x86)\Git",
            r"C:\Users\me\AppData\Local\Programs\Git",
        ] {
            let mut machine = FakeMachine::windows();
            machine.file(&format!(r"{root}\bin\bash.exe"));
            let found = shells(&machine);
            let expected = format!(r"{root}\bin\bash.exe --login -i");
            assert_eq!(runs(find(&found, "Git Bash")), expected);
        }
    }

    #[test]
    fn msys2_has_a_shell_for_each_of_its_environments() {
        let mut machine = FakeMachine::windows();
        machine.file(r"C:\msys64\msys2_shell.cmd");
        let found = shells(&machine);
        let msys: Vec<&Profile> = found
            .iter()
            .filter(|p| p.name.starts_with("MSYS2"))
            .collect();
        let told: Vec<(&str, String)> = msys.iter().map(|p| (p.name.as_str(), runs(p))).collect();
        assert_eq!(
            told,
            [
                (
                    "MSYS2 MSYS",
                    r"C:\msys64\msys2_shell.cmd -defterm -here -no-start -msys".to_owned()
                ),
                (
                    "MSYS2 MINGW64",
                    r"C:\msys64\msys2_shell.cmd -defterm -here -no-start -mingw64".to_owned()
                ),
                (
                    "MSYS2 CLANG64",
                    r"C:\msys64\msys2_shell.cmd -defterm -here -no-start -clang64".to_owned()
                ),
                (
                    "MSYS2 UCRT64",
                    r"C:\msys64\msys2_shell.cmd -defterm -here -no-start -ucrt64".to_owned()
                ),
            ]
        );
    }

    #[test]
    fn msys2_on_another_drive_is_found_by_the_system_drive() {
        let mut machine = FakeMachine::windows();
        machine.set("SystemDrive", r"D:\");
        machine.file(r"D:\msys64\msys2_shell.cmd");
        assert!(names(&shells(&machine)).contains(&"MSYS2 UCRT64"));
    }

    #[test]
    fn cygwin_is_found_where_its_setup_says() {
        let mut machine = FakeMachine::windows();
        machine.register(
            Hive::Machine,
            r"SOFTWARE\Cygwin\setup",
            Some("rootdir"),
            r"\??\E:\cyg",
        );
        machine.file(r"E:\cyg\bin\bash.exe");
        machine.file(r"C:\cygwin64\bin\bash.exe");
        let found = shells(&machine);
        assert_eq!(
            runs(find(&found, "Cygwin")),
            r"E:\cyg\bin\bash.exe --login -i"
        );
        assert_eq!(
            runs(find(&found, r"Cygwin (C:\cygwin64)")),
            r"C:\cygwin64\bin\bash.exe --login -i"
        );

        let mut machine = FakeMachine::windows();
        machine.file(r"C:\cygwin64\bin\bash.exe");
        assert_eq!(
            runs(find(&shells(&machine), "Cygwin")),
            r"C:\cygwin64\bin\bash.exe --login -i"
        );
    }

    #[test]
    fn no_two_shells_have_one_name() {
        let mut machine = FakeMachine::windows();
        machine.file(r"C:\Windows\System32\wsl.exe");
        machine.distribution("{a}", "Ubuntu");
        machine.distribution("{b}", "ubuntu");
        let found = shells(&machine);
        let mut names: Vec<String> = found.iter().map(|p| p.name.to_lowercase()).collect();
        let count = names.len();
        names.sort();
        names.dedup();
        assert_eq!(names.len(), count);
    }

    #[test]
    fn openssh_is_the_one_windows_comes_with_or_else_the_first_on_the_path() {
        let mut machine = FakeMachine::windows();
        assert_eq!(openssh(&machine), None);
        machine.set("PATH", r"C:\Windows;C:\tools;C:\other");
        machine.file(r"C:\tools\ssh.exe");
        machine.file(r"C:\other\ssh.exe");
        assert_eq!(openssh(&machine), Some(PathBuf::from(r"C:\tools\ssh.exe")));
        machine.file(r"C:\Windows\System32\OpenSSH\ssh.exe");
        assert_eq!(
            openssh(&machine),
            Some(PathBuf::from(r"C:\Windows\System32\OpenSSH\ssh.exe"))
        );
    }

    #[test]
    fn what_is_found_is_a_profile_with_nothing_else_asked_for() {
        let mut machine = FakeMachine::windows();
        machine.file(r"C:\msys64\msys2_shell.cmd");
        for profile in shells(&machine) {
            assert_eq!(profile.directory, None, "{}", profile.name);
            assert!(profile.env.is_empty(), "{}", profile.name);
            assert_eq!(profile.tab_color, None);
            assert_eq!(profile.color_scheme, None);
            assert!(matches!(profile.run, Run::Program { .. }));
        }
    }
}
