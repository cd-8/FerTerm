//! The colours of the tabs and of the buttons beside them, all worked out
//! from the theme.
//!
//! There is no colour of the strip that a user sets besides those of the
//! theme: the dimmed text of the tabs that are not shown and the rest follow
//! from the theme's foreground and background, so that they fit any scheme.
//! [`Colors::of`] is the one place that says how.

use super::Look;
use crate::render::{Rgb, Theme};

/// How far from the background to the foreground, out of 255, the text of a
/// tab that is not shown is. It is the share that gives the Tabby
/// terminal's `#7a7a7a` for a foreground of `#cacaca` on a background of
/// `#171717`, the colour it shows those tabs in by default.
const DIMMED_TEXT: u8 = 141;

/// How far, out of 255, the number of a tab is from the colour behind it to
/// that of its title: 40%.
const NUMBER: u8 = 102;

/// How far from the colour of the strip to the foreground the bar is that
/// shows a tab has had activity: 20%.
const ACTIVITY: u8 = 51;

/// How far from the terminal's background to its colour the background of
/// the tab that is shown is, where the tab has a colour: 20%.
const TINT: u8 = 51;

/// How far from the colour of the strip to the colour of the text of the
/// strip the icon of a button after the tabs is: 75%.
const ICON: u8 = 191;

/// How far toward black what lies behind a button after the tabs, or the
/// button that closes a tab, goes while the pointer is on it and while it
/// holds it down: 12.5% and 25%.
const DARKER_HOVER: u8 = 32;
const DARKER_PRESSED: u8 = 64;

/// The colours the strip draws its tabs and their buttons in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Colors {
    /// What lies behind everything, and so behind the tabs that are not
    /// shown.
    pub bar: Rgb,
    /// The title of the tab that is shown.
    pub text: Rgb,
    /// The title of a tab that is not shown.
    pub dimmed_text: Rgb,
    /// The line along the top of the tab that is shown: the theme's.
    pub indicator: Rgb,
    /// What lies behind the tab that is shown, which has no colour of its
    /// own: that of the terminal below it.
    pub background: Rgb,
    /// The bar that shows a tab has had activity.
    pub activity: Rgb,
    /// The bar that shows how far along a task of a tab is.
    pub progress: Rgb,
    /// The icons of the buttons after the tabs.
    pub icon: Rgb,
}

impl Colors {
    /// The colours that go with `theme`.
    pub fn of(theme: &Theme) -> Colors {
        let (foreground, background) = (theme.foreground, theme.background);
        Colors {
            bar: theme.strip,
            text: foreground,
            dimmed_text: background.mix(foreground, DIMMED_TEXT),
            indicator: theme.tab_line,
            background,
            activity: theme.strip.mix(foreground, ACTIVITY),
            progress: theme.ansi[4],
            icon: theme.strip.mix(theme.strip_text, ICON),
        }
    }

    /// What lies behind the tab that is shown, given the colour the user
    /// gave it, if any: the terminal's background with a fifth of that
    /// colour in it.
    pub fn tinted(&self, color: Option<Rgb>) -> Rgb {
        color.map_or(self.background, |color| self.background.mix(color, TINT))
    }

    /// The colour of the number of a tab whose title is `title`, on `behind`.
    pub fn number(&self, behind: Rgb, title: Rgb) -> Rgb {
        behind.mix(title, NUMBER)
    }
}

