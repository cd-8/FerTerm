//! The built-in key bindings.
//!
//! The table below is the whole key model. Each row is a binding as a user
//! would write it in the config file: keys in the notation of `KeyPress`, and
//! the name of a command.

use super::keymap::Keymap;
use crate::command::{Command, Mode};

// The modes a row of the table applies to.
const INSERT: &[Mode] = &[Mode::Insert];
const NORMAL: &[Mode] = &[Mode::Normal];
const VISUAL: &[Mode] = &[Mode::Visual];
/// The modes with a cursor on the screen. They share moving, scrolling and
/// yanking.
const CURSOR: &[Mode] = &[Mode::Normal, Mode::Visual];
const ANY: &[Mode] = &[Mode::Insert, Mode::Normal, Mode::Visual];

/// Modes, keys, command name.
#[rustfmt::skip]
const BINDINGS: &[(&[Mode], &str, &str)] = &[
    // Insert mode leaves the keyboard to the shell. It takes only chords that
    // no terminal program expects to receive, so in particular not `esc`,
    // and some that programs do have a use for, further down: the keys that
    // go from pane to pane and the two that open and close a tab.
    (INSERT, "ctrl+shift+space", "enter_normal"),
    (INSERT, "ctrl+shift+c",     "copy"),
    (INSERT, "ctrl+shift+v",     "paste"),
    // The chord that Windows had for it long before the other, and that
    // other terminals take too.
    (INSERT, "shift+insert",     "paste"),
    // Hints: the `f` that they have in normal mode, and `o` for opening.
    (INSERT, "ctrl+shift+f",     "hint_copy"),
    (INSERT, "ctrl+shift+o",     "hint_open"),
    // A recording is started with a shell in front of one, about to do what
    // is to be recorded there.
    (INSERT, "ctrl+shift+r",     "toggle_recording"),

    (ANY,    "ctrl+=",           "increase_font_size"),
    // Tabby's other key for it: the equals sign with Shift is the plus on
    // most keyboards, and `ctrl++` is also the key on those that have a
    // plus of their own.
    (ANY,    "ctrl++",           "increase_font_size"),
    (ANY,    "ctrl+-",           "decrease_font_size"),
    (ANY,    "ctrl+0",           "reset_font_size"),
    // The way to every other command, so it is the same keys everywhere.
    (ANY,    "ctrl+shift+p",     "command_palette"),

    // The view moved through what has scrolled off, without leaving insert
    // mode, on the keys that Windows Terminal and Tabby have for it: by a
    // page and to either end. Typing brings the view back to the live
    // screen. Normal mode has its own keys for scrolling, which move its
    // cursor along. Without Shift or with Control alone these keys are the
    // shell's, which uses them to move through a line and its history. The
    // arrows with Control and Shift, which scroll by a line in those
    // terminals, split a pane here.
    (INSERT, "shift+pageup",     "scroll_page_up"),
    (INSERT, "shift+pagedown",   "scroll_page_down"),
    (INSERT, "ctrl+shift+home",  "scroll_to_top"),
    (INSERT, "ctrl+shift+end",   "scroll_to_bottom"),
    // All of the text of the pane selected, on Tabby's chord, from wherever
    // the keyboard is: from insert mode that is normal mode, by lines. The
    // chord that copies it is the one of insert mode, which a selection is
    // for, so it is bound in visual mode as well.
    (ANY,    "ctrl+shift+a",     "select_all"),
    (VISUAL, "ctrl+shift+c",     "copy"),

    // Panes, from whatever mode the keyboard is in: a new one on the side
    // that vim's `h`, `j`, `k` and `l` lead to, or that the arrow points
    // to. A shell selects a word with the arrows to the sides; a pane at
    // one press is worth them, and a user who thinks otherwise unbinds them.
    (ANY,    "ctrl+shift+h",     "split_left"),
    (ANY,    "ctrl+shift+j",     "split_down"),
    (ANY,    "ctrl+shift+k",     "split_up"),
    (ANY,    "ctrl+shift+l",     "split_right"),
    (ANY,    "ctrl+shift+left",  "split_left"),
    (ANY,    "ctrl+shift+down",  "split_down"),
    (ANY,    "ctrl+shift+up",    "split_up"),
    (ANY,    "ctrl+shift+right", "split_right"),
    // And the focus to the pane on that side, by the letter or the arrow.
    // A program in the shell may have a use for these eight: going from
    // pane to pane is worth them, and a user who thinks otherwise unbinds
    // them.
    (ANY,    "alt+h",            "focus_pane_left"),
    (ANY,    "alt+j",            "focus_pane_down"),
    (ANY,    "alt+k",            "focus_pane_up"),
    (ANY,    "alt+l",            "focus_pane_right"),
    (ANY,    "alt+left",         "focus_pane_left"),
    (ANY,    "alt+down",         "focus_pane_down"),
    (ANY,    "alt+up",           "focus_pane_up"),
    (ANY,    "alt+right",        "focus_pane_right"),
    // And the next and the previous in reading order, on the brackets that
    // point that way. On a keyboard where these need AltGr, which is
    // typing, they are for the user to bind otherwise.
    (ANY,    "alt+]",            "focus_next_pane"),
    (ANY,    "alt+[",            "focus_previous_pane"),
    // The line of the pane on that side moved, with the Shift that the
    // splits have. Zoom on Enter, as the pane is made as large as it gets.
    // Typing in all of them at once is on the `i` of input.
    (ANY,    "alt+shift+h",      "resize_pane_left"),
    (ANY,    "alt+shift+j",      "resize_pane_down"),
    (ANY,    "alt+shift+k",      "resize_pane_up"),
    (ANY,    "alt+shift+l",      "resize_pane_right"),
    (ANY,    "ctrl+shift+enter", "toggle_pane_zoom"),
    (ANY,    "ctrl+shift+i",     "toggle_broadcast"),
    // And in the panes of every tab, on the same letter with Ctrl and Alt
    // besides, which is where Tabby has it. Where a layout has a character
    // for AltGr and the letter, as Windows reports AltGr as Ctrl and Alt,
    // that character is typed and these chords do not fire.
    (ANY,    "ctrl+alt+shift+i", "toggle_broadcast_all"),

    // Tabs, on the chords that a browser has for them. A shell has a use
    // for both, and more often than for the four above: where a line is
    // typed they swap two characters and delete the word before the cursor.
    // A tab at one press is worth them, and they are unbound the same way.
    (ANY,    "ctrl+t",           "new_tab"),
    (ANY,    "ctrl+w",           "close_tab"),
    // A tab with a profile of the user's choice, on the chord that the
    // other terminals with profiles have for it, and on the one beside it
    // that some of them have; a tab like the one in front, on the letter
    // of "duplicate".
    (ANY,    "ctrl+shift+t",     "choose_profile"),
    (ANY,    "ctrl+shift+e",     "choose_profile"),
    (ANY,    "ctrl+shift+d",     "duplicate_tab"),
    // Another profile in the pane that is there, on the chord that Tabby
    // has for it, with the same layouts that make it do nothing as above.
    (ANY,    "ctrl+alt+t",       "switch_profile"),
    // The tab that was closed is brought back on the chord of undo, with
    // the Shift that the chords of tabs have.
    (ANY,    "ctrl+shift+z",     "reopen_closed_tab"),
    // A pane is closed on the same letter, with the Shift of the chords
    // that make one.
    (ANY,    "ctrl+shift+w",     "close_pane"),
    // From tab to tab with the chords of a browser, which take Tab in
    // both directions; a tab is moved along the row by the page keys that
    // it moves a tab with, and gone to by its place on Alt and the digit,
    // with 0 for the tenth. Programs that read these in a shell are few,
    // and a user who has one unbinds the keys.
    (ANY,    "ctrl+tab",             "next_tab"),
    (ANY,    "ctrl+shift+tab",       "previous_tab"),
    (ANY,    "ctrl+shift+pageup",    "move_tab_left"),
    (ANY,    "ctrl+shift+pagedown",  "move_tab_right"),
    (ANY,    "alt+1",            "go_to_tab_1"),
    (ANY,    "alt+2",            "go_to_tab_2"),
    (ANY,    "alt+3",            "go_to_tab_3"),
    (ANY,    "alt+4",            "go_to_tab_4"),
    (ANY,    "alt+5",            "go_to_tab_5"),
    (ANY,    "alt+6",            "go_to_tab_6"),
    (ANY,    "alt+7",            "go_to_tab_7"),
    (ANY,    "alt+8",            "go_to_tab_8"),
    (ANY,    "alt+9",            "go_to_tab_9"),
    (ANY,    "alt+0",            "go_to_tab_10"),

    // The window, from every mode: full screen on the key that the other
    // programs of the system have for it, and a window of its own on the
    // chord that a browser has for one. Keeping the window above the others
    // has no keys: it is wanted once, and the palette has it.
    (ANY,    "f11",              "toggle_fullscreen"),
    (ANY,    "ctrl+shift+n",     "new_window"),
    // The git panel, on the first letter of what it shows.
    (ANY,    "ctrl+shift+g",     "toggle_git_panel"),
    // The settings, on the chord that editors and browsers have for them.
    // A comma is nothing to a shell, so the keys take nothing from it.
    (ANY,    "ctrl+,",           "open_settings"),

    // Modes.
    (NORMAL, "i",                "enter_insert"),
    (NORMAL, "a",                "enter_insert"),
    (NORMAL, "v",                "enter_visual"),
    (NORMAL, "V",                "enter_visual_line"),
    (NORMAL, "esc",              "cancel"),
    (VISUAL, "v",                "enter_normal"),
    (VISUAL, "esc",              "enter_normal"),

    // Moving the cursor.
    (CURSOR, "h",                "move_left"),
    (CURSOR, "j",                "move_down"),
    (CURSOR, "k",                "move_up"),
    (CURSOR, "l",                "move_right"),
    (CURSOR, "left",             "move_left"),
    (CURSOR, "down",             "move_down"),
    (CURSOR, "up",               "move_up"),
    (CURSOR, "right",            "move_right"),
    (CURSOR, "w",                "move_word_forward"),
    (CURSOR, "b",                "move_word_backward"),
    (CURSOR, "e",                "move_word_end"),
    (CURSOR, "0",                "move_line_start"),
    (CURSOR, "$",                "move_line_end"),
    (CURSOR, "home",             "move_line_start"),
    (CURSOR, "end",              "move_line_end"),
    (CURSOR, "g g",              "move_top"),
    (CURSOR, "G",                "move_bottom"),

    // Scrolling.
    (CURSOR, "ctrl+y",           "scroll_line_up"),
    (CURSOR, "ctrl+e",           "scroll_line_down"),
    (CURSOR, "ctrl+u",           "scroll_half_page_up"),
    (CURSOR, "ctrl+d",           "scroll_half_page_down"),
    (CURSOR, "ctrl+b",           "scroll_page_up"),
    (CURSOR, "ctrl+f",           "scroll_page_down"),
    (CURSOR, "pageup",           "scroll_page_up"),
    (CURSOR, "pagedown",         "scroll_page_down"),

    // Clipboard.
    (CURSOR, "y",                "yank"),
    (NORMAL, "p",                "paste"),

    // Search.
    (NORMAL, "/",                "search_forward"),
    (NORMAL, "?",                "search_backward"),
    (NORMAL, "n",                "search_next"),
    (NORMAL, "N",                "search_previous"),

    // Hints, as Vimium has them for links: `f` for the usual thing to do
    // with one and `F` for the other.
    (NORMAL, "f",                "hint_copy"),
    (NORMAL, "F",                "hint_open"),

    // Recording and replaying, on the letter they share. Recording makes a
    // file, so it is the one that takes Shift, which is also the letter of
    // its chord in insert mode. Each is one key and no new prefix: keys of
    // two presses would be in the way of a binding that a user has made
    // for the first of them.
    (NORMAL, "R",                "toggle_recording"),
    (NORMAL, "r",                "play_recording"),

    // Where vim has its command line.
    (CURSOR, ":",                "command_palette"),

    // From tab to tab, as in vim. Its keys for panes are not here: they
    // start with `ctrl+w`, which closes a tab, and a key that is bound
    // cannot start a longer binding too. All that they did is on the chords
    // of every mode above.
    (NORMAL, "g t",              "next_tab"),
    (NORMAL, "g T",              "previous_tab"),
    // A tab is named on the `r` of rename, behind the `g` that the keys
    // for tabs start with.
    (NORMAL, "g r",              "rename_tab"),

    (NORMAL, "Z Z",              "quit"),
];

