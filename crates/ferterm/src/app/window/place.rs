//! Where the window was when the program last ran, and where to put it
//! again.
//!
//! What is kept is the size and the place the window has when it is a window
//! like any other, and whether it fills the screen. A window that fills the
//! screen, or is minimised, has a size and a place that are not its own: it
//! is put back to the ones it had before. So [`Tracker`] is told of what the
//! window is at each move and resize, and keeps the last that were its own.
//!
//! Only the sums are here. What the window is and which monitors there are
//! is for the view to ask the system.

use super::dock::Bounds;
use crate::state;

/// The least size a window is put back in: room for a strip, a few rows and
/// a few columns, so that a file with a size of nothing in it does not give
/// a window that is lost.
const LEAST: (u32, u32) = (240, 140);

/// How much of a window has to be on a monitor, across, for it to be put
/// where it was: enough to be seen and caught with the pointer.
const SEEN_ACROSS: i32 = 120;

/// How much of the top of a window has to be on a monitor, down: the strip
/// that it is moved by.
const SEEN_DOWN: i32 = 40;

/// How far above a monitor the top of a window may be and still be where it
/// was: the system puts a window that fills the screen a little over the
/// edge.
const OVER_THE_TOP: i32 = 16;

/// What the system says the window is, for [`Tracker::note`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shape {
    /// A window of its own size and place.
    Plain,
    /// A window that fills the screen, but not as the whole of it.
    Maximised,
    /// A window that is minimised or fills the whole screen, whose size and
    /// place are not what it is when it is put back, and which says nothing
    /// of whether it was maximised.
    Away,
}

/// What the window was last that was its own: where it is when it is not
/// maximised, and whether it is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Tracker {
    size: Option<(u32, u32)>,
    position: Option<(i32, i32)>,
    maximised: bool,
}

impl Tracker {
    /// Takes in that the window is now `shape`, `size` across and down,
    /// with its top-left corner at `position` where the system says so.
    pub fn note(&mut self, shape: Shape, size: (u32, u32), position: Option<(i32, i32)>) {
        match shape {
            Shape::Away => {}
            Shape::Maximised => self.maximised = true,
            Shape::Plain => {
                self.maximised = false;
                // A window with no room has no size to be put back in.
                if size.0 > 0 && size.1 > 0 {
                    self.size = Some(size);
                    // The place of a window that has none is the one it had.
                    self.position = position.or(self.position);
                }
            }
        }
    }

    /// What the window was, as the file holds it. `None` if no size was ever
    /// seen: then there is nothing to say of it.
    pub fn window(&self) -> Option<state::Window> {
        let (width, height) = self.size?;
        Some(state::Window {
            width,
            height,
            position: self.position,
            maximised: self.maximised,
        })
    }
}

/// How the window that `saved` describes is opened on monitors `monitors`:
/// its size, and its place if it is one where the window can be seen and
/// caught.
///
/// The size is not less than [`LEAST`] and not more than the largest monitor
/// there is, which is no limit where none are known. The place is dropped,
/// to leave it to the system, where less than a window's corner would show on
/// any monitor now: the monitor it was on may be gone.
pub fn fit(saved: &state::Window, monitors: &[Bounds]) -> ((u32, u32), Option<(i32, i32)>) {
    let most = |size: fn(&Bounds) -> u32, least: u32| {
        monitors.iter().map(size).max().map_or(u32::MAX, |most| most.max(least))
    };
    let (most_across, most_down) = (most(|m| m.width, LEAST.0), most(|m| m.height, LEAST.1));
    let width = saved.width.clamp(LEAST.0, most_across);
    let height = saved.height.clamp(LEAST.1, most_down);
    let position = saved.position.filter(|&(x, y)| {
        let Ok(width) = i32::try_from(width) else {
            return false;
        };
        monitors.iter().any(|monitor| {
            let left = monitor.x;
            let top = monitor.y;
            let right = left.saturating_add_unsigned(monitor.width);
            let bottom = top.saturating_add_unsigned(monitor.height);
            x.saturating_add(SEEN_ACROSS) <= right
                && x.saturating_add(width) >= left.saturating_add(SEEN_ACROSS)
                && y >= top.saturating_sub(OVER_THE_TOP)
                && y.saturating_add(SEEN_DOWN) <= bottom
        })
    });
    ((width, height), position)
}

#[cfg(test)]
mod tests {
    use super::*;

    const MAIN: Bounds = Bounds {
        x: 0,
        y: 0,
        width: 1920,
        height: 1080,
    };

    /// A monitor to the left of the main one.
    const LEFT: Bounds = Bounds {
        x: -1280,
        y: 0,
        width: 1280,
        height: 1024,
    };

    fn window(width: u32, height: u32, position: Option<(i32, i32)>) -> state::Window {
        state::Window {
            width,
            height,
            position,
            maximised: false,
        }
    }

