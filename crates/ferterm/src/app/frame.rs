//! The picture of a terminal, kept from one frame to the next.
//!
//! A [`Frame`] owns the pixels and the renderer that fills them. Because the
//! pixels persist, bringing the picture up to date means repainting only the
//! rows the terminal reports as changed. Nothing here knows about a window:
//! the frame is a block of memory that something else puts on the screen.

use std::io;

use ferterm_core::{Attrs, Cell, Cursor, CursorShape, Size, Terminal};

use crate::render::{Canvas, Fonts, Renderer, Theme};

/// A pixel buffer showing a terminal, and the font it is drawn in.
///
/// The grid of cells starts at the top-left corner. Whatever the grid does
/// not cover, to the right of the last column and below the last row, is the
/// theme's background.
pub struct Frame {
    renderer: Renderer,
    /// `width * height` pixels in the layout `Canvas` describes, which is
    /// also the one `softbuffer` presents.
    pixels: Vec<u32>,
    width: u32,
    height: u32,
    /// The pixels do not show the terminal at all: the next draw paints
    /// everything, not only what changed.
    stale: bool,
    /// The cursor the pixels show, if they show one.
    cursor: Option<Cursor>,
    /// Which rows a draw repaints. Kept from one draw to the next only to
    /// use its memory again.
    dirty: Vec<bool>,
}

impl Frame {
    /// A frame without pixels yet, drawing in the system's monospace font at
    /// `font_px` pixels per em. Give it a size with [`Frame::resize`].
    ///
    /// # Errors
    ///
    /// Fails if no monospace font this program knows of is installed, or the
    /// one found cannot be used.
    pub fn new(font_px: f32) -> io::Result<Frame> {
        Ok(Frame {
            renderer: renderer(font_px)?,
            pixels: Vec::new(),
            width: 0,
            height: 0,
            stale: true,
            cursor: None,
            dirty: Vec::new(),
        })
    }

    /// Changes the font size, which changes the size of a cell and so
    /// [`Frame::grid_size`]. On an error the frame keeps drawing as before.
    pub fn set_font_px(&mut self, font_px: f32) -> io::Result<()> {
        // The renderer cannot be resized, and it keeps the font files it was
        // given, so they are read again.
        self.renderer = renderer(font_px)?;
        self.stale = true;
        Ok(())
    }

    /// Changes the size of the picture, in pixels. Either may be zero.
    pub fn resize(&mut self, width: u32, height: u32) {
        if (width, height) == (self.width, self.height) {
            return;
        }
        self.width = width;
        self.height = height;
        let len = (width as usize).saturating_mul(height as usize);
        self.pixels.clear();
        self.pixels.resize(len, 0);
        self.stale = true;
    }

    /// True when the pixels show nothing of use and the next draw paints all
    /// of them: the frame is new, or its size or font changed since it was
    /// drawn. A draw is then due whether or not the terminal changed.
    pub fn is_stale(&self) -> bool {
        self.stale
    }

    /// How many whole cells fit in the picture: the size the terminal shown in
    /// it should have. At least one cell each way, even when not one fits.
    pub fn grid_size(&self) -> Size {
        let (cell_width, cell_height) = self.renderer.cell_size();
        let fit = |pixels: u32, cell: u32| (pixels / cell).clamp(1, u32::from(u16::MAX)) as u16;
        Size::new(fit(self.width, cell_width), fit(self.height, cell_height))
    }

    /// The width and height in pixels that hold exactly `grid` cells.
    pub fn size_of(&self, grid: Size) -> (u32, u32) {
        let (cell_width, cell_height) = self.renderer.cell_size();
        let span = |cells: u16, cell: u32| u32::from(cells).saturating_mul(cell);
        (span(grid.cols, cell_width), span(grid.rows, cell_height))
    }

