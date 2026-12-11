//! Tests of the picture with the tab bar along each edge of the window: where
//! the cells are, what is painted, and what a place in the window is.

use super::*;

const POSITIONS: [Position; 4] = [
    Position::Top,
    Position::Bottom,
    Position::Left,
    Position::Right,
];

/// A frame with the tab bar at `position`, of `grid` cells and a few pixels
/// more each way, with a blank terminal that fits it, or `None` where there
/// is no font.
fn framed(position: Position, grid: Size) -> Option<(Screen, Terminal)> {
    let mut frame = frame()?;
    frame.set_tab_position(position);
    let (width, height) = frame.size_of(grid);
    frame.resize(width + 5, height + 3);
    assert_eq!(frame.grid_size(), grid, "{position:?}");
    Some((frame, Terminal::new(grid)))
}

/// The rectangle of pixels in `frame` that is the colour of the cursor, as
/// (left, top, right, bottom) of the pixels, the last two not in it.
fn cursor_box(frame: &Screen) -> (u32, u32, u32, u32) {
    let at = |index: usize| (index as u32 % frame.width, index as u32 / frame.width);
    let found: Vec<(u32, u32)> = (0..frame.pixels.len())
        .filter(|&index| frame.pixels[index] == cursor_color())
        .map(at)
        .collect();
    let xs = || found.iter().map(|&(x, _)| x);
    let ys = || found.iter().map(|&(_, y)| y);
    (
        xs().min().unwrap(),
        ys().min().unwrap(),
        xs().max().unwrap() + 1,
        ys().max().unwrap() + 1,
    )
}

#[test]
fn a_window_for_a_grid_holds_that_grid_wherever_the_tab_bar_is() {
    for position in POSITIONS {
        for grid in [Size::new(80, 24), Size::new(120, 40), Size::new(10, 3)] {
            let Some((frame, _)) = framed(position, grid) else {
                return;
            };
            assert_eq!(frame.grid_size(), grid, "{position:?}");
            // The window is as much larger than the grid as the bars are.
            let (width, height) = frame.size_of(grid);
            let (cell_width, cell_height) = frame.cell_size();
            let (across, down) = (
                u32::from(grid.cols) * cell_width,
                u32::from(grid.rows) * cell_height,
            );
            let insets = frame.strip.metrics().insets(position);
            assert_eq!(
                width,
                across + 30 + insets.left + insets.right,
                "{position:?}"
            );
            assert_eq!(
                height,
                down + 30 + insets.top + insets.bottom,
                "{position:?}"
            );
        }
    }
}

#[test]
fn the_cell_at_a_pixel_is_the_cell_that_is_painted_there_wherever_the_tab_bar_is() {
    for position in POSITIONS {
        let grid = Size::new(40, 12);
        let Some((mut frame, mut terminal)) = framed(position, grid) else {
            return;
        };
        let (cell_width, cell_height) = frame.cell_size();
        for (col, row) in [(0, 0), (5, 3), (39, 11), (0, 11), (39, 0)] {
            let overlay = cursor_at(col, row);
            draw(&mut frame, &mut terminal, &overlay);
            let (left, top, right, bottom) = cursor_box(&frame);
            let name = format!("{position:?}, ({col}, {row})");
            // A block as large as a cell.
            assert_eq!(
                (right - left, bottom - top),
                (cell_width, cell_height),
                "{name}"
            );
            // Every pixel of it is in the cell, and the pixels around it
            // are in the cells around that.
            let (col, row) = (i32::from(col), i32::from(row));
            for (x, y) in [(left, top), (right - 1, bottom - 1), (left, bottom - 1)] {
                let found = frame.cell_at(f64::from(x) + 0.5, f64::from(y) + 0.5);
                assert_eq!(found, (col, row), "{name}");
            }
            let (x, y) = (f64::from(left), f64::from(top));
            assert_eq!(frame.cell_at(x - 1.0, y), (col - 1, row), "{name}");
            assert_eq!(frame.cell_at(x, y - 1.0), (col, row - 1), "{name}");
            assert_eq!(frame.cell_at(f64::from(right), y), (col + 1, row), "{name}");
            assert_eq!(
                frame.cell_at(x, f64::from(bottom)),
                (col, row + 1),
                "{name}"
            );
        }
    }
}

