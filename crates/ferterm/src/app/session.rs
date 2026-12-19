//! What the keyboard acts on: the tabs and their panes, the mode and the key
//! bindings, and what each command does to them.
//!
//! Nothing here needs a window. A [`Session`] takes key presses that are
//! already in the core's terms and changes its own state; whoever shows it
//! reads that state back (the titles, the font size, the panes to draw,
//! whether it is over) and draws it.
//!
//! The session is where three things meet that know nothing of each other:
//!
//! - `tabs` is the model: which panes there are, in which tab, which cells
//!   each takes and which one has the keyboard. It only names panes.
//! - `panes` runs a shell for every pane that is named there.
//! - `normal` works out where the cursor of normal mode goes, what is
//!   selected and what a search finds, from one terminal alone.
//! - `modal` is hint mode and the command palette: what each does with
//!   the keys while it is up, and what it shows.
//!
//! Whatever changes the model goes through one function here, which then
//! does all that follows from the change: `Session::change`.
//!
//! Parts of the session that have a file of their own:
//!
//! - `extras`: what the commands do that make use of the text of a pane:
//!   select all of it, save it to a file, copy the directory the pane is
//!   in, forget the scrollback.
//! - `profile_changes`: the forms and lists that make, change and delete
//!   profiles, and what was asked of the config file, which is for the
//!   caller to write.
//! - `recording`: what the commands that record a pane and play a recording
//!   do, and what a tab shows of a recording.
//! - `remembering`: that the tabs are opened again at the next start, with
//!   their shells started only when each tab is first shown, that a tab
//!   that was closed can be opened again, and what the file is told.
//! - `scheme`: the colour scheme, which the window is shown in, and the
//!   list of schemes that previews each as the selection moves.
//! - `settings`: what a config file that was saved again changes in a
//!   session that is running.
//! - `window`: what the commands for the window leave to it to do, as
//!   requests that it takes after each event.
//!
//! # The keyboard and the panes
//!
//! The mode belongs to the keyboard and not to a pane: there is one mode,
//! wherever the focus is. What normal mode has in a pane, its cursor, a
//! selection and a search, belongs to the pane with the focus, and does not
//! stay behind in a pane that the focus leaves.
//!
//! - When the focus moves to another pane, in the same tab or in another,
//!   the mode stays. In normal mode the cursor starts over on the shell's
//!   cursor in the pane the focus comes to, without a selection or a
//!   search, so the keys that move the focus can be pressed again at once.
//!   The pane it leaves returns to its live screen. A click in a pane is
//!   such a move, and the only thing the mouse does in one.
//! - A pane that is opened, by a split or as a new tab, gets the focus and
//!   puts the keyboard in insert mode: one opens a shell to type in it.
//! - When the focused pane closes, the model says where the focus goes, and
//!   the mode follows it as in any other move.
//!
//! Typing, pasting, copying, searching and scrolling all act on the pane
//! with the focus. The font size is the window's, one for all panes.
//!
//! # Hint mode and the palette
//!
//! A command puts either of them up over the pane with the focus, as a
//! modal (`modal`), and from then on every key press is the modal's: no
//! binding is looked up until it is gone. The mode stays what it was
//! underneath, with its cursor, its selection and its search, so when the
//! modal goes the keyboard is where it was. A command chosen from the
//! palette is run after the palette has gone, here like any other, which
//! makes it do exactly what its keys would have done in that mode.
//!
//! One thing is up at a time, and nothing is ever up over something else:
//!
//! - Whatever runs a command takes the modal down first. So the palette
//!   run from the palette is a new palette, and hint mode run from it
//!   labels the pane and not the list. A command that comes from
//!   elsewhere than the keyboard, as from a click in the strip, does the
//!   same.
//! - A modal belongs to the pane it was put up over. When the focus moves
//!   to another pane, because of a click on a tab or in a pane or a shell
//!   that exited, it is taken down. A click in the pane it is over moves
//!   nothing, and leaves it up.
//!
//! # Notices
//!
//! What the program has to tell the user, such as what was wrong with the
//! config file, is shown as a notice: a few lines over the bottom rows of
//! the pane with the focus ([`Session::notify`]). It is in nobody's way
//! there when a window opens, with the shell's prompt at the top.
//!
//! A notice stays until the next key press, and that press is not used up
//! by taking it down: it does what it would have done without a notice. So
//! nothing that is typed is ever lost to one, also not by somebody who
//! starts typing before having looked at the window. The price is that a
//! notice can be gone before it was read. What it said about the config
//! file is said again at the next start, for as long as it is true.
//!
//! What a pane has to tell is shown the same way, when the pane was woken
//! for it: how a recording of it ended. It is shown over the pane with the
//! focus, whichever pane it is about.

mod arrange;
mod extras;
mod git_panel;
mod mouse;
mod moving;
mod page;
mod paste;
mod profile_changes;
mod profiles;
mod recording;
mod remembering;
mod scheme;
mod settings;
mod signals;
mod tabs;
mod window;

use std::mem;
use std::time::{Duration, Instant};

use ferterm_core::{Key, Mods, ProgressState, Size, Terminal};

use self::mouse::Mouse;
pub use self::profile_changes::ProfileChange;
use super::area::Area;
use super::earlier;
use super::frame::{CursorLook, Overlay, PaneView, Patches};
use super::modal::{self, Choosing, Hinting, Modal};
use super::normal::{Direction, Normal, Scroll, Selection};
use super::pane::{Ending, Pane, PaneId, UNTITLED};
use super::panes::{Panes, Source, Spawn};
use super::recordings::Recordings;
use super::remember::Remember;
use super::settings_page::SettingChange;
use super::strip::{Progress, TabLook};
use super::tabs::{Change, Tabs};
use crate::clipboard;
use crate::command::Direction as PaneDirection;
use crate::command::{Command, HintAction, Mode, ScrollAmount};
use crate::config::{self, Scheme, schemes};
use crate::input::{KeyPress, Keymap, Outcome};
use crate::profiles::{Catalog, Profile};

pub use self::window::WindowRequest;

/// What is shown over a pane that the keyboard is not in: nothing.
static NO_OVERLAY: Overlay = Overlay {
    cursor: None,
    highlights: Vec::new(),
    patches: Patches::new(),
    prompt: None,
    notice: Vec::new(),
};

/// How far one of the font size commands goes, in pixels per em on a display
/// at 100% scale. They stay within the sizes that text can be set to.
const FONT_PX_STEP: f32 = 1.0;

/// How far a key that moves the line of a pane moves it, in cells: across
/// and down. A cell is about twice as tall as it is wide, so a step down is
/// half as many cells as a step across, and both are as far on the screen.
const RESIZE_COLS: u16 = 4;
const RESIZE_ROWS: u16 = 2;

/// How many cells a key that moves the line of a pane moves it in
/// `direction`.
fn resize_step(direction: PaneDirection) -> u16 {
    match direction {
        PaneDirection::Left | PaneDirection::Right => RESIZE_COLS,
        PaneDirection::Up | PaneDirection::Down => RESIZE_ROWS,
    }
}

/// How many lines a notice has at most. A few are read at a glance, and
/// leave most of a window of any size to the shell.
const NOTICE_LINES: usize = 6;

/// The tabs of a window with a shell in every pane, and the state of the
/// keyboard in front of them.
///
/// Whatever changes a terminal goes through the session, so that it can
/// keep normal mode and what it shows in line with it: [`Session::pump`]
/// for the output of the shells and [`Session::resize`] for a new grid.
pub struct Session {
    /// Which panes there are, in which tab, and which one has the keyboard.
    tabs: Tabs,
    /// A shell for every pane that `tabs` holds.
    panes: Panes,
    /// The cells that the panes on show share, and the lines `tabs` lays
    /// out between them in a grid of that size.
    grid: Size,
    /// The cells that they share in a tab that has a git panel, which takes
    /// its room from them.
    grid_beside_panel: Size,
    separators: Vec<Area>,
    keymap: Keymap,
    /// Normal mode in the focused pane, with its cursor, its selection and
    /// its search. `None` in insert mode: the mode is told by what is here,
    /// so the two cannot disagree.
    normal: Option<Normal>,
    /// Hint mode or the palette, while one of them is up over the focused
    /// pane and has the keyboard.
    modal: Option<Box<dyn Modal>>,
    /// The keys that the labels of hint mode are made of.
    hint_alphabet: String,
    /// The folder that recordings are made in.
    recordings: Recordings,
    /// The profiles that a tab can be opened with.
    catalog: Catalog,
    /// The panes that are held back until their tab is shown, the tabs that
    /// were closed, and when the tabs are next written down.
    remember: Remember,
    /// The lines of the notice that is up. None when there is no notice.
    notice: Vec<String>,
    /// What the window shows over the focused pane, as last worked out.
    overlay: Overlay,
    /// Something `overlay` depends on may have changed since then.
    overlay_stale: bool,
    /// What each tab is called, as last worked out.
    titles: Vec<String>,
    /// Something `titles` depends on may have changed since then.
    titles_stale: bool,
    /// The font size the user has chosen, and the one `ResetFontSize`
    /// returns to, both in pixels per em on a display at 100% scale.
    font_px: f32,
    usual_font_px: f32,
    /// The colour scheme in use, which the list of schemes opens at, and
    /// the one the user has chosen from that list and not yet been taken.
    scheme: &'static Scheme,
    kept_scheme: Option<&'static Scheme>,
    /// What the user asked of the profiles of the config file and has not
    /// had written yet.
    profile_changes: Vec<ProfileChange>,
    /// What commands have asked of the window and not been taken yet.
    window_requests: Vec<WindowRequest>,
    /// The settings that the page asked to put in the config file and have
    /// not been taken yet, and whether the page is to be given the file.
    setting_changes: Vec<SettingChange>,
    settings_wanted: bool,
    /// The bell, the notifications of the tabs and the blink of the cursor.
    signals: signals::Signals,
    /// The user asked to quit.
    quit: bool,
    /// What is typed goes to every pane of every tab, and not only to those
    /// of the tab that is set to broadcast: see [`Command::ToggleBroadcastAll`].
    broadcast_all: bool,
    /// What the mouse has marked and has hold of, and its settings.
    mouse: Mouse,
}

impl Session {
    /// A session of one tab with one pane, in a window that has `grid`
    /// cells for its panes. `spawn` starts the shell of that pane, as it
    /// will that of every pane to come. The session is in insert mode.
    ///
    /// `keymap` holds the bindings the keys are matched against. `font_px`
    /// is the font size the session starts with and `ResetFontSize` returns
    /// to, in pixels per em on a display at 100% scale. `hint_alphabet` is
    /// the keys that the labels of hint mode are made of, the ones to use
    /// first coming first. `recordings` is where the recordings of panes
    /// are made; nothing is read or written there until a command asks.
    ///
    /// # Errors
    ///
    /// Returns the message of `spawn` if the first shell cannot be started.
    pub fn new(
        grid: Size,
        spawn: Spawn,
        keymap: Keymap,
        font_px: f32,
        hint_alphabet: &str,
        recordings: Recordings,
    ) -> Result<Session, String> {
        let panes = Panes::new(spawn);
        Session::starting(panes, grid, keymap, font_px, hint_alphabet, recordings)
    }

    /// As [`Session::new`], with the panes that the first shell and the
    /// ones to come are started in: whose numbers may be shared with those
    /// of other windows, which is how a tab can go to one of them.
    ///
    /// # Errors
    ///
    /// Returns the message of the spawner of `panes` if the first shell
    /// cannot be started.
    pub fn starting(
        mut panes: Panes,
        grid: Size,
        keymap: Keymap,
        font_px: f32,
        hint_alphabet: &str,
        recordings: Recordings,
    ) -> Result<Session, String> {
        let first = panes.start(grid, Source::Shell)?;
        let tabs = Tabs::new(first);
        let mut session = Session::with(
            tabs,
            panes,
            grid,
            keymap,
            font_px,
            hint_alphabet,
            recordings,
        );
        session.lay_out();
        Ok(session)
    }

    /// A session with no tab at all, which [`Session::is_over`] says until
    /// one is given it: by [`Session::put_tab`], or by
    /// [`Session::open_restored`]. No shell is started, so nothing can fail.
    pub fn empty(
        panes: Panes,
        grid: Size,
        keymap: Keymap,
        font_px: f32,
        hint_alphabet: &str,
        recordings: Recordings,
    ) -> Session {
        let tabs = Tabs::empty();
        Session::with(
            tabs,
            panes,
            grid,
            keymap,
            font_px,
            hint_alphabet,
            recordings,
        )
    }

    /// A session of `tabs`, whose panes `panes` has the shells of.
    fn with(
        tabs: Tabs,
        panes: Panes,
        grid: Size,
        keymap: Keymap,
        font_px: f32,
        hint_alphabet: &str,
        recordings: Recordings,
    ) -> Session {
        Session {
            tabs,
            panes,
            grid,
            // Until the window says what it is, with [`Session::resize`].
            grid_beside_panel: grid,
            separators: Vec::new(),
            keymap,
            normal: None,
            modal: None,
            hint_alphabet: hint_alphabet.to_owned(),
            recordings,
            catalog: Catalog::default(),
            remember: Remember::default(),
            notice: Vec::new(),
            overlay: Overlay::default(),
            overlay_stale: false,
            titles: Vec::new(),
            titles_stale: true,
            font_px,
            usual_font_px: font_px,
            scheme: schemes::DEFAULT,
            kept_scheme: None,
            profile_changes: Vec::new(),
            window_requests: Vec::new(),
            setting_changes: Vec::new(),
            settings_wanted: false,
            signals: signals::Signals::new(Instant::now()),
            quit: false,
            broadcast_all: false,
            mouse: Mouse::default(),
        }
    }

    /// Shows `lines` as a notice over the bottom rows of the pane with the
    /// focus, in place of the notice that is up, if one is. It stays until
    /// the next key press or typed text, and follows the focus meanwhile.
    /// No lines is no notice.
    ///
    /// A notice is a few lines. Of more than it can have, the first are
    /// shown, and in place of the rest one line that says how many more
    /// there are. A line longer than the pane is wide is cut short where it
    /// is drawn.
    pub fn notify(&mut self, mut lines: Vec<String>) {
        if lines.len() > NOTICE_LINES {
            let more = lines.len() - (NOTICE_LINES - 1);
            lines.truncate(NOTICE_LINES - 1);
            lines.push(format!("and {more} more"));
        }
        self.notice = lines;
        self.overlay_stale = true;
    }

    /// Takes a key press. A press that completes a binding runs its command
    /// and one that starts a longer binding is held back; any other belongs
    /// to the focused pane in insert mode, which is to its shell or to the
    /// player of the recording it plays, and does nothing in the other
    /// modes.
    ///
    /// While a search is being typed, every press belongs to its prompt and
    /// the bindings are not looked at. Nor are they while hint mode or the
    /// palette is up: the press is the modal's, whatever it is.
    ///
    /// A notice that is up goes away with the press, which then does what
    /// it would have done anyway.
    ///
    /// `key` and `mods` are a press as the core defines one: a character has
    /// Shift applied and `mods` still reports Shift.
    pub fn key_press(&mut self, key: Key, mods: Mods) {
        self.signals.touch();
        self.drop_notice();
        if let Some(modal) = &mut self.modal {
            let became = modal.key(key, mods);
            self.follow(became);
            return;
        }
        if self.normal.as_ref().is_some_and(Normal::is_prompting) {
            self.browse(|normal, terminal| normal.prompt_key(key, mods, terminal));
            return;
        }
        match self.keymap.feed(self.mode(), KeyPress::new(key, mods)) {
            Outcome::Command(command) => self.execute(command),
            Outcome::Pending => {}
            Outcome::Unbound => self.key_for_pane(key, mods),
        }
    }

