//! What the mouse does to the window, worked out without a window.
//!
//! A terminal never hears of the mouse. The strip, the edges of the window
//! and its panes do: a [`Pointer`] is told what the pointer is over and
//! when its button goes down and comes up, and says what that leads to. One
//! answer is how the buttons of the strip should look, its tabs among them,
//! the other what to do to the window, its tabs or its panes. Doing it is
//! the caller's part.
//!
//! The left button does most of it. The middle one closes the tab it is
//! pressed and let go of on, and the right one asks for the menu of the tab
//! it is pressed on. A tab can also be dragged along the strip, which is
//! [`Pointer::drag`].

use std::time::{Duration, Instant};

use super::super::frame::{Edge, Target};
use super::super::pane::PaneId;
use super::super::strip::{Button, Look, Part};

/// How long after a press a second one still makes a double click, and how
/// far from the first it may be each way, in pixels at 100% scale. These are
/// what Windows starts out with.
const DOUBLE_CLICK_TIME: Duration = Duration::from_millis(500);
const DOUBLE_CLICK_REACH: f64 = 4.0;

/// Something to do to the window, to its tabs or to its panes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Minimize,
    /// Maximise the window, or put a maximised window back as it was.
    ToggleMaximize,
    Close,
    /// Open a new tab.
    NewTab,
    /// Show the tab at this place among the tabs, counted from 0 at the
    /// left.
    SelectTab(usize),
    /// Give the keyboard to this pane.
    FocusPane(PaneId),
    /// Close the tab at this place among the tabs.
    CloseTab(usize),
    /// Ask for a new name for the tab at this place among the tabs.
    RenameTab(usize),
    /// Show the menu of the tab at this place among the tabs.
    TabMenu(usize),
    /// Move the tab at the first place among the tabs to the second: the
    /// pointer has dragged it there.
    MoveTab(usize, usize),
    /// List the profiles a tab can be opened with.
    ChooseProfile,
    /// Open the settings.
    OpenSettings,
    /// Let the pointer, whose button is down, move the window from now on.
    Move,
    /// Let the pointer, whose button is down, resize the window by this
    /// edge from now on.
    Resize(Edge),
}

/// The pointer as far as the window's own parts care about it: what it is
/// over, and what its left button has been pressed on.
///
/// A button of the strip does its job on a click: the mouse button going
/// down on it and coming up on it, wherever the pointer went in between. A
/// tab is such a button, and so is the one that opens a new tab. A tab
/// clicked twice, one click soon after the other, is asked for a new name
/// by the second. Moving or resizing the window starts the moment the mouse button goes
/// down, because from then on it is the windowing system that follows the
/// pointer, and it sees no more of that press here. A pane is given the
/// keyboard the moment the button goes down in it too: there is nothing
/// to call off, and the next key typed is for that pane.
#[derive(Debug, Default)]
pub struct Pointer {
    /// What the pointer is over. `None` while it is outside the window.
    over: Option<Target>,
    /// The button of the strip that the mouse button went down on and has
    /// not come up from.
    held: Option<Button>,
    /// When and where the grip was last pressed, if a press that follows
    /// can still make a double click of it.
    grip_press: Option<(Instant, (f64, f64))>,
    /// The same for a tab: when and where the tab at this place was last
    /// pressed.
    tab_press: Option<(Instant, (f64, f64), usize)>,
    /// The press that is held on a tab is the second of a double click.
    doubled: bool,
    /// The tab the middle button went down on and has not come up from.
    held_middle: Option<usize>,
}

impl Pointer {
    /// A pointer that is nowhere in the window, with its button up.
    pub fn new() -> Pointer {
        Pointer::default()
    }

    /// The pointer is over `target` now, or outside the window for `None`.
    pub fn moved(&mut self, target: Option<Target>) {
        self.over = target;
    }

