//! The panes of one tab and the splits that arrange them.
//!
//! A tab starts as one pane. A split divides a pane in two, and either half
//! can be divided again, so what a tab holds is a tree: a pane at every
//! leaf, and at every fork a split with one side above or on the left and
//! one side below or on the right.
//!
//! ```text
//! split, side by side                  ┌─────┬─────┐
//! ├─ pane 0                            │     │  1  │
//! └─ split, one above the other        │  0  ├─────┤
//!    ├─ pane 1                         │     │  2  │
//!    └─ pane 2                         └─────┴─────┘
//! ```
//!
//! The tree is what is kept, and not the rectangles it leads to, because of
//! what closing takes. The split that a pane is a side of says who gets its
//! space, and the tree without that split is a tree again, with nothing to
//! patch up. Rectangles would have to be searched for neighbours that
//! together fill the hole. Cells come out of the tree a level at a time,
//! each split dividing what it was given, so the areas cannot overlap or
//! leave a gap however the numbers round.
//!
//! A split holds a proportion and never a number of cells. The cells are
//! worked out from the proportions whenever they are asked for
//! ([`Splits::layout`]), for the grid there is at that moment, and are not
//! remembered.

use std::mem;

use ferterm_core::Size;

use super::{Layout, Separator};
use crate::app::area::Area;
use crate::app::pane::PaneId;
use crate::command::Axis;

/// What the share of a split is counted in: a side that got all of the space
/// would have a share of `WHOLE`.
const WHOLE: u32 = 1 << 16;
const HALF: u32 = WHOLE / 2;

/// The panes of one tab, arranged by splits. There is always at least one.
#[derive(Clone, Debug)]
pub struct Splits {
    root: Node,
}

/// A pane, or two parts of the tree with a line between them.
#[derive(Clone, Debug)]
enum Node {
    Pane(PaneId),
    Split(Box<Split>),
}

#[derive(Clone, Debug)]
struct Split {
    /// The way the line between the two sides runs.
    axis: Axis,
    /// How much of the space the first side gets, in `WHOLE`ths: the
    /// separator comes off first, and the second side gets the rest. Every
    /// split is made with half. Moving the line of a split, which no
    /// command does yet, would be a change to this number and to nothing
    /// else.
    share: u32,
    /// The side above the line, or to the left of it.
    first: Node,
    /// The side below the line, or to the right of it.
    second: Node,
}

impl Splits {
    /// One pane, with all of the space.
    pub fn new(pane: PaneId) -> Splits {
        Splits {
            root: Node::Pane(pane),
        }
    }

    /// Divides `pane` in two by a line along `axis`. `pane` keeps the half
    /// above the line or to the left of it and `new` gets the other; no
    /// other pane moves.
    ///
    /// Does nothing if `pane` is not held. `new` must not be.
    pub fn split(&mut self, pane: PaneId, axis: Axis, new: PaneId) {
        if let Some(leaf) = self.root.leaf_mut(pane) {
            *leaf = Node::Split(Box::new(Split {
                axis,
                share: HALF,
                first: Node::Pane(pane),
                second: Node::Pane(new),
            }));
        }
    }

    /// Takes `pane` out and gives its space to the other side of the split
    /// it was a side of, which is taken back with it.
    ///
    /// Returns false and changes nothing if `pane` is not held, or is the
    /// only pane.
    pub fn remove(&mut self, pane: PaneId) -> bool {
        self.root.remove(pane)
    }

    pub fn holds(&self, pane: PaneId) -> bool {
        self.root.holds(pane)
    }

    /// Every pane, a split's side above or on the left before its other
    /// side.
    pub fn panes(&self) -> Vec<PaneId> {
        let mut panes = Vec::new();
        self.root.list(&mut panes);
        panes
    }

