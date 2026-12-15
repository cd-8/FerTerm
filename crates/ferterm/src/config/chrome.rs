//! What the window around the terminal is coloured with, worked out from
//! the colours of the terminal as Tabby works it out.
//!
//! Tabby has no colours of its own for its tab bar, its lists or its
//! buttons. The colour scheme of the terminal is all it has: when the
//! scheme is applied (`applyThemeVariables` in
//! `tabby-core/src/services/themes.service.ts`) every colour of the
//! window is computed from it with the `color` library, and the tab bar is
//! `--theme-bg-more-2`, the colour of the background made darker twice.
//! [`derive`] is that, with what is not Tabby's own to say filled in.
//!
//! A scheme is dark when its background is less bright than its text, and
//! light otherwise. For one that is dark, making a colour *more* is
//! darkening it, and making it *less* is lightening it; for one that is
//! light it is the other way round. Darkening and lightening move the
//! lightness of the colour in HSL by a fraction of what it is: `darken(0.25)`
//! takes a quarter of it away, `lighten(0.25)` adds a quarter, and neither
//! goes beyond black or white.
//!
//! | Colour | Worked out as | Tabby's name for it |
//! |---|---|---|
//! | `strip`, the tab bar | the background, *more* by 0.25 and again by 0.25 | `--theme-bg-more-2` |
//! | `strip_text` | the foreground *more* by 0.5, moved in lightness until it has a contrast of 4 against the strip, if it has less | `--theme-fg-more-2` |
//! | `separator` | the background, 8% of the way to the foreground | `--theme-bg-less-2` |
//! | `tab_line` | the background, 111/255 of the way to the foreground | none: the line Tabby's terminal draws along its tab is `#656565` with its default scheme, and this is the share that gives it |
//! | `accent` | ANSI blue, entry 4 | `--bs-primary` |
//! | `close_hover` | ANSI red, entry 1 | `--bs-danger` |
//! | `hint` | ANSI magenta, entry 5 | `--bs-purple` |
//! | `search_match` | ANSI yellow, entry 3 | `--bs-warning` |
//! | `current_match` | ANSI bright red, entry 9 | none: Tabby marks the match it is at with a fixed yellow |
//!
//! The three that mark text are colours that have to be told from one
//! another and from the background, and some schemes have two of the
//! entries above the same: the bright colours of many are those of the
//! normal ones, and a scheme can have a red that is its magenta. Where
//! that is so, `hint` and then `current_match` take the next of a few
//! other entries of the scheme (see [`HINT_ENTRIES`] and [`CURRENT_MATCH_ENTRIES`]) that is a colour of its own.
//!
//! Tabby keeps each of these as text with the colour's lightness written to
//! one decimal, and so does [`derive`], which is how it comes to the same
//! red, green and blue as the page does: the tab bar of Tabby's own
//! scheme is `#0d0d0d` and its dimmed text `#7a7a7a`.
//!
//! The selection is the other colour that follows from the scheme.
//! [`selection_tint`] says how.
//!
//! A scheme can also give its window colours of its own, in place of all of
//! these (see `Scheme::window`), as those FerTerm has from a look of its own
//! do: they are made for the window as much as for the terminal.

use super::settings::Rgb;

/// The least contrast that Tabby's terminal accepts between a colour and
/// what it is on (`terminal.minimumContrastRatio`), and that it brings a
/// colour of its window up to.
const LEAST_CONTRAST: f64 = 4.0;

/// How the tab bar and the dimmed text are made darker or lighter, as
/// fractions of their lightness.
const BAR_STEP: f64 = 0.25;
const DIMMED_STEP: f64 = 0.5;

/// How far a separator is from the background towards the text, out of 1.
const SEPARATOR_AMOUNT: f64 = 0.08;

/// How far the line along the tab that is shown is from the background
/// towards the text, out of 1.
const TAB_LINE_AMOUNT: f64 = 111.0 / 255.0;

/// The entries of the scheme that the colour of the hints is taken from,
/// in the order they are tried in: the first that is not the colour of
/// another mark or of the background is the one.
const HINT_ENTRIES: &[usize] = &[5, 13, 6, 14];

