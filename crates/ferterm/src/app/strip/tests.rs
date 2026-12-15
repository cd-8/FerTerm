//! Tests of the strip as it is drawn: where the colours are, the text, and
//! when it needs drawing again.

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
/// calling test is skipped: a machine without a known font should not fail
/// the tests.
pub fn usual_fonts() -> Option<Fonts> {
    match Fonts::system_monospace() {
        Ok(fonts) => Some(fonts),
        Err(error) => {
            eprintln!("skipped: {error}");
            None
        }
    }
}

/// A font file that this machine has and that is not of the platform's usual
/// monospace family, or `None` after saying why the calling test is skipped.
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

/// The colours of the Tabby terminal's default scheme, and a strip text and
/// a blue that tell their own. The tests spell the colours they expect out,
/// so a change to the default theme does not move them.
fn theme() -> Theme {
    let mut theme = Theme {
        foreground: Rgb(0xca, 0xca, 0xca),
        background: Rgb(0x17, 0x17, 0x17),
        strip: Rgb(0x0d, 0x0d, 0x0d),
        strip_text: Rgb(0xa6, 0xa6, 0xa6),
        close_hover: Rgb(0xc4, 0x2b, 0x1c),
        tab_line: Rgb(0x65, 0x65, 0x65),
        ..Theme::default()
    };
    theme.ansi[4] = Rgb(0x25, 0x63, 0xeb);
    theme
}

fn pixel(Rgb(red, green, blue): Rgb) -> u32 {
    u32::from(red) << 16 | u32::from(green) << 8 | u32::from(blue)
}

/// The colours the tests expect, as pixels.
const BAR: u32 = 0x0d0d0d;
const PAPER: u32 = 0x171717;
const BRIGHT: u32 = 0xcacaca;
const DIMMED: u32 = 0x7a7a7a;
const LINE: u32 = 0x656565;
const ACTIVITY: u32 = 0x333333;
const BLUE: u32 = 0x2563eb;

/// A strip for a display of the given scale in the usual fonts and `theme`,
/// or `None` where there are no such fonts.
fn strip_in(scale: f64, theme: &Theme) -> Option<Strip> {
    Some(Strip::new(scale, usual_fonts()?, theme).unwrap())
}

fn strip() -> Option<Strip> {
    strip_in(1.0, &theme())
}

/// A strip that has been told of `titles` as its tabs, with their numbers,
/// the one at `active` the active one.
fn strip_with<const N: usize>(titles: [&str; N], active: usize) -> Option<Strip> {
    let mut strip = strip()?;
    strip.set_tabs(titles.map(TabLook::titled), active);
    Some(strip)
}

/// The pixels a strip was drawn on: as wide as it, and `BELOW` rows taller.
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
    strip.set_size(width, height);
    strip.draw(&mut Canvas::new(&mut pixels, width, height));
    Drawing {
        pixels,
        width,
        metrics,
        places: strip.places(),
    }
}

impl Drawing {
    /// The pixels in the given columns and rows of pixels.
    fn area(&self, columns: Range<u32>, rows: Range<u32>) -> Vec<u32> {
        let mut pixels = Vec::new();
        for y in rows {
            let start = (y * self.width) as usize;
            let row = &self.pixels[start + columns.start as usize..start + columns.end as usize];
            pixels.extend(row);
        }
        assert!(!pixels.is_empty(), "an empty area proves nothing");
        pixels
    }

