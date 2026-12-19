//! A tab that goes from one row of tabs to another, with everything it is.
//!
//! A window has a row of tabs, and a tab can leave it for the row of another
//! window, as one is dragged out of a browser's window into another. The
//! tab keeps what is its own: the panes in it, how they are divided, the zoom
//! and the focus, its name, its colour, its pin and what it is asked to tell
//! of. What it has no use for in the new row is not kept: where it was in
//! the old, and the tab to go back to.
//!
//! [`Tabs::detach`] takes a tab out of the row, and what comes of that is
//! not a tab that has closed: it is not among those that are opened again,
//! and its panes are not ended. [`Tabs::attach`] puts one in a row,
//! wherever it comes from, as a tab that has just been opened, and the one
//! that is shown. The panes are only named here, and so are the same panes
//! in the one row as in the other: their owner moves the shells.

use super::{Change, PaneId, Tab, Tabs};

/// A tab taken out of the row of a [`Tabs`], to be put in another.
#[derive(Debug)]
pub struct Detached(Tab);

impl Detached {
    /// The panes of the tab, in the order of its splits.
    pub fn panes(&self) -> Vec<PaneId> {
        self.0.splits.panes()
    }
}

impl Tabs {
    /// The panes of the tab at `index`, which is counted from 0 in the order
    /// of the row, or `None` if there is no such tab.
    pub fn panes_of(&self, index: usize) -> Option<Vec<PaneId>> {
        self.tabs.get(index).map(|tab| tab.splits.panes())
    }

    /// Takes the tab at `index` out of the row, whether or not it is the
    /// active one, with every pane in it: they are not among those that the
    /// change lists as closed, since none is, and nobody is to end their
    /// shells. The tab is not one that was closed, and is not kept to be
    /// opened again.
    ///
    /// The active tab stays the active one. If it is the one that goes, the
    /// tab after it is shown, or the tab before it if there is none after,
    /// and the change says that another is on show and has the focus; the
    /// last tab to go leaves the model empty. Returns `None` if there is no
    /// such tab.
    pub fn detach(&mut self, index: usize) -> Option<(Detached, Change)> {
        if index >= self.tabs.len() {
            return None;
        }
        let shown = index == self.active;
        let tab = self.take_out(index);
        let change = if shown { Change::SHOWN } else { Change::NONE };
        Some((Detached(tab), change))
    }

    /// Opens the tab that was detached from a row, in this one at `index`, or
    /// last if there are not as many tabs, and makes it the active one: a tab
    /// that is pinned in the place of the pinned ones, and any other behind
    /// them. It has had all its activity seen.
    ///
    /// Its panes join the model, and keep the shells they have: the change
    /// says nothing of panes to start.
    ///
    /// Does nothing, and gives the tab back, if a pane of it is held here
    /// already: a pane is in one tab only.
    pub fn attach(&mut self, tab: Detached, index: usize) -> Result<Change, Box<Detached>> {
        let held = tab.panes().into_iter().any(|pane| self.tab_of(pane).is_some());
        if held {
            return Err(Box::new(tab));
        }
        Ok(self.place(tab.0, index))
    }

