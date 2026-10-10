//! The strip along the top of the window, which the program draws in place
//! of a title bar from the system: the window's title at the left, and at
//! the right the buttons that minimise, maximise and close the window.
//!
//! This module knows what is in the strip, where it is, and how it looks. It
//! knows nothing of a window or a pointer: [`Metrics::part_at`] says what a
//! place on the strip is, and whoever follows the pointer says back with
//! [`Strip::mark`] which button it has hold of.

mod icons;

use std::io;

use self::icons::Icon;
use super::line::Line;
use crate::render::{Canvas, Fonts, Renderer, Rgb, Theme};

/// The sizes of the strip on a display at 100% scale, in pixels: those of a
/// Windows title bar and its buttons.
const HEIGHT: f64 = 32.0;
const BUTTON_WIDTH: f64 = 46.0;
const ICON_SIZE: f64 = 10.0;

/// How far the title is from the left edge of the window, and how far it
/// stays from the buttons, at 100% scale.
const TITLE_INSET: f64 = 8.0;

/// The size of the title's text at 100% scale, in pixels per em. It is the
/// strip's own, whatever the size of the terminal's text.
const TITLE_PX: f64 = 13.0;

/// How far the pointer brings what lies behind a button toward the colour of
/// its icon, out of 255: while it is on the button, and while it holds the
/// button down.
const HOVER_AMOUNT: u8 = 24;
const PRESSED_AMOUNT: u8 = 48;

/// How far holding the close button down brings its colour back toward the
/// strip's, out of 255.
const CLOSE_PRESSED_AMOUNT: u8 = 64;

/// The icon on the close button while the pointer is on it.
const ON_CLOSE: Rgb = Rgb(0xFF, 0xFF, 0xFF);

/// A button of the strip.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    Minimize,
    /// Maximises the window, or puts a maximised window back as it was.
    Maximize,
    Close,
}

impl Button {
    /// The buttons from the right edge of the strip leftwards, which is the
    /// order they are laid out in.
    const FROM_RIGHT: [Button; 3] = [Button::Close, Button::Maximize, Button::Minimize];
}

/// What a place on the strip is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    Button(Button),
    /// The rest of the strip, where the window is taken hold of to move it.
    Grip,
}

/// How a button looks that the pointer has hold of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Look {
    /// The pointer is on the button.
    Hover,
    /// The pointer is on the button and holds it down.
    Pressed,
}

/// The sizes of the strip and of what is in it at one display scale, in whole
/// pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Metrics {
    /// How tall the strip is. It is as wide as the window.
    pub height: u32,
    /// How far the title is from the left edge of the window.
    pub title_inset: u32,
    button_width: u32,
    /// The side of the square an icon is drawn in, and how thick its lines
    /// are.
    icon_size: u32,
    stroke: u32,
}

impl Metrics {
    /// The sizes on a display of the given scale, where 1.0 is 100%.
    pub fn new(scale: f64) -> Metrics {
        let pixels = |length: f64| ((length * scale).round() as u32).max(1);
        Metrics {
            height: pixels(HEIGHT),
            title_inset: pixels(TITLE_INSET),
            button_width: pixels(BUTTON_WIDTH),
            icon_size: pixels(ICON_SIZE),
            stroke: pixels(1.0),
        }
    }

    /// What the pixel at (x, y) is, in a strip `width` pixels wide whose
    /// top-left corner is the window's. `None` if that pixel is not on the
    /// strip.
    ///
    /// The buttons are at the right edge whatever the width. In a window too
    /// narrow for all three, the left ones are cut off.
    pub fn part_at(&self, width: u32, x: u32, y: u32) -> Option<Part> {
        if x >= width || y >= self.height {
            return None;
        }
        let from_right = (width - 1 - x) / self.button_width;
        let button = Button::FROM_RIGHT.get(from_right as usize);
        Some(button.map_or(Part::Grip, |&button| Part::Button(button)))
    }

    /// Where the left edge of `button` is in a strip `width` pixels wide.
    /// Left of the window, in one too narrow for the button.
    fn button_left(&self, width: u32, button: Button) -> i32 {
        let place = Button::FROM_RIGHT.iter().position(|&other| other == button);
        let from_right = (place.unwrap_or(0) as i64 + 1) * i64::from(self.button_width);
        // No window is wide enough for this not to fit.
        i32::try_from(i64::from(width) - from_right).unwrap_or(i32::MAX)
    }

