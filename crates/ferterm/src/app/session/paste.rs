//! Pasting text, with the care that a paste of several lines asks for.
//!
//! What a paste does is the same wherever the text came from, but the
//! text is the clipboard's for the commands that paste. Between it and the
//! panes there are two settings, as they stand in `[paste]`:
//! `trim_trailing_whitespace` leaves off what is at its end, and
//! `warn_on_multiline` asks, with a line over the pane, before a text of more
//! than one line is sent to a shell that would take each line as typed. A
//! shell that asked for pastes to be told from typing (bracketed paste) is
//! sent the text as a paste, and is not asked about: it holds the lines and
//! lets the user look at them before they run.

use super::Session;
use crate::app::modal::Confirming;
use crate::app::paste;

impl Session {
    /// Pastes `text` as the settings have it: trimmed, and not sent before
    /// the user has said yes if it is several lines and a shell that has
    /// not asked for bracketed paste would get it. Text that is nothing
    /// once it is trimmed is not pasted.
    pub(super) fn paste_text(&mut self, text: &str) {
        let settings = self.signals.paste;
        let text = if settings.trim_trailing_whitespace {
            paste::trimmed(text)
        } else {
            text
        };
        if text.is_empty() {
            return;
        }
        let lines = paste::lines(text);
        if settings.warn_on_multiline && lines > 1 && self.pastes_unmarked() {
            self.modal = Some(Box::new(Confirming::paste(text.to_owned(), lines)));
            self.overlay_stale = true;
            return;
        }
        self.send_paste(text);
    }

    /// Sends `text` to the shell of the focused pane as a paste, and to the
    /// others of a tab that broadcasts, or of every tab where all of them do,
    /// each as its terminal asks for pastes to be, drops what the mouse
    /// marked, and enters insert mode, where the user sees it arrive and can
    /// go on typing.
    pub(super) fn send_paste(&mut self, text: &str) {
        if let Some((pane, _)) = self.focus() {
            pane.paste(text);
            let id = pane.id();
            self.broadcast(id, |pane| pane.paste(text));
        }
        // What the mouse marked is not what the paste was meant for any more.
        self.drop_marked();
        self.enter_insert();
    }

    /// Whether a paste would reach a shell as lines typed: it goes to one
    /// that has not asked for bracketed paste. A pane that plays a
    /// recording takes no paste, and does not count.
    fn pastes_unmarked(&self) -> bool {
        let focused = self.tabs.focused();
        let receivers = if self.is_broadcasting() {
            self.broadcast_targets()
        } else {
            focused.into_iter().collect()
        };
        let mut panes = receivers.into_iter().filter_map(|id| self.panes.get(id));
        panes.any(|pane| pane.takes_text() && !pane.terminal().bracketed_paste())
    }
}
