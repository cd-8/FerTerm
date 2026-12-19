//! Every user-facing action, and the modes that decide what a key means.
//!
//! A [`Command`] is the only way a user action reaches the app. The keymap
//! produces commands; the config file and the command palette refer to them
//! by name. The names are therefore a public interface that has to stay stable.
//! They are all listed in one place, the `command_names!` table in this file,
//! with the names of before, which are still read, right below it.

use std::fmt;
use std::str::FromStr;

/// What the keyboard is for at the moment. Each mode has its own key bindings.
///
/// A mode is what bindings are looked up in. Typing a search, picking a
/// hint by its label and choosing from the command palette are no modes:
/// each takes every key for itself for as long as it lasts, so there is
/// nothing to bind in it, and the mode it was started from is still the
/// mode when it is over.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Mode {
    /// Keys go to the shell, except the few that are bound.
    #[default]
    Insert,
    /// Keys run commands and move a cursor over the screen and the scrollback.
    /// Nothing reaches the shell.
    Normal,
    /// Normal mode with a selection that stretches from where the mode was
    /// entered to the cursor. The selection is made of characters or of whole
    /// lines, depending on the command that entered the mode; both kinds share
    /// one set of bindings.
    Visual,
}

/// One of the four ways from a pane: to a neighbour of it, or to the side of
/// it that a new pane is put on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Direction {
    Left,
    Down,
    Up,
    Right,
}

/// Where a cursor motion in normal or visual mode goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Motion {
    /// One cell to the left.
    Left,
    /// One line down.
    Down,
    /// One line up.
    Up,
    /// One cell to the right.
    Right,
    /// To the start of the next word.
    WordForward,
    /// To the start of the current word, or of the previous one when already there.
    WordBackward,
    /// To the end of the current word, or of the next one when already there.
    WordEnd,
    /// To the first cell of the line.
    LineStart,
    /// To the last cell of the line.
    LineEnd,
    /// To the oldest line of the scrollback.
    Top,
    /// To the newest line.
    Bottom,
}

/// How far a scroll command moves the view.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ScrollAmount {
    Line,
    HalfPage,
    Page,
    /// As far as the view goes: to the oldest line held, or back down to the
    /// live screen.
    All,
}

/// What is done with the thing a user picks by its label.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum HintAction {
    /// Its text is copied to the clipboard.
    Copy,
    /// It is opened in the user's browser. Only an address of the web is
    /// ever opened, so only those are there to pick.
    Open,
}