    /// Hands the pane with the focus a key press that no binding took, in
    /// insert mode: the shell's to read, or the player's to act on. In the
    /// other modes such a press does nothing.
    fn key_for_pane(&mut self, key: Key, mods: Mods) {
        let Some((pane, None)) = self.focus() else {
            return;
        };
        // With the modifiers of the press itself. Those of the `KeyPress`
        // have lost Shift, which the shell is owed.
        pane.send_key(key, mods);
        let id = pane.id();
        let is_page = pane.is_page();
        // A key can close a pane that plays a recording, and most keys
        // change what such a pane is called. One can also start the program
        // of a pane again, which may not be possible.
        let ended = pane.has_ended();
        let mut news = Vec::new();
        pane.take_news(&mut news);
        if ended {
            self.change(|tabs, _| tabs.close(id));
        } else if is_page {
            self.take_page_requests(id);
        } else {
            self.broadcast(id, |pane| pane.send_key(key, mods));
        }
        if !news.is_empty() {
            self.notify(news);
        }
        // Typing replaces what the mouse marked.
        self.drop_marked();
        self.titles_stale = true;
    }

    /// Whether what is typed in insert mode goes to every pane with a shell
    /// in the tab on show, and in every other tab when they all broadcast:
    /// the tab is set to broadcast, or all of them are, and the pane the
    /// keyboard is in has a shell to type in. Typing at a recording that
    /// is played is not typing, and so is not sent to the shells.
    pub fn is_broadcasting(&self) -> bool {
        let focused = self.tabs.focused().and_then(|pane| self.panes.get(pane));
        let on = self.tabs.is_broadcasting() || self.broadcast_all;
        on && focused.is_some_and(Pane::takes_text)
    }

    /// Does `send` to every pane with a shell of the tab on show, or of
    /// every tab while they all broadcast, but `from`, if what is typed is
    /// broadcast and `from` is the pane that it went to first. Each pane
    /// encodes what it is sent as its own terminal asks. A pane that plays
    /// a recording is left out: it is no shell to type in, and its keys are
    /// its player's.
    fn broadcast(&mut self, from: PaneId, send: impl Fn(&mut Pane)) {
        if !self.is_broadcasting() {
            return;
        }
        for id in self.broadcast_targets() {
            if let Some(pane) = self.panes.get_mut(id)
                && id != from
                && pane.takes_text()
            {
                send(pane);
            }
        }
    }

    /// Takes text that was not typed as one key press, such as what an input
    /// method commits. It reaches the shell of the focused pane in insert
    /// mode and the prompt while a search is being typed, and nothing
    /// otherwise; bindings are never matched against it. While hint mode or
    /// the palette is up it is the modal's, of which the palette types it
    /// and hint mode has no use for it. Like a key press, it takes down a
    /// notice that is up.
    pub fn type_text(&mut self, text: &str) {
        self.signals.touch();
        self.drop_notice();
        if let Some(modal) = &mut self.modal {
            modal.text(text);
            self.overlay_stale = true;
            return;
        }
        match self.focus() {
            Some((pane, None)) => {
                pane.send_text(text);
                let id = pane.id();
                self.broadcast(id, |pane| pane.send_text(text));
                self.drop_marked();
            }
            _ => self.browse(|normal, _| normal.prompt_text(text)),
        }
    }

    /// Does what `command` asks. This is the only place commands are acted
    /// on, whatever asked for them.
    ///
    /// The commands that move the cursor of normal mode, select with it or
    /// search from it do nothing in insert mode, which has no such cursor.
    ///
    /// Hint mode or the palette, if one is up, is taken down first: a
    /// command is run in the mode beneath it.
    pub fn execute(&mut self, command: Command) {
        self.modal = None;
        // Keys that enter a mode of the keyboard's own, and select all, are for
        // the keyboard's selection, and the mouse has one at a time. Text that
        // is forgotten cannot stay marked.
        let replaces = matches!(
            command,
            Command::EnterMode(_)
                | Command::EnterVisualLine
                | Command::SelectAll
                | Command::ClearScrollback
        );
        if replaces {
            self.drop_marked();
        }
        match command {
            Command::EnterMode(Mode::Insert) => self.enter_insert(),
            Command::EnterMode(Mode::Normal) => self.enter_normal(None),
            Command::EnterMode(Mode::Visual) => self.enter_normal(Some(Selection::Chars)),
            Command::EnterVisualLine => self.enter_normal(Some(Selection::Lines)),
            Command::Cancel => self.browse(|normal, _| normal.cancel()),

            Command::Move(motion) => {
                self.browse(|normal, terminal| normal.move_cursor(motion, terminal));
            }
            Command::ScrollUp(amount) => self.scroll(Scroll::Up, amount),
            Command::ScrollDown(amount) => self.scroll(Scroll::Down, amount),

            Command::Yank => {
                if self.copy_selection() {
                    self.browse(|normal, _| normal.deselect());
                    self.drop_marked();
                }
            }
            Command::Copy => {
                self.copy_selection();
            }
            Command::Paste => self.paste(),
            Command::SelectAll => self.select_all(),
            Command::CopyCurrentPath => self.copy_current_path(),
            Command::SaveOutput => self.ask_output_path(),
            Command::ClearScrollback => self.clear_scrollback(),

            Command::SearchForward => {
                self.browse(|normal, _| normal.open_prompt(Direction::Forward));
            }
            Command::SearchBackward => {
                self.browse(|normal, _| normal.open_prompt(Direction::Backward));
            }
            Command::SearchNext => self.browse(Normal::next_match),
            Command::SearchPrevious => self.browse(Normal::previous_match),

            Command::Hint(action) => self.hint(action),
            Command::Palette => self.open_palette(),
            Command::ChooseColorScheme => self.choose_color_scheme(),

            Command::ToggleRecording => self.toggle_recording(),
            Command::PlayRecording => self.choose_recording(),

            Command::Split(direction) => self.split(direction),
            Command::FocusPane(direction) => self.move_focus(direction),
            Command::FocusNextPane => self.change(|tabs, _| tabs.focus_next()),
            Command::FocusPreviousPane => self.change(|tabs, _| tabs.focus_previous()),
            Command::TogglePaneZoom => self.change(|tabs, _| tabs.toggle_zoom()),
            Command::ResizePane(direction) => {
                let (grid, cells) = (self.shared_grid(), resize_step(direction));
                if self.tabs.has_line_to_move(direction, grid) {
                    self.change(|tabs, _| tabs.resize_pane(direction, grid, cells));
                } else {
                    self.move_git_panel_line(direction);
                }
            }
            Command::EqualizePanes => self.change(|tabs, _| tabs.equalize()),
            Command::ToggleBroadcast => {
                let _ = self.tabs.toggle_broadcast();
            }
            Command::ClosePane => self.change(|tabs, _| {
                let focused = tabs.focused();
                focused.map_or(Change::NONE, |pane| tabs.close(pane))
            }),

            Command::NewTab => self.change(Tabs::new_tab),
            Command::NextTab => self.change(|tabs, _| tabs.next_tab()),
            Command::PreviousTab => self.change(|tabs, _| tabs.previous_tab()),
            Command::CloseTab => self.change(|tabs, _| tabs.close_tab()),
            Command::RenameTab => self.ask_tab_name(),
            Command::SetTabColor => self.choose_tab_color(),
            Command::MoveTabLeft => self.moved_tab(Tabs::move_tab_left),
            Command::MoveTabRight => self.moved_tab(Tabs::move_tab_right),
            Command::GoToTab(place) => {
                let tab = usize::from(place).checked_sub(1);
                self.change(|tabs, _| tab.map_or(Change::NONE, |tab| tabs.select_tab(tab)));
            }
            Command::ToggleLastTab => self.change(|tabs, _| tabs.toggle_last_tab()),
            Command::CloseOtherTabs => self.change(|tabs, _| tabs.close_other_tabs()),
            Command::CloseTabsToTheRight => self.change(|tabs, _| tabs.close_tabs_to_the_right()),
            Command::CloseTabsToTheLeft => self.change(|tabs, _| tabs.close_tabs_to_the_left()),
            Command::TabMenu => self.open_tab_menu(),
            Command::ToggleNotifyOnActivity => self.toggle_notify_on_activity(),
            Command::ToggleNotifyWhenDone => self.toggle_notify_when_done(),
            Command::ChooseProfile => self.choose_profile(),
            Command::DuplicateTab => self.duplicate_tab(),
            Command::RestartPane => self.restart_pane(),
            Command::TogglePinTab => self.moved_tab(Tabs::toggle_pin_tab),
            Command::ExplodeTab => self.change(|tabs, _| tabs.explode_tab()),
            Command::CombineTabs => self.change(|tabs, _| tabs.combine_tabs()),
            Command::SwitchProfile => self.choose_switch_profile(),
            Command::NewProfile => self.new_profile(),
            Command::EditProfile => self.choose_profile_to_edit(),
            Command::DeleteProfile => self.choose_profile_to_delete(),
            Command::SaveProfile => self.save_pane_profile(),
            Command::ToggleBroadcastAll => self.broadcast_all = !self.broadcast_all,
            Command::ReopenClosedTab => self.reopen_closed_tab(),

            Command::IncreaseFontSize => self.set_font_px(self.font_px + FONT_PX_STEP),
            Command::DecreaseFontSize => self.set_font_px(self.font_px - FONT_PX_STEP),
            Command::ResetFontSize => self.set_font_px(self.usual_font_px),

            Command::ToggleAlwaysOnTop => self.ask_window(WindowRequest::ToggleAlwaysOnTop),
            Command::ToggleFullscreen => self.ask_window(WindowRequest::ToggleFullscreen),
            Command::ToggleGitPanel => self.toggle_git_panel(),
            Command::NewWindow => self.ask_window(WindowRequest::NewWindow),
            Command::MoveTabToNewWindow => self.ask_tab_to_new_window(),
            Command::OpenSettings => self.open_settings(),
            Command::OpenConfigFile => self.ask_window(WindowRequest::OpenSettings),

            Command::Quit => self.quit = true,
        }
        // A command may have changed the mode, and with it all of the
        // overlay and what the tab is called.
        self.overlay_stale = true;
        self.titles_stale = true;
    }

    /// Moves the line `separator`, one of those between the panes on show
    /// that [`Session::scene`] has given, to the cell (column, row) `to`,
    /// which is where a pointer that drags it is, as far as the panes on
    /// either side of it allow. Returns where the line is after that: the
    /// area to give this the next time, while the drag goes on. It is
    /// `separator` itself if the line did not move, which it does not if
    /// there is no such line or the tab is zoomed.
    ///
    /// The panes are given their new cells and their terminals the sizes of
    /// those, as they are by the keys that move a line.
    pub fn drag_separator(&mut self, separator: Area, to: (u16, u16)) -> Area {
        let grid = self.shared_grid();
        let mut now = separator;
        self.change(|tabs, _| {
            let (change, area) = tabs.drag_separator(grid, separator, to);
            now = area;
            change
        });
        now
    }

    /// Shows the tab at `index`, counted from 0 in the order of
    /// [`Session::tab_titles`], which is what a click on a tab asks for.
    /// Does nothing if that tab is the one on show, or there is no such
    /// tab.
    pub fn select_tab(&mut self, index: usize) {
        self.change(|tabs, _| tabs.select_tab(index));
    }

    /// Closes the tab at `index`, counted from 0 in the order of
    /// [`Session::tab_titles`], with every pane in it, which is what a click
    /// on the button that closes it asks for. The tab on show stays on show
    /// unless it is the one that goes. Does nothing if there is no such tab.
    pub fn close_tab_at(&mut self, index: usize) {
        self.change(|tabs, _| tabs.close_tab_at(index));
    }

    /// Moves the tab at `from` to `to`, counted as for
    /// [`Session::close_tab_at`], and the tabs between them one place the
    /// other way, which is what dragging a tab along the strip asks for. The
    /// tab on show stays on show. Does nothing if either place has no tab or
    /// they are the same.
    pub fn move_tab(&mut self, from: usize, to: usize) {
        self.moved_tab(|tabs| tabs.move_tab(from, to));
    }

    /// Does `moving`, which moves a tab and says whether it did.
    fn moved_tab(&mut self, moving: impl FnOnce(&mut Tabs) -> bool) {
        if moving(&mut self.tabs) {
            self.titles_stale = true;
            self.touch();
        }
    }

    /// Gives the keyboard to `pane`, one of the panes on show, which is
    /// what a click in it asks for. The focus moves as it does by the
    /// commands that move it, with all that follows from that: the mode
    /// stays, normal mode starts over in `pane` without the selection or
    /// the search it had, hint mode or a list that is up is taken down, and
    /// a notice goes along.
    ///
    /// Does nothing if `pane` has the keyboard already, whatever is up over
    /// it, or is not a pane of the tab on show.
    pub fn focus_pane(&mut self, pane: PaneId) {
        self.change(|tabs, _| tabs.focus(pane));
    }

    /// Notes that `pane` has output to apply or that its shell has exited,
    /// which is what the wake from its reader thread says. Either is seen
    /// to by [`Session::pump`].
    pub fn woken(&mut self, pane: PaneId) {
        self.panes.woken(pane);
        self.signals.hear(pane);
    }

    /// True while there is something for [`Session::pump`] to do: a pane
    /// was woken, has more output than was applied, or plays a recording of
    /// which something has come due.
    pub fn has_output(&self) -> bool {
        self.panes.has_output()
    }

    /// Applies waiting output of the shells for about `budget`, and returns
    /// true if there is more to apply: pump again soon then, after seeing
    /// to whatever else has come up.
    ///
    /// The panes take turns at it, whether they are on show or not, so one
    /// that prints without end does not hold up another
    /// ([`Panes::pump`]). A pane that has ended, which is one whose shell
    /// has exited, is closed as the command that closes a pane would close
    /// it. In normal mode the view is kept on the cursor. What a pane has
    /// to tell the user by now is shown as a notice.
    ///
    /// A recording that is played is fed to its terminal here too, as far
    /// as it has come due, and takes its turns like the output of a shell.
    pub fn pump(&mut self, budget: Duration) -> bool {
        let focused = self.tabs.focused();
        let (mut in_focus, mut ended, mut news) = (false, Vec::new(), Vec::new());
        let mut rang = Vec::new();
        // The panes of tabs that are not shown that printed something. What
        // a pane on show changed is for [`Session::take_changed`] to find.
        let (tabs, mut printed) = (&self.tabs, Vec::new());
        let (remember, now) = (&mut self.remember, Instant::now());
        let more = self.panes.pump(budget, |pane| {
            in_focus |= Some(pane.id()) == focused;
            // A shell that has changed directory changes what is remembered.
            remember.saw_directory(pane.id(), pane.terminal().working_directory(), now);
            if pane.has_ended() {
                ended.push(pane.id());
            }
            pane.take_news(&mut news);
            // What a recording plays is not the bell of a shell. The bell is
            // taken whichever way it is set, so that it is not rung later.
            if pane.takes_text() && pane.terminal_mut().take_bell() {
                rang.push(pane.id());
            }
            if tabs.tab_of(pane.id()) != tabs.active() && pane.take_changed() {
                printed.push(pane.id());
            }
        });
        for pane in printed {
            let _ = self.tabs.note_output(pane);
        }
        for pane in rang {
            self.ring(pane);
        }
        // Any of the shells may have set another title, a recording that is
        // made has grown with what was applied, and one that is played has
        // moved on.
        self.titles_stale = true;
        if in_focus {
            self.terminal_changed();
        }
        if !news.is_empty() {
            self.notify(news);
        }
        for pane in ended {
            self.change(|tabs, _| tabs.close(pane));
        }
        more
    }

    /// When [`Session::pump`] next has something to do that nobody is
    /// woken for, which is when to pump unasked: a recording that is played
    /// has something to show by then. Also when [`Session::mouse_tick`] has
    /// the view scroll by itself, which it does while text is marked by a
    /// pointer that is held above or below its pane. `None` while neither
    /// is so, and so for a session of shells alone with the mouse at rest.
    pub fn due(&self) -> Option<Instant> {
        earlier(
            earlier(
                earlier(self.panes.due(), self.signals_due()),
                self.mouse_due(),
            ),
            self.remember.due(),
        )
    }

