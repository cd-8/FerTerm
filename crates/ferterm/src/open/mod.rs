//! Opening an address of the web in the user's browser, and the program's
//! own config file in the user's editor.
//!
//! [`url`] hands an address to the system, which opens it in the program the
//! user has chosen for such addresses:
//!
//! ```ignore
//! if open::takes(address) {
//!     open::url(address)?;
//! }
//! ```
//!
//! What is opened here was printed by a shell, which is anything at all,
//! and the system's way of opening things is also its way of running them:
//! handed the path of a program, it starts that program. So one kind of
//! thing only is ever handed over, an address of the web, and [`url`]
//! refuses the rest itself, whatever its caller has looked at. What it
//! takes, which is what [`takes`] says yes to:
//!
//! - It starts with `http://` or `https://`, in either case, and the name
//!   of a host follows. No other scheme is taken, `file://` least of all,
//!   and neither is a path.
//! - It has no blank, no control character and no double quote in it. None
//!   of them is written in an address as it is, and each can end one early
//!   for a program that is handed it.
//! - It is no longer than `LONGEST` bytes.
//!
//! What their caller can count on besides:
//!
//! - Nothing waits for the browser. [`url`] returns when the system has
//!   taken the address, which is before any page shows.
//! - The address is passed on as it is. Nothing in it is completed,
//!   escaped or looked up.
//!
//! # The program's own file
//!
//! [`config_file`] is the one other thing that is opened, and it is opened
//! on terms of its own. A path is a thing that the system runs as readily
//! as it opens it, so [`url`] takes none. The path that [`config_file`]
//! takes is one that the program has made itself, from where the platform
//! keeps its config file or from the file that its own command line names,
//! and it is never one that any text from outside, a shell's output
//! above all, has named. A caller hands it nothing else. It still refuses
//! what it should not take whoever asks:
//!
//! - A path that is not a file that is there: no folder, no address and no
//!   file that is not yet made.
//! - A path with a NUL in it.
//!
//! A file that is called `.toml`, which is what a config file is, is
//! opened in the program that the system has set up for such files. Where
//! there is none, and for a file with another name, it is opened in the
//! system's own plain text editor, which cannot run anything. That is
//! Notepad on Windows. A path is never given to the system to open in
//! whatever program its name suggests but for one of those.
//!
//! Each platform has its own way of handing the address over, in a file of
//! its own that is chosen at compile time and defines `launch`. In test
//! builds that is a list in memory instead (see `fake.rs`): the browser
//! belongs to whoever is working at the machine, so no test of the program
//! can start one through this module.

use std::io;
use std::path::Path;

#[cfg(windows)]
mod windows;
#[cfg(all(windows, not(test)))]
use windows::{launch, launch_file};

#[cfg(unix)]
mod unix;
#[cfg(all(unix, not(test)))]
use unix::{launch, launch_file};

#[cfg(test)]
mod fake;
#[cfg(test)]
pub use fake::{fail_next, opened, opened_files};
#[cfg(test)]
use fake::{launch, launch_file};

#[cfg(not(any(windows, unix)))]
compile_error!("ferterm::open has no way to open an address on this platform yet");

/// The longest address that is opened, in bytes. Browsers take about this
/// much in their address bars, and Windows takes little more from anybody.
const LONGEST: usize = 2048;

/// The schemes of the addresses that are opened.
const SCHEMES: [&str; 2] = ["http://", "https://"];

/// Opens `address` in the user's browser.
///
/// # Errors
///
/// `InvalidInput` for an address that is not one of those the top of this
/// file lists: nothing was handed to the system. Any other error means the
/// system did not take the address, as when no program is set up to open
/// one.
pub fn url(address: &str) -> io::Result<()> {
    match refusal(address) {
        Some(why) => Err(io::Error::new(io::ErrorKind::InvalidInput, why)),
        None => launch(address),
    }
}

/// Opens the config file at `path` in the user's editor, which the top of
/// this file says more of.
///
/// Only a path that the program built itself is to be given: this is not
/// for what a shell has printed, or for anything else that a stranger may
/// have written. What is refused whoever asks is a path that is not a file
/// that is there.
///
/// Nothing waits for the editor. This returns when the system has started
/// it.
///
/// # Errors
///
/// `InvalidInput` for a path that is not taken: nothing was started. Any
/// other error means the system could not start a program to open the file
/// with, which is not the case where Notepad, or the editor the platform
/// comes with, is there.
pub fn config_file(path: &Path) -> io::Result<()> {
    match file_refusal(path) {
        Some(why) => Err(io::Error::new(io::ErrorKind::InvalidInput, why)),
        None => launch_file(path),
    }
}

