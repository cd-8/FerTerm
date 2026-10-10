//! The picture of a terminal, kept from one frame to the next.
//!
//! A [`Frame`] owns the pixels and the renderer that fills them. Because the
//! pixels persist, bringing the picture up to date means repainting only the
//! rows that changed: those the terminal reports, and those where the
//! [`Overlay`] shown over the terminal is not the one that was drawn before.
//! Nothing here knows about a window: the frame is a block of memory that
//! something else puts on the screen.

use std::io;

use ferterm_core::{Attrs, Cell, Cursor, CursorShape, Size, Terminal};

use crate::render::{Canvas, Fonts, Renderer, Theme};

/// What is shown over the terminal's own picture. Positions are viewport
/// cells: column and row, both from 0 at the top left. They need not be on
/// the grid: whatever lies outside it is left out.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Overlay {
    /// Where a block cursor is drawn, as (column, row). The shell's cursor
    /// is then not drawn, wherever it is. `None` draws the shell's cursor as
    /// usual.
    pub cursor: Option<(u16, u16)>,
}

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
    /// The overlay the pixels show: the one last drawn.
    shown: Overlay,
    /// The cursor the pixels show, if they show one: the overlay's or the
    /// shell's.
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
            shown: Overlay::default(),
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

    /// True when a draw with `overlay` is due whether or not the terminal
    /// changed: the frame is new, its size or font changed since it was
    /// drawn, or it was last drawn with another overlay.
    pub fn is_stale(&self, overlay: &Overlay) -> bool {
        self.stale || *overlay != self.shown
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

    /// Brings the picture up to date with `terminal`, taking its damage, and
    /// with `overlay`, which is shown over it.
    ///
    /// Only the rows that changed are repainted: those the terminal reports,
    /// and those where `overlay` differs from the overlay of the draw before.
    /// The frame remembers that one, so pass all of the overlay every time
    /// and never what changed in it. If the picture is new, has been resized
    /// or has a new font, all of it is painted.
    ///
    /// The terminal should have [`Frame::grid_size`] cells. One that is
    /// larger is shown as far as that grid goes and no further, so nothing is
    /// ever drawn outside the grid.
    ///
    /// Always draw the same terminal: the damage of one says nothing about
    /// what the frame shows of another.
    pub fn draw(&mut self, terminal: &mut Terminal, overlay: &Overlay) {
        // Taken even when everything is repainted, so that it does not ask
        // for the same rows again next time.
        let damage = terminal.take_damage();
        // Whatever is painted beyond the grid would stay there: later draws
        // repaint rows of the grid and nothing else.
        let grid = self.grid_size();
        let rows = grid.rows.min(terminal.size().rows);
        let cursor = match overlay.cursor {
            Some((col, row)) => Some(Cursor {
                col,
                row,
                visible: true,
                shape: CursorShape::Block,
            }),
            None => Some(terminal.cursor()).filter(|cursor| cursor.visible),
        };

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
        self.shown.clone_from(overlay);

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

    /// The pixels of one cell.
    fn cell(frame: &Frame, col: u32, row: u32) -> Vec<u32> {
        let (cell_width, cell_height) = frame.size_of(Size::new(1, 1));
        area(
            frame,
            col * cell_width..(col + 1) * cell_width,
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

    /// Which of the grid's rows have been painted since everything was
    /// marked. Fails if a row was painted in part, or the margins at all.
    fn repainted_rows(frame: &Frame) -> Vec<u32> {
        assert!(all(&margins(frame), MARK), "the margins were painted");
        let rows = 0..u32::from(frame.grid_size().rows);
        let is_repainted = |&index: &u32| {
            let pixels = row(frame, index);
            assert!(
                all(&pixels, MARK) || none(&pixels, MARK),
                "row {index} was painted in part"
            );
            none(&pixels, MARK)
        };
        rows.filter(is_repainted).collect()
    }

    fn cursor_color() -> u32 {
        pixel(Theme::default().cursor)
    }

    /// An overlay that is a cursor and nothing else.
    fn cursor_at(col: u16, row: u16) -> Overlay {
        Overlay {
            cursor: Some((col, row)),
        }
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
        frame.draw(&mut terminal, &Overlay::default());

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
        frame.draw(&mut terminal, &Overlay::default());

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
        frame.draw(&mut terminal, &Overlay::default());
        assert!(all(&cell(&frame), background()));
    }

    #[test]
    fn only_rows_that_changed_are_repainted() {
        let Some((mut frame, mut terminal)) = frame_of(Size::new(20, 4)) else {
            return;
        };
        frame.draw(&mut terminal, &Overlay::default());
        mark_everything(&mut frame);

        // The cursor leaves the first row for the third, where `x` appears.
        terminal.advance(b"\x1b[3;1Hx");
        frame.draw(&mut terminal, &Overlay::default());
        assert!(none(&row(&frame, 0), MARK));
        assert!(all(&row(&frame, 1), MARK));
        assert!(none(&row(&frame, 2), MARK));
        assert!(all(&row(&frame, 3), MARK));
        assert!(all(&margins(&frame), MARK));

        // With the cursor out of the picture and nothing changed, nothing is
        // painted at all.
        terminal.advance(b"\x1b[?25l");
        frame.draw(&mut terminal, &Overlay::default());
        mark_everything(&mut frame);
        frame.draw(&mut terminal, &Overlay::default());
        assert!(all(&frame.pixels, MARK));
    }

    #[test]
    fn a_cursor_that_stays_where_it_is_is_not_drawn_again() {
        let Some((mut frame, mut terminal)) = frame_of(Size::new(20, 4)) else {
            return;
        };
        terminal.advance(b"ab");
        frame.draw(&mut terminal, &Overlay::default());
        mark_everything(&mut frame);
        frame.draw(&mut terminal, &Overlay::default());
        assert!(all(&frame.pixels, MARK));
    }

    #[test]
    fn a_new_size_repaints_everything() {
        let Some((mut frame, mut terminal)) = frame_of(Size::new(20, 4)) else {
            return;
        };
        // Without a cursor, a draw that finds no change paints nothing.
        terminal.advance(b"\x1b[?25l");
        frame.draw(&mut terminal, &Overlay::default());

        // The size it already has is no change.
        mark_everything(&mut frame);
        frame.resize(frame.width, frame.height);
        frame.draw(&mut terminal, &Overlay::default());
        assert!(all(&frame.pixels, MARK));

        let (width, height) = frame.size_of(Size::new(30, 6));
        frame.resize(width + 7, height + 4);
        mark_everything(&mut frame);
        frame.draw(&mut terminal, &Overlay::default());
        assert!(none(&frame.pixels, MARK));
        assert!(all(&margins(&frame), background()));
    }

    #[test]
    fn a_new_font_size_repaints_everything_and_changes_the_grid() {
        let Some((mut frame, mut terminal)) = frame_of(Size::new(20, 4)) else {
            return;
        };
        frame.draw(&mut terminal, &Overlay::default());
        mark_everything(&mut frame);

        frame.set_font_px(32.0).unwrap();
        let grid = frame.grid_size();
        assert!(grid.cols < 20 && grid.rows < 4, "{grid:?}");
        frame.draw(&mut terminal, &Overlay::default());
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
            frame.draw(&mut terminal, &Overlay::default());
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
        frame.draw(&mut terminal, &Overlay::default());
        assert!(!all(&row(&frame, 3), background()), "the last row is blank");
        assert!(all(&margins(&frame), background()));

        // The same when only the changed rows are repainted.
        for row in 1..=12 {
            terminal.advance(format!("\x1b[{row};1H\x1b[7m{full_row}\x1b[0m").as_bytes());
        }
        frame.draw(&mut terminal, &Overlay::default());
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
        frame.draw(&mut terminal, &Overlay::default());
        let (cell_width, cell_height) = frame.size_of(Size::new(1, 1));
        let under_both_cells = area(&frame, 0..2 * cell_width, cell_height - 1..cell_height);
        assert!(all(&under_both_cells, pixel(Theme::default().cursor)));
    }

    #[test]
    fn the_overlay_cursor_is_drawn_and_the_shell_cursor_is_not() {
        let Some((mut frame, mut terminal)) = frame_of(Size::new(20, 4)) else {
            return;
        };
        // The shell's cursor is on the blank cell after the text.
        terminal.advance(b"\r\nab");
        frame.draw(&mut terminal, &cursor_at(5, 2));
        assert!(all(&cell(&frame, 5, 2), cursor_color()));
        assert!(all(&cell(&frame, 2, 1), background()));

        // Nor does it matter that the shell has no cursor to show.
        terminal.advance(b"\x1b[?25l");
        frame.draw(&mut terminal, &cursor_at(7, 3));
        assert!(all(&cell(&frame, 7, 3), cursor_color()));
        assert!(all(&cell(&frame, 5, 2), background()));
    }

    #[test]
    fn a_cursor_that_moves_repaints_the_row_it_leaves_and_the_one_it_enters() {
        let Some((mut frame, mut terminal)) = frame_of(Size::new(20, 5)) else {
            return;
        };
        frame.draw(&mut terminal, &cursor_at(1, 1));

        mark_everything(&mut frame);
        frame.draw(&mut terminal, &cursor_at(4, 3));
        assert_eq!(repainted_rows(&frame), [1, 3]);
        assert!(all(&cell(&frame, 4, 3), cursor_color()));
        assert!(all(&row(&frame, 1), background()));

        // Along a row, that row alone.
        mark_everything(&mut frame);
        frame.draw(&mut terminal, &cursor_at(5, 3));
        assert_eq!(repainted_rows(&frame), [3]);

        // The shell's cursor moves unseen meanwhile. The terminal reports
        // the rows it left and entered, and no cursor appears on them.
        mark_everything(&mut frame);
        terminal.advance(b"\x1b[5;1H");
        frame.draw(&mut terminal, &cursor_at(5, 3));
        assert_eq!(repainted_rows(&frame), [0, 4]);
        assert!(all(&row(&frame, 0), background()));
        assert!(all(&row(&frame, 4), background()));
    }

    #[test]
    fn the_same_overlay_again_paints_nothing() {
        let Some((mut frame, mut terminal)) = frame_of(Size::new(20, 4)) else {
            return;
        };
        terminal.advance(b"text");
        let overlay = cursor_at(2, 0);
        frame.draw(&mut terminal, &overlay);
        mark_everything(&mut frame);
        frame.draw(&mut terminal, &overlay);
        frame.draw(&mut terminal, &overlay.clone());
        assert!(all(&frame.pixels, MARK));
    }

    #[test]
    fn the_shell_cursor_returns_when_the_overlay_has_none() {
        let Some((mut frame, mut terminal)) = frame_of(Size::new(20, 4)) else {
            return;
        };
        // The shell's cursor is on the first row, where it stays.
        frame.draw(&mut terminal, &Overlay::default());
        mark_everything(&mut frame);
        frame.draw(&mut terminal, &cursor_at(3, 2));
        assert_eq!(repainted_rows(&frame), [0, 2]);
        assert!(all(&row(&frame, 0), background()));

        mark_everything(&mut frame);
        frame.draw(&mut terminal, &Overlay::default());
        assert_eq!(repainted_rows(&frame), [0, 2]);
        assert!(all(&cell(&frame, 0, 0), cursor_color()));
        assert!(all(&row(&frame, 2), background()));
    }

    #[test]
    fn an_overlay_cursor_where_the_shell_cursor_is_changes_nothing() {
        let Some((mut frame, mut terminal)) = frame_of(Size::new(20, 4)) else {
            return;
        };
        terminal.advance(b"\r\nab");
        frame.draw(&mut terminal, &Overlay::default());
        mark_everything(&mut frame);
        frame.draw(&mut terminal, &cursor_at(2, 1));
        assert!(all(&frame.pixels, MARK));
    }

    #[test]
    fn the_overlay_cursor_covers_a_double_width_character_whole() {
        let Some((mut frame, mut terminal)) = frame_of(Size::new(20, 4)) else {
            return;
        };
        // The shell's block cursor on a double-width character, to compare.
        terminal.advance("a\u{4e16}b\x1b[1;2H".as_bytes());
        frame.draw(&mut terminal, &Overlay::default());
        let expected = frame.pixels.clone();

        // The same picture with the shell's cursor hidden and the overlay's
        // on either half of the character.
        terminal.advance(b"\x1b[?25l");
        for col in [1, 2] {
            frame.draw(&mut terminal, &cursor_at(col, 0));
            assert!(frame.pixels == expected, "column {col}");
        }
        // The block is there, and two cells wide: it reaches the corners.
        let (cell_width, cell_height) = frame.size_of(Size::new(1, 1));
        for x in [cell_width, 3 * cell_width - 1] {
            assert_eq!(area(&frame, x..x + 1, 0..1), [cursor_color()]);
            assert_eq!(
                area(&frame, x..x + 1, cell_height - 1..cell_height),
                [cursor_color()]
            );
        }
    }

    #[test]
    fn an_overlay_cursor_outside_the_grid_is_not_drawn() {
        let Some((mut frame, mut terminal)) = frame_of(Size::new(20, 4)) else {
            return;
        };
        frame.draw(&mut terminal, &Overlay::default());
        // Just outside the grid, and as far outside it as positions go.
        for (col, row) in [(20, 0), (0, 4), (20, 4), (u16::MAX, 2), (2, u16::MAX)] {
            frame.draw(&mut terminal, &cursor_at(col, row));
            // Not even the shell's cursor is left.
            assert!(all(&frame.pixels, background()), "({col}, {row})");
        }

        // A cursor that was on the grid before the frame shrank.
        frame.draw(&mut terminal, &cursor_at(19, 3));
        let (width, height) = frame.size_of(Size::new(10, 2));
        frame.resize(width + 5, height + 3);
        frame.draw(&mut terminal, &cursor_at(19, 3));
        assert!(all(&frame.pixels, background()));
    }

    #[test]
    fn a_frame_is_stale_until_it_has_drawn_the_overlay_asked_about() {
        let Some((mut frame, mut terminal)) = frame_of(Size::new(20, 4)) else {
            return;
        };
        let (none, cursor) = (Overlay::default(), cursor_at(1, 1));
        assert!(frame.is_stale(&none), "a new frame shows nothing");

        frame.draw(&mut terminal, &none);
        assert!(!frame.is_stale(&none));
        assert!(frame.is_stale(&cursor));

        frame.draw(&mut terminal, &cursor);
        assert!(!frame.is_stale(&cursor));
        assert!(!frame.is_stale(&cursor.clone()));
        assert!(frame.is_stale(&cursor_at(1, 2)));
        assert!(frame.is_stale(&none));

        // An overlay that cannot be shown is still the one that was drawn.
        let outside = cursor_at(u16::MAX, u16::MAX);
        frame.draw(&mut terminal, &outside);
        assert!(!frame.is_stale(&outside));

        frame.resize(frame.width + 1, frame.height);
        assert!(frame.is_stale(&outside));
        frame.draw(&mut terminal, &outside);
        frame.set_font_px(20.0).unwrap();
        assert!(frame.is_stale(&outside));
    }
}