/// What lies behind a button after the tabs, or the button that closes a
/// tab, which is `behind` when the pointer is not on it: a little darker
/// while it is, and darker still while it is held down.
pub fn darker(behind: Rgb, look: Option<Look>) -> Rgb {
    match look {
        None => behind,
        Some(Look::Hover) => behind.mix(Rgb(0, 0, 0), DARKER_HOVER),
        Some(Look::Pressed) => behind.mix(Rgb(0, 0, 0), DARKER_PRESSED),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The colours of the Tabby terminal's default scheme: the foreground and
    /// the background of its terminal, and the strip behind its tabs.
    fn tabby() -> Theme {
        Theme {
            foreground: Rgb(0xca, 0xca, 0xca),
            background: Rgb(0x17, 0x17, 0x17),
            strip: Rgb(0x0d, 0x0d, 0x0d),
            strip_text: Rgb(0xca, 0xca, 0xca),
            tab_line: Rgb(0x65, 0x65, 0x65),
            ..Theme::default()
        }
    }

    #[test]
    fn the_default_scheme_gives_the_colours_the_tabby_terminal_shows() {
        let colors = Colors::of(&tabby());
        assert_eq!(colors.bar, Rgb(0x0d, 0x0d, 0x0d));
        assert_eq!(colors.text, Rgb(0xca, 0xca, 0xca));
        assert_eq!(colors.background, Rgb(0x17, 0x17, 0x17));
        assert_eq!(colors.dimmed_text, Rgb(0x7a, 0x7a, 0x7a));
        assert_eq!(colors.indicator, Rgb(0x65, 0x65, 0x65));
    }

    #[test]
    fn the_activity_is_a_fifth_of_the_foreground_over_the_strip() {
        // 0x0d is 13 and 0xca is 202: a fifth of the way from one to the
        // other is 51.
        assert_eq!(Colors::of(&tabby()).activity, Rgb(0x33, 0x33, 0x33));
    }

    #[test]
    fn the_progress_is_the_blue_of_the_scheme() {
        let mut theme = tabby();
        theme.ansi[4] = Rgb(1, 2, 3);
        assert_eq!(Colors::of(&theme).progress, Rgb(1, 2, 3));
    }

    #[test]
    fn the_line_along_the_tab_is_the_themes() {
        let mut theme = tabby();
        theme.tab_line = Rgb(4, 5, 6);
        assert_eq!(Colors::of(&theme).indicator, Rgb(4, 5, 6));
    }

    #[test]
    fn the_icons_are_three_quarters_of_the_way_from_the_strip_to_its_text() {
        let mut theme = tabby();
        theme.strip = Rgb(0, 0, 0);
        theme.strip_text = Rgb(200, 100, 0);
        // Three quarters of 200 and 100, with rounding.
        assert_eq!(Colors::of(&theme).icon, Rgb(150, 75, 0));
    }

    #[test]
    fn the_dimmed_text_lies_between_the_background_and_the_foreground() {
        // Whatever the scheme: a light one, a dark one, one with no contrast.
        let schemes = [
            (Rgb(0x20, 0x20, 0x20), Rgb(0xee, 0xee, 0xee)),
            (Rgb(0xff, 0xff, 0xff), Rgb(0x10, 0x10, 0x10)),
            (Rgb(0x55, 0x66, 0x77), Rgb(0x55, 0x66, 0x77)),
            (Rgb(0, 0, 0), Rgb(255, 255, 255)),
        ];
        for (background, foreground) in schemes {
            let theme = Theme {
                background,
                foreground,
                ..tabby()
            };
            let colors = Colors::of(&theme);
            let between = |color: Rgb| {
                let channel =
                    |low: u8, high: u8, value: u8| (low.min(high)..=low.max(high)).contains(&value);
                channel(background.0, foreground.0, color.0)
                    && channel(background.1, foreground.1, color.1)
                    && channel(background.2, foreground.2, color.2)
            };
            assert!(between(colors.dimmed_text), "{background:?} {foreground:?}");
            // And the text of the tab that is shown is the foreground.
            assert_eq!(colors.text, foreground);
        }
    }

    #[test]
    fn a_tab_that_has_a_colour_is_shown_on_a_fifth_of_it_in_the_background() {
        let colors = Colors::of(&tabby());
        assert_eq!(colors.tinted(None), Rgb(0x17, 0x17, 0x17));
        // The blue of the Tabby terminal's colour menu, `#0275d8`: a fifth
        // of the way from 23, 23, 23 to 2, 117, 216.
        let blue = Rgb(0x02, 0x75, 0xd8);
        assert_eq!(colors.tinted(Some(blue)), Rgb(19, 42, 62));
        let black = Rgb(0, 0, 0);
        assert_eq!(colors.tinted(Some(black)), Rgb(18, 18, 18));
    }

    #[test]
    fn a_number_is_two_fifths_of_the_way_from_what_is_behind_it_to_its_title() {
        let colors = Colors::of(&tabby());
        let (behind, title) = (Rgb(0, 0, 0), Rgb(100, 200, 250));
        assert_eq!(colors.number(behind, title), Rgb(40, 80, 100));
    }

    #[test]
    fn a_button_is_darker_while_the_pointer_is_on_it_and_darker_still_held_down() {
        let behind = Rgb(0x0d, 0x0d, 0x0d);
        assert_eq!(darker(behind, None), behind);
        // An eighth toward black, and a quarter.
        assert_eq!(darker(behind, Some(Look::Hover)), Rgb(11, 11, 11));
        assert_eq!(darker(behind, Some(Look::Pressed)), Rgb(10, 10, 10));
        let light = Rgb(200, 200, 200);
        assert_eq!(darker(light, Some(Look::Hover)), Rgb(175, 175, 175));
        assert_eq!(darker(light, Some(Look::Pressed)), Rgb(150, 150, 150));
    }
}
