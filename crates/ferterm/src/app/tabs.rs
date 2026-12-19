//! Splits and tabs: which panes exist, in which tab, and which cells of the
//! window's grid each one takes.
//!
//! Nothing here needs a shell, a terminal or a window. Panes are only named,
//! by the [`PaneId`]s that whoever spawns them hands out. A [`Tabs`] changes
//! nothing but itself, and what takes more than that it hands back for its
//! owner to do: every operation that opens, closes or shows panes returns a
//! [`Change`], which says what shells there are to start and to end and what
//! to look at again. The few that only name, colour or reorder the tabs
//! change no pane's shell or place, and say by a `bool` whether they changed
//! anything.
//!
//! ```text
//!    tab 0         tab 1, active        tab 2
//! ┌─────────┐      ┌─────┬─────┐     ┌─────────┐
//! │         │      │     │  2* │     │    4    │
//! │    0*   │      │  1  ├─────┤     ├─────────┤
//! │         │      │     │  3  │     │    5*   │
//! └─────────┘      └─────┴─────┘     └─────────┘
//! ```
//!
//! The tabs are in a row and one of them is active. Its panes are the ones on
//! show, and [`Tabs::layout`] says where each goes in a grid of a given size.
//! Every tab has one pane with the focus (`*`) and keeps it while another tab
//! is active. The focused pane of the active tab is the one the keyboard is
//! for ([`Tabs::focused`]).
//!
//! Its parts, by what each one knows:
//!
//! - `splits`: the panes of one tab, the splits that arrange them, the cells
//!   that gives each pane in a grid, and which pane lies next to which.
//! - `arrange`: what is done to the panes of the active tab beyond dividing
//!   and closing them: zooming one, moving the lines between them, reading
//!   them in turn, typing in all of them at once.
//! - `shape`: the tabs as plain values, to keep them for the next run, and
//!   the tabs that were closed, to open them again.
//! - `moving`: a tab taken out of one row, whole, and put in another: the
//!   way it goes from one window to another.
//!
//! This file is the row of tabs, the focus of each, and the account of what
//! an operation changed.
//!
//! # Nothing is an error
//!
//! Every operation and every question has an answer for whatever it is
//! asked. Moving the focus to where no pane lies, closing a pane that is not
//! held, selecting a tab that is not there: each does nothing, and says so
//! by returning [`Change::NONE`]. No grid is too small to lay out: panes
//! that it has no room for are left out of the [`Layout`], and are held and
//! can have the focus all the same.
//!
//! # The last pane
//!
//! A tab goes when its last pane closes. When the last tab goes the model is
//! empty ([`Tabs::is_empty`]), which is for its owner to read as the end of
//! the program. An empty model still answers everything, and
//! [`Tabs::new_tab`] or [`Tabs::split`] starts it again.

mod arrange;
mod moving;
mod shape;
mod splits;
mod watches;

#[cfg(test)]
mod regroup_tests;
#[cfg(test)]
mod row_tests;

use std::mem;
use std::path::PathBuf;

use ferterm_core::Size;

pub use self::moving::Detached;
pub use self::shape::{Closed, Shape, TabShape};
use self::splits::Splits;
use super::area::Area;
use super::attention::Watch;
use super::pane::PaneId;
use crate::command::Direction;
use crate::render::Rgb;

/// The tabs of a window, the panes in each of them, and where the focus is.
///
/// Its owner keeps a shell for every pane held ([`Tabs::panes`]) and follows
/// up on the [`Change`] that each operation returns.
#[derive(Debug)]
pub struct Tabs {
    /// In the order they are shown in. None once the last pane has closed.
    tabs: Vec<Tab>,
    /// The index of the active tab: always that of a tab while there is
    /// one, and 0 while there is none.
    active: usize,
    /// The tab that was shown before the active one, by its [`Tab::id`], for
    /// [`Tabs::toggle_last_tab`] to go back to. `None` while that tab is not
    /// there any more, or none was shown before.
    last: Option<TabId>,
    /// The [`Tab::id`] the next tab opened gets.
    next_id: TabId,
    /// The tabs that have gone since [`Tabs::take_closed`] was last called,
    /// the first to go first.
    closed: Vec<Closed>,
}

/// What tells a tab from every other that the same row has held. A tab that
/// comes from the row of another window has another one there.
pub type TabId = u64;

#[derive(Debug)]
struct Tab {
    splits: Splits,
    /// The pane with the focus, which is one of `splits`.
    focused: PaneId,
    /// Tells this tab from every other that the model has held. An index
    /// does not: it changes as tabs come and go and are moved.
    id: TabId,
    /// What the user called the tab. `None` leaves it to be named after
    /// the title of the shell in its focused pane.
    name: Option<String>,
    /// The colour the user gave the tab, if any.
    color: Option<Rgb>,
    /// Whether a pane of this tab printed something while another tab was
    /// shown, and the tab has not been shown since.
    activity: bool,
    /// Whether the user pinned the tab. Pinned tabs are the first of the
    /// row, in the order they were pinned in, and the commands that close
    /// other tabs leave them be.
    pinned: bool,
    /// What the tab is asked to tell the user of, and what it has not yet.
    watch: Watch,
    /// The repository that the git panel beside the panes shows, if the tab
    /// has one.
    git_panel: Option<PathBuf>,
}

impl Tab {
    fn new(pane: PaneId, id: TabId) -> Tab {
        Tab {
            splits: Splits::new(pane),
            focused: pane,
            id,
            name: None,
            color: None,
            activity: false,
            pinned: false,
            watch: Watch::default(),
            git_panel: None,
        }
    }
}

/// The colours that a tab can be given, each by its name: those that Tabby
/// has for its tabs. A tab can also have none.
pub const TAB_COLORS: [(&str, Rgb); 6] = [
    ("Blue", Rgb(0x02, 0x75, 0xd8)),
    ("Green", Rgb(0x5c, 0xb8, 0x5c)),
    ("Orange", Rgb(0xf0, 0xad, 0x4e)),
    ("Purple", Rgb(0x61, 0x3d, 0x7c)),
    ("Red", Rgb(0xd9, 0x53, 0x4f)),
    ("Yellow", Rgb(0xff, 0xd5, 0x00)),
];

/// What a tab shows of itself besides the panes in it, for whoever draws the
/// row of tabs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Mark<'a> {
    /// What the user called the tab, or `None` for it to be named after its
    /// shell.
    pub name: Option<&'a str>,
    /// The colour the user gave the tab.
    pub color: Option<Rgb>,
    /// A pane of the tab printed something since it was last shown. Never
    /// true of the active tab.
    pub activity: bool,
    /// The user pinned the tab ([`Tabs::pin_tab`]).
    pub pinned: bool,
}

/// What an operation on a [`Tabs`] changed, for its owner to follow up on.
///
/// After anything but [`Change::NONE`], what [`Tabs`] says of its tabs may
/// differ too: how many there are, which is active, and the focused pane of
/// each.
#[must_use = "it names the panes whose shells are to be started and ended"]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    /// The pane that joined the model and has no shell yet: the one the
    /// operation was given.
    pub opened: Option<PaneId>,
    /// The pane that was divided to make room for the one that opened, with
    /// which it now shares the cells it had. `None` if no pane opened, or
    /// one opened in a tab of its own.
    pub divided: Option<PaneId>,
    /// The panes that left the model, whose shells are to be ended.
    pub closed: Vec<PaneId>,
    /// [`Tabs::layout`] may answer differently than before: another tab is
    /// on show, or the one on show has gained or lost a pane, or has its
    /// panes arranged otherwise (see [`Tabs::toggle_zoom`] and
    /// [`Tabs::resize_pane`]).
    pub layout: bool,
    /// [`Tabs::focused`] answers differently than before.
    pub focus: bool,
}

impl Change {
    /// Nothing changed.
    pub const NONE: Change = Change {
        opened: None,
        divided: None,
        closed: Vec::new(),
        layout: false,
        focus: false,
    };

    /// Other panes are on show than before, and another has the focus.
    const SHOWN: Change = Change {
        opened: None,
        divided: None,
        closed: Vec::new(),
        layout: true,
        focus: true,
    };
}

impl Tabs {
    /// One tab holding the one pane `first`, which has the focus.
    pub fn new(first: PaneId) -> Tabs {
        Tabs {
            tabs: vec![Tab::new(first, 0)],
            active: 0,
            last: None,
            next_id: 1,
            closed: Vec::new(),
        }
    }

    /// No tab at all, as the model is once its last pane has closed: for an
    /// owner that is about to be given a tab by [`Tabs::attach`].
    pub fn empty() -> Tabs {
        Tabs {
            tabs: Vec::new(),
            active: 0,
            last: None,
            next_id: 0,
            closed: Vec::new(),
        }
    }

    /// Divides the focused pane in two and puts `new` in the half that lies
    /// in `direction`, where it gets the focus, as in tmux: on the left or
    /// on the right of a line down the pane, or above or below a line
    /// across it. The pane that is divided keeps the other half, and the
    /// [`Change`] names it. No other pane gets other cells for it, unless
    /// the grid is so small that a pane would be left without any:
    /// [`Layout`] has the rules.
    ///
    /// A split is made whatever the size of the window. In a grid too
    /// small for the two halves, the [`Layout`] has room for the one above
    /// or on the left alone, whichever of the two panes that is. An owner
    /// that does not want such a split can close `new` again, which puts
    /// everything back as it was.
    ///
    /// An empty model has no pane to divide, and `new` gets a tab of its
    /// own as it does from [`Tabs::new_tab`]. A `new` that is held already
    /// is not added a second time: nothing changes.
    ///
    /// A zoomed pane ([`Tabs::toggle_zoom`]) is divided as any other is,
    /// and the zoom ends: all of the panes are on show, the new one too.
    pub fn split(&mut self, direction: Direction, new: PaneId) -> Change {
        if self.tab_of(new).is_some() {
            return Change::NONE;
        }
        let Some(tab) = self.tabs.get_mut(self.active) else {
            return self.new_tab(new);
        };
        let divided = tab.focused;
        tab.splits.split(divided, direction, new);
        tab.focused = new;
        Change {
            opened: Some(new),
            divided: Some(divided),
            ..Change::SHOWN
        }
    }

