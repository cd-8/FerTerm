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
//!
//! [`Fonts`] reads the fonts to draw with: the platform's usual monospace
//! family, an installed family by its name, or a font file. Where the user
//! may have asked for a file or a family, [`Fonts::find`] reads the first
//! of the three that there is to use, and says why it passed over what was
//! asked for:
//!
//! ```ignore
//! let (fonts, unused) = Fonts::find(file.as_deref(), family.as_deref());
//! if let Some(reason) = unused.family {
//!     warn(format!("font family {family:?}: {reason}"));
//! }
//! let fonts = fonts?;
//! let grid = Renderer::new(fonts.clone(), 16.0, theme.clone())?;
//! let title = Renderer::new(fonts, 13.0, title_theme)?;
//! ```
//!
//! Fonts are read once for all the renderers that draw with them. A clone
//! shares the files with its original, so making one costs next to nothing.

mod box_drawing;
mod canvas;
mod color;
mod fonts;
mod glyphs;
mod sky;
#[cfg(test)]
mod tests;

pub use canvas::Canvas;
pub use color::{Rgb, Theme};
pub use fonts::{Fonts, UnusedFonts};
pub use glyphs::FontError;
pub use sky::{Scene, Sky, Sun};

use std::mem;

use canvas::Rect;
use ferterm_core::{Attrs, Cell, CursorShape};
use glyphs::{GlyphCache, Style};

/// How far `DIM` moves the foreground toward the background, out of 255.
const DIM_AMOUNT: u8 = 85;

/// How far being selected moves a cell's background toward the theme's
/// selection colour, out of 255.
const SELECTION_AMOUNT: u8 = 128;

/// How far a flash moves a cell's background toward the theme's text, out of
/// 255: enough to see on a screen of any scheme, light or dark, and not so
/// much as to make the text hard to read for the moment it lasts.
const FLASH_AMOUNT: u8 = 56;

/// How far the theme's background is moved toward its hint colour behind
/// text that has a label on it, out of 255: enough to see what the label is
/// on, and little enough that the theme's text reads on it nearly as it does
/// elsewhere and that the label itself, which is all that colour, stands out.
const HINTED_AMOUNT: u8 = 64;

/// How far the keys of a label that have been typed are moved toward what
/// lies behind them, out of 255: they are done with, and still to be read.
const TYPED_AMOUNT: u8 = 150;

/// Why cells are set apart from the text around them, which decides how they
/// look.
///
/// Listed from the weakest to the strongest, and ordered that way: where two
/// claim the same cell, the greater is the one to show.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum HighlightKind {
    /// A pane that flashes as its bell is told: all of its cells that are
    /// not set apart in another way.
    Flash,
    /// Text the user has selected.
    Selection,
    /// Text that a search found.
    Match,
    /// The one match the search is at.
    CurrentMatch,
    /// Text that has a label on it, for the user to pick it by. It is what
    /// picking the label takes, so it is shown in the theme's colours and
    /// can be read whatever colours it was printed in, but for what its
    /// cells conceal, which is no part of it.
    Hinted,
    /// The keys of such a label that have been typed.
    LabelTyped,
    /// The keys of such a label that are still to type.
    Label,
    /// A row of a list that is shown over the text.
    Listed,
    /// The one row of such a list that is chosen.
    Chosen,
}

/// Turns cells into pixels, in one font at one size and with one theme.
///
/// A character's glyph is rasterised the first time it is drawn in a given
/// style (regular, bold, italic or bold italic) and then kept, so drawing
/// text that has been seen before only copies pixels. The glyphs kept never
/// take more than a few megabytes: output with tens of thousands of distinct
/// characters makes the renderer drop them all and rasterise again what is
/// drawn from then on.
///
/// A character the font lacks is drawn from another installed font that has
/// it, in every style alike, and made to fit the cells it occupies: smaller
/// if it must be, on the same baseline, and nowhere outside them. Only one
/// that none of those fonts has is drawn as the font's missing-glyph box, and
/// so is every character of the private use areas that the font lacks, since
/// what such a character looks like is the font's own to say. The other
/// fonts are looked for when a character is first missing: until then they
/// cost nothing, and a character costs a search only the first time it is
/// drawn.
///
/// The lines of Box Drawing and the Block Elements (U+2500 to U+259F) come
/// from no font. The renderer draws them itself to the size of the cell, so
/// that they meet their neighbours exactly at every font size.
pub struct Renderer {
    theme: Theme,
    glyphs: GlyphCache,
}

impl Renderer {
    /// Creates a renderer that draws `fonts` at `font_px` pixels per em, a
    /// size that is first brought into the range 4 to 256.
    ///
    /// Fails if the regular face is not a usable font. Nothing else is done
    /// with the fonts until text is drawn, so this takes microseconds.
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

    /// Exchanges the theme the renderer draws in with `theme`, which draws
    /// what is drawn from then on in the colours that were in `theme`, and
    /// leaves the colours it had in `theme`, to be put back by another swap.
    ///
    /// This is for drawing something in colours of its own with the glyphs
    /// the renderer has kept: what a glyph is does not depend on its colours,
    /// so there is no renderer to make, and nothing is rasterised again.
    pub fn swap_theme(&mut self, theme: &mut Theme) {
        mem::swap(&mut self.theme, theme);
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
        self.draw_run(canvas, x, y, cells, None);
    }

