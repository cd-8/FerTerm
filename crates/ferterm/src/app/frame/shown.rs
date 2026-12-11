//! One pane in the picture: what the pixels show of it, and which of its rows
//! a change touches.

use std::mem;
use std::ops::Range;

use ferterm_core::{Attrs, Cell, Cursor, CursorShape, Damage, Size, Terminal};

use super::super::area::Area;
use super::super::line::Line;
use super::super::pane::PaneId;
use super::layout::{Layout, Rect};
use super::marks::{Mark, Marks};
use super::painted::Painted;
use super::{CursorLook, Overlay, PaneView};
use crate::render::{Canvas, HighlightKind, Renderer, Rgb, Theme};

/// What a draw paints with, which is the same for every pane of it: the
/// pixels, where the cells are in them, what turns cells into pixels, and
/// the note of which pixels were painted.
pub struct Painter<'a, 'pixels> {
    pub renderer: &'a mut Renderer,
    pub canvas: &'a mut Canvas<'pixels>,
    pub layout: &'a Layout,
    pub scratch: &'a mut Scratch,
    pub painted: &'a mut Painted,
}

impl Painter<'_, '_> {
    /// Paints `rect` in `color`, as far as it is in the picture, and notes
    /// it as painted.
    pub fn fill(&mut self, rect: Rect, color: Rgb) {
        fill(self.canvas, rect, color);
        self.painted.add(rect);
    }
}

/// Working memory of a draw, kept from one to the next only to be used
/// again, by whichever pane is being painted.
pub struct Scratch {
    /// Which rows of the pane the draw repaints.
    dirty: Vec<bool>,
    /// The pane's marks before the draw, to find the rows where they
    /// changed.
    old_marks: Marks,
    /// The marks of the row being painted.
    row_marks: Vec<Mark>,
    /// The prompt's text as cells, or that of a line of the notice.
    line: Line,
    /// The cells of a row of the notice.
    notice: Vec<Cell>,
    /// The cells of a row of the terminal with the overlay's patches over
    /// them.
    patched: Vec<Cell>,
}

impl Scratch {
    pub fn new() -> Scratch {
        Scratch {
            dirty: Vec::new(),
            old_marks: Marks::default(),
            row_marks: Vec::new(),
            line: Line::new(),
            notice: Vec::new(),
            patched: Vec::new(),
        }
    }
}

/// How much of a pane a draw shows, and where.
#[derive(Clone, Copy)]
struct Extent {
    /// The cells of the pane's area that are on the grid.
    area: Area,
    /// How many columns and rows of the terminal are shown in them: all it
    /// has, or as many as there are cells for.
    cols: u16,
    rows: u16,
    /// Every row has to be painted, not only those that changed.
    all: bool,
}

/// What the pixels show of one pane: everything a draw compares with to find
/// out what it has to repaint.
pub struct Shown {
    id: PaneId,
    /// Nothing of the pane is in the pixels yet.
    blank: bool,
    /// The area it was drawn in, and the size its terminal had then.
    area: Area,
    size: Size,
    focused: bool,
    /// Whether it was set apart as `PaneView::broadcast` and
    /// `PaneView::zoomed` say, which the frame draws outside of the pane.
    broadcast: bool,
    zoomed: bool,
    /// The colours it was drawn in, if they were not the window's.
    theme: Option<Theme>,
    /// How its cursor was drawn besides what its terminal said, and whether
    /// it was flashed, as `PaneView::cursor` and `PaneView::flash` say.
    look: CursorLook,
    flash: bool,
    /// The overlay that was drawn over it.
    overlay: Overlay,
    /// The cursor the pixels show on its terminal's rows, if they show one:
    /// the overlay's or the shell's.
    cursor: Option<Cursor>,
    /// The highlight the pixels show on each of its cells: what the runs of
    /// `overlay` come to there.
    marks: Marks,
}

impl Shown {
    /// The picture of a pane of which nothing has been drawn.
    pub fn new(id: PaneId) -> Shown {
        Shown {
            id,
            blank: true,
            area: Area::default(),
            size: Size::new(0, 0),
            focused: false,
            broadcast: false,
            zoomed: false,
            theme: None,
            look: CursorLook::default(),
            flash: false,
            overlay: Overlay::default(),
            cursor: None,
            marks: Marks::default(),
        }
    }

    pub fn id(&self) -> PaneId {
        self.id
    }

    /// The area the pane was last drawn in.
    pub fn area(&self) -> Area {
        self.area
    }

