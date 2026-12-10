//! The strip along the top of the window, which the program draws in place
//! of a title bar from the system: at the left the window's title or, when
//! it has several, its tabs, then the button that opens a new tab, and at
//! the right the buttons that minimise, maximise and close the window.
//!
//! This module knows what is in the strip, where it is, and how it looks. It
//! knows nothing of a window or a pointer: [`Strip::part_at`] says what a
//! place on the strip is, and whoever follows the pointer says back with
//! [`Strip::mark`] which button it has hold of.
//!
//! Where everything is in a strip of one width is worked out in `places`,
//! and what the icons look like in `icons`.

mod icons;
mod places;

use std::io;

use ferterm_core::{Cell, Color};

use self::icons::Icon;
pub use self::places::{Contents, Metrics, Places};
use super::line::Line;
use crate::render::{Canvas, Fonts, Renderer, Rgb, Theme};

/// The size of the strip's text at 100% scale, in pixels per em. It is the
/// strip's own, whatever the size of the terminals' text.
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

/// A button of the strip: something on it that a click works.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    Minimize,
    /// Maximises the window, or puts a maximised window back as it was.
    Maximize,
    Close,
    /// Opens a new tab: the plus sign after the tabs.
    NewTab,
    /// A tab, which a click selects: the one at this place among the tabs,
    /// counted from 0 at the left.
    Tab(usize),
}

impl Button {
    /// The window buttons from the right edge of the strip leftwards, which
    /// is the order they are laid out in.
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

/// The strip as it is to be drawn: how wide it is, its title or its tabs, the
/// state of its buttons, and the font and sizes it is drawn in.
///
/// It shows the title while there are fewer than two tabs, and the tabs in
/// place of the title from two on.
///
/// Setting something to what it already is changes nothing, so the setters
/// can be called whenever the state of things may have changed. Whether a
/// change has to be drawn is what [`Strip::is_stale`] tells.
pub struct Strip {
    metrics: Metrics,
    width: u32,
    /// The colours it is drawn in, and the fonts of its text.
    theme: Theme,
    fonts: Fonts,
    /// Draws the title and the labels of the tabs: the fonts at the strip's
    /// own size, with the strip's colours as its plain ones.
    text: Renderer,
    /// A title or a label as cells.
    line: Line,
    title: String,
    /// How many pixels across the title takes as it is shown, which is cut
    /// off where its room ends. The button after it starts from there.
    title_width: u32,
    /// The label of every tab, and which of them is the active one.
    tabs: Vec<String>,
    active: usize,
    /// The button the pointer has hold of, if any, and how.
    marked: Option<(Button, Look)>,
    /// The window is maximised, which is what the maximise button shows.
    maximized: bool,
    /// The strip has changed since it was last drawn, or never was.
    stale: bool,
    /// The cells of a label in the colours of its tab. Working memory of a
    /// draw, kept only to be used again.
    cells: Vec<Cell>,
}

impl Strip {
    /// A strip of no width yet, without a title or tabs, for a display of
    /// the given scale, with its text in `fonts` and in the colours `theme`
    /// has for it.
    ///
    /// # Errors
    ///
    /// Fails if the regular face of the fonts cannot be drawn with.
    pub fn new(scale: f64, fonts: Fonts, theme: &Theme) -> io::Result<Strip> {
        Ok(Strip {
            metrics: Metrics::new(scale),
            width: 0,
            theme: theme.clone(),
            text: text_renderer(scale, &fonts, theme)?,
            fonts,
            line: Line::new(),
            title: String::new(),
            title_width: 0,
            tabs: Vec::new(),
            active: 0,
            marked: None,
            maximized: false,
            stale: true,
            cells: Vec::new(),
        })
    }

    /// Changes the scale of the display the strip is drawn for, which
    /// changes [`Strip::metrics`]. On an error the strip stays as it was.
    pub fn set_scale(&mut self, scale: f64) -> io::Result<()> {
        // A renderer cannot be resized, so another is made.
        self.text = text_renderer(scale, &self.fonts, &self.theme)?;
        self.metrics = Metrics::new(scale);
        self.measure_title();
        self.stale = true;
        Ok(())
    }

    /// Changes the colours the strip is drawn in, on a display of the given
    /// scale, which is the scale it was last given. On an error the strip
    /// stays as it was.
    pub fn set_theme(&mut self, scale: f64, theme: &Theme) -> io::Result<()> {
        if *theme == self.theme {
            return Ok(());
        }
        self.text = text_renderer(scale, &self.fonts, theme)?;
        self.theme = theme.clone();
        self.stale = true;
        Ok(())
    }

    /// Changes the fonts the strip's text is in, on a display of the given
    /// scale, which is the scale it was last given. On an error the strip
    /// stays as it was.
    pub fn set_fonts(&mut self, scale: f64, fonts: Fonts) -> io::Result<()> {
        self.text = text_renderer(scale, &fonts, &self.theme)?;
        self.fonts = fonts;
        self.measure_title();
        self.stale = true;
        Ok(())
    }

    /// The sizes of the strip at its scale.
    pub fn metrics(&self) -> Metrics {
        self.metrics
    }

    /// Says how wide the strip is: as wide as the window.
    pub fn set_width(&mut self, width: u32) {
        if width != self.width {
            self.width = width;
            self.measure_title();
            self.stale = true;
        }
    }

    /// Sets the title, which is shown at the left while there are fewer
    /// than two tabs. One too long for the room it has is cut off, with an
    /// ellipsis for what is missing.
    pub fn set_title(&mut self, title: &str) {
        if title != self.title {
            title.clone_into(&mut self.title);
            self.measure_title();
            self.stale |= !self.shows_tabs();
        }
    }