/// Why the file at `path` is not opened, or `None` if it is.
fn file_refusal(path: &Path) -> Option<&'static str> {
    if path.to_string_lossy().contains('\0') {
        return Some("the path has a NUL in it");
    }
    match path.metadata() {
        Ok(found) if found.is_file() => None,
        _ => Some("the path is not that of a file that is there"),
    }
}

/// Whether [`url`] hands `address` to the system. A caller that offers the
/// user things to open asks this, to offer only what will be opened.
pub fn takes(address: &str) -> bool {
    refusal(address).is_none()
}

/// Why `address` is not opened, or `None` if it is.
fn refusal(address: &str) -> Option<&'static str> {
    if address.len() > LONGEST {
        return Some("the address is too long to open");
    }
    let after_scheme = SCHEMES.iter().find_map(|scheme| {
        let (start, rest) = address.split_at_checked(scheme.len())?;
        start.eq_ignore_ascii_case(scheme).then_some(rest)
    });
    let Some(host) = after_scheme else {
        return Some("only addresses that start with http:// or https:// are opened");
    };
    // A name, a number, or an IPv6 number in its brackets.
    if !host.starts_with(|c: char| c.is_alphanumeric() || c == '[') {
        return Some("the address names no host");
    }
    let unwritten = |c: char| c.is_control() || c.is_whitespace() || c == '"';
    if address.contains(unwritten) {
        return Some("the address has a character in it that no address is written with");
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What `url` says of an address it does not open.
    fn refused(address: &str) -> String {
        let error = url(address).expect_err(address);
        assert_eq!(error.kind(), io::ErrorKind::InvalidInput, "{address:?}");
        assert!(!takes(address), "{address:?}");
        error.to_string()
    }

    #[test]
    fn an_address_of_the_web_is_handed_over_as_it_is() {
        let addresses = [
            "https://example.com/E0425",
            "http://example.com",
            "HTTPS://Example.COM/a?b=c&d=%20e#f",
            "http://127.0.0.1:8080/",
            "http://[::1]:3000/x",
            "https://de.wikipedia.org/wiki/Stra\u{df}e_(Begriff)",
            "https://\u{4f8b}\u{3048}.jp/",
        ];
        for address in addresses {
            assert!(takes(address), "{address}");
            url(address).unwrap();
        }
        assert_eq!(opened(), addresses);
        // Asked again, there is nothing that has not been told.
        assert_eq!(opened(), [] as [&str; 0]);
    }

    #[test]
    fn nothing_but_an_address_of_the_web_is_ever_handed_over() {
        let others = [
            "",
            "example.com",
            "www.example.com",
            // What the system would run, or open in some other program.
            r"C:\Windows\System32\calc.exe",
            "calc.exe",
            "/bin/sh",
            "./run.sh",
            r"\\server\share\setup.exe",
            "file:///C:/Windows/System32/calc.exe",
            "file://server/share/setup.exe",
            "ftp://example.com/file",
            "javascript:alert(1)",
            "mailto:someone@example.com",
            "ms-settings:display",
            "shell:startup",
            "82881a5",
            // Not quite the scheme.
            "http:/example.com",
            "http:example.com",
            "https//example.com",
            "xhttp://example.com",
            " https://example.com",
            "ttps://example.com",
        ];
        let only = "only addresses that start with http:// or https:// are opened";
        for other in others {
            assert_eq!(refused(other), only, "{other:?}");
        }
        assert_eq!(opened(), [] as [&str; 0]);
    }

    #[test]
    fn an_address_without_a_host_is_refused() {
        for address in [
            "http://",
            "https://",
            "https:///etc/passwd",
            "http://?q=1",
            "https://-option",
            "https://.",
            "http://\\\\server\\share",
        ] {
            assert_eq!(refused(address), "the address names no host", "{address:?}");
        }
        assert_eq!(opened(), [] as [&str; 0]);
    }

    #[test]
    fn an_address_with_a_blank_a_quote_or_a_control_character_is_refused() {
        for address in [
            "https://example.com/a b",
            "https://example.com/\" --flag",
            "https://example.com/\0",
            "https://example.com/\r\ncalc.exe",
            "https://example.com/\t",
            "https://example.com/\x1b[2J",
            "https://example.com/\u{9b}",
            "https://example.com/\u{a0}",
            "https://example.com/\u{2028}",
            "https://example.com ",
        ] {
            assert_eq!(
                refused(address),
                "the address has a character in it that no address is written with",
                "{address:?}"
            );
        }
        assert_eq!(opened(), [] as [&str; 0]);
    }

    #[test]
    fn an_address_is_opened_up_to_a_length_and_no_longer() {
        let start = "https://example.com/";
        let longest = format!("{start}{}", "a".repeat(LONGEST - start.len()));
        assert_eq!(longest.len(), LONGEST);
        url(&longest).unwrap();
        assert_eq!(opened(), [longest.as_str()]);

        let longer = format!("{longest}a");
        assert_eq!(refused(&longer), "the address is too long to open");
        // The length is in bytes, whatever the characters.
        let wide = format!("{start}{}", "\u{4e16}".repeat(LONGEST / 3));
        assert!(wide.chars().count() < LONGEST);
        assert_eq!(refused(&wide), "the address is too long to open");
        assert_eq!(opened(), [] as [&str; 0]);
    }

    /// A file in the temporary folder that is gone when the test is over.
    struct TempFile(std::path::PathBuf);

    impl TempFile {
        fn holding(name: &str, text: &str) -> TempFile {
            let path = std::env::temp_dir()
                .join(format!("ferterm-open-{}-{name}.toml", std::process::id()));
            std::fs::write(&path, text).unwrap();
            TempFile(path)
        }
    }

    impl Drop for TempFile {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.0);
        }
    }

    #[test]
    fn the_config_file_is_handed_over_as_the_path_it_is() {
        let file = TempFile::holding("handed", "[font]\nsize = 14\n");
        config_file(&file.0).unwrap();
        assert_eq!(opened_files(), std::slice::from_ref(&file.0));
        // Nothing of it is an address, and it is told once.
        assert_eq!(opened(), [] as [&str; 0]);
        assert_eq!(opened_files(), [] as [std::path::PathBuf; 0]);
    }

    #[test]
    fn nothing_but_a_file_that_is_there_is_opened_as_the_config_file() {
        let not_there = std::env::temp_dir().join("ferterm-open-no-such-file.toml");
        let folder = std::env::temp_dir();
        for path in [
            not_there,
            folder,
            std::path::PathBuf::from(""),
            std::path::PathBuf::from("https://example.com/config.toml"),
            std::path::PathBuf::from("a\0b.toml"),
        ] {
            let error = config_file(&path).expect_err(&format!("{path:?}"));
            assert_eq!(error.kind(), io::ErrorKind::InvalidInput, "{path:?}");
        }
        assert_eq!(opened_files(), [] as [std::path::PathBuf; 0]);
        assert_eq!(opened(), [] as [&str; 0]);
    }

    #[test]
    fn a_file_is_opened_whatever_it_is_called_and_the_system_is_left_to_say_how() {
        // The program's own file is the user's to name on the command line.
        let file = TempFile::holding("name", "");
        let other = file.0.with_extension("conf");
        std::fs::rename(&file.0, &other).unwrap();
        let result = config_file(&other);
        let _ = std::fs::remove_file(&other);
        result.unwrap();
        assert_eq!(opened_files(), [other]);
    }

    #[test]
    fn what_the_system_says_of_a_file_it_did_not_take_is_passed_on() {
        let file = TempFile::holding("failing", "");
        fail_next();
        let error = config_file(&file.0).unwrap_err();
        assert_ne!(error.kind(), io::ErrorKind::InvalidInput);
        assert_eq!(opened_files(), [] as [std::path::PathBuf; 0]);
        config_file(&file.0).unwrap();
        assert_eq!(opened_files(), std::slice::from_ref(&file.0));
    }

    #[test]
    fn what_the_system_says_of_an_address_it_did_not_take_is_passed_on() {
        fail_next();
        let error = url("https://example.com").unwrap_err();
        assert_ne!(error.kind(), io::ErrorKind::InvalidInput);
        assert_eq!(opened(), [] as [&str; 0]);
        // Only the one.
        url("https://example.com").unwrap();
        assert_eq!(opened(), ["https://example.com"]);
    }
}
