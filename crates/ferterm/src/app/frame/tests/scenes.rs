//! Tests of pictures with several panes: where each one is painted, and
//! what a change to one of them repaints.

use super::*;

/// The grid these pictures have: room for two panes of 20 columns side by
/// side and two of 4 rows one above the other, with a column and a row of
/// cells left between them.
const GRID: Size = Size::new(41, 9);

/// The two halves of `GRID` and its four quarters.
const LEFT: Area = Area::new(0, 0, 20, 9);
const RIGHT: Area = Area::new(21, 0, 20, 9);
const QUARTERS: [Area; 4] = [
    Area::new(0, 0, 20, 4),
    Area::new(21, 0, 20, 4),
    Area::new(0, 5, 20, 4),
    Area::new(21, 5, 20, 4),
];

/// No rows: what a pane that was not painted has to show for it.
const NONE: Vec<u16> = Vec::new();

/// A pane to draw: its terminal, and how the picture should show it.
struct Tile {
    id: PaneId,
    area: Area,
    terminal: Terminal,
    overlay: Overlay,
    focused: bool,
}

impl Tile {
    /// A pane in `area` without the keyboard, whose terminal fits the area,
    /// is blank and has no cursor to be seen.
    fn new(id: u32, area: Area) -> Tile {
        let mut terminal = Terminal::new(area.size());
        terminal.advance(b"\x1b[?25l");
        Tile {
            id: PaneId(id),
            area,
            terminal,
            overlay: Overlay::default(),
            focused: false,
        }
    }

    fn view(&self) -> PaneView<'_> {
        PaneView {
            id: self.id,
            area: self.area,
            overlay: &self.overlay,
            focused: self.focused,
        }
    }

    /// What a draw takes of the pane.
    fn picture(&mut self) -> (PaneView<'_>, &mut Terminal) {
        let view = PaneView {
            id: self.id,
            area: self.area,
            overlay: &self.overlay,
            focused: self.focused,
        };
        (view, &mut self.terminal)
    }

    /// Makes the terminal show `text` as if its shell had printed it.
    fn print(&mut self, text: &str) {
        self.terminal.advance(text.as_bytes());
    }

    /// Fills the terminal with inverse blanks, so that every pixel of its
    /// cells is the colour of text.
    fn fill(&mut self) {
        let size = self.terminal.size();
        let cells = usize::from(size.cols) * usize::from(size.rows);
        self.print(&format!("\x1b[H\x1b[7m{}\x1b[0m", " ".repeat(cells)));
    }

    /// Gives the pane another area and its terminal the size of it.
    fn move_to(&mut self, area: Area) {
        self.area = area;
        self.terminal.resize(area.size());
    }
}

/// Four panes in the quarters of `GRID`, named 1 to 4, the first of them
/// with the keyboard.
fn quarters() -> [Tile; 4] {
    let mut tiles = [1, 2, 3, 4].map(|id| Tile::new(id, QUARTERS[id as usize - 1]));
    tiles[0].focused = true;
    tiles
}

fn draw_tiles(frame: &mut Frame, tiles: &mut [Tile]) {
    frame.draw(tiles.iter_mut().map(Tile::picture));
}

fn tiles_are_stale(frame: &Frame, tiles: &[Tile]) -> bool {
    frame.is_stale(tiles.iter().map(Tile::view))
}

/// The pixels of the cells of `cells`, which must be on the grid.
fn cells_of(frame: &Frame, cells: Area) -> Vec<u32> {
    let (col, row) = (u32::from(cells.col), u32::from(cells.row));
    let columns = across(frame, col..col + u32::from(cells.cols));
    let rows = down(frame, row..row + u32::from(cells.rows));
    area(frame, columns, rows)
}

/// The pixels of row `row` of a pane in `pane`.
fn row_of(frame: &Frame, pane: Area, row: u16) -> Vec<u32> {
    cells_of(frame, Area::new(pane.col, pane.row + row, pane.cols, 1))
}