    /// Tells the strip its tabs: the label of each, from the left, and
    /// which one is the active one, counted from 0. From two tabs on they
    /// are shown in place of the title: the active one set apart, each
    /// label cut off with an ellipsis where its tab is too narrow for it.
    ///
    /// Pass all of them every time. The strip keeps the labels and finds
    /// out by itself whether anything it shows is different.
    pub fn set_tabs<S: AsRef<str>>(&mut self, labels: impl IntoIterator<Item = S>, active: usize) {
        let shown_before = self.shows_tabs();
        let mut changed = active != self.active;
        self.active = active;
        let mut count = 0;
        for label in labels {
            let label = label.as_ref();
            match self.tabs.get_mut(count) {
                Some(shown) if shown == label => {}
                Some(shown) => {
                    label.clone_into(shown);
                    changed = true;
                }
                None => {
                    self.tabs.push(label.to_owned());
                    changed = true;
                }
            }
            count += 1;
        }
        changed |= count < self.tabs.len();
        self.tabs.truncate(count);
        // One tab or none looks the same whatever it is called.
        self.stale |= changed && (shown_before || self.shows_tabs());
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

    /// True when the strip does not look as it was last drawn: its width,
    /// its title or its tabs, the button marked, the maximised state or the
    /// scale has changed since, or it has not been drawn at all.
    ///
    /// The strip does not know what was done to the pixels it was drawn on.
    /// Whoever owns the pixels draws it again when they are new.
    pub fn is_stale(&self) -> bool {
        self.stale
    }

    /// What the pixel at (x, y) of the strip is, whose top-left corner is
    /// the window's: one of its buttons, a tab among them, or the plain
    /// rest. `None` if that pixel is not on the strip.
    ///
    /// This is true to the strip as it has been set, whether or not that
    /// has been drawn yet.
    pub fn part_at(&self, x: u32, y: u32) -> Option<Part> {
        self.places().part_at(x, y)
    }

    /// Draws the strip with its top-left corner at the canvas's. Every
    /// pixel of the strip is painted, and none below it.
    pub fn draw(&mut self, canvas: &mut Canvas<'_>) {
        let metrics = self.metrics;
        let places = self.places();
        canvas.fill(0, 0, self.width, metrics.height, self.theme.strip);
        if self.shows_tabs() {
            self.draw_tabs(canvas, &places);
        } else {
            self.draw_title(canvas);
        }

        let maximize = if self.maximized {
            Icon::Restore
        } else {
            Icon::Maximize
        };
        let buttons = [
            (Button::NewTab, Icon::Plus),
            (Button::Minimize, Icon::Minimize),
            (Button::Maximize, maximize),
            (Button::Close, Icon::Close),
        ];
        for (button, icon) in buttons {
            // The one for a new tab is left out where there is no room.
            let Some((left, width)) = places.span(button) else {
                continue;
            };
            let (behind, ink) = self.button_colors(button);
            if behind != self.theme.strip {
                canvas.fill(left, 0, width, metrics.height, behind);
            }
            // In the middle of the button, on whole pixels.
            let inset = |length: u32| (length.saturating_sub(metrics.icon_size) / 2) as i32;
            let (x, y) = (left.saturating_add(inset(width)), inset(metrics.height));
            icons::draw(canvas, icon, x, y, metrics.icon_size, metrics.stroke, ink);
        }
        self.stale = false;
    }

    /// Whether the strip shows its tabs and not its title.
    fn shows_tabs(&self) -> bool {
        self.tabs.len() >= 2
    }

    /// Where everything is in the strip as it has been set.
    fn places(&self) -> Places {
        let contents = if self.shows_tabs() {
            Contents::Tabs(self.tabs.len())
        } else {
            Contents::Title(self.title_width)
        };
        Places::new(self.metrics, self.width, contents)
    }

    /// How many cells of text the title has room for.
    fn title_cols(&self) -> u16 {
        let (cell_width, _) = self.text.cell_size();
        let cols = self.metrics.title_room(self.width) / cell_width;
        cols.min(u16::MAX.into()) as u16
    }

    /// Works out again how wide the title is as it is shown, which is due
    /// when the title, the width of the strip or its scale has changed.
    fn measure_title(&mut self) {
        let (cell_width, _) = self.text.cell_size();
        let cells = self.line.start(&self.title, self.title_cols());
        self.title_width = cells.len() as u32 * cell_width;
    }

    /// Draws as much of the title as there is room for.
    fn draw_title(&mut self, canvas: &mut Canvas<'_>) {
        let Some(top) = self.text_top() else {
            return;
        };
        let left = self.metrics.title_inset as i32;
        let cells = self.line.start(&self.title, self.title_cols());
        self.text.draw_cells(canvas, left, top, cells);
    }

    /// Draws the tabs: what lies behind each, the line along the top of the
    /// active one, the labels, and thin lines between tabs that would
    /// otherwise run into each other.
    fn draw_tabs(&mut self, canvas: &mut Canvas<'_>, places: &Places) {
        let metrics = self.metrics;
        let (cell_width, _) = self.text.cell_size();
        let top = self.text_top();
        for index in 0..self.tabs.len() {
            let Some((left, width)) = places.span(Button::Tab(index)) else {
                continue;
            };
            let (behind, ink) = self.button_colors(Button::Tab(index));
            if behind != self.theme.strip {
                canvas.fill(left, 0, width, metrics.height, behind);
            }
            if index == self.active {
                canvas.fill(left, 0, width, metrics.marker, self.theme.accent);
            }
            // The label is as far from the edges of its tab as the title is
            // from the edge of the window. Many tabs are too narrow for
            // any of it.
            let room = width.saturating_sub(2 * metrics.title_inset);
            let cols = (room / cell_width).min(u16::MAX.into()) as u16;
            let Some(top) = top.filter(|_| cols > 0) else {
                continue;
            };
            let label = self.line.start(&self.tabs[index], cols);
            let colored = |cell: &Cell| Cell {
                fg: color(ink),
                bg: color(behind),
                ..*cell
            };
            self.cells.clear();
            self.cells.extend(label.iter().map(colored));
            let left = left.saturating_add_unsigned(metrics.title_inset);
            self.text.draw_cells(canvas, left, top, &self.cells);
        }

        // A line where two tabs meet that both look like the strip itself.
        let plain = |index: usize| self.button_colors(Button::Tab(index)).0 == self.theme.strip;
        let (above, tall) = (metrics.height / 4, metrics.height / 2);
        for index in 1..self.tabs.len() {
            let span = places.span(Button::Tab(index));
            if let Some((left, _)) = span.filter(|_| plain(index - 1) && plain(index)) {
                let line = self.theme.separator;
                canvas.fill(left, above as i32, metrics.stroke, tall, line);
            }
        }
    }

    /// How far down the strip its text starts, which is in the middle of
    /// it. `None` for text taller than the strip, which would be painted
    /// below it.
    fn text_top(&self) -> Option<i32> {
        let (_, cell_height) = self.text.cell_size();
        let space = self.metrics.height.checked_sub(cell_height)?;
        Some((space / 2) as i32)
    }

    /// The colours of `button` as the pointer has hold of it or not: what
    /// lies behind it, and its icon or its label.
    fn button_colors(&self, button: Button) -> (Rgb, Rgb) {
        let theme = &self.theme;
        let (ground, ink) = (theme.strip, theme.strip_text);
        let look = self.marked.filter(|&(marked, _)| marked == button);
        match (button, look.map(|(_, look)| look)) {
            // The active tab is a piece of what it shows below the strip.
            (Button::Tab(index), _) if index == self.active => (theme.background, theme.foreground),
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

/// `rgb` as the colour of a cell.
fn color(Rgb(red, green, blue): Rgb) -> Color {
    Color::Rgb(red, green, blue)
}

/// A renderer for the strip's text on a display of the given scale: in
/// `fonts`, whose files it shares, with the strip's colours of `theme` as
/// its plain ones, so that plain cells come out as the title should.
fn text_renderer(scale: f64, fonts: &Fonts, theme: &Theme) -> io::Result<Renderer> {
    let theme = Theme {
        foreground: theme.strip_text,
        background: theme.strip,
        ..theme.clone()
    };
    let font_px = (TITLE_PX * scale) as f32;
    Renderer::new(fonts.clone(), font_px, theme).map_err(io::Error::other)
}

#[cfg(test)]
pub(super) mod tests {
    use std::env;
    use std::ops::Range;
    use std::path::PathBuf;

    use super::*;

    /// A colour that nothing draws, so a pixel holding it was not painted.
    const MARK: u32 = 0x00FE_01FD;

    /// How many rows of pixels a drawing has below the strip, to show that
    /// nothing is painted there.
    const BELOW: u32 = 5;

    /// The platform's usual monospace fonts, or `None` after saying why the
    /// calling test is skipped: a machine without a known font should not
    /// fail the tests.
    pub fn usual_fonts() -> Option<Fonts> {
        match Fonts::system_monospace() {
            Ok(fonts) => Some(fonts),
            Err(error) => {
                eprintln!("skipped: {error}");
                None
            }
        }
    }

    /// A font file that this machine has and that is not of the platform's
    /// usual monospace family, or `None` after saying why the calling test
    /// is skipped.
    pub fn font_file() -> Option<PathBuf> {
        let windows = env::var_os("WINDIR").map_or_else(|| r"C:\Windows".into(), PathBuf::from);
        let files = ["arial.ttf", "times.ttf", "georgia.ttf"];
        let found = files
            .iter()
            .map(|file| windows.join("Fonts").join(file))
            .find(|path| path.is_file());
        if found.is_none() {
            eprintln!("skipped: none of {files:?} is installed");
        }
        found
    }

    /// A strip for a display of the given scale in the usual fonts and the
    /// default theme, or `None` where there are no such fonts.
    fn strip_at(scale: f64) -> Option<Strip> {
        strip_in(scale, &Theme::default())
    }

    /// As `strip_at`, in another theme.
    fn strip_in(scale: f64, theme: &Theme) -> Option<Strip> {
        Some(Strip::new(scale, usual_fonts()?, theme).unwrap())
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

    fn accent() -> u32 {
        pixel(Theme::default().accent)
    }

    /// What lies behind the active tab, and the colour of its label.
    fn paper() -> u32 {
        pixel(Theme::default().background)
    }

    fn bright() -> u32 {
        pixel(Theme::default().foreground)
    }

    /// The pixels a strip was drawn on: as wide as it, and `BELOW` rows
    /// taller.
    struct Drawing {
        pixels: Vec<u32>,
        width: u32,
        metrics: Metrics,
        /// Where the strip had everything when it was drawn.
        places: Places,
    }

    /// Draws `strip` at `width` pixels on pixels that all hold `MARK`.
    fn draw(strip: &mut Strip, width: u32) -> Drawing {
        let metrics = strip.metrics();
        let height = metrics.height + BELOW;
        let mut pixels = vec![MARK; (width * height) as usize];
        strip.set_width(width);
        strip.draw(&mut Canvas::new(&mut pixels, width, height));
        Drawing {
            pixels,
            width,
            metrics,
            places: strip.places(),
        }
    }

    /// A strip that has been told of `labels` as its tabs, the one at
    /// `active` the active one.
    fn strip_with<const N: usize>(labels: [&str; N], active: usize) -> Option<Strip> {
        let mut strip = strip()?;
        strip.set_tabs(labels, active);
        Some(strip)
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

        /// The columns of pixels `button` takes, which must be in the strip
        /// whole.
        fn columns(&self, button: Button) -> Range<u32> {
            let (left, width) = self.places.span(button).expect("a button that is shown");
            left as u32..left as u32 + width
        }

        /// The pixels of `button`, which must be in the strip whole.
        fn button(&self, button: Button) -> Vec<u32> {
            self.area(self.columns(button), 0..self.metrics.height)
        }

        /// The pixels of the tab at `index`.
        fn tab(&self, index: usize) -> Vec<u32> {
            self.button(Button::Tab(index))
        }

        /// The pixels the label of the tab at `index` may be drawn on: its
        /// tab without eight pixels at either side.
        fn label(&self, index: usize) -> Vec<u32> {
            let tab = self.columns(Button::Tab(index));
            let inset = self.metrics.title_inset;
            self.area(tab.start + inset..tab.end - inset, 0..self.metrics.height)
        }

        /// The pixels the title may be drawn on.
        fn title(&self) -> Vec<u32> {
            let inset = self.metrics.title_inset;
            let room = self.metrics.title_room(self.width);
            self.area(inset..inset + room, 0..self.metrics.height)
        }

        /// The pixels between the title and the button that follows it.
        fn gap(&self) -> Vec<u32> {
            let end = self.columns(Button::NewTab).start;
            self.area(end - self.metrics.title_inset..end, 0..self.metrics.height)
        }

        /// The pixels that are plain strip in any strip: those between the
        /// button for a new tab and the window buttons.
        fn grip(&self) -> Vec<u32> {
            let start = self.columns(Button::NewTab).end;
            let end = self.columns(Button::Minimize).start;
            self.area(start..end, 0..self.metrics.height)
        }
    }

    fn all(pixels: &[u32], expected: u32) -> bool {
        pixels.iter().all(|&pixel| pixel == expected)
    }

    fn count(pixels: &[u32], wanted: u32) -> usize {
        pixels.iter().filter(|&&pixel| pixel == wanted).count()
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
    fn the_strip_is_drawn_in_the_colours_its_theme_has_for_it() {
        let theme = Theme {
            strip: Rgb(0x30, 0x60, 0x90),
            strip_text: Rgb(0xF0, 0xF0, 0x10),
            close_hover: Rgb(0x10, 0xD0, 0x40),
            ..Theme::default()
        };
        let Some(mut strip) = strip_in(1.0, &theme) else {
            return;
        };
        let (behind, text) = (pixel(theme.strip), pixel(theme.strip_text));
        strip.set_title("FerTerm");
        // At another scale the text is drawn by another renderer, which
        // has the same colours.
        for scale in [1.0, 2.0] {
            strip.set_scale(scale).unwrap();
            strip.mark(None);
            let width = (600.0 * scale) as u32;
            let drawing = draw(&mut strip, width);
            assert!(all(&drawing.grip(), behind), "at {scale}");
            assert!(all(&drawing.gap(), behind), "at {scale}");
            assert!(count(&drawing.title(), text) > 0, "at {scale}");
            assert!(count(&drawing.button(Button::Close), text) >= 10);
            // Nothing is left of the colours of any other theme.
            assert_eq!(count(&drawing.strip(), ground()), 0, "at {scale}");
            assert_eq!(count(&drawing.strip(), ink()), 0, "at {scale}");

            strip.mark(Some((Button::Close, Look::Hover)));
            let hovered = draw(&mut strip, width).button(Button::Close);
            assert!(count(&hovered, pixel(theme.close_hover)) * 2 > hovered.len());
        }
    }

    #[test]
    fn the_text_of_the_strip_is_in_its_fonts_at_every_scale() {
        let (Some(file), Some(mut usual)) = (font_file(), strip()) else {
            return;
        };
        let fonts = Fonts::from_file(&file).unwrap();
        let mut strip = Strip::new(1.0, fonts, &Theme::default()).unwrap();
        // The letters of another font look different, whatever renderer
        // draws them. The buttons are the same.
        for scale in [1.0, 2.0] {
            let drawn = |strip: &mut Strip| {
                strip.set_scale(scale).unwrap();
                strip.set_title("Sphinx of black quartz");
                draw(strip, (600.0 * scale) as u32)
            };
            let (drawing, as_usual) = (drawn(&mut strip), drawn(&mut usual));
            assert!(drawing.title() != as_usual.title(), "at {scale}");
            let close = Button::Close;
            assert!(
                drawing.button(close) == as_usual.button(close),
                "at {scale}"
            );
        }
    }

    #[test]
    fn the_title_is_drawn_at_the_left_in_the_colour_of_the_strips_text() {
        let Some(mut strip) = strip() else { return };
        // Without a title there is nothing left of the window buttons but
        // the button for a new tab.
        let blank = draw(&mut strip, 600);
        let plus = blank.columns(Button::NewTab);
        assert!(all(&blank.area(0..plus.start, 0..32), ground()));
        assert!(all(&blank.grip(), ground()));

        strip.set_title("FerTerm");
        let titled = draw(&mut strip, 600);
        let end = titled.columns(Button::NewTab).start - 8;
        let title = titled.area(8..end, 0..32);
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
        // The button for a new tab is still there after it, and ends where
        // the window buttons start or before.
        let plus = long.columns(Button::NewTab);
        assert!(plus.end <= long.columns(Button::Minimize).start);
        for button in Button::FROM_RIGHT.into_iter().chain([Button::NewTab]) {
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
    fn the_button_for_a_new_tab_follows_the_title_wherever_that_ends() {
        let Some(mut strip) = strip() else { return };
        let (cell_width, _) = strip.text.cell_size();
        let theme = Theme::default();
        let hover = pixel(theme.strip.mix(theme.strip_text, HOVER_AMOUNT));
        for (title, cells) in [("", 0), ("FerTerm", 7), ("FerTerm [NORMAL]", 16)] {
            strip.set_title(title);
            // Where the strip says it is before it is drawn is where the
            // drawing has it: eight pixels after the title's last letter.
            strip.set_width(600);
            let left = 8 + cells * cell_width + 8;
            let on_it = Some(Part::Button(Button::NewTab));
            assert_eq!(strip.part_at(left, 16), on_it, "{title:?}");
            assert_eq!(strip.part_at(left + 31, 16), on_it, "{title:?}");
            assert_eq!(strip.part_at(left - 1, 16), Some(Part::Grip));
            assert_eq!(strip.part_at(left + 32, 16), Some(Part::Grip));

            // A plus sign in the middle of a square as tall as the strip,
            // which lights up whole under the pointer.
            let plain = draw(&mut strip, 600);
            assert_eq!(plain.columns(Button::NewTab), left..left + 32);
            let sign = plain.area(left + 11..left + 21, 11..21);
            assert_eq!(count(&sign, ink()), 9 + 9 - 1, "{title:?}");
            assert_eq!(count(&plain.button(Button::NewTab), ink()), 9 + 9 - 1);
            strip.mark(Some((Button::NewTab, Look::Hover)));
            let lit = draw(&mut strip, 600).button(Button::NewTab);
            assert_eq!(count(&lit, hover) + count(&lit, ink()), lit.len());
            strip.mark(None);
        }

        // A strip without room for it after the title does not have it.
        strip.set_title("");
        for width in [185, 150, 46, 0] {
            strip.set_width(width);
            let found = (0..width).map(|x| strip.part_at(x, 16));
            let on_it = Some(Part::Button(Button::NewTab));
            assert!(found.into_iter().all(|part| part != on_it), "at {width}");
        }
        assert_eq!(strip.part_at(0, 32), None);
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
        // So does the one for a new tab, which is narrower than they are.
        let plus = drawing.button(Button::NewTab);
        assert!(count(&plus, ink()) >= 10);
        assert_eq!(count(&plus, ground()) + count(&plus, ink()), plus.len());
    }

    #[test]
    fn the_button_the_pointer_is_on_is_lightened_and_the_others_are_not() {
        let Some(mut strip) = strip() else { return };
        let plain = draw(&mut strip, 600);
        let theme = Theme::default();
        let hover = pixel(theme.strip.mix(theme.strip_text, HOVER_AMOUNT));
        let pressed = pixel(theme.strip.mix(theme.strip_text, PRESSED_AMOUNT));
        assert!(hover != ground() && pressed != hover);

        let all_buttons = Button::FROM_RIGHT.into_iter().chain([Button::NewTab]);
        for button in [Button::Minimize, Button::Maximize, Button::NewTab] {
            for (look, behind) in [(Look::Hover, hover), (Look::Pressed, pressed)] {
                strip.mark(Some((button, look)));
                let drawing = draw(&mut strip, 600);
                // All of the button, edge to edge, with its icon as it was.
                let pixels = drawing.button(button);
                assert_eq!(count(&pixels, behind) + count(&pixels, ink()), pixels.len());
                assert_eq!(count(&pixels, ink()), count(&plain.button(button), ink()));
                for other in all_buttons.clone().filter(|&other| other != button) {
                    assert_eq!(drawing.button(other), plain.button(other));
                }
                assert_eq!(drawing.grip(), plain.grip());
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
        strip.set_width(600);
        strip.set_tabs([""; 0], 0);
        assert!(!strip.is_stale());

        // Each of these looks different, and none of them does a second
        // time. The strip keeps the width it is drawn at.
        let changes: [fn(&mut Strip); 17] = [
            |strip| strip.set_title("FerTerm"),
            |strip| strip.set_title("FerTerm [NORMAL]"),
            |strip| strip.mark(Some((Button::Close, Look::Hover))),
            |strip| strip.mark(Some((Button::Close, Look::Pressed))),
            |strip| strip.mark(Some((Button::Minimize, Look::Pressed))),
            |strip| strip.mark(Some((Button::NewTab, Look::Hover))),
            |strip| strip.mark(None),
            |strip| strip.set_maximized(true),
            |strip| strip.set_tabs(["one", "two"], 0),
            |strip| strip.set_tabs(["one", "two"], 1),
            |strip| strip.set_tabs(["one", "another"], 1),
            |strip| strip.set_tabs(["one", "another", "a third"], 1),
            |strip| strip.set_tabs(vec![String::from("a third"), String::from("one")], 1),
            |strip| strip.mark(Some((Button::Tab(0), Look::Hover))),
            |strip| strip.mark(Some((Button::Tab(0), Look::Pressed))),
            |strip| strip.mark(None),
            |strip| strip.set_tabs(["one"], 0),
        ];
        for (index, change) in changes.iter().enumerate() {
            change(&mut strip);
            assert!(strip.is_stale(), "change {index}");
            draw(&mut strip, 600);
            assert!(!strip.is_stale());
            change(&mut strip);
            assert!(!strip.is_stale(), "change {index}, made again");
        }

        // With one tab or none the strip shows the title, whatever the tab
        // is called and whichever is said to be the active one.
        strip.set_tabs(["another name"], 0);
        strip.set_tabs(["another name"], 5);
        strip.set_tabs([""; 0], 0);
        assert!(!strip.is_stale());
        // And while it shows tabs, a title is nothing to draw.
        strip.set_tabs(["one", "two"], 0);
        draw(&mut strip, 600);
        strip.set_title("FerTerm [VISUAL]");
        assert!(!strip.is_stale());

        strip.set_width(601);
        assert!(strip.is_stale());
        draw(&mut strip, 601);
        strip.set_scale(1.5).unwrap();
        assert!(strip.is_stale());
    }

    #[test]
    fn a_strip_in_new_colours_is_drawn_as_one_made_in_them() {
        let other = Theme {
            strip: Rgb(0x30, 0x60, 0x90),
            strip_text: Rgb(0xE0, 0xE0, 0x20),
            background: Rgb(0x10, 0x10, 0x10),
            foreground: Rgb(0xF0, 0xF0, 0xF0),
            close_hover: Rgb(0xFF, 0x00, 0xFF),
            ..Theme::default()
        };
        let (Some(mut changed), Some(mut made)) = (strip(), strip_in(1.0, &other)) else {
            return;
        };
        for strip in [&mut changed, &mut made] {
            strip.set_tabs(["one", "two"], 1);
            strip.mark(Some((Button::Close, Look::Hover)));
        }
        draw(&mut changed, 600);
        assert!(!changed.is_stale());
        // The colours it has are no change.
        changed.set_theme(1.0, &Theme::default()).unwrap();
        assert!(!changed.is_stale());

        changed.set_theme(1.0, &other).unwrap();
        assert!(changed.is_stale());
        let after = draw(&mut changed, 600);
        assert!(after.pixels == draw(&mut made, 600).pixels);
        assert_eq!(after.pixels[0], pixel(other.strip));
        assert!(!changed.is_stale());
        changed.set_theme(1.0, &other).unwrap();
        assert!(!changed.is_stale());
    }

    #[test]
    fn a_strip_in_new_fonts_is_drawn_as_one_made_in_them() {
        let (Some(file), Some(mut changed)) = (font_file(), strip()) else {
            return;
        };
        let fonts = Fonts::from_file(&file).unwrap();
        let mut made = Strip::new(1.0, fonts.clone(), &Theme::default()).unwrap();
        for strip in [&mut changed, &mut made] {
            strip.set_title("Sphinx of black quartz");
        }
        let before = draw(&mut changed, 600);
        changed.set_fonts(1.0, fonts).unwrap();
        assert!(changed.is_stale());
        let after = draw(&mut changed, 600);
        assert!(after.pixels == draw(&mut made, 600).pixels);
        assert!(
            after.pixels != before.pixels,
            "the title is in the same font"
        );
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
        strip.set_width(0);
        strip.draw(&mut Canvas::new(&mut [], 0, 0));
        let mut pixels = vec![MARK; 600 * 10];
        strip.set_width(600);
        strip.draw(&mut Canvas::new(&mut pixels, 600, 10));
        assert_eq!(count(&pixels, MARK), 0);
    }

    #[test]
    fn with_one_tab_the_strip_shows_the_title_as_it_does_without_any() {
        let Some(mut strip) = strip() else { return };
        strip.set_title("FerTerm");
        let titled = draw(&mut strip, 600);
        strip.set_tabs(["the only tab"], 0);
        assert!(draw(&mut strip, 600).pixels == titled.pixels);
        strip.set_tabs([""; 0], 0);
        assert!(draw(&mut strip, 600).pixels == titled.pixels);
    }

    #[test]
    fn from_two_tabs_on_the_strip_shows_them_in_place_of_the_title() {
        let Some(mut strip) = strip() else { return };
        strip.set_title("FerTerm");
        let titled = draw(&mut strip, 916);
        strip.set_tabs(["one", "two", "three"], 1);
        let tabbed = draw(&mut strip, 916);
        assert_eq!(count(&tabbed.strip(), MARK), 0);
        assert!(all(&tabbed.below(), MARK));

        // Three tabs of 160 pixels from the left edge, then the button.
        assert_eq!(tabbed.columns(Button::Tab(0)), 0..160);
        assert_eq!(tabbed.columns(Button::Tab(2)), 320..480);
        assert_eq!(tabbed.columns(Button::NewTab), 480..512);
        // Every one has its label, eight pixels from its edges at least.
        for index in 0..3 {
            assert!(
                !all(&tabbed.label(index), tabbed.tab(index)[0]),
                "tab {index}"
            );
            let left = tabbed.columns(Button::Tab(index)).start;
            let behind = tabbed.area(left + 1..left + 2, 16..17)[0];
            assert!(all(&tabbed.area(left + 1..left + 8, 2..32), behind));
            assert!(all(&tabbed.area(left + 152..left + 160, 2..32), behind));
        }
        // The rest of the strip is as it is with a title, and the title
        // itself is nowhere: whatever it is, the strip looks the same.
        assert!(all(&tabbed.grip(), ground()));
        for button in Button::FROM_RIGHT {
            assert_eq!(tabbed.button(button), titled.button(button));
        }
        let plus = tabbed.button(Button::NewTab);
        assert_eq!(count(&plus, ink()), 9 + 9 - 1);
        strip.set_title("another title altogether");
        assert!(draw(&mut strip, 916).pixels == tabbed.pixels);

        // A tab that is not the active one shows its label as the strip
        // shows its title: the same letters in the same place.
        strip.set_tabs(["FerTerm", "two"], 1);
        let first = draw(&mut strip, 916);
        let text = 0..titled.columns(Button::NewTab).start;
        assert!(!all(&titled.area(text.clone(), 0..32), ground()));
        assert_eq!(first.area(text.clone(), 0..32), titled.area(text, 0..32));
        // Back to one tab, and the title is back.
        strip.set_title("FerTerm");
        strip.set_tabs(["one"], 0);
        assert!(draw(&mut strip, 916).pixels == titled.pixels);
    }

    #[test]
    fn the_active_tab_is_set_apart_from_the_others() {
        let Some(mut strip) = strip_with(["one", "two", "three"], 1) else {
            return;
        };
        let middle = draw(&mut strip, 916);
        // A piece of the terminal's background, with a line in the accent
        // along its top, two pixels thick and as wide as the tab, and its
        // label in the terminal's own colour of text.
        let active = middle.tab(1);
        assert!(all(&middle.area(160..320, 0..2), accent()));
        assert_eq!(count(&active, accent()), 160 * 2);
        assert!(count(&active, paper()) * 10 > active.len() * 8);
        let label = middle.label(1);
        let shades = paper()..=bright();
        assert!(
            label
                .iter()
                .all(|pixel| shades.contains(pixel) || *pixel == accent())
        );
        let brightest = label.iter().filter(|pixel| shades.contains(pixel)).max();
        assert!(brightest.unwrap() & 0xFF > (bright() & 0xFF) * 3 / 4);
        // The others are of the strip, their labels in the colour its title
        // has, and none of what marks the active one is on them.
        for index in [0, 2] {
            let tab = middle.tab(index);
            let shades = ground()..=ink();
            assert!(
                tab.iter().all(|pixel| shades.contains(pixel)),
                "tab {index}"
            );
            assert!(count(&tab, ground()) * 10 > tab.len() * 8);
        }

        // Another active tab changes those two tabs and nothing else.
        strip.set_tabs(["one", "two", "three"], 2);
        let last = draw(&mut strip, 916);
        assert!(all(&last.area(320..480, 0..2), accent()));
        assert_eq!(last.tab(0), middle.tab(0));
        assert!(last.tab(1) != middle.tab(1) && last.tab(2) != middle.tab(2));
        assert_eq!(last.area(480..916, 0..32), middle.area(480..916, 0..32));
        // The same label looks the same in whichever tab is the quiet one.
        strip.set_tabs(["two", "two", "two"], 0);
        let same = draw(&mut strip, 916);
        assert_eq!(same.label(1), same.label(2));
        assert!(same.label(0) != same.label(1));

        // With none of them active, none is set apart.
        strip.set_tabs(["one", "two", "three"], 3);
        let none = draw(&mut strip, 916);
        assert_eq!(count(&none.strip(), accent()), 0);
        assert_eq!(count(&none.strip(), paper()), 0);
    }

    #[test]
    fn tabs_that_look_like_the_strip_have_a_line_where_they_meet() {
        let Some(mut strip) = strip_with(["one", "two", "three", "four"], 0) else {
            return;
        };
        let line = pixel(Theme::default().separator);
        // The pixels of the first column of the tab at `index`, which is
        // where it meets the tab before it.
        let meeting = |drawing: &Drawing, index: u32| {
            let left = 160 * index;
            drawing.area(left..left + 1, 0..32)
        };
        let is_line = |column: &[u32]| {
            // One pixel wide, down the middle half of the strip.
            all(&column[8..24], line) && all(&column[..8], ground()) && all(&column[24..], ground())
        };

        // The first is the active one: a line between the second and the
        // third, and between the third and the fourth.
        let drawing = draw(&mut strip, 916);
        assert!(is_line(&meeting(&drawing, 2)) && is_line(&meeting(&drawing, 3)));
        assert!(all(&meeting(&drawing, 1), ground()));
        // None after the last, where the button follows.
        assert!(all(&meeting(&drawing, 4), ground()));

        // Not beside the tab the pointer is on either, which has edges of
        // its own as the active one has.
        strip.mark(Some((Button::Tab(3), Look::Hover)));
        let hovered = draw(&mut strip, 916);
        assert!(is_line(&meeting(&hovered, 2)));
        assert!(!meeting(&hovered, 3).contains(&line));
        strip.mark(None);
        strip.set_tabs(["one", "two", "three", "four"], 2);
        let third = draw(&mut strip, 916);
        assert!(is_line(&meeting(&third, 1)));
        assert!(!meeting(&third, 2).contains(&line));
        assert!(!meeting(&third, 3).contains(&line));
    }

    #[test]
    fn the_tab_the_pointer_is_on_is_lightened_unless_it_is_the_active_one() {
        let Some(mut strip) = strip_with(["one", "two", "three"], 1) else {
            return;
        };
        let plain = draw(&mut strip, 916);
        let theme = Theme::default();
        let hover = pixel(theme.strip.mix(theme.strip_text, HOVER_AMOUNT));
        let pressed = pixel(theme.strip.mix(theme.strip_text, PRESSED_AMOUNT));
        for (look, behind) in [(Look::Hover, hover), (Look::Pressed, pressed)] {
            strip.mark(Some((Button::Tab(2), look)));
            let drawing = draw(&mut strip, 916);
            // All of the tab, edge to edge, with its label still on it.
            let tab = drawing.tab(2);
            assert_eq!(count(&tab, ground()), 0);
            assert!(count(&tab, behind) * 10 > tab.len() * 8);
            let shades = behind..=ink();
            assert!(tab.iter().all(|pixel| shades.contains(pixel)));
            assert!(!all(&drawing.label(2), behind), "the label is gone");
            // Nothing else changes.
            assert_eq!(drawing.area(0..320, 0..32), plain.area(0..320, 0..32));
            assert_eq!(drawing.area(480..916, 0..32), plain.area(480..916, 0..32));

            // The active tab stays as it is under the pointer.
            strip.mark(Some((Button::Tab(1), look)));
            assert!(draw(&mut strip, 916).pixels == plain.pixels);
        }
        // A tab that is not there is not something to light up.
        strip.mark(Some((Button::Tab(7), Look::Hover)));
        assert!(draw(&mut strip, 916).pixels == plain.pixels);
        strip.mark(None);
        assert!(draw(&mut strip, 916).pixels == plain.pixels);
    }

    #[test]
    fn a_label_too_long_for_its_tab_is_cut_off_with_an_ellipsis() {
        let Some(mut strip) = strip() else { return };
        let (cell_width, _) = strip.text.cell_size();
        let cols = ((160 - 16) / cell_width) as usize;
        let fits = "M".repeat(cols);
        strip.set_tabs([&"M".repeat(500), "short"], 1);
        let long = draw(&mut strip, 916);
        // Nothing of it in the eight pixels before the next tab.
        assert!(all(&long.area(152..160, 0..32), ground()));
        assert!(!all(&long.label(0), ground()));
        // What is cut off does not show, and a label that just fits is not
        // cut: it ends in its last letter.
        strip.set_tabs([&"M".repeat(900), "short"], 1);
        assert!(draw(&mut strip, 916).pixels == long.pixels);
        strip.set_tabs([&fits, "short"], 1);
        assert!(draw(&mut strip, 916).pixels != long.pixels);
        strip.set_tabs([&format!("{fits}M"), "short"], 1);
        assert!(draw(&mut strip, 916).pixels == long.pixels);

        // Control characters in a label do nothing either.
        strip.set_tabs(["a\x1b[2J\x1b[41mb\r\n\tc\x07", "short"], 1);
        let hostile = draw(&mut strip, 916);
        strip.set_tabs(["a[2J[41mbc", "short"], 1);
        assert!(draw(&mut strip, 916).pixels == hostile.pixels);
    }

    #[test]
    fn many_tabs_share_the_strip_and_every_label_stays_in_its_own_tab() {
        let Some(mut strip) = strip() else { return };
        let labels: Vec<String> = (1..=20).map(|tab| format!("{tab}: a shell")).collect();
        strip.set_tabs(&labels, 4);
        let drawing = draw(&mut strip, 916);
        assert_eq!(count(&drawing.strip(), MARK), 0);
        // Twenty tabs of 33 pixels, the button, and a stretch left plain.
        assert_eq!(drawing.columns(Button::Tab(19)), 627..660);
        assert_eq!(drawing.columns(Button::NewTab), 660..692);
        assert!(all(&drawing.grip(), ground()));
        assert!(drawing.grip().len() >= 80 * 32);
        for index in 0..20 {
            // A letter and an ellipsis, in the middle seventeen pixels: the
            // first pixel of a tab may be the line before it.
            let tab = drawing.columns(Button::Tab(index));
            let behind = if index == 4 { paper() } else { ground() };
            assert!(!all(&drawing.label(index), behind), "tab {index}");
            let before = drawing.area(tab.start + 1..tab.start + 8, 2..32);
            let after = drawing.area(tab.end - 8..tab.end, 2..32);
            assert!(all(&before, behind) && all(&after, behind), "tab {index}");
        }
        assert!(all(&drawing.area(4 * 33..5 * 33, 0..2), accent()));
        assert_eq!(count(&drawing.strip(), accent()), 33 * 2);

        // Tabs too narrow for a letter are still told apart.
        let labels: Vec<String> = (1..=60).map(|tab| format!("tab {tab}")).collect();
        strip.set_tabs(&labels, 59);
        let drawing = draw(&mut strip, 916);
        assert_eq!(drawing.columns(Button::Tab(59)), 59 * 11..60 * 11);
        assert!(all(&drawing.area(59 * 11..60 * 11, 0..2), accent()));
        assert!(all(&drawing.area(59 * 11..60 * 11, 2..32), paper()));
        assert!(all(
            &drawing.area(11..12, 8..24),
            pixel(Theme::default().separator)
        ));
    }

    #[test]
    fn any_number_of_tabs_can_be_drawn_at_any_width() {
        let Some(mut strip) = strip() else { return };
        for tabs in [2, 3, 20, 100, 700, 5000] {
            let labels: Vec<String> = (0..tabs).map(|tab| format!("tab {tab}")).collect();
            for active in [0, tabs / 2, tabs - 1, tabs + 7] {
                strip.set_tabs(&labels, active);
                strip.mark(Some((Button::Tab(tabs - 1), Look::Hover)));
                for width in [1, 46, 138, 139, 186, 249, 250, 251, 260, 300, 916, 3000] {
                    let drawing = draw(&mut strip, width);
                    assert_eq!(count(&drawing.strip(), MARK), 0, "{tabs} at {width}");
                    assert!(all(&drawing.below(), MARK), "{tabs} at {width}");
                }
            }
        }
    }

    #[test]
    fn the_tabs_grow_with_the_scale() {
        let Some(mut strip) = strip_at(2.0) else {
            return;
        };
        strip.set_tabs(["one", "two"], 0);
        let drawing = draw(&mut strip, 1832);
        assert_eq!(drawing.columns(Button::Tab(1)), 320..640);
        assert_eq!(drawing.columns(Button::NewTab), 640..704);
        // The line along the top of the active tab is four pixels thick.
        assert!(all(&drawing.area(0..320, 0..4), accent()));
        assert_eq!(count(&drawing.strip(), accent()), 320 * 4);
        assert!(all(&drawing.below(), MARK));
    }
}