    /// True when the pixels do not show the pane as `view` has it, whether
    /// or not its terminal changed.
    pub fn is_stale(&self, view: &PaneView<'_>) -> bool {
        self.blank
            || view.area != self.area
            || view.focused != self.focused
            || view.broadcast != self.broadcast
            || view.zoomed != self.zoomed
            || view.theme != self.theme.as_ref()
            || view.cursor != self.look
            || view.flash != self.flash
            || *view.overlay != self.overlay
    }

    /// Brings the pixels of the pane up to date with `view` and with
    /// `terminal`, taking its damage. Returns true if the pane was not in
    /// the picture where it is now: it is new, or has another area.
    ///
    /// Then, and when the terminal has another size than before or the pane
    /// is to be drawn in other colours, all of the pane's area is painted:
    /// its rows, and the background where the terminal has no cells.
    /// Otherwise only the rows are that the terminal reports or where the
    /// look of the pane differs from what was drawn. Either way no pixel
    /// outside the area is touched, and what was painted is noted with the
    /// painter.
    ///
    /// A pane that has colours of its own is drawn in them, through the
    /// painter's renderer, which has its own colours back when this is done.
    pub fn draw(
        &mut self,
        view: &PaneView<'_>,
        terminal: &mut Terminal,
        painter: &mut Painter<'_, '_>,
    ) -> bool {
        let recoloured = view.theme != self.theme.as_ref();
        if recoloured {
            self.theme = view.theme.cloned();
        }
        match &mut self.theme {
            Some(theme) => {
                painter.renderer.swap_theme(theme);
                let moved = self.paint(view, terminal, painter, recoloured);
                // Those of the pane go back to where they are kept.
                if let Some(theme) = &mut self.theme {
                    painter.renderer.swap_theme(theme);
                }
                moved
            }
            None => self.paint(view, terminal, painter, recoloured),
        }
    }

    /// What `draw` does, with the renderer in the colours the pane is to be
    /// drawn in. `recoloured` says that they are not those of the draw
    /// before.
    fn paint(
        &mut self,
        view: &PaneView<'_>,
        terminal: &mut Terminal,
        painter: &mut Painter<'_, '_>,
        recoloured: bool,
    ) -> bool {
        // Taken even when everything is repainted, so that it does not ask
        // for the same rows again next time.
        let damage = terminal.take_damage();
        // Whatever is painted beyond the area would stay there: later draws
        // repaint rows of the pane and nothing else.
        let area = painter.layout.on_grid(view.area);
        let size = terminal.size();
        let moved = self.blank || view.area != self.area;
        let extent = Extent {
            area,
            cols: area.cols.min(size.cols),
            rows: area.rows.min(size.rows),
            // A flash is on every cell, so all rows change with it.
            all: moved || recoloured || size != self.size || view.flash != self.flash,
        };
        let cursor = cursor_to_draw(terminal, view.overlay, view.cursor);
        self.find_dirty_rows(&damage, view, cursor, extent, painter.scratch);

        let Painter {
            renderer,
            canvas,
            layout,
            scratch,
            painted,
        } = painter;
        let Extent { cols, rows, .. } = extent;
        let notice_rows = notice_rows(view.overlay, rows);
        for row in (0..rows).filter(|&row| scratch.dirty[usize::from(row)]) {
            let at = |col: u16| layout.cell(area, col, row);
            // The prompt has the last row to itself.
            let prompt = view.overlay.prompt.as_deref();
            let (cells, cursor) = if let Some(text) = prompt.filter(|_| row + 1 == rows) {
                let (cells, col) = scratch.line.end(text, cols);
                let (left, top) = at(0);
                renderer.draw_cells(canvas, left, top, cells);
                (cells, Some((col, CursorShape::Block)))
            } else if notice_rows.contains(&row) {
                // The lines end where the rows do, whichever there are
                // more of.
                let notice = &view.overlay.notice;
                let line = &notice[notice.len() - usize::from(notice_rows.end - row)];
                let text = scratch.line.start(line, cols.saturating_sub(NOTICE_INSET));
                let cells = notice_row(text, cols, &mut scratch.notice);
                let (left, top) = at(0);
                renderer.draw_cells(canvas, left, top, cells);
                continue;
            } else {
                let cells = terminal.row(row);
                let cells = &cells[..cells.len().min(usize::from(cols))];
                // From here on a patch is a cell of the row like any other.
                let cells = view.overlay.patches.over(row, cells, &mut scratch.patched);
                let (marks, row_marks) = (self.marks.row(row), &mut scratch.row_marks);
                let flash = view.flash;
                draw_marked(renderer, canvas, at, cells, (marks, flash), row_marks);
                let cursor = cursor.filter(|cursor| cursor.row == row);
                (cells, cursor.map(|cursor| (cursor.col, cursor.shape)))
            };
            if let Some((col, shape)) = cursor {
                // Where the keyboard is not, a cursor is an outline.
                let shape = view.focused.then_some(shape);
                draw_cursor(renderer, canvas, at, cells, col, shape);
            }
        }
        if extent.all {
            // A terminal smaller than the area leaves the rest of it blank:
            // what is right of its cells, and what is below them.
            let background = renderer.theme().background;
            let right = Area::new(area.col + cols, area.row, area.cols - cols, rows);
            let below = Area::new(area.col, area.row + rows, area.cols, area.rows - rows);
            fill(canvas, layout.cells(right), background);
            fill(canvas, layout.cells(below), background);
            // With that, every pixel of the area has been painted.
            painted.add(layout.cells(area));
        } else {
            // Of the rows that were painted, as much as the terminal has
            // cells for.
            let dirty = (0..rows).filter(|&row| scratch.dirty[usize::from(row)]);
            let cells = |row| layout.cells(Area::new(area.col, area.row + row, cols, 1));
            dirty.for_each(|row| painted.add(cells(row)));
        }

        self.blank = false;
        self.area = view.area;
        self.size = size;
        self.focused = view.focused;
        self.broadcast = view.broadcast;
        self.zoomed = view.zoomed;
        self.look = view.cursor;
        self.flash = view.flash;
        moved
    }