    /// Says how many cells the window has for its panes: `grid`, or
    /// `beside_panel` in a tab that has a git panel. Those on show are
    /// laid out in them again, and their terminals and shells are given the
    /// sizes that come of it. A pane that a small grid has no room for is
    /// not shown, and keeps the size it has.
    ///
    /// The panes of the other tabs are left as they are until their tab is
    /// shown: both are told at once, so that those of a tab get the size they
    /// are to have as it is, and no other on the way. Does nothing if the
    /// cells of the tab on show are those it has.
    pub fn resize(&mut self, grid: Size, beside_panel: Size) {
        let before = self.shared_grid();
        (self.grid, self.grid_beside_panel) = (grid, beside_panel);
        if self.shared_grid() != before {
            self.room_changed();
        }
    }

    /// The cells that the panes on show share.
    fn shared_grid(&self) -> Size {
        if self.tabs.git_panel().is_some() {
            self.grid_beside_panel
        } else {
            self.grid
        }
    }

    /// Follows a change of [`Session::shared_grid`] in the tab on show.
    fn room_changed(&mut self) {
        self.lay_out();
        self.terminal_changed();
        // A pane that plays a recording says in its title whether it
        // has room for all of it.
        self.titles_stale = true;
    }

    /// Whether the picture of a terminal on show may have changed since
    /// this was last asked, as [`Pane::take_changed`] tells it. What is
    /// shown around the terminals and over them is not part of that: ask
    /// what was drawn about [`Session::scene`].
    pub fn take_changed(&mut self) -> bool {
        let mut changed = false;
        for (pane, _) in self.panes.shown_mut() {
            changed |= pane.take_changed();
        }
        changed
    }

    /// What the window is to show below its strip: the panes of the active
    /// tab, each as a draw takes it with its terminal, and the areas of the
    /// lines between them. A pane that the grid has no room for is left
    /// out. A terminal is mutable because drawing it takes its damage, and
    /// for nothing else.
    ///
    /// `active` says whether the window has the keyboard. If it has not,
    /// no pane has it either.
    ///
    /// This is cheap enough to ask for after every event, to compare with
    /// what was drawn. It hands out what was worked out when the model or
    /// the grid last changed, and the panes come in the same order each
    /// time; nothing is looked up or built for it.
    pub fn scene(
        &mut self,
        active: bool,
    ) -> (impl Iterator<Item = (PaneView<'_>, &mut Terminal)>, &[Area]) {
        self.overlay();
        let (focused, overlay) = (self.tabs.focused(), &self.overlay);
        let zoomed = self.tabs.is_zoomed();
        let broadcasting = self.is_broadcasting();
        // The shell's cursor is drawn where neither normal mode nor a modal
        // has one of its own.
        let own_cursor = self.normal.is_none() && self.modal.is_none();
        let signals = &self.signals;
        let panes = self.panes.shown_mut().map(move |(pane, area)| {
            let id = pane.id();
            let has_focus = Some(id) == focused;
            // Only a pane that a typed key reaches is set apart. The
            // focused one is, and the zoomed pane is the focused one.
            let broadcast = active && broadcasting && pane.takes_text();
            let cursor = if has_focus && active && own_cursor {
                signals.look(&pane.terminal().cursor())
            } else {
                CursorLook::default()
            };
            let (theme, terminal) = pane.drawn();
            let view = PaneView {
                id,
                area,
                overlay: if has_focus { overlay } else { &NO_OVERLAY },
                focused: has_focus && active,
                broadcast,
                zoomed: active && zoomed && has_focus,
                theme,
                cursor,
                flash: signals.is_flashing(id),
            };
            (view, terminal)
        });
        (panes, &self.separators)
    }

    /// What the window should show over the focused pane: the cursor of
    /// normal mode, the selection, the matches of a search and its prompt,
    /// of which there are none in insert mode, and in any mode the labels
    /// of hint mode or the list of the palette, and the notice that is up.
    ///
    /// This is cheap to ask for after every event. The overlay is worked
    /// out again only once something it depends on has changed, which is a
    /// command, a key press in the prompt or in a modal, output from the
    /// pane's shell, a resize, the focus moving or a notice that comes or
    /// goes; otherwise the one from before is handed out as it is.
    pub fn overlay(&mut self) -> &Overlay {
        if mem::take(&mut self.overlay_stale) {
            let pane = self.tabs.focused().and_then(|pane| self.panes.get(pane));
            match (&mut self.normal, pane) {
                (Some(normal), Some(pane)) => normal.overlay(pane.terminal(), &mut self.overlay),
                _ => self.overlay = Overlay::default(),
            }
            // What the mouse marked is drawn as the selection of visual mode
            // is, and does not change the mode.
            if let Some(pane) = pane {
                self.mouse.highlight(pane, &mut self.overlay);
            }
            // Normal mode has nothing of the kind, and so leaves what a
            // modal put there before.
            match (&mut self.modal, pane) {
                (Some(modal), Some(pane)) => {
                    self.overlay.patches.clear();
                    modal.overlay(pane.terminal(), &mut self.overlay);
                }
                _ => self.overlay.patches = Patches::new(),
            }
            self.overlay.notice.clone_from(&self.notice);
        }
        &self.overlay
    }

    /// The mode the keyboard is in. Visual mode is normal mode with a
    /// selection.
    pub fn mode(&self) -> Mode {
        match &self.normal {
            None => Mode::Insert,
            Some(normal) if normal.selection().is_some() => Mode::Visual,
            Some(_) => Mode::Normal,
        }
    }

    /// True while what is typed is text and not keys for the bindings: in
    /// insert mode, where it goes to the shell, while a search is being
    /// typed, and while the palette is up. That is when an input method has
    /// something to compose. It has not in hint mode, whatever the mode
    /// beneath it: the keys of a label are keys. Nor has it in a pane that
    /// plays a recording, where insert mode is the keys of the player.
    pub fn takes_text(&self) -> bool {
        match (&self.modal, &self.normal) {
            (Some(modal), _) => modal.takes_text(),
            (None, Some(normal)) => normal.is_prompting(),
            (None, None) => {
                let focused = self.tabs.focused();
                let pane = focused.and_then(|pane| self.panes.get(pane));
                pane.is_none_or(Pane::takes_text)
            }
        }
    }

    /// The font size the user has chosen, in pixels per em on a display at
    /// 100% scale.
    pub fn font_px(&self) -> f32 {
        self.font_px
    }

    /// What each tab is called, from the first: the name the user gave it,
    /// or else what its focused pane is called ([`Pane::title`]), which is
    /// the title that its shell has set or the program's name, and for the
    /// active tab the mode after that when it is not insert. A tab with a
    /// pane that is being recorded starts with the mark of that, whichever
    /// of its panes it is.
    ///
    /// This is cheap to ask for after every event: the names are worked out
    /// again only once something they depend on may have changed.
    pub fn tab_titles(&mut self) -> &[String] {
        if mem::take(&mut self.titles_stale) {
            let active = self.tabs.active();
            let mode = self.normal.as_ref().map(|normal| match normal.selection() {
                None => "NORMAL",
                Some(Selection::Chars) => "VISUAL",
                Some(Selection::Lines) => "VISUAL LINE",
            });
            let focuses = self.tabs.tab_focuses();
            // The names of before give their memory to those of now.
            self.titles.resize_with(focuses.len(), String::new);
            let marks = self.tabs.tab_marks();
            for (title, ((tab, pane), mark)) in
                self.titles.iter_mut().zip(focuses.enumerate().zip(marks))
            {
                title.clear();
                match (mark.name, self.panes.get(pane)) {
                    (Some(name), _) => title.push_str(name),
                    (None, Some(pane)) => pane.title(title),
                    // A pane that is held back is called what it is to run.
                    (None, None) => {
                        let held = self.remember.held(pane);
                        let profile = held.and_then(|start| start.profile.as_ref());
                        let name = profile.map(Profile::shown_name);
                        let name = name.as_deref().filter(|name| !name.is_empty());
                        title.push_str(name.unwrap_or(UNTITLED));
                    }
                }
                if let Some(mode) = mode.filter(|_| Some(tab) == active) {
                    title.extend([" [", mode, "]"]);
                }
            }
            self.mark_recorded_tabs();
        }
        &self.titles
    }

    /// What each tab shows, from the first, for the strip to draw: its
    /// title as [`Session::tab_titles`] has it, its colour, whether it has
    /// had activity, how far along the work in its focused pane is, as the
    /// program there has told the terminal, and its number if `numbers`
    /// says so.
    pub fn tab_looks(&mut self, numbers: bool) -> impl Iterator<Item = TabLook<'_>> {
        // Brings the titles up to date.
        let _ = self.tab_titles();
        let panes = &self.panes;
        let progress = |pane: PaneId| {
            let progress = panes.get(pane)?.terminal().progress()?;
            Some(match progress.state {
                ProgressState::Indeterminate => Progress::Indeterminate,
                _ => Progress::Percent(progress.percent),
            })
        };
        let marks = self.tabs.tab_marks();
        let focuses = self.tabs.tab_focuses();
        let tabs = self.titles.iter().zip(marks).zip(focuses);
        tabs.map(move |((title, mark), pane)| TabLook {
            title,
            number: numbers,
            color: mark.color,
            activity: mark.activity,
            progress: progress(pane),
            pinned: mark.pinned,
        })
    }

    /// Which of [`Session::tab_titles`] is the active tab's, counted from
    /// 0.
    pub fn active_tab(&self) -> usize {
        self.tabs.active().unwrap_or(0)
    }

    /// What the window should be called: what its active tab is.
    pub fn title(&mut self) -> &str {
        let active = self.active_tab();
        let title = self.tab_titles().get(active);
        title.map_or(UNTITLED, String::as_str)
    }

    /// True once there is nothing left to show: the user asked to quit, or
    /// the last pane has closed.
    pub fn is_over(&self) -> bool {
        self.quit || self.tabs.is_empty()
    }

    /// Ends every shell and waits for them to be gone, those of the panes
    /// that closed earlier among them. Returns false if that took longer
    /// than `timeout`.
    ///
    /// Call this before the process exits: a shell that is still on its way
    /// out then is left running.
    pub fn close(self, timeout: Duration) -> bool {
        self.panes.close(timeout)
    }

    /// Tells every shell to end, as [`Session::close`] does, without waiting
    /// for any: for a window that is closed while the program goes on, and
    /// whose shells are waited for before the program ends, with those of
    /// the other windows, so that all of them go at the same time.
    pub fn end_all(self) -> Vec<Ending> {
        self.panes.end_all()
    }

    /// Does `operation` to the model of tabs and panes, and then all that
    /// follows from what it changed. Whatever opens or closes a pane or
    /// shows another one goes through here: a command, a click, a shell
    /// that has exited.
    ///
    /// `operation` is given the id that a pane it adds has to have. What
    /// follows from the [`Change`] it returns:
    ///
    /// - A pane that was added gets a shell, in a terminal the size of the
    ///   cells it takes. If the window has no room for it, or not for both
    ///   it and the pane it was split off, or the shell cannot be started,
    ///   which is noted on stderr, the operation is taken back: the model
    ///   is as it was, and nothing else happens.
    /// - The shells of the panes that left are ended, without waiting for
    ///   them to be gone. If one of them was being recorded, a notice says
    ///   where its recording is.
    /// - The panes on show are given their cells, and their terminals the
    ///   sizes of those.
    /// - The keyboard follows the focus, by the rules in the module
    ///   documentation, and a modal does not: it is taken down.
    fn change(&mut self, operation: impl FnOnce(&mut Tabs, PaneId) -> Change) {
        self.change_with(Source::Shell, operation);
    }

    /// As [`Session::change`], where a pane that the operation adds is one
    /// whose terminal `source` feeds.
    fn change_with(
        &mut self,
        source: Source<'_>,
        operation: impl FnOnce(&mut Tabs, PaneId) -> Change,
    ) {
        let (tab, focused) = (self.tabs.active(), self.tabs.focused());
        let zoomed = self.tabs.is_zoomed();
        let change = operation(&mut self.tabs, self.panes.next_id());
        if let Some(new) = change.opened
            && !self.start(new, change.divided, source)
        {
            // Closing the pane puts back all that a split changed. After a
            // new tab it leaves the tab next to it on show, which need not
            // be the one that was.
            let _ = self.tabs.close(new);
            // The tab that never was is not one that was closed.
            let _ = self.tabs.take_closed();
            if let Some(tab) = tab {
                let _ = self.tabs.select_tab(tab);
            }
            // A split ends the zoom of its tab, and taking it back does
            // not give the zoom back.
            if zoomed && !self.tabs.is_zoomed() {
                let _ = self.tabs.toggle_zoom();
            }
            return;
        }
        self.bury_closed();
        let mut told = Vec::new();
        for &pane in &change.closed {
            self.remember.forget(pane);
            told.extend(self.panes.end(pane));
            self.signals.forget(pane);
        }
        if !told.is_empty() {
            self.notify(told);
        }
        if change.layout {
            self.lay_out();
        }
        if change.focus {
            self.modal = None;
            // What the mouse marked was in the pane that lost the focus, and
            // the programs of the two panes are told of the move.
            self.drop_marked();
            self.report_focus_moved(focused, self.tabs.focused());
            // What leaving normal mode does to a pane is done to the one
            // the focus leaves, if it is still there.
            if let Some(left) = focused.and_then(|pane| self.panes.get_mut(pane)) {
                left.scroll_to_bottom();
            }
            let was_normal = self.normal.take().is_some();
            if was_normal && change.opened.is_none() {
                self.enter_normal(None);
            }
        }
        // The focused pane may have another size, or be another pane.
        self.terminal_changed();
        self.overlay_stale = true;
        self.titles_stale = true;
        if change != Change::NONE {
            self.touch();
        }
    }

    /// Starts `new`, a pane that the model has just been given, with what
    /// `source` says feeds its terminal, at the size of the cells the pane
    /// takes. `divided` is the pane it was split off, if it was split off
    /// one. Returns false if there is to be no such pane: the window has no
    /// room for it, or has room for only one of the two, or its shell
    /// cannot be started, which is noted on stderr.
    fn start(&mut self, new: PaneId, divided: Option<PaneId>, source: Source<'_>) -> bool {
        let layout = self.tabs.layout(self.shared_grid());
        // Of two halves it has no room for, the model shows the one above
        // or on the left, and that can be the new pane.
        let beside = divided.is_none_or(|pane| layout.area(pane).is_some());
        let Some(area) = layout.area(new).filter(|_| beside) else {
            return false;
        };
        match self.panes.start(area.size(), source) {
            Ok(started) => {
                debug_assert_eq!(started, new);
                true
            }
            Err(why) => {
                // A release build has no console to say it on.
                eprintln!("ferterm: {why}");
                self.notify(vec![why]);
                false
            }
        }
    }

    /// Works out again where the panes of the active tab go in the grid,
    /// and gives each the size of its cells. Due when the model says its
    /// layout changed, and when the grid has.
    fn lay_out(&mut self) {
        let layout = self.tabs.layout(self.shared_grid());
        let failed = self.start_waiting(&layout.panes);
        self.panes.show(&layout.panes);
        self.separators.clear();
        let lines = layout.separators.iter().map(|separator| separator.area);
        self.separators.extend(lines);
        // A pane with no shell is no pane. It goes once the layout is in
        // place, as the model is changed again by it.
        for pane in failed {
            self.change(|tabs, _| tabs.close(pane));
        }
    }

    /// Takes down the notice that is up, if one is.
    fn drop_notice(&mut self) {
        if !self.notice.is_empty() {
            self.notice.clear();
            self.overlay_stale = true;
        }
    }

    /// The pane the keyboard is for, and with it what normal mode has
    /// there, which is `None` in insert mode: each is changed in view of
    /// the other. No pane at all only once the last one has closed.
    fn focus(&mut self) -> Option<(&mut Pane, &mut Option<Normal>)> {
        let pane = self.panes.get_mut(self.tabs.focused()?)?;
        Some((pane, &mut self.normal))
    }

