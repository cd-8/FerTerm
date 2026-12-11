//! Tests of where the grid and the lines between panes are for each of the
//! places the tab bar can be in.

use super::super::super::strip::{Contents, Places};
use super::*;

/// Cells of 9 by 19 pixels: those of the default font at 100% scale.
const CELL: (u32, u32) = (9, 19);

const POSITIONS: [Position; 4] = [
    Position::Top,
    Position::Bottom,
    Position::Left,
    Position::Right,
];

fn laid(position: Position, width: u32, height: u32) -> Layout {
    Layout::new(width, height, 1.0, Metrics::new(1.0), CELL).along(position)
}

/// The smallest window for `grid` at `scale` with the tab bar at `position`.
fn window_for(position: Position, grid: Size, scale: f64) -> Layout {
    let cell = ((9.0 * scale) as u32, (19.0 * scale) as u32);
    let metrics = Metrics::new(scale);
    let any = Layout::new(0, 0, scale, metrics, cell).along(position);
    let (width, height) = any.size_for(grid);
    Layout::new(width, height, scale, metrics, cell).along(position)
}

/// The places of the strip in `layout`, showing `tabs` tabs.
fn places(position: Position, layout: &Layout, tabs: usize) -> Places {
    let contents = Contents {
        tabs,
        close_buttons: true,
    };
    Places::in_window(
        position,
        layout.strip,
        (layout.width, layout.height),
        contents,
    )
}

#[test]
fn the_grid_starts_after_what_the_bars_take_at_the_top_and_at_the_left() {
    // (where the first cell is, and how many cells fit) in a window of
    // 1000 by 700.
    let cases = [
        // 970 pixels across, and 632 down.
        (Position::Top, (15, 53), (107, 33)),
        // Under a slim bar of 30 and above a bar of 38: 602 down.
        (Position::Bottom, (15, 45), (107, 31)),
        // Right of a list of 200: 770 across, and 640 down.
        (Position::Left, (215, 45), (85, 33)),
        (Position::Right, (15, 45), (85, 33)),
    ];
    for (position, first, grid) in cases {
        let layout = laid(position, 1000, 700);
        assert_eq!(
            (layout.col_left(0), layout.row_top(0)),
            first,
            "{position:?}"
        );
        assert_eq!(
            layout.grid_size(),
            Size::new(grid.0, grid.1),
            "{position:?}"
        );
        // The second cell is a cell further.
        assert_eq!(layout.col_left(1), first.0 + 9, "{position:?}");
        assert_eq!(layout.row_top(1), first.1 + 19, "{position:?}");
    }
}

#[test]
fn the_window_for_a_grid_is_the_grid_with_the_bars_and_the_space_around() {
    let grid = Size::new(100, 30);
    let size = |position| laid(position, 0, 0).size_for(grid);
    // 900 across and 570 down for the cells, and 30 pixels of space at the
    // sides and 30 above and below the cells.
    assert_eq!(size(Position::Top), (930, 638));
    assert_eq!(size(Position::Bottom), (930, 668));
    assert_eq!(size(Position::Left), (1130, 630));
    assert_eq!(size(Position::Right), (1130, 630));
    // Everything but the cells grows with the scale.
    let scaled = Layout::new(0, 0, 2.0, Metrics::new(2.0), CELL).along(Position::Left);
    assert_eq!(scaled.size_for(grid), (900 + 60 + 400, 570 + 60 + 60));
}

