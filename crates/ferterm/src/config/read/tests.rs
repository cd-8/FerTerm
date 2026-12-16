//! Tests of reading settings out of a text.

use std::path::PathBuf;

use ferterm_core::{CursorShape, Size};

use super::*;
use crate::command::{Direction, Motion};
use crate::config::layout::tests::every_key;
use crate::config::schemes;
use crate::config::settings::{
    Bell, BellMode, Colors, CursorStyle, Dock, Font, Mouse, Paste, RightClick, Session, Shell, Tabs,
    Window,
};

/// The settings of a text that must read without a warning.
fn settings(text: &str) -> Settings {
    let (settings, warnings) = read(text);
    assert!(
        warnings.is_empty(),
        "{text:?} warned: {:?}",
        lines(&warnings)
    );
    settings
}

/// The warnings of a text, as the user reads them.
fn warnings(text: &str) -> Vec<String> {
    lines(&read(text).1)
}

fn lines(warnings: &[Warning]) -> Vec<String> {
    warnings.iter().map(ToString::to_string).collect()
}

/// The one warning of a text that must leave every setting at its default.
fn refused(text: &str) -> String {
    let (settings, warnings) = read(text);
    assert_eq!(settings, Settings::default(), "{text:?} was applied");
    let [warning] = &warnings[..] else {
        panic!("{text:?} gave {:?}", lines(&warnings));
    };
    warning.to_string()
}

/// A binding to compare one that was read with. Its line does not count in
/// that.
fn binding(mode: Mode, keys: &str, command: Option<Command>) -> Binding {
    Binding {
        mode,
        keys: keys.to_owned(),
        command,
        line: None,
    }
}

// --- What is applied ---

#[test]
fn a_text_that_sets_nothing_gives_the_defaults() {
    let nothing = [
        "",
        "\n\n",
        "# only a comment\n",
        "[font]\n[window]\n[scrollback]\n[bell]\n[cursor]\n[paste]\n[shell]\n[hints]\n[recordings]\n[tabs]\n[mouse]\n[colors]\n[colors.ansi]\n[session]\n",
        "[keys]\n[keys.insert]\n[keys.normal]\n[keys.visual]\n",
        "font = {}\nkeys = { normal = {} }\n",
        "profiles = []\n",
    ];
    for text in nothing {
        assert_eq!(settings(text), Settings::default(), "{text:?}");
    }
}

/// Every key the file has, each set to something other than its default.
const EVERYTHING: &str = r##"
[font]
family = "Cascadia Mono"
file = 'C:\Fonts\Iosevka.ttf'
size = 13.5

[window]
columns = 120
rows = 40
global_hotkey = "ctrl+`"
dock = "top"
dock_size = 0.4
hide_on_focus_loss = true
always_on_top = true
opacity = 0.8

[scrollback]
lines = 2000

[bell]
mode = "audible"
flash_taskbar = false

[cursor]
shape = "beam"
blink = false

[paste]
warn_on_multiline = false
trim_trailing_whitespace = false

[shell]
program = "pwsh.exe"
args = ["-NoLogo", "-NoProfile"]
profile = "Work"
detect = false
on_exit = "keep"

[hints]
alphabet = "aoeuidhtns"

[recordings]
directory = 'D:\Casts'

[tabs]
show_index = false
close_button = false
position = "left"

[mouse]
copy_on_select = false
right_click = "paste"
middle_click_paste = true
word_separators = " /:"

[session]
restore = false

[colors]
scheme = "dracula"
foreground = "#010203"
background = "#040506"
cursor = "#070809"
selection = "#0A0B0C"
search_match = "#0D0E0F"
current_match = "#101112"
hint = "#222324"
strip = "#131415"
strip_text = "#161718"
close_hover = "#191A1B"
separator = "#1C1D1E"
tab_line = "#252627"
accent = "#1F2021"
backdrop = false

[colors.ansi]
black = "#000001"
red = "#000002"
green = "#000003"
yellow = "#000004"
blue = "#000005"
magenta = "#000006"
cyan = "#000007"
white = "#000008"
bright_black = "#000009"
bright_red = "#00000A"
bright_green = "#00000B"
bright_yellow = "#00000C"
bright_blue = "#00000D"
bright_magenta = "#00000E"
bright_cyan = "#00000F"
bright_white = "#000010"

[keys.insert]
"ctrl+shift+t" = "new_tab"

[keys.normal]
"Z Z" = "unbind"

[keys.visual]
"ctrl+j" = "scroll_line_down"
"##;

#[test]
fn every_key_is_applied() {
    let expected = Settings {
        font: Font {
            family: Some("Cascadia Mono".to_owned()),
            file: Some(PathBuf::from(r"C:\Fonts\Iosevka.ttf")),
            size: 13.5,
        },
        grid: Size::new(120, 40),
        window: Window {
            global_hotkey: Some("ctrl+`".to_owned()),
            dock: Dock::Top,
            dock_size: 0.4,
            hide_on_focus_loss: true,
            always_on_top: true,
            opacity: 0.8,
        },
        scrollback: 2000,
        bell: Bell {
            mode: BellMode::Audible,
            flash_taskbar: false,
        },
        cursor: CursorStyle {
            shape: CursorShape::Bar,
            blink: false,
        },
        paste: Paste {
            warn_on_multiline: false,
            trim_trailing_whitespace: false,
        },
        shell: Shell {
            program: Some("pwsh.exe".to_owned()),
            args: vec!["-NoLogo".to_owned(), "-NoProfile".to_owned()],
            profile: Some("Work".to_owned()),
            detect: false,
            on_exit: crate::config::OnExit::Keep,
        },
        profiles: Vec::new(),
        hint_alphabet: "aoeuidhtns".to_owned(),
        recordings_dir: Some(PathBuf::from(r"D:\Casts")),
        tabs: Tabs {
            show_index: false,
            close_button: false,
            position: crate::config::TabPosition::Left,
        },
        mouse: Mouse {
            copy_on_select: false,
            right_click: RightClick::Paste,
            middle_click_paste: true,
            word_separators: " /:".to_owned(),
        },
        session: Session { restore: false },
        colors: Colors {
            scheme: schemes::find("Dracula").unwrap(),
            foreground: Some([1, 2, 3]),
            background: Some([4, 5, 6]),
            cursor: Some([7, 8, 9]),
            ansi: std::array::from_fn(|index| Some([0, 0, index as u8 + 1])),
            selection: Some([10, 11, 12]),
            search_match: Some([13, 14, 15]),
            current_match: Some([16, 17, 18]),
            hint: Some([34, 35, 36]),
            strip: Some([19, 20, 21]),
            strip_text: Some([22, 23, 24]),
            close_hover: Some([25, 26, 27]),
            separator: Some([28, 29, 30]),
            tab_line: Some([37, 38, 39]),
            accent: Some([31, 32, 33]),
            backdrop: false,
        },
        keys: vec![
            binding(Mode::Normal, "Z Z", None),
            binding(Mode::Insert, "ctrl+shift+t", Some(Command::NewTab)),
            binding(
                Mode::Visual,
                "ctrl+j",
                Some(Command::ScrollDown(crate::command::ScrollAmount::Line)),
            ),
        ],
    };
    assert_eq!(settings(EVERYTHING), expected);
}

/// A key added to the layout has to be added to the test above, or this
/// fails.
#[test]
fn the_text_with_every_key_has_every_key() {
    let root = document::parse(EVERYTHING).unwrap();
    for (path, _) in every_key(layout::ROOT) {
        let mut table = &root;
        for (depth, name) in path.iter().enumerate() {
            let entry = table.0.iter().find(|entry| entry.key == *name);
            let entry = entry.unwrap_or_else(|| panic!("`{}` is not set", path.join(".")));
            match &entry.item.value {
                Value::Table(inner) => table = inner,
                _ => assert_eq!(depth + 1, path.len()),
            }
        }
    }
}

