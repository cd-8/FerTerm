//! What a user can set, and what each setting is when the file does not say.

use std::ops::RangeInclusive;
use std::path::PathBuf;

use ferterm_core::Size;

use super::profile::{OnExit, Profile};
use crate::command::{Command, Mode};

/// Everything a user can set.
///
/// [`Settings::default`] is the program with no config file at all: a file
/// only ever changes the settings it names.
///
/// The settings are plain values, cheap to compare. After the file has
/// changed, comparing a part with the same part of the earlier settings
/// tells whether that part has to be applied again.
#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub font: Font,
    /// The grid a new window is sized for, in cells.
    pub grid: Size,
    /// How many lines that have scrolled off the top of the screen each
    /// pane keeps. With zero, none are kept.
    pub scrollback: usize,
    pub shell: Shell,
    /// The profiles that a tab can be opened with, in the order the file
    /// has them. No two have the same name, ignoring case.
    pub profiles: Vec<Profile>,
    /// The keys that the labels of hint mode are made of, the ones to use
    /// first coming first. In settings that were loaded, at least two of
    /// its characters are different ones that show.
    pub hint_alphabet: String,
    /// The folder that recordings are written to and listed from. `None`
    /// means the platform's place for them, which [`default_recordings_dir`]
    /// tells.
    ///
    /// [`default_recordings_dir`]: super::default_recordings_dir
    pub recordings_dir: Option<PathBuf>,
    pub colors: Colors,
    /// The changes to the built-in key bindings, in the order to make them:
    /// every removal comes before any binding, so that a prefix freed by
    /// the removals can be bound. Within that they are in the order of the
    /// file, those of one mode together.
    pub keys: Vec<Binding>,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            font: Font::default(),
            grid: Size::new(100, 30),
            scrollback: 10_000,
            shell: Shell::default(),
            profiles: Vec::new(),
            // The home row, then the row above it, then the row below.
            hint_alphabet: "asdfghjklqwertyuiopzxcvbnm".to_owned(),
            recordings_dir: None,
            colors: Colors::default(),
            keys: Vec::new(),
        }
    }
}

/// The font the text is drawn in.
///
/// The font is found by trying, in order, the file, the family, and the
/// platform's usual monospace family.
#[derive(Clone, Debug, PartialEq)]
pub struct Font {
    /// The name of a family to look for among the installed fonts. `None`
    /// means the platform's usual monospace family.
    pub family: Option<String>,
    /// A font file to draw with in place of an installed family.
    pub file: Option<PathBuf>,
    /// The size a window starts with and `reset_font_size` returns to, in
    /// pixels per em on a display at 100% scale. Within [`Font::SIZES`] in
    /// settings that were loaded.
    pub size: f32,
}

impl Font {
    /// The sizes text can have, in the unit of [`Font::size`].
    pub const SIZES: RangeInclusive<f32> = 6.0..=72.0;
}

impl Default for Font {
    fn default() -> Self {
        Font {
            family: None,
            file: None,
            size: 16.0,
        }
    }
}

/// What runs in a pane that was not opened with a profile of its own.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shell {
    /// The executable: a path, or a file name to search for the way the
    /// platform does. `None` means the platform's default shell, which is
    /// for the app to look up.
    pub program: Option<String>,
    /// The arguments passed to the program, one each. They are for the
    /// platform's default shell too when no program is named.
    pub args: Vec<String>,
    /// The name of the profile that new tabs are opened with. `None` means
    /// `program` and `args`, or the platform's default shell where there is
    /// no program. Whether there is a profile of that name is for the app
    /// to find out and say.
    pub profile: Option<String>,
    /// Whether the shells that the machine has are listed with the
    /// profiles, and can be named as `profile`.
    pub detect: bool,
    /// What becomes of a pane when its program has ended, for every
    /// profile that does not say.
    pub on_exit: OnExit,
}

impl Default for Shell {
    fn default() -> Self {
        Shell {
            program: None,
            args: Vec::new(),
            profile: None,
            detect: true,
            on_exit: OnExit::default(),
        }
    }
}

/// An opaque colour: red, green and blue.
pub type Rgb = [u8; 3];