/// The pixels of the cell at (`col`, `row`) of a pane in `pane`.
fn cell_of(frame: &Frame, pane: Area, col: u16, row: u16) -> Vec<u32> {
    cells_of(frame, Area::new(pane.col + col, pane.row + row, 1, 1))
}

/// The pixels below the strip that are in none of `areas`: the cells between
/// them and the space around the grid.
fn around(frame: &Frame, areas: &[Area]) -> Vec<u32> {
    let rects: Vec<Rect> = areas.iter().map(|&area| frame.layout.cells(area)).collect();
    let within = |rect: &Rect, x: u32, y: u32| {
        let (x, y) = (i64::from(x), i64::from(y));
        let (left, top) = (i64::from(rect.left), i64::from(rect.top));
        (left..left + i64::from(rect.width)).contains(&x)
            && (top..top + i64::from(rect.height)).contains(&y)
    };
    let mut pixels = Vec::new();
    for y in frame.layout.strip_height()..frame.height {
        for x in 0..frame.width {
            if !rects.iter().any(|rect| within(rect, x, y)) {
                pixels.push(frame.pixels[(y * frame.width + x) as usize]);
            }
        }
    }
    pixels
}

fn areas(tiles: &[Tile]) -> Vec<Area> {
    tiles.iter().map(|tile| tile.area).collect()
}

/// Which rows of each pane have been painted since everything was marked.
/// Fails if a row was painted in part, or anything outside the panes at
/// all.
fn repainted(frame: &Frame, tiles: &[Tile]) -> Vec<Vec<u16>> {
    assert!(all(&strip(frame), MARK), "the strip was painted");
    let outside = around(frame, &areas(tiles));
    assert!(
        all(&outside, MARK),
        "something outside the panes was painted"
    );
    let rows = |tile: &Tile| -> Vec<u16> {
        let is_repainted = |&row: &u16| {
            let pixels = row_of(frame, tile.area, row);
            assert!(
                all(&pixels, MARK) || none(&pixels, MARK),
                "row {row} of {:?} was painted in part",
                tile.id
            );
            none(&pixels, MARK)
        };
        (0..tile.area.rows).filter(is_repainted).collect()
    };
    tiles.iter().map(rows).collect()
}

/// The pixels of the cells of a new picture that has `tile` to itself: its
/// terminal with its overlay, with the keyboard in it or not as it is. The
/// picture is as large as the pane's area.
fn alone_cells(tile: &mut Tile) -> Vec<u32> {
    let size = tile.area.size();
    let (mut frame, _) = frame_of(size).unwrap();
    let view = PaneView {
        id: tile.id,
        area: Area::of(size),
        overlay: &tile.overlay,
        focused: tile.focused,
    };
    frame.draw([(view, &mut tile.terminal)]);
    cells_of(&frame, Area::of(size))
}

/// How many pixels of `pixels` are `color`.
fn count(pixels: &[u32], color: u32) -> usize {
    pixels.iter().filter(|&&pixel| pixel == color).count()
}

/// Whether `pixels`, those of one cell, show the outline of a cursor around
/// a blank: the colour of the cursor along its edges and nowhere else.
fn is_outline(frame: &Frame, pixels: &[u32]) -> bool {
    let (width, height) = frame.renderer.cell_size();
    let edge = 2 * width + 2 * (height - 2);
    count(pixels, cursor_color()) == edge as usize
        && count(pixels, background()) == (width * height - edge) as usize
        && pixels[0] == cursor_color()
        && pixels[pixels.len() - 1] == cursor_color()
}

