//! What the keyboard acts on: the shell, the mode and the key bindings, and
//! what each command does to them.
//!
//! Nothing here needs a window. A [`Session`] takes key presses that are
//! already in the core's terms and changes its own state; whoever shows it
//! reads that state back (the title, the font size, the overlay, whether it
//! is over) and draws the terminal.
//!
//! Where the cursor of normal mode goes, what is selected and what a search
//! finds is worked out by `normal`, from the terminal alone. The session
//! feeds it the commands and the key presses, scrolls the view as far as it
//! asks, and does the two things that take more than a terminal: the
//! clipboard and writing to the shell.

use std::mem;
use std::ops::RangeInclusive;
use std::time::Duration;

use ferterm_core::{Key, Mods, Size, Terminal};

use super::frame::Overlay;
use super::normal::{Direction, Normal, Scroll, Selection};
use super::pane::Pane;
use crate::clipboard;
use crate::command::{Command, Mode, ScrollAmount};
use crate::input::{KeyPress, Keymap, Outcome};

/// The window title until the shell sets one.
const DEFAULT_TITLE: &str = "FerTerm";

/// The font size a session starts with and `ResetFontSize` returns to, in
/// pixels per em on a display at 100% scale.
pub const DEFAULT_FONT_PX: f32 = 16.0;

/// The sizes the font size commands stay within, and how far one of them goes.
const FONT_PX_RANGE: RangeInclusive<f32> = 6.0..=72.0;
const FONT_PX_STEP: f32 = 1.0;

/// One shell and the state of the keyboard in front of it.
///
/// Whatever changes the terminal goes through the session, so that it can
/// keep normal mode and the overlay in line with it: [`Session::pump`] for
/// the shell's output and [`Session::resize`] for a new grid.
pub struct Session {
    pane: Pane,
    keymap: Keymap,
    /// Normal mode with its cursor, its selection and its search. `None` in
    /// insert mode: the mode is told by what is here, so the two cannot
    /// disagree.
    normal: Option<Normal>,
    /// What the window shows over the terminal, as last worked out.
    overlay: Overlay,
    /// Something `overlay` depends on may have changed since then.
    overlay_stale: bool,
    font_px: f32,
    /// The user asked to quit.
    quit: bool,
}

impl Session {
    /// A session around `pane`, in insert mode with the built-in bindings.
    pub fn new(pane: Pane) -> Session {
        Session {
            pane,
            keymap: Keymap::default(),
            normal: None,
            overlay: Overlay::default(),
            overlay_stale: false,
            font_px: DEFAULT_FONT_PX,
            quit: false,
        }
    }

    /// Takes a key press. A press that completes a binding runs its command
    /// and one that starts a longer binding is held back; any other belongs
    /// to the shell in insert mode and does nothing in the other modes.
    ///
    /// While a search is being typed, every press belongs to its prompt and
    /// the bindings are not looked at.
    ///
    /// `key` and `mods` are a press as the core defines one: a character has
    /// Shift applied and `mods` still reports Shift.
    pub fn key_press(&mut self, key: Key, mods: Mods) {
        if self.normal.as_ref().is_some_and(Normal::is_prompting) {
            self.browse(|normal, terminal| normal.prompt_key(key, mods, terminal));
            return;
        }
        match self.keymap.feed(self.mode(), KeyPress::new(key, mods)) {
            Outcome::Command(command) => self.execute(command),
            Outcome::Pending => {}
            // Encoded with the modifiers of the press itself. Those of the
            // `KeyPress` have lost Shift, which the shell is owed.
            Outcome::Unbound if self.normal.is_none() => self.pane.send_key(key, mods),
            Outcome::Unbound => {}
        }
    }

    /// Takes text that was not typed as one key press, such as what an input
    /// method commits. It reaches the shell in insert mode and the prompt
    /// while a search is being typed, and nothing otherwise; bindings are
    /// never matched against it.
    pub fn type_text(&mut self, text: &str) {
        match self.normal {
            None => self.pane.send_text(text),
            Some(_) => self.browse(|normal, _| normal.prompt_text(text)),
        }
    }

