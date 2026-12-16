//! The pixel buffer: its format, and the clipping that keeps every write
//! inside it.

use std::ops::Range;

use super::color::Rgb;
use super::sky::Sky;

/// A pixel buffer owned by the caller, for the renderer to draw into.
///
/// Each pixel is a `u32` holding `0x00RRGGBB`. Rows are stored one after
/// another from the top, so the pixel at (x, y) is `pixels[y * width + x]`.
/// This is the layout `softbuffer` presents, so a window's buffer can be
/// wrapped directly.
///
/// Positions are in pixels from the top-left corner, x growing rightwards and
/// y downwards. All drawing is clipped: positions may be negative or beyond
/// the edges, and whatever falls outside the canvas is skipped.
///
/// A canvas may have a sky to paint in place of two colours: see
/// [`Canvas::with_sky`].
pub struct Canvas<'a> {
    pixels: &'a mut [u32],
    width: usize,
    /// Rows that are both asked for and present in `pixels`, so that
    /// `width * height <= pixels.len()`.
    height: usize,
    /// The sky painted in place of its colours, if any. It is the size of
    /// the canvas.
    sky: Option<&'a Sky>,
}

impl<'a> Canvas<'a> {
    /// Wraps a buffer of `width * height` pixels.
    ///
    /// A buffer that is too short is not an error: the canvas then ends after
    /// the last complete row the buffer holds.
    pub fn new(pixels: &'a mut [u32], width: u32, height: u32) -> Self {
        let width = width as usize;
        let rows_present = pixels.len().checked_div(width).unwrap_or(0);
        Canvas {
            pixels,
            width,
            height: rows_present.min(height as usize),
            sky: None,
        }
    }

    /// Wraps a buffer as [`Canvas::new`] does, with a sky painted for a
    /// picture of the same size, if there is one. Where the canvas is to be
    /// filled with the colour the sky stands in for, it is painted with the
    /// sky at that place instead, and where it is to be filled with the
    /// colour of its panel, with the panel over the sky: everything drawn
    /// on the theme's background and on its strip, then, which is drawn
    /// over in the same way as on those colours. A sky painted for a
    /// picture of another size is not used.
    pub fn with_sky(pixels: &'a mut [u32], width: u32, height: u32, sky: Option<&'a Sky>) -> Self {
        let mut canvas = Canvas::new(pixels, width, height);
        canvas.sky = sky.filter(|sky| sky.size() == (width, height));
        canvas
    }

    /// Fills the rectangle of `width` by `height` pixels whose top-left
    /// corner is at (x, y). This is how padding around the cells is painted
    /// and how an area is cleared.
    pub fn fill(&mut self, x: i32, y: i32, width: u32, height: u32, color: Rgb) {
        self.fill_rect(
            Rect::new(x.into(), y.into(), width.into(), height.into()),
            color,
        );
    }

    /// The whole canvas as a rectangle.
    pub(super) fn bounds(&self) -> Rect {
        Rect::new(0, 0, self.width as i64, self.height as i64)
    }

    pub(super) fn fill_rect(&mut self, rect: Rect, color: Rgb) {
        let Some((columns, rows)) = self.visible(rect) else {
            return;
        };
        match self.sky {
            Some(sky) if color == sky.background() => {
                for row in rows {
                    let sky = sky.row(row, columns.clone());
                    self.row_mut(row, columns.clone()).copy_from_slice(sky);
                }
            }
            Some(sky) if color == sky.panel() => {
                for row in rows {
                    sky.paint_panel(row, columns.start, self.row_mut(row, columns.clone()));
                }
            }
            _ => {
                let pixel = to_pixel(color);
                for row in rows {
                    self.row_mut(row, columns.clone()).fill(pixel);
                }
            }
        }
    }

