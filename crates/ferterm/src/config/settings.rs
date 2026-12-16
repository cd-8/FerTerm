//! What a user can set, and what each setting is when the file does not say.

use std::ops::RangeInclusive;
use std::path::PathBuf;

use ferterm_core::{CursorShape, Size};

use super::chrome;
use super::profile::{OnExit, Profile};
use super::schemes::{self, Scheme, Sun};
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
    /// What the window is besides its size: where it is kept, how it
    /// shows and how it is brought up.
    pub window: Window,
    /// How many lines that have scrolled off the top of the screen each
    /// pane keeps. With zero, none are kept.
    pub scrollback: usize,
    /// What a pane's bell does.
    pub bell: Bell,
    /// How the cursor looks when a program has not asked for a look.
    pub cursor: CursorStyle,
    /// What is done with text that is pasted.
    pub paste: Paste,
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
    pub tabs: Tabs,
    /// What the mouse does in the panes.
    pub mouse: Mouse,
    pub colors: Colors,
    pub session: Session,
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
            window: Window::default(),
            scrollback: 10_000,
            bell: Bell::default(),
            cursor: CursorStyle::default(),
            paste: Paste::default(),
            shell: Shell::default(),
            profiles: Vec::new(),
            // The home row, then the row above it, then the row below.
            hint_alphabet: "asdfghjklqwertyuiopzxcvbnm".to_owned(),
            recordings_dir: None,
            tabs: Tabs::default(),
            mouse: Mouse::default(),
            colors: Colors::default(),
            session: Session::default(),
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
            size: 14.0,
        }
    }
}

/// What the window is, apart from the number of cells it is sized for:
/// whether it is docked to an edge of the screen like a quake console,
/// whether it stays above the others, how much of what is behind it shows
/// through, and the key that shows and hides it from anywhere.
#[derive(Clone, Debug, PartialEq)]
pub struct Window {
    /// The key press that shows and hides the window from whichever
    /// program has the keyboard, written as in the key bindings. `None`
    /// means there is none: a key that is taken from every other program
    /// is taken only when it is asked for. Whether it is notation that can
    /// be a hotkey is for the app to say.
    pub global_hotkey: Option<String>,
    /// The edge of the screen the window is placed against each time it is
    /// shown.
    pub dock: Dock,
    /// The part of the screen the docked window takes across the direction
    /// of its edge: of the height for the top and the bottom, of the width
    /// for the sides. Within [`Window::DOCK_SIZES`] in settings that were
    /// loaded.
    pub dock_size: f32,
    /// The window goes off the screen when it loses the keyboard.
    pub hide_on_focus_loss: bool,
    /// The window is kept above all others.
    pub always_on_top: bool,
    /// How much the window shows of itself and not of what is behind it:
    /// 1 all of it. Within [`Window::OPACITIES`] in settings that were
    /// loaded.
    pub opacity: f32,
}

impl Window {
    /// The parts of the screen a docked window can take.
    pub const DOCK_SIZES: RangeInclusive<f32> = 0.1..=1.0;
    /// The opacities a window can have: not so low that it cannot be found.
    pub const OPACITIES: RangeInclusive<f32> = 0.1..=1.0;
}

impl Default for Window {
    fn default() -> Self {
        Window {
            global_hotkey: None,
            dock: Dock::None,
            dock_size: 0.5,
            hide_on_focus_loss: false,
            always_on_top: false,
            opacity: 1.0,
        }
    }
}

/// Where a window is placed each time it is shown.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Dock {
    /// Nowhere in particular: where the window is, and the size it has.
    #[default]
    None,
    Top,
    Bottom,
    Left,
    Right,
}

impl Dock {
    /// Every choice, in the order of [`Dock::NAMES`].
    pub const ALL: [Dock; 5] = [Dock::None, Dock::Top, Dock::Bottom, Dock::Left, Dock::Right];