    /// Enters normal mode in the focused pane, unless the keyboard is in
    /// it already, with its cursor on the shell's cursor. Either way the
    /// mode is then given `selection`: one of that kind is started at the
    /// cursor, or the one there is dropped.
    fn enter_normal(&mut self, selection: Option<Selection>) {
        let Some((pane, normal)) = self.focus() else {
            return;
        };
        let normal = normal.get_or_insert_with(|| Normal::enter(pane.terminal()));
        match selection {
            Some(kind) => normal.select(kind),
            None => normal.deselect(),
        }
    }

    /// Leaves normal mode with all that belongs to it, the cursor, the
    /// selection and the search, and returns the view of the focused pane
    /// to the live screen.
    fn enter_insert(&mut self) {
        self.normal = None;
        if let Some((pane, _)) = self.focus() {
            pane.scroll_to_bottom();
        }
    }

    /// Lets normal mode do something with the terminal of the focused pane
    /// as it is, and then scrolls the view by the least that shows its
    /// cursor. Does nothing in insert mode.
    ///
    /// Everything that can move that cursor goes through here, which is
    /// what keeps it in view.
    fn browse(&mut self, act: impl FnOnce(&mut Normal, &Terminal)) {
        let Some((pane, Some(normal))) = self.focus() else {
            return;
        };
        act(normal, pane.terminal());
        let lines = normal.reveal(pane.terminal());
        if lines != 0 {
            pane.scroll(lines);
        }
        // A selection of which nothing is left is dropped, and the mode is
        // then another.
        self.overlay_stale = true;
        self.titles_stale = true;
    }

    /// Brings normal mode in line with a terminal that has changed under
    /// it: lines may have left, and the cursor's line may no longer be in
    /// view. Then the modal, which is over what the view shows once normal
    /// mode has had it scrolled.
    fn terminal_changed(&mut self) {
        self.browse(|_, _| {});
        let pane = self.tabs.focused().and_then(|pane| self.panes.get(pane));
        // What the mouse marked stays with its text, and is dropped with it.
        if let Some(pane) = pane
            && self.mouse.anchor(pane)
        {
            self.overlay_stale = true;
        }
        if let (Some(modal), Some(pane)) = (&mut self.modal, pane) {
            let became = modal.terminal_changed(pane.terminal());
            self.follow(became);
        }
    }

    /// Does what a modal said became of it, after a key press or a change
    /// of the terminal under it.
    fn follow(&mut self, became: modal::Outcome) {
        match became {
            modal::Outcome::Stay => {}
            modal::Outcome::Leave => self.modal = None,
            modal::Outcome::Tell(what) => {
                self.modal = None;
                self.notify(vec![what]);
            }
            modal::Outcome::Run(command) => self.execute(command),
            modal::Outcome::Play(file) => {
                self.modal = None;
                self.play(&file);
            }
            modal::Outcome::Launch(profile) => {
                self.modal = None;
                self.launch(&profile);
            }
            modal::Outcome::Connect(run) => {
                self.modal = None;
                let profile = self.catalog.connect(run);
                self.launch(&profile);
            }
            modal::Outcome::Switch(profile) => {
                self.modal = None;
                self.switch_to(&profile);
            }
            modal::Outcome::SwitchConnect(run) => {
                self.modal = None;
                let profile = self.catalog.connect(run);
                self.switch_to(&profile);
            }
            modal::Outcome::RenameTab(name) => {
                self.modal = None;
                self.rename_active_tab(&name);
                self.titles_stale = true;
            }
            modal::Outcome::TabColor(color) => {
                self.modal = None;
                self.color_active_tab(color);
            }
            modal::Outcome::SaveOutput(path) => {
                self.modal = None;
                self.save_output(&path);
            }
            modal::Outcome::Scheme(scheme) => {
                self.modal = None;
                self.keep_scheme(scheme);
            }
            modal::Outcome::Paste(text) => {
                self.modal = None;
                self.send_paste(&text);
            }
            modal::Outcome::NewProfile => {
                self.modal = None;
                self.new_profile();
            }
            modal::Outcome::EditProfile(profile) => {
                self.modal = None;
                self.edit_profile(&profile);
            }
            modal::Outcome::SaveConnection(run) => {
                self.modal = None;
                self.save_connection(run);
            }
            modal::Outcome::AskDeleteProfile(name) => {
                self.modal = None;
                self.ask_to_delete_profile(name);
            }
            modal::Outcome::DeleteProfile(name) => {
                self.modal = None;
                self.delete_profile(name);
            }
            modal::Outcome::SaveProfile { replacing, profile } => {
                self.modal = None;
                self.save_profile(replacing, profile);
            }
        }
        // Whatever it was, the modal may show something else now.
        self.overlay_stale = true;
    }

    /// Starts hint mode over the focused pane, to do `action` with the
    /// hint that is picked. Where the pane shows nothing to label, the
    /// user is told so instead.
    fn hint(&mut self, action: HintAction) {
        let Some(pane) = self.tabs.focused().and_then(|pane| self.panes.get(pane)) else {
            return;
        };
        match Hinting::start(action, &self.hint_alphabet, pane.terminal()) {
            Ok(hinting) => self.modal = Some(Box::new(hinting)),
            Err(nothing) => self.notify(vec![nothing.to_owned()]),
        }
    }

    /// Opens the palette over the focused pane, with the keys each command
    /// has in the mode the keyboard is in.
    fn open_palette(&mut self) {
        let Some(pane) = self.tabs.focused().and_then(|pane| self.panes.get(pane)) else {
            return;
        };
        let bindings = self.keymap.bindings(self.mode());
        let choosing = Choosing::commands(&bindings, pane.terminal());
        self.modal = Some(Box::new(choosing));
    }

    /// Scrolls the view of the focused pane by `amount`. In normal mode the
    /// cursor goes along, as [`Normal::scroll`] describes.
    fn scroll(&mut self, scroll: Scroll, amount: ScrollAmount) {
        let Some((pane, normal)) = self.focus() else {
            return;
        };
        let terminal = pane.terminal();
        let lines = match normal {
            Some(normal) => normal.scroll(scroll, amount, terminal),
            None => scroll.lines(amount, terminal.size().rows),
        };
        if lines != 0 {
            pane.scroll(lines);
        }
    }

    /// Puts the text of the selection on the clipboard, and says whether it
    /// is there now. It is not when there is no selection, as in insert
    /// mode, and when the clipboard cannot be written, which is noted on
    /// stderr and changes nothing.
    ///
    /// What the mouse marked is the selection if it has marked any, in any
    /// mode, and otherwise it is that of visual mode.
    fn copy_selection(&mut self) -> bool {
        if let Some(copied) = self.copy_marked() {
            return copied;
        }
        let Some((pane, Some(normal))) = self.focus() else {
            return false;
        };
        let Some(text) = normal.selected_text(pane.terminal()) else {
            return false;
        };
        match clipboard::set_text(&text) {
            Ok(()) => true,
            Err(error) => {
                eprintln!("ferterm: cannot copy to the clipboard: {error}");
                false
            }
        }
    }

    /// Sends the text on the clipboard to the shell of the focused pane as
    /// a paste and enters insert mode, where the user sees it arrive and
    /// can go on typing. With no text on the clipboard nothing happens, nor
    /// when the clipboard cannot be read, which is noted on stderr. In a tab
    /// that broadcasts the other shells are sent the paste too, each as its
    /// terminal asks for pastes to be, whatever mode this was done from.
    /// What is done to the text first, and when the user is asked, is in
    /// [`Session::paste_text`].
    fn paste(&mut self) {
        match clipboard::get_text() {
            Ok(text) if text.is_empty() => {}
            Ok(text) => self.paste_text(&text),
            Err(error) => eprintln!("ferterm: cannot paste from the clipboard: {error}"),
        }
    }

    fn set_font_px(&mut self, font_px: f32) {
        let sizes = config::Font::SIZES;
        self.font_px = font_px.clamp(*sizes.start(), *sizes.end());
    }
}

#[cfg(test)]
mod tests {
    use super::super::frame::{Highlight, HighlightKind};
    use super::super::hints::ALPHABET;
    use super::super::pane::tests::{TIMEOUT, rows, screen};
    use super::super::panes::tests::{Shells, spawner};
    use super::*;
    use crate::command::Direction::{Down, Left, Right, Up};
    use crate::command::Motion;
    use std::time::Instant;

    mod arranging;
    mod extras;
    mod git_panel;
    mod modal;
    mod mouse;
    mod moving;
    mod page;
    mod panes;
    mod paste;
    mod playing;
    mod profile_changes;
    mod profiles;
    mod recording;
    mod remembering;
    mod scheme;
    mod settings;
    mod signals;
    mod tabs;
    mod window;

    const NO_MODS: Mods = Mods::empty();

    /// The cells that the sessions of these tests have for their panes.
    const GRID: Size = Size::new(80, 24);

    /// A grid small enough to draw in a test: the panes of two splits are
    /// ten cells across and three down.
    const SMALL: Size = Size::new(21, 7);

    /// The font size the sessions of these tests start with.
    const FONT_PX: f32 = 16.0;

    const TO_NORMAL: Command = Command::EnterMode(Mode::Normal);

    /// A session with `cmd.exe` in its one pane and the built-in bindings,
    /// and what its panes are started with.
    fn session() -> (Session, Shells) {
        session_in(GRID)
    }

    /// As `session`, in a window with `grid` cells for its panes.
    fn session_in(grid: Size) -> (Session, Shells) {
        let (spawn, shells) = spawner();
        let session = Session::new(grid, spawn, Keymap::default(), FONT_PX, ALPHABET, nowhere());
        (session.unwrap(), shells)
    }

    /// No folder for recordings, which is what the sessions of these tests
    /// have unless a test is about recording: nothing is ever written.
    fn nowhere() -> Recordings {
        Recordings::new(None)
    }

    /// The pane the keyboard is for.
    fn pane(session: &Session) -> &Pane {
        let focused = session.tabs.focused().expect("no pane is left");
        session.panes.get(focused).unwrap()
    }

    fn pane_mut(session: &mut Session) -> &mut Pane {
        session.focus().expect("no pane is left").0
    }

    /// The pane with this number, wherever it is.
    fn pane_of(session: &mut Session, number: u32) -> &mut Pane {
        let pane = session.panes.get_mut(PaneId(number));
        pane.unwrap_or_else(|| panic!("pane {number} is not open"))
    }

    fn is_open(session: &Session, number: u32) -> bool {
        session.panes.get(PaneId(number)).is_some()
    }

    /// What the session has on show, as text: a string for each row of its
    /// grid, in which a cell of a pane shows the pane's number and a cell
    /// of a line between panes shows `|` or `-`. A cell that nothing is
    /// shown in is a `?`.
    ///
    /// Fails the test if two things are shown in one cell, or the terminal
    /// of a pane is not the size of the pane's cells.
    fn drawn(session: &mut Session) -> Vec<String> {
        let grid = session.grid;
        let mut cells = vec![vec!['?'; usize::from(grid.cols)]; usize::from(grid.rows)];
        let mut paint = |area: Area, mark: char| {
            for row in area.row..area.row + area.rows {
                for col in area.col..area.col + area.cols {
                    let cell = &mut cells[usize::from(row)][usize::from(col)];
                    assert_eq!(*cell, '?', "column {col} of row {row} is taken twice");
                    *cell = mark;
                }
            }
        };
        let (panes, separators) = session.scene(true);
        for (view, terminal) in panes {
            assert_eq!(terminal.size(), view.area.size(), "{:?}", view.id);
            paint(view.area, char::from_digit(view.id.0, 36).unwrap());
        }
        for &line in separators {
            paint(line, if line.cols == 1 { '|' } else { '-' });
        }
        cells.into_iter().map(String::from_iter).collect()
    }

    /// The number of the pane that is shown as having the keyboard.
    fn focused(session: &mut Session) -> Option<u32> {
        let (panes, _) = session.scene(true);
        let mut focused = panes.filter(|(view, _)| view.focused);
        let first = focused.next().map(|(view, _)| view.id.0);
        assert!(focused.next().is_none(), "two panes have the keyboard");
        first
    }

    /// A session of three panes in `SMALL`, in insert mode in the last:
    ///
    /// ```text
    /// 0000000000|1111111111
    /// 0000000000|1111111111
    /// 0000000000|1111111111
    /// 0000000000|----------
    /// 0000000000|2222222222
    /// 0000000000|2222222222
    /// 0000000000|2222222222
    /// ```
    ///
    /// Each terminal shows something else, as if its shell had printed it,
    /// with the shell's cursor after it: in pane 0 at (3, 0), in pane 1 at
    /// (2, 1) and in pane 2 at (1, 0).
    fn three_panes() -> (Session, Shells) {
        let (mut session, shells) = session_in(SMALL);
        session.execute(Command::Split(Right));
        session.execute(Command::Split(Down));
        for (number, text) in [(0, "abc"), (1, "hello\r\nxy"), (2, "q")] {
            let terminal = pane_of(&mut session, number).terminal_mut();
            terminal.advance(text.as_bytes());
        }
        (session, shells)
    }

    /// Presses the keys that type `text`, which must need no Shift, and then
    /// Enter.
    /// Gives the window `grid` cells for its panes, whether or not the tab on
    /// show has a git panel.
    fn resize(session: &mut Session, grid: Size) {
        session.resize(grid, grid);
    }

    fn type_line(session: &mut Session, text: &str) {
        for c in text.chars() {
            session.key_press(Key::Char(c), NO_MODS);
        }
        session.key_press(Key::Enter, NO_MODS);
    }

    /// Presses the keys of `keys`, which are written as a binding is:
    /// `"g g"`, `"ctrl+u"`, `"? l i n e enter"`.
    fn press(session: &mut Session, keys: &str) {
        for key in keys.split(' ') {
            let press: KeyPress = key.parse().unwrap();
            session.key_press(press.key(), press.mods());
        }
    }

    /// Makes the terminal of the focused pane show `text` as if its shell
    /// had printed it.
    fn print(session: &mut Session, text: &str) {
        pane_mut(session).terminal_mut().advance(text.as_bytes());
        session.terminal_changed();
        session.titles_stale = true;
    }

    /// A session whose terminal has scrolled: `line-0` to `line-99`, one to a
    /// row, of which the 24 rows show `line-77` onwards and a blank last row
    /// with the shell's cursor on it.
    fn scrolled_session() -> Session {
        let (mut session, _shells) = session();
        for line in 0..100 {
            print(&mut session, &format!("line-{line}\r\n"));
        }
        assert_eq!(top_row(&session), "line-77");
        session
    }

    /// A session in normal mode on three lines of text, with its cursor
    /// after the last of them:
    ///
    /// ```text
    /// one two
    /// three
    /// four
    /// ```
    fn session_on_three_lines() -> Session {
        let (mut session, _shells) = session();
        print(&mut session, "one two\r\nthree\r\nfour");
        press(&mut session, "ctrl+shift+space");
        assert_eq!(session.overlay().cursor, Some((4, 2)));
        session
    }

    fn top_row(session: &Session) -> String {
        rows(pane(session))[0].clone()
    }

    /// Where the window is to draw the cursor of normal mode, as (column,
    /// row).
    fn cursor(session: &mut Session) -> Option<(u16, u16)> {
        session.overlay().cursor
    }

    /// Applies the output of the shells through the session on every wake,
    /// the way an event loop does, until `done` says so. Fails the test if
    /// that takes longer than `TIMEOUT`.
    fn pump_until(
        session: &mut Session,
        shells: &Shells,
        what: &str,
        done: impl Fn(&mut Session) -> bool,
    ) {
        let deadline = Instant::now() + TIMEOUT;
        while !done(session) {
            let left = deadline.saturating_duration_since(Instant::now());
            match shells.wakes.recv_timeout(left) {
                Ok(woken) => session.woken(woken),
                Err(_) => panic!("timed out waiting for {what}"),
            }
            while session.pump(Duration::from_millis(4)) {}
        }
    }

    /// Applies output until a row of the focused pane says `line` and
    /// nothing else, which the line that was typed to print it does not.
    fn wait_for_line(session: &mut Session, shells: &Shells, line: &str) {
        pump_until(session, shells, line, |session| {
            rows(pane(session)).iter().any(|row| row == line)
        });
    }