    /// The left button went down at the time `now`, with the pointer at
    /// `place`: (x, y) in pixels as they are at 100% scale, from any fixed
    /// point. Returns what that asks for.
    ///
    /// On the grip the first press moves the window, and a second one soon
    /// after and close by makes it a double click, which maximises the
    /// window or puts it back. In a pane a press asks for the keyboard to
    /// go there, whether or not it is there already, and between the panes
    /// it asks for nothing.
    pub fn pressed(&mut self, now: Instant, place: (f64, f64)) -> Option<Action> {
        // A button still held here was let go of where nothing told of it.
        self.held = None;
        self.doubled = false;
        let before = self.grip_press.take();
        let before_tab = self.tab_press.take();
        match self.over? {
            Target::Strip(Part::Button(button)) => {
                self.held = Some(button);
                if let Button::Tab(index) = button {
                    self.doubled = before_tab.is_some_and(|(then, there, tab)| {
                        tab == index && is_double_click(then, there, now, place)
                    });
                    // A third press starts over.
                    if !self.doubled {
                        self.tab_press = Some((now, place, index));
                    }
                }
                None
            }
            Target::Strip(Part::Grip) => {
                let doubled =
                    before.is_some_and(|(then, there)| is_double_click(then, there, now, place));
                if doubled {
                    // A third press starts over.
                    Some(Action::ToggleMaximize)
                } else {
                    self.grip_press = Some((now, place));
                    Some(Action::Move)
                }
            }
            Target::Edge(edge) => Some(Action::Resize(edge)),
            Target::Pane(pane) => Some(Action::FocusPane(pane)),
            Target::Between => None,
        }
    }

    /// The left button came up. Returns the job of the strip's button it had
    /// been pressed on, if the pointer is on that button now.
    pub fn released(&mut self) -> Option<Action> {
        let button = self.held.take()?;
        let doubled = std::mem::take(&mut self.doubled);
        let clicked = self.over == Some(Target::Strip(Part::Button(button)));
        clicked.then_some(match button {
            Button::Minimize => Action::Minimize,
            Button::Maximize => Action::ToggleMaximize,
            Button::Close => Action::Close,
            Button::NewTab => Action::NewTab,
            Button::Profiles => Action::ChooseProfile,
            Button::Settings => Action::OpenSettings,
            Button::Tab(index) if doubled => Action::RenameTab(index),
            Button::Tab(index) => Action::SelectTab(index),
            Button::TabClose(index) => Action::CloseTab(index),
        })
    }

    /// The pointer, with the left button down on a tab, may have dragged it.
    /// `across` tells how far across a tab the pointer is, from 0 at its
    /// left edge to 1 at its right, or `None` for a tab it is not on.
    /// Returns the move to make of the tab if it has been dragged past the
    /// middle of another one.
    ///
    /// A tab dragged to the right is moved to the place of the tab that the
    /// pointer comes to the right half of, and one dragged to the left to
    /// that of the one it comes to the left half of. The tab then lies under
    /// the pointer, and moves again when the pointer comes to the middle of
    /// the next. It is the same tab that is held, so letting go of it
    /// selects it where it is.
    ///
    /// Call this after [`Pointer::moved`], which says which tab the pointer
    /// is on.
    pub fn drag(&mut self, across: impl FnOnce(usize) -> Option<f64>) -> Option<Action> {
        let Some(Button::Tab(from)) = self.held else {
            return None;
        };
        let Some(Target::Strip(Part::Button(Button::Tab(to) | Button::TabClose(to)))) = self.over
        else {
            return None;
        };
        if from == to {
            return None;
        }
        let along = across(to)?;
        let past = if from < to {
            along >= 0.5
        } else {
            along <= 0.5
        };
        if !past {
            return None;
        }
        self.held = Some(Button::Tab(to));
        // It was moved by hand: no longer a click for a double one.
        self.tab_press = None;
        self.doubled = false;
        Some(Action::MoveTab(from, to))
    }

    /// The middle button went down. If the pointer is on a tab, the tab is
    /// the one that closes when the button comes up on it.
    pub fn middle_pressed(&mut self) {
        self.held_middle = self.tab_under();
    }

    /// The middle button came up. Returns the closing of the tab it went
    /// down on, if the pointer is on that tab now.
    pub fn middle_released(&mut self) -> Option<Action> {
        let held = self.held_middle.take()?;
        (self.tab_under() == Some(held)).then_some(Action::CloseTab(held))
    }

    /// The right button went down. Returns the menu of the tab that the
    /// pointer is on, if it is on one.
    pub fn right_pressed(&mut self) -> Option<Action> {
        self.tab_under().map(Action::TabMenu)
    }

    /// The tab the pointer is on, wherever on it, its button to close it
    /// too.
    fn tab_under(&self) -> Option<usize> {
        match self.over? {
            Target::Strip(Part::Button(Button::Tab(index) | Button::TabClose(index))) => {
                Some(index)
            }
            _ => None,
        }
    }