    /// What each choice is called in the config file.
    pub const NAMES: [&'static str; 5] = ["none", "top", "bottom", "left", "right"];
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

/// What the tabs of the window show, and where they are.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tabs {
    /// Whether each tab shows its number, which is where it stands among
    /// the tabs counted from one: the number that goes to it with the
    /// keys that go to a tab by its number.
    pub show_index: bool,
    /// Whether the tab under the pointer shows a button to close it.
    pub close_button: bool,
    /// Which edge of the window the tab bar is along.
    pub position: TabPosition,
}

impl Default for Tabs {
    fn default() -> Self {
        Tabs {
            show_index: true,
            close_button: true,
            position: TabPosition::default(),
        }
    }
}

/// What happens when a program in a pane rings the bell, and what is done
/// about a tab that is not shown, whichever way the bell is told.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Bell {
    /// How the bell is told in the pane that rang it.
    pub mode: BellMode,
    /// Whether the taskbar button flashes when a bell, or the activity of
    /// a tab that asked to be told of it, comes while the window does not
    /// have the keyboard.
    pub flash_taskbar: bool,
}

impl Default for Bell {
    /// Tabby's: the bell is not told in the pane, and a window that is
    /// behind others has its taskbar button flashed.
    fn default() -> Self {
        Bell {
            mode: BellMode::Off,
            flash_taskbar: true,
        }
    }
}

/// The edge of the window that its tab bar is along.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TabPosition {
    /// Along the top, where the window buttons are too.
    #[default]
    Top,
    /// Along the bottom, below the terminal, with a slim title bar along
    /// the top for the window buttons.
    Bottom,
    /// A list of tabs down the left side, with a slim title bar along the
    /// top.
    Left,
    /// A list of tabs down the right side, with a slim title bar along the
    /// top.
    Right,
}

impl TabPosition {
    /// Every choice, in the order of [`TabPosition::NAMES`].
    pub const ALL: [TabPosition; 4] = [
        TabPosition::Top,
        TabPosition::Bottom,
        TabPosition::Left,
        TabPosition::Right,
    ];

    /// What each choice is called in the config file.
    pub const NAMES: [&'static str; 4] = ["top", "bottom", "left", "right"];
}

/// What the mouse does in the panes, as Tabby does it on Windows unless the
/// file says otherwise. Whether a program that has asked for the mouse takes
/// it first is not a setting: it does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mouse {
    /// Whether a selection that the mouse has made is put on the clipboard
    /// when its button comes up.
    pub copy_on_select: bool,
    /// What a click of the right button does.
    pub right_click: RightClick,
    /// Whether a click of the middle button pastes.
    pub middle_click_paste: bool,
    /// The characters that a double click does not take into a word, besides
    /// blanks, which are never part of one.
    pub word_separators: String,
}

impl Default for Mouse {
    fn default() -> Self {
        Mouse {
            copy_on_select: true,
            right_click: RightClick::default(),
            middle_click_paste: false,
            word_separators: " ()[]{}'\"".to_owned(),
        }
    }
}

/// How the bell is told in the pane that rang it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BellMode {
    /// Not at all.
    #[default]
    Off,
    /// The pane flashes once.
    Visual,
    /// The system's default sound is played.
    Audible,
}

impl BellMode {
    /// Every choice, in the order of [`BellMode::NAMES`].
    pub const ALL: [BellMode; 3] = [BellMode::Off, BellMode::Visual, BellMode::Audible];

    /// What each choice is called in the config file.
    pub const NAMES: [&'static str; 3] = ["off", "visual", "audible"];
}

/// How the cursor of a shell is drawn when the shell does not ask for a
/// look of its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CursorStyle {
    pub shape: CursorShape,
    /// Whether the cursor blinks while the window has the keyboard.
    pub blink: bool,
}

impl CursorStyle {
    /// Every choice of shape, in the order of [`CursorStyle::SHAPE_NAMES`].
    pub const SHAPES: [CursorShape; 3] =
        [CursorShape::Block, CursorShape::Bar, CursorShape::Underline];

    /// What each shape is called in the config file: a beam is the bar that
    /// stands at the left edge of its cell.
    pub const SHAPE_NAMES: [&'static str; 3] = ["block", "beam", "underline"];
}

impl Default for CursorStyle {
    /// Tabby's: a block that blinks.
    fn default() -> Self {
        CursorStyle {
            shape: CursorShape::Block,
            blink: true,
        }
    }
}

/// What is done with text before it is pasted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Paste {
    /// Whether a paste of more than one line asks first, where the program
    /// has not asked for pastes to be marked as such: each line would be
    /// run as a command.
    pub warn_on_multiline: bool,
    /// Whether the blanks and line breaks at the end of the text are left
    /// off, so that a command that was copied with its line break does not
    /// run by itself.
    pub trim_trailing_whitespace: bool,
}