    /// Does what `command` asks. This is the only place commands are acted
    /// on, whatever asked for them.
    ///
    /// The commands that move the cursor of normal mode, select with it or
    /// search from it do nothing in insert mode, which has no such cursor.
    pub fn execute(&mut self, command: Command) {
        match command {
            Command::EnterMode(Mode::Insert) => self.enter_insert(),
            Command::EnterMode(Mode::Normal) => self.enter_normal().deselect(),
            Command::EnterMode(Mode::Visual) => self.enter_normal().select(Selection::Chars),
            Command::EnterVisualLine => self.enter_normal().select(Selection::Lines),
            Command::Cancel => self.browse(|normal, _| normal.cancel()),

            Command::Move(motion) => {
                self.browse(|normal, terminal| normal.move_cursor(motion, terminal));
            }
            Command::ScrollUp(amount) => self.scroll(Scroll::Up, amount),
            Command::ScrollDown(amount) => self.scroll(Scroll::Down, amount),

            Command::Yank => {
                if self.copy_selection() {
                    self.browse(|normal, _| normal.deselect());
                }
            }
            Command::Copy => {
                self.copy_selection();
            }
            Command::Paste => self.paste(),

            Command::SearchForward => {
                self.browse(|normal, _| normal.open_prompt(Direction::Forward));
            }
            Command::SearchBackward => {
                self.browse(|normal, _| normal.open_prompt(Direction::Backward));
            }
            Command::SearchNext => self.browse(Normal::next_match),
            Command::SearchPrevious => self.browse(Normal::previous_match),

            Command::IncreaseFontSize => self.set_font_px(self.font_px + FONT_PX_STEP),
            Command::DecreaseFontSize => self.set_font_px(self.font_px - FONT_PX_STEP),
            Command::ResetFontSize => self.set_font_px(DEFAULT_FONT_PX),

            Command::Quit => self.quit = true,

            // Not built yet, and listed one by one so that a new command
            // cannot be forgotten here. M5 brings splits and tabs.
            Command::Split(_)
            | Command::FocusPane(_)
            | Command::ClosePane
            | Command::NewTab
            | Command::NextTab
            | Command::PreviousTab
            | Command::CloseTab => {}
        }
        // A command may have changed the mode, and with it all of the
        // overlay.
        self.overlay_stale = true;
    }

    /// Applies the shell's waiting output for about `budget`, as
    /// [`Pane::pump`] does and with the same answer: true if there is more
    /// to apply. In normal mode the view is then kept on the cursor.
    pub fn pump(&mut self, budget: Duration) -> bool {
        let more = self.pane.pump(budget);
        self.terminal_changed();
        more
    }

    /// Gives the terminal and the shell a new grid size. Does nothing if
    /// that is the size they have.
    pub fn resize(&mut self, grid: Size) {
        if grid != self.pane.terminal().size() {
            self.pane.resize(grid);
            self.terminal_changed();
        }
    }

    /// The shell this session is about, for reading.
    pub fn pane(&self) -> &Pane {
        &self.pane
    }

    /// The shell this session is about: to pump, resize and draw.
    pub fn pane_mut(&mut self) -> &mut Pane {
        &mut self.pane
    }

    /// Whether the terminal's picture may have changed since this was last
    /// asked, as [`Pane::take_changed`] tells it. The overlay is not part of
    /// that: compare [`Session::overlay`] with the one that was drawn.
    pub fn take_changed(&mut self) -> bool {
        self.pane.take_changed()
    }

    /// What the window should show over the terminal: the cursor of normal
    /// mode, the selection, the matches of a search and its prompt. Nothing
    /// in insert mode.
    ///
    /// This is cheap to ask for after every event. The overlay is worked
    /// out again only once something it depends on has changed, which is a
    /// command, a key press in the prompt, output from the shell or a
    /// resize; otherwise the one from before is handed out as it is.
    pub fn overlay(&mut self) -> &Overlay {
        if mem::take(&mut self.overlay_stale) {
            match &mut self.normal {
                Some(normal) => normal.overlay(self.pane.terminal(), &mut self.overlay),
                None => self.overlay = Overlay::default(),
            }
        }
        &self.overlay
    }

