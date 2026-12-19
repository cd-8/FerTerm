//! Where the parts of the window are.

use ferterm_core::Size;

use super::super::area::Area;
use super::super::pane::PaneId;
pub use super::super::strip::Rect;
use super::super::strip::{Insets, Metrics, Part, Position};

/// The space left blank around the grid on a display at 100% scale, in
/// pixels, so that text touches neither the edges of the window nor the
/// strip. The pixels too few for another cell are added at the right and at
/// the bottom, after this space.
const PAD_SIDES: f64 = 15.0;
const PAD_TOP: f64 = 15.0;
const PAD_BOTTOM: f64 = 15.0;

/// How far inside the window its edges reach, at 100% scale: the pointer is
/// on an edge when it is that near to it. An undecorated window has no
/// border outside itself to take hold of.
const EDGE_REACH: f64 = 5.0;

/// How far along an edge its corner reaches, at 100% scale. A corner is
/// easier to hit than an edge is thick.
const CORNER_REACH: f64 = 12.0;

/// How thick the line of a separator is at 100% scale.
const LINE: f64 = 1.0;

/// The least width of the side panel, and the least that it leaves the
/// panes, at 100% scale. A window too narrow for both is shared evenly.
const PANEL_MIN: f64 = 320.0;
const BESIDE_PANEL_MIN: f64 = 240.0;

/// An edge or a corner of the window: what moves when the window is resized
/// by it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edge {
    Top,
    Bottom,
    Left,
    Right,
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

/// What a place in the window is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    /// An edge of the window, to resize it by.
    Edge(Edge),
    /// A part of the strip, wherever its tab bar is.
    Strip(Part),
    /// A pane: its cells, and the space around the grid where they are the
    /// nearest cells.
    Pane(PaneId),
    /// What is left beside the strip, which is no pane's: the cells of a
    /// line between panes, and all of it where no pane is shown.
    Between,
    /// The line between the panes and the side panel, and a little of the
    /// blank space left of it, to move the line by.
    PanelLine,
}

/// Where everything is in a window of one size, at one display scale, with
/// cells of one size: the strip along the top and wherever else its tab bar
/// is, then the grid of cells with blank space around it. All of it is in
/// pixels from the top-left corner of the window.
///
/// This is the one place that says where the grid starts and how many cells
/// fit, so whatever paints cells or tells a place apart asks here.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Layout {
    width: u32,
    height: u32,
    strip: Metrics,
    /// How much of the window the strip takes at each edge.
    insets: Insets,
    cell_width: u32,
    cell_height: u32,
    /// The blank space left of the grid and, at least, right of it, which
    /// is beside what the strip takes at the sides.
    pad_sides: u32,
    /// The blank space between what the strip takes at the top and the grid.
    pad_top: u32,
    /// The least blank space below the grid, above what the strip takes at
    /// the bottom.
    pad_bottom: u32,
    edge_reach: u32,
    corner_reach: u32,
    /// How thick the line of a separator is.
    line: u32,
    /// How much of the width the side panel takes, which is between the
    /// grid and what the strip takes at the right. 0 where there is none.
    panel: u32,
    /// The least width of it, and the least that it leaves the panes.
    panel_min: u32,
    beside_panel_min: u32,
}

impl Layout {
    /// The layout of a window of `width` by `height` pixels on a display of
    /// the given scale, where 1.0 is 100%, with the strip `strip` describes,
    /// its tab bar along the top, and cells of `cell` pixels, as (width,
    /// height). [`Layout::along`] puts the tab bar elsewhere.
    pub fn new(width: u32, height: u32, scale: f64, strip: Metrics, cell: (u32, u32)) -> Layout {
        let pixels = |length: f64| (length * scale).round() as u32;
        Layout {
            width,
            height,
            strip,
            insets: strip.insets(Position::Top),
            // A cell of no size could not be counted.
            cell_width: cell.0.max(1),
            cell_height: cell.1.max(1),
            pad_sides: pixels(PAD_SIDES),
            pad_top: pixels(PAD_TOP),
            pad_bottom: pixels(PAD_BOTTOM),
            edge_reach: pixels(EDGE_REACH).max(1),
            corner_reach: pixels(CORNER_REACH).max(1),
            line: pixels(LINE).max(1),
            panel: 0,
            panel_min: pixels(PANEL_MIN),
            beside_panel_min: pixels(BESIDE_PANEL_MIN),
        }
    }

    /// The same layout with a side panel right of the grid, which takes
    /// `share` of the width that the strip leaves. Ask for it after
    /// [`Layout::along`], which says what that is.
    pub fn with_panel(self, share: f32) -> Layout {
        let room = self.shared_width();
        let (least, beside) = (self.panel_min, self.beside_panel_min);
        let panel = if room < least + beside {
            room / 2
        } else {
            let wanted = (f64::from(room) * f64::from(share)).round() as u32;
            wanted.clamp(least, room - beside)
        };
        Layout { panel, ..self }
    }

    /// The same layout without a side panel.
    pub fn without_panel(self) -> Layout {
        Layout { panel: 0, ..self }
    }

    /// The width that the panes and the side panel share.
    fn shared_width(&self) -> u32 {
        self.width
            .saturating_sub(self.insets.left + self.insets.right)
    }

    /// The share of the width that a side panel takes whose line is at `x`,
    /// in pixels from the left of the window. How much of that it is given,
    /// [`Layout::with_panel`] says.
    pub fn panel_share_at(&self, x: f64) -> f32 {
        let room = f64::from(self.shared_width().max(1));
        let end = f64::from(self.width.saturating_sub(self.insets.right));
        ((end - x) / room).clamp(0.0, 1.0) as f32
    }

    /// The pixels of the side panel: the line that sets it off from the
    /// panes, and what is right of that. Both are empty without a panel.
    pub fn panel(&self) -> (Rect, Rect) {
        let body = self.body();
        let line = self.line.min(self.panel);
        let left = body.left.saturating_add_unsigned(body.width);
        let part = |left, width| Rect {
            left,
            top: body.top,
            width,
            height: body.height,
        };
        let inside = left.saturating_add_unsigned(line);
        (part(left, line), part(inside, self.panel - line))
    }

    /// Where in the side panel there is room for a window, which would be in
    /// the way of the edges that this one is resized by: it is kept clear of
    /// them, but for a window that is `maximized` and has none.
    pub fn panel_window(&self, maximized: bool) -> Rect {
        let (_, mut inside) = self.panel();
        if !maximized && self.insets.right == 0 {
            inside.width = inside.width.saturating_sub(self.edge_reach);
        }
        if !maximized && self.insets.bottom == 0 {
            inside.height = inside.height.saturating_sub(self.edge_reach);
        }
        inside
    }

    /// How much of the width is taken right of the panes and the space
    /// around them.
    fn right_of_body(&self) -> u32 {
        self.insets.right + self.panel
    }

    /// The same layout with the tab bar along the edge `position`.
    pub fn along(self, position: Position) -> Layout {
        Layout {
            insets: self.strip.insets(position),
            ..self
        }
    }

    /// How tall the strip is where the tab bar is along the top: the strip
    /// starts at the top of the window and is as wide.
    #[cfg(test)]
    pub fn strip_height(&self) -> u32 {
        self.insets.top
    }

    /// The pixels that are not the strip's nor the side panel's: the grid of
    /// cells, and the blank space around it.
    pub fn body(&self) -> Rect {
        let Insets {
            top, bottom, left, ..
        } = self.insets;
        let right = self.right_of_body();
        Rect {
            left: to_place(left),
            top: to_place(top),
            width: self.width.saturating_sub(left + right),
            height: self.height.saturating_sub(top + bottom),
        }
    }

    /// How many whole cells fit in the window: the size the terminal shown
    /// in it should have. At least one cell each way, even when not one
    /// fits.
    pub fn grid_size(&self) -> Size {
        let fit = |pixels: u32, cell: u32| (pixels / cell).clamp(1, u32::from(u16::MAX)) as u16;
        let beside = self.grid_left() + self.pad_sides + self.right_of_body();
        let across = self.width.saturating_sub(beside);
        let down = self.height.saturating_sub(self.around_grid());
        Size::new(fit(across, self.cell_width), fit(down, self.cell_height))
    }