impl Default for Paste {
    /// Tabby's: both on.
    fn default() -> Self {
        Paste {
            warn_on_multiline: true,
            trim_trailing_whitespace: true,
        }
    }
}

/// What a click of the right button does in a pane.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RightClick {
    /// Copies the selection if there is one, and else pastes.
    #[default]
    Clipboard,
    /// Pastes.
    Paste,
    /// Does nothing.
    Off,
}

impl RightClick {
    /// Every choice, in the order of [`RightClick::NAMES`].
    pub const ALL: [RightClick; 3] = [RightClick::Clipboard, RightClick::Paste, RightClick::Off];

    /// What each choice is called in the config file.
    pub const NAMES: [&'static str; 3] = ["clipboard", "paste", "off"];
}

/// What is remembered of the tabs from one run of the program to the next.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Session {
    /// Whether the program opens with the tabs it was left with: in the
    /// order they were, each with its name and colour, its panes as they
    /// were divided, and what ran in each of them, in the directory it was
    /// in. The size and place of the window are kept too. Nothing of what
    /// was on a pane's screen is, and no program that ran keeps running.
    ///
    /// With this off the tabs are not written down either, so that the
    /// next start is as the first one was.
    pub restore: bool,
}

impl Default for Session {
    fn default() -> Self {
        Session { restore: true }
    }
}

/// An opaque colour: red, green and blue.
pub type Rgb = [u8; 3];

/// The colours of the terminal and of the window around it: the colour
/// scheme they come from, and the colours that the file sets in place of
/// that scheme's own.
///
/// A scheme gives the text, its background, the cursor, the selection and
/// the sixteen colours that programs ask for by number. It gives the
/// colours of the window too: those are worked out from the scheme as
/// Tabby works them out (see `chrome`), so that every scheme has a window
/// to go with it. A colour that the file sets is used in place of the
/// scheme's own, and one that it does not set is the scheme's, which is
/// why each is an `Option` here. [`Colors::resolve`] makes the colours
/// that are drawn with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Colors {
    /// The scheme the colours come from.
    pub scheme: &'static Scheme,
    /// Text that asks for no colour of its own.
    pub foreground: Option<Rgb>,
    /// What lies behind text that asks for no background of its own.
    pub background: Option<Rgb>,
    /// The cursor.
    pub cursor: Option<Rgb>,
    /// The sixteen colours that programs ask for by number: black, red,
    /// green, yellow, blue, magenta, cyan and white, then the bright
    /// variant of each in the same order.
    pub ansi: [Option<Rgb>; 16],
    /// What selected text is tinted with.
    pub selection: Option<Rgb>,
    /// What lies behind text that a search found.
    pub search_match: Option<Rgb>,
    /// The same for the one match the search is at.
    pub current_match: Option<Rgb>,
    /// What lies behind the labels of hint mode, and what the text they
    /// label is tinted with.
    pub hint: Option<Rgb>,
    /// The strip along the top of the window: what lies behind its tabs
    /// and its buttons.
    pub strip: Option<Rgb>,
    /// The titles in the strip and the icons of its buttons.
    pub strip_text: Option<Rgb>,
    /// What lies behind the close button while the pointer is on it.
    pub close_hover: Option<Rgb>,
    /// The lines between the panes of a window and between the tabs in its
    /// strip.
    pub separator: Option<Rgb>,
    /// The line along the tab that is shown.
    pub tab_line: Option<Rgb>,
    /// What marks the pane and the tab that the keyboard is in.
    pub accent: Option<Rgb>,
    /// Whether the scheme's sky is painted behind the text, for a scheme
    /// that has one (see [`Scheme::sun`]). Off, its background is its colour
    /// and nothing else, as any other scheme's is.
    pub backdrop: bool,
}

impl Default for Colors {
    /// Tabby's own scheme, with nothing set in place of its colours.
    fn default() -> Self {
        Colors::of(schemes::DEFAULT)
    }
}

impl Colors {
    /// The colours of `scheme` as they are, with none of them set by the
    /// file.
    pub fn of(scheme: &'static Scheme) -> Colors {
        Colors {
            scheme,
            foreground: None,
            background: None,
            cursor: None,
            ansi: [None; 16],
            selection: None,
            search_match: None,
            current_match: None,
            hint: None,
            strip: None,
            strip_text: None,
            close_hover: None,
            separator: None,
            tab_line: None,
            accent: None,
            backdrop: true,
        }
    }