#[test]
fn a_setting_changes_nothing_but_itself() {
    let read = settings("[window]\nrows = 50\n");
    let expected = Settings {
        grid: Size::new(100, 50),
        ..Settings::default()
    };
    assert_eq!(read, expected);

    let read = settings("[colors.ansi]\nblue = \"#0000FF\"\n");
    let mut expected = Settings::default();
    expected.colors.ansi[4] = Some([0, 0, 255]);
    assert_eq!(read, expected);
}

#[test]
fn a_string_left_empty_is_a_setting_not_made() {
    let read = settings(
        "[font]\nfamily = \"\"\nfile = ''\n[shell]\nprogram = \"\"\nargs = []\n\
         [recordings]\ndirectory = \"\"\n",
    );
    assert_eq!(read, Settings::default());
}

#[test]
fn the_folder_for_recordings_is_a_path_taken_as_it_is_written() {
    let read = settings("[recordings]\ndirectory = 'D:\\Casts\\mine'\n");
    assert_eq!(read.recordings_dir, Some(PathBuf::from(r"D:\Casts\mine")));
    // Whether there is such a folder is not looked into here.
    let read = settings("[recordings]\ndirectory = \"no such folder/at all\"\n");
    assert_eq!(read.recordings_dir, Some("no such folder/at all".into()));

    for (written, found) in [("7", "7"), ("[\"a\"]", "an array"), ("true", "true")] {
        assert_eq!(
            refused(&format!("[recordings]\ndirectory = {written}\n")),
            format!(
                "line 2: recordings.directory: expected a string, found {found}; the default is \
                 used"
            )
        );
    }
    assert_eq!(
        refused("[recordings]\nfolder = 'D:\\Casts'\n"),
        "line 2: recordings.folder: unknown key, ignored; the only one known here is directory"
    );
}

#[test]
fn the_bell_the_cursor_and_the_paste_are_set_by_their_words_and_switches() {
    for (word, mode) in [
        ("off", BellMode::Off),
        ("visual", BellMode::Visual),
        ("audible", BellMode::Audible),
    ] {
        let read = settings(&format!("[bell]\nmode = \"{word}\"\n"));
        assert_eq!((read.bell.mode, read.bell.flash_taskbar), (mode, true));
    }
    for (word, shape) in [
        ("block", CursorShape::Block),
        ("beam", CursorShape::Bar),
        ("underline", CursorShape::Underline),
    ] {
        let read = settings(&format!("[cursor]\nshape = \"{word}\"\n"));
        assert_eq!((read.cursor.shape, read.cursor.blink), (shape, true));
    }
    let read = settings("[paste]\nwarn_on_multiline = false\n");
    assert!(!read.paste.warn_on_multiline && read.paste.trim_trailing_whitespace);

    // Neither a word that is not one of them nor a bar will do.
    assert_eq!(
        refused("[bell]\nmode = \"loud\"\n"),
        "line 2: bell.mode: expected one of \"off\", \"visual\" or \"audible\", found \"loud\"; \
         the default is used"
    );
    assert_eq!(
        refused("[cursor]\nshape = \"bar\"\n"),
        "line 2: cursor.shape: expected one of \"block\", \"beam\" or \"underline\", found \
         \"bar\"; the default is used"
    );
}

#[test]
fn the_tab_bar_is_put_along_the_edge_that_is_named() {
    use crate::config::TabPosition;
    assert_eq!(settings("").tabs.position, TabPosition::Top);
    for (word, position) in [
        ("top", TabPosition::Top),
        ("bottom", TabPosition::Bottom),
        ("left", TabPosition::Left),
        ("right", TabPosition::Right),
    ] {
        let read = settings(&format!("[tabs]\nposition = \"{word}\"\n"));
        assert_eq!(read.tabs.position, position, "{word}");
        // The other tab settings are what they were.
        assert!(read.tabs.show_index && read.tabs.close_button);
    }
    // Neither another word nor a case of the right ones is an edge.
    for written in ["\"middle\"", "\"Bottom\"", "\"\""] {
        let said = refused(&format!("[tabs]\nposition = {written}\n"));
        assert!(said.contains("tabs.position"), "{said}");
        assert!(said.contains("one of \"top\", \"bottom\", \"left\" or \"right\""));
    }
    assert!(refused("[tabs]\nposition = 1\n").contains("tabs.position"));
}

#[test]
fn a_tab_setting_is_true_or_false() {
    let read = settings("[tabs]\nshow_index = false\n");
    assert!(!read.tabs.show_index && read.tabs.close_button);
    let read = settings("[tabs]\nclose_button = false\nshow_index = true\n");
    assert!(read.tabs.show_index && !read.tabs.close_button);

    // Neither a number nor a word is a switch.
    for (written, found) in [("1", "1"), ("\"true\"", "\"true\""), ("[true]", "an array")] {
        assert_eq!(
            refused(&format!("[tabs]\nshow_index = {written}\n")),
            format!(
                "line 2: tabs.show_index: expected true or false, found {found}; the default is \
                 used"
            )
        );
    }
}

#[test]
fn the_tabs_are_remembered_unless_the_file_says_not_to() {
    assert!(Settings::default().session.restore);
    assert!(settings("").session.restore);
    assert!(settings("[session]\nrestore = true\n").session.restore);
    assert!(!settings("[session]\nrestore = false\n").session.restore);

    for (written, found) in [("1", "1"), ("\"false\"", "\"false\""), ("{}", "a table")] {
        assert_eq!(
            refused(&format!("[session]\nrestore = {written}\n")),
            format!(
                "line 2: session.restore: expected true or false, found {found}; the default is \
                 used"
            )
        );
    }
    assert_eq!(
        refused("[session]\nsave = true\n"),
        "line 2: session.save: unknown key, ignored; the only one known here is restore"
    );
}

#[test]
fn what_the_mouse_does_is_three_switches_and_a_string() {
    let read = settings("[mouse]\nright_click = \"off\"\n");
    assert_eq!(read.mouse.right_click, RightClick::Off);
    assert!(read.mouse.copy_on_select && !read.mouse.middle_click_paste);
    // What a double click stops at, with nothing in it: only blanks do.
    let read = settings("[mouse]\nword_separators = \"\"\n");
    assert_eq!(read.mouse.word_separators, "");

    assert_eq!(
        refused("[mouse]\nright_click = \"menu\"\n"),
        "line 2: mouse.right_click: expected one of \"clipboard\", \"paste\" or \"off\", found \
         \"menu\"; the default is used"
    );
    assert_eq!(
        refused("[mouse]\ncopy_on_select = 1\n"),
        "line 2: mouse.copy_on_select: expected true or false, found 1; the default is used"
    );
}

#[test]
fn arguments_go_to_the_default_shell_too() {
    let read = settings("[shell]\nargs = [\"-NoLogo\", \"\", \"two words\"]\n");
    assert_eq!(read.shell.program, None);
    assert_eq!(read.shell.args, ["-NoLogo", "", "two words"]);
}

#[test]
fn a_font_can_have_a_family_and_a_file() {
    let read = settings("[font]\nfile = \"fonts/Mono.otf\"\nfamily = \"Consolas\"\n");
    assert_eq!(read.font.file, Some(PathBuf::from("fonts/Mono.otf")));
    assert_eq!(read.font.family.as_deref(), Some("Consolas"));
}