#[test]
fn a_window_sized_for_a_grid_holds_exactly_that_grid_wherever_the_tab_bar_is() {
    for position in POSITIONS {
        for scale in [1.0, 1.25, 1.5, 2.0, 3.0] {
            for grid in [(100, 30), (80, 24), (1, 1), (2, 7), (300, 100)] {
                let grid = Size::new(grid.0, grid.1);
                let layout = window_for(position, grid, scale);
                assert_eq!(layout.grid_size(), grid, "{position:?} at {scale}");

                // A pixel less either way is a cell less, down to the one
                // cell there always is.
                let Layout { width, height, .. } = layout;
                let narrower = Layout {
                    width: width - 1,
                    ..layout
                };
                let shorter = Layout {
                    height: height - 1,
                    ..layout
                };
                let fewer = |cells: u16| (cells - 1).max(1);
                assert_eq!(narrower.grid_size(), Size::new(fewer(grid.cols), grid.rows));
                assert_eq!(shorter.grid_size(), Size::new(grid.cols, fewer(grid.rows)));
            }
        }
    }
}

#[test]
fn the_cells_never_reach_into_the_bars_or_the_space_around_them() {
    for position in POSITIONS {
        for (width, height) in [
            (930, 668),
            (1130, 700),
            (1000, 700),
            (333, 222),
            (938, 650),
            (420, 400),
        ] {
            let layout = laid(position, width, height);
            let body = layout.body();
            let grid = layout.grid_size();
            let cells = layout.cells(Area::new(0, 0, grid.cols, grid.rows));
            let (left, top) = (cells.left, cells.top);
            let (right, bottom) = (left + cells.width as i32, top + cells.height as i32);
            let (body_right, body_bottom) =
                (body.left + body.width as i32, body.top + body.height as i32);
            let at = format!("{position:?}, {width} by {height}");
            // At least the space around the grid is between it and the
            // bars and the edges of the window.
            assert!(left - 15 >= body.left && top - 15 >= body.top, "{at}");
            assert!(
                right + 15 <= body_right && bottom + 15 <= body_bottom,
                "{at}"
            );
            // And no further cell would have fitted, unless there is only
            // the one that always is.
            if grid.cols > 1 {
                assert!(right + 15 + 9 > body_right, "{at}");
            }
            if grid.rows > 1 {
                assert!(bottom + 15 + 19 > body_bottom, "{at}");
            }
        }
    }
}

#[test]
fn the_body_is_what_the_bars_leave_of_the_window() {
    let body = |position| laid(position, 1000, 700).body();
    let rect = |left, top, width, height| Rect {
        left,
        top,
        width,
        height,
    };
    assert_eq!(body(Position::Top), rect(0, 38, 1000, 662));
    assert_eq!(body(Position::Bottom), rect(0, 30, 1000, 632));
    assert_eq!(body(Position::Left), rect(200, 30, 800, 670));
    assert_eq!(body(Position::Right), rect(0, 30, 800, 670));
    // A window that is smaller than the bars has none of it.
    let body = laid(Position::Left, 100, 20).body();
    assert_eq!((body.width, body.height), (0, 0));
}

