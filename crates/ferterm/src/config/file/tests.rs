use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

use super::*;
use crate::config::load;

/// A folder in the temporary folder, and everything in it, that are gone
/// when the test is over.
struct TempFolder(PathBuf);

impl TempFolder {
    /// A folder that nothing else uses, not made yet.
    fn new() -> TempFolder {
        static COUNT: AtomicUsize = AtomicUsize::new(0);
        let count = COUNT.fetch_add(1, Ordering::Relaxed);
        let name = format!("ferterm-file-{}-{count}", std::process::id());
        TempFolder(std::env::temp_dir().join(name))
    }

    fn file(&self) -> PathBuf {
        self.0.join("ferterm").join("config.toml")
    }

    /// The file made, with its folder, holding `text`.
    fn made(&self, text: &[u8]) -> PathBuf {
        let file = self.file();
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(&file, text).unwrap();
        file
    }
}

impl Drop for TempFolder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

// --- Making the file ---

#[test]
fn a_file_that_is_not_there_is_made_from_the_example_with_its_folder() {
    let folder = TempFolder::new();
    let file = folder.file();
    assert!(!file.exists());
    assert!(create_from_example(&file).unwrap());
    assert_eq!(fs::read_to_string(&file).unwrap(), EXAMPLE);
}

#[test]
fn the_file_that_is_made_sets_nothing_and_has_nothing_wrong_with_it() {
    let folder = TempFolder::new();
    create_from_example(&folder.file()).unwrap();
    assert_eq!(load(&folder.file()), (Settings::default(), Vec::new()));
}

#[test]
fn a_file_that_is_there_is_left_as_it_is() {
    let folder = TempFolder::new();
    let file = folder.made(b"[font]\nsize = 20\n");
    assert!(!create_from_example(&file).unwrap());
    assert_eq!(fs::read(&file).unwrap(), b"[font]\nsize = 20\n");
    // Whatever it holds.
    let empty = folder.0.join("empty.toml");
    fs::write(&empty, b"").unwrap();
    assert!(!create_from_example(&empty).unwrap());
    assert_eq!(fs::read(&empty).unwrap(), b"");
}

#[test]
fn a_file_cannot_be_made_where_there_is_a_file_in_the_way_of_its_folder() {
    let folder = TempFolder::new();
    let in_the_way = folder.made(b"");
    // `config.toml` is a file, so nothing can be made below it.
    let below = in_the_way.join("config.toml");
    assert!(create_from_example(&below).is_err());
}

// --- Writing the scheme ---

#[test]
fn a_scheme_is_written_into_a_file_that_is_not_there_and_makes_it() {
    let folder = TempFolder::new();
    write_color_scheme(&folder.file(), "Dracula").unwrap();
    assert_eq!(
        fs::read_to_string(folder.file()).unwrap(),
        "[colors]\nscheme = \"Dracula\"\n"
    );
    assert_eq!(load(&folder.file()).0.colors.scheme.name, "Dracula");
}

#[test]
fn a_scheme_is_written_into_a_file_without_changing_the_rest_of_it() {
    let folder = TempFolder::new();
    let text = "# mine\n[font]\nsize = 15 # nice\n\n[colors]\n# the cursor\ncursor = \"#00FF00\"\n";
    let file = folder.made(text.as_bytes());
    write_color_scheme(&file, "Nord").unwrap();
    assert_eq!(
        fs::read_to_string(&file).unwrap(),
        "# mine\n[font]\nsize = 15 # nice\n\n[colors]\nscheme = \"Nord\"\n# the cursor\ncursor = \"#00FF00\"\n"
    );
    // And once more, for another one, which replaces it.
    write_color_scheme(&file, "Dracula").unwrap();
    assert_eq!(
        fs::read_to_string(&file).unwrap(),
        "# mine\n[font]\nsize = 15 # nice\n\n[colors]\nscheme = \"Dracula\"\n# the cursor\ncursor = \"#00FF00\"\n"
    );
}