#[test]
fn a_windows_path_is_read_from_single_quotes_or_doubled_backslashes() {
    let path = Some(PathBuf::from(r"C:\Fonts\Mono.ttf"));
    assert_eq!(
        settings("[font]\nfile = 'C:\\Fonts\\Mono.ttf'\n").font.file,
        path
    );
    assert_eq!(
        settings("[font]\nfile = \"C:\\\\Fonts\\\\Mono.ttf\"\n")
            .font
            .file,
        path
    );
    assert_eq!(
        settings("[font]\nfile = \"C:/Fonts/Mono.ttf\"\n").font.file,
        Some("C:/Fonts/Mono.ttf".into())
    );
    // In double quotes a backslash starts an escape, and `\F` is none.
    let warning = refused("[font]\nfile = \"C:\\Fonts\\Mono.ttf\"\n");
    assert!(
        warning.starts_with("line 2: not valid TOML at column "),
        "{warning}"
    );
}

#[test]
fn a_table_can_be_written_in_any_way_toml_has() {
    let dotted = "font.size = 20\ncolors.ansi.red = \"#FF0000\"\n";
    let inline = "font = { size = 20 }\ncolors = { ansi = { red = \"#FF0000\" } }\n";
    let quoted = "[\"font\"]\n'size' = 20\n[colors.\"ansi\"]\n\"red\" = \"#FF0000\"\n";
    let split = "[colors.ansi]\nred = \"#FF0000\"\n[font]\nsize = 20\n[colors]\n";
    for text in [dotted, inline, quoted, split] {
        let read = settings(text);
        assert_eq!(read.font.size, 20.0, "{text}");
        assert_eq!(read.colors.ansi[1], Some([255, 0, 0]), "{text}");
    }
    let inline_keys = "[keys]\nnormal = { \"g x\" = \"quit\" }\n";
    assert_eq!(
        settings(inline_keys).keys,
        [binding(Mode::Normal, "g x", Some(Command::Quit))]
    );
}

#[test]
fn windows_line_endings_and_a_byte_order_mark_read_the_same() {
    let text = "\u{feff}[font]\r\nsize = 20\r\n\r\n[shell]\r\nargs = [\r\n  \"a\",\r\n]\r\n";
    let read = settings(text);
    assert_eq!(read.font.size, 20.0);
    assert_eq!(read.shell.args, ["a"]);
    // The lines of the warnings are those an editor shows, and what they
    // quote is what is there.
    assert_eq!(
        warnings("\u{feff}[font]\r\nsize = 200\r\n\r\nsize2 = 1\r\n"),
        [
            "line 2: font.size: expected a number from 6 to 72, found 200; the default is used",
            "line 4: font.size2: unknown key, ignored; did you mean `size`?",
        ]
    );
    assert_eq!(
        warnings("\u{feff}font = \"é\"\r\n"),
        ["line 1: font: expected a table, found \"é\"; it is ignored"]
    );
}

// --- Limits ---

#[test]
fn a_font_size_is_a_number_within_its_limits() {
    for (written, size) in [
        ("6", 6.0),
        ("6.0", 6.0),
        ("72", 72.0),
        ("72.0", 72.0),
        ("12", 12.0),
        ("12.5", 12.5),
        ("+9", 9.0),
        ("1.6e1", 16.0),
        ("0x10", 16.0),
    ] {
        let read = settings(&format!("[font]\nsize = {written}\n"));
        assert_eq!(read.font.size, size, "{written}");
    }
    for written in [
        "5", "5.99", "72.01", "73", "0", "-3", "-12.5", "1e40", "inf", "-inf", "nan", "\"12\"",
        "true", "[12]",
    ] {
        let text = format!("[font]\nsize = {written}\n");
        let shown = if written == "[12]" {
            "an array"
        } else {
            written
        };
        assert_eq!(
            refused(&text),
            format!(
                "line 2: font.size: expected a number from 6 to 72, found {shown}; the \
                 default is used"
            )
        );
    }
}

#[test]
fn a_grid_is_whole_numbers_within_their_limits() {
    for (columns, rows) in [(20, 5), (1000, 500), (80, 24)] {
        let read = settings(&format!("[window]\ncolumns = {columns}\nrows = {rows}\n"));
        assert_eq!(read.grid, Size::new(columns, rows));
    }
    for written in ["19", "1001", "0", "-80", "65536", "80.0", "8e1", "\"80\""] {
        assert_eq!(
            refused(&format!("[window]\ncolumns = {written}\n")),
            format!(
                "line 2: window.columns: expected a whole number from 20 to 1000, found \
                 {written}; the default is used"
            )
        );
    }
    for written in ["4", "501", "0", "-24", "24.5"] {
        assert_eq!(
            refused(&format!("[window]\nrows = {written}\n")),
            format!(
                "line 2: window.rows: expected a whole number from 5 to 500, found {written}; \
                 the default is used"
            )
        );
    }
}

#[test]
fn a_window_is_docked_to_the_edge_that_is_named() {
    for (written, dock) in [
        ("none", Dock::None),
        ("top", Dock::Top),
        ("bottom", Dock::Bottom),
        ("left", Dock::Left),
        ("right", Dock::Right),
    ] {
        let read = settings(&format!("[window]\ndock = \"{written}\"\n"));
        assert_eq!(read.window.dock, dock, "{written}");
    }
    let expected = "expected one of \"none\", \"top\", \"bottom\", \"left\" or \"right\"";
    for written in ["\"Top\"", "\"above\"", "\"\"", "1", "true"] {
        assert_eq!(
            refused(&format!("[window]\ndock = {written}\n")),
            format!("line 2: window.dock: {expected}, found {written}; the default is used")
        );
    }
}

#[test]
fn what_the_window_does_for_itself_is_true_or_false() {
    let read = settings("[window]\nalways_on_top = true\nhide_on_focus_loss = false\n");
    assert!(read.window.always_on_top && !read.window.hide_on_focus_loss);
    let read = settings("[window]\nhide_on_focus_loss = true\n");
    assert!(read.window.hide_on_focus_loss && !read.window.always_on_top);
    for (written, found) in [
        ("1", "1"),
        ("\"true\"", "\"true\""),
        ("0.5", "0.5"),
        ("[true]", "an array"),
    ] {
        assert_eq!(
            refused(&format!("[window]\nalways_on_top = {written}\n")),
            format!(
                "line 2: window.always_on_top: expected true or false, found {found}; the \
                 default is used"
            )
        );
    }
}

#[test]
fn a_window_is_see_through_and_docked_by_parts_within_their_limits() {
    for written in ["0.1", "0.5", "1", "1.0", "0.25"] {
        let read = settings(&format!(
            "[window]\nopacity = {written}\ndock_size = {written}\n"
        ));
        let number: f32 = written.parse().unwrap();
        assert_eq!(
            (read.window.opacity, read.window.dock_size),
            (number, number)
        );
    }
    for written in ["0", "0.09", "1.01", "2", "-1", "\"half\""] {
        assert_eq!(
            refused(&format!("[window]\nopacity = {written}\n")),
            format!(
                "line 2: window.opacity: expected a number from 0.1 to 1, found {written}; \
                 the default is used"
            )
        );
        assert_eq!(
            refused(&format!("[window]\ndock_size = {written}\n")),
            format!(
                "line 2: window.dock_size: expected a number from 0.1 to 1, found {written}; \
                 the default is used"
            )
        );
    }
}

#[test]
fn a_global_hotkey_is_the_text_it_is_written_as_and_empty_is_none() {
    let read = settings("[window]\nglobal_hotkey = \"super+f12\"\n");
    assert_eq!(read.window.global_hotkey.as_deref(), Some("super+f12"));
    let read = settings("[window]\nglobal_hotkey = \"\"\n");
    assert_eq!(read.window.global_hotkey, None);
    assert_eq!(
        refused("[window]\nglobal_hotkey = 12\n"),
        "line 2: window.global_hotkey: expected a string, found 12; the default is used"
    );
}