    /// The button of the strip to draw set apart, and how: the one the
    /// pointer is on, or, while one is held down, that one for as long as
    /// the pointer is on it and no other.
    pub fn marked(&self) -> Option<(Button, Look)> {
        let Some(Target::Strip(Part::Button(over))) = self.over else {
            return None;
        };
        match self.held {
            None => Some((over, Look::Hover)),
            Some(held) if held == over => Some((held, Look::Pressed)),
            Some(_) => None,
        }
    }

    /// The edge of the window that a press would resize it by, which is
    /// what the shape of the pointer should say.
    pub fn edge(&self) -> Option<Edge> {
        match (self.held, self.over) {
            (None, Some(Target::Edge(edge))) => Some(edge),
            _ => None,
        }
    }
}

/// Whether a press at the time `now` at `place` makes a double click of one
/// at the time `then` at `there`: soon enough and near enough.
fn is_double_click(then: Instant, there: (f64, f64), now: Instant, place: (f64, f64)) -> bool {
    now.saturating_duration_since(then) <= DOUBLE_CLICK_TIME
        && (place.0 - there.0).abs() <= DOUBLE_CLICK_REACH
        && (place.1 - there.1).abs() <= DOUBLE_CLICK_REACH
}

#[cfg(test)]
mod tests {
    use super::*;

    const MINIMIZE: Option<Target> = Some(Target::Strip(Part::Button(Button::Minimize)));
    const MAXIMIZE: Option<Target> = Some(Target::Strip(Part::Button(Button::Maximize)));
    const CLOSE: Option<Target> = Some(Target::Strip(Part::Button(Button::Close)));
    const NEW_TAB: Option<Target> = Some(Target::Strip(Part::Button(Button::NewTab)));
    const GRIP: Option<Target> = Some(Target::Strip(Part::Grip));
    const PANE: Option<Target> = Some(Target::Pane(PaneId(3)));
    const BETWEEN: Option<Target> = Some(Target::Between);
    const OUTSIDE: Option<Target> = None;

    fn tab(index: usize) -> Option<Target> {
        Some(Target::Strip(Part::Button(Button::Tab(index))))
    }

    fn close_of(index: usize) -> Option<Target> {
        Some(Target::Strip(Part::Button(Button::TabClose(index))))
    }

    const PROFILES: Option<Target> = Some(Target::Strip(Part::Button(Button::Profiles)));
    const SETTINGS: Option<Target> = Some(Target::Strip(Part::Button(Button::Settings)));

    fn edge(edge: Edge) -> Option<Target> {
        Some(Target::Edge(edge))
    }

    const HERE: (f64, f64) = (300.0, 12.0);

    /// A pointer over `target`, and a time to count from.
    fn pointer_over(target: Option<Target>) -> (Pointer, Instant) {
        let mut pointer = Pointer::new();
        pointer.moved(target);
        (pointer, Instant::now())
    }

    fn millis(millis: u64) -> Duration {
        Duration::from_millis(millis)
    }

    #[test]
    fn the_button_under_the_pointer_is_marked_until_the_pointer_leaves_it() {
        let mut pointer = Pointer::new();
        assert_eq!(pointer.marked(), None);
        for (target, button) in [
            (MINIMIZE, Button::Minimize),
            (MAXIMIZE, Button::Maximize),
            (CLOSE, Button::Close),
        ] {
            pointer.moved(target);
            assert_eq!(pointer.marked(), Some((button, Look::Hover)));
        }
        for elsewhere in [GRIP, PANE, BETWEEN, edge(Edge::Top), OUTSIDE] {
            pointer.moved(CLOSE);
            pointer.moved(elsewhere);
            assert_eq!(pointer.marked(), None, "over {elsewhere:?}");
        }
    }

    #[test]
    fn a_click_on_a_button_does_its_job() {
        for (target, button, job) in [
            (MINIMIZE, Button::Minimize, Action::Minimize),
            (MAXIMIZE, Button::Maximize, Action::ToggleMaximize),
            (CLOSE, Button::Close, Action::Close),
        ] {
            let (mut pointer, now) = pointer_over(target);
            // Nothing happens until the mouse button comes up.
            assert_eq!(pointer.pressed(now, HERE), None);
            assert_eq!(pointer.marked(), Some((button, Look::Pressed)));
            assert_eq!(pointer.released(), Some(job));
            // The pointer is still on the button, which is let go of.
            assert_eq!(pointer.marked(), Some((button, Look::Hover)));
            assert_eq!(pointer.released(), None);
        }
    }