#[test]
fn each_pane_shows_its_terminal_in_its_own_area_and_nowhere_else() {
    let Some((mut frame, _)) = frame_of(GRID) else {
        return;
    };
    let mut tiles = quarters();
    let texts = ["one", "\r\ntwo", "three\r\n3", "\r\n\r\n\r\nfour"];
    for (tile, text) in tiles.iter_mut().zip(texts) {
        tile.print(text);
    }
    draw_tiles(&mut frame, &mut tiles);

    for tile in &mut tiles {
        let shown = cells_of(&frame, tile.area);
        assert!(!all(&shown, background()), "{:?} is blank", tile.id);
        // As the same terminal looks when it has a picture to itself.
        assert!(shown == alone_cells(tile), "{:?}", tile.id);
    }
    // The cells between the panes and the space around the grid are plain.
    assert!(all(&around(&frame, &QUARTERS), background()));

    // Rows are counted from the top of each pane, not of the grid.
    assert!(!all(&row_of(&frame, QUARTERS[0], 0), background()));
    assert!(all(&row_of(&frame, QUARTERS[0], 1), background()));
    assert!(all(&row_of(&frame, QUARTERS[3], 2), background()));
    assert!(!all(&row_of(&frame, QUARTERS[3], 3), background()));
}

#[test]
fn a_terminal_is_cut_off_at_its_area_and_one_smaller_leaves_the_rest_blank() {
    let Some((mut frame, _)) = frame_of(GRID) else {
        return;
    };
    let [mut large, mut small, ..] = quarters();
    // Three times the size of its area, full of text. An inverse cell would
    // show beyond the area even where a glyph has no ink.
    large.terminal = Terminal::new(Size::new(60, 12));
    large.fill();
    large.print("\x1b[?25l\x1b[1;1Hlarge");
    // Half the size of its area each way, as full.
    small.terminal = Terminal::new(Size::new(10, 2));
    small.fill();
    small.print("\x1b[?25l\x1b[1;1Hsmall");
    let (large_area, small_area) = (large.area, small.area);
    let mut tiles = [large, small];
    let rest_of_small = [Area::new(31, 0, 10, 4), Area::new(21, 2, 20, 2)];
    let light = pixel(Theme::default().foreground);

    for round in 0..2 {
        draw_tiles(&mut frame, &mut tiles);
        assert!(all(
            &around(&frame, &[large_area, small_area]),
            background()
        ));
        // The large one fills its area to the last cell, and is there what
        // a picture of that size shows of it.
        assert!(all(&cell_of(&frame, large_area, 19, 3), light), "{round}");
        assert!(cells_of(&frame, large_area) == alone_cells(&mut tiles[0]));
        // The small one ends where its terminal does.
        assert!(all(&cell_of(&frame, small_area, 9, 1), light), "{round}");
        for rest in rest_of_small {
            assert!(all(&cells_of(&frame, rest), background()), "{round}");
        }
        // The same when only the changed rows are repainted.
        for tile in &mut tiles {
            tile.print("\x1b[1;1H\x1b[7mchanged\x1b[0m");
        }
    }

    // A terminal that shrinks takes what it showed beyond its new size with
    // it, and the pane next to it is left alone.
    draw_tiles(&mut frame, &mut tiles);
    mark_everything(&mut frame);
    tiles[1].terminal.resize(Size::new(5, 1));
    draw_tiles(&mut frame, &mut tiles);
    assert!(none(&cells_of(&frame, small_area), MARK));
    assert!(!all(&cell_of(&frame, small_area, 4, 0), background()));
    for rest in [Area::new(26, 0, 15, 4), Area::new(21, 1, 20, 3)] {
        assert!(all(&cells_of(&frame, rest), background()));
    }
    assert!(all(&cells_of(&frame, large_area), MARK));
    assert!(all(&around(&frame, &[large_area, small_area]), MARK));
}

#[test]
fn output_in_one_pane_repaints_its_rows_and_nothing_of_the_others() {
    let Some((mut frame, _)) = frame_of(GRID) else {
        return;
    };
    let mut tiles = quarters();
    for tile in &mut tiles {
        tile.print("some\r\ntext");
    }
    draw_tiles(&mut frame, &mut tiles);

    mark_everything(&mut frame);
    tiles[2].print("\x1b[3;1Hx");
    draw_tiles(&mut frame, &mut tiles);
    assert_eq!(repainted(&frame, &tiles), [NONE, NONE, vec![2], NONE]);
    assert!(!all(&row_of(&frame, QUARTERS[2], 2), background()));

    // Two panes at once, each its own rows.
    mark_everything(&mut frame);
    tiles[0].print("\x1b[4;1Hy");
    tiles[3].print("\x1b[1;1Hz\x1b[2;1Hz");
    draw_tiles(&mut frame, &mut tiles);
    assert_eq!(repainted(&frame, &tiles), [vec![3], NONE, NONE, vec![0, 1]]);
}