    /// Where each pane goes in a grid of `grid` cells, by the rules that
    /// [`Layout`] sets out.
    pub fn layout(&self, grid: Size) -> Layout {
        let mut layout = Layout::default();
        // From here down every area has cells: a split never hands a side
        // an area without any.
        if grid.cols > 0 && grid.rows > 0 {
            self.root.place(Area::of(grid), &mut layout);
        }
        layout
    }
}

impl Node {
    fn is(&self, pane: PaneId) -> bool {
        matches!(self, Node::Pane(held) if *held == pane)
    }

    fn holds(&self, pane: PaneId) -> bool {
        match self {
            Node::Pane(held) => *held == pane,
            Node::Split(split) => split.first.holds(pane) || split.second.holds(pane),
        }
    }

    fn list(&self, panes: &mut Vec<PaneId>) {
        match self {
            Node::Pane(pane) => panes.push(*pane),
            Node::Split(split) => {
                split.first.list(panes);
                split.second.list(panes);
            }
        }
    }

    /// The leaf that is `pane`.
    fn leaf_mut(&mut self, pane: PaneId) -> Option<&mut Node> {
        match self {
            Node::Pane(held) if *held == pane => Some(self),
            Node::Pane(_) => None,
            Node::Split(split) => {
                let Split { first, second, .. } = &mut **split;
                first.leaf_mut(pane).or_else(|| second.leaf_mut(pane))
            }
        }
    }

    /// Puts, in place of the split that `pane` is a side of, the other side
    /// of that split. Returns false if there is no such split below this
    /// node.
    fn remove(&mut self, pane: PaneId) -> bool {
        let Node::Split(split) = self else {
            return false;
        };
        let other = if split.first.is(pane) {
            &mut split.second
        } else if split.second.is(pane) {
            &mut split.first
        } else {
            return split.first.remove(pane) || split.second.remove(pane);
        };
        // What is left behind goes with the split.
        *self = mem::replace(other, Node::Pane(pane));
        true
    }

    /// The fewest columns, if `axis` is vertical, or rows, if it is
    /// horizontal, in which every pane below this node has a cell. That is
    /// the cells a line along `axis` divides.
    fn least(&self, axis: Axis) -> u32 {
        match self {
            Node::Pane(_) => 1,
            Node::Split(split) => {
                let (first, second) = (split.first.least(axis), split.second.least(axis));
                if split.axis == axis {
                    first + 1 + second
                } else {
                    first.max(second)
                }
            }
        }
    }

    /// Adds to `layout` the panes below this node that have room in `area`,
    /// and the separators between them. `area` must have cells, and is
    /// tiled.
    fn place(&self, area: Area, layout: &mut Layout) {
        let split = match self {
            Node::Pane(pane) => return layout.panes.push((*pane, area)),
            Node::Split(split) => split,
        };
        let axis = split.axis;
        let cells = match axis {
            Axis::Vertical => area.cols,
            Axis::Horizontal => area.rows,
        };
        let least = (split.first.least(axis), split.second.least(axis));
        let (first, second) = share_out(cells, split.share, least);
        split.first.place(strip(area, axis, 0, first), layout);
        if let Some(second) = second {
            let line = strip(area, axis, first, 1);
            let rest = strip(area, axis, first + 1, second);
            layout.separators.push(Separator { area: line, axis });
            split.second.place(rest, layout);
        }
    }
}

/// The part of `area` that a line along `axis` cuts off: `count` columns
/// from column `from` of the area on if the line is vertical, and as many
/// rows from that row on if it is horizontal.
fn strip(area: Area, axis: Axis, from: u16, count: u16) -> Area {
    match axis {
        Axis::Vertical => Area {
            col: area.col + from,
            cols: count,
            ..area
        },
        Axis::Horizontal => Area {
            row: area.row + from,
            rows: count,
            ..area
        },
    }
}

