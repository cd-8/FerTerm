//! What a tab is asked to tell the user of, and when it has something to
//! tell: Tabby's two checkboxes in the menu of a tab, "Notify on activity"
//! and "Notify when done".
//!
//! A tab that is looked at tells nothing: the user is there. So a tab is
//! *attended* while it is the one on show and the window has the keyboard,
//! and everything here is about the time that it is not.
//!
//! - On activity: the first output of the tab that is not attended is told.
//!   The next is not, until the tab has been seen, so a build that prints
//!   for an hour is one message and not thousands.
//! - When done: the tab is told of once it has printed something that was
//!   not seen, and then gone quiet for [`QUIET`]. That is how a command that
//!   takes a while looks from outside: output, and then nothing.
//!
//! The model holds no clock: every question is given the moment it is asked
//! at, and the quiet is a time to wake up at ([`Watch::due`]) and not a
//! timer.

use std::time::{Duration, Instant};

/// How long a tab that printed something has to be silent to be done.
pub const QUIET: Duration = Duration::from_secs(5);

/// What one tab is asked to tell of, and what it has not told yet.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Watch {
    /// Tell of the first output that is not seen.
    on_activity: bool,
    /// Tell when the output that was not seen has stopped.
    when_done: bool,
    /// The tab has told of its activity since it was last seen.
    told: bool,
    /// When the last output that was not seen came, if the tab has not
    /// been seen or told that it is done since.
    printed: Option<Instant>,
}

impl Watch {
    /// Whether the tab tells of its first output that is not seen.
    pub fn on_activity(&self) -> bool {
        self.on_activity
    }

    /// Whether the tab tells when its output that was not seen has stopped.
    pub fn when_done(&self) -> bool {
        self.when_done
    }

    /// Turns telling of activity on or off, and returns whether it is on.
    /// Turning it off forgets what it had told, so that turning it on again
    /// tells of the next output.
    pub fn toggle_on_activity(&mut self) -> bool {
        self.on_activity = !self.on_activity;
        self.told = false;
        self.on_activity
    }

    /// Turns telling when done on or off, and returns whether it is on.
    /// Turning it off forgets the output that it was waiting to end.
    pub fn toggle_when_done(&mut self) -> bool {
        self.when_done = !self.when_done;
        self.printed = None;
        self.when_done
    }

    /// Notes output of the tab at `now`, with `attended` saying whether the
    /// user is looking at it. Returns whether the tab tells of its activity
    /// for it: the tab is to be marked and the window's button flashed.
    pub fn output(&mut self, now: Instant, attended: bool) -> bool {
        if attended {
            self.seen();
            return false;
        }
        if self.when_done {
            self.printed = Some(now);
        }
        self.on_activity && !std::mem::replace(&mut self.told, true)
    }

    /// Notes that the user has looked at the tab: it is on show and the
    /// window has the keyboard. What it was waiting to tell is dropped, the
    /// user has seen it, and what it told of is forgotten, so that the next
    /// output is news again.
    pub fn seen(&mut self) {
        self.told = false;
        self.printed = None;
    }

    /// Returns whether the tab is done at `now`: it is asked to tell so, it
    /// printed something that was not seen, and has been quiet for
    /// [`QUIET`] since. Telling it once is all it does, until the next
    /// output.
    pub fn is_done(&mut self, now: Instant) -> bool {
        match (self.when_done, self.printed) {
            (true, Some(at)) if now.saturating_duration_since(at) >= QUIET => {
                self.printed = None;
                true
            }
            _ => false,
        }
    }