    /// The width and height in pixels of the smallest window that holds
    /// `grid` cells.
    pub fn size_for(&self, grid: Size) -> (u32, u32) {
        let beside = self.grid_left() + self.pad_sides + self.right_of_body();
        let width = span(grid.cols, self.cell_width).saturating_add(beside);
        let height = span(grid.rows, self.cell_height).saturating_add(self.around_grid());
        (width, height)
    }

    /// Where the left edge of column `col` of the grid is.
    pub fn col_left(&self, col: u16) -> i32 {
        offset(self.grid_left(), col, self.cell_width)
    }

    /// Where the top edge of row `row` of the grid is.
    pub fn row_top(&self, row: u16) -> i32 {
        offset(self.above_grid(), row, self.cell_height)
    }

    /// The part of `area` that is on the grid. That may be none of it, which
    /// is an area without columns or without rows.
    pub fn on_grid(&self, area: Area) -> Area {
        let grid = self.grid_size();
        let (col, row) = (area.col.min(grid.cols), area.row.min(grid.rows));
        let (cols, rows) = (grid.cols - col, grid.rows - row);
        Area::new(col, row, area.cols.min(cols), area.rows.min(rows))
    }

    /// Where the cell at column `col` and row `row` of `area` starts, as
    /// (x, y). The cells of an area are cells of the grid, counted from the
    /// area's own top-left one, so this is the one mapping from cells to
    /// pixels whatever the area.
    pub fn cell(&self, area: Area, col: u16, row: u16) -> (i32, i32) {
        let (col, row) = (area.col.saturating_add(col), area.row.saturating_add(row));
        (self.col_left(col), self.row_top(row))
    }

    /// The pixels the cells of `area` take.
    pub fn cells(&self, area: Area) -> Rect {
        let (left, top) = self.cell(area, 0, 0);
        Rect {
            left,
            top,
            width: span(area.cols, self.cell_width),
            height: span(area.rows, self.cell_height),
        }
    }

    /// The width and height in pixels of one cell, as (width, height).
    pub fn cell_size(&self) -> (u32, u32) {
        (self.cell_width, self.cell_height)
    }

    /// The cell of the grid that the pixel at (x, y) is in, as (column,
    /// row), counted from 0 at the top-left cell of the grid.
    ///
    /// Unlike [`Layout::target_at`], this does not find the nearest cell for
    /// a pixel that is in none: the space around the grid, the strip and
    /// what is outside the window are in cells with a number below 0 or past
    /// the last of the grid, as far as a pointer that is dragged there gets.
    /// A position that is not a number is in cell (0, 0).
    pub fn cell_at(&self, x: f64, y: f64) -> (i32, i32) {
        let along = |pixel: f64, origin: u32, cell: u32| {
            let index = ((pixel - f64::from(origin)) / f64::from(cell)).floor();
            // Saturates, and is 0 for what is not a number.
            index as i32
        };
        (
            along(x, self.grid_left(), self.cell_width),
            along(y, self.above_grid(), self.cell_height),
        )
    }

    /// Where the line of `separator` is drawn, which is one of the
    /// `separators` between the panes that are shown.
    ///
    /// A separator is an area one cell thick, and its line runs through the
    /// middle of its cells: down them if the area is one column wide, and
    /// along them otherwise. The line does not stop short of what it meets.
    /// Where it ends at the edge of the grid, it goes on through the space
    /// around the grid, to the strip or to the edge of the window. Where the
    /// cell after its last belongs to another separator, it goes on to the
    /// middle of that cell, which is where that one's line is. So lines that
    /// meet or cross join up without any shape of their own for it.
    ///
    /// The line of a separator that is not on the grid has no pixels.
    pub fn line(&self, separator: Area, separators: &[Area]) -> Rect {
        let (cols, rows) = self.axes();
        let cells = self.on_grid(separator);
        if cells.cols == 0 || cells.rows == 0 {
            return rect(0, 0, 0, 0);
        }
        let other = |col: u16, row: u16| {
            let mut others = separators.iter().filter(|other| **other != separator);
            others.any(|other| has(other, col, row))
        };
        if runs_down(separator) {
            let joined = |row| other(cells.col, row);
            let (top, bottom) = rows.stretch(cells.row, cells.rows, joined);
            let left = cols.middle(cells.col);
            rect(left, top, left.saturating_add_unsigned(cols.thick), bottom)
        } else {
            let joined = |col| other(col, cells.row);
            let (left, right) = cols.stretch(cells.col, cells.cols, joined);
            let top = rows.middle(cells.row);
            rect(left, top, right, top.saturating_add_unsigned(rows.thick))
        }
    }

    /// The part of the line of `separator` that runs along a side of `pane`,
    /// if any does: what is drawn set apart to show which pane the keyboard
    /// is in. `separators` are all those shown, as for [`Layout::line`].
    ///
    /// It goes half a cell further than the pane at each end, to where the
    /// lines along the pane's other sides are, so that the parts along two
    /// sides meet at the corner between them.
    pub fn line_along(&self, separator: Area, separators: &[Area], pane: Area) -> Option<Rect> {
        let (cols, rows) = self.axes();
        let line = self.line(separator, separators);
        let (mut left, mut top) = (line.left, line.top);
        let mut right = left.saturating_add_unsigned(line.width);
        let mut bottom = top.saturating_add_unsigned(line.height);
        if runs_down(separator) {
            if !is_beside(separator.col, pane.col, pane.cols) {
                return None;
            }
            let (from, to) = rows.reach(pane.row, pane.rows);
            (top, bottom) = (top.max(from), bottom.min(to));
        } else {
            if !is_beside(separator.row, pane.row, pane.rows) {
                return None;
            }
            let (from, to) = cols.reach(pane.col, pane.cols);
            (left, right) = (left.max(from), right.min(to));
        }
        let part = rect(left, top, right, bottom);
        (part.width > 0 && part.height > 0).then_some(part)
    }

    /// Calls `part` with each of the lines drawn in the space around the
    /// grid along a side of `pane` that lies on an edge of the grid: what
    /// shows that the pane is set apart at the edges that have no separator
    /// to carry the mark.
    ///
    /// A line is in the middle of the space between the grid and the edge
    /// of the window, or the strip. It is as long as the side of the pane,
    /// and goes half a cell further than the pane where another pane lies
    /// beyond its end, as [`Layout::line_along`] does, so that it meets the
    /// line of the separator there. Where the side ends at a corner of the
    /// grid it goes on to the corner of the lines round the grid, which
    /// those of the two sides share. A pane that has the whole grid has
    /// all four sides, as one closed line.
    pub fn rim(&self, pane: Area, mut part: impl FnMut(Rect)) {
        // What is not on the grid is at no edge of it.
        let pane = self.on_grid(pane);
        if pane.cols == 0 || pane.rows == 0 {
            return;
        }
        let (cols, rows) = self.axes();
        let grid = self.grid_size();
        // The lines round the grid: left and top of the first cell, right
        // and bottom of the last, each in the middle of the space there.
        let before = |pad: u32, thick: u32| to_place((pad + thick) / 2);
        let after = |pad: u32, thick: u32| to_place(pad.saturating_sub(thick) / 2);
        let (left, top) = (
            cols.start(0) - before(self.pad_sides, cols.thick),
            rows.start(0) - before(self.pad_top, rows.thick),
        );
        let (right, bottom) = (
            cols.start(grid.cols) + after(self.pad_sides, cols.thick),
            rows.start(grid.rows) + after(self.pad_bottom, rows.thick),
        );
        let (right_end, bottom_end) = (
            right.saturating_add_unsigned(cols.thick),
            bottom.saturating_add_unsigned(rows.thick),
        );
        // Along the side: as far as the pane reaches, and no further than
        // the corners of the lines round the grid.
        let (from, to) = cols.reach(pane.col, pane.cols);
        let across = (from.max(left), to.min(right_end));
        let (from, to) = rows.reach(pane.row, pane.rows);
        let down = (from.max(top), to.min(bottom_end));

        let mut edge = |at_edge: bool, rect: Rect| {
            if at_edge && rect.width > 0 && rect.height > 0 {
                part(rect);
            }
        };
        let thick = (cols.thick, rows.thick);
        edge(
            pane.row == 0,
            rect(
                across.0,
                top,
                across.1,
                top.saturating_add_unsigned(thick.1),
            ),
        );
        let at_bottom = u32::from(pane.row) + u32::from(pane.rows) >= u32::from(grid.rows);
        edge(at_bottom, rect(across.0, bottom, across.1, bottom_end));
        edge(
            pane.col == 0,
            rect(left, down.0, left.saturating_add_unsigned(thick.0), down.1),
        );
        let at_right = u32::from(pane.col) + u32::from(pane.cols) >= u32::from(grid.cols);
        edge(at_right, rect(right, down.0, right_end, down.1));
    }

