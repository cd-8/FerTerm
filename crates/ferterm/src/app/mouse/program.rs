//! Whether the mouse is the program's or FerTerm's.
//!
//! A program such as vim, htop, tmux or mc asks to be told of the mouse, and
//! then it is, and the terminal does not select with it. Shift takes the
//! mouse back, as it does in xterm, so that text can still be selected
//! from such a program.

use ferterm_core::{Mods, MouseButton, MouseReporting};

/// What a turn of the wheel is taken for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WheelUse {
    /// A report of the wheel to the program, which asked to be told.
    Report,
    /// The up and down arrow keys, to a program on the alternate screen
    /// that has no scrollback to scroll.
    Arrows,
    /// A scroll of the scrollback.
    Scrollback,
}

/// Whether a press belongs to the program: it asked to be told of the mouse,
/// and Shift is not held.
pub fn owns(reporting: MouseReporting, mods: Mods) -> bool {
    reporting != MouseReporting::Off && !mods.contains(Mods::SHIFT)
}

/// What a turn of the wheel is, for a program that asked for `reporting` and
/// whose terminal is on the alternate screen or not, with `mods` held.
///
/// A program that asked for the mouse is told of the wheel, unless it asked
/// for nothing more than presses, or Shift is held, which takes the mouse
/// back. What is not told goes to a program on the alternate screen as arrow
/// keys, if it did not turn that off with `alternate_scroll`, and otherwise
/// scrolls the scrollback.
pub fn wheel_use(
    reporting: MouseReporting,
    mods: Mods,
    alternate_screen: bool,
    alternate_scroll: bool,
) -> WheelUse {
    if owns(reporting, mods) && reporting >= MouseReporting::Clicks {
        WheelUse::Report
    } else if alternate_screen && alternate_scroll {
        WheelUse::Arrows
    } else {
        WheelUse::Scrollback
    }
}

/// Whether a program that asked for `reporting` is told that the pointer
/// came to another cell, with the button `held` down or with none.
pub fn reports_motion(reporting: MouseReporting, held: Option<MouseButton>) -> bool {
    match held {
        Some(_) => reporting >= MouseReporting::Drags,
        None => reporting == MouseReporting::Motion,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use MouseReporting::{Clicks, Drags, Motion, Off, Presses};

    const NONE: Mods = Mods::empty();

    #[test]
    fn a_program_that_asked_for_the_mouse_has_it_unless_shift_is_held() {
        for reporting in [Presses, Clicks, Drags, Motion] {
            assert!(owns(reporting, NONE), "{reporting:?}");
            assert!(owns(reporting, Mods::CTRL | Mods::ALT), "{reporting:?}");
            assert!(!owns(reporting, Mods::SHIFT), "{reporting:?}");
            assert!(!owns(reporting, Mods::SHIFT | Mods::CTRL), "{reporting:?}");
        }
    }

    #[test]
    fn a_program_that_asked_for_nothing_has_no_mouse() {
        assert!(!owns(Off, NONE));
        assert!(!owns(Off, Mods::SHIFT));
    }

    #[test]
    fn the_wheel_is_told_to_a_program_that_asked_for_clicks_or_more() {
        for reporting in [Clicks, Drags, Motion] {
            for (alternate, scroll) in [(false, true), (true, true), (true, false)] {
                assert_eq!(
                    wheel_use(reporting, NONE, alternate, scroll),
                    WheelUse::Report,
                    "{reporting:?} on the alternate screen {alternate} with {scroll}"
                );
            }
        }
    }

    #[test]
    fn the_wheel_is_arrows_on_the_alternate_screen_for_a_program_that_asked_for_nothing() {
        assert_eq!(wheel_use(Off, NONE, true, true), WheelUse::Arrows);
        // Unless it turned that off.
        assert_eq!(wheel_use(Off, NONE, true, false), WheelUse::Scrollback);
        // Nothing is on the alternate screen to be sent arrows on the
        // main one.
        assert_eq!(wheel_use(Off, NONE, false, true), WheelUse::Scrollback);
    }

    #[test]
    fn a_program_that_asked_for_presses_only_is_not_told_of_the_wheel() {
        assert_eq!(wheel_use(Presses, NONE, true, true), WheelUse::Arrows);
        assert_eq!(wheel_use(Presses, NONE, false, true), WheelUse::Scrollback);
    }

    #[test]
    fn shift_takes_the_wheel_back_from_a_program_that_asked_for_the_mouse() {
        assert_eq!(wheel_use(Motion, Mods::SHIFT, true, true), WheelUse::Arrows);
        assert_eq!(
            wheel_use(Motion, Mods::SHIFT, false, true),
            WheelUse::Scrollback
        );
    }

    #[test]
    fn motion_is_told_as_far_as_the_program_asked_for_it() {
        let held = Some(MouseButton::Left);
        for (reporting, with_a_button, with_none) in [
            (Off, false, false),
            (Presses, false, false),
            (Clicks, false, false),
            (Drags, true, false),
            (Motion, true, true),
        ] {
            assert_eq!(
                reports_motion(reporting, held),
                with_a_button,
                "{reporting:?}"
            );
            assert_eq!(reports_motion(reporting, None), with_none, "{reporting:?}");
        }
    }
}