/// An action the user can ask for.
///
/// Every value has a stable name ([`Command::name`]) that parses back to it
/// (`FromStr`), and [`Command::ALL`] lists them all.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Command {
    /// Switch to the given mode. Entering visual mode this way starts a
    /// selection of characters at the cursor.
    EnterMode(Mode),
    /// Switch to visual mode with a selection of whole lines.
    EnterVisualLine,
    /// Drop the selection and anything else that is half done, staying in the
    /// current mode.
    Cancel,

    /// Move the cursor of normal mode. In visual mode the selection follows.
    Move(Motion),
    /// Scroll the view towards older output.
    ScrollUp(ScrollAmount),
    /// Scroll the view towards newer output.
    ScrollDown(ScrollAmount),

    /// Copy the selection to the clipboard and return to normal mode.
    Yank,
    /// Copy the selection to the clipboard without changing mode.
    Copy,
    /// Send the clipboard contents to the shell.
    Paste,

    /// Start typing a pattern to search for after the cursor.
    SearchForward,
    /// Start typing a pattern to search for before the cursor.
    SearchBackward,
    /// Jump to the next match, in the direction of the current search.
    SearchNext,
    /// Jump to the previous match, against the direction of the current search.
    SearchPrevious,

    /// Put a label of a few keys on what the focused pane shows that can be
    /// picked, the addresses, paths and hashes, and do the given thing with
    /// the one whose label is typed next.
    Hint(HintAction),

    /// Start recording what the focused pane shows from now on, to a new
    /// file, or stop the recording that is being made of it.
    ToggleRecording,
    /// List the recordings there are, to choose one by typing and play it
    /// in a tab of its own.
    PlayRecording,

    /// Select every line the focused pane holds, scrollback and screen, as
    /// visual mode does by lines, so that copying takes all of it.
    SelectAll,
    /// Copy the directory that the focused pane is in to the clipboard.
    CopyCurrentPath,
    /// Ask for a file to write the text of the focused pane to, scrollback
    /// and screen, and write it there.
    SaveOutput,
    /// Forget the scrollback of the focused pane, keeping its screen.
    ClearScrollback,

    /// Divide the focused pane and start a shell in the new half, which is
    /// the one on the given side of it.
    Split(Direction),
    /// Move the focus to the neighbouring pane in the given direction.
    FocusPane(Direction),
    /// Move the focus to the pane after the focused one in reading order,
    /// from the left to the right and from the top to the bottom, wrapping
    /// around.
    FocusNextPane,
    /// Move the focus to the pane before the focused one in reading order,
    /// wrapping around.
    FocusPreviousPane,
    /// Give the focused pane all the cells of its tab, or give the cells
    /// back to the other panes if it has them.
    TogglePaneZoom,
    /// Move the line that the focused pane has on the given side, by a
    /// few cells in that direction.
    ResizePane(Direction),
    /// Give every split of the tab equal shares.
    EqualizePanes,
    /// Send what is typed to every pane of the tab, or to the focused pane
    /// only.
    ToggleBroadcast,
    /// Close the focused pane and end its shell.
    ClosePane,

    /// Open a tab with one pane and switch to it.
    NewTab,
    /// Switch to the tab after the current one, wrapping around.
    NextTab,
    /// Switch to the tab before the current one, wrapping around.
    PreviousTab,
    /// Close the current tab and every pane in it.
    CloseTab,
    /// Ask for a name for the current tab, in a line over its pane that
    /// starts with the name it has. An empty name gives the tab the title of
    /// its shell again.
    RenameTab,
    /// List the colours a tab can have, to choose one for the current tab.
    SetTabColor,
    /// Move the current tab one place to the left, which it stays on show
    /// in.
    MoveTabLeft,
    /// Move the current tab one place to the right.
    MoveTabRight,
    /// Switch to the tab at the given place, counted from 1 at the left, up
    /// to 10. Does nothing where there are fewer tabs.
    GoToTab(u8),
    /// Switch to the tab that was on show before the current one, and back
    /// again when it is asked for again.
    ToggleLastTab,
    /// Close every tab but the current one, with all their panes.
    CloseOtherTabs,
    /// Close the tabs to the right of the current one, with all their panes.
    CloseTabsToTheRight,
    /// Close the tabs to the left of the current one, with all their panes.
    CloseTabsToTheLeft,
    /// List what can be done to the current tab, to choose one and have it
    /// done.
    TabMenu,
    /// List the profiles there are, those of the config file and the
    /// shells of the machine, to choose one by typing and open a tab with
    /// it. What is typed as `[user@]host[:port]` is offered as a
    /// connection too.
    ChooseProfile,
    /// Open a tab with the profile of the focused pane, in the directory
    /// that pane was started in.
    DuplicateTab,
    /// Start the program of the focused pane again in that pane, with
    /// what the pane shows kept above it.
    RestartPane,
    /// Pin the current tab to the start of the row, where the commands that
    /// close other tabs leave it, or let it go if it is pinned.
    TogglePinTab,
    /// Put every pane of the current tab in a tab of its own, in its place.
    /// No shell is started or ended.
    ExplodeTab,
    /// Bring the panes of every other tab into the current tab, each tab as
    /// a split to the right of what is there. No shell is started or ended.
    CombineTabs,
    /// List the profiles there are, as `choose_profile` does, and run the
    /// one chosen in the focused pane, in the directory that pane is in, in
    /// place of what it runs, with what the pane shows kept above it.
    SwitchProfile,
    /// Open the form of a new profile, to be written into the config file:
    /// an SSH connection, a Telnet one, a serial port or a program.
    NewProfile,
    /// List the profiles there are and open the form of the one chosen. A
    /// profile of the config file is changed where it is; a shell or a serial
    /// port that was found has its form make a new profile of it.
    EditProfile,
    /// List the profiles of the config file and, after asking, take the one
    /// chosen out of it.
    DeleteProfile,
    /// Open the form of the profile that the focused pane was started from,
    /// to be written into the config file: a new profile, or the change of
    /// the one of the file that it is.
    SaveProfile,
    /// Send what is typed to every pane of every tab, or to the focused
    /// pane only.
    ToggleBroadcastAll,
    /// Open again the tab that was closed last, where it was: with its
    /// name and colour, its panes as they were divided, and in each what
    /// ran in it, in the directory it was in. What the panes showed is
    /// gone. The last ten tabs that were closed are kept, each coming back
    /// in turn; nothing happens when there are none.
    ReopenClosedTab,
    /// Turn on or off, for the current tab, being told when something is
    /// printed in it that nobody is looking at: the tab is marked and the
    /// window's taskbar button flashes.
    ToggleNotifyOnActivity,
    /// Turn on or off, for the current tab, being told when it has printed
    /// something that nobody saw and has then been quiet for a few seconds,
    /// as a command that takes a while is when it ends.
    ToggleNotifyWhenDone,

    IncreaseFontSize,
    DecreaseFontSize,
    /// Return to the configured font size.
    ResetFontSize,

    /// Keep the window above all others, or let others cover it again.
    ToggleAlwaysOnTop,
    /// Show the window over the whole of its screen, or put it back.
    ToggleFullscreen,
    /// Show the git repository that the pane is in beside the panes, or
    /// take it away.
    ToggleGitPanel,
    /// Open another window of the program, with a new tab, in this one process.
    NewWindow,
    /// Take the tab on show out of its window into a window of its own, with
    /// its shells running.
    MoveTabToNewWindow,

    /// List every command with what it does and its keys, to find one by
    /// typing and run it.
    Palette,

    /// List the colour schemes, to choose one with the window showing it
    /// as the selection moves, and keep it in the config file.
    ChooseColorScheme,

    /// Show the settings in a tab of their own, or the one that shows them,
    /// to be read and changed there.
    OpenSettings,

    /// Open the config file in the user's editor, making it from the
    /// example first if there is none.
    OpenConfigFile,

    /// Close every tab and exit.
    Quit,
}