#[test]
fn a_draw_where_nothing_changed_paints_nothing() {
    let Some((mut frame, _)) = frame_of(GRID) else {
        return;
    };
    let mut tiles = quarters();
    // Cursors to be seen in two of them, and overlays over two.
    tiles[0].print("\x1b[?25htext");
    tiles[1].print("\x1b[?25h\r\nmore");
    tiles[1].overlay = full_overlay();
    tiles[2].overlay = cursor_at(3, 1);
    draw_tiles(&mut frame, &mut tiles);

    mark_everything(&mut frame);
    assert!(!tiles_are_stale(&frame, &tiles));
    draw_tiles(&mut frame, &mut tiles);
    draw_tiles(&mut frame, &mut tiles);
    assert!(all(&frame.pixels, MARK));
}

#[test]
fn an_overlay_is_shown_over_its_own_pane_from_that_panes_corner() {
    let Some((mut frame, _)) = frame_of(GRID) else {
        return;
    };
    let found = highlight_color(&mut frame, Match);
    let mut tiles = quarters();
    for tile in &mut tiles {
        tile.print("\x1b[?25hab\r\ncd");
    }
    // A cursor and runs that reach past the pane to the right and below.
    tiles[0].overlay = Overlay {
        highlights: vec![run(2, 4..=u16::MAX, Match), run(7, 0..=9, Match)],
        ..cursor_at(3, 1)
    };
    // A run and a prompt, in a pane without the keyboard.
    tiles[3].overlay = Overlay {
        highlights: vec![run(0, 0..=1, Match)],
        ..prompt("/ab")
    };
    draw_tiles(&mut frame, &mut tiles);

    let [first, .., last] = QUARTERS;
    assert!(all(&cell_of(&frame, first, 3, 1), cursor_color()));
    assert!(all(&cell_of(&frame, first, 3, 2), background()));
    assert!(all(&cell_of(&frame, first, 4, 2), found));
    assert!(all(&cell_of(&frame, first, 19, 2), found));
    // The prompt has the bottom row of its pane: its text, then its cursor.
    assert!(!all(&cell_of(&frame, last, 0, 3), background()));
    assert!(is_outline(&frame, &cell_of(&frame, last, 3, 3)));
    assert!(cell_of(&frame, last, 0, 0).contains(&found));

    // Each pane is as it would be alone, the two without an overlay too:
    // nothing of a run shows in the pane beside it or the one below.
    for tile in &mut tiles {
        assert!(
            cells_of(&frame, tile.area) == alone_cells(tile),
            "{:?}",
            tile.id
        );
    }
    assert!(all(&around(&frame, &QUARTERS), background()));

    // An overlay that changes repaints its rows in its pane and no other.
    mark_everything(&mut frame);
    tiles[0].overlay = cursor_at(3, 0);
    tiles[3].overlay = prompt("/abc");
    draw_tiles(&mut frame, &mut tiles);
    assert_eq!(
        repainted(&frame, &tiles),
        [vec![0, 1, 2], NONE, NONE, vec![0, 3]]
    );
}

