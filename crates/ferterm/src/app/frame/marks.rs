//! Which highlight each cell of the grid shows.

use ferterm_core::Size;

use super::Highlight;
use crate::render::HighlightKind;

/// The highlight a cell shows, if any.
pub type Mark = Option<HighlightKind>;

/// The highlight of every cell of a grid, as a list of runs makes it.
///
/// Runs may overlap, come in any order and reach outside the grid. Here that
/// is settled: every cell of the grid has the strongest highlight that covers
/// it. Two lists of runs that look the same give the same marks, so comparing
/// marks tells whether a row has to be repainted.
#[derive(Default)]
pub struct Marks {
    cols: usize,
    /// One row after another, `cols` cells to a row.
    cells: Vec<Mark>,
}

impl Marks {
    /// Replaces the marks with those `highlights` make on a grid of `grid`
    /// cells.
    pub fn set(&mut self, grid: Size, highlights: &[Highlight]) {
        let (cols, rows) = (usize::from(grid.cols), usize::from(grid.rows));
        self.cols = cols;
        self.cells.clear();
        self.cells.resize(cols * rows, None);
        for highlight in highlights {
            if highlight.cols.is_empty() {
                continue;
            }
            let row = usize::from(highlight.row) * cols;
            let first = usize::from(*highlight.cols.start());
            let end = (usize::from(*highlight.cols.end()) + 1).min(cols);
            // Nothing for a run that starts right of the grid or lies below
            // it. One that only ends right of it stops at the last column.
            let run = self.cells.get_mut(row + first..row + end);
            for mark in run.into_iter().flatten() {
                *mark = (*mark).max(Some(highlight.kind));
            }
        }
    }

    /// The marks of row `row`, one for each column of the grid. Empty for a
    /// row the grid does not have.
    pub fn row(&self, row: u16) -> &[Mark] {
        let start = usize::from(row) * self.cols;
        self.cells.get(start..start + self.cols).unwrap_or(&[])
    }
}

#[cfg(test)]
mod tests {
    use std::ops::RangeInclusive;

    use super::*;
    use crate::render::HighlightKind::{
        Chosen, CurrentMatch, Flash, Hinted, Label, LabelTyped, Listed, Match, Selection,
    };

    fn run(row: u16, cols: RangeInclusive<u16>, kind: HighlightKind) -> Highlight {
        Highlight { row, cols, kind }
    }

    /// The marks `highlights` make on a grid of 6 columns and 3 rows.
    fn marks(highlights: &[Highlight]) -> Marks {
        let mut marks = Marks::default();
        marks.set(Size::new(6, 3), highlights);
        marks
    }

    /// The rows of `marks`, a character to a cell.
    fn picture(marks: &Marks) -> Vec<String> {
        let letter = |mark: &Mark| match mark {
            None => '.',
            Some(Flash) => 'f',
            Some(Selection) => 's',
            Some(Match) => 'm',
            Some(CurrentMatch) => 'c',
            Some(Hinted) => 'h',
            Some(LabelTyped) => 't',
            Some(Label) => 'l',
            Some(Listed) => 'r',
            Some(Chosen) => 'x',
        };
        let rows = (0..3).map(|row| marks.row(row));
        rows.map(|row| row.iter().map(letter).collect()).collect()
    }

    #[test]
    fn a_run_marks_its_cells_from_its_first_column_to_its_last() {
        let marks = marks(&[run(0, 1..=3, Selection), run(2, 5..=5, Match)]);
        assert_eq!(picture(&marks), [".sss..", "......", ".....m"]);
    }

    #[test]
    fn the_strongest_highlight_shows_where_runs_overlap_in_whatever_order() {
        let runs = [
            run(1, 0..=5, Selection),
            run(1, 1..=3, Match),
            run(1, 2..=2, CurrentMatch),
        ];
        let orders = [
            [0, 1, 2],
            [0, 2, 1],
            [1, 0, 2],
            [1, 2, 0],
            [2, 0, 1],
            [2, 1, 0],
        ];
        for order in orders {
            let runs = order.map(|index| runs[index].clone());
            let expected = ["......", "smcmss", "......"];
            assert_eq!(picture(&marks(&runs)), expected, "{order:?}");
        }
    }

    /// What hint mode and a list count on: a label shows on the text it
    /// is put on, whatever else that text is, and a row of a list hides
    /// whatever is marked under it.
    #[test]
    fn a_label_shows_over_what_it_labels_and_a_list_over_everything() {
        let marks = marks(&[
            run(0, 0..=5, Selection),
            run(0, 2..=3, CurrentMatch),
            run(0, 1..=4, Hinted),
            run(0, 1..=1, LabelTyped),
            run(0, 2..=2, Label),
            run(1, 0..=5, Match),
            run(1, 0..=5, Listed),
            run(2, 0..=5, Label),
            run(2, 0..=5, Chosen),
            run(2, 0..=5, Listed),
        ]);
        assert_eq!(picture(&marks), ["stlhhs", "rrrrrr", "xxxxxx"]);
    }

    #[test]
    fn runs_are_cut_off_at_the_edges_of_the_grid() {
        let marks = marks(&[
            run(0, 4..=9, Selection),
            run(1, 0..=u16::MAX, Match),
            // Wholly outside: right of the grid, below it, and both.
            run(2, 6..=8, CurrentMatch),
            run(3, 0..=5, CurrentMatch),
            run(u16::MAX, u16::MAX..=u16::MAX, CurrentMatch),
        ]);
        assert_eq!(picture(&marks), ["....ss", "mmmmmm", "......"]);
    }

    #[test]
    fn a_run_without_cells_marks_nothing() {
        let backwards = RangeInclusive::new(4, 1);
        // A range that was iterated to its end still has its two ends.
        let mut spent = 2..=3;
        spent.by_ref().for_each(drop);
        let marks = marks(&[run(0, backwards, Match), run(1, spent, Match)]);
        assert_eq!(picture(&marks), ["......"; 3]);
    }

    #[test]
    fn runs_that_look_the_same_give_the_same_marks() {
        let whole = marks(&[run(1, 0..=5, Selection)]);
        let in_parts = marks(&[
            run(1, 3..=5, Selection),
            run(1, 0..=3, Selection),
            run(1, 2..=2, Selection),
        ]);
        assert_eq!(whole.row(1), in_parts.row(1));
    }

    #[test]
    fn setting_marks_again_forgets_the_old_ones_and_follows_the_grid() {
        let mut marks = marks(&[run(0, 0..=5, Selection)]);
        marks.set(Size::new(2, 2), &[run(1, 1..=1, Match)]);
        assert_eq!(marks.row(0), [None, None]);
        assert_eq!(marks.row(1), [None, Some(Match)]);
        assert!(marks.row(2).is_empty(), "a row below the grid has marks");
        assert!(Marks::default().row(0).is_empty());
    }
}