/// Shares the `cells` columns or rows of a split out between its two sides
/// and its separator, as [`Layout`] describes. Returns how many the first
/// side gets, which is at least one, and how many the second does, or `None`
/// if it is left out: there is no separator then, and the first side has
/// them all.
///
/// `share` is the first side's, in `WHOLE`ths, and `least` is the fewest
/// cells that the first and the second side can show all their panes in.
/// `cells` must not be zero.
fn share_out(cells: u16, share: u32, least: (u32, u32)) -> (u16, Option<u16>) {
    let (least_first, least_second) = least;
    let cells = u32::from(cells);
    let first = if cells > least_first + least_second {
        // Room for every pane: the share decides, as far as it leaves both
        // sides what they need.
        let free = cells - 1;
        let fair = (u64::from(free) * u64::from(share) + u64::from(WHOLE / 2)) / u64::from(WHOLE);
        (fair as u32).clamp(least_first, free - least_second)
    } else if cells > least_first + 1 {
        // Room for the first side, a separator and some of the second.
        least_first
    } else {
        cells
    };
    // Neither is more than `cells`, which came in as a `u16`.
    let second = cells.checked_sub(first + 1).map(|second| second as u16);
    (first as u16, second)
}

#[cfg(test)]
mod tests {
    use super::super::testing::{Dice, picture};
    use super::*;
    use crate::command::Axis::{Horizontal, Vertical};

    fn pane(number: u32) -> PaneId {
        PaneId(number)
    }

    /// Pane 0 with `steps` made in turn. A step is the pane to divide, the
    /// line to divide it by and the pane that gets the second half.
    fn splits(steps: &[(u32, Axis, u32)]) -> Splits {
        let mut splits = Splits::new(pane(0));
        for &(divided, axis, new) in steps {
            splits.split(pane(divided), axis, pane(new));
        }
        splits
    }

    /// Two columns, the left one of two panes and the right one of three.
    ///
    /// ```text
    /// 0000|1111
    /// 0000|1111
    /// 0000|1111
    /// ----|----
    /// 2222|3333
    /// 2222|----
    /// 2222|4444
    /// ```
    fn five() -> Splits {
        splits(&[
            (0, Vertical, 1),
            (0, Horizontal, 2),
            (1, Horizontal, 3),
            (3, Horizontal, 4),
        ])
    }

    /// The picture of `splits` in a grid of `cols` by `rows` cells, which
    /// they are checked to tile.
    fn drawn(splits: &Splits, cols: u16, rows: u16) -> Vec<String> {
        let grid = Size::new(cols, rows);
        picture(&splits.layout(grid), grid)
    }

    /// The one row of the picture of `splits` in a grid `cols` wide.
    fn row(splits: &Splits, cols: u16) -> String {
        drawn(splits, cols, 1).remove(0)
    }

    // Splitting.

    #[test]
    fn one_pane_takes_the_whole_grid() {
        let splits = Splits::new(pane(7));
        let layout = splits.layout(Size::new(80, 24));
        assert_eq!(layout.panes, [(pane(7), Area::new(0, 0, 80, 24))]);
        assert_eq!(layout.separators, []);
        assert_eq!(drawn(&splits, 3, 2), ["777", "777"]);
    }

    #[test]
    fn a_vertical_line_puts_the_new_pane_on_the_right() {
        let splits = splits(&[(0, Vertical, 1)]);
        assert_eq!(drawn(&splits, 9, 2), ["0000|1111", "0000|1111"]);
    }

    #[test]
    fn a_horizontal_line_puts_the_new_pane_below() {
        let splits = splits(&[(0, Horizontal, 1)]);
        assert_eq!(drawn(&splits, 2, 5), ["00", "00", "--", "11", "11"]);
    }

    #[test]
    fn the_side_above_or_on_the_left_keeps_the_odd_cell() {
        assert_eq!(row(&splits(&[(0, Vertical, 1)]), 8), "0000|111");
        assert_eq!(
            drawn(&splits(&[(0, Horizontal, 1)]), 1, 4),
            ["0", "0", "-", "1"]
        );
    }

