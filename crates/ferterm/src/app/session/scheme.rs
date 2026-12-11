//! The colour scheme, as the session has it: which one the window is shown
//! in, and the list of schemes that the user chooses one from.
//!
//! The session does not draw, and does not read or write the config file. It
//! says which scheme the window is to be shown in ([`Session::color_scheme`])
//! and which one the user has chosen ([`Session::take_kept_scheme`]), and
//! whoever shows it paints the window and writes the file.
//!
//! While the list is up, the scheme the window is shown in is the one the
//! list has selected, so a user sees each scheme on the whole window,
//! the strip and the grid and what is on them, before choosing. There is
//! nothing to take back when the list goes without a choice: with the list
//! gone, the scheme in use is the one that is asked for again. So Escape,
//! a click in another pane and a command run from elsewhere all leave the
//! window as it was.

use super::Session;
use crate::app::modal::Choosing;
use crate::config::Scheme;

impl Session {
    /// Tells the session which colour scheme is in use, which is the one
    /// in the config file or the built-in one. The list of schemes opens
    /// with this one selected.
    pub fn set_color_scheme(&mut self, scheme: &'static Scheme) {
        self.scheme = scheme;
        self.refresh_page();
    }

    /// The colour scheme that the window is to be shown in now: the one
    /// that the list of schemes has selected while it is up, and the one in
    /// use otherwise.
    ///
    /// Ask after every event. This is cheap, and it is all that is needed
    /// to follow the selection and to put the window back.
    pub fn color_scheme(&self) -> &'static Scheme {
        let preview = self.modal.as_ref().and_then(|modal| modal.preview());
        preview
            .or_else(|| self.page_preview())
            .unwrap_or(self.scheme)
    }

    /// The scheme that the user chose from the list since the last call,
    /// if one. It is in use from then on, and it is for the caller to put
    /// its name in the config file. Each choice is returned once.
    pub fn take_kept_scheme(&mut self) -> Option<&'static Scheme> {
        self.kept_scheme.take()
    }

    /// Opens the list of schemes over the focused pane, with the one in
    /// use selected.
    pub(super) fn choose_color_scheme(&mut self) {
        let Some(pane) = self.tabs.focused().and_then(|pane| self.panes.get(pane)) else {
            return;
        };
        let choosing = Choosing::schemes(self.scheme, pane.terminal());
        self.modal = Some(Box::new(choosing));
    }

    /// Makes `scheme`, which the user chose from the list, the one in use.
    pub(super) fn keep_scheme(&mut self, scheme: &'static Scheme) {
        self.scheme = scheme;
        self.kept_scheme = Some(scheme);
        self.refresh_page();
    }
}