    /// Finds the cells of the grid that are in none of `areas`, and calls
    /// `gap` with the pixels of each stretch of them along a row.
    ///
    /// Where the areas cover the grid between them, as the panes of a tab
    /// and the lines between them do, there is none.
    pub fn gaps(&self, areas: impl Iterator<Item = Area> + Clone, mut gap: impl FnMut(Rect)) {
        let grid = self.grid_size();
        for row in 0..grid.rows {
            let mut col = 0;
            while col < grid.cols {
                if let Some(area) = areas.clone().find(|area| has(area, col, row)) {
                    // On to the cell after it, which is further along.
                    col = area.col.saturating_add(area.cols);
                    continue;
                }
                // Nothing has this cell, nor those up to where the next
                // area starts on this row.
                let starts = areas.clone().filter(|area| has(area, area.col, row));
                let next = starts.map(|area| area.col).filter(|&start| start > col);
                let end = next.min().map_or(grid.cols, |next| next.min(grid.cols));
                gap(self.cells(Area::new(col, row, end - col, 1)));
                col = end;
            }
        }
    }

    /// What the place at (x, y) is for, or `None` if it is not in the
    /// window. A window that is `maximized` has no edges to resize it by.
    ///
    /// What is in the strip is the strip's to know: `strip` is asked what a
    /// pixel is part of, and answers `None` for one that is below it. Below
    /// it are `panes`, each with the cells it has, which is its caller's to
    /// know: a place there is the pane's whose cell it is in. The space
    /// around the grid goes with the cell nearest to it, so that a pane at
    /// the edge of the grid reaches as far as it looks to.
    ///
    /// Positions are as the windowing system reports the pointer: possibly
    /// between two pixels, and possibly outside the window.
    pub fn target_at(
        &self,
        x: f64,
        y: f64,
        maximized: bool,
        strip: impl FnOnce(u32, u32) -> Option<Part>,
        panes: impl IntoIterator<Item = (PaneId, Area)>,
    ) -> Option<Target> {
        // Phrased so that a position that is not a number is outside too.
        if !(x >= 0.0 && y >= 0.0) {
            return None;
        }
        let (x, y) = (x as u32, y as u32);
        if x >= self.width || y >= self.height {
            return None;
        }
        // An edge comes before whatever lies under it, the buttons too:
        // where the two meet, the edge is the harder one to find.
        let edge = if maximized { None } else { self.edge_at(x, y) };
        let below_edges = || match strip(x, y) {
            Some(part) => Target::Strip(part),
            None if self.on_panel_line(x) => Target::PanelLine,
            None => {
                let (col, row) = self.cell_near(x, y);
                let mut panes = panes.into_iter();
                let pane = panes.find(|(_, area)| has(area, col, row));
                pane.map_or(Target::Between, |(pane, _)| Target::Pane(pane))
            }
        };
        Some(edge.map_or_else(below_edges, Target::Edge))
    }

    /// Whether the column of pixels `x` is of the line of the side panel, or
    /// near enough to it on the side of the panes to mean it. What is right
    /// of it is the window in the panel, which hears of the pointer itself.
    fn on_panel_line(&self, x: u32) -> bool {
        let (line, _) = self.panel();
        let end = u32::try_from(line.left).unwrap_or(0) + line.width;
        self.panel > 0 && x < end && x + self.edge_reach >= end - line.width
    }

    /// The cell of the grid that the pixel at (x, y) is in, as (column,
    /// row), or the cell nearest to it if it is in none.
    fn cell_near(&self, x: u32, y: u32) -> (u16, u16) {
        let grid = self.grid_size();
        // The grid has a cell each way, whatever the size of the window.
        let along = |pixel: u32, origin: u32, cell: u32, cells: u16| {
            let index = pixel.saturating_sub(origin) / cell;
            index.min(u32::from(cells.saturating_sub(1))) as u16
        };
        let col = along(x, self.grid_left(), self.cell_width, grid.cols);
        let row = along(y, self.above_grid(), self.cell_height, grid.rows);
        (col, row)
    }

    /// The edge or corner that reaches the pixel at (x, y), which must be in
    /// the window.
    fn edge_at(&self, x: u32, y: u32) -> Option<Edge> {
        // How far the pixel is from each edge.
        let (left, right) = (x, self.width - 1 - x);
        let (top, bottom) = (y, self.height - 1 - y);
        let on = |distance: u32| distance < self.edge_reach;
        let near = |distance: u32| distance < self.corner_reach;
        // A corner is the end of either of its two edges.
        let corner = |one: u32, other: u32| (on(one) && near(other)) || (on(other) && near(one));
        let edge = if corner(top, left) {
            Edge::TopLeft
        } else if corner(top, right) {
            Edge::TopRight
        } else if corner(bottom, left) {
            Edge::BottomLeft
        } else if corner(bottom, right) {
            Edge::BottomRight
        } else if on(top) {
            Edge::Top
        } else if on(bottom) {
            Edge::Bottom
        } else if on(left) {
            Edge::Left
        } else if on(right) {
            Edge::Right
        } else {
            return None;
        };
        Some(edge)
    }

    /// How far from the left of the window the grid starts.
    fn grid_left(&self) -> u32 {
        self.insets.left + self.pad_sides
    }

    /// How far down the window the grid starts.
    fn above_grid(&self) -> u32 {
        self.insets.top + self.pad_top
    }

    /// How much of the height of the window is not for the cells: what is
    /// above the grid and the least that is below it.
    fn around_grid(&self) -> u32 {
        self.above_grid() + self.pad_bottom + self.insets.bottom
    }

    /// The two ways across the grid: along its columns, and down its rows.
    fn axes(&self) -> (Axis, Axis) {
        let grid = self.grid_size();
        let cols = Axis {
            origin: self.grid_left(),
            cell: self.cell_width,
            cells: grid.cols,
            ends: (
                self.insets.left,
                self.width.saturating_sub(self.right_of_body()),
            ),
            thick: self.line.min(self.cell_width),
        };
        let rows = Axis {
            origin: self.above_grid(),
            cell: self.cell_height,
            cells: grid.rows,
            ends: (
                self.insets.top,
                self.height.saturating_sub(self.insets.bottom),
            ),
            thick: self.line.min(self.cell_height),
        };
        (cols, rows)
    }
}

/// One way across the grid, along its columns or down its rows, as far as
/// the lines of separators care about it. Places are in pixels that way.
#[derive(Clone, Copy)]
struct Axis {
    /// Where the first cell starts, how long a cell is, and how many there
    /// are.
    origin: u32,
    cell: u32,
    cells: u16,
    /// Where a line stops that runs off the grid this way: before the first
    /// cell, and after the last.
    ends: (u32, u32),
    /// How thick a line is that crosses this way. No thicker than a cell is
    /// long, or it would be drawn on the cells next to its own.
    thick: u32,
}

impl Axis {
    fn start(&self, index: u16) -> i32 {
        offset(self.origin, index, self.cell)
    }

    /// Where a line that crosses this way through the middle of cell `index`
    /// starts.
    fn middle(&self, index: u16) -> i32 {
        let before = (self.cell - self.thick) / 2;
        self.start(index).saturating_add_unsigned(before)
    }

