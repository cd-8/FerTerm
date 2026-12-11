//! What the commands that are about the row of tabs do: naming a tab,
//! colouring it, and the menu of what can be done to it.
//!
//! The commands that move a tab, go to one or close some are one call each
//! to the model of tabs, which `Session::execute` makes itself. These are
//! the ones that put a list or a line over the pane first, and then do
//! what the answer says.

use ferterm_core::Terminal;

use super::Session;
use crate::app::modal::{Asking, Choosing};
use crate::render::Rgb;

impl Session {
    /// Opens the line that asks for a name for the tab on show, over the
    /// pane with the focus. It starts with the name that the tab has, which
    /// is the title of its shell where the user has given it none.
    pub(super) fn ask_tab_name(&mut self) {
        let Some(active) = self.tabs.active() else {
            return;
        };
        let name = self.tab_name(active);
        self.modal = Some(Box::new(Asking::tab_name(&name)));
    }

    /// Opens the list of colours for the tab on show, over the pane with the
    /// focus.
    pub(super) fn choose_tab_color(&mut self) {
        if let Some(terminal) = self.focused_terminal() {
            let choosing = Choosing::tab_colors(terminal);
            self.modal = Some(Box::new(choosing));
        }
    }

    /// Opens the menu of the tab on show over the pane with the focus, with
    /// the keys that run what it lists in the mode the keyboard is in.
    pub(super) fn open_tab_menu(&mut self) {
        let bindings = self.keymap.bindings(self.mode());
        let watch = self.tabs.watch();
        if let Some(terminal) = self.focused_terminal() {
            let choosing = Choosing::tab_menu(&bindings, watch, terminal);
            self.modal = Some(Box::new(choosing));
        }
    }

    /// Gives the tab on show the name `name`, which is the answer that a
    /// line asked for. An empty name gives it the title of its shell again,
    /// and so does the title itself, left as it was offered: the tab is not
    /// made to keep a title that its shell would have changed.
    pub(super) fn rename_active_tab(&mut self, name: &str) {
        let Some(active) = self.tabs.active() else {
            return;
        };
        let unnamed = self
            .tabs
            .tab_marks()
            .nth(active)
            .is_some_and(|mark| mark.name.is_none());
        if unnamed && name.trim() == self.tab_name(active) {
            return;
        }
        if self.tabs.rename_tab(active, name) {
            self.touch();
        }
    }

    /// Gives the tab on show `color`, or none.
    pub(super) fn color_active_tab(&mut self, color: Option<Rgb>) {
        if let Some(active) = self.tabs.active()
            && self.tabs.set_tab_color(active, color)
        {
            self.touch();
        }
    }

    /// What the tab at `index` is called: the name the user gave it, or the
    /// title of its focused pane's shell.
    fn tab_name(&self, index: usize) -> String {
        let mark = self.tabs.tab_marks().nth(index);
        if let Some(name) = mark.and_then(|mark| mark.name) {
            return name.to_owned();
        }
        let mut title = String::new();
        let focus = self.tabs.tab_focuses().nth(index);
        if let Some(pane) = focus.and_then(|pane| self.panes.get(pane)) {
            pane.title(&mut title);
        }
        title
    }

    /// The terminal of the pane with the focus, which a list is put over.
    fn focused_terminal(&self) -> Option<&Terminal> {
        let pane = self.tabs.focused()?;
        Some(self.panes.get(pane)?.terminal())
    }
}