#[test]
fn scrollback_is_a_whole_number_within_its_limits() {
    for lines in [0, 1, 10_000, 100_000] {
        let read = settings(&format!("[scrollback]\nlines = {lines}\n"));
        assert_eq!(read.scrollback, lines);
    }
    assert_eq!(
        settings("[scrollback]\nlines = 50_000\n").scrollback,
        50_000
    );
    for written in [
        "100001",
        "-1",
        "10000000000",
        "9223372036854775807",
        "99999999999999999999999",
        "1e3",
        "inf",
    ] {
        assert_eq!(
            refused(&format!("[scrollback]\nlines = {written}\n")),
            format!(
                "line 2: scrollback.lines: expected a whole number from 0 to 100000, found \
                 {written}; the default is used"
            )
        );
    }
}

#[test]
fn a_hint_alphabet_is_different_characters_that_show_within_its_limits() {
    // As many as there can be: the letters in both cases, the digits and
    // two more.
    let most: String = ('a'..='z')
        .chain('A'..='Z')
        .chain('0'..='9')
        .chain(['-', '_'])
        .collect();
    assert_eq!(most.chars().count(), 64);
    for keys in [
        "ab",
        "asdfghjkl",
        "jfkdls;a",
        "aAbB",
        "\u{e9}\u{e0}\u{fc}",
        "\u{4e16}\u{754c}",
        most.as_str(),
    ] {
        let read = settings(&format!("[hints]\nalphabet = \"{keys}\"\n"));
        assert_eq!(read.hint_alphabet, keys);
    }

    let expected = "expected a string of 2 to 64 different characters, none of them a blank";
    for written in [
        "\"\"",
        "\"a\"",
        "\"aa\"",
        "\"asdfa\"",
        "\"as df\"",
        "\"asdf \"",
        "\"as\\tdf\"",
        "\"as\\u0007df\"",
        "\"as\u{a0}df\"",
        "5",
        "[\"a\", \"s\"]",
    ] {
        let found = if written.starts_with('[') {
            "an array"
        } else {
            written
        };
        assert_eq!(
            refused(&format!("[hints]\nalphabet = {written}\n")),
            format!("line 2: hints.alphabet: {expected}, found {found}; the default is used")
        );
    }
    // One more than there can be, and far more.
    for longer in [format!("{most}+"), "ab".repeat(400_000)] {
        let shown: String = longer.chars().take(39).collect();
        assert_eq!(
            refused(&format!("[hints]\nalphabet = \"{longer}\"\n")),
            format!("line 2: hints.alphabet: {expected}, found \"{shown}…; the default is used")
        );
    }
}

#[test]
fn a_colour_is_six_hexadecimal_digits_after_a_hash() {
    for (written, rgb) in [
        ("#000000", [0, 0, 0]),
        ("#FFFFFF", [255, 255, 255]),
        ("#ffffff", [255, 255, 255]),
        ("#AbCdEf", [0xAB, 0xCD, 0xEF]),
        ("#102030", [0x10, 0x20, 0x30]),
    ] {
        let read = settings(&format!("[colors]\ncursor = \"{written}\"\n"));
        assert_eq!(read.colors.cursor, Some(rgb), "{written}");
        assert_eq!(color(written), Some(rgb));
    }
    for written in [
        "blue",
        "",
        "#",
        "#12345",
        "#1234567",
        "123456",
        "1234567",
        "#12345G",
        "#+12345",
        "#-12345",
        " #123456",
        "#123456 ",
        "#12 456",
        "#FFF",
        "#é1234",
        "#１２３４５６",
        "rgb(1,2,3)",
        "0x123456",
    ] {
        assert_eq!(color(written), None, "{written:?}");
        assert_eq!(
            refused(&format!("[colors]\ncursor = \"{written}\"\n")),
            format!(
                "line 2: colors.cursor: expected a colour written as \"#RRGGBB\", found \
                 \"{written}\"; the default is used"
            )
        );
    }
}

// --- Colour schemes ---

#[test]
fn a_file_that_names_no_scheme_has_tabbys() {
    assert_eq!(
        settings("[colors]\ncursor = \"#FFFFFF\"\n")
            .colors
            .scheme
            .name,
        "Tabby Default"
    );
    assert_eq!(settings("").colors.scheme.name, "Tabby Default");
}

#[test]
fn a_scheme_is_named_in_whichever_case() {
    for written in ["Nord", "nord", "NORD", "nOrD"] {
        let read = settings(&format!("[colors]\nscheme = \"{written}\"\n"));
        assert!(
            std::ptr::eq(read.colors.scheme, schemes::find("Nord").unwrap()),
            "{written}"
        );
        // The scheme alone sets no colour of its own.
        assert_eq!(read.colors, Colors::of(read.colors.scheme));
    }
}

#[test]
fn a_scheme_can_be_named_where_a_table_can_be_written_in_any_way() {
    for text in [
        "colors.scheme = \"Nord\"\n",
        "colors = { scheme = \"Nord\" }\n",
        "[\"colors\"]\n'scheme' = 'Nord'\n",
    ] {
        assert_eq!(settings(text).colors.scheme.name, "Nord", "{text}");
    }
}

#[test]
fn a_colour_that_is_set_stays_set_wherever_the_scheme_is_named() {
    let before = settings("[colors]\nscheme = \"Nord\"\ncursor = \"#123456\"\n");
    let after = settings("[colors]\ncursor = \"#123456\"\nscheme = \"Nord\"\n");
    assert_eq!(before, after);
    assert_eq!(before.colors.scheme.name, "Nord");
    assert_eq!(before.colors.cursor, Some([0x12, 0x34, 0x56]));
    // And what is not set is not.
    assert_eq!(before.colors.background, None);
    assert_eq!(before.colors.ansi, [None; 16]);
}

#[test]
fn a_scheme_that_there_is_none_of_is_a_warning_and_leaves_tabbys() {
    let (read, found) = read("[colors]\nscheme = \"Tabbi Default\"\ncursor = \"#FFFFFF\"\n");
    assert_eq!(read.colors.scheme.name, "Tabby Default");
    // The rest of the file still applies.
    assert_eq!(read.colors.cursor, Some([255, 255, 255]));
    assert_eq!(
        lines(&found),
        [
            "line 2: colors.scheme: unknown colour scheme \"Tabbi Default\"; \"Tabby Default\" \
             is used; did you mean \"Tabby Default\"?"
        ]
    );
}

#[test]
fn the_warning_for_a_scheme_that_is_none_suggests_the_names_that_are_near() {
    let suggestion = |word: &str| {
        let found = warnings(&format!("[colors]\nscheme = \"{word}\"\n"));
        assert_eq!(found.len(), 1, "{found:?}");
        found[0].clone()
    };
    // A slip.
    assert!(suggestion("Draculla").ends_with("did you mean \"Dracula\"?"));
    // A word that begins or is in a name, which is how people look for one.
    assert!(suggestion("gruvbox").ends_with("did you mean \"Gruvbox Dark\" or \"Gruvbox Light\"?"));
    // Blanks and case are not what is different.
    assert!(suggestion("solarizeddark").ends_with("did you mean \"Solarized Dark\"?"));
    assert!(suggestion("catppuccin").contains("\"Catppuccin Latte\""));
    // At most three, however many there are.
    let many = suggestion("dark");
    assert!(
        many.ends_with("\", \"Everforest Dark Hard\" or \"GitHub Dark Default\"?"),
        "{many}"
    );
    assert_eq!(many.matches(" or ").count(), 1, "{many}");
    // Nothing that is near, nothing to suggest.
    assert_eq!(
        suggestion("zzzzzzzzzzzz"),
        "line 2: colors.scheme: unknown colour scheme \"zzzzzzzzzzzz\"; \"Tabby Default\" is used"
    );
    assert_eq!(
        suggestion(""),
        "line 2: colors.scheme: unknown colour scheme \"\"; \"Tabby Default\" is used"
    );
}