/// The colours of the terminal and of the window around it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Colors {
    /// Text that asks for no colour of its own.
    pub foreground: Rgb,
    /// What lies behind text that asks for no background of its own.
    pub background: Rgb,
    /// The cursor.
    pub cursor: Rgb,
    /// The sixteen colours that programs ask for by number: black, red,
    /// green, yellow, blue, magenta, cyan and white, then the bright
    /// variant of each in the same order.
    pub ansi: [Rgb; 16],
    /// What selected text is tinted with.
    pub selection: Rgb,
    /// What lies behind text that a search found.
    pub search_match: Rgb,
    /// The same for the one match the search is at.
    pub current_match: Rgb,
    /// What lies behind the labels of hint mode, and what the text they
    /// label is tinted with.
    pub hint: Rgb,
    /// The strip along the top of the window: what lies behind its tabs
    /// and its buttons.
    pub strip: Rgb,
    /// The titles in the strip and the icons of its buttons.
    pub strip_text: Rgb,
    /// What lies behind the close button while the pointer is on it.
    pub close_hover: Rgb,
    /// The lines between the panes of a window and between the tabs in its
    /// strip.
    pub separator: Rgb,
    /// What marks the pane and the tab that the keyboard is in.
    pub accent: Rgb,
}

impl Default for Colors {
    /// A dark theme: light grey text on near-black.
    fn default() -> Self {
        Colors {
            foreground: [0xCC, 0xCC, 0xCC],
            background: [0x0C, 0x0C, 0x0C],
            cursor: [0xFF, 0xFF, 0xFF],
            ansi: [
                [0x0C, 0x0C, 0x0C],
                [0xC5, 0x0F, 0x1F],
                [0x13, 0xA1, 0x0E],
                [0xC1, 0x9C, 0x00],
                [0x00, 0x37, 0xDA],
                [0x88, 0x17, 0x98],
                [0x3A, 0x96, 0xDD],
                [0xCC, 0xCC, 0xCC],
                [0x76, 0x76, 0x76],
                [0xE7, 0x48, 0x56],
                [0x16, 0xC6, 0x0C],
                [0xF9, 0xF1, 0xA5],
                [0x3B, 0x78, 0xFF],
                [0xB4, 0x00, 0x9E],
                [0x61, 0xD6, 0xD6],
                [0xF2, 0xF2, 0xF2],
            ],
            selection: [0x2C, 0x54, 0xA4],
            search_match: [0xC1, 0x9C, 0x00],
            current_match: [0xFF, 0x9E, 0x3B],
            hint: [0xE8, 0x79, 0xC5],
            strip: [0x1A, 0x1A, 0x1A],
            strip_text: [0xA6, 0xA6, 0xA6],
            close_hover: [0xC4, 0x2B, 0x1C],
            separator: [0x3A, 0x3A, 0x3A],
            accent: [0x4C, 0x9A, 0xE8],
        }
    }
}

/// One change to the built-in key bindings.
///
/// Two of them are equal when they change a keymap in the same way. The
/// line one was written on does not count, so that a file whose bindings
/// have only moved gives equal settings.
#[derive(Clone, Debug)]
pub struct Binding {
    /// The mode the change is made in.
    pub mode: Mode,
    /// The key sequence, as the file has it: `g g`, `ctrl+x c`. Whether it
    /// is valid key notation is for the keymap that takes it to say.
    pub keys: String,
    /// The command the keys are to run, replacing the one they run now if
    /// there is one. `None` unbinds the keys.
    pub command: Option<Command>,
    /// The line of the file the binding is on, counted from one, for a
    /// warning about it. `None` for a binding that no file holds.
    pub line: Option<usize>,
}

impl PartialEq for Binding {
    fn eq(&self, other: &Binding) -> bool {
        (self.mode, &self.keys, self.command) == (other.mode, &other.keys, other.command)
    }
}

impl Eq for Binding {}

#[cfg(test)]
mod tests {
    use super::*;

