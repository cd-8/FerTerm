//! What the mouse does to the window, worked out without a window.
//!
//! The strip, the edges of the window and its panes hear of the mouse: a
//! [`Pointer`] is told what the pointer is over and when its button goes
//! down and comes up, and says what that leads to. One answer is how the
//! buttons of the strip should look, its tabs among them, the other what to
//! do to the window, its tabs or its panes. Doing it is the caller's part.
//!
//! The left button does most of it. The middle one closes the tab it is
//! pressed and let go of on, and the right one asks for the menu of the tab
//! it is pressed on. A tab can also be dragged along the strip, which is
//! [`Pointer::drag`]. Dragged far enough out of the strip, it is on its way
//! out of the window, which is [`Pointer::dragged_off`].
//!
//! A press in a pane, or between the panes, is the session's to make sense
//! of, and the pointer only counts it. How many presses of a button there
//! have been in a row is told with the press, and the release of a button
//! that went down there is told whenever and wherever it comes, so that
//! whoever has the press can end it.

use std::time::{Duration, Instant};

use ferterm_core::MouseButton;

use super::super::frame::{Edge, Target};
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
    /// A mouse button went down in a pane or between the panes, for the
    /// session to see to. `clicks` is how many presses of this button there
    /// have been in a row, close to each other in time and in place: 1, 2
    /// or 3, and then 1 again.
    PanePress {
        button: MouseButton,
        clicks: u8,
    },
    /// A mouse button that went down in a pane or between the panes came
    /// up, wherever the pointer is now.
    PaneRelease(MouseButton),
    /// Close the tab at this place among the tabs.
    CloseTab(usize),
    /// Ask for a new name for the tab at this place among the tabs.
    RenameTab(usize),
    /// Show the menu of the tab at this place among the tabs.
    TabMenu(usize),
    /// Move the tab at the first place among the tabs to the second: the
    /// pointer has dragged it there.
    MoveTab(usize, usize),
    /// The tab at this place among the tabs was dragged out of the strip
    /// and let go of: it is to leave the window, for another window or for
    /// one of its own, which is where the pointer is.
    TearOff(usize),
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
/// pointer, and it sees no more of that press here. A press in a pane is the
/// session's to make sense of the moment it is made: there is nothing to call
/// off, and the pointer only counts the presses in a row and remembers which
/// buttons are down there.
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
    /// The tab that is held has been dragged out of the strip, further
    /// than a tab is dragged along it, and is to leave the window if it is
    /// let go of where it is.
    torn: bool,
    /// The left button went down on the line of the side panel and has not
    /// come up.
    on_panel_line: bool,
    /// The tab the middle button went down on and has not come up from.
    held_middle: Option<usize>,
    /// Which mouse buttons went down in a pane or between the panes and
    /// have not come up: left, middle and right, in that order.
    down_in_panes: [bool; 3],
    /// When and where the last press in a pane or between the panes was,
    /// with which button and as which in a row, if one that follows can
    /// still make a double click of it.
    pane_press: Option<(Instant, (f64, f64), MouseButton, u8)>,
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
    /// window or puts it back. In a pane, or between the panes, a press is
    /// the session's: see [`Pointer::pane_pressed`].
    pub fn pressed(&mut self, now: Instant, place: (f64, f64)) -> Option<Action> {
        // A button still held here was let go of where nothing told of it.
        self.held = None;
        self.doubled = false;
        self.torn = false;
        self.on_panel_line = false;
        self.down_in_panes[slot(MouseButton::Left)] = false;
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
            Target::PanelLine => {
                self.on_panel_line = true;
                None
            }
            Target::Pane(_) | Target::Between => self.pane_pressed(MouseButton::Left, now, place),
        }
    }

    /// A mouse button went down at the time `now`, with the pointer at
    /// `place`, measured as for [`Pointer::pressed`]. Returns the press if
    /// the pointer is in a pane or between the panes, to be seen to by the
    /// session, and `None` for anywhere else, which is for the other
    /// methods that tell of a press.
    ///
    /// A press makes a double click of the one before it if it is of the
    /// same button, soon after it and close to it; a third makes it a
    /// triple click, and a fourth starts over.
    pub fn pane_pressed(
        &mut self,
        button: MouseButton,
        now: Instant,
        place: (f64, f64),
    ) -> Option<Action> {
        if !matches!(self.over?, Target::Pane(_) | Target::Between) {
            return None;
        }
        let clicks = match self.pane_press.take() {
            Some((then, there, was, clicks))
                if was == button && is_double_click(then, there, now, place) =>
            {
                clicks % 3 + 1
            }
            _ => 1,
        };
        self.pane_press = Some((now, place, button, clicks));
        self.down_in_panes[slot(button)] = true;
        Some(Action::PanePress { button, clicks })
    }

    /// A mouse button came up. Returns its release if it had gone down in a
    /// pane or between the panes, and has not come up since.
    pub fn pane_released(&mut self, button: MouseButton) -> Option<Action> {
        let was_down = std::mem::take(&mut self.down_in_panes[slot(button)]);
        was_down.then_some(Action::PaneRelease(button))
    }

    /// The button that went down in a pane or between the panes and is
    /// still down: the left one, or else the middle one, or else the right
    /// one.
    pub fn held_in_panes(&self) -> Option<MouseButton> {
        [MouseButton::Left, MouseButton::Middle, MouseButton::Right]
            .into_iter()
            .find(|&button| self.down_in_panes[slot(button)])
    }

    /// Whether the left button went down on the line of the side panel and
    /// is still down: the line goes where the pointer does.
    pub fn has_panel_line(&self) -> bool {
        self.on_panel_line
    }

    /// What the pointer is over: `None` while it is outside the window.
    pub fn over(&self) -> Option<Target> {
        self.over
    }

    /// The left button came up. Returns the job of the strip's button it had
    /// been pressed on, if the pointer is on that button now.
    ///
    /// A tab that was dragged out of the strip, and has not come back, is
    /// not clicked but let go of outside: that is its [`Action::TearOff`].
    pub fn released(&mut self) -> Option<Action> {
        self.on_panel_line = false;
        let torn = std::mem::take(&mut self.torn);
        let button = self.held.take()?;
        let doubled = std::mem::take(&mut self.doubled);
        if let (true, Button::Tab(tab)) = (torn, button) {
            return Some(Action::TearOff(tab));
        }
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
    /// `across` tells how far along a tab the pointer is, from 0 at its
    /// first edge to 1 at its last, or `None` for a tab it is not on: left
    /// to right where the tabs are in a bar, top to bottom where they are in
    /// a list. Returns the move to make of the tab if it has been dragged
    /// past the middle of another one.
    ///
    /// A tab dragged to the right, or down, is moved to the place of the tab
    /// that the pointer comes to the second half of, and one dragged to the
    /// left, or up, to that of the one it comes to the first half of. The
    /// tab then lies under the pointer, and moves again when the pointer
    /// comes to the middle of the next. It is the same tab that is held, so
    /// letting go of it selects it where it is.
    ///
    /// Call this after [`Pointer::moved`], which says which tab the pointer
    /// is on.
    pub fn drag(&mut self, across: impl FnOnce(usize) -> Option<f64>) -> Option<Action> {
        if self.torn {
            return None;
        }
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

    /// The pointer, with the left button down on a tab, is `distance` pixels
    /// from the part of the strip that holds the tabs, and `limit` is how
    /// far from it a tab is dragged to be on its way out of the window.
    /// `tabs` is how many tabs the window has.
    ///
    /// Further than `limit` the tab is torn off: the pointer is shown to
    /// carry it, and letting go of it is [`Pointer::released`]'s
    /// [`Action::TearOff`]. Back within `limit` it is no longer, and
    /// letting go is a click as it was. Nothing happens for a pointer that
    /// has no tab down.
    ///
    /// A window of one tab has no other to be torn off from: the tab is the
    /// window, and dragging it out moves the window with it. This returns
    /// [`Action::Move`] for that, once, and the tab is not held any more.
    ///
    /// Call this after [`Pointer::moved`], and again whenever the strip has
    /// changed under the pointer.
    pub fn dragged_off(&mut self, distance: f64, limit: f64, tabs: usize) -> Option<Action> {
        if !matches!(self.held, Some(Button::Tab(_))) {
            self.torn = false;
            return None;
        }
        if distance <= limit {
            self.torn = false;
            return None;
        }
        if tabs <= 1 {
            self.held = None;
            self.torn = false;
            self.doubled = false;
            self.tab_press = None;
            return Some(Action::Move);
        }
        self.torn = true;
        // It was moved by hand: no longer a click for a double one.
        self.tab_press = None;
        self.doubled = false;
        None
    }

    /// Whether the tab that is held has been dragged out of the strip and
    /// would leave the window if it were let go of now.
    pub fn is_torn(&self) -> bool {
        self.torn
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
        match (self.held, self.held_in_panes(), self.over) {
            (None, None, Some(Target::Edge(edge))) => Some(edge),
            _ => None,
        }
    }
}

/// Where a mouse button is in the lists of those that went down in panes.
fn slot(button: MouseButton) -> usize {
    match button {
        MouseButton::Left => 0,
        MouseButton::Middle => 1,
        MouseButton::Right => 2,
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
    use super::super::super::pane::PaneId;
    use super::super::super::strip::{Contents, Metrics, Places, Position};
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

    const LEFT: MouseButton = MouseButton::Left;
    const MIDDLE: MouseButton = MouseButton::Middle;
    const RIGHT: MouseButton = MouseButton::Right;

    fn press(button: MouseButton, clicks: u8) -> Option<Action> {
        Some(Action::PanePress { button, clicks })
    }

    #[test]
    fn a_press_in_a_pane_is_told_at_once_and_its_release_wherever_it_comes() {
        let (mut pointer, now) = pointer_over(PANE);
        // The press is what asks. Nothing is set apart for it.
        assert_eq!(pointer.pressed(now, HERE), press(LEFT, 1));
        assert_eq!((pointer.marked(), pointer.edge()), (None, None));
        assert_eq!(pointer.held_in_panes(), Some(LEFT));

        // Dragged from there to a button and let go, it is no click on the
        // button, and the release is told all the same.
        pointer.moved(CLOSE);
        // Only passing over it: it is not pressed.
        assert_eq!(pointer.marked(), Some((Button::Close, Look::Hover)));
        assert_eq!(pointer.released(), None);
        assert_eq!(pointer.pane_released(LEFT), Some(Action::PaneRelease(LEFT)));
        assert_eq!(pointer.held_in_panes(), None);
        // Only once.
        assert_eq!(pointer.pane_released(LEFT), None);

        // A press on a button that is let go of in a pane is nothing to the
        // panes.
        assert_eq!(pointer.pressed(now + millis(1000), HERE), None);
        pointer.moved(PANE);
        assert_eq!(pointer.pane_released(LEFT), None);
        assert_eq!(pointer.held_in_panes(), None);
    }

    #[test]
    fn a_press_between_the_panes_is_told_too_and_one_outside_is_not() {
        let (mut pointer, now) = pointer_over(BETWEEN);
        assert_eq!(pointer.pressed(now, HERE), press(LEFT, 1));
        assert_eq!(pointer.marked(), None);
        assert_eq!(pointer.pane_released(LEFT), Some(Action::PaneRelease(LEFT)));

        let (mut pointer, now) = pointer_over(OUTSIDE);
        assert_eq!(pointer.pressed(now, HERE), None);
        assert_eq!(pointer.pane_pressed(RIGHT, now, HERE), None);
        assert_eq!(pointer.held_in_panes(), None);
        // Coming to a button with the mouse button down is no click.
        pointer.moved(CLOSE);
        assert_eq!(pointer.released(), None);
        // Nor does a release with nothing pressed do anything.
        let (mut pointer, _) = pointer_over(CLOSE);
        assert_eq!(pointer.released(), None);
        assert_eq!(pointer.pane_released(LEFT), None);
    }

    #[test]
    fn presses_in_a_row_in_a_pane_are_counted_to_three_and_then_start_over() {
        let (mut pointer, now) = pointer_over(PANE);
        for (after, clicks) in [(0, 1), (100, 2), (200, 3), (300, 1), (400, 2)] {
            let at = now + millis(after);
            assert_eq!(pointer.pressed(at, HERE), press(LEFT, clicks), "{after}");
            pointer.pane_released(LEFT);
        }
        // Too long after, or too far from, the one before is a first press.
        let (x, y) = HERE;
        assert_eq!(pointer.pressed(now + millis(1000), HERE), press(LEFT, 1));
        assert_eq!(
            pointer.pressed(now + millis(1100), (x + 40.0, y)),
            press(LEFT, 1)
        );
        assert_eq!(
            pointer.pressed(now + millis(1200), (x + 41.0, y + 3.0)),
            press(LEFT, 2)
        );
    }

    #[test]
    fn presses_of_other_buttons_are_counted_each_for_itself() {
        let (mut pointer, now) = pointer_over(PANE);
        assert_eq!(pointer.pane_pressed(RIGHT, now, HERE), press(RIGHT, 1));
        assert_eq!(pointer.held_in_panes(), Some(RIGHT));
        // The other button is a first press, and so is the first again.
        let soon = now + millis(100);
        assert_eq!(pointer.pane_pressed(MIDDLE, soon, HERE), press(MIDDLE, 1));
        assert_eq!(
            pointer.pane_pressed(MIDDLE, soon + millis(1), HERE),
            press(MIDDLE, 2)
        );
        assert_eq!(
            pointer.pane_pressed(RIGHT, soon + millis(2), HERE),
            press(RIGHT, 1)
        );
        // The first button that is held is the one that moving is told as.
        assert_eq!(pointer.held_in_panes(), Some(MIDDLE));
        pointer.pane_pressed(LEFT, soon + millis(3), HERE);
        assert_eq!(pointer.held_in_panes(), Some(LEFT));
        for button in [LEFT, MIDDLE, RIGHT] {
            assert_eq!(
                pointer.pane_released(button),
                Some(Action::PaneRelease(button))
            );
        }
        assert_eq!(pointer.held_in_panes(), None);
    }

    #[test]
    fn a_pointer_with_a_button_down_in_a_pane_has_no_edge_to_resize_by() {
        let (mut pointer, now) = pointer_over(PANE);
        pointer.pressed(now, HERE);
        pointer.moved(edge(Edge::Left));
        assert_eq!(pointer.edge(), None);
        pointer.pane_released(LEFT);
        assert_eq!(pointer.edge(), Some(Edge::Left));
    }

    #[test]
    fn a_press_that_never_came_up_is_made_up_for_by_the_next() {
        let (mut pointer, now) = pointer_over(PANE);
        pointer.pressed(now, HERE);
        // The button came up where nothing told of it.
        pointer.moved(GRIP);
        assert!(pointer.pressed(now + millis(1000), HERE).is_some());
        assert_eq!(pointer.held_in_panes(), None);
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
    fn a_tab_in_a_list_is_dragged_down_and_up_by_the_same_rule_along_the_list() {
        for position in [Position::Left, Position::Right] {
            let contents = Contents {
                tabs: 4,
                close_buttons: true,
            };
            let places = Places::in_window(position, Metrics::new(1.0), (1000, 600), contents);
            // The tabs are 38 pixels tall from 30, and the pointer is
            // somewhere across the list.
            let across = |x: f64, y: f64| move |tab| places.across(tab, x, y);
            let (mut pointer, now) = pointer_over(tab(1));
            pointer.pressed(now, HERE);
            pointer.moved(tab(2));
            // Tab 2 is from 106 to 144, and its middle is at 125.
            assert_eq!(pointer.drag(across(900.0, 110.0)), None);
            assert_eq!(
                pointer.drag(across(10.0, 125.0)),
                Some(Action::MoveTab(1, 2)),
                "{position:?}"
            );
            // Along the list is the way that counts: how far across it the
            // pointer is does not.
            pointer.moved(tab(3));
            assert_eq!(pointer.drag(across(0.0, 150.0)), None);
            assert_eq!(
                pointer.drag(across(999.0, 163.0)),
                Some(Action::MoveTab(2, 3))
            );
            // And back up, from the first half of the tab above.
            pointer.moved(tab(2));
            assert_eq!(pointer.drag(across(100.0, 140.0)), None);
            assert_eq!(
                pointer.drag(across(100.0, 125.0)),
                Some(Action::MoveTab(3, 2))
            );
            assert_eq!(pointer.released(), Some(Action::SelectTab(2)));
        }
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

    // A tab dragged out of the strip.

    /// How far out of the strip a tab is torn, in these tests.
    const LIMIT: f64 = 30.0;

    #[test]
    fn a_tab_dragged_inside_the_limit_from_the_strip_is_not_torn_and_is_clicked_on_release() {
        let (mut pointer, now) = pointer_over(tab(1));
        pointer.pressed(now, HERE);
        for distance in [0.0, 12.0, 29.9, LIMIT] {
            assert_eq!(pointer.dragged_off(distance, LIMIT, 3), None, "{distance}");
            assert!(!pointer.is_torn(), "{distance}");
        }
        assert_eq!(pointer.released(), Some(Action::SelectTab(1)));
    }

    #[test]
    fn a_tab_dragged_past_the_limit_is_torn_and_letting_go_of_it_tears_it_off() {
        let (mut pointer, now) = pointer_over(tab(1));
        pointer.pressed(now, HERE);
        assert_eq!(pointer.dragged_off(LIMIT + 0.1, LIMIT, 3), None);
        assert!(pointer.is_torn());
        // Wherever the pointer goes, it is over nothing of the strip, and
        // the tab that it carries is the one that was held.
        pointer.moved(OUTSIDE);
        assert_eq!(pointer.dragged_off(400.0, LIMIT, 3), None);
        assert!(pointer.is_torn());
        assert_eq!(pointer.released(), Some(Action::TearOff(1)));
        // Once, and the pointer is as it was.
        assert!(!pointer.is_torn());
        assert_eq!(pointer.released(), None);
    }

    #[test]
    fn the_tab_that_is_torn_off_is_the_one_in_the_place_it_was_dragged_to() {
        let (mut pointer, now) = pointer_over(tab(0));
        pointer.pressed(now, HERE);
        pointer.moved(tab(1));
        assert_eq!(pointer.drag(across(150.0)), Some(Action::MoveTab(0, 1)));
        assert_eq!(pointer.dragged_off(50.0, LIMIT, 3), None);
        assert_eq!(pointer.released(), Some(Action::TearOff(1)));
    }

    #[test]
    fn a_tab_that_is_brought_back_to_the_strip_is_no_longer_torn() {
        let (mut pointer, now) = pointer_over(tab(2));
        pointer.pressed(now, HERE);
        assert_eq!(pointer.dragged_off(80.0, LIMIT, 3), None);
        assert!(pointer.is_torn());
        pointer.moved(tab(2));
        assert_eq!(pointer.dragged_off(0.0, LIMIT, 3), None);
        assert!(!pointer.is_torn());
        // It is moved along the strip as before, and let go of, it is
        // clicked.
        pointer.moved(tab(1));
        assert_eq!(pointer.drag(across(120.0)), Some(Action::MoveTab(2, 1)));
        assert_eq!(pointer.released(), Some(Action::SelectTab(1)));
    }

    #[test]
    fn a_tab_that_is_torn_is_not_moved_along_the_strip_by_what_the_pointer_is_over() {
        let (mut pointer, now) = pointer_over(tab(1));
        pointer.pressed(now, HERE);
        pointer.dragged_off(80.0, LIMIT, 3);
        pointer.moved(tab(2));
        assert_eq!(pointer.drag(across(250.0)), None);
    }

    #[test]
    fn the_only_tab_of_a_window_dragged_out_moves_the_window_and_is_never_torn() {
        for tabs in [0, 1] {
            let (mut pointer, now) = pointer_over(tab(0));
            pointer.pressed(now, HERE);
            assert_eq!(pointer.dragged_off(5.0, LIMIT, tabs), None);
            assert_eq!(pointer.dragged_off(80.0, LIMIT, tabs), Some(Action::Move));
            assert!(!pointer.is_torn());
            // The windowing system follows the pointer from here, and
            // nothing is left held to be let go of: the tab is not shown as
            // pressed.
            assert_eq!(pointer.marked(), Some((Button::Tab(0), Look::Hover)));
            assert_eq!(pointer.released(), None);
            assert_eq!(pointer.dragged_off(90.0, LIMIT, tabs), None);
        }
    }

    #[test]
    fn only_a_tab_that_is_held_is_torn() {
        for held in [GRIP, MINIMIZE, NEW_TAB, PANE, BETWEEN, OUTSIDE, close_of(1)] {
            let (mut pointer, now) = pointer_over(held);
            pointer.pressed(now, HERE);
            assert_eq!(pointer.dragged_off(80.0, LIMIT, 3), None, "{held:?}");
            assert!(!pointer.is_torn(), "{held:?}");
        }
        // Nothing held at all.
        let mut pointer = Pointer::new();
        assert_eq!(pointer.dragged_off(80.0, LIMIT, 3), None);
        assert!(!pointer.is_torn());
    }

    #[test]
    fn a_press_after_a_tab_was_torn_starts_over() {
        let (mut pointer, now) = pointer_over(tab(1));
        pointer.pressed(now, HERE);
        pointer.dragged_off(80.0, LIMIT, 3);
        // The button came up where nothing told of it, and goes down again.
        pointer.moved(tab(0));
        pointer.pressed(now + millis(900), HERE);
        assert!(!pointer.is_torn());
        assert_eq!(pointer.released(), Some(Action::SelectTab(0)));
    }

    #[test]
    fn a_torn_tab_is_not_a_click_for_a_double_one() {
        let (mut pointer, now) = pointer_over(tab(1));
        pointer.pressed(now, HERE);
        pointer.dragged_off(80.0, LIMIT, 3);
        assert_eq!(pointer.released(), Some(Action::TearOff(1)));
        pointer.moved(tab(1));
        pointer.pressed(now + millis(100), HERE);
        assert_eq!(pointer.released(), Some(Action::SelectTab(1)));
    }
}
