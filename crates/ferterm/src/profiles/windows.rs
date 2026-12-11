//! The Windows machine that detection looks at: its environment, its file
//! system and its registry.
//!
//! Everything here only reads, and nothing is started.

use std::ffi::OsString;
use std::fs;
use std::path::Path;
use std::ptr;

use windows_sys::Win32::Foundation::{ERROR_NO_MORE_ITEMS, ERROR_SUCCESS};
use windows_sys::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, REG_EXPAND_SZ, REG_SZ, RegCloseKey,
    RegEnumKeyExW, RegOpenKeyExW, RegQueryValueExW,
};

use super::detect::{Hive, Machine, openssh, shells};
use super::{Profile, Run, Serial};

/// The most characters a name of a registry key has, and one more for the
/// NUL that ends it.
const KEY_NAME_CHARS: usize = 256;

/// The machine this program runs on.
pub struct ThisMachine;

/// The machine this program runs on.
pub fn this_machine() -> ThisMachine {
    ThisMachine
}

/// The shells that this machine has, as [`shells`] finds them.
pub fn detect() -> Vec<Profile> {
    shells(&ThisMachine)
}

/// The serial ports that this machine has now, each as a profile called
/// `Serial COM3`, at the usual settings.
pub fn serial_ports() -> Vec<Profile> {
    let port = |port: String| Profile {
        name: format!("Serial {port}"),
        ..Profile::running(Run::Serial(Serial::on(port)))
    };
    crate::serial::ports().into_iter().map(port).collect()
}

/// What starts the connections of the profiles: the `ssh` that Windows comes
/// with, or else the first on the `PATH`, or else the name `ssh`, for the
/// system to look for as it does for any program and to say that it cannot
/// find when the profile is started.
///
/// This looks at one file, and at the `PATH` where that is not there.
pub fn ssh_program() -> OsString {
    match openssh(&ThisMachine) {
        Some(found) => found.into_os_string(),
        None => "ssh".into(),
    }
}

impl Machine for ThisMachine {
    fn var(&self, name: &str) -> Option<OsString> {
        std::env::var_os(name)
    }

    fn is_file(&self, path: &Path) -> bool {
        // An alias of a program of the Store is a file that the system
        // does not let a program look into, but it is found.
        match fs::metadata(path) {
            Ok(found) => found.is_file(),
            Err(_) => fs::symlink_metadata(path).is_ok_and(|found| !found.is_dir()),
        }
    }

    fn folders(&self, parent: &Path) -> Vec<OsString> {
        let Ok(entries) = fs::read_dir(parent) else {
            return Vec::new();
        };
        let folders = entries.flatten();
        let folders = folders.filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()));
        folders.map(|entry| entry.file_name()).collect()
    }

    fn registry_text(&self, hive: Hive, key: &str, value: Option<&str>) -> Option<String> {
        let key = Key::open(hive, key)?;
        let value: Option<Vec<u16>> = value.map(wide);
        let name = value.as_ref().map_or(ptr::null(), |name| name.as_ptr());
        let (mut kind, mut bytes) = (0, 0);
        // SAFETY: the key is open, `name` is null or ends in a NUL, and a
        // null buffer asks for the size alone, which is written to `bytes`.
        let found = unsafe {
            RegQueryValueExW(
                key.0,
                name,
                ptr::null(),
                &mut kind,
                ptr::null_mut(),
                &mut bytes,
            )
        };
        if found != ERROR_SUCCESS || !matches!(kind, REG_SZ | REG_EXPAND_SZ) {
            return None;
        }
        let mut text = vec![0u16; bytes as usize / 2 + 1];
        let mut bytes = (text.len() * 2) as u32;
        // SAFETY: as above, with a buffer that holds `bytes` bytes.
        let found = unsafe {
            RegQueryValueExW(
                key.0,
                name,
                ptr::null(),
                &mut kind,
                text.as_mut_ptr().cast(),
                &mut bytes,
            )
        };
        if found != ERROR_SUCCESS {
            return None;
        }
        text.truncate(bytes as usize / 2);
        // What a value says ends in a NUL, as far as it is written to.
        let end = text
            .iter()
            .position(|&unit| unit == 0)
            .unwrap_or(text.len());
        Some(String::from_utf16_lossy(&text[..end]))
    }

    fn registry_keys(&self, hive: Hive, key: &str) -> Vec<String> {
        let Some(key) = Key::open(hive, key) else {
            return Vec::new();
        };
        let mut names = Vec::new();
        for index in 0.. {
            let mut name = [0u16; KEY_NAME_CHARS];
            let mut chars = name.len() as u32;
            // SAFETY: the key is open and `name` holds `chars` characters;
            // what else could be asked for is not.
            let found = unsafe {
                RegEnumKeyExW(
                    key.0,
                    index,
                    name.as_mut_ptr(),
                    &mut chars,
                    ptr::null(),
                    ptr::null_mut(),
                    ptr::null_mut(),
                    ptr::null_mut(),
                )
            };
            if found == ERROR_NO_MORE_ITEMS || found != ERROR_SUCCESS {
                break;
            }
            names.push(String::from_utf16_lossy(&name[..chars as usize]));
        }
        names
    }
}

