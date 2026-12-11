//! Tests of the renderer as a whole: cells in, pixels out.
//!
//! They draw with the system font and are skipped, with a message, on a
//! machine that has none. The few that are about a character the font lacks
//! draw with fonts made for them, and need none installed.

use std::path::Path;

use ferterm_core::{Attrs, Cell, Color, CursorShape};

use super::fonts::tests::{font_drawing, system_fonts};
use super::fonts::{Fallbacks, Font};
use super::*;

/// A colour that nothing here draws, so that a pixel still holding it has not
/// been written.
const UNTOUCHED: u32 = 0x00FE_01FD;

const RED: Rgb = Rgb(255, 0, 0);
const GREEN: Rgb = Rgb(0, 255, 0);
const BLUE: Rgb = Rgb(0, 0, 255);

/// A renderer at an everyday size.
fn renderer() -> Option<Renderer> {
    renderer_at(16.0)
}

/// A renderer whose strokes are several pixels thick, so that some pixels of
/// a letter are exactly the foreground colour rather than a blend.
fn large_renderer() -> Option<Renderer> {
    renderer_at(48.0)
}

fn renderer_at(font_px: f32) -> Option<Renderer> {
    let renderer = Renderer::new(system_fonts()?, font_px, Theme::default());
    Some(renderer.expect("the system font is usable"))
}

fn letter(ch: char) -> Cell {
    Cell {
        ch,
        ..Cell::default()
    }
}

fn colored(ch: char, fg: Rgb, bg: Rgb) -> Cell {
    Cell {
        ch,
        fg: Color::Rgb(fg.0, fg.1, fg.2),
        bg: Color::Rgb(bg.0, bg.1, bg.2),
        attrs: Attrs::empty(),
    }
}

fn with(cell: Cell, attrs: Attrs) -> Cell {
    Cell {
        attrs: cell.attrs | attrs,
        ..cell
    }
}

/// A rectangle of a `Screen`, in pixels.
#[derive(Clone, Copy, Debug)]
struct Area {
    x: u32,
    y: u32,
    width: u32,
    height: u32,
}

/// The area of `span` cells starting at column `col` of row `row`, on a
/// screen whose cell grid starts at its top-left corner.
fn cells_at(renderer: &Renderer, col: u32, row: u32, span: u32) -> Area {
    let (width, height) = renderer.cell_size();
    Area {
        x: col * width,
        y: row * height,
        width: span * width,
        height,
    }
}

/// Pixels to draw on and then examine.
struct Screen {
    pixels: Vec<u32>,
    width: u32,
    height: u32,
}

impl Screen {
    fn new(width: u32, height: u32) -> Screen {
        Screen {
            pixels: vec![UNTOUCHED; (width * height) as usize],
            width,
            height,
        }
    }

    /// A screen of `cols` by `rows` cells with `cells` drawn from column
    /// `col` of row `row`.
    fn showing(
        renderer: &mut Renderer,
        cols: u32,
        rows: u32,
        col: u32,
        row: u32,
        cells: &[Cell],
    ) -> Screen {
        let (width, height) = renderer.cell_size();
        let mut screen = Screen::new(cols * width, rows * height);
        let (x, y) = ((col * width) as i32, (row * height) as i32);
        renderer.draw_cells(&mut screen.canvas(), x, y, cells);
        screen
    }

    fn canvas(&mut self) -> Canvas<'_> {
        Canvas::new(&mut self.pixels, self.width, self.height)
    }

    fn at(&self, x: u32, y: u32) -> u32 {
        self.pixels[(y * self.width + x) as usize]
    }

    /// The colours in `area`, row by row. Decodes pixels independently of
    /// the canvas, to pin the format down.
    fn colors(&self, area: Area) -> Vec<Rgb> {
        let rows = area.y..area.y + area.height;
        let columns = area.x..area.x + area.width;
        rows.flat_map(|y| columns.clone().map(move |x| (x, y)))
            .map(|(x, y)| self.at(x, y))
            .map(|pixel| Rgb((pixel >> 16) as u8, (pixel >> 8) as u8, pixel as u8))
            .collect()
    }

    /// Whether every pixel outside `area` is as it was before drawing.
    fn is_untouched_outside(&self, area: Area) -> bool {
        let inside = |x, y| {
            (area.x..area.x + area.width).contains(&x)
                && (area.y..area.y + area.height).contains(&y)
        };
        (0..self.height)
            .flat_map(|y| (0..self.width).map(move |x| (x, y)))
            .all(|(x, y)| inside(x, y) || self.at(x, y) == UNTOUCHED)
    }

    /// The rows of `area`, counted from its top, in which every pixel is
    /// `color`.
    fn solid_rows(&self, area: Area, color: Rgb) -> Vec<u32> {
        let colors = self.colors(area);
        let rows = colors.chunks(area.width as usize).zip(0..);
        rows.filter(|(row, _)| row.iter().all(|&pixel| pixel == color))
            .map(|(_, index)| index)
            .collect()
    }

    /// The columns of `area`, counted from its left, in which every pixel is
    /// `color`.
    fn solid_columns(&self, area: Area, color: Rgb) -> Vec<u32> {
        let colors = self.colors(area);
        let is_solid = |column: &u32| {
            let mut pixels = colors
                .iter()
                .skip(*column as usize)
                .step_by(area.width as usize);
            pixels.all(|&pixel| pixel == color)
        };
        (0..area.width).filter(is_solid).collect()
    }
}

/// Whether `pixel` is closer to `ink` than to `paper`: more glyph than
/// background.
fn is_mostly_ink(pixel: Rgb, ink: Rgb, paper: Rgb) -> bool {
    let distance = |a: Rgb, b: Rgb| {
        let channel = |a: u8, b: u8| u32::from(a.abs_diff(b)).pow(2);
        channel(a.0, b.0) + channel(a.1, b.1) + channel(a.2, b.2)
    };
    distance(pixel, ink) < distance(pixel, paper)
}

/// Whether anything was drawn over a background of `paper`.
fn has_ink(colors: &[Rgb], paper: Rgb) -> bool {
    colors.iter().any(|&pixel| pixel != paper)
}

#[test]
fn the_cell_size_is_sane_and_stable() {
    let Some(mut renderer) = renderer() else {
        return;
    };
    let (width, height) = renderer.cell_size();
    // Around half an em wide and somewhat over one em tall, at 16 pixels per em.
    assert!((6..=12).contains(&width), "width {width}");
    assert!((16..=26).contains(&height), "height {height}");

    let screen = Screen::showing(&mut renderer, 4, 1, 0, 0, &[letter('a'), letter('b')]);
    assert_eq!(renderer.cell_size(), (width, height));
    assert_eq!(screen.width, 4 * width);

    let Some(another) = renderer_at(16.0) else {
        return;
    };
    assert_eq!(another.cell_size(), (width, height));
}

#[test]
fn a_space_is_all_background() {
    let Some(mut renderer) = renderer() else {
        return;
    };
    let screen = Screen::showing(&mut renderer, 3, 3, 1, 1, &[Cell::default()]);
    let cell = cells_at(&renderer, 1, 1, 1);
    let background = renderer.theme().background;
    assert!(screen.colors(cell).iter().all(|&pixel| pixel == background));
    assert!(screen.is_untouched_outside(cell));
}