    /// Fills `scratch.dirty` with which of the rows that `extent` shows have
    /// to be repainted for the pixels to show what `damage` says the
    /// terminal changed, and the overlay of `view` and `cursor` in place of
    /// what they show now. These two are recorded as shown, which is true
    /// once the dirty rows have been repainted.
    ///
    /// A row is repainted whole, with its highlights and the cursor on it,
    /// when any of what it shows has changed. This is the one place that
    /// decides which rows those are.
    fn find_dirty_rows(
        &mut self,
        damage: &Damage,
        view: &PaneView<'_>,
        cursor: Option<Cursor>,
        extent: Extent,
        scratch: &mut Scratch,
    ) {
        let Extent {
            area, rows, all, ..
        } = extent;
        let Scratch {
            dirty, old_marks, ..
        } = scratch;
        dirty.clear();
        dirty.resize(usize::from(rows), all);
        let mut mark = |row: u16| {
            // A row outside the picture has nothing to repaint.
            if let Some(dirty) = dirty.get_mut(usize::from(row)) {
                *dirty = true;
            }
        };

        damage.rows().for_each(&mut mark);

        // A cursor is drawn another way where the keyboard is not, so one
        // that stays where it is changes all the same.
        let refocused = view.focused != self.focused;
        if cursor != self.cursor || refocused {
            let rows = [self.cursor, cursor].into_iter().flatten();
            rows.for_each(|cursor| mark(cursor.row));
            self.cursor = cursor;
        }

        // The marks are what the runs come to on the cells of the area,
        // whose size only changes when everything is repainted. Rows are
        // compared as marks and not as runs, so that only those that look
        // different count.
        let overlay = view.overlay;
        if all || overlay.highlights != self.overlay.highlights {
            mem::swap(&mut self.marks, old_marks);
            self.marks.set(area.size(), &overlay.highlights);
            let marks = &self.marks;
            let changed = (0..rows).filter(|&row| marks.row(row) != old_marks.row(row));
            changed.for_each(&mut mark);
        }

        // A row is repainted for its patches when the runs on it are not
        // those that were, one for one. Rows that kept theirs are left
        // alone, however many others changed.
        let (patches, old_patches) = (&overlay.patches, &self.overlay.patches);
        if patches != old_patches {
            let changed = |&row: &u16| !patches.on_row(row).eq(old_patches.on_row(row));
            (0..rows).filter(changed).for_each(&mut mark);
        }

        // The prompt is on the last row, and so is its cursor.
        if overlay.prompt != self.overlay.prompt || (refocused && overlay.prompt.is_some()) {
            mark(rows.saturating_sub(1));
        }

        // A notice is repainted on the rows it had and on those it has.
        // Which rows those are also changes when a prompt comes or goes.
        let (old_rows, new_rows) = (notice_rows(&self.overlay, rows), notice_rows(overlay, rows));
        if overlay.notice != self.overlay.notice || old_rows != new_rows {
            old_rows.chain(new_rows).for_each(&mut mark);
        }

        // Copied part by part, into the memory the overlay before it used.
        let Overlay {
            cursor,
            highlights,
            patches,
            prompt,
            notice,
        } = overlay;
        self.overlay.cursor = *cursor;
        self.overlay.highlights.clone_from(highlights);
        self.overlay.patches.clone_from(patches);
        self.overlay.prompt.clone_from(prompt);
        self.overlay.notice.clone_from(notice);
    }
}