    /// Takes `pane` out of the model, whichever tab it is in and whether or
    /// not it has the focus. Does nothing if it is not held.
    ///
    /// Its space goes to the other side of the split it was a side of, and
    /// that split is no more. If it had the focus of its tab, the focus
    /// goes to its neighbour on that other side: the pane that
    /// [`Tabs::move_focus`] towards that side would have taken it to. So
    /// closing a pane right after the split that made it puts everything
    /// back as it was, the focus included.
    ///
    /// A tab goes with its last pane, and the tabs after it move up one. If
    /// it was the active tab, the tab after it becomes active, or the tab
    /// before it if there is none after. The last tab leaves the model
    /// empty.
    ///
    /// Whichever pane of a tab with a zoomed pane it is, and whether or
    /// not that is the zoomed one, the zoom of that tab ends. A tab that is
    /// left with one pane stops broadcasting ([`Tabs::toggle_broadcast`]).
    pub fn close(&mut self, pane: PaneId) -> Change {
        let Some(index) = self.tab_of(pane) else {
            return Change::NONE;
        };
        let shown = index == self.active;
        let tab = &mut self.tabs[index];
        let had_focus = tab.focused == pane;
        match tab.splits.remove(pane) {
            Some(heir) if had_focus => tab.focused = heir,
            Some(_) => {}
            // It was the only pane of the tab, and so had its focus.
            None => {
                self.remove_tab(index);
            }
        }
        Change {
            closed: vec![pane],
            layout: shown,
            focus: shown && had_focus,
            ..Change::NONE
        }
    }

    /// Moves the focus to the pane that lies next to the focused one in
    /// `direction`, across the line that ends it on that side. Where the
    /// focused pane reaches the edge of the tab the focus stays: it does
    /// not go round to the far edge.
    ///
    /// Where several panes lie along that line, the focus goes to the one
    /// level with the top left corner of the focused pane. Going left or
    /// right that is the pane which the top edge of the focused pane runs
    /// into, and going up or down the one its left edge runs into; if the
    /// edge runs into a line between two panes, it is the one below or to
    /// the right of that line.
    ///
    /// Which pane that is follows from the splits and not from the cells of
    /// a grid. The same keys lead to the same pane in a window of any size,
    /// and also to a pane that the grid has no room for.
    ///
    /// While a pane is zoomed ([`Tabs::toggle_zoom`]) the other panes are
    /// out of sight, and this ends the zoom, so that the focus is seen to
    /// go where it goes. It does that where there is no pane to go to as
    /// well, and the focus stays.
    pub fn move_focus(&mut self, direction: Direction) -> Change {
        let Some(tab) = self.tabs.get_mut(self.active) else {
            return Change::NONE;
        };
        let unzoomed = tab.splits.unzoom();
        let Some(neighbour) = tab.splits.neighbour(tab.focused, direction) else {
            return Change {
                layout: unzoomed,
                ..Change::NONE
            };
        };
        tab.focused = neighbour;
        Change {
            focus: true,
            layout: unzoomed,
            ..Change::NONE
        }
    }

    /// Moves the focus to `pane`, wherever in the active tab it is: the
    /// pane that is pointed at. Does nothing if `pane` has the focus
    /// already or is not a pane of the active tab. The focus of a tab that
    /// is not on show is not changed this way, nor is that tab shown. A
    /// zoomed pane ends its zoom when another gets the focus.
    pub fn focus(&mut self, pane: PaneId) -> Change {
        let Some(tab) = self.tabs.get_mut(self.active) else {
            return Change::NONE;
        };
        if tab.focused == pane || !tab.splits.holds(pane) {
            return Change::NONE;
        }
        let unzoomed = tab.splits.unzoom();
        tab.focused = pane;
        Change {
            focus: true,
            layout: unzoomed,
            ..Change::NONE
        }
    }

    /// Opens a tab that holds the one pane `pane`, right after the active
    /// tab, and makes it the active one. In an empty model it is the only
    /// tab. It goes behind the pinned tabs if the active one is among them:
    /// a tab that is not pinned does not go in front of one that is.
    ///
    /// A `pane` that is held already is not added a second time: nothing
    /// changes.
    pub fn new_tab(&mut self, pane: PaneId) -> Change {
        if self.tab_of(pane).is_some() {
            return Change::NONE;
        }
        let index = if self.is_empty() {
            0
        } else {
            (self.active + 1).max(self.pinned_count())
        };
        self.tabs.insert(index, Tab::new(pane, self.next_id));
        self.next_id += 1;
        self.show(index);
        Change {
            opened: Some(pane),
            ..Change::SHOWN
        }
    }

    /// Makes the tab after the active one active, and from the last tab
    /// goes round to the first, as vim's `g t` does. With fewer than two
    /// tabs nothing changes.
    pub fn next_tab(&mut self) -> Change {
        let count = self.tabs.len().max(1);
        self.select_tab((self.active + 1) % count)
    }

    /// Makes the tab before the active one active, and from the first tab
    /// goes round to the last, as vim's `g T` does. With fewer than two
    /// tabs nothing changes.
    pub fn previous_tab(&mut self) -> Change {
        let count = self.tabs.len().max(1);
        self.select_tab((self.active + count - 1) % count)
    }

    /// Makes the tab at `index` active, counting from 0 in the order of
    /// [`Tabs::tab_focuses`]. Does nothing if that tab is active already or
    /// there is no such tab.
    pub fn select_tab(&mut self, index: usize) -> Change {
        if index == self.active || index >= self.tabs.len() {
            return Change::NONE;
        }
        self.show(index);
        Change::SHOWN
    }

    /// Makes the tab that was shown before the active one active again, as
    /// `alt+tab` does between windows: so the same command goes back and
    /// forth between two tabs. Does nothing if no other tab was shown
    /// before, or the one that was is closed.
    pub fn toggle_last_tab(&mut self) -> Change {
        let index = self
            .last
            .and_then(|id| self.tabs.iter().position(|tab| tab.id == id));
        index.map_or(Change::NONE, |index| self.select_tab(index))
    }

    /// Closes every tab but the active one, with all their panes, which the
    /// change lists as closed in the order of the tabs. The active tab and
    /// what is on show stay as they are. Pinned tabs are not closed.
    pub fn close_other_tabs(&mut self) -> Change {
        let mut closed = self.close_tabs(0, self.active);
        // Pinned tabs before the active one may be left, which moves it.
        closed.extend(self.close_tabs(self.active + 1, self.tabs.len()));
        Change {
            closed,
            ..Change::NONE
        }
    }

    /// Closes every tab after the active one, with all their panes, but the
    /// pinned ones. The active tab and what is on show stay as they are.
    pub fn close_tabs_to_the_right(&mut self) -> Change {
        let closed = self.close_tabs(self.active + 1, self.tabs.len());
        Change {
            closed,
            ..Change::NONE
        }
    }

    /// Closes every tab before the active one, with all their panes, but
    /// the pinned ones. The active tab and what is on show stay as they
    /// are, and it is the first tab now unless a pinned one is left.
    pub fn close_tabs_to_the_left(&mut self) -> Change {
        let closed = self.close_tabs(0, self.active);
        Change {
            closed,
            ..Change::NONE
        }
    }

    /// Names the tab at `index` as the user wants it called. A name that is
    /// blank is none: the tab is named after its shell again. Returns
    /// whether the tab's name changed, which is not if there is no such tab
    /// or it was called that already.
    pub fn rename_tab(&mut self, index: usize, name: &str) -> bool {
        let name = name.trim();
        let name = (!name.is_empty()).then(|| name.to_owned());
        match self.tabs.get_mut(index) {
            Some(tab) if tab.name != name => {
                tab.name = name;
                true
            }
            _ => false,
        }
    }

    /// Gives the tab at `index` a colour, or none with `None`. Returns
    /// whether the colour changed, which is not if there is no such tab or
    /// it had that colour already.
    pub fn set_tab_color(&mut self, index: usize, color: Option<Rgb>) -> bool {
        match self.tabs.get_mut(index) {
            Some(tab) if tab.color != color => {
                tab.color = color;
                true
            }
            _ => false,
        }
    }

    /// Pins the tab at `index`, or takes its pin off with `false`. A tab
    /// that is pinned goes to the end of the pinned tabs at the start of the
    /// row, behind those that were pinned before it, and one that is not
    /// pinned any more goes to the start of the others, right behind the
    /// pinned ones. The tab that is active is still the active one. Returns
    /// whether the tab changed, which is not if there is no such tab or it
    /// was as asked already.
    ///
    /// Pinned tabs are left alone by [`Tabs::close_other_tabs`] and by the
    /// two that close the tabs on one side of the active one. Closing the
    /// tab itself ([`Tabs::close_tab_at`], [`Tabs::close_tab`]) closes it,
    /// pinned or not.
    pub fn pin_tab(&mut self, index: usize, pinned: bool) -> bool {
        match self.tabs.get_mut(index) {
            Some(tab) if tab.pinned != pinned => tab.pinned = pinned,
            _ => return false,
        }
        // With the flag set, the count is of the tabs that are pinned now:
        // the last place among them if this is one, and the first place
        // behind them if it is not.
        let count = self.pinned_count();
        let to = if pinned { count - 1 } else { count };
        self.move_tab(index, to);
        true
    }