#[test]
fn a_letter_is_drawn_in_the_foreground_and_stays_in_its_cell() {
    let Some(mut renderer) = renderer() else {
        return;
    };
    let (foreground, background) = (renderer.theme().foreground, renderer.theme().background);
    let styles = [
        Attrs::empty(),
        Attrs::BOLD,
        Attrs::ITALIC,
        Attrs::BOLD | Attrs::ITALIC,
    ];
    // Wide, tall, low and slanted letters, which are the likeliest to stray.
    for ch in "MWgj@|_/Åf".chars() {
        for style in styles {
            let screen = Screen::showing(&mut renderer, 3, 3, 1, 1, &[with(letter(ch), style)]);
            let cell = cells_at(&renderer, 1, 1, 1);
            let colors = screen.colors(cell);
            assert!(has_ink(&colors, background), "{ch:?} {style:?} left no ink");
            assert!(
                screen.is_untouched_outside(cell),
                "{ch:?} {style:?} strayed"
            );
            // Thin strokes may be faint at this size, but a heavy letter's are not.
            if ch == 'M' {
                let mostly_ink = |&pixel: &Rgb| is_mostly_ink(pixel, foreground, background);
                assert!(colors.iter().any(mostly_ink), "{style:?} is too faint");
            }
        }
    }
}

#[test]
fn full_ink_is_exactly_the_foreground_colour() {
    let Some(mut renderer) = large_renderer() else {
        return;
    };
    let cases = [
        (Color::Default, renderer.theme().foreground),
        (Color::Indexed(2), renderer.theme().ansi[2]),
        (Color::Indexed(12), renderer.theme().ansi[12]),
        (Color::Indexed(160), Rgb(215, 0, 0)),
        (Color::Indexed(240), Rgb(88, 88, 88)),
        (Color::Rgb(250, 128, 3), Rgb(250, 128, 3)),
    ];
    for (color, expected) in cases {
        let cell = Cell {
            fg: color,
            ..letter('M')
        };
        let screen = Screen::showing(&mut renderer, 1, 1, 0, 0, &[cell]);
        let colors = screen.colors(cells_at(&renderer, 0, 0, 1));
        assert!(colors.contains(&expected), "{color:?}");
    }
}

#[test]
fn backgrounds_resolve_every_kind_of_colour() {
    let Some(mut renderer) = renderer() else {
        return;
    };
    let cases = [
        (Color::Default, renderer.theme().background),
        (Color::Indexed(0), renderer.theme().ansi[0]),
        (Color::Indexed(1), renderer.theme().ansi[1]),
        (Color::Indexed(15), renderer.theme().ansi[15]),
        (Color::Indexed(16), Rgb(0, 0, 0)),
        (Color::Indexed(21), Rgb(0, 0, 255)),
        (Color::Indexed(196), Rgb(255, 0, 0)),
        (Color::Indexed(231), Rgb(255, 255, 255)),
        (Color::Indexed(232), Rgb(8, 8, 8)),
        (Color::Indexed(255), Rgb(238, 238, 238)),
        (Color::Rgb(1, 2, 3), Rgb(1, 2, 3)),
    ];
    for (color, expected) in cases {
        let cell = Cell {
            bg: color,
            ..Cell::default()
        };
        let screen = Screen::showing(&mut renderer, 1, 1, 0, 0, &[cell]);
        let colors = screen.colors(cells_at(&renderer, 0, 0, 1));
        assert!(colors.iter().all(|&pixel| pixel == expected), "{color:?}");
    }
}

#[test]
fn pixels_hold_red_in_the_high_byte_and_blue_in_the_low() {
    let Some(mut renderer) = renderer() else {
        return;
    };
    let cell = colored(' ', GREEN, Rgb(0x12, 0x34, 0x56));
    let screen = Screen::showing(&mut renderer, 1, 1, 0, 0, &[cell]);
    assert!(screen.pixels.iter().all(|&pixel| pixel == 0x0012_3456));
}

#[test]
fn inverse_swaps_foreground_and_background() {
    let Some(mut renderer) = large_renderer() else {
        return;
    };
    let cell = cells_at(&renderer, 0, 0, 1);

    let plain = Screen::showing(&mut renderer, 1, 1, 0, 0, &[colored(' ', RED, BLUE)]);
    assert!(plain.colors(cell).iter().all(|&pixel| pixel == BLUE));
    let inverse = with(colored(' ', RED, BLUE), Attrs::INVERSE);
    let inverse = Screen::showing(&mut renderer, 1, 1, 0, 0, &[inverse]);
    assert!(inverse.colors(cell).iter().all(|&pixel| pixel == RED));

    // With a letter, each drawing is the other with the two colours exchanged.
    let plain = Screen::showing(&mut renderer, 1, 1, 0, 0, &[colored('M', RED, BLUE)]);
    let inverse = with(colored('M', BLUE, RED), Attrs::INVERSE);
    let inverse = Screen::showing(&mut renderer, 1, 1, 0, 0, &[inverse]);
    assert_eq!(plain.pixels, inverse.pixels);
    let count = |color| {
        plain
            .colors(cell)
            .iter()
            .filter(|&&pixel| pixel == color)
            .count()
    };
    assert!(count(RED) > 0, "no ink");
    assert!(count(BLUE) > count(RED), "more ink than background");
}

#[test]
fn dim_moves_the_foreground_toward_the_background() {
    let Some(mut renderer) = large_renderer() else {
        return;
    };
    let (white, black) = (Rgb(255, 255, 255), Rgb(0, 0, 0));
    let dim = with(colored('M', white, black), Attrs::DIM);
    let screen = Screen::showing(&mut renderer, 1, 1, 0, 0, &[dim]);
    let brightest = screen
        .colors(cells_at(&renderer, 0, 0, 1))
        .into_iter()
        .max_by_key(|pixel| pixel.0);
    let dimmed = white.mix(black, DIM_AMOUNT);
    assert_eq!(brightest, Some(dimmed));
    assert!(dimmed.0 < 255 && dimmed.0 > 128, "{dimmed:?}");
}

#[test]
fn hidden_text_shows_only_its_background() {
    let Some(mut renderer) = renderer() else {
        return;
    };
    let attrs = Attrs::HIDDEN | Attrs::UNDERLINE | Attrs::STRIKETHROUGH | Attrs::BOLD;
    let hidden = with(colored('M', RED, BLUE), attrs);
    let screen = Screen::showing(&mut renderer, 3, 1, 1, 0, &[hidden]);
    let cell = cells_at(&renderer, 1, 0, 1);
    assert!(screen.colors(cell).iter().all(|&pixel| pixel == BLUE));
    assert!(screen.is_untouched_outside(cell));
}

#[test]
fn underline_and_strikethrough_are_lines_across_the_cell() {
    let Some(mut renderer) = renderer() else {
        return;
    };
    let (_, cell_height) = renderer.cell_size();
    let cell = cells_at(&renderer, 0, 0, 1);
    let rows_of = |renderer: &mut Renderer, attrs| {
        let screen = Screen::showing(
            renderer,
            1,
            1,
            0,
            0,
            &[with(colored(' ', RED, BLUE), attrs)],
        );
        let lines = screen.solid_rows(cell, RED);
        // Everything that is not line is background.
        assert_eq!(
            lines.len() + screen.solid_rows(cell, BLUE).len(),
            cell_height as usize
        );
        lines
    };
    let underline = rows_of(&mut renderer, Attrs::UNDERLINE);
    let strikethrough = rows_of(&mut renderer, Attrs::STRIKETHROUGH);
    let both = rows_of(&mut renderer, Attrs::UNDERLINE | Attrs::STRIKETHROUGH);

    assert!(
        !underline.is_empty() && underline.len() <= 2,
        "{underline:?}"
    );
    assert_eq!(underline.len(), strikethrough.len());
    // The strikethrough is in the upper part of the letters' body, the
    // underline below it and above the bottom of the cell.
    assert!(strikethrough[0] > cell_height / 4, "{strikethrough:?}");
    assert!(strikethrough.last() < underline.first());
    assert!(underline[0] > cell_height / 2 && *underline.last().unwrap() < cell_height);
    assert_eq!(both, [strikethrough, underline].concat());
}

