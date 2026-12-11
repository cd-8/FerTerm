//! Where the config file is when the user has not said, where the
//! recordings are kept when the file does not say, and where the program
//! keeps whatever else it remembers. Also where the user keeps documents,
//! which the program only writes to when asked.
//!
//! # Portable mode
//!
//! A folder called `data` next to the program's executable makes the
//! program portable: it is then the place of everything that would be in
//! the user's folders, so that the program and what it has set and kept can
//! be carried on a stick, and left no trace on a machine that is not the
//! user's. The config file is `data\config.toml`, the recordings are in
//! `data\recordings` and anything else the program keeps is in `data`. A
//! file of that name does not count, and a folder is looked for each time
//! it is asked, not made: the user makes it, and removing it makes the
//! program as it was.

#[cfg(windows)]
mod windows;

use std::env;
use std::ffi::OsString;
use std::path::{Path, PathBuf};

/// The folder for documents in the user's home folder, where the system
/// has no other to say.
const DOCUMENTS: &str = "Documents";

/// The folder the file is in, within the folder a platform keeps
/// configuration in, and the name of the file.
const FOLDER: &str = "ferterm";
const FILE: &str = "config.toml";

/// The folder the recordings are in, within the folder the program keeps
/// its state in.
const RECORDINGS: &str = "recordings";

/// The folder next to the executable that makes the program portable, and
/// is the program's own folder for its state, the one that [`FOLDER`] is
/// otherwise within the platform's.
const PORTABLE: &str = "data";

/// The path of the config file on this platform, whether or not a file is
/// there:
///
/// - Windows: `%APPDATA%\ferterm\config.toml`.
/// - Linux and macOS: `$XDG_CONFIG_HOME/ferterm/config.toml`, and
///   `~/.config/ferterm/config.toml` when that variable is not set.
///
/// Where the program is portable, it is `data\config.toml` beside the
/// executable on every platform.
///
/// `None` if the environment does not say where the user's folders are, in
/// which case there is no file to read.
pub fn default_path() -> Option<PathBuf> {
    config_file_in(program_folder().as_deref(), Platform::this(), |name| {
        env::var_os(name)
    })
}

/// The folder that recordings are kept in on this platform when the
/// settings name none, whether or not it is there: `recordings` within
/// [`state_dir`].
///
/// `None` if the environment does not say where the user's folders are.
pub fn default_recordings_dir() -> Option<PathBuf> {
    recordings_dir_in(program_folder().as_deref(), Platform::this(), |name| {
        env::var_os(name)
    })
}

/// The folder the program keeps its own state in, whether or not it is
/// there: whatever it remembers from one run to the next that is neither a
/// setting nor a recording. A part of the program that has such files puts
/// them here, in a file or a folder of its own, and makes the folder first.
///
/// - Where the program is portable: `data` next to the executable.
/// - Windows: `%LOCALAPPDATA%\ferterm`. Not `%APPDATA%`, where the config
///   file is: that follows a user from one machine to the next where
///   profiles roam, and what is kept here is of the one machine.
/// - Linux and macOS: `$XDG_DATA_HOME/ferterm`, and `~/.local/share/ferterm`
///   when that variable is not set.
///
/// `None` if the environment does not say where the user's folders are.
pub fn state_dir() -> Option<PathBuf> {
    state_dir_in(program_folder().as_deref(), Platform::this(), |name| {
        env::var_os(name)
    })
}

/// The folder that the user keeps documents in, where a file that the user
/// asks for and does not say where goes, whether or not it is there. It is
/// the user's own whatever the program is, portable or not.
///
/// - Windows: the folder the system says, which is not always
///   `%USERPROFILE%\Documents`: it is moved to another drive, to OneDrive
///   or to a share, often. Where the system does not say, the folder of
///   that name in `%USERPROFILE%`.
/// - Linux and macOS: `~/Documents`.
///
/// `None` if the environment does not say where the user's folders are.
pub fn documents_dir() -> Option<PathBuf> {
    #[cfg(windows)]
    if let Some(known) = windows::documents() {
        return Some(known);
    }
    documents_dir_on(Platform::this(), |name| env::var_os(name))
}

/// The folder the executable is in, if the system says where that is.
fn program_folder() -> Option<PathBuf> {
    let executable = env::current_exe().ok()?;
    executable.parent().map(Path::to_path_buf)
}