#[test]
fn the_names_a_warning_suggests_are_names_of_schemes() {
    for word in [
        "Draculla", "gruvbox", "dark", "light", "tokyo", "nordd", "github", "mocha",
    ] {
        let near = nearest_schemes(word);
        assert!(near.len() <= 3, "{word}: {near:?}");
        for name in &near {
            assert!(schemes::find(name).is_some(), "{word}: {name}");
        }
    }
    assert_eq!(nearest_schemes("mocha"), ["Catppuccin Mocha"]);
    assert_eq!(nearest_schemes("zzzzzzzzzzzz"), [] as [&str; 0]);
}

#[test]
fn a_scheme_that_is_not_a_name_is_a_value_that_is_not_what_the_key_takes() {
    assert_eq!(
        refused("[colors]\nscheme = 3\n"),
        "line 2: colors.scheme: expected the name of a colour scheme, found 3; the default \
         is used"
    );
    assert_eq!(
        refused("[colors]\nscheme = [\"Nord\"]\n"),
        "line 2: colors.scheme: expected the name of a colour scheme, found an array; the \
         default is used"
    );
}

// --- Warnings ---

#[test]
fn a_text_that_is_not_toml_applies_nothing_and_says_where() {
    // The words in the middle are the parser's and may change with it:
    // "string values must be quoted, expected literal string", for the
    // first of these.
    for (text, line) in [
        // Good settings before and after the mistake: none of them applies.
        (
            "[font]\nsize = 20\nfamily = Cascadia Mono\n\n[window]\nrows = 50\n",
            3,
        ),
        ("[font\nsize = 20\n", 1),
        ("[font]\nsize = 20\nsize = 21\n", 3),
        ("[font]\nsize = 20\n[font]\nfamily = \"x\"\n", 3),
        ("[font]\nfamily = \"open\n", 2),
        ("[keys.normal]\ng g = \"move_top\"\n", 2),
        ("[colors]\ncursor = #FFFFFF\n", 2),
        ("[font]\nsize =\n", 2),
        ("[shell]\nargs = [\"a\" \"b\"]\n", 2),
        ("\n\n\n= 5\n", 4),
        ("[font]\nsize = 20\n\u{0}", 3),
    ] {
        let warning = refused(text);
        let said = warning
            .strip_prefix(&format!("line {line}: not valid TOML at column "))
            .and_then(|rest| {
                rest.strip_suffix("; nothing in the file is applied until this is put right")
            })
            .and_then(|rest| rest.split_once(": "));
        let Some((column, why)) = said else {
            panic!("{text:?}: {warning}");
        };
        assert!(column.parse::<usize>().is_ok_and(|column| column >= 1));
        assert!(!why.is_empty(), "{text:?}: {warning}");
    }
}

/// An editor does not count a byte order mark as a column.
#[test]
fn the_column_of_a_mistake_on_the_first_line_is_the_one_an_editor_shows() {
    let plain = refused("font = Cascadia\n");
    let marked = refused("\u{feff}font = Cascadia\n");
    assert_eq!(plain, marked);
}

/// The line of a warning is looked up, not counted from the top of the
/// text for each, and a slip is looked for only among names of about the
/// length of the word. A megabyte of mistakes would take minutes otherwise.
#[test]
fn a_text_of_nothing_but_mistakes_is_read_like_any_other() {
    let text: String = (1..=20_000).map(|n| format!("key{n} = 1\n")).collect();
    let (read, found) = read(&text);
    assert_eq!(read, Settings::default());
    assert_eq!(found.len(), 20_000);
    for line in [1, 2, 9_999, 20_000] {
        let warning = &found[line - 1];
        assert_eq!(warning.line, Some(line));
        assert_eq!(warning.key, format!("key{line}"));
    }

    // A word of half a megabyte, as a key and as the name of a command.
    let long = "x".repeat(500_000);
    let found = warnings(&format!("{long} = 1\n[keys.normal]\nq = \"{long}\"\n"));
    let cut = "x".repeat(40);
    assert_eq!(
        found,
        [
            format!(
                "line 1: \"{cut}…\": unknown key, ignored; the known ones here are font, window, \
                 scrollback, bell, cursor, paste, shell, profiles, hints, recordings, tabs, mouse, colors, session and keys"
            ),
            format!(
                "line 3: keys.normal.q: unknown command \"{}…, the binding is ignored",
                "x".repeat(39)
            ),
        ]
    );
}

#[test]
fn an_unknown_table_or_key_is_named_at_every_level() {
    assert_eq!(
        warnings("[windw]\nrows = 50\n"),
        ["line 1: windw: unknown table, ignored; did you mean `window`?"]
    );
    assert_eq!(
        warnings("title = \"mine\"\n"),
        [
            "line 1: title: unknown key, ignored; the known ones here are font, window, \
          scrollback, bell, cursor, paste, shell, profiles, hints, recordings, tabs, mouse, colors, session and keys"
        ]
    );
    assert_eq!(
        warnings("[window]\ncolums = 120\n"),
        ["line 2: window.colums: unknown key, ignored; did you mean `columns`?"]
    );
    assert_eq!(
        warnings("[window]\nborder = 3\n"),
        [
            "line 2: window.border: unknown key, ignored; the known ones here are columns, \
          rows, global_hotkey, dock, dock_size, hide_on_focus_loss, always_on_top and opacity"
        ]
    );
    assert_eq!(
        warnings("[scrollback]\nkeep = true\n"),
        ["line 2: scrollback.keep: unknown key, ignored; the only one known here is lines"]
    );
    assert_eq!(
        warnings("[font.features]\nligatures = true\n"),
        [
            "line 1: font.features: unknown table, ignored; the known ones here are family, \
          file and size"
        ]
    );
    assert_eq!(
        warnings("[colors.ansi]\nbrigth_red = \"#FF0000\"\n"),
        ["line 2: colors.ansi.brigth_red: unknown key, ignored; did you mean `bright_red`?"]
    );
    assert_eq!(
        warnings("[colors.dim]\nred = \"#800000\"\n"),
        [
            "line 1: colors.dim: unknown table, ignored; the known ones here are scheme, \
          foreground, background, cursor, selection, search_match, current_match, hint, strip, \
          strip_text, close_hover, separator, tab_line, accent, backdrop and ansi"
        ]
    );
    assert_eq!(
        warnings("[keys.search]\n\"esc\" = \"cancel\"\n"),
        [
            "line 1: keys.search: unknown table, ignored; the known ones here are insert, \
          normal and visual"
        ]
    );
    assert_eq!(
        warnings("[keys]\nnromal = { j = \"move_down\" }\n"),
        ["line 2: keys.nromal: unknown table, ignored; did you mean `normal`?"]
    );
    assert_eq!(
        warnings("[\"my table\"]\n\"a key\" = 1\n"),
        [
            "line 1: \"my table\": unknown table, ignored; the known ones here are font, \
          window, scrollback, bell, cursor, paste, shell, profiles, hints, recordings, tabs, mouse, colors, session and keys"
        ]
    );
}

/// What is inside an unknown table is not looked at: one warning, not one
/// for each of its keys.
#[test]
fn an_unknown_table_is_one_warning_whatever_it_holds() {
    let text = "[themes.work]\nsize = 1\ncolumns = 2\n[themes.home]\nsize = 3\n";
    let found = warnings(text);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(
        found[0].starts_with("line 1: themes: unknown table, ignored"),
        "{found:?}"
    );
}

