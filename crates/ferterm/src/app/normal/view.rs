//! Which of the terminal's lines are on show, and so where on the screen a
//! point is.
//!
//! Normal mode keeps its places as [`Point`]s, which stay with the text they
//! are on while output arrives and the view moves. The window is told of
//! viewport cells, which stay with the screen. A [`View`] turns one into the
//! other, and nothing else does.

use std::ops::{Range, RangeInclusive};

use ferterm_core::{Point, Size, Span, Terminal};

use crate::app::frame::{Highlight, HighlightKind};
use crate::command::ScrollAmount;

/// Which way a scroll command moves the view. Up is towards older output.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scroll {
    Up,
    Down,
}

impl Scroll {
    /// How far a scroll of `amount` this way moves a view of `rows` rows, in
    /// lines as `Terminal::scroll_viewport` counts them: positive towards
    /// older output.
    pub fn lines(self, amount: ScrollAmount, rows: u16) -> i32 {
        let rows = i32::from(rows);
        let lines = match amount {
            ScrollAmount::Line => 1,
            ScrollAmount::HalfPage => (rows / 2).max(1),
            // One line stays in view, to read on from.
            ScrollAmount::Page => (rows - 1).max(1),
            // More than any terminal holds: the view stops at its end.
            ScrollAmount::All => i32::MAX,
        };
        match self {
            Scroll::Up => lines,
            Scroll::Down => -lines,
        }
    }
}

/// The viewport of a terminal as it was when asked: the lines on show.
#[derive(Clone, Debug)]
pub struct View {
    /// The number of the line on the top row.
    top: u64,
    size: Size,
    /// Where the top row can be scrolled to: from the oldest line held to
    /// the top of the live screen.
    tops: RangeInclusive<u64>,
}

impl View {
    /// The view `terminal` has now.
    pub fn of(terminal: &Terminal) -> View {
        let (held, size) = (terminal.lines(), terminal.size());
        // The lines held end with the rows of the live screen.
        let live = held.end.saturating_sub(u64::from(size.rows));
        View {
            top: terminal.viewport_top(),
            size,
            tops: held.start..=live.max(held.start),
        }
    }

    /// The numbers of the lines in view, top row first.
    pub fn lines(&self) -> Range<u64> {
        self.top..self.top + u64::from(self.size.rows)
    }

    /// The viewport cell that shows `point`, as (column, row). `None` when
    /// the point's line is not in view.
    pub fn cell(&self, point: Point) -> Option<(u16, u16)> {
        let row = point.line.checked_sub(self.top)?;
        let row = u16::try_from(row).ok()?;
        (row < self.size.rows).then_some((point.col, row))
    }

    /// The point that the viewport cell in column `col` of row `row` shows.
    pub fn point(&self, col: u16, row: u16) -> Point {
        Point::new(self.top + u64::from(row), col)
    }

    /// Adds to `runs` what draws the cells from `span.start` to `span.end`
    /// highlighted as `kind`: one run for each line of the span that is in
    /// view, reaching to the last column where the span goes on below.
    /// `span.start` must not come after `span.end`.
    pub fn highlight(&self, span: Span, kind: HighlightKind, runs: &mut Vec<Highlight>) {
        let last_col = self.size.cols.saturating_sub(1);
        let in_view = self.lines();
        let first = span.start.line.max(in_view.start);
        let last = span.end.line.min(in_view.end - 1);
        for line in first..=last {
            let from = if line == span.start.line {
                span.start.col
            } else {
                0
            };
            let to = if line == span.end.line {
                span.end.col
            } else {
                last_col
            };
            runs.push(Highlight {
                row: (line - self.top) as u16,
                cols: from..=to,
                kind,
            });
        }
    }

    /// How far the view has to scroll for `line` to be in it, by the least
    /// amount that does it: in lines as `Terminal::scroll_viewport` takes
    /// them, so positive towards older output. Zero when the line is in
    /// view already.
    pub fn scroll_to(&self, line: u64) -> i32 {
        let in_view = self.lines();
        let lines = |count: u64| i32::try_from(count).unwrap_or(i32::MAX);
        if line < in_view.start {
            lines(in_view.start - line)
        } else if line >= in_view.end {
            -lines(line - (in_view.end - 1))
        } else {
            0
        }
    }