#[test]
fn bold_text_uses_the_bold_face() {
    let Some(fonts) = system_fonts() else { return };
    if fonts.bold.is_none() {
        eprintln!("skipped: the system family has no bold face");
        return;
    }
    let mut renderer =
        Renderer::new(fonts, 16.0, Theme::default()).expect("the system font is usable");
    let regular = Screen::showing(&mut renderer, 1, 1, 0, 0, &[letter('M')]);
    let bold = Screen::showing(&mut renderer, 1, 1, 0, 0, &[with(letter('M'), Attrs::BOLD)]);
    assert_ne!(regular.pixels, bold.pixels);
}

#[test]
fn a_wide_character_covers_two_cells() {
    let Some(mut renderer) = renderer() else {
        return;
    };
    // The spacer's own colours are not used: the pair is one character.
    let wide = with(colored('W', RED, BLUE), Attrs::WIDE);
    let spacer = with(colored(' ', GREEN, GREEN), Attrs::WIDE_SPACER);
    let screen = Screen::showing(&mut renderer, 4, 3, 1, 1, &[wide, spacer]);

    assert!(screen.is_untouched_outside(cells_at(&renderer, 1, 1, 2)));
    for half in [cells_at(&renderer, 1, 1, 1), cells_at(&renderer, 2, 1, 1)] {
        let colors = screen.colors(half);
        assert!(has_ink(&colors, BLUE), "{half:?} has no ink");
        assert!(colors.contains(&BLUE), "{half:?} has no background");
        assert!(
            !colors.contains(&GREEN),
            "{half:?} was drawn as a cell of its own"
        );
    }
}

#[test]
fn a_character_the_font_lacks_is_borrowed_and_kept_inside_its_cells() {
    // A family with nothing but its box for what it lacks, and a font to
    // borrow from whose glyphs are far too large for a cell of 10 by 20:
    // twice as wide as two cells, reaching well above and below a line.
    let huge = [-500, -900, 2500, 1900];
    let lender = font_drawing(500, &[('\u{2713}', 2000, huge), ('\u{4E2D}', 2000, huge)]);
    let fonts = Fonts {
        fallbacks: Fallbacks::holding(&[Font::holding(&lender)]),
        ..Fonts::only(Font::holding(&font_drawing(500, &[])))
    };
    let mut renderer = Renderer::new(fonts, 20.0, Theme::default()).expect("a usable font");
    assert_eq!(renderer.cell_size(), (10, 20));

    let narrow = [colored('\u{2713}', RED, BLUE)];
    let wide = [
        with(colored('\u{4E2D}', RED, BLUE), Attrs::WIDE),
        with(colored(' ', RED, BLUE), Attrs::WIDE_SPACER),
    ];
    let missing = [colored('\u{2714}', RED, BLUE)];
    for (cells, span) in [(&narrow[..], 1), (&wide[..], 2)] {
        let screen = Screen::showing(&mut renderer, 4, 3, 1, 1, cells);
        let area = cells_at(&renderer, 1, 1, span);
        assert!(screen.is_untouched_outside(area), "{span}");
        // Its ink is made to fit: it reaches both sides of its cells, and
        // the box that stands for a missing character is not what shows.
        let colors = screen.colors(area);
        assert!(!screen.solid_rows(area, RED).is_empty(), "{span}");
        let boxed = Screen::showing(&mut renderer, 4, 3, 1, 1, &missing);
        assert_ne!(colors, boxed.colors(area), "{span}");
        assert!(boxed.solid_rows(area, RED).is_empty());
    }
}

#[test]
fn a_real_wide_glyph_reaches_into_its_second_cell() {
    // The fonts `system_monospace` picks have no double-width glyphs. MS
    // Gothic does, and its Latin glyphs are half as wide as its CJK ones.
    let Ok(fonts) = Fonts::from_file(Path::new(r"C:\Windows\Fonts\msgothic.ttc")) else {
        eprintln!("skipped: MS Gothic is not installed");
        return;
    };
    let mut renderer = Renderer::new(fonts, 16.0, Theme::default()).expect("MS Gothic is usable");
    let wide = with(colored('漢', RED, BLUE), Attrs::WIDE);
    let spacer = with(colored(' ', RED, BLUE), Attrs::WIDE_SPACER);
    let screen = Screen::showing(&mut renderer, 4, 3, 1, 1, &[wide, spacer]);

    assert!(screen.is_untouched_outside(cells_at(&renderer, 1, 1, 2)));
    for half in [cells_at(&renderer, 1, 1, 1), cells_at(&renderer, 2, 1, 1)] {
        assert!(has_ink(&screen.colors(half), BLUE), "{half:?} has no ink");
    }
}

/// The sizes that lines and blocks are tried at: whole numbers of pixels and
/// the ones in between that a display scaled by a quarter or a half gives.
const JOINING_SIZES: [f32; 9] = [9.0, 12.0, 13.33, 16.0, 17.0, 21.33, 24.0, 28.0, 40.0];

#[test]
fn a_line_runs_unbroken_from_cell_to_cell_at_every_size() {
    for font_px in JOINING_SIZES {
        let Some(mut renderer) = renderer_at(font_px) else {
            return;
        };
        let foreground = renderer.theme().foreground;
        let (width, height) = renderer.cell_size();
        for (level, upright) in [('─', '│'), ('━', '┃'), ('═', '║')] {
            // Three in a row: some rows of pixels are ink all the way.
            let row = [letter(level); 3];
            let screen = Screen::showing(&mut renderer, 3, 1, 0, 0, &row);
            let across = cells_at(&renderer, 0, 0, 3);
            assert!(
                !screen.solid_rows(across, foreground).is_empty(),
                "{level:?} at {font_px}"
            );

            // Three in a column, each drawn as a run of its own.
            let mut screen = Screen::new(width, 3 * height);
            for row in 0..3 {
                let y = (row * height) as i32;
                renderer.draw_cells(&mut screen.canvas(), 0, y, &[letter(upright)]);
            }
            let down = Area {
                x: 0,
                y: 0,
                width,
                height: 3 * height,
            };
            assert!(
                !screen.solid_columns(down, foreground).is_empty(),
                "{upright:?} at {font_px}"
            );
        }
    }
}

#[test]
fn a_rounded_corner_meets_the_straight_lines_beside_and_below_it() {
    for font_px in JOINING_SIZES {
        let Some(mut renderer) = renderer_at(font_px) else {
            return;
        };
        let foreground = renderer.theme().foreground;
        let (width, height) = renderer.cell_size();
        let mut screen = Screen::new(2 * width, 2 * height);
        renderer.draw_cells(&mut screen.canvas(), 0, 0, &[letter('╭'), letter('─')]);
        renderer.draw_cells(&mut screen.canvas(), 0, height as i32, &[letter('│')]);

        // The pixels on either side of each join are the same ones of the
        // line: where the corner ends, the straight line goes on.
        let is_ink = |x: u32, y: u32| {
            screen.colors(Area {
                x,
                y,
                width: 1,
                height: 1,
            })[0]
                == foreground
        };
        let level: Vec<u32> = (0..height).filter(|&y| is_ink(width, y)).collect();
        let corner: Vec<u32> = (0..height).filter(|&y| is_ink(width - 1, y)).collect();
        assert!(
            !level.is_empty() && level == corner,
            "{font_px}: {corner:?} {level:?}"
        );
        let upright: Vec<u32> = (0..width).filter(|&x| is_ink(x, height)).collect();
        let corner: Vec<u32> = (0..width).filter(|&x| is_ink(x, height - 1)).collect();
        assert!(
            !upright.is_empty() && upright == corner,
            "{font_px}: {corner:?} {upright:?}"
        );
    }
}

