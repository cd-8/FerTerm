//! What the keyboard acts on: the shell, the mode and the key bindings, and
//! what each command does to them.
//!
//! Nothing here needs a window. A [`Session`] takes key presses that are
//! already in the core's terms and changes its own state; whoever shows it
//! reads that state back (the title, the font size, whether it is over) and
//! draws the pane.

use std::ops::RangeInclusive;
use std::time::Duration;

use ferterm_core::{Key, Mods};

use super::pane::Pane;
use crate::command::{Command, Mode, Motion, ScrollAmount};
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
pub struct Session {
    pane: Pane,
    keymap: Keymap,
    mode: Mode,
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
            mode: Mode::default(),
            font_px: DEFAULT_FONT_PX,
            quit: false,
        }
    }

    /// Takes a key press. A press that completes a binding runs its command
    /// and one that starts a longer binding is held back; any other belongs
    /// to the shell in insert mode and does nothing in the other modes.
    ///
    /// `key` and `mods` are a press as the core defines one: a character has
    /// Shift applied and `mods` still reports Shift.
    pub fn key_press(&mut self, key: Key, mods: Mods) {
        match self.keymap.feed(self.mode, KeyPress::new(key, mods)) {
            Outcome::Command(command) => self.execute(command),
            Outcome::Pending => {}
            // Encoded with the modifiers of the press itself. Those of the
            // `KeyPress` have lost Shift, which the shell is owed.
            Outcome::Unbound if self.mode == Mode::Insert => self.pane.send_key(key, mods),
            Outcome::Unbound => {}
        }
    }

    /// Takes text that was not typed as one key press, such as what an input
    /// method commits. It reaches the shell in insert mode and nothing
    /// otherwise; bindings are never matched against it.
    pub fn type_text(&mut self, text: &str) {
        if self.mode == Mode::Insert {
            self.pane.send_text(text);
        }
    }

    /// Does what `command` asks. This is the only place commands are acted
    /// on, whatever asked for them.
    pub fn execute(&mut self, command: Command) {
        match command {
            Command::EnterMode(mode) => {
                self.mode = mode;
                if mode == Mode::Insert {
                    self.pane.scroll_to_bottom();
                }
            }

            Command::ScrollUp(amount) => self.pane.scroll(self.lines(amount)),
            Command::ScrollDown(amount) => self.pane.scroll(-self.lines(amount)),

            // A stand-in until normal mode has a cursor of its own (M3).
            // Moving that cursor up or down scrolls the view by a line
            // instead, and its two far ends are those of the scrollback.
            Command::Move(Motion::Up) => self.pane.scroll(1),
            Command::Move(Motion::Down) => self.pane.scroll(-1),
            Command::Move(Motion::Top) => self.pane.scroll(i32::MAX),
            Command::Move(Motion::Bottom) => self.pane.scroll_to_bottom(),

            Command::IncreaseFontSize => self.set_font_px(self.font_px + FONT_PX_STEP),
            Command::DecreaseFontSize => self.set_font_px(self.font_px - FONT_PX_STEP),
            Command::ResetFontSize => self.set_font_px(DEFAULT_FONT_PX),

            Command::Quit => self.quit = true,

            // Not built yet, and listed one by one so that a new command
            // cannot be forgotten here. M3 brings the cursor of normal mode
            // with the rest of its motions, selection, the clipboard and
            // search. M5 brings splits and tabs.
            Command::EnterVisualLine
            | Command::Cancel
            | Command::Move(
                Motion::Left
                | Motion::Right
                | Motion::WordForward
                | Motion::WordBackward
                | Motion::WordEnd
                | Motion::LineStart
                | Motion::LineEnd,
            )
            | Command::Yank
            | Command::Copy
            | Command::Paste
            | Command::SearchForward
            | Command::SearchBackward
            | Command::SearchNext
            | Command::SearchPrevious
            | Command::Split(_)
            | Command::FocusPane(_)
            | Command::ClosePane
            | Command::NewTab
            | Command::NextTab
            | Command::PreviousTab
            | Command::CloseTab => {}
        }
    }

    /// The shell this session is about: to pump, resize and draw.
    pub fn pane_mut(&mut self) -> &mut Pane {
        &mut self.pane
    }

    pub fn mode(&self) -> Mode {
        self.mode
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
        match self.mode {
            Mode::Insert => title.to_owned(),
            Mode::Normal => format!("{title} [NORMAL]"),
            Mode::Visual => format!("{title} [VISUAL]"),
        }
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

    /// How many lines a scroll command moves the view.
    fn lines(&self, amount: ScrollAmount) -> i32 {
        let rows = i32::from(self.pane.terminal().size().rows);
        match amount {
            ScrollAmount::Line => 1,
            ScrollAmount::HalfPage => (rows / 2).max(1),
            // One line stays in view, to read on from.
            ScrollAmount::Page => (rows - 1).max(1),
        }
    }

    fn set_font_px(&mut self, font_px: f32) {
        self.font_px = font_px.clamp(*FONT_PX_RANGE.start(), *FONT_PX_RANGE.end());
    }
}