    /// Brings the picture up to date with `terminal`, taking its damage.
    ///
    /// Only the rows the terminal reports as changed are repainted, unless
    /// the picture is new, has been resized or has a new font; then all of it
    /// is.
    ///
    /// The terminal should have [`Frame::grid_size`] cells. One that is
    /// larger is shown as far as that grid goes and no further, so nothing is
    /// ever drawn outside the grid.
    ///
    /// Always draw the same terminal: the damage of one says nothing about
    /// what the frame shows of another.
    pub fn draw(&mut self, terminal: &mut Terminal) {
        // Taken even when everything is repainted, so that it does not ask
        // for the same rows again next time.
        let damage = terminal.take_damage();
        // Whatever is painted beyond the grid would stay there: later draws
        // repaint rows of the grid and nothing else.
        let grid = self.grid_size();
        let rows = grid.rows.min(terminal.size().rows);
        let cursor = Some(terminal.cursor()).filter(|cursor| cursor.visible);

        // A row is repainted whole, its cursor included, when anything it
        // shows has changed. This is the one place that decides which.
        self.dirty.clear();
        self.dirty.resize(usize::from(rows), self.stale);
        let dirty = &mut self.dirty;
        let mut mark = |row: u16| {
            // A row outside the picture has nothing to repaint.
            if let Some(dirty) = dirty.get_mut(usize::from(row)) {
                *dirty = true;
            }
        };
        damage.rows().for_each(&mut mark);
        if cursor != self.cursor {
            let rows = [self.cursor, cursor].into_iter().flatten();
            rows.for_each(|cursor| mark(cursor.row));
            self.cursor = cursor;
        }

        let background = self.renderer.theme().background;
        let (_, cell_height) = self.renderer.cell_size();
        let mut canvas = Canvas::new(&mut self.pixels, self.width, self.height);
        if self.stale {
            canvas.fill(0, 0, self.width, self.height, background);
        }
        for row in (0..rows).filter(|&row| self.dirty[usize::from(row)]) {
            let cells = terminal.row(row);
            let cells = &cells[..cells.len().min(usize::from(grid.cols))];
            let top = offset(row, cell_height);
            self.renderer.draw_cells(&mut canvas, 0, top, cells);
            if let Some(cursor) = cursor.filter(|cursor| cursor.row == row) {
                let (col, shape) = (cursor.col, cursor.shape);
                draw_cursor(&mut self.renderer, &mut canvas, top, cells, col, shape);
            }
        }
        self.stale = false;
    }

    /// The picture as of the last [`Frame::draw`]: `width() * height()`
    /// pixels, each `0x00RRGGBB`, in rows from the top.
    pub fn pixels(&self) -> &[u32] {
        &self.pixels
    }

    pub fn width(&self) -> u32 {
        self.width
    }

    pub fn height(&self) -> u32 {
        self.height
    }
}

/// A renderer for the system's monospace font in the default theme.
fn renderer(font_px: f32) -> io::Result<Renderer> {
    let fonts = Fonts::system_monospace()?;
    Renderer::new(fonts, font_px, Theme::default()).map_err(io::Error::other)
}

/// Draws a cursor of `shape` on column `col` of `cells`, a row that has just
/// been drawn with its top `top` pixels down the canvas.
///
/// The cursor covers a double-width character whole. One that would not lie
/// within the row is not drawn at all.
fn draw_cursor(
    renderer: &mut Renderer,
    canvas: &mut Canvas<'_>,
    top: i32,
    cells: &[Cell],
    col: u16,
    shape: CursorShape,
) {
    let on_second_half = cells
        .get(usize::from(col))
        .is_some_and(|cell| cell.attrs.contains(Attrs::WIDE_SPACER));
    let col = if on_second_half {
        col.saturating_sub(1)
    } else {
        col
    };
    let Some(cell) = cells.get(usize::from(col)) else {
        return;
    };
    let span = if cell.attrs.contains(Attrs::WIDE) {
        2
    } else {
        1
    };
    if usize::from(col) + span <= cells.len() {
        let (cell_width, _) = renderer.cell_size();
        renderer.draw_cursor(canvas, offset(col, cell_width), top, cell, shape);
    }
}