/// The commands that have no keys of their own, and are found in the
/// palette, which every mode reaches by the same chord: they are wanted
/// rarely, and a key spent on each is one that the shell would lose. The
/// tests that look for the keys of every command pass these by.
#[cfg(test)]
pub(super) const PALETTE_ONLY: &[&str] = &[
    "toggle_always_on_top",
    "equalize_panes",
    "restart_pane",
    "choose_color_scheme",
    "open_config_file",
    "toggle_notify_on_activity",
    "toggle_notify_when_done",
    "set_tab_color",
    "toggle_last_tab",
    "close_other_tabs",
    "close_tabs_to_the_right",
    "close_tabs_to_the_left",
    "toggle_pin_tab",
    "explode_tab",
    "combine_tabs",
    "tab_menu",
    "move_tab_to_new_window",
    "copy_current_path",
    "save_output",
    "clear_scrollback",
    "new_profile",
    "edit_profile",
    "delete_profile",
    "save_profile",
];

impl Default for Keymap {
    /// The built-in bindings.
    fn default() -> Self {
        // A mistake in the table would panic here. The tests build this keymap,
        // so such a mistake does not get as far as a user.
        let mut keymap = Keymap::new();
        for &(modes, keys, name) in BINDINGS {
            let command: Command = name
                .parse()
                .unwrap_or_else(|error| panic!("default binding `{keys}`: {error}"));
            for &mode in modes {
                keymap
                    .bind(mode, keys, command)
                    .unwrap_or_else(|error| panic!("default binding `{keys}`: {error}"));
            }
        }
        keymap
    }
}

