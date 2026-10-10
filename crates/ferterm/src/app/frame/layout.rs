//! Where the parts of the window are.

use ferterm_core::Size;

use super::super::area::Area;
use super::super::strip::{Metrics, Part};

/// The space left blank around the grid on a display at 100% scale, in
/// pixels, so that text touches neither the edges of the window nor the
/// strip. The pixels too few for another cell are added at the right and at
/// the bottom, which is why the bottom asks for less.
const PAD_SIDES: f64 = 8.0;
const PAD_TOP: f64 = 6.0;
const PAD_BOTTOM: f64 = 4.0;

/// How far inside the window its edges reach, at 100% scale: the pointer is
/// on an edge when it is that near to it. An undecorated window has no
/// border outside itself to take hold of.
const EDGE_REACH: f64 = 5.0;

/// How far along an edge its corner reaches, at 100% scale. A corner is
/// easier to hit than an edge is thick.
const CORNER_REACH: f64 = 12.0;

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
    /// A part of the strip along the top.
    Strip(Part),
    /// Everything below the strip: the terminal and the space around it.
    Terminal,
}

/// A rectangle of pixels of the window: `width` by `height` of them, the
/// top-left one at (left, top).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rect {
    pub left: i32,
    pub top: i32,
    pub width: u32,
    pub height: u32,
}

/// Where everything is in a window of one size, at one display scale, with
/// cells of one size: the strip along the top, then the grid of cells with
/// blank space around it. All of it is in pixels from the top-left corner of
/// the window.
///
/// This is the one place that says where the grid starts and how many cells
/// fit, so whatever paints cells or tells a place apart asks here.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Layout {
    width: u32,
    height: u32,
    strip: Metrics,
    cell_width: u32,
    cell_height: u32,
    /// The blank space left of the grid and, at least, right of it.
    pad_sides: u32,
    /// The blank space between the strip and the grid.
    pad_top: u32,
    /// The least blank space below the grid.
    pad_bottom: u32,
    edge_reach: u32,
    corner_reach: u32,
}

impl Layout {
    /// The layout of a window of `width` by `height` pixels on a display of
    /// the given scale, where 1.0 is 100%, with the strip `strip` describes
    /// and cells of `cell` pixels, as (width, height).
    pub fn new(width: u32, height: u32, scale: f64, strip: Metrics, cell: (u32, u32)) -> Layout {
        let pixels = |length: f64| (length * scale).round() as u32;
        Layout {
            width,
            height,
            strip,
            // A cell of no size could not be counted.
            cell_width: cell.0.max(1),
            cell_height: cell.1.max(1),
            pad_sides: pixels(PAD_SIDES),
            pad_top: pixels(PAD_TOP),
            pad_bottom: pixels(PAD_BOTTOM),
            edge_reach: pixels(EDGE_REACH).max(1),
            corner_reach: pixels(CORNER_REACH).max(1),
        }
    }

    /// How tall the strip is. It starts at the top of the window and is as
    /// wide.
    pub fn strip_height(&self) -> u32 {
        self.strip.height
    }

    /// How many whole cells fit in the window: the size the terminal shown
    /// in it should have. At least one cell each way, even when not one
    /// fits.
    pub fn grid_size(&self) -> Size {
        let fit = |pixels: u32, cell: u32| (pixels / cell).clamp(1, u32::from(u16::MAX)) as u16;
        let across = self.width.saturating_sub(2 * self.pad_sides);
        let around = self.above_grid() + self.pad_bottom;
        let down = self.height.saturating_sub(around);
        Size::new(fit(across, self.cell_width), fit(down, self.cell_height))
    }

    /// The width and height in pixels of the smallest window that holds
    /// `grid` cells.
    pub fn size_for(&self, grid: Size) -> (u32, u32) {
        let around = self.above_grid() + self.pad_bottom;
        let width = span(grid.cols, self.cell_width).saturating_add(2 * self.pad_sides);
        let height = span(grid.rows, self.cell_height).saturating_add(around);
        (width, height)
    }