/// The same for the match that the search is at.
const CURRENT_MATCH_ENTRIES: &[usize] = &[9, 11, 1, 10, 12];

/// The colours of the window that follow from those of the terminal.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Chrome {
    /// The strip along the top of the window.
    pub strip: Rgb,
    /// The titles in the strip and the icons of its buttons.
    pub strip_text: Rgb,
    /// The lines between panes and between tabs.
    pub separator: Rgb,
    /// The line along the tab that is shown.
    pub tab_line: Rgb,
    /// What marks the pane and the tab that the keyboard is in.
    pub accent: Rgb,
    /// What lies behind the close button while the pointer is on it.
    pub close_hover: Rgb,
    /// What lies behind the labels of hint mode.
    pub hint: Rgb,
    /// What lies behind text that a search found.
    pub search_match: Rgb,
    /// The same for the match the search is at.
    pub current_match: Rgb,
}

/// The colours of the window for a terminal with this `foreground`,
/// `background` and sixteen ANSI colours. The table at the top of this
/// file says how each is worked out.
pub fn derive(foreground: Rgb, background: Rgb, ansi: &[Rgb; 16]) -> Chrome {
    let dark = is_dark(foreground, background);
    // Darker for a dark scheme and lighter for a light one, and the other
    // way round.
    let more = |color: Hsl, ratio: f64| {
        if dark {
            color.darkened(ratio)
        } else {
            color.lightened(ratio)
        }
    };

    // Each step is written as text before the next is made from it.
    let bar = more(Hsl::of(background), BAR_STEP).written();
    let strip = more(bar, BAR_STEP).written();
    let dimmed = more(Hsl::of(foreground), DIMMED_STEP).written();
    let strip_text = with_contrast(dimmed, strip).written();

    let search_match = ansi[3];
    let hint = first_of(ansi, HINT_ENTRIES, &[background, search_match]);
    let current_match = first_of(
        ansi,
        CURRENT_MATCH_ENTRIES,
        &[background, search_match, hint],
    );

    Chrome {
        strip: strip.to_rgb(),
        strip_text: strip_text.to_rgb(),
        separator: mix(background, foreground, SEPARATOR_AMOUNT),
        tab_line: mix(background, foreground, TAB_LINE_AMOUNT),
        accent: ansi[4],
        close_hover: ansi[1],
        hint,
        search_match,
        current_match,
    }
}

/// The first of the entries `from` of `ansi` that is none of the colours
/// `taken`, or else the first of them.
fn first_of(ansi: &[Rgb; 16], from: &[usize], taken: &[Rgb]) -> Rgb {
    from.iter()
        .map(|&entry| ansi[entry])
        .find(|color| !taken.contains(color))
        .unwrap_or(ansi[from[0]])
}

/// Whether a terminal with this `foreground` and `background` is a dark
/// one: its background is the less bright of the two.
pub fn is_dark(foreground: Rgb, background: Rgb) -> bool {
    luminosity(floats(background)) < luminosity(floats(foreground))
}

/// The colour that selected text is tinted with: what lies behind it is
/// brought halfway to this one.
///
/// A scheme says what its selection is: the colour that lies behind
/// selected text, as a whole. That is `selected`, which is `None` for a
/// scheme that says nothing, as Tabby's own does. The tint is the colour
/// that, with the background brought halfway to it, comes out as the
/// colour the scheme asks for: twice that colour less the background, as
/// far as a colour can be.
///
/// A colour of a scheme can be one the text could not be read on, as many
/// are that are made to be used with a text colour of their own for what
/// is selected. Where the foreground has a contrast of less than 3 against
/// what the tint comes to on the scheme's background, the scheme is taken
/// to say nothing. What Tabby does for one that says nothing is its
/// terminal's: `#888888` at an alpha of `0x88`, laid over the background.
pub fn selection_tint(selected: Option<Rgb>, foreground: Rgb, background: Rgb) -> Rgb {
    let readable = |tint: Rgb| {
        let seen = mix(background, tint, HALFWAY);
        contrast(floats(foreground), floats(seen)) >= LEAST_CONTRAST_ON_SELECTION
    };
    let asked = selected.map(|selected| tint_for(selected, background));
    asked
        .filter(|&tint| readable(tint))
        .unwrap_or_else(|| tint_for(xterm_selection(background), background))
}