#[cfg(test)]
mod tests {
    use super::super::keymap::Outcome;
    use super::super::press::{KeyPress, parse_sequence};
    use super::*;
    use crate::command::{Direction, HintAction, Motion, ScrollAmount};
    use ferterm_core::{Key, Mods};
    use std::collections::HashSet;

    const TO_NORMAL: Command = Command::EnterMode(Mode::Normal);

    /// What moving and scrolling keys do, in normal and in visual mode.
    const MOVING_AND_SCROLLING: &[(&str, Command)] = &[
        ("h", Command::Move(Motion::Left)),
        ("j", Command::Move(Motion::Down)),
        ("k", Command::Move(Motion::Up)),
        ("l", Command::Move(Motion::Right)),
        ("left", Command::Move(Motion::Left)),
        ("down", Command::Move(Motion::Down)),
        ("up", Command::Move(Motion::Up)),
        ("right", Command::Move(Motion::Right)),
        ("w", Command::Move(Motion::WordForward)),
        ("b", Command::Move(Motion::WordBackward)),
        ("e", Command::Move(Motion::WordEnd)),
        ("0", Command::Move(Motion::LineStart)),
        ("$", Command::Move(Motion::LineEnd)),
        ("home", Command::Move(Motion::LineStart)),
        ("end", Command::Move(Motion::LineEnd)),
        ("g g", Command::Move(Motion::Top)),
        ("G", Command::Move(Motion::Bottom)),
        ("ctrl+y", Command::ScrollUp(ScrollAmount::Line)),
        ("ctrl+e", Command::ScrollDown(ScrollAmount::Line)),
        ("ctrl+u", Command::ScrollUp(ScrollAmount::HalfPage)),
        ("ctrl+d", Command::ScrollDown(ScrollAmount::HalfPage)),
        ("ctrl+b", Command::ScrollUp(ScrollAmount::Page)),
        ("ctrl+f", Command::ScrollDown(ScrollAmount::Page)),
        ("pageup", Command::ScrollUp(ScrollAmount::Page)),
        ("pagedown", Command::ScrollDown(ScrollAmount::Page)),
    ];

    const FONT_SIZE: &[(&str, Command)] = &[
        ("ctrl+=", Command::IncreaseFontSize),
        ("ctrl++", Command::IncreaseFontSize),
        ("ctrl+-", Command::DecreaseFontSize),
        ("ctrl+0", Command::ResetFontSize),
    ];

    /// The chords that scroll the view through what has scrolled off, which
    /// are the same in every mode.
    const SCROLLING: &[(&str, Command)] = &[
        ("shift+pageup", Command::ScrollUp(ScrollAmount::Page)),
        ("shift+pagedown", Command::ScrollDown(ScrollAmount::Page)),
        ("ctrl+shift+home", Command::ScrollUp(ScrollAmount::All)),
        ("ctrl+shift+end", Command::ScrollDown(ScrollAmount::All)),
    ];

    const HINT_COPY: Command = Command::Hint(HintAction::Copy);
    const HINT_OPEN: Command = Command::Hint(HintAction::Open);

    /// The chord that selects all the text of a pane, which is the same in
    /// every mode.
    const SELECTING: &[(&str, Command)] = &[("ctrl+shift+a", Command::SelectAll)];

    /// The chords that split a pane, which are the same in every mode.
    const SPLITS: &[(&str, Command)] = &[
        ("ctrl+shift+h", Command::Split(Direction::Left)),
        ("ctrl+shift+j", Command::Split(Direction::Down)),
        ("ctrl+shift+k", Command::Split(Direction::Up)),
        ("ctrl+shift+l", Command::Split(Direction::Right)),
        ("ctrl+shift+left", Command::Split(Direction::Left)),
        ("ctrl+shift+down", Command::Split(Direction::Down)),
        ("ctrl+shift+up", Command::Split(Direction::Up)),
        ("ctrl+shift+right", Command::Split(Direction::Right)),
    ];