    /// Paints `color` through a coverage bitmap whose top-left corner is at
    /// (`left`, `top`), touching only pixels inside `clip`.
    ///
    /// `coverage` is stored row by row, `width` bytes to a row. A byte says
    /// how much of its pixel the colour covers: 0 leaves the pixel as it is
    /// and 255 replaces it.
    pub(super) fn blend_coverage(
        &mut self,
        left: i64,
        top: i64,
        width: usize,
        coverage: &[u8],
        clip: Rect,
        color: Rgb,
    ) {
        let height = coverage.len().checked_div(width).unwrap_or(0);
        let bitmap = Rect::new(left, top, width as i64, height as i64);
        let Some((columns, rows)) = self.visible(bitmap.intersect(clip)) else {
            return;
        };
        let solid = to_pixel(color);
        // The visible part lies inside the bitmap, so these offsets into it
        // are in range.
        let first_column = (columns.start as i64 - left) as usize;
        for row in rows {
            let start = (row as i64 - top) as usize * width + first_column;
            let source = &coverage[start..start + columns.len()];
            let target = self.row_mut(row, columns.clone());
            for (pixel, &amount) in target.iter_mut().zip(source) {
                *pixel = match amount {
                    0 => continue,
                    255 => solid,
                    _ => to_pixel(from_pixel(*pixel).mix(color, amount)),
                };
            }
        }
    }

    /// The columns and rows of `rect` that are on the canvas, or `None` if it
    /// is entirely off it.
    fn visible(&self, rect: Rect) -> Option<(Range<usize>, Range<usize>)> {
        let rect = rect.intersect(self.bounds());
        if rect.is_empty() {
            return None;
        }
        // Inside the bounds, so no edge is negative.
        Some((
            rect.left as usize..rect.right as usize,
            rect.top as usize..rect.bottom as usize,
        ))
    }

    /// The pixels of one row. `row` and `columns` must be on the canvas, as
    /// those returned by `visible` are.
    fn row_mut(&mut self, row: usize, columns: Range<usize>) -> &mut [u32] {
        let start = row * self.width;
        &mut self.pixels[start + columns.start..start + columns.end]
    }
}

fn to_pixel(Rgb(red, green, blue): Rgb) -> u32 {
    u32::from(red) << 16 | u32::from(green) << 8 | u32::from(blue)
}

fn from_pixel(pixel: u32) -> Rgb {
    Rgb((pixel >> 16) as u8, (pixel >> 8) as u8, pixel as u8)
}

/// A rectangle of pixels: columns `left..right`, rows `top..bottom`. It may
/// lie partly or wholly off the canvas, and holds no pixels at all when an
/// end is not past its start.
///
/// Edges are `i64` so that `i32` positions and `u32` sizes can be added
/// without overflowing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Rect {
    pub left: i64,
    pub top: i64,
    pub right: i64,
    pub bottom: i64,
}

impl Rect {
    pub fn new(left: i64, top: i64, width: i64, height: i64) -> Rect {
        Rect {
            left,
            top,
            right: left.saturating_add(width),
            bottom: top.saturating_add(height),
        }
    }

    pub fn is_empty(self) -> bool {
        self.right <= self.left || self.bottom <= self.top
    }

