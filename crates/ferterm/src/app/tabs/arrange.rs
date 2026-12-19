//! What can be done to the panes of the active tab besides dividing and
//! closing them: zoom one so that it has all the cells, move the lines
//! between them, read them in turn, type in all of them at once, and spread
//! them over tabs of their own or gather the panes of all the tabs in one.
//!
//! None of it needs more than the splits of the tab, which is where it is
//! kept ([`Splits`](super::splits::Splits)); what is added here is that each
//! of these acts on the active tab and says what it changed as a [`Change`].
//!
//! # Zoom
//!
//! A zoomed pane has all the cells of its tab. The other panes of the tab
//! keep their shells, and the size their terminals had; they are left out of
//! the [`Layout`](super::Layout) as panes are that a grid has no room for.
//! A tab is zoomed on its focused pane, and that stays so: the zoom ends
//! wherever the focus would move, and wherever the panes would no longer be
//! what they were.
//!
//! - It ends by the same command that began it, and when the focus is moved
//!   in a direction, to the next or previous pane, or to a pane that is
//!   pointed at.
//! - It ends when a pane is split off the zoomed one, and when any pane of
//!   the tab closes, the zoomed one or another.
//! - It ends when a line between panes is moved or the panes are made
//!   equal, which has nothing to show while the lines are out of sight.
//!
//! Each tab has a zoom of its own, which it keeps while another tab is on
//! show.
//!
//! # Moving the lines
//!
//! The lines move by cells and the model keeps proportions: a window that
//! grows and shrinks back leaves every line in proportion where it was, and
//! a step of cells is taken from the grid it is asked for in.
//!
//! # Broadcast
//!
//! A tab can be set to have what is typed go to every pane. The model keeps
//! only whether it is so ([`Tabs::is_broadcasting`]) and which panes there
//! are ([`Tabs::active_panes`]); the panes it reaches, and what is done
//! with a key that is bound, are for the owner to say.

use std::mem;
use std::path::{Path, PathBuf};

use ferterm_core::Size;

use super::splits::Splits;
use super::{Area, Change, PaneId, Tab, TabId, Tabs};
use crate::command::Direction;

impl Tabs {
    /// Gives the focused pane of the active tab all the cells of the tab,
    /// or takes that back if it has them: they come and go with the same
    /// call. The other panes are held as they were, and are left out of the
    /// layout until the zoom ends, which is by this call or by the rules in
    /// the module documentation.
    ///
    /// Does nothing in a tab of one pane, where there is nothing to zoom to.
    pub fn toggle_zoom(&mut self) -> Change {
        let Some(tab) = self.tabs.get_mut(self.active) else {
            return Change::NONE;
        };
        let changed = tab.splits.unzoom() || tab.splits.zoom(tab.focused);
        Change {
            layout: changed,
            ..Change::NONE
        }
    }

    /// True while a pane has all the cells of the active tab. The pane is
    /// the focused one, and the only one the layout has.
    pub fn is_zoomed(&self) -> bool {
        let tab = self.tabs.get(self.active);
        tab.is_some_and(|tab| tab.splits.zoomed().is_some())
    }

    /// Moves the focus to the pane that comes after the focused one in
    /// reading order: from the left to the right, and from the top to the
    /// bottom, as the panes are laid out. After the last it goes round to
    /// the first. Like the focus moved in a direction, it does not look at
    /// the cells of a grid, and goes to a pane that the grid has no room for
    /// as well. Does nothing in a tab of one pane.
    ///
    /// Ends the zoom, if the tab has one.
    pub fn focus_next(&mut self) -> Change {
        self.focus_in_turn(|index, count| (index + 1) % count)
    }

    /// Moves the focus to the pane that comes before the focused one in
    /// reading order, and from the first goes round to the last. See
    /// [`Tabs::focus_next`].
    pub fn focus_previous(&mut self) -> Change {
        self.focus_in_turn(|index, count| (index + count - 1) % count)
    }

    /// Moves the focus to the pane at `turn(index, count)` in the reading
    /// order of the active tab, where `index` is that of the focused pane
    /// and `count` the number of panes.
    fn focus_in_turn(&mut self, turn: impl FnOnce(usize, usize) -> usize) -> Change {
        let Some(tab) = self.tabs.get_mut(self.active) else {
            return Change::NONE;
        };
        let order = tab.splits.reading_order();
        let Some(index) = order.iter().position(|&pane| pane == tab.focused) else {
            return Change::NONE;
        };
        if order.len() < 2 {
            return Change::NONE;
        }
        let unzoomed = tab.splits.unzoom();
        tab.focused = order[turn(index, order.len())];
        Change {
            focus: true,
            layout: unzoomed,
            ..Change::NONE
        }
    }

