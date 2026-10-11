//! Cells that are shown in place of a terminal's own.

use ferterm_core::{Attrs, Cell};

/// Runs of cells to show over a terminal: each takes the place of the
/// cells the terminal has from one cell of a row on, for as many cells as
/// it has.
///
/// Whatever is put over a terminal that is more than a look for the cells
/// already there is made of these: a label, the row of a list. A patch says
/// which characters are shown and with which attributes. How its cells are
/// set apart is said as it is for any cell, by a highlight on them.
///
/// Runs may overlap and reach outside the terminal. Where two have the same
/// cell, the one added later shows, and what lies outside is left out.
///
/// All of them are kept in one piece of memory, which is used again when
/// they are cleared and added anew, as they are whenever a key changes what
/// is shown.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Patches {
    runs: Vec<Run>,
    /// The cells of every run, one run after another.
    cells: Vec<Cell>,
}

/// Where one run is shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Run {
    col: u16,
    row: u16,
    /// Where its cells end in `Patches::cells`. They start where those of
    /// the run before it end.
    end: usize,
}

impl Clone for Patches {
    fn clone(&self) -> Patches {
        Patches {
            runs: self.runs.clone(),
            cells: self.cells.clone(),
        }
    }

    /// Copies into the memory that is there, as far as it goes.
    fn clone_from(&mut self, source: &Patches) {
        self.runs.clone_from(&source.runs);
        self.cells.clone_from(&source.cells);
    }
}

impl Patches {
    /// No run at all, which is also what [`Patches::default`] gives.
    pub const fn new() -> Patches {
        Patches {
            runs: Vec::new(),
            cells: Vec::new(),
        }
    }

    /// Takes every run away.
    pub fn clear(&mut self) {
        self.runs.clear();
        self.cells.clear();
    }

    /// True when there is no run.
    pub fn is_empty(&self) -> bool {
        self.runs.is_empty()
    }

    /// Adds a run: `cells` are shown from column `col` of row `row` on,
    /// both counted from 0 at the top left, as the places of an overlay
    /// are. A double-width character is its two cells, as a terminal has
    /// them.
    pub fn add(&mut self, col: u16, row: u16, cells: &[Cell]) {
        self.cells.extend_from_slice(cells);
        self.runs.push(Run {
            col,
            row,
            end: self.cells.len(),
        });
    }

    /// The runs of row `row`, in the order they were added: for each the
    /// column it starts in, and its cells.
    pub fn on_row(&self, row: u16) -> impl Iterator<Item = (u16, &[Cell])> {
        let starts = [0].into_iter().chain(self.runs.iter().map(|run| run.end));
        let runs = self.runs.iter().zip(starts);
        runs.filter(move |(run, _)| run.row == row)
            .map(|(run, start)| (run.col, &self.cells[start..run.end]))
    }

    /// What row `row` shows when the terminal has `cells` on it: `cells`
    /// themselves where no run is on the row, and otherwise a copy of them
    /// in `patched`, with the runs of the row over it. A run is cut off
    /// where the cells end.
    ///
    /// Where a run takes one half of a double-width character, the half
    /// that is left is shown blank, in the colours it had.
    pub fn over<'a>(&self, row: u16, cells: &'a [Cell], patched: &'a mut Vec<Cell>) -> &'a [Cell] {
        let mut runs = self.on_row(row).peekable();
        if runs.peek().is_none() {
            return cells;
        }
        patched.clear();
        patched.extend_from_slice(cells);
        for (col, run) in runs {
            let start = usize::from(col);
            let Some(under) = patched.get_mut(start..) else {
                continue;
            };
            let shown = run.len().min(under.len());
            if shown == 0 {
                continue;
            }
            let (first, after) = (under[0], start + shown);
            under[..shown].copy_from_slice(&run[..shown]);
            // The halves that the run parted from their other halves: the
            // first one of the character it starts in the middle of, and
            // the second one of the character it ends in the middle of.
            if first.attrs.contains(Attrs::WIDE_SPACER) && start > 0 {
                patched[start - 1] = blank(patched[start - 1]);
            }
            if let Some(next) = patched.get_mut(after)
                && next.attrs.contains(Attrs::WIDE_SPACER)
            {
                *next = blank(*next);
            }
        }
        patched
    }
}