    /// Draws a run of cells as [`Renderer::draw_cells`] does, set apart from
    /// other text in the way of `kind`.
    ///
    /// Every cell keeps its character, and a hidden one stays hidden. A
    /// selected cell keeps its colours as well, with its background brought
    /// halfway to the theme's selection colour. One with a label on it keeps
    /// neither of its colours: its character is in the theme's foreground,
    /// on the theme's background brought a quarter of the way to the hint
    /// colour. So it can be read whatever colours the cell asks for, also
    /// where they are two that the theme has alike. Only a character that
    /// its cell conceals (`Cell::conceals`) shows no more than without the
    /// label. Any other is repainted, with the character in whichever of
    /// the cell's own two colours is easier to read there: a match in the
    /// theme's colour for it, a label in the hint colour, and the row of a
    /// list in the colour of the strip, which for the chosen row is brought
    /// halfway to the selection colour. The keys of a label that have been
    /// typed are fainter than those still to type.
    pub fn draw_highlighted(
        &mut self,
        canvas: &mut Canvas<'_>,
        x: i32,
        y: i32,
        cells: &[Cell],
        kind: HighlightKind,
    ) {
        self.draw_run(canvas, x, y, cells, Some(kind));
    }

    /// Draws a run of cells whose top-left corner is at pixel (x, y), all of
    /// them highlighted alike or none of them.
    fn draw_run(
        &mut self,
        canvas: &mut Canvas<'_>,
        x: i32,
        y: i32,
        cells: &[Cell],
        highlight: Option<HighlightKind>,
    ) {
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
            let (fg, bg) = match highlight {
                Some(kind) => self.highlighted(kind, cell),
                None => self.colors(cell),
            };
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
                let text = readable_on(cursor, fg, bg);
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

    /// Draws the cursor of a place the keyboard is not in over `cell`, whose
    /// top-left corner is at pixel (x, y): the outline of a block cursor,
    /// whatever shape the cursor has where the keyboard is. It is two cells
    /// wide on a `WIDE` cell.
    ///
    /// Draw the cell itself first. The outline runs along the inside of its
    /// edges and leaves the rest as it was. To remove it, draw its cells
    /// again.
    pub fn draw_cursor_outline(&mut self, canvas: &mut Canvas<'_>, x: i32, y: i32, cell: &Cell) {
        let metrics = self.glyphs.metrics();
        let width = cells_occupied(cell) * metrics.cell_width;
        let area = Rect::new(x.into(), y.into(), width.into(), metrics.cell_height.into());
        let thickness = i64::from(metrics.stroke);
        let sides = [
            Rect {
                bottom: area.top + thickness,
                ..area
            },
            Rect {
                top: area.bottom - thickness,
                ..area
            },
            Rect {
                right: area.left + thickness,
                ..area
            },
            Rect {
                left: area.right - thickness,
                ..area
            },
        ];
        for side in sides {
            canvas.fill_rect(side.intersect(area), self.theme.cursor);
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

    /// The colours to draw `cell` in, as (foreground, background), when it
    /// is highlighted in the way of `kind`.
    fn highlighted(&self, kind: HighlightKind, cell: &Cell) -> (Rgb, Rgb) {
        let theme = &self.theme;
        let (fg, bg) = self.colors(cell);
        let repainted = |surface: Rgb| (readable_on(surface, fg, bg), surface);
        match kind {
            HighlightKind::Flash => (fg, bg.mix(theme.foreground, FLASH_AMOUNT)),
            HighlightKind::Selection => (fg, bg.mix(theme.selection, SELECTION_AMOUNT)),
            HighlightKind::Match => repainted(theme.search_match),
            HighlightKind::CurrentMatch => repainted(theme.current_match),
            HighlightKind::Hinted => {
                // Neither of the cell's colours: they are the shell's, and
                // may be the theme's background on itself. What the cell
                // conceals stays unseen, being no part of what is picked.
                let surface = theme.background.mix(theme.hint, HINTED_AMOUNT);
                let text = if cell.conceals() {
                    surface
                } else {
                    theme.foreground
                };
                (text, surface)
            }
            HighlightKind::LabelTyped => {
                let (text, surface) = repainted(theme.hint);
                (text.mix(surface, TYPED_AMOUNT), surface)
            }
            HighlightKind::Label => repainted(theme.hint),
            HighlightKind::Listed => repainted(theme.strip),
            HighlightKind::Chosen => repainted(theme.strip.mix(theme.selection, SELECTION_AMOUNT)),
        }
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

/// Whichever of a cell's two colours is easier to read on `surface`, for the
/// character of a cell that is repainted in that colour.
fn readable_on(surface: Rgb, fg: Rgb, bg: Rgb) -> Rgb {
    if bg.contrast(surface) >= fg.contrast(surface) {
        bg
    } else {
        fg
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