    /// What a draw takes: the terminal, which is mutable because drawing it
    /// takes its damage and for nothing else, and the overlay to show over
    /// it.
    pub fn picture(&mut self) -> (&mut Terminal, &Overlay) {
        self.overlay();
        (self.pane.terminal_mut(), &self.overlay)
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
    /// insert mode, where it goes to the shell, and while a search is being
    /// typed. That is when an input method has something to compose.
    pub fn takes_text(&self) -> bool {
        self.normal.as_ref().is_none_or(Normal::is_prompting)
    }

    /// The font size the user has chosen, in pixels per em on a display at
    /// 100% scale.
    pub fn font_px(&self) -> f32 {
        self.font_px
    }

    /// What the window should be called: the title the shell has set, or the
    /// program's name, followed by the mode when that is not insert.
    pub fn title(&self) -> String {
        let title = match self.pane.terminal().title() {
            "" => DEFAULT_TITLE,
            title => title,
        };
        let Some(normal) = &self.normal else {
            return title.to_owned();
        };
        let mode = match normal.selection() {
            None => "NORMAL",
            Some(Selection::Chars) => "VISUAL",
            Some(Selection::Lines) => "VISUAL LINE",
        };
        format!("{title} [{mode}]")
    }

    /// True once there is nothing left to show: the user asked to quit, or
    /// the shell has exited.
    pub fn is_over(&self) -> bool {
        self.quit || self.pane.has_exited()
    }

    /// Ends the shell and waits for it to be gone, as [`Pane::close`] does.
    /// Returns false if that took longer than `timeout`.
    pub fn close(self, timeout: Duration) -> bool {
        self.pane.close(timeout)
    }

    /// Normal mode, entered first if the session is in insert mode: its
    /// cursor then starts on the shell's cursor.
    fn enter_normal(&mut self) -> &mut Normal {
        let terminal = self.pane.terminal();
        self.normal.get_or_insert_with(|| Normal::enter(terminal))
    }

    /// Leaves normal mode with all that belongs to it, the cursor, the
    /// selection and the search, and returns the view to the live screen.
    fn enter_insert(&mut self) {
        self.normal = None;
        self.pane.scroll_to_bottom();
    }

    /// Lets normal mode do something with the terminal as it is, and then
    /// scrolls the view by the least that shows its cursor. Does nothing in
    /// insert mode.
    ///
    /// Everything that can move that cursor goes through here, which is
    /// what keeps it in view.
    fn browse(&mut self, act: impl FnOnce(&mut Normal, &Terminal)) {
        let Some(normal) = &mut self.normal else {
            return;
        };
        act(normal, self.pane.terminal());
        let lines = normal.reveal(self.pane.terminal());
        if lines != 0 {
            self.pane.scroll(lines);
        }
        self.overlay_stale = true;
    }

    /// Brings normal mode in line with a terminal that has changed under
    /// it: lines may have left, and the cursor's line may no longer be in
    /// view.
    fn terminal_changed(&mut self) {
        self.browse(|_, _| {});
    }

    /// Scrolls the view by `amount`. In normal mode the cursor goes along,
    /// as [`Normal::scroll`] describes.
    fn scroll(&mut self, scroll: Scroll, amount: ScrollAmount) {
        let terminal = self.pane.terminal();
        let lines = match &mut self.normal {
            Some(normal) => normal.scroll(scroll, amount, terminal),
            None => scroll.lines(amount, terminal.size().rows),
        };
        if lines != 0 {
            self.pane.scroll(lines);
        }
    }

    /// Puts the text of the selection on the clipboard, and says whether it
    /// is there now. It is not when there is no selection, as in insert
    /// mode, and when the clipboard cannot be written, which is noted on
    /// stderr and changes nothing.
    fn copy_selection(&mut self) -> bool {
        let terminal = self.pane.terminal();
        let normal = self.normal.as_mut();
        let Some(text) = normal.and_then(|normal| normal.selected_text(terminal)) else {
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

    /// Sends the text on the clipboard to the shell as a paste and enters
    /// insert mode, where the user sees it arrive and can go on typing.
    /// With no text on the clipboard nothing happens, nor when the
    /// clipboard cannot be read, which is noted on stderr.
    fn paste(&mut self) {
        match clipboard::get_text() {
            Ok(text) if text.is_empty() => {}
            Ok(text) => {
                self.pane.paste(&text);
                self.enter_insert();
            }
            Err(error) => eprintln!("ferterm: cannot paste from the clipboard: {error}"),
        }
    }

    fn set_font_px(&mut self, font_px: f32) {
        self.font_px = font_px.clamp(*FONT_PX_RANGE.start(), *FONT_PX_RANGE.end());
    }
}

#[cfg(test)]
mod tests {
    use super::super::frame::{Highlight, HighlightKind};
    use super::super::pane::PaneId;
    use super::super::pane::tests::{TIMEOUT, pump_until, rows, screen, shell, spawn};
    use super::*;
    use crate::command::Motion;
    use std::sync::mpsc::Receiver;
    use std::time::Instant;

    const NO_MODS: Mods = Mods::empty();

    /// A session with `cmd.exe` in it, and the wakes of its pane.
    fn session() -> (Session, Receiver<PaneId>) {
        let (pane, wakes) = spawn(&shell("cmd.exe", &[]));
        (Session::new(pane), wakes)
    }

    /// Presses the keys that type `text`, which must need no Shift, and then
    /// Enter.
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

    /// Makes the terminal show `text` as if the shell had printed it.
    fn print(session: &mut Session, text: &str) {
        session.pane.terminal_mut().advance(text.as_bytes());
        session.terminal_changed();
    }

    /// A session whose terminal has scrolled: `line-0` to `line-99`, one to a
    /// row, of which the 24 rows show `line-77` onwards and a blank last row
    /// with the shell's cursor on it.
    fn scrolled_session() -> Session {
        let (mut session, _wakes) = session();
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
        let (mut session, _wakes) = session();
        print(&mut session, "one two\r\nthree\r\nfour");
        press(&mut session, "ctrl+shift+space");
        assert_eq!(session.overlay().cursor, Some((4, 2)));
        session
    }

    fn top_row(session: &Session) -> String {
        rows(&session.pane)[0].clone()
    }

    /// Where the window is to draw the cursor of normal mode, as (column,
    /// row).
    fn cursor(session: &mut Session) -> Option<(u16, u16)> {
        session.overlay().cursor
    }

    /// Applies the shell's output through the session on every wake, until
    /// `done` says so.
    fn pump_session_until(
        session: &mut Session,
        wakes: &Receiver<PaneId>,
        what: &str,
        done: impl Fn(&mut Session) -> bool,
    ) {
        let deadline = Instant::now() + TIMEOUT;
        while !done(session) {
            let left = deadline.saturating_duration_since(Instant::now());
            assert!(
                wakes.recv_timeout(left).is_ok(),
                "timed out waiting for {what}; the screen:\n{}",
                screen(&session.pane)
            );
            while session.pump(Duration::from_millis(4)) {}
        }
    }

    fn clipboard() -> String {
        clipboard::get_text().unwrap()
    }

    fn close(session: Session) {
        assert!(session.close(TIMEOUT), "the shell outlived its session");
    }

    #[test]
    fn typed_keys_run_a_command_and_exit_ends_the_session() {
        let (mut session, wakes) = session();
        type_line(&mut session, "echo marker123");
        // The line the shell prints, not the one showing what was typed.
        pump_until(&mut session.pane, &wakes, "the echo", |pane| {
            rows(pane).iter().any(|row| row == "marker123")
        });
        assert!(!session.is_over());

        type_line(&mut session, "exit");
        let exited = Pane::has_exited;
        pump_until(&mut session.pane, &wakes, "the shell to exit", exited);
        assert!(session.is_over());
        close(session);
    }

    #[test]
    fn keys_reach_the_shell_only_in_insert_mode() {
        let (mut session, wakes) = session();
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
        pump_until(&mut session.pane, &wakes, "the echo", |pane| {
            rows(pane).iter().any(|row| row == "seen-7")
        });
        let screen = screen(&session.pane);
        assert!(!screen.contains("unseen"), "{screen}");
        close(session);
    }

    #[test]
    fn shift_reaches_the_shell_with_the_key() {
        let (mut session, wakes) = session();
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
        pump_until(&mut session.pane, &wakes, "the echo", |pane| {
            rows(pane).iter().any(|row| row == "Go")
        });
        close(session);
    }

    #[test]
    fn the_title_follows_the_shell_and_shows_the_mode() {
        let (mut session, _wakes) = session();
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
        let (mut session, _wakes) = session();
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
        let (mut session, _wakes) = session();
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
        let (mut session, _wakes) = session();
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
        let (mut session, _wakes) = session();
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
        let (mut session, wakes) = session();
        for line in 0..60 {
            print(&mut session, &format!("line-{line}\r\n"));
        }
        clipboard::set_text("echo pasted-41\r\n").unwrap();
        press(&mut session, "ctrl+shift+space g g");
        assert_eq!(top_row(&session), "line-0");

        press(&mut session, "p");
        assert_eq!(session.mode(), Mode::Insert);
        assert_eq!(*session.overlay(), Overlay::default());
        assert_eq!(top_row(&session), "line-37", "back on the live screen");
        pump_session_until(&mut session, &wakes, "the echo", |session| {
            rows(&session.pane).iter().any(|row| row == "pasted-41")
        });
        // What is typed next goes to the shell.
        type_line(&mut session, "echo after-42");
        pump_session_until(&mut session, &wakes, "the second echo", |session| {
            rows(&session.pane).iter().any(|row| row == "after-42")
        });
        close(session);
    }

    #[test]
    fn paste_in_insert_mode_sends_the_clipboard() {
        let (mut session, wakes) = session();
        clipboard::set_text("echo pasted-43\n").unwrap();
        // The chord insert mode binds to it.
        session.key_press(Key::Char('V'), Mods::CTRL | Mods::SHIFT);
        assert_eq!(session.mode(), Mode::Insert);
        pump_session_until(&mut session, &wakes, "the echo", |session| {
            rows(&session.pane).iter().any(|row| row == "pasted-43")
        });
        close(session);
    }

    #[test]
    fn an_empty_clipboard_pastes_nothing() {
        let mut session = scrolled_session();
        press(&mut session, "ctrl+shift+space g g");
        session.pane.take_changed();
        press(&mut session, "p");
        // Still in normal mode, and the view where it was.
        assert_eq!(session.mode(), Mode::Normal);
        assert_eq!(top_row(&session), "line-0");
        assert!(!session.pane.take_changed());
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
        assert_eq!(session.font_px(), DEFAULT_FONT_PX);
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
        session.pane.terminal_mut().advance(b"\x1b[2J");
        assert_eq!(*session.overlay(), before);
        assert_eq!(*session.picture().1, before);

        // Told of it, as it is after output, it looks again.
        session.terminal_changed();
        assert!(session.overlay().highlights.is_empty());
        assert_eq!(session.overlay().cursor, before.cursor);
        close(session);
    }

    #[test]
    fn output_from_the_shell_refreshes_the_matches() {
        let (mut session, wakes) = session();
        type_line(&mut session, "echo marker-88");
        // None of the shell's output has been applied yet.
        press(&mut session, "ctrl+shift+space / m a r k e r - 8 8 enter");
        assert_eq!(session.mode(), Mode::Normal);
        assert!(session.overlay().highlights.is_empty());

        // The echo arrives, and with it something to highlight. The cursor
        // has not moved: no key was pressed.
        pump_session_until(&mut session, &wakes, "a match", |session| {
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
        session.resize(Size::new(80, 10));
        assert_eq!(session.pane.terminal().size(), Size::new(80, 10));
        assert_eq!(top_row(&session), "line-11");
        assert_eq!(cursor(&mut session), Some((0, 9)));

        // The size it has is no change at all.
        session.pane.take_changed();
        session.resize(Size::new(80, 10));
        assert!(!session.take_changed());
        close(session);
    }

    #[test]
    fn what_the_shell_prints_never_reaches_the_clipboard() {
        let (mut session, _wakes) = session();
        clipboard::set_text("kept").unwrap();
        // The sequences that ask a terminal to set the clipboard and to
        // send it back, here and inside normal mode with a selection.
        let requests = "\x1b]52;c;c3RvbGVu\x07\x1b]52;c;?\x07\x1b]52;p;c3RvbGVu\x1b\\";
        print(&mut session, requests);
        press(&mut session, "ctrl+shift+space v");
        print(&mut session, requests);
        assert_eq!(clipboard(), "kept");
        assert_eq!(session.mode(), Mode::Visual);
        assert!(session.pane.terminal_mut().take_replies().is_empty());
        close(session);
    }

    #[test]
    fn font_size_commands_step_within_a_range_and_reset() {
        let (mut session, _wakes) = session();
        assert_eq!(session.font_px(), DEFAULT_FONT_PX);
        session.execute(Command::IncreaseFontSize);
        session.execute(Command::IncreaseFontSize);
        assert_eq!(session.font_px(), DEFAULT_FONT_PX + 2.0);
        session.execute(Command::DecreaseFontSize);
        assert_eq!(session.font_px(), DEFAULT_FONT_PX + 1.0);
        session.execute(Command::ResetFontSize);
        assert_eq!(session.font_px(), DEFAULT_FONT_PX);

        for _ in 0..200 {
            session.execute(Command::IncreaseFontSize);
        }
        assert_eq!(session.font_px(), *FONT_PX_RANGE.end());
        for _ in 0..200 {
            session.execute(Command::DecreaseFontSize);
        }
        assert_eq!(session.font_px(), *FONT_PX_RANGE.start());

        // The keys for them work in every mode.
        session.key_press(Key::Char('0'), Mods::CTRL);
        assert_eq!(session.font_px(), DEFAULT_FONT_PX);
        session.key_press(Key::Char('='), Mods::CTRL);
        assert_eq!(session.font_px(), DEFAULT_FONT_PX + 1.0);
        close(session);
    }

    #[test]
    fn quitting_ends_the_session() {
        let (mut session, _wakes) = session();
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
        let (mut session, _wakes) = session();
        for &command in Command::ALL {
            session.execute(command);
        }
        close(session);
    }
}