    #[test]
    fn a_click_on_a_tab_selects_it_and_one_on_the_plus_asks_for_a_new_tab() {
        for (target, button, job, again) in [
            (
                tab(0),
                Button::Tab(0),
                Action::SelectTab(0),
                Action::RenameTab(0),
            ),
            (
                tab(7),
                Button::Tab(7),
                Action::SelectTab(7),
                Action::RenameTab(7),
            ),
            (NEW_TAB, Button::NewTab, Action::NewTab, Action::NewTab),
        ] {
            let (mut pointer, now) = pointer_over(target);
            assert_eq!(pointer.marked(), Some((button, Look::Hover)));
            // Nothing happens until the mouse button comes up.
            assert_eq!(pointer.pressed(now, HERE), None);
            assert_eq!(pointer.marked(), Some((button, Look::Pressed)));
            assert_eq!(pointer.released(), Some(job));
            assert_eq!(pointer.marked(), Some((button, Look::Hover)));
            assert_eq!(pointer.released(), None);
            // Twice in a row is twice that for a button, and a double click
            // for a tab, which asks to rename it.
            assert_eq!(pointer.pressed(now + millis(100), HERE), None);
            assert_eq!(pointer.released(), Some(again));
        }
    }

    #[test]
    fn a_press_on_one_tab_let_go_of_on_another_selects_neither() {
        let (mut pointer, now) = pointer_over(tab(1));
        pointer.pressed(now, HERE);
        for elsewhere in [tab(0), tab(2), NEW_TAB, GRIP, CLOSE, PANE, BETWEEN, OUTSIDE] {
            // No other tab lights up while this one is held.
            pointer.moved(elsewhere);
            assert_eq!(pointer.marked(), None, "over {elsewhere:?}");
        }
        pointer.moved(tab(2));
        assert_eq!(pointer.released(), None);
        assert_eq!(pointer.marked(), Some((Button::Tab(2), Look::Hover)));

        // Coming back to it before letting go is still a click on it.
        pointer.pressed(now, HERE);
        pointer.moved(tab(1));
        pointer.moved(tab(2));
        assert_eq!(pointer.marked(), Some((Button::Tab(2), Look::Pressed)));
        assert_eq!(pointer.released(), Some(Action::SelectTab(2)));

        // And a press on the plus let go of on a tab opens nothing.
        pointer.moved(NEW_TAB);
        pointer.pressed(now, HERE);
        pointer.moved(tab(0));
        assert_eq!(pointer.released(), None);
    }

    #[test]
    fn a_click_on_a_tab_between_two_on_the_grip_breaks_their_double_click() {
        let (mut pointer, now) = pointer_over(GRIP);
        pointer.pressed(now, HERE);
        pointer.released();
        pointer.moved(tab(0));
        pointer.pressed(now + millis(50), HERE);
        assert_eq!(pointer.released(), Some(Action::SelectTab(0)));
        pointer.moved(GRIP);
        let third = pointer.pressed(now + millis(100), HERE);
        assert_eq!(third, Some(Action::Move));
    }

    #[test]
    fn a_click_is_called_off_by_letting_go_elsewhere() {
        for elsewhere in [MAXIMIZE, GRIP, PANE, BETWEEN, edge(Edge::Right), OUTSIDE] {
            let (mut pointer, now) = pointer_over(CLOSE);
            pointer.pressed(now, HERE);
            pointer.moved(elsewhere);
            // Not even another button lights up while this one is held.
            assert_eq!(pointer.marked(), None, "over {elsewhere:?}");
            assert_eq!(pointer.edge(), None, "over {elsewhere:?}");
            assert_eq!(pointer.released(), None, "over {elsewhere:?}");

            // And the button is held no longer.
            pointer.moved(CLOSE);
            assert_eq!(pointer.marked(), Some((Button::Close, Look::Hover)));
            assert_eq!(pointer.released(), None);
        }
    }