    /// Pins the active tab if it is not pinned, and takes its pin off if it
    /// is: see [`Tabs::pin_tab`]. Returns whether anything changed, which
    /// is not in an empty model.
    pub fn toggle_pin_tab(&mut self) -> bool {
        let pinned = self.tabs.get(self.active).is_some_and(|tab| tab.pinned);
        self.pin_tab(self.active, !pinned)
    }

    /// Moves the tab at `from` to `to`, and the tabs between them by one
    /// place the other way. The tab that is active is still the active one,
    /// wherever it has gone. Returns whether anything moved, which is not
    /// if either place has no tab or they are the same.
    ///
    /// A pinned tab stays among the pinned ones, and any other tab behind
    /// them: a `to` on the other side of that line is taken as the nearest
    /// place on the tab's own side of it.
    pub fn move_tab(&mut self, from: usize, to: usize) -> bool {
        let count = self.tabs.len();
        if from >= count || to >= count {
            return false;
        }
        let pinned = self.pinned_count();
        let to = if self.tabs[from].pinned {
            to.min(pinned - 1)
        } else {
            to.max(pinned)
        };
        if from == to {
            return false;
        }
        let tab = self.tabs.remove(from);
        self.tabs.insert(to, tab);
        let active = self.active;
        self.active = if active == from {
            to
        } else if from < active && active <= to {
            active - 1
        } else if to <= active && active < from {
            active + 1
        } else {
            active
        };
        true
    }

    /// Moves the active tab one place towards the first. The first tab does
    /// not go round to the end: nothing moves.
    pub fn move_tab_left(&mut self) -> bool {
        self.active
            .checked_sub(1)
            .is_some_and(|to| self.move_tab(self.active, to))
    }

    /// Moves the active tab one place towards the last. The last tab does
    /// not go round to the start: nothing moves.
    pub fn move_tab_right(&mut self) -> bool {
        self.move_tab(self.active, self.active + 1)
    }

    /// Notes that `pane` printed something. If its tab is not the one on
    /// show, the tab is marked as having activity until it is shown. Returns
    /// whether that is a change to what the tab shows: it is not if the
    /// pane's tab is on show, is already marked, or is not held.
    pub fn note_output(&mut self, pane: PaneId) -> bool {
        match self.tab_of(pane) {
            Some(index) if index != self.active => {
                !mem::replace(&mut self.tabs[index].activity, true)
            }
            _ => false,
        }
    }

    /// Closes the tab at `index`, whether or not it is the active one, with
    /// every pane in it, which the change lists as closed. If it is not the
    /// active tab, that stays active and what is on show stays as it is.
    /// Does nothing if there is no such tab.
    pub fn close_tab_at(&mut self, index: usize) -> Change {
        if index == self.active {
            return self.close_tab();
        }
        if index >= self.tabs.len() {
            return Change::NONE;
        }
        let tab = self.remove_tab(index);
        Change {
            closed: tab.splits.panes(),
            ..Change::NONE
        }
    }

    /// Closes the active tab with every pane in it, which the change lists
    /// as closed. The tab after it becomes active, or the tab before it if
    /// there is none after; the last tab leaves the model empty, and in an
    /// empty model nothing changes.
    pub fn close_tab(&mut self) -> Change {
        if self.is_empty() {
            return Change::NONE;
        }
        let tab = self.remove_tab(self.active);
        Change {
            closed: tab.splits.panes(),
            ..Change::SHOWN
        }
    }

    /// Where the panes of the active tab go in a grid of `grid` cells, and
    /// the separators between them, by the rules that [`Layout`] sets out.
    /// Nothing at all if the model is empty or the grid has no cells.
    pub fn layout(&self, grid: Size) -> Layout {
        let tab = self.tabs.get(self.active);
        tab.map_or_else(Layout::default, |tab| tab.splits.layout(grid))
    }

    /// The pane the keyboard is for: the focused pane of the active tab.
    /// `None` only if the model is empty.
    pub fn focused(&self) -> Option<PaneId> {
        self.tabs.get(self.active).map(|tab| tab.focused)
    }

    /// Every pane held, tab after tab.
    pub fn panes(&self) -> Vec<PaneId> {
        let tabs = self.tabs.iter();
        tabs.flat_map(|tab| tab.splits.panes()).collect()
    }

    /// The index of the tab that holds `pane`, or `None` if `pane` is not
    /// held.
    pub fn tab_of(&self, pane: PaneId) -> Option<usize> {
        self.tabs.iter().position(|tab| tab.splits.holds(pane))
    }

    /// How many tabs there are.
    pub fn tab_count(&self) -> usize {
        self.tabs.len()
    }

    /// The index of the active tab. `None` only if the model is empty.
    pub fn active(&self) -> Option<usize> {
        (!self.is_empty()).then_some(self.active)
    }

    /// The focused pane of every tab, in the order of the tabs: the pane a
    /// tab is to be named after.
    pub fn tab_focuses(&self) -> impl ExactSizeIterator<Item = PaneId> {
        self.tabs.iter().map(|tab| tab.focused)
    }

    /// What every tab shows of itself besides its panes, in the order of the
    /// tabs.
    pub fn tab_marks(&self) -> impl ExactSizeIterator<Item = Mark<'_>> {
        self.tabs.iter().map(|tab| Mark {
            name: tab.name.as_deref(),
            color: tab.color,
            activity: tab.activity,
            pinned: tab.pinned,
        })
    }

    /// True once the last pane has closed, and until a pane is added again.
    pub fn is_empty(&self) -> bool {
        self.tabs.is_empty()
    }

    /// Makes the tab at `index`, which must be there, the active one. The
    /// tab that was active is the one that [`Tabs::toggle_last_tab`] goes
    /// back to, and the one that is shown now has had all its activity seen.
    fn show(&mut self, index: usize) {
        if self.active != index
            && let Some(shown) = self.tabs.get(self.active)
        {
            self.last = Some(shown.id);
        }
        self.active = index;
        self.tabs[index].activity = false;
        self.tabs[index].watch.seen();
    }

    /// Takes the tabs from index `from` up to but not including `to` out of
    /// the row, except the pinned ones, and returns the panes that went
    /// with them. None of them may be the active tab, which stays the
    /// active one.
    fn close_tabs(&mut self, from: usize, to: usize) -> Vec<PaneId> {
        let to = to.min(self.tabs.len());
        let (active, last) = (self.active, self.last);
        let (mut kept, mut gone) = (Vec::new(), Vec::new());
        let (mut before_active, mut last_is_gone) = (0, false);
        for (index, tab) in mem::take(&mut self.tabs).into_iter().enumerate() {
            if (from..to).contains(&index) && !tab.pinned {
                before_active += usize::from(index < active);
                last_is_gone |= Some(tab.id) == last;
                gone.push((index, tab));
            } else {
                kept.push(tab);
            }
        }
        self.tabs = kept;
        self.active -= before_active;
        if last_is_gone {
            self.last = None;
        }
        // Each is noted where it was in the row before any of them went.
        for (index, tab) in &gone {
            self.note_closed(*index, tab);
        }
        gone.iter()
            .flat_map(|(_, tab)| tab.splits.panes())
            .collect()
    }

    /// How many tabs are pinned, which are the first of the row, except
    /// while a tab that has just been pinned or unpinned is on its way to
    /// its place.
    fn pinned_count(&self) -> usize {
        self.tabs.iter().filter(|tab| tab.pinned).count()
    }

    /// Takes the tab at `index` out of the row, as one that has closed: it
    /// is noted as that. The active tab stays the active one; if it is the
    /// one taken out, the tab after it takes its place, or the tab before it
    /// if there is none after.
    fn remove_tab(&mut self, index: usize) -> Tab {
        let tab = self.take_out(index);
        self.note_closed(index, &tab);
        tab
    }

    /// Takes the tab at `index` out of the row, and sees to the rest as
    /// [`Tabs::remove_tab`] does, but does not note it as closed.
    fn take_out(&mut self, index: usize) -> Tab {
        let tab = self.tabs.remove(index);
        if index < self.active {
            self.active -= 1;
        }
        // Past the end only if the last tab of the row went while active.
        self.active = self.active.min(self.tabs.len().saturating_sub(1));
        // A tab that took the place of the one that went is shown now. And
        // there is no going back to a tab that is closed, or to the one that
        // is shown.
        if let Some(shown) = self.tabs.get_mut(self.active) {
            shown.activity = false;
            shown.watch.seen();
            if self.last == Some(shown.id) {
                self.last = None;
            }
        }
        if self.last == Some(tab.id) {
            self.last = None;
        }
        tab
    }
}

/// Where the panes of a tab go in a grid, and the lines between them.
///
/// The areas of the panes and of the separators tile the grid: every cell of
/// it is in exactly one of them. This is how the cells are shared out:
///
/// - A split gives one row or one column of cells to its separator, as vim
///   and tmux do, and divides the rest between its two sides in half. Of an
///   odd number, the side above or on the left gets the one more.
/// - Where that would leave a side too small for every pane in it to have a
///   cell, and the other side can spare some, the line moves by as much as
///   it takes. So every pane has a cell whenever the grid has room for that.
/// - Where the grid has no room for that, panes are left out. Room is given
///   from the top left: the side of a split above or on the left is fitted
///   first, and the other side gets what is over. If that is not a cell or
///   more next to a separator, the other side is left out and the first side
///   takes it all.
///
/// A layout follows from the panes, their splits and the size of the grid
/// and from nothing else: the same three always give the same layout, and a
/// grid that grows and shrinks back gives back the layout it had.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Layout {
    /// The panes that have room, each with the cells it takes, which are
    /// never none: a pane without room is not listed. A split's side above
    /// or on the left comes before its other side.
    pub panes: Vec<(PaneId, Area)>,
    /// The lines between panes. A split whose second side is left out has
    /// none.
    pub separators: Vec<Separator>,
}