    /// How many pixels across the title has to itself in a strip `width`
    /// pixels wide: what is left between its inset and the same distance
    /// before the buttons.
    fn title_room(&self, width: u32) -> u32 {
        let buttons = Button::FROM_RIGHT.len() as u32 * self.button_width;
        width.saturating_sub(buttons.saturating_add(2 * self.title_inset))
    }
}

/// The strip as it is to be drawn: its title, the state of its buttons, and
/// the font and sizes it is drawn in.
///
/// Setting something to what it already is changes nothing, so the setters
/// can be called whenever the state of things may have changed. Whether a
/// change has to be drawn is what [`Strip::is_stale`] tells.
pub struct Strip {
    metrics: Metrics,
    /// Draws the title: the terminal's font at the strip's own size, with
    /// the strip's colours as its plain ones.
    text: Renderer,
    /// The title as cells.
    line: Line,
    title: String,
    /// The button the pointer has hold of, if any, and how.
    marked: Option<(Button, Look)>,
    /// The window is maximised, which is what the maximise button shows.
    maximized: bool,
    /// The strip has changed since it was last drawn, or never was.
    stale: bool,
}

impl Strip {
    /// A strip without a title, for a display of the given scale, in the
    /// colours `theme` has for it.
    ///
    /// # Errors
    ///
    /// Fails if no monospace font this program knows of is installed, or the
    /// one found cannot be used.
    pub fn new(scale: f64, theme: &Theme) -> io::Result<Strip> {
        Ok(Strip {
            metrics: Metrics::new(scale),
            text: title_renderer(scale, theme)?,
            line: Line::new(),
            title: String::new(),
            marked: None,
            maximized: false,
            stale: true,
        })
    }

    /// Changes the scale of the display the strip is drawn for, which
    /// changes [`Strip::metrics`]. On an error the strip stays as it was.
    pub fn set_scale(&mut self, scale: f64) -> io::Result<()> {
        // The renderer cannot be resized, and it keeps the font files it was
        // given, so they are read again.
        let theme = self.text.theme();
        self.text = title_renderer(scale, theme)?;
        self.metrics = Metrics::new(scale);
        self.stale = true;
        Ok(())
    }

    /// The sizes of the strip at its scale.
    pub fn metrics(&self) -> Metrics {
        self.metrics
    }

    /// Sets the title shown at the left. One too long for the room it has
    /// is cut off, with an ellipsis for what is missing.
    pub fn set_title(&mut self, title: &str) {
        if title != self.title {
            title.clone_into(&mut self.title);
            self.stale = true;
        }
    }

    /// Says which button the pointer has hold of and how, or `None` for
    /// none of them. That button is drawn set apart.
    pub fn mark(&mut self, button: Option<(Button, Look)>) {
        if button != self.marked {
            self.marked = button;
            self.stale = true;
        }
    }

    /// Says whether the window is maximised. The maximise button then shows
    /// that it would put the window back.
    pub fn set_maximized(&mut self, maximized: bool) {
        if maximized != self.maximized {
            self.maximized = maximized;
            self.stale = true;
        }
    }

    /// True when the strip does not look as it was last drawn: its title,
    /// the button marked, the maximised state or the scale has changed
    /// since, or it has not been drawn at all.
    ///
    /// The strip does not know what was done to the pixels it was drawn on,
    /// nor how wide it was drawn. Whoever owns the pixels draws it again
    /// when they are new or the width has changed.
    pub fn is_stale(&self) -> bool {
        self.stale
    }