#[test]
fn blocks_fill_their_cells_to_the_edge_and_leave_no_seam() {
    for font_px in JOINING_SIZES {
        let Some(mut renderer) = renderer_at(font_px) else {
            return;
        };
        let (foreground, background) = (renderer.theme().foreground, renderer.theme().background);
        let (width, height) = renderer.cell_size();
        // Two full blocks side by side, twice over: all of it is ink.
        let mut screen = Screen::new(4 * width, 4 * height);
        for row in [1, 2] {
            let (x, y) = (width as i32, (row * height) as i32);
            renderer.draw_cells(&mut screen.canvas(), x, y, &[letter('█'); 2]);
        }
        let blocks = Area {
            x: width,
            y: height,
            width: 2 * width,
            height: 2 * height,
        };
        let colors = screen.colors(blocks);
        assert!(colors.iter().all(|&pixel| pixel == foreground), "{font_px}");
        assert!(screen.is_untouched_outside(blocks), "{font_px}");

        // An upper half over a lower half: every pixel is the one or the
        // other, with no row between them that is partly both.
        let mut screen = Screen::new(width, 2 * height);
        renderer.draw_cells(&mut screen.canvas(), 0, 0, &[letter('▄')]);
        renderer.draw_cells(&mut screen.canvas(), 0, height as i32, &[letter('▀')]);
        let both = Area {
            x: 0,
            y: 0,
            width,
            height: 2 * height,
        };
        let colors = screen.colors(both);
        let inked = colors.iter().filter(|&&pixel| pixel == foreground).count();
        let blank = colors.iter().filter(|&&pixel| pixel == background).count();
        assert_eq!(inked + blank, colors.len(), "{font_px}");
        let ink_rows = screen.solid_rows(both, foreground);
        let joined = ink_rows.windows(2).all(|pair| pair[1] == pair[0] + 1);
        assert!(
            joined && ink_rows.len() as u32 >= height - 1,
            "{font_px}: {ink_rows:?}"
        );
    }
}

#[test]
fn a_run_that_ends_on_a_wide_cell_draws_its_left_half() {
    let Some(mut renderer) = renderer() else {
        return;
    };
    let wide = with(colored('W', RED, BLUE), Attrs::WIDE);
    let spacer = with(colored(' ', RED, BLUE), Attrs::WIDE_SPACER);
    let whole = Screen::showing(&mut renderer, 4, 3, 1, 1, &[wide, spacer]);
    let cut = Screen::showing(&mut renderer, 4, 3, 1, 1, &[wide]);

    let left_half = cells_at(&renderer, 1, 1, 1);
    assert!(cut.is_untouched_outside(left_half));
    assert_eq!(cut.colors(left_half), whole.colors(left_half));
}

#[test]
fn a_wide_cell_without_its_spacer_does_not_hide_the_next_cell() {
    let Some(mut renderer) = renderer() else {
        return;
    };
    let wide = with(colored('W', RED, BLUE), Attrs::WIDE);
    let screen = Screen::showing(&mut renderer, 4, 1, 0, 0, &[wide, colored(' ', RED, GREEN)]);
    let next = cells_at(&renderer, 1, 0, 1);
    assert!(screen.colors(next).iter().all(|&pixel| pixel == GREEN));
}

#[test]
fn a_run_that_starts_on_a_spacer_draws_the_spacer_as_background() {
    let Some(mut renderer) = renderer() else {
        return;
    };
    let spacer = with(
        colored('W', RED, GREEN),
        Attrs::WIDE_SPACER | Attrs::UNDERLINE,
    );
    let screen = Screen::showing(
        &mut renderer,
        4,
        3,
        1,
        1,
        &[spacer, colored('A', RED, BLUE)],
    );

    assert!(screen.is_untouched_outside(cells_at(&renderer, 1, 1, 2)));
    let spacer = screen.colors(cells_at(&renderer, 1, 1, 1));
    assert!(spacer.iter().all(|&pixel| pixel == GREEN));
    assert!(has_ink(&screen.colors(cells_at(&renderer, 2, 1, 1)), BLUE));
}

#[test]
fn a_character_the_font_lacks_stays_in_its_cell() {
    let Some(mut renderer) = renderer() else {
        return;
    };
    for ch in ['\0', '\u{1}', '\u{7f}', '\u{e000}', '\u{10ffff}'] {
        let screen = Screen::showing(&mut renderer, 3, 3, 1, 1, &[letter(ch)]);
        let cell = cells_at(&renderer, 1, 1, 1);
        assert!(screen.is_untouched_outside(cell), "{ch:?}");
        let whole_cell = Screen::showing(&mut renderer, 1, 1, 0, 0, &[letter(ch)]);
        assert!(!whole_cell.pixels.contains(&UNTOUCHED), "{ch:?}");
    }
}

#[test]
fn a_block_cursor_fills_the_cell_and_keeps_the_text_readable() {
    let Some(mut renderer) = large_renderer() else {
        return;
    };
    let cursor = renderer.theme().cursor;
    let cell = cells_at(&renderer, 1, 1, 1);
    let (x, y) = (cell.x as i32, cell.y as i32);
    // The second is as the first looks when selected: light behind dark text.
    for under in [letter('M'), with(letter('M'), Attrs::INVERSE)] {
        let mut screen = Screen::showing(&mut renderer, 3, 3, 1, 1, &[under]);
        renderer.draw_cursor(&mut screen.canvas(), x, y, &under, CursorShape::Block);

        let colors = screen.colors(cell);
        let most_common =
            |color| colors.iter().filter(|&&pixel| pixel == color).count() > colors.len() / 2;
        assert!(most_common(cursor), "the cell is not mostly cursor");
        // The default cursor is white, against which the theme's dark
        // background reads better than its light foreground.
        assert!(
            colors.contains(&renderer.theme().background),
            "the text is not dark"
        );
        assert!(screen.is_untouched_outside(cell));
    }
}

#[test]
fn a_block_cursor_on_a_space_is_a_solid_block() {
    let Some(mut renderer) = renderer() else {
        return;
    };
    let cursor = renderer.theme().cursor;
    let cell = cells_at(&renderer, 1, 1, 1);
    let mut screen = Screen::showing(&mut renderer, 3, 3, 1, 1, &[Cell::default()]);
    renderer.draw_cursor(
        &mut screen.canvas(),
        cell.x as i32,
        cell.y as i32,
        &Cell::default(),
        CursorShape::Block,
    );
    assert!(screen.colors(cell).iter().all(|&pixel| pixel == cursor));
    assert!(screen.is_untouched_outside(cell));
}

#[test]
fn an_underline_cursor_is_a_line_along_the_bottom() {
    let Some(mut renderer) = renderer() else {
        return;
    };
    let (cursor, background) = (renderer.theme().cursor, renderer.theme().background);
    let (_, cell_height) = renderer.cell_size();
    let cell = cells_at(&renderer, 1, 1, 1);
    let mut screen = Screen::showing(&mut renderer, 3, 3, 1, 1, &[Cell::default()]);
    renderer.draw_cursor(
        &mut screen.canvas(),
        cell.x as i32,
        cell.y as i32,
        &Cell::default(),
        CursorShape::Underline,
    );

    let line = screen.solid_rows(cell, cursor);
    assert!(
        !line.is_empty() && line.len() < cell_height as usize / 2,
        "{line:?}"
    );
    assert_eq!(line.last(), Some(&(cell_height - 1)));
    let rest = screen.solid_rows(cell, background);
    assert_eq!(rest.len() + line.len(), cell_height as usize);
    assert!(screen.is_untouched_outside(cell));
}