    #[test]
    fn a_held_button_takes_the_pointer_back() {
        let (mut pointer, now) = pointer_over(MINIMIZE);
        pointer.pressed(now, HERE);
        pointer.moved(OUTSIDE);
        pointer.moved(MAXIMIZE);
        assert_eq!(pointer.marked(), None);
        pointer.moved(MINIMIZE);
        assert_eq!(pointer.marked(), Some((Button::Minimize, Look::Pressed)));
        assert_eq!(pointer.released(), Some(Action::Minimize));
    }

    #[test]
    fn a_press_on_the_grip_moves_the_window() {
        let (mut pointer, now) = pointer_over(GRIP);
        assert_eq!(pointer.pressed(now, HERE), Some(Action::Move));
        assert_eq!(pointer.marked(), None);
        // The windowing system has the pointer from there. Whether or not
        // the release is heard of, it asks for nothing.
        assert_eq!(pointer.released(), None);
    }

    #[test]
    fn a_double_click_on_the_grip_toggles_maximise() {
        let (mut pointer, now) = pointer_over(GRIP);
        assert_eq!(pointer.pressed(now, HERE), Some(Action::Move));
        pointer.released();
        let again = pointer.pressed(now + millis(200), HERE);
        assert_eq!(again, Some(Action::ToggleMaximize));
        pointer.released();

        // A third press is the first of another double click.
        let third = pointer.pressed(now + millis(300), HERE);
        assert_eq!(third, Some(Action::Move));
        let fourth = pointer.pressed(now + millis(400), HERE);
        assert_eq!(fourth, Some(Action::ToggleMaximize));
    }

    #[test]
    fn two_presses_far_apart_in_time_or_place_are_two_presses() {
        let (x, y) = HERE;
        let apart = [
            (millis(501), HERE),
            (millis(5000), HERE),
            (millis(100), (x + 4.5, y)),
            (millis(100), (x, y - 4.5)),
            (millis(100), (x - 300.0, y)),
        ];
        for (later, there) in apart {
            let (mut pointer, now) = pointer_over(GRIP);
            pointer.pressed(now, HERE);
            let second = pointer.pressed(now + later, there);
            assert_eq!(second, Some(Action::Move), "{later:?} later at {there:?}");
            // That one can be the first of a double click itself.
            let third = pointer.pressed(now + later + millis(100), there);
            assert_eq!(third, Some(Action::ToggleMaximize));
        }

        // Half a second and four pixels each way are near enough.
        let (mut pointer, now) = pointer_over(GRIP);
        pointer.pressed(now, HERE);
        let second = pointer.pressed(now + millis(500), (x - 4.0, y + 4.0));
        assert_eq!(second, Some(Action::ToggleMaximize));
    }

    #[test]
    fn a_press_elsewhere_in_between_breaks_a_double_click() {
        for elsewhere in [CLOSE, PANE, BETWEEN, edge(Edge::Top), OUTSIDE] {
            let (mut pointer, now) = pointer_over(GRIP);
            pointer.pressed(now, HERE);
            pointer.moved(elsewhere);
            pointer.pressed(now + millis(50), HERE);
            pointer.released();
            pointer.moved(GRIP);
            let third = pointer.pressed(now + millis(100), HERE);
            assert_eq!(third, Some(Action::Move), "after {elsewhere:?}");
        }
    }

    #[test]
    fn a_clock_that_runs_backwards_does_no_harm() {
        let (mut pointer, now) = pointer_over(GRIP);
        pointer.pressed(now + millis(1000), HERE);
        assert_eq!(pointer.pressed(now, HERE), Some(Action::ToggleMaximize));
    }

    #[test]
    fn a_press_on_an_edge_resizes_the_window_by_it() {
        let edges = [
            Edge::Top,
            Edge::Bottom,
            Edge::Left,
            Edge::Right,
            Edge::TopLeft,
            Edge::TopRight,
            Edge::BottomLeft,
            Edge::BottomRight,
        ];
        for side in edges {
            let (mut pointer, now) = pointer_over(edge(side));
            // The pointer says so before the press.
            assert_eq!(pointer.edge(), Some(side));
            assert_eq!(pointer.marked(), None);
            assert_eq!(pointer.pressed(now, HERE), Some(Action::Resize(side)));
            assert_eq!(pointer.released(), None);
            // And twice in a row is twice that, not a double click.
            let again = pointer.pressed(now + millis(100), HERE);
            assert_eq!(again, Some(Action::Resize(side)));
        }
        let (mut pointer, _) = pointer_over(edge(Edge::Left));
        for elsewhere in [GRIP, CLOSE, PANE, BETWEEN, OUTSIDE] {
            pointer.moved(elsewhere);
            assert_eq!(pointer.edge(), None, "over {elsewhere:?}");
        }
    }

