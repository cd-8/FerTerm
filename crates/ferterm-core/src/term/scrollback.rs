//! The lines that have scrolled off the top of the main page.
//!
//! There are thousands of them and they no longer change, so they are kept
//! packed, as `packed` describes, and a reader is handed a line to read
//! rather than a row of cells.
//!
//! They are kept in blocks of a few hundred lines. A block takes a few
//! pieces of memory however many lines it has, and gives them back once
//! every one of its lines has left.

use std::collections::VecDeque;

use super::packed::{Line, Lines};
use super::row::Row;
use crate::Cell;

/// How many lines a block holds. The more it is, the fewer pieces of memory
/// a full history takes, and the more lines that have left are still held
/// in the oldest block.
const BLOCK: usize = 256;

/// A bounded history of lines, oldest first. Once it holds its limit, each new
/// line displaces the oldest. Every line is as wide as the history is told
/// that lines are.
pub(super) struct Scrollback {
    /// The lines, oldest first. Every block but the newest holds `BLOCK` of
    /// them.
    blocks: VecDeque<Lines>,
    /// How many lines at the start of the oldest block have left. Less than
    /// `BLOCK`.
    gone: usize,
    len: usize,
    limit: usize,
    cols: usize,
}

impl Scrollback {
    /// An empty history that keeps at most `limit` lines of `cols` cells.
    pub fn new(limit: usize, cols: usize) -> Self {
        Self {
            blocks: VecDeque::new(),
            gone: 0,
            len: 0,
            limit,
            cols,
        }
    }

    pub fn limit(&self) -> usize {
        self.limit
    }

    pub fn len(&self) -> usize {
        self.len
    }

