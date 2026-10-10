//! The picture of a terminal, kept from one frame to the next.
//!
//! A [`Frame`] owns the pixels and the renderer that fills them. Because the
//! pixels persist, bringing the picture up to date means repainting only the
//! rows that changed: those the terminal reports, and those where the
//! [`Overlay`] shown over the terminal is not the one that was drawn before.
//! Nothing here knows about a window: the frame is a block of memory that
//! something else puts on the screen.

mod marks;
mod prompt;

use std::io;
use std::mem;
use std::ops::RangeInclusive;

use ferterm_core::{Attrs, Cell, Cursor, CursorShape, Damage, Size, Terminal};

use self::marks::{Mark, Marks};
use self::prompt::PromptLine;
pub use crate::render::HighlightKind;
use crate::render::{Canvas, Fonts, Renderer, Theme};

/// What is shown over the terminal's own picture. Positions are viewport
/// cells: column and row, both from 0 at the top left. They need not be on
/// the grid: whatever lies outside it is left out.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Overlay {
    /// Where a block cursor is drawn, as (column, row), over whatever is
    /// there and over all of a double-width character. The shell's cursor is
    /// then not drawn, wherever it is. `None` draws the shell's cursor as
    /// usual.
    pub cursor: Option<(u16, u16)>,
    /// Runs of cells drawn highlighted, in any order. Where runs overlap,
    /// the strongest kind is the one shown: `CurrentMatch` before `Match`
    /// before `Selection`.
    pub highlights: Vec<Highlight>,
    /// A line of text shown on the bottom row in place of the terminal's:
    /// the search prompt. It is in the theme's plain colours, and a cursor
    /// follows its last character, which is the only cursor drawn for as
    /// long as there is a prompt. Text too long for the row loses its start,
    /// and control characters in it are left out.
    pub prompt: Option<String>,
}