#[test]
fn the_pane_with_the_keyboard_has_a_cursor_and_the_others_an_outline_of_one() {
    let Some((mut frame, _)) = frame_of(GRID) else {
        return;
    };
    let mut tiles = quarters();
    // The shell's cursor in the first two, as a bar in the second; the
    // overlay's in the third; a prompt's in the fourth.
    tiles[0].print("\x1b[?25h\x1b[2;3H");
    tiles[1].print("\x1b[?25h\x1b[6 q\x1b[3;5H");
    tiles[2].overlay = cursor_at(7, 0);
    tiles[3].overlay = prompt("/");
    let cursors = [(2, 1), (4, 2), (7, 0), (1, 3)];

    for focus in 0..4 {
        for (index, tile) in tiles.iter_mut().enumerate() {
            tile.focused = index == focus;
        }
        draw_tiles(&mut frame, &mut tiles);
        for (index, (col, row)) in cursors.into_iter().enumerate() {
            let cell = cell_of(&frame, QUARTERS[index], col, row);
            if index != focus {
                assert!(is_outline(&frame, &cell), "pane {index}, focus {focus}");
            } else if index == 1 {
                // A bar: a line down the left of the cell, as the shell asked.
                let bar = count(&cell, cursor_color());
                assert!(bar > 0 && bar < cell.len() / 2, "the bar is {bar}");
                assert_eq!(count(&cell, background()) + bar, cell.len());
            } else {
                assert!(all(&cell, cursor_color()), "pane {index}");
            }
        }
        // And each pane is as it would be alone, with the keyboard or not.
        for tile in &mut tiles {
            assert!(cells_of(&frame, tile.area) == alone_cells(tile));
        }
    }
}

#[test]
fn a_change_of_focus_repaints_the_rows_of_the_two_cursors_and_no_other() {
    let Some((mut frame, _)) = frame_of(GRID) else {
        return;
    };
    let mut tiles = quarters();
    for tile in &mut tiles {
        tile.print("text\r\non\r\nevery\r\nrow");
    }
    // Cursors on the second row of the first pane, the third of the second
    // and the first of the fourth. The third pane has none to be seen.
    tiles[0].print("\x1b[?25h\x1b[2;1H");
    tiles[1].print("\x1b[?25h\x1b[3;5H");
    tiles[3].print("\x1b[?25h\x1b[1;1H");
    draw_tiles(&mut frame, &mut tiles);

    /// Moves the keyboard to pane `pane` and says which rows that repaints.
    fn focus(frame: &mut Frame, tiles: &mut [Tile; 4], pane: usize) -> Vec<Vec<u16>> {
        for (index, tile) in tiles.iter_mut().enumerate() {
            tile.focused = index == pane;
        }
        mark_everything(frame);
        assert!(tiles_are_stale(frame, tiles));
        draw_tiles(frame, tiles);
        assert!(!tiles_are_stale(frame, tiles));
        repainted(frame, tiles)
    }
    let moved = focus(&mut frame, &mut tiles, 1);
    assert_eq!(moved, [vec![1], vec![2], NONE, NONE]);
    let moved = focus(&mut frame, &mut tiles, 3);
    assert_eq!(moved, [NONE, vec![2], NONE, vec![0]]);
    // A pane without a cursor has nothing to show for the keyboard.
    let moved = focus(&mut frame, &mut tiles, 2);
    assert_eq!(moved, [NONE, NONE, NONE, vec![0]]);
    let moved = focus(&mut frame, &mut tiles, 0);
    assert_eq!(moved, [vec![1], NONE, NONE, NONE]);

    // The prompt's cursor is on the bottom row of its pane.
    tiles[2].overlay = prompt("/");
    draw_tiles(&mut frame, &mut tiles);
    let moved = focus(&mut frame, &mut tiles, 2);
    assert_eq!(moved, [vec![1], NONE, vec![3], NONE]);
}