    #[test]
    fn either_half_can_be_split_again() {
        let mut splits = splits(&[(0, Vertical, 1), (1, Horizontal, 2)]);
        assert_eq!(
            drawn(&splits, 9, 5),
            [
                "0000|1111",
                "0000|1111",
                "0000|----",
                "0000|2222",
                "0000|2222"
            ]
        );
        splits.split(pane(2), Vertical, pane(3));
        splits.split(pane(0), Horizontal, pane(4));
        assert_eq!(
            drawn(&splits, 9, 5),
            [
                "0000|1111",
                "0000|1111",
                "----|----",
                "4444|22|3",
                "4444|22|3"
            ]
        );
    }

    #[test]
    fn a_separator_is_as_long_as_the_sides_it_is_between() {
        let splits = splits(&[(0, Vertical, 1), (1, Horizontal, 2)]);
        let layout = splits.layout(Size::new(9, 5));
        assert_eq!(
            layout.panes,
            [
                (pane(0), Area::new(0, 0, 4, 5)),
                (pane(1), Area::new(5, 0, 4, 2)),
                (pane(2), Area::new(5, 3, 4, 2)),
            ]
        );
        assert_eq!(
            layout.separators,
            [
                Separator {
                    area: Area::new(4, 0, 1, 5),
                    axis: Vertical
                },
                Separator {
                    area: Area::new(5, 2, 4, 1),
                    axis: Horizontal
                },
            ]
        );
        assert_eq!(layout.area(pane(2)), Some(Area::new(5, 3, 4, 2)));
        assert_eq!(layout.area(pane(3)), None);
    }

    #[test]
    fn a_split_halves_its_pane_and_leaves_the_others_where_they_were() {
        let grid = Size::new(80, 24);
        let mut splits = splits(&[(0, Vertical, 1), (1, Horizontal, 2)]);
        let before = splits.layout(grid);
        assert_eq!(before.area(pane(0)), Some(Area::new(0, 0, 40, 24)));
        assert_eq!(before.area(pane(1)), Some(Area::new(41, 0, 39, 12)));
        assert_eq!(before.area(pane(2)), Some(Area::new(41, 13, 39, 11)));

        splits.split(pane(1), Vertical, pane(3));
        let after = splits.layout(grid);
        assert_eq!(after.area(pane(1)), Some(Area::new(41, 0, 19, 12)));
        assert_eq!(after.area(pane(3)), Some(Area::new(61, 0, 19, 12)));
        assert!(after.separators.contains(&Separator {
            area: Area::new(60, 0, 1, 12),
            axis: Vertical
        }));
        for other in [pane(0), pane(2)] {
            assert_eq!(after.area(other), before.area(other), "{other:?}");
        }

        splits.split(pane(0), Horizontal, pane(4));
        let last = splits.layout(grid);
        assert_eq!(last.area(pane(0)), Some(Area::new(0, 0, 40, 12)));
        assert_eq!(last.area(pane(4)), Some(Area::new(0, 13, 40, 11)));
        for other in [pane(1), pane(2), pane(3)] {
            assert_eq!(last.area(other), after.area(other), "{other:?}");
        }
    }

    #[test]
    fn splitting_a_pane_that_is_not_held_does_nothing() {
        let mut splits = splits(&[(0, Vertical, 1)]);
        splits.split(pane(5), Horizontal, pane(6));
        assert_eq!(splits.panes(), [pane(0), pane(1)]);
        assert_eq!(row(&splits, 9), "0000|1111");
    }

    #[test]
    fn panes_are_listed_a_first_side_before_its_second() {
        let splits = five();
        assert_eq!(splits.panes(), [0, 2, 1, 3, 4].map(pane));
        for number in 0..5 {
            assert!(splits.holds(pane(number)));
        }
        assert!(!splits.holds(pane(5)));
    }

    // Removing.