#[test]
fn a_bar_cursor_is_a_line_along_the_left() {
    let Some(mut renderer) = renderer() else {
        return;
    };
    let (cursor, background) = (renderer.theme().cursor, renderer.theme().background);
    let (cell_width, _) = renderer.cell_size();
    let cell = cells_at(&renderer, 1, 1, 1);
    let mut screen = Screen::showing(&mut renderer, 3, 3, 1, 1, &[Cell::default()]);
    renderer.draw_cursor(
        &mut screen.canvas(),
        cell.x as i32,
        cell.y as i32,
        &Cell::default(),
        CursorShape::Bar,
    );

    let line = screen.solid_columns(cell, cursor);
    assert!(
        !line.is_empty() && line.len() < cell_width as usize / 2,
        "{line:?}"
    );
    assert_eq!(line.first(), Some(&0));
    let rest = screen.solid_columns(cell, background);
    assert_eq!(rest.len() + line.len(), cell_width as usize);
    assert!(screen.is_untouched_outside(cell));
}

#[test]
fn a_cursor_on_a_wide_character_is_two_cells_wide() {
    let Some(mut renderer) = renderer() else {
        return;
    };
    let cursor = renderer.theme().cursor;
    let (cell_width, cell_height) = renderer.cell_size();
    let wide = with(Cell::default(), Attrs::WIDE);
    let spacer = with(Cell::default(), Attrs::WIDE_SPACER);
    let pair = cells_at(&renderer, 1, 1, 2);
    for shape in [CursorShape::Block, CursorShape::Underline, CursorShape::Bar] {
        let mut screen = Screen::showing(&mut renderer, 4, 3, 1, 1, &[wide, spacer]);
        renderer.draw_cursor(
            &mut screen.canvas(),
            pair.x as i32,
            pair.y as i32,
            &wide,
            shape,
        );
        assert!(screen.is_untouched_outside(pair), "{shape:?}");
        let (rows, columns) = (
            screen.solid_rows(pair, cursor),
            screen.solid_columns(pair, cursor),
        );
        match shape {
            CursorShape::Block => assert_eq!(
                (rows.len(), columns.len()),
                (cell_height as usize, 2 * cell_width as usize)
            ),
            CursorShape::Underline => assert!(!rows.is_empty() && columns.is_empty()),
            CursorShape::Bar => assert!(rows.is_empty() && !columns.is_empty()),
        }
    }
}

#[test]
fn an_outline_cursor_runs_along_the_edges_and_leaves_the_text_inside() {
    let Some(mut renderer) = renderer() else {
        return;
    };
    let cursor = renderer.theme().cursor;
    let (cell_width, cell_height) = renderer.cell_size();
    let cell = cells_at(&renderer, 1, 1, 1);
    let (x, y) = (cell.x as i32, cell.y as i32);
    let plain = Screen::showing(&mut renderer, 3, 3, 1, 1, &[letter('M')]);
    let mut screen = Screen::showing(&mut renderer, 3, 3, 1, 1, &[letter('M')]);
    renderer.draw_cursor_outline(&mut screen.canvas(), x, y, &letter('M'));

    // A line along each side, thin enough to leave most of the cell.
    let (rows, columns) = (
        screen.solid_rows(cell, cursor),
        screen.solid_columns(cell, cursor),
    );
    let thickness = rows.len() / 2;
    assert!(thickness >= 1 && thickness < cell_width as usize / 4);
    assert_eq!(columns.len(), 2 * thickness);
    assert_eq!((rows[0], columns[0]), (0, 0));
    assert_eq!(rows.last(), Some(&(cell_height - 1)));
    assert_eq!(columns.last(), Some(&(cell_width - 1)));
    // Inside them the letter is as it was.
    let inset = thickness as u32;
    let inside = Area {
        x: cell.x + inset,
        y: cell.y + inset,
        width: cell.width - 2 * inset,
        height: cell.height - 2 * inset,
    };
    assert_eq!(screen.colors(inside), plain.colors(inside));
    assert!(has_ink(&screen.colors(inside), renderer.theme().background));
    assert!(screen.is_untouched_outside(cell));
}

#[test]
fn an_outline_cursor_on_a_wide_character_is_two_cells_wide() {
    let Some(mut renderer) = renderer() else {
        return;
    };
    let cursor = renderer.theme().cursor;
    let (cell_width, cell_height) = renderer.cell_size();
    let wide = with(Cell::default(), Attrs::WIDE);
    let spacer = with(Cell::default(), Attrs::WIDE_SPACER);
    let pair = cells_at(&renderer, 1, 1, 2);
    let mut screen = Screen::showing(&mut renderer, 4, 3, 1, 1, &[wide, spacer]);
    renderer.draw_cursor_outline(&mut screen.canvas(), pair.x as i32, pair.y as i32, &wide);

    let columns = screen.solid_columns(pair, cursor);
    assert_eq!(columns.first(), Some(&0));
    assert_eq!(columns.last(), Some(&(2 * cell_width - 1)));
    // Nothing of it between the two cells.
    assert!(!columns.contains(&cell_width) && !columns.contains(&(cell_width - 1)));
    assert_eq!(
        screen.solid_rows(pair, cursor).last(),
        Some(&(cell_height - 1))
    );
    assert!(screen.is_untouched_outside(pair));
}

const HIGHLIGHTS: [HighlightKind; 9] = [
    HighlightKind::Flash,
    HighlightKind::Selection,
    HighlightKind::Match,
    HighlightKind::CurrentMatch,
    HighlightKind::Hinted,
    HighlightKind::LabelTyped,
    HighlightKind::Label,
    HighlightKind::Listed,
    HighlightKind::Chosen,
];

/// The list is the order they are shown in where two are on one cell: a
/// highlight added to the code and not to the list fails here.
#[test]
fn every_highlight_is_stronger_than_the_one_before_it() {
    assert!(HIGHLIGHTS.is_sorted_by(|weaker, stronger| weaker < stronger));
    assert_eq!(HIGHLIGHTS.last(), Some(&HighlightKind::Chosen));
    let listed = |kind| match kind {
        HighlightKind::Flash
        | HighlightKind::Selection
        | HighlightKind::Match
        | HighlightKind::CurrentMatch
        | HighlightKind::Hinted
        | HighlightKind::LabelTyped
        | HighlightKind::Label
        | HighlightKind::Listed
        | HighlightKind::Chosen => HIGHLIGHTS.contains(&kind),
    };
    assert!(HIGHLIGHTS.into_iter().all(listed));
}

/// A screen with `cells` drawn highlighted in the middle of its three rows,
/// with a cell to spare on either side: at `cells_at(renderer, 1, 1, ..)`.
fn highlighted(renderer: &mut Renderer, cells: &[Cell], kind: HighlightKind) -> Screen {
    let (width, height) = renderer.cell_size();
    let mut screen = Screen::new((cells.len() as u32 + 2) * width, 3 * height);
    let (x, y) = (width as i32, height as i32);
    renderer.draw_highlighted(&mut screen.canvas(), x, y, cells, kind);
    screen
}

/// Whether more than half of `colors` are `color`.
fn is_mostly(colors: &[Rgb], color: Rgb) -> bool {
    colors.iter().filter(|&&pixel| pixel == color).count() > colors.len() / 2
}

#[test]
fn selected_text_keeps_its_colour_on_a_tinted_background() {
    let Some(mut renderer) = large_renderer() else {
        return;
    };
    let cell = cells_at(&renderer, 1, 1, 1);
    let tinted = BLUE.mix(renderer.theme().selection, SELECTION_AMOUNT);
    assert_ne!(tinted, BLUE);

    let selected = [colored('M', RED, BLUE)];
    let screen = highlighted(&mut renderer, &selected, HighlightKind::Selection);
    let colors = screen.colors(cell);
    assert!(is_mostly(&colors, tinted), "the background is not tinted");
    assert!(colors.contains(&RED), "the text lost its colour");
    assert!(screen.is_untouched_outside(cell));
}

