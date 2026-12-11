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

/// The cells left between them: the column between the halves, and of the
/// row between the quarters the part in each half.
const DOWN: Area = Area::new(20, 0, 1, 9);
const ACROSS: [Area; 2] = [Area::new(0, 4, 20, 1), Area::new(21, 4, 20, 1)];
const CROSS: [Area; 3] = [DOWN, ACROSS[0], ACROSS[1]];

/// No rows: what a pane that was not painted has to show for it.
const NONE: Vec<u16> = Vec::new();

/// A pane to draw: its terminal, and how the picture should show it.
struct Tile {
    id: PaneId,
    area: Area,
    terminal: Terminal,
    overlay: Overlay,
    focused: bool,
    broadcast: bool,
    zoomed: bool,
    theme: Option<Theme>,
    look: CursorLook,
    flash: bool,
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
            broadcast: false,
            zoomed: false,
            theme: None,
            look: CursorLook::default(),
            flash: false,
        }
    }

    fn view(&self) -> PaneView<'_> {
        PaneView {
            id: self.id,
            area: self.area,
            overlay: &self.overlay,
            focused: self.focused,
            broadcast: self.broadcast,
            zoomed: self.zoomed,
            theme: self.theme.as_ref(),
            cursor: self.look,
            flash: self.flash,
        }
    }

    /// What a draw takes of the pane.
    fn picture(&mut self) -> (PaneView<'_>, &mut Terminal) {
        let view = PaneView {
            id: self.id,
            area: self.area,
            overlay: &self.overlay,
            focused: self.focused,
            broadcast: self.broadcast,
            zoomed: self.zoomed,
            theme: self.theme.as_ref(),
            cursor: self.look,
            flash: self.flash,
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

/// Draws `tiles` with nothing between them.
fn draw_tiles(frame: &mut Screen, tiles: &mut [Tile]) {
    draw_scene(frame, tiles, &[]);
}

fn draw_scene(frame: &mut Screen, tiles: &mut [Tile], separators: &[Area]) {
    frame.draw(tiles.iter_mut().map(Tile::picture), separators);
}

fn tiles_are_stale(frame: &Screen, tiles: &[Tile]) -> bool {
    scene_is_stale(frame, tiles, &[])
}

fn scene_is_stale(frame: &Screen, tiles: &[Tile], separators: &[Area]) -> bool {
    frame.is_stale(tiles.iter().map(Tile::view), separators)
}

/// The pixels of the cells of `cells`, which must be on the grid.
fn cells_of(frame: &Screen, cells: Area) -> Vec<u32> {
    let (col, row) = (u32::from(cells.col), u32::from(cells.row));
    let columns = across(frame, col..col + u32::from(cells.cols));
    let rows = down(frame, row..row + u32::from(cells.rows));
    area(frame, columns, rows)
}

/// The pixels of row `row` of a pane in `pane`.
fn row_of(frame: &Screen, pane: Area, row: u16) -> Vec<u32> {
    cells_of(frame, Area::new(pane.col, pane.row + row, pane.cols, 1))
}

/// The pixels of the cell at (`col`, `row`) of a pane in `pane`.
fn cell_of(frame: &Screen, pane: Area, col: u16, row: u16) -> Vec<u32> {
    cells_of(frame, Area::new(pane.col + col, pane.row + row, 1, 1))
}

/// The pixels below the strip that are in none of `areas`: the cells between
/// them and the space around the grid.
fn around(frame: &Screen, areas: &[Area]) -> Vec<u32> {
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
fn repainted(frame: &Screen, tiles: &[Tile]) -> Vec<Vec<u16>> {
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
        broadcast: tile.broadcast,
        zoomed: tile.zoomed,
        theme: tile.theme.as_ref(),
        cursor: tile.look,
        flash: tile.flash,
    };
    frame.draw([(view, &mut tile.terminal)], &[]);
    cells_of(&frame, Area::of(size))
}

/// How many pixels of `pixels` are `color`.
fn count(pixels: &[u32], color: u32) -> usize {
    pixels.iter().filter(|&&pixel| pixel == color).count()
}

/// Whether `pixels`, those of one cell, show the outline of a cursor around
/// a blank: the colour of the cursor along its edges and nowhere else.
fn is_outline(frame: &Screen, pixels: &[u32]) -> bool {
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
fn a_draw_says_it_painted_the_rows_of_each_pane_that_changed_and_no_more() {
    let Some((mut frame, _)) = frame_of(GRID) else {
        return;
    };
    let mut tiles = quarters();
    for tile in &mut tiles {
        tile.print("some\r\ntext");
    }
    draw_scene(&mut frame, &mut tiles, &CROSS);
    assert_eq!(frame.painted, [everything(&frame)]);

    // One row of the second pane and two of the third: the cells of those
    // rows, as wide as their panes.
    tiles[1].print("\x1b[2;1Hx");
    tiles[2].print("\x1b[1;1Hy\x1b[2;1Hz");
    draw_scene(&mut frame, &mut tiles, &CROSS);
    let rows = [Area::new(21, 1, 20, 1), Area::new(0, 5, 20, 2)];
    assert_eq!(frame.painted, rows.map(|rows| frame.layout.cells(rows)));

    draw_scene(&mut frame, &mut tiles, &CROSS);
    assert_eq!(frame.painted, []);

    // A pane that gives up its last row: all of where it is now and the
    // row it left, which join up.
    tiles[3].move_to(Area::new(21, 5, 20, 3));
    draw_scene(&mut frame, &mut tiles, &CROSS);
    assert_eq!(frame.painted, [frame.layout.cells(QUARTERS[3])]);
}

#[test]
fn panes_and_lines_are_all_painted_again_in_pixels_that_have_lost_the_picture() {
    let Some((mut frame, _)) = frame_of(GRID) else {
        return;
    };
    let mut tiles = quarters();
    for (tile, text) in tiles.iter_mut().zip(["a", "b", "c", "d"]) {
        tile.print(&format!("\x1b[?25h{text}\r\nmore"));
    }
    tiles[1].overlay = full_overlay();
    draw_scene(&mut frame, &mut tiles, &CROSS);
    let before = frame.pixels.clone();

    frame.lose();
    assert!(!scene_is_stale(&frame, &tiles, &CROSS));
    draw_scene(&mut frame, &mut tiles, &CROSS);
    assert!(frame.pixels == before);
    assert_eq!(frame.painted, [everything(&frame)]);

    // And what changes afterwards is painted where it was before.
    mark_everything(&mut frame);
    tiles[2].print("\x1b[4;1Hlast");
    draw_scene(&mut frame, &mut tiles, &CROSS);
    assert_eq!(repainted(&frame, &tiles), [NONE, NONE, vec![1, 3], NONE]);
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
    // A notice with more to say than a row of its pane has room for.
    tiles[1].overlay = notice(["one", "a second line that goes on and on"]);
    // A run and a prompt, in a pane without the keyboard.
    tiles[3].overlay = Overlay {
        highlights: vec![run(0, 0..=1, Match)],
        ..prompt("/ab")
    };
    draw_tiles(&mut frame, &mut tiles);

    let [first, second, _, last] = QUARTERS;
    assert!(all(&cell_of(&frame, first, 3, 1), cursor_color()));
    assert!(all(&cell_of(&frame, first, 3, 2), background()));
    assert!(all(&cell_of(&frame, first, 4, 2), found));
    assert!(all(&cell_of(&frame, first, 19, 2), found));
    // The notice has the bottom rows of its pane, from edge to edge: the
    // cell before its text and the one after are all the colour of text.
    let light = pixel(Theme::default().foreground);
    assert!(all(&cell_of(&frame, second, 0, 2), light));
    assert!(all(&cell_of(&frame, second, 19, 2), light));
    assert!(all(&cell_of(&frame, second, 0, 3), light));
    assert!(!all(&cell_of(&frame, second, 19, 3), light));
    assert!(!all(&row_of(&frame, second, 1), light));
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
    tiles[1].overlay = Overlay::default();
    tiles[3].overlay = prompt("/abc");
    draw_tiles(&mut frame, &mut tiles);
    assert_eq!(
        repainted(&frame, &tiles),
        [vec![0, 1, 2], vec![2, 3], NONE, vec![0, 3]]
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
    fn focus(frame: &mut Screen, tiles: &mut [Tile; 4], pane: usize) -> Vec<Vec<u16>> {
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
    frame.draw([], &[]);
    assert!(all(&cells_of(&frame, Area::of(GRID)), background()));
    assert!(all(&margins(&frame), MARK));
    assert!(tiles_are_stale(&frame, &tiles));
    assert!(!tiles_are_stale(&frame, &[]));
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
    fn both_were_painted(frame: &Screen) {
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

/// What the place in the middle of the cell at (`col`, `row`) of the grid
/// is for.
fn target_in(frame: &Screen, col: u16, row: u16) -> Option<Target> {
    let cell = frame.layout.cells(Area::new(col, row, 1, 1));
    let x = f64::from(cell.left) + f64::from(cell.width) / 2.0;
    let y = f64::from(cell.top) + f64::from(cell.height) / 2.0;
    frame.target_at(x, y)
}

#[test]
fn a_place_is_the_panes_that_the_last_draw_put_there() {
    let Some((mut frame, _)) = frame_of(GRID) else {
        return;
    };
    let pane = |id: u32| Some(Target::Pane(PaneId(id)));
    // Until something is drawn, no pane is anywhere.
    assert_eq!(target_in(&frame, 0, 0), Some(Target::Between));

    let mut tiles = quarters();
    draw_scene(&mut frame, &mut tiles, &CROSS);
    for tile in &tiles {
        // The corners of each quarter, whichever has the keyboard.
        let (left, top) = (tile.area.col, tile.area.row);
        let (right, bottom) = (left + tile.area.cols - 1, top + tile.area.rows - 1);
        for (col, row) in [(left, top), (right, top), (left, bottom), (right, bottom)] {
            let found = target_in(&frame, col, row);
            assert_eq!(found, Some(Target::Pane(tile.id)), "({col}, {row})");
        }
    }
    // The cells that the lines between them run through are no pane's.
    for (col, row) in [(20, 0), (20, 4), (20, 8), (0, 4), (19, 4), (21, 4), (40, 4)] {
        let found = target_in(&frame, col, row);
        assert_eq!(found, Some(Target::Between), "({col}, {row})");
    }
    // The space around the grid goes with the pane beside it, and the
    // strip is no pane's.
    let below_strip = f64::from(frame.layout.strip_height());
    assert_eq!(frame.target_at(100.0, below_strip), pane(1));
    let last_row = f64::from(frame.layout.row_top(8));
    assert_eq!(frame.target_at(6.0, last_row), pane(3));
    let grip = Some(Target::Strip(Part::Grip));
    assert_eq!(frame.target_at(100.0, below_strip - 1.0), grip);

    // Other panes are asked about, and the picture still shows these.
    let mut halves = [Tile::new(7, LEFT), Tile::new(8, RIGHT)];
    assert!(scene_is_stale(&frame, &halves, &[DOWN]));
    assert_eq!(target_in(&frame, 0, 8), pane(3));
    // Drawn, the places are theirs, and so are the cells that were a
    // line's until then.
    draw_scene(&mut frame, &mut halves, &[DOWN]);
    assert_eq!(target_in(&frame, 0, 8), pane(7));
    assert_eq!(target_in(&frame, 19, 4), pane(7));
    assert_eq!(target_in(&frame, 40, 0), pane(8));
    assert_eq!(target_in(&frame, 20, 4), Some(Target::Between));
    // A pane that is drawn no more is nowhere.
    draw_scene(&mut frame, &mut halves[..1], &[]);
    assert_eq!(target_in(&frame, 0, 8), pane(7));
    assert_eq!(target_in(&frame, 40, 0), Some(Target::Between));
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

fn line_color() -> u32 {
    pixel(Theme::default().separator)
}

fn accent() -> u32 {
    pixel(Theme::default().accent)
}

/// Where the lines of `CROSS` are in a picture of `GRID`: the column of
/// pixels of the one that runs down, and the row of pixels of the two that
/// run across.
fn cross_at(frame: &Screen) -> (u32, u32) {
    let down = frame.layout.line(DOWN, &CROSS);
    let across = frame.layout.line(ACROSS[0], &CROSS);
    (down.left as u32, across.top as u32)
}

/// How many pixels the lines of `CROSS` have between them.
fn cross_pixels(frame: &Screen) -> usize {
    let below_strip = frame.height - frame.layout.strip_height();
    (frame.width + below_strip - 1) as usize
}

#[test]
fn a_separator_is_a_thin_line_through_the_middle_of_its_cells() {
    let Some((mut frame, _)) = frame_of(GRID) else {
        return;
    };
    let below_strip = frame.layout.strip_height()..frame.height;

    // Down the cells between two panes side by side: one pixel wide, with
    // four of the nine its column has on either side of it.
    let mut tiles = [Tile::new(1, LEFT), Tile::new(2, RIGHT)];
    draw_scene(&mut frame, &mut tiles, &[DOWN]);
    let left = frame.layout.col_left(20) as u32;
    let line = area(&frame, left + 4..left + 5, below_strip.clone());
    assert!(all(&line, line_color()));
    // It runs from the strip to the bottom of the picture, through the
    // space around the grid, and is all there is between the panes.
    let outside = around(&frame, &[LEFT, RIGHT]);
    assert_eq!(count(&outside, line_color()), line.len());
    assert_eq!(count(&outside, background()), outside.len() - line.len());
    assert!(none(&strip(&frame), line_color()));
    for pane in [LEFT, RIGHT] {
        assert!(all(&cells_of(&frame, pane), background()));
    }

    // Along the cells between two panes one above the other: one pixel
    // tall, with nine of the nineteen its row has on either side of it.
    let (upper, lower) = (Area::new(0, 0, 41, 4), Area::new(0, 5, 41, 4));
    let mut tiles = [Tile::new(3, upper), Tile::new(4, lower)];
    draw_scene(&mut frame, &mut tiles, &[Area::new(0, 4, 41, 1)]);
    let top = frame.layout.row_top(4) as u32;
    let line = area(&frame, 0..frame.width, top + 9..top + 10);
    assert!(all(&line, line_color()));
    let outside = around(&frame, &[upper, lower]);
    assert_eq!(count(&outside, line_color()), line.len());
    assert_eq!(count(&outside, background()), outside.len() - line.len());
}

#[test]
fn lines_that_meet_are_joined() {
    let Some((mut frame, _)) = frame_of(GRID) else {
        return;
    };
    let below_strip = frame.layout.strip_height()..frame.height;
    let mut tiles = quarters();
    tiles[0].focused = false;
    draw_scene(&mut frame, &mut tiles, &CROSS);

    // A cross without a gap in it, from edge to edge both ways.
    let (x, y) = cross_at(&frame);
    assert_eq!((x, y), (15 + 20 * 9 + 4, 53 + 4 * 19 + 9));
    assert!(all(&area(&frame, 0..frame.width, y..y + 1), line_color()));
    assert!(all(&area(&frame, x..x + 1, below_strip), line_color()));
    let outside = around(&frame, &QUARTERS);
    let lines = cross_pixels(&frame);
    assert_eq!(count(&outside, line_color()), lines);
    assert_eq!(count(&outside, background()), outside.len() - lines);

    // A line that ends at another one reaches it and goes no further.
    let [_, upper, _, lower] = QUARTERS;
    let mut tiles = vec![Tile::new(1, LEFT), Tile::new(2, upper), Tile::new(3, lower)];
    draw_scene(&mut frame, &mut tiles, &[DOWN, ACROSS[1]]);
    assert!(all(&area(&frame, x..frame.width, y..y + 1), line_color()));
    assert!(all(&cells_of(&frame, LEFT), background()));

    // One that ends at a pane stops where its own cells do.
    tiles[0].move_to(Area::new(0, 0, 21, 9));
    draw_scene(&mut frame, &mut tiles, &[ACROSS[1]]);
    let own = frame.layout.col_left(21) as u32;
    assert!(all(&area(&frame, own..frame.width, y..y + 1), line_color()));
    assert!(all(&area(&frame, 0..own, y..y + 1), background()));
}

#[test]
fn the_lines_along_the_pane_with_the_keyboard_are_in_the_accent() {
    let Some((mut frame, _)) = frame_of(GRID) else {
        return;
    };
    let (top, bottom) = (frame.layout.strip_height(), frame.height);
    let mut tiles = quarters();
    draw_scene(&mut frame, &mut tiles, &CROSS);
    let (x, y) = cross_at(&frame);
    let across = |frame: &Screen, columns: Range<u32>| area(frame, columns, y..y + 1);
    let down = |frame: &Screen, rows: Range<u32>| area(frame, x..x + 1, rows);

    // The first pane is the upper left one: the lines to its right and
    // below it, as far as where they cross, and no other part of them.
    assert!(all(&across(&frame, 0..x + 1), accent()));
    assert!(all(&down(&frame, top..y + 1), accent()));
    assert!(all(&across(&frame, x + 1..frame.width), line_color()));
    assert!(all(&down(&frame, y + 1..bottom), line_color()));
    let outside = around(&frame, &QUARTERS);
    let marked = ((x + 1) + (y + 1 - top) - 1) as usize;
    assert_eq!(count(&outside, accent()), marked);
    assert_eq!(count(&outside, line_color()), cross_pixels(&frame) - marked);

    // The last is the lower right one: the other two arms of the cross.
    tiles[0].focused = false;
    tiles[3].focused = true;
    draw_scene(&mut frame, &mut tiles, &CROSS);
    assert!(all(&across(&frame, x..frame.width), accent()));
    assert!(all(&down(&frame, y..bottom), accent()));
    assert!(all(&across(&frame, 0..x), line_color()));
    assert!(all(&down(&frame, top..y), line_color()));

    // With the keyboard in none of them, no line is set apart.
    tiles[3].focused = false;
    draw_scene(&mut frame, &mut tiles, &CROSS);
    let outside = around(&frame, &QUARTERS);
    assert_eq!(count(&outside, accent()), 0);
    assert_eq!(count(&outside, line_color()), cross_pixels(&frame));

    // The line between two panes runs along both, so it is set apart
    // whichever of them has the keyboard: there the cursor tells them apart.
    for focus in [0, 1] {
        let mut tiles = [Tile::new(5, LEFT), Tile::new(6, RIGHT)];
        tiles[focus].focused = true;
        draw_scene(&mut frame, &mut tiles, &[DOWN]);
        assert!(all(&down(&frame, top..bottom), accent()), "pane {focus}");
    }
}

#[test]
fn what_the_panes_show_leaves_the_lines_alone_and_a_change_of_focus_repaints_them() {
    let Some((mut frame, _)) = frame_of(GRID) else {
        return;
    };
    let mut tiles = quarters();
    for tile in &mut tiles {
        tile.print("some\r\ntext");
    }
    draw_scene(&mut frame, &mut tiles, &CROSS);
    assert!(!scene_is_stale(&frame, &tiles, &CROSS));

    // Output and an overlay: rows of their panes, and nothing between them.
    mark_everything(&mut frame);
    tiles[1].print("\x1b[4;1Hmore");
    tiles[2].overlay = highlights([run(0, 0..=3, Selection)]);
    draw_scene(&mut frame, &mut tiles, &CROSS);
    assert_eq!(repainted(&frame, &tiles), [NONE, vec![3], vec![0], NONE]);

    // Nothing at all when nothing changed.
    mark_everything(&mut frame);
    draw_scene(&mut frame, &mut tiles, &CROSS);
    assert!(all(&frame.pixels, MARK));

    // The keyboard moves to another pane: the lines, to the pixel, and not
    // a cell of a pane that has no cursor to show.
    mark_everything(&mut frame);
    tiles[0].focused = false;
    tiles[3].focused = true;
    assert!(scene_is_stale(&frame, &tiles, &CROSS));
    draw_scene(&mut frame, &mut tiles, &CROSS);
    let outside = around(&frame, &QUARTERS);
    let lines = cross_pixels(&frame);
    assert_eq!(outside.len() - count(&outside, MARK), lines);
    let drawn = count(&outside, line_color()) + count(&outside, accent());
    assert_eq!(drawn, lines);
    for pane in QUARTERS {
        assert!(all(&cells_of(&frame, pane), MARK));
    }
    assert!(all(&strip(&frame), MARK));
}

#[test]
fn lines_that_are_gone_leave_nothing_behind_and_new_ones_are_drawn() {
    let Some((mut frame, _)) = frame_of(GRID) else {
        return;
    };
    let light = pixel(Theme::default().foreground);
    let mut tiles = vec![Tile::new(1, LEFT), Tile::new(2, RIGHT)];
    tiles.iter_mut().for_each(Tile::fill);
    draw_scene(&mut frame, &mut tiles, &[DOWN]);
    let (x, y) = cross_at(&frame);
    let grid_right = frame.layout.col_left(GRID.cols) as u32;
    let grid_bottom = frame.layout.row_top(GRID.rows) as u32;

    // The right pane is split, and a line comes between its two halves,
    // where its own cells were.
    let [_, upper, _, lower] = QUARTERS;
    let split = [DOWN, ACROSS[1]];
    mark_everything(&mut frame);
    tiles[1].move_to(upper);
    tiles[1].fill();
    tiles.push(Tile::new(3, lower));
    assert!(scene_is_stale(&frame, &tiles, &split));
    draw_scene(&mut frame, &mut tiles, &split);
    assert!(!scene_is_stale(&frame, &tiles, &split));
    assert!(all(&area(&frame, x..frame.width, y..y + 1), line_color()));
    let between = cells_of(&frame, ACROSS[1]);
    assert_eq!(count(&between, line_color()), 20 * 9);
    assert_eq!(count(&between, background()), between.len() - 20 * 9);
    assert!(all(&cells_of(&frame, LEFT), MARK));

    // The lower one is closed: the line goes, out of the space right of
    // the grid too, and the pane that takes its cells back is all there.
    mark_everything(&mut frame);
    tiles.pop();
    tiles[1].move_to(RIGHT);
    tiles[1].fill();
    assert!(scene_is_stale(&frame, &tiles, &[DOWN]));
    draw_scene(&mut frame, &mut tiles, &[DOWN]);
    assert!(all(&cells_of(&frame, RIGHT), light));
    let was_line = area(&frame, grid_right..frame.width, y..y + 1);
    assert!(all(&was_line, background()));
    assert!(all(&cells_of(&frame, LEFT), MARK));

    // One pane is left, and of the line that ran down the middle nothing
    // is: not in the space above the grid, nor in that below it.
    mark_everything(&mut frame);
    tiles.pop();
    tiles[0].move_to(Area::of(GRID));
    tiles[0].fill();
    draw_scene(&mut frame, &mut tiles, &[]);
    assert!(all(&cells_of(&frame, Area::of(GRID)), light));
    let top = frame.layout.strip_height();
    let above = area(&frame, x..x + 1, top..frame.layout.row_top(0) as u32);
    let below = area(&frame, x..x + 1, grid_bottom..frame.height);
    assert!(all(&above, background()) && all(&below, background()));
    let around_grid = margins(&frame);
    let painted = around_grid.len() - count(&around_grid, MARK);
    assert_eq!(painted, above.len() + below.len());
    assert!(all(&strip(&frame), MARK));
}

#[test]
fn separators_of_any_shape_and_place_are_survived() {
    let Some((mut frame, _)) = frame_of(GRID) else {
        return;
    };
    let mut tiles = quarters();
    draw_scene(&mut frame, &mut tiles, &CROSS);
    let strip_before = strip(&frame);
    let odd = [
        // Off the grid, in part and whole, and of no size.
        Area::new(30, 4, 30, 1),
        Area::new(41, 0, 1, 9),
        Area::new(0, 9, 41, 1),
        Area::new(u16::MAX, u16::MAX, u16::MAX, u16::MAX),
        Area::new(3, 3, 0, 0),
        // More than a cell thick, a single cell, and the same one twice.
        Area::new(5, 1, 6, 3),
        Area::new(12, 6, 1, 1),
        Area::new(12, 6, 1, 1),
        Area::new(0, 0, u16::MAX, u16::MAX),
    ];
    for focus in 0..4 {
        for (index, tile) in tiles.iter_mut().enumerate() {
            tile.focused = index == focus;
        }
        draw_scene(&mut frame, &mut tiles, &odd);
        assert!(!scene_is_stale(&frame, &tiles, &odd));
        assert!(strip(&frame) == strip_before);
        draw_scene(&mut frame, &mut tiles, &odd[focus..]);
        draw_scene(&mut frame, &mut tiles, &CROSS);
        assert!(strip(&frame) == strip_before);
    }
    // And the picture is whole again afterwards.
    let (mut again, _) = frame_of(GRID).unwrap();
    draw_scene(&mut again, &mut tiles, &CROSS);
    assert!(frame.pixels == again.pixels);
}

#[test]
fn two_three_and_four_panes_either_way_are_each_as_alone_with_lines_between() {
    let Some((mut frame, _)) = frame_of(GRID) else {
        return;
    };
    let (upper, lower) = (Area::new(0, 0, 41, 4), Area::new(0, 5, 41, 4));
    let across = Area::new(0, 4, 41, 1);
    let [_, upper_right, lower_left, lower_right] = QUARTERS;
    let arrangements: [(&[Area], &[Area]); 5] = [
        // Two side by side, and two one above the other.
        (&[LEFT, RIGHT], &[DOWN]),
        (&[upper, lower], &[across]),
        // Three: one beside two, and one above two.
        (&[LEFT, upper_right, lower_right], &[DOWN, ACROSS[1]]),
        (
            &[upper, lower_left, lower_right],
            &[across, Area::new(20, 5, 1, 4)],
        ),
        // Four around a cross.
        (&QUARTERS, &CROSS),
    ];
    // Something of everything over the panes, another for each.
    let overlays = [
        full_overlay(),
        cursor_at(2, 1),
        Overlay {
            highlights: vec![run(0, 0..=u16::MAX, Selection), run(1, 3..=6, Match)],
            ..prompt("/find")
        },
        Overlay::default(),
    ];

    let mut id = 0;
    for (areas, lines) in arrangements {
        // The keyboard in each pane in turn. One arrangement takes the
        // place of the one before in the same picture, with other panes.
        for focus in 0..areas.len() {
            let tile = |(index, &area): (usize, &Area)| {
                id += 1;
                let mut tile = Tile::new(id, area);
                tile.print(&format!("\x1b[?25hpane {index}\r\nof {}\r\n", areas.len()));
                tile.overlay = overlays[(index + focus) % overlays.len()].clone();
                tile.focused = index == focus;
                tile
            };
            let mut tiles: Vec<Tile> = areas.iter().enumerate().map(tile).collect();
            draw_scene(&mut frame, &mut tiles, lines);
            assert!(!scene_is_stale(&frame, &tiles, lines));

            let case = format!("{} panes, the keyboard in pane {focus}", areas.len());
            for tile in &mut tiles {
                let shown = cells_of(&frame, tile.area);
                assert!(shown == alone_cells(tile), "{case}: {:?}", tile.id);
            }
            // Between the panes and around them there are the lines, some of
            // them along the pane with the keyboard, and nothing else.
            let outside = around(&frame, areas);
            let (plain, marked) = (count(&outside, line_color()), count(&outside, accent()));
            assert!(marked > 0, "{case}: no line is set apart");
            assert_eq!(
                count(&outside, background()) + plain + marked,
                outside.len()
            );
            let pixels = |line: &Area| {
                let rect = frame.layout.line(*line, lines);
                (rect.width * rect.height) as usize
            };
            // Lines that meet have the pixel between them in common.
            let all: usize = lines.iter().map(pixels).sum();
            assert_eq!(plain + marked, all + 1 - lines.len(), "{case}");
        }
    }
}

/// How many pixels the `rects` cover between them, each counted once.
fn covered(rects: &[Rect]) -> usize {
    let mut pixels = std::collections::BTreeSet::new();
    for rect in rects {
        for y in rect.top..rect.top + rect.height as i32 {
            for x in rect.left..rect.left + rect.width as i32 {
                pixels.insert((x, y));
            }
        }
    }
    pixels.len()
}

/// The pixels of the lines that are set apart in a picture of `lines`
/// between panes, along the panes in `along`, and of the lines round the
/// grid along those in `rimmed`.
fn set_apart(frame: &Screen, lines: &[Area], along: &[Area], rimmed: &[Area]) -> usize {
    let mut rects = Vec::new();
    for &pane in along {
        for &line in lines {
            rects.extend(frame.layout.line_along(line, lines, pane));
        }
    }
    for &pane in rimmed {
        frame.layout.rim(pane, |part| rects.push(part));
    }
    covered(&rects)
}

#[test]
fn a_zoomed_pane_has_a_line_in_the_accent_round_the_grid_and_it_goes_with_the_zoom() {
    let Some((mut frame, _)) = frame_of(GRID) else {
        return;
    };
    let mut tiles = [Tile::new(1, Area::of(GRID))];
    tiles[0].focused = true;
    draw_scene(&mut frame, &mut tiles, &[]);
    // A pane that has the keyboard and no line to show it by sets nothing
    // apart.
    assert!(all(&margins(&frame), background()));

    tiles[0].zoomed = true;
    assert!(scene_is_stale(&frame, &tiles, &[]));
    draw_scene(&mut frame, &mut tiles, &[]);
    assert!(!scene_is_stale(&frame, &tiles, &[]));
    // The cells are 15 pixels from the left and 53 from the top, and end 384
    // from the left and 224 from the top. The line is in the middle of
    // the space on each side.
    let (left, right, top, bottom) = (7, 391, 45, 231);
    assert!(all(&area(&frame, left..right + 1, top..top + 1), accent()));
    assert!(all(
        &area(&frame, left..right + 1, bottom..bottom + 1),
        accent()
    ));
    assert!(all(
        &area(&frame, left..left + 1, top..bottom + 1),
        accent()
    ));
    assert!(all(
        &area(&frame, right..right + 1, top..bottom + 1),
        accent()
    ));
    let (width, height) = ((right - left + 1) as usize, (bottom - top + 1) as usize);
    let space = around(&frame, &[Area::of(GRID)]);
    let line = 2 * width + 2 * (height - 2);
    assert_eq!(count(&space, accent()), line);
    assert_eq!(count(&space, background()), space.len() - line);
    assert!(all(&cells_of(&frame, Area::of(GRID)), background()));
    assert!(none(&strip(&frame), accent()));

    // With the zoom gone, the space around the grid is as it was.
    tiles[0].zoomed = false;
    assert!(scene_is_stale(&frame, &tiles, &[]));
    mark_everything(&mut frame);
    draw_scene(&mut frame, &mut tiles, &[]);
    let space = around(&frame, &[Area::of(GRID)]);
    assert_eq!(count(&space, MARK), space.len() - line);
    assert_eq!(count(&space, background()), line);
    assert!(all(&cells_of(&frame, Area::of(GRID)), MARK));
    assert!(all(&strip(&frame), MARK));
}

#[test]
fn every_pane_that_takes_what_is_typed_is_set_apart_as_the_focused_pane_is() {
    let Some((mut frame, _)) = frame_of(GRID) else {
        return;
    };
    let mut tiles = quarters();
    draw_scene(&mut frame, &mut tiles, &CROSS);
    let outside = around(&frame, &QUARTERS);
    let focus_only = set_apart(&frame, &CROSS, &QUARTERS[..1], &[]);
    assert_eq!(count(&outside, accent()), focus_only);

    // The other panes are marked too, and the lines between them are all
    // in the accent, with a line round the grid.
    for tile in &mut tiles {
        tile.broadcast = true;
    }
    assert!(scene_is_stale(&frame, &tiles, &CROSS));
    draw_scene(&mut frame, &mut tiles, &CROSS);
    assert!(!scene_is_stale(&frame, &tiles, &CROSS));
    let outside = around(&frame, &QUARTERS);
    assert_eq!(count(&outside, line_color()), 0);
    let marked = set_apart(&frame, &CROSS, &QUARTERS, &QUARTERS);
    assert_eq!(count(&outside, accent()), marked);
    assert!(marked > cross_pixels(&frame));
    let (x, y) = cross_at(&frame);
    assert!(all(&area(&frame, 0..frame.width, y..y + 1), accent()));
    assert!(all(
        &area(&frame, x..x + 1, frame.layout.strip_height()..frame.height),
        accent()
    ));
    // And the cells show what they did.
    assert!(all(&cells_of(&frame, QUARTERS[3]), background()));
}

#[test]
fn a_pane_that_takes_what_is_typed_has_a_line_round_the_grid_only_where_it_is_at_the_edge() {
    let Some((mut frame, _)) = frame_of(GRID) else {
        return;
    };
    let mut tiles = quarters();
    // The keyboard in the upper left, which is the first, and the lower
    // right one taking what is typed.
    tiles[3].broadcast = true;
    draw_scene(&mut frame, &mut tiles, &CROSS);
    let outside = around(&frame, &QUARTERS);
    let marked = set_apart(&frame, &CROSS, &[QUARTERS[0], QUARTERS[3]], &[QUARTERS[3]]);
    assert_eq!(count(&outside, accent()), marked);

    // Its bottom and its right, and not its top or left side, which are the
    // lines of the cross and not the edge of the grid.
    let (x, y) = cross_at(&frame);
    let (right, bottom) = (391, 231);
    assert!(all(
        &area(&frame, x..right + 1, bottom..bottom + 1),
        accent()
    ));
    assert!(all(
        &area(&frame, right..right + 1, y..bottom + 1),
        accent()
    ));
    // Nothing on the sides of the grid that the pane is not at, apart from
    // the lines that go through the space there to the window's edge.
    assert!(none(&area(&frame, x + 1..right + 1, 45..46), accent()));
    assert!(none(&area(&frame, 7..8, y + 1..bottom + 1), accent()));
}

#[test]
fn setting_panes_apart_repaints_the_lines_and_the_space_around_the_grid_and_no_cell() {
    let Some((mut frame, _)) = frame_of(GRID) else {
        return;
    };
    let mut tiles = quarters();
    for tile in &mut tiles {
        tile.print("some\r\ntext");
    }
    draw_scene(&mut frame, &mut tiles, &CROSS);

    mark_everything(&mut frame);
    tiles[1].broadcast = true;
    tiles[2].zoomed = true;
    draw_scene(&mut frame, &mut tiles, &CROSS);
    for pane in QUARTERS {
        assert!(all(&cells_of(&frame, pane), MARK));
    }
    assert!(all(&strip(&frame), MARK));
    let outside = around(&frame, &QUARTERS);
    assert!(count(&outside, accent()) > 0);

    // Nothing at all if nothing is set apart otherwise.
    mark_everything(&mut frame);
    draw_scene(&mut frame, &mut tiles, &CROSS);
    assert!(all(&frame.pixels, MARK));
}

#[test]
fn what_is_set_apart_and_then_is_not_leaves_the_picture_as_it_was() {
    let Some((mut frame, _)) = frame_of(GRID) else {
        return;
    };
    let mut tiles = quarters();
    draw_scene(&mut frame, &mut tiles, &CROSS);
    let before = frame.pixels.clone();

    // Some panes at the edges of the grid, and then all of them.
    for set in [
        [false, true, false, false],
        [false, false, true, true],
        [true; 4],
    ] {
        for (tile, set) in tiles.iter_mut().zip(set) {
            tile.broadcast = set;
        }
        draw_scene(&mut frame, &mut tiles, &CROSS);
        assert!(frame.pixels != before, "{set:?}");
        let marked = set_apart(&frame, &CROSS, &QUARTERS[..1], &[]);
        assert!(
            count(&around(&frame, &QUARTERS), accent()) > marked,
            "{set:?}"
        );
    }
    tiles[3].broadcast = true;
    tiles[3].zoomed = true;
    draw_scene(&mut frame, &mut tiles, &CROSS);
    for tile in &mut tiles {
        tile.broadcast = false;
        tile.zoomed = false;
    }
    assert!(scene_is_stale(&frame, &tiles, &CROSS));
    draw_scene(&mut frame, &mut tiles, &CROSS);
    assert!(frame.pixels == before);
}

#[test]
fn a_pane_that_is_set_apart_and_moves_takes_its_line_round_the_grid_with_it() {
    let Some((mut frame, _)) = frame_of(GRID) else {
        return;
    };
    let mut tiles = [Tile::new(1, LEFT), Tile::new(2, RIGHT)];
    tiles[0].focused = true;
    tiles[1].broadcast = true;
    draw_scene(&mut frame, &mut tiles, &[DOWN]);
    // The right one: its top, its bottom and its right side.
    let right_only = set_apart(&frame, &[DOWN], &[LEFT, RIGHT], &[RIGHT]);
    assert_eq!(count(&around(&frame, &[LEFT, RIGHT]), accent()), right_only);

    // Now it is the left one, and nothing of the right side is left.
    tiles[1].broadcast = false;
    tiles[0].broadcast = true;
    draw_scene(&mut frame, &mut tiles, &[DOWN]);
    let left_only = set_apart(&frame, &[DOWN], &[LEFT, RIGHT], &[LEFT]);
    assert_eq!(count(&around(&frame, &[LEFT, RIGHT]), accent()), left_only);
    assert!(none(&area(&frame, 380..381, 35..211), accent()));
}

// A pane that has colours of its own: those of the colour scheme that the
// profile it was started from names.

/// Colours that differ from the default's in all that a pane shows.
fn own_theme() -> Theme {
    Theme {
        foreground: Rgb(0x11, 0xAA, 0x33),
        background: Rgb(0x20, 0x10, 0x40),
        cursor: Rgb(0xEE, 0x22, 0x88),
        selection: Rgb(0xDD, 0xCC, 0x00),
        ..Theme::default()
    }
}

#[test]
fn a_pane_with_colours_of_its_own_is_drawn_in_them_and_the_others_are_not() {
    let Some((mut frame, _)) = frame_of(GRID) else {
        return;
    };
    let window = Theme::default();
    let [mut themed, mut plain, ..] = quarters();
    themed.theme = Some(own_theme());
    // Full of text, and so of the colour of text, up to the last cell.
    themed.fill();
    plain.fill();
    // A terminal smaller than its area leaves the rest of the area blank,
    // in the colours of the pane.
    let mut small = Tile::new(3, QUARTERS[2]);
    small.theme = Some(own_theme());
    small.terminal = Terminal::new(Size::new(10, 2));
    let mut tiles = [themed, plain, small];
    draw_tiles(&mut frame, &mut tiles);

    assert!(all(
        &cells_of(&frame, QUARTERS[0]),
        pixel(own_theme().foreground)
    ));
    assert!(all(
        &cells_of(&frame, QUARTERS[1]),
        pixel(window.foreground)
    ));
    let rest = [Area::new(10, 5, 10, 2), Area::new(0, 7, 20, 2)];
    for part in rest {
        assert!(all(&cells_of(&frame, part), pixel(own_theme().background)));
    }
    // The space between the panes and round the grid is the window's.
    let panes = [QUARTERS[0], QUARTERS[1], QUARTERS[2]];
    assert!(all(&around(&frame, &panes), background()));
    // And the strip.
    let edge = area(&frame, 0..1, 0..frame.layout.strip_height());
    assert!(all(&edge, pixel(window.strip)));
    // The renderer has the window's colours back.
    assert_eq!(*frame.renderer.theme(), window);
}

#[test]
fn the_cursor_and_the_highlights_of_a_pane_are_in_its_colours_too() {
    let Some(fonts) = usual_fonts() else { return };
    let size = QUARTERS[0].size();
    let mut tile = Tile::new(1, Area::of(size));
    tile.focused = true;
    tile.print("\x1b[?25h\x1b[1;1Hone \x1b[31mred\x1b[0m \x1b[7minverse\x1b[0m\r\nsecond row");
    tile.overlay.highlights = vec![run(1, 0..=5, HighlightKind::Selection)];
    tile.overlay.cursor = Some((2, 1));
    let framed = |theme| {
        let mut frame = frame_in(fonts.clone(), theme);
        let (width, height) = frame.size_of(size);
        frame.resize(width + 5, height + 3);
        frame
    };

    // As the pane looks in a window that has the colours, pixel for pixel.
    let mut made = framed(own_theme());
    draw_tiles(&mut made, std::slice::from_mut(&mut tile));
    let wanted = cells_of(&made, Area::of(size));
    assert!(count(&wanted, pixel(own_theme().cursor)) > 0);

    let mut frame = framed(Theme::default());
    tile.theme = Some(own_theme());
    draw_tiles(&mut frame, std::slice::from_mut(&mut tile));
    assert!(cells_of(&frame, Area::of(size)) == wanted);
}

#[test]
fn the_flash_and_the_shape_of_the_cursor_of_a_pane_are_in_its_colours_too() {
    let Some(fonts) = usual_fonts() else { return };
    let size = QUARTERS[0].size();
    let mut tile = Tile::new(1, Area::of(size));
    tile.focused = true;
    tile.print("\x1b[?25h\x1b[1;1Hsome text\r\nsecond row");
    tile.look = CursorLook {
        shape: Some(CursorShape::Underline),
        hidden: false,
    };
    tile.flash = true;
    let framed = |theme| {
        let mut frame = frame_in(fonts.clone(), theme);
        let (width, height) = frame.size_of(size);
        frame.resize(width + 5, height + 3);
        frame
    };

    // As the pane looks in a window that has the colours, pixel for pixel.
    let mut made = framed(own_theme());
    draw_tiles(&mut made, std::slice::from_mut(&mut tile));
    let wanted = cells_of(&made, Area::of(size));
    assert!(count(&wanted, pixel(own_theme().cursor)) > 0);
    // The background is moved toward the colour of the window's text only.
    let mut window = framed(Theme::default());
    draw_tiles(&mut window, std::slice::from_mut(&mut tile));
    assert!(cells_of(&window, Area::of(size)) != wanted);

    let mut frame = framed(Theme::default());
    tile.theme = Some(own_theme());
    draw_tiles(&mut frame, std::slice::from_mut(&mut tile));
    assert!(cells_of(&frame, Area::of(size)) == wanted);
}

#[test]
fn colours_that_a_pane_gains_or_loses_repaint_it_whole_and_the_others_not_at_all() {
    let Some((mut frame, _)) = frame_of(GRID) else {
        return;
    };
    let mut tiles = quarters();
    for tile in &mut tiles {
        tile.print("some\r\ntext");
    }
    draw_tiles(&mut frame, &mut tiles);
    assert!(!tiles_are_stale(&frame, &tiles));

    // The same colours again are nothing to draw.
    tiles[1].theme = Some(own_theme());
    assert!(tiles_are_stale(&frame, &tiles));
    draw_tiles(&mut frame, &mut tiles);
    assert!(!tiles_are_stale(&frame, &tiles));
    mark_everything(&mut frame);
    draw_tiles(&mut frame, &mut tiles);
    assert!(all(&frame.pixels, MARK));

    // Other colours repaint every row of that pane and nothing else.
    tiles[1].theme = Some(Theme {
        foreground: Rgb(1, 2, 3),
        ..own_theme()
    });
    assert!(tiles_are_stale(&frame, &tiles));
    draw_tiles(&mut frame, &mut tiles);
    assert!(none(&cells_of(&frame, QUARTERS[1]), MARK));
    for other in [0, 2, 3] {
        assert!(all(&cells_of(&frame, QUARTERS[other]), MARK), "{other}");
    }
    assert!(all(&strip(&frame), MARK));

    // And none at all is the colours of the window, as for a pane that never
    // had any.
    tiles[1].theme = None;
    assert!(tiles_are_stale(&frame, &tiles));
    draw_tiles(&mut frame, &mut tiles);
    assert!(all(&cells_of(&frame, QUARTERS[0]), MARK));
    let plain = cells_of(&frame, QUARTERS[1]);
    assert!(count(&plain, pixel(own_theme().background)) == 0);
    assert!(count(&plain, background()) > 0);
    assert_eq!(*frame.renderer.theme(), Theme::default());
}

#[test]
fn a_new_theme_for_the_window_leaves_the_colours_of_a_pane_that_has_its_own() {
    let Some((mut frame, _)) = frame_of(GRID) else {
        return;
    };
    let [mut themed, mut plain, ..] = quarters();
    themed.theme = Some(own_theme());
    themed.fill();
    plain.fill();
    let window = Theme {
        foreground: Rgb(0xF0, 0xE0, 0xD0),
        background: Rgb(0x30, 0x60, 0x90),
        ..Theme::default()
    };
    let mut tiles = [themed, plain];
    draw_tiles(&mut frame, &mut tiles);
    frame.set_theme(window.clone()).unwrap();
    draw_tiles(&mut frame, &mut tiles);

    let own = own_theme().foreground;
    assert!(all(&cells_of(&frame, QUARTERS[0]), pixel(own)));
    assert!(all(
        &cells_of(&frame, QUARTERS[1]),
        pixel(window.foreground)
    ));
    assert!(all(
        &around(&frame, &QUARTERS[..2]),
        pixel(window.background)
    ));
}

#[test]
fn a_cursor_look_has_the_shell_cursor_in_another_shape_or_leaves_it_out() {
    let Some((mut frame, _)) = frame_of(GRID) else {
        return;
    };
    let mut tiles = quarters();
    for tile in &mut tiles {
        tile.print("text\r\non\r\nevery\r\nrow");
    }
    // A block in the first pane, where the keyboard is, at the second row.
    tiles[0].print("\x1b[?25h\x1b[2;3H");
    draw_tiles(&mut frame, &mut tiles);
    let cell = |frame: &Screen, tiles: &[Tile]| cell_of(frame, tiles[0].area, 2, 1);
    assert!(all(&cell(&frame, &tiles), cursor_color()));

    /// Sets the look of the first pane and says which rows that repaints.
    fn look(frame: &mut Screen, tiles: &mut [Tile], look: CursorLook) -> Vec<Vec<u16>> {
        tiles[0].look = look;
        mark_everything(frame);
        assert!(tiles_are_stale(frame, tiles));
        draw_tiles(frame, tiles);
        assert!(!tiles_are_stale(frame, tiles));
        repainted(frame, tiles)
    }
    let shaped = |shape| CursorLook {
        shape: Some(shape),
        hidden: false,
    };

    // A bar and an underline are lines in the cell, and a block fills it.
    let moved = look(&mut frame, &mut tiles, shaped(CursorShape::Bar));
    assert_eq!(moved, [vec![1], NONE, NONE, NONE]);
    let bar = count(&cell(&frame, &tiles), cursor_color());
    assert!(
        bar > 0 && bar < cell(&frame, &tiles).len() / 2,
        "the bar is {bar}"
    );
    let moved = look(&mut frame, &mut tiles, shaped(CursorShape::Underline));
    assert_eq!(moved, [vec![1], NONE, NONE, NONE]);
    let underline = count(&cell(&frame, &tiles), cursor_color());
    assert!(underline > 0 && underline < cell(&frame, &tiles).len() / 2);
    assert!(cell_of(&frame, tiles[0].area, 2, 1)[0] != cursor_color());
    let moved = look(&mut frame, &mut tiles, shaped(CursorShape::Block));
    assert_eq!(moved, [vec![1], NONE, NONE, NONE]);
    assert!(all(&cell(&frame, &tiles), cursor_color()));

    // The same look again is nothing to repaint.
    assert!(!tiles_are_stale(&frame, &tiles));

    // Hidden, the cursor is not drawn, and the text under it is.
    let hidden = CursorLook {
        shape: None,
        hidden: true,
    };
    let moved = look(&mut frame, &mut tiles, hidden);
    assert_eq!(moved, [vec![1], NONE, NONE, NONE]);
    assert!(none(&cell(&frame, &tiles), cursor_color()));
    // Shown again.
    let moved = look(&mut frame, &mut tiles, CursorLook::default());
    assert_eq!(moved, [vec![1], NONE, NONE, NONE]);
    assert!(all(&cell(&frame, &tiles), cursor_color()));

    // Whatever the look, a pane drawn from nothing in a picture of several
    // is as it is alone.
    for look in [shaped(CursorShape::Bar), hidden] {
        tiles[0].look = look;
        let (mut fresh, _) = frame_of(GRID).unwrap();
        draw_tiles(&mut fresh, &mut tiles);
        assert!(cells_of(&fresh, tiles[0].area) == alone_cells(&mut tiles[0]));
    }
}

#[test]
fn a_cursor_look_does_not_touch_the_cursor_of_the_overlay() {
    let Some((mut frame, _)) = frame_of(GRID) else {
        return;
    };
    let mut tiles = quarters();
    tiles[0].overlay = cursor_at(3, 0);
    tiles[0].look = CursorLook {
        shape: Some(CursorShape::Bar),
        hidden: true,
    };
    draw_tiles(&mut frame, &mut tiles);
    assert!(all(&cell_of(&frame, tiles[0].area, 3, 0), cursor_color()));
}

#[test]
fn a_flash_moves_every_cell_of_the_pane_toward_the_text_and_no_cell_of_another() {
    let Some((mut frame, _)) = frame_of(GRID) else {
        return;
    };
    let mut tiles = quarters();
    for tile in &mut tiles {
        tile.print("text");
    }
    draw_tiles(&mut frame, &mut tiles);
    let calm = cells_of(&frame, tiles[1].area);
    let flashed = highlight_color(&mut frame, HighlightKind::Flash);
    assert!(flashed != background());

    tiles[1].flash = true;
    mark_everything(&mut frame);
    assert!(tiles_are_stale(&frame, &tiles));
    draw_tiles(&mut frame, &mut tiles);
    assert!(!tiles_are_stale(&frame, &tiles));
    // Every row of the pane, and nothing of the others.
    assert_eq!(
        repainted(&frame, &tiles),
        [NONE, vec![0, 1, 2, 3], NONE, NONE]
    );
    // A blank cell is the flash colour, and a pane is as it would be alone.
    assert!(all(&cell_of(&frame, tiles[1].area, 15, 3), flashed));
    assert!(cells_of(&frame, tiles[1].area) == alone_cells(&mut tiles[1]));

    // When it ends, the pane is as it was.
    tiles[1].flash = false;
    mark_everything(&mut frame);
    assert!(tiles_are_stale(&frame, &tiles));
    draw_tiles(&mut frame, &mut tiles);
    assert_eq!(
        repainted(&frame, &tiles),
        [NONE, vec![0, 1, 2, 3], NONE, NONE]
    );
    assert!(cells_of(&frame, tiles[1].area) == calm);
}

#[test]
fn a_flash_leaves_the_cells_that_are_highlighted_as_they_were() {
    let Some((mut frame, _)) = frame_of(GRID) else {
        return;
    };
    let mut tiles = quarters();
    tiles[0].overlay = highlights([run(1, 2..=4, HighlightKind::Match)]);
    tiles[0].print("one\r\ntwo three");
    draw_tiles(&mut frame, &mut tiles);
    let matched = cell_of(&frame, tiles[0].area, 3, 1);
    tiles[0].flash = true;
    draw_tiles(&mut frame, &mut tiles);
    assert_eq!(cell_of(&frame, tiles[0].area, 3, 1), matched);
    assert!(all(
        &cell_of(&frame, tiles[0].area, 10, 3),
        highlight_color(&mut frame, HighlightKind::Flash)
    ));
}