    fn at(&self, x: u32, y: u32) -> u32 {
        self.area(x..x + 1, y..y + 1)[0]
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

    /// The pixels of the tab at `index` from row `from` up to row `to`.
    fn tab_rows(&self, index: usize, from: u32, to: u32) -> Vec<u32> {
        self.area(self.columns(Button::Tab(index)), from..to)
    }

    /// The pixels the title of the tab at `index` may be drawn on, when the
    /// tab shows its number: from after the number to where the title ends,
    /// between the bars along the top and the bottom of the tab.
    fn title(&self, index: usize) -> Vec<u32> {
        let tab = self.columns(Button::Tab(index));
        let start = tab.start + self.metrics.tab_padding + self.metrics.number_box();
        let end = self.places.title_end(index).unwrap() as u32;
        self.area(start..end, 3..32)
    }

    /// The pixels the number of the tab at `index` may be drawn on.
    fn number(&self, index: usize) -> Vec<u32> {
        let tab = self.columns(Button::Tab(index));
        let start = tab.start + self.metrics.tab_padding;
        self.area(start..start + self.metrics.number_width, 3..32)
    }

    /// The pixels that are plain strip in any strip: those between the
    /// buttons after the tabs and the one for the settings.
    fn grip(&self) -> Vec<u32> {
        let start = self.columns(Button::Profiles).end;
        let end = self.columns(Button::Settings).start;
        self.area(start..end, 0..self.metrics.height)
    }
}

fn all(pixels: &[u32], expected: u32) -> bool {
    pixels.iter().all(|&pixel| pixel == expected)
}

fn count(pixels: &[u32], wanted: u32) -> usize {
    pixels.iter().filter(|&&pixel| pixel == wanted).count()
}

/// The brightest of grey pixels: the strongest stroke of text drawn in a grey
/// on a darker one.
fn brightest(pixels: &[u32]) -> u32 {
    pixels.iter().map(|pixel| pixel & 0xFF).max().unwrap()
}

#[test]
fn every_pixel_of_the_strip_is_painted_and_none_below_it() {
    let Some(mut strip) = strip_with(["one", "two", "three"], 1) else {
        return;
    };
    let drawing = draw(&mut strip, 1000);
    assert_eq!(count(&drawing.strip(), MARK), 0);
    assert!(all(&drawing.below(), MARK));
    // The corners of the strip are its own colour, which the grip is.
    for (x, y) in [(0, 0), (0, 37), (999, 0), (999, 37), (700, 0), (700, 37)] {
        assert_eq!(drawing.at(x, y), BAR, "({x}, {y})");
    }
    assert!(all(&drawing.grip(), BAR));
}

#[test]
fn the_strip_is_drawn_in_the_colours_its_theme_has_for_it() {
    let theme = Theme {
        strip: Rgb(0x30, 0x60, 0x90),
        strip_text: Rgb(0xF0, 0xF0, 0x10),
        close_hover: Rgb(0x10, 0xD0, 0x40),
        background: Rgb(0x80, 0x00, 0x20),
        foreground: Rgb(0xFF, 0xFF, 0xFF),
        ..theme()
    };
    let Some(mut strip) = strip_in(1.0, &theme) else {
        return;
    };
    strip.set_tabs([TabLook::titled("FerTerm"), TabLook::titled("two")], 0);
    // At another scale the text is drawn by another renderer, which has the
    // same colours.
    for scale in [1.0, 2.0] {
        strip.set_scale(scale).unwrap();
        strip.mark(None);
        let width = (1000.0 * scale) as u32;
        let drawing = draw(&mut strip, width);
        let (behind, text) = (pixel(theme.strip), pixel(theme.strip_text));
        assert!(all(&drawing.grip(), behind), "at {scale}");
        assert!(count(&drawing.button(Button::Close), text) >= 10);
        // The active tab is on the terminal's background and the colours of
        // the theme are the only ones about.
        let active = drawing.tab(0);
        assert!(
            count(&active, pixel(theme.background)) * 2 > active.len(),
            "at {scale}"
        );
        assert_eq!(count(&drawing.strip(), BAR), 0, "at {scale}");
        assert_eq!(count(&drawing.strip(), PAPER), 0, "at {scale}");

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
    let mut strip = Strip::new(1.0, fonts, &theme()).unwrap();
    // The letters of another font look different, whatever renderer draws
    // them. The buttons are the same.
    for scale in [1.0, 2.0] {
        let drawn = |strip: &mut Strip| {
            strip.set_scale(scale).unwrap();
            strip.set_tabs([TabLook::titled("Sphinx of black quartz")], 0);
            draw(strip, (1000.0 * scale) as u32)
        };
        let (drawing, as_usual) = (drawn(&mut strip), drawn(&mut usual));
        assert!(drawing.title(0) != as_usual.title(0), "at {scale}");
        let close = Button::Close;
        assert!(
            drawing.button(close) == as_usual.button(close),
            "at {scale}"
        );
    }
}

#[test]
fn a_strip_in_new_colours_is_drawn_as_one_made_in_them() {
    let other = Theme {
        strip: Rgb(0x30, 0x60, 0x90),
        strip_text: Rgb(0xE0, 0xE0, 0x20),
        background: Rgb(0x10, 0x10, 0x10),
        foreground: Rgb(0xF0, 0xF0, 0xF0),
        close_hover: Rgb(0xFF, 0x00, 0xFF),
        ..theme()
    };
    let (Some(mut changed), Some(mut made)) = (strip(), strip_in(1.0, &other)) else {
        return;
    };
    for strip in [&mut changed, &mut made] {
        strip.set_tabs(["one", "two"].map(TabLook::titled), 1);
        strip.mark(Some((Button::Close, Look::Hover)));
    }
    draw(&mut changed, 600);
    assert!(!changed.is_stale());
    // The colours it has are no change.
    changed.set_theme(1.0, &theme()).unwrap();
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
    let mut made = Strip::new(1.0, fonts.clone(), &theme()).unwrap();
    for strip in [&mut changed, &mut made] {
        strip.set_tabs([TabLook::titled("Sphinx of black quartz")], 0);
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
fn a_strip_without_tabs_is_bar_and_buttons() {
    let Some(mut strip) = strip() else { return };
    let drawing = draw(&mut strip, 1000);
    assert_eq!(count(&drawing.strip(), MARK), 0);
    // Nothing but the icons of the buttons has any other colour.
    assert!(all(&drawing.grip(), BAR));
    for button in [Button::NewTab, Button::Profiles, Button::Settings] {
        let pixels = drawing.button(button);
        assert!(count(&pixels, BAR) > pixels.len() / 2, "{button:?}");
        assert!(count(&pixels, BAR) < pixels.len(), "{button:?}");
    }
}

#[test]
fn one_tab_is_shown_as_a_tab_and_not_as_a_title() {
    let Some(mut strip) = strip_with(["only"], 0) else {
        return;
    };
    let drawing = draw(&mut strip, 1000);
    let tab = drawing.tab(0);
    assert!(
        count(&tab, PAPER) * 2 > tab.len(),
        "on the terminal's background"
    );
    assert!(all(&drawing.tab_rows(0, 0, 2), LINE));
}

#[test]
fn the_active_tab_is_on_the_terminals_background_under_a_line() {
    let Some(mut strip) = strip_with(["one", "two", "three"], 1) else {
        return;
    };
    let drawing = draw(&mut strip, 1000);
    // The tab is 200 wide from 200: a line two pixels thick along its top,
    // in a grey between the two of the scheme, and the terminal's own
    // background below.
    assert!(all(&drawing.tab_rows(1, 0, 2), LINE));
    assert!(all(&drawing.area(200..210, 2..38), PAPER));
    assert!(all(&drawing.area(390..400, 2..38), PAPER));
    // The tabs beside it are no more than the strip.
    for other in [0, 2] {
        assert!(all(&drawing.tab_rows(other, 0, 2), BAR), "tab {other}");
        let column = drawing.columns(Button::Tab(other));
        assert!(all(
            &drawing.area(column.start..column.start + 10, 0..38),
            BAR
        ));
        assert!(all(&drawing.area(column.end - 10..column.end, 0..38), BAR));
    }
    // Moving to another shows in the same places.
    strip.set_tabs(["one", "two", "three"].map(TabLook::titled), 2);
    let moved = draw(&mut strip, 1000);
    assert!(all(&moved.tab_rows(2, 0, 2), LINE));
    assert!(all(&moved.area(400..410, 2..38), PAPER));
    assert!(all(&moved.tab_rows(1, 0, 2), BAR));
    assert!(all(&moved.area(200..210, 0..38), BAR));
}

#[test]
fn the_title_of_the_active_tab_is_in_the_foreground_and_the_others_are_dimmed() {
    let Some(mut strip) = strip_with(["one", "two", "three"], 1) else {
        return;
    };
    let drawing = draw(&mut strip, 1000);
    for (index, ink, behind) in [(0, DIMMED, BAR), (1, BRIGHT, PAPER), (2, DIMMED, BAR)] {
        let title = drawing.title(index);
        assert!(!all(&title, behind), "tab {index} has no title");
        // Between the colour behind it and that of its ink, with a stroke
        // that comes near the ink.
        let top = brightest(&title);
        assert!(top <= ink & 0xFF, "tab {index}");
        assert!(top > (ink & 0xFF) * 3 / 4, "tab {index} is faint");
    }
}

#[test]
fn a_tab_shows_its_number_before_its_title_and_dimmer_than_it() {
    let Some(mut strip) = strip_with(["one", "two"], 0) else {
        return;
    };
    let drawing = draw(&mut strip, 1000);
    for index in 0..2 {
        let number = drawing.number(index);
        let behind = if index == 0 { PAPER } else { BAR };
        assert!(!all(&number, behind), "tab {index} has no number");
        // Two fifths of the way from what is behind it to the title's ink.
        let ink = if index == 0 { BRIGHT } else { DIMMED } & 0xFF;
        let behind = behind & 0xFF;
        let most = behind + (ink - behind) * 102 / 255 + 1;
        assert!(
            brightest(&number) <= most,
            "tab {index}: {}",
            brightest(&number)
        );
        assert!(
            brightest(&number) > behind + (ink - behind) / 4,
            "tab {index}"
        );
        assert!(brightest(&number) < brightest(&drawing.title(index)));
    }

    // Without the number there is nothing in its box but the title, which
    // starts where it did.
    let Some(mut plain) = strip_in(1.0, &theme()) else {
        return;
    };
    let looks = ["one", "two"].map(|title| TabLook {
        number: false,
        ..TabLook::titled(title)
    });
    plain.set_tabs(looks, 0);
    let without = draw(&mut plain, 1000);
    let tab = without.columns(Button::Tab(0));
    let start = tab.start + 10;
    assert!(!all(&without.area(start..start + 22, 0..38), PAPER));
    assert!(without.tab(0) != drawing.tab(0));
}

#[test]
fn a_title_too_long_is_cut_off_before_the_end_of_its_tab_and_the_button_to_close_it() {
    let Some(mut strip) = strip() else { return };
    let long = "M".repeat(500);
    strip.set_tabs([TabLook::titled(&long), TabLook::titled(&long)], 0);
    let drawing = draw(&mut strip, 1000);
    for index in 0..2 {
        let tab = drawing.columns(Button::Tab(index));
        let behind = if index == 0 { PAPER } else { BAR };
        // From where the title ends, which is where the button to close the
        // tab starts, to the edge of the tab, there is none of it.
        let end = drawing.places.title_end(index).unwrap() as u32;
        assert!(
            all(&drawing.area(end..tab.end, 2..38), behind),
            "tab {index}"
        );
        // And the title reaches there: it ends in an ellipsis in its last
        // cell, which is close to the end.
        let last = drawing.area(end - 16..end, 8..30);
        assert!(!all(&last, behind), "tab {index} is cut short");
    }
    // What is cut off does not show: a longer title looks the same.
    let longer = "M".repeat(900);
    strip.set_tabs([TabLook::titled(&longer), TabLook::titled(&longer)], 0);
    assert!(draw(&mut strip, 1000).pixels == drawing.pixels);
}

#[test]
fn a_title_ends_where_the_tab_does_less_its_padding_when_there_is_no_button_to_close_it() {
    let Some(mut strip) = strip() else { return };
    strip.set_close_buttons(false);
    let long = "M".repeat(500);
    strip.set_tabs([TabLook::titled(&long)], 0);
    let drawing = draw(&mut strip, 1000);
    assert_eq!(drawing.places.title_end(0), Some(190));
    assert!(all(&drawing.area(190..200, 2..38), PAPER));
    assert!(!all(&drawing.area(180..190, 8..30), PAPER));
}

#[test]
fn the_label_of_a_tab_stays_in_its_tab_however_many_there_are() {
    let Some(mut strip) = strip() else { return };
    let long = "W".repeat(40);
    for count in [1, 3, 5, 9, 14, 30] {
        let looks: Vec<TabLook<'_>> = (0..count).map(|_| TabLook::titled(&long)).collect();
        strip.set_tabs(looks, count - 1);
        let drawing = draw(&mut strip, 1000);
        assert_eq!(count_of_marks(&drawing), 0);
        for index in 0..count {
            let tab = drawing.columns(Button::Tab(index));
            if tab.end - tab.start < 12 {
                continue;
            }
            let behind = if index == count - 1 { PAPER } else { BAR };
            // The padding at the right of a tab is as plain as its left, so
            // nothing is drawn beyond where a label may be.
            let padding = drawing.area(tab.end - 10..tab.end, 4..34);
            assert!(all(&padding, behind), "tab {index} of {count}");
        }
    }
}

fn count_of_marks(drawing: &Drawing) -> usize {
    count(&drawing.strip(), MARK)
}

#[test]
fn a_colour_is_a_bar_along_the_bottom_of_its_tab_and_tints_the_one_that_is_shown() {
    let Some(mut strip) = strip() else { return };
    let blue = Rgb(0x02, 0x75, 0xd8);
    let colored = |title| TabLook {
        color: Some(blue),
        ..TabLook::titled(title)
    };
    strip.set_tabs(
        [colored("one"), TabLook::titled("two"), colored("three")],
        0,
    );
    let drawing = draw(&mut strip, 1000);
    // Three pixels along the bottom, the width of the tab.
    for index in [0, 2] {
        assert!(
            all(&drawing.tab_rows(index, 35, 38), pixel(blue)),
            "tab {index}"
        );
    }
    assert!(all(&drawing.area(0..10, 34..35), 0x132a3e));
    assert!(all(&drawing.area(410..420, 34..35), BAR));
    assert!(all(&drawing.tab_rows(1, 35, 38), BAR));
    // The tab that is shown has a fifth of the colour in its background, and
    // the other has none of it.
    assert!(all(&drawing.area(0..10, 2..35), 0x132a3e));
    assert!(all(&drawing.area(400..410, 0..35), BAR));

    // Shown without a colour it is the terminal's own background.
    strip.set_tabs(
        [
            TabLook::titled("one"),
            TabLook::titled("two"),
            colored("three"),
        ],
        0,
    );
    assert!(all(&draw(&mut strip, 1000).area(0..10, 2..38), PAPER));
}

#[test]
fn activity_is_a_bar_above_the_bottom_of_a_tab_that_is_not_shown() {
    let Some(mut strip) = strip() else { return };
    let busy = |title| TabLook {
        activity: true,
        ..TabLook::titled(title)
    };
    strip.set_tabs([busy("one"), busy("two"), TabLook::titled("three")], 1);
    let drawing = draw(&mut strip, 1000);
    // Two pixels thick, four above the bottom, ten from either side.
    assert!(all(&drawing.area(10..190, 32..34), ACTIVITY));
    assert!(all(&drawing.area(0..10, 32..34), BAR));
    assert!(all(&drawing.area(190..200, 32..34), BAR));
    assert!(all(&drawing.area(10..190, 34..38), BAR));
    assert!(all(&drawing.area(10..190, 31..32), BAR));
    // Not on the tab that is shown, and not on the one that has had none.
    assert_eq!(count(&drawing.tab(1), ACTIVITY), 0);
    assert_eq!(count(&drawing.tab(2), ACTIVITY), 0);
}

#[test]
fn progress_is_a_bar_along_the_top_of_a_tab_as_wide_as_the_part_that_is_done() {
    let Some(mut strip) = strip() else { return };
    let working = |title, progress| TabLook {
        progress: Some(progress),
        ..TabLook::titled(title)
    };
    strip.set_tabs(
        [
            working("one", Progress::Percent(25)),
            working("two", Progress::Percent(100)),
            working("three", Progress::Indeterminate),
            working("four", Progress::Percent(0)),
            working("five", Progress::Percent(250)),
        ],
        1,
    );
    let drawing = draw(&mut strip, 1400);
    let tab = |index| drawing.columns(Button::Tab(index));
    // A quarter of a tab of 200, three pixels thick, from its left edge.
    assert!(all(&drawing.area(0..50, 0..3), BLUE));
    assert!(all(&drawing.area(50..200, 0..3), BAR));
    assert!(all(&drawing.area(0..200, 3..4), BAR));
    // All of the tab that is shown, over the line along its top.
    assert!(all(&drawing.area(tab(1), 0..3), BLUE));
    assert!(all(&drawing.area(tab(1), 3..4), PAPER));
    // The bar of a task of no known length is a part of the tab that does
    // not move.
    let range = tab(2);
    assert!(all(
        &drawing.area(range.start..range.start + 60, 0..3),
        BLUE
    ));
    assert!(all(&drawing.area(range.start + 60..range.end, 0..3), BAR));
    // None of the first, and all of the last, which is not more than all.
    assert!(all(&drawing.area(tab(3), 0..3), BAR));
    assert!(all(&drawing.area(tab(4), 0..3), BLUE));
}

#[test]
fn the_button_to_close_a_tab_is_where_the_pointer_is() {
    let Some(mut strip) = strip_with(["one", "two", "three"], 1) else {
        return;
    };
    let nowhere = draw(&mut strip, 1000);
    // 26 pixels square, three from the right of its tab, two from the top.
    let square = |drawing: &Drawing, tab: u32| drawing.area(tab + 171..tab + 197, 2..28);
    let blank = |drawing: &Drawing, tab: u32, behind| all(&square(drawing, tab), behind);
    assert!(blank(&nowhere, 0, BAR) && blank(&nowhere, 400, BAR));
    assert!(blank(&nowhere, 200, PAPER));

    // On the pointer's tab, a cross in the ink of its title.
    strip.mark(Some((Button::Tab(1), Look::Hover)));
    let on_active = draw(&mut strip, 1000);
    assert!(count(&square(&on_active, 200), BRIGHT) >= 10);
    assert!(blank(&on_active, 0, BAR) && blank(&on_active, 400, BAR));
    strip.mark(Some((Button::Tab(2), Look::Hover)));
    let on_other = draw(&mut strip, 1000);
    assert!(count(&square(&on_other, 400), DIMMED) >= 10);
    assert!(blank(&on_other, 200, PAPER));
    // The cross is in the middle of its square, on whole pixels.
    let cross = on_other.area(400 + 171 + 8..400 + 171 + 18, 2 + 8..2 + 18);
    assert_eq!(count(&cross, DIMMED), 20);

    // On the button itself the tab goes darker, and darker still when it is
    // held down. A pixel in a corner of it has nothing else.
    strip.mark(Some((Button::TabClose(1), Look::Hover)));
    let hovered = draw(&mut strip, 1000);
    assert_eq!(hovered.at(371, 2), 0x141414);
    assert_eq!(hovered.at(396, 27), 0x141414);
    assert_eq!(hovered.at(370, 2), PAPER);
    assert_eq!(hovered.at(371, 28), PAPER);
    assert!(count(&square(&hovered, 200), BRIGHT) >= 10);
    strip.mark(Some((Button::TabClose(1), Look::Pressed)));
    assert_eq!(draw(&mut strip, 1000).at(371, 2), 0x111111);
    // On an inactive tab it is darker than the strip.
    strip.mark(Some((Button::TabClose(2), Look::Hover)));
    assert_eq!(draw(&mut strip, 1000).at(571, 2), 0x0b0b0b);
}

#[test]
fn a_pinned_tab_shows_a_pin_where_the_cross_would_be_and_no_cross() {
    let Some(mut strip) = strip() else { return };
    let pinned = |title| TabLook {
        pinned: true,
        ..TabLook::titled(title)
    };
    strip.set_tabs([TabLook::titled("one"), pinned("two"), pinned("three")], 1);
    let nowhere = draw(&mut strip, 1000);
    // 26 pixels square, three from the right of its tab, two from the top.
    let square = |drawing: &Drawing, tab: u32| drawing.area(tab + 171..tab + 197, 2..28);
    // The pin is there without the pointer, in the ink of the title, and
    // the tab that is not pinned has nothing there.
    assert!(all(&square(&nowhere, 0), BAR));
    assert!(count(&square(&nowhere, 200), BRIGHT) >= 10);
    assert!(count(&square(&nowhere, 400), DIMMED) >= 10);
    // It is the pin of the icon, in the middle of its square, on whole
    // pixels: a cap of five, a plate of nine and a needle of one.
    let pin = nowhere.area(400 + 171 + 8..400 + 171 + 18, 2 + 8..2 + 18);
    assert_eq!(count(&pin, DIMMED), 5 + 5 + 3 + 3 + 3 + 9 + 3);

    // The pointer on the tab makes no cross of it, nor does it go darker
    // where the button would be: there is none.
    strip.mark(Some((Button::Tab(1), Look::Hover)));
    let on_it = draw(&mut strip, 1000);
    assert_eq!(square(&on_it, 200), square(&nowhere, 200));
    // The cross is drawn for the tab that is not pinned all the same.
    strip.mark(Some((Button::Tab(0), Look::Hover)));
    assert!(count(&square(&draw(&mut strip, 1000), 0), DIMMED) >= 10);
}

#[test]
fn the_place_of_the_pin_is_a_place_on_its_tab_and_not_a_button_that_closes_it() {
    let Some(mut strip) = strip() else { return };
    let pinned = TabLook {
        pinned: true,
        ..TabLook::titled("one")
    };
    strip.set_size(1000, strip.metrics().height + BELOW);
    strip.set_tabs([pinned, TabLook::titled("two")], 0);
    // Where the button to close the first tab and the second would be.
    assert_eq!(strip.part_at(180, 10), Some(Part::Button(Button::Tab(0))));
    assert_eq!(
        strip.part_at(380, 10),
        Some(Part::Button(Button::TabClose(1)))
    );
    // A tab that is let go has its button again.
    strip.set_tabs(["one", "two"].map(TabLook::titled), 0);
    assert_eq!(
        strip.part_at(180, 10),
        Some(Part::Button(Button::TabClose(0)))
    );
}

#[test]
fn a_strip_told_it_has_no_buttons_to_close_tabs_draws_none() {
    let Some(mut strip) = strip_with(["one", "two"], 0) else {
        return;
    };
    strip.mark(Some((Button::Tab(0), Look::Hover)));
    let with = draw(&mut strip, 1000);
    strip.set_close_buttons(false);
    assert!(strip.is_stale());
    let without = draw(&mut strip, 1000);
    assert!(with.pixels != without.pixels);
    assert_eq!(count(&without.area(171..197, 2..28), BRIGHT), 0);
    // And the place is the tab's.
    assert_eq!(strip.part_at(180, 10), Some(Part::Button(Button::Tab(0))));
    strip.set_close_buttons(true);
    assert_eq!(
        strip.part_at(180, 10),
        Some(Part::Button(Button::TabClose(0)))
    );
}

#[test]
fn a_tab_too_narrow_for_its_button_to_close_it_has_none_to_draw() {
    let Some(mut strip) = strip() else { return };
    let titles = ["a"; 20];
    strip.set_tabs(titles.map(TabLook::titled), 0);
    strip.mark(Some((Button::Tab(3), Look::Hover)));
    let drawing = draw(&mut strip, 1000);
    // 20 tabs of 33 pixels: the pointer on one changes nothing but its look.
    let with_none = {
        strip.mark(None);
        draw(&mut strip, 1000)
    };
    assert!(drawing.pixels == with_none.pixels);
}

#[test]
fn the_buttons_after_the_tabs_have_an_icon_and_go_darker_under_the_pointer() {
    let Some(mut strip) = strip_with(["one"], 0) else {
        return;
    };
    // Three quarters of the way from the strip to its text.
    let icon = 0x808080;
    let drawing = draw(&mut strip, 1000);
    for button in [Button::NewTab, Button::Profiles, Button::Settings] {
        let pixels = drawing.button(button);
        assert_eq!(pixels.len(), 38 * 38);
        assert!(count(&pixels, icon) >= 20, "{button:?}");
        assert_eq!(
            count(&pixels, BAR) + count(&pixels, icon),
            pixels.len(),
            "{button:?}"
        );
    }
    // The plus is two lines of 14 by 2 pixels crossing in the middle of
    // the button, 12 pixels from each side of it.
    let plus = drawing.columns(Button::NewTab);
    assert_eq!(
        count(
            &drawing.area(plus.start + 12..plus.start + 26, 12..26),
            icon
        ),
        52
    );
    assert!(all(&drawing.area(plus.start..plus.start + 12, 0..38), BAR));

    for (button, hover, pressed) in [
        (Button::NewTab, 0x0b0b0b, 0x0a0a0a),
        (Button::Profiles, 0x0b0b0b, 0x0a0a0a),
        (Button::Settings, 0x0b0b0b, 0x0a0a0a),
    ] {
        strip.mark(Some((button, Look::Hover)));
        let on = draw(&mut strip, 1000);
        let columns = on.columns(button);
        assert_eq!(on.at(columns.start, 0), hover, "{button:?}");
        assert_eq!(on.at(columns.end - 1, 37), hover, "{button:?}");
        // The icon is as it was, and nothing else is set apart.
        assert!(count(&on.button(button), icon) >= 20);
        strip.mark(Some((button, Look::Pressed)));
        assert_eq!(
            draw(&mut strip, 1000).at(columns.start, 0),
            pressed,
            "{button:?}"
        );
    }
    strip.mark(None);
    assert!(draw(&mut strip, 1000).pixels == drawing.pixels);
}

#[test]
fn the_window_buttons_are_set_apart_as_they_were() {
    let Some(mut strip) = strip_with(["one"], 0) else {
        return;
    };
    let plain = draw(&mut strip, 1000);
    for button in Button::FROM_RIGHT {
        let pixels = plain.button(button);
        assert_eq!(
            count(&pixels, BAR) + count(&pixels, 0xa6a6a6),
            pixels.len(),
            "{button:?}"
        );
    }
    // Lighter under the pointer, toward the colour of the icon.
    strip.mark(Some((Button::Minimize, Look::Hover)));
    let hovered = draw(&mut strip, 1000);
    let behind = hovered.at(hovered.columns(Button::Minimize).start, 0);
    assert!(behind > BAR && behind < 0xa6a6a6, "{behind:06x}");
    strip.mark(Some((Button::Minimize, Look::Pressed)));
    let pressed = draw(&mut strip, 1000);
    assert!(pressed.at(pressed.columns(Button::Minimize).start, 0) > behind);
    // The close button goes red, with a white cross.
    strip.mark(Some((Button::Close, Look::Hover)));
    let closing = draw(&mut strip, 1000);
    let close = closing.button(Button::Close);
    assert_eq!(
        count(&close, 0xc42b1c) + count(&close, 0xffffff),
        close.len()
    );
    // The maximise button shows a window that is put back.
    strip.mark(None);
    let before = draw(&mut strip, 1000).button(Button::Maximize);
    strip.set_maximized(true);
    assert!(draw(&mut strip, 1000).button(Button::Maximize) != before);
}

#[test]
fn a_tab_that_is_not_there_is_not_shown_active() {
    let Some(mut strip) = strip_with(["one", "two"], 7) else {
        return;
    };
    let drawing = draw(&mut strip, 1000);
    assert_eq!(count(&drawing.strip(), MARK), 0);
    // Nothing is set apart: no line along the top of any tab.
    assert!(all(&drawing.area(0..400, 0..2), BAR));
    assert!(all(&drawing.area(0..10, 0..38), BAR));
}

#[test]
fn the_strip_says_where_a_tab_is_across() {
    let Some(strip) = strip_with(["one", "two", "three"], 0) else {
        return;
    };
    let mut strip = strip;
    let height = strip.metrics().height;
    strip.set_size(1000, height);
    // Along the strip only: where it is down it does not say.
    for y in [0.0, 19.0, 500.0] {
        assert_eq!(strip.across_tab(1, 200.0, y), Some(0.0));
        assert_eq!(strip.across_tab(1, 300.0, y), Some(0.5));
        assert_eq!(strip.across_tab(1, 400.0, y), Some(1.0));
        assert_eq!(strip.across_tab(1, 100.0, y), Some(-0.5));
        assert_eq!(strip.across_tab(3, 100.0, y), None);
    }
    // Tabs that have no width have no middle.
    let mut crowded = strip_with(["a"; 700], 0).unwrap();
    crowded.set_size(1000, height);
    assert_eq!(crowded.across_tab(5, 0.0, 19.0), None);
}

#[test]
fn what_a_place_is_agrees_with_where_things_are_drawn() {
    let Some(mut strip) = strip_with(["one", "two", "three"], 0) else {
        return;
    };
    let drawing = draw(&mut strip, 1000);
    let part = |x: u32, y: u32| strip.part_at(x, y);
    assert_eq!(part(10, 10), Some(Part::Button(Button::Tab(0))));
    assert_eq!(part(610, 10), Some(Part::Button(Button::NewTab)));
    assert_eq!(part(650, 10), Some(Part::Button(Button::Profiles)));
    assert_eq!(part(700, 10), Some(Part::Grip));
    assert_eq!(part(830, 10), Some(Part::Button(Button::Settings)));
    assert_eq!(part(980, 10), Some(Part::Button(Button::Close)));
    assert_eq!(part(980, 38), None);
    let tab = drawing.columns(Button::Tab(2));
    assert_eq!(part(tab.start, 0), Some(Part::Button(Button::Tab(2))));
}

#[test]
fn the_strip_has_to_be_drawn_again_only_when_something_it_shows_changed() {
    let Some(mut strip) = strip() else { return };
    assert!(strip.is_stale(), "never drawn");
    let looks = || ["one", "two", "three"].map(TabLook::titled);
    strip.set_tabs(looks(), 1);
    draw(&mut strip, 1000);
    assert!(!strip.is_stale());

    // Told what it shows already, it is not stale.
    strip.set_tabs(looks(), 1);
    strip.set_size(1000, 38 + BELOW);
    strip.set_close_buttons(true);
    strip.set_maximized(false);
    strip.mark(None);
    assert!(!strip.is_stale());

    // What is changed, and what it is called.
    type Case<'a> = (&'a str, Box<dyn Fn(&mut Strip) + 'a>);
    let changes: Vec<Case<'_>> = vec![
        ("the active tab", Box::new(|s| s.set_tabs(looks(), 2))),
        (
            "a title",
            Box::new(|s| {
                let mut tabs = looks();
                tabs[0].title = "uno";
                s.set_tabs(tabs, 1);
            }),
        ),
        (
            "a number",
            Box::new(|s| {
                let mut tabs = looks();
                tabs[1].number = false;
                s.set_tabs(tabs, 1);
            }),
        ),
        (
            "a colour",
            Box::new(|s| {
                let mut tabs = looks();
                tabs[2].color = Some(Rgb(1, 2, 3));
                s.set_tabs(tabs, 1);
            }),
        ),
        (
            "activity",
            Box::new(|s| {
                let mut tabs = looks();
                tabs[0].activity = true;
                s.set_tabs(tabs, 1);
            }),
        ),
        (
            "a pin",
            Box::new(|s| {
                let mut tabs = looks();
                tabs[1].pinned = true;
                s.set_tabs(tabs, 1);
            }),
        ),
        (
            "progress",
            Box::new(|s| {
                let mut tabs = looks();
                tabs[2].progress = Some(Progress::Percent(3));
                s.set_tabs(tabs, 1);
            }),
        ),
        (
            "fewer tabs",
            Box::new(|s| s.set_tabs(looks().into_iter().take(2), 1)),
        ),
        (
            "more tabs",
            Box::new(|s| {
                let more = looks().into_iter().chain([TabLook::titled("four")]);
                s.set_tabs(more, 1);
            }),
        ),
        (
            "the buttons to close",
            Box::new(|s| s.set_close_buttons(false)),
        ),
        (
            "the pointer",
            Box::new(|s| s.mark(Some((Button::NewTab, Look::Hover)))),
        ),
        ("the width", Box::new(|s| s.set_size(900, 38 + BELOW))),
        ("the height", Box::new(|s| s.set_size(1000, 400))),
        ("maximising", Box::new(|s| s.set_maximized(true))),
        ("the scale", Box::new(|s| s.set_scale(1.5).unwrap())),
    ];
    for (what, change) in changes {
        let mut strip = Strip::new(1.0, usual_fonts().unwrap(), &theme()).unwrap();
        strip.set_tabs(looks(), 1);
        draw(&mut strip, 1000);
        change(&mut strip);
        assert!(strip.is_stale(), "{what} does not show");
        // And a draw puts it right.
        let width = strip.width;
        draw(&mut strip, width);
        assert!(!strip.is_stale(), "{what} is still not drawn");
    }
}

#[test]
fn a_change_that_looks_the_same_is_not_one() {
    let Some(mut strip) = strip() else { return };
    strip.set_tabs([TabLook::titled("a")], 0);
    draw(&mut strip, 1000);
    // The same words from other memory.
    let again = String::from("a");
    strip.set_tabs([TabLook::titled(&again)], 0);
    assert!(!strip.is_stale());
    strip.mark(Some((Button::Tab(0), Look::Hover)));
    draw(&mut strip, 1000);
    strip.mark(Some((Button::Tab(0), Look::Hover)));
    assert!(!strip.is_stale());
}

#[test]
fn a_strip_of_any_width_and_scale_draws_without_leaving_its_pixels() {
    let Some(mut strip) = strip() else { return };
    let titles = [
        "alpha",
        "beta",
        "a title that is much too long to fit anywhere at all",
    ];
    strip.set_tabs(titles.map(TabLook::titled), 1);
    strip.mark(Some((Button::Tab(1), Look::Hover)));
    for scale in [1.0, 1.25, 2.0, 3.0] {
        strip.set_scale(scale).unwrap();
        for width in [0u32, 1, 30, 138, 176, 300, 332, 500, 1000, 3000] {
            let width = (f64::from(width) * scale) as u32;
            if width == 0 {
                strip.set_size(0, 0);
                strip.draw(&mut Canvas::new(&mut [], 0, 0));
                continue;
            }
            let drawing = draw(&mut strip, width);
            assert!(all(&drawing.below(), MARK), "at {width} and {scale}");
            assert_eq!(count_of_marks(&drawing), 0, "at {width} and {scale}");
        }
    }
}

mod positions;
