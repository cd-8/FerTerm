use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

use super::*;
use crate::config::{Kind, Profile, load};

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

// --- Writing and deleting profiles ---

fn program(name: &str, program: &str) -> Profile {
    Profile {
        name: name.to_owned(),
        program: Some(program.to_owned()),
        ..Profile::default()
    }
}

fn ssh(name: &str, host: &str) -> Profile {
    let mut profile = program(name, "");
    profile.program = None;
    profile.kind = Kind::Ssh;
    profile.ssh.host = host.to_owned();
    profile
}

/// The names of the profiles of the file, which is read without a warning.
fn names_in(file: &Path) -> Vec<String> {
    let (settings, warnings) = load(file);
    assert_eq!(warnings, []);
    settings.profiles.into_iter().map(|p| p.name).collect()
}

#[test]
fn a_profile_is_written_into_a_file_that_is_not_there_and_makes_it() {
    let folder = TempFolder::new();
    write_profile(&folder.file(), None, &ssh("Work", "example.com")).unwrap();
    assert_eq!(
        fs::read_to_string(folder.file()).unwrap(),
        "[[profiles]]\nname = \"Work\"\ntype = \"ssh\"\nhost = \"example.com\"\n"
    );
    assert_eq!(names_in(&folder.file()), ["Work"]);
}

#[test]
fn a_profile_is_added_to_a_file_and_the_rest_of_it_stays() {
    let folder = TempFolder::new();
    let text = "# mine\n[font]\nsize = 15 # nice\n";
    let file = folder.made(text.as_bytes());
    write_profile(&file, None, &program("a", r"C:\bin\a.exe")).unwrap();
    assert_eq!(
        fs::read_to_string(&file).unwrap(),
        format!("{text}\n[[profiles]]\nname = \"a\"\nprogram = 'C:\\bin\\a.exe'\n")
    );
    write_profile(&file, None, &ssh("b", "h")).unwrap();
    assert_eq!(names_in(&file), ["a", "b"]);
    assert!(fs::read_to_string(&file).unwrap().starts_with(text));
}

#[test]
fn a_profile_is_replaced_in_the_file_where_it_is_and_the_others_stay() {
    let folder = TempFolder::new();
    let text = "[[profiles]]\nname = \"a\"\nprogram = \"x\"\n\n# b is next\n\
                [[profiles]]\nname = \"b\"\nprogram = \"y\"\n\n[window]\nrows = 40\n";
    let file = folder.made(text.as_bytes());
    write_profile(&file, Some("A"), &ssh("Alpha", "h")).unwrap();
    assert_eq!(names_in(&file), ["Alpha", "b"]);
    assert_eq!(
        fs::read_to_string(&file).unwrap(),
        "[[profiles]]\nname = \"Alpha\"\ntype = \"ssh\"\nhost = \"h\"\n\n# b is next\n\
         [[profiles]]\nname = \"b\"\nprogram = \"y\"\n\n[window]\nrows = 40\n"
    );
}

#[test]
fn a_profile_is_deleted_from_the_file_and_the_rest_of_it_stays() {
    let folder = TempFolder::new();
    let text = "[font]\nsize = 15\n\n[[profiles]]\nname = \"a\"\nprogram = \"x\"\n\n\
                [[profiles]]\nname = \"b\"\nprogram = \"y\"\n";
    let file = folder.made(text.as_bytes());
    delete_profile(&file, "A").unwrap();
    assert_eq!(
        fs::read_to_string(&file).unwrap(),
        "[font]\nsize = 15\n\n[[profiles]]\nname = \"b\"\nprogram = \"y\"\n"
    );
    delete_profile(&file, "b").unwrap();
    assert_eq!(fs::read_to_string(&file).unwrap(), "[font]\nsize = 15\n");
    let error = delete_profile(&file, "b").unwrap_err();
    assert_eq!(error, "there is no profile called \"b\" in the file");
}

#[test]
fn a_profile_is_written_into_the_example_file_as_it_is_made_and_deleted_from_it_again() {
    let folder = TempFolder::new();
    create_from_example(&folder.file()).unwrap();
    write_profile(&folder.file(), None, &ssh("Mine", "example.com")).unwrap();
    let text = fs::read_to_string(folder.file()).unwrap();
    assert!(text.starts_with(EXAMPLE));
    assert_eq!(names_in(&folder.file()), ["Mine"]);
    delete_profile(&folder.file(), "mine").unwrap();
    assert_eq!(fs::read_to_string(folder.file()).unwrap(), EXAMPLE);
}