#[test]
fn a_value_of_the_wrong_kind_says_what_was_expected_and_found() {
    let cases = [
        (
            "font = 5\n",
            "line 1: font: expected a table, found 5; it is ignored",
        ),
        (
            "window = \"big\"\n",
            "line 1: window: expected a table, found \"big\"; it is ignored",
        ),
        (
            "keys = []\n",
            "line 1: keys: expected a table, found an array; it is ignored",
        ),
        (
            "[[colors]]\nred = \"#FF0000\"\n",
            "line 1: colors: expected a table, found an array; it is ignored",
        ),
        (
            "[keys]\nnormal = \"vim\"\n",
            "line 2: keys.normal: expected a table, found \"vim\"; it is ignored",
        ),
        (
            "[colors]\nansi = 16\n",
            "line 2: colors.ansi: expected a table, found 16; it is ignored",
        ),
        (
            "[font]\nfamily = 5\n",
            "line 2: font.family: expected a string, found 5; the default is used",
        ),
        (
            "[font]\nfamily = [\"A\", \"B\"]\n",
            "line 2: font.family: expected a string, found an array; the default is used",
        ),
        (
            "[font]\nfile = { path = \"x\" }\n",
            "line 2: font.file: expected a string, found a table; the default is used",
        ),
        (
            "[shell]\nprogram = true\n",
            "line 2: shell.program: expected a string, found true; the default is used",
        ),
        (
            "[shell]\nprogram = 1979-05-27\n",
            "line 2: shell.program: expected a string, found 1979-05-27; the default is used",
        ),
        (
            "[shell]\nargs = \"-NoLogo\"\n",
            "line 2: shell.args: expected an array of strings, found \"-NoLogo\"; the default \
             is used",
        ),
        (
            "[colors]\ncursor = 0xFFFFFF\n",
            "line 2: colors.cursor: expected a colour written as \"#RRGGBB\", found 0xFFFFFF; \
             the default is used",
        ),
        (
            "[colors]\ncursor = [255, 255, 255]\n",
            "line 2: colors.cursor: expected a colour written as \"#RRGGBB\", found an array; \
             the default is used",
        ),
    ];
    for (text, warning) in cases {
        assert_eq!(refused(text), warning, "{text:?}");
    }
}

#[test]
fn an_array_with_one_wrong_item_points_at_the_item() {
    let text = "[shell]\nprogram = \"cmd.exe\"\nargs = [\n  \"/k\",\n  5,\n  \"dir\",\n]\n";
    let (read, found) = read(text);
    assert_eq!(
        lines(&found),
        ["line 5: shell.args: expected an array of strings, found 5; the default is used"]
    );
    // None of the array is taken: half a command line is not a command line.
    assert!(read.shell.args.is_empty());
    assert_eq!(read.shell.program.as_deref(), Some("cmd.exe"));

    assert_eq!(
        warnings("[shell]\nargs = [[\"a\"]]\n"),
        ["line 2: shell.args: expected an array of strings, found an array; the default is used"]
    );
}

#[test]
fn a_long_value_is_quoted_in_part() {
    let long = "x".repeat(100);
    assert_eq!(
        warnings(&format!("[font]\nsize = \"{long}\"\n")),
        [format!(
            "line 2: font.size: expected a number from 6 to 72, found \"{}…; the default is \
             used",
            "x".repeat(39)
        )]
    );
    // Only the first line of a value that takes several.
    assert_eq!(
        warnings("[font]\nsize = \"\"\"\nsixteen\npixels\"\"\"\n"),
        ["line 2: font.size: expected a number from 6 to 72, found \"\"\"; the default is used"]
    );
    // Cut between characters, never inside one.
    let wide = "é".repeat(60);
    let found = warnings(&format!("[font]\nsize = \"{wide}\"\n"));
    assert!(
        found[0].contains(&format!("found \"{}…;", "é".repeat(39))),
        "{found:?}"
    );
}

#[test]
fn one_bad_key_among_good_ones_is_the_only_one_not_applied() {
    let text = "[font]\nfamily = \"Consolas\"\nsize = 200\n\n[window]\ncolumns = 120\n\
                rows = 40\n\n[colors]\ncursor = \"#00FF00\"\n\n[keys.normal]\n\"g x\" = \"quit\"\n";
    let (read, found) = read(text);
    assert_eq!(
        lines(&found),
        ["line 3: font.size: expected a number from 6 to 72, found 200; the default is used"]
    );
    let mut expected = Settings::default();
    expected.font.family = Some("Consolas".to_owned());
    expected.grid = Size::new(120, 40);
    expected.colors.cursor = Some([0, 255, 0]);
    expected.keys = vec![binding(Mode::Normal, "g x", Some(Command::Quit))];
    assert_eq!(read, expected);
}

#[test]
fn every_mistake_gets_its_own_warning_in_the_order_of_the_file() {
    let text = "[font]\nsize = 200\nweight = \"bold\"\n\n[window]\ncolumns = 3\n\n[sidebar]\n\
                position = \"bottom\"\n\n[colors]\ncursor = \"white\"\n\n[keys.normal]\n\
                \"g x\" = \"explode\"\n";
    assert_eq!(
        warnings(text),
        [
            "line 2: font.size: expected a number from 6 to 72, found 200; the default is used",
            "line 3: font.weight: unknown key, ignored; the known ones here are family, file \
             and size",
            "line 6: window.columns: expected a whole number from 20 to 1000, found 3; the \
             default is used",
            "line 8: sidebar: unknown table, ignored; the known ones here are font, window, \
             scrollback, bell, cursor, paste, shell, profiles, hints, recordings, tabs, mouse, colors, session and keys",
            "line 12: colors.cursor: expected a colour written as \"#RRGGBB\", found \"white\"; \
             the default is used",
            "line 15: keys.normal.\"g x\": unknown command \"explode\", the binding is ignored",
        ]
    );
}

/// What a newer version might write: this one takes what it knows and
/// warns about the rest.
#[test]
fn a_file_for_a_newer_version_applies_as_far_as_it_is_understood() {
    let text = "version = 2\n\n[font]\nsize = 14\nfamily = [\"Iosevka\", \"Consolas\"]\n\
                ligatures = true\n\n[[themes]]\nname = \"work\"\nstarted = 2027-01-01\n\n\
                [keys.normal]\n\"g h\" = \"open_hints\"\n\"Z Z\" = \"unbind\"\n\n\
                [keys.hint]\n\"esc\" = \"cancel\"\n";
    let (read, found) = read(text);
    assert_eq!(read.font.size, 14.0);
    assert_eq!(read.font.family, None);
    assert_eq!(read.keys, [binding(Mode::Normal, "Z Z", None)]);
    assert_eq!(found.len(), 6, "{:?}", lines(&found));
    let places: Vec<(Option<usize>, &str)> = found
        .iter()
        .map(|warning| (warning.line, warning.key.as_str()))
        .collect();
    assert_eq!(
        places,
        [
            (Some(1), "version"),
            (Some(5), "font.family"),
            (Some(6), "font.ligatures"),
            (Some(8), "themes"),
            (Some(13), "keys.normal.\"g h\""),
            (Some(16), "keys.hint"),
        ]
    );
}

// --- Key bindings ---

