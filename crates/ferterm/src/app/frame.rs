//! The picture of the window, kept from one frame to the next: the strip
//! along its top and the panes below.
//!
//! A [`Frame`] owns the pixels and what fills them. Because the pixels
//! persist, bringing the picture up to date means repainting only what
//! changed: the strip when it looks different, and of each pane the rows its
//! terminal reports and those where the pane does not look as it was drawn
//! before. Nothing here knows about a window: the frame is a block of memory
//! that something else puts on the screen.
//!
//! Where the strip ends, where the cells are and where the lines between
//! panes run is the knowledge of `layout`, which everything that paints or
//! tells a place apart asks. What the pixels show of one pane, and so what a
//! change to it repaints, is that of `shown`.

mod layout;
mod marks;
mod shown;

use std::io;
use std::ops::RangeInclusive;

use ferterm_core::{Size, Terminal};

pub use self::layout::{Edge, Target};
use self::layout::{Layout, Rect};
use self::shown::{Painter, Scratch, Shown};
use super::area::Area;
use super::pane::PaneId;
use super::strip::{Button, Look, Strip};
pub use crate::render::HighlightKind;
use crate::render::{Canvas, Fonts, Renderer, Rgb, Theme};

/// One pane as the picture should show it, apart from what is in its
/// terminal.
///
/// A draw takes the panes of one tab, each with its terminal. Asking whether
/// a draw is due takes the same panes without. Their areas must not overlap.
#[derive(Clone, Copy, Debug)]
pub struct PaneView<'a> {
    /// Names the pane from one draw to the next: what the picture shows of
    /// it is remembered by this, so no two panes of a draw have the same.
    pub id: PaneId,
    /// The cells the pane takes, within the grid of the picture. The
    /// terminal is shown from the top-left cell of the area: one larger than
    /// the area is cut off at its right and its bottom, and one smaller
    /// leaves the rest of the area blank.
    pub area: Area,
    /// What is shown over the terminal. Its positions are cells of this
    /// pane, from the pane's own top-left cell, and its prompt takes the
    /// pane's bottom row.
    pub overlay: &'a Overlay,
    /// The keyboard is in this pane. Its cursor is drawn as the shell asks
    /// and that of any other pane as an outline, and the lines between the
    /// panes are in the theme's accent where they run along this one.
    pub focused: bool,
}

/// What is shown over a terminal's own picture. Positions are viewport
/// cells: column and row, both from 0 at the top left. They need not be
/// cells that are shown: whatever lies outside the pane is left out.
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

/// A pixel buffer showing the window's strip and the panes of a tab, and the
/// fonts they are drawn in.
///
/// The strip is along the top. The grid of cells is below it, with a little
/// space around it that is the theme's background, as is whatever is left
/// over at the right and at the bottom where no further cell fits. The panes
/// share the grid: each has an area of it.
///
/// The setters do nothing when given what the frame already has.
pub struct Frame {
    renderer: Renderer,
    strip: Strip,
    /// Where the strip and the cells are in a picture of this size.
    layout: Layout,
    /// The font size asked for, in pixels per em at 100% scale, and the
    /// scale of the display. Their product is what the terminals' text is
    /// drawn at.
    font_px: f32,
    scale: f64,
    /// The window is maximised, and so has no edges to resize it by.
    maximized: bool,
    /// `width * height` pixels in the layout `Canvas` describes, which is
    /// also the one `softbuffer` presents.
    pixels: Vec<u32>,
    width: u32,
    height: u32,
    /// The pixels show nothing that can be kept: the next draw paints
    /// everything, not only what changed.
    stale: bool,
    /// What the pixels show of each pane that was in the last draw, in the
    /// order that draw was given them. A pane that is not in a draw is
    /// forgotten by it.
    panes: Vec<Shown>,
    /// The separators whose lines the pixels show, and the area of the pane
    /// along which those lines are drawn set apart: the one the keyboard
    /// was in.
    separators: Vec<Area>,
    focus: Option<Area>,
    /// Working memory of a draw.
    scratch: Scratch,
}

impl Frame {
    /// A frame without pixels yet, for a display of the given scale, where
    /// 1.0 is 100%. Its terminals are drawn in the system's monospace font
    /// at `font_px` pixels per em at 100% scale, and so at more on a display
    /// of a larger scale. Give it a size with [`Frame::resize`].
    ///
    /// # Errors
    ///
    /// Fails if no monospace font this program knows of is installed, or the
    /// one found cannot be used.
    pub fn new(font_px: f32, scale: f64) -> io::Result<Frame> {
        let renderer = renderer(font_px, scale)?;
        let strip = Strip::new(scale, renderer.theme())?;
        let layout = Layout::new(0, 0, scale, strip.metrics(), renderer.cell_size());
        Ok(Frame {
            renderer,
            strip,
            layout,
            font_px,
            scale,
            maximized: false,
            pixels: Vec::new(),
            width: 0,
            height: 0,
            stale: true,
            panes: Vec::new(),
            separators: Vec::new(),
            focus: None,
            scratch: Scratch::new(),
        })
    }

    /// Changes the size of the terminals' text, in pixels per em at 100%
    /// scale, which changes the size of a cell and so [`Frame::grid_size`].
    /// The strip stays as it is. On an error the frame keeps drawing as
    /// before.
    pub fn set_font_px(&mut self, font_px: f32) -> io::Result<()> {
        if font_px == self.font_px {
            return Ok(());
        }
        // The renderer cannot be resized, and it keeps the font files it was
        // given, so they are read again.
        self.renderer = renderer(font_px, self.scale)?;
        self.font_px = font_px;
        self.lay_out();
        Ok(())
    }