    /// The line `index` places after the oldest.
    pub fn get(&self, index: usize) -> Option<Line<'_>> {
        if index >= self.len {
            return None;
        }
        let place = self.gone + index;
        self.blocks
            .get(place / BLOCK)?
            .get(place % BLOCK, self.cols)
    }

    /// Adds `row`, which must be as wide as the lines here are, as the
    /// newest line. The oldest line leaves if that is needed to make room.
    pub fn push(&mut self, row: &Row) {
        self.add(row);
    }

    /// Moves the line that `row` holds into history, as `push` adds it, and
    /// leaves `row` a row of `blank` cells to be written to again, as
    /// `Row::reset` does.
    pub fn take(&mut self, row: &mut Row, blank: Cell) {
        match self.add(row) {
            // What was not kept of the row is blank as it is.
            Some(kept) => row.blank_out(kept, blank),
            None => row.reset(self.cols, blank),
        }
    }

    /// Adds `row` as the newest line, if any lines are kept. Returns how
    /// many of its cells had to be kept for that, as `Lines::push` does.
    fn add(&mut self, row: &Row) -> Option<usize> {
        debug_assert_eq!(row.cells().len(), self.cols);
        if self.limit == 0 {
            return None;
        }
        if self.len == self.limit {
            self.gone += 1;
            self.len -= 1;
            if self.gone == BLOCK {
                self.blocks.pop_front();
                self.gone = 0;
            }
        }
        self.len += 1;
        match self.blocks.back_mut() {
            Some(newest) if newest.len() < BLOCK => Some(newest.push(row)),
            newest => {
                // The lines to come are likely to take what those before
                // them took, and a block that is given that much room from
                // the start need not move as it grows. The block that is
                // full takes no more lines and gives up what room it has
                // left.
                let mut block = match newest {
                    Some(full) => {
                        let next = Lines::with_room_of(full);
                        full.shrink_to_fit();
                        next
                    }
                    None => Lines::default(),
                };
                let kept = block.push(row);
                self.blocks.push_back(block);
                Some(kept)
            }
        }
    }

    /// Takes the newest line back out.
    pub fn pop(&mut self) -> Option<Row> {
        let mut row = Row::default();
        self.get(self.len.checked_sub(1)?)?.unpack(&mut row);
        self.len -= 1;
        if self.len == 0 {
            self.clear();
        } else if let Some(newest) = self.blocks.back_mut() {
            newest.pop();
            if newest.is_empty() {
                self.blocks.pop_back();
            }
        }
        Some(row)
    }

    /// Forgets every line and releases the memory they used.
    pub fn clear(&mut self) {
        self.blocks = VecDeque::new();
        self.gone = 0;
        self.len = 0;
    }

    /// Changes how wide the lines are. A line that was wider is cut off for
    /// good, as `Row::set_cols` cuts a row.
    pub fn set_cols(&mut self, cols: usize) {
        if cols < self.cols {
            for block in &mut self.blocks {
                block.narrow(cols);
            }
        }
        self.cols = cols;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(ch: char) -> Row {
        let mut row = Row::new(1);
        row.put(
            0,
            Cell {
                ch,
                ..Cell::default()
            },
        );
        row
    }

    fn first_char(line: Line<'_>) -> char {
        let mut row = Row::default();
        line.unpack(&mut row);
        row.cells()[0].ch
    }

    fn contents(history: &Scrollback) -> String {
        (0..history.len())
            .map(|i| first_char(history.get(i).unwrap()))
            .collect()
    }

    fn filled(limit: usize, lines: &str) -> Scrollback {
        let mut history = Scrollback::new(limit, 1);
        lines.chars().for_each(|ch| history.push(&row(ch)));
        history
    }

    #[test]
    fn keeps_the_newest_lines_up_to_the_limit() {
        let mut history = filled(3, "abc");
        assert_eq!(contents(&history), "abc");
        history.push(&row('d'));
        assert_eq!(contents(&history), "bcd");
        assert!(history.get(3).is_none());
    }

    #[test]
    fn pop_returns_the_newest_line() {
        let mut history = filled(3, "ab");
        assert_eq!(history.pop().unwrap().cells()[0].ch, 'b');
        assert_eq!(contents(&history), "a");
        assert_eq!(history.pop().unwrap().cells()[0].ch, 'a');
        assert!(history.pop().is_none());
        assert_eq!(history.len(), 0);
    }

    #[test]
    fn a_zero_limit_keeps_nothing() {
        let mut history = filled(0, "a");
        assert_eq!(history.len(), 0);
        assert!(history.get(0).is_none());
        assert!(history.pop().is_none());
    }

    #[test]
    fn taking_a_line_leaves_its_row_blank() {
        let red = Cell {
            bg: crate::Color::Indexed(1),
            ..Cell::default()
        };
        for limit in [0, 3] {
            for blank in [Cell::default(), red] {
                let mut history = Scrollback::new(limit, 4);
                let mut row = Row::new(4);
                row.put(1, Cell { ch: 'x', ..red });
                row.set_wrapped(true);
                history.take(&mut row, blank);
                assert_eq!(row.cells(), [blank; 4], "limit {limit}");
                assert!(!row.wrapped());
                assert_eq!(history.len(), limit.min(1));
            }
        }
    }

    /// A number in `0..bound` that is the same on every run.
    fn below(seed: &mut u64, bound: usize) -> usize {
        *seed = seed
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (*seed >> 33) as usize % bound
    }

    /// A row with a few characters on it, here and there and of more than
    /// one look.
    fn some_row(seed: &mut u64, cols: usize) -> Row {
        let mut row = Row::new(cols);
        for _ in 0..below(seed, 4) {
            let cell = Cell {
                ch: ['a', 'b', ' ', 'é'][below(seed, 4)],
                fg: [crate::Color::Default, crate::Color::Indexed(3)][below(seed, 2)],
                ..Cell::default()
            };
            match below(seed, 4) {
                0 => row.put_wide(below(seed, cols), Cell { ch: '世', ..cell }),
                _ => row.put(below(seed, cols), cell),
            }
        }
        row.set_wrapped(below(seed, 4) == 0);
        row
    }

    fn assert_holds(history: &Scrollback, rows: &VecDeque<Row>, index: usize, what: &str) {
        let mut row = Row::default();
        history.get(index).unwrap().unpack(&mut row);
        assert_eq!(row.cells(), rows[index].cells(), "line {index}, {what}");
        assert_eq!(row.wrapped(), rows[index].wrapped(), "line {index}, {what}");
    }

    #[test]
    fn a_history_holds_what_a_queue_of_rows_would() {
        for (seed, limit) in [(1, 0), (2, 1), (3, 2), (4, 7), (5, 300), (6, 700)] {
            let mut seed = seed;
            let mut cols = 6;
            let mut history = Scrollback::new(limit, cols);
            let mut rows: VecDeque<Row> = VecDeque::new();
            for step in 0..4000 {
                let what = format!("limit {limit}, step {step}");
                match below(&mut seed, 100) {
                    0..=84 => {
                        let mut row = some_row(&mut seed, cols);
                        rows.push_back(row.clone());
                        if below(&mut seed, 2) == 0 {
                            history.push(&row);
                        } else {
                            history.take(&mut row, Cell::default());
                            assert_eq!(row.cells(), Row::new(cols).cells(), "{what}");
                        }
                        if rows.len() > limit {
                            rows.pop_front();
                        }
                    }
                    85..=94 => {
                        let popped = history.pop();
                        let expected = rows.pop_back();
                        assert_eq!(popped.is_some(), expected.is_some(), "{what}");
                        if let (Some(popped), Some(expected)) = (popped, expected) {
                            assert_eq!(popped.cells(), expected.cells(), "{what}");
                            assert_eq!(popped.wrapped(), expected.wrapped(), "{what}");
                        }
                    }
                    95..=98 => {
                        cols = 1 + below(&mut seed, 9);
                        history.set_cols(cols);
                        rows.iter_mut().for_each(|row| row.set_cols(cols));
                    }
                    _ => {
                        // Only now and then, so that it gets to be long.
                        if below(&mut seed, 8) == 0 {
                            history.clear();
                            rows.clear();
                        }
                    }
                }

                assert_eq!(history.len(), rows.len(), "{what}");
                assert!(history.get(rows.len()).is_none(), "{what}");
                if !rows.is_empty() {
                    // The ends, where lines come and go, and one in between.
                    assert_holds(&history, &rows, 0, &what);
                    assert_holds(&history, &rows, rows.len() - 1, &what);
                    assert_holds(&history, &rows, below(&mut seed, rows.len()), &what);
                }
                if step % 500 == 0 {
                    (0..rows.len()).for_each(|index| assert_holds(&history, &rows, index, &what));
                }
            }
        }
    }
}
