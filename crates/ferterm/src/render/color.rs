//! Colours: the theme, and how the colour a cell asks for becomes red, green
//! and blue.

use ferterm_core::Color;

use super::sky::Sun;

/// An opaque colour: red, green, blue.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Rgb(pub u8, pub u8, pub u8);

impl Rgb {
    /// The colour `amount`/255 of the way from `self` to `other`: 0 gives
    /// `self`, 255 gives `other`.
    pub fn mix(self, other: Rgb, amount: u8) -> Rgb {
        let channel = |from: u8, to: u8| {
            let (from, to, amount) = (u32::from(from), u32::from(to), u32::from(amount));
            ((from * (255 - amount) + to * amount + 127) / 255) as u8
        };
        Rgb(
            channel(self.0, other.0),
            channel(self.1, other.1),
            channel(self.2, other.2),
        )
    }

    /// How different two colours are in brightness. Only meaningful compared
    /// with another result of this function.
    pub(super) fn contrast(self, other: Rgb) -> u32 {
        self.brightness().abs_diff(other.brightness())
    }

    /// Perceived brightness, weighting green most and blue least.
    fn brightness(self) -> u32 {
        299 * u32::from(self.0) + 587 * u32::from(self.1) + 114 * u32::from(self.2)
    }
}

/// The colours a user can choose.
///
/// Palette entries 16..=255 are not here because they are not a choice: they
/// always follow the standard xterm colour cube and grey ramp.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Theme {
    /// Text whose colour is `Color::Default`.
    pub foreground: Rgb,
    /// What lies behind text whose background is `Color::Default`.
    pub background: Rgb,
    /// The cursor itself. The character under a block cursor is recoloured
    /// to stay readable, so this needs no companion text colour.
    pub cursor: Rgb,
    /// Palette entries 0..=15: black, red, green, yellow, blue, magenta, cyan
    /// and white, then the bright variant of each in the same order.
    pub ansi: [Rgb; 16],
    /// What selected text is tinted with. The text keeps its own colours and
    /// what lies behind it is brought halfway to this one, so that text of
    /// any colour on any background stays readable while it is selected.
    pub selection: Rgb,
    /// What lies behind text that a search found. As under a block cursor,
    /// the character is recoloured to stay readable.
    pub search_match: Rgb,
    /// The same for the one match the search is at, which has to stand out
    /// among the others.
    pub current_match: Rgb,
    /// What lies behind a label that is put on something for the user to
    /// pick it by, with the label's characters in whichever of the plain
    /// colours is easier to read there. What is labelled is tinted with it,
    /// faintly, so this wants to be a colour of its own among the
    /// highlights.
    pub hint: Rgb,
    /// The strip along the top of the window: what lies behind its title and
    /// its buttons. A shade away from `background` makes it part of the
    /// terminal and still its own place.
    pub strip: Rgb,
    /// The title in the strip and the icons of its buttons. A button under
    /// the pointer is lightened toward this colour.
    pub strip_text: Rgb,
    /// What lies behind the close button while the pointer is on it. Its
    /// icon is white then, so this wants to be a strong colour.
    pub close_hover: Rgb,
    /// The lines that part things: the panes of a window from each other,
    /// and the tabs in its strip. They are there to be seen when looked for
    /// and not otherwise, so this wants to be near `background`.
    pub separator: Rgb,
    /// The line along the tab that is shown, which joins it to the
    /// terminal below it.
    pub tab_line: Rgb,
    /// What marks the one of several that the keyboard is in: the lines
    /// along the focused pane, and the active tab in the strip.
    pub accent: Rgb,
    /// The sun of a look that paints a sky behind its text, which is the
    /// background, with the strip a panel over it: see [`super::Sky`].
    /// `None` paints the background and the strip in their colours.
    pub sun: Option<Sun>,
}