#[test]
fn a_split_paints_the_panes_it_changes_and_leaves_the_others() {
    let Some((mut frame, _)) = frame_of(GRID) else {
        return;
    };
    let mut tiles = vec![Tile::new(1, LEFT), Tile::new(2, RIGHT)];
    tiles.iter_mut().for_each(Tile::fill);
    draw_tiles(&mut frame, &mut tiles);
    let light = pixel(Theme::default().foreground);
    assert!(all(&cells_of(&frame, RIGHT), light));

    // The right pane is split: it keeps the upper half, and a new pane has
    // the lower.
    let [_, upper, _, lower] = QUARTERS;
    mark_everything(&mut frame);
    tiles[1].move_to(upper);
    tiles[1].fill();
    tiles.push(Tile::new(3, lower));
    tiles[2].print("new");
    assert!(tiles_are_stale(&frame, &tiles));
    draw_tiles(&mut frame, &mut tiles);
    assert!(all(&cells_of(&frame, LEFT), MARK));
    assert!(all(&cells_of(&frame, upper), light));
    let new = cells_of(&frame, lower);
    assert!(none(&new, MARK) && new.contains(&background()));
    // The row between them was the right pane's, and is plain now.
    assert!(all(
        &cells_of(&frame, Area::new(21, 4, 20, 1)),
        background()
    ));
    assert!(all(&margins(&frame), MARK));
    assert!(all(&strip(&frame), MARK));
    assert!(!tiles_are_stale(&frame, &tiles));

    // The new pane is closed again, and the right one takes its place.
    mark_everything(&mut frame);
    tiles.pop();
    tiles[1].move_to(RIGHT);
    tiles[1].fill();
    draw_tiles(&mut frame, &mut tiles);
    assert!(all(&cells_of(&frame, LEFT), MARK));
    assert!(all(&cells_of(&frame, RIGHT), light));
    assert!(all(&margins(&frame), MARK));
}

#[test]
fn what_a_pane_that_is_gone_leaves_uncovered_becomes_background() {
    let Some((mut frame, _)) = frame_of(GRID) else {
        return;
    };
    let mut tiles = quarters().map(|mut tile| {
        tile.fill();
        tile
    });
    draw_tiles(&mut frame, &mut tiles);

    // The second and the third are closed and nothing takes their place.
    mark_everything(&mut frame);
    let [first, _, _, last] = tiles;
    let mut tiles = [first, last];
    assert!(tiles_are_stale(&frame, &tiles));
    draw_tiles(&mut frame, &mut tiles);
    for kept in [QUARTERS[0], QUARTERS[3]] {
        assert!(all(&cells_of(&frame, kept), MARK));
    }
    for gone in [QUARTERS[1], QUARTERS[2]] {
        assert!(all(&cells_of(&frame, gone), background()));
    }
    assert!(all(&margins(&frame), MARK));
    assert!(all(&strip(&frame), MARK));

    // The first grows over all of the grid, the fourth pane's part too.
    mark_everything(&mut frame);
    let [mut first, _] = tiles;
    first.move_to(Area::of(GRID));
    first.fill();
    let mut tiles = [first];
    draw_tiles(&mut frame, &mut tiles);
    let light = pixel(Theme::default().foreground);
    assert!(all(&cells_of(&frame, Area::of(GRID)), light));
    assert!(all(&margins(&frame), MARK));

    // And with no pane at all, the grid is blank.
    frame.draw([]);
    assert!(all(&cells_of(&frame, Area::of(GRID)), background()));
    assert!(all(&margins(&frame), MARK));
    assert!(frame.is_stale([tiles[0].view()]));
    assert!(!frame.is_stale([]));
}