    #[test]
    fn a_window_that_was_never_seen_says_nothing() {
        assert_eq!(Tracker::default().window(), None);
        // Neither does one that was only ever away or had no room.
        let mut tracker = Tracker::default();
        tracker.note(Shape::Away, (800, 600), Some((0, 0)));
        tracker.note(Shape::Plain, (0, 0), Some((0, 0)));
        tracker.note(Shape::Maximised, (1920, 1080), Some((0, 0)));
        assert_eq!(tracker.window(), None);
    }

    #[test]
    fn a_window_has_the_size_and_place_it_last_had_of_its_own() {
        let mut tracker = Tracker::default();
        tracker.note(Shape::Plain, (800, 600), Some((100, 50)));
        assert_eq!(tracker.window(), Some(window(800, 600, Some((100, 50)))));
        tracker.note(Shape::Plain, (900, 650), Some((120, 60)));
        assert_eq!(tracker.window(), Some(window(900, 650, Some((120, 60)))));
    }

    #[test]
    fn a_window_that_fills_the_screen_is_maximised_and_keeps_its_own_size_and_place() {
        let mut tracker = Tracker::default();
        tracker.note(Shape::Plain, (800, 600), Some((100, 50)));
        tracker.note(Shape::Maximised, (1920, 1080), Some((-8, -8)));
        let kept = tracker.window().unwrap();
        assert!(kept.maximised);
        assert_eq!((kept.width, kept.height), (800, 600));
        assert_eq!(kept.position, Some((100, 50)));
        // Put back, it is plain again.
        tracker.note(Shape::Plain, (800, 600), Some((100, 50)));
        assert!(!tracker.window().unwrap().maximised);
    }

    #[test]
    fn a_window_that_is_away_changes_nothing() {
        let mut tracker = Tracker::default();
        tracker.note(Shape::Plain, (800, 600), Some((100, 50)));
        tracker.note(Shape::Maximised, (1920, 1080), None);
        let before = tracker.window();
        tracker.note(Shape::Away, (0, 0), Some((-32000, -32000)));
        tracker.note(Shape::Away, (1920, 1080), Some((0, 0)));
        assert_eq!(tracker.window(), before);
    }

    #[test]
    fn a_window_that_says_no_place_keeps_the_one_it_had() {
        let mut tracker = Tracker::default();
        tracker.note(Shape::Plain, (800, 600), Some((100, 50)));
        tracker.note(Shape::Plain, (810, 600), None);
        assert_eq!(tracker.window(), Some(window(810, 600, Some((100, 50)))));
        let mut fresh = Tracker::default();
        fresh.note(Shape::Plain, (810, 600), None);
        assert_eq!(fresh.window(), Some(window(810, 600, None)));
    }

    #[test]
    fn a_window_is_opened_as_it_was_where_it_fits_on_a_monitor() {
        let saved = window(800, 600, Some((100, 50)));
        assert_eq!(fit(&saved, &[MAIN]), ((800, 600), Some((100, 50))));
        // On the monitor that is to the left, at a negative place.
        let saved = window(800, 600, Some((-1000, 20)));
        assert_eq!(fit(&saved, &[LEFT, MAIN]), ((800, 600), Some((-1000, 20))));
    }

    #[test]
    fn a_window_whose_monitor_has_gone_is_left_to_the_system_to_place() {
        let saved = window(800, 600, Some((-1000, 20)));
        assert_eq!(fit(&saved, &[MAIN]), ((800, 600), None));
        // Past the right edge, below the bottom edge, and over the top.
        for place in [(1900, 100), (100, 1060), (100, -200), (-2000, 0)] {
            assert_eq!(fit(&window(800, 600, Some(place)), &[MAIN]).1, None, "{place:?}");
        }
    }

    #[test]
    fn a_window_may_hang_over_an_edge_as_long_as_its_strip_can_be_caught() {
        for place in [(-600, 10), (1800, 10), (100, -10), (100, 1040)] {
            let fitted = fit(&window(800, 600, Some(place)), &[MAIN]).1;
            assert_eq!(fitted, Some(place), "{place:?}");
        }
    }

    #[test]
    fn a_size_is_kept_between_the_least_and_the_largest_monitor() {
        assert_eq!(fit(&window(10, 10, None), &[MAIN]).0, LEAST);
        assert_eq!(fit(&window(9000, 5000, None), &[MAIN]).0, (1920, 1080));
        assert_eq!(fit(&window(9000, 5000, None), &[MAIN, LEFT]).0, (1920, 1080));
        // With no monitor known, the size is not cut down but for its least.
        assert_eq!(fit(&window(9000, 5000, None), &[]).0, (9000, 5000));
        assert_eq!(fit(&window(0, 0, None), &[]).0, LEAST);
    }

    #[test]
    fn with_no_monitor_known_no_place_is_one_to_put_the_window_in() {
        assert_eq!(fit(&window(800, 600, Some((0, 0))), &[]).1, None);
    }

    #[test]
    fn a_place_at_the_ends_of_the_numbers_does_not_overflow() {
        for place in [(i32::MIN, i32::MIN), (i32::MAX, i32::MAX), (i32::MAX, 0)] {
            assert_eq!(fit(&window(u32::MAX, u32::MAX, Some(place)), &[MAIN]).1, None);
        }
    }
}