/// Gives every command its name. The list is written once and yields the three
/// things that have to agree: `Command::ALL`, `Command::name`, and through them
/// parsing. Because `name` is an exhaustive `match` over the rows, a command
/// value left out of the list fails to compile.
macro_rules! command_names {
    ($($name:literal => $variant:ident $(($($argument:tt)+))?,)*) => {
        impl Command {
            /// Every command, in the order a list of them should be shown.
            pub const ALL: &'static [Command] = &[
                $(Command::$variant $(($($argument)+))?,)*
            ];

            /// The stable name of the command, as written in a config file and
            /// shown in the command palette. Parsing the name gives the
            /// command back.
            pub fn name(self) -> &'static str {
                match self {
                    $(Command::$variant $(($($argument)+))? => $name,)*
                    // The only command that has a number in it that the
                    // table does not spell out. None is made of one past
                    // the tenth place, so it is named after the last.
                    Command::GoToTab(_) => "go_to_tab_10",
                }
            }
        }
    };
}

// Users write these names in their config files: renaming one breaks them.
command_names! {
    "enter_insert"          => EnterMode(Mode::Insert),
    "enter_normal"          => EnterMode(Mode::Normal),
    "enter_visual"          => EnterMode(Mode::Visual),
    "enter_visual_line"     => EnterVisualLine,
    "cancel"                => Cancel,

    "move_left"             => Move(Motion::Left),
    "move_down"             => Move(Motion::Down),
    "move_up"               => Move(Motion::Up),
    "move_right"            => Move(Motion::Right),
    "move_word_forward"     => Move(Motion::WordForward),
    "move_word_backward"    => Move(Motion::WordBackward),
    "move_word_end"         => Move(Motion::WordEnd),
    "move_line_start"       => Move(Motion::LineStart),
    "move_line_end"         => Move(Motion::LineEnd),
    "move_top"              => Move(Motion::Top),
    "move_bottom"           => Move(Motion::Bottom),

    "scroll_line_up"        => ScrollUp(ScrollAmount::Line),
    "scroll_line_down"      => ScrollDown(ScrollAmount::Line),
    "scroll_half_page_up"   => ScrollUp(ScrollAmount::HalfPage),
    "scroll_half_page_down" => ScrollDown(ScrollAmount::HalfPage),
    "scroll_page_up"        => ScrollUp(ScrollAmount::Page),
    "scroll_page_down"      => ScrollDown(ScrollAmount::Page),
    "scroll_to_top"         => ScrollUp(ScrollAmount::All),
    "scroll_to_bottom"      => ScrollDown(ScrollAmount::All),

    "yank"                  => Yank,
    "copy"                  => Copy,
    "paste"                 => Paste,

    "search_forward"        => SearchForward,
    "search_backward"       => SearchBackward,
    "search_next"           => SearchNext,
    "search_previous"       => SearchPrevious,

    "hint_copy"             => Hint(HintAction::Copy),
    "hint_open"             => Hint(HintAction::Open),

    "toggle_recording"      => ToggleRecording,
    "play_recording"        => PlayRecording,

    "select_all"            => SelectAll,
    "copy_current_path"     => CopyCurrentPath,
    "save_output"           => SaveOutput,
    "clear_scrollback"      => ClearScrollback,

    "split_left"            => Split(Direction::Left),
    "split_down"            => Split(Direction::Down),
    "split_up"              => Split(Direction::Up),
    "split_right"           => Split(Direction::Right),
    "focus_pane_left"       => FocusPane(Direction::Left),
    "focus_pane_down"       => FocusPane(Direction::Down),
    "focus_pane_up"         => FocusPane(Direction::Up),
    "focus_pane_right"      => FocusPane(Direction::Right),
    "focus_next_pane"       => FocusNextPane,
    "focus_previous_pane"   => FocusPreviousPane,
    "toggle_pane_zoom"      => TogglePaneZoom,
    "resize_pane_left"      => ResizePane(Direction::Left),
    "resize_pane_down"      => ResizePane(Direction::Down),
    "resize_pane_up"        => ResizePane(Direction::Up),
    "resize_pane_right"     => ResizePane(Direction::Right),
    "equalize_panes"        => EqualizePanes,
    "toggle_broadcast"      => ToggleBroadcast,
    "close_pane"            => ClosePane,

    "new_tab"               => NewTab,
    "next_tab"              => NextTab,
    "previous_tab"          => PreviousTab,
    "close_tab"             => CloseTab,
    "rename_tab"            => RenameTab,
    "set_tab_color"         => SetTabColor,
    "move_tab_left"         => MoveTabLeft,
    "move_tab_right"        => MoveTabRight,
    "go_to_tab_1"           => GoToTab(1),
    "go_to_tab_2"           => GoToTab(2),
    "go_to_tab_3"           => GoToTab(3),
    "go_to_tab_4"           => GoToTab(4),
    "go_to_tab_5"           => GoToTab(5),
    "go_to_tab_6"           => GoToTab(6),
    "go_to_tab_7"           => GoToTab(7),
    "go_to_tab_8"           => GoToTab(8),
    "go_to_tab_9"           => GoToTab(9),
    "go_to_tab_10"          => GoToTab(10),
    "toggle_last_tab"       => ToggleLastTab,
    "close_other_tabs"      => CloseOtherTabs,
    "close_tabs_to_the_right" => CloseTabsToTheRight,
    "close_tabs_to_the_left"  => CloseTabsToTheLeft,
    "tab_menu"              => TabMenu,
    "choose_profile"        => ChooseProfile,
    "duplicate_tab"         => DuplicateTab,
    "restart_pane"          => RestartPane,
    "toggle_pin_tab"        => TogglePinTab,
    "explode_tab"           => ExplodeTab,
    "combine_tabs"          => CombineTabs,
    "switch_profile"        => SwitchProfile,
    "new_profile"           => NewProfile,
    "edit_profile"          => EditProfile,
    "delete_profile"        => DeleteProfile,
    "save_profile"          => SaveProfile,
    "toggle_broadcast_all"  => ToggleBroadcastAll,
    "reopen_closed_tab"     => ReopenClosedTab,
    "toggle_notify_on_activity" => ToggleNotifyOnActivity,
    "toggle_notify_when_done"   => ToggleNotifyWhenDone,

    "increase_font_size"    => IncreaseFontSize,
    "decrease_font_size"    => DecreaseFontSize,
    "reset_font_size"       => ResetFontSize,

    "toggle_always_on_top"  => ToggleAlwaysOnTop,
    "toggle_fullscreen"     => ToggleFullscreen,
    "toggle_git_panel"      => ToggleGitPanel,
    "new_window"            => NewWindow,
    "move_tab_to_new_window" => MoveTabToNewWindow,

    "command_palette"       => Palette,
    "choose_color_scheme"   => ChooseColorScheme,
    "open_settings"         => OpenSettings,
    "open_config_file"      => OpenConfigFile,

    "quit"                  => Quit,
}