    /// Draws the strip, `width` pixels wide, with its top-left corner at the
    /// canvas's. Every pixel of the strip is painted, and none below it.
    pub fn draw(&mut self, canvas: &mut Canvas<'_>, width: u32) {
        let metrics = self.metrics;
        let ground = self.text.theme().strip;
        canvas.fill(0, 0, width, metrics.height, ground);
        self.draw_title(canvas, width);

        for button in Button::FROM_RIGHT {
            let left = metrics.button_left(width, button);
            let look = self.marked.filter(|&(marked, _)| marked == button);
            let (behind, ink) = self.button_colors(button, look.map(|(_, look)| look));
            if behind != ground {
                canvas.fill(left, 0, metrics.button_width, metrics.height, behind);
            }
            let icon = match button {
                Button::Minimize => Icon::Minimize,
                Button::Maximize if self.maximized => Icon::Restore,
                Button::Maximize => Icon::Maximize,
                Button::Close => Icon::Close,
            };
            // In the middle of the button, on whole pixels.
            let inset = |length: u32| (length.saturating_sub(metrics.icon_size) / 2) as i32;
            let (x, y) = (
                left.saturating_add(inset(metrics.button_width)),
                inset(metrics.height),
            );
            icons::draw(canvas, icon, x, y, metrics.icon_size, metrics.stroke, ink);
        }
        self.stale = false;
    }

    /// Draws as much of the title as there is room for left of the buttons.
    fn draw_title(&mut self, canvas: &mut Canvas<'_>, width: u32) {
        let metrics = self.metrics;
        let (cell_width, cell_height) = self.text.cell_size();
        // Text taller than the strip would be painted below it.
        if cell_height > metrics.height {
            return;
        }
        let cols = (metrics.title_room(width) / cell_width).min(u32::from(u16::MAX));
        let cells = self.line.start(&self.title, cols as u16);
        let top = (metrics.height - cell_height) / 2;
        self.text
            .draw_cells(canvas, metrics.title_inset as i32, top as i32, cells);
    }

    /// The colours of `button` when the pointer has hold of it as `look`
    /// says, or not at all: what lies behind it, and its icon.
    fn button_colors(&self, button: Button, look: Option<Look>) -> (Rgb, Rgb) {
        let theme = self.text.theme();
        let (ground, ink) = (theme.strip, theme.strip_text);
        match (button, look) {
            (_, None) => (ground, ink),
            (Button::Close, Some(Look::Hover)) => (theme.close_hover, ON_CLOSE),
            (Button::Close, Some(Look::Pressed)) => {
                let behind = theme.close_hover.mix(ground, CLOSE_PRESSED_AMOUNT);
                (behind, ON_CLOSE)
            }
            (_, Some(Look::Hover)) => (ground.mix(ink, HOVER_AMOUNT), ink),
            (_, Some(Look::Pressed)) => (ground.mix(ink, PRESSED_AMOUNT), ink),
        }
    }
}

/// A renderer for the title on a display of the given scale: the system's
/// monospace font, with the strip's colours of `theme` as its plain ones, so
/// that plain cells come out as the title should.
fn title_renderer(scale: f64, theme: &Theme) -> io::Result<Renderer> {
    let theme = Theme {
        foreground: theme.strip_text,
        background: theme.strip,
        ..theme.clone()
    };
    let fonts = Fonts::system_monospace()?;
    Renderer::new(fonts, (TITLE_PX * scale) as f32, theme).map_err(io::Error::other)
}

#[cfg(test)]
mod tests {
    use std::ops::Range;

    use super::*;

    /// A colour that nothing draws, so a pixel holding it was not painted.
    const MARK: u32 = 0x00FE_01FD;

    /// How many rows of pixels a drawing has below the strip, to show that
    /// nothing is painted there.
    const BELOW: u32 = 5;

    /// A strip for a display of the given scale, or `None` after saying why
    /// the calling test is skipped: a machine without a known font should
    /// not fail the tests.
    fn strip_at(scale: f64) -> Option<Strip> {
        match Strip::new(scale, &Theme::default()) {
            Ok(strip) => Some(strip),
            Err(error) => {
                eprintln!("skipped: {error}");
                None
            }
        }
    }

    fn strip() -> Option<Strip> {
        strip_at(1.0)
    }

    fn pixel(Rgb(red, green, blue): Rgb) -> u32 {
        u32::from(red) << 16 | u32::from(green) << 8 | u32::from(blue)
    }

    fn ground() -> u32 {
        pixel(Theme::default().strip)
    }

    fn ink() -> u32 {
        pixel(Theme::default().strip_text)
    }

    /// The pixels a strip was drawn on: as wide as it, and `BELOW` rows
    /// taller.
    struct Drawing {
        pixels: Vec<u32>,
        width: u32,
        metrics: Metrics,
    }

