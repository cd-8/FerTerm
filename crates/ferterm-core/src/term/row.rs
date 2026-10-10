//! One line of cells, and the rule that keeps double-width characters whole.
//!
//! A double-width character occupies two cells: a `WIDE` cell holding the
//! character and a `WIDE_SPACER` directly to its right. Every edit here leaves
//! the row free of half pairs: when an edit would separate the two halves, the
//! half that survives becomes an ordinary blank.

use std::ops::Range;

use crate::{Attrs, Cell};

const PAIR: Attrs = Attrs::WIDE.union(Attrs::WIDE_SPACER);

/// A line of cells. Edits that name columns past the end are clipped to the
/// row, so no edit can fail.
#[derive(Clone, Debug, Default)]
pub(super) struct Row {
    cells: Vec<Cell>,
    wrapped: bool,
}

impl Row {
    /// A row of `cols` empty cells.
    pub fn new(cols: usize) -> Self {
        Self {
            cells: vec![Cell::default(); cols],
            wrapped: false,
        }
    }

    pub fn cells(&self) -> &[Cell] {
        &self.cells
    }

    /// True when the line was too long for this row and continues on the next
    /// one, as opposed to ending with a line break.
    pub fn wrapped(&self) -> bool {
        self.wrapped
    }

    pub fn set_wrapped(&mut self, wrapped: bool) {
        self.wrapped = wrapped;
    }

    /// Turns the row into `cols` copies of `blank`, reusing its storage.
    pub fn reset(&mut self, cols: usize, blank: Cell) {
        self.cells.clear();
        self.grow(cols, blank);
        self.wrapped = false;
    }

    /// Changes the row's length, dropping cells from the right or adding
    /// empty ones there.
    pub fn set_cols(&mut self, cols: usize) {
        if cols < self.cells.len() {
            self.cut(cols);
            self.cells.truncate(cols);
        } else {
            self.grow(cols, Cell::default());
        }
    }

    /// Lengthens the row to `cols` cells with copies of `fill`.
    fn grow(&mut self, cols: usize, fill: Cell) {
        // Asking for exactly the space needed matters: a vector left to grow
        // by itself doubles, and with ten thousand rows in scrollback a
        // window made one column wider would then take twice the memory.
        self.cells
            .reserve_exact(cols.saturating_sub(self.cells.len()));
        self.cells.resize(cols, fill);
    }

    /// Writes a single-width cell at `col`.
    pub fn put(&mut self, col: usize, cell: Cell) {
        let Some(old) = self.cells.get(col) else {
            return;
        };
        if old.attrs.intersects(PAIR) {
            self.cut(col);
            self.cut(col + 1);
        }
        self.cells[col] = cell;
    }

    /// Writes a double-width character at `col` and `col + 1`. `cell`
    /// describes the character; the layout markers are added here. Does
    /// nothing unless both columns exist.
    pub fn put_wide(&mut self, col: usize, cell: Cell) {
        if col + 1 >= self.cells.len() {
            return;
        }
        self.cut(col);
        self.cut(col + 2);
        self.cells[col] = Cell {
            attrs: cell.attrs | Attrs::WIDE,
            ..cell
        };
        self.cells[col + 1] = Cell {
            ch: ' ',
            attrs: cell.attrs | Attrs::WIDE_SPACER,
            ..cell
        };
    }

    /// Replaces the cells in `range` with `blank`.
    pub fn erase(&mut self, range: Range<usize>, blank: Cell) {
        let end = range.end.min(self.cells.len());
        let start = range.start.min(end);
        if start == end {
            return;
        }
        self.cut(start);
        self.cut(end);
        self.cells[start..end].fill(blank);
        if end == self.cells.len() {
            self.wrapped = false;
        }
    }

    /// Opens a gap of `count` blank cells at `col`. The cells from `col` on
    /// move right and those pushed past the end are lost.
    pub fn insert_cells(&mut self, col: usize, count: usize, blank: Cell) {
        let len = self.cells.len();
        if col >= len {
            return;
        }
        let count = count.min(len - col);
        self.cut(col);
        self.cut(len - count);
        self.cells[col..].rotate_right(count);
        self.cells[col..col + count].fill(blank);
    }

    /// Removes `count` cells at `col`. The cells to their right move left and
    /// blanks fill the end of the row.
    pub fn delete_cells(&mut self, col: usize, count: usize, blank: Cell) {
        let len = self.cells.len();
        if col >= len {
            return;
        }
        let count = count.min(len - col);
        self.cut(col);
        self.cut(col + count);
        self.cells[col..].rotate_left(count);
        self.cells[len - count..].fill(blank);
        self.wrapped = false;
    }