impl Layout {
    /// The cells `pane` takes, or `None` if it takes none: it is not one of
    /// the panes laid out, or the grid has no room for it.
    pub fn area(&self, pane: PaneId) -> Option<Area> {
        let placed = self.panes.iter().find(|(placed, _)| *placed == pane);
        placed.map(|&(_, area)| area)
    }
}

/// The cells between the two sides of a split, where a line is to be drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Separator {
    /// One row of cells if `axis` is horizontal, one column if it is
    /// vertical, as long as the two sides it is between.
    pub area: Area,
    /// The way the line runs, which is the axis of the split.
    pub axis: Axis,
}

/// The way the line between the two sides of a split runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Axis {
    /// Across: one side is above the line and the other below it.
    Horizontal,
    /// Down: one side is on the left of the line and the other on its
    /// right.
    Vertical,
}

/// What the tests of this module and of its parts start from.
#[cfg(test)]
mod testing {
    use super::*;

    /// Draws `layout` as text, a string for each row of `grid`. A cell of a
    /// pane shows the pane's number, in base 36 to keep it to one character,
    /// and a cell of a separator shows `|` or `-`.
    ///
    /// Fails the test unless the layout tiles the grid with areas that have
    /// cells, lists no pane twice, and has separators one cell thick.
    pub fn picture(layout: &Layout, grid: Size) -> Vec<String> {
        let mut cells = vec![vec![None; usize::from(grid.cols)]; usize::from(grid.rows)];
        let mut paint = |area: Area, mark: char| {
            assert!(area.cols > 0 && area.rows > 0, "{area:?} has no cells");
            let (left, top) = (usize::from(area.col), usize::from(area.row));
            for row in top..top + usize::from(area.rows) {
                for col in left..left + usize::from(area.cols) {
                    let cell = cells.get_mut(row).and_then(|cells| cells.get_mut(col));
                    let cell = cell.unwrap_or_else(|| panic!("{area:?} leaves {grid:?}"));
                    let taken = cell.replace(mark);
                    assert_eq!(taken, None, "column {col} of row {row} is taken twice");
                }
            }
        };
        for (index, &(pane, area)) in layout.panes.iter().enumerate() {
            let earlier = &layout.panes[..index];
            assert!(
                earlier.iter().all(|&(other, _)| other != pane),
                "{pane:?} is listed twice"
            );
            paint(area, char::from_digit(pane.0 % 36, 36).unwrap());
        }
        for separator in &layout.separators {
            let (thickness, mark) = match separator.axis {
                Axis::Horizontal => (separator.area.rows, '-'),
                Axis::Vertical => (separator.area.cols, '|'),
            };
            assert_eq!(thickness, 1, "{separator:?}");
            paint(separator.area, mark);
        }
        let mark = |cell: Option<char>| cell.expect("a cell is left over");
        let text = |row: Vec<Option<char>>| row.into_iter().map(mark).collect();
        cells.into_iter().map(text).collect()
    }

    /// The pane that `layout` shows next to `pane` in `direction`, level
    /// with its top left corner: the one with the cell that is past the
    /// separator there. `None` if that is past the edge of the grid, if the
    /// cell is a separator's, or if `pane` is not shown.
    pub fn beside(layout: &Layout, pane: PaneId, direction: Direction) -> Option<PaneId> {
        let from = layout.area(pane)?;
        let (left, top) = (i32::from(from.col), i32::from(from.row));
        let (col, row) = match direction {
            Direction::Left => (left - 2, top),
            Direction::Up => (left, top - 2),
            Direction::Right => (left + i32::from(from.cols) + 1, top),
            Direction::Down => (left, top + i32::from(from.rows) + 1),
        };
        let shown = layout.panes.iter().find(|(_, area)| {
            let cols = i32::from(area.col)..i32::from(area.col) + i32::from(area.cols);
            let rows = i32::from(area.row)..i32::from(area.row) + i32::from(area.rows);
            cols.contains(&col) && rows.contains(&row)
        });
        shown.map(|&(pane, _)| pane)
    }

    /// A grid in which cells show proportions exactly, as long as splits are
    /// nested less than a dozen deep: of a number of cells that is one less
    /// than a power of two, a split gives its line one and each side the
    /// same number, which again is one less than a power of two.
    pub const EXACT: Size = Size::new(u16::MAX, u16::MAX);

    /// Numbers that look random and are the same every time.
    pub struct Dice(pub u64);

    impl Dice {
        /// A number from 0 to `sides - 1`.
        pub fn roll(&mut self, sides: u64) -> u64 {
            self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1);
            (self.0 >> 33) % sides
        }