    /// Changes the scale of the display the picture is for. Everything in
    /// it changes size with that, the strip and the space around the cells
    /// included, and so does [`Frame::grid_size`]. On an error the frame
    /// keeps drawing as before.
    pub fn set_scale(&mut self, scale: f64) -> io::Result<()> {
        if scale == self.scale {
            return Ok(());
        }
        // Both follow the scale or neither does.
        let renderer = renderer(self.font_px, scale)?;
        self.strip.set_scale(scale)?;
        self.renderer = renderer;
        self.scale = scale;
        self.lay_out();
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
        // New memory and not the old made to fit: what a larger picture
        // took, that of a maximised window for one, is given back.
        self.pixels = vec![0; len];
        self.lay_out();
    }

    /// Sets the title, which the strip shows while it has fewer than two
    /// tabs to show.
    pub fn set_title(&mut self, title: &str) {
        self.strip.set_title(title);
    }

    /// Tells the strip its tabs: the label of each, from the left, and
    /// which one is the active one, counted from 0. From two tabs on the
    /// strip shows them in place of the title.
    ///
    /// Pass all of them every time: the strip finds out by itself whether
    /// anything it shows is different, and is painted again only then.
    pub fn set_tabs<S: AsRef<str>>(&mut self, labels: impl IntoIterator<Item = S>, active: usize) {
        self.strip.set_tabs(labels, active);
    }

    /// Says which button of the strip the pointer has hold of and how, or
    /// `None` for none of them. That button is drawn set apart.
    pub fn mark_button(&mut self, button: Option<(Button, Look)>) {
        self.strip.mark(button);
    }

    /// Says whether the window is maximised. Its maximise button then shows
    /// that it would put the window back, and [`Frame::target_at`] finds no
    /// edges to resize the window by.
    pub fn set_maximized(&mut self, maximized: bool) {
        self.maximized = maximized;
        self.strip.set_maximized(maximized);
    }

