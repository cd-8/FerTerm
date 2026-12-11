//! What the session remembers of its tabs: that they are opened again at the
//! next start, that a tab that was closed can be opened again, and what is
//! written to the file in between.
//!
//! The model of tabs holds every pane that there is, and a shell is started
//! for a pane only when its tab is first shown. Until then the pane is held
//! back with what is to start it ([`Remember`](super::super::remember)). A
//! window that opens on five tabs of three panes each starts the three
//! panes of the one that is shown, and the other twelve when their tabs are.
//! A pane that is held is a pane of the model like any other, for the
//! titles and for every command that does something to tabs; it has no
//! terminal to show, and none is asked for, since nothing of a tab that is
//! not on show is.
//!
//! A tab that is closed is described as it is closed, while its panes are
//! still there to ask what ran in them and where ([`Session::bury_closed`]),
//! and a tab that is opened again is held back and shown like any other,
//! with panes of its own.
//!
//! What is written to the file is a description of the tabs as they are
//! when it is asked for, so that when it is asked for after a change does
//! not matter. Whoever owns the session asks when it is due, which is a
//! moment that [`Session::due`] says.

use std::time::Instant;

use ferterm_core::Size;

use super::Session;
use crate::app::area::Area;
use crate::app::pane::PaneId;
use crate::app::panes::{Panes, Source};
use crate::app::recordings::Recordings;
use crate::app::remember::{self, Restored, Start, TabNote};
use crate::app::tabs::{Closed, Tabs};
use crate::input::Keymap;
use crate::state;

impl Session {
    /// A session of the tabs that `restored` describes, in a window that has
    /// `grid` cells for its panes. The panes of the tab that is shown are
    /// started at once, and those of the other tabs when their tab is.
    ///
    /// `spawn` is as it is for [`Session::new`], and is asked first for the
    /// pane that [`FIRST_PANE`](crate::app::panes::FIRST_PANE) names, which
    /// is the pane with the focus in the tab that is shown. Its shell is the
    /// one `spawn` gives, and not
    /// what `restored` says it runs: whoever has started it has seen to
    /// that.
    ///
    /// # Errors
    ///
    /// Returns the message of `spawn` if the first shell cannot be started.
    pub fn restore(
        grid: Size,
        spawn: super::Spawn,
        keymap: Keymap,
        font_px: f32,
        hint_alphabet: &str,
        recordings: Recordings,
        restored: Restored,
    ) -> Result<Session, String> {
        let panes = Panes::new(spawn);
        Session::restoring(
            panes,
            grid,
            keymap,
            font_px,
            hint_alphabet,
            recordings,
            restored,
        )
    }

    /// As [`Session::restore`], with the panes that the shells are started
    /// in, whose numbers may be shared with those of other windows.
    ///
    /// # Errors
    ///
    /// Returns the message of the spawner of `panes` if the first shell
    /// cannot be started.
    pub fn restoring(
        panes: Panes,
        grid: Size,
        keymap: Keymap,
        font_px: f32,
        hint_alphabet: &str,
        recordings: Recordings,
        restored: Restored,
    ) -> Result<Session, String> {
        let mut session =
            Session::starting(panes, grid, keymap, font_px, hint_alphabet, recordings)?;
        session.open_tabs(restored);
        Ok(session)
    }

    /// Opens the tabs that `restored` describes in a session that has none,
    /// which is a window of its own to open on them: its panes are given
    /// the numbers that come next in the program, and the shells of the tab
    /// that is shown are started now, in the cells the window has. Those of
    /// the other tabs are started when their tab is shown.
    ///
    /// Nothing is opened, and the session is as it was, if nothing that was
    /// described makes tabs.
    pub fn open_restored(&mut self, restored: &Restored) {
        let first = self.panes.next_id().0;
        self.open_tabs(restored.renumbered(first));
    }

    /// Has the tabs that `restored` describes, in place of those there are,
    /// and holds back the panes that have no shell yet.
    fn open_tabs(&mut self, restored: Restored) {
        let shapes: Vec<_> = restored.tabs.iter().map(|note| note.tab.clone()).collect();
        let Some(tabs) = Tabs::restore(&shapes, restored.active) else {
            // Nothing that was described makes tabs: the one that there is
            // will do.
            return;
        };
        self.tabs = tabs;
        self.panes.reserve(restored.next_number());
        for note in restored.tabs {
            for (pane, start) in note.starts {
                // The one that was started ahead has its shell.
                if self.panes.get(pane).is_none() {
                    self.remember.hold(pane, start);
                }
            }
        }
        self.lay_out();
        self.terminal_changed();
        self.overlay_stale = true;
        self.titles_stale = true;
    }

    /// Starts the shells of the panes that are held back and have cells in
    /// `places`, which is where the panes of the tab on show are about to
    /// go. A notice says why for each that cannot be started, and those are
    /// returned: the model has them still, and is to close them.
    pub(super) fn start_waiting(&mut self, places: &[(PaneId, Area)]) -> Vec<PaneId> {
        let mut failed = Vec::new();
        if !self.remember.is_holding() {
            return failed;
        }
        let mut told = Vec::new();
        for &(pane, area) in places {
            let Some(start) = self.remember.release(pane) else {
                continue;
            };
            match self.start_from(pane, area.size(), &start) {
                Ok(Some(said)) => told.push(said),
                Ok(None) => {}
                Err(why) => {
                    // A release build has no console to say it on.
                    eprintln!("ferterm: {why}");
                    told.push(why);
                    failed.push(pane);
                }
            }
        }
        if !told.is_empty() {
            self.notify(told);
        }
        failed
    }

