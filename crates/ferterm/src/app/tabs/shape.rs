//! The tabs described as plain values, and made again from a description.
//!
//! What a [`Tabs`] holds is panes, in splits, in tabs, each with the name
//! and colour the user gave it. A [`TabShape`] says all that of one tab and
//! nothing else, in values that anything can read and keep: it is how the
//! tabs are kept for the next time the program runs, and how a tab that was
//! closed is kept to be opened again.
//!
//! It says which panes there are only by their [`PaneId`]s. What ran in
//! them, and where, is for whoever kept the panes to say; a description is
//! made again into a tab with the same ids or with others, as its owner
//! chooses to number them.
//!
//! - [`Tabs::shapes`] describes every tab, and [`Tabs::restore`] makes
//!   tabs of such descriptions, for a program that starts where it left off.
//! - [`Tabs::take_closed`] hands over the description of every tab that has
//!   gone since it was last asked, and [`Tabs::insert_tab`] puts one back.
//!
//! # Why the closed tabs are kept here
//!
//! Tabs go in many ways: by one command, by several at once, and by the
//! last pane in them closing. Each of them takes the tab out of the row in
//! the same two functions, which is where it is described, while the panes
//! are still in it and nothing of the tab has been lost. Whoever owns the
//! tabs asks for those descriptions after each operation, and before it
//! ends the shells of the panes that went, which is the last moment at which
//! it knows what ran in them.

use std::collections::HashSet;

use super::{Change, Tab, Tabs};
use crate::app::pane::PaneId;
use crate::render::Rgb;

/// How many descriptions of tabs that have gone are held for whoever is to
/// ask for them. More than any one operation closes that is worth reopening,
/// and a bound on what an owner that never asks costs.
const CLOSED_KEPT: usize = 32;

/// The panes of a tab and how they are divided, without anything that ran
/// in them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Shape {
    Pane(PaneId),
    Split {
        /// The way the line between the two sides runs.
        axis: super::Axis,
        /// How much of the space the first side gets, in 65536ths. The
        /// splits keep every share that is made within what leaves both
        /// sides some, and make the nearest of any other.
        share: u32,
        /// The side above the line, or on the left of it.
        first: Box<Shape>,
        /// The side below the line, or on the right of it.
        second: Box<Shape>,
    },
}

impl Shape {
    /// The panes, a split's first side before its second.
    pub fn panes(&self) -> Vec<PaneId> {
        let mut panes = Vec::new();
        self.list(&mut panes);
        panes
    }

    fn list(&self, panes: &mut Vec<PaneId>) {
        match self {
            Shape::Pane(pane) => panes.push(*pane),
            Shape::Split { first, second, .. } => {
                first.list(panes);
                second.list(panes);
            }
        }
    }
}

/// One tab: how its panes are divided, which has the focus and which is
/// zoomed, and the name and colour the user gave it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TabShape {
    pub shape: Shape,
    /// The pane with the focus. One of the panes of `shape`, or else the
    /// first of them has it.
    pub focused: PaneId,
    /// The pane that has all the cells of the tab. It counts only if it is
    /// the one with the focus, as a zoomed pane always is, and one of
    /// several.
    pub zoomed: Option<PaneId>,
    /// What the user called the tab. `None` leaves it to be named after its
    /// shell.
    pub name: Option<String>,
    /// The colour the user gave the tab.
    pub color: Option<Rgb>,
    /// Whether the user pinned the tab. Pinned tabs are the first of the
    /// row: where a description puts one after a tab that is not, it is
    /// moved before it.
    pub pinned: bool,
}

/// A tab that has gone, and the place it had in the row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Closed {
    /// The index it had when it went, counted among the tabs that were then
    /// in the row, itself included.
    pub index: usize,
    pub tab: TabShape,
}

impl Tab {
    fn shape(&self) -> TabShape {
        TabShape {
            shape: self.splits.shape(),
            focused: self.focused,
            zoomed: self.splits.zoomed(),
            name: self.name.clone(),
            color: self.color,
            pinned: self.pinned,
        }
    }