    /// These colours with `scheme` in place of the scheme they have, and
    /// the colours the file sets as they are.
    pub fn with_scheme(&self, scheme: &'static Scheme) -> Colors {
        Colors {
            scheme,
            ..self.clone()
        }
    }

    /// Every colour that is drawn with: what the file sets, and for each
    /// colour it does not set, the scheme's own, or what the scheme's
    /// colours make of it.
    ///
    /// What follows from the text, its background and the sixteen colours
    /// follows from them as the file has set them. A file that gives
    /// another background gets a strip, lines between panes and a
    /// selection that go with that background. A scheme that has colours
    /// of its own for the window keeps them whatever the file sets: they
    /// are as much the scheme's as its text is. So does its sky, which is
    /// painted over whatever background is set, unless the file says that
    /// there is to be none.
    pub fn resolve(&self) -> Resolved {
        let scheme = self.scheme;
        let foreground = self.foreground.unwrap_or(scheme.foreground);
        let background = self.background.unwrap_or(scheme.background);
        let ansi: [Rgb; 16] =
            std::array::from_fn(|index| self.ansi[index].unwrap_or(scheme.ansi[index]));
        let chrome = scheme
            .window
            .unwrap_or_else(|| chrome::derive(foreground, background, &ansi));
        Resolved {
            foreground,
            background,
            cursor: self.cursor.unwrap_or(scheme.cursor),
            ansi,
            selection: self.selection.unwrap_or_else(|| {
                chrome::selection_tint(scheme.selection, foreground, background)
            }),
            search_match: self.search_match.unwrap_or(chrome.search_match),
            current_match: self.current_match.unwrap_or(chrome.current_match),
            hint: self.hint.unwrap_or(chrome.hint),
            strip: self.strip.unwrap_or(chrome.strip),
            strip_text: self.strip_text.unwrap_or(chrome.strip_text),
            close_hover: self.close_hover.unwrap_or(chrome.close_hover),
            separator: self.separator.unwrap_or(chrome.separator),
            tab_line: self.tab_line.unwrap_or(chrome.tab_line),
            accent: self.accent.unwrap_or(chrome.accent),
            sun: scheme.sun.filter(|_| self.backdrop),
        }
    }
}