#[test]
fn a_pixel_is_in_the_cell_that_the_painting_puts_there_wherever_the_tab_bar_is() {
    for position in POSITIONS {
        for (width, height) in [(1000, 700), (640, 480), (1130, 630)] {
            let layout = laid(position, width, height);
            let grid = layout.grid_size();
            let at = |x: i32, y: i32| layout.cell_at(f64::from(x), f64::from(y));
            let (first_col, first_row) = (layout.col_left(0), layout.row_top(0));
            let name = format!("{position:?}, {width} by {height}");

            // The corner of each cell is in it, and so is all of it.
            let last = (grid.cols - 1, grid.rows - 1);
            for (col, row) in [(0u16, 0u16), (1, 1), (3, 2), (last.0, last.1), (0, last.1)] {
                let (x, y) = (layout.col_left(col), layout.row_top(row));
                let cell = (i32::from(col), i32::from(row));
                assert_eq!(at(x, y), cell, "{name}");
                assert_eq!(at(x + 8, y + 18), cell, "{name}");
                assert_eq!(at(x + 9, y), (cell.0 + 1, cell.1), "{name}");
                assert_eq!(at(x, y + 19), (cell.0, cell.1 + 1), "{name}");
            }
            // The space around the grid goes on counting, before it and
            // after it.
            assert_eq!(at(first_col - 1, first_row - 1), (-1, -1), "{name}");
            let (after_col, after_row) = (layout.col_left(grid.cols), layout.row_top(grid.rows));
            assert_eq!(
                at(after_col, after_row),
                (i32::from(grid.cols), i32::from(grid.rows)),
                "{name}"
            );

            // The bars are beyond the cells, on the side that they are on.
            let (bar_left, bar_top) = (at(10, 10), at(10, 10));
            assert!(
                bar_left.1 < 0 && bar_top.1 < 0,
                "{name}: the slim bar or the strip"
            );
            match position {
                Position::Top => {}
                Position::Bottom => {
                    let (_, row) = at(500, height as i32 - 5);
                    assert!(row >= i32::from(grid.rows), "{name}: the bar below");
                }
                Position::Left => {
                    let (col, row) = at(100, 200);
                    assert!(col < 0, "{name}: the list is left of the grid");
                    assert!(row >= 0, "{name}");
                }
                Position::Right => {
                    let (col, row) = at(width as i32 - 100, 200);
                    assert!(
                        col >= i32::from(grid.cols),
                        "{name}: the list is right of the grid"
                    );
                    assert!(row >= 0, "{name}");
                }
            }
        }
    }
}

#[test]
fn a_pixel_of_the_window_is_the_strip_a_pane_or_an_edge_wherever_the_tab_bar_is() {
    for position in POSITIONS {
        for (width, height, tabs) in [(1000, 700, 3), (640, 480, 40), (300, 200, 0), (200, 100, 5)]
        {
            let layout = laid(position, width, height);
            let places = places(position, &layout, tabs);
            let whole = Area::of(layout.grid_size());
            for y in (0..height).step_by(3) {
                for x in (0..width).step_by(3) {
                    let found = layout.target_at(
                        f64::from(x),
                        f64::from(y),
                        false,
                        |x, y| places.part_at(x, y),
                        [(PaneId(1), whole)],
                    );
                    let name = format!("({x}, {y}) of {width} by {height}, {position:?}");
                    // The edges are first, then the strip, then the panes:
                    // the space beside the strip goes with the one pane,
                    // which has all of the cells.
                    match found {
                        Some(Target::Edge(_)) => {}
                        Some(Target::Strip(part)) => {
                            assert_eq!(places.part_at(x, y), Some(part), "{name}");
                        }
                        Some(Target::Pane(PaneId(1))) => {
                            assert_eq!(places.part_at(x, y), None, "{name}");
                        }
                        other => panic!("{name}: {other:?}"),
                    }
                }
            }
        }
    }
}

#[test]
fn a_pixel_of_the_grid_is_the_pane_whose_cell_it_is_in_wherever_the_tab_bar_is() {
    // Two panes side by side, the left one with 10 columns.
    for position in POSITIONS {
        let layout = laid(position, 1000, 700);
        let grid = layout.grid_size();
        let (left, right) = (
            Area::new(0, 0, 10, grid.rows),
            Area::new(11, 0, grid.cols - 11, grid.rows),
        );
        let places = places(position, &layout, 1);
        let panes = [(PaneId(1), left), (PaneId(2), right)];
        let target = |x: i32, y: i32| {
            let strip = |x, y| places.part_at(x, y);
            layout.target_at(f64::from(x), f64::from(y), true, strip, panes)
        };
        let (x, y) = (layout.col_left(0), layout.row_top(0));
        let name = format!("{position:?}");
        assert_eq!(target(x, y), Some(Target::Pane(PaneId(1))), "{name}");
        assert_eq!(
            target(x + 89, y + 18),
            Some(Target::Pane(PaneId(1))),
            "{name}"
        );
        // The cells of the separator between them are neither.
        assert_eq!(target(x + 90, y + 18), Some(Target::Between), "{name}");
        assert_eq!(
            target(x + 99, y + 18),
            Some(Target::Pane(PaneId(2))),
            "{name}"
        );
        // The space around the grid goes with the cell nearest to it.
        assert_eq!(
            target(x - 10, y - 10),
            Some(Target::Pane(PaneId(1))),
            "{name}"
        );
        let last = (layout.col_left(grid.cols), layout.row_top(grid.rows));
        assert_eq!(
            target(last.0 + 5, last.1 + 5),
            Some(Target::Pane(PaneId(2))),
            "{name}"
        );
    }
}