/// A registry key that is open, and is closed when this is dropped.
struct Key(HKEY);

impl Key {
    /// The key at `path` of `hive`, opened to be read. `None` if there is no
    /// such key or it is not for this program to read.
    fn open(hive: Hive, path: &str) -> Option<Key> {
        let root = match hive {
            Hive::Machine => HKEY_LOCAL_MACHINE,
            Hive::User => HKEY_CURRENT_USER,
        };
        let path = wide(path);
        let mut key = ptr::null_mut();
        // SAFETY: `path` ends in a NUL and `key` is valid for writes.
        let opened = unsafe { RegOpenKeyExW(root, path.as_ptr(), 0, KEY_READ, &mut key) };
        (opened == ERROR_SUCCESS).then_some(Key(key))
    }
}

impl Drop for Key {
    fn drop(&mut self) {
        // SAFETY: the key was opened by `open` and is closed only here.
        unsafe { RegCloseKey(self.0) };
    }
}

/// `text` as a wide string that ends in a NUL.
fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use super::*;

    /// The one thing that is on every Windows: the registry's own key for
    /// the system.
    #[test]
    fn the_registry_is_read() {
        let machine = ThisMachine;
        let key = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion";
        let name = machine.registry_text(Hive::Machine, key, Some("ProductName"));
        assert!(name.is_some_and(|name| name.contains("Windows")));
        assert_eq!(
            machine.registry_text(Hive::Machine, key, Some("NoSuchValue")),
            None
        );
        assert_eq!(
            machine.registry_text(Hive::Machine, r"SOFTWARE\NoSuchKeyOfFerTerm", None),
            None
        );
        let keys = machine.registry_keys(Hive::Machine, r"SOFTWARE\Microsoft\Windows NT");
        assert!(keys.iter().any(|key| key == "CurrentVersion"), "{keys:?}");
        assert!(
            machine
                .registry_keys(Hive::User, r"Software\NoSuchKeyOfFerTerm")
                .is_empty()
        );
    }

    #[test]
    fn the_file_system_and_the_environment_are_read() {
        let machine = ThisMachine;
        let system = machine.var("SystemRoot").unwrap();
        let system = Path::new(&system).join("System32");
        assert!(machine.is_file(&system.join("cmd.exe")));
        assert!(!machine.is_file(&system));
        assert!(!machine.is_file(&system.join("no-such-file-of-ferterm.exe")));
        let folders = machine.folders(&system);
        assert!(
            folders
                .iter()
                .any(|name| name.eq_ignore_ascii_case("WindowsPowerShell"))
        );
        assert!(
            machine
                .folders(&system.join("no-such-folder-of-ferterm"))
                .is_empty()
        );
    }

    /// Windows PowerShell and the command prompt are on every machine this
    /// runs on, and looking is quick: it is done when the list of profiles
    /// is first opened, with the keyboard waiting.
    #[test]
    fn this_machine_has_its_shells_and_they_are_found_in_a_moment() {
        let started = Instant::now();
        let found = shells(&ThisMachine);
        let took = started.elapsed();
        let names: Vec<&str> = found.iter().map(|profile| profile.name.as_str()).collect();
        assert!(names.contains(&"Windows PowerShell"), "{names:?}");
        assert!(names.contains(&"Command Prompt"), "{names:?}");
        eprintln!("detection took {took:?} and found {names:?}");
        assert!(took.as_millis() < 500, "detection took {took:?}");
    }

    #[test]
    fn ssh_is_the_one_of_windows_or_a_name_for_the_system_to_look_for() {
        let program = ssh_program().to_string_lossy().to_lowercase();
        assert!(
            program == "ssh" || program.ends_with("ssh.exe"),
            "{program}"
        );
    }
}