#[test]
fn a_file_that_cannot_be_changed_with_certainty_is_not_written_to() {
    let folder = TempFolder::new();
    let cases: [(&[u8], &str); 3] = [
        (b"[font\nsize = 1\n", "not valid TOML"),
        (
            b"profiles = [{ name = \"a\", program = \"x\" }]\n",
            "by hand",
        ),
        (&[0xFF, 0xFE, b'[', 0, b'c', 0], "not UTF-8"),
    ];
    for (index, (bytes, said)) in cases.into_iter().enumerate() {
        let file = folder.0.join(format!("case{index}.toml"));
        fs::create_dir_all(&folder.0).unwrap();
        fs::write(&file, bytes).unwrap();
        let errors = [
            write_profile(&file, None, &program("b", "y")).unwrap_err(),
            write_profile(&file, Some("a"), &program("b", "y")).unwrap_err(),
            delete_profile(&file, "a").unwrap_err(),
        ];
        for error in errors {
            assert!(error.contains(said), "{index}: {error}");
        }
        assert_eq!(fs::read(&file).unwrap(), bytes, "{index}");
    }
}

#[test]
fn a_profile_that_would_not_be_read_back_as_it_is_leaves_the_file_alone() {
    let folder = TempFolder::new();
    let file = folder.made(b"[font]\nsize = 15\n");
    let error = write_profile(&file, None, &ssh("a", "")).unwrap_err();
    assert!(error.contains("no `host`"), "{error}");
    assert_eq!(fs::read(&file).unwrap(), b"[font]\nsize = 15\n");
    // And nothing is made where there is nothing.
    let none = folder.0.join("other").join("config.toml");
    write_profile(&none, None, &program("", "x")).unwrap_err();
    assert!(!none.exists());
    assert!(!none.parent().unwrap().exists());
}

#[test]
fn a_name_that_the_file_has_is_not_written_twice_and_nothing_is_made_of_it() {
    let folder = TempFolder::new();
    let text = "[[profiles]]\nname = \"a\"\nprogram = \"x\"\n\n[[profiles]]\nname = \"b\"\n\
                program = \"y\"\n";
    let file = folder.made(text.as_bytes());
    let error = write_profile(&file, None, &program("A", "z")).unwrap_err();
    assert!(error.contains("already"), "{error}");
    let error = write_profile(&file, Some("a"), &program("B", "z")).unwrap_err();
    assert!(error.contains("already"), "{error}");
    let error = write_profile(&file, Some("c"), &program("c", "z")).unwrap_err();
    assert!(error.contains("no profile called"), "{error}");
    assert_eq!(fs::read(&file).unwrap(), text.as_bytes());
}

#[test]
fn a_profile_cannot_be_deleted_from_a_file_that_is_not_there() {
    let folder = TempFolder::new();
    let error = delete_profile(&folder.file(), "a").unwrap_err();
    assert!(
        error.contains("there is no profile called \"a\""),
        "{error}"
    );
    assert!(!folder.file().exists());
    assert!(!folder.file().parent().unwrap().exists());
}

#[test]
fn a_file_with_windows_line_breaks_and_a_mark_is_written_with_the_same() {
    let folder = TempFolder::new();
    let file = folder.made("\u{feff}[font]\r\nsize = 15\r\n".as_bytes());
    write_profile(&file, None, &program("a", "x")).unwrap();
    assert_eq!(
        fs::read_to_string(&file).unwrap(),
        "\u{feff}[font]\r\nsize = 15\r\n\r\n[[profiles]]\r\nname = \"a\"\r\nprogram = \"x\"\r\n"
    );
    delete_profile(&file, "a").unwrap();
    assert_eq!(
        fs::read_to_string(&file).unwrap(),
        "\u{feff}[font]\r\nsize = 15\r\n"
    );
}

#[test]
fn a_file_is_written_where_it_is_so_that_a_link_to_it_stays_one() {
    let folder = TempFolder::new();
    let file = folder.made(b"[font]\nsize = 15\n");
    let link = folder.0.join("link.toml");
    // Not every folder can make a link.
    if fs::hard_link(&file, &link).is_err() {
        return;
    }
    write_profile(&file, None, &program("a", "x")).unwrap();
    assert_eq!(fs::read(&link).unwrap(), fs::read(&file).unwrap());
    assert_eq!(names_in(&link), ["a"]);
    delete_profile(&file, "a").unwrap();
    assert_eq!(fs::read(&link).unwrap(), b"[font]\nsize = 15\n");
}

