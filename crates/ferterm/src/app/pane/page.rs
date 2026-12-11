//! The pane that shows the settings: a terminal that [`SettingsPage`]
//! writes into.
//!
//! There is no program here, and no thread. The terminal is written when the
//! page changes: when a key or a click reaches it, when it is given what it
//! shows, when its size changes. Each change is drawn at once, so the
//! terminal is always what the page looks like, and the one who owns the pane
//! has nothing to do for it while nothing happens.
//!
//! The terminal keeps no scrollback: the page scrolls itself, keeping the
//! row that is selected in view.

use ferterm_core::{Size, Terminal};

use crate::app::settings_page::SettingsPage;

/// What a tab that shows the page is called.
pub(super) const TITLE: &str = "Settings";

/// The page and the terminal it is drawn in.
pub(super) struct Page {
    terminal: Terminal,
    model: SettingsPage,
}

impl Page {
    /// A page of `size` cells, drawn.
    pub fn new(size: Size) -> Page {
        let mut page = Page {
            terminal: Terminal::with_scrollback(size, 0),
            model: SettingsPage::new(size),
        };
        page.model.draw(&mut page.terminal);
        page
    }

    pub fn terminal(&self) -> &Terminal {
        &self.terminal
    }

    pub fn terminal_mut(&mut self) -> &mut Terminal {
        &mut self.terminal
    }

    /// The colour scheme that the selection of the page is on, if it is on
    /// one.
    pub fn preview(&self) -> Option<&'static crate::config::Scheme> {
        self.model.preview()
    }

    /// Whether the user asked to close the page.
    pub fn is_done(&self) -> bool {
        self.model.is_done()
    }

    /// Does `change` to the page and draws it again. Returns what `change`
    /// returned, and whether anything was written to the terminal.
    pub fn edit<R>(&mut self, change: impl FnOnce(&mut SettingsPage) -> R) -> (R, bool) {
        let result = change(&mut self.model);
        let drawn = self.model.draw(&mut self.terminal);
        (result, drawn)
    }

    /// Gives the page `size` cells, and draws it for them. True if that is
    /// another size than it had.
    pub fn resize(&mut self, size: Size) -> bool {
        let changed = self.model.resize(size);
        if changed {
            self.model.draw(&mut self.terminal);
        }
        changed
    }
}