    fn clipboard() -> String {
        clipboard::get_text().unwrap()
    }

    fn close(session: Session) {
        assert!(session.close(TIMEOUT), "a shell outlived its session");
    }

    #[test]
    fn typed_keys_run_a_command_and_exit_ends_the_session() {
        let (mut session, shells) = session();
        type_line(&mut session, "echo marker123");
        wait_for_line(&mut session, &shells, "marker123");
        assert!(!session.is_over());

        // Its one pane closes with the shell, and nothing is left to show.
        type_line(&mut session, "exit");
        let over = |session: &mut Session| session.is_over();
        pump_until(&mut session, &shells, "the shell to exit", over);
        assert_eq!(session.scene(true).0.count(), 0);
        close(session);
    }

    #[test]
    fn keys_reach_the_shell_only_in_insert_mode() {
        let (mut session, shells) = session();
        // The chord that enters normal mode: Ctrl+Shift+Space.
        session.key_press(Key::Char(' '), Mods::CTRL | Mods::SHIFT);
        assert_eq!(session.mode(), Mode::Normal);
        type_line(&mut session, "echo unseen-5");
        session.type_text("echo unseen-6\r");

        // `i` leaves normal mode and is not typed itself.
        session.key_press(Key::Char('i'), NO_MODS);
        assert_eq!(session.mode(), Mode::Insert);
        session.type_text("echo ");
        type_line(&mut session, "seen-7");
        wait_for_line(&mut session, &shells, "seen-7");
        let screen = screen(pane(&session));
        assert!(!screen.contains("unseen"), "{screen}");
        close(session);
    }

    #[test]
    fn shift_reaches_the_shell_with_the_key() {
        let (mut session, shells) = session();
        // In the keymap `G` is the same press with or without Shift; the
        // shell still gets the capital that was typed.
        for (c, mods) in [
            ('e', NO_MODS),
            ('c', NO_MODS),
            ('h', NO_MODS),
            ('o', NO_MODS),
        ] {
            session.key_press(Key::Char(c), mods);
        }
        session.key_press(Key::Char(' '), NO_MODS);
        session.key_press(Key::Char('G'), Mods::SHIFT);
        session.key_press(Key::Char('o'), NO_MODS);
        session.key_press(Key::Enter, NO_MODS);
        wait_for_line(&mut session, &shells, "Go");
        close(session);
    }

    #[test]
    fn the_title_follows_the_shell_and_shows_the_mode() {
        let (mut session, _shells) = session();
        assert_eq!(session.title(), "FerTerm");
        session.execute(Command::EnterMode(Mode::Normal));
        assert_eq!(session.title(), "FerTerm [NORMAL]");

        print(&mut session, "\x1b]0;build log\x07");
        assert_eq!(session.title(), "build log [NORMAL]");
        session.execute(Command::EnterMode(Mode::Visual));
        assert_eq!(session.title(), "build log [VISUAL]");
        session.execute(Command::EnterVisualLine);
        assert_eq!(session.title(), "build log [VISUAL LINE]");
        session.execute(Command::EnterMode(Mode::Insert));
        assert_eq!(session.title(), "build log");
        close(session);
    }

    #[test]
    fn the_mode_is_normal_with_a_cursor_and_visual_with_a_selection() {
        let (mut session, _shells) = session();
        print(&mut session, "abc");
        assert_eq!(session.mode(), Mode::Insert);
        assert_eq!(*session.overlay(), Overlay::default());

        // The cursor starts on the shell's cursor.
        press(&mut session, "ctrl+shift+space");
        assert_eq!(session.mode(), Mode::Normal);
        let expected = Overlay {
            cursor: Some((3, 0)),
            ..Overlay::default()
        };
        assert_eq!(*session.overlay(), expected);

        press(&mut session, "v");
        assert_eq!(session.mode(), Mode::Visual);
        assert_eq!(session.overlay().highlights.len(), 1);
        // `v` and `esc` both end visual mode.
        press(&mut session, "v");
        assert_eq!(session.mode(), Mode::Normal);
        press(&mut session, "V esc");
        assert_eq!(session.mode(), Mode::Normal);
        assert!(session.overlay().highlights.is_empty());

        press(&mut session, "i");
        assert_eq!(session.mode(), Mode::Insert);
        assert_eq!(*session.overlay(), Overlay::default());
        close(session);
    }

    #[test]
    fn visual_mode_can_be_entered_from_insert_mode() {
        let (mut session, _shells) = session();
        print(&mut session, "abc");
        session.execute(Command::EnterMode(Mode::Visual));
        assert_eq!(session.mode(), Mode::Visual);
        assert_eq!(cursor(&mut session), Some((3, 0)));
        session.execute(Command::EnterMode(Mode::Insert));
        session.execute(Command::EnterVisualLine);
        assert_eq!(session.title(), "FerTerm [VISUAL LINE]");
        close(session);
    }

    #[test]
    fn scroll_commands_move_the_view_by_their_amount() {
        let mut session = scrolled_session();
        session.execute(Command::ScrollUp(ScrollAmount::Line));
        assert_eq!(top_row(&session), "line-76");
        session.execute(Command::ScrollUp(ScrollAmount::HalfPage));
        assert_eq!(top_row(&session), "line-64");
        session.execute(Command::ScrollUp(ScrollAmount::Page));
        assert_eq!(top_row(&session), "line-41");

        session.execute(Command::ScrollDown(ScrollAmount::Page));
        assert_eq!(top_row(&session), "line-64");
        session.execute(Command::ScrollDown(ScrollAmount::HalfPage));
        assert_eq!(top_row(&session), "line-76");
        session.execute(Command::ScrollDown(ScrollAmount::Line));
        assert_eq!(top_row(&session), "line-77");
        // The live screen is as far down as it goes.
        session.execute(Command::ScrollDown(ScrollAmount::Page));
        assert_eq!(top_row(&session), "line-77");
        close(session);
    }

    #[test]
    fn the_default_keys_move_the_cursor_and_the_view_follows_it() {
        let mut session = scrolled_session();
        press(&mut session, "ctrl+shift+space");
        assert_eq!(cursor(&mut session), Some((0, 23)));
        press(&mut session, "k");
        assert_eq!(cursor(&mut session), Some((0, 22)));
        assert_eq!(top_row(&session), "line-77");
        // `line-99`: to its end, back a word, and along it.
        press(&mut session, "$");
        assert_eq!(cursor(&mut session), Some((6, 22)));
        press(&mut session, "b");
        assert_eq!(cursor(&mut session), Some((5, 22)));
        press(&mut session, "0 w l e h");
        assert_eq!(cursor(&mut session), Some((5, 22)));

        // `g g` is two presses: the first is held back.
        press(&mut session, "g");
        assert_eq!(top_row(&session), "line-77");
        press(&mut session, "g");
        assert_eq!(top_row(&session), "line-0");
        assert_eq!(cursor(&mut session), Some((0, 0)));
        press(&mut session, "j down right");
        assert_eq!(cursor(&mut session), Some((1, 2)));
        assert_eq!(top_row(&session), "line-0");

        // The newest line with anything on it comes into view at the bottom.
        session.key_press(Key::Char('G'), Mods::SHIFT);
        assert_eq!(cursor(&mut session), Some((0, 23)));
        assert_eq!(top_row(&session), "line-76");
        close(session);
    }

    #[test]
    fn the_scroll_keys_take_the_cursor_of_normal_mode_along() {
        let mut session = scrolled_session();
        press(&mut session, "ctrl+shift+space k k");
        assert_eq!(cursor(&mut session), Some((0, 21)));
        // Half a page: the cursor keeps its row.
        press(&mut session, "ctrl+u");
        assert_eq!(top_row(&session), "line-65");
        assert_eq!(cursor(&mut session), Some((0, 21)));
        press(&mut session, "ctrl+b pageup");
        assert_eq!(top_row(&session), "line-19");
        assert_eq!(cursor(&mut session), Some((0, 21)));
        press(&mut session, "ctrl+f pagedown ctrl+d");
        assert_eq!(top_row(&session), "line-77");
        assert_eq!(cursor(&mut session), Some((0, 21)));

        // A line: the cursor stays on its line until that leaves the view.
        press(&mut session, "ctrl+y");
        assert_eq!(top_row(&session), "line-76");
        assert_eq!(cursor(&mut session), Some((0, 22)));
        press(&mut session, "ctrl+y ctrl+y");
        assert_eq!(top_row(&session), "line-74");
        assert_eq!(cursor(&mut session), Some((0, 23)));
        press(&mut session, "ctrl+e");
        assert_eq!(top_row(&session), "line-75");
        assert_eq!(cursor(&mut session), Some((0, 22)));
        close(session);
    }

    #[test]
    fn cursor_commands_do_nothing_in_insert_mode() {
        let mut session = scrolled_session();
        for command in [
            Command::Move(Motion::Top),
            Command::Move(Motion::Up),
            Command::SearchForward,
            Command::SearchNext,
            Command::Yank,
            Command::Cancel,
        ] {
            session.execute(command);
            assert_eq!(session.mode(), Mode::Insert, "{command:?}");
            assert_eq!(top_row(&session), "line-77", "{command:?}");
            assert_eq!(*session.overlay(), Overlay::default(), "{command:?}");
        }
        assert!(session.takes_text());
        close(session);
    }

    #[test]
    fn entering_insert_mode_returns_to_the_live_screen() {
        let mut session = scrolled_session();
        session.execute(Command::EnterMode(Mode::Normal));
        session.execute(Command::Move(Motion::Top));
        assert_eq!(top_row(&session), "line-0");
        session.execute(Command::EnterMode(Mode::Insert));
        assert_eq!(top_row(&session), "line-77");
        close(session);
    }

    #[test]
    fn entering_insert_mode_drops_the_cursor_the_selection_and_the_search() {
        let mut session = scrolled_session();
        press(&mut session, "ctrl+shift+space ? l i n e - 9 enter V k");
        let overlay = session.overlay();
        assert!(overlay.cursor.is_some() && overlay.highlights.len() > 2);

        session.execute(Command::EnterMode(Mode::Insert));
        assert_eq!(*session.overlay(), Overlay::default());
        // Back in normal mode there is nothing left of either.
        press(&mut session, "ctrl+shift+space n");
        assert_eq!(session.mode(), Mode::Normal);
        assert_eq!(cursor(&mut session), Some((0, 23)));
        assert!(session.overlay().highlights.is_empty());
        close(session);
    }

    #[test]
    fn typing_in_insert_mode_returns_to_the_live_screen() {
        let mut session = scrolled_session();
        // Nothing binds scrolling in insert mode by default, but a command
        // can come from elsewhere.
        session.execute(Command::ScrollUp(ScrollAmount::Page));
        assert_eq!(top_row(&session), "line-54");
        session.key_press(Key::Char('x'), NO_MODS);
        assert_eq!(top_row(&session), "line-77");

        session.execute(Command::ScrollUp(ScrollAmount::Page));
        session.type_text("y");
        assert_eq!(top_row(&session), "line-77");
        close(session);
    }

    #[test]
    fn yank_copies_the_selection_and_returns_to_normal_mode() {
        let mut session = session_on_three_lines();
        press(&mut session, "v h h");
        assert_eq!(session.mode(), Mode::Visual);
        assert_eq!(clipboard(), "");
        press(&mut session, "y");
        assert_eq!(clipboard(), "ur");
        assert_eq!(session.mode(), Mode::Normal);
        assert!(session.overlay().highlights.is_empty());
        assert_eq!(cursor(&mut session), Some((2, 2)));

        // Over several rows, from the start of a line.
        press(&mut session, "v k 0 y");
        assert_eq!(clipboard(), "three\nfou");
        close(session);
    }

    #[test]
    fn a_yanked_line_selection_ends_with_a_line_break() {
        let mut session = session_on_three_lines();
        press(&mut session, "V");
        assert_eq!(session.title(), "FerTerm [VISUAL LINE]");
        press(&mut session, "y");
        assert_eq!(clipboard(), "four\n");
        assert_eq!(session.title(), "FerTerm [NORMAL]");

        press(&mut session, "V k k y");
        assert_eq!(clipboard(), "one two\nthree\nfour\n");
        close(session);
    }

    #[test]
    fn a_long_command_is_copied_whole_from_its_start_to_its_end() {
        let (mut session, _shells) = session();
        // 100 characters on rows of 80: one line of text on two rows.
        let command: String = ('a'..='j').cycle().take(100).collect();
        print(&mut session, &format!("first\r\n{command}\r\nlast"));
        press(&mut session, "ctrl+shift+space k 0 v $ y");
        assert_eq!(clipboard(), command);
        close(session);
    }

    #[test]
    fn yank_without_a_selection_does_nothing() {
        let mut session = session_on_three_lines();
        clipboard::set_text("kept").unwrap();
        press(&mut session, "y");
        assert_eq!(clipboard(), "kept");
        assert_eq!(session.mode(), Mode::Normal);
        close(session);
    }

    #[test]
    fn copy_is_yank_that_keeps_the_selection_and_nothing_in_insert_mode() {
        let (mut session, _shells) = session();
        print(&mut session, "one two\r\nthree\r\nfour");
        clipboard::set_text("kept").unwrap();
        // The chord insert mode binds to it.
        session.key_press(Key::Char('C'), Mods::CTRL | Mods::SHIFT);
        assert_eq!(clipboard(), "kept");
        assert_eq!(session.mode(), Mode::Insert);

        press(&mut session, "ctrl+shift+space v b");
        session.execute(Command::Copy);
        assert_eq!(clipboard(), "four");
        assert_eq!(session.mode(), Mode::Visual);
        assert_eq!(session.overlay().highlights.len(), 1);
        close(session);
    }

    #[test]
    fn paste_in_normal_mode_sends_the_clipboard_and_enters_insert_mode() {
        let (mut session, shells) = session();
        for line in 0..60 {
            print(&mut session, &format!("line-{line}\r\n"));
        }
        // Without the line break at its end, which a paste leaves off: the
        // command is run by the Enter that follows.
        clipboard::set_text("echo pasted-41\r\n").unwrap();
        press(&mut session, "ctrl+shift+space g g");
        assert_eq!(top_row(&session), "line-0");

        press(&mut session, "p");
        assert_eq!(session.mode(), Mode::Insert);
        press(&mut session, "enter");
        assert_eq!(*session.overlay(), Overlay::default());
        assert_eq!(top_row(&session), "line-37", "back on the live screen");
        wait_for_line(&mut session, &shells, "pasted-41");
        // What is typed next goes to the shell.
        type_line(&mut session, "echo after-42");
        wait_for_line(&mut session, &shells, "after-42");
        close(session);
    }

    #[test]
    fn paste_in_insert_mode_sends_the_clipboard() {
        let (mut session, shells) = session();
        clipboard::set_text("echo pasted-43\n").unwrap();
        // The chord insert mode binds to it.
        session.key_press(Key::Char('V'), Mods::CTRL | Mods::SHIFT);
        assert_eq!(session.mode(), Mode::Insert);
        press(&mut session, "enter");
        wait_for_line(&mut session, &shells, "pasted-43");
        close(session);
    }

    #[test]
    fn an_empty_clipboard_pastes_nothing() {
        let mut session = scrolled_session();
        press(&mut session, "ctrl+shift+space g g");
        session.take_changed();
        press(&mut session, "p");
        // Still in normal mode, and the view where it was.
        assert_eq!(session.mode(), Mode::Normal);
        assert_eq!(top_row(&session), "line-0");
        assert!(!session.take_changed());
        close(session);
    }

