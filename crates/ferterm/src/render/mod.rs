//! Draws terminal cells into a pixel buffer, on the CPU.
//!
//! The caller owns the pixels and decides what is on screen. It wraps its
//! buffer in a [`Canvas`] and hands a [`Renderer`] runs of cells, each with
//! the pixel position to draw it at. Getting the buffer into a window is the
//! caller's business as well.
//!
//! ```ignore
//! let mut renderer = Renderer::new(Fonts::system_monospace()?, 16.0, Theme::default())?;
//! let (cell_width, cell_height) = renderer.cell_size();
//!
//! let mut canvas = Canvas::new(&mut pixels, width, height);
//! canvas.fill(0, 0, width, height, renderer.theme().background);
//! for (row, cells) in rows.iter().enumerate() {
//!     renderer.draw_cells(&mut canvas, 0, row as i32 * cell_height as i32, cells);
//! }
//! let (x, y) = (col * cell_width as i32, row * cell_height as i32);
//! renderer.draw_cursor(&mut canvas, x, y, &cell_under_cursor, CursorShape::Block);
//! ```

mod canvas;
mod color;
mod fonts;
mod glyphs;
#[cfg(test)]
mod tests;

pub use canvas::Canvas;
pub use color::{Rgb, Theme};
pub use fonts::Fonts;
pub use glyphs::FontError;

use canvas::Rect;
use ferterm_core::{Attrs, Cell, CursorShape};
use glyphs::{GlyphCache, Style};

/// How far `DIM` moves the foreground toward the background, out of 255.
const DIM_AMOUNT: u8 = 85;

/// Turns cells into pixels, in one font at one size and with one theme.
///
/// A character's glyph is rasterised the first time it is drawn in a given
/// style (regular, bold, italic or bold italic) and then kept for as long as
/// the renderer lives, so drawing text that has been seen before only copies
/// pixels. Nothing is ever dropped from that cache.
///
/// A character the font lacks is drawn as the font's missing-glyph box; no
/// other font is consulted.
pub struct Renderer {
    theme: Theme,
    glyphs: GlyphCache,
}

impl Renderer {
    /// Creates a renderer that draws `fonts` at `font_px` pixels per em, a
    /// size that is first brought into the range 4 to 256.
    ///
    /// Fails if the regular face is not a usable font. This parses that face,
    /// which takes several milliseconds; the bold and italic faces are parsed
    /// when text first needs them.
    pub fn new(fonts: Fonts, font_px: f32, theme: Theme) -> Result<Self, FontError> {
        Ok(Renderer {
            theme,
            glyphs: GlyphCache::new(fonts, font_px)?,
        })
    }

    /// Width and height of one cell in pixels. Both are at least 1 and never
    /// change, so `cols` by `rows` cells need exactly `cols * width` by
    /// `rows * height` pixels.
    pub fn cell_size(&self) -> (u32, u32) {
        let metrics = self.glyphs.metrics();
        (metrics.cell_width, metrics.cell_height)
    }

    /// The theme given to `new`. Its background is the natural colour for
    /// whatever the cells do not cover.
    pub fn theme(&self) -> &Theme {
        &self.theme
    }

    /// Draws a horizontal run of cells whose top-left corner is at pixel
    /// (x, y).
    ///
    /// Every pixel of the run's rectangle, `cells.len()` cells wide and one
    /// cell high, is repainted, and no pixel outside it is touched. A run can
    /// therefore be redrawn alone, in any order relative to its neighbours.
    ///
    /// A `WIDE` cell and the `WIDE_SPACER` after it are drawn as one unit two
    /// cells wide, in the colours and attributes of the `WIDE` cell. Where
    /// the run cuts such a pair in two, the half inside the run is drawn: a
    /// `WIDE` cell at the end shows the left half of its glyph, and a spacer
    /// at the start shows its background.
    ///
    /// A `HIDDEN` cell shows nothing but its background, not even its
    /// underline or strikethrough.
    pub fn draw_cells(&mut self, canvas: &mut Canvas<'_>, x: i32, y: i32, cells: &[Cell]) {
        let metrics = self.glyphs.metrics();
        let (cell_width, cell_height) = (
            i64::from(metrics.cell_width),
            i64::from(metrics.cell_height),
        );
        let canvas_right = canvas.bounds().right;
        let mut left = i64::from(x);
        let mut remaining = cells.iter().peekable();
        while let Some(cell) = remaining.next() {
            // The rest of the run is off the canvas too.
            if left >= canvas_right {
                break;
            }
            let has_spacer = cell.attrs.contains(Attrs::WIDE)
                && remaining
                    .next_if(|next| next.attrs.contains(Attrs::WIDE_SPACER))
                    .is_some();
            let width = if has_spacer {
                2 * cell_width
            } else {
                cell_width
            };
            let area = Rect::new(left, y.into(), width, cell_height);
            let (fg, bg) = self.colors(cell);
            self.draw_character(canvas, cell, area, fg, bg);
            left += width;
        }
    }