    #[test]
    fn the_other_side_of_a_split_takes_over_from_a_pane_removed() {
        for axis in [Vertical, Horizontal] {
            for (removed, left) in [(0, "1"), (1, "0")] {
                let mut splits = splits(&[(0, axis, 1)]);
                assert!(splits.remove(pane(removed)));
                assert_eq!(drawn(&splits, 1, 1), [left]);
                assert_eq!(splits.layout(Size::new(9, 5)).separators, []);
            }
        }
    }

    #[test]
    fn a_pane_can_be_removed_from_anywhere() {
        let whole = [
            "0000|1111",
            "0000|1111",
            "0000|1111",
            "----|----",
            "2222|3333",
            "2222|----",
            "2222|4444",
        ];
        assert_eq!(drawn(&five(), 9, 7), whole);

        // The left column is one pane: what is left of its two.
        for (removed, left) in [(0, "2222"), (2, "0000")] {
            let mut splits = five();
            assert!(splits.remove(pane(removed)));
            let right = ["1111", "1111", "1111", "----", "3333", "----", "4444"];
            let expected = right.map(|right| format!("{left}|{right}"));
            assert_eq!(drawn(&splits, 9, 7), expected, "without {removed}");
        }

        // The right column is two panes, which share it in half.
        let left = ["0000", "0000", "0000", "----", "2222", "2222", "2222"];
        for (removed, upper, lower) in [(1, '3', '4'), (3, '1', '4'), (4, '1', '3')] {
            let mut splits = five();
            assert!(splits.remove(pane(removed)));
            let right = [upper, upper, upper, '-', lower, lower, lower];
            let right = right.map(|mark| mark.to_string().repeat(4));
            let expected: Vec<String> = (0..7)
                .map(|row| format!("{}|{}", left[row], right[row]))
                .collect();
            assert_eq!(drawn(&splits, 9, 7), expected, "without {removed}");
        }
    }

    #[test]
    fn a_side_that_loses_all_its_panes_is_gone() {
        let mut splits = five();
        assert!(splits.remove(pane(0)));
        assert!(splits.remove(pane(2)));
        assert_eq!(
            drawn(&splits, 9, 7),
            [
                "111111111",
                "111111111",
                "111111111",
                "---------",
                "333333333",
                "---------",
                "444444444"
            ]
        );
        assert_eq!(splits.panes(), [1, 3, 4].map(pane));
        for removed in [3, 1] {
            assert!(splits.remove(pane(removed)));
        }
        assert_eq!(drawn(&splits, 9, 2), ["444444444", "444444444"]);
    }

    #[test]
    fn removing_the_pane_a_split_made_takes_the_split_back() {
        let grid = Size::new(31, 17);
        for divided in 0..5 {
            for axis in [Vertical, Horizontal] {
                let mut splits = five();
                let before = splits.layout(grid);
                splits.split(pane(divided), axis, pane(9));
                assert_ne!(splits.layout(grid), before);
                assert!(splits.remove(pane(9)));
                assert_eq!(splits.layout(grid), before, "{divided} by {axis:?}");
            }
        }
    }

    #[test]
    fn the_only_pane_and_a_pane_not_held_stay() {
        let mut one = Splits::new(pane(0));
        assert!(!one.remove(pane(0)));
        assert!(!one.remove(pane(1)));
        assert_eq!(one.panes(), [pane(0)]);

        let mut splits = five();
        assert!(!splits.remove(pane(5)));
        assert_eq!(splits.panes().len(), 5);
    }

    // Sharing the cells out.

    #[test]
    fn a_split_shares_its_cells_in_half_around_a_separator() {
        assert_eq!(share_out(9, HALF, (1, 1)), (4, Some(4)));
        assert_eq!(share_out(8, HALF, (1, 1)), (4, Some(3)));
        assert_eq!(share_out(3, HALF, (1, 1)), (1, Some(1)));
        assert_eq!(share_out(u16::MAX, HALF, (1, 1)), (32767, Some(32767)));
    }

