//! The layout of the config file: every table and key it has, what each
//! takes, and which setting the value becomes.
//!
//! The names in this file are in users' config files, so renaming one
//! breaks them. A new setting is a row here, a line in
//! `docs/config.example.toml`, and a field in `settings.rs`.

use std::ops::RangeInclusive;
use std::path::PathBuf;

use super::profile::{OnExit, PROFILE};
use super::schemes::Scheme;
use super::settings::{
    BellMode, Colors, CursorStyle, Dock, Font, Rgb, RightClick, Settings, TabPosition, Window,
};
use crate::command::Mode;

/// The keys of one table, in the order the example file lists them.
pub(super) type Keys = &'static [(&'static str, Takes)];

/// What a key takes as its value, and where an accepted value goes.
pub(super) enum Takes {
    /// A table with keys of its own.
    Table(Keys),
    /// A table of key bindings for one mode. Its keys are key sequences
    /// and its values are command names.
    Bindings(Mode),
    /// A string.
    Text(fn(&mut Settings, String)),
    /// An array of strings.
    Texts(fn(&mut Settings, Vec<String>)),
    /// A string of keys to type, each of them a character: so many
    /// characters, between two limits, that are all different and all show.
    Alphabet(RangeInclusive<usize>, fn(&mut Settings, String)),
    /// A number between two limits, whole or not.
    Number(RangeInclusive<f32>, fn(&mut Settings, f32)),
    /// A whole number between two limits.
    Count(RangeInclusive<i64>, fn(&mut Settings, i64)),
    /// A whole number between two limits, or else a string: for a key that
    /// means two things in tables that are read alike, as the `port` of a
    /// profile is a number for a connection and the name of a COM port for a
    /// serial port. The first function takes the number and the second the
    /// string; which of them the table wants is for the reader to say, once
    /// it knows the table.
    CountOrText(
        RangeInclusive<i64>,
        fn(&mut Settings, i64),
        fn(&mut Settings, String),
    ),
    /// `true` or `false`.
    Flag(fn(&mut Settings, bool)),
    /// One of a few words. The function is given the place of the word
    /// that was written in the list.
    Choice(&'static [&'static str], fn(&mut Settings, usize)),
    /// A colour. The function gives the place it is kept: a colour that
    /// the file does not set is `None` there, and is the scheme's.
    Color(fn(&mut Colors) -> &mut Option<Rgb>),
    /// The name of a colour scheme, in either case. It becomes the scheme
    /// that is meant, and a name that is no scheme's is a warning of its
    /// own.
    Scheme(fn(&mut Settings, &'static Scheme)),
    /// A colour that is not one of the `colors` table's: it is given to the
    /// function, which keeps it where it belongs.
    Tint(fn(&mut Settings, Rgb)),
    /// A table whose values are all strings: names and what they are set
    /// to, in the order the file has them.
    Pairs(fn(&mut Settings, Vec<(String, String)>)),
    /// An array of tables, written as `[[name]]` one after another, each
    /// with the keys given. A table that is not valid is left out and the
    /// others are read. What it means for the table to be valid is for the
    /// reader to say.
    Rows(Keys),
    /// An array of tables, each a step of a login script, with the keys
    /// given. A table that is not valid, or any other warning about a step,
    /// leaves the whole script out: a step that is dropped would have what
    /// follows it sent at the wrong place.
    Steps(Keys),
}

impl Takes {
    /// What a value has to be, as the words that follow "expected".
    pub(super) fn expected(&self) -> String {
        match self {
            Takes::Table(_) | Takes::Bindings(_) => "a table".to_owned(),
            Takes::Text(_) => "a string".to_owned(),
            Takes::Texts(_) => "an array of strings".to_owned(),
            Takes::Alphabet(limits, _) => format!(
                "a string of {} to {} different characters, none of them a blank",
                limits.start(),
                limits.end()
            ),
            Takes::Number(limits, _) => {
                // As `f64`: the program has the code that writes those in
                // it already, and would take on as much again for `f32`.
                // Rounded, or the 0.1 of a limit is written as the
                // 0.10000000149011612 that an `f32` has for it.
                let written = |limit: f32| (f64::from(limit) * 10_000.0).round() / 10_000.0;
                let (least, most) = (written(*limits.start()), written(*limits.end()));
                format!("a number from {least} to {most}")
            }
            Takes::Count(limits, _) => {
                format!("a whole number from {} to {}", limits.start(), limits.end())
            }
            Takes::CountOrText(limits, ..) => format!(
                "a whole number from {} to {}, or a string",
                limits.start(),
                limits.end()
            ),
            Takes::Flag(_) => "true or false".to_owned(),
            Takes::Choice(words, _) => {
                let quoted: Vec<String> = words.iter().map(|word| format!("\"{word}\"")).collect();
                match quoted.split_last() {
                    Some((last, rest)) if !rest.is_empty() => {
                        format!("one of {} or {last}", rest.join(", "))
                    }
                    _ => format!("one of {}", quoted.join("")),
                }
            }
            Takes::Color(_) | Takes::Tint(_) => "a colour written as \"#RRGGBB\"".to_owned(),
            Takes::Scheme(_) => "the name of a colour scheme".to_owned(),
            Takes::Pairs(_) => "a table of strings".to_owned(),
            Takes::Rows(_) => "an array of tables".to_owned(),
            Takes::Steps(_) => "an array of tables with `expect` and `send` strings".to_owned(),
        }
    }
}

/// What a binding is set to in order to remove it. No command has this
/// name.
pub(super) const UNBIND: &str = "unbind";

/// The name of the table that holds a table of bindings for each mode.
const KEY_BINDINGS: &str = "keys";

/// The tables at the top of the file.
pub(super) const ROOT: Keys = &[
    ("font", Takes::Table(FONT)),
    ("window", Takes::Table(WINDOW)),
    ("scrollback", Takes::Table(SCROLLBACK)),
    ("bell", Takes::Table(BELL)),
    ("cursor", Takes::Table(CURSOR)),
    ("paste", Takes::Table(PASTE)),
    ("shell", Takes::Table(SHELL)),
    ("profiles", Takes::Rows(PROFILE)),
    ("hints", Takes::Table(HINTS)),
    ("recordings", Takes::Table(RECORDINGS)),
    ("tabs", Takes::Table(TABS)),
    ("mouse", Takes::Table(MOUSE)),
    ("colors", Takes::Table(COLORS)),
    ("session", Takes::Table(SESSION)),
    (KEY_BINDINGS, Takes::Table(MODES)),
];

const FONT: Keys = &[
    (
        "family",
        Takes::Text(|settings, name| settings.font.family = given(name)),
    ),
    (
        "file",
        Takes::Text(|settings, path| settings.font.file = given(path).map(PathBuf::from)),
    ),
    (
        "size",
        Takes::Number(Font::SIZES, |settings, size| settings.font.size = size),
    ),
];

// A grid of fewer cells holds no shell prompt, and one of more is beyond
// what a 4K screen shows at the smallest font size.
const WINDOW: Keys = &[
    (
        "columns",
        Takes::Count(20..=1000, |settings, columns| {
            settings.grid.cols = columns as u16;
        }),
    ),
    (
        "rows",
        Takes::Count(5..=500, |settings, rows| settings.grid.rows = rows as u16),
    ),
    (
        "global_hotkey",
        Takes::Text(|settings, keys| settings.window.global_hotkey = given(keys)),
    ),
    (
        "dock",
        Takes::Choice(&Dock::NAMES, |settings, choice| {
            settings.window.dock = Dock::ALL[choice];
        }),
    ),
    (
        "dock_size",
        Takes::Number(Window::DOCK_SIZES, |settings, size| {
            settings.window.dock_size = size;
        }),
    ),
    (
        "hide_on_focus_loss",
        Takes::Flag(|settings, hide| settings.window.hide_on_focus_loss = hide),
    ),
    (
        "always_on_top",
        Takes::Flag(|settings, on_top| settings.window.always_on_top = on_top),
    ),
    (
        "opacity",
        Takes::Number(Window::OPACITIES, |settings, opacity| {
            settings.window.opacity = opacity;
        }),
    ),
];

// Every pane keeps its own lines, each at the width of the pane: at a
// hundred columns, a hundred thousand lines take about 160 MB.
const SCROLLBACK: Keys = &[(
    "lines",
    Takes::Count(0..=100_000, |settings, lines| {
        settings.scrollback = lines as usize;
    }),
)];

const BELL: Keys = &[
    (
        "mode",
        Takes::Choice(&BellMode::NAMES, |settings, choice| {
            settings.bell.mode = BellMode::ALL[choice];
        }),
    ),
    (
        "flash_taskbar",
        Takes::Flag(|settings, flash| settings.bell.flash_taskbar = flash),
    ),
];

const CURSOR: Keys = &[
    (
        "shape",
        Takes::Choice(&CursorStyle::SHAPE_NAMES, |settings, choice| {
            settings.cursor.shape = CursorStyle::SHAPES[choice];
        }),
    ),
    (
        "blink",
        Takes::Flag(|settings, blink| settings.cursor.blink = blink),
    ),
];

const PASTE: Keys = &[
    (
        "warn_on_multiline",
        Takes::Flag(|settings, warn| settings.paste.warn_on_multiline = warn),
    ),
    (
        "trim_trailing_whitespace",
        Takes::Flag(|settings, trim| settings.paste.trim_trailing_whitespace = trim),
    ),
];

const SHELL: Keys = &[
    (
        "program",
        Takes::Text(|settings, program| settings.shell.program = given(program)),
    ),
    (
        "args",
        Takes::Texts(|settings, args| settings.shell.args = args),
    ),
    (
        "profile",
        Takes::Text(|settings, name| settings.shell.profile = given(name)),
    ),
    (
        "detect",
        Takes::Flag(|settings, detect| settings.shell.detect = detect),
    ),
    (
        "on_exit",
        Takes::Choice(OnExit::WORDS, |settings, word| {
            settings.shell.on_exit = OnExit::ALL[word];
        }),
    ),
];

// One key could tell no two labels apart, and more keys than a keyboard
// has are not an alphabet that anybody typed.
const HINTS: Keys = &[(
    "alphabet",
    Takes::Alphabet(2..=64, |settings, keys| settings.hint_alphabet = keys),
)];

// Whether there is such a folder, or one can be made, is found out when a
// recording is started or the recordings are listed, and said then.
const RECORDINGS: Keys = &[(
    "directory",
    Takes::Text(|settings, path| {
        settings.recordings_dir = given(path).map(PathBuf::from);
    }),
)];

const TABS: Keys = &[
    (
        "show_index",
        Takes::Flag(|settings, shown| settings.tabs.show_index = shown),
    ),
    (
        "close_button",
        Takes::Flag(|settings, shown| settings.tabs.close_button = shown),
    ),
    (
        "position",
        Takes::Choice(&TabPosition::NAMES, |settings, choice| {
            settings.tabs.position = TabPosition::ALL[choice];
        }),
    ),
];

const MOUSE: Keys = &[
    (
        "copy_on_select",
        Takes::Flag(|settings, copy| settings.mouse.copy_on_select = copy),
    ),
    (
        "right_click",
        Takes::Choice(&RightClick::NAMES, |settings, choice| {
            settings.mouse.right_click = RightClick::ALL[choice];
        }),
    ),
    (
        "middle_click_paste",
        Takes::Flag(|settings, paste| settings.mouse.middle_click_paste = paste),
    ),
    (
        "word_separators",
        Takes::Text(|settings, separators| settings.mouse.word_separators = separators),
    ),
];

const SESSION: Keys = &[(
    "restore",
    Takes::Flag(|settings, restore| settings.session.restore = restore),
)];

const COLORS: Keys = &[
    (
        "scheme",
        Takes::Scheme(|settings, scheme| settings.colors.scheme = scheme),
    ),
    ("foreground", Takes::Color(|colors| &mut colors.foreground)),
    ("background", Takes::Color(|colors| &mut colors.background)),
    ("cursor", Takes::Color(|colors| &mut colors.cursor)),
    ("selection", Takes::Color(|colors| &mut colors.selection)),
    (
        "search_match",
        Takes::Color(|colors| &mut colors.search_match),
    ),
    (
        "current_match",
        Takes::Color(|colors| &mut colors.current_match),
    ),
    ("hint", Takes::Color(|colors| &mut colors.hint)),
    ("strip", Takes::Color(|colors| &mut colors.strip)),
    ("strip_text", Takes::Color(|colors| &mut colors.strip_text)),
    (
        "close_hover",
        Takes::Color(|colors| &mut colors.close_hover),
    ),
    ("separator", Takes::Color(|colors| &mut colors.separator)),
    ("tab_line", Takes::Color(|colors| &mut colors.tab_line)),
    ("accent", Takes::Color(|colors| &mut colors.accent)),
    (
        "backdrop",
        Takes::Flag(|settings, shown| settings.colors.backdrop = shown),
    ),
    ("ansi", Takes::Table(ANSI)),
];

/// The sixteen colours by name, in the order of their numbers.
const ANSI: Keys = &[
    ("black", Takes::Color(|colors| &mut colors.ansi[0])),
    ("red", Takes::Color(|colors| &mut colors.ansi[1])),
    ("green", Takes::Color(|colors| &mut colors.ansi[2])),
    ("yellow", Takes::Color(|colors| &mut colors.ansi[3])),
    ("blue", Takes::Color(|colors| &mut colors.ansi[4])),
    ("magenta", Takes::Color(|colors| &mut colors.ansi[5])),
    ("cyan", Takes::Color(|colors| &mut colors.ansi[6])),
    ("white", Takes::Color(|colors| &mut colors.ansi[7])),
    ("bright_black", Takes::Color(|colors| &mut colors.ansi[8])),
    ("bright_red", Takes::Color(|colors| &mut colors.ansi[9])),
    ("bright_green", Takes::Color(|colors| &mut colors.ansi[10])),
    ("bright_yellow", Takes::Color(|colors| &mut colors.ansi[11])),
    ("bright_blue", Takes::Color(|colors| &mut colors.ansi[12])),
    (
        "bright_magenta",
        Takes::Color(|colors| &mut colors.ansi[13]),
    ),
    ("bright_cyan", Takes::Color(|colors| &mut colors.ansi[14])),
    ("bright_white", Takes::Color(|colors| &mut colors.ansi[15])),
];

/// A table of bindings for every mode.
const MODES: Keys = &[
    bindings(Mode::Insert),
    bindings(Mode::Normal),
    bindings(Mode::Visual),
];

const fn bindings(mode: Mode) -> (&'static str, Takes) {
    (mode_name(mode), Takes::Bindings(mode))
}

/// The name of the table that holds the bindings of a mode.
const fn mode_name(mode: Mode) -> &'static str {
    // A mode added here needs its row in `MODES` too.
    match mode {
        Mode::Insert => "insert",
        Mode::Normal => "normal",
        Mode::Visual => "visual",
    }
}