    /// What the program did before it read a config file. An empty or
    /// missing file has to leave all of it as it was.
    #[test]
    fn the_defaults_are_the_program_without_a_config_file() {
        let settings = Settings::default();
        assert_eq!(settings.font.family, None);
        assert_eq!(settings.font.file, None);
        assert_eq!(settings.font.size, 16.0);
        assert_eq!(settings.grid, Size::new(100, 30));
        assert_eq!(settings.scrollback, 10_000);
        assert_eq!(settings.shell.program, None);
        assert!(settings.shell.args.is_empty());
        assert_eq!(settings.shell.profile, None);
        assert!(settings.shell.detect);
        assert_eq!(settings.shell.on_exit, OnExit::Auto);
        assert!(settings.profiles.is_empty());
        assert_eq!(settings.hint_alphabet, "asdfghjklqwertyuiopzxcvbnm");
        assert_eq!(settings.recordings_dir, None);
        assert!(settings.keys.is_empty());

        let colors = settings.colors;
        assert_eq!(colors.foreground, [0xCC, 0xCC, 0xCC]);
        assert_eq!(colors.background, [0x0C, 0x0C, 0x0C]);
        assert_eq!(colors.cursor, [0xFF, 0xFF, 0xFF]);
        let ansi = [
            0x0C0C0C, 0xC50F1F, 0x13A10E, 0xC19C00, 0x0037DA, 0x881798, 0x3A96DD, 0xCCCCCC,
            0x767676, 0xE74856, 0x16C60C, 0xF9F1A5, 0x3B78FF, 0xB4009E, 0x61D6D6, 0xF2F2F2,
        ];
        for (index, rgb) in ansi.into_iter().enumerate() {
            let [_, red, green, blue] = u32::to_be_bytes(rgb);
            assert_eq!(colors.ansi[index], [red, green, blue], "colour {index}");
        }
        assert_eq!(colors.selection, [0x2C, 0x54, 0xA4]);
        assert_eq!(colors.search_match, [0xC1, 0x9C, 0x00]);
        assert_eq!(colors.current_match, [0xFF, 0x9E, 0x3B]);
        assert_eq!(colors.hint, [0xE8, 0x79, 0xC5]);
        assert_eq!(colors.strip, [0x1A, 0x1A, 0x1A]);
        assert_eq!(colors.strip_text, [0xA6, 0xA6, 0xA6]);
        assert_eq!(colors.close_hover, [0xC4, 0x2B, 0x1C]);
        assert_eq!(colors.separator, [0x3A, 0x3A, 0x3A]);
        assert_eq!(colors.accent, [0x4C, 0x9A, 0xE8]);
    }

    #[test]
    fn the_default_font_size_is_one_text_can_have() {
        assert!(Font::SIZES.contains(&Font::default().size));
    }

    #[test]
    fn settings_tell_which_part_changed() {
        let before = Settings::default();
        let mut after = before.clone();
        assert_eq!(before, after);

        after.colors.ansi[4] = [0, 0, 0xFF];
        after.keys.push(Binding {
            mode: Mode::Normal,
            keys: "g t".to_owned(),
            command: None,
            line: Some(3),
        });
        assert_ne!(before, after);
        assert_eq!(before.font, after.font);
        assert_eq!(before.grid, after.grid);
        assert_eq!(before.scrollback, after.scrollback);
        assert_eq!(before.shell, after.shell);
        assert_eq!(before.profiles, after.profiles);
        assert_eq!(before.hint_alphabet, after.hint_alphabet);
        assert_eq!(before.recordings_dir, after.recordings_dir);
        assert_ne!(before.colors, after.colors);
        assert_ne!(before.keys, after.keys);
    }

    #[test]
    fn a_binding_is_the_same_binding_on_another_line() {
        let binding = |keys: &str, command, line| Binding {
            mode: Mode::Normal,
            keys: keys.to_owned(),
            command,
            line,
        };
        let quit = Some(Command::Quit);
        let written = binding("Z Z", quit, Some(3));
        assert_eq!(written, binding("Z Z", quit, Some(40)));
        assert_eq!(written, binding("Z Z", quit, None));
        assert_ne!(written, binding("Z Q", quit, Some(3)));
        assert_ne!(written, binding("Z Z", None, Some(3)));
        let elsewhere = Binding {
            mode: Mode::Visual,
            ..written.clone()
        };
        assert_ne!(written, elsewhere);
    }
}