#[test]
fn a_flash_moves_the_background_toward_the_text_and_keeps_the_text_as_it_is() {
    let Some(mut renderer) = large_renderer() else {
        return;
    };
    let cell = cells_at(&renderer, 1, 1, 1);
    let flashed = BLUE.mix(renderer.theme().foreground, FLASH_AMOUNT);
    assert_ne!(flashed, BLUE);

    let cells = [colored('M', RED, BLUE)];
    let screen = highlighted(&mut renderer, &cells, HighlightKind::Flash);
    let colors = screen.colors(cell);
    assert!(is_mostly(&colors, flashed), "the background is not moved");
    assert!(colors.contains(&RED), "the text lost its colour");
    assert!(screen.is_untouched_outside(cell));

    // It shows on the background of a theme of any brightness: dark text
    // on a light one is moved toward the dark text.
    let light = Theme {
        background: Rgb(250, 250, 250),
        foreground: Rgb(20, 20, 20),
        ..renderer.theme().clone()
    };
    let Some(fonts) = system_fonts() else {
        return;
    };
    let mut renderer = Renderer::new(fonts, 48.0, light.clone()).unwrap();
    let screen = highlighted(&mut renderer, &[Cell::default()], HighlightKind::Flash);
    let colors = screen.colors(cell);
    let moved = light.background.mix(light.foreground, FLASH_AMOUNT);
    assert!(is_mostly(&colors, moved));
    assert!(moved.contrast(light.foreground) < light.background.contrast(light.foreground));
}

#[test]
fn selection_leaves_dark_text_on_a_light_background_as_it_is() {
    let Some(mut renderer) = large_renderer() else {
        return;
    };
    let (foreground, background) = (renderer.theme().foreground, renderer.theme().background);
    let tinted = foreground.mix(renderer.theme().selection, SELECTION_AMOUNT);
    // Light enough still for the dark text on it.
    assert!(tinted.contrast(background) > tinted.contrast(foreground));

    let inverse = [with(letter('M'), Attrs::INVERSE)];
    let screen = highlighted(&mut renderer, &inverse, HighlightKind::Selection);
    let colors = screen.colors(cells_at(&renderer, 1, 1, 1));
    assert!(is_mostly(&colors, tinted), "the background is not tinted");
    assert!(colors.contains(&background), "the text is not dark");
}

#[test]
fn a_match_is_repainted_in_its_colour_and_keeps_the_text_readable() {
    let Some(mut renderer) = large_renderer() else {
        return;
    };
    let theme = renderer.theme().clone();
    let cell = cells_at(&renderer, 1, 1, 1);
    let kinds = [
        (HighlightKind::Match, theme.search_match),
        (HighlightKind::CurrentMatch, theme.current_match),
    ];
    for (kind, color) in kinds {
        for found in [letter('M'), with(letter('M'), Attrs::INVERSE)] {
            let screen = highlighted(&mut renderer, &[found], kind);
            let colors = screen.colors(cell);
            assert!(
                is_mostly(&colors, color),
                "{kind:?} is not mostly its colour"
            );
            // Both default colours are bright, against which the theme's
            // dark background reads better than its light foreground.
            assert!(
                colors.contains(&theme.background),
                "{kind:?}: the text is not dark"
            );
            assert!(screen.is_untouched_outside(cell));
        }
    }
}

#[test]
fn text_with_a_label_on_it_is_in_the_plain_colours_on_a_faint_tint() {
    let Some(mut renderer) = large_renderer() else {
        return;
    };
    let theme = renderer.theme().clone();
    let cell = cells_at(&renderer, 1, 1, 1);
    let tinted = theme.background.mix(theme.hint, HINTED_AMOUNT);
    assert_ne!(tinted, theme.background);
    // Not the tint of selected text, and near enough to the plain
    // background for the plain text to read on it nearly as well.
    assert_ne!(
        tinted,
        theme.background.mix(theme.selection, SELECTION_AMOUNT)
    );
    let plain = theme.foreground.contrast(theme.background);
    assert!(theme.foreground.contrast(tinted) * 4 > plain * 3);

    let labelled = highlighted(&mut renderer, &[letter('M')], HighlightKind::Hinted);
    let colors = labelled.colors(cell);
    assert!(is_mostly(&colors, tinted), "the background is not tinted");
    assert!(colors.contains(&theme.foreground), "the text is not plain");
    assert!(labelled.is_untouched_outside(cell));
}

#[test]
fn text_with_a_label_on_it_can_be_read_whatever_colours_it_was_printed_in() {
    let Some(mut renderer) = large_renderer() else {
        return;
    };
    let cell = cells_at(&renderer, 1, 1, 1);
    let on = |fg, bg| Cell {
        fg,
        bg,
        ..letter('M')
    };
    // Text that only this theme keeps from showing: in its black, which is
    // its background, on its white, which is its foreground, and in one
    // colour asked for in two ways.
    let unseen = [
        on(Color::Indexed(0), Color::Default),
        on(Color::Default, Color::Indexed(7)),
        on(Color::Indexed(196), Color::Rgb(255, 0, 0)),
    ];
    for printed in unseen {
        assert!(!printed.conceals());
        let screen = Screen::showing(&mut renderer, 3, 3, 1, 1, &[printed]);
        let colors = screen.colors(cell);
        assert!(!has_ink(&colors, colors[0]), "{printed:?} shows");
    }

    // With a label on it, that is drawn as plain text is, and so is text
    // in any other two colours, dim, or with its colours exchanged.
    let plain = highlighted(&mut renderer, &[letter('M')], HighlightKind::Hinted);
    let others = [
        colored('M', RED, BLUE),
        colored('M', Rgb(1, 2, 3), Rgb(1, 2, 4)),
        with(letter('M'), Attrs::DIM),
        with(letter('M'), Attrs::INVERSE),
    ];
    for printed in unseen.into_iter().chain(others) {
        let screen = highlighted(&mut renderer, &[printed], HighlightKind::Hinted);
        assert!(screen.pixels == plain.pixels, "{printed:?}");
    }
}

#[test]
fn what_a_cell_conceals_shows_no_more_with_a_label_on_it() {
    let Some(mut renderer) = large_renderer() else {
        return;
    };
    let theme = renderer.theme().clone();
    let cell = cells_at(&renderer, 1, 1, 1);
    let tinted = theme.background.mix(theme.hint, HINTED_AMOUNT);
    let red = Cell {
        fg: Color::Indexed(1),
        bg: Color::Indexed(1),
        ..letter('M')
    };
    // One colour on itself, also exchanged and with a line under it, and
    // hidden in two colours that would show.
    for printed in [
        red,
        colored('M', RED, RED),
        with(red, Attrs::INVERSE),
        with(red, Attrs::UNDERLINE | Attrs::STRIKETHROUGH),
        with(colored('M', RED, BLUE), Attrs::HIDDEN | Attrs::UNDERLINE),
    ] {
        assert!(printed.conceals());
        let screen = highlighted(&mut renderer, &[printed], HighlightKind::Hinted);
        let colors = screen.colors(cell);
        assert!(!has_ink(&colors, tinted), "{printed:?} shows");
        assert!(screen.is_untouched_outside(cell));
    }
}