/// The folder that makes the program portable, if one is in
/// `program_folder`, the folder the executable is in. Looked for in the
/// file system each time.
fn portable_in(program_folder: Option<&Path>) -> Option<PathBuf> {
    let data = program_folder?.join(PORTABLE);
    data.is_dir().then_some(data)
}

/// The path of the config file for an executable in `program_folder`, as
/// [`default_path`] says, under the rules of `platform` in an environment
/// where `var` gives the value of a variable. Of the file system it looks
/// only at what [`portable_in`] does.
fn config_file_in(
    program_folder: Option<&Path>,
    platform: Platform,
    var: impl Fn(&str) -> Option<OsString>,
) -> Option<PathBuf> {
    match portable_in(program_folder) {
        Some(data) => Some(data.join(FILE)),
        None => path_on(platform, var),
    }
}

/// The folder for the program's state for an executable in
/// `program_folder`, as [`state_dir`] says it, in the same way as
/// [`config_file_in`].
fn state_dir_in(
    program_folder: Option<&Path>,
    platform: Platform,
    var: impl Fn(&str) -> Option<OsString>,
) -> Option<PathBuf> {
    match portable_in(program_folder) {
        Some(data) => Some(data),
        None => state_dir_on(platform, var),
    }
}

/// The folder for the recordings for an executable in `program_folder`, as
/// [`default_recordings_dir`] says it, in the same way as
/// [`config_file_in`].
fn recordings_dir_in(
    program_folder: Option<&Path>,
    platform: Platform,
    var: impl Fn(&str) -> Option<OsString>,
) -> Option<PathBuf> {
    state_dir_in(program_folder, platform, var).map(|dir| dir.join(RECORDINGS))
}

/// The platforms whose rules for the place of the file are known. Every
/// other one is taken to follow Linux.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Platform {
    Windows,
    MacOs,
    Linux,
}

impl Platform {
    /// The one the program was built for.
    fn this() -> Platform {
        if cfg!(windows) {
            Platform::Windows
        } else if cfg!(target_os = "macos") {
            Platform::MacOs
        } else {
            Platform::Linux
        }
    }
}

/// The path of the config file under the rules of `platform`, in an
/// environment where `var` gives the value of a variable. No rule looks at
/// the file system, so the rules of every platform can be tried on any of
/// them.
fn path_on(platform: Platform, var: impl Fn(&str) -> Option<OsString>) -> Option<PathBuf> {
    // A variable that is set to nothing says nothing.
    let set = |name: &str| var(name).filter(|value| !value.is_empty());
    let config_dir = match platform {
        Platform::Windows => PathBuf::from(set("APPDATA")?),
        // macOS has a folder of its own for this, `~/Library/Application
        // Support`. It is not used. This file is written by hand, mostly by
        // people who keep such files under `~/.config` and carry them from
        // one machine to the next, and to them one path for macOS and
        // Linux is worth more than the platform's habit. That folder also
        // has a space in its name and is hidden in Finder.
        Platform::MacOs | Platform::Linux => xdg_config_home(set)?,
    };
    Some(config_dir.join(FOLDER).join(FILE))
}

/// The folder the recordings are kept in under the rules of `platform`, in
/// an environment where `var` gives the value of a variable. Like
/// [`path_on`], it does not look at the file system.
fn recordings_dir_on(
    platform: Platform,
    var: impl Fn(&str) -> Option<OsString>,
) -> Option<PathBuf> {
    state_dir_on(platform, var).map(|dir| dir.join(RECORDINGS))
}

/// The folder the program keeps its state in under the rules of `platform`,
/// in an environment where `var` gives the value of a variable. Like
/// [`path_on`], it does not look at the file system.
fn state_dir_on(platform: Platform, var: impl Fn(&str) -> Option<OsString>) -> Option<PathBuf> {
    let set = |name: &str| var(name).filter(|value| !value.is_empty());
    let data_dir = match platform {
        // Not `%APPDATA%`, where the config file is. That folder follows a
        // user from one machine to the next where profiles roam, and what
        // is kept here, a recording most of all, can be tens of megabytes
        // of what one machine showed.
        Platform::Windows => PathBuf::from(set("LOCALAPPDATA")?),
        // As for the config file, macOS follows Linux.
        Platform::MacOs | Platform::Linux => xdg_data_home(set)?,
    };
    Some(data_dir.join(FOLDER))
}