    /// How far a line goes that runs this way through the `count` cells from
    /// `first`, which are on the grid: where it starts and where it ends.
    /// `joined` tells whether the cell at a place along it, which is not one
    /// of its own, belongs to something it should reach.
    fn stretch(&self, first: u16, count: u16, joined: impl Fn(u16) -> bool) -> (i32, i32) {
        let end = first + count;
        let from = if first == 0 {
            to_place(self.ends.0)
        } else if joined(first - 1) {
            self.middle(first - 1)
        } else {
            self.start(first)
        };
        let to = if end >= self.cells {
            to_place(self.ends.1)
        } else if joined(end) {
            self.middle(end).saturating_add_unsigned(self.thick)
        } else {
            self.start(end)
        };
        (from, to)
    }

    /// How far a line that runs this way beside the `count` cells from
    /// `first` is the line of those cells: from the middle of the cell
    /// before them to the middle of the cell after, or without end where
    /// the grid ends first.
    fn reach(&self, first: u16, count: u16) -> (i32, i32) {
        let end = u32::from(first) + u32::from(count);
        let from = match first.checked_sub(1) {
            Some(before) => self.middle(before),
            None => i32::MIN,
        };
        let to = match u16::try_from(end).ok().filter(|&end| end < self.cells) {
            Some(end) => self.middle(end).saturating_add_unsigned(self.thick),
            None => i32::MAX,
        };
        (from, to)
    }
}

/// Whether the line of a separator runs down its cells and not along them.
fn runs_down(separator: Area) -> bool {
    separator.cols == 1
}

/// Whether `area` has the cell at (`col`, `row`).
fn has(area: &Area, col: u16, row: u16) -> bool {
    let within = |place: u16, first: u16, count: u16| place >= first && place - first < count;
    within(col, area.col, area.cols) && within(row, area.row, area.rows)
}

/// Whether the column or row `index` is the one right before the `count`
/// from `first` or the one right after them.
fn is_beside(index: u16, first: u16, count: u16) -> bool {
    let (index, first) = (u32::from(index), u32::from(first));
    index + 1 == first || index == first + u32::from(count)
}

/// The rectangle from (left, top) to just before (right, bottom), which has
/// no pixels if that is not further right and further down.
fn rect(left: i32, top: i32, right: i32, bottom: i32) -> Rect {
    let length = |from: i32, to: i32| u32::try_from(i64::from(to) - i64::from(from)).unwrap_or(0);
    Rect {
        left,
        top,
        width: length(left, right),
        height: length(top, bottom),
    }
}

/// A length in pixels as a place that many pixels from the start.
fn to_place(length: u32) -> i32 {
    i32::try_from(length).unwrap_or(i32::MAX)
}

/// Where cell number `index` starts along an axis whose first cell starts at
/// `origin` and whose cells are `cell` pixels long.
fn offset(origin: u32, index: u16, cell: u32) -> i32 {
    let offset = u64::from(origin) + u64::from(index) * u64::from(cell);
    i32::try_from(offset).unwrap_or(i32::MAX)
}

/// How many pixels `cells` cells of `cell` pixels take.
fn span(cells: u16, cell: u32) -> u32 {
    u32::from(cells).saturating_mul(cell)
}

#[cfg(test)]
mod positions;

#[cfg(test)]
mod tests {
    use super::super::super::strip::{Button, Contents, Places};
    use super::*;

    /// Cells of 9 by 19 pixels: those of the default font at 100% scale.
    const CELL: (u32, u32) = (9, 19);

    fn layout(width: u32, height: u32) -> Layout {
        Layout::new(width, height, 1.0, Metrics::new(1.0), CELL)
    }

    /// What the place at (x, y) is for in a window laid out as `layout`
    /// whose strip shows no tabs. Besides the window buttons, such a strip
    /// has the button for the settings before them, and from the left edge
    /// the buttons for a new tab and for the profiles, each 38 wide at 100%
    /// scale.
    fn target(layout: &Layout, x: f64, y: f64, maximized: bool) -> Option<Target> {
        target_among(layout, &[], x, y, maximized)
    }

    /// As `target`, with `panes` shown below the strip: the number of each
    /// and the cells it has.
    fn target_among(
        layout: &Layout,
        panes: &[(u32, Area)],
        x: f64,
        y: f64,
        maximized: bool,
    ) -> Option<Target> {
        let places = Places::new(
            layout.strip,
            layout.width,
            Contents {
                tabs: 0,
                close_buttons: false,
            },
        );
        let panes = panes.iter().map(|&(number, area)| (PaneId(number), area));
        layout.target_at(x, y, maximized, |x, y| places.part_at(x, y), panes)
    }

    /// The layout of the smallest window for `grid` at `scale`, whose cells
    /// are as much larger.
    fn layout_of(grid: Size, scale: f64) -> Layout {
        let cell = ((9.0 * scale) as u32, (19.0 * scale) as u32);
        let any = Layout::new(0, 0, scale, Metrics::new(scale), cell);
        let (width, height) = any.size_for(grid);
        Layout::new(width, height, scale, Metrics::new(scale), cell)
    }

    #[test]
    fn a_side_panel_takes_its_width_from_the_grid_and_nothing_else() {
        let plain = layout(1200, 800);
        let shared = plain.with_panel(0.5);
        let (line, inside) = shared.panel();
        assert_eq!((line.left, line.width), (600, 1));
        assert_eq!((inside.left, inside.width), (601, 599));
        assert_eq!(
            (inside.top, inside.height),
            (plain.body().top, plain.body().height)
        );
        assert_eq!(shared.body().width, 600);
        assert_eq!(shared.grid_size().rows, plain.grid_size().rows);
        // 600 pixels without the space at either side, in cells of 9.
        assert_eq!(shared.grid_size().cols, 63);
        assert_eq!(shared.size_for(shared.grid_size()).0, 30 + 63 * 9 + 600);

        // Without one there are no pixels of it.
        let (line, inside) = plain.panel();
        assert_eq!((line.width, inside.width), (0, 0));
    }

    #[test]
    fn a_side_panel_leaves_room_for_the_panes_and_has_room_itself() {
        let width = |window: u32, share: f32| {
            let (line, inside) = layout(window, 600).with_panel(share).panel();
            line.width + inside.width
        };
        assert_eq!(width(1000, 0.1), 320);
        assert_eq!(width(1000, 0.9), 760);
        assert_eq!(width(400, 0.9), 200);
        assert_eq!(width(0, 0.5), 0);
    }

    #[test]
    fn the_line_of_a_side_panel_goes_where_it_is_dragged_as_far_as_there_is_room() {
        let layout = layout(1200, 800).with_panel(0.5);
        let dragged = |x: f64| {
            let moved = layout.with_panel(layout.panel_share_at(x));
            moved.panel().0.left
        };
        for x in [240, 333, 600, 777, 880] {
            assert_eq!(dragged(f64::from(x)), x);
        }
        assert_eq!((dragged(-50.0), dragged(100.0)), (240, 240));
        assert_eq!((dragged(1000.0), dragged(5000.0)), (880, 880));
    }

    #[test]
    fn the_line_of_a_side_panel_is_taken_hold_of_from_the_side_of_the_panes() {
        let layout = layout(1200, 800).with_panel(0.5);
        let at = |x: f64| target(&layout, x, 400.0, false);
        assert_eq!(at(594.0), Some(Target::Between));
        assert_eq!(at(595.0), Some(Target::PanelLine));
        assert_eq!(at(600.0), Some(Target::PanelLine));
        assert_eq!(at(601.0), Some(Target::Between));
        // The strip is above it, and the edges of the window come first.
        assert!(matches!(
            target(&layout, 600.0, 20.0, false),
            Some(Target::Strip(_))
        ));
        assert_eq!(
            target(&layout, 600.0, 799.0, false),
            Some(Target::Edge(Edge::Bottom))
        );
        let without = super::tests::layout(1200, 800);
        assert_eq!(target(&without, 1199.0, 400.0, true), Some(Target::Between));
    }

    #[test]
    fn a_window_in_the_side_panel_leaves_the_edges_to_resize_by() {
        let layout = layout(1200, 800).with_panel(0.5);
        let (_, inside) = layout.panel();
        let window = layout.panel_window(false);
        assert_eq!((window.left, window.top), (inside.left, inside.top));
        assert_eq!(
            (window.width, window.height),
            (inside.width - 5, inside.height - 5)
        );
        assert_eq!(layout.panel_window(true), inside);
    }