    /// Draws `strip` at `width` pixels on pixels that all hold `MARK`.
    fn draw(strip: &mut Strip, width: u32) -> Drawing {
        let metrics = strip.metrics();
        let height = metrics.height + BELOW;
        let mut pixels = vec![MARK; (width * height) as usize];
        strip.draw(&mut Canvas::new(&mut pixels, width, height), width);
        Drawing {
            pixels,
            width,
            metrics,
        }
    }

    impl Drawing {
        /// The pixels in the given columns and rows of pixels.
        fn area(&self, columns: Range<u32>, rows: Range<u32>) -> Vec<u32> {
            let mut pixels = Vec::new();
            for y in rows {
                let start = (y * self.width) as usize;
                pixels.extend(
                    &self.pixels[start + columns.start as usize..start + columns.end as usize],
                );
            }
            assert!(!pixels.is_empty(), "an empty area proves nothing");
            pixels
        }

        fn strip(&self) -> Vec<u32> {
            self.area(0..self.width, 0..self.metrics.height)
        }

        fn below(&self) -> Vec<u32> {
            let height = self.metrics.height;
            self.area(0..self.width, height..height + BELOW)
        }

        /// The pixels of `button`, which must be in the strip whole.
        fn button(&self, button: Button) -> Vec<u32> {
            let left = self.metrics.button_left(self.width, button) as u32;
            let columns = left..left + self.metrics.button_width;
            self.area(columns, 0..self.metrics.height)
        }

        /// The pixels the title may be drawn on.
        fn title(&self) -> Vec<u32> {
            let inset = self.metrics.title_inset;
            let room = self.metrics.title_room(self.width);
            self.area(inset..inset + room, 0..self.metrics.height)
        }

        /// The pixels between the room for the title and the buttons.
        fn gap(&self) -> Vec<u32> {
            let left = self.metrics.button_left(self.width, Button::Minimize) as u32;
            self.area(
                left - self.metrics.title_inset..left,
                0..self.metrics.height,
            )
        }
    }

    fn all(pixels: &[u32], expected: u32) -> bool {
        pixels.iter().all(|&pixel| pixel == expected)
    }

    fn count(pixels: &[u32], wanted: u32) -> usize {
        pixels.iter().filter(|&&pixel| pixel == wanted).count()
    }

    #[test]
    fn the_strip_has_the_sizes_of_a_title_bar_at_every_scale() {
        let sizes = |scale: f64| {
            let Metrics {
                height,
                button_width,
                icon_size,
                stroke,
                title_inset,
            } = Metrics::new(scale);
            [height, button_width, icon_size, stroke, title_inset]
        };
        assert_eq!(sizes(1.0), [32, 46, 10, 1, 8]);
        assert_eq!(sizes(1.25), [40, 58, 13, 1, 10]);
        assert_eq!(sizes(1.5), [48, 69, 15, 2, 12]);
        assert_eq!(sizes(2.0), [64, 92, 20, 2, 16]);
        assert_eq!(sizes(3.0), [96, 138, 30, 3, 24]);
        // No scale leaves a part without a size.
        for scale in [0.0, 0.01, -1.0, f64::NAN] {
            assert!(sizes(scale).iter().all(|&size| size >= 1), "at {scale}");
        }
    }

    #[test]
    fn the_buttons_are_at_the_right_end_in_the_order_windows_has_them() {
        let metrics = Metrics::new(1.0);
        let at = |x: u32| metrics.part_at(800, x, 16);
        let button = |button| Some(Part::Button(button));
        assert_eq!(at(0), Some(Part::Grip));
        assert_eq!(at(661), Some(Part::Grip));
        assert_eq!(at(662), button(Button::Minimize));
        assert_eq!(at(707), button(Button::Minimize));
        assert_eq!(at(708), button(Button::Maximize));
        assert_eq!(at(753), button(Button::Maximize));
        assert_eq!(at(754), button(Button::Close));
        assert_eq!(at(799), button(Button::Close));
        assert_eq!(at(800), None);

        // A button is as tall as the strip, and below the strip is nothing
        // of it.
        assert_eq!(metrics.part_at(800, 780, 0), button(Button::Close));
        assert_eq!(metrics.part_at(800, 780, 31), button(Button::Close));
        assert_eq!(metrics.part_at(800, 780, 32), None);
        assert_eq!(metrics.part_at(800, 20, 32), None);

        // Where a button is drawn is where it is found.
        for drawn in Button::FROM_RIGHT {
            let left = metrics.button_left(800, drawn) as u32;
            assert_eq!(metrics.part_at(800, left, 5), button(drawn));
            assert_eq!(metrics.part_at(800, left + 45, 5), button(drawn));
        }
    }