    /// Moves the line that the focused pane has on its `direction` side by
    /// `cells` cells in that direction, in a grid of `grid` cells: the pane
    /// grows if it has a line there, and shrinks if it reaches the edge of
    /// the tab there and so has the line on the other side moved its way.
    /// What the line stops at, and what the nearest line is, is as
    /// [`Splits::resize`](super::splits::Splits::resize) has it.
    ///
    /// Ends the zoom, if the tab has one, and then moves the line in the
    /// arrangement it brings back. Does nothing if no line moves.
    pub fn resize_pane(&mut self, direction: Direction, grid: Size, cells: u16) -> Change {
        let Some(tab) = self.tabs.get_mut(self.active) else {
            return Change::NONE;
        };
        let unzoomed = tab.splits.unzoom();
        let moved = tab.splits.resize(tab.focused, direction, grid, cells);
        Change {
            layout: unzoomed || moved,
            ..Change::NONE
        }
    }

    /// The git panel of the active tab, if it has one: the tab, and the
    /// repository that the panel shows.
    pub fn git_panel(&self) -> Option<(TabId, &Path)> {
        let tab = self.tabs.get(self.active)?;
        Some((tab.id, tab.git_panel.as_deref()?))
    }

    /// Gives the active tab a git panel for `repository`, or takes it away.
    pub fn set_git_panel(&mut self, repository: Option<PathBuf>) {
        if let Some(tab) = self.tabs.get_mut(self.active) {
            tab.git_panel = repository;
        }
    }

    /// Whether the tab `id` is there and has a git panel.
    pub fn has_git_panel(&self, id: TabId) -> bool {
        let mut tabs = self.tabs.iter();
        tabs.any(|tab| tab.id == id && tab.git_panel.is_some())
    }

    /// Takes the git panel away from the tab `id`, if it is there.
    pub fn drop_git_panel(&mut self, id: TabId) {
        if let Some(tab) = self.tabs.iter_mut().find(|tab| tab.id == id) {
            tab.git_panel = None;
        }
    }

    /// Whether there is a line between panes that [`Tabs::resize_pane`] is to
    /// move for `direction`, be there room to move it or not.
    pub fn has_line_to_move(&self, direction: Direction, grid: Size) -> bool {
        let tab = self.tabs.get(self.active);
        tab.is_some_and(|tab| tab.splits.has_line_to_move(tab.focused, direction, grid))
    }

    /// Moves the line `separator` of the active tab, which is one of those
    /// that [`Tabs::layout`] has for `grid`, to where a pointer at the cell
    /// (column, row) `to` drags it, as far as the panes on either side of
    /// it allow: the cells that [`Splits::drag_line`](super::splits::Splits::drag_line)
    /// says.
    ///
    /// Returns what changed, and where the line is now. That is where it was
    /// if it could not move, and also if no line of the layout is
    /// `separator`, which is what the zoom does to all of them: with a pane
    /// zoomed no line is on show, and this leaves it so. For a drag, give
    /// the line it returned to the call that follows.
    pub fn drag_separator(
        &mut self,
        grid: Size,
        separator: Area,
        to: (u16, u16),
    ) -> (Change, Area) {
        let Some(tab) = self.tabs.get_mut(self.active) else {
            return (Change::NONE, separator);
        };
        if tab.splits.zoomed().is_some() {
            return (Change::NONE, separator);
        }
        let now = tab.splits.drag_line(grid, separator, to);
        let now = now.unwrap_or(separator);
        let change = Change {
            layout: now != separator,
            ..Change::NONE
        };
        (change, now)
    }

    /// Gives every split of the active tab equal shares, so that the panes
    /// in a row are as wide as each other, and those in a column as high:
    /// what [`Splits::equalize`](super::splits::Splits::equalize) says.
    /// Ends the zoom, if the tab has one, and does nothing else if the
    /// shares were equal already.
    pub fn equalize(&mut self) -> Change {
        let Some(tab) = self.tabs.get_mut(self.active) else {
            return Change::NONE;
        };
        let unzoomed = tab.splits.unzoom();
        let changed = tab.splits.equalize();
        Change {
            layout: unzoomed || changed,
            ..Change::NONE
        }
    }