#[test]
fn a_file_that_a_profile_leaves_as_it_is_is_not_written() {
    let folder = TempFolder::new();
    let text = "[[profiles]]\nname = \"a\"\nprogram = \"x\"\n";
    let file = folder.made(text.as_bytes());
    let before = fs::metadata(&file).unwrap().modified().unwrap();
    write_profile(&file, Some("a"), &program("a", "x")).unwrap();
    assert_eq!(fs::metadata(&file).unwrap().modified().unwrap(), before);
}

#[test]
fn the_problems_of_a_profile_are_those_of_reading_it_from_a_file() {
    assert_eq!(profile_problems(&program("a", "x")), [] as [&str; 0]);
    assert_eq!(profile_problems(&ssh("a", "h")), [] as [&str; 0]);
    let problems = profile_problems(&ssh("a", ""));
    assert_eq!(problems.len(), 1);
    assert!(problems[0].contains("has no `host`"), "{problems:?}");
    assert!(profile_problems(&program(" ", "x"))[0].contains("no `name`"));
}

// --- Writing any one setting ---

#[test]
fn a_setting_is_put_in_a_file_that_is_not_there_and_makes_it() {
    let folder = TempFolder::new();
    write_setting(
        &folder.file(),
        "font",
        "size",
        Some(&edit::Literal::Integer(18)),
    )
    .unwrap();
    assert_eq!(
        fs::read_to_string(folder.file()).unwrap(),
        "[font]\nsize = 18\n"
    );
    assert_eq!(load(&folder.file()).0.font.size, 18.0);
}

#[test]
fn a_setting_is_put_in_and_taken_out_leaving_the_rest_of_the_file_as_it_is() {
    let folder = TempFolder::new();
    let text = "# mine\n[font]\nsize = 15 # nice\n\n[window]\ncolumns = 100\n";
    let file = folder.made(text.as_bytes());
    write_setting(&file, "font", "size", Some(&edit::Literal::Integer(18))).unwrap();
    assert_eq!(
        fs::read_to_string(&file).unwrap(),
        "# mine\n[font]\nsize = 18 # nice\n\n[window]\ncolumns = 100\n"
    );
    write_setting(&file, "window", "columns", None).unwrap();
    let left = fs::read_to_string(&file).unwrap();
    assert!(!left.contains("columns"), "{left}");
    assert!(
        left.starts_with("# mine\n[font]\nsize = 18 # nice\n"),
        "{left}"
    );
}

#[test]
fn taking_out_a_setting_that_is_not_in_a_file_that_is_not_there_makes_nothing() {
    let folder = TempFolder::new();
    write_setting(&folder.file(), "font", "size", None).unwrap();
    assert!(!folder.file().exists());
}

#[test]
fn a_setting_is_not_written_into_a_file_that_cannot_be_changed_with_certainty() {
    let folder = TempFolder::new();
    let broken = folder.made(b"[font\nsize = 1\n");
    let error = write_setting(&broken, "font", "size", Some(&edit::Literal::Integer(2)));
    assert!(error.unwrap_err().contains("not valid TOML"));
    assert_eq!(fs::read(&broken).unwrap(), b"[font\nsize = 1\n");
}

#[test]
fn a_setting_that_is_in_the_file_as_it_is_asked_for_leaves_the_file_alone() {
    let folder = TempFolder::new();
    let file = folder.made(b"[font]\nsize = 18\n");
    let before = fs::metadata(&file).unwrap().modified().unwrap();
    write_setting(&file, "font", "size", Some(&edit::Literal::Integer(18))).unwrap();
    assert_eq!(fs::metadata(&file).unwrap().modified().unwrap(), before);
}

// --- Reading the text ---

#[test]
fn the_text_of_a_file_is_read_as_it_is_and_a_file_that_is_not_there_has_none() {
    let folder = TempFolder::new();
    assert_eq!(read_text(&folder.file()), Ok(None));
    let file = folder.made(b"[font]\r\nsize = 18\r\n");
    assert_eq!(
        read_text(&file),
        Ok(Some("[font]\r\nsize = 18\r\n".to_owned()))
    );
}

#[test]
fn a_file_that_is_not_text_cannot_be_read_as_it_and_says_why() {
    let folder = TempFolder::new();
    let file = folder.made(&[0xFF, 0xFE, b'[', 0]);
    assert!(read_text(&file).unwrap_err().contains("not UTF-8"));
}
