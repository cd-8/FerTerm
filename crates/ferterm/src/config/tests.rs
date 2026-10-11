//! Tests of loading a file from disk.

mod example;

use std::fs;
use std::path::PathBuf;

use ferterm_core::Size;

use super::*;

/// A file in the temporary folder that is gone when the test is over.
struct TempFile(PathBuf);

impl TempFile {
    /// A path that no other test and no other run of the tests uses, with
    /// nothing there yet.
    fn path(name: &str) -> TempFile {
        let file = format!("ferterm-config-{}-{name}", std::process::id());
        TempFile(std::env::temp_dir().join(file))
    }

    fn holding(name: &str, contents: &[u8]) -> TempFile {
        let file = TempFile::path(name);
        fs::write(&file.0, contents).unwrap();
        file
    }
}

impl Drop for TempFile {
    fn drop(&mut self) {
        // One of them is a folder, and some were never made.
        let _ = fs::remove_file(&self.0);
        let _ = fs::remove_dir(&self.0);
    }
}

/// The one warning of a load that must leave every setting at its default.
fn refused(file: &TempFile) -> Warning {
    let (settings, mut warnings) = load(&file.0);
    assert_eq!(settings, Settings::default());
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    let warning = warnings.remove(0);
    assert_eq!((warning.line, warning.key.as_str()), (None, ""));
    assert!(
        warning.message.ends_with("; the defaults are used"),
        "{warning}"
    );
    warning
}

#[test]
fn no_file_is_the_defaults_and_not_worth_a_warning() {
    let missing = TempFile::path("missing.toml");
    assert_eq!(load(&missing.0), (Settings::default(), Vec::new()));

    // Nor is a folder that is not there: a first start has neither.
    let nowhere = missing.0.join("ferterm").join("config.toml");
    assert_eq!(load(&nowhere), (Settings::default(), Vec::new()));
}

#[test]
fn a_named_file_that_is_not_there_is_a_warning_that_names_it() {
    let missing = TempFile::path("named-missing.toml");
    let (settings, warnings) = load_named(&missing.0);
    assert_eq!(settings, Settings::default());
    let [warning] = &warnings[..] else {
        panic!("{warnings:?}");
    };
    assert_eq!((warning.line, warning.key.as_str()), (None, ""));
    let expected = format!(
        "there is no file {}; the defaults are used",
        missing.0.display()
    );
    assert_eq!(warning.message, expected);
}

#[test]
fn a_named_file_is_read_as_any_other() {
    let file = TempFile::holding("named.toml", b"[font]\nsize = 20\nsiez = 21\n");
    assert_eq!(load_named(&file.0), load(&file.0));
    let (settings, warnings) = load_named(&file.0);
    assert_eq!(settings.font.size, 20.0);
    assert_eq!(warnings.len(), 1, "{warnings:?}");

    // What cannot be read is no more of a file for having been named.
    let folder = TempFile::path("named-folder.toml");
    fs::create_dir(&folder.0).unwrap();
    assert_eq!(load_named(&folder.0), load(&folder.0));
    assert!(refused(&folder).message.starts_with("cannot read "));
}

#[test]
fn a_file_is_read_into_settings() {
    let file = TempFile::holding(
        "read.toml",
        b"[font]\nsize = 20\n\n[window]\ncolumns = 132\nrows = 43\n",
    );
    let (settings, warnings) = load(&file.0);
    assert_eq!(warnings, []);
    assert_eq!(settings.font.size, 20.0);
    assert_eq!(settings.grid, Size::new(132, 43));
    assert_eq!(settings.colors, Settings::default().colors);
}

#[test]
fn an_empty_file_is_the_defaults() {
    let file = TempFile::holding("empty.toml", b"");
    assert_eq!(load(&file.0), (Settings::default(), Vec::new()));
}

#[test]
fn the_warnings_of_a_file_come_back_with_what_did_apply() {
    let file = TempFile::holding("warned.toml", b"[font]\nsize = 20\nsiez = 21\n");
    let (settings, warnings) = load(&file.0);
    assert_eq!(settings.font.size, 20.0);
    let [warning] = &warnings[..] else {
        panic!("{warnings:?}");
    };
    assert_eq!(warning.line, Some(3));
    assert_eq!(warning.key, "font.siez");
    assert_eq!(
        warning.message,
        "unknown key, ignored; did you mean `size`?"
    );
}

#[test]
fn a_file_that_is_not_toml_is_one_warning_with_its_line() {
    let file = TempFile::holding("broken.toml", b"[font]\nsize = 20\n\n[window\n");
    let (settings, warnings) = load(&file.0);
    assert_eq!(settings, Settings::default());
    let [warning] = &warnings[..] else {
        panic!("{warnings:?}");
    };
    assert_eq!(warning.line, Some(4));
    assert_eq!(warning.key, "");
    assert!(
        warning.message.starts_with("not valid TOML at column "),
        "{warning}"
    );
}

#[test]
fn a_file_that_cannot_be_read_is_one_warning_that_names_it() {
    // A folder where the file should be: it is there and cannot be read.
    let folder = TempFile::path("folder.toml");
    fs::create_dir(&folder.0).unwrap();
    let warning = refused(&folder);
    let start = format!("cannot read {}: ", folder.0.display());
    assert!(warning.message.starts_with(&start), "{warning}");
}

#[test]
fn a_file_that_is_not_utf8_is_one_warning_that_says_so() {
    // What `"[font]" > config.toml` writes in Windows PowerShell: UTF-16
    // with a byte order mark.
    let utf16: Vec<u8> = [0xFF, 0xFE]
        .into_iter()
        .chain(
            "[font]\r\nsize = 20\r\n"
                .encode_utf16()
                .flat_map(u16::to_le_bytes),
        )
        .collect();
    let file = TempFile::holding("utf16.toml", &utf16);
    let warning = refused(&file);
    assert!(warning.message.contains("is not UTF-8 text"), "{warning}");
    assert!(
        warning.message.contains(&file.0.display().to_string()),
        "{warning}"
    );

    let latin1 = TempFile::holding("latin1.toml", b"[font]\nfamily = \"Caf\xE9 Mono\"\n");
    assert!(refused(&latin1).message.contains("is not UTF-8 text"));
}

#[test]
fn a_file_up_to_the_largest_size_is_read_and_a_larger_one_is_not() {
    let setting = b"[font]\nsize = 20\n#";
    let mut contents = setting.to_vec();
    contents.resize(MAX_FILE_BYTES as usize, b'x');
    let largest = TempFile::holding("largest.toml", &contents);
    let (settings, warnings) = load(&largest.0);
    assert_eq!(warnings, []);
    assert_eq!(settings.font.size, 20.0);

    contents.push(b'x');
    let too_large = TempFile::holding("too-large.toml", &contents);
    let warning = refused(&too_large);
    assert!(
        warning.message.contains("is larger than 1 MiB"),
        "{warning}"
    );
    assert!(
        warning.message.contains(&too_large.0.display().to_string()),
        "{warning}"
    );
}
