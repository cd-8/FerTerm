//! Profiles as the session has them: what opens a tab or a pane with one,
//! and what the commands that go by profiles do.
//!
//! A pane that was started from a profile remembers it, and knows the
//! directory it is in, which is the one its program says if it says one and
//! the one it was started in otherwise
//! ([`Pane::profile_here`](super::Pane::profile_here)). What a new pane
//! starts with follows from that:
//!
//! - A split starts the profile of the pane it divides, in the directory
//!   that pane is in, so that a shell in a project stays in the project
//!   when the pane is divided, and an ssh connection is made again.
//! - A tab opened by [`Command::NewTab`] starts what new tabs start: the
//!   profile that the settings and the command line name, in the directory
//!   it has.
//! - [`Command::DuplicateTab`] opens a tab with the profile of the focused
//!   pane, as a split does. A pane that plays a recording has none, and its
//!   duplicate is a tab of the usual shell.
//! - [`Command::ChooseProfile`] lists every profile there is, to choose one
//!   to open a tab with, or to type a place to connect to.
//! - [`Command::RestartPane`] starts the program of the focused pane again
//!   in the same pane.
//!
//! When the program of a pane has ended is the pane's to see to, by what
//! its profile says becomes of the pane then. Here is what the user is told
//! of that, as a notice, which is why a pane that was started or restarted
//! has news.

use super::super::modal::Choosing;
use super::super::panes::Source;
use super::super::setup;
use super::super::tabs::Tabs;
use super::Session;
use crate::command::Direction;
use crate::profiles::{Catalog, Profile};
use crate::render::Rgb;

impl Session {
    /// Gives the session the profiles to list and to look up: those of the
    /// config file, and the shells of the machine. A session that has not
    /// been given any lists none, and offers only a place to connect to.
    pub fn set_profiles(&mut self, catalog: Catalog) {
        self.catalog = catalog;
        self.restyle_panes();
        self.refresh_page();
    }

    /// Has every pane that was started from a profile of the config file
    /// follow what the file says of that profile now, as far as how the
    /// pane looks goes: the colour scheme it is drawn in, and whether its
    /// tab shows the title that its program sets. The profile is found by
    /// its name, and a pane whose profile is not in the file, or not any
    /// more, is left as it is.
    ///
    /// Only what the file says of a profile is looked at, which is a few
    /// comparisons for each pane. The colours of a scheme are worked out for
    /// a pane whose scheme has changed, and for no other.
    fn restyle_panes(&mut self) {
        let mut restyled = false;
        for pane in self.panes.iter_mut() {
            let Some(started) = pane.profile() else {
                continue;
            };
            let Some(now) = self.catalog.own(&started.name) else {
                continue;
            };
            let theme = if now.color_scheme == started.color_scheme {
                pane.theme().cloned()
            } else {
                setup::profile_theme(now)
            };
            restyled |= pane.restyle(now, theme);
        }
        self.titles_stale |= restyled;
    }

    /// Lists the profiles there are over the pane with the focus, for the
    /// user to choose one, or to type a place to connect to. The shells of
    /// the machine are looked for now if they have not been.
    pub(super) fn choose_profile(&mut self) {
        let Some(pane) = self.tabs.focused().and_then(|pane| self.panes.get(pane)) else {
            return;
        };
        let all = self.catalog.list();
        self.modal = Some(Box::new(Choosing::profiles(&all, pane.terminal())));
    }

    /// Opens a tab that runs `profile`, and shows it at once. If the program
    /// cannot be started, a notice says why, and nothing changes.
    ///
    /// A profile that has a colour for its tab gives it to the tab it opens.
    pub(super) fn launch(&mut self, profile: &Profile) {
        let before = self.tabs.tab_count();
        self.change_with(Source::Profile(profile), Tabs::new_tab);
        let opened = self.tabs.tab_count() > before;
        if let (Some([red, green, blue]), Some(active), true) =
            (profile.tab_color, self.tabs.active(), opened)
        {
            self.tabs.set_tab_color(active, Some(Rgb(red, green, blue)));
        }
    }

    /// Divides the focused pane and starts, in the new half, what the pane
    /// runs: its profile, in the directory it is in. A pane that has no
    /// profile has the usual shell beside it.
    pub(super) fn split(&mut self, direction: Direction) {
        let operation = |tabs: &mut Tabs, new| tabs.split(direction, new);
        match self.focused_profile() {
            Some(profile) => self.change_with(Source::Profile(&profile), operation),
            None => self.change(operation),
        }
    }

    /// Opens a tab like the one in front: with the profile of its focused
    /// pane, in the directory that pane is in.
    pub(super) fn duplicate_tab(&mut self) {
        match self.focused_profile() {
            Some(profile) => self.launch(&profile),
            None => self.change(Tabs::new_tab),
        }
    }

    /// Starts the program of the focused pane again in that pane, whether
    /// it has ended or not, and goes to insert mode, where it is. What the
    /// pane shows stays, and so does the scrollback. Where that cannot be
    /// done, a notice says why.
    pub(super) fn restart_pane(&mut self) {
        let Some((pane, _)) = self.focus() else {
            return;
        };
        match pane.restart() {
            Ok(()) => {
                self.enter_insert();
                self.terminal_changed();
                self.titles_stale = true;
            }
            Err(why) => self.notify(vec![why]),
        }
    }

    /// The profile of the focused pane, as a pane made from it is started.
    fn focused_profile(&self) -> Option<Profile> {
        let pane = self.tabs.focused().and_then(|pane| self.panes.get(pane))?;
        pane.profile_here()
    }
}