/// `cell` with nothing in it: a blank that lies on what the cell lay on.
fn blank(cell: Cell) -> Cell {
    Cell {
        ch: ' ',
        attrs: cell.attrs & Attrs::INVERSE,
        ..cell
    }
}

#[cfg(test)]
mod tests {
    use ferterm_core::Color;

    use super::*;

    /// Plain cells that show `text`, a cell to a character, with a
    /// double-width character for each `W` and its second half for the `_`
    /// after it.
    fn cells(text: &str) -> Vec<Cell> {
        let cell = |ch: char| {
            let attrs = match ch {
                'W' => Attrs::WIDE,
                '_' => Attrs::WIDE_SPACER,
                _ => Attrs::empty(),
            };
            Cell {
                ch,
                attrs,
                ..Cell::default()
            }
        };
        text.chars().map(cell).collect()
    }

    /// What `cells` show, a character to a cell.
    fn text_of(cells: &[Cell]) -> String {
        cells.iter().map(|cell| cell.ch).collect()
    }

    /// What row `row` shows of `patches` over a terminal's `under`.
    fn over(patches: &Patches, row: u16, under: &str) -> String {
        let (under, mut patched) = (cells(under), Vec::new());
        let shown = patches.over(row, &under, &mut patched);
        assert_eq!(shown.len(), under.len());
        text_of(shown)
    }

    fn patches<const N: usize>(runs: [(u16, u16, &str); N]) -> Patches {
        let mut patches = Patches::default();
        for (col, row, text) in runs {
            patches.add(col, row, &cells(text));
        }
        patches
    }

    #[test]
    fn a_run_takes_the_place_of_the_cells_from_its_own_on() {
        let patches = patches([(2, 0, "ab"), (0, 1, "xyz")]);
        assert_eq!(over(&patches, 0, "......"), "..ab..");
        assert_eq!(over(&patches, 1, "......"), "xyz...");
        assert_eq!(over(&patches, 2, "......"), "......");
        assert!(!patches.is_empty());
        assert!(Patches::default().is_empty());
    }

    #[test]
    fn a_row_without_a_run_is_the_terminals_own_cells() {
        let patches = patches([(2, 0, "ab")]);
        let (under, mut patched) = (cells("......"), Vec::new());
        let shown = patches.over(1, &under, &mut patched);
        assert!(std::ptr::eq(shown, under.as_slice()));
        assert!(patched.is_empty());
    }

    #[test]
    fn a_run_keeps_what_its_cells_are_drawn_with() {
        let bold = Cell {
            ch: 'b',
            fg: Color::Indexed(3),
            bg: Color::Rgb(1, 2, 3),
            attrs: Attrs::BOLD | Attrs::UNDERLINE,
        };
        let mut patches = Patches::default();
        patches.add(1, 0, &[bold]);
        let (under, mut patched) = (cells("..."), Vec::new());
        let shown = patches.over(0, &under, &mut patched);
        assert_eq!(shown, [under[0], bold, under[2]]);
    }

    #[test]
    fn the_run_added_later_shows_where_two_have_a_cell() {
        let patches = patches([(0, 0, "aaaa"), (2, 0, "bbb"), (3, 0, "c")]);
        assert_eq!(over(&patches, 0, "......"), "aabcb.");
        let runs: Vec<(u16, String)> = patches
            .on_row(0)
            .map(|(col, cells)| (col, text_of(cells)))
            .collect();
        let expected =
            [(0, "aaaa"), (2, "bbb"), (3, "c")].map(|(col, text)| (col, text.to_owned()));
        assert_eq!(runs, expected);
    }