/// A run of cells on one row that is drawn highlighted: every cell keeps its
/// character and takes the colours the theme has for `kind`.
///
/// A double-width character is highlighted whole, also by a run that has only
/// one of its two cells.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Highlight {
    pub row: u16,
    /// The first column and the last.
    pub cols: RangeInclusive<u16>,
    pub kind: HighlightKind,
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
    /// The highlight the pixels show on each cell of the grid: what the runs
    /// of `shown` come to there.
    marks: Marks,

    // What follows is working memory of a draw, kept from one to the next
    // only to be used again.
    /// Which rows the draw repaints.
    dirty: Vec<bool>,
    /// The marks before the draw, to find the rows where they changed.
    old_marks: Marks,
    /// The marks of the row being painted.
    row_marks: Vec<Mark>,
    /// The prompt's text as cells.
    prompt: PromptLine,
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
            marks: Marks::default(),
            dirty: Vec::new(),
            old_marks: Marks::default(),
            row_marks: Vec::new(),
            prompt: PromptLine::new(),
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
        let size = terminal.size();
        let (cols, rows) = (grid.cols.min(size.cols), grid.rows.min(size.rows));
        let cursor = cursor_to_draw(terminal, overlay);
        self.find_dirty_rows(&damage, overlay, cursor, rows);

        let background = self.renderer.theme().background;
        let (_, cell_height) = self.renderer.cell_size();
        let mut canvas = Canvas::new(&mut self.pixels, self.width, self.height);
        if self.stale {
            canvas.fill(0, 0, self.width, self.height, background);
        }
        for row in (0..rows).filter(|&row| self.dirty[usize::from(row)]) {
            let top = offset(row, cell_height);
            // The prompt has the last row to itself.
            let prompt = overlay.prompt.as_deref().filter(|_| row + 1 == rows);
            let (cells, cursor) = if let Some(text) = prompt {
                let (cells, col) = self.prompt.lay_out(text, cols);
                self.renderer.draw_cells(&mut canvas, 0, top, cells);
                (cells, Some((col, CursorShape::Block)))
            } else {
                let cells = terminal.row(row);
                let cells = &cells[..cells.len().min(usize::from(cols))];
                let (marks, scratch) = (self.marks.row(row), &mut self.row_marks);
                draw_marked(&mut self.renderer, &mut canvas, top, cells, marks, scratch);
                let cursor = cursor.filter(|cursor| cursor.row == row);
                (cells, cursor.map(|cursor| (cursor.col, cursor.shape)))
            };
            if let Some((col, shape)) = cursor {
                draw_cursor(&mut self.renderer, &mut canvas, top, cells, col, shape);
            }
        }
        self.stale = false;
    }

    /// Fills `self.dirty` with which of the first `rows` rows have to be
    /// repainted for the pixels to show what `damage` says the terminal
    /// changed, and `overlay` and `cursor` in place of what they show now.
    /// These two are recorded as shown, which is true once the dirty rows
    /// have been repainted.
    ///
    /// A row is repainted whole, with its highlights and the cursor on it,
    /// when any of what it shows has changed. This is the one place that
    /// decides which rows those are.
    fn find_dirty_rows(
        &mut self,
        damage: &Damage,
        overlay: &Overlay,
        cursor: Option<Cursor>,
        rows: u16,
    ) {
        let grid = self.grid_size();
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

        // The marks are what the runs come to on the grid, whose size only
        // changes when everything is repainted. Rows are compared as marks
        // and not as runs, so that only those that look different count.
        if self.stale || overlay.highlights != self.shown.highlights {
            mem::swap(&mut self.marks, &mut self.old_marks);
            self.marks.set(grid, &overlay.highlights);
            let (marks, old_marks) = (&self.marks, &self.old_marks);
            let changed = (0..rows).filter(|&row| marks.row(row) != old_marks.row(row));
            changed.for_each(&mut mark);
        }

        if overlay.prompt != self.shown.prompt {
            // The prompt is on the last row.
            mark(rows.saturating_sub(1));
        }

        // Copied part by part, into the memory the overlay before it used.
        let Overlay {
            cursor,
            highlights,
            prompt,
        } = overlay;
        self.shown.cursor = *cursor;
        self.shown.highlights.clone_from(highlights);
        self.shown.prompt.clone_from(prompt);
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

/// The cursor to draw on the terminal's rows: the overlay's if it has one,
/// or else the shell's if that is to be seen. Neither while there is a
/// prompt, which has a cursor of its own.
fn cursor_to_draw(terminal: &Terminal, overlay: &Overlay) -> Option<Cursor> {
    if overlay.prompt.is_some() {
        return None;
    }
    let block = |(col, row)| Cursor {
        col,
        row,
        visible: true,
        shape: CursorShape::Block,
    };
    let shell = || Some(terminal.cursor()).filter(|cursor| cursor.visible);
    overlay.cursor.map(block).or_else(shell)
}

/// Draws `cells` as a row with its top `top` pixels down the canvas, each
/// cell highlighted as `marks` has it for the cell's column.
///
/// A double-width character is highlighted whole, in the stronger of what
/// its two cells are marked with. `scratch` is working memory.
fn draw_marked(
    renderer: &mut Renderer,
    canvas: &mut Canvas<'_>,
    top: i32,
    cells: &[Cell],
    marks: &[Mark],
    scratch: &mut Vec<Mark>,
) {
    // The marks as the cells show them: both halves of a character alike.
    let shown = scratch;
    shown.clear();
    shown.extend(marks.iter().take(cells.len()));
    shown.resize(cells.len(), None);
    for col in 1..cells.len() {
        if cells[col].attrs.contains(Attrs::WIDE_SPACER) {
            let whole = shown[col - 1].max(shown[col]);
            shown[col - 1..=col].fill(whole);
        }
    }

    let (cell_width, _) = renderer.cell_size();
    let mut col = 0;
    for run in shown.chunk_by(|left, right| left == right) {
        let cells = &cells[usize::from(col)..][..run.len()];
        let left = offset(col, cell_width);
        match run[0] {
            Some(kind) => renderer.draw_highlighted(canvas, left, top, cells, kind),
            None => renderer.draw_cells(canvas, left, top, cells),
        }
        col += run.len() as u16;
    }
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
    use crate::render::HighlightKind::{CurrentMatch, Match, Selection};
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
            ..Overlay::default()
        }
    }

    fn run(row: u16, cols: RangeInclusive<u16>, kind: HighlightKind) -> Highlight {
        Highlight { row, cols, kind }
    }

    /// An overlay that is highlights and nothing else.
    fn highlights<const N: usize>(runs: [Highlight; N]) -> Overlay {
        Overlay {
            highlights: runs.into(),
            ..Overlay::default()
        }
    }

    /// An overlay that is a prompt and nothing else.
    fn prompt(text: &str) -> Overlay {
        Overlay {
            prompt: Some(text.to_owned()),
            ..Overlay::default()
        }
    }

    /// The pixels of a new frame of `grid` cells that shows `overlay` over
    /// what `output` leaves in a terminal. `None` where there is no font.
    fn picture(grid: Size, output: &str, overlay: &Overlay) -> Option<Vec<u32>> {
        let (mut frame, mut terminal) = frame_of(grid)?;
        terminal.advance(output.as_bytes());
        frame.draw(&mut terminal, overlay);
        Some(frame.pixels)
    }

    /// The colour of a blank cell highlighted as `kind`, by the renderer's
    /// own account.
    fn highlight_color(frame: &mut Frame, kind: HighlightKind) -> u32 {
        let (width, height) = frame.size_of(Size::new(1, 1));
        let mut pixels = vec![MARK; (width * height) as usize];
        let mut canvas = Canvas::new(&mut pixels, width, height);
        let blank = [Cell::default()];
        frame
            .renderer
            .draw_highlighted(&mut canvas, 0, 0, &blank, kind);
        assert!(all(&pixels, pixels[0]) && pixels[0] != MARK);
        pixels[0]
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
        let without_prompt = Overlay {
            prompt: None,
            ..full_overlay()
        };
        for overlay in [cursor_at(2, 0), without_prompt, full_overlay()] {
            frame.draw(&mut terminal, &overlay);
            mark_everything(&mut frame);
            frame.draw(&mut terminal, &overlay);
            frame.draw(&mut terminal, &overlay.clone());
            assert!(all(&frame.pixels, MARK), "{overlay:?}");
        }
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
    fn highlighted_cells_take_the_colours_of_their_kind_and_keep_their_characters() {
        let Some((mut frame, mut terminal)) = frame_of(Size::new(20, 4)) else {
            return;
        };
        let [selection, found, current] =
            [Selection, Match, CurrentMatch].map(|kind| highlight_color(&mut frame, kind));
        let colors = [background(), selection, found, current];
        for (index, color) in colors.iter().enumerate() {
            assert!(!colors[index + 1..].contains(color), "two look the same");
        }

        // An `M` in the third column of the second row, and no cursor.
        terminal.advance(b"\x1b[?25l\r\n  M");
        frame.draw(
            &mut terminal,
            &highlights([
                run(0, 3..=5, Selection),
                run(1, 1..=3, Match),
                run(3, 19..=19, CurrentMatch),
            ]),
        );
        for col in 0..20 {
            let expected = if (3..=5).contains(&col) {
                selection
            } else {
                background()
            };
            assert!(all(&cell(&frame, col, 0), expected), "column {col}");
        }
        assert!(all(&cell(&frame, 0, 1), background()));
        assert!(all(&cell(&frame, 1, 1), found));
        assert!(all(&cell(&frame, 3, 1), found));
        assert!(all(&cell(&frame, 4, 1), background()));
        assert!(all(&row(&frame, 2), background()));
        assert!(all(&cell(&frame, 18, 3), background()));
        assert!(all(&cell(&frame, 19, 3), current));
        assert!(all(&margins(&frame), background()));

        // The letter is still there, drawn on the highlight.
        let letter = cell(&frame, 2, 1);
        assert!(letter.contains(&found), "the letter is not highlighted");
        assert!(!all(&letter, found), "the letter is gone");
    }

    #[test]
    fn the_strongest_highlight_shows_where_runs_overlap() {
        let Some((mut frame, mut terminal)) = frame_of(Size::new(20, 4)) else {
            return;
        };
        let [selection, found, current] =
            [Selection, Match, CurrentMatch].map(|kind| highlight_color(&mut frame, kind));
        terminal.advance(b"\x1b[?25l");
        let runs = [
            run(1, 0..=9, Selection),
            run(1, 2..=5, Match),
            run(1, 4..=4, CurrentMatch),
        ];
        // Whichever comes first in the list.
        for order in [[0, 1, 2], [2, 1, 0], [1, 2, 0]] {
            let runs = order.map(|index| runs[index].clone());
            frame.draw(&mut terminal, &highlights(runs));
            let expected = [
                (0, selection),
                (1, selection),
                (2, found),
                (3, found),
                (4, current),
                (5, found),
                (6, selection),
                (9, selection),
                (10, background()),
            ];
            for (col, color) in expected {
                assert!(all(&cell(&frame, col, 1), color), "{order:?}, column {col}");
            }
        }
    }

    #[test]
    fn only_rows_whose_highlights_changed_are_repainted() {
        let Some((mut frame, mut terminal)) = frame_of(Size::new(20, 6)) else {
            return;
        };
        terminal.advance(b"\x1b[?25l");
        let before = highlights([
            run(1, 2..=8, Selection),
            run(3, 0..=4, Match),
            run(4, 5..=6, Match),
        ]);
        frame.draw(&mut terminal, &before);

        // One run as it was, one longer, one gone and one new.
        mark_everything(&mut frame);
        let after = highlights([
            run(5, 1..=1, CurrentMatch),
            run(3, 0..=5, Match),
            run(1, 2..=8, Selection),
        ]);
        frame.draw(&mut terminal, &after);
        assert_eq!(repainted_rows(&frame), [3, 4, 5]);
        assert!(all(&row(&frame, 4), background()));

        // Other runs that look the same are no change, though a draw was
        // due to find that out.
        mark_everything(&mut frame);
        let same_look = highlights([
            run(1, 2..=5, Selection),
            run(1, 4..=8, Selection),
            run(3, 0..=5, Match),
            run(5, 1..=1, Selection),
            run(5, 1..=1, CurrentMatch),
            run(9, 0..=3, Match),
        ]);
        assert!(frame.is_stale(&same_look));
        frame.draw(&mut terminal, &same_look);
        assert!(all(&frame.pixels, MARK));
        assert!(!frame.is_stale(&same_look));

        // Another kind is a change, and so is the end of a highlight.
        let other_kind = highlights([run(1, 2..=8, Match), run(3, 0..=5, Match)]);
        frame.draw(&mut terminal, &other_kind);
        assert_eq!(repainted_rows(&frame), [1, 5]);
        mark_everything(&mut frame);
        frame.draw(&mut terminal, &Overlay::default());
        assert_eq!(repainted_rows(&frame), [1, 3]);
        assert!(all(&row(&frame, 1), background()));
        assert!(all(&row(&frame, 3), background()));
    }

    #[test]
    fn a_row_the_terminal_changed_keeps_its_highlight() {
        let Some((mut frame, mut terminal)) = frame_of(Size::new(20, 4)) else {
            return;
        };
        let found = highlight_color(&mut frame, Match);
        terminal.advance(b"\x1b[?25l");
        let overlay = highlights([run(1, 0..=4, Match)]);
        frame.draw(&mut terminal, &overlay);

        // A letter arrives on the row, right of the run.
        mark_everything(&mut frame);
        terminal.advance(b"\x1b[2;8Hx");
        frame.draw(&mut terminal, &overlay);
        assert_eq!(repainted_rows(&frame), [1]);
        assert!(all(&cell(&frame, 0, 1), found));
        assert!(all(&cell(&frame, 4, 1), found));
        assert!(all(&cell(&frame, 5, 1), background()));
        assert!(!all(&cell(&frame, 7, 1), background()), "no letter");
    }

    #[test]
    fn a_highlight_takes_in_all_of_a_double_width_character() {
        let Some((mut frame, mut terminal)) = frame_of(Size::new(20, 4)) else {
            return;
        };
        let found = highlight_color(&mut frame, Match);
        // `a`, a character on the second and third columns, `b`.
        terminal.advance("a\u{4e16}b\x1b[?25l".as_bytes());
        let mut picture = |runs: &[Highlight]| {
            let overlay = Overlay {
                highlights: runs.to_vec(),
                ..Overlay::default()
            };
            frame.draw(&mut terminal, &overlay);
            frame.pixels.clone()
        };

        let whole = picture(&[run(0, 0..=2, Match)]);
        let cut = picture(&[run(0, 0..=1, Match)]);
        assert!(cut == whole, "a run that ends on the first half");
        let whole = picture(&[run(0, 1..=3, Match)]);
        let cut = picture(&[run(0, 2..=3, Match)]);
        assert!(cut == whole, "a run that starts on the second half");

        // Where two runs have a half each, the stronger has the character.
        let whole = picture(&[run(0, 0..=0, Selection), run(0, 1..=3, Match)]);
        let cut = picture(&[run(0, 0..=1, Selection), run(0, 2..=3, Match)]);
        assert!(cut == whole, "the stronger run has the second half");
        let whole = picture(&[run(0, 0..=2, Match), run(0, 3..=3, Selection)]);
        let cut = picture(&[run(0, 0..=1, Match), run(0, 2..=3, Selection)]);
        assert!(cut == whole, "the stronger run has the first half");

        // That last picture has the match on both halves, and the selection
        // on neither.
        let selection = highlight_color(&mut frame, Selection);
        for col in [1, 2] {
            let half = cell(&frame, col, 0);
            assert!(half.contains(&found) && none(&half, selection));
        }
        assert!(cell(&frame, 3, 0).contains(&selection));
    }

    #[test]
    fn highlights_are_cut_off_at_the_edges_of_the_grid() {
        let Some((mut frame, mut terminal)) = frame_of(Size::new(20, 4)) else {
            return;
        };
        let found = highlight_color(&mut frame, Match);
        terminal.advance(b"\x1b[?25l");
        let overlay = highlights([
            run(1, 18..=40, Match),
            run(2, 0..=u16::MAX, Match),
            // Not on the grid at all: right of it, below it, far from it.
            run(0, 20..=25, Match),
            run(4, 0..=19, Match),
            run(u16::MAX, u16::MAX..=u16::MAX, Match),
            // From a column to one before it is no cells.
            run(3, RangeInclusive::new(9, 2), Match),
        ]);
        frame.draw(&mut terminal, &overlay);
        assert!(all(&margins(&frame), background()));
        assert!(all(&row(&frame, 0), background()));
        assert!(all(&cell(&frame, 17, 1), background()));
        assert!(all(&cell(&frame, 18, 1), found));
        assert!(all(&cell(&frame, 19, 1), found));
        assert!(all(&row(&frame, 2), found));
        assert!(all(&row(&frame, 3), background()));

        // The same overlay when the frame has shrunk under it.
        let (width, height) = frame.size_of(Size::new(10, 3));
        frame.resize(width + 5, height + 3);
        frame.draw(&mut terminal, &overlay);
        assert!(all(&margins(&frame), background()));
        assert!(all(&row(&frame, 1), background()));
        assert!(all(&row(&frame, 2), found));

        // And when it has grown, with its terminal: more of the runs shows.
        let grid = Size::new(30, 6);
        let (width, height) = frame.size_of(grid);
        frame.resize(width + 5, height + 3);
        terminal.resize(grid);
        frame.draw(&mut terminal, &overlay);
        assert!(all(&margins(&frame), background()));
        assert!(all(&cell(&frame, 17, 1), background()));
        assert!(all(&cell(&frame, 29, 1), found));
        assert!(all(&row(&frame, 2), found));
        assert!(all(&cell(&frame, 19, 4), found));
        assert!(all(&cell(&frame, 20, 4), background()));
        assert!(all(&row(&frame, 5), background()));
    }

    #[test]
    fn the_cursor_is_drawn_over_a_highlight() {
        let Some((mut frame, mut terminal)) = frame_of(Size::new(20, 4)) else {
            return;
        };
        let selection = highlight_color(&mut frame, Selection);
        // The shell's cursor is on the fourth column of the second row.
        terminal.advance(b"\x1b[2;4H");
        let mut overlay = highlights([run(1, 0..=9, Selection)]);
        frame.draw(&mut terminal, &overlay);
        assert!(all(&cell(&frame, 2, 1), selection));
        assert!(all(&cell(&frame, 3, 1), cursor_color()));
        assert!(all(&cell(&frame, 4, 1), selection));

        overlay.cursor = Some((6, 1));
        frame.draw(&mut terminal, &overlay);
        assert!(all(&cell(&frame, 3, 1), selection));
        assert!(all(&cell(&frame, 6, 1), cursor_color()));
    }

    #[test]
    fn the_prompt_is_shown_on_the_bottom_row_with_the_only_cursor() {
        let grid = Size::new(20, 4);
        // Text on every row, and the shell's cursor on the second.
        let rows_above = "\x1b[1;1Haaaa\x1b[2;1Hbbbb\x1b[3;1Hcccc";
        let output = format!("{rows_above}\x1b[4;1Hdddddddddd\x1b[2;3H");
        let Some(shown) = picture(grid, &output, &prompt("/ab")) else {
            return;
        };
        // The same as when the shell has the prompt's text on the bottom
        // row, in its plain colours, and a block cursor after it.
        let typed = format!("{rows_above}\x1b[4;1H/ab");
        let expected = picture(grid, &typed, &Overlay::default()).unwrap();
        assert!(shown == expected);

        // The overlay's cursor is not drawn either, nor its highlights
        // where the prompt is.
        let overlay = Overlay {
            cursor: Some((7, 0)),
            highlights: vec![run(3, 0..=19, Match)],
            ..prompt("/ab")
        };
        let shown = picture(grid, &output, &overlay).unwrap();
        assert!(shown == expected);
    }

    #[test]
    fn a_prompt_that_changes_repaints_the_bottom_row_alone() {
        let Some((mut frame, mut terminal)) = frame_of(Size::new(20, 5)) else {
            return;
        };
        terminal.advance(b"\x1b[?25l");
        frame.draw(&mut terminal, &prompt("/a"));

        mark_everything(&mut frame);
        frame.draw(&mut terminal, &prompt("/ab"));
        assert_eq!(repainted_rows(&frame), [4]);

        mark_everything(&mut frame);
        frame.draw(&mut terminal, &prompt("/ab"));
        assert!(all(&frame.pixels, MARK));

        frame.draw(&mut terminal, &Overlay::default());
        assert_eq!(repainted_rows(&frame), [4]);
        assert!(all(&row(&frame, 4), background()));
    }

    #[test]
    fn a_prompt_that_comes_or_goes_repaints_the_row_of_the_cursor_too() {
        let Some((mut frame, mut terminal)) = frame_of(Size::new(20, 5)) else {
            return;
        };
        // The shell's cursor is on the second row.
        terminal.advance(b"\r\n");
        frame.draw(&mut terminal, &Overlay::default());

        mark_everything(&mut frame);
        frame.draw(&mut terminal, &prompt("/"));
        assert_eq!(repainted_rows(&frame), [1, 4]);
        assert!(all(&row(&frame, 1), background()));

        mark_everything(&mut frame);
        frame.draw(&mut terminal, &Overlay::default());
        assert_eq!(repainted_rows(&frame), [1, 4]);
        assert!(all(&cell(&frame, 0, 1), cursor_color()));
    }

    #[test]
    fn the_prompt_stays_when_the_terminal_changes_its_bottom_row() {
        let Some((mut frame, mut terminal)) = frame_of(Size::new(20, 4)) else {
            return;
        };
        frame.draw(&mut terminal, &prompt("/ab"));
        let before = row(&frame, 3);

        // The row is painted again, as it was.
        mark_everything(&mut frame);
        terminal.advance(b"\x1b[4;1Hdddddddddd\x1b[1;1H");
        frame.draw(&mut terminal, &prompt("/ab"));
        assert_eq!(repainted_rows(&frame), [3]);
        assert!(row(&frame, 3) == before);
    }

    #[test]
    fn a_prompt_too_long_for_the_row_shows_its_end() {
        let grid = Size::new(10, 2);
        let Some(shown) = picture(grid, "", &prompt("/abcdefghijklmnop")) else {
            return;
        };
        // Nine characters, and the cursor in the last column.
        let expected = picture(grid, "\x1b[2;1Hhijklmnop", &Overlay::default()).unwrap();
        assert!(shown == expected);
    }

    #[test]
    fn the_prompt_keeps_to_the_grid_when_the_terminal_is_larger() {
        // What a window shows when it is drawn after it shrank and before
        // its terminal did: the prompt on the last row there is room for,
        // and as much of its end as fits there.
        let grid = Size::new(20, 4);
        let Some((mut frame, _)) = frame_of(grid) else {
            return;
        };
        let overlay = prompt("/abcdefghijklmnopqrstuvwxyz");
        let mut terminal = Terminal::new(Size::new(60, 12));
        frame.draw(&mut terminal, &overlay);
        let expected = picture(grid, "", &overlay).unwrap();
        assert!(frame.pixels == expected);
        assert!(all(&cell(&frame, 19, 3), cursor_color()));
    }

    #[test]
    fn control_characters_in_the_prompt_do_nothing() {
        let grid = Size::new(30, 3);
        // What would clear the screen, turn the text red, move the cursor
        // and ring the bell, were it sent to a terminal as it is.
        let hostile = prompt("a\x1b[2J\x1b[41mb\r\n\tc\u{9b}5D\x07d");
        let Some(shown) = picture(grid, "text", &hostile) else {
            return;
        };
        let harmless = prompt("a[2J[41mbc5Dd");
        let expected = picture(grid, "text", &harmless).unwrap();
        assert!(shown == expected);
    }

    #[test]
    fn a_double_width_character_in_the_prompt_takes_two_cells() {
        let grid = Size::new(10, 2);
        let Some(shown) = picture(grid, "", &prompt("\u{4e16}x")) else {
            return;
        };
        // Two cells for the character and one for the `x`, then the cursor.
        let expected = picture(grid, "\x1b[2;1H\u{4e16}x", &Overlay::default()).unwrap();
        assert!(shown == expected);
    }

    /// An overlay with something of everything, most of it on few cells.
    fn full_overlay() -> Overlay {
        Overlay {
            cursor: Some((1, 1)),
            highlights: vec![
                run(0, 0..=u16::MAX, Selection),
                run(1, 0..=3, Match),
                run(2, 1..=1, CurrentMatch),
            ],
            prompt: Some("/a prompt with \u{4e16} in it".to_owned()),
        }
    }

    #[test]
    fn an_overlay_stays_out_of_the_margins_of_the_smallest_grids() {
        let Some(mut frame) = frame() else { return };
        let with_prompt = full_overlay();
        let without = Overlay {
            prompt: None,
            ..full_overlay()
        };
        for grid in [(1, 1), (1, 3), (2, 1), (3, 2)].map(|(cols, rows)| Size::new(cols, rows)) {
            let (width, height) = frame.size_of(grid);
            frame.resize(width + 5, height + 3);
            // A terminal of the frame's grid, and one far too large for it.
            for size in [grid, Size::new(80, 24)] {
                let mut terminal = Terminal::new(size);
                terminal.advance("\u{4e16}\u{754c}xyz".as_bytes());
                for overlay in [&with_prompt, &without, &with_prompt] {
                    frame.draw(&mut terminal, overlay);
                    assert!(all(&margins(&frame), background()), "{grid:?}");
                    assert!(!all(&frame.pixels, background()), "{grid:?} is blank");
                }
            }
        }
    }

    #[test]
    fn an_overlay_on_a_frame_too_small_for_a_cell_can_still_be_drawn() {
        let Some(mut frame) = frame() else { return };
        let overlay = full_overlay();
        for (width, height) in [(0, 0), (3, 2), (0, 9), (5, 0)] {
            frame.resize(width, height);
            let mut terminal = Terminal::new(frame.grid_size());
            frame.draw(&mut terminal, &overlay);
            assert!(!frame.is_stale(&overlay));
            assert_eq!(frame.pixels().len(), (width * height) as usize);
        }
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

        // Every part of an overlay counts.
        let full = full_overlay();
        frame.draw(&mut terminal, &full);
        assert!(!frame.is_stale(&full));
        let others = [
            Overlay {
                cursor: None,
                ..full.clone()
            },
            Overlay {
                highlights: full.highlights[1..].to_vec(),
                ..full.clone()
            },
            Overlay {
                prompt: Some("/another".to_owned()),
                ..full.clone()
            },
        ];
        for other in &others {
            assert!(frame.is_stale(other), "{other:?}");
        }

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