#[test]
fn a_scheme_is_written_into_the_example_file_as_it_is_made() {
    let folder = TempFolder::new();
    create_from_example(&folder.file()).unwrap();
    write_color_scheme(&folder.file(), "Solarized Dark").unwrap();
    let text = fs::read_to_string(folder.file()).unwrap();
    // Only the value of the line the example has changed.
    assert_eq!(
        text,
        EXAMPLE.replacen(
            "scheme = \"Tabby Default\"",
            "scheme = \"Solarized Dark\"",
            1
        )
    );
    let (settings, warnings) = load(&folder.file());
    assert_eq!(warnings, []);
    assert_eq!(settings.colors.scheme.name, "Solarized Dark");
}

#[test]
fn a_file_that_cannot_be_changed_with_certainty_is_not_written() {
    let folder = TempFolder::new();
    let broken = folder.made(b"[colors\nscheme = 1\n");
    let error = write_color_scheme(&broken, "Nord").unwrap_err();
    assert!(error.contains("not valid TOML"), "{error}");
    assert_eq!(fs::read(&broken).unwrap(), b"[colors\nscheme = 1\n");

    let not_utf8 = folder.0.join("utf16.toml");
    fs::write(&not_utf8, [0xFF, 0xFE, b'[', 0, b'c', 0]).unwrap();
    let error = write_color_scheme(&not_utf8, "Nord").unwrap_err();
    assert!(error.contains("not UTF-8"), "{error}");
    assert_eq!(fs::read(&not_utf8).unwrap(), [0xFF, 0xFE, b'[', 0, b'c', 0]);
}

#[test]
fn a_scheme_that_is_in_the_file_already_leaves_the_file_alone() {
    let folder = TempFolder::new();
    let file = folder.made(b"[colors]\nscheme = \"Nord\"\n");
    let before = fs::metadata(&file).unwrap().modified().unwrap();
    write_color_scheme(&file, "Nord").unwrap();
    assert_eq!(fs::metadata(&file).unwrap().modified().unwrap(), before);
}

// --- Reading it again ---

#[test]
fn a_file_that_has_changed_is_read_as_it_is_at_the_start() {
    let folder = TempFolder::new();
    let file = folder.made(b"[font]\nsize = 20\nsiez = 21\n[colors]\nscheme = \"nord\"\n");
    let (settings, warnings) = reload(&file).unwrap();
    assert_eq!(settings, load(&file).0);
    assert_eq!(settings.font.size, 20.0);
    assert_eq!(settings.colors.scheme.name, "Nord");
    assert_eq!(warnings.len(), 1);
    assert_eq!(warnings[0].line, Some(3));
}

#[test]
fn a_file_with_nothing_in_it_is_the_defaults() {
    let folder = TempFolder::new();
    let file = folder.made(b"");
    assert_eq!(reload(&file).unwrap(), (Settings::default(), Vec::new()));
}

#[test]
fn a_file_that_cannot_be_used_as_a_whole_is_an_error_that_leaves_the_settings() {
    let folder = TempFolder::new();
    let broken = folder.made(b"[font\nsize = 20\n");
    let warning = reload(&broken).unwrap_err();
    assert_eq!(warning.line, Some(1));
    assert!(warning.message.contains("not valid TOML"), "{warning}");

    let not_utf8 = folder.0.join("not-utf8.toml");
    fs::write(&not_utf8, [0xFF, 0xFE, 0x41, 0x00]).unwrap();
    let warning = reload(&not_utf8).unwrap_err();
    assert!(warning.message.contains("not UTF-8"), "{warning}");
    assert!(
        warning
            .message
            .ends_with("; the settings are left as they are"),
        "{warning}"
    );
    assert_eq!((warning.line, warning.key.as_str()), (None, ""));
}

#[test]
fn a_file_that_is_gone_is_an_error_that_leaves_the_settings() {
    let folder = TempFolder::new();
    let gone = folder.file();
    let warning = reload(&gone).unwrap_err();
    assert_eq!(
        warning.message,
        format!(
            "there is no file {}; the settings are left as they are",
            gone.display()
        )
    );
}

#[test]
fn a_file_that_is_too_large_is_an_error_that_leaves_the_settings() {
    let folder = TempFolder::new();
    let file = folder.made(&vec![b'#'; 1024 * 1024 + 1]);
    let warning = reload(&file).unwrap_err();
    assert!(warning.message.contains("larger than"), "{warning}");
}