    /// The chords that move the focus to another pane, in every mode too.
    const FOCUS: &[(&str, Command)] = &[
        ("alt+h", Command::FocusPane(Direction::Left)),
        ("alt+j", Command::FocusPane(Direction::Down)),
        ("alt+k", Command::FocusPane(Direction::Up)),
        ("alt+l", Command::FocusPane(Direction::Right)),
        ("alt+left", Command::FocusPane(Direction::Left)),
        ("alt+down", Command::FocusPane(Direction::Down)),
        ("alt+up", Command::FocusPane(Direction::Up)),
        ("alt+right", Command::FocusPane(Direction::Right)),
    ];

    /// The chords that go to the next and the previous pane, move the lines
    /// between panes, zoom a pane and type in all of them, in every mode.
    const ARRANGING: &[(&str, Command)] = &[
        ("alt+]", Command::FocusNextPane),
        ("alt+[", Command::FocusPreviousPane),
        ("alt+shift+h", Command::ResizePane(Direction::Left)),
        ("alt+shift+j", Command::ResizePane(Direction::Down)),
        ("alt+shift+k", Command::ResizePane(Direction::Up)),
        ("alt+shift+l", Command::ResizePane(Direction::Right)),
        ("ctrl+shift+enter", Command::TogglePaneZoom),
        ("ctrl+shift+i", Command::ToggleBroadcast),
        ("ctrl+alt+shift+i", Command::ToggleBroadcastAll),
    ];

    /// The chords that open a tab, close one and close a pane, in every
    /// mode as well.
    const TABS_AND_CLOSING: &[(&str, Command)] = &[
        ("ctrl+t", Command::NewTab),
        ("ctrl+w", Command::CloseTab),
        ("ctrl+shift+w", Command::ClosePane),
    ];

    /// The chords that go from tab to tab, move a tab and go to the tab at
    /// a place, in every mode as well.
    const TAB_ROW: &[(&str, Command)] = &[
        ("ctrl+tab", Command::NextTab),
        ("ctrl+shift+tab", Command::PreviousTab),
        ("ctrl+shift+pageup", Command::MoveTabLeft),
        ("ctrl+shift+pagedown", Command::MoveTabRight),
        ("alt+1", Command::GoToTab(1)),
        ("alt+2", Command::GoToTab(2)),
        ("alt+3", Command::GoToTab(3)),
        ("alt+4", Command::GoToTab(4)),
        ("alt+5", Command::GoToTab(5)),
        ("alt+6", Command::GoToTab(6)),
        ("alt+7", Command::GoToTab(7)),
        ("alt+8", Command::GoToTab(8)),
        ("alt+9", Command::GoToTab(9)),
        ("alt+0", Command::GoToTab(10)),
    ];

    /// The chords that choose a profile for a tab, open a tab like the one
    /// in front, and open again the tab that was closed, in every mode as
    /// well.
    const PROFILES: &[(&str, Command)] = &[
        ("ctrl+shift+t", Command::ChooseProfile),
        ("ctrl+shift+e", Command::ChooseProfile),
        ("ctrl+shift+d", Command::DuplicateTab),
        ("ctrl+alt+t", Command::SwitchProfile),
        ("ctrl+shift+z", Command::ReopenClosedTab),
    ];

    /// The chords of the window, in every mode as well.
    const WINDOW: &[(&str, Command)] = &[
        ("f11", Command::ToggleFullscreen),
        ("ctrl+shift+n", Command::NewWindow),
        ("ctrl+,", Command::OpenSettings),
        ("ctrl+shift+g", Command::ToggleGitPanel),
    ];

    /// Types a key sequence and returns the outcome of its last press, having
    /// checked that the presses before it were swallowed.
    fn type_keys(keymap: &mut Keymap, mode: Mode, keys: &str) -> Outcome {
        let presses = parse_sequence(keys).unwrap();
        let (last, prefix) = presses.split_last().unwrap();
        for &press in prefix {
            assert_eq!(
                keymap.feed(mode, press),
                Outcome::Pending,
                "`{press}` of `{keys}` in {mode:?}"
            );
        }
        keymap.feed(mode, *last)
    }

    fn assert_bound(mode: Mode, expected: &[(&str, Command)]) {
        let mut keymap = Keymap::default();
        for &(keys, command) in expected {
            assert_eq!(
                type_keys(&mut keymap, mode, keys),
                Outcome::Command(command),
                "`{keys}` in {mode:?}"
            );
            assert!(keymap.pending().is_empty());
        }
    }

    fn assert_unbound(mode: Mode, keys: &[&str]) {
        let mut keymap = Keymap::default();
        for key in keys {
            assert_eq!(
                keymap.feed(mode, key.parse().unwrap()),
                Outcome::Unbound,
                "`{key}` in {mode:?}"
            );
        }
    }

    #[test]
    fn no_row_overrides_another() {
        let mut seen = HashSet::new();
        for &(modes, keys, _) in BINDINGS {
            for &mode in modes {
                let presses = parse_sequence(keys).unwrap();
                assert!(seen.insert((mode, presses)), "`{keys}` twice in {mode:?}");
            }
        }
    }

    /// Keyboard only: there is no other way to reach a command, but the
    /// palette for the few that have no keys.
    #[test]
    fn every_command_has_a_default_binding() {
        for command in Command::ALL {
            if PALETTE_ONLY.contains(&command.name()) {
                continue;
            }
            assert!(
                BINDINGS.iter().any(|&(_, _, name)| name == command.name()),
                "nothing is bound to `{}`",
                command.name()
            );
        }
    }

    #[test]
    fn the_commands_for_the_palette_alone_are_commands_and_have_no_keys() {
        for name in PALETTE_ONLY {
            assert!(name.parse::<Command>().is_ok(), "`{name}` is no command");
            assert!(
                BINDINGS.iter().all(|&(_, _, bound)| bound != *name),
                "`{name}` is bound"
            );
        }
        // The way to them is bound in every mode.
        assert_bound(Mode::Insert, &[("ctrl+shift+p", Command::Palette)]);
        assert_bound(Mode::Normal, &[("ctrl+shift+p", Command::Palette)]);
        assert_bound(Mode::Visual, &[("ctrl+shift+p", Command::Palette)]);
    }