    #[test]
    fn a_run_is_cut_off_where_the_row_ends() {
        let patches = patches([
            (4, 0, "abcd"),
            (6, 1, "x"),
            (u16::MAX, 2, "x"),
            (0, 3, ""),
            (2, 4, "abcdefghij"),
        ]);
        assert_eq!(over(&patches, 0, "......"), "....ab");
        assert_eq!(over(&patches, 1, "......"), "......");
        assert_eq!(over(&patches, 2, "......"), "......");
        assert_eq!(over(&patches, 3, "......"), "......");
        assert_eq!(over(&patches, 4, "......"), "..abcd");
        // A row of no cells shows none.
        assert_eq!(over(&patches, 0, ""), "");
    }

    #[test]
    fn half_a_double_width_character_is_not_left_beside_a_run() {
        // The run ends on the first half of one, and starts on the second
        // half of another.
        let halving = patches([(1, 0, "ab"), (5, 0, "c")]);
        assert_eq!(over(&halving, 0, "..W_W_."), ".ab  c.");
        let (under, mut patched) = (cells("..W_W_."), Vec::new());
        let shown = halving.over(0, &under, &mut patched);
        assert!(shown.iter().all(|cell| cell.attrs.is_empty()));

        // One that a run takes whole, or does not touch, stays as it is.
        let whole = patches([(1, 0, "ab")]);
        assert_eq!(over(&whole, 0, ".W_.W_"), ".ab.W_");
        assert_eq!(over(&whole, 0, "...W_."), ".abW_.");
        // And so do the two halves of one that a run brings.
        let wide = patches([(2, 0, "W_")]);
        let (under, mut patched) = (cells("......"), Vec::new());
        let shown = wide.over(0, &under, &mut patched);
        assert_eq!(text_of(shown), "..W_..");
        assert!(shown[2].attrs.contains(Attrs::WIDE));
        assert!(shown[3].attrs.contains(Attrs::WIDE_SPACER));
    }

    #[test]
    fn a_blank_left_of_a_half_keeps_the_colours_it_lay_on() {
        let on_red = Cell {
            ch: 'W',
            fg: Color::Indexed(2),
            bg: Color::Indexed(1),
            attrs: Attrs::WIDE | Attrs::INVERSE | Attrs::UNDERLINE,
        };
        let spacer = Cell {
            ch: ' ',
            attrs: Attrs::WIDE_SPACER | Attrs::INVERSE,
            ..on_red
        };
        let patches = patches([(1, 0, "x")]);
        let (under, mut patched) = ([on_red, spacer], Vec::new());
        let shown = patches.over(0, &under, &mut patched);
        let expected = Cell {
            ch: ' ',
            attrs: Attrs::INVERSE,
            ..on_red
        };
        assert_eq!(shown[0], expected);
    }

    #[test]
    fn clearing_leaves_nothing_and_keeps_the_memory() {
        let mut patches = patches([(0, 0, "abc"), (1, 1, "de")]);
        let room = (patches.runs.capacity(), patches.cells.capacity());
        patches.clear();
        assert!(patches.is_empty());
        assert_eq!(patches, Patches::default());
        assert_eq!(patches.on_row(0).count(), 0);
        patches.add(3, 2, &cells("xy"));
        assert_eq!(over(&patches, 2, "......"), "...xy.");
        assert_eq!(
            (patches.runs.capacity(), patches.cells.capacity()),
            room,
            "the memory was not used again"
        );
    }

    #[test]
    fn a_copy_shows_the_same_and_is_made_in_the_memory_there_is() {
        let original = patches([(0, 0, "abc"), (1, 1, "de")]);
        let copy = original.clone();
        assert_eq!(copy, original);

        let mut reused = patches([(5, 5, "a longer run than either")]);
        let room = reused.cells.capacity();
        reused.clone_from(&original);
        assert_eq!(reused, original);
        assert_eq!(reused.cells.capacity(), room);
        // The same runs in another order are not the same patches: the
        // later one shows where they meet.
        assert_ne!(patches([(1, 1, "de"), (0, 0, "abc")]), original);
    }
}
