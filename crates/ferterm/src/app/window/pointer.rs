//! What the mouse does to the window, worked out without a window.
//!
//! A terminal never hears of the mouse. The strip, the edges of the window
//! and its panes do: a [`Pointer`] is told what the pointer is over and
//! when its button goes down and comes up, and says what that leads to. One
//! answer is how the buttons of the strip should look, its tabs among them,
//! the other what to do to the window, its tabs or its panes. Doing it is
//! the caller's part.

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
/// tab is such a button, and so is the one that opens a new tab.
/// Moving or resizing the window starts the moment the mouse button goes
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
        let before = self.grip_press.take();
        match self.over? {
            Target::Strip(Part::Button(button)) => {
                self.held = Some(button);
                None
            }
            Target::Strip(Part::Grip) => {
                let doubled = before.is_some_and(|(then, there)| {
                    now.saturating_duration_since(then) <= DOUBLE_CLICK_TIME
                        && (place.0 - there.0).abs() <= DOUBLE_CLICK_REACH
                        && (place.1 - there.1).abs() <= DOUBLE_CLICK_REACH
                });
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
        let clicked = self.over == Some(Target::Strip(Part::Button(button)));
        clicked.then_some(match button {
            Button::Minimize => Action::Minimize,
            Button::Maximize => Action::ToggleMaximize,
            Button::Close => Action::Close,
            Button::NewTab => Action::NewTab,
            Button::Tab(index) => Action::SelectTab(index),
        })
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
        for (target, button, job) in [
            (tab(0), Button::Tab(0), Action::SelectTab(0)),
            (tab(7), Button::Tab(7), Action::SelectTab(7)),
            (NEW_TAB, Button::NewTab, Action::NewTab),
        ] {
            let (mut pointer, now) = pointer_over(target);
            assert_eq!(pointer.marked(), Some((button, Look::Hover)));
            // Nothing happens until the mouse button comes up.
            assert_eq!(pointer.pressed(now, HERE), None);
            assert_eq!(pointer.marked(), Some((button, Look::Pressed)));
            assert_eq!(pointer.released(), Some(job));
            assert_eq!(pointer.marked(), Some((button, Look::Hover)));
            assert_eq!(pointer.released(), None);
            // Twice in a row is twice that, and nothing of a double click.
            assert_eq!(pointer.pressed(now + millis(100), HERE), None);
            assert_eq!(pointer.released(), Some(job));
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
}