    #[test]
    fn a_search_is_typed_in_a_prompt_that_takes_every_key() {
        let mut session = scrolled_session();
        press(&mut session, "ctrl+shift+space");
        assert!(!session.takes_text());
        press(&mut session, "/");
        assert_eq!(session.overlay().prompt.as_deref(), Some("/"));
        assert!(session.takes_text());

        // Keys that are bound in normal mode are typed like any other, the
        // one that leaves it and the one that quits among them.
        press(&mut session, "i v g G Z Z ctrl+w ctrl+=");
        assert_eq!(session.overlay().prompt.as_deref(), Some("/ivgGZZ"));
        assert_eq!(session.mode(), Mode::Normal);
        assert!(!session.is_over());
        assert_eq!(session.font_px(), FONT_PX);
        // And so is text from an input method.
        session.type_text("né");
        assert_eq!(session.overlay().prompt.as_deref(), Some("/ivgGZZné"));

        press(&mut session, "backspace backspace");
        assert_eq!(session.overlay().prompt.as_deref(), Some("/ivgGZZ"));
        press(&mut session, "esc");
        assert_eq!(session.overlay().prompt, None);
        assert!(!session.takes_text());
        // The keys are bindings again.
        press(&mut session, "g g");
        assert_eq!(top_row(&session), "line-0");
        // Without a prompt, text from an input method goes nowhere.
        session.type_text("/x");
        assert_eq!(session.overlay().prompt, None);
        close(session);
    }

    #[test]
    fn the_search_keys_jump_between_matches_and_highlight_them() {
        let mut session = scrolled_session();
        // Backwards from the blank last row: `line-99` is on the row above.
        press(&mut session, "ctrl+shift+space ? l i n e - 9 enter");
        assert_eq!(session.overlay().prompt, None);
        assert_eq!(cursor(&mut session), Some((0, 22)));
        let run = |row: u16, kind: HighlightKind| Highlight {
            row,
            cols: 0..=5,
            kind,
        };
        // `line-90` to `line-99` are on rows 13 to 22.
        let mut expected: Vec<Highlight> =
            (13..22).map(|row| run(row, HighlightKind::Match)).collect();
        expected.push(run(22, HighlightKind::CurrentMatch));
        assert_eq!(session.overlay().highlights, expected);

        press(&mut session, "n");
        assert_eq!(cursor(&mut session), Some((0, 21)));
        session.key_press(Key::Char('N'), Mods::SHIFT);
        assert_eq!(cursor(&mut session), Some((0, 22)));
        // Past the newest match the search goes round to the oldest,
        // `line-9`, and the view with it.
        session.key_press(Key::Char('N'), Mods::SHIFT);
        assert_eq!(top_row(&session), "line-9");
        assert_eq!(cursor(&mut session), Some((0, 0)));
        assert_eq!(
            session.overlay().highlights,
            [run(0, HighlightKind::CurrentMatch)]
        );

        // `esc` clears the highlights and leaves the cursor.
        press(&mut session, "esc");
        assert!(session.overlay().highlights.is_empty());
        assert_eq!(cursor(&mut session), Some((0, 0)));
        assert_eq!(session.mode(), Mode::Normal);
        close(session);
    }

    #[test]
    fn a_forward_search_starts_with_a_slash() {
        let mut session = session_on_three_lines();
        press(&mut session, "g g / t enter");
        assert_eq!(cursor(&mut session), Some((4, 0)));
        press(&mut session, "n");
        assert_eq!(cursor(&mut session), Some((0, 1)));
        close(session);
    }

    #[test]
    fn the_overlay_is_worked_out_again_only_when_something_has_changed() {
        let mut session = scrolled_session();
        press(&mut session, "ctrl+shift+space ? l i n e - 9 enter");
        let before = session.overlay().clone();
        assert_eq!(before.highlights.len(), 10);

        // The terminal changes behind the session's back. Nothing has told
        // the session, so it looks at nothing and hands out what it has.
        pane_mut(&mut session).terminal_mut().advance(b"\x1b[2J");
        assert_eq!(*session.overlay(), before);
        let drawn = session.scene(true).0.next().map(|(view, _)| view.overlay);
        assert_eq!(drawn, Some(&before));

        // Told of it, as it is after output, it looks again.
        session.terminal_changed();
        assert!(session.overlay().highlights.is_empty());
        assert_eq!(session.overlay().cursor, before.cursor);
        close(session);
    }

    #[test]
    fn output_from_the_shell_refreshes_the_matches() {
        let (mut session, shells) = session();
        type_line(&mut session, "echo marker-88");
        // None of the shell's output has been applied yet.
        press(&mut session, "ctrl+shift+space / m a r k e r - 8 8 enter");
        assert_eq!(session.mode(), Mode::Normal);
        assert!(session.overlay().highlights.is_empty());

        // The echo arrives, and with it something to highlight. The cursor
        // has not moved: no key was pressed.
        pump_until(&mut session, &shells, "a match", |session| {
            !session.overlay().highlights.is_empty()
        });
        let mut kinds = session.overlay().highlights.iter().map(|run| run.kind);
        assert!(kinds.all(|kind| kind == HighlightKind::Match));
        close(session);
    }

    #[test]
    fn output_in_normal_mode_does_not_take_the_cursor_out_of_view() {
        let mut session = scrolled_session();
        press(&mut session, "ctrl+shift+space");
        assert_eq!(cursor(&mut session), Some((0, 23)));
        // The cursor's line is the one the shell prints on next.
        for line in 0..10 {
            print(&mut session, &format!("more-{line}\r\n"));
        }
        assert_eq!(top_row(&session), "line-87");
        assert_eq!(cursor(&mut session), Some((0, 13)));

        // Its line reaches the top row, and there the view stays.
        for line in 10..40 {
            print(&mut session, &format!("more-{line}\r\n"));
        }
        assert_eq!(top_row(&session), "more-0");
        assert_eq!(cursor(&mut session), Some((0, 0)));
        // Insert mode is back on the live screen.
        press(&mut session, "i");
        assert_eq!(top_row(&session), "more-17");
        close(session);
    }

    #[test]
    fn a_resize_keeps_the_cursor_of_normal_mode_in_view() {
        let mut session = scrolled_session();
        press(&mut session, "ctrl+shift+space g g");
        for _ in 0..20 {
            press(&mut session, "j");
        }
        assert_eq!(cursor(&mut session), Some((0, 20)));
        resize(&mut session, Size::new(80, 10));
        assert_eq!(pane(&session).terminal().size(), Size::new(80, 10));
        assert_eq!(top_row(&session), "line-11");
        assert_eq!(cursor(&mut session), Some((0, 9)));

        // The size it has is no change at all.
        session.take_changed();
        resize(&mut session, Size::new(80, 10));
        assert!(!session.take_changed());
        close(session);
    }

    #[test]
    fn what_the_shell_prints_never_reaches_the_clipboard() {
        let (mut session, _shells) = session();
        clipboard::set_text("kept").unwrap();
        // The sequences that ask a terminal to set the clipboard and to
        // send it back, here and inside normal mode with a selection.
        let requests = "\x1b]52;c;c3RvbGVu\x07\x1b]52;c;?\x07\x1b]52;p;c3RvbGVu\x1b\\";
        print(&mut session, requests);
        press(&mut session, "ctrl+shift+space v");
        print(&mut session, requests);
        assert_eq!(clipboard(), "kept");
        assert_eq!(session.mode(), Mode::Visual);
        let replies = pane_mut(&mut session).terminal_mut().take_replies();
        assert!(replies.is_empty());
        close(session);
    }

    #[test]
    fn font_size_commands_step_within_a_range_and_reset() {
        let (mut session, _shells) = session();
        assert_eq!(session.font_px(), FONT_PX);
        session.execute(Command::IncreaseFontSize);
        session.execute(Command::IncreaseFontSize);
        assert_eq!(session.font_px(), FONT_PX + 2.0);
        session.execute(Command::DecreaseFontSize);
        assert_eq!(session.font_px(), FONT_PX + 1.0);
        session.execute(Command::ResetFontSize);
        assert_eq!(session.font_px(), FONT_PX);

        // The sizes that text can be set to in the config file.
        for _ in 0..200 {
            session.execute(Command::IncreaseFontSize);
        }
        assert_eq!(session.font_px(), 72.0);
        assert_eq!(session.font_px(), *config::Font::SIZES.end());
        for _ in 0..200 {
            session.execute(Command::DecreaseFontSize);
        }
        assert_eq!(session.font_px(), 6.0);
        assert_eq!(session.font_px(), *config::Font::SIZES.start());

        // The keys for them work in every mode.
        session.key_press(Key::Char('0'), Mods::CTRL);
        assert_eq!(session.font_px(), FONT_PX);
        session.key_press(Key::Char('='), Mods::CTRL);
        assert_eq!(session.font_px(), FONT_PX + 1.0);
        close(session);
    }

    #[test]
    fn the_font_size_a_session_is_given_is_the_one_it_starts_with_and_resets_to() {
        let (spawn, _shells) = spawner();
        let session = Session::new(GRID, spawn, Keymap::default(), 21.5, ALPHABET, nowhere());
        let mut session = session.unwrap();
        assert_eq!(session.font_px(), 21.5);
        session.execute(Command::DecreaseFontSize);
        session.execute(Command::DecreaseFontSize);
        assert_eq!(session.font_px(), 19.5);
        session.execute(Command::ResetFontSize);
        assert_eq!(session.font_px(), 21.5);

        // The limits are the same wherever it starts.
        for _ in 0..200 {
            session.execute(Command::IncreaseFontSize);
        }
        assert_eq!(session.font_px(), 72.0);
        session.execute(Command::ResetFontSize);
        assert_eq!(session.font_px(), 21.5);
        close(session);
    }

    #[test]
    fn the_keys_run_what_the_keymap_a_session_is_given_binds() {
        let mut keymap = Keymap::new();
        keymap
            .bind(Mode::Insert, "ctrl+t", Command::NewTab)
            .unwrap();
        keymap.bind(Mode::Insert, "f2 n", TO_NORMAL).unwrap();
        keymap.bind(Mode::Normal, "q", Command::Quit).unwrap();
        let (spawn, _shells) = spawner();
        let session = Session::new(SMALL, spawn, keymap, FONT_PX, ALPHABET, nowhere());
        let mut session = session.unwrap();

        press(&mut session, "ctrl+t");
        assert_eq!(session.tab_titles().len(), 2);
        // What only the built-in bindings bind is a key like any other,
        // which in insert mode is the shell's.
        press(&mut session, "ctrl+shift+space ctrl+=");
        assert_eq!(session.mode(), Mode::Insert);
        assert_eq!(session.font_px(), FONT_PX);

        press(&mut session, "f2 n");
        assert_eq!(session.mode(), Mode::Normal);
        press(&mut session, "i j g g Z Z");
        assert_eq!(session.mode(), Mode::Normal);
        assert!(!session.is_over());
        press(&mut session, "q");
        assert!(session.is_over());
        close(session);
    }

    #[test]
    fn quitting_ends_the_session() {
        let (mut session, _shells) = session();
        assert!(!session.is_over());
        session.execute(Command::EnterMode(Mode::Normal));
        session.key_press(Key::Char('Z'), Mods::SHIFT);
        assert!(!session.is_over());
        session.key_press(Key::Char('Z'), Mods::SHIFT);
        assert!(session.is_over());
        close(session);
    }

    #[test]
    fn every_command_can_be_executed() {
        let (mut session, _shells) = session();
        for &command in Command::ALL {
            session.execute(command);
        }
        close(session);
    }

    // Notices.

    fn lines<const N: usize>(lines: [&str; N]) -> Vec<String> {
        lines.map(str::to_owned).to_vec()
    }

    /// `count` lines, each with its number.
    fn numbered(count: usize) -> Vec<String> {
        (1..=count).map(|number| format!("line {number}")).collect()
    }

    /// The lines of the notice that the window is to show.
    fn notice(session: &mut Session) -> Vec<String> {
        session.overlay().notice.clone()
    }

    #[test]
    fn a_notice_is_up_until_a_key_is_pressed_and_the_key_is_typed_all_the_same() {
        let (mut session, shells) = session();
        assert!(notice(&mut session).is_empty());
        let said = lines(["In the config file mine.toml:", "line 3: nonsense"]);
        session.notify(said.clone());
        assert_eq!(notice(&mut session), said);
        assert_eq!(session.mode(), Mode::Insert);

        // What the shell prints leaves it up, and so does a window of
        // another size.
        print(&mut session, "some output\r\n");
        resize(&mut session, Size::new(60, 20));
        assert_eq!(notice(&mut session), said);

        // A line typed without a look at the window arrives whole: its
        // first key takes the notice down and is typed as well.
        session.key_press(Key::Char('e'), NO_MODS);
        assert!(notice(&mut session).is_empty());
        type_line(&mut session, "cho first-key-1");
        wait_for_line(&mut session, &shells, "first-key-1");
        close(session);
    }

    #[test]
    fn the_key_that_takes_a_notice_down_does_what_it_is_bound_to() {
        let mut session = scrolled_session();
        session.notify(lines(["one"]));
        press(&mut session, "ctrl+shift+space");
        assert_eq!(session.mode(), Mode::Normal);
        assert!(notice(&mut session).is_empty());

        // The first key of a sequence takes it down, and the sequence goes
        // on from there.
        session.notify(lines(["two"]));
        press(&mut session, "g");
        assert!(notice(&mut session).is_empty());
        press(&mut session, "g");
        assert_eq!(top_row(&session), "line-0");

        // So does text that is not a key press, wherever it ends up.
        session.notify(lines(["three"]));
        session.type_text("x");
        assert!(notice(&mut session).is_empty());
        session.notify(lines(["four"]));
        press(&mut session, "/");
        assert_eq!(session.overlay().prompt.as_deref(), Some("/"));
        session.notify(lines(["five"]));
        assert_eq!(notice(&mut session), ["five"]);
        session.type_text("x");
        assert!(notice(&mut session).is_empty());
        assert_eq!(session.overlay().prompt.as_deref(), Some("/x"));
        close(session);
    }

    #[test]
    fn a_notice_of_many_lines_shows_the_first_and_counts_the_rest() {
        let (mut session, _shells) = session();
        session.notify(numbered(NOTICE_LINES));
        assert_eq!(notice(&mut session), numbered(6));

        session.notify(numbered(7));
        let mut expected = numbered(5);
        expected.push("and 2 more".to_owned());
        assert_eq!(notice(&mut session), expected);
        session.notify(numbered(40));
        expected[5] = "and 35 more".to_owned();
        assert_eq!(notice(&mut session), expected);

        // One notice takes the place of another, and none that of one.
        session.notify(lines(["only this"]));
        assert_eq!(notice(&mut session), ["only this"]);
        session.notify(Vec::new());
        assert!(notice(&mut session).is_empty());
        close(session);
    }

    #[test]
    fn a_notice_is_over_the_pane_with_the_focus_and_follows_it() {
        let (mut session, _shells) = three_panes();
        session.notify(lines(["one"]));
        // The panes on show, each with how many lines of notice it has.
        let noticed = |session: &mut Session, active: bool| -> Vec<(u32, usize)> {
            let panes = session.scene(active).0;
            panes
                .map(|(view, _)| (view.id.0, view.overlay.notice.len()))
                .collect()
        };
        assert_eq!(noticed(&mut session, true), [(0, 0), (1, 0), (2, 1)]);
        // A window that is not the one typed in shows it as well.
        assert_eq!(noticed(&mut session, false), [(0, 0), (1, 0), (2, 1)]);

        // What no key asked for leaves it up: a command from elsewhere, a
        // click on a tab. It goes where the focus goes.
        session.execute(Command::FocusPane(Up));
        assert_eq!(noticed(&mut session, true), [(0, 0), (1, 1), (2, 0)]);
        session.execute(Command::NewTab);
        assert_eq!(noticed(&mut session, true), [(3, 1)]);
        session.select_tab(0);
        assert_eq!(noticed(&mut session, true), [(0, 0), (1, 1), (2, 0)]);
        // Nor does a click in a pane take it down.
        session.focus_pane(PaneId(2));
        assert_eq!(noticed(&mut session, true), [(0, 0), (1, 0), (2, 1)]);

        // In normal mode it is shown along with what that mode shows.
        session.execute(Command::EnterMode(Mode::Visual));
        let overlay = session.overlay();
        assert!(overlay.cursor.is_some() && overlay.highlights.len() == 1);
        assert_eq!(overlay.notice, ["one"]);
        close(session);
    }

    // Panes.

