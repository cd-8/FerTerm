//! When the cursor is shown and when it is hidden, if it blinks, and how the
//! window decides what to draw of the cursor of a shell.
//!
//! A blinking cursor is the one thing in a terminal that changes with
//! nothing happening, and so the one thing that could keep an idle program
//! awake. Two rules keep it asleep:
//!
//! - The cursor blinks only while the user is at the keyboard: the window
//!   has it, and a key was pressed or something printed less than [`IDLE`]
//!   ago. After that it stays shown, and the program has nothing to wake up
//!   for until the next key press or output, which start it again.
//! - Each change is a time to wake up at, asked for once ([`Blink::next_change`])
//!   and not a timer that runs: there is none while the cursor does not
//!   blink.
//!
//! The model holds no clock: every question is given the moment it is asked
//! at.

use std::time::{Duration, Instant};

use ferterm_core::{Cursor, CursorShape};

use super::frame::CursorLook;
use crate::config::CursorStyle;

/// How long the cursor is shown, and then hidden, in a cycle: about twice a
/// second all told, as it is in the terminals that blink theirs.
pub const HALF: Duration = Duration::from_millis(530);

/// How long a cursor goes on blinking after the last key press or output,
/// which also sets it blinking again.
pub const IDLE: Duration = Duration::from_secs(10);

/// The phase of a blinking cursor.
///
/// It starts shown, at the moment of a key press or of output, so that the
/// cursor is never hidden under the user's fingers.
#[derive(Clone, Copy, Debug)]
pub struct Blink {
    /// When the cycle began: the last key press or output, or the window
    /// getting the keyboard.
    since: Instant,
}

impl Blink {
    /// A cycle that begins at `now`.
    pub fn new(now: Instant) -> Blink {
        Blink { since: now }
    }

    /// Starts the cycle again at `now`, with the cursor shown.
    pub fn touch(&mut self, now: Instant) {
        self.since = now;
    }

    /// Whether the cursor is shown at `now`: in the first half of a cycle,
    /// and always once the cycles have gone on for [`IDLE`].
    pub fn is_lit(&self, now: Instant) -> bool {
        let elapsed = now.saturating_duration_since(self.since);
        elapsed >= IDLE || (elapsed.as_millis() / HALF.as_millis()).is_multiple_of(2)
    }

    /// When the cursor next changes from shown to hidden or back, after
    /// `now`. `None` once it has stopped blinking, which is for good until
    /// [`Blink::touch`].
    ///
    /// The last change is the one at the end of [`IDLE`], from whichever the
    /// cursor was in to shown.
    pub fn next_change(&self, now: Instant) -> Option<Instant> {
        let elapsed = now.saturating_duration_since(self.since);
        if elapsed >= IDLE {
            return None;
        }
        let halves = u32::try_from(elapsed.as_millis() / HALF.as_millis()).ok()?;
        let change = self.since + HALF * (halves + 1);
        Some(change.min(self.since + IDLE))
    }
}

/// How the cursor of a shell is drawn, given what the user set for it in
/// `style`, what the program in the pane asks for in `cursor`, and whether
/// the blink has the cursor `lit` or not.
///
/// A program that asks for a look of its own has it, until it asks for the
/// default again, and the user's settings are not looked at. The terminal
/// cannot tell a program that asks for a blinking block from one that asks
/// for nothing, since that is what a terminal starts with and what the
/// request for the default means. So that is taken as asking for nothing,
/// and a program that wants it gets what the user set. Any other look is
/// asked for: a steady block as much as a bar or an underline.
pub fn cursor_look(style: CursorStyle, cursor: &Cursor, lit: bool) -> CursorLook {
    let asked = cursor.shape != CursorShape::Block || !cursor.blinking;
    let (shape, blinking) = if asked {
        (None, cursor.blinking)
    } else {
        (Some(style.shape), style.blink)
    };
    CursorLook {
        shape,
        hidden: blinking && !lit,
    }
}