/// The names that commands had once and have no longer, each with the
/// command it is read as. A name that is in somebody's config file goes on
/// being read: one that leaves the table above is added here, and none
/// leaves this one.
const FORMER_NAMES: &[(&str, Command)] = &[
    // From when a split was called after the line that divides the pane, as
    // vim calls it, and the new pane was always the one below or on the
    // right.
    ("split_horizontal", Command::Split(Direction::Down)),
    ("split_vertical", Command::Split(Direction::Right)),
];

/// What `Command::GoToTab` does, by the place it goes to, from the first.
const TAB_PLACES: [&str; 10] = [
    "Switch to the first tab",
    "Switch to the second tab",
    "Switch to the third tab",
    "Switch to the fourth tab",
    "Switch to the fifth tab",
    "Switch to the sixth tab",
    "Switch to the seventh tab",
    "Switch to the eighth tab",
    "Switch to the ninth tab",
    "Switch to the tenth tab",
];

impl Command {
    /// What the command does, in one line of plain words, for a list in
    /// which a user looks for a command whose name or keys they do not
    /// remember. It starts with a capital letter and has no full stop.
    ///
    /// Unlike the names, the wording is free to change.
    pub fn description(self) -> &'static str {
        use Command::*;
        // No arm for whatever is left: a command without a description
        // fails to compile.
        match self {
            EnterMode(Mode::Insert) => "Go to insert mode, where keys go to the shell",
            EnterMode(Mode::Normal) => "Go to normal mode to move over text and scrollback",
            EnterMode(Mode::Visual) => "Start selecting characters at the cursor",
            EnterVisualLine => "Start selecting whole lines at the cursor",
            Cancel => "Drop the selection and anything half done",

            Move(Motion::Left) => "Move the cursor one cell left",
            Move(Motion::Down) => "Move the cursor one line down",
            Move(Motion::Up) => "Move the cursor one line up",
            Move(Motion::Right) => "Move the cursor one cell right",
            Move(Motion::WordForward) => "Move the cursor to the start of the next word",
            Move(Motion::WordBackward) => "Move the cursor back to the start of the word",
            Move(Motion::WordEnd) => "Move the cursor to the end of the word",
            Move(Motion::LineStart) => "Move the cursor to the start of the line",
            Move(Motion::LineEnd) => "Move the cursor to the end of the line",
            Move(Motion::Top) => "Move the cursor to the oldest line of scrollback",
            Move(Motion::Bottom) => "Move the cursor to the newest line",

            ScrollUp(ScrollAmount::Line) => "Scroll one line towards older output",
            ScrollDown(ScrollAmount::Line) => "Scroll one line towards newer output",
            ScrollUp(ScrollAmount::HalfPage) => "Scroll half a page towards older output",
            ScrollDown(ScrollAmount::HalfPage) => "Scroll half a page towards newer output",
            ScrollUp(ScrollAmount::Page) => "Scroll a page towards older output",
            ScrollDown(ScrollAmount::Page) => "Scroll a page towards newer output",
            ScrollUp(ScrollAmount::All) => "Scroll up to the start of the scrollback",
            ScrollDown(ScrollAmount::All) => "Scroll back down to the live screen",

            Yank => "Copy the selection and return to normal mode",
            Copy => "Copy the selection to the clipboard",
            Paste => "Paste the clipboard into the shell",

            SearchForward => "Search for text after the cursor",
            SearchBackward => "Search for text before the cursor",
            SearchNext => "Jump to the next match of the search",
            SearchPrevious => "Jump to the previous match of the search",

            Hint(HintAction::Copy) => "Label addresses, paths and hashes to copy one",
            Hint(HintAction::Open) => "Label web addresses to open one in the browser",

            ToggleRecording => "Record what the pane shows to a file, or stop",
            PlayRecording => "Play a recording chosen from a list, in a new tab",

            SelectAll => "Select all the text of the pane, scrollback too",
            CopyCurrentPath => "Copy the directory the pane is in",
            SaveOutput => "Save the text of the pane to a file",
            ClearScrollback => "Forget the scrollback, keeping the screen",

            Split(Direction::Left) => "Split the pane in two, the new one on the left",
            Split(Direction::Down) => "Split the pane in two, the new one below",
            Split(Direction::Up) => "Split the pane in two, the new one above",
            Split(Direction::Right) => "Split the pane in two, the new one on the right",
            FocusPane(Direction::Left) => "Move the focus to the pane on the left",
            FocusPane(Direction::Down) => "Move the focus to the pane below",
            FocusPane(Direction::Up) => "Move the focus to the pane above",
            FocusPane(Direction::Right) => "Move the focus to the pane on the right",
            FocusNextPane => "Move the focus to the next pane in reading order",
            FocusPreviousPane => "Move the focus back one pane in reading order",
            TogglePaneZoom => "Zoom the pane to all of the tab, or back",
            ResizePane(Direction::Left) => "Move the pane's line to the left",
            ResizePane(Direction::Down) => "Move the pane's line down",
            ResizePane(Direction::Up) => "Move the pane's line up",
            ResizePane(Direction::Right) => "Move the pane's line to the right",
            EqualizePanes => "Give each pane of the tab the same room",
            ToggleBroadcast => "Type in every pane of the tab at once, or in one",
            ClosePane => "Close the focused pane and end its shell",

            NewTab => "Open a new tab",
            NextTab => "Switch to the next tab",
            PreviousTab => "Switch to the previous tab",
            CloseTab => "Close the tab and every pane in it",
            RenameTab => "Give the tab a name, or let its shell name it",
            SetTabColor => "Choose a colour for the tab from a list",
            MoveTabLeft => "Move the tab one place to the left",
            MoveTabRight => "Move the tab one place to the right",
            GoToTab(place) => TAB_PLACES[usize::from(place).saturating_sub(1).min(9)],
            ToggleLastTab => "Switch back to the tab shown before this one",
            CloseOtherTabs => "Close every tab but this one",
            CloseTabsToTheRight => "Close the tabs to the right of this one",
            CloseTabsToTheLeft => "Close the tabs to the left of this one",
            TabMenu => "List what can be done to the tab, to choose one",
            ChooseProfile => "Open a tab with a profile chosen from a list",
            DuplicateTab => "Open a tab like this one",
            RestartPane => "Start the pane's program again, keeping its text",
            TogglePinTab => "Pin the tab to the start of the row, or let it go",
            ExplodeTab => "Put each pane of the tab in a tab of its own",
            CombineTabs => "Bring the panes of every tab into this one",
            SwitchProfile => "Run a profile chosen from a list in this pane",
            NewProfile => "Make a profile in a form and keep it",
            EditProfile => "Change a profile chosen from a list",
            DeleteProfile => "Delete a profile chosen from a list",
            SaveProfile => "Keep what this pane runs as a profile",
            ToggleBroadcastAll => "Type in every pane of every tab at once, or in one",
            ReopenClosedTab => "Open the tab that was closed last again",
            ToggleNotifyOnActivity => "Tell when output comes in this tab unseen, or stop",
            ToggleNotifyWhenDone => "Tell when this tab's output stops unseen, or stop",

            IncreaseFontSize => "Make the text bigger",
            DecreaseFontSize => "Make the text smaller",
            ResetFontSize => "Return the text to its configured size",

            ToggleAlwaysOnTop => "Keep the window on top of all others, or stop",
            ToggleFullscreen => "Make the window fill the screen, or put it back",
            ToggleGitPanel => "Show this pane's git repository beside it, or stop",
            NewWindow => "Open another window of the program",
            MoveTabToNewWindow => "Move this tab into a window of its own",

            Palette => "List every command, to find one by typing & run it",
            ChooseColorScheme => "Choose a colour scheme, with a live preview",
            OpenSettings => "Show the settings page, to change them",
            OpenConfigFile => "Open the config file in your editor",

            Quit => "Close every tab and exit",
        }
    }
}

