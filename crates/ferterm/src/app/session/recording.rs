//! Recording and playing as the session has them: what the commands for
//! them do, and what the tabs show of the recordings that are going.
//!
//! # Recording
//!
//! A recording is of one pane: the one with the focus when the command is
//! run. It goes on when the focus moves elsewhere, and the same command
//! stops it when the focus is back. One command does both, on one key:
//! which of the two it is going to do is in the title of the pane before
//! it is run, so two commands would be two keys to remember for nothing.
//! Making the recording is the pane's work
//! ([`Pane::record`](super::Pane::record)); here is what the user is told
//! of it, and when.
//!
//! - When it starts, a notice says which file it goes to, and where.
//! - While it goes, the title of the pane starts with a mark and the size
//!   of the file so far, as the pane has it. A tab shows the title of its
//!   focused pane, so a tab in which another pane is the one being
//!   recorded would show nothing: it is given the mark alone. The size
//!   belongs to a pane, and several of a tab may be recorded.
//! - When it is stopped, the mark goes at once. The notice that says how
//!   large the file came to be follows when the file is complete, a moment
//!   later: the pane has that as news, as it has a recording that stopped
//!   by itself.
//! - When a pane closes while it is being recorded, a notice says where its
//!   recording is.
//!
//! # Playing
//!
//! A recording is played in a pane of its own, in a new tab. It has the
//! size it was recorded at, which is most often that of a whole window,
//! and a pane beside a shell would show a part of it.
//!
//! The command lists the recordings of the folder, the newest first: the
//! one just made is the one most often wanted. The list is the command
//! palette with other entries, so it is worked the same way, and what is
//! chosen comes back from it to be played.
//!
//! To the session, the pane that plays is a pane like any other. In insert
//! mode the keys that no binding takes go to the pane, which takes them as
//! its player's. In normal mode nothing reaches the pane, and what it shows
//! is moved over, searched, selected and copied like the output of a
//! shell. The recording plays on meanwhile unless it was paused first, as
//! a shell goes on printing.

use std::path::Path;

use super::super::modal::Choosing;
use super::super::pane::RECORDING;
use super::super::panes::Source;
use super::super::tabs::Tabs;
use super::Session;

impl Session {
    /// Starts recording the pane with the focus, and says in a notice
    /// where to, or why not. If that pane is being recorded already, the
    /// recording is stopped instead.
    pub(super) fn toggle_recording(&mut self) {
        let focused = self.tabs.focused();
        let Some(pane) = focused.and_then(|pane| self.panes.get_mut(pane)) else {
            return;
        };
        if pane.is_recorded() {
            pane.stop_recording();
            return;
        }
        let told = pane.record(&self.recordings);
        self.notify(told.unwrap_or_else(|why| vec![why]));
    }

    /// Puts the mark of a recording before the title of every tab that has
    /// a pane which is being recorded and does not say so yet, which is
    /// when that pane is not the one the tab is called after.
    pub(super) fn mark_recorded_tabs(&mut self) {
        for pane in self.panes.recorded() {
            let tab = self.tabs.tab_of(pane);
            let title = tab.and_then(|tab| self.titles.get_mut(tab));
            if let Some(title) = title.filter(|title| !title.starts_with(RECORDING)) {
                title.insert(0, ' ');
                title.insert_str(0, RECORDING);
            }
        }
    }

    /// Lists the recordings there are over the pane with the focus, for the
    /// user to choose one to play. Where there are none to choose from, a
    /// notice says so, and where they were looked for.
    pub(super) fn choose_recording(&mut self) {
        let focused = self.tabs.focused();
        let Some(pane) = focused.and_then(|pane| self.panes.get(pane)) else {
            return;
        };
        match self.recordings.list() {
            Ok(found) => {
                let choosing = Choosing::recordings(found, pane.terminal());
                self.modal = Some(Box::new(choosing));
            }
            Err(nothing) => self.notify(vec![nothing]),
        }
    }

    /// Plays the recording in `file` in a pane of its own, in a new tab
    /// that is shown at once. The pane is there whatever the file is: if it
    /// cannot be played, the pane says so when that is found out, and is
    /// the user's to close.
    pub(super) fn play(&mut self, file: &Path) {
        self.change_with(Source::Recording(file), Tabs::new_tab);
    }
}