#[test]
fn a_label_is_in_the_hint_colour_whatever_it_is_on_and_fainter_once_typed() {
    let Some(mut renderer) = large_renderer() else {
        return;
    };
    let theme = renderer.theme().clone();
    let cell = cells_at(&renderer, 1, 1, 1);
    // The hint colour is bright: the theme's dark background reads better
    // on it than its light foreground.
    let ink = theme.background;
    let typed = ink.mix(theme.hint, TYPED_AMOUNT);
    assert!(typed.contrast(theme.hint) * 4 > ink.contrast(theme.hint));
    assert!(typed.contrast(theme.hint) < ink.contrast(theme.hint));

    for key in [
        letter('M'),
        with(letter('M'), Attrs::INVERSE),
        colored('M', ink, theme.hint),
    ] {
        let screen = highlighted(&mut renderer, &[key], HighlightKind::Label);
        let colors = screen.colors(cell);
        assert!(is_mostly(&colors, theme.hint), "not mostly its colour");
        assert!(colors.contains(&ink), "the key is not dark");
        assert!(screen.is_untouched_outside(cell));

        let screen = highlighted(&mut renderer, &[key], HighlightKind::LabelTyped);
        let colors = screen.colors(cell);
        assert!(is_mostly(&colors, theme.hint), "not mostly its colour");
        assert!(colors.contains(&typed), "the typed key is not fainter");
        assert!(
            !colors.contains(&ink),
            "the typed key is as dark as one to type"
        );
    }
}

#[test]
fn a_row_of_a_list_is_in_the_colour_of_the_strip_and_the_chosen_one_is_tinted() {
    let Some(mut renderer) = large_renderer() else {
        return;
    };
    let theme = renderer.theme().clone();
    let cell = cells_at(&renderer, 1, 1, 1);
    let chosen = theme.strip.mix(theme.selection, SELECTION_AMOUNT);
    assert_ne!(chosen, theme.strip);
    for (kind, surface) in [
        (HighlightKind::Listed, theme.strip),
        (HighlightKind::Chosen, chosen),
    ] {
        let screen = highlighted(&mut renderer, &[letter('M')], kind);
        let colors = screen.colors(cell);
        assert!(is_mostly(&colors, surface), "{kind:?}");
        assert!(colors.contains(&theme.foreground), "{kind:?}: no text");
        assert!(screen.is_untouched_outside(cell));

        // What sets a character apart within the row still does: a dim
        // one is fainter than a plain one, and an underline is drawn.
        let dim_ink = theme.foreground.mix(theme.background, DIM_AMOUNT);
        let screen = highlighted(&mut renderer, &[with(letter('M'), Attrs::DIM)], kind);
        let colors = screen.colors(cell);
        assert!(colors.contains(&dim_ink), "{kind:?}: not dim");
        assert!(!colors.contains(&theme.foreground), "{kind:?}: not dim");
        let underlined = [with(letter(' '), Attrs::UNDERLINE)];
        let screen = highlighted(&mut renderer, &underlined, kind);
        let lines = screen.solid_rows(cell, theme.foreground);
        assert!(!lines.is_empty(), "{kind:?}: no underline");
    }
}

#[test]
fn highlighted_hidden_text_stays_hidden() {
    let Some(mut renderer) = renderer() else {
        return;
    };
    let hidden = [with(colored('M', RED, BLUE), Attrs::HIDDEN)];
    for kind in HIGHLIGHTS {
        let screen = highlighted(&mut renderer, &hidden, kind);
        let colors = screen.colors(cells_at(&renderer, 1, 1, 1));
        assert!(
            colors.iter().all(|&pixel| pixel == colors[0]),
            "{kind:?} shows the character"
        );
        assert_ne!(colors[0], BLUE, "{kind:?} is not shown");
    }
}

#[test]
fn a_highlighted_run_paints_the_same_rectangle_as_a_plain_one() {
    let Some(mut renderer) = renderer() else {
        return;
    };
    let cells = varied_run();
    let painted = |screen: &Screen| -> Vec<bool> {
        let pixels = screen.pixels.iter();
        pixels.map(|&pixel| pixel != UNTOUCHED).collect()
    };
    let plain = Screen::showing(&mut renderer, cells.len() as u32 + 2, 3, 1, 1, &cells);
    for kind in HIGHLIGHTS {
        let screen = highlighted(&mut renderer, &cells, kind);
        assert!(painted(&screen) == painted(&plain), "{kind:?}");
        assert_ne!(screen.pixels, plain.pixels, "{kind:?} is not shown");
    }
}

#[test]
fn highlighted_cells_off_the_canvas_are_harmless() {
    let Some(mut renderer) = renderer() else {
        return;
    };
    let cells = varied_run();
    let positions = [i32::MIN, -1000, -1, 0, 1, 1000, i32::MAX];
    for kind in HIGHLIGHTS {
        for x in positions {
            for y in positions {
                let mut screen = Screen::new(20, 20);
                renderer.draw_highlighted(&mut screen.canvas(), x, y, &cells, kind);
                let on_canvas = (-1..=1).contains(&x) && (-1..=1).contains(&y);
                let drawn = screen.pixels.iter().any(|&pixel| pixel != UNTOUCHED);
                assert_eq!(drawn, on_canvas, "{kind:?} at ({x}, {y})");
                renderer.draw_highlighted(&mut Canvas::new(&mut [], 0, 0), x, y, &cells, kind);
            }
        }
    }
}

/// A run with something of everything: styles, lines, colours, a wide pair.
fn varied_run() -> Vec<Cell> {
    let mut cells: Vec<Cell> = "Wg|j".chars().map(letter).collect();
    cells.push(with(
        colored('f', RED, BLUE),
        Attrs::ITALIC | Attrs::UNDERLINE,
    ));
    cells.push(with(
        colored('W', GREEN, RED),
        Attrs::WIDE | Attrs::STRIKETHROUGH,
    ));
    cells.push(with(colored(' ', GREEN, RED), Attrs::WIDE_SPACER));
    cells.push(with(letter('@'), Attrs::BOLD | Attrs::INVERSE));
    cells
}

#[test]
fn a_clipped_run_is_the_part_of_the_whole_run_that_is_on_the_canvas() {
    let Some(mut renderer) = renderer() else {
        return;
    };
    let (cell_width, cell_height) = renderer.cell_size();
    let cells = varied_run();
    let run_width = cells.len() as u32 * cell_width;

    // The whole run, with a margin all round.
    let margin = 2 * cell_width;
    let mut whole = Screen::new(run_width + 2 * margin, cell_height + 2 * margin);
    renderer.draw_cells(&mut whole.canvas(), margin as i32, margin as i32, &cells);
    let run = Area {
        x: margin,
        y: margin,
        width: run_width,
        height: cell_height,
    };
    assert!(whole.is_untouched_outside(run));

    // Canvases that each see only a window of it.
    let windows = [
        Area {
            x: 0,
            y: 0,
            width: margin + 3,
            height: margin + 3,
        },
        Area {
            x: margin + cell_width / 2,
            y: margin + cell_height / 3,
            width: 3 * cell_width,
            height: cell_height / 2,
        },
        Area {
            x: margin + run_width - 5,
            y: margin - 1,
            width: margin,
            height: cell_height + 2,
        },
        Area {
            x: margin + 5 * cell_width + 1,
            y: margin + cell_height - 1,
            width: 2 * cell_width,
            height: 4,
        },
        Area {
            x: margin + 2,
            y: margin + 9,
            width: 1,
            height: 1,
        },
        Area {
            x: 0,
            y: 0,
            width: whole.width,
            height: whole.height,
        },
    ];
    for window in windows {
        let mut clipped = Screen::new(window.width, window.height);
        let (x, y) = (
            margin as i32 - window.x as i32,
            margin as i32 - window.y as i32,
        );
        renderer.draw_cells(&mut clipped.canvas(), x, y, &cells);
        assert_eq!(
            clipped.colors(Area {
                x: 0,
                y: 0,
                ..window
            }),
            whole.colors(window),
            "{window:?}"
        );
    }
}