    #[test]
    fn a_strip_too_narrow_for_its_buttons_cuts_off_the_left_ones() {
        let metrics = Metrics::new(1.0);
        let at = |width: u32, x: u32| metrics.part_at(width, x, 10);
        let button = |button| Some(Part::Button(button));
        assert_eq!(at(100, 99), button(Button::Close));
        assert_eq!(at(100, 54), button(Button::Close));
        assert_eq!(at(100, 53), button(Button::Maximize));
        assert_eq!(at(100, 8), button(Button::Maximize));
        assert_eq!(at(100, 7), button(Button::Minimize));
        assert_eq!(at(100, 0), button(Button::Minimize));
        assert_eq!(metrics.button_left(100, Button::Minimize), -38);
        assert_eq!(at(30, 0), button(Button::Close));
        assert_eq!(at(0, 0), None);
        // The title has no room there, and never less than none.
        assert_eq!(metrics.title_room(800), 800 - 3 * 46 - 2 * 8);
        assert_eq!(metrics.title_room(154), 0);
        assert_eq!(metrics.title_room(100), 0);
        assert_eq!(metrics.title_room(0), 0);
    }

    #[test]
    fn every_pixel_of_the_strip_is_painted_and_none_below_it() {
        let Some(mut strip) = strip() else { return };
        strip.set_title("FerTerm");
        let drawing = draw(&mut strip, 600);
        assert_eq!(count(&drawing.strip(), MARK), 0);
        assert!(all(&drawing.below(), MARK));
        // Most of it is the strip's own colour, the corners included.
        let strip = drawing.strip();
        assert!(count(&strip, ground()) * 10 > strip.len() * 9);
        for (x, y) in [(0, 0), (599, 0), (0, 31), (599, 31)] {
            assert_eq!(drawing.area(x..x + 1, y..y + 1), [ground()]);
        }
    }

    #[test]
    fn the_title_is_drawn_at_the_left_in_the_colour_of_the_strips_text() {
        let Some(mut strip) = strip() else { return };
        let blank = draw(&mut strip, 600);
        assert!(all(&blank.title(), ground()));

        strip.set_title("FerTerm");
        let titled = draw(&mut strip, 600);
        let title = titled.title();
        // Letters: pixels between the strip's colour and that of its text,
        // which the middle of a stroke comes close to.
        assert!(!all(&title, ground()), "no title");
        let shades = ground()..=ink();
        assert!(title.iter().all(|pixel| shades.contains(pixel)));
        let brightest = title.iter().max().unwrap() & 0xFF;
        assert!(brightest > (ink() & 0xFF) * 3 / 4, "the title is faint");
        // Seven letters do not reach the middle of the strip, and the
        // title changes nothing else.
        assert!(all(&titled.area(300..462, 0..32), ground()));
        for button in Button::FROM_RIGHT {
            assert_eq!(titled.button(button), blank.button(button));
        }
        // It starts at its inset, and no higher or lower than the strip is.
        assert!(all(&titled.area(0..8, 0..32), ground()));
        assert!(all(&titled.area(0..600, 0..6), ground()));
        assert!(all(&titled.area(0..600, 27..32), ground()));
    }

