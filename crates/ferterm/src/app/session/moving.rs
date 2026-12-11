//! A tab that goes from one session to another, with its shells running.
//!
//! A window has a session of its own, and a tab can be dragged out of it
//! into another window, or into one of its own. The panes go with it, each
//! as it is: the program in its shell, what its terminal shows and has
//! scrolled off, the modes the program has asked for, its title and
//! colours. So do the name of the tab, its colour, whether it is pinned,
//! the zoom and the focus. What belongs to the window and not to the tab
//! stays: the keys that were held, the notice, the font size, and the
//! normal mode of the keyboard.
//!
//! A pane that has no shell yet, because its tab was not shown since the
//! program started, goes as it is: with what it is to be started with.
//! Its shell is started when the tab is shown in the window it goes to.
//!
//! A pane keeps its number, which is the program's and not a window's, so
//! that what wakes the program for a pane need not be told that it has
//! moved: [`Session::owns`] says which session it is for now.

use std::fmt;

use super::{Session, WindowRequest};
use crate::app::pane::{Pane, PaneId};
use crate::app::remember::Start;
use crate::app::tabs::{Change, Detached};

/// A tab that has been taken out of one session and is to be put in
/// another, with its panes.
///
/// Whoever has one is to put it in a session, which may be the one it came
/// from: a tab that is let go of is not closed as a tab is, and its shells
/// are not ended and waited for.
pub struct TabParts {
    tab: Detached,
    /// The panes that have a shell, in the order the tab lists them.
    panes: Vec<Pane>,
    /// The panes that have none yet, each with what starts it.
    held: Vec<(PaneId, Start)>,
}

impl TabParts {
    /// The panes of the tab, in the order the tab lists them, whether or
    /// not they have a shell yet.
    pub fn panes(&self) -> Vec<PaneId> {
        self.tab.panes()
    }
}

impl fmt::Debug for TabParts {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TabParts")
            .field("panes", &self.panes())
            .finish()
    }
}

impl Session {
    /// Whether the tab of `pane` is one of this session's: the pane is
    /// held, with a shell or to be given one. The session that a wake for a
    /// pane is for is the one that says so.
    pub fn owns(&self, pane: PaneId) -> bool {
        self.tabs.tab_of(pane).is_some()
    }

    /// Takes the tab at `index` out of the session, with its panes and
    /// their shells, which are neither ended nor waited for. The tab is
    /// not one that was closed, and is not kept to be opened again here.
    ///
    /// What the window shows follows as it does where a tab is closed: if
    /// it was the tab on show, the tab after it is, or the tab before it
    /// if there is none after. The last tab to go leaves the session with
    /// none, which is [`Session::is_over`] for whoever has the window.
    ///
    /// `None` if there is no such tab.
    pub fn take_tab(&mut self, index: usize) -> Option<TabParts> {
        let ids = self.tabs.panes_of(index)?;
        let mut detached = None;
        // The model first, and then the shells: the panes are still here
        // to be told that the focus has left them.
        self.change(|tabs, _| match tabs.detach(index) {
            Some((tab, change)) => {
                detached = Some(tab);
                change
            }
            None => Change::NONE,
        });
        let tab = detached?;
        let (mut panes, mut held) = (Vec::new(), Vec::new());
        for id in ids {
            match self.panes.take(id) {
                Some(pane) => panes.push(pane),
                None => held.extend(self.remember.release(id).map(|start| (id, start))),
            }
            self.remember.forget(id);
            self.signals.forget(id);
        }
        // A tab that was out of sight leaves nothing else to say that the
        // row of tabs is not what the file has.
        self.touch();
        Some(TabParts { tab, panes, held })
    }

    /// Puts the tab `parts` in the row at `at`, or last if there are not as
    /// many tabs, and shows it: its panes are given the cells of this
    /// window, with their terminals sized to those, and a pane that has no
    /// shell yet is started now. What the programs in the panes printed on
    /// the way is applied as it is for any pane that was woken.
    ///
    /// A pinned tab goes among the pinned ones, as it does where tabs are
    /// moved by hand, and any other behind them.
    ///
    /// # Errors
    ///
    /// Gives `parts` back, and changes nothing, if a pane of it is a pane
    /// of this session already: that is no tab of any other session.
    pub fn put_tab(&mut self, parts: TabParts, at: usize) -> Result<(), Box<TabParts>> {
        if parts.panes().into_iter().any(|pane| self.owns(pane)) {
            return Err(Box::new(parts));
        }
        let TabParts { tab, panes, held } = parts;
        for pane in panes {
            self.panes.adopt(pane);
        }
        for (pane, start) in held {
            self.remember.hold(pane, start);
        }
        self.change(|tabs, _| tabs.attach(tab, at).unwrap_or(Change::NONE));
        // A page of settings that came is told what this window knows, and
        // is given the file again, as one that was opened here is.
        if self.page_pane().is_some() {
            self.settings_wanted = true;
            self.refresh_page();
        }
        Ok(())
    }

    /// Asks the window to move the tab on show into a window of its own. A
    /// window that has that tab only is that window already, and a notice
    /// says so.
    pub(super) fn ask_tab_to_new_window(&mut self) {
        match self.tabs.active() {
            Some(active) if self.tabs.tab_count() > 1 => {
                self.ask_window(WindowRequest::TabToNewWindow(active));
            }
            _ => self.notify(vec!["this is the only tab of its window".to_owned()]),
        }
    }

    /// Whether the user asked to quit, which is for the whole program, and
    /// is not what a session with no tab left is: that is its window to
    /// close, and the other windows go on.
    pub fn quit_asked(&self) -> bool {
        self.quit
    }
}