/// How many cells are left blank before the text of a notice, so that it
/// does not touch the edge of what it is drawn on.
const NOTICE_INSET: u16 = 1;

/// The rows of a pane that shows `rows` rows of its terminal which the
/// notice of `overlay` is on: as many as it has lines, or as there are rows
/// for, up from the bottom row, or from the row above the prompt.
fn notice_rows(overlay: &Overlay, rows: u16) -> Range<u16> {
    let end = rows.saturating_sub(u16::from(overlay.prompt.is_some()));
    let lines = u16::try_from(overlay.notice.len()).unwrap_or(u16::MAX);
    end.saturating_sub(lines)..end
}

/// Fills `cells` with a row of a notice that is `cols` cells across and
/// says `text`, which is no longer than fits after the inset, and returns
/// them: every cell in the plain colours the other way round.
fn notice_row<'a>(text: &[Cell], cols: u16, cells: &'a mut Vec<Cell>) -> &'a [Cell] {
    let set_apart = |cell: &Cell| Cell {
        attrs: cell.attrs | Attrs::INVERSE,
        ..*cell
    };
    let blank = set_apart(&Cell::default());
    cells.clear();
    cells.resize(usize::from(NOTICE_INSET), blank);
    cells.extend(text.iter().map(set_apart));
    // Blanks to the edge, and no cell beyond it in a pane narrower than
    // the inset.
    cells.resize(usize::from(cols), blank);
    cells
}

/// The cursor to draw on the terminal's rows: the overlay's if it has one,
/// or else the shell's if that is to be seen. Neither while there is a
/// prompt, which has a cursor of its own. The shell's is drawn as `look`
/// says: in a shape of its own, or not at all. The overlay's is always a
/// block that is there.
fn cursor_to_draw(terminal: &Terminal, overlay: &Overlay, look: CursorLook) -> Option<Cursor> {
    if overlay.prompt.is_some() {
        return None;
    }
    // The overlay's cursor blinks as the shell's does, so that one put where
    // the other is changes nothing.
    let blinking = terminal.cursor().blinking;
    let block = |(col, row)| Cursor {
        col,
        row,
        visible: true,
        shape: CursorShape::Block,
        blinking,
    };
    let shell = || {
        let cursor = terminal.cursor();
        let shown = cursor.visible && !look.hidden;
        shown.then(|| Cursor {
            shape: look.shape.unwrap_or(cursor.shape),
            ..cursor
        })
    };
    overlay.cursor.map(block).or_else(shell)
}

/// Paints `rect` in `color`, as far as it is on the canvas.
fn fill(canvas: &mut Canvas<'_>, rect: Rect, color: Rgb) {
    canvas.fill(rect.left, rect.top, rect.width, rect.height, color);
}

/// Draws `cells` as a row of a pane, each cell highlighted as `marks` has it
/// for the cell's column. `at` says where the cell of a column starts in the
/// pixels, as (x, y).
///
/// A double-width character is highlighted whole, in the stronger of what
/// its two cells are marked with. With `flash`, a cell that is marked with
/// nothing is flashed, which is the weakest of the highlights. `scratch` is
/// working memory.
fn draw_marked(
    renderer: &mut Renderer,
    canvas: &mut Canvas<'_>,
    at: impl Fn(u16) -> (i32, i32),
    cells: &[Cell],
    (marks, flash): (&[Mark], bool),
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
    if flash {
        for mark in shown.iter_mut().filter(|mark| mark.is_none()) {
            *mark = Some(HighlightKind::Flash);
        }
    }

    let mut col = 0;
    for run in shown.chunk_by(|left, right| left == right) {
        let cells = &cells[usize::from(col)..][..run.len()];
        let (left, top) = at(col);
        match run[0] {
            Some(kind) => renderer.draw_highlighted(canvas, left, top, cells, kind),
            None => renderer.draw_cells(canvas, left, top, cells),
        }
        col += run.len() as u16;
    }
}

/// Draws a cursor on column `col` of `cells`, which have just been drawn as
/// a row of a pane: one of `shape`, or for `None` the outline that stands
/// for a cursor where the keyboard is not. `at` says where the cell of a
/// column starts in the pixels, as (x, y).
///
/// The cursor covers a double-width character whole. One that would not lie
/// within the row is not drawn at all.
fn draw_cursor(
    renderer: &mut Renderer,
    canvas: &mut Canvas<'_>,
    at: impl Fn(u16) -> (i32, i32),
    cells: &[Cell],
    col: u16,
    shape: Option<CursorShape>,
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
        let (left, top) = at(col);
        match shape {
            Some(shape) => renderer.draw_cursor(canvas, left, top, cell, shape),
            None => renderer.draw_cursor_outline(canvas, left, top, cell),
        }
    }
}