/// Whether the cursor of a shell blinks, which is what decides whether
/// there is a time to wake up at for it, as [`cursor_look`] has it.
pub fn is_blinking(style: CursorStyle, cursor: &Cursor) -> bool {
    let asked = cursor.shape != CursorShape::Block || !cursor.blinking;
    cursor.visible && if asked { cursor.blinking } else { style.blink }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A moment `millis` after `start`.
    fn at(start: Instant, millis: u64) -> Instant {
        start + Duration::from_millis(millis)
    }

    #[test]
    fn the_cursor_is_shown_for_half_a_second_and_then_hidden_for_as_long() {
        let start = Instant::now();
        let blink = Blink::new(start);
        assert!(blink.is_lit(start));
        assert!(blink.is_lit(at(start, 529)));
        assert!(!blink.is_lit(at(start, 530)));
        assert!(!blink.is_lit(at(start, 1059)));
        assert!(blink.is_lit(at(start, 1060)));
        assert!(!blink.is_lit(at(start, 1590)));
    }

    #[test]
    fn a_key_press_or_output_has_the_cursor_shown_and_the_cycle_start_again() {
        let start = Instant::now();
        let mut blink = Blink::new(start);
        assert!(!blink.is_lit(at(start, 600)));
        blink.touch(at(start, 600));
        assert!(blink.is_lit(at(start, 600)));
        assert!(blink.is_lit(at(start, 1129)));
        assert!(!blink.is_lit(at(start, 1130)));
    }

    #[test]
    fn a_moment_before_the_cycle_is_the_start_of_it() {
        let start = Instant::now();
        let blink = Blink::new(at(start, 100));
        assert!(blink.is_lit(start));
        assert_eq!(blink.next_change(start), Some(at(start, 630)));
    }

    #[test]
    fn the_cursor_stays_shown_once_it_has_blinked_for_the_idle_time() {
        let start = Instant::now();
        let blink = Blink::new(start);
        // The half that began at 9 010 is a hidden one.
        assert!(!blink.is_lit(at(start, 9_100)));
        assert!(!blink.is_lit(at(start, 9_539)));
        assert!(blink.is_lit(at(start, 10_000)));
        for millis in [10_530, 11_000, 12_000, 60_000] {
            assert!(blink.is_lit(at(start, millis)), "{millis}");
        }
    }

    #[test]
    fn the_next_change_is_the_end_of_the_half_the_cursor_is_in() {
        let start = Instant::now();
        let blink = Blink::new(start);
        assert_eq!(blink.next_change(start), Some(at(start, 530)));
        assert_eq!(blink.next_change(at(start, 529)), Some(at(start, 530)));
        assert_eq!(blink.next_change(at(start, 530)), Some(at(start, 1060)));
        assert_eq!(blink.next_change(at(start, 1100)), Some(at(start, 1590)));
    }

    #[test]
    fn the_last_change_is_the_end_of_the_idle_time_and_then_there_is_none() {
        let start = Instant::now();
        let blink = Blink::new(start);
        // The halves end at 9 540 and 10 070, and 10 000 comes first.
        assert_eq!(blink.next_change(at(start, 9_600)), Some(at(start, 10_000)));
        assert_eq!(blink.next_change(at(start, 9_999)), Some(at(start, 10_000)));
        assert_eq!(blink.next_change(at(start, 10_000)), None);
        assert_eq!(blink.next_change(at(start, 100_000)), None);
        // A touch gives it a wake-up again.
        let mut blink = blink;
        blink.touch(at(start, 100_000));
        assert_eq!(
            blink.next_change(at(start, 100_000)),
            Some(at(start, 100_530))
        );
    }

    fn cursor(shape: CursorShape, blinking: bool) -> Cursor {
        Cursor {
            col: 0,
            row: 0,
            visible: true,
            shape,
            blinking,
        }
    }

    const BEAM: CursorStyle = CursorStyle {
        shape: CursorShape::Bar,
        blink: true,
    };
    const STEADY: CursorStyle = CursorStyle {
        shape: CursorShape::Block,
        blink: false,
    };

    #[test]
    fn a_program_that_asks_for_nothing_has_what_the_user_set() {
        let default = cursor(CursorShape::Block, true);
        let look = cursor_look(BEAM, &default, true);
        assert_eq!(look.shape, Some(CursorShape::Bar));
        assert!(!look.hidden);
        assert!(cursor_look(BEAM, &default, false).hidden);
        // Not blinking is the user's too.
        let look = cursor_look(STEADY, &default, false);
        assert_eq!(look.shape, Some(CursorShape::Block));
        assert!(!look.hidden);
    }

    #[test]
    fn a_program_that_asks_for_a_look_has_it_in_place_of_what_the_user_set() {
        // A steady underline, as an editor asks for it in a mode.
        let asked = cursor(CursorShape::Underline, false);
        for lit in [true, false] {
            let look = cursor_look(BEAM, &asked, lit);
            assert_eq!(
                look,
                CursorLook {
                    shape: None,
                    hidden: false
                }
            );
        }
        // A blinking bar blinks though the user set a steady cursor.
        let asked = cursor(CursorShape::Bar, true);
        assert!(!cursor_look(STEADY, &asked, true).hidden);
        assert!(cursor_look(STEADY, &asked, false).hidden);
        assert_eq!(cursor_look(STEADY, &asked, false).shape, None);
        // A steady block is the program saying that it should not blink.
        let asked = cursor(CursorShape::Block, false);
        assert!(!cursor_look(BEAM, &asked, false).hidden);
        assert_eq!(cursor_look(BEAM, &asked, false).shape, None);
    }

    #[test]
    fn a_cursor_blinks_as_the_program_or_else_the_user_has_it() {
        assert!(is_blinking(BEAM, &cursor(CursorShape::Block, true)));
        assert!(!is_blinking(STEADY, &cursor(CursorShape::Block, true)));
        assert!(!is_blinking(BEAM, &cursor(CursorShape::Bar, false)));
        assert!(is_blinking(STEADY, &cursor(CursorShape::Underline, true)));
        // A cursor that is not there does not blink.
        let hidden = Cursor {
            visible: false,
            ..cursor(CursorShape::Block, true)
        };
        assert!(!is_blinking(BEAM, &hidden));
    }
}