#[test]
fn panes_that_take_the_place_of_others_are_painted_whole_and_those_are_forgotten() {
    let Some((mut frame, _)) = frame_of(GRID) else {
        return;
    };
    let tab = |first: u32, text: &str| {
        let mut tiles = [Tile::new(first, LEFT), Tile::new(first + 1, RIGHT)];
        tiles.iter_mut().for_each(|tile| tile.print(text));
        tiles
    };
    let (mut one, mut other) = (tab(1, "one"), tab(7, "another"));
    one[1].print(" and its second pane");
    draw_tiles(&mut frame, &mut one);
    let first_tab = cells_of(&frame, Area::of(GRID));
    /// Fails unless both halves were painted whole and nothing around the
    /// grid was.
    fn both_were_painted(frame: &Frame) {
        for half in [LEFT, RIGHT] {
            assert!(none(&cells_of(frame, half), MARK));
        }
        assert!(all(&margins(frame), MARK));
        assert!(all(&strip(frame), MARK));
    }

    // Another tab: other panes in the same places.
    mark_everything(&mut frame);
    assert!(tiles_are_stale(&frame, &other));
    draw_tiles(&mut frame, &mut other);
    both_were_painted(&frame);
    assert!(cells_of(&frame, LEFT) == alone_cells(&mut other[0]));
    assert!(cells_of(&frame, RIGHT) == alone_cells(&mut other[1]));

    // And back. The first tab's panes are painted whole again: what the
    // pixels had of them was forgotten when they were left out of a draw.
    mark_everything(&mut frame);
    assert!(tiles_are_stale(&frame, &one));
    draw_tiles(&mut frame, &mut one);
    both_were_painted(&frame);
    assert!(cells_of(&frame, Area::of(GRID)) == first_tab);

    // Two panes that change places.
    mark_everything(&mut frame);
    one[0].area = RIGHT;
    one[1].area = LEFT;
    draw_tiles(&mut frame, &mut one);
    both_were_painted(&frame);
    assert!(cells_of(&frame, LEFT) == alone_cells(&mut one[1]));
    assert!(cells_of(&frame, RIGHT) == alone_cells(&mut one[0]));
    assert!(cells_of(&frame, LEFT) != cells_of(&frame, RIGHT));

    // However many panes come and go, only those shown are remembered.
    for id in 100..400 {
        let mut tiles = tab(id * 2, "text");
        draw_tiles(&mut frame, &mut tiles);
        assert_eq!(frame.panes.len(), 2);
    }
}

#[test]
fn the_order_the_panes_are_given_in_does_not_matter() {
    let Some((mut frame, _)) = frame_of(GRID) else {
        return;
    };
    let mut tiles = quarters();
    for (tile, text) in tiles.iter_mut().zip(["a", "b", "c", "d"]) {
        tile.print(&format!("\x1b[?25h{text}"));
    }
    draw_tiles(&mut frame, &mut tiles);
    let before = frame.pixels.clone();

    mark_everything(&mut frame);
    for _ in 0..4 {
        tiles.rotate_left(1);
        tiles.swap(0, 2);
        assert!(!tiles_are_stale(&frame, &tiles));
        draw_tiles(&mut frame, &mut tiles);
        assert!(all(&frame.pixels, MARK));
    }
    // And a pane's output is still painted where the pane is.
    let third = tiles.iter_mut().find(|tile| tile.id == PaneId(3)).unwrap();
    third.print("\x1b[4;1Hlast");
    draw_tiles(&mut frame, &mut tiles);
    tiles.sort_by_key(|tile| tile.id.0);
    assert_eq!(repainted(&frame, &tiles), [NONE, NONE, vec![0, 3], NONE]);

    // A new picture given them in another order is the same picture.
    let (mut again, _) = frame_of(GRID).unwrap();
    let mut tiles = quarters();
    for (tile, text) in tiles.iter_mut().zip(["a", "b", "c", "d"]) {
        tile.print(&format!("\x1b[?25h{text}"));
    }
    tiles.reverse();
    draw_tiles(&mut again, &mut tiles);
    assert!(again.pixels == before);
}