#[test]
fn bindings_and_unbindings_are_read_in_each_mode() {
    for (table, mode) in [
        ("insert", Mode::Insert),
        ("normal", Mode::Normal),
        ("visual", Mode::Visual),
    ] {
        let text = format!(
            "[keys.{table}]\n\"ctrl+x v\" = \"split_right\"\n\"g g\" = \"unbind\"\n\
             G = \"move_top\"\n"
        );
        assert_eq!(
            settings(&text).keys,
            [
                binding(mode, "g g", None),
                binding(mode, "ctrl+x v", Some(Command::Split(Direction::Right))),
                binding(mode, "G", Some(Command::Move(Motion::Top))),
            ],
            "{table}"
        );
    }
}

/// A file written when a command had another name is read as it was meant.
#[test]
fn a_command_is_bound_by_a_name_it_had_before() {
    let text = "[keys.normal]\n\"ctrl+x v\" = \"split_vertical\"\n\
                \"ctrl+x s\" = \"split_horizontal\"\n";
    let on_the_right = Some(Command::Split(Direction::Right));
    let below = Some(Command::Split(Direction::Down));
    assert_eq!(
        settings(text).keys,
        [
            binding(Mode::Normal, "ctrl+x v", on_the_right),
            binding(Mode::Normal, "ctrl+x s", below),
        ]
    );
}

#[test]
fn every_command_can_be_bound_by_its_name() {
    for command in Command::ALL {
        let text = format!("[keys.normal]\n\"f5\" = \"{}\"\n", command.name());
        assert_eq!(
            settings(&text).keys,
            [binding(Mode::Normal, "f5", Some(*command))]
        );
    }
}

#[test]
fn removals_come_first_and_the_rest_keeps_the_order_of_the_file() {
    let text = "[keys.visual]\nb = \"move_up\"\na = \"unbind\"\n\n[keys.insert]\n\
                \"ctrl+b\" = \"paste\"\n\"ctrl+a\" = \"unbind\"\n\n[keys.normal]\n\
                \"g\" = \"move_top\"\n\"g t\" = \"unbind\"\n\"g g\" = \"unbind\"\n\"g T\" = \"unbind\"\n";
    assert_eq!(
        settings(text).keys,
        [
            binding(Mode::Visual, "a", None),
            binding(Mode::Insert, "ctrl+a", None),
            binding(Mode::Normal, "g t", None),
            binding(Mode::Normal, "g g", None),
            binding(Mode::Normal, "g T", None),
            binding(Mode::Visual, "b", Some(Command::Move(Motion::Up))),
            binding(Mode::Insert, "ctrl+b", Some(Command::Paste)),
            binding(Mode::Normal, "g", Some(Command::Move(Motion::Top))),
        ]
    );
}

#[test]
fn the_same_keys_can_be_bound_in_several_modes() {
    let text = "[keys.normal]\n\"ctrl+j\" = \"scroll_line_down\"\n[keys.visual]\n\
                \"ctrl+j\" = \"move_down\"\n[keys.insert]\n\"ctrl+j\" = \"unbind\"\n";
    let keys = settings(text).keys;
    assert_eq!(keys.len(), 3);
    assert_eq!(keys[0], binding(Mode::Insert, "ctrl+j", None));
    assert_eq!(keys[1].mode, Mode::Normal);
    assert_eq!(
        keys[2],
        binding(Mode::Visual, "ctrl+j", Some(Command::Move(Motion::Down)))
    );
}

/// What the keymap has to say about a binding is said about the line the
/// binding is on.
#[test]
fn a_binding_keeps_the_line_it_is_on() {
    let text = "# Mine.\n[keys.normal]\n\"ctrl+shft+t\" = \"new_tab\"\n\n\"Z Z\" = \"unbind\"\n\
                [keys.insert]\n\n\n'g' = \"quit\"\n";
    let keys = settings(text).keys;
    let lines: Vec<(&str, Option<usize>)> = keys
        .iter()
        .map(|binding| (binding.keys.as_str(), binding.line))
        .collect();
    assert_eq!(
        lines,
        [("Z Z", Some(5)), ("ctrl+shft+t", Some(3)), ("g", Some(9))]
    );
    assert_eq!(
        Warning::binding(&keys[1], "unknown key `shft+t`").to_string(),
        "line 3: keys.normal.\"ctrl+shft+t\": unknown key `shft+t`"
    );

    // Moved down the file, they are the same bindings.
    let moved = format!("\n\n\n{text}");
    assert_eq!(settings(&moved).keys, keys);
    assert_eq!(settings(&moved).keys[0].line, Some(8));
}

/// Whether keys are valid notation is not this module's to say: they go to
/// the keymap as they were written.
#[test]
fn keys_are_kept_as_they_were_written() {
    let text = "[keys.normal]\n\"shift+g\" = \"quit\"\n\" g  g \" = \"quit\"\n\
                \"ctrl+nonsense\" = \"quit\"\n\"\" = \"quit\"\n'\"' = \"quit\"\n\"é\" = \"unbind\"\n";
    let written: Vec<String> = settings(text)
        .keys
        .into_iter()
        .map(|binding| binding.keys)
        .collect();
    assert_eq!(
        written,
        ["é", "shift+g", " g  g ", "ctrl+nonsense", "", "\""]
    );
}

#[test]
fn a_binding_to_an_unknown_command_is_ignored_with_a_hint() {
    assert_eq!(
        warnings("[keys.normal]\n\"g x\" = \"teleport\"\n"),
        ["line 2: keys.normal.\"g x\": unknown command \"teleport\", the binding is ignored"]
    );
    assert_eq!(
        warnings("[keys.insert]\n\"ctrl+shift+n\" = \"split_rihgt\"\n"),
        [
            "line 2: keys.insert.\"ctrl+shift+n\": unknown command \"split_rihgt\", the binding \
          is ignored; did you mean \"split_right\"?"
        ]
    );
    // Names are exact: lower case, with underscores.
    assert_eq!(
        warnings("[keys.visual]\ny = 'Yank'\n"),
        [
            "line 2: keys.visual.y: unknown command 'Yank', the binding is ignored; did you mean \
          \"yank\"?"
        ]
    );
    assert_eq!(
        warnings("[keys.normal]\nq = \"unbnd\"\n"),
        [
            "line 2: keys.normal.q: unknown command \"unbnd\", the binding is ignored; did you \
          mean \"unbind\"?"
        ]
    );
    assert_eq!(
        warnings("[keys.normal]\nq = \"\"\n"),
        ["line 2: keys.normal.q: unknown command \"\", the binding is ignored"]
    );
    assert!(read("[keys.normal]\nq = \"\"\n").0.keys.is_empty());
}

#[test]
fn a_binding_that_is_not_a_name_is_ignored() {
    assert_eq!(
        warnings("[keys.normal]\nq = 5\nw = true\ne = [\"quit\"]\n"),
        [
            "line 2: keys.normal.q: expected the name of a command or \"unbind\", found 5; the \
             binding is ignored",
            "line 3: keys.normal.w: expected the name of a command or \"unbind\", found true; \
             the binding is ignored",
            "line 4: keys.normal.e: expected the name of a command or \"unbind\", found an \
             array; the binding is ignored",
        ]
    );
}

/// How Helix writes a key sequence, and what TOML makes of a sequence
/// written with dots.
#[test]
fn a_sequence_written_as_nested_tables_is_ignored_with_how_to_write_it() {
    let expected = "keys.normal.g: expected the name of a command or \"unbind\", found a \
                    table; the binding is ignored. A key sequence is one key in quotes with \
                    spaces between the presses, as in \"g g\"";
    assert_eq!(
        warnings("[keys.normal.g]\ng = \"move_top\"\nt = \"next_tab\"\n"),
        [format!("line 1: {expected}")]
    );
    assert_eq!(
        warnings("[keys.normal]\nj = \"move_down\"\ng.g = \"move_top\"\n"),
        [format!("line 3: {expected}")]
    );
}