    #[test]
    fn insert_mode_chords_match_real_key_events() {
        let ctrl_shift = Mods::CTRL | Mods::SHIFT;
        let events = [
            (KeyPress::new(Key::Char(' '), ctrl_shift), TO_NORMAL),
            (KeyPress::new(Key::Char('C'), ctrl_shift), Command::Copy),
            (KeyPress::new(Key::Char('V'), ctrl_shift), Command::Paste),
            (KeyPress::new(Key::Char('F'), ctrl_shift), HINT_COPY),
            (KeyPress::new(Key::Char('O'), ctrl_shift), HINT_OPEN),
            (KeyPress::new(Key::Char('H'), ctrl_shift), SPLITS[0].1),
            (KeyPress::new(Key::Char('J'), ctrl_shift), SPLITS[1].1),
            (KeyPress::new(Key::Char('K'), ctrl_shift), SPLITS[2].1),
            (KeyPress::new(Key::Char('L'), ctrl_shift), SPLITS[3].1),
            (KeyPress::new(Key::Char('h'), Mods::ALT), FOCUS[0].1),
            (KeyPress::new(Key::Char('j'), Mods::ALT), FOCUS[1].1),
            (KeyPress::new(Key::Char('k'), Mods::ALT), FOCUS[2].1),
            (KeyPress::new(Key::Char('l'), Mods::ALT), FOCUS[3].1),
            (KeyPress::new(Key::Left, Mods::ALT), FOCUS[4].1),
            (KeyPress::new(Key::Down, Mods::ALT), FOCUS[5].1),
            (KeyPress::new(Key::Up, Mods::ALT), FOCUS[6].1),
            (KeyPress::new(Key::Right, Mods::ALT), FOCUS[7].1),
            (KeyPress::new(Key::Char(']'), Mods::ALT), ARRANGING[0].1),
            (KeyPress::new(Key::Char('['), Mods::ALT), ARRANGING[1].1),
            (KeyPress::new(Key::Char('H'), Mods::ALT), ARRANGING[2].1),
            (KeyPress::new(Key::Char('J'), Mods::ALT), ARRANGING[3].1),
            (KeyPress::new(Key::Char('K'), Mods::ALT), ARRANGING[4].1),
            (KeyPress::new(Key::Char('L'), Mods::ALT), ARRANGING[5].1),
            (KeyPress::new(Key::Enter, ctrl_shift), ARRANGING[6].1),
            (KeyPress::new(Key::Char('I'), ctrl_shift), ARRANGING[7].1),
            // The two that Ctrl and Alt make, as the keys module reports
            // them where a layout has no character for them.
            (
                KeyPress::new(Key::Char('I'), Mods::CTRL | Mods::ALT | Mods::SHIFT),
                ARRANGING[8].1,
            ),
            (
                KeyPress::new(Key::Char('t'), Mods::CTRL | Mods::ALT),
                PROFILES[3].1,
            ),
            (KeyPress::new(Key::Tab, Mods::CTRL), Command::NextTab),
            (KeyPress::new(Key::Tab, ctrl_shift), Command::PreviousTab),
            (KeyPress::new(Key::PageUp, ctrl_shift), Command::MoveTabLeft),
            (
                KeyPress::new(Key::PageDown, ctrl_shift),
                Command::MoveTabRight,
            ),
            (
                KeyPress::new(Key::Char('1'), Mods::ALT),
                Command::GoToTab(1),
            ),
            (
                KeyPress::new(Key::Char('5'), Mods::ALT),
                Command::GoToTab(5),
            ),
            (
                KeyPress::new(Key::Char('9'), Mods::ALT),
                Command::GoToTab(9),
            ),
            (
                KeyPress::new(Key::Char('0'), Mods::ALT),
                Command::GoToTab(10),
            ),
            (KeyPress::new(Key::Char('t'), Mods::CTRL), Command::NewTab),
            (KeyPress::new(Key::Char('w'), Mods::CTRL), Command::CloseTab),
            (
                KeyPress::new(Key::Char('W'), ctrl_shift),
                Command::ClosePane,
            ),
            (KeyPress::new(Key::F(11), Mods::empty()), WINDOW[0].1),
            (KeyPress::new(Key::Char('N'), ctrl_shift), WINDOW[1].1),
            (KeyPress::new(Key::Char(','), Mods::CTRL), WINDOW[2].1),
            (
                KeyPress::new(Key::Char('R'), ctrl_shift),
                Command::ToggleRecording,
            ),
            (KeyPress::new(Key::Char('P'), ctrl_shift), Command::Palette),
            (
                KeyPress::new(Key::Char('='), Mods::CTRL),
                Command::IncreaseFontSize,
            ),
            (
                KeyPress::new(Key::Char('-'), Mods::CTRL),
                Command::DecreaseFontSize,
            ),
            (
                KeyPress::new(Key::Char('0'), Mods::CTRL),
                Command::ResetFontSize,
            ),
            // The plus of Shift and the equals sign, as a US keyboard types it.
            (
                KeyPress::new(Key::Char('+'), ctrl_shift),
                Command::IncreaseFontSize,
            ),
            (
                KeyPress::new(Key::PageUp, Mods::SHIFT),
                Command::ScrollUp(ScrollAmount::Page),
            ),
            (
                KeyPress::new(Key::PageDown, Mods::SHIFT),
                Command::ScrollDown(ScrollAmount::Page),
            ),
            (KeyPress::new(Key::Left, ctrl_shift), SPLITS[4].1),
            (KeyPress::new(Key::Down, ctrl_shift), SPLITS[5].1),
            (KeyPress::new(Key::Up, ctrl_shift), SPLITS[6].1),
            (KeyPress::new(Key::Right, ctrl_shift), SPLITS[7].1),
            (
                KeyPress::new(Key::Home, ctrl_shift),
                Command::ScrollUp(ScrollAmount::All),
            ),
            (
                KeyPress::new(Key::End, ctrl_shift),
                Command::ScrollDown(ScrollAmount::All),
            ),
            (
                KeyPress::new(Key::Char('A'), ctrl_shift),
                Command::SelectAll,
            ),
        ];
        let mut keymap = Keymap::default();
        for (event, command) in events {
            assert_eq!(
                keymap.feed(Mode::Insert, event),
                Outcome::Command(command),
                "{event}"
            );
        }
    }