    /// The tab that `shape` describes, as the one with `id`. `None` if it
    /// has no panes that can be told apart: see [`Splits::from_shape`].
    ///
    /// [`Splits::from_shape`]: super::splits::Splits::from_shape
    fn from_shape(shape: &TabShape, id: u64) -> Option<Tab> {
        let mut splits = super::Splits::from_shape(&shape.shape, shape.zoomed)?;
        let panes = splits.panes();
        // A focus that is on no pane of the tab goes to the first.
        let focused = if splits.holds(shape.focused) {
            shape.focused
        } else {
            panes[0]
        };
        // The pane that has all the cells is the one with the focus: moving
        // the focus is what ends a zoom.
        if splits.zoomed().is_some_and(|zoomed| zoomed != focused) {
            splits.unzoom();
        }
        Some(Tab {
            splits,
            focused,
            id,
            name: shape.name.clone(),
            color: shape.color,
            pinned: shape.pinned,
            activity: false,
            // What a tab is asked to tell of is not remembered: it is off,
            // as it is in a new tab.
            watch: Default::default(),
        })
    }
}

impl Tabs {
    /// Every tab as plain values, in the order of the row.
    pub fn shapes(&self) -> Vec<TabShape> {
        self.tabs.iter().map(Tab::shape).collect()
    }

    /// The tabs that `shapes` describe, in that order, and the one at
    /// `active` shown: the last if there is none there. Nothing has any
    /// activity and there is no tab to go back to.
    ///
    /// `None` if there is nothing to make tabs of: there are no tabs, or a
    /// pane is held twice in one of them or in two, as every pane is in one
    /// tab only.
    pub fn restore(shapes: &[TabShape], active: usize) -> Option<Tabs> {
        let mut seen = HashSet::new();
        let mut tabs = Vec::with_capacity(shapes.len());
        for (id, shape) in shapes.iter().enumerate() {
            let tab = Tab::from_shape(shape, id as u64)?;
            if !tab.splits.panes().into_iter().all(|pane| seen.insert(pane)) {
                return None;
            }
            tabs.push(tab);
        }
        if tabs.is_empty() {
            return None;
        }
        let active = active.min(tabs.len() - 1);
        // The pinned tabs are the first of the row, whatever order the
        // description has them in: each side keeps its order, and the tab
        // that was shown is still the one.
        let mut order: Vec<usize> = (0..tabs.len()).collect();
        order.sort_by_key(|&at| !tabs[at].pinned);
        let active = order.iter().position(|&at| at == active).unwrap_or(0);
        let mut kept: Vec<Option<Tab>> = tabs.into_iter().map(Some).collect();
        let tabs: Vec<Tab> = order.iter().filter_map(|&at| kept[at].take()).collect();
        Some(Tabs {
            next_id: tabs.len() as u64,
            tabs,
            active,
            last: None,
            closed: Vec::new(),
        })
    }

    /// Opens the tab that `shape` describes at `index` in the row, or last
    /// if there are not as many tabs, and makes it the active one: a tab that
    /// is pinned in the place of the pinned ones, and any other behind them.
    /// Its panes join the model, and their shells are for the owner to start:
    /// the [`Change`] does not name them, since it can name one pane only,
    /// and the owner has them in the description it gave.
    ///
    /// Does nothing, and returns [`Change::NONE`], if a pane of the
    /// description is held already, or twice in it.
    pub fn insert_tab(&mut self, index: usize, shape: &TabShape) -> Change {
        let Some(tab) = Tab::from_shape(shape, self.next_id) else {
            return Change::NONE;
        };
        if tab.splits.panes().into_iter().any(|pane| self.tab_of(pane).is_some()) {
            return Change::NONE;
        }
        // A pinned tab is among the pinned ones and any other behind them,
        // wherever the row has gone since the tab went.
        let pinned = self.pinned_count();
        let index = if tab.pinned { index.min(pinned) } else { index.max(pinned) };
        let index = index.min(self.tabs.len());
        self.tabs.insert(index, tab);
        self.next_id += 1;
        // The tabs that were from this place on are one further now, and
        // the active one is among them, and stays active.
        if index <= self.active && self.tabs.len() > 1 {
            self.active += 1;
        }
        self.show(index);
        Change::SHOWN
    }

    /// The tabs that have gone since this was last asked, the first to go
    /// first: each as it was in the row when it went. Whatever has been
    /// held for longer than [`CLOSED_KEPT`] tabs back is not in it.
    pub fn take_closed(&mut self) -> Vec<Closed> {
        std::mem::take(&mut self.closed)
    }

    /// Notes that `tab`, which was at `index` in the row, has gone.
    pub(super) fn note_closed(&mut self, index: usize, tab: &Tab) {
        if self.closed.len() == CLOSED_KEPT {
            self.closed.remove(0);
        }
        self.closed.push(Closed {
            index,
            tab: tab.shape(),
        });
    }
}

#[cfg(test)]
mod tests;