#[test]
fn drawing_off_the_canvas_is_harmless() {
    let Some(mut renderer) = renderer() else {
        return;
    };
    let (cell_width, cell_height) = renderer.cell_size();
    let (cell_width, cell_height) = (cell_width as i32, cell_height as i32);
    let cells = varied_run();
    let run_width = cells.len() as i32 * cell_width;
    let shapes = [CursorShape::Block, CursorShape::Underline, CursorShape::Bar];

    let (width, height) = (3 * cell_width as u32 + 2, cell_height as u32 + 3);
    let xs = [
        i32::MIN,
        -run_width - 1,
        -run_width,
        -cell_width,
        -1,
        0,
        1,
        width as i32 - 1,
        width as i32,
        i32::MAX,
    ];
    let ys = [
        i32::MIN,
        -cell_height - 1,
        -cell_height,
        -1,
        0,
        1,
        height as i32 - 1,
        height as i32,
        i32::MAX,
    ];
    for x in xs {
        for y in ys {
            let mut screen = Screen::new(width, height);
            renderer.draw_cells(&mut screen.canvas(), x, y, &cells);
            for shape in shapes {
                renderer.draw_cursor(&mut screen.canvas(), x, y, &cells[5], shape);
            }
            renderer.draw_cursor_outline(&mut screen.canvas(), x, y, &cells[5]);
            let on_canvas =
                x > -run_width && x < width as i32 && y > -cell_height && y < height as i32;
            let drawn = screen.pixels.iter().any(|&pixel| pixel != UNTOUCHED);
            assert_eq!(drawn, on_canvas, "at ({x}, {y})");
        }
    }
}

#[test]
fn a_canvas_with_no_pixels_accepts_drawing() {
    let Some(mut renderer) = renderer() else {
        return;
    };
    let cells = varied_run();
    for (width, height) in [(0, 0), (0, 50), (50, 0)] {
        let mut canvas = Canvas::new(&mut [], width, height);
        for (x, y) in [(0, 0), (-5, -5), (5, 5)] {
            renderer.draw_cells(&mut canvas, x, y, &cells);
            renderer.draw_cells(&mut canvas, x, y, &[]);
            for shape in [CursorShape::Block, CursorShape::Underline, CursorShape::Bar] {
                renderer.draw_cursor(&mut canvas, x, y, &cells[0], shape);
            }
            renderer.draw_cursor_outline(&mut canvas, x, y, &cells[0]);
            canvas.fill(x, y, 10, 10, RED);
        }
    }
}

/// Numbers that look random but are the same on every run, so that a failure
/// can be reproduced.
struct Dice(u64);

impl Dice {
    /// A number in `0..bound`.
    fn below(&mut self, bound: u32) -> u32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 32) as u32 % bound
    }

    fn pick<T: Copy>(&mut self, choices: &[T]) -> T {
        choices[self.below(choices.len() as u32) as usize]
    }

    /// A position near a small canvas or, now and then, as far from it as
    /// positions go.
    fn position(&mut self) -> i32 {
        match self.below(8) {
            0 => self.pick(&[i32::MIN, i32::MIN + 1, i32::MAX - 1, i32::MAX]),
            _ => self.below(140) as i32 - 70,
        }
    }
}

#[test]
fn no_cells_at_any_position_on_any_canvas_cause_a_panic() {
    let Some(mut renderer) = renderer() else {
        return;
    };
    let mut dice = Dice(0x2545_F491_4F6C_DD1D);
    let chars = [' ', 'a', 'W', 'j', '|', 'é', '→', '漢', '\0', '\u{10ffff}'];
    let shapes = [CursorShape::Block, CursorShape::Underline, CursorShape::Bar];
    for _ in 0..3000 {
        let (width, height) = (dice.below(50), dice.below(50));
        // The buffer may hold fewer or more pixels than the size given for it.
        let length = (width * height + dice.below(60)).saturating_sub(dice.below(60));
        let mut pixels = vec![UNTOUCHED; length as usize];
        let mut canvas = Canvas::new(&mut pixels, width, height);

        // Any mixture of attributes, including ones that never occur together.
        let any_cell = |dice: &mut Dice| Cell {
            ch: dice.pick(&chars),
            fg: Color::Indexed(dice.below(256) as u8),
            bg: Color::Indexed(dice.below(256) as u8),
            attrs: Attrs::from_bits_truncate(dice.below(1 << 9) as u16),
        };
        let cells: Vec<Cell> = (0..dice.below(12)).map(|_| any_cell(&mut dice)).collect();
        let under_cursor = any_cell(&mut dice);

        renderer.draw_cells(&mut canvas, dice.position(), dice.position(), &cells);
        let (x, y, shape) = (dice.position(), dice.position(), dice.pick(&shapes));
        renderer.draw_cursor(&mut canvas, x, y, &under_cursor, shape);
        let (x, y) = (dice.position(), dice.position());
        renderer.draw_cursor_outline(&mut canvas, x, y, &under_cursor);
        let (width, height) = (dice.below(100), dice.below(100));
        canvas.fill(dice.position(), dice.position(), width, height, RED);
    }
}

#[test]
fn drawing_the_same_run_again_gives_the_same_pixels() {
    let Some(mut renderer) = renderer() else {
        return;
    };
    let cells = varied_run();
    let cols = cells.len() as u32;
    let first = Screen::showing(&mut renderer, cols, 1, 0, 0, &cells);
    let second = Screen::showing(&mut renderer, cols, 1, 0, 0, &cells);
    assert_eq!(first.pixels, second.pixels);
    assert!(
        !first.pixels.contains(&UNTOUCHED),
        "part of the run was not painted"
    );
}

#[test]
fn an_empty_run_draws_nothing() {
    let Some(mut renderer) = renderer() else {
        return;
    };
    let screen = Screen::showing(&mut renderer, 2, 2, 0, 0, &[]);
    assert!(screen.pixels.iter().all(|&pixel| pixel == UNTOUCHED));
}

#[test]
fn a_theme_swapped_in_is_what_cells_are_drawn_in_until_it_is_swapped_back() {
    let Some(mut renderer) = renderer() else {
        return;
    };
    let usual = renderer.theme().clone();
    let mut other = Theme {
        foreground: RED,
        background: BLUE,
        ..Theme::default()
    };
    let blank = [Cell::default()];
    let cell = cells_at(&renderer, 1, 1, 1);

    renderer.swap_theme(&mut other);
    assert_eq!(renderer.theme().background, BLUE);
    // What was the renderer's is what the swap leaves to put back.
    assert_eq!(other, usual);
    let screen = Screen::showing(&mut renderer, 3, 3, 1, 1, &blank);
    assert!(screen.colors(cell).iter().all(|&pixel| pixel == BLUE));

    renderer.swap_theme(&mut other);
    assert_eq!(*renderer.theme(), usual);
    let screen = Screen::showing(&mut renderer, 3, 3, 1, 1, &blank);
    let background = usual.background;
    assert!(screen.colors(cell).iter().all(|&pixel| pixel == background));
}

#[test]
fn a_letter_is_drawn_in_the_colours_of_the_theme_that_was_swapped_in_from_the_same_glyphs() {
    let Some(mut renderer) = large_renderer() else {
        return;
    };
    let cell = cells_at(&renderer, 1, 1, 1);
    let ink = |renderer: &mut Renderer| {
        let screen = Screen::showing(renderer, 3, 3, 1, 1, &[letter('M')]);
        screen.colors(cell)
    };
    let before = ink(&mut renderer);
    let (foreground, background) = (renderer.theme().foreground, renderer.theme().background);
    let mut other = Theme {
        foreground: GREEN,
        background: BLUE,
        ..Theme::default()
    };
    renderer.swap_theme(&mut other);
    let after = ink(&mut renderer);
    // The same glyph over the same cells: where the ink is full in one, it is
    // in the other, in its own colour.
    assert_eq!(before.len(), after.len());
    for (was, now) in before.iter().zip(&after) {
        if *was == foreground {
            assert_eq!(*now, GREEN);
        }
        if *was == background {
            assert_eq!(*now, BLUE);
        }
    }
    assert!(after.contains(&GREEN) && after.contains(&BLUE));
}