    #[test]
    fn the_grid_is_below_the_strip_with_space_around_it() {
        let layout = layout(1000, 700);
        assert_eq!(layout.strip_height(), 38);
        // Fifteen pixels from the left edge, and fifteen below the strip.
        assert_eq!((layout.col_left(0), layout.row_top(0)), (15, 53));
        assert_eq!((layout.col_left(1), layout.row_top(1)), (24, 72));
        assert_eq!((layout.col_left(100), layout.row_top(30)), (915, 623));
        // 970 pixels across for cells of 9, and 632 down for cells of 19.
        assert_eq!(layout.grid_size(), Size::new(107, 33));
    }

    #[test]
    fn a_window_sized_for_a_grid_holds_exactly_that_grid() {
        for scale in [1.0, 1.25, 1.5, 1.75, 2.0, 3.0] {
            for grid in [(100, 30), (80, 24), (1, 1), (2, 7), (300, 100)] {
                let grid = Size::new(grid.0, grid.1);
                let layout = layout_of(grid, scale);
                assert_eq!(layout.grid_size(), grid, "at {scale}");

                // A pixel less either way is a cell less, down to the one
                // cell there always is.
                let Layout { width, height, .. } = layout;
                let (strip, cell) = (layout.strip, (layout.cell_width, layout.cell_height));
                let narrower = Layout::new(width - 1, height, scale, strip, cell);
                let shorter = Layout::new(width, height - 1, scale, strip, cell);
                let fewer = |cells: u16| (cells - 1).max(1);
                assert_eq!(narrower.grid_size(), Size::new(fewer(grid.cols), grid.rows));
                assert_eq!(shorter.grid_size(), Size::new(grid.cols, fewer(grid.rows)));
            }
        }
    }

    #[test]
    fn the_initial_window_is_the_grid_plus_the_strip_and_the_space_around() {
        // 100 cells of 9 and 30 pixels at the sides; 30 rows of 19 under a
        // strip of 38, with 15 pixels above them and 15 below.
        let layout = layout(0, 0);
        assert_eq!(layout.size_for(Size::new(100, 30)), (930, 638));
        // Everything but the cells grows with the scale.
        let scaled = Layout::new(0, 0, 2.0, Metrics::new(2.0), CELL);
        assert_eq!(scaled.size_for(Size::new(100, 30)), (960, 706));
    }

    #[test]
    fn the_cells_never_reach_into_the_space_around_them() {
        for (width, height) in [(930, 638), (931, 639), (1000, 700), (333, 222), (938, 650)] {
            let layout = layout(width, height);
            let grid = layout.grid_size();
            let right = layout.col_left(grid.cols) as u32;
            let bottom = layout.row_top(grid.rows) as u32;
            assert!(right + 15 <= width, "{width} by {height}: {right}");
            assert!(bottom + 15 <= height, "{width} by {height}: {bottom}");
            // And no further cell would have fitted.
            assert!(right + 15 + 9 > width && bottom + 15 + 19 > height);
        }
    }

    #[test]
    fn the_cells_of_an_area_are_those_of_the_grid_from_its_own_corner() {
        // A grid of 107 by 33 cells.
        let layout = layout(1000, 700);
        let area = Area::new(50, 10, 20, 5);
        let corner = (layout.col_left(50), layout.row_top(10));
        assert_eq!(layout.cell(area, 0, 0), corner);
        let within = (layout.col_left(53), layout.row_top(12));
        assert_eq!(layout.cell(area, 3, 2), within);
        let cells = Rect {
            left: 15 + 50 * 9,
            top: 53 + 10 * 19,
            width: 20 * 9,
            height: 5 * 19,
        };
        assert_eq!(layout.cells(area), cells);

        // The whole grid is an area like any other.
        let whole = Area::of(layout.grid_size());
        let anywhere = (layout.col_left(7), layout.row_top(9));
        assert_eq!(layout.cell(whole, 7, 9), anywhere);
        // Places that cannot be are survived.
        let far = Area::new(u16::MAX, u16::MAX, u16::MAX, u16::MAX);
        assert_eq!(layout.cell(far, u16::MAX, 0).0, layout.col_left(u16::MAX));
        assert_eq!(layout.cells(far).width, 65_535 * 9);
    }

    #[test]
    fn an_area_is_cut_off_at_the_edges_of_the_grid() {
        // A grid of 107 by 33 cells.
        let layout = layout(1000, 700);
        let on_grid = |col, row, cols, rows| layout.on_grid(Area::new(col, row, cols, rows));
        assert_eq!(on_grid(0, 0, 107, 33), Area::new(0, 0, 107, 33));
        assert_eq!(on_grid(5, 6, 20, 10), Area::new(5, 6, 20, 10));
        assert_eq!(on_grid(100, 30, 20, 10), Area::new(100, 30, 7, 3));
        assert_eq!(on_grid(0, 0, u16::MAX, u16::MAX), Area::new(0, 0, 107, 33));
        // Nothing is left of one that starts outside it.
        assert_eq!(on_grid(107, 0, 5, 5).cols, 0);
        assert_eq!(on_grid(0, 33, 5, 5).rows, 0);
        let far = on_grid(u16::MAX, u16::MAX, u16::MAX, u16::MAX);
        assert_eq!(far.size(), Size::new(0, 0));
    }

    #[test]
    fn the_gaps_are_the_cells_of_the_grid_that_no_area_has() {
        // A grid of 100 by 30 cells.
        let layout = layout(930, 638);
        let gaps = |areas: &[Area]| {
            let mut found = Vec::new();
            layout.gaps(areas.iter().copied(), |gap| found.push(gap));
            found
        };
        let cells = |gaps: &[Rect]| -> u32 {
            let cells = |gap: &Rect| (gap.width / CELL.0) * (gap.height / CELL.1);
            gaps.iter().map(cells).sum()
        };

        // Areas that cover the grid between them leave none: three panes
        // and the two lines between them.
        let tiled = [
            Area::new(0, 0, 49, 30),
            Area::new(49, 0, 1, 30),
            Area::new(50, 0, 50, 14),
            Area::new(50, 14, 50, 1),
            Area::new(50, 15, 50, 15),
        ];
        assert_eq!(gaps(&tiled), []);
        // Nor do areas that overlap or reach beyond the grid.
        assert_eq!(
            gaps(&[Area::new(0, 0, 60, 30), Area::new(40, 0, 60, 30)]),
            []
        );
        assert_eq!(gaps(&[Area::new(0, 0, u16::MAX, u16::MAX)]), []);

        // Without the lower right pane, its cells are the gaps, row by row.
        let lower_right = gaps(&tiled[..4]);
        assert_eq!(lower_right.len(), 15);
        assert_eq!(lower_right[0], layout.cells(Area::new(50, 15, 50, 1)));
        assert_eq!(lower_right[14], layout.cells(Area::new(50, 29, 50, 1)));

        // Around an area in the middle: the rows above it and below it
        // whole, and its own rows left and right of it.
        let around = gaps(&[Area::new(10, 2, 5, 2)]);
        assert_eq!(around.len(), 2 + 4 + 26);
        assert_eq!(around[1], layout.cells(Area::new(0, 1, 100, 1)));
        assert_eq!(around[2], layout.cells(Area::new(0, 2, 10, 1)));
        assert_eq!(around[3], layout.cells(Area::new(15, 2, 85, 1)));
        assert_eq!(cells(&around), 100 * 30 - 5 * 2);

        // With no areas, or none that has a cell, it is the whole grid.
        for none in [&[][..], &[Area::new(20, 3, 0, 9), Area::new(7, 7, 4, 0)]] {
            assert_eq!(cells(&gaps(none)), 100 * 30, "{none:?}");
        }
        assert_eq!(cells(&gaps(&[Area::new(u16::MAX, 0, u16::MAX, 30)])), 3000);
    }

    /// The rectangle from (left, top) to just before (right, bottom).
    fn from_to(left: i32, top: i32, right: i32, bottom: i32) -> Rect {
        rect(left, top, right, bottom)
    }

