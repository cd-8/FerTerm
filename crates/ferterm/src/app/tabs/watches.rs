//! What the tabs are asked to tell the user of: each tab has a
//! [`Watch`] of its own, which is as much as the model keeps of it. What
//! the watch is for is in [`attention`](super::super::attention).
//!
//! The row of tabs does not read a clock, and does not know whether the
//! window has the keyboard: it is told, by whoever owns it, at each question.

use std::time::Instant;

use super::{PaneId, Tabs};
use crate::app::attention::Watch;

impl Tabs {
    /// What the tab on show is asked to tell of. Nothing in an empty model.
    pub fn watch(&self) -> Watch {
        self.tabs
            .get(self.active)
            .map(|tab| tab.watch)
            .unwrap_or_default()
    }

    /// Turns the telling of activity on or off for the tab on show, and
    /// returns whether it is on now. `None` in an empty model.
    pub fn toggle_notify_on_activity(&mut self) -> Option<bool> {
        let tab = self.tabs.get_mut(self.active)?;
        Some(tab.watch.toggle_on_activity())
    }

    /// Turns the telling of what is done on or off for the tab on show, and
    /// returns whether it is on now. `None` in an empty model.
    pub fn toggle_notify_when_done(&mut self) -> Option<bool> {
        let tab = self.tabs.get_mut(self.active)?;
        Some(tab.watch.toggle_when_done())
    }

    /// Notes that `pane` printed something at `now`. The tab it is in is
    /// attended if it is the one on show and `window_has_keyboard`: that is
    /// where the user is looking. Returns whether the tab tells of this
    /// activity, which is for its owner to make known: it is not if the
    /// pane is not held, the tab is attended, is not asked to, or has told
    /// already since it was seen.
    pub fn note_printed(&mut self, pane: PaneId, now: Instant, window_has_keyboard: bool) -> bool {
        let Some(index) = self.tab_of(pane) else {
            return false;
        };
        let attended = window_has_keyboard && index == self.active;
        self.tabs[index].watch.output(now, attended)
    }

    /// Notes that the user is looking at the tab on show, as the window has
    /// got the keyboard: what it was waiting to tell is dropped.
    pub fn note_seen(&mut self) {
        if let Some(tab) = self.tabs.get_mut(self.active) {
            tab.watch.seen();
        }
    }

    /// The tabs that are done at `now`, each as the pane that has its focus,
    /// which is enough to name the tab by. A tab is done once: the next
    /// time they are asked for it is not among them, unless it printed
    /// again and has been quiet since.
    pub fn done_at(&mut self, now: Instant) -> Vec<PaneId> {
        let done = self.tabs.iter_mut().filter_map(|tab| {
            let is_done = tab.watch.is_done(now);
            is_done.then_some(tab.focused)
        });
        done.collect()
    }