    #[test]
    fn a_share_other_than_half_is_followed_too() {
        assert_eq!(share_out(10, WHOLE / 3, (1, 1)), (3, Some(6)));
        assert_eq!(share_out(10, WHOLE / 4 * 3, (1, 1)), (7, Some(2)));
        // Even to where it would leave a side nothing.
        assert_eq!(share_out(10, 0, (1, 1)), (1, Some(8)));
        assert_eq!(share_out(10, WHOLE, (1, 1)), (8, Some(1)));
    }

    #[test]
    fn the_line_moves_to_leave_each_side_what_its_panes_need() {
        assert_eq!(share_out(9, HALF, (1, 5)), (3, Some(5)));
        assert_eq!(share_out(9, HALF, (7, 1)), (7, Some(1)));
        assert_eq!(share_out(9, HALF, (4, 4)), (4, Some(4)));
        assert_eq!(share_out(20, HALF, (3, 12)), (7, Some(12)));
    }

    #[test]
    fn without_room_for_both_sides_the_first_is_fitted_first() {
        // The second side gets what is over, when that is a cell or more
        // beyond the separator.
        assert_eq!(share_out(8, HALF, (3, 5)), (3, Some(4)));
        assert_eq!(share_out(5, HALF, (3, 5)), (3, Some(1)));
        // Otherwise the first side has it all.
        assert_eq!(share_out(4, HALF, (3, 5)), (4, None));
        assert_eq!(share_out(3, HALF, (3, 5)), (3, None));
        assert_eq!(share_out(2, HALF, (3, 5)), (2, None));
        assert_eq!(share_out(2, HALF, (1, 1)), (2, None));
        assert_eq!(share_out(1, HALF, (1, 1)), (1, None));
    }

    // Grids of every size.

    #[test]
    fn every_pane_has_a_cell_as_soon_as_the_grid_has_room() {
        // Half, a quarter and a quarter, were there room to follow that.
        let wide_first = splits(&[(0, Vertical, 1), (1, Vertical, 2)]);
        assert_eq!(row(&wide_first, 5), "0|1|2");
        assert_eq!(row(&wide_first, 6), "00|1|2");
        assert_eq!(row(&wide_first, 7), "000|1|2");
        assert_eq!(row(&wide_first, 9), "0000|11|2");

        let wide_last = splits(&[(0, Vertical, 2), (0, Vertical, 1)]);
        assert_eq!(row(&wide_last, 5), "0|1|2");
        assert_eq!(row(&wide_last, 6), "0|1|22");
        assert_eq!(row(&wide_last, 8), "00|1|222");

        let stacked = splits(&[(0, Horizontal, 1), (1, Horizontal, 2)]);
        assert_eq!(drawn(&stacked, 1, 5), ["0", "-", "1", "-", "2"]);
    }

    #[test]
    fn a_grid_without_room_leaves_out_the_panes_below_and_on_the_right() {
        let wide_first = splits(&[(0, Vertical, 1), (1, Vertical, 2)]);
        assert_eq!(row(&wide_first, 4), "0|11");
        assert_eq!(row(&wide_first, 3), "0|1");
        assert_eq!(row(&wide_first, 2), "00");
        assert_eq!(row(&wide_first, 1), "0");

        let wide_last = splits(&[(0, Vertical, 2), (0, Vertical, 1)]);
        assert_eq!(row(&wide_last, 4), "00|1");
        assert_eq!(row(&wide_last, 3), "0|1");
        assert_eq!(row(&wide_last, 2), "00");
        assert_eq!(row(&wide_last, 1), "0");

        // Too few rows on one side of a line are that side's alone.
        let columns = splits(&[(0, Vertical, 1), (1, Horizontal, 2)]);
        assert_eq!(drawn(&columns, 3, 3), ["0|1", "0|-", "0|2"]);
        assert_eq!(drawn(&columns, 3, 2), ["0|1", "0|1"]);
        assert_eq!(drawn(&columns, 3, 1), ["0|1"]);
        assert_eq!(drawn(&columns, 2, 3), ["00", "00", "00"]);
    }