        /// One of `choices`.
        pub fn pick<T: Copy>(&mut self, choices: &[T]) -> T {
            choices[self.roll(choices.len() as u64) as usize]
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Axis::{Horizontal, Vertical};
    use super::testing::{Dice, EXACT, beside, picture};
    use super::*;
    use crate::command::Command;
    use crate::command::Direction::{Down, Left, Right, Up};

    mod arrange;

    /// The grid the pictures of these tests are drawn in.
    const GRID: Size = Size::new(9, 5);

    /// What going to another tab changes.
    const SHOWN: Change = Change::SHOWN;

    /// The four directions, in the order of the keys `h`, `j`, `k` and `l`.
    const WAYS: [Direction; 4] = [Left, Down, Up, Right];

    fn pane(number: u32) -> PaneId {
        PaneId(number)
    }

    fn panes<const N: usize>(numbers: [u32; N]) -> [PaneId; N] {
        numbers.map(pane)
    }

    /// What adding pane `number` in a tab of its own changes.
    fn opened(number: u32) -> Change {
        Change {
            opened: Some(pane(number)),
            ..SHOWN
        }
    }

    /// Divides the focused pane with pane `number` on the side that lies
    /// in `direction`, and checks that the change says so.
    fn split(tabs: &mut Tabs, direction: Direction, number: u32) {
        let divided = tabs.focused();
        assert!(divided.is_some(), "no pane to divide");
        let change = tabs.split(direction, pane(number));
        let expected = Change {
            divided,
            ..opened(number)
        };
        assert_eq!(change, expected, "{direction:?} of {divided:?}");
    }

    /// What closing the panes `numbers` changes, given whether they were on
    /// show and whether the pane the keyboard was for is among them.
    fn closed(numbers: &[u32], layout: bool, focus: bool) -> Change {
        Change {
            closed: numbers.iter().copied().map(pane).collect(),
            layout,
            focus,
            ..Change::NONE
        }
    }

    /// The picture of the active tab in `GRID`, which it is checked to tile.
    fn drawn(tabs: &Tabs) -> Vec<String> {
        picture(&tabs.layout(GRID), GRID)
    }

    /// The number of the pane the keyboard is for.
    fn focused(tabs: &Tabs) -> Option<u32> {
        tabs.focused().map(|pane| pane.0)
    }

    /// The row of tabs: the number of the focused pane of each.
    fn focuses(tabs: &Tabs) -> Vec<u32> {
        tabs.tab_focuses().map(|pane| pane.0).collect()
    }

    /// Moves the focus in `direction` and returns the number of the pane it
    /// went to, or `None` if it stayed. Checks that the change says as much.
    fn go(tabs: &mut Tabs, direction: Direction) -> Option<u32> {
        let before = tabs.focused();
        let change = tabs.move_focus(direction);
        if tabs.focused() == before {
            assert_eq!(change, Change::NONE);
            return None;
        }
        let moved = Change {
            focus: true,
            ..Change::NONE
        };
        assert_eq!(change, moved);
        focused(tabs)
    }

    /// One tab: pane 0 beside pane 1 above pane 2, which has the focus.
    ///
    /// ```text
    /// 0000|1111
    /// 0000|1111
    /// 0000|----
    /// 0000|2222
    /// 0000|2222
    /// ```
    fn three() -> Tabs {
        let mut tabs = Tabs::new(pane(0));
        split(&mut tabs, Right, 1);
        split(&mut tabs, Down, 2);
        tabs
    }

    /// Three tabs of one pane each, panes 0, 1 and 2. The last is active.
    fn three_tabs() -> Tabs {
        let mut tabs = Tabs::new(pane(0));
        assert_eq!(tabs.new_tab(pane(1)), opened(1));
        assert_eq!(tabs.new_tab(pane(2)), opened(2));
        tabs
    }

    /// Three tabs: pane 0, then panes 1, 2 and 3 arranged as `three` has its
    /// panes, then pane 4. The last is active.
    fn five_in_three_tabs() -> Tabs {
        let mut tabs = Tabs::new(pane(0));
        assert_eq!(tabs.new_tab(pane(1)), opened(1));
        split(&mut tabs, Right, 2);
        split(&mut tabs, Down, 3);
        assert_eq!(tabs.new_tab(pane(4)), opened(4));
        tabs
    }

    // Splitting.

    #[test]
    fn it_starts_as_one_tab_of_one_pane() {
        let tabs = Tabs::new(pane(4));
        assert!(!tabs.is_empty());
        assert_eq!(tabs.tab_count(), 1);
        assert_eq!(tabs.active(), Some(0));
        assert_eq!(tabs.focused(), Some(pane(4)));
        assert_eq!(tabs.panes(), [pane(4)]);
        assert_eq!(tabs.tab_of(pane(4)), Some(0));
        assert_eq!(focuses(&tabs), [4]);
        let layout = tabs.layout(GRID);
        assert_eq!(layout.panes, [(pane(4), Area::of(GRID))]);
        assert_eq!(layout.separators, []);
    }

    #[test]
    fn a_split_puts_the_new_pane_beside_or_below_and_gives_it_the_focus() {
        let mut tabs = Tabs::new(pane(0));
        split(&mut tabs, Right, 1);
        assert_eq!(focused(&tabs), Some(1));
        assert_eq!(drawn(&tabs), ["0000|1111"; 5]);

        // The pane with the focus is the one divided next.
        split(&mut tabs, Down, 2);
        assert_eq!(focused(&tabs), Some(2));
        assert_eq!(
            drawn(&tabs),
            [
                "0000|1111",
                "0000|1111",
                "0000|----",
                "0000|2222",
                "0000|2222"
            ]
        );
        assert_eq!(tabs.panes(), panes([0, 1, 2]));
        assert_eq!(tabs.tab_count(), 1);
    }

    #[test]
    fn a_split_puts_the_new_pane_on_the_left_or_above_as_well() {
        let mut tabs = Tabs::new(pane(0));
        split(&mut tabs, Left, 1);
        assert_eq!(focused(&tabs), Some(1));
        assert_eq!(drawn(&tabs), ["1111|0000"; 5]);

        // It is the new pane again that is divided next, and the one it
        // was split off stays where it is.
        split(&mut tabs, Up, 2);
        assert_eq!(focused(&tabs), Some(2));
        assert_eq!(
            drawn(&tabs),
            [
                "2222|0000",
                "2222|0000",
                "----|0000",
                "1111|0000",
                "1111|0000"
            ]
        );
        // A pane is listed before the one below it or on its right.
        assert_eq!(tabs.panes(), panes([2, 1, 0]));
        // The focus finds each of them where it lies.
        assert_eq!(go(&mut tabs, Down), Some(1));
        assert_eq!(go(&mut tabs, Right), Some(0));
        assert_eq!(go(&mut tabs, Left), Some(2));
    }

    #[test]
    fn a_split_divides_the_focused_pane_wherever_the_focus_has_gone() {
        let mut tabs = three();
        assert_eq!(go(&mut tabs, Left), Some(0));
        split(&mut tabs, Down, 3);
        assert_eq!(focused(&tabs), Some(3));
        assert_eq!(
            drawn(&tabs),
            [
                "0000|1111",
                "0000|1111",
                "----|----",
                "3333|2222",
                "3333|2222"
            ]
        );
    }

    #[test]
    fn the_sides_are_those_of_the_split_commands() {
        let split_by = |name: &str| {
            let direction = match name.parse() {
                Ok(Command::Split(direction)) => direction,
                other => panic!("`{name}` is {other:?}"),
            };
            let mut tabs = Tabs::new(pane(0));
            split(&mut tabs, direction, 1);
            drawn(&tabs)
        };
        assert_eq!(split_by("split_left"), ["1111|0000"; 5]);
        assert_eq!(split_by("split_right"), ["0000|1111"; 5]);
        let below = [
            "000000000",
            "000000000",
            "---------",
            "111111111",
            "111111111",
        ];
        assert_eq!(split_by("split_down"), below);
        let above = [
            "111111111",
            "111111111",
            "---------",
            "000000000",
            "000000000",
        ];
        assert_eq!(split_by("split_up"), above);

        // The names these two had when a split was called after the line
        // that divides the pane, as vim calls it: `ctrl+w s` puts one
        // window above another, and `ctrl+w v` puts them side by side.
        assert_eq!(split_by("split_horizontal"), below);
        assert_eq!(split_by("split_vertical"), ["0000|1111"; 5]);
    }

    #[test]
    fn a_pane_that_is_held_is_not_added_a_second_time() {
        let mut tabs = three();
        assert_eq!(tabs.new_tab(pane(3)), opened(3));
        for held in 0..4 {
            for direction in WAYS {
                assert_eq!(tabs.split(direction, pane(held)), Change::NONE);
            }
            assert_eq!(tabs.new_tab(pane(held)), Change::NONE);
        }
        assert_eq!(tabs.panes(), panes([0, 1, 2, 3]));
        assert_eq!((focuses(&tabs), tabs.active()), (vec![2, 3], Some(1)));
    }

    // Closing.

    #[test]
    fn closing_the_focused_pane_gives_its_space_and_the_focus_to_its_neighbour() {
        let mut tabs = three();
        assert_eq!(tabs.close(pane(2)), closed(&[2], true, true));
        assert_eq!(focused(&tabs), Some(1));
        assert_eq!(drawn(&tabs), ["0000|1111"; 5]);
        assert_eq!(tabs.panes(), panes([0, 1]));

        // Of two panes that take over, the upper one gets the focus.
        let mut tabs = three();
        assert_eq!(go(&mut tabs, Left), Some(0));
        assert_eq!(tabs.close(pane(0)), closed(&[0], true, true));
        assert_eq!(focused(&tabs), Some(1));
        assert_eq!(
            drawn(&tabs),
            [
                "111111111",
                "111111111",
                "---------",
                "222222222",
                "222222222"
            ]
        );
    }

    #[test]
    fn closing_a_pane_out_of_focus_leaves_the_focus_where_it_is() {
        let mut tabs = three();
        assert_eq!(tabs.close(pane(0)), closed(&[0], true, false));
        assert_eq!(focused(&tabs), Some(2));
        assert_eq!(tabs.close(pane(1)), closed(&[1], true, false));
        assert_eq!(focused(&tabs), Some(2));
        assert_eq!(drawn(&tabs), ["222222222"; 5]);
    }

    #[test]
    fn closing_the_pane_a_split_made_takes_the_split_back() {
        let grid = Size::new(80, 24);
        for direction in WAYS {
            let mut tabs = three();
            assert_eq!(go(&mut tabs, Up), Some(1));
            let before = tabs.layout(grid);
            split(&mut tabs, direction, 3);
            assert_ne!(tabs.layout(grid), before);
            assert_eq!(tabs.close(pane(3)), closed(&[3], true, true));
            assert_eq!(tabs.layout(grid), before, "{direction:?}");
            assert_eq!(focused(&tabs), Some(1), "{direction:?}");
        }
    }

    #[test]
    fn a_pane_closes_in_a_tab_that_is_not_active() {
        let mut tabs = three();
        assert_eq!(tabs.new_tab(pane(3)), opened(3));
        // The one with the focus of its tab: that focus moves, and nothing
        // on show does.
        assert_eq!(tabs.close(pane(2)), closed(&[2], false, false));
        assert_eq!((focuses(&tabs), tabs.active()), (vec![1, 3], Some(1)));
        // And one out of focus.
        assert_eq!(tabs.close(pane(0)), closed(&[0], false, false));
        assert_eq!((focuses(&tabs), tabs.active()), (vec![1, 3], Some(1)));
        assert_eq!(drawn(&tabs), ["333333333"; 5]);

        assert_eq!(tabs.previous_tab(), SHOWN);
        assert_eq!(drawn(&tabs), ["111111111"; 5]);
    }

    #[test]
    fn a_tab_goes_with_its_last_pane_and_the_active_tab_stays_active() {
        let mut tabs = three_tabs();
        assert_eq!(tabs.new_tab(pane(3)), opened(3));
        assert_eq!(tabs.select_tab(2), SHOWN);
        // A tab before the active one: the active tab moves up with the
        // rest.
        assert_eq!(tabs.close(pane(0)), closed(&[0], false, false));
        assert_eq!((focuses(&tabs), tabs.active()), (vec![1, 2, 3], Some(1)));
        assert_eq!(focused(&tabs), Some(2));
        // A tab after it.
        assert_eq!(tabs.close(pane(3)), closed(&[3], false, false));
        assert_eq!((focuses(&tabs), tabs.active()), (vec![1, 2], Some(1)));
        assert_eq!(focused(&tabs), Some(2));
        // And the tab before it again, which leaves it the only one.
        assert_eq!(tabs.close(pane(1)), closed(&[1], false, false));
        assert_eq!((focuses(&tabs), tabs.active()), (vec![2], Some(0)));
        assert_eq!(drawn(&tabs), ["222222222"; 5]);
    }

    #[test]
    fn when_the_active_tab_goes_the_tab_after_it_becomes_active() {
        let mut tabs = three_tabs();
        assert_eq!(tabs.select_tab(1), SHOWN);
        assert_eq!(tabs.close(pane(1)), closed(&[1], true, true));
        assert_eq!((focuses(&tabs), tabs.active()), (vec![0, 2], Some(1)));
        assert_eq!(focused(&tabs), Some(2));

        // With no tab after it, the tab before it does.
        assert_eq!(tabs.close(pane(2)), closed(&[2], true, true));
        assert_eq!((focuses(&tabs), tabs.active()), (vec![0], Some(0)));
        assert_eq!(focused(&tabs), Some(0));
    }

    #[test]
    fn the_last_pane_of_all_leaves_the_model_empty() {
        let mut tabs = Tabs::new(pane(0));
        assert_eq!(tabs.close(pane(0)), closed(&[0], true, true));
        assert!(tabs.is_empty());
        assert_eq!(tabs.tab_count(), 0);
        assert_eq!(tabs.active(), None);
        assert_eq!(tabs.focused(), None);
        assert_eq!(tabs.panes(), []);
        assert_eq!(tabs.tab_of(pane(0)), None);
        assert_eq!(tabs.tab_focuses().len(), 0);
        assert_eq!(tabs.layout(GRID), Layout::default());
    }

    #[test]
    fn an_empty_model_takes_every_operation_and_starts_again_with_a_pane() {
        let mut tabs = Tabs::new(pane(0));
        assert_eq!(tabs.close_tab(), closed(&[0], true, true));
        assert!(tabs.is_empty());

        assert_eq!(tabs.close(pane(0)), Change::NONE);
        assert_eq!(tabs.close_tab(), Change::NONE);
        for direction in [Left, Down, Up, Right] {
            assert_eq!(tabs.move_focus(direction), Change::NONE);
        }
        assert_eq!(tabs.next_tab(), Change::NONE);
        assert_eq!(tabs.previous_tab(), Change::NONE);
        assert_eq!(tabs.select_tab(0), Change::NONE);
        assert!(tabs.is_empty());

        // With no pane to divide, a split is a tab of one pane.
        assert_eq!(tabs.split(Down, pane(1)), opened(1));
        assert_eq!((focuses(&tabs), tabs.active()), (vec![1], Some(0)));
        assert_eq!(drawn(&tabs), ["111111111"; 5]);

        assert_eq!(tabs.close(pane(1)), closed(&[1], true, true));
        assert_eq!(tabs.new_tab(pane(2)), opened(2));
        assert_eq!((focuses(&tabs), tabs.active()), (vec![2], Some(0)));
    }

    #[test]
    fn closing_a_pane_that_is_not_held_does_nothing() {
        let mut tabs = three();
        assert_eq!(tabs.close(pane(7)), Change::NONE);
        assert_eq!(tabs.close(pane(2)), closed(&[2], true, true));
        assert_eq!(tabs.close(pane(2)), Change::NONE, "a second time");
        assert_eq!(tabs.panes(), panes([0, 1]));
        assert_eq!(focused(&tabs), Some(1));
    }

    // Moving the focus.

    #[test]
    fn the_focus_moves_to_the_neighbour_and_stays_at_an_edge() {
        let mut tabs = three();
        let layout = tabs.layout(GRID);
        // Pane 2 is in the bottom right corner.
        assert_eq!(go(&mut tabs, Right), None);
        assert_eq!(go(&mut tabs, Down), None);
        assert_eq!(go(&mut tabs, Left), Some(0));
        // Pane 0 has an edge of the tab on three sides: the focus does not
        // go round to the right.
        assert_eq!(go(&mut tabs, Left), None);
        assert_eq!(go(&mut tabs, Up), None);
        assert_eq!(go(&mut tabs, Down), None);
        // Of the two panes beside it, the one level with its top.
        assert_eq!(go(&mut tabs, Right), Some(1));
        assert_eq!(go(&mut tabs, Up), None);
        assert_eq!(go(&mut tabs, Down), Some(2));
        assert_eq!(go(&mut tabs, Up), Some(1));
        assert_eq!(go(&mut tabs, Left), Some(0));

        // Only the focus has moved.
        assert_eq!(tabs.layout(GRID), layout);
        assert_eq!(tabs.panes(), panes([0, 1, 2]));
    }

    #[test]
    fn the_focus_finds_its_way_round_an_uneven_arrangement() {
        let mut tabs = Tabs::new(pane(0));
        for (number, direction) in [(1, Right), (3, Down), (4, Down)] {
            split(&mut tabs, direction, number);
        }
        // Left of the lowest of three panes there is only pane 0 so far.
        assert_eq!(go(&mut tabs, Left), Some(0));
        split(&mut tabs, Down, 2);
        let grid = Size::new(9, 7);
        assert_eq!(
            picture(&tabs.layout(grid), grid),
            [
                "0000|1111",
                "0000|1111",
                "0000|1111",
                "----|----",
                "2222|3333",
                "2222|----",
                "2222|4444"
            ]
        );

        let walk = [
            // Pane 2 starts half way down, and so does pane 3.
            (Right, Some(3)),
            (Right, None),
            (Down, Some(4)),
            (Down, None),
            // Pane 4 starts three quarters down, which is beside pane 2.
            (Left, Some(2)),
            (Left, None),
            (Up, Some(0)),
            (Right, Some(1)),
            (Down, Some(3)),
            (Left, Some(2)),
            (Up, Some(0)),
            (Down, Some(2)),
            (Down, None),
        ];
        for (step, (direction, to)) in walk.into_iter().enumerate() {
            assert_eq!(go(&mut tabs, direction), to, "step {step}");
        }
    }

    #[test]
    fn a_pane_without_room_in_the_grid_is_held_and_focused_all_the_same() {
        let mut tabs = Tabs::new(pane(0));
        for (number, direction) in [(1, Right), (2, Right), (3, Down), (4, Down), (5, Right)] {
            split(&mut tabs, direction, number);
        }

        // Six panes and one cell.
        let cell = Size::new(1, 1);
        let layout = tabs.layout(cell);
        assert_eq!(layout.panes, [(pane(0), Area::new(0, 0, 1, 1))]);
        assert_eq!(layout.separators, []);
        assert_eq!(layout.area(pane(5)), None);
        assert_eq!(tabs.panes().len(), 6);
        assert_eq!(focused(&tabs), Some(5));
        // The focus moves as it does in any grid.
        assert_eq!(go(&mut tabs, Left), Some(4));
        assert_eq!(go(&mut tabs, Up), Some(3));

        assert_eq!(tabs.layout(Size::new(0, 0)), Layout::default());
        // A grid with room shows them all, and the one cell is as it was
        // when the grid has shrunk back.
        let roomy = Size::new(40, 20);
        assert_eq!(picture(&tabs.layout(roomy), roomy).len(), 20);
        assert_eq!(tabs.layout(roomy).panes.len(), 6);
        assert_eq!(tabs.layout(cell), layout);
    }

    #[test]
    fn the_focus_goes_to_a_pane_that_is_named_wherever_in_the_tab_it_is() {
        let mut tabs = three();
        let layout = tabs.layout(GRID);
        let moved = Change {
            focus: true,
            ..Change::NONE
        };
        // Not only to a neighbour, and with nothing else changed.
        for number in [0, 2, 1, 0] {
            assert_eq!(tabs.focus(pane(number)), moved, "to {number}");
            assert_eq!(focused(&tabs), Some(number));
            // It has the focus now, and nothing is left to do.
            assert_eq!(tabs.focus(pane(number)), Change::NONE, "to {number}");
        }
        assert_eq!(tabs.layout(GRID), layout);
        assert_eq!(tabs.panes(), panes([0, 1, 2]));

        // A pane that is not held, and one of a tab that is not on show:
        // that tab keeps its own focus, and stays out of sight.
        assert_eq!(tabs.new_tab(pane(3)), opened(3));
        for elsewhere in [7, 0, 1, 2] {
            assert_eq!(tabs.focus(pane(elsewhere)), Change::NONE, "{elsewhere}");
        }
        assert_eq!((focuses(&tabs), tabs.active()), (vec![0, 3], Some(1)));

        // A pane the grid has no room for is named like any other.
        assert_eq!(tabs.previous_tab(), SHOWN);
        assert_eq!(tabs.layout(Size::new(1, 1)).area(pane(2)), None);
        assert_eq!(tabs.focus(pane(2)), moved);
        assert_eq!(focused(&tabs), Some(2));

        let mut none = Tabs::new(pane(0));
        assert_eq!(none.close(pane(0)), closed(&[0], true, true));
        assert_eq!(none.focus(pane(0)), Change::NONE);
    }

    // Tabs.

    #[test]
    fn a_new_tab_opens_after_the_active_one_and_becomes_active() {
        let mut tabs = Tabs::new(pane(0));
        assert_eq!(tabs.new_tab(pane(1)), opened(1));
        assert_eq!((focuses(&tabs), tabs.active()), (vec![0, 1], Some(1)));

        assert_eq!(tabs.select_tab(0), SHOWN);
        assert_eq!(tabs.new_tab(pane(2)), opened(2));
        assert_eq!((focuses(&tabs), tabs.active()), (vec![0, 2, 1], Some(1)));
        assert_eq!(focused(&tabs), Some(2));
        assert_eq!(drawn(&tabs), ["222222222"; 5]);
        assert_eq!(tabs.panes(), panes([0, 2, 1]));
    }

    #[test]
    fn each_tab_keeps_its_own_focus() {
        let mut tabs = three();
        assert_eq!(go(&mut tabs, Left), Some(0));
        assert_eq!(tabs.new_tab(pane(3)), opened(3));
        split(&mut tabs, Right, 4);
        assert_eq!(focuses(&tabs), [0, 4]);
        assert_eq!(go(&mut tabs, Left), Some(3));
        assert_eq!(focuses(&tabs), [0, 3]);

        assert_eq!(tabs.previous_tab(), SHOWN);
        assert_eq!(focused(&tabs), Some(0));
        assert_eq!(go(&mut tabs, Right), Some(1));
        assert_eq!(focuses(&tabs), [1, 3]);
        assert_eq!(tabs.next_tab(), SHOWN);
        assert_eq!(focused(&tabs), Some(3));
    }

    #[test]
    fn next_and_previous_go_round_the_row_of_tabs() {
        let mut tabs = three_tabs();
        let mut visited = Vec::new();
        for _ in 0..4 {
            assert_eq!(tabs.next_tab(), SHOWN);
            visited.push(tabs.active());
        }
        assert_eq!(visited, [0, 1, 2, 0].map(Some));
        visited.clear();
        for _ in 0..4 {
            assert_eq!(tabs.previous_tab(), SHOWN);
            visited.push(tabs.active());
        }
        assert_eq!(visited, [2, 1, 0, 2].map(Some));
        assert_eq!(focused(&tabs), Some(2));

        // With two tabs both ways lead to the other one, and with one tab
        // there is nowhere to go.
        assert_eq!(tabs.close_tab(), closed(&[2], true, true));
        assert_eq!(tabs.active(), Some(1));
        assert_eq!(tabs.next_tab(), SHOWN);
        assert_eq!(tabs.active(), Some(0));
        assert_eq!(tabs.previous_tab(), SHOWN);
        assert_eq!(tabs.active(), Some(1));
        assert_eq!(tabs.close_tab(), closed(&[1], true, true));
        assert_eq!(tabs.next_tab(), Change::NONE);
        assert_eq!(tabs.previous_tab(), Change::NONE);
        assert_eq!((tabs.active(), focused(&tabs)), (Some(0), Some(0)));
    }

    #[test]
    fn a_tab_is_selected_by_its_index() {
        let mut tabs = three_tabs();
        assert_eq!(tabs.select_tab(0), SHOWN);
        assert_eq!((tabs.active(), focused(&tabs)), (Some(0), Some(0)));
        assert_eq!(drawn(&tabs), ["000000000"; 5]);

        assert_eq!(tabs.select_tab(0), Change::NONE, "the active tab");
        for missing in [3, 4, usize::MAX] {
            assert_eq!(tabs.select_tab(missing), Change::NONE, "{missing}");
        }
        assert_eq!(tabs.active(), Some(0));
        assert_eq!(tabs.select_tab(2), SHOWN);
        assert_eq!((tabs.active(), focused(&tabs)), (Some(2), Some(2)));
    }

    #[test]
    fn closing_the_active_tab_reports_every_pane_that_went_with_it() {
        let mut tabs = five_in_three_tabs();
        assert_eq!(tabs.select_tab(1), SHOWN);
        assert_eq!(tabs.close_tab(), closed(&[1, 2, 3], true, true));
        // The tab after it has its place.
        assert_eq!((focuses(&tabs), tabs.active()), (vec![0, 4], Some(1)));
        assert_eq!(tabs.panes(), panes([0, 4]));

        // No tab is after this one.
        assert_eq!(tabs.close_tab(), closed(&[4], true, true));
        assert_eq!((focuses(&tabs), tabs.active()), (vec![0], Some(0)));
        assert_eq!(tabs.close_tab(), closed(&[0], true, true));
        assert!(tabs.is_empty());
        assert_eq!(tabs.close_tab(), Change::NONE);
    }

    #[test]
    fn every_pane_is_held_in_one_tab() {
        let tabs = five_in_three_tabs();
        assert_eq!(tabs.panes(), panes([0, 1, 2, 3, 4]));
        for (number, tab) in [(0, 0), (1, 1), (2, 1), (3, 1), (4, 2)] {
            assert_eq!(tabs.tab_of(pane(number)), Some(tab), "pane {number}");
        }
        assert_eq!(tabs.tab_of(pane(5)), None);
        assert_eq!(tabs.tab_count(), 3);
        assert_eq!((focuses(&tabs), tabs.active()), (vec![0, 3, 4], Some(2)));
    }

    #[test]
    fn the_layout_is_that_of_the_active_tab() {
        let mut tabs = five_in_three_tabs();
        assert_eq!(drawn(&tabs), ["444444444"; 5]);
        assert_eq!(tabs.previous_tab(), SHOWN);
        assert_eq!(
            drawn(&tabs),
            [
                "1111|2222",
                "1111|2222",
                "1111|----",
                "1111|3333",
                "1111|3333"
            ]
        );
        assert_eq!(tabs.layout(GRID).area(pane(0)), None, "in another tab");
        assert_eq!(tabs.previous_tab(), SHOWN);
        assert_eq!(drawn(&tabs), ["000000000"; 5]);
    }

    // Anything, in any order.

    /// Something to do to a model.
    #[derive(Clone, Copy, Debug)]
    enum Op {
        Split(Direction),
        Close(PaneId),
        MoveFocus(Direction),
        Focus(PaneId),
        NewTab,
        NextTab,
        PreviousTab,
        SelectTab(usize),
        CloseTab,
    }

    /// All that a model says of itself, with its layout in the grid in which
    /// cells show proportions exactly.
    #[derive(Debug, PartialEq)]
    struct Seen {
        panes: Vec<PaneId>,
        focuses: Vec<PaneId>,
        active: Option<usize>,
        focused: Option<PaneId>,
        layout: Layout,
    }

    impl Seen {
        fn of(tabs: &Tabs) -> Seen {
            Seen {
                panes: tabs.panes(),
                focuses: tabs.tab_focuses().collect(),
                active: tabs.active(),
                focused: tabs.focused(),
                layout: tabs.layout(EXACT),
            }
        }
    }

    /// A model, and beside it the plainest account of what it should hold:
    /// the panes of each tab in no order, and which tab is active. Every
    /// operation is done to both, and the one is checked against the other.
    struct Checked {
        tabs: Tabs,
        held: Vec<Vec<PaneId>>,
        /// The index of the tab that should be active, and 0 without tabs.
        active: usize,
        /// The number of the next new pane. No pane has had it yet, nor a
        /// higher one.
        next: u32,
    }

    impl Checked {
        fn start() -> Checked {
            Checked {
                tabs: Tabs::new(pane(0)),
                held: vec![vec![pane(0)]],
                active: 0,
                next: 1,
            }
        }

        /// No tab is given more panes than this, which keeps the splits
        /// shallow enough for `EXACT` to be exact.
        const MOST_PANES: usize = 10;
        const MOST_TABS: usize = 5;

        fn crowded(&self) -> bool {
            let shown = self.held.get(self.active);
            shown.is_some_and(|panes| panes.len() >= Self::MOST_PANES)
        }

        /// An operation picked at random, among them ones that have nothing
        /// to act on.
        fn any_op(&self, dice: &mut Dice) -> Op {
            let all: Vec<PaneId> = self.held.iter().flatten().copied().collect();
            let unheld = pane(self.next + dice.roll(3) as u32);
            match dice.roll(24) {
                0..=7 if !self.crowded() => Op::Split(dice.pick(&WAYS)),
                0..=9 => Op::Close(self.tabs.focused().unwrap_or(unheld)),
                10..=11 if !all.is_empty() => Op::Close(dice.pick(&all)),
                10..=12 => Op::Close(unheld),
                13 if self.held.len() < Self::MOST_TABS => Op::NewTab,
                13 => Op::CloseTab,
                14 if dice.roll(3) == 0 => Op::CloseTab,
                15 => Op::NextTab,
                16 => Op::PreviousTab,
                17 => Op::SelectTab(dice.roll(self.held.len() as u64 + 2) as usize),
                // Any pane, of the tab on show or of another, or none.
                18..=19 if !all.is_empty() => Op::Focus(dice.pick(&all)),
                18..=19 => Op::Focus(unheld),
                _ => Op::MoveFocus(dice.pick(&WAYS)),
            }
        }

        /// Does `op` to the model and to the account of it, and checks all
        /// that can be said of the outcome.
        fn apply(&mut self, op: Op, dice: &mut Dice) {
            let before = Seen::of(&self.tabs);
            let (held_before, active_before) = (self.held.clone(), self.active);
            // A grid of an everyday size, for what a split does to cells.
            let grid = Size::new(20 + dice.roll(100) as u16, 8 + dice.roll(40) as u16);
            let laid_out = self.tabs.layout(grid);

            let count = self.held.len();
            let (change, opened, mut closed) = match op {
                Op::Split(direction) => {
                    let new = self.new_pane();
                    match self.held.get_mut(self.active) {
                        Some(panes) => panes.push(new),
                        None => self.held.push(vec![new]),
                    }
                    (self.tabs.split(direction, new), Some(new), Vec::new())
                }
                Op::NewTab => {
                    let new = self.new_pane();
                    self.active = if count == 0 { 0 } else { self.active + 1 };
                    self.held.insert(self.active, vec![new]);
                    (self.tabs.new_tab(new), Some(new), Vec::new())
                }
                Op::Close(pane) => {
                    let home = self.held.iter().position(|panes| panes.contains(&pane));
                    let closed = home.map(|tab| {
                        self.held[tab].retain(|&held| held != pane);
                        if self.held[tab].is_empty() {
                            self.drop_tab(tab);
                        }
                        pane
                    });
                    (self.tabs.close(pane), None, Vec::from_iter(closed))
                }
                Op::CloseTab => {
                    let closed = self.held.get(self.active).cloned().unwrap_or_default();
                    if count > 0 {
                        self.drop_tab(self.active);
                    }
                    (self.tabs.close_tab(), None, closed)
                }
                Op::MoveFocus(direction) => (self.tabs.move_focus(direction), None, Vec::new()),
                Op::Focus(pane) => (self.tabs.focus(pane), None, Vec::new()),
                Op::NextTab => {
                    self.active = (self.active + 1) % count.max(1);
                    (self.tabs.next_tab(), None, Vec::new())
                }
                Op::PreviousTab => {
                    self.active = (self.active + count.max(1) - 1) % count.max(1);
                    (self.tabs.previous_tab(), None, Vec::new())
                }
                Op::SelectTab(index) => {
                    if index < count {
                        self.active = index;
                    }
                    (self.tabs.select_tab(index), None, Vec::new())
                }
            };
            let after = Seen::of(&self.tabs);

            // The change says what happened, and no more than that.
            let mut reported = change.closed.clone();
            reported.sort_by_key(|pane| pane.0);
            closed.sort_by_key(|pane| pane.0);
            assert_eq!((change.opened, reported), (opened, closed), "{op:?}");
            // Only a split divides a pane: the one that had the focus.
            let divided = before.focused.filter(|_| matches!(op, Op::Split(_)));
            assert_eq!(change.divided, divided, "{op:?}");
            assert_eq!(change.layout, after.layout != before.layout, "{op:?}");
            assert_eq!(change.focus, after.focused != before.focused, "{op:?}");
            assert_eq!(change == Change::NONE, after == before, "{op:?}");

            self.check_held(&after);
            self.check_focuses(op, &before, &after, &held_before, active_before);
            if let (Op::Split(direction), Some(divided)) = (op, before.focused) {
                // Where every pane had a cell and this one had three to
                // divide, no other pane has to give way.
                let cells = laid_out.area(divided).map(|area| match direction {
                    Left | Right => area.cols,
                    Up | Down => area.rows,
                });
                let all_shown = laid_out.panes.len() == held_before[active_before].len();
                if all_shown && cells.is_some_and(|cells| cells >= 3) {
                    let now = self.tabs.layout(grid);
                    assert_halved(&laid_out, &now, divided, direction);
                }
            }
            self.check_layouts(dice);
        }

        fn new_pane(&mut self) -> PaneId {
            self.next += 1;
            pane(self.next - 1)
        }

        /// Takes a tab out of the account. The active tab stays the active
        /// one unless it is the one that goes: then the tab after it is, or
        /// the tab before it if there is none after.
        fn drop_tab(&mut self, tab: usize) {
            self.held.remove(tab);
            if tab < self.active || self.active == self.held.len() {
                self.active = self.active.saturating_sub(1);
            }
        }

        /// The model holds the panes it should, in the tabs it should, and
        /// has the focus of every tab on a pane of that tab.
        fn check_held(&self, seen: &Seen) {
            let tabs = &self.tabs;
            assert_eq!(tabs.tab_count(), self.held.len());
            assert_eq!(tabs.is_empty(), self.held.is_empty());
            assert_eq!(seen.active, (!self.held.is_empty()).then_some(self.active));
            assert_eq!(seen.focused, seen.focuses.get(self.active).copied());

            assert_eq!(seen.focuses.len(), self.held.len());
            for (index, (panes, focus)) in self.held.iter().zip(&seen.focuses).enumerate() {
                assert!(panes.contains(focus), "{focus:?} is not in tab {index}");
                for &pane in panes {
                    assert_eq!(tabs.tab_of(pane), Some(index), "{pane:?}");
                }
            }
            assert_eq!(tabs.tab_of(pane(self.next)), None);

            // Every pane is listed once, tab after tab.
            let homes = seen.panes.iter().map(|&pane| tabs.tab_of(pane));
            assert!(homes.is_sorted(), "{:?}", seen.panes);
            let mut listed = seen.panes.clone();
            let mut held: Vec<PaneId> = self.held.iter().flatten().copied().collect();
            listed.sort_by_key(|pane| pane.0);
            held.sort_by_key(|pane| pane.0);
            assert_eq!(listed, held);
        }

        /// The focus of every tab is where it was, unless `op` moves it,
        /// and then it is where `op` takes it.
        fn check_focuses(
            &self,
            op: Op,
            before: &Seen,
            after: &Seen,
            held_before: &[Vec<PaneId>],
            active_before: usize,
        ) {
            for (index, panes) in self.held.iter().enumerate() {
                // The tab as it was: the one that held a pane of this tab.
                let shares_a_pane = |old: &Vec<PaneId>| panes.iter().any(|pane| old.contains(pane));
                let Some(was) = held_before.iter().position(shares_a_pane) else {
                    // A new tab, of the one pane that has its focus.
                    continue;
                };
                let (old, new) = (before.focuses[was], after.focuses[index]);
                let on_show = was == active_before;
                match op {
                    Op::Split(_) if on_show => assert_eq!(new, pane(self.next - 1)),
                    Op::MoveFocus(way) if on_show => {
                        let neighbour = beside(&before.layout, old, way);
                        assert_eq!(new, neighbour.unwrap_or(old), "{way:?} of {old:?}");
                    }
                    // To any pane of the tab on show, and to no other.
                    Op::Focus(named) if on_show && panes.contains(&named) => {
                        assert_eq!(new, named);
                    }
                    Op::Close(closed) if closed == old => {
                        assert!(panes.contains(&new));
                        if on_show {
                            // The focus went to a neighbour, which now
                            // has cells that the closed pane had.
                            let ways = [Left, Down, Up, Right];
                            let neighbours = ways.map(|way| beside(&before.layout, old, way));
                            assert!(neighbours.contains(&Some(new)), "{new:?} for {old:?}");
                            let gone = before.layout.area(old).unwrap();
                            let grown = after.layout.area(new).unwrap();
                            assert!(overlap(gone, grown), "{grown:?} for {gone:?}");
                        }
                    }
                    _ => assert_eq!(new, old, "tab {index} after {op:?}"),
                }
            }
        }

        /// Whatever the grid, the layout tiles it with panes of the active
        /// tab, shows all of them where there is room, and is the same when
        /// asked for again after another grid.
        fn check_layouts(&self, dice: &mut Dice) {
            let shown = self.held.get(self.active).map_or(&[][..], Vec::as_slice);
            // One of any size from none, a tiny one, and one with room for
            // as many panes as a tab is given here.
            let grids = [
                Size::new(dice.roll(31) as u16, dice.roll(13) as u16),
                Size::new(1 + dice.roll(4) as u16, 1 + dice.roll(4) as u16),
                Size::new(19 + dice.roll(12) as u16, 19 + dice.roll(6) as u16),
            ];
            for grid in grids {
                let layout = self.tabs.layout(grid);
                if shown.is_empty() || grid.cols == 0 || grid.rows == 0 {
                    assert_eq!(layout, Layout::default(), "{grid:?}");
                    continue;
                }
                picture(&layout, grid);
                assert!(layout.panes.iter().all(|(pane, _)| shown.contains(pane)));
                // A cell for each pane and a line between any two fit in
                // this many cells, whichever way the splits run.
                if usize::from(grid.cols.min(grid.rows)) + 1 >= 2 * shown.len() {
                    assert_eq!(layout.panes.len(), shown.len(), "{grid:?}");
                }
                let other = Size::new(dice.roll(300) as u16, dice.roll(100) as u16);
                self.tabs.layout(other);
                assert_eq!(self.tabs.layout(grid), layout, "{grid:?} after {other:?}");
            }
        }
    }

    fn overlap(one: Area, other: Area) -> bool {
        let cols = one.col < other.col + other.cols && other.col < one.col + one.cols;
        let rows = one.row < other.row + other.rows && other.row < one.row + one.rows;
        cols && rows
    }

    /// Checks that, from `before` to `after`, a split of `divided` with the
    /// new pane in `direction` gave the two of them half of its cells each
    /// with a line between, the new pane on the side asked for and the odd
    /// cell to whichever is above or on the left, and left every other pane
    /// where it was.
    fn assert_halved(before: &Layout, after: &Layout, divided: PaneId, direction: Direction) {
        let old = before.area(divided).unwrap();
        let halves = |cells: u16| ((cells - 1).div_ceil(2), (cells - 1) / 2);
        let (first, line, second, axis) = match direction {
            Left | Right => {
                let (more, fewer) = halves(old.cols);
                let first = Area { cols: more, ..old };
                let line = Area::new(old.col + more, old.row, 1, old.rows);
                let second = Area::new(old.col + more + 1, old.row, fewer, old.rows);
                (first, line, second, Vertical)
            }
            Up | Down => {
                let (more, fewer) = halves(old.rows);
                let first = Area { rows: more, ..old };
                let line = Area::new(old.col, old.row + more, old.cols, 1);
                let second = Area::new(old.col, old.row + more + 1, old.cols, fewer);
                (first, line, second, Horizontal)
            }
        };
        let mut expected = before.clone();
        let place = expected.panes.iter().position(|&(pane, _)| pane == divided);
        let place = place.unwrap();
        // The two are listed where the one was, the upper or left one first.
        let new_first = matches!(direction, Left | Up);
        let new = after.panes[place + usize::from(!new_first)].0;
        let two = if new_first {
            [(new, first), (divided, second)]
        } else {
            [(divided, first), (new, second)]
        };
        expected.panes.splice(place..=place, two);
        expected.separators.push(Separator { area: line, axis });

        let lines = |layout: &Layout| {
            let mut lines = layout.separators.clone();
            lines.sort_by_key(|line| (line.area.row, line.area.col));
            lines
        };
        assert_eq!(after.panes, expected.panes);
        assert_eq!(lines(after), lines(&expected));
    }

    #[test]
    fn any_operations_in_any_order_leave_a_sound_model() {
        let mut dice = Dice(17);
        for round in 0..20 {
            let mut checked = Checked::start();
            checked.check_held(&Seen::of(&checked.tabs));
            // Some rounds start from a model that is empty.
            if round % 3 == 0 {
                checked.apply(Op::CloseTab, &mut dice);
            }
            for _ in 0..400 {
                let op = checked.any_op(&mut dice);
                checked.apply(op, &mut dice);

                // Now and then, a split that is taken straight back, which
                // leaves no trace.
                if dice.roll(8) == 0 && !checked.crowded() {
                    let before = Seen::of(&checked.tabs);
                    checked.apply(Op::Split(dice.pick(&WAYS)), &mut dice);
                    checked.apply(Op::Close(pane(checked.next - 1)), &mut dice);
                    assert_eq!(Seen::of(&checked.tabs), before);
                }
            }
        }
    }
}