// --- Whatever the text ---

/// The parser allows 80 levels of any one kind of nesting and refuses a
/// text with more, however many more there are.
#[test]
fn a_text_nested_beyond_what_the_parser_allows_is_refused() {
    let depth = 200_000;
    let nested = [
        format!("a = {}1{}\n", "[".repeat(depth), "]".repeat(depth)),
        format!("a = {}1{}\n", "{a=".repeat(depth), "}".repeat(depth)),
        format!("[{}a]\nb = 1\n", "a.".repeat(depth)),
        format!("{}a = 1\n", "a.".repeat(depth)),
    ];
    for text in nested {
        // The parser does not always say where it gave up, so there may be
        // no line in front.
        let warning = refused(&text);
        assert!(warning.contains("not valid TOML"), "{warning:.200}");
    }
    // What a person might write is far within it.
    let (_, found) = read("[a.b.c.d.e.f.g.h]\ni = [[[[[[[[1]]]]]]]]\n");
    assert_eq!(lines(&found).len(), 1);
    assert!(found[0].message.starts_with("unknown table"));
}

/// `levels` inline tables one within the other, each behind a dotted key of
/// `keys` keys: `levels` times `keys` tables deep.
fn nest(levels: usize, keys: usize) -> String {
    let key = vec!["k"; keys].join(".");
    let open = format!("{{{key} = ");
    format!("{}1{}", open.repeat(levels), "}".repeat(levels))
}

/// The kinds of nesting multiply: 80 inline tables, each behind a key of 80
/// keys, are 6,400 tables one within the other in 13 KB of valid TOML. The
/// parser follows them down a stack frame at a time, when it drops them if
/// not before, and that is more stack than a main thread has. Reading must
/// come back all the same, from wherever it is called.
///
/// Should it not, there is no failed assertion to see: the test program
/// ends with a stack overflow.
#[test]
fn the_deepest_text_the_parser_allows_is_read_from_a_small_stack() {
    let deepest = nest(80, 80);
    let header = vec!["h"; 80].join(".");
    let unknown = [
        format!("x = {deepest}\n"),
        format!("[{header}]\nx = {deepest}\n"),
        format!("[[{header}]]\nx = {deepest}\n[[{header}]]\nx = {deepest}\n"),
        // An array is a level of its own.
        format!("x = [{}, {}]\n", nest(79, 80), nest(79, 80)),
    ];
    // What the parser has built by the time it finds the mistake is as deep,
    // and it is the parser that drops it.
    let not_toml = [
        format!("x = {deepest}\nx = {deepest}\n"),
        format!("x = {{ a = {deepest}, a = {deepest} }}\n"),
        format!("[a]\nx = {deepest}\n[a]\nx = {deepest}\n"),
        format!("x = {deepest} = oops\n"),
        format!("x = {deepest}\ny = oops\n"),
        format!("x = {}\n", nest(81, 80)),
        format!("x = {}\n", nest(80, 81)),
    ];
    let reading = move || {
        for text in &unknown {
            let warning = refused(text);
            assert!(warning.contains("unknown"), "{warning:.200}");
        }
        for text in &not_toml {
            let warning = refused(text);
            assert!(warning.contains("not valid TOML"), "{warning:.200}");
        }
    };
    // A quarter of the stack the main thread of a Windows program has.
    let small = thread::Builder::new().stack_size(256 * 1024);
    small.spawn(reading).unwrap().join().unwrap();
}

/// A step of a small random number generator, good enough to pick places
/// in a text.
fn next(state: &mut u64) -> usize {
    *state ^= *state << 13;
    *state ^= *state >> 7;
    *state ^= *state << 17;
    (*state >> 16) as usize
}

/// A config file with a slip of the hand in it, a few thousand times over:
/// a character dropped, doubled, or replaced by one that means something to
/// TOML. Reading must come back every time, with settings and with a
/// warning wherever the text is no longer TOML.
#[test]
fn a_damaged_file_is_read_without_fail() {
    const SLIPS: [char; 16] = [
        '"', '\'', '[', ']', '{', '}', '=', '#', '\n', '.', ',', '\\', '0', 'x', ' ', 'é',
    ];
    let mut state = 0x9E37_79B9_7F4A_7C15;
    let (mut refused, mut applied) = (0, 0);
    for round in 0..3000 {
        let mut text: Vec<char> = EVERYTHING.chars().collect();
        for _ in 0..=round % 3 {
            let at = next(&mut state) % text.len();
            match next(&mut state) % 3 {
                0 => drop(text.remove(at)),
                1 => text.insert(at, text[at]),
                _ => text[at] = SLIPS[next(&mut state) % SLIPS.len()],
            }
        }
        let text: String = text.into_iter().collect();
        let (settings, warnings) = read(&text);
        let not_toml = warnings
            .iter()
            .any(|warning| warning.message.starts_with("not valid TOML"));
        if not_toml {
            assert_eq!(warnings.len(), 1, "{text}");
            assert_eq!(settings, Settings::default(), "{text}");
            refused += 1;
        } else {
            applied += 1;
        }
        let last_line = text.lines().count() + 1;
        for warning in &warnings {
            let line = warning.line.expect("a warning about a text has a line");
            assert!((1..=last_line).contains(&line), "{warning}\n{text}");
            assert!(!warning.message.is_empty());
        }
    }
    // Both happen often: the damage is of both kinds.
    assert!(refused > 300 && applied > 300, "{refused}, {applied}");
}

// --- The words of a warning ---

#[test]
fn a_slip_is_a_few_letters_from_the_name_it_was_meant_to_be() {
    assert_eq!(edits("", ""), 0);
    assert_eq!(edits("rows", "rows"), 0);
    assert_eq!(edits("", "rows"), 4);
    assert_eq!(edits("rows", ""), 4);
    assert_eq!(edits("colums", "columns"), 1);
    assert_eq!(edits("columnss", "columns"), 1);
    assert_eq!(edits("colunns", "columns"), 1);
    assert_eq!(edits("kitten", "sitting"), 3);
    assert_eq!(edits("sitting", "kitten"), 3);
    assert_eq!(edits("é", "e"), 1);
    // Two letters in each other's place are one slip, not two.
    assert_eq!(edits("siez", "size"), 1);
    assert_eq!(edits("size", "siez"), 1);
    assert_eq!(edits("ab", "ba"), 1);
    assert_eq!(edits("abc", "cba"), 2);

    let names = ["columns", "rows"];
    assert_eq!(nearest("colums", names.into_iter()), Some("columns"));
    assert_eq!(nearest("row", names.into_iter()), Some("rows"));
    assert_eq!(nearest("Rows", names.into_iter()), Some("rows"));
    assert_eq!(nearest("rwos", names.into_iter()), Some("rows"));
    assert_eq!(nearest("opacity", names.into_iter()), None);
    assert_eq!(nearest("", names.into_iter()), None);
    assert_eq!(nearest("rows", [].into_iter()), None);
    // The closest of several that are close.
    let brights = ["bright_black", "bright_blue"];
    assert_eq!(
        nearest("bright_bleu", brights.into_iter()),
        Some("bright_blue")
    );
    // A name of its own is not a slip of another.
    assert_eq!(nearest("bright_purple", brights.into_iter()), None);
}

#[test]
fn the_names_a_table_has_are_listed_as_a_phrase() {
    assert_eq!(
        known(["a", "b", "c"].into_iter()),
        "the known ones here are a, b and c"
    );
    assert_eq!(
        known(["a", "b"].into_iter()),
        "the known ones here are a and b"
    );
    assert_eq!(known(["a"].into_iter()), "the only one known here is a");
    assert_eq!(known([].into_iter()), "nothing is known here");
}