    /// Makes it safe to treat the cells left of `col` and those from `col` on
    /// separately: a double-width character lying across that boundary is
    /// replaced by two blanks.
    fn cut(&mut self, col: usize) {
        if col == 0 || col >= self.cells.len() {
            return;
        }
        if self.cells[col].attrs.contains(Attrs::WIDE_SPACER) {
            for cell in &mut self.cells[col - 1..=col] {
                if cell.attrs.intersects(PAIR) {
                    cell.ch = ' ';
                    cell.attrs.remove(PAIR);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn narrow(ch: char) -> Cell {
        Cell {
            ch,
            ..Cell::default()
        }
    }

    /// Renders a row with `<` standing for the second half of a wide pair.
    fn show(row: &Row) -> String {
        row.cells()
            .iter()
            .map(|cell| {
                if cell.attrs.contains(Attrs::WIDE_SPACER) {
                    '<'
                } else {
                    cell.ch
                }
            })
            .collect()
    }

    /// A row reading `a世b界c`, which occupies seven cells.
    fn sample() -> Row {
        let mut row = Row::new(7);
        row.put(0, narrow('a'));
        row.put_wide(1, narrow('世'));
        row.put(3, narrow('b'));
        row.put_wide(4, narrow('界'));
        row.put(6, narrow('c'));
        row
    }

    fn assert_no_half_pairs(row: &Row) {
        let cells = row.cells();
        for (i, cell) in cells.iter().enumerate() {
            let next_is_spacer = cells
                .get(i + 1)
                .is_some_and(|next| next.attrs.contains(Attrs::WIDE_SPACER));
            assert_eq!(
                cell.attrs.contains(Attrs::WIDE),
                next_is_spacer,
                "column {i} of {:?}",
                show(row)
            );
        }
        assert!(!cells[0].attrs.contains(Attrs::WIDE_SPACER));
    }

    #[test]
    fn wide_characters_take_two_marked_cells() {
        let row = sample();
        assert_eq!(show(&row), "a世<b界<c");
        assert!(row.cells()[1].attrs.contains(Attrs::WIDE));
        assert!(row.cells()[2].attrs.contains(Attrs::WIDE_SPACER));
        assert_no_half_pairs(&row);
    }

    #[test]
    fn overwriting_either_half_blanks_the_other() {
        let mut row = sample();
        row.put(1, narrow('x'));
        assert_eq!(show(&row), "ax b界<c");

        let mut row = sample();
        row.put(2, narrow('x'));
        assert_eq!(show(&row), "a xb界<c");
        assert_no_half_pairs(&row);
    }

    #[test]
    fn a_wide_character_overlapping_two_others_blanks_both() {
        let mut row = sample();
        row.put_wide(2, narrow('好'));
        assert_eq!(show(&row), "a 好<界<c");

        let mut row = sample();
        row.put_wide(3, narrow('好'));
        assert_eq!(show(&row), "a世<好< c");
        assert_no_half_pairs(&row);
    }

    #[test]
    fn a_wide_character_needs_two_columns() {
        let mut row = Row::new(3);
        row.put_wide(2, narrow('世'));
        assert_eq!(show(&row), "   ");
    }

    #[test]
    fn erasing_through_a_pair_blanks_the_half_outside_the_range() {
        let mut row = sample();
        row.erase(2..5, Cell::default());
        assert_eq!(show(&row), "a     c");
        assert_no_half_pairs(&row);
    }

    #[test]
    fn erasing_is_clipped_to_the_row() {
        let mut row = sample();
        row.erase(6..100, Cell::default());
        row.erase(50..100, Cell::default());
        assert_eq!(show(&row), "a世<b界< ");
    }

    #[test]
    fn inserting_shifts_right_and_drops_what_falls_off() {
        let mut row = sample();
        row.insert_cells(3, 2, Cell::default());
        assert_eq!(show(&row), "a世<  b ");
        assert_no_half_pairs(&row);
    }

    #[test]
    fn inserting_inside_a_pair_blanks_it() {
        let mut row = sample();
        row.insert_cells(2, 1, Cell::default());
        assert_eq!(show(&row), "a   b界<");
        assert_no_half_pairs(&row);
    }

    #[test]
    fn deleting_shifts_left_and_fills_the_end() {
        let mut row = sample();
        row.delete_cells(0, 1, Cell::default());
        assert_eq!(show(&row), "世<b界<c ");

        let mut row = sample();
        row.delete_cells(2, 3, Cell::default());
        assert_eq!(show(&row), "a  c   ");
        assert_no_half_pairs(&row);
    }

    #[test]
    fn oversized_counts_are_clipped() {
        let mut row = sample();
        row.insert_cells(5, 1000, Cell::default());
        assert_eq!(show(&row), "a世<b   ");
        row.delete_cells(1, 1000, Cell::default());
        assert_eq!(show(&row), "a      ");
        row.insert_cells(7, 1, Cell::default());
        row.delete_cells(7, 1, Cell::default());
        assert_eq!(show(&row), "a      ");
    }

    #[test]
    fn narrowing_through_a_pair_blanks_the_remaining_half() {
        let mut row = sample();
        row.set_cols(5);
        assert_eq!(show(&row), "a世<b ");
        row.set_cols(2);
        assert_eq!(show(&row), "a ");
        row.set_cols(4);
        assert_eq!(show(&row), "a   ");
        assert_no_half_pairs(&row);
    }

    #[test]
    fn widening_does_not_double_the_storage() {
        let mut row = Row::new(100);
        row.set_cols(101);
        assert!(row.cells.capacity() < 150);

        let mut row = Row::new(100);
        row.reset(101, Cell::default());
        assert!(row.cells.capacity() < 150);
    }

    #[test]
    fn erasing_to_the_end_clears_the_wrap_mark() {
        let mut row = sample();
        row.set_wrapped(true);
        row.erase(0..3, Cell::default());
        assert!(row.wrapped());
        row.erase(3..7, Cell::default());
        assert!(!row.wrapped());
    }
}