    /// The pixels that are in both rectangles.
    pub fn intersect(self, other: Rect) -> Rect {
        Rect {
            left: self.left.max(other.left),
            top: self.top.max(other.top),
            right: self.right.min(other.right),
            bottom: self.bottom.min(other.bottom),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const UNTOUCHED: u32 = 0x00AB_CDEF;
    const RED: Rgb = Rgb(255, 0, 0);

    /// The positions of the pixels that are no longer `UNTOUCHED`, as
    /// (x, y), in a buffer `width` pixels wide.
    fn touched(pixels: &[u32], width: usize) -> Vec<(usize, usize)> {
        let positions = pixels.iter().enumerate();
        positions
            .filter(|&(_, &pixel)| pixel != UNTOUCHED)
            .map(|(index, _)| (index % width, index / width))
            .collect()
    }

    #[test]
    fn pixels_are_0rgb_in_row_major_order() {
        let mut pixels = [UNTOUCHED; 12];
        Canvas::new(&mut pixels, 4, 3).fill(1, 2, 1, 1, Rgb(0x12, 0x34, 0x56));
        assert_eq!(pixels[2 * 4 + 1], 0x0012_3456);
        assert_eq!(touched(&pixels, 4), [(1, 2)]);
    }

    #[test]
    fn fill_covers_exactly_its_rectangle() {
        let mut pixels = [UNTOUCHED; 30];
        Canvas::new(&mut pixels, 6, 5).fill(1, 2, 3, 2, RED);
        let expected = [(1, 2), (2, 2), (3, 2), (1, 3), (2, 3), (3, 3)];
        assert_eq!(touched(&pixels, 6), expected);
    }

    #[test]
    fn fill_is_clipped_on_every_side() {
        let mut pixels = [UNTOUCHED; 9];
        let mut canvas = Canvas::new(&mut pixels, 3, 3);
        canvas.fill(-5, -5, 6, 6, RED);
        canvas.fill(2, 2, u32::MAX, u32::MAX, RED);
        assert_eq!(touched(&pixels, 3), [(0, 0), (2, 2)]);
    }

    #[test]
    fn fills_that_miss_the_canvas_change_nothing() {
        let mut pixels = [UNTOUCHED; 9];
        let mut canvas = Canvas::new(&mut pixels, 3, 3);
        canvas.fill(3, 0, 5, 5, RED);
        canvas.fill(0, 3, 5, 5, RED);
        canvas.fill(-5, 0, 5, 5, RED);
        canvas.fill(0, -5, 5, 5, RED);
        canvas.fill(1, 1, 0, 5, RED);
        canvas.fill(1, 1, 5, 0, RED);
        canvas.fill(i32::MIN, i32::MIN, 10, 10, RED);
        canvas.fill(i32::MAX, i32::MAX, u32::MAX, u32::MAX, RED);
        assert!(touched(&pixels, 3).is_empty());
    }

    #[test]
    fn an_empty_canvas_accepts_drawing() {
        for (width, height) in [(0, 0), (0, 7), (7, 0)] {
            let mut pixels = [UNTOUCHED; 4];
            let mut canvas = Canvas::new(&mut pixels, width, height);
            canvas.fill(-1, -1, 10, 10, RED);
            canvas.blend_coverage(0, 0, 2, &[255; 4], canvas.bounds(), RED);
            assert_eq!(pixels, [UNTOUCHED; 4]);
        }
    }

    #[test]
    fn a_short_buffer_ends_the_canvas_at_its_last_complete_row() {
        // Room for two rows of four, and two pixels of a third.
        let mut pixels = [UNTOUCHED; 10];
        Canvas::new(&mut pixels, 4, 5).fill(0, 0, 4, 5, RED);
        assert_eq!(touched(&pixels, 4).len(), 8);
        assert_eq!(pixels[8..], [UNTOUCHED; 2]);
    }

    #[test]
    fn a_long_buffer_is_drawn_only_up_to_the_stated_height() {
        let mut pixels = [UNTOUCHED; 12];
        Canvas::new(&mut pixels, 4, 2).fill(0, 0, 100, 100, RED);
        assert_eq!(touched(&pixels, 4).len(), 8);
        assert_eq!(pixels[8..], [UNTOUCHED; 4]);
    }

    #[test]
    fn coverage_blends_between_what_was_there_and_the_colour() {
        let mut pixels = [0x0000_0000; 3];
        let mut canvas = Canvas::new(&mut pixels, 3, 1);
        let everywhere = canvas.bounds();
        canvas.blend_coverage(0, 0, 3, &[0, 128, 255], everywhere, Rgb(255, 255, 255));
        assert_eq!(pixels, [0x0000_0000, 0x0080_8080, 0x00FF_FFFF]);
    }

    #[test]
    fn coverage_is_clipped_to_the_clip_rectangle_and_the_canvas() {
        let mut pixels = [UNTOUCHED; 16];
        let mut canvas = Canvas::new(&mut pixels, 4, 4);
        // A 3x3 bitmap hanging off the top-left corner, allowed only in the
        // left two columns.
        let clip = Rect::new(0, 0, 2, 4);
        canvas.blend_coverage(-1, -1, 3, &[255; 9], clip, RED);
        assert_eq!(touched(&pixels, 4), [(0, 0), (1, 0), (0, 1), (1, 1)]);
    }

    #[test]
    fn clipped_coverage_reads_the_matching_part_of_the_bitmap() {
        let mut pixels = [UNTOUCHED; 4];
        let mut canvas = Canvas::new(&mut pixels, 2, 2);
        let everywhere = canvas.bounds();
        // Only the bottom-right pixel of the bitmap has ink, and only it is
        // on the canvas.
        let bitmap = [0, 0, 0, 0, 0, 0, 0, 0, 255];
        canvas.blend_coverage(-2, -2, 3, &bitmap, everywhere, RED);
        assert_eq!(touched(&pixels, 2), [(0, 0)]);
    }

    /// A sky for a canvas of `width` by `height`, which stands in for
    /// `BACKGROUND` and has a panel of `PANEL`.
    fn sky(width: u32, height: u32) -> Sky {
        use super::super::sky::{Scene, Sun};
        let color = Rgb(200, 120, 60);
        let sun = Sun {
            tint: color,
            tint_deep: color,
            light: color,
            light_soft: color,
            light_pale: color,
            light_deep: color,
            light_ember: color,
        };
        Sky::paint(Scene {
            sun,
            background: BACKGROUND,
            panel: PANEL,
            width,
            height,
            scale: 1.0,
        })
    }

    const BACKGROUND: Rgb = Rgb(10, 20, 30);
    const PANEL: Rgb = Rgb(40, 50, 60);

    #[test]
    fn a_canvas_with_a_sky_paints_it_in_place_of_the_background() {
        let sky = sky(6, 4);
        let mut pixels = [UNTOUCHED; 24];
        let mut canvas = Canvas::with_sky(&mut pixels, 6, 4, Some(&sky));
        canvas.fill(1, 1, 3, 2, BACKGROUND);
        for (x, y) in touched(&pixels, 6) {
            assert_eq!(pixels[y * 6 + x], sky.row(y, x..x + 1)[0]);
        }
        assert_eq!(touched(&pixels, 6).len(), 6);
    }

    #[test]
    fn a_canvas_with_a_sky_paints_its_panel_in_place_of_the_panels_colour() {
        let sky = sky(6, 4);
        let mut pixels = [UNTOUCHED; 24];
        Canvas::with_sky(&mut pixels, 6, 4, Some(&sky)).fill(0, 2, 6, 1, PANEL);
        let mut panel = [0; 6];
        sky.paint_panel(2, 0, &mut panel);
        assert_eq!(pixels[12..18], panel);
        assert_eq!(touched(&pixels, 6).len(), 6);
    }

    #[test]
    fn a_canvas_with_a_sky_fills_other_colours_and_blends_over_the_sky() {
        let sky = sky(6, 4);
        let mut pixels = [UNTOUCHED; 24];
        let mut canvas = Canvas::with_sky(&mut pixels, 6, 4, Some(&sky));
        canvas.fill(0, 0, 6, 4, BACKGROUND);
        canvas.fill(0, 0, 1, 1, RED);
        let everywhere = canvas.bounds();
        canvas.blend_coverage(1, 0, 1, &[128], everywhere, Rgb(255, 255, 255));
        assert_eq!(pixels[0], 0x00FF_0000);
        let behind = from_pixel(sky.row(0, 1..2)[0]);
        assert_eq!(pixels[1], to_pixel(behind.mix(Rgb(255, 255, 255), 128)));
    }

    #[test]
    fn a_sky_of_another_size_is_not_painted() {
        let sky = sky(5, 4);
        let mut pixels = [UNTOUCHED; 24];
        Canvas::with_sky(&mut pixels, 6, 4, Some(&sky)).fill(0, 0, 6, 4, BACKGROUND);
        assert!(pixels.iter().all(|&pixel| pixel == to_pixel(BACKGROUND)));
    }

    #[test]
    fn coverage_far_off_the_canvas_is_ignored() {
        let mut pixels = [UNTOUCHED; 4];
        let mut canvas = Canvas::new(&mut pixels, 2, 2);
        let everywhere = canvas.bounds();
        for (left, top) in [(i64::MIN, 0), (i64::MAX, 0), (0, i64::MIN), (0, i64::MAX)] {
            canvas.blend_coverage(left, top, 2, &[255; 4], everywhere, RED);
        }
        // A bitmap with no width has no rows either.
        canvas.blend_coverage(0, 0, 0, &[255; 4], everywhere, RED);
        assert_eq!(pixels, [UNTOUCHED; 4]);
    }
}