    /// Puts `tab`, whose panes are not held, in the row at `index`, or last
    /// if there are not as many tabs, and shows it. The tab is a new one as
    /// far as the model knows: it has an identity of its own.
    ///
    /// A pinned tab goes among the pinned ones and any other behind them,
    /// wherever the row has gone since the tab went.
    pub(super) fn place(&mut self, mut tab: Tab, index: usize) -> Change {
        tab.id = self.next_id;
        self.next_id += 1;
        let pinned = self.pinned_count();
        let index = if tab.pinned { index.min(pinned) } else { index.max(pinned) };
        let index = index.min(self.tabs.len());
        self.tabs.insert(index, tab);
        // The tabs that were from this place on are one further now, and
        // the active one is among them, and stays active.
        if index <= self.active && self.tabs.len() > 1 {
            self.active += 1;
        }
        self.show(index);
        Change::SHOWN
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::command::Direction::Right;
    use crate::render::Rgb;

    fn pane(number: u32) -> PaneId {
        PaneId(number)
    }

    /// The row of tabs, each as the number of its focused pane.
    fn row(tabs: &Tabs) -> Vec<u32> {
        tabs.tab_focuses().map(|pane| pane.0).collect()
    }

    /// The panes of the tab at `index`, as numbers.
    fn numbers(tabs: &Tabs, index: usize) -> Vec<u32> {
        let panes = tabs.panes_of(index).unwrap();
        panes.iter().map(|pane| pane.0).collect()
    }

    /// Three tabs: pane 0; panes 1 and 2 side by side with the focus in 1,
    /// zoomed, named, coloured and pinned; and pane 3. The last is active.
    fn three() -> Tabs {
        let mut tabs = Tabs::new(pane(0));
        let _ = tabs.new_tab(pane(1));
        let _ = tabs.split(Right, pane(2));
        let _ = tabs.focus(pane(1));
        let _ = tabs.toggle_zoom();
        assert!(tabs.rename_tab(1, "work"));
        assert!(tabs.set_tab_color(1, Some(Rgb(1, 2, 3))));
        assert!(tabs.pin_tab(1, true));
        let _ = tabs.select_tab(1);
        let _ = tabs.new_tab(pane(3));
        assert_eq!(row(&tabs), [1, 0, 3]);
        tabs
    }

    #[test]
    fn a_tab_taken_out_is_gone_from_the_row_and_is_no_tab_that_closed() {
        let mut tabs = three();
        let (tab, change) = tabs.detach(1).unwrap();
        assert_eq!(tab.panes(), [pane(0)]);
        // The tab on show is not the one that left, and nothing is shown
        // that was not.
        assert_eq!(change, Change::NONE);
        assert_eq!(row(&tabs), [1, 3]);
        assert_eq!(tabs.active(), Some(1));
        assert_eq!(tabs.tab_of(pane(0)), None);
        assert!(tabs.take_closed().is_empty());
    }

    #[test]
    fn taking_out_the_tab_on_show_shows_the_one_after_it_or_else_before_it() {
        let mut tabs = three();
        let (_, change) = tabs.detach(2).unwrap();
        assert_eq!(change, Change::SHOWN);
        assert_eq!((row(&tabs), tabs.active()), (vec![1, 0], Some(1)));

        let mut tabs = three();
        let _ = tabs.select_tab(0);
        let (_, change) = tabs.detach(0).unwrap();
        assert_eq!(change, Change::SHOWN);
        // The pinned tab went, and the next one is on show.
        assert_eq!((row(&tabs), tabs.active()), (vec![0, 3], Some(0)));
        assert!(tabs.take_closed().is_empty());
    }

    #[test]
    fn the_last_tab_taken_out_leaves_the_model_empty_and_there_is_no_tab_that_is_not_there() {
        let mut tabs = Tabs::new(pane(0));
        assert!(tabs.detach(1).is_none());
        assert!(tabs.panes_of(1).is_none());
        let (tab, change) = tabs.detach(0).unwrap();
        assert_eq!(change, Change::SHOWN);
        assert!(tabs.is_empty());
        assert_eq!(tab.panes(), [pane(0)]);
        assert!(tabs.detach(0).is_none());
    }

    #[test]
    fn a_tab_put_in_another_row_has_all_it_had_and_is_shown() {
        let mut from = three();
        let mut to = Tabs::new(pane(10));
        let _ = to.new_tab(pane(11));
        let (tab, _) = from.detach(0).unwrap();
        // The pinned tab, with its pane 1 and 2.
        assert_eq!(tab.panes(), [pane(1), pane(2)]);
        let change = to.attach(tab, 1).unwrap();
        assert_eq!(change, Change::SHOWN);

        // It is a pinned tab, and so first of the row.
        assert_eq!(row(&to), [1, 10, 11]);
        assert_eq!(to.active(), Some(0));
        assert_eq!(numbers(&to, 0), [1, 2]);
        assert_eq!(to.focused(), Some(pane(1)));
        assert!(to.is_zoomed());
        let marks: Vec<_> = to.tab_marks().collect();
        assert_eq!(marks[0].name, Some("work"));
        assert_eq!(marks[0].color, Some(Rgb(1, 2, 3)));
        assert!(marks[0].pinned && !marks[1].pinned);
        assert_eq!(to.tab_of(pane(2)), Some(0));
        // Nothing of the one row is in the other: it is not a tab that
        // closed, and the tab that was shown is the one to go back to.
        assert!(to.take_closed().is_empty());
        let _ = to.toggle_last_tab();
        assert_eq!(to.active(), Some(2));
        assert_eq!(row(&from), [0, 3]);
    }

    #[test]
    fn a_tab_that_is_not_pinned_goes_where_it_is_put_and_behind_the_pinned_ones() {
        let mut to = three();
        for (index, expected) in [(0, [1, 5, 0, 3]), (1, [1, 5, 0, 3]), (2, [1, 0, 5, 3]), (9, [1, 0, 3, 5])] {
            let mut tabs = Tabs::new(pane(5));
            let (tab, _) = tabs.detach(0).unwrap();
            let mut row_to = three();
            let _ = row_to.attach(tab, index).unwrap();
            assert_eq!(row(&row_to), expected, "put at {index}");
            // The tab that was shown is shown no more.
            assert_eq!(row_to.focused(), Some(pane(5)), "put at {index}");
        }
        // Into a row that has none.
        let (tab, _) = to.detach(0).unwrap();
        let mut empty = Tabs::new(pane(7));
        let _ = empty.detach(0).unwrap();
        assert!(empty.attach(tab, 4).is_ok());
        assert_eq!((row(&empty), empty.active()), (vec![1], Some(0)));
    }

    #[test]
    fn the_tab_put_in_is_shown_and_the_tab_that_was_shown_is_the_one_to_go_back_to() {
        let mut from = Tabs::new(pane(20));
        let (tab, _) = from.detach(0).unwrap();
        let mut to = three();
        let _ = to.select_tab(1);
        assert_eq!(to.focused(), Some(pane(0)));
        let _ = to.attach(tab, 0).unwrap();
        // At the start of the row it goes behind the pinned tab.
        assert_eq!(row(&to), [1, 20, 0, 3]);
        assert_eq!((to.focused(), to.active()), (Some(pane(20)), Some(1)));
        let _ = to.toggle_last_tab();
        assert_eq!((to.focused(), to.active()), (Some(pane(0)), Some(2)));
    }

    #[test]
    fn a_tab_with_a_pane_that_is_held_already_is_not_put_in() {
        let mut from = three();
        let (tab, _) = from.detach(1).unwrap();
        // The same panes in another model, as if the tab were put back twice.
        let mut to = Tabs::new(pane(0));
        let before = row(&to);
        let refused = to.attach(tab, 0);
        assert!(refused.is_err());
        assert_eq!(row(&to), before);
        // The tab is given back as it was, and can go in where it fits.
        let mut elsewhere = Tabs::new(pane(30));
        assert!(elsewhere.attach(*refused.unwrap_err(), 0).is_ok());
        assert_eq!(row(&elsewhere), [0, 30]);
    }
}
