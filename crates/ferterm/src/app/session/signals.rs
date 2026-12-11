//! What the session tells the user without being asked: the bell of a pane,
//! the tabs that are asked to tell of their output, and the blink of the
//! cursor.
//!
//! None of it costs anything while nothing happens. The session reads no
//! clock of its own and starts no timer: whoever shows it says what time it
//! is, in [`Session::tick`], at the start of each turn of the event loop.
//! What is due at a later moment, and so wants the loop to wake up at it, is
//! told by [`Session::due`] with the recordings that are played, and is
//! nothing at all while the window is idle: the cursor stops blinking after
//! a few seconds without a key press or output ([`blink`]), a flash lasts a
//! fraction of a second, and a tab that is waiting to be done is a single
//! moment in the future ([`attention`]).
//!
//! # The bell
//!
//! A pane that rings its bell is told of it at most five times a second
//! ([`bell`]). What telling does depends on `[bell] mode`: the pane
//! flashes, or the system's sound is played, or neither. Whatever it is,
//! the tab of a pane that is not on show is marked as it is by any output,
//! and the taskbar button of the window flashes if `[bell] flash_taskbar`
//! is on and the window does not have the keyboard.
//!
//! # What is noticed
//!
//! Output is noticed when the pane's reader wakes the session
//! ([`Session::woken`]) and is told of at the next tick, with the time that
//! the tick is given. A tab that has told of it marks itself, and flashes
//! the taskbar button where the window is not in front.
//!
//! [`bell`]: crate::app::bell
//! [`blink`]: crate::app::blink
//! [`attention`]: crate::app::attention

use std::mem;
use std::time::Instant;

use ferterm_core::Cursor;

use super::{Session, WindowRequest};
use crate::app::bell::Bells;
use crate::app::blink::{self, Blink};
use crate::app::earlier;
use crate::app::frame::CursorLook;
use crate::app::pane::PaneId;
use crate::beep;
use crate::config::{Bell, BellMode, CursorStyle, Paste};

/// What the session knows of the bell, the notifications and the blink: how
/// they are set, and the moments that were told to it.
pub(super) struct Signals {
    pub(super) bell: Bell,
    pub(super) cursor: CursorStyle,
    pub(super) paste: Paste,
    bells: Bells,
    blink: Blink,
    /// The window has the keyboard, as of the last tick.
    window_active: bool,
    /// The time of the last tick, which is the time of everything the
    /// session does until the next.
    now: Instant,
    /// A key was pressed or text typed since the last tick: the cursor is
    /// shown, and the blink starts over.
    touched: bool,
    /// The panes that printed something since the last tick.
    heard: Vec<PaneId>,
}

impl Signals {
    pub(super) fn new(now: Instant) -> Signals {
        Signals {
            bell: Bell::default(),
            cursor: CursorStyle::default(),
            paste: Paste::default(),
            bells: Bells::default(),
            blink: Blink::new(now),
            window_active: false,
            now,
            touched: false,
            heard: Vec::new(),
        }
    }

    /// Notes a key press or typed text: for the next tick to see.
    pub(super) fn touch(&mut self) {
        self.touched = true;
    }

    /// Notes that `pane` printed something.
    pub(super) fn hear(&mut self, pane: PaneId) {
        self.heard.push(pane);
    }

    /// How the cursor of a shell with `cursor` is drawn at the time of the
    /// last tick.
    pub(super) fn look(&self, cursor: &Cursor) -> CursorLook {
        blink::cursor_look(self.cursor, cursor, self.blink.is_lit(self.now))
    }

    /// Whether `pane` is flashed at the time of the last tick: its bell was
    /// told a moment ago, and the bell is set to show.
    pub(super) fn is_flashing(&self, pane: PaneId) -> bool {
        self.bell.mode == BellMode::Visual && self.bells.is_flashing(pane, self.now)
    }

    pub(super) fn forget(&mut self, pane: PaneId) {
        self.bells.forget(pane);
    }
}

impl Session {
    /// Has the bell, the cursor and the paste work as these settings say,
    /// from now on. Whatever is in the panes, the tabs and the blink stays
    /// as it is: only what happens next is different.
    pub fn set_signals(&mut self, bell: Bell, cursor: CursorStyle, paste: Paste) {
        self.signals.bell = bell;
        self.signals.cursor = cursor;
        self.signals.paste = paste;
        // The cursor may look another way now.
        self.overlay_stale = true;
    }