    /// The view as it is once the terminal has been told to scroll by
    /// `lines`, and how far that takes it: less than `lines` where the
    /// oldest line held or the live screen is in the way, and nowhere while
    /// the shell uses the alternate screen.
    pub fn scrolled(&self, lines: i32) -> (View, i32) {
        let top = self.top.saturating_add_signed(-i64::from(lines));
        let top = top.clamp(*self.tops.start(), *self.tops.end());
        // No further than was asked for, so it fits.
        let moved = (self.top as i64 - top as i64) as i32;
        let view = View {
            top,
            ..self.clone()
        };
        (view, moved)
    }
}

#[cfg(test)]
mod tests {
    use super::super::testing::{numbered, terminal};
    use super::*;
    use crate::app::frame::HighlightKind::{Match, Selection};

    fn span(start: (u64, u16), end: (u64, u16)) -> Span {
        Span {
            start: Point::new(start.0, start.1),
            end: Point::new(end.0, end.1),
        }
    }

    fn run(row: u16, cols: RangeInclusive<u16>, kind: HighlightKind) -> Highlight {
        Highlight { row, cols, kind }
    }

    fn highlights(view: &View, span: Span, kind: HighlightKind) -> Vec<Highlight> {
        let mut runs = Vec::new();
        view.highlight(span, kind, &mut runs);
        runs
    }

    #[test]
    fn scroll_amounts_follow_the_height_of_the_view() {
        assert_eq!(Scroll::Up.lines(ScrollAmount::Line, 24), 1);
        assert_eq!(Scroll::Up.lines(ScrollAmount::HalfPage, 24), 12);
        assert_eq!(Scroll::Up.lines(ScrollAmount::Page, 24), 23);
        assert_eq!(Scroll::Down.lines(ScrollAmount::Line, 24), -1);
        assert_eq!(Scroll::Down.lines(ScrollAmount::HalfPage, 25), -12);
        assert_eq!(Scroll::Down.lines(ScrollAmount::Page, 25), -24);
        // The smallest view still scrolls.
        for amount in [
            ScrollAmount::Line,
            ScrollAmount::HalfPage,
            ScrollAmount::Page,
        ] {
            assert_eq!(Scroll::Up.lines(amount, 1), 1);
            assert_eq!(Scroll::Down.lines(amount, 1), -1);
        }
    }

    #[test]
    fn scrolling_by_all_goes_as_far_as_the_view_can() {
        assert_eq!(Scroll::Up.lines(ScrollAmount::All, 24), i32::MAX);
        assert_eq!(Scroll::Down.lines(ScrollAmount::All, 24), -i32::MAX);
        // Lines 0 to 99 on 24 rows: the view stops at the oldest line, and
        // at the live screen.
        let mut terminal = numbered(10, 24, 100);
        let view = View::of(&terminal);
        assert_eq!(view.lines(), 76..100);
        let (top, moved) = view.scrolled(Scroll::Up.lines(ScrollAmount::All, 24));
        assert_eq!((top.lines(), moved), (0..24, 76));
        terminal.scroll_viewport(Scroll::Up.lines(ScrollAmount::All, 24));
        assert_eq!(terminal.viewport_top(), 0);
        let (bottom, moved) =
            View::of(&terminal).scrolled(Scroll::Down.lines(ScrollAmount::All, 24));
        assert_eq!((bottom.lines(), moved), (76..100, -76));
    }

    #[test]
    fn a_point_in_view_is_the_cell_that_many_rows_below_the_top() {
        // Lines 0 to 9, of which the four rows show 6 to 9.
        let mut terminal = numbered(10, 4, 10);
        let view = View::of(&terminal);
        assert_eq!(view.lines(), 6..10);
        assert_eq!(view.cell(Point::new(6, 0)), Some((0, 0)));
        assert_eq!(view.cell(Point::new(9, 7)), Some((7, 3)));
        assert_eq!(view.cell(Point::new(5, 0)), None);
        assert_eq!(view.cell(Point::new(10, 0)), None);
        assert_eq!(view.cell(Point::new(u64::MAX, 0)), None);

        terminal.scroll_viewport(3);
        let view = View::of(&terminal);
        assert_eq!(view.lines(), 3..7);
        assert_eq!(view.cell(Point::new(6, 2)), Some((2, 3)));
        assert_eq!(view.cell(Point::new(7, 2)), None);
        assert_eq!(view.cell(Point::new(2, 2)), None);
    }

    #[test]
    fn a_cell_and_its_point_turn_into_each_other() {
        let mut terminal = numbered(10, 4, 10);
        terminal.scroll_viewport(2);
        let view = View::of(&terminal);
        assert_eq!(view.point(0, 0), Point::new(4, 0));
        for (col, row) in [(0, 0), (9, 0), (3, 2), (9, 3)] {
            assert_eq!(view.cell(view.point(col, row)), Some((col, row)));
        }
    }

