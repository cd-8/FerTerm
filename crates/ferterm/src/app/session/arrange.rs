//! What the commands do that go across the panes and the tabs: typing in all
//! the tabs at once, and running another profile in a pane that is there.
//!
//! Pinning a tab, spreading the panes of a tab over tabs of their own and
//! gathering all the tabs in one are each a call to the model of tabs, which
//! `Session::execute` makes itself: the panes stay as they are, and so do
//! their shells.
//!
//! - [`Command::ToggleBroadcastAll`] sends what is typed to every pane that
//!   has a shell, in every tab. It is a state of the session and not of a
//!   tab: it does not depend on which tabs are set to broadcast
//!   ([`Command::ToggleBroadcast`]), which keep what they were set to, and
//!   it takes in the panes of tabs that are opened while it is on.
//! - [`Command::SwitchProfile`] lists the profiles as
//!   [`Command::ChooseProfile`] does, and runs the one that is chosen, or
//!   the place that is typed, in the focused pane: the program there is
//!   ended and the profile's is started in its place, in the folder the pane
//!   is in. The pane keeps what it shows and its scrollback, as when it is
//!   started again ([`Command::RestartPane`]), and from then on it is a pane
//!   of that profile: a split or a duplicate of it starts that.

use super::super::modal::Choosing;
use super::super::pane::PaneId;
use super::super::setup;
use super::Session;
use crate::profiles::Profile;

impl Session {
    /// The panes that what is typed is also sent to, when it is broadcast:
    /// those of the tab on show, or of every tab where all of them
    /// broadcast.
    pub(super) fn broadcast_targets(&self) -> Vec<PaneId> {
        if self.broadcast_all {
            self.tabs.panes()
        } else {
            self.tabs.active_panes()
        }
    }

    /// Lists the profiles there are over the pane with the focus, for the
    /// user to choose the one that the pane is to run, or to type a place to
    /// connect to. The shells of the machine are looked for now if they
    /// have not been.
    pub(super) fn choose_switch_profile(&mut self) {
        let Some(pane) = self.tabs.focused().and_then(|pane| self.panes.get(pane)) else {
            return;
        };
        let all = self.catalog.list();
        self.modal = Some(Box::new(Choosing::switching(&all, pane.terminal())));
    }

    /// Runs `profile` in the focused pane in place of what is there, and
    /// goes to insert mode, where it is. Where that cannot be done, because
    /// the program cannot be started or the pane plays a recording, a
    /// notice says why, and the pane is as it was.
    pub(super) fn switch_to(&mut self, profile: &Profile) {
        let Some((pane, _)) = self.focus() else {
            return;
        };
        match pane.switch_to(profile) {
            Ok(()) => {
                // Drawn in the colour scheme that the new profile names, and
                // in the window's colours if it names none.
                pane.set_theme(setup::profile_theme(profile));
                self.enter_insert();
                self.terminal_changed();
                self.titles_stale = true;
                // What the pane runs is what the file holds of it.
                self.touch();
            }
            Err(why) => self.notify(vec![why]),
        }
    }
}