    /// Starts the shell of `pane` in a terminal of `size` cells, as `start`
    /// says: what was asked for, or else what stands in for it, or else
    /// what new tabs open with. Returns the line to tell the user when
    /// something stood in.
    ///
    /// # Errors
    ///
    /// Returns the message for the user of the first of them if none of them
    /// can be started.
    fn start_from(
        &mut self,
        pane: PaneId,
        size: Size,
        start: &Start,
    ) -> Result<Option<String>, String> {
        let mut sources = Vec::new();
        match &start.profile {
            Some(profile) => sources.push(Source::Profile(profile)),
            None => sources.push(Source::Shell),
        }
        if let Some(profile) = &start.fallback {
            sources.push(Source::Profile(profile));
        }
        if start.profile.is_some() {
            sources.push(Source::Shell);
        }
        let mut first = None;
        for source in sources {
            match self.panes.start_as(pane, size, source) {
                Ok(_) => {
                    let said = first.map(|why| format!("{why}; something else is run instead"));
                    return Ok(said);
                }
                Err(why) => {
                    first.get_or_insert(why);
                }
            }
        }
        Err(first.unwrap_or_default())
    }

    /// What starts `pane` again, if it can be: what it was started from, in
    /// the directory it is in, or what it is held back to be started with.
    /// Not for a pane that plays a recording, or that is not there.
    fn start_of(&self, pane: PaneId) -> Option<Start> {
        match self.panes.get(pane) {
            // A pane that was started from no profile is not one that plays
            // a recording if it has a shell to type in.
            Some(pane) => {
                let live = pane.takes_text() || pane.profile().is_some();
                live.then(|| Start::of(pane.profile_here()))
            }
            None => self.remember.held(pane).cloned(),
        }
    }

    /// The tabs as notes, each pane with what starts it, in the order of the
    /// row.
    fn notes(&self) -> Vec<TabNote> {
        let note = |tab: crate::app::tabs::TabShape| {
            let panes = tab.shape.panes();
            let starts = panes
                .into_iter()
                .filter_map(|pane| Some((pane, self.start_of(pane)?)));
            TabNote {
                starts: starts.collect(),
                tab,
            }
        };
        self.tabs.shapes().into_iter().map(note).collect()
    }

    /// Keeps the description of the tabs that the model says have gone since
    /// it was last asked, to open them again. Called before the shells of
    /// their panes are ended, while there is still something to ask them.
    pub(super) fn bury_closed(&mut self) {
        for Closed { index, tab } in self.tabs.take_closed() {
            let panes = tab.shape.panes();
            let starts = panes
                .into_iter()
                .filter_map(|pane| Some((pane, self.start_of(pane)?)));
            let note = TabNote {
                starts: starts.collect(),
                tab,
            };
            if let Some(note) = note.pruned() {
                self.remember.bury(index, note);
            }
        }
    }

    /// Opens again the tab that was closed last, in the place it had, and
    /// shows it. Its panes are started as they were, in the directories
    /// they were in, and are new panes: what they showed is gone. Does
    /// nothing if no tab that was closed is kept.
    pub(super) fn reopen_closed_tab(&mut self) {
        let Some((index, note)) = self.remember.raise() else {
            return;
        };
        let first = self.panes.next_id().0;
        let TabNote { tab, starts } = note.renumbered(first);
        let panes = tab.shape.panes();
        self.panes.reserve(first + panes.len() as u32);
        for (pane, start) in starts {
            self.remember.hold(pane, start);
        }
        self.change(|tabs, _| tabs.insert_tab(index, &tab));
        // Whatever was held for a tab that did not open is not for any
        // pane there is.
        for pane in panes {
            if self.tabs.tab_of(pane).is_none() {
                self.remember.forget(pane);
            }
        }
    }

    /// Notes that something has changed that the file holds.
    pub(super) fn touch(&mut self) {
        self.remember.touch(Instant::now());
    }

    /// Whether the tabs are written down: they are not unless the program
    /// was started to restore them and to be restored, and they are not
    /// where it is set to forget.
    pub fn set_remembering(&mut self, on: bool) {
        self.remember.set_writing(on);
    }

    /// Whether the tabs are written down, and what changed in them is due to
    /// be written at `now`.
    pub fn remember_is_due(&self, now: Instant) -> bool {
        self.remember.is_due(now)
    }

    /// The tabs as the file holds them, with the window as `window` says it
    /// is.
    pub fn remembered(&self, window: Option<state::Window>) -> state::Saved {
        let active = self.tabs.active().unwrap_or(0);
        remember::saved(&self.notes(), active, window)
    }

    /// What is to be written to the file now, if it is due at `now` and is
    /// not what was written already: the tabs as they are, with the window
    /// as `window` gives it, which is asked for only if the file is due.
    /// Whoever writes it says so with [`Session::wrote`].
    pub fn take_remembered(
        &mut self,
        now: Instant,
        window: impl FnOnce() -> Option<state::Window>,
    ) -> Option<state::Saved> {
        if !self.remember.is_due(now) {
            return None;
        }
        let saved = self.remembered(window());
        self.remember.settle(&saved).then_some(saved)
    }

    /// What is to be written to the file as the program ends, whether or not
    /// it is due: the tabs as they are, unless that is what was written
    /// already. `None` too where the tabs are not written down.
    pub fn take_last_remembered(&mut self, window: Option<state::Window>) -> Option<state::Saved> {
        if !self.remember.is_writing() {
            return None;
        }
        let saved = self.remembered(window);
        self.remember.settle(&saved).then_some(saved)
    }

    /// Says that `saved`, which [`Session::take_remembered`] gave, has been
    /// written.
    pub fn wrote(&mut self, saved: state::Saved) {
        self.remember.wrote(saved);
    }
}