    /// Where the left edge of column `col` of the grid is.
    pub fn col_left(&self, col: u16) -> i32 {
        offset(self.pad_sides, col, self.cell_width)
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

    /// Finds the cells of the grid that are in none of `areas`, and calls
    /// `gap` with the pixels of each stretch of them along a row.
    ///
    /// Where the areas cover the grid between them, as the panes of a tab
    /// and the lines between them do, there is none.
    pub fn gaps(&self, areas: impl Iterator<Item = Area> + Clone, mut gap: impl FnMut(Rect)) {
        let grid = self.grid_size();
        for row in 0..grid.rows {
            let on_row = areas
                .clone()
                .filter(|area| row >= area.row && row - area.row < area.rows);
            let mut col = 0;
            while col < grid.cols {
                let has_col = |area: &Area| col >= area.col && col - area.col < area.cols;
                if let Some(area) = on_row.clone().find(has_col) {
                    // On to the cell after it, which is further along.
                    col = area.col.saturating_add(area.cols);
                    continue;
                }
                // Nothing has this cell, nor those up to the next area.
                let starts = on_row.clone().map(|area| area.col);
                let next = starts.filter(|&start| start > col).min();
                let end = next.map_or(grid.cols, |next| next.min(grid.cols));
                gap(self.cells(Area::new(col, row, end - col, 1)));
                col = end;
            }
        }
    }

    /// What the place at (x, y) is for, or `None` if it is not in the
    /// window. A window that is `maximized` has no edges to resize it by.
    ///
    /// Positions are as the windowing system reports the pointer: possibly
    /// between two pixels, and possibly outside the window.
    pub fn target_at(&self, x: f64, y: f64, maximized: bool) -> Option<Target> {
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
        let below_edges = || match self.strip.part_at(self.width, x, y) {
            Some(part) => Target::Strip(part),
            None => Target::Terminal,
        };
        Some(edge.map_or_else(below_edges, Target::Edge))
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

    /// How far down the window the grid starts.
    fn above_grid(&self) -> u32 {
        self.strip.height + self.pad_top
    }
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
mod tests {
    use super::super::super::strip::Button;
    use super::*;

    /// Cells of 9 by 19 pixels: those of the default font at 100% scale.
    const CELL: (u32, u32) = (9, 19);

    fn layout(width: u32, height: u32) -> Layout {
        Layout::new(width, height, 1.0, Metrics::new(1.0), CELL)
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
    fn the_grid_is_below_the_strip_with_space_around_it() {
        let layout = layout(1000, 700);
        assert_eq!(layout.strip_height(), 32);
        // Eight pixels from the left edge, and six below the strip.
        assert_eq!((layout.col_left(0), layout.row_top(0)), (8, 38));
        assert_eq!((layout.col_left(1), layout.row_top(1)), (17, 57));
        assert_eq!((layout.col_left(100), layout.row_top(30)), (908, 608));
        // 984 pixels across for cells of 9, and 658 down for cells of 19.
        assert_eq!(layout.grid_size(), Size::new(109, 34));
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
        // 100 cells of 9 and 16 pixels at the sides; 30 rows of 19 under a
        // strip of 32, with 6 pixels above them and 4 below.
        let layout = layout(0, 0);
        assert_eq!(layout.size_for(Size::new(100, 30)), (916, 612));
        // Everything but the cells grows with the scale.
        let scaled = Layout::new(0, 0, 2.0, Metrics::new(2.0), CELL);
        assert_eq!(scaled.size_for(Size::new(100, 30)), (932, 654));
    }

    #[test]
    fn the_cells_never_reach_into_the_space_around_them() {
        for (width, height) in [(916, 612), (917, 613), (1000, 700), (333, 222), (924, 630)] {
            let layout = layout(width, height);
            let grid = layout.grid_size();
            let right = layout.col_left(grid.cols) as u32;
            let bottom = layout.row_top(grid.rows) as u32;
            assert!(right + 8 <= width, "{width} by {height}: {right}");
            assert!(bottom + 4 <= height, "{width} by {height}: {bottom}");
            // And no further cell would have fitted.
            assert!(right + 8 + 9 > width && bottom + 4 + 19 > height);
        }
    }

    #[test]
    fn the_cells_of_an_area_are_those_of_the_grid_from_its_own_corner() {
        // A grid of 109 by 34 cells.
        let layout = layout(1000, 700);
        let area = Area::new(50, 10, 20, 5);
        let corner = (layout.col_left(50), layout.row_top(10));
        assert_eq!(layout.cell(area, 0, 0), corner);
        let within = (layout.col_left(53), layout.row_top(12));
        assert_eq!(layout.cell(area, 3, 2), within);
        let cells = Rect {
            left: 8 + 50 * 9,
            top: 38 + 10 * 19,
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
        // A grid of 109 by 34 cells.
        let layout = layout(1000, 700);
        let on_grid = |col, row, cols, rows| layout.on_grid(Area::new(col, row, cols, rows));
        assert_eq!(on_grid(0, 0, 109, 34), Area::new(0, 0, 109, 34));
        assert_eq!(on_grid(5, 6, 20, 10), Area::new(5, 6, 20, 10));
        assert_eq!(on_grid(100, 30, 20, 10), Area::new(100, 30, 9, 4));
        assert_eq!(on_grid(0, 0, u16::MAX, u16::MAX), Area::new(0, 0, 109, 34));
        // Nothing is left of one that starts outside it.
        assert_eq!(on_grid(109, 0, 5, 5).cols, 0);
        assert_eq!(on_grid(0, 34, 5, 5).rows, 0);
        let far = on_grid(u16::MAX, u16::MAX, u16::MAX, u16::MAX);
        assert_eq!(far.size(), Size::new(0, 0));
    }

    #[test]
    fn the_gaps_are_the_cells_of_the_grid_that_no_area_has() {
        // A grid of 100 by 30 cells.
        let layout = layout(916, 612);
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

    #[test]
    fn a_window_too_small_for_a_cell_still_has_a_grid_of_one() {
        for (width, height) in [(0, 0), (1, 1), (16, 42), (24, 60), (5, 400), (400, 5)] {
            let layout = layout(width, height);
            let grid = layout.grid_size();
            assert!(grid.cols >= 1 && grid.rows >= 1, "{width} by {height}");
            assert_eq!(layout.target_at(f64::from(width), 0.0, false), None);
        }
        assert_eq!(layout(24, 60).grid_size(), Size::new(1, 1));
        // Sizes that cannot be are survived as well.
        let huge = Layout::new(u32::MAX, u32::MAX, 4.0, Metrics::new(4.0), (0, 0));
        assert_eq!(huge.grid_size(), Size::new(u16::MAX, u16::MAX));
        assert_eq!(huge.size_for(Size::new(u16::MAX, u16::MAX)).0, 65_535 + 64);
        assert_eq!(huge.col_left(u16::MAX), 65_535 + 32);
    }

    #[test]
    fn the_title_starts_in_line_with_the_text() {
        for scale in [1.0, 1.25, 1.5, 1.75, 2.0, 2.5, 3.0] {
            let strip = Metrics::new(scale);
            let layout = Layout::new(800, 600, scale, strip, CELL);
            assert_eq!(layout.col_left(0), strip.title_inset as i32, "at {scale}");
        }
    }

    #[test]
    fn a_place_is_an_edge_a_part_of_the_strip_or_the_terminal() {
        let layout = layout(800, 600);
        let at = |x: u32, y: u32| layout.target_at(f64::from(x), f64::from(y), false);
        let button = |button| Some(Target::Strip(Part::Button(button)));

        // The buttons are 46 pixels wide, at the right end of the strip.
        assert_eq!(at(400, 16), Some(Target::Strip(Part::Grip)));
        assert_eq!(at(20, 31), Some(Target::Strip(Part::Grip)));
        assert_eq!(at(800 - 139, 16), Some(Target::Strip(Part::Grip)));
        assert_eq!(at(800 - 138, 16), button(Button::Minimize));
        assert_eq!(at(800 - 93, 16), button(Button::Minimize));
        assert_eq!(at(800 - 92, 16), button(Button::Maximize));
        assert_eq!(at(800 - 47, 16), button(Button::Maximize));
        assert_eq!(at(800 - 46, 16), button(Button::Close));
        assert_eq!(at(800 - 6, 16), button(Button::Close));
        assert_eq!(at(800 - 20, 5), button(Button::Close));

        // Below the strip everything is the terminal, the space around the
        // cells included.
        assert_eq!(at(400, 32), Some(Target::Terminal));
        assert_eq!(at(6, 300), Some(Target::Terminal));
        assert_eq!(at(794, 594), Some(Target::Terminal));
    }

    #[test]
    fn the_edges_reach_five_pixels_into_the_window_and_the_corners_twelve_along() {
        let layout = layout(800, 600);
        let at = |x: u32, y: u32| layout.target_at(f64::from(x), f64::from(y), false);
        let edge = |edge| Some(Target::Edge(edge));

        assert_eq!(at(400, 0), edge(Edge::Top));
        assert_eq!(at(400, 4), edge(Edge::Top));
        assert_eq!(at(400, 5), Some(Target::Strip(Part::Grip)));
        assert_eq!(at(400, 599), edge(Edge::Bottom));
        assert_eq!(at(400, 595), edge(Edge::Bottom));
        assert_eq!(at(400, 594), Some(Target::Terminal));
        assert_eq!(at(0, 300), edge(Edge::Left));
        assert_eq!(at(4, 300), edge(Edge::Left));
        assert_eq!(at(5, 300), Some(Target::Terminal));
        assert_eq!(at(799, 300), edge(Edge::Right));
        assert_eq!(at(795, 300), edge(Edge::Right));
        assert_eq!(at(794, 300), Some(Target::Terminal));

        // A corner goes twelve pixels along each of its two edges.
        assert_eq!(at(0, 0), edge(Edge::TopLeft));
        assert_eq!(at(11, 4), edge(Edge::TopLeft));
        assert_eq!(at(4, 11), edge(Edge::TopLeft));
        assert_eq!(at(12, 4), edge(Edge::Top));
        assert_eq!(at(4, 12), edge(Edge::Left));
        assert_eq!(at(11, 11), Some(Target::Strip(Part::Grip)));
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
        let at = |x: u32, y: u32| layout.target_at(f64::from(x), f64::from(y), true);
        let button = |button| Some(Target::Strip(Part::Button(button)));
        // The close button goes into the very corner of the screen.
        assert_eq!(at(799, 0), button(Button::Close));
        assert_eq!(at(730, 0), button(Button::Maximize));
        assert_eq!(at(0, 0), Some(Target::Strip(Part::Grip)));
        assert_eq!(at(400, 0), Some(Target::Strip(Part::Grip)));
        assert_eq!(at(0, 300), Some(Target::Terminal));
        assert_eq!(at(799, 599), Some(Target::Terminal));
    }

    #[test]
    fn the_edges_grow_with_the_scale() {
        let layout = Layout::new(1600, 1200, 2.0, Metrics::new(2.0), CELL);
        let at = |x: u32, y: u32| layout.target_at(f64::from(x), f64::from(y), false);
        assert_eq!(at(800, 9), Some(Target::Edge(Edge::Top)));
        assert_eq!(at(800, 10), Some(Target::Strip(Part::Grip)));
        assert_eq!(at(23, 9), Some(Target::Edge(Edge::TopLeft)));
        assert_eq!(at(24, 9), Some(Target::Edge(Edge::Top)));
        // The strip is 64 pixels tall there, and a button 92 wide.
        assert_eq!(at(800, 63), Some(Target::Strip(Part::Grip)));
        assert_eq!(at(800, 64), Some(Target::Terminal));
        let button = |button| Some(Target::Strip(Part::Button(button)));
        assert_eq!(at(1600 - 93, 30), button(Button::Maximize));
        assert_eq!(at(1600 - 92, 30), button(Button::Close));
    }

    #[test]
    fn a_place_outside_the_window_is_nothing() {
        let layout = layout(800, 600);
        for maximized in [false, true] {
            let at = |x: f64, y: f64| layout.target_at(x, y, maximized);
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
                        let target = layout.target_at(f64::from(x), f64::from(y), maximized);
                        assert!(target.is_some(), "({x}, {y}) of {width} by {height}");
                    }
                }
            }
        }
    }
}
