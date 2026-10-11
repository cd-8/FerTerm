//! Where the config file is when the user has not said, and where the
//! recordings are kept when the file does not say.

use std::env;
use std::ffi::OsString;
use std::path::PathBuf;

/// The folder the file is in, within the folder a platform keeps
/// configuration in, and the name of the file.
const FOLDER: &str = "ferterm";
const FILE: &str = "config.toml";

/// The folder the recordings are in, within the program's own among the
/// folders a platform keeps data in.
const RECORDINGS: &str = "recordings";

/// The path of the config file on this platform, whether or not a file is
/// there:
///
/// - Windows: `%APPDATA%\ferterm\config.toml`.
/// - Linux and macOS: `$XDG_CONFIG_HOME/ferterm/config.toml`, and
///   `~/.config/ferterm/config.toml` when that variable is not set.
///
/// `None` if the environment does not say where the user's folders are, in
/// which case there is no file to read.
pub fn default_path() -> Option<PathBuf> {
    path_on(Platform::this(), |name| env::var_os(name))
}

/// The folder that recordings are kept in on this platform when the
/// settings name none, whether or not it is there:
///
/// - Windows: `%LOCALAPPDATA%\ferterm\recordings`.
/// - Linux and macOS: `$XDG_DATA_HOME/ferterm/recordings`, and
///   `~/.local/share/ferterm/recordings` when that variable is not set.
///
/// `None` if the environment does not say where the user's folders are.
pub fn default_recordings_dir() -> Option<PathBuf> {
    recordings_dir_on(Platform::this(), |name| env::var_os(name))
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
    let set = |name: &str| var(name).filter(|value| !value.is_empty());
    let data_dir = match platform {
        // Not `%APPDATA%`, where the config file is. That folder follows a
        // user from one machine to the next where profiles roam, and a
        // recording can be tens of megabytes of what one machine showed.
        Platform::Windows => PathBuf::from(set("LOCALAPPDATA")?),
        // As for the config file, macOS follows Linux.
        Platform::MacOs | Platform::Linux => xdg_data_home(set)?,
    };
    Some(data_dir.join(FOLDER).join(RECORDINGS))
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
    use std::path::Path;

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
}