    #[test]
    fn insert_mode_leaves_esc_and_ordinary_keys_to_the_shell() {
        assert_unbound(
            Mode::Insert,
            &[
                "esc",
                "a",
                "i",
                "v",
                "G",
                "g",
                "0",
                "$",
                "/",
                ":",
                "f",
                "F",
                "space",
                "enter",
                "tab",
                "backspace",
                "up",
                "ctrl+c",
                "ctrl+v",
                "ctrl+d",
                "ctrl+space",
                "shift+tab",
                "alt+b",
            ],
        );
    }

    /// Every key under every set of modifiers: only the thirty-four chords
    /// are taken.
    #[test]
    fn insert_mode_binds_nothing_else() {
        let taken: Vec<(KeyPress, Command)> = [
            ("ctrl+shift+space", TO_NORMAL),
            ("ctrl+shift+c", Command::Copy),
            ("ctrl+shift+v", Command::Paste),
            ("shift+insert", Command::Paste),
            ("ctrl+shift+f", HINT_COPY),
            ("ctrl+shift+o", HINT_OPEN),
            ("ctrl+shift+r", Command::ToggleRecording),
            ("ctrl+shift+p", Command::Palette),
        ]
        .iter()
        .chain(FONT_SIZE)
        .chain(SCROLLING)
        .chain(SELECTING)
        .chain(SPLITS)
        .chain(FOCUS)
        .chain(ARRANGING)
        .chain(TABS_AND_CLOSING)
        .chain(PROFILES)
        .chain(TAB_ROW)
        .chain(WINDOW)
        .map(|&(key, command)| (key.parse().unwrap(), command))
        .collect();
        assert_eq!(taken.len(), 68);

        let named = [
            Key::Enter,
            Key::Tab,
            Key::Backspace,
            Key::Escape,
            Key::Up,
            Key::Down,
            Key::Left,
            Key::Right,
            Key::Home,
            Key::End,
            Key::PageUp,
            Key::PageDown,
            Key::Insert,
            Key::Delete,
        ];
        let keys = (' '..='~')
            .map(Key::Char)
            .chain(named)
            .chain((1..=12).map(Key::F));

        let mut keymap = Keymap::default();
        let mut commands = 0;
        for key in keys {
            for bits in 0..=Mods::all().bits() {
                let press = KeyPress::new(key, Mods::from_bits_truncate(bits));
                let expected = match taken.iter().find(|(chord, _)| *chord == press) {
                    Some(&(_, command)) => Outcome::Command(command),
                    None => Outcome::Unbound,
                };
                let outcome = keymap.feed(Mode::Insert, press);
                assert_eq!(outcome, expected, "{press}");
                commands += usize::from(outcome != Outcome::Unbound);
            }
        }
        // Each chord is met once per state of Shift where Shift is dropped
        // (the letters, the brackets, `=`, `-`, the digits) and once where it
        // is kept (space and Enter, F11 which Shift does not change, and the
        // Tab and page keys of the tabs, the keys that scroll and the arrows
        // that split, which all have their Shift as a part of the chord, the
        // arrows that move the focus, which are without it, and Insert,
        // which pastes).
        assert_eq!(commands, 48 * 2 + 3 + 4 + 4 + 4 + 4 + 1);
    }

    #[test]
    fn normal_mode_changes_mode() {
        assert_bound(
            Mode::Normal,
            &[
                ("i", Command::EnterMode(Mode::Insert)),
                ("a", Command::EnterMode(Mode::Insert)),
                ("v", Command::EnterMode(Mode::Visual)),
                ("V", Command::EnterVisualLine),
                ("esc", Command::Cancel),
            ],
        );
    }

    #[test]
    fn normal_mode_moves_and_scrolls() {
        assert_bound(Mode::Normal, MOVING_AND_SCROLLING);
    }

    #[test]
    fn normal_mode_yanks_pastes_and_searches() {
        assert_bound(
            Mode::Normal,
            &[
                ("y", Command::Yank),
                ("p", Command::Paste),
                ("/", Command::SearchForward),
                ("?", Command::SearchBackward),
                ("n", Command::SearchNext),
                ("N", Command::SearchPrevious),
            ],
        );
    }

    #[test]
    fn normal_mode_labels_hints_and_lists_the_commands() {
        assert_bound(
            Mode::Normal,
            &[("f", HINT_COPY), ("F", HINT_OPEN), (":", Command::Palette)],
        );
    }

    /// Recording is on one key in normal mode, and on a chord with the
    /// same letter where the keys are the shell's.
    #[test]
    fn recording_is_toggled_from_normal_mode_and_from_insert_mode() {
        assert_bound(Mode::Normal, &[("R", Command::ToggleRecording)]);
        assert_bound(Mode::Insert, &[("ctrl+shift+r", Command::ToggleRecording)]);
        // A selection is not what is recorded, and nothing is bound there.
        assert_unbound(Mode::Visual, &["R", "ctrl+shift+r"]);
        assert_unbound(Mode::Normal, &["ctrl+shift+r"]);
        // In insert mode the plain chord is still the shell's, to search
        // its history with, and so is the letter.
        assert_unbound(Mode::Insert, &["ctrl+r", "R"]);
    }

    /// The recordings are listed from normal mode alone. In insert mode
    /// the way to the list is the one to every command, the palette.
    #[test]
    fn the_recordings_are_listed_from_normal_mode() {
        assert_bound(Mode::Normal, &[("r", Command::PlayRecording)]);
        assert_unbound(Mode::Visual, &["r"]);
        assert_unbound(Mode::Insert, &["r", "ctrl+r"]);
    }

    /// A binding that a user has made for one key is refused when the
    /// built-in ones have a sequence that starts with that key. So what
    /// was added for recording starts no sequence: the prefixes are the
    /// two there are without it.
    #[test]
    fn the_keys_for_recording_are_in_the_way_of_no_single_key() {
        let keymap = Keymap::default();
        let mut prefixes: Vec<String> = keymap
            .bindings(Mode::Normal)
            .into_iter()
            .filter_map(|(keys, _)| Some(keys.split_once(' ')?.0.to_owned()))
            .collect();
        prefixes.sort();
        prefixes.dedup();
        assert_eq!(prefixes, ["Z", "g"]);
    }