    #[test]
    fn the_line_of_a_separator_runs_through_the_middle_of_its_cells() {
        // A grid of 100 by 30 cells, from (15, 53) to (915, 623).
        let layout = layout(930, 638);
        let alone = |separator: Area| layout.line(separator, &[separator]);

        // Down a column: one pixel wide, four pixels into cells of nine.
        // Along a row: one pixel tall, nine pixels into cells of nineteen.
        let down = alone(Area::new(49, 5, 1, 10));
        assert_eq!(down, from_to(460, 148, 461, 338));
        let along = alone(Area::new(10, 14, 30, 1));
        assert_eq!(along, from_to(105, 328, 375, 329));

        // One that ends at the edge of the grid goes on to the strip, or to
        // the edge of the window.
        let whole = alone(Area::new(49, 0, 1, 30));
        assert_eq!(whole, from_to(460, 38, 461, 638));
        assert_eq!(alone(Area::new(0, 14, 100, 1)), from_to(0, 328, 930, 329));
        assert_eq!(alone(Area::new(49, 20, 1, 10)).top, 53 + 20 * 19);
        assert_eq!(alone(Area::new(0, 14, 30, 1)), from_to(0, 328, 285, 329));

        // A single cell is a line down it.
        assert_eq!(alone(Area::new(49, 5, 1, 1)), from_to(460, 148, 461, 167));
    }

    #[test]
    fn a_line_goes_on_to_the_line_of_a_separator_it_meets() {
        let layout = layout(930, 638);
        let down = Area::new(49, 0, 1, 30);
        let (left, right) = (Area::new(0, 14, 49, 1), Area::new(50, 14, 50, 1));
        let all = [down, left, right];

        // The two that run across reach the one that runs down, from either
        // side, and it is as it would be alone.
        assert_eq!(layout.line(left, &all), from_to(0, 328, 461, 329));
        assert_eq!(layout.line(right, &all), from_to(460, 328, 930, 329));
        assert_eq!(layout.line(down, &all), layout.line(down, &[down]));

        // One that runs down from another that runs across starts at it.
        let across = Area::new(0, 4, 100, 1);
        let below = Area::new(49, 5, 1, 25);
        let hanging = layout.line(below, &[across, below]);
        assert_eq!(hanging, from_to(460, 53 + 4 * 19 + 9, 461, 638));
        // And one that stops short of it does not.
        let short = Area::new(49, 6, 1, 24);
        let apart = layout.line(short, &[across, short]);
        assert_eq!(apart.top, 53 + 6 * 19);
        // Its own cells are not something it meets.
        assert_eq!(layout.line(down, &[down, down]), layout.line(down, &[down]));
    }

    #[test]
    fn a_line_is_as_thick_as_the_scale_and_never_thicker_than_a_cell() {
        let twice = Layout::new(1832, 1224, 2.0, Metrics::new(2.0), (18, 38));
        let down = Area::new(49, 0, 1, 30);
        // Two pixels wide, eight into cells of eighteen.
        let line = twice.line(down, &[down]);
        assert_eq!((line.left, line.width), (30 + 49 * 18 + 8, 2));
        assert_eq!((line.top, line.height), (76, 1224 - 76));
        let along = Area::new(0, 14, 100, 1);
        assert_eq!(twice.line(along, &[along]).height, 2);

        // In cells of one pixel a line is that pixel.
        let tiny = Layout::new(400, 300, 3.0, Metrics::new(3.0), (1, 1));
        let line = tiny.line(Area::new(5, 0, 1, 10), &[]);
        assert_eq!((line.left, line.width), (45 + 5, 1));
    }

    #[test]
    fn a_separator_that_is_not_on_the_grid_has_no_line() {
        let layout = layout(930, 638);
        let nowhere = [
            Area::new(100, 0, 1, 30),
            Area::new(0, 30, 100, 1),
            Area::new(u16::MAX, u16::MAX, u16::MAX, u16::MAX),
            Area::new(5, 5, 0, 9),
            Area::new(5, 5, 9, 0),
        ];
        for separator in nowhere {
            let line = layout.line(separator, &nowhere);
            assert_eq!((line.width, line.height), (0, 0), "{separator:?}");
            let pane = Area::new(0, 0, 100, 30);
            assert_eq!(layout.line_along(separator, &nowhere, pane), None);
        }
        // What is on it of one that reaches beyond is as if it ended there.
        let beyond = Area::new(49, 10, 1, u16::MAX);
        let line = layout.line(beyond, &[beyond]);
        assert_eq!(line, from_to(460, 53 + 10 * 19, 461, 638));
    }

    #[test]
    fn the_lines_along_a_pane_are_those_beside_it_as_far_as_its_corners() {
        // Four panes around a cross, in a grid of 100 by 30.
        let layout = layout(930, 638);
        let down = Area::new(49, 0, 1, 30);
        let (left, right) = (Area::new(0, 14, 49, 1), Area::new(50, 14, 50, 1));
        let all = [down, left, right];
        let along = |separator: Area, pane: Area| layout.line_along(separator, &all, pane);
        // The lines cross at (460, 328).
        let upper_left = Area::new(0, 0, 49, 14);
        assert_eq!(along(down, upper_left), Some(from_to(460, 38, 461, 329)));
        assert_eq!(along(left, upper_left), Some(from_to(0, 328, 461, 329)));
        // Of the line across the other half, the pixel where they cross.
        assert_eq!(along(right, upper_left), Some(from_to(460, 328, 461, 329)));

        let lower_right = Area::new(50, 15, 50, 15);
        assert_eq!(along(down, lower_right), Some(from_to(460, 328, 461, 638)));
        assert_eq!(along(right, lower_right), Some(from_to(460, 328, 930, 329)));
        assert_eq!(along(left, lower_right), Some(from_to(460, 328, 461, 329)));

        // A pane as tall as the grid has all of the line beside it, and
        // nothing of a line that only ends at its side.
        let whole_left = Area::new(0, 0, 49, 30);
        assert_eq!(along(down, whole_left), Some(layout.line(down, &all)));
        assert_eq!(along(right, whole_left), None);

        // A line that is not right beside the pane is not along it.
        let apart = Area::new(0, 0, 48, 14);
        assert_eq!(along(down, apart), None);
        assert_eq!(along(left, Area::new(0, 0, 49, 13)), None);
        // Nor is one in the column beside it that is nowhere near its rows.
        let far = Area::new(49, 20, 1, 10);
        let pane = Area::new(0, 0, 49, 5);
        assert_eq!(layout.line_along(far, &[far], pane), None);
        // Sizes that cannot be are survived.
        let huge = Area::new(u16::MAX, u16::MAX, u16::MAX, u16::MAX);
        assert_eq!(along(down, huge), None);
        assert_eq!(layout.line_along(huge, &[huge], huge), None);
    }

    /// The lines `layout` draws along the sides of `pane` at the edge of
    /// the grid.
    fn rim(layout: &Layout, pane: Area) -> Vec<Rect> {
        let mut parts = Vec::new();
        layout.rim(pane, |part| parts.push(part));
        parts
    }

    #[test]
    fn a_pane_with_the_whole_grid_has_a_line_round_it_in_the_space_around() {
        // Cells start 15 pixels from the left and 53 from the top, and the
        // grid ends 915 from the left and 623 from the top. The lines are in
        // the middle of the 15 pixels all round, and meet at the corners.
        let layout = layout(930, 638);
        let whole = Area::new(0, 0, 100, 30);
        assert_eq!(
            rim(&layout, whole),
            [
                from_to(7, 45, 923, 46),
                from_to(7, 630, 923, 631),
                from_to(7, 45, 8, 631),
                from_to(922, 45, 923, 631),
            ]
        );
    }

    #[test]
    fn a_line_round_the_grid_is_as_thick_as_the_scale() {
        let twice = Layout::new(1860, 1276, 2.0, Metrics::new(2.0), (18, 38));
        assert_eq!(twice.grid_size(), Size::new(100, 30));
        let whole = Area::new(0, 0, 100, 30);
        assert_eq!(
            rim(&twice, whole),
            [
                from_to(14, 90, 1846, 92),
                from_to(14, 1260, 1846, 1262),
                from_to(14, 90, 16, 1262),
                from_to(1844, 90, 1846, 1262),
            ]
        );
    }