    #[test]
    fn a_split_starts_a_shell_beside_or_below_and_puts_the_keyboard_in_it() {
        let (mut session, _shells) = session_in(SMALL);
        assert_eq!(drawn(&mut session), ["000000000000000000000"; 7]);
        assert_eq!(focused(&mut session), Some(0));

        // From normal mode, by the chord of every mode. A shell is opened
        // to type in it, so the keyboard is in insert mode there.
        press(&mut session, "ctrl+shift+space ctrl+shift+l");
        assert_eq!(drawn(&mut session), ["0000000000|1111111111"; 7]);
        assert_eq!(focused(&mut session), Some(1));
        assert_eq!(session.mode(), Mode::Insert);

        // The pane with the keyboard is the one divided next.
        press(&mut session, "ctrl+shift+space ctrl+shift+j");
        assert_eq!(
            drawn(&mut session),
            [
                "0000000000|1111111111",
                "0000000000|1111111111",
                "0000000000|1111111111",
                "0000000000|----------",
                "0000000000|2222222222",
                "0000000000|2222222222",
                "0000000000|2222222222",
            ]
        );
        assert_eq!(focused(&mut session), Some(2));
        assert_eq!(session.mode(), Mode::Insert);
        assert!(session.takes_text());
        close(session);
    }

    #[test]
    fn a_split_puts_the_new_pane_on_the_side_asked_for() {
        // In `SMALL`, each half is ten cells across or three down.
        let beside = |left: &str, right: &str| -> Vec<String> {
            vec![format!("{}|{}", left.repeat(10), right.repeat(10)); 7]
        };
        let stacked = |upper: &str, lower: &str| -> Vec<String> {
            let rows = [upper, upper, upper, "-", lower, lower, lower];
            rows.map(|mark| mark.repeat(21)).to_vec()
        };
        let sides = [
            (Left, "left", beside("1", "0")),
            (Down, "down", stacked("0", "1")),
            (Up, "up", stacked("1", "0")),
            (Right, "right", beside("0", "1")),
        ];
        for (direction, arrow, expected) in sides {
            let (mut session, _shells) = session_in(SMALL);
            print(&mut session, "old");
            session.execute(Command::Split(direction));
            assert_eq!(drawn(&mut session), expected, "{direction:?}");
            // The keyboard is in the new pane, whichever side that is on,
            // and the pane it was split off has kept its shell.
            assert_eq!(focused(&mut session), Some(1), "{direction:?}");
            assert_eq!(session.mode(), Mode::Insert, "{direction:?}");
            assert_eq!(rows(pane(&session))[0], "", "{direction:?}");
            assert_eq!(rows(pane_of(&mut session, 0))[0], "old", "{direction:?}");
            close(session);

            // The same from insert mode by the arrow that points that way.
            let (mut session, _shells) = session_in(SMALL);
            press(&mut session, &format!("ctrl+shift+{arrow}"));
            assert_eq!(drawn(&mut session), expected, "ctrl+shift+{arrow}");
            assert_eq!(focused(&mut session), Some(1), "ctrl+shift+{arrow}");
            close(session);
        }
    }

    #[test]
    fn what_is_typed_reaches_the_focused_pane_and_no_other() {
        let (mut session, shells) = session();
        session.execute(Command::Split(Right));
        type_line(&mut session, "echo right-1");
        wait_for_line(&mut session, &shells, "right-1");

        // Insert mode stays with the keyboard when the focus moves.
        session.execute(Command::FocusPane(Left));
        assert_eq!(
            (focused(&mut session), session.mode()),
            (Some(0), Mode::Insert)
        );
        session.type_text("echo ");
        type_line(&mut session, "left-2");
        wait_for_line(&mut session, &shells, "left-2");

        let left = screen(pane_of(&mut session, 0));
        assert!(!left.contains("right-1"), "{left}");
        let right = screen(pane_of(&mut session, 1));
        assert!(
            right.contains("right-1") && !right.contains("left-2"),
            "{right}"
        );

        // And when it moves by a click in the other pane.
        session.focus_pane(PaneId(1));
        assert_eq!(
            (focused(&mut session), session.mode()),
            (Some(1), Mode::Insert)
        );
        type_line(&mut session, "echo right-3");
        wait_for_line(&mut session, &shells, "right-3");
        let left = screen(pane_of(&mut session, 0));
        assert!(!left.contains("right-3"), "{left}");
        close(session);
    }

    #[test]
    fn the_focus_moves_by_direction_and_normal_mode_starts_over_where_it_comes_to() {
        let (mut session, _shells) = three_panes();
        let before = drawn(&mut session);
        press(&mut session, "ctrl+shift+space");
        assert_eq!(cursor(&mut session), Some((1, 0)));

        // The keys can be pressed one after the other: the mode stays, and
        // the cursor is on the shell's cursor of each pane in turn.
        let walk = [
            ("alt+k", 1, (2, 1)),
            ("alt+h", 0, (3, 0)),
            // Of the two panes beside it, the one level with its top.
            ("alt+l", 1, (2, 1)),
            ("alt+j", 2, (1, 0)),
            ("alt+h", 0, (3, 0)),
        ];
        for (keys, pane, shell_cursor) in walk {
            press(&mut session, keys);
            assert_eq!(focused(&mut session), Some(pane), "{keys}");
            assert_eq!(session.mode(), Mode::Normal, "{keys}");
            assert_eq!(cursor(&mut session), Some(shell_cursor), "{keys}");
        }
        assert_eq!(session.title(), "FerTerm [NORMAL]");
        // Only the focus has moved.
        assert_eq!(drawn(&mut session), before);

        // At an edge of the tab there is nowhere to go, and nothing
        // changes, the place of the cursor included.
        press(&mut session, "h");
        for keys in ["alt+h", "alt+k", "alt+j"] {
            press(&mut session, keys);
            assert_eq!(focused(&mut session), Some(0), "{keys}");
            assert_eq!(cursor(&mut session), Some((2, 0)), "{keys}");
        }

        // In a window that is not the one typed in, no pane is shown as
        // having the keyboard. What normal mode shows is still shown.
        let panes = session.scene(false).0;
        let looks = panes.map(|(view, _)| (view.focused, view.overlay.cursor));
        let unfocused = [(false, Some((2, 0))), (false, None), (false, None)];
        assert_eq!(looks.collect::<Vec<_>>(), unfocused);
        close(session);
    }

    #[test]
    fn normal_mode_leaves_nothing_behind_in_the_pane_the_focus_leaves() {
        let (mut session, _shells) = session_in(SMALL);
        for line in 0..30 {
            print(&mut session, &format!("l-{line}\r\n"));
        }
        session.execute(Command::Split(Right));
        print(&mut session, "one\r\ntwo");
        session.execute(Command::FocusPane(Left));
        assert_eq!(top_row(&session), "l-24");

        // A search, a selection, and a view that is scrolled back.
        press(&mut session, "ctrl+shift+space ? l - 2 enter g g V");
        assert_eq!(session.mode(), Mode::Visual);
        assert_eq!(top_row(&session), "l-0");
        assert!(session.overlay().highlights.len() > 1);

        // The chords that move the focus are those of every mode, this
        // one too, and the selection does not go along.
        press(&mut session, "alt+l");
        assert_eq!(focused(&mut session), Some(1));
        assert_eq!(session.mode(), Mode::Normal);
        let on_shell_cursor = Overlay {
            cursor: Some((3, 1)),
            ..Overlay::default()
        };
        assert_eq!(*session.overlay(), on_shell_cursor);
        // The pane that was left is back on its live screen.
        assert_eq!(rows(pane_of(&mut session, 0))[0], "l-24");

        // And back in it there is no selection, and nothing to search for.
        press(&mut session, "alt+h");
        assert_eq!(session.mode(), Mode::Normal);
        assert_eq!(cursor(&mut session), Some((0, 6)));
        press(&mut session, "n");
        assert_eq!(cursor(&mut session), Some((0, 6)));
        assert!(session.overlay().highlights.is_empty());

        // A move that goes nowhere takes nothing away.
        press(&mut session, "v k alt+h");
        assert_eq!(session.mode(), Mode::Visual);
        assert_eq!(cursor(&mut session), Some((0, 5)));
        close(session);
    }

    #[test]
    fn the_alt_chords_move_the_focus_in_insert_mode_and_are_not_typed() {
        let (mut session, shells) = session();
        session.execute(Command::Split(Right));
        session.execute(Command::Split(Down));
        // From the lower right pane round the three, with the keyboard
        // left in insert mode at every step.
        for (keys, pane) in [("alt+k", 1), ("alt+h", 0), ("alt+l", 1), ("alt+j", 2)] {
            press(&mut session, keys);
            assert_eq!(focused(&mut session), Some(pane), "{keys}");
            assert_eq!(session.mode(), Mode::Insert, "{keys}");
        }
        // Where no pane lies that way, the chord does nothing: it does
        // not fall to the shell for that.
        press(&mut session, "alt+l alt+j");
        assert_eq!(focused(&mut session), Some(2));

        // Each shell was left alone by the chords that passed through its
        // pane. One that reached it would be an escape and a letter, and
        // the letter the start of the line typed there next, which then
        // would not be a command that echoes anything.
        let lines = [
            ("alt+k", 1, "upper-1"),
            ("alt+h", 0, "left-0"),
            ("alt+l", 1, "upper-3"),
        ];
        for (keys, pane, line) in lines {
            press(&mut session, keys);
            assert_eq!(focused(&mut session), Some(pane), "{keys}");
            session.type_text("echo ");
            type_line(&mut session, line);
            wait_for_line(&mut session, &shells, line);
        }
        // And what was typed in one pane is in no other.
        let left = screen(pane_of(&mut session, 0));
        assert!(!left.contains("upper"), "{left}");
        let lower = screen(pane_of(&mut session, 2));
        assert!(
            !lower.contains("upper") && !lower.contains("left"),
            "{lower}"
        );
        close(session);
    }

    #[test]
    fn a_click_in_a_pane_gives_it_the_keyboard_as_the_keys_that_lead_there_do() {
        let (mut session, _shells) = three_panes();
        let before = drawn(&mut session);
        // In insert mode the keyboard stays in insert mode.
        session.focus_pane(PaneId(0));
        assert_eq!(focused(&mut session), Some(0));
        assert_eq!(session.mode(), Mode::Insert);
        assert_eq!(*session.overlay(), Overlay::default());

        // In normal mode the cursor starts over on the shell's cursor of
        // the pane that is clicked, wherever it was in the one before.
        press(&mut session, "ctrl+shift+space h");
        assert_eq!(cursor(&mut session), Some((2, 0)));
        session.focus_pane(PaneId(2));
        assert_eq!(focused(&mut session), Some(2));
        assert_eq!(session.mode(), Mode::Normal);
        assert_eq!(cursor(&mut session), Some((1, 0)));
        // A selection does not go along, and none is left behind.
        press(&mut session, "v");
        session.focus_pane(PaneId(1));
        assert_eq!(focused(&mut session), Some(1));
        assert_eq!(session.title(), "FerTerm [NORMAL]");
        assert_eq!(cursor(&mut session), Some((2, 1)));
        assert!(session.overlay().highlights.is_empty());
        // Only the focus has moved.
        assert_eq!(drawn(&mut session), before);

        // A click in the pane that has the keyboard changes nothing: not
        // a selection, and not a search that is being typed.
        press(&mut session, "v h");
        let selecting = session.overlay().clone();
        session.focus_pane(PaneId(1));
        assert_eq!(session.mode(), Mode::Visual);
        assert_eq!(*session.overlay(), selecting);
        press(&mut session, "esc / x");
        session.focus_pane(PaneId(1));
        assert_eq!(session.overlay().prompt.as_deref(), Some("/x"));
        // One in another pane leaves the search behind with the rest.
        session.focus_pane(PaneId(0));
        assert_eq!(session.overlay().prompt, None);
        assert_eq!(session.mode(), Mode::Normal);
        assert_eq!(cursor(&mut session), Some((3, 0)));

        // A pane there is none of, and one of a tab that is not on show.
        session.focus_pane(PaneId(9));
        assert_eq!(focused(&mut session), Some(0));
        assert_eq!(cursor(&mut session), Some((3, 0)));
        session.execute(Command::NewTab);
        session.focus_pane(PaneId(1));
        assert_eq!(focused(&mut session), Some(3));
        assert_eq!(session.active_tab(), 1);
        close(session);
    }

    #[test]
    fn closing_a_pane_gives_its_cells_and_the_focus_to_its_neighbour() {
        let (mut session, _shells) = three_panes();
        press(&mut session, "ctrl+shift+space ctrl+shift+w");
        assert!(!is_open(&session, 2));
        assert_eq!(drawn(&mut session), ["0000000000|1111111111"; 7]);
        // The focus is on the pane that was above, and the mode came along.
        assert_eq!(focused(&mut session), Some(1));
        assert_eq!(session.mode(), Mode::Normal);
        assert_eq!(cursor(&mut session), Some((2, 1)));

        // And the next one. A wake of the shell that is ending comes to
        // nothing.
        press(&mut session, "ctrl+shift+w");
        assert_eq!(drawn(&mut session), ["000000000000000000000"; 7]);
        assert_eq!(focused(&mut session), Some(0));
        assert_eq!(cursor(&mut session), Some((3, 0)));
        session.woken(PaneId(1));
        assert!(!session.has_output());
        assert!(!session.is_over());

        // The last pane takes its tab with it, and the session is over.
        press(&mut session, "ctrl+shift+w");
        assert!(session.is_over());
        assert_eq!(drawn(&mut session), ["?????????????????????"; 7]);
        assert_eq!(session.mode(), Mode::Insert);
        assert_eq!(session.title(), "FerTerm");
        // What is typed now goes nowhere.
        type_line(&mut session, "echo unseen");
        session.type_text("unseen");
        press(&mut session, "ctrl+shift+space");
        assert_eq!(session.mode(), Mode::Insert);
        close(session);
    }

    #[test]
    fn a_shell_that_exits_closes_its_pane_wherever_the_focus_is() {
        let (mut session, shells) = session();
        session.execute(Command::Split(Right));
        type_line(&mut session, "exit");
        let closed = |pane: u32| move |session: &mut Session| !is_open(session, pane);
        pump_until(&mut session, &shells, "the pane to close", closed(1));
        // The pane beside it has the window to itself, and the keyboard.
        let whole = [(PaneId(0), Area::of(GRID), true)];
        let shown = |session: &mut Session| -> Vec<_> {
            let panes = session.scene(true).0;
            panes
                .map(|(view, _)| (view.id, view.area, view.focused))
                .collect()
        };
        assert_eq!(shown(&mut session), whole);
        assert_eq!(session.mode(), Mode::Insert);
        assert!(!session.is_over());

        // A shell that exits while the keyboard is elsewhere: the focus
        // stays, and normal mode keeps what it has.
        session.execute(Command::Split(Down));
        type_line(&mut session, "exit");
        session.execute(Command::FocusPane(Up));
        session.execute(Command::EnterMode(Mode::Visual));
        pump_until(&mut session, &shells, "the pane to close", closed(2));
        assert_eq!(shown(&mut session), whole);
        assert_eq!(session.mode(), Mode::Visual);
        close(session);
    }

    #[test]
    fn a_split_that_the_window_has_no_room_for_does_not_happen() {
        // Three rows: a pane, a line, a pane.
        let (mut session, _shells) = session_in(Size::new(20, 3));
        session.execute(Command::Split(Down));
        let two = [
            "00000000000000000000",
            "--------------------",
            "11111111111111111111",
        ];
        assert_eq!(drawn(&mut session), two);

        // Not even the mode changes, and no shell is started.
        press(&mut session, "ctrl+shift+space ctrl+shift+j");
        assert_eq!(drawn(&mut session), two);
        assert_eq!(session.mode(), Mode::Normal);
        press(&mut session, "v");
        // Nor above the pane, where the new one would have its row and
        // leave it none.
        for direction in [Down, Up] {
            session.execute(Command::Split(direction));
            assert_eq!(drawn(&mut session), two, "{direction:?}");
            assert_eq!(focused(&mut session), Some(1), "{direction:?}");
            assert_eq!(session.mode(), Mode::Visual, "{direction:?}");
            assert_eq!(session.panes.next_id(), PaneId(2), "{direction:?}");
        }

        // Side by side there is room.
        session.execute(Command::Split(Right));
        assert_eq!(drawn(&mut session)[2], "1111111111|222222222");
        assert_eq!(session.mode(), Mode::Insert);
        close(session);
    }