    /// The list of commands is how the others are found, so it is on the
    /// same chord wherever the keyboard is.
    #[test]
    fn the_palette_chord_works_in_every_mode() {
        for mode in [Mode::Insert, Mode::Normal, Mode::Visual] {
            assert_bound(mode, &[("ctrl+shift+p", Command::Palette)]);
        }
    }

    #[test]
    fn normal_mode_goes_from_tab_to_tab_and_quits() {
        assert_bound(
            Mode::Normal,
            &[
                ("g t", Command::NextTab),
                ("g T", Command::PreviousTab),
                ("Z Z", Command::Quit),
            ],
        );
    }

    /// `ctrl+w` closes a tab at the press, so nothing waits behind it: of
    /// the keys that vim has there for panes, each is what it is alone.
    #[test]
    fn normal_mode_has_no_keys_for_panes_behind_ctrl_w() {
        let mut keymap = Keymap::default();
        for key in ["s", "v", "c", "q", "T", "C"] {
            assert_eq!(
                type_keys(&mut keymap, Mode::Normal, "ctrl+w"),
                Outcome::Command(Command::CloseTab)
            );
            let alone = type_keys(&mut Keymap::default(), Mode::Normal, key);
            assert_eq!(type_keys(&mut keymap, Mode::Normal, key), alone, "`{key}`");
        }
        // A letter that moves the cursor moves it, and not the focus.
        for (key, motion) in [("h", Motion::Left), ("j", Motion::Down)] {
            type_keys(&mut keymap, Mode::Normal, "ctrl+w");
            assert_eq!(
                type_keys(&mut keymap, Mode::Normal, key),
                Outcome::Command(Command::Move(motion))
            );
        }
    }

    #[test]
    fn normal_mode_ignores_keys_without_a_meaning() {
        assert_unbound(
            Mode::Normal,
            &[
                "x",
                "q",
                "Q",
                "s",
                "t",
                "T",
                "enter",
                "ctrl+c",
                "ctrl+shift+c",
                "ctrl+shift+f",
                "ctrl+shift+o",
            ],
        );
    }

    /// A pane is split where one is, which is in any mode: the chords are
    /// not the shell's to begin with, and nothing else has them.
    #[test]
    fn a_pane_is_split_to_any_side_by_the_same_chords_in_every_mode() {
        for mode in [Mode::Insert, Mode::Normal, Mode::Visual] {
            assert_bound(mode, SPLITS);
        }
        // Without Shift the letters are the shell's, as its backspace, its
        // new line and the keys that cut a line short and clear the screen,
        // and so are the arrows, which go by a word and through history.
        assert_unbound(Mode::Insert, &["ctrl+h", "ctrl+j", "ctrl+k", "ctrl+l"]);
        let arrows = ["ctrl+left", "ctrl+down", "ctrl+up", "ctrl+right"];
        assert_unbound(Mode::Insert, &arrows);
        assert_unbound(Mode::Insert, &["shift+left", "shift+right"]);
    }

    /// The focus goes from pane to pane in any mode as well, also in the
    /// one that leaves the keyboard to the shell.
    #[test]
    fn the_focus_goes_to_a_neighbour_by_the_same_chords_in_every_mode() {
        for mode in [Mode::Insert, Mode::Normal, Mode::Visual] {
            assert_bound(mode, FOCUS);
        }
        // No other Alt chord is taken from the shell, and not these eight
        // under another modifier.
        let others = ["alt+b", "alt+f", "alt+d", "alt+.", "alt+enter", "alt+home"];
        assert_unbound(Mode::Insert, &others);
        assert_unbound(Mode::Insert, &["ctrl+alt+j", "alt+super+l"]);
        assert_unbound(Mode::Insert, &["ctrl+alt+left", "alt+shift+up"]);
    }

    /// The panes of a tab are read in turn, resized, zoomed and typed in
    /// together in any mode, as they are moved between.
    #[test]
    fn the_panes_of_a_tab_are_arranged_by_the_same_chords_in_every_mode() {
        for mode in [Mode::Insert, Mode::Normal, Mode::Visual] {
            assert_bound(mode, ARRANGING);
        }
        // Without Shift or the other modifier these are the shell's: Tab,
        // the Enter key and the Alt chords that a shell reads as editing.
        let others = [
            "ctrl+i",
            "alt+i",
            "ctrl+enter",
            "alt+enter",
            "alt+n",
            "alt+p",
            "ctrl+[",
        ];
        assert_unbound(Mode::Insert, &others);
    }

    /// A tab is gone to, by the next and the previous, by its place and
    /// moved in the row, from wherever the keyboard is.
    #[test]
    fn the_tabs_are_gone_through_and_moved_by_the_same_chords_in_every_mode() {
        for mode in [Mode::Insert, Mode::Normal, Mode::Visual] {
            assert_bound(mode, TAB_ROW);
        }
        // Each of the ten places has its own chord, and none is another's.
        let places: Vec<Command> = TAB_ROW[4..].iter().map(|&(_, command)| command).collect();
        let wanted: Vec<Command> = (1..=10).map(Command::GoToTab).collect();
        assert_eq!(places, wanted);
        // Without the Alt or the Shift the keys are the shell's, and so
        // are the other chords of the keys, but for the Shift on the page
        // keys, which scrolls.
        let others = [
            "ctrl+pageup",
            "ctrl+pagedown",
            "alt+tab",
            "alt+shift+tab",
            "ctrl+1",
            "ctrl+alt+1",
        ];
        assert_unbound(Mode::Insert, &others);
    }

    /// A tab is renamed from normal mode, behind the `g` of the keys that
    /// go from tab to tab.
    #[test]
    fn a_tab_is_renamed_from_normal_mode_alone() {
        assert_bound(Mode::Normal, &[("g r", Command::RenameTab)]);
        assert_unbound(Mode::Insert, &["g", "r"]);
    }

