//! Opening a window, and taking a tab out of one to put it in another.
//!
//! A tab that leaves a window goes with its panes, and the shells that run
//! in them go on running: what moves is the pane, with its terminal, its
//! scrollback and its pipes to the shell. The tab keeps what is its own: its
//! name, its colour, whether it is pinned, how its panes are divided, which
//! is zoomed and which has the keyboard. The panes are given the cells of
//! the window they come to.
//!
//! Where a window is opened for the tab, it is opened first, which can fail,
//! and only then is the tab taken out of its window: a window that cannot be
//! had leaves the tab where it was. The tab that is put in another window is
//! given back to the one it came from if the other will not have it.

use winit::event_loop::ActiveEventLoop;

use super::{Windows, drop_order};
use crate::app::Starter;
use crate::app::setup::Setup;
use crate::command::Command;
use crate::state;

impl Windows {
    /// Opens a window beside the window `from`, with a new tab that opens
    /// with what new tabs open with, and gives it the keyboard. A window or a
    /// shell that cannot be had is told in a notice of `from`.
    pub(super) fn new_window(
        &mut self,
        event_loop: &ActiveEventLoop,
        setup: &Setup,
        starter: &Starter,
        from: usize,
    ) {
        let place = self.uis[from].view.place_beside();
        let opened = self.open_empty(event_loop, setup, starter, place.as_ref(), setup.font_px());
        let mut ui = match opened {
            Ok(ui) => ui,
            Err(said) => {
                let said = format!("cannot open another window: {said}");
                self.uis[from].session.notify(vec![said]);
                return;
            }
        };
        ui.session.execute(Command::NewTab);
        if ui.session.is_over() {
            // The shell could not be started, which stderr has the reason of.
            self.lingering.extend(ui.session.end_all());
            let said = "cannot open another window: its shell could not be started".to_owned();
            self.uis[from].session.notify(vec![said]);
            return;
        }
        self.add(ui);
    }

    /// Puts a window that has been made in the program, shows it with its
    /// first picture, and gives it the keyboard.
    fn add(&mut self, mut ui: crate::app::ui::Ui) {
        ui.show();
        ui.view.raise();
        self.uis.push(ui);
        self.touch_roster();
    }

    /// Moves the tab `tab` of the window `from` into a window of its own,
    /// which is put as `place` says if it does, and shows it. The shells go
    /// on running. A window that cannot be had, or a tab that is not there,
    /// is told in a notice of `from`, and nothing is moved.
    pub(super) fn tab_to_new_window(
        &mut self,
        event_loop: &ActiveEventLoop,
        setup: &Setup,
        starter: &Starter,
        from: usize,
        tab: usize,
        place: Option<state::Window>,
    ) {
        // The text of the window it comes from, which may be zoomed.
        let font_px = self.uis[from].session.font_px();
        let opened = self.open_empty(event_loop, setup, starter, place.as_ref(), font_px);
        let mut ui = match opened {
            Ok(ui) => ui,
            Err(said) => {
                let said = format!("cannot open another window: {said}");
                self.uis[from].session.notify(vec![said]);
                return;
            }
        };
        let Some(parts) = self.uis[from].session.take_tab(tab) else {
            self.lingering.extend(ui.session.end_all());
            return;
        };
        match ui.session.put_tab(parts, 0) {
            Ok(()) => self.add(ui),
            Err(parts) => {
                // Not a tab of another window: it is where it was.
                let _ = self.uis[from].session.put_tab(*parts, tab);
                self.lingering.extend(ui.session.end_all());
            }
        }
    }

    /// The tab `tab` of the window `from` was let go of at `screen` on the
    /// screen, outside its strip: if the strip of another window is there,
    /// it is put in that window, in the place nearest the pointer, and the
    /// window is brought to the front with the tab shown, and otherwise it
    /// goes into a window of its own, which is put with the pointer over its
    /// strip.
    pub(super) fn tab_dropped(
        &mut self,
        event_loop: &ActiveEventLoop,
        setup: &Setup,
        starter: &Starter,
        from: usize,
        tab: usize,
        screen: (i32, i32),
    ) {
        let focused: Vec<u64> = self.uis.iter().map(|ui| ui.focused_at).collect();
        let over = drop_order(&focused, from)
            .into_iter()
            .find_map(|at| Some((at, self.uis[at].view.tab_slot_at(screen)?)));
        match over {
            Some((to, slot)) => self.move_tab(from, tab, to, slot),
            None => {
                let place = self.uis[from].view.place_for_torn(screen);
                self.tab_to_new_window(event_loop, setup, starter, from, tab, place);
            }
        }
    }

    /// Moves the tab `tab` of the window `from` into the window `to`, to the
    /// place `slot` in its row, and brings that window to the front with the
    /// tab shown. The tab stays where it was if the other window will not
    /// have it.
    fn move_tab(&mut self, from: usize, tab: usize, to: usize, slot: usize) {
        let Some(parts) = self.uis[from].session.take_tab(tab) else {
            return;
        };
        match self.uis[to].session.put_tab(parts, slot) {
            Ok(()) => {
                let target = &mut self.uis[to];
                target.fit_panes();
                target.view.raise();
            }
            Err(parts) => {
                let _ = self.uis[from].session.put_tab(*parts, tab);
            }
        }
    }
}