    /// When the first tab that is waiting to be done will be, if nothing is
    /// printed in it meanwhile: when to ask [`Tabs::done_at`] again. `None`
    /// if no tab is waiting.
    pub fn watch_due(&self) -> Option<Instant> {
        self.tabs.iter().filter_map(|tab| tab.watch.due()).min()
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;
    use crate::command::Direction;

    fn pane(number: u32) -> PaneId {
        PaneId(number)
    }

    /// Three tabs with one pane each, panes 0 to 2, of which the last is
    /// on show.
    fn three() -> Tabs {
        let mut tabs = Tabs::new(pane(0));
        let _ = tabs.new_tab(pane(1));
        let _ = tabs.new_tab(pane(2));
        tabs
    }

    fn after(start: Instant, seconds: u64) -> Instant {
        start + Duration::from_secs(seconds)
    }

    #[test]
    fn each_tab_is_asked_to_tell_on_its_own() {
        let mut tabs = three();
        assert_eq!(tabs.watch(), Watch::default());
        assert_eq!(tabs.toggle_notify_on_activity(), Some(true));
        assert_eq!(tabs.toggle_notify_when_done(), Some(true));
        assert!(tabs.watch().on_activity() && tabs.watch().when_done());

        let _ = tabs.select_tab(0);
        assert_eq!(tabs.watch(), Watch::default());
        let _ = tabs.select_tab(2);
        assert_eq!(tabs.toggle_notify_on_activity(), Some(false));
        assert!(!tabs.watch().on_activity() && tabs.watch().when_done());
    }

    #[test]
    fn an_empty_model_asks_for_nothing_and_tells_nothing() {
        let mut tabs = Tabs::new(pane(0));
        let _ = tabs.close_tab();
        assert!(tabs.is_empty());
        assert_eq!(tabs.watch(), Watch::default());
        assert_eq!(tabs.toggle_notify_on_activity(), None);
        assert_eq!(tabs.toggle_notify_when_done(), None);
        assert!(!tabs.note_printed(pane(0), Instant::now(), false));
        assert_eq!(tabs.watch_due(), None);
    }

    #[test]
    fn a_tab_tells_of_output_when_the_user_is_not_looking_at_it() {
        let (now, mut tabs) = (Instant::now(), three());
        let _ = tabs.select_tab(0);
        assert_eq!(tabs.toggle_notify_on_activity(), Some(true));
        let _ = tabs.select_tab(2);
        // Another tab is on show.
        assert!(tabs.note_printed(pane(0), now, true));
        assert!(!tabs.note_printed(pane(0), now, true), "once");
        // A tab that is not asked to tells nothing.
        assert!(!tabs.note_printed(pane(1), now, true));
        // A pane that is not held is nobody's.
        assert!(!tabs.note_printed(pane(9), now, true));

        // On show and the window has the keyboard: it is looked at, and
        // that is what has it told of again.
        let _ = tabs.select_tab(0);
        assert!(!tabs.note_printed(pane(0), now, true));
        let _ = tabs.select_tab(1);
        assert!(tabs.note_printed(pane(0), now, true));
    }

    #[test]
    fn the_tab_on_show_tells_while_the_window_is_not_in_front() {
        let (now, mut tabs) = (Instant::now(), three());
        assert_eq!(tabs.toggle_notify_on_activity(), Some(true));
        assert!(tabs.note_printed(pane(2), now, false));
        assert!(!tabs.note_printed(pane(2), now, false));
        // The window comes to the front and what was told is seen.
        tabs.note_seen();
        assert!(tabs.note_printed(pane(2), now, false));
    }

    #[test]
    fn a_tab_is_done_after_the_quiet_and_the_pane_that_names_it_is_given() {
        let (now, mut tabs) = (Instant::now(), three());
        let _ = tabs.split(Direction::Right, pane(3));
        assert_eq!(tabs.toggle_notify_when_done(), Some(true));
        // A pane that is not the focused one of its tab prints.
        assert!(!tabs.note_printed(pane(2), now, false));
        assert_eq!(tabs.watch_due(), Some(after(now, 5)));
        assert_eq!(tabs.done_at(after(now, 4)), []);
        assert_eq!(tabs.done_at(after(now, 5)), [pane(3)]);
        assert_eq!(tabs.done_at(after(now, 6)), []);
        assert_eq!(tabs.watch_due(), None);
    }

    #[test]
    fn showing_a_tab_has_it_seen_and_so_it_is_not_done() {
        let (now, mut tabs) = (Instant::now(), three());
        let _ = tabs.select_tab(0);
        assert_eq!(tabs.toggle_notify_when_done(), Some(true));
        let _ = tabs.select_tab(2);
        assert!(!tabs.note_printed(pane(0), now, true));
        assert_eq!(tabs.watch_due(), Some(after(now, 5)));
        let _ = tabs.select_tab(0);
        assert_eq!(tabs.watch_due(), None);
        assert_eq!(tabs.done_at(after(now, 9)), []);
    }

    #[test]
    fn closing_the_tab_on_show_has_the_one_that_takes_its_place_seen() {
        let (now, mut tabs) = (Instant::now(), three());
        let _ = tabs.select_tab(1);
        assert_eq!(tabs.toggle_notify_on_activity(), Some(true));
        let _ = tabs.select_tab(2);
        assert!(tabs.note_printed(pane(1), now, true));
        // The tab at the end closes; the one before it is shown.
        let _ = tabs.close_tab();
        assert_eq!(tabs.focused(), Some(pane(1)));
        assert!(tabs.note_printed(pane(1), now, false), "it was seen");
    }
}