    /// When the tab is done if nothing more is printed, which is when to
    /// look at it again. `None` if it is not waiting to be done.
    pub fn due(&self) -> Option<Instant> {
        self.printed
            .filter(|_| self.when_done)
            .map(|printed| printed + QUIET)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A moment `millis` after `start`.
    fn at(start: Instant, millis: u64) -> Instant {
        start + Duration::from_millis(millis)
    }

    fn watching(on_activity: bool, when_done: bool) -> Watch {
        let mut watch = Watch::default();
        if on_activity {
            watch.toggle_on_activity();
        }
        if when_done {
            watch.toggle_when_done();
        }
        watch
    }

    #[test]
    fn a_tab_tells_of_nothing_unless_asked() {
        let (start, mut watch) = (Instant::now(), Watch::default());
        assert!(!watch.output(start, false));
        assert!(!watch.is_done(at(start, 60_000)));
        assert_eq!(watch.due(), None);
    }

    #[test]
    fn each_switch_turns_on_and_off_and_says_which_it_is() {
        let mut watch = Watch::default();
        assert!(watch.toggle_on_activity());
        assert!(watch.on_activity() && !watch.when_done());
        assert!(watch.toggle_when_done());
        assert!(watch.on_activity() && watch.when_done());
        assert!(!watch.toggle_on_activity());
        assert!(!watch.on_activity() && watch.when_done());
        assert!(!watch.toggle_when_done());
        assert_eq!(watch, Watch::default());
    }

    #[test]
    fn output_that_is_not_seen_is_told_once_until_the_tab_has_been_seen() {
        let (start, mut watch) = (Instant::now(), watching(true, false));
        assert!(watch.output(start, false));
        assert!(!watch.output(at(start, 10), false));
        assert!(!watch.output(at(start, 20_000), false));
        watch.seen();
        assert!(watch.output(at(start, 30_000), false));
    }

    #[test]
    fn output_that_is_seen_is_not_told_and_has_the_tab_seen() {
        let (start, mut watch) = (Instant::now(), watching(true, false));
        assert!(watch.output(start, false));
        assert!(!watch.output(at(start, 1), true));
        // Seen, and so the next that is not is news again.
        assert!(watch.output(at(start, 2), false));
    }

    #[test]
    fn turning_activity_off_and_on_again_tells_of_the_next_output() {
        let (start, mut watch) = (Instant::now(), watching(true, false));
        assert!(watch.output(start, false));
        watch.toggle_on_activity();
        assert!(!watch.output(at(start, 1), false));
        watch.toggle_on_activity();
        assert!(watch.output(at(start, 2), false));
    }

    #[test]
    fn a_tab_is_done_once_it_has_been_quiet_for_five_seconds() {
        let (start, mut watch) = (Instant::now(), watching(false, true));
        assert!(!watch.output(start, false), "that is no activity");
        assert_eq!(watch.due(), Some(at(start, 5_000)));
        assert!(!watch.is_done(at(start, 4_999)));
        assert!(watch.is_done(at(start, 5_000)));
        // Once.
        assert!(!watch.is_done(at(start, 5_001)));
        assert_eq!(watch.due(), None);
    }

    #[test]
    fn more_output_puts_off_being_done() {
        let (start, mut watch) = (Instant::now(), watching(false, true));
        assert!(!watch.output(start, false));
        assert!(!watch.output(at(start, 4_000), false));
        assert_eq!(watch.due(), Some(at(start, 9_000)));
        assert!(!watch.is_done(at(start, 8_999)));
        assert!(watch.is_done(at(start, 9_000)));
    }

    #[test]
    fn a_tab_that_was_seen_before_it_was_quiet_is_not_done() {
        let (start, mut watch) = (Instant::now(), watching(false, true));
        assert!(!watch.output(start, false));
        watch.seen();
        assert_eq!(watch.due(), None);
        assert!(!watch.is_done(at(start, 6_000)));
        // Output that is seen is not waited on either.
        assert!(!watch.output(at(start, 7_000), true));
        assert!(!watch.is_done(at(start, 13_000)));
        assert_eq!(watch.due(), None);
    }

    #[test]
    fn turning_when_done_off_drops_what_it_waited_for() {
        let (start, mut watch) = (Instant::now(), watching(false, true));
        assert!(!watch.output(start, false));
        watch.toggle_when_done();
        assert_eq!(watch.due(), None);
        assert!(!watch.is_done(at(start, 6_000)));
    }

    #[test]
    fn both_switches_are_told_each_in_its_own_way() {
        let (start, mut watch) = (Instant::now(), watching(true, true));
        assert!(watch.output(start, false));
        assert!(!watch.output(at(start, 100), false));
        assert!(watch.is_done(at(start, 5_100)));
        // The activity has been told of, and is not again until seen.
        assert!(!watch.output(at(start, 6_000), false));
        assert!(watch.is_done(at(start, 11_000)));
    }
}