#[test]
fn moving_the_tab_bar_repaints_all_of_the_picture_with_the_bars_where_they_now_are() {
    let Some((mut frame, _)) = framed(Position::Top, Size::new(40, 12)) else {
        return;
    };
    let mut terminal = Terminal::new(frame.grid_size());
    terminal.advance(b"text");
    draw(&mut frame, &mut terminal, &Overlay::default());
    assert!(!is_stale(&frame, &Overlay::default()));

    let theme = Theme::default();
    for position in [
        Position::Bottom,
        Position::Left,
        Position::Right,
        Position::Top,
    ] {
        // The same window, for a grid that the new bars leave room for.
        frame.set_tab_position(position);
        assert!(is_stale(&frame, &Overlay::default()), "{position:?}");
        let grid = frame.grid_size();
        let mut terminal = Terminal::new(grid);
        terminal.advance(b"text");
        mark_everything(&mut frame);
        draw(&mut frame, &mut terminal, &Overlay::default());
        assert!(none(&frame.pixels, MARK), "{position:?}");
        assert!(!is_stale(&frame, &Overlay::default()), "{position:?}");

        // The corners of the strip's parts are the strip's colour, and
        // those of the space around the cells are the background.
        let at = |x: u32, y: u32| frame.pixels[(y * frame.width + x) as usize];
        let (width, height) = (frame.width, frame.height);
        assert_eq!(at(0, 0), pixel(theme.strip), "{position:?}");
        assert_eq!(at(width - 1, 0), pixel(theme.strip), "{position:?}");
        let insets = frame.strip.metrics().insets(position);
        let body = (insets.left + 2, insets.top + 2);
        assert_eq!(at(body.0, body.1), background(), "{position:?}");
        let end = (width - insets.right - 3, height - insets.bottom - 3);
        assert_eq!(at(end.0, end.1), background(), "{position:?}");
        // What is in the bars along the bottom and the sides.
        match position {
            Position::Top => {}
            Position::Bottom => {
                assert_eq!(at(0, height - 1), pixel(theme.strip));
            }
            Position::Left => {
                assert_eq!(at(0, height - 1), pixel(theme.strip));
                assert_eq!(at(199, height - 1), pixel(theme.strip));
                assert_eq!(at(width - 1, height - 1), background());
            }
            Position::Right => {
                assert_eq!(at(width - 1, height - 1), pixel(theme.strip));
                assert_eq!(at(width - 200, height - 1), pixel(theme.strip));
                assert_eq!(at(0, height - 1), background());
            }
        }
        // And text is where the grid starts.
        let (x, y) = (frame.layout.col_left(0), frame.layout.row_top(0));
        let first = area(
            &frame,
            x as u32..x as u32 + frame.cell_size().0,
            y as u32..y as u32 + frame.cell_size().1,
        );
        assert!(count_not(&first, background()) > 0, "{position:?}");
    }
}

/// How many of `pixels` are not `color`.
fn count_not(pixels: &[u32], color: u32) -> usize {
    pixels.iter().filter(|&&pixel| pixel != color).count()
}

#[test]
fn only_a_frame_whose_tab_bar_moved_is_stale_and_only_the_strip_is_repainted_for_a_title() {
    let Some((mut frame, mut terminal)) = framed(Position::Top, Size::new(40, 12)) else {
        return;
    };
    draw(&mut frame, &mut terminal, &Overlay::default());
    // The same place is no change.
    frame.set_tab_position(Position::Top);
    assert!(!is_stale(&frame, &Overlay::default()));
    // Along the top the strip shows no title.
    frame.set_window_title("a title");
    assert!(!is_stale(&frame, &Overlay::default()));

    frame.set_tab_position(Position::Left);
    let mut terminal = Terminal::new(frame.grid_size());
    draw(&mut frame, &mut terminal, &Overlay::default());
    assert!(!is_stale(&frame, &Overlay::default()));
    // Along a side it does, and then only the strip is repainted.
    frame.set_window_title("another title");
    assert!(is_stale(&frame, &Overlay::default()));
    mark_everything(&mut frame);
    draw(&mut frame, &mut terminal, &Overlay::default());
    let painted = frame.painted.clone();
    let strip = frame.strip.regions();
    for rect in &painted {
        let covered = strip.iter().flatten().any(|region| region == rect);
        assert!(covered, "{rect:?} is not a part of the strip");
    }
    assert!(!painted.is_empty());
    // The cells are as they were.
    let (x, y) = (frame.layout.col_left(0), frame.layout.row_top(0));
    assert_eq!(
        frame.pixels[(y as u32 * frame.width + x as u32) as usize],
        MARK
    );
}

#[test]
fn a_place_in_the_window_is_found_in_the_bar_that_has_it_wherever_the_tab_bar_is() {
    let looks = ["one", "two", "three"].map(TabLook::titled);
    for position in POSITIONS {
        let Some((mut frame, mut terminal)) = framed(position, Size::new(120, 30)) else {
            return;
        };
        frame.set_tabs(looks, 0);
        draw(&mut frame, &mut terminal, &Overlay::default());
        let (width, height) = (f64::from(frame.width), f64::from(frame.height));
        let tab = |index| Some(Target::Strip(Part::Button(Button::Tab(index))));
        let (first, second) = match position {
            Position::Top => ((100.0, 19.0), (300.0, 19.0)),
            Position::Bottom => ((100.0, height - 19.0 - 3.0), (300.0, height - 22.0)),
            Position::Left => ((100.0, 50.0), (100.0, 88.0)),
            Position::Right => ((width - 100.0, 50.0), (width - 100.0, 88.0)),
        };
        assert_eq!(frame.target_at(first.0, first.1), tab(0), "{position:?}");
        assert_eq!(frame.target_at(second.0, second.1), tab(1), "{position:?}");
        // The panes are where the grid is, and the bars are not.
        let (x, y) = (frame.layout.col_left(2), frame.layout.row_top(2));
        let found = frame.target_at(f64::from(x), f64::from(y));
        assert_eq!(found, Some(Target::Pane(PaneId(0))), "{position:?}");

        // How far across a tab the pointer is goes the way the tabs go.
        let across = |tab, place: (f64, f64)| frame.across_tab(tab, place.0, place.1);
        let middle = across(1, second).unwrap();
        assert!((0.0..1.0).contains(&middle), "{position:?}: {middle}");
        let further = match position {
            Position::Top | Position::Bottom => (second.0 + 90.0, second.1),
            Position::Left | Position::Right => (second.0, second.1 + 15.0),
        };
        assert!(across(1, further).unwrap() > middle, "{position:?}");
    }
}
