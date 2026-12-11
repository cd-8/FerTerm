//! How often the bell of a pane is told, and for how long a pane that is
//! told of it flashes.
//!
//! A program that rings the bell in a loop, or a shell that rings it at every
//! key that completes nothing, would otherwise flash the pane and beep
//! without end. So a pane is told of its bell at most once in [`MIN_GAP`],
//! and a ring that comes sooner is let go unheard, not saved up for later.
//!
//! The model holds no clock: every question is given the moment it is
//! asked at, so that what it says can be tested to the millisecond.

use std::time::{Duration, Instant};

use super::pane::PaneId;

/// The least time between two bells of a pane that are told. A ring that
/// comes sooner after the last that was told is let go.
pub const MIN_GAP: Duration = Duration::from_millis(200);

/// How long a pane that was told of its bell stays flashed: long enough to
/// be seen, and short enough that two flashes after one another are two.
pub const FLASH: Duration = Duration::from_millis(150);

/// When each pane that was told of its bell was told last, for as long as
/// that matters to the rate limit.
///
/// The flash is shorter than the gap, so what limits the rate also says
/// which panes are flashed.
#[derive(Debug, Default)]
pub struct Bells {
    /// At most one for each pane, and only for one that was told of its bell
    /// within [`MIN_GAP`] of the last ring that was asked about.
    told: Vec<(PaneId, Instant)>,
}

impl Bells {
    /// Says whether a ring of `pane`'s bell at `now` is to be told. If so,
    /// the pane is noted as told at `now`; if not, nothing changes, so a
    /// pane that rings every 150 ms is told at 0, 200 ms later or more, and
    /// so on: the rings that were let go do not push the next one back.
    pub fn ring(&mut self, pane: PaneId, now: Instant) -> bool {
        // What is older than the gap is of no interest any more, so the
        // list never holds more than the panes that rang lately.
        self.told
            .retain(|&(_, at)| now.saturating_duration_since(at) < MIN_GAP);
        if self.told.iter().any(|&(told, _)| told == pane) {
            return false;
        }
        self.told.push((pane, now));
        true
    }

    /// Whether `pane` is flashed at `now`: it was told of its bell less than
    /// [`FLASH`] ago.
    pub fn is_flashing(&self, pane: PaneId, now: Instant) -> bool {
        self.told
            .iter()
            .any(|&(told, at)| told == pane && now.saturating_duration_since(at) < FLASH)
    }

    /// When the first pane that is flashed at `now` stops being flashed.
    /// `None` if none is.
    pub fn flash_ends(&self, now: Instant) -> Option<Instant> {
        let ends = self.told.iter().map(|&(_, at)| at + FLASH);
        ends.filter(|&end| now < end).min()
    }

    /// Lets go of `pane`, which is closed.
    pub fn forget(&mut self, pane: PaneId) {
        self.told.retain(|&(told, _)| told != pane);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ONE: PaneId = PaneId(1);
    const TWO: PaneId = PaneId(2);

    /// A moment `millis` after the start of the test.
    fn at(start: Instant, millis: u64) -> Instant {
        start + Duration::from_millis(millis)
    }

    #[test]
    fn the_first_ring_of_a_pane_is_told_and_the_next_is_let_go_within_the_gap() {
        let (start, mut bells) = (Instant::now(), Bells::default());
        assert!(bells.ring(ONE, start));
        assert!(!bells.ring(ONE, start));
        assert!(!bells.ring(ONE, at(start, 1)));
        assert!(!bells.ring(ONE, at(start, 199)));
        assert!(bells.ring(ONE, at(start, 200)));
    }

    #[test]
    fn a_ring_that_is_let_go_does_not_push_the_next_back() {
        let (start, mut bells) = (Instant::now(), Bells::default());
        // A bell every 150 ms is told every other time, not once.
        let told: Vec<bool> = (0..6)
            .map(|n| bells.ring(ONE, at(start, n * 150)))
            .collect();
        assert_eq!(told, [true, false, true, false, true, false]);
    }

    #[test]
    fn every_pane_has_a_gap_of_its_own() {
        let (start, mut bells) = (Instant::now(), Bells::default());
        assert!(bells.ring(ONE, start));
        assert!(bells.ring(TWO, at(start, 10)));
        assert!(!bells.ring(ONE, at(start, 20)));
        assert!(!bells.ring(TWO, at(start, 30)));
        assert!(bells.ring(ONE, at(start, 200)));
        assert!(!bells.ring(TWO, at(start, 205)));
        assert!(bells.ring(TWO, at(start, 210)));
    }

    #[test]
    fn a_pane_that_was_told_is_flashed_for_a_little_while() {
        let (start, mut bells) = (Instant::now(), Bells::default());
        assert!(!bells.is_flashing(ONE, start));
        assert!(bells.ring(ONE, start));
        assert!(bells.is_flashing(ONE, start));
        assert!(bells.is_flashing(ONE, at(start, 149)));
        assert!(!bells.is_flashing(ONE, at(start, 150)));
        assert!(!bells.is_flashing(TWO, start));
        // Though it is still within the gap.
        assert!(!bells.ring(ONE, at(start, 150)));
    }

    #[test]
    fn a_ring_that_is_let_go_does_not_flash() {
        let (start, mut bells) = (Instant::now(), Bells::default());
        assert!(bells.ring(ONE, start));
        assert!(!bells.ring(ONE, at(start, 120)));
        assert!(!bells.is_flashing(ONE, at(start, 160)));
    }

    #[test]
    fn the_flash_ends_when_the_first_of_the_panes_flashed_stops() {
        let (start, mut bells) = (Instant::now(), Bells::default());
        assert_eq!(bells.flash_ends(start), None);
        assert!(bells.ring(TWO, at(start, 50)));
        assert!(bells.ring(ONE, at(start, 100)));
        assert_eq!(bells.flash_ends(start), Some(at(start, 200)));
        assert_eq!(bells.flash_ends(at(start, 199)), Some(at(start, 200)));
        // Only a pane that is flashed then counts.
        assert_eq!(bells.flash_ends(at(start, 200)), Some(at(start, 250)));
        assert_eq!(bells.flash_ends(at(start, 250)), None);
    }

    #[test]
    fn a_pane_that_is_closed_is_let_go_of() {
        let (start, mut bells) = (Instant::now(), Bells::default());
        assert!(bells.ring(ONE, start));
        bells.forget(ONE);
        assert!(!bells.is_flashing(ONE, start));
        assert_eq!(bells.flash_ends(start), None);
        assert!(bells.ring(ONE, at(start, 1)));
    }

    #[test]
    fn what_is_old_is_dropped_and_no_pane_is_held_twice() {
        let (start, mut bells) = (Instant::now(), Bells::default());
        for number in 0..50u64 {
            let pane = PaneId(u32::try_from(number % 5).unwrap());
            let _ = bells.ring(pane, at(start, number * 300));
        }
        assert!(bells.told.len() <= 1);
        let _ = bells.ring(ONE, at(start, 20_000));
        let _ = bells.ring(TWO, at(start, 20_010));
        assert_eq!(bells.told.len(), 2);
    }
}