    #[test]
    fn a_press_in_a_pane_gives_it_the_keyboard_at_once() {
        let (mut pointer, now) = pointer_over(PANE);
        let here = Some(Action::FocusPane(PaneId(3)));
        // The press is what asks. Nothing is set apart for it, and nothing
        // is left for the release to do.
        assert_eq!(pointer.pressed(now, HERE), here);
        assert_eq!((pointer.marked(), pointer.edge()), (None, None));
        assert_eq!(pointer.released(), None);
        // Twice in a row is twice that, and nothing of a double click.
        assert_eq!(pointer.pressed(now + millis(100), HERE), here);

        // It is the pane the pointer is over when the button goes down.
        pointer.moved(Some(Target::Pane(PaneId(8))));
        let there = Some(Action::FocusPane(PaneId(8)));
        assert_eq!(pointer.pressed(now + millis(200), HERE), there);
        // Dragged from there to a button and let go, it is no click on the
        // button. Nor is a press on a button that is let go of in a pane
        // anything to either of them.
        pointer.moved(CLOSE);
        assert_eq!(pointer.released(), None);
        assert_eq!(pointer.pressed(now + millis(300), HERE), None);
        pointer.moved(PANE);
        assert_eq!(pointer.released(), None);
    }

    #[test]
    fn what_is_between_the_panes_and_the_outside_take_no_presses() {
        for nowhere in [BETWEEN, OUTSIDE] {
            let (mut pointer, now) = pointer_over(nowhere);
            assert_eq!(pointer.pressed(now, HERE), None);
            assert_eq!(pointer.marked(), None);
            assert_eq!(pointer.released(), None);
            // Coming to a button with the mouse button down is no click.
            pointer.pressed(now, HERE);
            pointer.moved(CLOSE);
            assert_eq!(pointer.released(), None);
        }
        // Nor does a release with nothing pressed do anything.
        let (mut pointer, _) = pointer_over(CLOSE);
        assert_eq!(pointer.released(), None);
    }

    #[test]
    fn a_release_that_never_came_is_made_up_for_by_the_next_press() {
        let (mut pointer, now) = pointer_over(CLOSE);
        pointer.pressed(now, HERE);
        // The button came up where nothing told of it. The next press is on
        // the grip, and nothing closes when it ends back on the button.
        pointer.moved(GRIP);
        assert_eq!(pointer.pressed(now + millis(900), HERE), Some(Action::Move));
        pointer.moved(CLOSE);
        assert_eq!(pointer.marked(), Some((Button::Close, Look::Hover)));
        assert_eq!(pointer.released(), None);
    }

    #[test]
    fn a_click_on_the_buttons_after_the_tabs_asks_for_the_profiles_or_the_settings() {
        for (target, button, job) in [
            (PROFILES, Button::Profiles, Action::ChooseProfile),
            (SETTINGS, Button::Settings, Action::OpenSettings),
        ] {
            let (mut pointer, now) = pointer_over(target);
            assert_eq!(pointer.marked(), Some((button, Look::Hover)));
            assert_eq!(pointer.pressed(now, HERE), None);
            assert_eq!(pointer.marked(), Some((button, Look::Pressed)));
            assert_eq!(pointer.released(), Some(job));
            // Twice in a row is twice that.
            assert_eq!(pointer.pressed(now + millis(100), HERE), None);
            assert_eq!(pointer.released(), Some(job));
            // And one let go of elsewhere asks for nothing.
            pointer.pressed(now + millis(200), HERE);
            pointer.moved(GRIP);
            assert_eq!(pointer.released(), None);
        }
    }

    #[test]
    fn a_click_on_the_button_to_close_a_tab_closes_that_tab() {
        let (mut pointer, now) = pointer_over(close_of(2));
        assert_eq!(pointer.marked(), Some((Button::TabClose(2), Look::Hover)));
        assert_eq!(pointer.pressed(now, HERE), None);
        assert_eq!(pointer.marked(), Some((Button::TabClose(2), Look::Pressed)));
        assert_eq!(pointer.released(), Some(Action::CloseTab(2)));

        // One let go of on the tab, or on another button, closes nothing,
        // and a double click on it is no more than two of them.
        pointer.pressed(now + millis(100), HERE);
        pointer.moved(tab(2));
        assert_eq!(pointer.released(), None);
        pointer.moved(close_of(2));
        pointer.pressed(now + millis(150), HERE);
        assert_eq!(pointer.released(), Some(Action::CloseTab(2)));
    }

