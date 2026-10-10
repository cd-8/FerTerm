//! Searching the terminal's text from the cursor.
//!
//! A [`Search`] is what to look for and which way to go. It keeps no place
//! in the text: every jump and every set of highlights is looked up in the
//! terminal as it is then, so there is nothing here for new output to make
//! wrong. What counts as an occurrence is the core's business
//! (`Terminal::find`).

use ferterm_core::{Point, Terminal};

use super::view::View;
use crate::app::frame::{Highlight, HighlightKind};

/// Which way a search goes from the cursor, in reading order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    Forward,
    Backward,
}

impl Direction {
    pub fn reversed(self) -> Direction {
        match self {
            Direction::Forward => Direction::Backward,
            Direction::Backward => Direction::Forward,
        }
    }

    /// The character a prompt for a search this way starts with, which is
    /// also the key that opens it in vim.
    pub fn sign(self) -> char {
        match self {
            Direction::Forward => '/',
            Direction::Backward => '?',
        }
    }
}

/// Something to look for, and the way to go looking for it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Search {
    pub needle: String,
    pub direction: Direction,
}

impl Search {
    /// Where a cursor on `from` goes to for the next occurrence in the
    /// search's direction, or against it if `reversed`: the first cell of
    /// the nearest occurrence that starts after `from`, or before it when
    /// going backward. Past the last occurrence the search goes on from the
    /// first, and the other way round. `None` when there is no occurrence
    /// at all.
    ///
    /// This looks through everything the terminal holds, which takes a few
    /// milliseconds when scrollback is full: fine for a key press, too much
    /// for every event.
    pub fn jump(&self, reversed: bool, from: Point, terminal: &Terminal) -> Option<Point> {
        let direction = if reversed {
            self.direction.reversed()
        } else {
            self.direction
        };
        let found = terminal.find(&self.needle, terminal.lines());
        let mut starts = found.iter().map(|span| span.start);
        match direction {
            Direction::Forward => {
                let after = starts.clone().find(|&start| start > from);
                after.or_else(|| starts.next())
            }
            Direction::Backward => {
                let before = starts.clone().rev().find(|&start| start < from);
                before.or_else(|| starts.next_back())
            }
        }
    }