    /// A tab is opened and closed, and a pane closed, from wherever the
    /// keyboard is, by one press each.
    #[test]
    fn a_tab_is_opened_and_closed_by_the_same_chords_in_every_mode() {
        for mode in [Mode::Insert, Mode::Normal, Mode::Visual] {
            assert_bound(mode, TABS_AND_CLOSING);
        }
        // The two letters are the shell's under any other modifier.
        let others = ["alt+t", "alt+w", "ctrl+alt+w", "t", "w"];
        assert_unbound(Mode::Insert, &others);
    }

    /// A profile is chosen for a tab by either of two chords, and a tab is
    /// opened like the one in front by a third, from wherever the keyboard
    /// is.
    #[test]
    fn a_profile_is_chosen_and_a_tab_duplicated_by_the_same_chords_in_every_mode() {
        for mode in [Mode::Insert, Mode::Normal, Mode::Visual] {
            assert_bound(mode, PROFILES);
        }
        // The letters are the shell's, as they are with Control alone and
        // with Alt, and with Shift on the other chords of a tab.
        let others = [
            "ctrl+e",
            "ctrl+d",
            "alt+e",
            "alt+d",
            "ctrl+alt+e",
            "ctrl+shift+alt+d",
            "e",
            "d",
        ];
        assert_unbound(Mode::Insert, &others);
    }

    /// Full screen and a new window are asked for from wherever the
    /// keyboard is, by one press each.
    #[test]
    fn the_window_is_asked_for_by_the_same_chords_in_every_mode() {
        for mode in [Mode::Insert, Mode::Normal, Mode::Visual] {
            assert_bound(mode, WINDOW);
        }
        // Without Shift `n` is the shell's, and F11 is only the key by
        // itself: Shift on it is another chord.
        assert_unbound(
            Mode::Insert,
            &["ctrl+n", "alt+n", "ctrl+shift+f11", "shift+f11"],
        );
    }

    #[test]
    fn esc_backs_out_of_a_half_typed_sequence() {
        let mut keymap = Keymap::default();
        for prefix in ["g", "Z"] {
            assert_eq!(
                keymap.feed(Mode::Normal, prefix.parse().unwrap()),
                Outcome::Pending
            );
            assert_eq!(
                keymap.feed(Mode::Normal, "esc".parse().unwrap()),
                Outcome::Command(Command::Cancel)
            );
            assert!(keymap.pending().is_empty());
        }
    }

    #[test]
    fn visual_mode_moves_and_scrolls_like_normal_mode() {
        assert_bound(Mode::Visual, MOVING_AND_SCROLLING);
    }

    #[test]
    fn visual_mode_yanks_and_returns_to_normal() {
        assert_bound(
            Mode::Visual,
            &[("y", Command::Yank), ("esc", TO_NORMAL), ("v", TO_NORMAL)],
        );
    }

    /// What is run from the list acts on the selection, as its keys would.
    #[test]
    fn visual_mode_lists_the_commands_where_normal_mode_does() {
        assert_bound(Mode::Visual, &[(":", Command::Palette)]);
    }

    #[test]
    fn visual_mode_binds_nothing_from_the_rest_of_normal_mode() {
        assert_unbound(
            Mode::Visual,
            &["i", "a", "V", "p", "/", "?", "n", "N", "f", "F", "Z", "x"],
        );
        // `g` is still a prefix, for `g g`, but the tab keys are not behind it.
        let mut keymap = Keymap::default();
        assert_eq!(
            type_keys(&mut keymap, Mode::Visual, "g t"),
            Outcome::Unbound
        );
        assert_eq!(
            type_keys(&mut keymap, Mode::Visual, "g T"),
            Outcome::Unbound
        );
    }

    #[test]
    fn font_size_keys_work_in_every_mode() {
        for mode in [Mode::Insert, Mode::Normal, Mode::Visual] {
            assert_bound(mode, FONT_SIZE);
        }
    }

    /// The view is scrolled from insert mode by chords that no program in the
    /// shell has a use for, and the ones of the keys without the Shift are
    /// the shell's. The other modes have keys for scrolling of their own,
    /// which take the cursor along, and these are not among them.
    #[test]
    fn the_view_is_scrolled_from_insert_mode_by_chords_the_shell_has_no_use_for() {
        assert_bound(Mode::Insert, SCROLLING);
        for mode in [Mode::Normal, Mode::Visual] {
            let keys: Vec<&str> = SCROLLING.iter().map(|&(keys, _)| keys).collect();
            assert_unbound(mode, &keys);
        }
        let others = [
            "ctrl+pageup",
            "ctrl+pagedown",
            "ctrl+up",
            "ctrl+down",
            "ctrl+home",
            "ctrl+end",
            "shift+up",
            "shift+down",
            "shift+home",
            "shift+end",
            "alt+shift+pageup",
        ];
        assert_unbound(Mode::Insert, &others);
    }

    /// All of the text is selected from every mode, and what the keys that
    /// copy it are in the mode that it leads to is the selection's.
    #[test]
    fn all_of_the_text_is_selected_from_every_mode_and_copied_by_the_chord_of_insert_mode() {
        for mode in [Mode::Insert, Mode::Normal, Mode::Visual] {
            assert_bound(mode, SELECTING);
        }
        assert_bound(Mode::Insert, &[("ctrl+shift+c", Command::Copy)]);
        assert_bound(
            Mode::Visual,
            &[("ctrl+shift+c", Command::Copy), ("y", Command::Yank)],
        );
        // Without a selection there is nothing for it to copy.
        assert_unbound(Mode::Normal, &["ctrl+shift+c"]);
        // Control with the letter alone is the shell's.
        assert_unbound(Mode::Insert, &["ctrl+a", "alt+a", "ctrl+shift+alt+a"]);
    }

    /// Tabby has two keys for the bigger text, and the plus is one of them.
    #[test]
    fn the_plus_makes_the_text_bigger_as_the_equals_sign_does() {
        let mut keymap = Keymap::default();
        let plus = KeyPress::new(Key::Char('+'), Mods::CTRL | Mods::SHIFT);
        assert_eq!(
            keymap.feed(Mode::Insert, plus),
            Outcome::Command(Command::IncreaseFontSize)
        );
        // The same press whether or not the layout needs Shift for it.
        let plain = KeyPress::new(Key::Char('+'), Mods::CTRL);
        assert_eq!(plain, plus);
    }
}
