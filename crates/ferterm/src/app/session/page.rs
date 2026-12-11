//! The page of settings, as the session has it: the tab that shows it,
//! what it is given to show, and what it asks for.
//!
//! The session does not read or write the config file, as it does not draw.
//! It opens the tab, keeps the page told of what the session knows (the
//! bindings, the profiles and the colour scheme in use), hands it the keys
//! and the clicks that are its, and passes on what it asks for:
//!
//! - a setting that is to be put in the file, or taken out, is a change
//!   for whoever has the file ([`Session::take_setting_changes`]), who
//!   gives the page the file again once it is done, or says that it cannot
//!   be ([`Session::setting_refused`]);
//! - a colour scheme that was chosen is kept as one chosen from the list is;
//! - a command, such as the one that opens the file in an editor, is run.
//!
//! What the file holds is the page's to show, and the session asks for it
//! ([`Session::take_settings_wanted`]) when the page opens and when the file
//! may have changed, and is given it ([`Session::set_settings_file`]).
//!
//! There is one page. Opening it while it is open shows its tab.

use std::mem;

use super::Session;
use crate::app::pane::{Pane, PaneId};
use crate::app::panes::Source;
use crate::app::settings_page::{ProfileLine, Request, SettingChange};
use crate::app::tabs::Tabs;
use crate::command::Mode;
use crate::config::Scheme;

/// The modes whose bindings the page lists, in the order it lists them.
const MODES: [Mode; 3] = [Mode::Insert, Mode::Normal, Mode::Visual];

impl Session {
    /// Shows the page of settings, in a tab of its own that is opened if
    /// there is none, and gives it the keyboard in insert mode, where its
    /// keys are its own.
    pub(super) fn open_settings(&mut self) {
        let page = self.page_pane();
        let tab = page.and_then(|pane| self.tabs.tab_of(pane).map(|tab| (pane, tab)));
        match tab {
            Some((pane, tab)) => {
                self.change(|tabs, _| tabs.select_tab(tab));
                self.focus_pane(pane);
            }
            None => self.change_with(Source::Page, Tabs::new_tab),
        }
        if self.focus_is_page() {
            self.enter_insert();
        }
        self.settings_wanted = true;
        self.refresh_page();
    }

    /// The pane that shows the page, if there is one.
    pub(super) fn page_pane(&mut self) -> Option<PaneId> {
        self.panes
            .iter_mut()
            .find(|pane| pane.is_page())
            .map(|pane| pane.id())
    }

    /// Whether the keyboard is in the page.
    fn focus_is_page(&self) -> bool {
        let focused = self.tabs.focused().and_then(|pane| self.panes.get(pane));
        focused.is_some_and(Pane::is_page)
    }

    /// Tells the page what the session knows that it shows: the key
    /// bindings, the profiles and the colour scheme in use. Called wherever
    /// those may have changed.
    pub(super) fn refresh_page(&mut self) {
        let Some(page) = self.page_pane() else {
            return;
        };
        let bindings = MODES
            .iter()
            .map(|mode| (*mode, self.keymap.bindings(*mode)))
            .collect();
        let profiles = self
            .catalog
            .list_own()
            .iter()
            .map(|profile| ProfileLine {
                name: profile.name.clone(),
                runs: profile.describe(),
            })
            .collect();
        let scheme = self.scheme;
        if let Some(pane) = self.panes.get_mut(page) {
            pane.edit_page(|page| {
                page.set_scheme(scheme);
                page.set_bindings(bindings);
                page.set_profiles(profiles);
            });
        }
    }

    /// The colour scheme that the page asks the window to be shown in, while
    /// it has the keyboard: the one that its selection is on, if it is on
    /// one.
    pub(super) fn page_preview(&self) -> Option<&'static Scheme> {
        let focused = self.tabs.focused()?;
        self.panes.get(focused)?.page_preview()
    }

    /// Takes what the page asked for after a key, a click or text went to
    /// the pane `id`, and does what is the session's: runs a command,
    /// keeps a scheme, and notes a setting that is to be written.
    pub(super) fn take_page_requests(&mut self, id: PaneId) {
        let asked = self
            .panes
            .get_mut(id)
            .and_then(|pane| pane.edit_page(|page| page.take_requests()));
        for request in asked.unwrap_or_default() {
            match request {
                Request::Set(change) => self.setting_changes.push(change),
                Request::Keep(scheme) => {
                    self.keep_scheme(scheme);
                    self.settings_wanted = true;
                }
                Request::Run(command) => self.execute(command),
            }
        }
    }

    /// A click of the left button in the page, at the cell (`col`, `row`) of
    /// it, which is the `clicks`th of a series.
    pub(super) fn click_page(&mut self, id: PaneId, col: u16, row: u16, clicks: u8) {
        if let Some(pane) = self.panes.get_mut(id) {
            pane.edit_page(|page| page.click(col, row, clicks));
        }
        self.take_page_requests(id);
    }

    /// The settings that the page asked to be put in the config file, or
    /// taken out of it, since the last call, oldest first. Each is returned
    /// once, and it is for the caller to write it: the session does not
    /// look at whether it was. Say what comes of it with
    /// [`Session::set_settings_file`], or [`Session::setting_refused`].
    ///
    /// Ask after every event that can have reached the page: a key press, a
    /// click.
    pub fn take_setting_changes(&mut self) -> Vec<SettingChange> {
        mem::take(&mut self.setting_changes)
    }

    /// Whether the page is to be given the config file again, which it is
    /// when it opens, when the file may have been changed, and when a colour
    /// scheme was kept. Each time this says so, it says so once. False
    /// while there is no page.
    pub fn take_settings_wanted(&mut self) -> bool {
        let wanted = mem::take(&mut self.settings_wanted);
        wanted && self.page_pane().is_some()
    }

    /// Notes that the config file may have been changed, and the page is to
    /// be given it again.
    pub fn settings_file_changed(&mut self) {
        self.settings_wanted = true;
    }

    /// Gives the page the config file: where it is, which is for it to say,
    /// and what it holds, or `None` if it is not there, or why it cannot be
    /// read.
    pub fn set_settings_file(
        &mut self,
        file: Option<String>,
        text: Result<Option<String>, String>,
    ) {
        let Some(page) = self.page_pane() else {
            return;
        };
        if let Some(pane) = self.panes.get_mut(page) {
            pane.edit_page(|page| page.set_file(file, text));
        }
    }

    /// Tells the page that a setting could not be written, which `why` says
    /// for the user.
    pub fn setting_refused(&mut self, why: &str) {
        let Some(page) = self.page_pane() else {
            return;
        };
        if let Some(pane) = self.panes.get_mut(page) {
            pane.edit_page(|page| page.refuse(why));
        }
    }
}