    #[test]
    fn two_clicks_on_a_tab_one_soon_after_the_other_ask_to_rename_it() {
        let (mut pointer, now) = pointer_over(tab(3));
        pointer.pressed(now, HERE);
        assert_eq!(pointer.released(), Some(Action::SelectTab(3)));
        pointer.pressed(now + millis(200), HERE);
        assert_eq!(pointer.released(), Some(Action::RenameTab(3)));
        // A third is the first of another double click.
        pointer.pressed(now + millis(300), HERE);
        assert_eq!(pointer.released(), Some(Action::SelectTab(3)));
        pointer.pressed(now + millis(400), HERE);
        assert_eq!(pointer.released(), Some(Action::RenameTab(3)));
    }

    #[test]
    fn two_clicks_on_a_tab_far_apart_or_on_two_tabs_do_not_ask_to_rename() {
        let (x, y) = HERE;
        for (later, there) in [
            (millis(501), HERE),
            (millis(100), (x + 5.0, y)),
            (millis(100), (x, y - 5.0)),
        ] {
            let (mut pointer, now) = pointer_over(tab(3));
            pointer.pressed(now, HERE);
            pointer.released();
            pointer.pressed(now + later, there);
            let released = pointer.released();
            assert_eq!(
                released,
                Some(Action::SelectTab(3)),
                "{later:?} later at {there:?}"
            );
        }

        let (mut pointer, now) = pointer_over(tab(3));
        pointer.pressed(now, HERE);
        pointer.released();
        pointer.moved(tab(4));
        pointer.pressed(now + millis(100), HERE);
        assert_eq!(pointer.released(), Some(Action::SelectTab(4)));
        // Nor does a press on a button between them leave a first click.
        pointer.moved(tab(3));
        pointer.pressed(now + millis(150), HERE);
        pointer.released();
        pointer.moved(NEW_TAB);
        pointer.pressed(now + millis(200), HERE);
        pointer.released();
        pointer.moved(tab(3));
        pointer.pressed(now + millis(250), HERE);
        assert_eq!(pointer.released(), Some(Action::SelectTab(3)));
    }

    #[test]
    fn the_middle_button_closes_the_tab_it_goes_down_and_comes_up_on() {
        let (mut pointer, _) = pointer_over(tab(1));
        pointer.middle_pressed();
        // Nothing is asked for until the button comes up, and the pointer
        // shows nothing for it.
        assert_eq!(pointer.marked(), Some((Button::Tab(1), Look::Hover)));
        assert_eq!(pointer.middle_released(), Some(Action::CloseTab(1)));
        assert_eq!(pointer.middle_released(), None);

        // The button to close the tab is a part of it.
        pointer.moved(close_of(1));
        pointer.middle_pressed();
        assert_eq!(pointer.middle_released(), Some(Action::CloseTab(1)));

        // One that came up elsewhere, or on another tab, closes none.
        for elsewhere in [tab(2), GRIP, NEW_TAB, CLOSE, PANE, BETWEEN, OUTSIDE] {
            pointer.moved(tab(1));
            pointer.middle_pressed();
            pointer.moved(elsewhere);
            assert_eq!(pointer.middle_released(), None, "over {elsewhere:?}");
        }
        // And one that went down on nothing is a click on nothing.
        for nowhere in [GRIP, NEW_TAB, CLOSE, PANE, BETWEEN, OUTSIDE] {
            pointer.moved(nowhere);
            pointer.middle_pressed();
            pointer.moved(tab(1));
            assert_eq!(
                pointer.middle_released(),
                None,
                "went down over {nowhere:?}"
            );
        }
    }