    #[test]
    fn a_pane_too_narrow_to_divide_is_not_split_to_either_side() {
        // Two columns are a pane and a line, with none left for a second
        // pane, on whichever side of the first it would go.
        let (mut session, _shells) = session_in(Size::new(2, 4));
        press(&mut session, "ctrl+shift+space");
        for direction in [Left, Right] {
            session.execute(Command::Split(direction));
            assert_eq!(drawn(&mut session), ["00"; 4], "{direction:?}");
            assert_eq!(focused(&mut session), Some(0), "{direction:?}");
            assert_eq!(session.mode(), Mode::Normal, "{direction:?}");
            assert_eq!(session.panes.next_id(), PaneId(1), "{direction:?}");
        }
        // Up and down there is room for two.
        session.execute(Command::Split(Up));
        assert_eq!(drawn(&mut session), ["11", "11", "--", "00"]);
        assert_eq!(focused(&mut session), Some(1));

        // And in three columns for two side by side.
        resize(&mut session, Size::new(3, 4));
        session.execute(Command::Split(Left));
        assert_eq!(drawn(&mut session), ["2|1", "2|1", "---", "000"]);
        assert_eq!(focused(&mut session), Some(2));
        close(session);
    }

    #[test]
    fn a_shell_that_cannot_be_started_leaves_everything_as_it_was() {
        let (mut session, shells) = session_in(SMALL);
        session.execute(Command::Split(Right));
        print(&mut session, "one two");
        session.execute(Command::FocusPane(Left));
        press(&mut session, "ctrl+shift+space v");
        let before = (drawn(&mut session), session.overlay().clone());

        shells.fail();
        for command in [Left, Down, Up, Right].map(Command::Split) {
            session.execute(command);
            // The user is told why, where the window has no console.
            let told = session.overlay().notice.join(" ");
            assert!(
                told.starts_with("cannot start a shell"),
                "{command:?}: {told}"
            );
            session.drop_notice();
            let after = (drawn(&mut session), session.overlay().clone());
            assert_eq!(after, before, "{command:?}");
            assert_eq!(focused(&mut session), Some(0), "{command:?}");
            assert_eq!(session.mode(), Mode::Visual, "{command:?}");
            assert_eq!(session.tab_titles(), ["FerTerm [VISUAL]"], "{command:?}");
        }
        assert_eq!(session.panes.next_id(), PaneId(2));
        close(session);

        // Without a first shell there is no session.
        let (spawn, shells) = spawner();
        shells.fail();
        let error = Session::new(GRID, spawn, Keymap::default(), FONT_PX, ALPHABET, nowhere())
            .err()
            .expect("a session without a shell");
        assert!(error.starts_with("cannot start a shell"), "{error}");
    }

    #[test]
    fn a_pane_without_room_in_the_window_is_left_out_and_keeps_its_size() {
        let (mut session, _shells) = session_in(SMALL);
        session.execute(Command::Split(Down));
        let both = [
            "000000000000000000000",
            "000000000000000000000",
            "000000000000000000000",
            "---------------------",
            "111111111111111111111",
            "111111111111111111111",
            "111111111111111111111",
        ];
        assert_eq!(drawn(&mut session), both);

        // Two rows are a pane and a line, with no row left for a second
        // pane: the first has them both.
        resize(&mut session, Size::new(21, 2));
        assert_eq!(drawn(&mut session), ["000000000000000000000"; 2]);
        assert_eq!(pane_of(&mut session, 1).terminal().size(), Size::new(21, 3));
        // The pane that is not shown still has the keyboard.
        assert_eq!(focused(&mut session), None);
        assert_eq!(session.tabs.focused(), Some(PaneId(1)));
        press(&mut session, "ctrl+shift+space");
        assert_eq!(session.mode(), Mode::Normal);

        resize(&mut session, SMALL);
        assert_eq!(drawn(&mut session), both);
        assert_eq!(focused(&mut session), Some(1));
        close(session);
    }

    // Tabs.

    /// What the tabs are called, and which of them is the active one.
    fn tabs(session: &mut Session) -> (Vec<String>, usize) {
        (session.tab_titles().to_vec(), session.active_tab())
    }

    /// What `tabs` gives for tabs of these names.
    fn named<const N: usize>(titles: [&str; N], active: usize) -> (Vec<String>, usize) {
        (titles.map(str::to_owned).to_vec(), active)
    }

    #[test]
    fn a_new_tab_starts_a_shell_and_the_keys_go_round_the_tabs() {
        let (mut session, _shells) = session_in(SMALL);
        assert_eq!(tabs(&mut session), named(["FerTerm"], 0));

        // Opened to type in, like a split.
        press(&mut session, "ctrl+shift+space ctrl+t");
        assert_eq!(tabs(&mut session), named(["FerTerm", "FerTerm"], 1));
        assert_eq!(drawn(&mut session), ["111111111111111111111"; 7]);
        assert_eq!(focused(&mut session), Some(1));
        assert_eq!(session.mode(), Mode::Insert);

        // The keys go on to the next tab and back to the one before, round
        // the row of them, and the mode goes along.
        press(&mut session, "ctrl+shift+space g T");
        let first = named(["FerTerm [NORMAL]", "FerTerm"], 0);
        assert_eq!(tabs(&mut session), first);
        assert_eq!(drawn(&mut session), ["000000000000000000000"; 7]);
        assert_eq!(focused(&mut session), Some(0));
        press(&mut session, "g T");
        let second = named(["FerTerm", "FerTerm [NORMAL]"], 1);
        assert_eq!(tabs(&mut session), second);
        press(&mut session, "g t");
        assert_eq!(session.active_tab(), 0);
        press(&mut session, "g t");
        assert_eq!(session.active_tab(), 1);
        assert_eq!(session.title(), "FerTerm [NORMAL]");

        // A new tab opens after the one on show.
        press(&mut session, "g t ctrl+t");
        assert_eq!(tabs(&mut session).1, 1);
        assert_eq!(focused(&mut session), Some(2));
        press(&mut session, "ctrl+shift+space g t");
        assert_eq!(focused(&mut session), Some(1));
        close(session);
    }

    #[test]
    fn a_tab_is_shown_by_its_place_and_keeps_its_own_focus() {
        let (mut session, _shells) = three_panes();
        session.execute(Command::FocusPane(Up));
        session.execute(Command::NewTab);
        assert_eq!(drawn(&mut session), ["333333333333333333333"; 7]);

        // What a click on the first tab asks for.
        press(&mut session, "ctrl+shift+space");
        session.select_tab(0);
        assert_eq!(session.active_tab(), 0);
        assert_eq!(drawn(&mut session)[3], "0000000000|----------");
        // The focus is where it was left in that tab, and normal mode
        // starts over on that pane's shell cursor.
        assert_eq!(focused(&mut session), Some(1));
        assert_eq!(session.mode(), Mode::Normal);
        assert_eq!(cursor(&mut session), Some((2, 1)));

        // The tab on show, and tabs there are none of.
        press(&mut session, "k");
        for index in [0, 2, usize::MAX] {
            session.select_tab(index);
            assert_eq!(session.active_tab(), 0, "{index}");
            assert_eq!(cursor(&mut session), Some((2, 0)), "{index}");
        }
        session.select_tab(1);
        assert_eq!(focused(&mut session), Some(3));
        close(session);
    }

    #[test]
    fn a_tab_is_called_after_the_shell_of_its_focused_pane() {
        let (mut session, _shells) = session_in(SMALL);
        print(&mut session, "\x1b]0;build\x07");
        session.execute(Command::NewTab);
        print(&mut session, "\x1b]2;logs\x07");
        assert_eq!(tabs(&mut session), named(["build", "logs"], 1));

        // A shell that has set no title leaves the program's name.
        session.execute(Command::Split(Right));
        assert_eq!(tabs(&mut session), named(["build", "FerTerm"], 1));
        press(&mut session, "ctrl+shift+space alt+h");
        assert_eq!(tabs(&mut session), named(["build", "logs [NORMAL]"], 1));
        assert_eq!(session.title(), "logs [NORMAL]");

        // The mode is shown with the active tab, which is where it is.
        press(&mut session, "V g t");
        assert_eq!(session.mode(), Mode::Visual, "nothing binds it there");
        let selecting = named(["build", "logs [VISUAL LINE]"], 1);
        assert_eq!(tabs(&mut session), selecting);
        session.execute(Command::NextTab);
        assert_eq!(tabs(&mut session), named(["build [NORMAL]", "logs"], 0));
        assert_eq!(session.title(), "build [NORMAL]");

        // The names are worked out again only once the session has been
        // told of something that may have changed them.
        let terminal = pane_mut(&mut session).terminal_mut();
        terminal.advance(b"\x1b]0;tests\x07");
        assert_eq!(session.title(), "build [NORMAL]");
        session.execute(Command::Cancel);
        assert_eq!(session.title(), "tests [NORMAL]");
        close(session);
    }

    #[test]
    fn closing_a_tab_ends_every_shell_in_it() {
        let (mut session, _shells) = three_panes();
        session.execute(Command::NewTab);
        session.execute(Command::PreviousTab);
        press(&mut session, "ctrl+shift+space ctrl+w");
        assert!((0..3).all(|pane| !is_open(&session, pane)));
        assert_eq!(tabs(&mut session), named(["FerTerm [NORMAL]"], 0));
        assert_eq!(drawn(&mut session), ["333333333333333333333"; 7]);
        assert_eq!(focused(&mut session), Some(3));

        // The last tab leaves nothing to show.
        press(&mut session, "ctrl+w");
        assert!(session.is_over());
        assert_eq!(tabs(&mut session), named([], 0));
        // Three shells were told to go with their tab and one after them,
        // and all of them are gone at the end.
        close(session);
    }

    #[test]
    fn a_tab_is_opened_and_closed_from_insert_mode_by_chords_that_are_not_typed() {
        let (mut session, shells) = session();
        // In the middle of a line. A chord that reached the shell would be
        // in that line, where this shell shows it as `^T`. It is the one
        // of the three that leaves the pane it was pressed in to look at.
        session.type_text("echo ");
        press(&mut session, "ctrl+t");
        assert_eq!((session.tab_titles().len(), session.active_tab()), (2, 1));
        assert_eq!(focused(&mut session), Some(1));
        assert_eq!(session.mode(), Mode::Insert);
        type_line(&mut session, "echo second-1");
        wait_for_line(&mut session, &shells, "second-1");

        // The tab is closed with both of its panes, from the one that a
        // line is being typed in, and the keyboard is in the tab before.
        press(&mut session, "ctrl+shift+l");
        assert_eq!(focused(&mut session), Some(2));
        session.type_text("echo ");
        press(&mut session, "ctrl+w");
        assert!(!is_open(&session, 1) && !is_open(&session, 2));
        assert_eq!((session.tab_titles().len(), session.active_tab()), (1, 0));
        assert_eq!(focused(&mut session), Some(0));
        assert_eq!(session.mode(), Mode::Insert);
        // The line that was left there is as it was left.
        type_line(&mut session, "first-2");
        wait_for_line(&mut session, &shells, "first-2");
        let first = screen(pane(&session));
        assert!(!first.contains('^'), "{first}");

        // With Shift it is the one pane that closes, and its neighbour has
        // the keyboard.
        press(&mut session, "ctrl+shift+j");
        assert_eq!(focused(&mut session), Some(3));
        session.type_text("echo ");
        press(&mut session, "ctrl+shift+w");
        assert!(!is_open(&session, 3));
        assert_eq!(session.tab_titles().len(), 1);
        assert_eq!(focused(&mut session), Some(0));
        assert_eq!(session.mode(), Mode::Insert);
        type_line(&mut session, "echo first-3");
        wait_for_line(&mut session, &shells, "first-3");
        let first = screen(pane(&session));
        assert!(!first.contains('^') && !first.contains("second"), "{first}");

        // The last tab takes the session with it, as the last pane does.
        press(&mut session, "ctrl+w");
        assert!(session.is_over());
        close(session);
    }

    #[test]
    fn a_tab_whose_shell_cannot_be_started_is_not_opened() {
        let (mut session, shells) = session_in(SMALL);
        session.execute(Command::NewTab);
        session.execute(Command::NewTab);
        session.select_tab(0);
        press(&mut session, "ctrl+shift+space v");
        let before = (tabs(&mut session), drawn(&mut session));
        let on_first = named(["FerTerm [VISUAL]", "FerTerm", "FerTerm"], 0);
        assert_eq!(before.0, on_first);

        // The tab on show stays on show, with tabs after it or without.
        shells.fail();
        session.execute(Command::NewTab);
        assert_eq!((tabs(&mut session), drawn(&mut session)), before);
        assert_eq!(session.mode(), Mode::Visual);
        session.select_tab(2);
        session.execute(Command::NewTab);
        let on_last = named(["FerTerm", "FerTerm", "FerTerm [NORMAL]"], 2);
        assert_eq!(tabs(&mut session), on_last);
        assert_eq!(focused(&mut session), Some(2));
        assert_eq!(session.panes.next_id(), PaneId(3));
        close(session);
    }

    #[test]
    fn a_tab_that_is_not_on_show_takes_output_and_keeps_its_size() {
        let (mut session, shells) = session();
        type_line(&mut session, "echo hidden-7");
        session.execute(Command::NewTab);
        let printed = |session: &mut Session| {
            let rows = rows(pane_of(session, 0));
            rows.iter().any(|row| row == "hidden-7")
        };
        pump_until(&mut session, &shells, "the echo", printed);
        assert_eq!(session.active_tab(), 1);

        // A terminal that nobody sees is no reason to draw.
        session.take_changed();
        pane_of(&mut session, 0).scroll(1);
        assert!(!session.take_changed());
        pane_of(&mut session, 1).scroll(1);
        assert!(session.take_changed());

        // The window changes size: only what is on show follows, and the
        // rest when it is shown.
        let larger = Size::new(100, 30);
        resize(&mut session, larger);
        assert_eq!(pane_of(&mut session, 1).terminal().size(), larger);
        assert_eq!(pane_of(&mut session, 0).terminal().size(), GRID);
        session.execute(Command::PreviousTab);
        assert_eq!(pane_of(&mut session, 0).terminal().size(), larger);
        assert!(session.take_changed());

        // A shell that exits out of sight takes its pane and its tab along.
        type_line(&mut session, "exit");
        session.execute(Command::NextTab);
        let closed = |session: &mut Session| !is_open(session, 0);
        pump_until(&mut session, &shells, "the tab to close", closed);
        assert_eq!(tabs(&mut session).1, 0);
        assert_eq!(session.tab_titles().len(), 1);
        assert_eq!(focused(&mut session), Some(1));
        assert!(!session.is_over());
        close(session);
    }

    #[test]
    fn what_a_shell_prints_changes_no_pane_and_no_tab() {
        let (mut session, _shells) = session_in(SMALL);
        session.execute(Command::Split(Right));
        session.execute(Command::NewTab);
        session.execute(Command::PreviousTab);
        let before = (tabs(&mut session), drawn(&mut session));

        // Requests a terminal may get to move, size, raise or close its
        // window, to report on it, and to leave the screen it is on.
        let requests = [
            "\x1b[3;0;0t\x1b[8;5;5t\x1b[5t\x1b[6t\x1b[1t\x1b[2t\x1b[18t\x1b[21t",
            "\x1b[?1049h\x1b[2J\x1bc",
            "\x04\x03\x1a\x1b[201~exit\r\n",
        ];
        for request in requests {
            print(&mut session, request);
            assert_eq!((tabs(&mut session), drawn(&mut session)), before);
            assert_eq!(session.mode(), Mode::Insert);
            assert!(!session.is_over());
        }
        assert_eq!(session.panes.next_id(), PaneId(3));
        close(session);
    }
}