    #[test]
    fn one_cell_shows_one_pane_of_six() {
        let mut six = five();
        six.split(pane(2), Vertical, pane(5));
        let grid = Size::new(1, 1);
        let layout = six.layout(grid);
        assert_eq!(layout.panes, [(pane(0), Area::new(0, 0, 1, 1))]);
        assert_eq!(layout.separators, []);
        assert_eq!(picture(&layout, grid), ["0"]);
    }

    #[test]
    fn a_grid_without_cells_shows_nothing() {
        for grid in [Size::new(0, 0), Size::new(0, 9), Size::new(9, 0)] {
            assert_eq!(five().layout(grid), Layout::default(), "{grid:?}");
        }
    }

    #[test]
    fn a_grid_that_grows_and_shrinks_back_gets_the_layout_it_had() {
        let splits = five();
        let sizes = [(9, 7), (80, 24), (3, 2), (1, 1), (200, 60), (0, 0)];
        let grids = sizes.map(|(cols, rows)| Size::new(cols, rows));
        let first: Vec<Layout> = grids.iter().map(|&grid| splits.layout(grid)).collect();
        for (index, &grid) in grids.iter().enumerate().rev() {
            assert_eq!(splits.layout(grid), first[index], "{grid:?}");
        }
    }

    /// Up to `most` panes, numbered from 0, split off one another at random.
    fn random(dice: &mut Dice, most: u64) -> Splits {
        let count = 1 + dice.roll(most) as u32;
        let mut splits = Splits::new(pane(0));
        for new in 1..count {
            let divided = dice.roll(u64::from(new)) as u32;
            let axis = dice.pick(&[Horizontal, Vertical]);
            splits.split(pane(divided), axis, pane(new));
        }
        splits
    }

    #[test]
    fn the_smallest_grid_with_room_for_every_pane_shows_them_all() {
        let mut dice = Dice(3);
        for _ in 0..500 {
            let splits = random(&mut dice, 12);
            let count = splits.panes().len();
            let cols = splits.root.least(Vertical) as u16;
            let rows = splits.root.least(Horizontal) as u16;

            for (more_cols, more_rows) in [(0, 0), (1, 0), (0, 1), (5, 2), (100, 40)] {
                let grid = Size::new(cols + more_cols, rows + more_rows);
                let layout = splits.layout(grid);
                picture(&layout, grid);
                assert_eq!(layout.panes.len(), count, "{splits:?} in {grid:?}");
            }
            // And no smaller grid can: a pane and the separator before it
            // have nowhere to go.
            for grid in [Size::new(cols - 1, rows), Size::new(cols, rows - 1)] {
                let layout = splits.layout(grid);
                picture(&layout, grid);
                assert!(layout.panes.len() < count, "{splits:?} in {grid:?}");
            }
        }
    }

    #[test]
    fn any_arrangement_tiles_any_grid() {
        let mut dice = Dice(5);
        for _ in 0..60 {
            let mut splits = random(&mut dice, 10);
            // Some of them with panes taken out again.
            for _ in 0..dice.roll(6) {
                let held = splits.panes();
                splits.remove(dice.pick(&held));
            }
            let held = splits.panes();
            for cols in 0..=14 {
                for rows in 0..=9 {
                    let grid = Size::new(cols, rows);
                    let layout = splits.layout(grid);
                    picture(&layout, grid);
                    let shown = layout.panes.iter().map(|&(pane, _)| pane);
                    assert!(shown.clone().all(|pane| held.contains(&pane)));
                    // A grid with cells shows a pane, the first of them
                    // before any other.
                    let nothing = cols == 0 || rows == 0;
                    assert_eq!(shown.clone().next().is_none(), nothing);
                    assert!(nothing || layout.area(held[0]).is_some());
                }
            }
        }
    }
}