    /// Tells the session that it is `now`, and whether the window has the
    /// keyboard, and has it see to what that comes to: output that was
    /// noticed since the last tick is told of, the cursor is shown again
    /// after a key press or when the window gets the keyboard, and the tabs
    /// that have been quiet long enough are done.
    ///
    /// Call this at the start of each turn of the event loop, before the
    /// output of the shells is applied, with the time of that turn. Moments
    /// that go backwards are no harm: nothing is due earlier for it.
    pub fn tick(&mut self, now: Instant, window_active: bool) {
        let signals = &mut self.signals;
        signals.now = now;
        let gained = window_active && !signals.window_active;
        signals.window_active = window_active;
        if gained || mem::take(&mut signals.touched) {
            signals.blink.touch(now);
        }
        // The user is looking at the tab on show again.
        if gained {
            self.tabs.note_seen();
        }
        let heard = mem::take(&mut self.signals.heard);
        let focused = self.tabs.focused();
        for pane in heard {
            if Some(pane) == focused {
                self.signals.blink.touch(now);
            }
            let window_active = self.signals.window_active;
            if self.tabs.note_printed(pane, now, window_active) {
                self.tell(pane);
            }
        }
        for pane in self.tabs.done_at(now) {
            self.tell(pane);
        }
    }

    /// When something is due that nobody is woken for, besides what the
    /// recordings that are played have due: the cursor changing from shown
    /// to hidden or back, a flash ending, a tab being done. `None` when
    /// there is nothing of the kind, which is so once the cursor has
    /// stopped blinking.
    pub(super) fn signals_due(&self) -> Option<Instant> {
        let signals = &self.signals;
        let blinking = signals.window_active
            && self
                .shell_cursor()
                .is_some_and(|cursor| blink::is_blinking(signals.cursor, &cursor));
        let blink = blinking
            .then(|| signals.blink.next_change(signals.now))
            .flatten();
        let flash = (signals.bell.mode == BellMode::Visual)
            .then(|| signals.bells.flash_ends(signals.now))
            .flatten();
        earlier(earlier(blink, flash), self.tabs.watch_due())
    }

    /// The cursor of the focused pane's shell, if it is the one drawn:
    /// normal mode has a cursor of its own, as do the modals that put up a
    /// prompt or a list, and the shell's is not drawn then.
    pub(super) fn shell_cursor(&self) -> Option<Cursor> {
        if self.normal.is_some() || self.modal.is_some() {
            return None;
        }
        let pane = self.panes.get(self.tabs.focused()?)?;
        Some(pane.terminal().cursor())
    }

    /// Does what telling the bell of `pane` comes to, unless it rang too
    /// soon after the last time.
    pub(super) fn ring(&mut self, pane: PaneId) {
        if !self.signals.bells.ring(pane, self.signals.now) {
            return;
        }
        // The flash is drawn as the scene is worked out, from the time the
        // pane was told.
        if self.signals.bell.mode == BellMode::Audible {
            beep::sound();
        }
        self.tell(pane);
    }

    /// Makes known that the tab `pane` is in has something to tell: it is
    /// marked, if it is not on show, and the button of the window in the
    /// taskbar flashes, if the window has not the keyboard and that is on.
    fn tell(&mut self, pane: PaneId) {
        let _ = self.tabs.note_output(pane);
        if !self.signals.window_active && self.signals.bell.flash_taskbar {
            self.ask_window(WindowRequest::Attention);
        }
    }

    /// Turns on or off, for the tab on show, telling of output that is not
    /// seen, and says which it is now.
    pub(super) fn toggle_notify_on_activity(&mut self) {
        if let Some(on) = self.tabs.toggle_notify_on_activity() {
            self.notify(vec![switched("Notify on activity", on)]);
        }
    }

    /// Turns on or off, for the tab on show, telling of output that has
    /// stopped without being seen, and says which it is now.
    pub(super) fn toggle_notify_when_done(&mut self) {
        if let Some(on) = self.tabs.toggle_notify_when_done() {
            self.notify(vec![switched("Notify when done", on)]);
        }
    }
}

/// The line that says whether `what` is on for the tab.
fn switched(what: &str, on: bool) -> String {
    let state = if on { "on" } else { "off" };
    format!("{what} is {state} for this tab")
}