/// The path to the table that holds the bindings of a mode.
pub(super) fn bindings_of(mode: Mode) -> [&'static str; 2] {
    [KEY_BINDINGS, mode_name(mode)]
}

/// A string setting that is left empty is one that is not set.
fn given(text: String) -> Option<String> {
    (!text.is_empty()).then_some(text)
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::command::Command;
    use std::collections::HashSet;

    /// The path to every key of `keys` and of the tables below it, with
    /// what the key takes. The keys of an array of tables are not among
    /// them, nor is the array: it is written out in full, and the example
    /// shows one only in a comment. `PROFILE` has its own tests.
    pub fn every_key(keys: Keys) -> Vec<(Vec<&'static str>, &'static Takes)> {
        fn collect(
            keys: Keys,
            path: &mut Vec<&'static str>,
            all: &mut Vec<(Vec<&'static str>, &'static Takes)>,
        ) {
            for (name, takes) in keys {
                if matches!(takes, Takes::Rows(_)) {
                    continue;
                }
                path.push(name);
                all.push((path.clone(), takes));
                if let Takes::Table(inner) = takes {
                    collect(inner, path, all);
                }
                path.pop();
            }
        }
        let mut all = Vec::new();
        collect(keys, &mut Vec::new(), &mut all);
        all
    }

    fn paths() -> Vec<String> {
        every_key(ROOT)
            .iter()
            .map(|(path, _)| path.join("."))
            .collect()
    }

    /// The names are in users' config files. This list is a tripwire: a
    /// rename has to be made here too, which is the moment to think about
    /// the files that use the old name.
    #[test]
    fn names_are_stable() {
        assert_eq!(
            paths(),
            [
                "font",
                "font.family",
                "font.file",
                "font.size",
                "window",
                "window.columns",
                "window.rows",
                "window.global_hotkey",
                "window.dock",
                "window.dock_size",
                "window.hide_on_focus_loss",
                "window.always_on_top",
                "window.opacity",
                "scrollback",
                "scrollback.lines",
                "bell",
                "bell.mode",
                "bell.flash_taskbar",
                "cursor",
                "cursor.shape",
                "cursor.blink",
                "paste",
                "paste.warn_on_multiline",
                "paste.trim_trailing_whitespace",
                "shell",
                "shell.program",
                "shell.args",
                "shell.profile",
                "shell.detect",
                "shell.on_exit",
                "hints",
                "hints.alphabet",
                "recordings",
                "recordings.directory",
                "tabs",
                "tabs.show_index",
                "tabs.close_button",
                "tabs.position",
                "mouse",
                "mouse.copy_on_select",
                "mouse.right_click",
                "mouse.middle_click_paste",
                "mouse.word_separators",
                "colors",
                "colors.scheme",
                "colors.foreground",
                "colors.background",
                "colors.cursor",
                "colors.selection",
                "colors.search_match",
                "colors.current_match",
                "colors.hint",
                "colors.strip",
                "colors.strip_text",
                "colors.close_hover",
                "colors.separator",
                "colors.tab_line",
                "colors.accent",
                "colors.backdrop",
                "colors.ansi",
                "colors.ansi.black",
                "colors.ansi.red",
                "colors.ansi.green",
                "colors.ansi.yellow",
                "colors.ansi.blue",
                "colors.ansi.magenta",
                "colors.ansi.cyan",
                "colors.ansi.white",
                "colors.ansi.bright_black",
                "colors.ansi.bright_red",
                "colors.ansi.bright_green",
                "colors.ansi.bright_yellow",
                "colors.ansi.bright_blue",
                "colors.ansi.bright_magenta",
                "colors.ansi.bright_cyan",
                "colors.ansi.bright_white",
                "session",
                "session.restore",
                "keys",
                "keys.insert",
                "keys.normal",
                "keys.visual",
            ]
        );
    }

    #[test]
    fn names_are_unique_within_a_table_and_need_no_quotes() {
        let all = paths();
        let distinct: HashSet<&String> = all.iter().collect();
        assert_eq!(distinct.len(), all.len());
        for (path, _) in every_key(ROOT) {
            let name = path.last().unwrap();
            assert!(
                !name.is_empty() && name.bytes().all(|b| b.is_ascii_lowercase() || b == b'_'),
                "`{name}` is not a lower-case word"
            );
        }
    }

    #[test]
    fn every_colour_has_a_place_of_its_own() {
        let mut colors = Colors::default();
        let mut count = 0u8;
        for (_, takes) in every_key(ROOT) {
            if let Takes::Color(place) = takes {
                count += 1;
                *place(&mut colors) = Some([count, 0, 0]);
            }
        }
        // Had two keys shared a place, the second would have overwritten
        // the first and a number would be missing.
        let mut seen = vec![
            colors.foreground,
            colors.background,
            colors.cursor,
            colors.selection,
            colors.search_match,
            colors.current_match,
            colors.hint,
            colors.strip,
            colors.strip_text,
            colors.close_hover,
            colors.separator,
            colors.tab_line,
            colors.accent,
        ];
        seen.extend(colors.ansi);
        seen.sort();
        let expected: Vec<Option<Rgb>> = (1..=count).map(|number| Some([number, 0, 0])).collect();
        assert_eq!(seen, expected);
        assert_eq!(count, 29);
    }

    #[test]
    fn the_ansi_colours_are_in_the_order_of_their_numbers() {
        let mut colors = Colors::default();
        for (index, (_, takes)) in ANSI.iter().enumerate() {
            let Takes::Color(place) = takes else {
                panic!("an ANSI colour that is not a colour");
            };
            *place(&mut colors) = Some([index as u8, 1, 2]);
        }
        for (index, color) in colors.ansi.iter().enumerate() {
            assert_eq!(*color, Some([index as u8, 1, 2]));
        }
        let names: Vec<&str> = ANSI.iter().map(|(name, _)| *name).collect();
        assert_eq!(
            names[..8],
            [
                "black", "red", "green", "yellow", "blue", "magenta", "cyan", "white"
            ]
        );
        for (dark, bright) in names[..8].iter().zip(&names[8..]) {
            assert_eq!(*bright, format!("bright_{dark}"));
        }
    }

    /// Every mode a command can enter has its table of bindings. A mode
    /// added to `command` shows up here.
    #[test]
    fn every_mode_has_a_table_of_bindings() {
        let tables: Vec<Mode> = MODES
            .iter()
            .map(|(name, takes)| match takes {
                Takes::Bindings(mode) => {
                    assert_eq!(*name, mode_name(*mode));
                    assert_eq!(bindings_of(*mode), ["keys", *name]);
                    *mode
                }
                _ => panic!("`{name}` is not a table of bindings"),
            })
            .collect();
        for command in Command::ALL {
            if let Command::EnterMode(mode) = command {
                assert!(tables.contains(mode), "{mode:?} has no table");
            }
        }
        let distinct: HashSet<Mode> = tables.iter().copied().collect();
        assert_eq!(distinct.len(), tables.len());
    }

    #[test]
    fn no_command_is_called_unbind() {
        assert!(UNBIND.parse::<Command>().is_err());
    }

    #[test]
    fn what_a_key_takes_is_said_in_words() {
        let expected = |path: &str| {
            let all = every_key(ROOT);
            let (_, takes) = all.iter().find(|(key, _)| key.join(".") == path).unwrap();
            takes.expected()
        };
        assert_eq!(expected("font"), "a table");
        assert_eq!(expected("keys.normal"), "a table");
        assert_eq!(expected("font.family"), "a string");
        assert_eq!(expected("recordings.directory"), "a string");
        assert_eq!(expected("shell.args"), "an array of strings");
        assert_eq!(
            expected("hints.alphabet"),
            "a string of 2 to 64 different characters, none of them a blank"
        );
        assert_eq!(expected("font.size"), "a number from 6 to 72");
        assert_eq!(expected("window.columns"), "a whole number from 20 to 1000");
        assert_eq!(expected("window.rows"), "a whole number from 5 to 500");
        assert_eq!(expected("window.global_hotkey"), "a string");
        assert_eq!(
            expected("window.dock"),
            "one of \"none\", \"top\", \"bottom\", \"left\" or \"right\""
        );
        assert_eq!(expected("window.dock_size"), "a number from 0.1 to 1");
        assert_eq!(expected("window.opacity"), "a number from 0.1 to 1");
        assert_eq!(expected("window.always_on_top"), "true or false");
        assert_eq!(
            expected("scrollback.lines"),
            "a whole number from 0 to 100000"
        );
        assert_eq!(expected("colors.cursor"), "a colour written as \"#RRGGBB\"");
        assert_eq!(expected("colors.scheme"), "the name of a colour scheme");
        assert_eq!(
            expected("bell.mode"),
            "one of \"off\", \"visual\" or \"audible\""
        );
        assert_eq!(
            expected("cursor.shape"),
            "one of \"block\", \"beam\" or \"underline\""
        );
        assert_eq!(expected("cursor.blink"), "true or false");
        assert_eq!(expected("tabs.show_index"), "true or false");
        assert_eq!(
            expected("mouse.right_click"),
            "one of \"clipboard\", \"paste\" or \"off\""
        );
        assert_eq!(expected("mouse.word_separators"), "a string");
        assert_eq!(expected("session.restore"), "true or false");
        assert_eq!(expected("shell.profile"), "a string");
        assert_eq!(expected("shell.detect"), "true or false");
        assert_eq!(
            expected("shell.on_exit"),
            "one of \"close\", \"keep\", \"auto\" or \"reconnect\""
        );
    }

    #[test]
    fn the_profiles_are_an_array_of_tables_that_the_lists_of_keys_leave_out() {
        let (_, takes) = ROOT.iter().find(|(name, _)| *name == "profiles").unwrap();
        assert_eq!(takes.expected(), "an array of tables");
        assert!(matches!(takes, Takes::Rows(keys) if std::ptr::eq(*keys, PROFILE)));
        assert!(paths().iter().all(|path| !path.starts_with("profiles")));
    }

    #[test]
    fn the_other_kinds_of_value_are_said_in_words() {
        assert_eq!(Takes::Pairs(|_, _| {}).expected(), "a table of strings");
        assert_eq!(
            Takes::Tint(|_, _| {}).expected(),
            "a colour written as \"#RRGGBB\""
        );
        assert_eq!(Takes::Rows(&[]).expected(), "an array of tables");
        assert_eq!(
            Takes::Steps(&[]).expected(),
            "an array of tables with `expect` and `send` strings"
        );
    }

    /// Each word of a choice sets the choice it names, and no other.
    #[test]
    fn every_dock_is_set_by_its_own_name() {
        let all = every_key(ROOT);
        let (_, takes) = all
            .iter()
            .find(|(path, _)| path.join(".") == "window.dock")
            .unwrap();
        let Takes::Choice(words, set) = takes else {
            panic!("`window.dock` is not a choice");
        };
        assert_eq!(*words, Dock::NAMES);
        let mut settings = Settings::default();
        for (index, word) in words.iter().enumerate() {
            set(&mut settings, index);
            assert_eq!(settings.window.dock, Dock::ALL[index], "{word}");
        }
    }

    /// Each word of a bell mode and of a cursor shape sets the one it names.
    #[test]
    fn every_bell_mode_and_cursor_shape_is_set_by_its_own_name() {
        let all = every_key(ROOT);
        let find = |path: &str| all.iter().find(|(key, _)| key.join(".") == path).unwrap().1;
        let Takes::Choice(words, set) = find("bell.mode") else {
            panic!("`bell.mode` is not a choice");
        };
        assert_eq!(*words, BellMode::NAMES);
        let mut settings = Settings::default();
        for (index, word) in words.iter().enumerate() {
            set(&mut settings, index);
            assert_eq!(settings.bell.mode, BellMode::ALL[index], "{word}");
        }
        let Takes::Choice(words, set) = find("cursor.shape") else {
            panic!("`cursor.shape` is not a choice");
        };
        assert_eq!(*words, CursorStyle::SHAPE_NAMES);
        for (index, word) in words.iter().enumerate() {
            set(&mut settings, index);
            assert_eq!(settings.cursor.shape, CursorStyle::SHAPES[index], "{word}");
        }
    }

    #[test]
    fn every_tab_position_is_set_by_its_own_name() {
        let all = every_key(ROOT);
        let (_, takes) = all
            .iter()
            .find(|(path, _)| path.join(".") == "tabs.position")
            .unwrap();
        let Takes::Choice(words, set) = takes else {
            panic!("`tabs.position` is not a choice");
        };
        assert_eq!(*words, TabPosition::NAMES);
        let mut settings = Settings::default();
        for (index, word) in words.iter().enumerate() {
            set(&mut settings, index);
            assert_eq!(settings.tabs.position, TabPosition::ALL[index], "{word}");
        }
    }

    #[test]
    fn every_right_click_is_set_by_its_own_name() {
        let all = every_key(ROOT);
        let (_, takes) = all
            .iter()
            .find(|(path, _)| path.join(".") == "mouse.right_click")
            .unwrap();
        let Takes::Choice(words, set) = takes else {
            panic!("`mouse.right_click` is not a choice");
        };
        assert_eq!(*words, RightClick::NAMES);
        let mut settings = Settings::default();
        for (index, word) in words.iter().enumerate() {
            set(&mut settings, index);
            assert_eq!(settings.mouse.right_click, RightClick::ALL[index], "{word}");
        }
        assert_eq!(RightClick::ALL[0], RightClick::default());
    }

    /// The limits are of numbers that the settings can hold.
    #[test]
    fn every_limit_fits_the_setting_it_guards() {
        let mut settings = Settings::default();
        for (path, takes) in every_key(ROOT) {
            if let Takes::Count(limits, set) = takes {
                for limit in [*limits.start(), *limits.end()] {
                    set(&mut settings, limit);
                    let kept = match path.join(".").as_str() {
                        "window.columns" => i64::from(settings.grid.cols),
                        "window.rows" => i64::from(settings.grid.rows),
                        "scrollback.lines" => settings.scrollback as i64,
                        other => panic!("`{other}` is not checked here"),
                    };
                    assert_eq!(kept, limit, "{path:?}");
                }
            }
        }
    }
}