/// How little contrast the text may have against selected text's
/// background before the selection a scheme asks for is not used.
const LEAST_CONTRAST_ON_SELECTION: f64 = 3.0;

/// How far the renderer brings what lies behind selected text to the
/// tint, out of 1, which is 128 out of 255 as it does it.
const HALFWAY: f64 = 128.0 / 255.0;

/// What Tabby's terminal lays over the background of selected text where
/// the scheme says nothing: `#888888` at an alpha of `0x88`.
fn xterm_selection(background: Rgb) -> Rgb {
    mix(background, [0x88; 3], f64::from(0x88u8) / 255.0)
}

/// The tint that comes out as `seen` on `background` when the background
/// is brought halfway to it.
fn tint_for(seen: Rgb, background: Rgb) -> Rgb {
    let channel = |seen: u8, background: u8| {
        (2 * i32::from(seen) - i32::from(background)).clamp(0, 255) as u8
    };
    [
        channel(seen[0], background[0]),
        channel(seen[1], background[1]),
        channel(seen[2], background[2]),
    ]
}

/// `from` moved `amount` of the way to `to`, out of 1, in whole red, green
/// and blue.
fn mix(from: Rgb, to: Rgb, amount: f64) -> Rgb {
    let channel = |from: u8, to: u8| {
        (f64::from(from) * (1.0 - amount) + f64::from(to) * amount).round() as u8
    };
    [
        channel(from[0], to[0]),
        channel(from[1], to[1]),
        channel(from[2], to[2]),
    ]
}

/// A colour as red, green and blue between 0 and 255, which are not whole
/// where the colour was worked out in HSL.
fn floats([red, green, blue]: Rgb) -> [f64; 3] {
    [f64::from(red), f64::from(green), f64::from(blue)]
}

