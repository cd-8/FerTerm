//! Recording as the session has it: what the command that records a pane
//! does, and what the tabs show of the recordings that are going.
//!
//! A recording is of one pane: the one with the focus when the command is
//! run. It goes on when the focus moves elsewhere, and the same command
//! stops it when the focus is back. Making it is the pane's work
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

use super::super::pane::RECORDING;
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
}