/// Where cell number `index` starts along an axis whose cells are `cell`
/// pixels long.
fn offset(index: u16, cell: u32) -> i32 {
    i32::try_from(u64::from(index) * u64::from(cell)).unwrap_or(i32::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::Rgb;
    use std::ops::Range;

    /// A colour that nothing draws, so a pixel holding it was not repainted.
    const MARK: u32 = 0x00FE_01FD;

    /// A frame at the default font size, or `None` after saying why the
    /// calling test is skipped: a machine without a known font should not
    /// fail the tests.
    fn frame() -> Option<Frame> {
        match Frame::new(16.0) {
            Ok(frame) => Some(frame),
            Err(error) => {
                eprintln!("skipped: {error}");
                None
            }
        }
    }

    /// A frame of `grid` cells and a few pixels more each way, as a window
    /// usually is, with a blank terminal that fits it.
    fn frame_of(grid: Size) -> Option<(Frame, Terminal)> {
        let mut frame = frame()?;
        let (width, height) = frame.size_of(grid);
        frame.resize(width + 5, height + 3);
        assert_eq!(frame.grid_size(), grid);
        Some((frame, Terminal::new(grid)))
    }

    fn pixel(Rgb(red, green, blue): Rgb) -> u32 {
        u32::from(red) << 16 | u32::from(green) << 8 | u32::from(blue)
    }

    fn background() -> u32 {
        pixel(Theme::default().background)
    }

    /// The pixels in the given columns and rows of pixels.
    fn area(frame: &Frame, columns: Range<u32>, rows: Range<u32>) -> Vec<u32> {
        let mut pixels = Vec::new();
        for y in rows {
            let start = (y * frame.width) as usize;
            pixels.extend(
                &frame.pixels[start + columns.start as usize..start + columns.end as usize],
            );
        }
        assert!(!pixels.is_empty(), "an empty area proves nothing");
        pixels
    }

    /// The pixels of the cells of one grid row.
    fn row(frame: &Frame, row: u32) -> Vec<u32> {
        let grid = frame.grid_size();
        let (grid_width, _) = frame.size_of(grid);
        let (_, cell_height) = frame.size_of(Size::new(1, 1));
        area(
            frame,
            0..grid_width,
            row * cell_height..(row + 1) * cell_height,
        )
    }

    /// The pixels the grid does not cover: right of it, then below it.
    fn margins(frame: &Frame) -> Vec<u32> {
        let (grid_width, grid_height) = frame.size_of(frame.grid_size());
        let mut pixels = area(frame, grid_width..frame.width, 0..frame.height);
        pixels.extend(area(frame, 0..frame.width, grid_height..frame.height));
        pixels
    }

    fn mark_everything(frame: &mut Frame) {
        frame.pixels.fill(MARK);
    }

    fn all(pixels: &[u32], expected: u32) -> bool {
        pixels.iter().all(|&pixel| pixel == expected)
    }

    fn none(pixels: &[u32], unexpected: u32) -> bool {
        !pixels.contains(&unexpected)
    }

    #[test]
    fn text_shows_on_its_rows_and_the_rest_is_background() {
        let Some((mut frame, mut terminal)) = frame_of(Size::new(20, 4)) else {
            return;
        };
        // Text on the first and third rows, and no cursor.
        terminal.advance(b"hello\r\n\r\nworld\x1b[?25l");
        frame.draw(&mut terminal);

        let background = background();
        assert!(!all(&row(&frame, 0), background), "the first row is blank");
        assert!(all(&row(&frame, 1), background));
        assert!(!all(&row(&frame, 2), background), "the third row is blank");
        assert!(all(&row(&frame, 3), background));
        assert!(all(&margins(&frame), background));
    }

    #[test]
    fn the_cursor_is_drawn_where_the_terminal_has_it() {
        let Some((mut frame, mut terminal)) = frame_of(Size::new(20, 4)) else {
            return;
        };
        terminal.advance(b"\r\nab");
        frame.draw(&mut terminal);

        // A block on the blank cell after the text: third column, second row.
        let (cell_width, cell_height) = frame.size_of(Size::new(1, 1));
        let cell = |frame: &Frame| {
            area(
                frame,
                2 * cell_width..3 * cell_width,
                cell_height..2 * cell_height,
            )
        };
        assert!(all(&cell(&frame), pixel(Theme::default().cursor)));

        terminal.advance(b"\x1b[?25l");
        frame.draw(&mut terminal);
        assert!(all(&cell(&frame), background()));
    }

    #[test]
    fn only_rows_that_changed_are_repainted() {
        let Some((mut frame, mut terminal)) = frame_of(Size::new(20, 4)) else {
            return;
        };
        frame.draw(&mut terminal);
        mark_everything(&mut frame);

        // The cursor leaves the first row for the third, where `x` appears.
        terminal.advance(b"\x1b[3;1Hx");
        frame.draw(&mut terminal);
        assert!(none(&row(&frame, 0), MARK));
        assert!(all(&row(&frame, 1), MARK));
        assert!(none(&row(&frame, 2), MARK));
        assert!(all(&row(&frame, 3), MARK));
        assert!(all(&margins(&frame), MARK));

        // With the cursor out of the picture and nothing changed, nothing is
        // painted at all.
        terminal.advance(b"\x1b[?25l");
        frame.draw(&mut terminal);
        mark_everything(&mut frame);
        frame.draw(&mut terminal);
        assert!(all(&frame.pixels, MARK));
    }

    #[test]
    fn a_cursor_that_stays_where_it_is_is_not_drawn_again() {
        let Some((mut frame, mut terminal)) = frame_of(Size::new(20, 4)) else {
            return;
        };
        terminal.advance(b"ab");
        frame.draw(&mut terminal);
        mark_everything(&mut frame);
        frame.draw(&mut terminal);
        assert!(all(&frame.pixels, MARK));
    }

    #[test]
    fn a_new_size_repaints_everything() {
        let Some((mut frame, mut terminal)) = frame_of(Size::new(20, 4)) else {
            return;
        };
        // Without a cursor, a draw that finds no change paints nothing.
        terminal.advance(b"\x1b[?25l");
        frame.draw(&mut terminal);

        // The size it already has is no change.
        mark_everything(&mut frame);
        frame.resize(frame.width, frame.height);
        frame.draw(&mut terminal);
        assert!(all(&frame.pixels, MARK));

        let (width, height) = frame.size_of(Size::new(30, 6));
        frame.resize(width + 7, height + 4);
        mark_everything(&mut frame);
        frame.draw(&mut terminal);
        assert!(none(&frame.pixels, MARK));
        assert!(all(&margins(&frame), background()));
    }

    #[test]
    fn a_new_font_size_repaints_everything_and_changes_the_grid() {
        let Some((mut frame, mut terminal)) = frame_of(Size::new(20, 4)) else {
            return;
        };
        frame.draw(&mut terminal);
        mark_everything(&mut frame);

        frame.set_font_px(32.0).unwrap();
        let grid = frame.grid_size();
        assert!(grid.cols < 20 && grid.rows < 4, "{grid:?}");
        frame.draw(&mut terminal);
        assert!(none(&frame.pixels, MARK));
    }

    #[test]
    fn the_grid_is_the_whole_cells_that_fit() {
        let Some(mut frame) = frame() else { return };
        let (width, height) = frame.size_of(Size::new(100, 30));
        frame.resize(width, height);
        assert_eq!(frame.grid_size(), Size::new(100, 30));
        frame.resize(width - 1, height - 1);
        assert_eq!(frame.grid_size(), Size::new(99, 29));
    }

    #[test]
    fn a_frame_too_small_for_a_cell_can_still_be_drawn() {
        let Some(mut frame) = frame() else { return };
        for (width, height) in [(0, 0), (3, 2), (0, 9), (5, 0)] {
            frame.resize(width, height);
            assert_eq!(frame.grid_size(), Size::new(1, 1));
            let mut terminal = Terminal::new(frame.grid_size());
            terminal.advance(b"x");
            frame.draw(&mut terminal);
            assert_eq!(frame.pixels().len(), (width * height) as usize);
        }
    }

    #[test]
    fn a_terminal_larger_than_the_grid_stays_out_of_the_margins() {
        // What a window shows when it is drawn after it shrank and before
        // its terminal did.
        let Some((mut frame, _)) = frame_of(Size::new(20, 4)) else {
            return;
        };
        let mut terminal = Terminal::new(Size::new(60, 12));
        let full_row = "#".repeat(60);
        for row in 1..=12 {
            terminal.advance(format!("\x1b[{row};1H{full_row}").as_bytes());
        }
        // An inverse cell would show in the margin even where a glyph has no
        // ink, and so would the cursor, which sits in the last column.
        terminal.advance(b"\x1b[5;1H\x1b[7m     \x1b[0m\x1b[12;60H");
        frame.draw(&mut terminal);
        assert!(!all(&row(&frame, 3), background()), "the last row is blank");
        assert!(all(&margins(&frame), background()));

        // The same when only the changed rows are repainted.
        for row in 1..=12 {
            terminal.advance(format!("\x1b[{row};1H\x1b[7m{full_row}\x1b[0m").as_bytes());
        }
        frame.draw(&mut terminal);
        assert!(all(&margins(&frame), background()));
    }

    #[test]
    fn the_cursor_covers_a_double_width_character_whole() {
        let Some((mut frame, mut terminal)) = frame_of(Size::new(20, 4)) else {
            return;
        };
        // A double-width character, with an underline cursor moved back onto
        // its second half.
        terminal.advance("\u{4e16}\x1b[4 q\x1b[1;2H".as_bytes());
        frame.draw(&mut terminal);
        let (cell_width, cell_height) = frame.size_of(Size::new(1, 1));
        let under_both_cells = area(&frame, 0..2 * cell_width, cell_height - 1..cell_height);
        assert!(all(&under_both_cells, pixel(Theme::default().cursor)));
    }
}