    #[test]
    fn a_title_too_long_is_cut_off_before_the_buttons() {
        let Some(mut strip) = strip() else { return };
        strip.set_title(&"M".repeat(500));
        let long = draw(&mut strip, 600);
        assert!(all(&long.gap(), ground()), "the title reaches the buttons");
        assert_eq!(count(&long.strip(), MARK), 0);
        for button in Button::FROM_RIGHT {
            let pixels = long.button(button);
            assert_eq!(
                count(&pixels, ground()) + count(&pixels, ink()),
                pixels.len()
            );
        }

        // What is cut off does not show: a longer title looks the same.
        strip.set_title(&"M".repeat(900));
        assert!(draw(&mut strip, 600).pixels == long.pixels);
        // One that just fits is not cut: it ends in its last letter.
        let (cell_width, _) = strip.text.cell_size();
        let cols = (strip.metrics.title_room(600) / cell_width) as usize;
        strip.set_title(&"M".repeat(cols));
        assert!(draw(&mut strip, 600).pixels != long.pixels);
        strip.set_title(&"M".repeat(cols + 1));
        assert!(draw(&mut strip, 600).pixels == long.pixels);

        // In a narrower strip less of it shows, and in one with no room,
        // none of it.
        let narrow = draw(&mut strip, 300);
        assert!(all(&narrow.gap(), ground()));
        assert!(!all(&narrow.title(), ground()));
        let none = draw(&mut strip, 150);
        assert!(all(&none.area(0..12, 0..32), ground()));
    }

    #[test]
    fn control_characters_in_a_title_do_nothing() {
        let Some(mut strip) = strip() else { return };
        // What would clear the screen and turn the text red, were it sent
        // to a terminal as it is.
        strip.set_title("a\x1b[2J\x1b[41mb\r\n\tc\x07");
        let hostile = draw(&mut strip, 600);
        strip.set_title("a[2J[41mbc");
        assert!(draw(&mut strip, 600).pixels == hostile.pixels);
    }

    #[test]
    fn each_button_shows_its_icon_in_the_colour_of_the_strips_text() {
        let Some(mut strip) = strip() else { return };
        let drawing = draw(&mut strip, 600);
        let mut icons = Vec::new();
        for button in Button::FROM_RIGHT {
            let pixels = drawing.button(button);
            let inked = count(&pixels, ink());
            assert!(inked >= 10, "{button:?} has no icon");
            assert_eq!(count(&pixels, ground()) + inked, pixels.len());
            icons.push(pixels);
        }
        assert!(icons[0] != icons[1] && icons[1] != icons[2] && icons[0] != icons[2]);
    }

    #[test]
    fn the_button_the_pointer_is_on_is_lightened_and_the_others_are_not() {
        let Some(mut strip) = strip() else { return };
        let plain = draw(&mut strip, 600);
        let theme = Theme::default();
        let hover = pixel(theme.strip.mix(theme.strip_text, HOVER_AMOUNT));
        let pressed = pixel(theme.strip.mix(theme.strip_text, PRESSED_AMOUNT));
        assert!(hover != ground() && pressed != hover);

        for button in [Button::Minimize, Button::Maximize] {
            for (look, behind) in [(Look::Hover, hover), (Look::Pressed, pressed)] {
                strip.mark(Some((button, look)));
                let drawing = draw(&mut strip, 600);
                // All of the button, edge to edge, with its icon as it was.
                let pixels = drawing.button(button);
                assert_eq!(count(&pixels, behind) + count(&pixels, ink()), pixels.len());
                assert_eq!(count(&pixels, ink()), count(&plain.button(button), ink()));
                for other in Button::FROM_RIGHT {
                    if other != button {
                        assert_eq!(drawing.button(other), plain.button(other));
                    }
                }
                assert_eq!(drawing.title(), plain.title());
                assert_eq!(drawing.gap(), plain.gap());
            }
        }

        // With the pointer gone, the strip is as it was.
        strip.mark(None);
        assert!(draw(&mut strip, 600).pixels == plain.pixels);
    }

    #[test]
    fn the_close_button_turns_red_under_the_pointer() {
        let Some(mut strip) = strip() else { return };
        let plain = draw(&mut strip, 600);
        let theme = Theme::default();
        let red = pixel(theme.close_hover);
        let held = pixel(theme.close_hover.mix(theme.strip, CLOSE_PRESSED_AMOUNT));
        assert!(held != red && held != ground());

        for (look, behind) in [(Look::Hover, red), (Look::Pressed, held)] {
            strip.mark(Some((Button::Close, look)));
            let drawing = draw(&mut strip, 600);
            let pixels = drawing.button(Button::Close);
            let cross = count(&pixels, pixel(ON_CLOSE));
            assert_eq!(count(&pixels, behind) + cross, pixels.len());
            assert_eq!(cross, count(&plain.button(Button::Close), ink()));
            for other in [Button::Minimize, Button::Maximize] {
                assert_eq!(drawing.button(other), plain.button(other));
            }
        }
    }