impl Default for Theme {
    /// A dark theme: light grey text on near-black.
    fn default() -> Self {
        Theme {
            foreground: Rgb(0xCC, 0xCC, 0xCC),
            background: Rgb(0x0C, 0x0C, 0x0C),
            cursor: Rgb(0xFF, 0xFF, 0xFF),
            ansi: [
                Rgb(0x0C, 0x0C, 0x0C),
                Rgb(0xC5, 0x0F, 0x1F),
                Rgb(0x13, 0xA1, 0x0E),
                Rgb(0xC1, 0x9C, 0x00),
                Rgb(0x00, 0x37, 0xDA),
                Rgb(0x88, 0x17, 0x98),
                Rgb(0x3A, 0x96, 0xDD),
                Rgb(0xCC, 0xCC, 0xCC),
                Rgb(0x76, 0x76, 0x76),
                Rgb(0xE7, 0x48, 0x56),
                Rgb(0x16, 0xC6, 0x0C),
                Rgb(0xF9, 0xF1, 0xA5),
                Rgb(0x3B, 0x78, 0xFF),
                Rgb(0xB4, 0x00, 0x9E),
                Rgb(0x61, 0xD6, 0xD6),
                Rgb(0xF2, 0xF2, 0xF2),
            ],
            // On the default background this comes out a dark blue, on which
            // even the palette's dark red, blue and magenta can be read.
            selection: Rgb(0x2C, 0x54, 0xA4),
            search_match: Rgb(0xC1, 0x9C, 0x00),
            current_match: Rgb(0xFF, 0x9E, 0x3B),
            hint: Rgb(0xE8, 0x79, 0xC5),
            strip: Rgb(0x1A, 0x1A, 0x1A),
            strip_text: Rgb(0xA6, 0xA6, 0xA6),
            // The red Windows gives its own close button.
            close_hover: Rgb(0xC4, 0x2B, 0x1C),
            separator: Rgb(0x3A, 0x3A, 0x3A),
            // The background, 111/255 of the way to the text, as a scheme's
            // window has it worked out.
            tab_line: Rgb(0x60, 0x60, 0x60),
            accent: Rgb(0x4C, 0x9A, 0xE8),
            sun: None,
        }
    }
}

impl Theme {
    /// The colour meant by a cell's `fg` field.
    pub(super) fn resolve_fg(&self, color: Color) -> Rgb {
        self.resolve(color, self.foreground)
    }

    /// The colour meant by a cell's `bg` field.
    pub(super) fn resolve_bg(&self, color: Color) -> Rgb {
        self.resolve(color, self.background)
    }