#[test]
fn the_lines_between_panes_run_to_the_bars_and_not_into_them() {
    for position in POSITIONS {
        let layout = laid(position, 1000, 700);
        let body = layout.body();
        let (body_right, body_bottom) =
            (body.left + body.width as i32, body.top + body.height as i32);
        let grid = layout.grid_size();
        let name = format!("{position:?}");

        // A line down from the top of the grid to the bottom of it goes on
        // to the bars, which are what the grid is between.
        let down = Area::new(10, 0, 1, grid.rows);
        let line = layout.line(down, &[down]);
        assert_eq!(line.top, body.top, "{name}");
        assert_eq!(line.top + line.height as i32, body_bottom, "{name}");
        let middle = layout.col_left(10) + 4;
        assert_eq!((line.left, line.width), (middle, 1), "{name}");

        // A line along goes on to the left and to the right in the same way.
        let along = Area::new(0, 5, grid.cols, 1);
        let line = layout.line(along, &[along]);
        assert_eq!(line.left, body.left, "{name}");
        assert_eq!(line.left + line.width as i32, body_right, "{name}");
        let middle = layout.row_top(5) + 9;
        assert_eq!((line.top, line.height), (middle, 1), "{name}");
    }
}

#[test]
fn the_lines_round_a_pane_that_is_set_apart_stay_in_the_body() {
    for position in POSITIONS {
        let layout = laid(position, 1000, 700);
        let body = layout.body();
        let grid = layout.grid_size();
        let mut parts = Vec::new();
        layout.rim(Area::of(grid), |part| parts.push(part));
        // All four sides of a pane that has the whole grid.
        assert_eq!(parts.len(), 4, "{position:?}");
        for part in parts {
            let name = format!("{position:?}: {part:?}");
            assert!(part.left >= body.left && part.top >= body.top, "{name}");
            assert!(
                part.left + part.width as i32 <= body.left + body.width as i32,
                "{name}"
            );
            assert!(
                part.top + part.height as i32 <= body.top + body.height as i32,
                "{name}"
            );
            // And in the space around the grid, not on the cells.
            let cells = layout.cells(Area::of(grid));
            let inside = part.left < cells.left + cells.width as i32
                && part.left + part.width as i32 > cells.left
                && part.top < cells.top + cells.height as i32
                && part.top + part.height as i32 > cells.top;
            assert!(!inside, "{name}");
        }
    }
}

#[test]
fn every_pixel_of_the_smallest_windows_is_something_wherever_the_tab_bar_is() {
    for position in POSITIONS {
        for (width, height) in [(1, 1), (5, 5), (30, 30), (100, 40), (200, 70)] {
            let layout = laid(position, width, height);
            let places = places(position, &layout, 2);
            for y in 0..height {
                for x in 0..width {
                    let found = layout.target_at(
                        f64::from(x),
                        f64::from(y),
                        false,
                        |x, y| places.part_at(x, y),
                        [(PaneId(1), Area::of(layout.grid_size()))],
                    );
                    assert!(
                        found.is_some(),
                        "({x}, {y}) of {width} by {height}, {position:?}"
                    );
                }
            }
            // The grid has a cell each way, wherever it is.
            let grid = layout.grid_size();
            assert!(grid.cols >= 1 && grid.rows >= 1);
        }
    }
}