    #[test]
    fn the_maximise_button_shows_whether_the_window_is_maximised() {
        let Some(mut strip) = strip() else { return };
        let plain = draw(&mut strip, 600);
        strip.set_maximized(true);
        let maximized = draw(&mut strip, 600);
        assert!(maximized.button(Button::Maximize) != plain.button(Button::Maximize));
        for other in [Button::Minimize, Button::Close] {
            assert_eq!(maximized.button(other), plain.button(other));
        }
        strip.set_maximized(false);
        assert!(draw(&mut strip, 600).pixels == plain.pixels);
    }

    #[test]
    fn the_strip_is_stale_until_drawn_and_again_when_its_look_changes() {
        let Some(mut strip) = strip() else { return };
        assert!(strip.is_stale(), "a new strip has not been drawn");
        draw(&mut strip, 600);
        assert!(!strip.is_stale());

        // What it already has is no change.
        strip.set_title("");
        strip.mark(None);
        strip.set_maximized(false);
        assert!(!strip.is_stale());

        let changes: [fn(&mut Strip); 7] = [
            |strip| strip.set_title("FerTerm"),
            |strip| strip.set_title("FerTerm [NORMAL]"),
            |strip| strip.mark(Some((Button::Close, Look::Hover))),
            |strip| strip.mark(Some((Button::Close, Look::Pressed))),
            |strip| strip.mark(Some((Button::Minimize, Look::Pressed))),
            |strip| strip.mark(None),
            |strip| strip.set_maximized(true),
        ];
        for (index, change) in changes.iter().enumerate() {
            change(&mut strip);
            assert!(strip.is_stale(), "change {index}");
            draw(&mut strip, 600);
            assert!(!strip.is_stale());
            change(&mut strip);
            assert!(!strip.is_stale(), "change {index}, made again");
        }

        strip.set_scale(1.5).unwrap();
        assert!(strip.is_stale());
    }

    #[test]
    fn everything_in_the_strip_grows_with_the_scale() {
        let Some(mut strip) = strip_at(2.0) else {
            return;
        };
        strip.set_title("FerTerm");
        strip.mark(Some((Button::Close, Look::Hover)));
        let large = draw(&mut strip, 1200);
        assert_eq!(large.metrics.height, 64);
        assert_eq!(count(&large.strip(), MARK), 0);
        assert!(all(&large.below(), MARK));
        // The close button is 92 pixels wide there, and red to its edges.
        let red = pixel(Theme::default().close_hover);
        assert_eq!(large.area(1108..1109, 0..64), [red; 64]);
        assert_eq!(large.area(1107..1108, 0..64), [ground(); 64]);
        // The title is in larger letters: more of its pixels have ink.
        let inked = |drawing: &Drawing| {
            let title = drawing.title();
            title.len() - count(&title, ground())
        };
        strip.set_scale(1.0).unwrap();
        assert_eq!(strip.metrics(), Metrics::new(1.0));
        let small = draw(&mut strip, 600);
        assert!(inked(&large) > 2 * inked(&small));
        assert_eq!(small.area(554..555, 0..32), [red; 32]);
    }

    #[test]
    fn a_strip_of_any_width_can_be_drawn() {
        let Some(mut strip) = strip() else { return };
        strip.set_title("a title that is longer than most strips are wide");
        strip.mark(Some((Button::Minimize, Look::Hover)));
        for width in [1, 2, 9, 45, 46, 47, 100, 137, 138, 139, 153, 154, 155, 170] {
            let drawing = draw(&mut strip, width);
            assert_eq!(count(&drawing.strip(), MARK), 0, "at {width}");
            assert!(all(&drawing.below(), MARK), "at {width}");
        }
        // And on a canvas of no size, or one shorter than the strip.
        strip.draw(&mut Canvas::new(&mut [], 0, 0), 0);
        let mut pixels = vec![MARK; 600 * 10];
        strip.draw(&mut Canvas::new(&mut pixels, 600, 10), 600);
        assert_eq!(count(&pixels, MARK), 0);
    }
}
