//! The lines that have scrolled off the top of the main page.

use std::collections::VecDeque;

use super::row::Row;

/// A bounded history of lines, oldest first. Once it holds its limit, each new
/// line displaces the oldest.
pub(super) struct Scrollback {
    rows: VecDeque<Row>,
    limit: usize,
}

impl Scrollback {
    /// An empty history that keeps at most `limit` lines.
    pub fn new(limit: usize) -> Self {
        Self {
            rows: VecDeque::new(),
            limit,
        }
    }

    pub fn limit(&self) -> usize {
        self.limit
    }

    pub fn len(&self) -> usize {
        self.rows.len()
    }

    /// The line `index` places after the oldest.
    pub fn get(&self, index: usize) -> Option<&Row> {
        self.rows.get(index)
    }

    /// Adds `row` as the newest line. Returns the line that had to make room
    /// for it, if any, so that the caller can reuse its storage.
    pub fn push(&mut self, row: Row) -> Option<Row> {
        if self.limit == 0 {
            return Some(row);
        }
        let displaced = if self.rows.len() >= self.limit {
            self.rows.pop_front()
        } else {
            None
        };
        self.rows.push_back(row);
        displaced
    }

    /// Takes the newest line back out.
    pub fn pop(&mut self) -> Option<Row> {
        self.rows.pop_back()
    }

    /// Forgets every line and releases the memory they used.
    pub fn clear(&mut self) {
        self.rows = VecDeque::new();
    }

    pub fn set_cols(&mut self, cols: usize) {
        for row in &mut self.rows {
            row.set_cols(cols);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Cell;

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

    fn contents(history: &Scrollback) -> String {
        (0..history.len())
            .map(|i| history.get(i).unwrap().cells()[0].ch)
            .collect()
    }

    #[test]
    fn keeps_the_newest_lines_up_to_the_limit() {
        let mut history = Scrollback::new(3);
        assert!(history.push(row('a')).is_none());
        assert!(history.push(row('b')).is_none());
        assert!(history.push(row('c')).is_none());
        let displaced = history.push(row('d')).unwrap();
        assert_eq!(displaced.cells()[0].ch, 'a');
        assert_eq!(contents(&history), "bcd");
    }

    #[test]
    fn pop_returns_the_newest_line() {
        let mut history = Scrollback::new(3);
        history.push(row('a'));
        history.push(row('b'));
        assert_eq!(history.pop().unwrap().cells()[0].ch, 'b');
        assert_eq!(contents(&history), "a");
    }

    #[test]
    fn a_zero_limit_keeps_nothing() {
        let mut history = Scrollback::new(0);
        assert!(history.push(row('a')).is_some());
        assert_eq!(history.len(), 0);
        assert!(history.pop().is_none());
    }
}