    /// Adds to `runs` the highlights of every occurrence that `view` shows
    /// any of: as the current match if `cursor` is on it, and as a match
    /// otherwise. Only the lines in view are looked through.
    pub fn highlight(
        &self,
        cursor: Point,
        view: &View,
        terminal: &Terminal,
        runs: &mut Vec<Highlight>,
    ) {
        // An occurrence that starts above the view reaches into it where
        // its line wrapped. It takes two cells a character at most, so it
        // starts no more than this many rows up.
        let cells = 2 * self.needle.chars().count() as u64;
        let reach = cells.div_ceil(u64::from(terminal.size().cols));
        let lines = view.lines();
        let lines = lines.start.saturating_sub(reach)..lines.end;
        for span in terminal.find(&self.needle, lines) {
            let kind = if (span.start..=span.end).contains(&cursor) {
                HighlightKind::CurrentMatch
            } else {
                HighlightKind::Match
            };
            view.highlight(span, kind, runs);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::ops::RangeInclusive;

    use super::super::testing::{numbered, terminal};
    use super::*;
    use crate::app::frame::HighlightKind::{CurrentMatch, Match};

    fn search(needle: &str, direction: Direction) -> Search {
        Search {
            needle: needle.to_owned(),
            direction,
        }
    }

    /// Where a forward search for `needle` jumps from the given line and
    /// column, as line and column.
    fn next(terminal: &Terminal, needle: &str, from: (u64, u16)) -> Option<(u64, u16)> {
        jump(terminal, &search(needle, Direction::Forward), false, from)
    }

    /// The same for a backward search.
    fn previous(terminal: &Terminal, needle: &str, from: (u64, u16)) -> Option<(u64, u16)> {
        jump(terminal, &search(needle, Direction::Backward), false, from)
    }

    fn jump(
        terminal: &Terminal,
        search: &Search,
        reversed: bool,
        from: (u64, u16),
    ) -> Option<(u64, u16)> {
        let to = search.jump(reversed, Point::new(from.0, from.1), terminal)?;
        Some((to.line, to.col))
    }

    fn run(row: u16, cols: RangeInclusive<u16>, kind: HighlightKind) -> Highlight {
        Highlight { row, cols, kind }
    }

    /// The highlights of a search for `needle` in what `terminal` shows,
    /// with the cursor on the given line and column.
    fn highlights(terminal: &Terminal, needle: &str, cursor: (u64, u16)) -> Vec<Highlight> {
        let mut runs = Vec::new();
        search(needle, Direction::Forward).highlight(
            Point::new(cursor.0, cursor.1),
            &View::of(terminal),
            terminal,
            &mut runs,
        );
        runs
    }

    #[test]
    fn a_forward_search_goes_to_the_nearest_occurrence_after_the_cursor() {
        // one two one
        // 01234567890
        let terminal = terminal(20, 3, "one two one\r\ntwo one");
        assert_eq!(next(&terminal, "one", (0, 3)), Some((0, 8)));
        assert_eq!(next(&terminal, "one", (0, 8)), Some((1, 4)));
        // An occurrence the cursor is on does not count, wherever on it.
        assert_eq!(next(&terminal, "one", (0, 0)), Some((0, 8)));
        assert_eq!(next(&terminal, "one", (0, 1)), Some((0, 8)));
        assert_eq!(next(&terminal, "two", (0, 0)), Some((0, 4)));
    }

    #[test]
    fn a_backward_search_goes_to_the_nearest_occurrence_before_the_cursor() {
        let terminal = terminal(20, 3, "one two one\r\ntwo one");
        assert_eq!(previous(&terminal, "one", (1, 4)), Some((0, 8)));
        assert_eq!(previous(&terminal, "one", (1, 9)), Some((1, 4)));
        assert_eq!(previous(&terminal, "one", (0, 8)), Some((0, 0)));
        // From the middle of an occurrence, its start is before the cursor.
        assert_eq!(previous(&terminal, "one", (0, 9)), Some((0, 8)));
    }

    #[test]
    fn a_search_wraps_round_at_the_ends() {
        let terminal = terminal(20, 3, "one two one\r\ntwo one");
        assert_eq!(next(&terminal, "one", (1, 4)), Some((0, 0)));
        assert_eq!(next(&terminal, "one", (2, 0)), Some((0, 0)));
        assert_eq!(previous(&terminal, "one", (0, 0)), Some((1, 4)));
        assert_eq!(previous(&terminal, "two", (0, 2)), Some((1, 0)));
        // The only occurrence there is, from on it.
        assert_eq!(next(&terminal, "e t", (0, 2)), Some((0, 2)));
        assert_eq!(previous(&terminal, "e t", (0, 2)), Some((0, 2)));
    }

    #[test]
    fn a_reversed_jump_goes_the_other_way() {
        let terminal = terminal(20, 3, "one two one\r\ntwo one");
        let forward = search("one", Direction::Forward);
        assert_eq!(jump(&terminal, &forward, false, (0, 8)), Some((1, 4)));
        assert_eq!(jump(&terminal, &forward, true, (0, 8)), Some((0, 0)));
        let backward = search("one", Direction::Backward);
        assert_eq!(jump(&terminal, &backward, false, (0, 8)), Some((0, 0)));
        assert_eq!(jump(&terminal, &backward, true, (0, 8)), Some((1, 4)));
    }

    #[test]
    fn what_is_not_there_is_not_jumped_to() {
        let terminal = terminal(20, 3, "one two one\r\ntwo one");
        assert_eq!(next(&terminal, "three", (0, 0)), None);
        assert_eq!(previous(&terminal, "three", (1, 0)), None);
        assert_eq!(next(&terminal, "", (0, 0)), None);
    }

    #[test]
    fn a_search_reaches_into_scrollback() {
        // `line-0` to `line-29`, of which the four rows show the last.
        let terminal = numbered(10, 4, 30);
        assert_eq!(previous(&terminal, "line-7", (29, 0)), Some((7, 0)));
        assert_eq!(next(&terminal, "line-1", (20, 0)), Some((1, 0)));
        assert_eq!(next(&terminal, "line-1", (1, 0)), Some((10, 0)));
    }

    #[test]
    fn occurrences_in_view_are_highlighted_and_the_one_under_the_cursor_is_current() {
        let terminal = terminal(20, 3, "one two one\r\ntwo one");
        assert_eq!(
            highlights(&terminal, "one", (0, 8)),
            [
                run(0, 0..=2, Match),
                run(0, 8..=10, CurrentMatch),
                run(1, 4..=6, Match)
            ]
        );
        // Anywhere on it, and nowhere else.
        let current = |cursor| {
            let runs = highlights(&terminal, "one", cursor);
            runs.iter().filter(|run| run.kind == CurrentMatch).count()
        };
        assert_eq!(current((0, 9)), 1);
        assert_eq!(current((0, 10)), 1);
        assert_eq!(current((0, 11)), 0);
        assert_eq!(current((0, 7)), 0);
        assert_eq!(current((2, 0)), 0);
        assert_eq!(highlights(&terminal, "three", (0, 0)), []);
    }

    #[test]
    fn only_occurrences_in_view_are_highlighted() {
        // The four rows show `line-13` to `line-16`.
        let mut terminal = numbered(10, 4, 30);
        terminal.scroll_viewport(13);
        assert_eq!(
            highlights(&terminal, "line-1", (0, 0)),
            [0, 1, 2, 3].map(|row| run(row, 0..=5, Match))
        );
        assert_eq!(
            highlights(&terminal, "-14", (14, 5)),
            [run(1, 4..=6, CurrentMatch)]
        );
        assert_eq!(highlights(&terminal, "line-2", (0, 0)), []);
    }

    #[test]
    fn an_occurrence_that_wraps_is_highlighted_on_each_of_its_rows() {
        // `abcde`, `fghij`, `kl`: one line of text.
        let terminal = terminal(5, 4, "abcdefghijkl");
        assert_eq!(
            highlights(&terminal, "defghijk", (1, 2)),
            [
                run(0, 3..=4, CurrentMatch),
                run(1, 0..=4, CurrentMatch),
                run(2, 0..=0, CurrentMatch)
            ]
        );
    }

    #[test]
    fn an_occurrence_that_starts_above_the_view_shows_where_it_reaches_in() {
        // Three rows of one line of text in scrollback, then the screen.
        let mut terminal = terminal(5, 2, "abcdefghijklmno\r\n\r\n\r\n");
        assert_eq!(terminal.lines(), 0..6);
        terminal.scroll_viewport(2);
        assert_eq!(View::of(&terminal).lines(), 2..4);
        assert_eq!(
            highlights(&terminal, "cdefghijklm", (5, 0)),
            [run(0, 0..=2, Match)]
        );
        assert_eq!(
            highlights(&terminal, "ijkl", (5, 0)),
            [run(0, 0..=1, Match)]
        );
        // One that ends above the view does not.
        assert_eq!(highlights(&terminal, "cdefghij", (5, 0)), []);
    }

    #[test]
    fn a_double_width_occurrence_is_highlighted_on_all_its_cells() {
        // `a` in column 0, `世` in 1 and 2, `界` in 3 and 4.
        let terminal = terminal(10, 1, "a世界b");
        assert_eq!(
            highlights(&terminal, "世界", (0, 3)),
            [run(0, 1..=4, CurrentMatch)]
        );
    }
}