    #[test]
    fn a_pane_has_a_line_only_along_the_sides_that_reach_the_edge_of_the_grid() {
        let layout = layout(930, 638);
        // The upper left quarter: its top and its left, which go on half a
        // cell past it where the lines between the panes are.
        let upper_left = Area::new(0, 0, 49, 15);
        assert_eq!(
            rim(&layout, upper_left),
            [
                from_to(7, 45, 15 + 49 * 9 + 5, 46),
                from_to(7, 45, 8, 53 + 15 * 19 + 10)
            ]
        );
        // The lower right one: its bottom and its right.
        let lower_right = Area::new(50, 15, 50, 15);
        assert_eq!(
            rim(&layout, lower_right),
            [
                from_to(15 + 49 * 9 + 4, 630, 923, 631),
                from_to(922, 53 + 14 * 19 + 9, 923, 631),
            ]
        );
        // A pane in the middle has none, and one that is not on the grid
        // none either.
        assert_eq!(rim(&layout, Area::new(10, 5, 20, 10)), []);
        assert_eq!(rim(&layout, Area::new(100, 0, 5, 30)), []);
        assert_eq!(rim(&layout, Area::new(5, 5, 0, 0)), []);
    }

    #[test]
    fn a_pane_in_the_middle_of_a_side_has_a_line_that_ends_at_the_lines_beside_it() {
        let layout = layout(930, 638);
        // Between two panes that have a separator each, from the middle of
        // the cell before it to that of the cell after, and the lines
        // along it are those of the separators.
        let top = Area::new(30, 0, 20, 10);
        let line = rim(&layout, top);
        assert_eq!(line, [from_to(15 + 29 * 9 + 4, 45, 15 + 50 * 9 + 5, 46)]);
        let beside = Area::new(29, 0, 1, 10);
        let (lines, own) = (
            layout.line(beside, &[beside]),
            layout.line_along(beside, &[beside], top).unwrap(),
        );
        assert_eq!(lines, own);
        assert_eq!(own.left, line[0].left);
    }

    #[test]
    fn a_window_too_small_for_a_cell_still_has_a_grid_of_one() {
        for (width, height) in [(0, 0), (1, 1), (16, 42), (24, 60), (5, 400), (400, 5)] {
            let layout = layout(width, height);
            let grid = layout.grid_size();
            assert!(grid.cols >= 1 && grid.rows >= 1, "{width} by {height}");
            assert_eq!(target(&layout, f64::from(width), 0.0, false), None);
        }
        assert_eq!(layout(24, 60).grid_size(), Size::new(1, 1));
        // Sizes that cannot be are survived as well.
        let huge = Layout::new(u32::MAX, u32::MAX, 4.0, Metrics::new(4.0), (0, 0));
        assert_eq!(huge.grid_size(), Size::new(u16::MAX, u16::MAX));
        assert_eq!(huge.size_for(Size::new(u16::MAX, u16::MAX)).0, 65_535 + 120);
        assert_eq!(huge.col_left(u16::MAX), 65_535 + 60);
    }

    #[test]
    fn the_space_around_the_grid_is_fifteen_pixels_at_every_scale() {
        for scale in [1.0, 1.25, 1.5, 1.75, 2.0, 2.5, 3.0] {
            let strip = Metrics::new(scale);
            let layout = Layout::new(800, 600, scale, strip, CELL);
            let pad = (15.0 * scale).round() as i32;
            let top = strip.height as i32 + pad;
            assert_eq!(
                (layout.col_left(0), layout.row_top(0)),
                (pad, top),
                "at {scale}"
            );
        }
    }

    #[test]
    fn a_pixel_is_in_the_cell_that_the_painting_puts_there_and_in_others_beyond_the_grid() {
        let layout = layout(800, 600);
        let (left, top) = (layout.col_left(0), layout.row_top(0));
        let (width, height) = (CELL.0 as i32, CELL.1 as i32);
        let at = |x: i32, y: i32| layout.cell_at(f64::from(x), f64::from(y));
        assert_eq!(layout.cell_size(), CELL);
        assert_eq!(at(left, top), (0, 0));
        assert_eq!(at(left + width - 1, top + height - 1), (0, 0));
        assert_eq!(at(left + width, top + height), (1, 1));
        assert_eq!(at(left + 5 * width + 3, top + 7 * height + 18), (5, 7));
        // The cell that `col_left` and `row_top` are the corner of.
        for (col, row) in [(0u16, 0u16), (3, 2), (60, 20)] {
            let (x, y) = (layout.col_left(col), layout.row_top(row));
            assert_eq!(at(x, y), (i32::from(col), i32::from(row)));
        }
        // The space around the grid and what is beyond the window go on
        // counting.
        assert_eq!(at(left - 1, top - 1), (-1, -1));
        let corner = at(0, 0);
        assert_eq!(corner.0, -2);
        assert!(corner.1 < -1, "{corner:?}");
        assert_eq!(at(left - width * 4, top), (-4, 0));
        assert_eq!(at(left + 10 * width, top + 1000 * height), (10, 1000));
        assert_eq!(layout.cell_at(f64::NAN, f64::NAN), (0, 0));
        assert_eq!(
            layout.cell_at(f64::INFINITY, f64::NEG_INFINITY),
            (i32::MAX, i32::MIN)
        );
    }

    #[test]
    fn a_place_is_an_edge_a_part_of_the_strip_or_below_it() {
        let layout = layout(800, 600);
        let at = |x: u32, y: u32| target(&layout, f64::from(x), f64::from(y), false);
        let button = |button| Some(Target::Strip(Part::Button(button)));

        // The buttons are 46 pixels wide, at the right end of the strip,
        // and the cog of the settings is before them.
        assert_eq!(at(400, 16), Some(Target::Strip(Part::Grip)));
        assert_eq!(at(300, 37), Some(Target::Strip(Part::Grip)));
        assert_eq!(at(800 - 177, 16), Some(Target::Strip(Part::Grip)));
        assert_eq!(at(800 - 176, 16), button(Button::Settings));
        assert_eq!(at(800 - 139, 16), button(Button::Settings));
        assert_eq!(at(800 - 138, 16), button(Button::Minimize));
        assert_eq!(at(800 - 93, 16), button(Button::Minimize));
        assert_eq!(at(800 - 92, 16), button(Button::Maximize));
        assert_eq!(at(800 - 47, 16), button(Button::Maximize));
        assert_eq!(at(800 - 46, 16), button(Button::Close));
        assert_eq!(at(800 - 6, 16), button(Button::Close));
        assert_eq!(at(800 - 20, 5), button(Button::Close));
        // And whatever else the strip says it has.
        assert_eq!(at(20, 31), button(Button::NewTab));
        assert_eq!(at(50, 31), button(Button::Profiles));

        // Below the strip everything is the panes', the space around the
        // cells included, and nobody's where there is no pane.
        assert_eq!(at(400, 38), Some(Target::Between));
        assert_eq!(at(6, 300), Some(Target::Between));
        assert_eq!(at(794, 594), Some(Target::Between));
    }