#[test]
fn a_draw_is_due_when_a_pane_is_not_as_it_was_drawn() {
    let Some((mut frame, _)) = frame_of(GRID) else {
        return;
    };
    let mut tiles = Vec::from(quarters());
    assert!(tiles_are_stale(&frame, &tiles), "a new frame shows nothing");
    draw_tiles(&mut frame, &mut tiles);
    assert!(!tiles_are_stale(&frame, &tiles));

    // What a terminal has changed is not the frame's to know of.
    tiles[1].print("output");
    assert!(!tiles_are_stale(&frame, &tiles));

    let changes: [fn(&mut Vec<Tile>); 8] = [
        |tiles| tiles[2].overlay = cursor_at(1, 1),
        |tiles| tiles[2].overlay = prompt("/"),
        |tiles| tiles[3].overlay = highlights([run(0, 0..=3, Match)]),
        |tiles| tiles[1].focused = true,
        |tiles| tiles[0].focused = false,
        |tiles| tiles[3].area = Area::new(21, 5, 20, 3),
        |tiles| tiles[3].id = PaneId(9),
        |tiles| tiles.push(Tile::new(5, Area::new(21, 8, 20, 1))),
    ];
    for (index, change) in changes.iter().enumerate() {
        change(&mut tiles);
        assert!(tiles_are_stale(&frame, &tiles), "change {index}");
        draw_tiles(&mut frame, &mut tiles);
        assert!(!tiles_are_stale(&frame, &tiles), "change {index}, drawn");
    }
    // One pane fewer, whichever it is.
    for gone in [4, 0, 1] {
        tiles.remove(gone);
        assert!(tiles_are_stale(&frame, &tiles), "without pane {gone}");
        draw_tiles(&mut frame, &mut tiles);
        assert!(!tiles_are_stale(&frame, &tiles));
    }

    // And everything is when the picture itself has changed.
    frame.resize(frame.width + 1, frame.height);
    assert!(tiles_are_stale(&frame, &tiles));
    mark_everything(&mut frame);
    draw_tiles(&mut frame, &mut tiles);
    assert!(none(&frame.pixels, MARK));
}

#[test]
fn a_pane_stays_out_of_the_space_around_the_grid_wherever_its_area_is() {
    let Some((mut frame, _)) = frame_of(GRID) else {
        return;
    };
    let places = [
        // Half on the grid, across its lower right corner.
        Area::new(30, 6, 30, 10),
        // Right of it, below it, far from it, and of no size.
        Area::new(41, 0, 5, 5),
        Area::new(0, 9, 5, 5),
        Area::new(u16::MAX, u16::MAX, u16::MAX, u16::MAX),
        Area::new(5, 5, 0, 0),
        Area::new(0, 0, u16::MAX, 0),
    ];
    // Each with a terminal of 30 by 10 cells, whatever its area.
    let tile = |(id, area)| {
        let mut tile = Tile::new(id, Area::new(0, 0, 30, 10));
        tile.area = area;
        tile.fill();
        tile.print("\x1b[?25h");
        tile.overlay = full_overlay();
        tile
    };
    let mut tiles: Vec<Tile> = (0..).zip(places).map(tile).collect();
    let light = pixel(Theme::default().foreground);
    for round in 0..3 {
        draw_tiles(&mut frame, &mut tiles);
        assert!(!tiles_are_stale(&frame, &tiles));
        assert!(all(&margins(&frame), background()), "round {round}");
        // Of the first, the cells that are on the grid; of the others, none.
        assert!(all(&cell_of(&frame, places[0], 10, 1), light));
        assert!(all(&cells_of(&frame, Area::new(0, 0, 30, 9)), background()));
        assert!(all(
            &cells_of(&frame, Area::new(30, 0, 11, 6)),
            background()
        ));
        for tile in &mut tiles {
            tile.fill();
            tile.focused = round == 1;
        }
    }
}

#[test]
fn panes_that_make_no_sense_together_are_survived() {
    let Some((mut frame, _)) = frame_of(GRID) else {
        return;
    };
    // The same name twice, and areas that overlap.
    let mut tiles = [
        Tile::new(1, LEFT),
        Tile::new(1, RIGHT),
        Tile::new(2, Area::new(10, 2, 20, 5)),
        Tile::new(2, Area::new(10, 2, 20, 5)),
    ];
    for round in 0..3 {
        for tile in &mut tiles {
            tile.print(&format!("round {round}\r\n"));
        }
        draw_tiles(&mut frame, &mut tiles);
        assert!(all(&margins(&frame), background()));
        assert!(frame.panes.len() <= 4);
    }
}