    #[test]
    fn scrolling_to_a_line_is_the_least_that_shows_it() {
        let mut terminal = numbered(10, 4, 20);
        terminal.scroll_viewport(6);
        let view = View::of(&terminal);
        assert_eq!(view.lines(), 10..14);
        for line in 10..14 {
            assert_eq!(view.scroll_to(line), 0, "line {line}");
        }
        // A line above comes to the top row, one below to the bottom row.
        assert_eq!(view.scroll_to(9), 1);
        assert_eq!(view.scroll_to(0), 10);
        assert_eq!(view.scroll_to(14), -1);
        assert_eq!(view.scroll_to(19), -6);

        for line in [0, 9, 14, 19] {
            let mut terminal = numbered(10, 4, 20);
            terminal.scroll_viewport(6);
            terminal.scroll_viewport(view.scroll_to(line));
            let lines = View::of(&terminal).lines();
            assert!(lines.contains(&line), "{line} in {lines:?}");
            assert!(line == lines.start || line == lines.end - 1);
        }
    }

    #[test]
    fn a_scroll_stops_at_the_oldest_line_and_at_the_live_screen() {
        let mut terminal = numbered(10, 4, 20);
        terminal.scroll_viewport(6);
        let view = View::of(&terminal);
        let after = |lines: i32| {
            let (view, moved) = view.scrolled(lines);
            (view.lines(), moved)
        };
        assert_eq!(after(0), (10..14, 0));
        assert_eq!(after(3), (7..11, 3));
        assert_eq!(after(-2), (12..16, -2));
        assert_eq!(after(10), (0..4, 10));
        assert_eq!(after(11), (0..4, 10));
        assert_eq!(after(i32::MAX), (0..4, 10));
        assert_eq!(after(-6), (16..20, -6));
        assert_eq!(after(i32::MIN), (16..20, -6));

        // The terminal agrees.
        for lines in [3, -2, 11, i32::MAX, -6, i32::MIN] {
            let mut terminal = numbered(10, 4, 20);
            terminal.scroll_viewport(6);
            terminal.scroll_viewport(lines);
            assert_eq!(View::of(&terminal).lines(), after(lines).0, "{lines}");
        }
    }

    #[test]
    fn the_alternate_screen_does_not_scroll() {
        let mut terminal = numbered(10, 4, 20);
        terminal.advance(b"\x1b[?1049h");
        let view = View::of(&terminal);
        for lines in [5, -5] {
            let (after, moved) = view.scrolled(lines);
            assert_eq!((after.lines(), moved), (view.lines(), 0));
        }
    }

    #[test]
    fn a_span_on_one_row_is_one_run() {
        let terminal = terminal(10, 4, "");
        let view = View::of(&terminal);
        assert_eq!(
            highlights(&view, span((1, 2), (1, 5)), Match),
            [run(1, 2..=5, Match)]
        );
        assert_eq!(
            highlights(&view, span((3, 9), (3, 9)), Selection),
            [run(3, 9..=9, Selection)]
        );
    }

    #[test]
    fn a_span_over_several_rows_fills_the_rows_between_its_ends() {
        let terminal = terminal(10, 4, "");
        let view = View::of(&terminal);
        assert_eq!(
            highlights(&view, span((0, 7), (2, 3)), Selection),
            [
                run(0, 7..=9, Selection),
                run(1, 0..=9, Selection),
                run(2, 0..=3, Selection)
            ]
        );
    }

    #[test]
    fn only_the_part_of_a_span_that_is_in_view_is_highlighted() {
        // The four rows show lines 3 to 6.
        let mut terminal = numbered(10, 4, 10);
        terminal.scroll_viewport(3);
        let view = View::of(&terminal);
        assert_eq!(
            highlights(&view, span((1, 4), (4, 2)), Match),
            [run(0, 0..=9, Match), run(1, 0..=2, Match)]
        );
        assert_eq!(
            highlights(&view, span((5, 4), (8, 2)), Match),
            [run(2, 4..=9, Match), run(3, 0..=9, Match)]
        );
        assert_eq!(
            highlights(&view, span((0, 0), (u64::MAX, 0)), Match),
            [0, 1, 2, 3].map(|row| run(row, 0..=9, Match))
        );
        assert_eq!(highlights(&view, span((0, 0), (2, 9)), Match), []);
        assert_eq!(highlights(&view, span((7, 0), (9, 9)), Match), []);
    }
}