    #[test]
    fn a_place_below_the_strip_is_the_panes_whose_cell_it_is_in() {
        // A grid of 100 by 30 cells from (15, 53) to (915, 623), with eight
        // pixels over on the right and eighteen at the bottom: a pane on
        // the left, two on the right, and the cells of the lines between.
        let layout = layout(938, 656);
        assert_eq!(layout.grid_size(), Size::new(100, 30));
        let panes = [
            (0, Area::new(0, 0, 49, 30)),
            (1, Area::new(50, 0, 50, 14)),
            (2, Area::new(50, 15, 50, 15)),
        ];
        let among = |x: u32, y: u32, maximized: bool| {
            target_among(&layout, &panes, f64::from(x), f64::from(y), maximized)
        };
        let at = |x: u32, y: u32| among(x, y, false);
        let pane = |number: u32| Some(Target::Pane(PaneId(number)));

        // The first pixel of each pane's cells, and the last.
        assert_eq!((at(15, 53), at(455, 622)), (pane(0), pane(0)));
        assert_eq!((at(465, 53), at(914, 318)), (pane(1), pane(1)));
        assert_eq!((at(465, 338), at(914, 622)), (pane(2), pane(2)));
        // The cells between them are no pane's, from edge to edge of each
        // and not only where its line is drawn.
        for (x, y) in [(456, 53), (464, 622), (460, 328), (465, 319), (914, 337)] {
            assert_eq!(at(x, y), Some(Target::Between), "({x}, {y})");
        }

        // The space around the grid goes with the cell nearest to it: below
        // the strip, beside the first column, and past the last column and
        // the last row, as far as the edges of the window reach in.
        assert_eq!((at(200, 38), at(600, 52)), (pane(0), pane(1)));
        assert_eq!((at(5, 53), at(14, 622)), (pane(0), pane(0)));
        assert_eq!((at(915, 100), at(932, 400)), (pane(1), pane(2)));
        assert_eq!((at(200, 623), at(600, 650)), (pane(0), pane(2)));
        assert_eq!(at(932, 650), pane(2));
        assert_eq!(at(460, 640), Some(Target::Between));
        assert_eq!(at(932, 328), Some(Target::Between));
        assert_eq!(at(4, 300), Some(Target::Edge(Edge::Left)));
        assert_eq!(at(200, 651), Some(Target::Edge(Edge::Bottom)));
        // Which is the very corner in a window without edges.
        assert_eq!(among(0, 38, true), pane(0));
        assert_eq!(among(937, 655, true), pane(2));
        // The strip stays the strip's.
        assert_eq!(at(400, 37), Some(Target::Strip(Part::Grip)));

        // Of panes that are given the same cell, the first has it, and one
        // without cells has none.
        let odd = [
            (5, Area::new(0, 0, 0, 30)),
            (6, Area::new(0, 0, 10, 10)),
            (7, Area::new(0, 0, 100, 30)),
        ];
        let at = |x: f64, y: f64| target_among(&layout, &odd, x, y, false);
        assert_eq!(at(15.0, 53.0), pane(6));
        assert_eq!(at(105.5, 243.9), pane(7));

        // In a window too small for a cell, the one cell there is said to
        // be has all that is below the strip.
        let tiny = self::layout(24, 60);
        let alone = [(9, Area::new(0, 0, 1, 1))];
        for (x, y) in [(0.0, 38.0), (12.0, 50.0), (23.0, 59.0)] {
            assert_eq!(target_among(&tiny, &alone, x, y, true), pane(9));
        }
    }

    #[test]
    fn the_edges_reach_five_pixels_into_the_window_and_the_corners_twelve_along() {
        let layout = layout(800, 600);
        let at = |x: u32, y: u32| target(&layout, f64::from(x), f64::from(y), false);
        let edge = |edge| Some(Target::Edge(edge));

        assert_eq!(at(400, 0), edge(Edge::Top));
        assert_eq!(at(400, 4), edge(Edge::Top));
        assert_eq!(at(400, 5), Some(Target::Strip(Part::Grip)));
        assert_eq!(at(400, 599), edge(Edge::Bottom));
        assert_eq!(at(400, 595), edge(Edge::Bottom));
        assert_eq!(at(400, 594), Some(Target::Between));
        assert_eq!(at(0, 300), edge(Edge::Left));
        assert_eq!(at(4, 300), edge(Edge::Left));
        assert_eq!(at(5, 300), Some(Target::Between));
        assert_eq!(at(799, 300), edge(Edge::Right));
        assert_eq!(at(795, 300), edge(Edge::Right));
        assert_eq!(at(794, 300), Some(Target::Between));

        // A corner goes twelve pixels along each of its two edges.
        assert_eq!(at(0, 0), edge(Edge::TopLeft));
        assert_eq!(at(11, 4), edge(Edge::TopLeft));
        assert_eq!(at(4, 11), edge(Edge::TopLeft));
        assert_eq!(at(12, 4), edge(Edge::Top));
        assert_eq!(at(4, 12), edge(Edge::Left));
        assert_eq!(
            at(11, 11),
            Some(Target::Strip(Part::Button(Button::NewTab)))
        );
        assert_eq!(at(799, 0), edge(Edge::TopRight));
        assert_eq!(at(788, 2), edge(Edge::TopRight));
        assert_eq!(at(797, 11), edge(Edge::TopRight));
        assert_eq!(at(0, 599), edge(Edge::BottomLeft));
        assert_eq!(at(11, 597), edge(Edge::BottomLeft));
        assert_eq!(at(799, 599), edge(Edge::BottomRight));
        assert_eq!(at(796, 588), edge(Edge::BottomRight));

        // The edges come before the buttons they lie on.
        assert_eq!(at(700, 3), edge(Edge::Top));
        assert_eq!(at(797, 20), edge(Edge::Right));
    }

    #[test]
    fn a_maximized_window_has_no_edges() {
        let layout = layout(800, 600);
        let at = |x: u32, y: u32| target(&layout, f64::from(x), f64::from(y), true);
        let button = |button| Some(Target::Strip(Part::Button(button)));
        // The close button goes into the very corner of the screen.
        assert_eq!(at(799, 0), button(Button::Close));
        assert_eq!(at(730, 0), button(Button::Maximize));
        assert_eq!(at(0, 0), button(Button::NewTab));
        assert_eq!(at(400, 0), Some(Target::Strip(Part::Grip)));
        assert_eq!(at(0, 300), Some(Target::Between));
        assert_eq!(at(799, 599), Some(Target::Between));
    }

    #[test]
    fn the_edges_grow_with_the_scale() {
        let layout = Layout::new(1600, 1200, 2.0, Metrics::new(2.0), CELL);
        let at = |x: u32, y: u32| target(&layout, f64::from(x), f64::from(y), false);
        assert_eq!(at(800, 9), Some(Target::Edge(Edge::Top)));
        assert_eq!(at(800, 10), Some(Target::Strip(Part::Grip)));
        assert_eq!(at(23, 9), Some(Target::Edge(Edge::TopLeft)));
        assert_eq!(at(24, 9), Some(Target::Edge(Edge::Top)));
        // The strip is 76 pixels tall there, and a button 92 wide.
        assert_eq!(at(800, 75), Some(Target::Strip(Part::Grip)));
        assert_eq!(at(800, 76), Some(Target::Between));
        let button = |button| Some(Target::Strip(Part::Button(button)));
        assert_eq!(at(1600 - 93, 30), button(Button::Maximize));
        assert_eq!(at(1600 - 92, 30), button(Button::Close));
    }

    #[test]
    fn a_place_outside_the_window_is_nothing() {
        let layout = layout(800, 600);
        for maximized in [false, true] {
            let at = |x: f64, y: f64| target(&layout, x, y, maximized);
            // The pointer is reported there while a button is held down.
            assert_eq!(at(-1.0, 10.0), None);
            assert_eq!(at(10.0, -0.5), None);
            assert_eq!(at(800.0, 10.0), None);
            assert_eq!(at(10.0, 600.0), None);
            assert_eq!(at(-3000.0, 9000.0), None);
            assert_eq!(at(f64::NAN, 10.0), None);
            assert_eq!(at(10.0, f64::NAN), None);
            assert_eq!(at(f64::INFINITY, 10.0), None);
            assert_eq!(at(f64::NEG_INFINITY, f64::NEG_INFINITY), None);
            // The last pixel each way is still inside, however near its end.
            assert!(at(799.99, 599.99).is_some());
            assert!(at(0.0, 0.0).is_some());
        }
    }

    #[test]
    fn every_pixel_of_the_smallest_windows_is_something() {
        for (width, height) in [(1, 1), (3, 2), (9, 40), (140, 39), (30, 30)] {
            let layout = layout(width, height);
            for maximized in [false, true] {
                for y in 0..height {
                    for x in 0..width {
                        let target = target(&layout, f64::from(x), f64::from(y), maximized);
                        assert!(target.is_some(), "({x}, {y}) of {width} by {height}");
                    }
                }
            }
        }
    }
}