    /// Draws the cursor over `cell`, whose top-left corner is at pixel
    /// (x, y). The cursor is two cells wide on a `WIDE` cell.
    ///
    /// Draw the cell itself first. A block cursor repaints it in the cursor
    /// colour, with the character in whichever of the cell's own two colours
    /// is easier to read there. Underline and bar cursors add a line along
    /// the bottom or the left edge and leave the rest as it was. To remove a
    /// cursor, draw its cells again.
    pub fn draw_cursor(
        &mut self,
        canvas: &mut Canvas<'_>,
        x: i32,
        y: i32,
        cell: &Cell,
        shape: CursorShape,
    ) {
        let metrics = self.glyphs.metrics();
        let width = cells_occupied(cell) * metrics.cell_width;
        let area = Rect::new(x.into(), y.into(), width.into(), metrics.cell_height.into());
        let cursor = self.theme.cursor;
        // Thicker than an underline, so that the two can be told apart.
        let thickness = i64::from(2 * metrics.stroke);
        match shape {
            CursorShape::Block => {
                let (fg, bg) = self.colors(cell);
                let text = if bg.contrast(cursor) >= fg.contrast(cursor) {
                    bg
                } else {
                    fg
                };
                self.draw_character(canvas, cell, area, text, cursor);
            }
            CursorShape::Underline => {
                let line = Rect {
                    top: area.bottom - thickness,
                    ..area
                };
                canvas.fill_rect(line.intersect(area), cursor);
            }
            CursorShape::Bar => {
                let line = Rect {
                    right: area.left + thickness,
                    ..area
                };
                canvas.fill_rect(line.intersect(area), cursor);
            }
        }
    }

    /// The colours to draw `cell` in, as (foreground, background), once its
    /// attributes have been applied.
    fn colors(&self, cell: &Cell) -> (Rgb, Rgb) {
        let mut fg = self.theme.resolve_fg(cell.fg);
        let mut bg = self.theme.resolve_bg(cell.bg);
        if cell.attrs.contains(Attrs::INVERSE) {
            std::mem::swap(&mut fg, &mut bg);
        }
        if cell.attrs.contains(Attrs::DIM) {
            fg = fg.mix(bg, DIM_AMOUNT);
        }
        (fg, bg)
    }

    /// Paints `area` in `bg`, then draws the cell's character and its lines
    /// over that in `fg`, touching nothing outside `area`.
    ///
    /// `area` starts at the cell's top-left corner. It is normally all the
    /// cells the character occupies, and is narrower when only part of the
    /// character may be drawn.
    fn draw_character(
        &mut self,
        canvas: &mut Canvas<'_>,
        cell: &Cell,
        area: Rect,
        fg: Rgb,
        bg: Rgb,
    ) {
        if area.intersect(canvas.bounds()).is_empty() {
            return;
        }
        canvas.fill_rect(area, bg);
        let attrs = cell.attrs;
        if attrs.intersects(Attrs::HIDDEN | Attrs::WIDE_SPACER) {
            return;
        }

        // Blank cells, which are most cells, need no glyph.
        if cell.ch > ' ' {
            let style = Style::new(attrs.contains(Attrs::BOLD), attrs.contains(Attrs::ITALIC));
            let glyph = self.glyphs.glyph(cell.ch, style, cells_occupied(cell));
            let (left, top) = (
                area.left + i64::from(glyph.left),
                area.top + i64::from(glyph.top),
            );
            canvas.blend_coverage(left, top, glyph.width, glyph.coverage, area, fg);
        }

        let metrics = self.glyphs.metrics();
        let lines = [
            (Attrs::UNDERLINE, metrics.underline_top),
            (Attrs::STRIKETHROUGH, metrics.strikethrough_top),
        ];
        for (attr, top) in lines {
            if attrs.contains(attr) {
                let line = Rect {
                    top: area.top + i64::from(top),
                    bottom: area.top + i64::from(top + metrics.stroke),
                    ..area
                };
                canvas.fill_rect(line.intersect(area), fg);
            }
        }
    }
}

/// How many cells wide the character in `cell` is.
fn cells_occupied(cell: &Cell) -> u32 {
    if cell.attrs.contains(Attrs::WIDE) {
        2
    } else {
        1
    }
}
