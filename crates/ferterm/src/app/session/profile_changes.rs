//! Profiles that the user makes, changes and deletes from the program: the
//! forms and lists that ask for it, and what is asked, which is for whoever
//! owns the config file to do.
//!
//! The session does not read or write the config file, as it does not for
//! the colour scheme. It puts up what the user fills in or chooses from, and
//! records what they asked for, as [`ProfileChange`]s that
//! [`Session::take_profile_changes`] gives out. Whoever has the file writes
//! them and tells the session how that went: a profile that could not be
//! written is given back to the user in its form, as filled in
//! ([`Session::reopen_profile_form`]), so that nothing typed is lost to a
//! file that was locked. A profile that was written is in the list once the
//! file has been read again and the session given the catalog of it
//! ([`Session::set_profiles`]).
//!
//! The commands that are here, with no key of their own:
//!
//! - [`Command::NewProfile`] opens the form of a new profile, which is an SSH
//!   connection to begin with.
//! - [`Command::EditProfile`] lists the profiles, and choosing one opens its
//!   form. A profile of the config file is changed where it is. A shell or a
//!   serial port that was found has no table to change: its form makes a new
//!   profile of it, which then takes its place in the list.
//! - [`Command::DeleteProfile`] lists the profiles of the config file and
//!   only those, since a shell that was found is not deleted from anywhere,
//!   and asks whether to delete the one that is chosen.
//! - [`Command::SaveProfile`] opens the form of the profile that the focused
//!   pane was started from, or, if that is a profile of the config file,
//!   the form that changes it.
//!
//! The list of profiles to open a tab with, and the one to switch a pane
//! with, offer the same from their own rows and keys: "New profile" at the
//! end, "Save … as a profile" under what is typed that is a place to connect
//! to, `ctrl+e` to change the profile that is selected and `shift+Delete` to
//! delete it.

use super::super::modal::{Choosing, Confirming, Outcome};
use super::super::profile_form;
use super::Session;
use crate::config;
use crate::profiles::{Profile, Run};

/// What the user asked of the profiles of the config file, for whoever has
/// the file to do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ProfileChange {
    /// Write `profile` into the file: in place of the profile that is called
    /// `replacing`, ignoring case, or, where there is none, after the others.
    Save {
        replacing: Option<String>,
        profile: Box<config::Profile>,
    },
    /// Take the profile with this name, ignoring case, out of the file.
    Delete(String),
}

impl Session {
    /// What the user asked of the profiles of the config file since the last
    /// call, in the order they asked. Each is given once, and it is for the
    /// caller to write them to the file.
    pub fn take_profile_changes(&mut self) -> Vec<ProfileChange> {
        std::mem::take(&mut self.profile_changes)
    }

    /// Opens the form of `profile` again over the focused pane, as it was
    /// filled in, because it could not be written to the file, and says why
    /// in the form and in a notice. `replacing` is as the change that failed
    /// had it.
    pub fn reopen_profile_form(
        &mut self,
        replacing: Option<&str>,
        profile: &config::Profile,
        why: String,
    ) {
        let form = profile_form::open(profile, replacing, &self.names_in_file());
        self.modal = Some(Box::new(form.saying(why.clone())));
        self.notify(vec![why]);
    }

    /// Opens the form of a new profile.
    pub(super) fn new_profile(&mut self) {
        self.open_form(&profile_form::new_profile(), None);
    }

    /// Lists the profiles there are, for the user to choose the one to change.
    pub(super) fn choose_profile_to_edit(&mut self) {
        let Some(pane) = self.tabs.focused().and_then(|pane| self.panes.get(pane)) else {
            return;
        };
        let all = self.catalog.list();
        self.modal = Some(Box::new(Choosing::editing(&all, pane.terminal())));
    }

    /// Lists the profiles of the config file, for the user to choose the one
    /// to delete. With none, a notice says so.
    pub(super) fn choose_profile_to_delete(&mut self) {
        let Some(pane) = self.tabs.focused().and_then(|pane| self.panes.get(pane)) else {
            return;
        };
        let own = self.catalog.list_own();
        if own.is_empty() {
            let said = "the config file has no profiles to delete".to_owned();
            self.notify(vec![said]);
            return;
        }
        self.modal = Some(Box::new(Choosing::deleting(&own, pane.terminal())));
    }

    /// Opens the form of the profile that the focused pane was started from.
    /// A pane that was not started from one, as the first shell of a window
    /// is not, has none, and a notice says so.
    pub(super) fn save_pane_profile(&mut self) {
        let started = self.tabs.focused().and_then(|pane| self.panes.get(pane));
        let Some(profile) = started.and_then(|pane| pane.profile()).cloned() else {
            let said = "this pane was not started from a profile; make one with new_profile";
            self.notify(vec![said.to_owned()]);
            return;
        };
        self.edit_profile(&profile);
    }

    /// Opens the form of `profile`. Where the config file has a profile of
    /// that name, it is that profile that the form changes, as the file has
    /// it. Where it has none, as for a shell or a serial port that was found,
    /// the form is of a new profile made of it.
    pub(super) fn edit_profile(&mut self, profile: &Profile) {
        let usual = self.catalog.on_exit();
        match self.catalog.own(&profile.name) {
            Some(own) => {
                let table = profile_form::from_profile(own, usual);
                let name = own.name.clone();
                self.open_form(&table, Some(&name));
            }
            None => self.open_form(&profile_form::from_profile(profile, usual), None),
        }
    }

    /// Opens the form of a new profile that connects to `run`, which is what
    /// the user typed into a list of profiles, named after where it goes.
    pub(super) fn save_connection(&mut self, run: Run) {
        let profile = self.catalog.connect(run);
        let table = profile_form::from_profile(&profile, self.catalog.on_exit());
        self.open_form(&table, None);
    }

    /// Asks whether to delete the profile called `name`, which is one of the
    /// config file. For a profile that is not, which there is nothing to
    /// delete of, a notice says so.
    pub(super) fn ask_to_delete_profile(&mut self, name: String) {
        let Some(own) = self.catalog.own(&name) else {
            let said =
                format!("{name} is not a profile of the config file; there is nothing to delete");
            self.notify(vec![said]);
            return;
        };
        let name = own.name.clone();
        let question = format!("Delete the profile {name}? Enter to delete, Esc to keep it");
        let yes = Outcome::DeleteProfile(name);
        self.modal = Some(Box::new(Confirming::new(&question, yes)));
    }

    /// Records that the user asked for the profile called `name` to be
    /// deleted.
    pub(super) fn delete_profile(&mut self, name: String) {
        self.profile_changes.push(ProfileChange::Delete(name));
    }

    /// Records that the user asked for `profile` to be written to the file,
    /// in place of the profile called `replacing`, if one is.
    pub(super) fn save_profile(
        &mut self,
        replacing: Option<String>,
        profile: Box<config::Profile>,
    ) {
        self.profile_changes
            .push(ProfileChange::Save { replacing, profile });
    }

    /// Puts up the form of `profile` over the focused pane, which changes the
    /// profile of the file called `replacing`, or makes a new one.
    fn open_form(&mut self, profile: &config::Profile, replacing: Option<&str>) {
        let form = profile_form::open(profile, replacing, &self.names_in_file());
        self.modal = Some(Box::new(form));
    }

    /// The names of the profiles of the config file, which a new profile may
    /// not be given.
    pub(super) fn names_in_file(&self) -> Vec<String> {
        let own = self.catalog.list_own();
        own.into_iter().map(|profile| profile.name).collect()
    }
}