/// How bright a colour is to the eye, from 0 for black to 1 for white, as
/// the web content accessibility guidelines work it out.
fn luminosity([red, green, blue]: [f64; 3]) -> f64 {
    let linear = |channel: f64| {
        let channel = channel / 255.0;
        if channel <= 0.04045 {
            channel / 12.92
        } else {
            ((channel + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * linear(red) + 0.7152 * linear(green) + 0.0722 * linear(blue)
}

/// How much two colours differ in brightness, from 1 for the same to 21
/// for black and white, in the same terms.
fn contrast(one: [f64; 3], other: [f64; 3]) -> f64 {
    let (one, other) = (luminosity(one), luminosity(other));
    let (bright, dim) = if one > other {
        (one, other)
    } else {
        (other, one)
    };
    (bright + 0.05) / (dim + 0.05)
}

/// A colour as hue, saturation and lightness: the hue in degrees and the
/// others in percent.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Hsl {
    hue: f64,
    saturation: f64,
    lightness: f64,
}

impl Hsl {
    fn of(rgb: Rgb) -> Hsl {
        let [red, green, blue] = floats(rgb).map(|channel| channel / 255.0);
        let least = red.min(green).min(blue);
        let most = red.max(green).max(blue);
        let delta = most - least;
        let hue = if delta == 0.0 {
            0.0
        } else if most == red {
            (green - blue) / delta
        } else if most == green {
            2.0 + (blue - red) / delta
        } else {
            4.0 + (red - green) / delta
        };
        let hue = (hue * 60.0).min(360.0);
        let hue = if hue < 0.0 { hue + 360.0 } else { hue };
        let lightness = (least + most) / 2.0;
        let saturation = if delta == 0.0 {
            0.0
        } else if lightness <= 0.5 {
            delta / (most + least)
        } else {
            delta / (2.0 - most - least)
        };
        Hsl {
            hue,
            saturation: saturation * 100.0,
            lightness: lightness * 100.0,
        }
    }

    /// With a quarter of its lightness taken away if `ratio` is 0.25.
    fn darkened(self, ratio: f64) -> Hsl {
        self.with_lightness(self.lightness - self.lightness * ratio)
    }

    /// With a quarter of its lightness added if `ratio` is 0.25, as far as
    /// white.
    fn lightened(self, ratio: f64) -> Hsl {
        self.with_lightness(self.lightness + self.lightness * ratio)
    }

    fn with_lightness(self, lightness: f64) -> Hsl {
        Hsl {
            lightness: lightness.clamp(0.0, 100.0),
            ..self
        }
    }

    /// As it is written down, with each part to one decimal: Tabby
    /// passes its colours on as text written so.
    fn written(self) -> Hsl {
        let one_decimal = |part: f64| (part * 10.0).round() / 10.0;
        Hsl {
            hue: one_decimal(self.hue),
            saturation: one_decimal(self.saturation),
            lightness: one_decimal(self.lightness),
        }
    }

    /// The red, green and blue between 0 and 255 that the colour is.
    fn to_floats(self) -> [f64; 3] {
        let (hue, saturation, lightness) = (
            self.hue / 360.0,
            self.saturation / 100.0,
            self.lightness / 100.0,
        );
        if saturation == 0.0 {
            let grey = lightness * 255.0;
            return [grey; 3];
        }
        let above = if lightness < 0.5 {
            lightness * (1.0 + saturation)
        } else {
            lightness + saturation - lightness * saturation
        };
        let below = 2.0 * lightness - above;
        let channel = |offset: f64| {
            let mut at = hue + offset;
            if at < 0.0 {
                at += 1.0;
            }
            if at > 1.0 {
                at -= 1.0;
            }
            let value = if 6.0 * at < 1.0 {
                below + (above - below) * 6.0 * at
            } else if 2.0 * at < 1.0 {
                above
            } else if 3.0 * at < 2.0 {
                below + (above - below) * (2.0 / 3.0 - at) * 6.0
            } else {
                below
            };
            value * 255.0
        };
        [channel(1.0 / 3.0), channel(0.0), channel(-1.0 / 3.0)]
    }

    /// The colour in whole red, green and blue, as a page shows it.
    fn to_rgb(self) -> Rgb {
        self.to_floats().map(|channel| channel.round() as u8)
    }
}

/// `color`, or if it has less contrast than [`LEAST_CONTRAST`] against
/// `against`, the colour that is nearest in hue and saturation that has
/// more: lightness is multiplied by 1.1 until it has enough, and by 0.9,
/// and the one of the two that ends with more contrast is the one.
fn with_contrast(color: Hsl, against: Hsl) -> Hsl {
    let (brighter, dimmer) = (
        moved_until_clear(color, against, 1.1),
        moved_until_clear(color, against, 0.9),
    );
    if contrast(brighter.to_floats(), against.to_floats())
        > contrast(dimmer.to_floats(), against.to_floats())
    {
        brighter
    } else {
        dimmer
    }
}

/// `color` with its lightness multiplied by `step` again and again until
/// it has enough contrast against `against`, or cannot be made any
/// lighter (for a step above 1) or darker (for one below).
fn moved_until_clear(color: Hsl, against: Hsl, step: f64) -> Hsl {
    let mut lightness = color.lightness.max(0.01);
    let mut moved = color.with_lightness(lightness);
    let room = |lightness: f64| {
        if step < 1.0 {
            lightness > 1.0
        } else {
            lightness < 99.0
        }
    };
    while room(lightness) && contrast(moved.to_floats(), against.to_floats()) < LEAST_CONTRAST {
        lightness *= step;
        moved = moved.with_lightness(lightness);
    }
    moved
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(value: u32) -> Rgb {
        let [_, red, green, blue] = value.to_be_bytes();
        [red, green, blue]
    }

    #[test]
    fn the_tab_bar_of_tabbys_own_scheme_is_the_colour_tabby_gives_it() {
        // Tabby's `--theme-bg-more-2`, from the background `#171717`.
        let ansi = [hex(0); 16];
        let chrome = derive(hex(0xCACACA), hex(0x171717), &ansi);
        assert_eq!(chrome.strip, hex(0x0D0D0D));
        // `--theme-fg-more-2`, which has to be lighter than that to have a
        // contrast of 4 against the tab bar.
        assert_eq!(chrome.strip_text, hex(0x7A7A7A));
        assert_eq!(chrome.separator, hex(0x252525));
        // The line along its tab.
        assert_eq!(chrome.tab_line, hex(0x656565));
    }

    #[test]
    fn the_tab_line_lies_between_the_background_and_the_foreground() {
        let ansi = [hex(0); 16];
        // A light scheme, a dark one, and one with no contrast at all.
        for (foreground, background) in [
            (hex(0x202020), hex(0xEEEEEE)),
            (hex(0xFFFFFF), hex(0x101010)),
            (hex(0x556677), hex(0x556677)),
        ] {
            let line = derive(foreground, background, &ansi).tab_line;
            for channel in 0..3 {
                let (low, high) = (
                    foreground[channel].min(background[channel]),
                    foreground[channel].max(background[channel]),
                );
                assert!((low..=high).contains(&line[channel]), "{line:?}");
            }
        }
    }

    #[test]
    fn a_light_scheme_has_its_colours_made_lighter_where_a_dark_one_has_them_darker() {
        let ansi = [hex(0); 16];
        let dark = derive(hex(0xCACACA), hex(0x171717), &ansi);
        let light = derive(hex(0x4D4D4C), hex(0xF8F9FA), &ansi);
        // Lighter than white is white.
        assert_eq!(light.strip, hex(0xFFFFFF));
        // The text is lighter than the scheme's own, which is dark already.
        assert!(light.strip_text[0] > 0x4D);
        assert!(light.strip_text[0] < 0x90);
        assert!(dark.strip_text[0] < 0xCA);
        assert!(is_dark(hex(0xCACACA), hex(0x171717)));
        assert!(!is_dark(hex(0x4D4D4C), hex(0xF8F9FA)));
    }

    #[test]
    fn the_accent_and_the_highlights_are_colours_of_the_scheme() {
        let ansi: [Rgb; 16] = std::array::from_fn(|index| [index as u8 * 10, 0, 0]);
        let chrome = derive(hex(0xCACACA), hex(0x171717), &ansi);
        assert_eq!(chrome.accent, ansi[4]);
        assert_eq!(chrome.close_hover, ansi[1]);
        assert_eq!(chrome.hint, ansi[5]);
        assert_eq!(chrome.search_match, ansi[3]);
        assert_eq!(chrome.current_match, ansi[9]);
    }

    #[test]
    fn a_mark_that_is_the_colour_of_another_takes_another_entry_of_the_scheme() {
        // Every entry of the scheme is its own colour but for these.
        let mut ansi: [Rgb; 16] = std::array::from_fn(|index| [index as u8 * 10 + 1, 0, 0]);
        // A red that is the magenta, as in some schemes, and a bright red
        // that is the yellow.
        ansi[5] = ansi[9];
        ansi[3] = ansi[9];
        let chrome = derive(hex(0xCACACA), hex(0x171717), &ansi);
        assert_eq!(chrome.search_match, ansi[3]);
        assert_eq!(chrome.hint, ansi[13]);
        assert_eq!(chrome.current_match, ansi[11]);
        // Where they are all their own, the first entries are those.
        let own: [Rgb; 16] = std::array::from_fn(|index| [index as u8 * 10 + 1, 0, 0]);
        let chrome = derive(hex(0xCACACA), hex(0x171717), &own);
        assert_eq!(chrome.hint, own[5]);
        assert_eq!(chrome.current_match, own[9]);
    }

    #[test]
    fn the_dimmed_text_is_left_as_it_is_where_it_has_the_contrast_already() {
        let ansi = [hex(0); 16];
        // Grey on a very dark bar: the foreground made darker by half is
        // still brighter than 4 against it.
        let chrome = derive(hex(0xFFFFFF), hex(0x000000), &ansi);
        assert_eq!(chrome.strip, hex(0x000000));
        assert_eq!(chrome.strip_text, hex(0x808080));
        assert!(contrast(floats(chrome.strip_text), floats(chrome.strip)) >= LEAST_CONTRAST);
    }

    #[test]
    fn colours_go_between_red_green_and_blue_and_hue_saturation_and_lightness() {
        for value in [
            0x000000, 0xFFFFFF, 0x808080, 0xFF0000, 0x00FF00, 0x0000FF, 0x5DA9F6, 0xE86AFF,
        ] {
            let rgb = hex(value);
            assert_eq!(Hsl::of(rgb).to_rgb(), rgb, "{value:06X}");
        }
        let blue = Hsl::of(hex(0x0000FF));
        assert_eq!(
            (blue.hue, blue.saturation, blue.lightness),
            (240.0, 100.0, 50.0)
        );
    }

    #[test]
    fn darkening_and_lightening_take_and_add_a_fraction_of_the_lightness() {
        let grey = Hsl::of(hex(0x808080));
        let darker = grey.darkened(0.5);
        assert!((darker.lightness - grey.lightness / 2.0).abs() < 1e-9);
        let lighter = grey.lightened(0.5);
        assert!((lighter.lightness - grey.lightness * 1.5).abs() < 1e-9);
        assert_eq!(grey.lightened(5.0).lightness, 100.0);
        assert_eq!(grey.darkened(5.0).lightness, 0.0);
    }

    #[test]
    fn contrast_is_one_for_a_colour_with_itself_and_twenty_one_for_black_and_white() {
        let black = floats(hex(0));
        let white = floats(hex(0xFFFFFF));
        assert!((contrast(black, white) - 21.0).abs() < 1e-9);
        assert!((contrast(white, black) - 21.0).abs() < 1e-9);
        assert!((contrast(white, white) - 1.0).abs() < 1e-9);
    }

    // The selection.

    #[test]
    fn a_scheme_that_says_nothing_of_its_selection_gets_tabbys() {
        // `#888888` at `0x88` over `#171717` is `#535353`, which is what the
        // tint is halfway from the background to: twice it less the
        // background is `#8F8F8F`.
        let tint = selection_tint(None, hex(0xCACACA), hex(0x171717));
        assert_eq!(tint, hex(0x8F8F8F));
        // And it comes out as what Tabby's terminal shows.
        assert_eq!(mix(hex(0x171717), tint, HALFWAY), hex(0x535353));
        assert_eq!(xterm_selection(hex(0x171717)), hex(0x535353));
    }

    #[test]
    fn what_a_scheme_asks_for_is_what_the_tint_comes_to_on_its_background() {
        // Dracula: `#44475A` on `#282A36`, with text of `#F8F8F2`.
        let (background, asked) = (hex(0x282A36), hex(0x44475A));
        let tint = selection_tint(Some(asked), hex(0xF8F8F2), background);
        assert_eq!(tint, hex(0x60647E));
        let seen = mix(background, tint, HALFWAY);
        for channel in 0..3 {
            assert!(seen[channel].abs_diff(asked[channel]) <= 1, "{seen:?}");
        }
    }

    #[test]
    fn a_selection_the_text_cannot_be_read_on_is_not_used() {
        // Nord asks for `#ECEFF4`, behind text of `#D8DEE9`.
        let (foreground, background) = (hex(0xD8DEE9), hex(0x2E3440));
        let tint = selection_tint(Some(hex(0xECEFF4)), foreground, background);
        assert_eq!(tint, selection_tint(None, foreground, background));
    }

    #[test]
    fn a_tint_stays_a_colour_where_twice_the_selection_is_beyond_white_or_black() {
        assert_eq!(tint_for(hex(0xFFFFFF), hex(0x0C0C0C)), hex(0xFFFFFF));
        assert_eq!(tint_for(hex(0x000000), hex(0xFAFAFA)), hex(0x000000));
        assert_eq!(tint_for(hex(0x808080), hex(0x808080)), hex(0x808080));
    }
}