#[cfg(test)]
mod tests {
    use super::super::pane::PaneId;
    use super::super::pane::tests::{TIMEOUT, pump_until, rows, screen, shell, spawn};
    use super::*;
    use std::sync::mpsc::Receiver;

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

    /// Makes the terminal show `text` as if the shell had printed it.
    fn print(session: &mut Session, text: &str) {
        session.pane_mut().terminal_mut().advance(text.as_bytes());
    }

    /// A session whose terminal has scrolled: `line-0` to `line-99`, one to a
    /// row, of which the 24 rows show `line-77` onwards and a blank last row.
    fn scrolled_session() -> Session {
        let (mut session, _wakes) = session();
        for line in 0..100 {
            print(&mut session, &format!("line-{line}\r\n"));
        }
        assert_eq!(top_row(&session), "line-77");
        session
    }

    fn top_row(session: &Session) -> String {
        rows(&session.pane)[0].clone()
    }

    fn close(session: Session) {
        assert!(session.close(TIMEOUT), "the shell outlived its session");
    }

    #[test]
    fn typed_keys_run_a_command_and_exit_ends_the_session() {
        let (mut session, wakes) = session();
        type_line(&mut session, "echo marker123");
        // The line the shell prints, not the one showing what was typed.
        pump_until(session.pane_mut(), &wakes, "the echo", |pane| {
            rows(pane).iter().any(|row| row == "marker123")
        });
        assert!(!session.is_over());

        type_line(&mut session, "exit");
        pump_until(
            session.pane_mut(),
            &wakes,
            "the shell to exit",
            Pane::has_exited,
        );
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
        pump_until(session.pane_mut(), &wakes, "the echo", |pane| {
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
        pump_until(session.pane_mut(), &wakes, "the echo", |pane| {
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
        session.execute(Command::EnterMode(Mode::Insert));
        assert_eq!(session.title(), "build log");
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
    fn moving_up_and_down_scrolls_until_there_is_a_cursor_to_move() {
        let mut session = scrolled_session();
        session.execute(Command::Move(Motion::Up));
        session.execute(Command::Move(Motion::Up));
        assert_eq!(top_row(&session), "line-75");
        session.execute(Command::Move(Motion::Down));
        assert_eq!(top_row(&session), "line-76");
        session.execute(Command::Move(Motion::Top));
        assert_eq!(top_row(&session), "line-0");
        session.execute(Command::Move(Motion::Bottom));
        assert_eq!(top_row(&session), "line-77");
        close(session);
    }

    #[test]
    fn the_default_keys_scroll_in_normal_mode() {
        let mut session = scrolled_session();
        session.key_press(Key::Char(' '), Mods::CTRL | Mods::SHIFT);
        session.key_press(Key::Char('k'), NO_MODS);
        assert_eq!(top_row(&session), "line-76");
        session.key_press(Key::Char('u'), Mods::CTRL);
        assert_eq!(top_row(&session), "line-64");
        // `g g` is two presses: the first is held back.
        session.key_press(Key::Char('g'), NO_MODS);
        assert_eq!(top_row(&session), "line-64");
        session.key_press(Key::Char('g'), NO_MODS);
        assert_eq!(top_row(&session), "line-0");
        session.key_press(Key::Char('G'), Mods::SHIFT);
        assert_eq!(top_row(&session), "line-77");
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
