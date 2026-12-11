//! How the turns of a wheel become steps.
//!
//! A wheel with notches turns a whole one at a time, but a touchpad turns
//! it by a few pixels at a time, many times over for one stroke of a finger.
//! A [`Wheel`] adds the turns up and gives out the steps that they make, and
//! keeps what is left over for the next turn.

/// The turns of a wheel that have not made a step yet.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Wheel {
    /// In notches, positive for a turn away from the user, which is up. It is
    /// always less than a step.
    carried: f64,
}

impl Wheel {
    /// Adds a turn of `notches`, positive away from the user and negative
    /// toward the user, and returns how many whole steps there are now, of
    /// which `per_notch` make a notch, with the same sign. What is left of a
    /// step is kept for the next turn, and so is not lost.
    ///
    /// A turn the other way than what is kept takes that away: the stroke
    /// that went one way is over.
    pub fn turn(&mut self, notches: f64, per_notch: u32) -> i32 {
        // A wheel that reports nothing that is a number turns nothing.
        if !notches.is_finite() || per_notch == 0 {
            return 0;
        }
        if self.carried * notches < 0.0 {
            self.carried = 0.0;
        }
        self.carried += notches;
        let per_notch = f64::from(per_notch);
        // As many steps as fit, within what a step count can hold.
        let steps = (self.carried * per_notch)
            .trunc()
            .clamp(f64::from(i32::MIN), f64::from(i32::MAX));
        // What a huge turn made beyond that is not kept.
        let step = 1.0 / per_notch;
        self.carried = (self.carried - steps / per_notch).clamp(-step, step);
        steps as i32
    }

    /// Forgets what was kept, as when the wheel goes to turn something else.
    pub fn reset(&mut self) {
        self.carried = 0.0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_notch_makes_the_steps_that_are_asked_for() {
        let mut wheel = Wheel::default();
        assert_eq!(wheel.turn(1.0, 3), 3);
        assert_eq!(wheel.turn(-1.0, 3), -3);
        assert_eq!(wheel.turn(2.0, 1), 2);
        assert_eq!(wheel.turn(-1.0, 24), -24);
    }

    #[test]
    fn a_part_of_a_notch_is_kept_until_the_parts_make_a_step() {
        let mut wheel = Wheel::default();
        // A quarter of a notch is half a step, where a notch is two.
        assert_eq!(wheel.turn(0.25, 2), 0);
        assert_eq!(wheel.turn(0.25, 2), 1);
        assert_eq!(wheel.turn(0.25, 2), 0);
        assert_eq!(wheel.turn(0.25, 2), 1);
        // Three quarters are a step and a half, of which the half is kept.
        assert_eq!(wheel.turn(0.75, 2), 1);
        assert_eq!(wheel.turn(0.25, 2), 1);
    }

    #[test]
    fn many_small_turns_make_as_many_steps_as_one_big_one() {
        let mut wheel = Wheel::default();
        let steps: i32 = (0..100).map(|_| wheel.turn(0.05, 3)).sum();
        // Five notches, to within a part that was not enough yet.
        assert!((14..=15).contains(&steps), "{steps}");
        let mut at_once = Wheel::default();
        assert_eq!(at_once.turn(5.0, 3), 15);
    }

    #[test]
    fn a_turn_the_other_way_drops_what_was_kept() {
        let mut wheel = Wheel::default();
        assert_eq!(wheel.turn(0.25, 2), 0);
        // Not a quarter less: the stroke up is over.
        assert_eq!(wheel.turn(-0.25, 2), 0);
        assert_eq!(wheel.turn(-0.25, 2), -1);
    }

    #[test]
    fn what_was_kept_can_be_forgotten() {
        let mut wheel = Wheel::default();
        assert_eq!(wheel.turn(0.25, 2), 0);
        wheel.reset();
        assert_eq!(wheel.turn(0.25, 2), 0);
        assert_eq!(wheel.turn(0.25, 2), 1);
    }

    #[test]
    fn a_turn_that_is_not_a_number_or_steps_that_are_none_make_nothing() {
        let mut wheel = Wheel::default();
        assert_eq!(wheel.turn(f64::NAN, 3), 0);
        assert_eq!(wheel.turn(f64::INFINITY, 3), 0);
        assert_eq!(wheel.turn(1.0, 0), 0);
        assert_eq!(wheel, Wheel::default());
    }

    #[test]
    fn a_huge_turn_makes_the_most_steps_that_can_be_counted() {
        let mut wheel = Wheel::default();
        assert_eq!(wheel.turn(1e300, 3), i32::MAX);
        assert_eq!(Wheel::default().turn(-1e300, 3), i32::MIN);
    }
}