    fn resolve(&self, color: Color, default: Rgb) -> Rgb {
        match color {
            Color::Default => default,
            Color::Indexed(index @ 0..=15) => self.ansi[usize::from(index)],
            Color::Indexed(index @ 16..=231) => {
                // A 6x6x6 cube with red as the most significant digit.
                let digits = index - 16;
                let level = |digit: u8| if digit == 0 { 0 } else { 55 + 40 * digit };
                Rgb(level(digits / 36), level(digits / 6 % 6), level(digits % 6))
            }
            Color::Indexed(index) => {
                // 24 greys that stop short of black and white, which the cube has.
                let level = 8 + 10 * (index - 232);
                Rgb(level, level, level)
            }
            Color::Rgb(red, green, blue) => Rgb(red, green, blue),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_depends_on_the_field_it_is_in() {
        let theme = Theme::default();
        assert_eq!(theme.resolve_fg(Color::Default), theme.foreground);
        assert_eq!(theme.resolve_bg(Color::Default), theme.background);
        assert_ne!(theme.foreground, theme.background);
    }

    #[test]
    fn the_highlights_can_be_told_from_the_background_and_from_each_other() {
        let theme = Theme::default();
        let colors = [
            theme.background,
            theme.selection,
            theme.search_match,
            theme.current_match,
            theme.hint,
        ];
        for (index, color) in colors.iter().enumerate() {
            assert!(!colors[index + 1..].contains(color), "{color:?} twice");
        }
    }

    #[test]
    fn the_strip_is_a_shade_from_the_background_and_its_text_stands_out_on_it() {
        let theme = Theme::default();
        let shade = theme.strip.contrast(theme.background);
        let text = theme.foreground.contrast(theme.background);
        assert!(shade > 0, "the strip cannot be told from the background");
        assert!(shade * 8 < text, "the strip is a bar of its own");
        // What is drawn on the strip is at least half as clear as the
        // terminal's text, and so is the white icon on the close button.
        assert!(theme.strip_text.contrast(theme.strip) * 2 > text);
        assert!(Rgb(255, 255, 255).contrast(theme.close_hover) * 2 > text);
    }

    #[test]
    fn a_separator_is_faint_and_the_accent_is_not_wherever_they_are_drawn() {
        let theme = Theme::default();
        let text = theme.foreground.contrast(theme.background);
        // Both are drawn on the terminal's background and on the strip.
        for ground in [theme.background, theme.strip] {
            let line = theme.separator.contrast(ground);
            let mark = theme.accent.contrast(ground);
            assert!(line > 0, "a separator cannot be seen on {ground:?}");
            assert!(line * 3 < text, "a separator is as loud as text");
            assert!(mark > 2 * line, "the accent is as faint as a separator");
            assert!(mark * 2 > text, "the accent is faint on {ground:?}");
        }
    }

    #[test]
    fn the_first_sixteen_entries_come_from_the_theme() {
        let mut theme = Theme::default();
        for (index, entry) in theme.ansi.iter_mut().enumerate() {
            *entry = Rgb(index as u8, 100, 200);
        }
        for index in 0..16u8 {
            let expected = Rgb(index, 100, 200);
            assert_eq!(theme.resolve_fg(Color::Indexed(index)), expected);
            assert_eq!(theme.resolve_bg(Color::Indexed(index)), expected);
        }
    }

    #[test]
    fn the_colour_cube_follows_xterm() {
        let theme = Theme::default();
        let cube = |index| theme.resolve_fg(Color::Indexed(index));
        assert_eq!(cube(16), Rgb(0, 0, 0));
        assert_eq!(cube(17), Rgb(0, 0, 95));
        assert_eq!(cube(21), Rgb(0, 0, 255));
        assert_eq!(cube(22), Rgb(0, 95, 0));
        assert_eq!(cube(52), Rgb(95, 0, 0));
        assert_eq!(cube(67), Rgb(95, 135, 175));
        assert_eq!(cube(196), Rgb(255, 0, 0));
        assert_eq!(cube(208), Rgb(255, 135, 0));
        assert_eq!(cube(231), Rgb(255, 255, 255));
    }

    #[test]
    fn the_grey_ramp_follows_xterm() {
        let theme = Theme::default();
        let grey = |index| theme.resolve_bg(Color::Indexed(index));
        assert_eq!(grey(232), Rgb(8, 8, 8));
        assert_eq!(grey(233), Rgb(18, 18, 18));
        assert_eq!(grey(244), Rgb(128, 128, 128));
        assert_eq!(grey(255), Rgb(238, 238, 238));
    }

    #[test]
    fn direct_colours_pass_through() {
        let theme = Theme::default();
        assert_eq!(theme.resolve_fg(Color::Rgb(1, 2, 3)), Rgb(1, 2, 3));
        assert_eq!(theme.resolve_bg(Color::Rgb(255, 0, 128)), Rgb(255, 0, 128));
    }

    #[test]
    fn mix_reaches_both_ends_and_rounds_between() {
        let (from, to) = (Rgb(0, 100, 255), Rgb(255, 200, 0));
        assert_eq!(from.mix(to, 0), from);
        assert_eq!(from.mix(to, 255), to);
        assert_eq!(from.mix(to, 128), Rgb(128, 150, 127));
    }

    #[test]
    fn contrast_ranks_brightness_differences() {
        let (black, grey, white) = (Rgb(0, 0, 0), Rgb(128, 128, 128), Rgb(255, 255, 255));
        assert_eq!(black.contrast(black), 0);
        assert_eq!(black.contrast(white), white.contrast(black));
        assert!(black.contrast(white) > grey.contrast(white));
        // Pure green is brighter than pure blue.
        assert!(Rgb(0, 255, 0).contrast(black) > Rgb(0, 0, 255).contrast(black));
    }
}