impl FromStr for Command {
    type Err = UnknownCommand;

    /// Parses a name as returned by [`Command::name`], or one that a
    /// command had before, which gives the command it has become. The match
    /// is exact.
    fn from_str(name: &str) -> Result<Self, UnknownCommand> {
        let current = Command::ALL
            .iter()
            .map(|&command| (command.name(), command));
        let mut known = current.chain(FORMER_NAMES.iter().copied());
        known
            .find(|&(known, _)| known == name)
            .map(|(_, command)| command)
            .ok_or_else(|| UnknownCommand(name.to_owned()))
    }
}

/// The error for a name that no command has. Holds the name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnknownCommand(pub String);

impl fmt::Display for UnknownCommand {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "unknown command `{}`", self.0)
    }
}

impl std::error::Error for UnknownCommand {}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn insert_is_the_default_mode() {
        assert_eq!(Mode::default(), Mode::Insert);
    }

    #[test]
    fn every_command_round_trips_through_its_name() {
        for &command in Command::ALL {
            assert_eq!(command.name().parse(), Ok(command), "{}", command.name());
        }
    }

    #[test]
    fn names_are_unique_snake_case() {
        let mut seen = HashSet::new();
        for &command in Command::ALL {
            let name = command.name();
            assert!(seen.insert(name), "`{name}` names two commands");
            let words: Vec<&str> = name.split('_').collect();
            // A word is lower case letters, or digits: a place to go to.
            let letters = |word: &&str| word.chars().all(|c| c.is_ascii_lowercase());
            let digits = |word: &&str| word.chars().all(|c| c.is_ascii_digit());
            assert!(
                words
                    .iter()
                    .all(|word| !word.is_empty() && (letters(word) || digits(word))),
                "`{name}` is not snake_case"
            );
        }
    }

    #[test]
    fn all_lists_each_command_once() {
        let distinct: HashSet<Command> = Command::ALL.iter().copied().collect();
        assert_eq!(distinct.len(), Command::ALL.len());
    }

    /// The names are in users' config files. This list is a tripwire: a rename
    /// has to be made here too, which is the moment to think about migration.
    #[test]
    fn names_are_stable() {
        let names: Vec<&str> = Command::ALL.iter().map(|command| command.name()).collect();
        assert_eq!(
            names,
            [
                "enter_insert",
                "enter_normal",
                "enter_visual",
                "enter_visual_line",
                "cancel",
                "move_left",
                "move_down",
                "move_up",
                "move_right",
                "move_word_forward",
                "move_word_backward",
                "move_word_end",
                "move_line_start",
                "move_line_end",
                "move_top",
                "move_bottom",
                "scroll_line_up",
                "scroll_line_down",
                "scroll_half_page_up",
                "scroll_half_page_down",
                "scroll_page_up",
                "scroll_page_down",
                "scroll_to_top",
                "scroll_to_bottom",
                "yank",
                "copy",
                "paste",
                "search_forward",
                "search_backward",
                "search_next",
                "search_previous",
                "hint_copy",
                "hint_open",
                "toggle_recording",
                "play_recording",
                "select_all",
                "copy_current_path",
                "save_output",
                "clear_scrollback",
                "split_left",
                "split_down",
                "split_up",
                "split_right",
                "focus_pane_left",
                "focus_pane_down",
                "focus_pane_up",
                "focus_pane_right",
                "focus_next_pane",
                "focus_previous_pane",
                "toggle_pane_zoom",
                "resize_pane_left",
                "resize_pane_down",
                "resize_pane_up",
                "resize_pane_right",
                "equalize_panes",
                "toggle_broadcast",
                "close_pane",
                "new_tab",
                "next_tab",
                "previous_tab",
                "close_tab",
                "rename_tab",
                "set_tab_color",
                "move_tab_left",
                "move_tab_right",
                "go_to_tab_1",
                "go_to_tab_2",
                "go_to_tab_3",
                "go_to_tab_4",
                "go_to_tab_5",
                "go_to_tab_6",
                "go_to_tab_7",
                "go_to_tab_8",
                "go_to_tab_9",
                "go_to_tab_10",
                "toggle_last_tab",
                "close_other_tabs",
                "close_tabs_to_the_right",
                "close_tabs_to_the_left",
                "tab_menu",
                "choose_profile",
                "duplicate_tab",
                "restart_pane",
                "toggle_pin_tab",
                "explode_tab",
                "combine_tabs",
                "switch_profile",
                "new_profile",
                "edit_profile",
                "delete_profile",
                "save_profile",
                "toggle_broadcast_all",
                "reopen_closed_tab",
                "toggle_notify_on_activity",
                "toggle_notify_when_done",
                "increase_font_size",
                "decrease_font_size",
                "reset_font_size",
                "toggle_always_on_top",
                "toggle_fullscreen",
                "toggle_git_panel",
                "new_window",
                "move_tab_to_new_window",
                "command_palette",
                "choose_color_scheme",
                "open_settings",
                "open_config_file",
                "quit",
            ]
        );
    }

    /// A name that leaves the list above is still in users' config files,
    /// and goes on meaning what it meant: this list only grows.
    #[test]
    fn the_names_of_before_are_still_read() {
        let below = Command::Split(Direction::Down);
        let on_the_right = Command::Split(Direction::Right);
        assert_eq!("split_horizontal".parse(), Ok(below));
        assert_eq!("split_vertical".parse(), Ok(on_the_right));

        // Each is read as a command there is, which is called something
        // else now, and no name is read two ways.
        let mut seen: HashSet<&str> = Command::ALL.iter().map(|command| command.name()).collect();
        for &(former, command) in FORMER_NAMES {
            assert!(Command::ALL.contains(&command), "`{former}`");
            assert!(seen.insert(former), "`{former}` is read two ways");
            assert_eq!(former.parse(), Ok(command));
        }
        assert_eq!(seen.len(), Command::ALL.len() + 2);
    }

    /// A description is one row of a list: short, one line, and telling
    /// its command from every other.
    #[test]
    fn every_command_has_a_description_of_one_plain_line() {
        let mut seen = HashSet::new();
        for &command in Command::ALL {
            let (name, description) = (command.name(), command.description());
            assert!(!description.is_empty(), "`{name}` has no description");
            assert!(
                description.chars().count() <= 60,
                "`{name}` is described at length: {description}"
            );
            assert!(
                !description.chars().any(char::is_control),
                "the description of `{name}` is more than a line"
            );
            assert!(
                description.starts_with(char::is_uppercase),
                "the description of `{name}` starts small: {description}"
            );
            assert!(
                description.ends_with(char::is_alphanumeric),
                "the description of `{name}` does not end on a word: {description}"
            );
            assert_eq!(description.trim(), description, "`{name}`");
            assert!(
                seen.insert(description),
                "`{name}` is described as another command is: {description}"
            );
            // Plain words: the name is not what describes a command.
            assert!(!description.contains('_'), "`{name}`: {description}");
        }
    }

    #[test]
    fn a_description_says_what_the_command_is_for() {
        let described = |name: &str| name.parse::<Command>().unwrap().description();
        assert_eq!(described("quit"), "Close every tab and exit");
        assert_eq!(
            described("split_right"),
            "Split the pane in two, the new one on the right"
        );
        assert_eq!(
            described("split_up"),
            "Split the pane in two, the new one above"
        );
        assert_eq!(described("move_up"), "Move the cursor one line up");
        assert_eq!(
            described("scroll_half_page_down"),
            "Scroll half a page towards newer output"
        );
    }

    #[test]
    fn names_carry_their_arguments() {
        assert_eq!(
            Command::FocusPane(Direction::Left).name(),
            "focus_pane_left"
        );
        assert_eq!(
            Command::ScrollUp(ScrollAmount::HalfPage).name(),
            "scroll_half_page_up"
        );
        assert_eq!("enter_visual".parse(), Ok(Command::EnterMode(Mode::Visual)));
        assert_eq!("split_left".parse(), Ok(Command::Split(Direction::Left)));
        assert_eq!(Command::Split(Direction::Down).name(), "split_down");
        assert_eq!(
            "resize_pane_up".parse(),
            Ok(Command::ResizePane(Direction::Up))
        );
        assert_eq!(
            Command::ResizePane(Direction::Right).name(),
            "resize_pane_right"
        );
        assert_eq!("move_word_end".parse(), Ok(Command::Move(Motion::WordEnd)));
        assert_eq!("hint_open".parse(), Ok(Command::Hint(HintAction::Open)));
        assert_eq!(Command::Hint(HintAction::Copy).name(), "hint_copy");
    }

    #[test]
    fn unknown_name_is_an_error_that_includes_the_name() {
        let error = "teleport".parse::<Command>().unwrap_err();
        assert_eq!(error, UnknownCommand("teleport".to_owned()));
        assert!(error.to_string().contains("teleport"), "{error}");
    }

    #[test]
    fn parsing_is_exact() {
        for name in [
            "",
            "Quit",
            " quit",
            "quit ",
            "focus_pane",
            "focus-pane-left",
        ] {
            assert!(name.parse::<Command>().is_err(), "`{name}` parsed");
        }
    }
}