/// The folder for documents under the rules of `platform`, in an environment
/// where `var` gives the value of a variable: `Documents` in the user's
/// home folder. Like [`path_on`], it does not look at the file system.
fn documents_dir_on(platform: Platform, var: impl Fn(&str) -> Option<OsString>) -> Option<PathBuf> {
    let home = match platform {
        Platform::Windows => "USERPROFILE",
        Platform::MacOs | Platform::Linux => "HOME",
    };
    let home = var(home).filter(|value| !value.is_empty())?;
    Some(PathBuf::from(home).join(DOCUMENTS))
}

/// The folder the XDG rules give for configuration: `$XDG_CONFIG_HOME`,
/// and `~/.config` when that is not set.
fn xdg_config_home(set: impl Fn(&str) -> Option<OsString>) -> Option<PathBuf> {
    xdg_home(set, "XDG_CONFIG_HOME", &[".config"])
}

/// The folder the XDG rules give for a user's data: `$XDG_DATA_HOME`, and
/// `~/.local/share` when that is not set.
fn xdg_data_home(set: impl Fn(&str) -> Option<OsString>) -> Option<PathBuf> {
    xdg_home(set, "XDG_DATA_HOME", &[".local", "share"])
}

/// One of the folders of the XDG rules: the one that `variable` names, and
/// the folder at `fallback` under the user's home when that is not set. By
/// those rules a value that is not an absolute path counts as not set.
fn xdg_home(
    set: impl Fn(&str) -> Option<OsString>,
    variable: &str,
    fallback: &[&str],
) -> Option<PathBuf> {
    let absolute = |dir: &OsString| dir.as_encoded_bytes().starts_with(b"/");
    match set(variable).filter(absolute) {
        Some(dir) => Some(PathBuf::from(dir)),
        None => {
            let home = PathBuf::from(set("HOME")?);
            Some(fallback.iter().fold(home, |dir, part| dir.join(part)))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::sync::atomic::{AtomicUsize, Ordering};

    /// An environment that holds the given variables and no others.
    fn env<'a>(vars: &'a [(&'a str, &'a str)]) -> impl Fn(&str) -> Option<OsString> + 'a {
        |name| {
            let var = vars.iter().find(|(var, _)| *var == name);
            var.map(|(_, value)| OsString::from(value))
        }
    }

    fn joined(dir: &str, parts: &[&str]) -> PathBuf {
        parts
            .iter()
            .fold(PathBuf::from(dir), |path, part| path.join(part))
    }

    /// A folder in the temporary folder that stands in for the one the
    /// executable is in, which is gone when the test is over.
    struct ProgramFolder(PathBuf);

    impl ProgramFolder {
        /// An empty folder that nothing else uses: not another call, and
        /// not another run of the tests.
        fn new(name: &str) -> ProgramFolder {
            static COUNT: AtomicUsize = AtomicUsize::new(0);
            let number = COUNT.fetch_add(1, Ordering::Relaxed);
            let folder = format!("ferterm-path-{}-{number}-{name}", std::process::id());
            let path = std::env::temp_dir().join(folder);
            fs::create_dir_all(&path).unwrap();
            ProgramFolder(path)
        }

        /// The same with a folder of the name that makes the program
        /// portable in it.
        fn portable(name: &str) -> ProgramFolder {
            let folder = ProgramFolder::new(name);
            fs::create_dir(folder.0.join("data")).unwrap();
            folder
        }

        fn data(&self) -> PathBuf {
            self.0.join("data")
        }
    }

    impl Drop for ProgramFolder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    /// An environment with the folders of a user on every platform.
    const USER: [(&str, &str); 4] = [
        ("APPDATA", r"C:\Users\ada\AppData\Roaming"),
        ("LOCALAPPDATA", r"C:\Users\ada\AppData\Local"),
        ("HOME", "/home/ada"),
        ("XDG_DATA_HOME", "/home/ada/data"),
    ];

    #[test]
    fn on_windows_the_file_is_under_appdata() {
        let vars = [
            ("APPDATA", r"C:\Users\ada\AppData\Roaming"),
            ("HOME", "/home/ada"),
            ("XDG_CONFIG_HOME", "/xdg"),
            ("USERPROFILE", r"C:\Users\ada"),
        ];
        assert_eq!(
            path_on(Platform::Windows, env(&vars)),
            Some(joined(
                r"C:\Users\ada\AppData\Roaming",
                &["ferterm", "config.toml"]
            ))
        );
    }

    #[test]
    fn on_windows_there_is_no_path_without_appdata() {
        let home_only = [("HOME", "/home/ada"), ("XDG_CONFIG_HOME", "/xdg")];
        assert_eq!(path_on(Platform::Windows, env(&home_only)), None);
        assert_eq!(path_on(Platform::Windows, env(&[("APPDATA", "")])), None);
        assert_eq!(path_on(Platform::Windows, env(&[])), None);
    }

    #[test]
    fn on_linux_and_macos_the_file_is_under_the_xdg_folder() {
        let vars = [
            ("XDG_CONFIG_HOME", "/home/ada/dotfiles"),
            ("HOME", "/home/ada"),
            ("APPDATA", r"C:\nowhere"),
        ];
        for platform in [Platform::Linux, Platform::MacOs] {
            assert_eq!(
                path_on(platform, env(&vars)),
                Some(joined("/home/ada/dotfiles", &["ferterm", "config.toml"])),
                "{platform:?}"
            );
        }
    }

    #[test]
    fn without_the_xdg_folder_the_file_is_under_dot_config_at_home() {
        let unset = [("HOME", "/home/ada")];
        let empty = [("XDG_CONFIG_HOME", ""), ("HOME", "/home/ada")];
        // The rules of XDG: a relative path is as good as none.
        let relative = [
            ("XDG_CONFIG_HOME", "dotfiles/config"),
            ("HOME", "/home/ada"),
        ];
        for platform in [Platform::Linux, Platform::MacOs] {
            for vars in [&unset[..], &empty, &relative] {
                assert_eq!(
                    path_on(platform, env(vars)),
                    Some(joined("/home/ada", &[".config", "ferterm", "config.toml"])),
                    "{platform:?} with {vars:?}"
                );
            }
        }
    }

    #[test]
    fn macos_does_not_use_its_application_support_folder() {
        let path = path_on(Platform::MacOs, env(&[("HOME", "/Users/ada")])).unwrap();
        assert_eq!(
            path,
            joined("/Users/ada", &[".config", "ferterm", "config.toml"])
        );
        assert!(!path.to_string_lossy().contains("Library"));
    }

    #[test]
    fn on_linux_and_macos_there_is_no_path_without_a_home() {
        let nothing = [];
        let empty = [("HOME", "")];
        let windows = [("APPDATA", r"C:\Users\ada\AppData\Roaming")];
        // A relative XDG folder is passed over, and then there is nothing
        // to fall back on.
        let relative = [("XDG_CONFIG_HOME", "config")];
        for platform in [Platform::Linux, Platform::MacOs] {
            for vars in [&nothing[..], &empty, &windows, &relative] {
                assert_eq!(path_on(platform, env(vars)), None, "{platform:?} {vars:?}");
            }
        }
    }

    #[test]
    fn the_xdg_folder_is_enough_without_a_home() {
        assert_eq!(
            path_on(Platform::Linux, env(&[("XDG_CONFIG_HOME", "/etc/xdg")])),
            Some(joined("/etc/xdg", &["ferterm", "config.toml"]))
        );
    }

    #[test]
    fn the_file_has_the_same_name_in_the_same_folder_everywhere() {
        let vars = [
            ("APPDATA", r"C:\a"),
            ("HOME", "/h"),
            ("XDG_CONFIG_HOME", "/x"),
        ];
        for platform in [Platform::Windows, Platform::MacOs, Platform::Linux] {
            let path = path_on(platform, env(&vars)).unwrap();
            assert_eq!(path.file_name().unwrap(), "config.toml", "{platform:?}");
            assert_eq!(
                path.parent().unwrap().file_name().unwrap(),
                "ferterm",
                "{platform:?}"
            );
        }
    }

    /// The real environment of the machine the tests run on: only that the
    /// answer has the shape the rules give it. Nothing is read or written.
    #[test]
    fn the_path_on_this_machine_ends_as_the_rules_say() {
        if let Some(path) = default_path() {
            assert!(
                path.ends_with(Path::new("ferterm").join("config.toml")),
                "{path:?}"
            );
        }
        if let Some(dir) = default_recordings_dir() {
            assert!(
                dir.ends_with(Path::new("ferterm").join("recordings")),
                "{dir:?}"
            );
        }
    }

    #[test]
    fn on_windows_the_recordings_are_under_the_local_appdata() {
        let vars = [
            ("APPDATA", r"C:\Users\ada\AppData\Roaming"),
            ("LOCALAPPDATA", r"C:\Users\ada\AppData\Local"),
            ("HOME", "/home/ada"),
            ("XDG_DATA_HOME", "/xdg"),
        ];
        assert_eq!(
            recordings_dir_on(Platform::Windows, env(&vars)),
            Some(joined(
                r"C:\Users\ada\AppData\Local",
                &["ferterm", "recordings"]
            ))
        );
        // Not beside the config file, which is where profiles roam.
        let roaming = [("APPDATA", r"C:\Users\ada\AppData\Roaming")];
        assert_eq!(recordings_dir_on(Platform::Windows, env(&roaming)), None);
        let empty = [("LOCALAPPDATA", "")];
        assert_eq!(recordings_dir_on(Platform::Windows, env(&empty)), None);
    }

    #[test]
    fn on_linux_and_macos_the_recordings_are_under_the_xdg_data_folder() {
        let set = [
            ("XDG_DATA_HOME", "/home/ada/data"),
            ("XDG_CONFIG_HOME", "/home/ada/dotfiles"),
            ("HOME", "/home/ada"),
            ("LOCALAPPDATA", r"C:\nowhere"),
        ];
        let unset = [("HOME", "/home/ada"), ("XDG_CONFIG_HOME", "/elsewhere")];
        let relative = [("XDG_DATA_HOME", "data"), ("HOME", "/home/ada")];
        for platform in [Platform::Linux, Platform::MacOs] {
            assert_eq!(
                recordings_dir_on(platform, env(&set)),
                Some(joined("/home/ada/data", &["ferterm", "recordings"])),
                "{platform:?}"
            );
            for vars in [&unset[..], &relative] {
                assert_eq!(
                    recordings_dir_on(platform, env(vars)),
                    Some(joined(
                        "/home/ada",
                        &[".local", "share", "ferterm", "recordings"]
                    )),
                    "{platform:?} with {vars:?}"
                );
            }
            assert_eq!(recordings_dir_on(platform, env(&[])), None, "{platform:?}");
        }
    }

    // Portable mode.

    #[test]
    fn without_a_data_folder_the_program_keeps_to_the_users_folders() {
        let folder = ProgramFolder::new("plain");
        for platform in [Platform::Windows, Platform::MacOs, Platform::Linux] {
            let beside = Some(folder.0.as_path());
            assert_eq!(
                config_file_in(beside, platform, env(&USER)),
                path_on(platform, env(&USER)),
                "{platform:?}"
            );
            assert_eq!(
                state_dir_in(beside, platform, env(&USER)),
                state_dir_on(platform, env(&USER)),
                "{platform:?}"
            );
            assert_eq!(
                recordings_dir_in(beside, platform, env(&USER)),
                recordings_dir_on(platform, env(&USER)),
                "{platform:?}"
            );
        }
    }

    #[test]
    fn a_data_folder_next_to_the_program_holds_everything_the_program_keeps() {
        let folder = ProgramFolder::portable("portable");
        let data = folder.data();
        for platform in [Platform::Windows, Platform::MacOs, Platform::Linux] {
            let beside = Some(folder.0.as_path());
            // The user's folders do not count, nor does their absence.
            for vars in [&USER[..], &[]] {
                assert_eq!(
                    config_file_in(beside, platform, env(vars)),
                    Some(data.join("config.toml")),
                    "{platform:?}"
                );
                assert_eq!(
                    state_dir_in(beside, platform, env(vars)),
                    Some(data.clone()),
                    "{platform:?}"
                );
                assert_eq!(
                    recordings_dir_in(beside, platform, env(vars)),
                    Some(data.join("recordings")),
                    "{platform:?}"
                );
            }
        }
    }

    #[test]
    fn the_recordings_are_within_the_folder_for_the_state_wherever_that_is() {
        let folder = ProgramFolder::portable("recordings");
        let plain = ProgramFolder::new("recordings-plain");
        for beside in [folder.0.as_path(), plain.0.as_path()] {
            for platform in [Platform::Windows, Platform::MacOs, Platform::Linux] {
                let state = state_dir_in(Some(beside), platform, env(&USER)).unwrap();
                assert_eq!(
                    recordings_dir_in(Some(beside), platform, env(&USER)),
                    Some(state.join("recordings")),
                    "{platform:?}"
                );
            }
        }
    }

    #[test]
    fn on_each_platform_the_state_is_in_the_folder_of_the_program_among_the_users_data() {
        assert_eq!(
            state_dir_on(Platform::Windows, env(&USER)),
            Some(joined(r"C:\Users\ada\AppData\Local", &["ferterm"]))
        );
        for platform in [Platform::Linux, Platform::MacOs] {
            assert_eq!(
                state_dir_on(platform, env(&USER)),
                Some(joined("/home/ada/data", &["ferterm"])),
                "{platform:?}"
            );
            let unset = [("HOME", "/home/ada")];
            assert_eq!(
                state_dir_on(platform, env(&unset)),
                Some(joined("/home/ada", &[".local", "share", "ferterm"])),
                "{platform:?}"
            );
            assert_eq!(state_dir_on(platform, env(&[])), None, "{platform:?}");
        }
        assert_eq!(state_dir_on(Platform::Windows, env(&[])), None);
    }

    #[test]
    fn a_file_called_data_does_not_make_the_program_portable() {
        let folder = ProgramFolder::new("file");
        fs::write(folder.data(), "not a folder").unwrap();
        assert_eq!(portable_in(Some(&folder.0)), None);
        assert_eq!(
            config_file_in(Some(&folder.0), Platform::Windows, env(&USER)),
            path_on(Platform::Windows, env(&USER))
        );
    }

    #[test]
    fn the_folder_is_looked_for_each_time_and_never_made() {
        let folder = ProgramFolder::new("each-time");
        assert_eq!(portable_in(Some(&folder.0)), None);
        assert!(!folder.data().exists());

        fs::create_dir(folder.data()).unwrap();
        assert_eq!(portable_in(Some(&folder.0)), Some(folder.data()));
        fs::remove_dir(folder.data()).unwrap();
        assert_eq!(portable_in(Some(&folder.0)), None);

        // A program that does not know where it is cannot be portable.
        assert_eq!(portable_in(None), None);
        assert_eq!(
            state_dir_in(None, Platform::Windows, env(&USER)),
            state_dir_on(Platform::Windows, env(&USER))
        );
    }

    /// The real executable's folder: only that what is asked for has the
    /// shape the rules give it. Nothing is read or written there.
    #[test]
    fn the_state_on_this_machine_is_where_the_rules_say() {
        if let Some(dir) = state_dir() {
            assert!(
                dir.ends_with(Path::new("ferterm")) || dir.ends_with(PORTABLE),
                "{dir:?}"
            );
        }
    }

    #[test]
    fn documents_are_in_the_documents_folder_of_the_home_folder() {
        let windows = [("USERPROFILE", r"C:\Users\ada"), ("HOME", "/wrong")];
        assert_eq!(
            documents_dir_on(Platform::Windows, env(&windows)),
            Some(joined(r"C:\Users\ada", &["Documents"]))
        );
        let unix = [("USERPROFILE", r"C:\wrong"), ("HOME", "/home/ada")];
        for platform in [Platform::Linux, Platform::MacOs] {
            assert_eq!(
                documents_dir_on(platform, env(&unix)),
                Some(joined("/home/ada", &["Documents"]))
            );
        }
    }

    #[test]
    fn without_a_home_folder_there_is_no_folder_for_documents() {
        assert_eq!(documents_dir_on(Platform::Windows, env(&[])), None);
        let empty = [("USERPROFILE", ""), ("HOME", "")];
        assert_eq!(documents_dir_on(Platform::Windows, env(&empty)), None);
        assert_eq!(documents_dir_on(Platform::Linux, env(&empty)), None);
        // A folder of the other platform's variable is no home.
        let other = [("USERPROFILE", r"C:\Users\ada")];
        assert_eq!(documents_dir_on(Platform::Linux, env(&other)), None);
    }

    /// The real environment: only that what is asked for is a place. Nothing
    /// is read or written there.
    #[test]
    fn the_documents_folder_on_this_machine_is_an_absolute_path() {
        if let Some(dir) = documents_dir() {
            assert!(dir.is_absolute(), "{dir:?}");
        }
    }
}