    /// True when a draw of `panes` and `separators` is due whether or not a
    /// terminal changed: the frame is new, its size, scale or font changed
    /// since it was drawn, the strip looks different, the separators are not
    /// those last drawn, or the panes are not, each with the area, the
    /// overlay and the focus it had then.
    ///
    /// This is cheap enough to ask after every event: it compares what it is
    /// given with what was drawn and stops at the first difference. Give it
    /// the panes in the order the draws get them, which saves it looking
    /// for each.
    pub fn is_stale<'a>(
        &self,
        panes: impl IntoIterator<Item = PaneView<'a>>,
        separators: &[Area],
    ) -> bool {
        if self.stale || self.strip.is_stale() || separators != self.separators {
            return true;
        }
        let mut count = 0;
        for view in panes {
            let in_place = self.panes.get(count).filter(|shown| shown.id() == view.id);
            let anywhere = || self.panes.iter().find(|shown| shown.id() == view.id);
            let shown = in_place.or_else(anywhere);
            if shown.is_none_or(|shown| shown.is_stale(&view)) {
                return true;
            }
            count += 1;
        }
        // Fewer than were drawn means that one of those is gone.
        count != self.panes.len()
    }

    /// How many whole cells fit in the picture below the strip, with the
    /// space around them: the size of the area the panes share. At least one
    /// cell each way, even when not one fits.
    pub fn grid_size(&self) -> Size {
        self.layout.grid_size()
    }

    /// The width and height in pixels of the smallest picture that holds
    /// `grid` cells along with the strip and the space around the cells.
    pub fn size_of(&self, grid: Size) -> (u32, u32) {
        self.layout.size_for(grid)
    }

    /// What the place at (x, y) of the picture is for: an edge of the
    /// window, a part of the strip, or the terminal. `None` for a place
    /// outside the picture.
    ///
    /// The strip is asked as it has been set, with its title or its tabs,
    /// whether or not that has been drawn yet.
    pub fn target_at(&self, x: f64, y: f64) -> Option<Target> {
        let strip = |x, y| self.strip.part_at(x, y);
        self.layout.target_at(x, y, self.maximized, strip)
    }

    /// Brings the picture up to date with the strip as it has been set, with
    /// `panes`, those of the tab that is shown, each with its terminal,
    /// whose damage is taken, and with the `separators` between them.
    ///
    /// Only what changed is repainted. The strip is, when its title, its
    /// marked button or the maximised state is not what was drawn before,
    /// and then nothing below it is for that. Of a pane, the rows are that
    /// its terminal reports and those where its overlay or its focus differ
    /// from the draw before. The frame remembers what it drew of each pane
    /// by the pane's id, so pass all of every pane's look every time, never
    /// what changed in it, and always the same terminal for the same id: the
    /// damage of one says nothing about what the picture shows of another.
    ///
    /// A pane that was not in the draw before, or had another area in it, is
    /// painted whole, and so is one whose terminal has another size. What a
    /// pane that is gone or has moved leaves uncovered becomes background.
    /// If the picture is new, has been resized or has a new scale or font,
    /// all of it is painted.
    ///
    /// Each pane is painted in its own area and nowhere else, and only as
    /// far as that area is on the grid: see [`PaneView::area`].
    ///
    /// A separator is an area one cell thick that no pane has. A thin line
    /// is drawn through the middle of it, down it if it is one column wide
    /// and along it otherwise, and lines that meet are joined. The parts of
    /// the lines that run along the pane with the keyboard are drawn in the
    /// theme's accent. The lines are painted again when the separators are
    /// not those of the draw before or the keyboard is in a pane somewhere
    /// else, and not otherwise.
    pub fn draw<'a>(
        &mut self,
        panes: impl IntoIterator<Item = (PaneView<'a>, &'a mut Terminal)>,
        separators: &[Area],
    ) {
        let strip_height = self.layout.strip_height().min(self.height);
        if self.stale || self.strip.is_stale() {
            // On a canvas that ends where the strip does, so that whatever
            // the strip draws, nothing of it lands on the panes.
            let mut canvas = Canvas::new(&mut self.pixels, self.width, strip_height);
            self.strip.draw(&mut canvas);
        }

        let theme = self.renderer.theme();
        let (background, plain, accent) = (theme.background, theme.separator, theme.accent);
        let layout = self.layout;
        let mut canvas = Canvas::new(&mut self.pixels, self.width, self.height);
        if self.stale {
            let below = self.height - strip_height;
            canvas.fill(0, strip_height as i32, self.width, below, background);
            // Nothing of any pane or line is in the pixels now.
            self.panes.clear();
            self.separators.clear();
            self.focus = None;
        }
        // Lines that are no longer wanted go first of all. A pane that takes
        // their place is painted after, and nothing else would rid the
        // space around the grid of them.
        let lines_moved = separators != self.separators;
        if lines_moved {
            for &old in &self.separators {
                fill(&mut canvas, layout.line(old, &self.separators), background);
            }
        }

        let mut painter = Painter {
            renderer: &mut self.renderer,
            canvas: &mut canvas,
            layout: &layout,
            scratch: &mut self.scratch,
        };
        // The panes this draw has come to are the first `count` of the list,
        // in its order. What is behind them is left from the draw before.
        let (mut count, mut rearranged, mut focus) = (0, lines_moved, None);
        for (view, terminal) in panes {
            let mut left = count..self.panes.len();
            match left.find(|&index| self.panes[index].id() == view.id) {
                Some(index) => self.panes.swap(count, index),
                None => {
                    self.panes.push(Shown::new(view.id));
                    let last = self.panes.len() - 1;
                    self.panes.swap(count, last);
                }
            }
            rearranged |= self.panes[count].draw(&view, terminal, &mut painter);
            if view.focused {
                focus = Some(view.area);
            }
            count += 1;
        }
        // A pane that was not in this draw is no longer shown, and what the
        // pixels had of it is not worth remembering.
        rearranged |= count < self.panes.len();
        self.panes.truncate(count);

        // Where a pane was and neither a pane nor a separator is now, its
        // picture is still there. Not where everything was just painted.
        if rearranged && !self.stale {
            let areas = self.panes.iter().map(Shown::area);
            let areas = areas.chain(separators.iter().copied());
            layout.gaps(areas, |gap| fill(&mut canvas, gap, background));
        }
        if lines_moved {
            // The cells of a separator may have been a pane's until now.
            for &separator in separators {
                let cells = layout.cells(layout.on_grid(separator));
                fill(&mut canvas, cells, background);
            }
            self.separators.clear();
            self.separators.extend_from_slice(separators);
        }
        if lines_moved || focus != self.focus {
            // All of every line, and over that the parts along the pane the
            // keyboard is in: those of a draw before are painted over.
            for &separator in separators {
                fill(&mut canvas, layout.line(separator, separators), plain);
            }
            let along = |&separator| layout.line_along(separator, separators, focus?);
            for part in separators.iter().filter_map(along) {
                fill(&mut canvas, part, accent);
            }
            self.focus = focus;
        }
        self.stale = false;
    }

    /// Works out again where everything is, which is due when the size of
    /// the picture, the scale or the size of a cell has changed. Nothing the
    /// pixels show can be kept then.
    fn lay_out(&mut self) {
        self.strip.set_width(self.width);
        let (strip, cell) = (self.strip.metrics(), self.renderer.cell_size());
        self.layout = Layout::new(self.width, self.height, self.scale, strip, cell);
        self.stale = true;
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

/// A renderer for the system's monospace font in the default theme, at
/// `font_px` pixels per em on a display at 100% scale and as much more as
/// `scale` says.
fn renderer(font_px: f32, scale: f64) -> io::Result<Renderer> {
    let fonts = Fonts::system_monospace()?;
    let font_px = font_px * scale as f32;
    Renderer::new(fonts, font_px, Theme::default()).map_err(io::Error::other)
}

/// Paints `rect` in `color`, as far as it is on the canvas.
fn fill(canvas: &mut Canvas<'_>, rect: Rect, color: Rgb) {
    canvas.fill(rect.left, rect.top, rect.width, rect.height, color);
}

#[cfg(test)]
mod tests {
    use super::super::strip::Part;
    use super::layout::Edge;
    use super::*;
    use crate::render::HighlightKind::{CurrentMatch, Match, Selection};
    use ferterm_core::Cell;
    use std::ops::Range;

    mod scenes;

    /// A colour that nothing draws, so a pixel holding it was not repainted.
    const MARK: u32 = 0x00FE_01FD;

    /// A frame at the default font size for a display at 100% scale, or
    /// `None` after saying why the calling test is skipped: a machine
    /// without a known font should not fail the tests.
    fn frame() -> Option<Frame> {
        match Frame::new(16.0, 1.0) {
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

    /// The pane of a frame that shows one: it fills the grid and has the
    /// keyboard.
    fn alone<'a>(frame: &Frame, overlay: &'a Overlay) -> PaneView<'a> {
        PaneView {
            id: PaneId(0),
            area: Area::of(frame.grid_size()),
            overlay,
            focused: true,
        }
    }

    /// Draws `terminal` as the only pane of `frame`, with `overlay` over it.
    fn draw(frame: &mut Frame, terminal: &mut Terminal, overlay: &Overlay) {
        let view = alone(frame, overlay);
        frame.draw([(view, terminal)], &[]);
    }

    /// Whether a draw of that one pane with `overlay` is due.
    fn is_stale(frame: &Frame, overlay: &Overlay) -> bool {
        frame.is_stale([alone(frame, overlay)], &[])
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

    /// The columns of pixels that the grid columns `cols` take.
    fn across(frame: &Frame, cols: Range<u32>) -> Range<u32> {
        let left = |col: u32| frame.layout.col_left(col as u16) as u32;
        left(cols.start)..left(cols.end)
    }

    /// The rows of pixels that the grid rows `rows` take.
    fn down(frame: &Frame, rows: Range<u32>) -> Range<u32> {
        let top = |row: u32| frame.layout.row_top(row as u16) as u32;
        top(rows.start)..top(rows.end)
    }

    /// The pixels of the cells of one grid row.
    fn row(frame: &Frame, row: u32) -> Vec<u32> {
        let cols = u32::from(frame.grid_size().cols);
        area(frame, across(frame, 0..cols), down(frame, row..row + 1))
    }

    /// The pixels of one cell.
    fn cell(frame: &Frame, col: u32, row: u32) -> Vec<u32> {
        area(
            frame,
            across(frame, col..col + 1),
            down(frame, row..row + 1),
        )
    }

    /// The pixels of the strip.
    fn strip(frame: &Frame) -> Vec<u32> {
        area(frame, 0..frame.width, 0..frame.layout.strip_height())
    }

    /// The pixels below the strip: the grid and the space around it.
    fn below_strip(frame: &Frame) -> Vec<u32> {
        area(
            frame,
            0..frame.width,
            frame.layout.strip_height()..frame.height,
        )
    }

    /// The pixels below the strip that the grid does not cover: the space
    /// above it, left of it, right of it and below it.
    fn margins(frame: &Frame) -> Vec<u32> {
        let grid = frame.grid_size();
        let (cols, rows) = (u32::from(grid.cols), u32::from(grid.rows));
        let (grid_across, grid_down) = (across(frame, 0..cols), down(frame, 0..rows));
        let below_strip = frame.layout.strip_height()..frame.height;
        let mut pixels = area(frame, 0..frame.width, below_strip.start..grid_down.start);
        pixels.extend(area(frame, 0..grid_across.start, below_strip.clone()));
        pixels.extend(area(frame, grid_across.end..frame.width, below_strip));
        pixels.extend(area(frame, 0..frame.width, grid_down.end..frame.height));
        pixels
    }

    fn mark_everything(frame: &mut Frame) {
        frame.pixels.fill(MARK);
    }

    /// Which of the grid's rows have been painted since everything was
    /// marked. Fails if a row was painted in part, or the strip or the
    /// margins at all.
    fn repainted_rows(frame: &Frame) -> Vec<u32> {
        assert!(all(&strip(frame), MARK), "the strip was painted");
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
        draw(&mut frame, &mut terminal, overlay);
        Some(frame.pixels)
    }

    /// The colour of a blank cell highlighted as `kind`, by the renderer's
    /// own account.
    fn highlight_color(frame: &mut Frame, kind: HighlightKind) -> u32 {
        let (width, height) = frame.renderer.cell_size();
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
        draw(&mut frame, &mut terminal, &Overlay::default());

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
        draw(&mut frame, &mut terminal, &Overlay::default());

        // A block on the blank cell after the text: third column, second row.
        assert!(all(&cell(&frame, 2, 1), cursor_color()));

        terminal.advance(b"\x1b[?25l");
        draw(&mut frame, &mut terminal, &Overlay::default());
        assert!(all(&cell(&frame, 2, 1), background()));
    }

    #[test]
    fn only_rows_that_changed_are_repainted() {
        let Some((mut frame, mut terminal)) = frame_of(Size::new(20, 4)) else {
            return;
        };
        draw(&mut frame, &mut terminal, &Overlay::default());
        mark_everything(&mut frame);

        // The cursor leaves the first row for the third, where `x` appears.
        terminal.advance(b"\x1b[3;1Hx");
        draw(&mut frame, &mut terminal, &Overlay::default());
        assert!(none(&row(&frame, 0), MARK));
        assert!(all(&row(&frame, 1), MARK));
        assert!(none(&row(&frame, 2), MARK));
        assert!(all(&row(&frame, 3), MARK));
        assert!(all(&margins(&frame), MARK));

        // With the cursor out of the picture and nothing changed, nothing is
        // painted at all.
        terminal.advance(b"\x1b[?25l");
        draw(&mut frame, &mut terminal, &Overlay::default());
        mark_everything(&mut frame);
        draw(&mut frame, &mut terminal, &Overlay::default());
        assert!(all(&frame.pixels, MARK));
    }

    #[test]
    fn a_cursor_that_stays_where_it_is_is_not_drawn_again() {
        let Some((mut frame, mut terminal)) = frame_of(Size::new(20, 4)) else {
            return;
        };
        terminal.advance(b"ab");
        draw(&mut frame, &mut terminal, &Overlay::default());
        mark_everything(&mut frame);
        draw(&mut frame, &mut terminal, &Overlay::default());
        assert!(all(&frame.pixels, MARK));
    }

    #[test]
    fn a_new_size_repaints_everything() {
        let Some((mut frame, mut terminal)) = frame_of(Size::new(20, 4)) else {
            return;
        };
        // Without a cursor, a draw that finds no change paints nothing.
        terminal.advance(b"\x1b[?25l");
        draw(&mut frame, &mut terminal, &Overlay::default());

        // The size it already has is no change.
        mark_everything(&mut frame);
        frame.resize(frame.width, frame.height);
        draw(&mut frame, &mut terminal, &Overlay::default());
        assert!(all(&frame.pixels, MARK));

        let (width, height) = frame.size_of(Size::new(30, 6));
        frame.resize(width + 7, height + 4);
        mark_everything(&mut frame);
        draw(&mut frame, &mut terminal, &Overlay::default());
        assert!(none(&frame.pixels, MARK));
        assert!(all(&margins(&frame), background()));
    }

    #[test]
    fn a_new_font_size_repaints_everything_and_changes_the_grid() {
        let Some((mut frame, mut terminal)) = frame_of(Size::new(20, 4)) else {
            return;
        };
        draw(&mut frame, &mut terminal, &Overlay::default());
        mark_everything(&mut frame);

        frame.set_font_px(32.0).unwrap();
        let grid = frame.grid_size();
        assert!(grid.cols < 20 && grid.rows < 4, "{grid:?}");
        draw(&mut frame, &mut terminal, &Overlay::default());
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
            draw(&mut frame, &mut terminal, &Overlay::default());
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
        draw(&mut frame, &mut terminal, &Overlay::default());
        assert!(!all(&row(&frame, 3), background()), "the last row is blank");
        assert!(all(&margins(&frame), background()));

        // The same when only the changed rows are repainted.
        for row in 1..=12 {
            terminal.advance(format!("\x1b[{row};1H\x1b[7m{full_row}\x1b[0m").as_bytes());
        }
        draw(&mut frame, &mut terminal, &Overlay::default());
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
        draw(&mut frame, &mut terminal, &Overlay::default());
        // The last line of pixels of the first row, under both its cells.
        let bottom = down(&frame, 0..1).end;
        let under_both_cells = area(&frame, across(&frame, 0..2), bottom - 1..bottom);
        assert!(all(&under_both_cells, cursor_color()));
    }

    #[test]
    fn the_overlay_cursor_is_drawn_and_the_shell_cursor_is_not() {
        let Some((mut frame, mut terminal)) = frame_of(Size::new(20, 4)) else {
            return;
        };
        // The shell's cursor is on the blank cell after the text.
        terminal.advance(b"\r\nab");
        draw(&mut frame, &mut terminal, &cursor_at(5, 2));
        assert!(all(&cell(&frame, 5, 2), cursor_color()));
        assert!(all(&cell(&frame, 2, 1), background()));

        // Nor does it matter that the shell has no cursor to show.
        terminal.advance(b"\x1b[?25l");
        draw(&mut frame, &mut terminal, &cursor_at(7, 3));
        assert!(all(&cell(&frame, 7, 3), cursor_color()));
        assert!(all(&cell(&frame, 5, 2), background()));
    }

    #[test]
    fn a_cursor_that_moves_repaints_the_row_it_leaves_and_the_one_it_enters() {
        let Some((mut frame, mut terminal)) = frame_of(Size::new(20, 5)) else {
            return;
        };
        draw(&mut frame, &mut terminal, &cursor_at(1, 1));

        mark_everything(&mut frame);
        draw(&mut frame, &mut terminal, &cursor_at(4, 3));
        assert_eq!(repainted_rows(&frame), [1, 3]);
        assert!(all(&cell(&frame, 4, 3), cursor_color()));
        assert!(all(&row(&frame, 1), background()));

        // Along a row, that row alone.
        mark_everything(&mut frame);
        draw(&mut frame, &mut terminal, &cursor_at(5, 3));
        assert_eq!(repainted_rows(&frame), [3]);

        // The shell's cursor moves unseen meanwhile. The terminal reports
        // the rows it left and entered, and no cursor appears on them.
        mark_everything(&mut frame);
        terminal.advance(b"\x1b[5;1H");
        draw(&mut frame, &mut terminal, &cursor_at(5, 3));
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
            draw(&mut frame, &mut terminal, &overlay);
            mark_everything(&mut frame);
            draw(&mut frame, &mut terminal, &overlay);
            draw(&mut frame, &mut terminal, &overlay.clone());
            assert!(all(&frame.pixels, MARK), "{overlay:?}");
        }
    }

    #[test]
    fn the_shell_cursor_returns_when_the_overlay_has_none() {
        let Some((mut frame, mut terminal)) = frame_of(Size::new(20, 4)) else {
            return;
        };
        // The shell's cursor is on the first row, where it stays.
        draw(&mut frame, &mut terminal, &Overlay::default());
        mark_everything(&mut frame);
        draw(&mut frame, &mut terminal, &cursor_at(3, 2));
        assert_eq!(repainted_rows(&frame), [0, 2]);
        assert!(all(&row(&frame, 0), background()));

        mark_everything(&mut frame);
        draw(&mut frame, &mut terminal, &Overlay::default());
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
        draw(&mut frame, &mut terminal, &Overlay::default());
        mark_everything(&mut frame);
        draw(&mut frame, &mut terminal, &cursor_at(2, 1));
        assert!(all(&frame.pixels, MARK));
    }

    #[test]
    fn the_overlay_cursor_covers_a_double_width_character_whole() {
        let Some((mut frame, mut terminal)) = frame_of(Size::new(20, 4)) else {
            return;
        };
        // The shell's block cursor on a double-width character, to compare.
        terminal.advance("a\u{4e16}b\x1b[1;2H".as_bytes());
        draw(&mut frame, &mut terminal, &Overlay::default());
        let expected = frame.pixels.clone();

        // The same picture with the shell's cursor hidden and the overlay's
        // on either half of the character.
        terminal.advance(b"\x1b[?25l");
        for col in [1, 2] {
            draw(&mut frame, &mut terminal, &cursor_at(col, 0));
            assert!(frame.pixels == expected, "column {col}");
        }
        // The block is there, and two cells wide: it reaches the corners.
        let (columns, rows) = (across(&frame, 1..3), down(&frame, 0..1));
        for x in [columns.start, columns.end - 1] {
            for y in [rows.start, rows.end - 1] {
                assert_eq!(area(&frame, x..x + 1, y..y + 1), [cursor_color()]);
            }
        }
    }

    #[test]
    fn an_overlay_cursor_outside_the_grid_is_not_drawn() {
        let Some((mut frame, mut terminal)) = frame_of(Size::new(20, 4)) else {
            return;
        };
        draw(&mut frame, &mut terminal, &Overlay::default());
        // Just outside the grid, and as far outside it as positions go.
        for (col, row) in [(20, 0), (0, 4), (20, 4), (u16::MAX, 2), (2, u16::MAX)] {
            draw(&mut frame, &mut terminal, &cursor_at(col, row));
            // Not even the shell's cursor is left.
            assert!(all(&below_strip(&frame), background()), "({col}, {row})");
        }

        // A cursor that was on the grid before the frame shrank.
        draw(&mut frame, &mut terminal, &cursor_at(19, 3));
        let (width, height) = frame.size_of(Size::new(10, 2));
        frame.resize(width + 5, height + 3);
        draw(&mut frame, &mut terminal, &cursor_at(19, 3));
        assert!(all(&below_strip(&frame), background()));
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
        let overlay = highlights([
            run(0, 3..=5, Selection),
            run(1, 1..=3, Match),
            run(3, 19..=19, CurrentMatch),
        ]);
        draw(&mut frame, &mut terminal, &overlay);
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
            draw(&mut frame, &mut terminal, &highlights(runs));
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
        draw(&mut frame, &mut terminal, &before);

        // One run as it was, one longer, one gone and one new.
        mark_everything(&mut frame);
        let after = highlights([
            run(5, 1..=1, CurrentMatch),
            run(3, 0..=5, Match),
            run(1, 2..=8, Selection),
        ]);
        draw(&mut frame, &mut terminal, &after);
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
        assert!(is_stale(&frame, &same_look));
        draw(&mut frame, &mut terminal, &same_look);
        assert!(all(&frame.pixels, MARK));
        assert!(!is_stale(&frame, &same_look));

        // Another kind is a change, and so is the end of a highlight.
        let other_kind = highlights([run(1, 2..=8, Match), run(3, 0..=5, Match)]);
        draw(&mut frame, &mut terminal, &other_kind);
        assert_eq!(repainted_rows(&frame), [1, 5]);
        mark_everything(&mut frame);
        draw(&mut frame, &mut terminal, &Overlay::default());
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
        draw(&mut frame, &mut terminal, &overlay);

        // A letter arrives on the row, right of the run.
        mark_everything(&mut frame);
        terminal.advance(b"\x1b[2;8Hx");
        draw(&mut frame, &mut terminal, &overlay);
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
            draw(&mut frame, &mut terminal, &overlay);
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
        draw(&mut frame, &mut terminal, &overlay);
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
        draw(&mut frame, &mut terminal, &overlay);
        assert!(all(&margins(&frame), background()));
        assert!(all(&row(&frame, 1), background()));
        assert!(all(&row(&frame, 2), found));

        // And when it has grown, with its terminal: more of the runs shows.
        let grid = Size::new(30, 6);
        let (width, height) = frame.size_of(grid);
        frame.resize(width + 5, height + 3);
        terminal.resize(grid);
        draw(&mut frame, &mut terminal, &overlay);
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
        draw(&mut frame, &mut terminal, &overlay);
        assert!(all(&cell(&frame, 2, 1), selection));
        assert!(all(&cell(&frame, 3, 1), cursor_color()));
        assert!(all(&cell(&frame, 4, 1), selection));

        overlay.cursor = Some((6, 1));
        draw(&mut frame, &mut terminal, &overlay);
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
        draw(&mut frame, &mut terminal, &prompt("/a"));

        mark_everything(&mut frame);
        draw(&mut frame, &mut terminal, &prompt("/ab"));
        assert_eq!(repainted_rows(&frame), [4]);

        mark_everything(&mut frame);
        draw(&mut frame, &mut terminal, &prompt("/ab"));
        assert!(all(&frame.pixels, MARK));

        draw(&mut frame, &mut terminal, &Overlay::default());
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
        draw(&mut frame, &mut terminal, &Overlay::default());

        mark_everything(&mut frame);
        draw(&mut frame, &mut terminal, &prompt("/"));
        assert_eq!(repainted_rows(&frame), [1, 4]);
        assert!(all(&row(&frame, 1), background()));

        mark_everything(&mut frame);
        draw(&mut frame, &mut terminal, &Overlay::default());
        assert_eq!(repainted_rows(&frame), [1, 4]);
        assert!(all(&cell(&frame, 0, 1), cursor_color()));
    }

    #[test]
    fn the_prompt_stays_when_the_terminal_changes_its_bottom_row() {
        let Some((mut frame, mut terminal)) = frame_of(Size::new(20, 4)) else {
            return;
        };
        draw(&mut frame, &mut terminal, &prompt("/ab"));
        let before = row(&frame, 3);

        // The row is painted again, as it was.
        mark_everything(&mut frame);
        terminal.advance(b"\x1b[4;1Hdddddddddd\x1b[1;1H");
        draw(&mut frame, &mut terminal, &prompt("/ab"));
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
        draw(&mut frame, &mut terminal, &overlay);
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
                    draw(&mut frame, &mut terminal, overlay);
                    assert!(all(&margins(&frame), background()), "{grid:?}");
                    let shown = below_strip(&frame);
                    assert!(!all(&shown, background()), "{grid:?} is blank");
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
            draw(&mut frame, &mut terminal, &overlay);
            assert!(!is_stale(&frame, &overlay));
            assert_eq!(frame.pixels().len(), (width * height) as usize);
        }
    }

    #[test]
    fn a_frame_is_stale_until_it_has_drawn_the_overlay_asked_about() {
        let Some((mut frame, mut terminal)) = frame_of(Size::new(20, 4)) else {
            return;
        };
        let (none, cursor) = (Overlay::default(), cursor_at(1, 1));
        assert!(is_stale(&frame, &none), "a new frame shows nothing");

        draw(&mut frame, &mut terminal, &none);
        assert!(!is_stale(&frame, &none));
        assert!(is_stale(&frame, &cursor));

        draw(&mut frame, &mut terminal, &cursor);
        assert!(!is_stale(&frame, &cursor));
        assert!(!is_stale(&frame, &cursor.clone()));
        assert!(is_stale(&frame, &cursor_at(1, 2)));
        assert!(is_stale(&frame, &none));

        // Every part of an overlay counts.
        let full = full_overlay();
        draw(&mut frame, &mut terminal, &full);
        assert!(!is_stale(&frame, &full));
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
            assert!(is_stale(&frame, other), "{other:?}");
        }

        // An overlay that cannot be shown is still the one that was drawn.
        let outside = cursor_at(u16::MAX, u16::MAX);
        draw(&mut frame, &mut terminal, &outside);
        assert!(!is_stale(&frame, &outside));

        frame.resize(frame.width + 1, frame.height);
        assert!(is_stale(&frame, &outside));
        draw(&mut frame, &mut terminal, &outside);
        frame.set_font_px(20.0).unwrap();
        assert!(is_stale(&frame, &outside));
    }

    fn strip_color() -> u32 {
        pixel(Theme::default().strip)
    }

    #[test]
    fn the_strip_is_along_the_top_and_the_cells_start_below_it() {
        let Some((mut frame, mut terminal)) = frame_of(Size::new(60, 6)) else {
            return;
        };
        frame.set_title("FerTerm");
        // A first row of inverse blanks, which paints every pixel of its
        // cells in the foreground colour, and no cursor.
        let light = pixel(Theme::default().foreground);
        terminal.advance(format!("\x1b[?25l\x1b[7m{}", " ".repeat(60)).as_bytes());
        draw(&mut frame, &mut terminal, &Overlay::default());

        // The strip is 32 pixels tall and as wide as the picture, and all
        // but its title and its icons is its own colour.
        let strip = strip(&frame);
        assert_eq!(strip.len(), (frame.width * 32) as usize);
        let plain = strip.iter().filter(|&&pixel| pixel == strip_color());
        assert!(plain.count() * 10 > strip.len() * 9);
        for x in [0, frame.width - 1] {
            assert_eq!(area(&frame, x..x + 1, 0..32), [strip_color(); 32]);
            assert_eq!(area(&frame, x..x + 1, 32..33), [background()]);
        }

        // The cells start six pixels below it and eight from the left edge.
        assert!(all(&row(&frame, 0), light));
        assert_eq!(area(&frame, 8..9, 38..39), [light]);
        assert_eq!(area(&frame, 7..8, 38..39), [background()]);
        assert_eq!(area(&frame, 8..9, 37..38), [background()]);
        assert!(all(&row(&frame, 1), background()));
        assert!(all(&margins(&frame), background()));
    }

    #[test]
    fn what_the_terminal_and_the_overlay_change_leaves_the_strip_alone() {
        let Some((mut frame, mut terminal)) = frame_of(Size::new(60, 6)) else {
            return;
        };
        frame.set_title("FerTerm");
        draw(&mut frame, &mut terminal, &Overlay::default());

        mark_everything(&mut frame);
        terminal.advance(b"text\r\nmore text\r\n");
        draw(&mut frame, &mut terminal, &Overlay::default());
        draw(&mut frame, &mut terminal, &cursor_at(3, 3));
        draw(&mut frame, &mut terminal, &full_overlay());
        assert!(!all(&below_strip(&frame), MARK), "nothing was drawn");
        assert!(all(&strip(&frame), MARK));
    }

    #[test]
    fn a_change_to_the_strip_repaints_the_strip_alone() {
        let Some((mut frame, mut terminal)) = frame_of(Size::new(60, 6)) else {
            return;
        };
        // Something of everything below the strip, to see that it stays.
        terminal.advance(b"text\r\nmore text");
        let overlay = full_overlay();
        frame.set_title("FerTerm");

        let changes: [fn(&mut Frame); 7] = [
            |frame| frame.set_title("FerTerm [NORMAL]"),
            |frame| frame.mark_button(Some((Button::Maximize, Look::Hover))),
            |frame| frame.mark_button(Some((Button::Maximize, Look::Pressed))),
            |frame| frame.mark_button(Some((Button::Close, Look::Pressed))),
            |frame| frame.mark_button(None),
            |frame| frame.set_maximized(true),
            |frame| frame.set_maximized(false),
        ];
        for (index, change) in changes.iter().enumerate() {
            draw(&mut frame, &mut terminal, &overlay);
            let before = strip(&frame);
            mark_everything(&mut frame);
            change(&mut frame);
            assert!(is_stale(&frame, &overlay), "change {index}");
            draw(&mut frame, &mut terminal, &overlay);
            assert!(none(&strip(&frame), MARK), "change {index}");
            assert!(strip(&frame) != before, "change {index} does not show");
            assert!(all(&below_strip(&frame), MARK), "change {index}");
            assert!(!is_stale(&frame, &overlay));

            // What the strip already shows is no change.
            mark_everything(&mut frame);
            change(&mut frame);
            assert!(!is_stale(&frame, &overlay), "change {index}, made again");
            draw(&mut frame, &mut terminal, &overlay);
            assert!(all(&frame.pixels, MARK), "change {index}, made again");
        }
    }

    #[test]
    fn the_strip_is_the_same_whatever_the_size_of_the_terminals_text() {
        let Some((mut frame, mut terminal)) = frame_of(Size::new(60, 6)) else {
            return;
        };
        frame.set_title("FerTerm");
        draw(&mut frame, &mut terminal, &Overlay::default());
        let before = strip(&frame);

        for font_px in [40.0, 72.0, 6.0] {
            frame.set_font_px(font_px).unwrap();
            draw(&mut frame, &mut terminal, &Overlay::default());
            assert!(strip(&frame) == before, "at {font_px}");
            // And the cells start where they did.
            let origin = (frame.layout.col_left(0), frame.layout.row_top(0));
            assert_eq!(origin, (8, 38), "at {font_px}");
        }
    }

    #[test]
    fn a_new_scale_changes_the_size_of_everything() {
        let Some((mut frame, mut terminal)) = frame_of(Size::new(60, 6)) else {
            return;
        };
        let plain = Overlay::default();
        frame.set_title("FerTerm");
        draw(&mut frame, &mut terminal, &plain);
        let needed = frame.size_of(Size::new(60, 6));

        // The scale it has is no change.
        frame.set_scale(1.0).unwrap();
        assert!(!is_stale(&frame, &plain));

        frame.set_scale(2.0).unwrap();
        assert!(is_stale(&frame, &plain));
        // In the same pixels there is a strip twice as tall, twice the
        // space, and room for fewer cells of twice the size.
        assert_eq!(frame.layout.strip_height(), 64);
        let origin = (frame.layout.col_left(0), frame.layout.row_top(0));
        assert_eq!(origin, (16, 76));
        let grid = frame.grid_size();
        assert!((25..=30).contains(&grid.cols) && grid.rows <= 2, "{grid:?}");
        let (width, height) = frame.size_of(Size::new(60, 6));
        assert!(width > needed.0 * 19 / 10 && height > needed.1 * 19 / 10);

        mark_everything(&mut frame);
        draw(&mut frame, &mut terminal, &plain);
        assert!(none(&frame.pixels, MARK));
        assert_eq!(strip(&frame).len(), (frame.width * 64) as usize);
        assert!(all(&margins(&frame), background()));
    }

    #[test]
    fn a_place_in_the_picture_is_an_edge_a_part_of_the_strip_or_the_terminal() {
        let Some((mut frame, _)) = frame_of(Size::new(60, 6)) else {
            return;
        };
        let (right, bottom) = (frame.width - 1, frame.height - 1);
        let at = |frame: &Frame, x: u32, y: u32| frame.target_at(f64::from(x), f64::from(y));
        let close = Some(Target::Strip(Part::Button(Button::Close)));
        assert_eq!(at(&frame, 200, 16), Some(Target::Strip(Part::Grip)));
        assert_eq!(at(&frame, right - 20, 16), close);
        assert_eq!(at(&frame, 200, 100), Some(Target::Terminal));
        assert_eq!(at(&frame, right, 0), Some(Target::Edge(Edge::TopRight)));
        assert_eq!(at(&frame, 200, bottom), Some(Target::Edge(Edge::Bottom)));
        assert_eq!(at(&frame, right + 1, 16), None);
        assert_eq!(frame.target_at(-1.0, 16.0), None);

        // A maximised window has no edges.
        frame.set_maximized(true);
        assert_eq!(at(&frame, right, 0), close);
        assert_eq!(at(&frame, 200, bottom), Some(Target::Terminal));
        frame.set_maximized(false);
        assert_eq!(at(&frame, right, 0), Some(Target::Edge(Edge::TopRight)));

        // The buttons follow the right edge of the picture, and everything
        // follows the scale.
        frame.resize(400, 300);
        assert_eq!(at(&frame, 380, 16), close);
        assert_eq!(at(&frame, right - 20, 16), None);
        frame.set_scale(2.0).unwrap();
        assert_eq!(at(&frame, 380, 50), close);
        assert_eq!(at(&frame, 110, 63), Some(Target::Strip(Part::Grip)));
        assert_eq!(at(&frame, 110, 64), Some(Target::Terminal));

        // What is in the strip is where the strip has it, from the moment
        // it is told and before any of it is drawn: the button for a new
        // tab after the title, and the tabs when there are two or more.
        let button = |button| Some(Target::Strip(Part::Button(button)));
        assert_eq!(at(&frame, 60, 63), button(Button::NewTab));
        frame.set_scale(1.0).unwrap();
        frame.resize(916, 300);
        assert_eq!(at(&frame, 20, 16), button(Button::NewTab));
        frame.set_tabs(["one", "two", "three"], 0);
        assert_eq!(at(&frame, 20, 16), button(Button::Tab(0)));
        assert_eq!(at(&frame, 479, 31), button(Button::Tab(2)));
        assert_eq!(at(&frame, 480, 16), button(Button::NewTab));
        assert_eq!(at(&frame, 512, 16), Some(Target::Strip(Part::Grip)));
        assert_eq!(at(&frame, 479, 32), Some(Target::Terminal));
        // An edge comes before a tab as before anything else.
        assert_eq!(at(&frame, 200, 2), Some(Target::Edge(Edge::Top)));
        frame.set_tabs(["one"], 0);
        assert_eq!(at(&frame, 200, 16), Some(Target::Strip(Part::Grip)));
    }

    #[test]
    fn the_tabs_are_the_strips_to_paint_and_nothing_below_it_is_for_them() {
        let Some((mut frame, mut terminal)) = frame_of(Size::new(100, 6)) else {
            return;
        };
        terminal.advance(b"text\r\nmore text");
        let overlay = full_overlay();
        frame.set_title("FerTerm");
        draw(&mut frame, &mut terminal, &overlay);
        let titled = strip(&frame);

        let changes: [fn(&mut Frame); 5] = [
            |frame| frame.set_tabs(["one", "two"], 0),
            |frame| frame.set_tabs(["one", "two"], 1),
            |frame| frame.set_tabs(["one", "two", "three"], 1),
            |frame| frame.mark_button(Some((Button::Tab(0), Look::Hover))),
            |frame| frame.mark_button(Some((Button::NewTab, Look::Pressed))),
        ];
        for (index, change) in changes.iter().enumerate() {
            let before = strip(&frame);
            mark_everything(&mut frame);
            change(&mut frame);
            assert!(is_stale(&frame, &overlay), "change {index}");
            draw(&mut frame, &mut terminal, &overlay);
            assert!(none(&strip(&frame), MARK), "change {index}");
            assert!(strip(&frame) != before, "change {index} does not show");
            assert!(all(&below_strip(&frame), MARK), "change {index}");

            // What the strip already shows is no change.
            mark_everything(&mut frame);
            change(&mut frame);
            assert!(!is_stale(&frame, &overlay), "change {index}, made again");
            draw(&mut frame, &mut terminal, &overlay);
            assert!(all(&frame.pixels, MARK), "change {index}, made again");
        }

        // With one tab again, the strip is as it was with its title.
        frame.mark_button(None);
        frame.set_tabs(["one"], 0);
        draw(&mut frame, &mut terminal, &overlay);
        assert!(strip(&frame) == titled);
    }

    #[test]
    fn a_frame_that_shrinks_gives_back_the_memory_of_the_larger_picture() {
        let Some(mut frame) = frame() else { return };
        frame.resize(2000, 1000);
        frame.resize(200, 100);
        assert_eq!(frame.pixels().len(), 20_000);
        assert!(frame.pixels.capacity() < 40_000);
    }

    #[test]
    fn a_frame_shorter_than_its_strip_shows_as_much_of_the_strip_as_fits() {
        let Some(mut frame) = frame() else { return };
        frame.set_title("FerTerm");
        frame.resize(300, 10);
        let mut terminal = Terminal::new(frame.grid_size());
        terminal.advance(b"x");
        mark_everything(&mut frame);
        draw(&mut frame, &mut terminal, &full_overlay());
        assert!(none(&frame.pixels, MARK));
        assert_eq!(area(&frame, 150..151, 0..10), [strip_color(); 10]);
    }
}