/// Every colour that is drawn with, each as red, green and blue: those of
/// [`Colors`] with none left unset. See there for what each is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Resolved {
    pub foreground: Rgb,
    pub background: Rgb,
    pub cursor: Rgb,
    pub ansi: [Rgb; 16],
    pub selection: Rgb,
    pub search_match: Rgb,
    pub current_match: Rgb,
    pub hint: Rgb,
    pub strip: Rgb,
    pub strip_text: Rgb,
    pub close_hover: Rgb,
    pub separator: Rgb,
    pub tab_line: Rgb,
    pub accent: Rgb,
    /// The sun of the sky painted behind the text, if there is one.
    pub sun: Option<Sun>,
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
    use std::collections::HashSet;

    /// What the program does before it has read a config file. An empty or
    /// missing file has to leave all of it as it was.
    #[test]
    fn the_defaults_are_the_program_without_a_config_file() {
        let settings = Settings::default();
        assert_eq!(settings.font.family, None);
        assert_eq!(settings.font.file, None);
        // Tabby's.
        assert_eq!(settings.font.size, 14.0);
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

        // Tabby's own scheme, and not a colour set in place of it.
        let colors = settings.colors;
        assert_eq!(colors.scheme.name, "Tabby Default");
        assert_eq!(colors, Colors::of(schemes::DEFAULT));
        let all = [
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
        assert_eq!(all, [None; 13]);
        assert_eq!(colors.ansi, [None; 16]);
        assert!(colors.backdrop);
    }

    #[test]
    fn the_colours_with_nothing_set_are_those_of_tabbys_scheme_and_its_window() {
        let colors = Colors::default().resolve();
        assert_eq!(colors.foreground, [0xCA, 0xCA, 0xCA]);
        assert_eq!(colors.background, [0x17, 0x17, 0x17]);
        assert_eq!(colors.cursor, [0xBB, 0xBB, 0xBB]);
        assert_eq!(colors.ansi, schemes::DEFAULT.ansi);
        assert_eq!(colors.ansi[4], [0x5D, 0xA9, 0xF6]);
        // What follows from the scheme, as Tabby has it.
        assert_eq!(colors.strip, [0x0D, 0x0D, 0x0D]);
        assert_eq!(colors.strip_text, [0x7A, 0x7A, 0x7A]);
        assert_eq!(colors.tab_line, [0x65, 0x65, 0x65]);
        assert_eq!(colors.accent, colors.ansi[4]);
        assert_eq!(colors.selection, [0x8F, 0x8F, 0x8F]);
        // A published scheme has no sky.
        assert_eq!(colors.sun, None);
    }

    #[test]
    fn a_colour_that_is_set_takes_the_place_of_the_schemes_and_the_others_stay() {
        let plain = Colors::default().resolve();
        let mut colors = Colors {
            cursor: Some([1, 2, 3]),
            strip: Some([7, 8, 9]),
            ..Colors::default()
        };
        colors.ansi[4] = Some([4, 5, 6]);
        let set = colors.resolve();
        assert_eq!(set.cursor, [1, 2, 3]);
        assert_eq!(set.ansi[4], [4, 5, 6]);
        assert_eq!(set.strip, [7, 8, 9]);
        // The accent follows ANSI blue as the scheme has it worked out, and
        // so is the blue that is set.
        assert_eq!(set.accent, [4, 5, 6]);
        assert_eq!(set.foreground, plain.foreground);
        assert_eq!(set.ansi[3], plain.ansi[3]);
        assert_eq!(set.strip_text, plain.strip_text);
    }

    #[test]
    fn the_window_follows_a_background_that_is_set() {
        let mut colors = Colors {
            background: Some([0x20, 0x30, 0x50]),
            ..Colors::default()
        };
        let set = colors.resolve();
        let plain = Colors::default().resolve();
        assert_eq!(set.background, [0x20, 0x30, 0x50]);
        assert_ne!(set.strip, plain.strip);
        assert_ne!(set.separator, plain.separator);
        // And a colour that is set for those is still what is used.
        colors.strip = Some(plain.strip);
        assert_eq!(colors.resolve().strip, plain.strip);
    }

    #[test]
    fn another_scheme_keeps_what_the_file_sets() {
        let nord = schemes::find("nord").unwrap();
        let colors = Colors {
            cursor: Some([9, 9, 9]),
            ..Colors::default()
        };
        let in_nord = colors.with_scheme(nord);
        assert_eq!(in_nord.scheme.name, "Nord");
        assert_eq!(in_nord.cursor, Some([9, 9, 9]));
        let resolved = in_nord.resolve();
        assert_eq!(resolved.cursor, [9, 9, 9]);
        assert_eq!(resolved.background, nord.background);
        assert_eq!(resolved.ansi, nord.ansi);
        assert_eq!(Colors::of(nord).resolve().cursor, nord.cursor);
    }

    #[test]
    fn a_scheme_with_a_window_of_its_own_is_shown_in_it() {
        let solar = schemes::find("solar").unwrap();
        let own = solar.window.unwrap();
        let resolved = Colors::of(solar).resolve();
        assert_eq!(resolved.strip, own.strip);
        assert_eq!(resolved.tab_line, own.tab_line);
        assert_eq!(resolved.accent, own.accent);
        assert_eq!(resolved.hint, own.hint);
        // Its accent is its own and not its blue, as a worked-out one is.
        assert_ne!(resolved.accent, solar.ansi[4]);
        // Another background leaves the window as the scheme has it, and a
        // colour that the file sets still takes the place of its own.
        let colors = Colors {
            background: Some([0x20, 0x30, 0x50]),
            accent: Some([1, 2, 3]),
            ..Colors::of(solar)
        };
        let set = colors.resolve();
        assert_eq!(set.strip, own.strip);
        assert_eq!(set.accent, [1, 2, 3]);
    }

    #[test]
    fn a_scheme_with_a_sky_has_it_behind_any_background_unless_the_file_says_no() {
        let solar = schemes::find("solar").unwrap();
        assert!(solar.sun.is_some());
        assert_eq!(Colors::of(solar).resolve().sun, solar.sun);
        let another_background = Colors {
            background: Some([0x20, 0x30, 0x50]),
            ..Colors::of(solar)
        };
        assert_eq!(another_background.resolve().sun, solar.sun);
        let without = Colors {
            backdrop: false,
            ..Colors::of(solar)
        };
        let resolved = without.resolve();
        assert_eq!(resolved.sun, None);
        // Everything else is as it was.
        assert_eq!(
            Resolved {
                sun: solar.sun,
                ..resolved
            },
            Colors::of(solar).resolve()
        );
        // And the setting stays with another scheme.
        assert!(!without.with_scheme(schemes::DEFAULT).backdrop);
    }

    /// A window that is not asked to be anything else is the plain window
    /// it was before these settings: nothing is taken from other programs,
    /// and nothing is kept above them or let through.
    #[test]
    fn the_default_window_is_a_plain_one() {
        let window = Settings::default().window;
        assert_eq!(window.global_hotkey, None);
        assert_eq!(window.dock, Dock::None);
        assert_eq!(window.dock_size, 0.5);
        assert!(!window.hide_on_focus_loss);
        assert!(!window.always_on_top);
        assert_eq!(window.opacity, 1.0);
        assert!(Window::DOCK_SIZES.contains(&window.dock_size));
        assert!(Window::OPACITIES.contains(&window.opacity));
    }

    /// What Tabby does on Windows, which is what the mouse does without a
    /// config file.
    #[test]
    fn the_default_mouse_is_tabbys_on_windows() {
        let mouse = Settings::default().mouse;
        assert!(mouse.copy_on_select);
        assert_eq!(mouse.right_click, RightClick::Clipboard);
        assert!(!mouse.middle_click_paste);
        assert_eq!(mouse.word_separators, " ()[]{}'\"");
    }

    #[test]
    fn the_tab_bar_is_along_the_top_unless_it_is_told_otherwise() {
        assert_eq!(Settings::default().tabs.position, TabPosition::Top);
        let names: HashSet<&str> = TabPosition::NAMES.into_iter().collect();
        assert_eq!(names.len(), TabPosition::ALL.len());
        assert_eq!(TabPosition::NAMES[0], "top");
        assert_eq!(TabPosition::ALL[0], TabPosition::default());
    }

    #[test]
    fn every_dock_has_a_name_of_its_own() {
        let names: HashSet<&str> = Dock::NAMES.into_iter().collect();
        assert_eq!(names.len(), Dock::ALL.len());
        assert_eq!(Dock::NAMES[0], "none");
        assert_eq!(Dock::ALL[0], Dock::default());
    }

    /// Tabby's defaults: no bell in the pane but the taskbar flashed, a
    /// blinking block, and a paste that is trimmed and warned about.
    #[test]
    fn the_signals_are_tabbys_by_default() {
        let settings = Settings::default();
        assert_eq!(settings.bell.mode, BellMode::Off);
        assert!(settings.bell.flash_taskbar);
        assert_eq!(settings.cursor.shape, CursorShape::Block);
        assert!(settings.cursor.blink);
        assert!(settings.paste.warn_on_multiline);
        assert!(settings.paste.trim_trailing_whitespace);
    }

    #[test]
    fn every_bell_mode_and_cursor_shape_has_a_name_of_its_own() {
        let bells: HashSet<&str> = BellMode::NAMES.into_iter().collect();
        assert_eq!(bells.len(), BellMode::ALL.len());
        assert_eq!(BellMode::ALL[0], BellMode::default());
        assert_eq!(BellMode::NAMES, ["off", "visual", "audible"]);

        let shapes: HashSet<&str> = CursorStyle::SHAPE_NAMES.into_iter().collect();
        assert_eq!(shapes.len(), CursorStyle::SHAPES.len());
        let distinct: HashSet<CursorShape> = CursorStyle::SHAPES.into_iter().collect();
        assert_eq!(distinct.len(), CursorStyle::SHAPES.len());
        assert_eq!(CursorStyle::SHAPES[0], CursorStyle::default().shape);
        // A beam is the core's bar.
        let beam = CursorStyle::SHAPE_NAMES
            .iter()
            .position(|name| *name == "beam");
        assert_eq!(
            beam.map(|place| CursorStyle::SHAPES[place]),
            Some(CursorShape::Bar)
        );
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

        after.colors.ansi[4] = Some([0, 0, 0xFF]);
        after.keys.push(Binding {
            mode: Mode::Normal,
            keys: "g t".to_owned(),
            command: None,
            line: Some(3),
        });
        assert_ne!(before, after);
        assert_eq!(before.font, after.font);
        assert_eq!(before.grid, after.grid);
        assert_eq!(before.window, after.window);
        assert_eq!(before.scrollback, after.scrollback);
        assert_eq!(before.bell, after.bell);
        assert_eq!(before.cursor, after.cursor);
        assert_eq!(before.paste, after.paste);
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