    /// Switches the active tab between having what is typed go to its
    /// focused pane only, and to every pane of it that has a shell. Every
    /// tab starts without. Returns whether it switched: it does not in a
    /// tab of one pane, where it is as if it were on.
    ///
    /// There is nothing else to see to after it, and [`Change`] has nothing
    /// to say about it: what a window shows of it is read back by
    /// [`Tabs::is_broadcasting`].
    ///
    /// A tab that is left with one pane stops broadcasting, by itself.
    /// Another pane that joins it later does not start it again.
    pub fn toggle_broadcast(&mut self) -> bool {
        let Some(tab) = self.tabs.get_mut(self.active) else {
            return false;
        };
        let on = tab.splits.is_broadcasting();
        tab.splits.set_broadcast(!on)
    }

    /// Puts every pane of the active tab in a tab of its own, in place of
    /// that tab: the tabs go in the order that [`Tabs::active_panes`] has the
    /// panes in, and the tab of the focused pane is the active one, as it was
    /// the focused pane that was on show. It is also the tab that was
    /// there: it keeps the name, the colour, the pin and what it is asked to
    /// tell of, where the others have the colour, the pin and what to tell
    /// of, and no name. No pane is added or closed, so no shell is started
    /// or ended.
    ///
    /// The zoom and the broadcasting of the tab end with it. Does nothing
    /// in a tab of one pane.
    pub fn explode_tab(&mut self) -> Change {
        let Some(tab) = self.tabs.get_mut(self.active) else {
            return Change::NONE;
        };
        let panes = tab.splits.panes();
        if panes.len() < 2 {
            return Change::NONE;
        }
        let at = panes.iter().position(|&pane| pane == tab.focused);
        let at = at.unwrap_or(0);
        tab.splits = Splits::new(tab.focused);
        let (color, pinned, watch) = (tab.color, tab.pinned, tab.watch);
        let mut piece = |&pane: &PaneId| {
            let mut tab = Tab::new(pane, self.next_id);
            self.next_id += 1;
            (tab.color, tab.pinned, tab.watch) = (color, pinned, watch);
            tab
        };
        let before: Vec<Tab> = panes[..at].iter().map(&mut piece).collect();
        let after: Vec<Tab> = panes[at + 1..].iter().map(&mut piece).collect();
        let (index, shifted) = (self.active, before.len());
        self.tabs.splice(index + 1..index + 1, after);
        self.tabs.splice(index..index, before);
        self.active += shifted;
        Change {
            layout: true,
            ..Change::NONE
        }
    }

    /// Brings every pane of every other tab into the active tab, each tab's
    /// panes as they were arranged in it, as one more split to the right of
    /// what is there: the first tab's right after the active tab's panes, the
    /// second's right after that, in the order of the tabs. The tabs that
    /// were joined are no more, and the active tab keeps its name, its
    /// colour, its pin, and the focus. No pane is added or closed, so no
    /// shell is started or ended.
    ///
    /// The zoom of the active tab ends, and the other tabs' broadcasting is
    /// dropped. Does nothing with one tab only.
    pub fn combine_tabs(&mut self) -> Change {
        if self.tabs.len() < 2 {
            return Change::NONE;
        }
        let mut tabs = mem::take(&mut self.tabs);
        let mut joined = tabs.remove(self.active);
        joined.splits.unzoom();
        for other in tabs {
            joined.splits.join_right(other.splits);
        }
        self.tabs = vec![joined];
        self.active = 0;
        self.last = None;
        Change {
            layout: true,
            ..Change::NONE
        }
    }

    /// True while what is typed in the active tab goes to every pane in it.
    pub fn is_broadcasting(&self) -> bool {
        let tab = self.tabs.get(self.active);
        tab.is_some_and(|tab| tab.splits.is_broadcasting())
    }

    /// Every pane of the active tab, the ones on show and the ones that a
    /// zoom or the size of the grid leaves out. Those that what is typed
    /// goes to while the tab broadcasts.
    pub fn active_panes(&self) -> Vec<PaneId> {
        let tab = self.tabs.get(self.active);
        tab.map_or_else(Vec::new, |tab| tab.splits.panes())
    }
}