    #[test]
    fn the_right_button_asks_for_the_menu_of_the_tab_it_goes_down_on() {
        let (mut pointer, _) = pointer_over(tab(4));
        assert_eq!(pointer.right_pressed(), Some(Action::TabMenu(4)));
        pointer.moved(close_of(5));
        assert_eq!(pointer.right_pressed(), Some(Action::TabMenu(5)));
        for elsewhere in [
            GRIP, NEW_TAB, PROFILES, SETTINGS, CLOSE, PANE, BETWEEN, OUTSIDE,
        ] {
            pointer.moved(elsewhere);
            assert_eq!(pointer.right_pressed(), None, "over {elsewhere:?}");
        }
    }

    /// How far across each tab the pointer is, for tabs of 100 pixels from
    /// the left edge, with the pointer at `x`.
    fn across(x: f64) -> impl Fn(usize) -> Option<f64> {
        move |tab| (tab < 5).then(|| (x - 100.0 * tab as f64) / 100.0)
    }

    #[test]
    fn a_tab_dragged_past_the_middle_of_the_next_one_moves_to_its_place() {
        let (mut pointer, now) = pointer_over(tab(1));
        pointer.pressed(now, HERE);
        assert_eq!(pointer.drag(across(150.0)), None);

        // Over the left half of the next tab it has not gone far enough, in
        // the middle or over the right half it has.
        pointer.moved(tab(2));
        assert_eq!(pointer.drag(across(220.0)), None);
        assert_eq!(pointer.drag(across(250.0)), Some(Action::MoveTab(1, 2)));
        // It is the same tab that is held now, in its new place, and it is
        // not moved again before the pointer comes to the next one.
        assert_eq!(pointer.marked(), Some((Button::Tab(2), Look::Pressed)));
        assert_eq!(pointer.drag(across(260.0)), None);
        pointer.moved(tab(3));
        assert_eq!(pointer.drag(across(340.0)), None);
        assert_eq!(pointer.drag(across(380.0)), Some(Action::MoveTab(2, 3)));

        // And back the other way, past the middle of the one before it, from
        // its left half.
        pointer.moved(tab(2));
        assert_eq!(pointer.drag(across(280.0)), None);
        assert_eq!(pointer.drag(across(250.0)), Some(Action::MoveTab(3, 2)));
        pointer.moved(tab(1));
        assert_eq!(pointer.drag(across(160.0)), None);
        assert_eq!(pointer.drag(across(120.0)), Some(Action::MoveTab(2, 1)));

        // Let go of, it selects the tab where it is now.
        assert_eq!(pointer.released(), Some(Action::SelectTab(1)));
    }

    #[test]
    fn a_tab_is_dragged_over_the_button_to_close_another_as_over_the_tab() {
        let (mut pointer, now) = pointer_over(tab(0));
        pointer.pressed(now, HERE);
        pointer.moved(close_of(1));
        assert_eq!(pointer.drag(across(170.0)), Some(Action::MoveTab(0, 1)));
    }

    #[test]
    fn only_a_tab_held_with_the_left_button_is_dragged() {
        // Nothing held, a button held, the grip held, or no tab under the
        // pointer, and nothing moves.
        let (mut pointer, now) = pointer_over(tab(1));
        pointer.moved(tab(2));
        assert_eq!(pointer.drag(across(250.0)), None);
        for held in [NEW_TAB, CLOSE, close_of(1), GRIP, PANE] {
            pointer.moved(held);
            pointer.pressed(now, HERE);
            pointer.moved(tab(2));
            assert_eq!(pointer.drag(across(250.0)), None, "held {held:?}");
            pointer.released();
        }
        pointer.moved(tab(1));
        pointer.pressed(now, HERE);
        for elsewhere in [GRIP, NEW_TAB, CLOSE, PANE, BETWEEN, OUTSIDE, tab(1)] {
            pointer.moved(elsewhere);
            assert_eq!(pointer.drag(across(250.0)), None, "over {elsewhere:?}");
        }
        // A tab that has no place, which is not across anything, is not a
        // place to move to.
        pointer.moved(tab(9));
        assert_eq!(pointer.drag(across(950.0)), None);
    }

    #[test]
    fn a_tab_that_was_dragged_is_no_double_click() {
        let (mut pointer, now) = pointer_over(tab(1));
        pointer.pressed(now, HERE);
        pointer.moved(tab(2));
        pointer.drag(across(250.0));
        assert_eq!(pointer.released(), Some(Action::SelectTab(2)));
        pointer.pressed(now + millis(100), HERE);
        assert_eq!(pointer.released(), Some(Action::SelectTab(2)));
    }
}
