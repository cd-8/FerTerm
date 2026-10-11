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
//! A split holds a proportion and never a number of cells. Two things are
//! worked out from the proportions, each in its own measure:
//!
//! - The cells every pane takes ([`Splits::layout`]), for the grid there is
//!   at that moment. They are not remembered.
//! - Which pane lies next to another ([`Splits::neighbour`]). This is
//!   measured in parts of the whole tab, as if the grid were as fine as
//!   could be. It is then the same in a window of any size, and a pane that
//!   a small grid has no room for is found like any other.

use std::mem;

use ferterm_core::Size;

use super::{Axis, Layout, Separator};
use crate::app::area::Area;
use crate::app::pane::PaneId;
use crate::command::Direction;

/// What the share of a split is counted in: a side that got all of the space
/// would have a share of `WHOLE`.
const WHOLE: u32 = 1 << 16;
const HALF: u32 = WHOLE / 2;

/// The panes of one tab, arranged by splits. There is always at least one.
#[derive(Debug)]
pub struct Splits {
    root: Node,
}

/// A pane, or two parts of the tree with a line between them.
#[derive(Debug)]
enum Node {
    Pane(PaneId),
    Split(Box<Split>),
}

#[derive(Debug)]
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

/// One of the two sides of a split.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Side {
    First,
    Second,
}

/// A rectangle measured in parts of the whole tab and not in cells: where
/// something is by the proportions of the splits alone.
#[derive(Clone, Copy, Debug)]
struct Region {
    left: u64,
    top: u64,
    width: u64,
    height: u64,
}

impl Region {
    /// All of a tab. Its size can be halved 32 times over without a
    /// remainder, which is deeper than splits are ever nested. Deeper
    /// still, regions shrink to nothing and the panes in them count as
    /// being in one place.
    const ALL: Region = Region {
        left: 0,
        top: 0,
        width: 1 << 32,
        height: 1 << 32,
    };
}

/// What looking for the neighbour of a pane has come to at one node.
enum Search {
    /// The pane is not below the node.
    Absent,
    /// The pane is below the node, and so is its neighbour.
    Found(PaneId),
    /// The pane is below the node and reaches its edge: the neighbour, if
    /// there is one, is further up the tree. Holds where the pane is.
    AtEdge(Region),
}

impl Splits {
    /// One pane, with all of the space.
    pub fn new(pane: PaneId) -> Splits {
        Splits {
            root: Node::Pane(pane),
        }
    }

    /// Divides `pane` in two and gives `new` the half that lies in
    /// `direction`: the one on the left or on the right of a line down the
    /// pane, or the one above or below a line across it. `pane` keeps the
    /// other half, and so has `new` for its neighbour in `direction`; no
    /// other pane moves.
    ///
    /// Does nothing if `pane` is not held. `new` must not be.
    pub fn split(&mut self, pane: PaneId, direction: Direction, new: PaneId) {
        if let Some(leaf) = self.root.leaf_mut(pane) {
            let (axis, side) = line_across(direction);
            let (first, second) = match side {
                Side::First => (new, pane),
                Side::Second => (pane, new),
            };
            *leaf = Node::Split(Box::new(Split {
                axis,
                share: HALF,
                first: Node::Pane(first),
                second: Node::Pane(second),
            }));
        }
    }

    /// Takes `pane` out and gives its space to the other side of the split
    /// it was a side of, which is taken back with it.
    ///
    /// Returns the pane on that other side which was its neighbour: the one
    /// [`Splits::neighbour`] gave for `pane` in the direction of that side.
    /// Returns `None` and changes nothing if `pane` is not held, or is the
    /// only pane.
    pub fn remove(&mut self, pane: PaneId) -> Option<PaneId> {
        let heir = self.neighbour(pane, self.root.towards_other_side(pane)?)?;
        self.root.remove(pane);
        Some(heir)
    }

    /// Whether `pane` is one of them.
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

    /// The pane that lies next to `pane` in `direction`, across the line
    /// that ends `pane` on that side. `None` if `pane` reaches the edge of
    /// the tab there, or is not held.
    ///
    /// Where several panes lie along that line, it is the one level with
    /// the top left corner of `pane`: going left or right, the one the top
    /// edge of `pane` runs into, and going up or down, the one its left
    /// edge runs into. If that edge runs into a line between two of them,
    /// it is the one below or to the right of that line.
    ///
    /// This goes by the proportions of the splits and by no grid.
    pub fn neighbour(&self, pane: PaneId, direction: Direction) -> Option<PaneId> {
        match self.root.neighbour(pane, direction, Region::ALL) {
            Search::Found(neighbour) => Some(neighbour),
            Search::Absent | Search::AtEdge(_) => None,
        }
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

    /// The direction that leads from `pane` to the other side of the split
    /// it is a side of. `None` if there is no such split below this node.
    fn towards_other_side(&self, pane: PaneId) -> Option<Direction> {
        let Node::Split(split) = self else {
            return None;
        };
        let other = if split.first.is(pane) {
            Side::Second
        } else if split.second.is(pane) {
            Side::First
        } else {
            let in_first = split.first.towards_other_side(pane);
            return in_first.or_else(|| split.second.towards_other_side(pane));
        };
        Some(towards(split.axis, other))
    }

    /// Looks below this node, which takes up `region`, for the neighbour of
    /// `pane` in `direction`.
    fn neighbour(&self, pane: PaneId, direction: Direction, region: Region) -> Search {
        let split = match self {
            Node::Pane(held) if *held == pane => return Search::AtEdge(region),
            Node::Pane(_) => return Search::Absent,
            Node::Split(split) => split,
        };
        let (first, second) = split.regions(region);
        // What the side with the pane says, and the other side.
        let (search, other, other_side, other_region) =
            match split.first.neighbour(pane, direction, first) {
                Search::Absent => {
                    let search = split.second.neighbour(pane, direction, second);
                    (search, &split.first, Side::First, first)
                }
                search => (search, &split.second, Side::Second, second),
            };
        match search {
            // The pane is on the line of this split, and the way leads
            // across it.
            Search::AtEdge(from) if side_towards(split.axis, direction) == Some(other_side) => {
                Search::Found(other.nearest(direction, from, other_region))
            }
            search => search,
        }
    }

    /// The pane below this node, which takes up `region`, that is met
    /// first on coming into it in `direction`, level with the top left
    /// corner of `from`.
    fn nearest(&self, direction: Direction, from: Region, region: Region) -> PaneId {
        let split = match self {
            Node::Pane(pane) => return *pane,
            Node::Split(split) => split,
        };
        let (first, second) = split.regions(region);
        let into_first = match side_towards(split.axis, direction) {
            // The way leads across the line: the side it comes to first.
            Some(side) => side == Side::Second,
            // The way leads along the line: the side the corner is level
            // with.
            None => match split.axis {
                Axis::Vertical => from.left < second.left,
                Axis::Horizontal => from.top < second.top,
            },
        };
        if into_first {
            split.first.nearest(direction, from, first)
        } else {
            split.second.nearest(direction, from, second)
        }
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
            Node::Pane(pane) => {
                layout.panes.push((*pane, area));
                return;
            }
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

impl Split {
    /// Divides `region` between the two sides by the share of the first.
    /// No part of it is the separator's, which has no thickness in this
    /// measure.
    fn regions(&self, region: Region) -> (Region, Region) {
        let part = |length: u64| length * u64::from(self.share) / u64::from(WHOLE);
        match self.axis {
            Axis::Vertical => {
                let width = part(region.width);
                let first = Region { width, ..region };
                let second = Region {
                    left: region.left + width,
                    width: region.width - width,
                    ..region
                };
                (first, second)
            }
            Axis::Horizontal => {
                let height = part(region.height);
                let first = Region { height, ..region };
                let second = Region {
                    top: region.top + height,
                    height: region.height - height,
                    ..region
                };
                (first, second)
            }
        }
    }
}

/// The direction that leads across a line along `axis` to its `side`.
fn towards(axis: Axis, side: Side) -> Direction {
    match (axis, side) {
        (Axis::Vertical, Side::First) => Direction::Left,
        (Axis::Vertical, Side::Second) => Direction::Right,
        (Axis::Horizontal, Side::First) => Direction::Up,
        (Axis::Horizontal, Side::Second) => Direction::Down,
    }
}

/// The way the line runs that `direction` leads across, and the side of it
/// that `direction` leads to: what `towards` gives `direction` for.
fn line_across(direction: Direction) -> (Axis, Side) {
    match direction {
        Direction::Left => (Axis::Vertical, Side::First),
        Direction::Right => (Axis::Vertical, Side::Second),
        Direction::Up => (Axis::Horizontal, Side::First),
        Direction::Down => (Axis::Horizontal, Side::Second),
    }
}

/// The side of a line along `axis` that `direction` leads to, or `None` if
/// it leads along the line.
fn side_towards(axis: Axis, direction: Direction) -> Option<Side> {
    let (across, side) = line_across(direction);
    (across == axis).then_some(side)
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
    use super::super::testing::{Dice, EXACT, beside, picture};
    use super::Axis::{Horizontal, Vertical};
    use super::*;
    use crate::command::Direction::{Down, Left, Right, Up};

    fn pane(number: u32) -> PaneId {
        PaneId(number)
    }

    /// A split to make: the pane to divide, the side of it that the new
    /// pane goes on, and the new pane.
    type Step = (u32, Direction, u32);

    /// Pane 0 with `steps` made in turn.
    fn splits(steps: &[Step]) -> Splits {
        let mut splits = Splits::new(pane(0));
        for &(divided, side, new) in steps {
            splits.split(pane(divided), side, pane(new));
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
        splits(&[(0, Right, 1), (0, Down, 2), (1, Down, 3), (3, Down, 4)])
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
    fn a_line_down_the_pane_puts_the_new_pane_on_its_right_or_on_its_left() {
        let right = splits(&[(0, Right, 1)]);
        assert_eq!(drawn(&right, 9, 2), ["0000|1111", "0000|1111"]);
        let left = splits(&[(0, Left, 1)]);
        assert_eq!(drawn(&left, 9, 2), ["1111|0000", "1111|0000"]);
    }

    #[test]
    fn a_line_across_the_pane_puts_the_new_pane_below_it_or_above_it() {
        let below = splits(&[(0, Down, 1)]);
        assert_eq!(drawn(&below, 2, 5), ["00", "00", "--", "11", "11"]);
        let above = splits(&[(0, Up, 1)]);
        assert_eq!(drawn(&above, 2, 5), ["11", "11", "--", "00", "00"]);
    }

    #[test]
    fn the_side_above_or_on_the_left_keeps_the_odd_cell() {
        assert_eq!(row(&splits(&[(0, Right, 1)]), 8), "0000|111");
        assert_eq!(drawn(&splits(&[(0, Down, 1)]), 1, 4), ["0", "0", "-", "1"]);
        // Which is the new pane, where that is the side it was put on.
        assert_eq!(row(&splits(&[(0, Left, 1)]), 8), "1111|000");
        assert_eq!(drawn(&splits(&[(0, Up, 1)]), 1, 4), ["1", "1", "-", "0"]);
    }

    #[test]
    fn a_new_pane_is_the_neighbour_on_the_side_it_was_put_on() {
        for way in WAYS {
            // In the middle of nine, where every side has a neighbour.
            let mut splits = splits(&[
                (0, Right, 1),
                (1, Right, 2),
                (0, Down, 3),
                (1, Down, 4),
                (2, Down, 5),
                (3, Down, 6),
                (4, Down, 7),
                (5, Down, 8),
            ]);
            let others = [Some(3), Some(7), Some(1), Some(5)];
            assert_eq!(neighbours(&splits, 4), others);

            splits.split(pane(4), way, pane(9));
            assert_eq!(splits.neighbour(pane(4), way), Some(pane(9)), "{way:?}");
            // From the new pane the way back leads to the pane it was
            // split off, and every other way to what was there before.
            let back = splits.root.towards_other_side(pane(9)).unwrap();
            assert_eq!(splits.neighbour(pane(9), back), Some(pane(4)), "{way:?}");
            for (other, was) in WAYS.into_iter().zip(others) {
                if other != back {
                    let found = splits.neighbour(pane(9), other);
                    assert_eq!(found.map(|pane| pane.0), was, "{other:?} of {way:?}");
                }
            }
            // The panes are listed with the one above or on the left first.
            let listed = splits.panes();
            let place = |number| listed.iter().position(|&held| held == pane(number));
            let new_first = matches!(way, Left | Up);
            assert_eq!(place(9) < place(4), new_first, "{way:?}");
        }
    }

    #[test]
    fn the_ways_across_a_line_lead_to_its_two_sides() {
        for axis in [Vertical, Horizontal] {
            for side in [Side::First, Side::Second] {
                let way = towards(axis, side);
                assert_eq!(line_across(way), (axis, side));
                assert_eq!(side_towards(axis, way), Some(side));
            }
        }
        for way in [Up, Down] {
            assert_eq!(side_towards(Vertical, way), None);
        }
        for way in [Left, Right] {
            assert_eq!(side_towards(Horizontal, way), None);
        }
    }

    #[test]
    fn either_half_can_be_split_again() {
        let mut splits = splits(&[(0, Right, 1), (1, Down, 2)]);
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
        splits.split(pane(2), Right, pane(3));
        splits.split(pane(0), Down, pane(4));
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
        let splits = splits(&[(0, Right, 1), (1, Down, 2)]);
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
        let mut splits = splits(&[(0, Right, 1), (1, Down, 2)]);
        let before = splits.layout(grid);
        assert_eq!(before.area(pane(0)), Some(Area::new(0, 0, 40, 24)));
        assert_eq!(before.area(pane(1)), Some(Area::new(41, 0, 39, 12)));
        assert_eq!(before.area(pane(2)), Some(Area::new(41, 13, 39, 11)));

        splits.split(pane(1), Right, pane(3));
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

        splits.split(pane(0), Down, pane(4));
        let last = splits.layout(grid);
        assert_eq!(last.area(pane(0)), Some(Area::new(0, 0, 40, 12)));
        assert_eq!(last.area(pane(4)), Some(Area::new(0, 13, 40, 11)));
        for other in [pane(1), pane(2), pane(3)] {
            assert_eq!(last.area(other), after.area(other), "{other:?}");
        }
    }

    #[test]
    fn splitting_a_pane_that_is_not_held_does_nothing() {
        let mut splits = splits(&[(0, Right, 1)]);
        splits.split(pane(5), Down, pane(6));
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
        for way in WAYS {
            for (removed, left) in [(0, 1), (1, 0)] {
                let mut splits = splits(&[(0, way, 1)]);
                assert_eq!(splits.remove(pane(removed)), Some(pane(left)));
                let all = Area::new(0, 0, 9, 5);
                let layout = splits.layout(all.size());
                assert_eq!(layout.panes, [(pane(left), all)]);
                assert_eq!(layout.separators, []);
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
            assert!(splits.remove(pane(removed)).is_some());
            let right = ["1111", "1111", "1111", "----", "3333", "----", "4444"];
            let expected = right.map(|right| format!("{left}|{right}"));
            assert_eq!(drawn(&splits, 9, 7), expected, "without {removed}");
        }

        // The right column is two panes, which share it in half.
        let left = ["0000", "0000", "0000", "----", "2222", "2222", "2222"];
        for (removed, upper, lower) in [(1, '3', '4'), (3, '1', '4'), (4, '1', '3')] {
            let mut splits = five();
            assert!(splits.remove(pane(removed)).is_some());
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
        for removed in [0, 2] {
            assert!(splits.remove(pane(removed)).is_some());
        }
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
            assert!(splits.remove(pane(removed)).is_some());
        }
        assert_eq!(drawn(&splits, 9, 2), ["444444444", "444444444"]);
    }

    #[test]
    fn removing_the_pane_a_split_made_takes_the_split_back() {
        let grid = Size::new(31, 17);
        for divided in 0..5 {
            for way in WAYS {
                let mut splits = five();
                let before = splits.layout(grid);
                splits.split(pane(divided), way, pane(9));
                assert_ne!(splits.layout(grid), before);
                assert_eq!(splits.remove(pane(9)), Some(pane(divided)));
                assert_eq!(splits.layout(grid), before, "{way:?} of {divided}");
            }
        }
    }

    #[test]
    fn the_only_pane_and_a_pane_not_held_stay() {
        let mut one = Splits::new(pane(0));
        assert_eq!(one.remove(pane(0)), None);
        assert_eq!(one.remove(pane(1)), None);
        assert_eq!(one.panes(), [pane(0)]);

        let mut splits = five();
        assert_eq!(splits.remove(pane(5)), None);
        assert_eq!(splits.panes().len(), 5);
    }

    #[test]
    fn the_heir_of_a_pane_removed_is_its_neighbour_across_its_split() {
        for (removed, heir) in [(0, 2), (2, 0), (1, 3), (3, 4), (4, 3)] {
            let heir = Some(pane(heir));
            assert_eq!(five().remove(pane(removed)), heir, "of {removed}");
        }
        let heir = |steps: &[Step], removed: u32| {
            let heir = splits(steps).remove(pane(removed));
            heir.map(|pane| pane.0)
        };
        // Of several panes on the other side, one that is next to the
        // line: here 0|1|2 loses its last pane, then its first.
        assert_eq!(heir(&[(0, Right, 2), (0, Right, 1)], 2), Some(1));
        assert_eq!(heir(&[(0, Right, 1), (1, Right, 2)], 0), Some(1));
        // And of those the one at the top or on the left: a pane beside
        // two, on either side of them, and a pane above two.
        assert_eq!(heir(&[(0, Right, 1), (1, Down, 2)], 0), Some(1));
        assert_eq!(heir(&[(0, Right, 3), (0, Down, 2)], 3), Some(0));
        assert_eq!(heir(&[(0, Down, 1), (1, Right, 2)], 0), Some(1));
        // The same arrangements, made from their other ends.
        assert_eq!(heir(&[(0, Left, 1), (1, Left, 2)], 0), Some(1));
        assert_eq!(heir(&[(0, Left, 1), (1, Up, 2)], 0), Some(2));
        assert_eq!(heir(&[(0, Up, 1), (1, Left, 2)], 0), Some(2));
    }

    #[test]
    fn the_heir_takes_over_cells_of_the_pane_removed() {
        let mut dice = Dice(13);
        for _ in 0..300 {
            let mut splits = random(&mut dice, 10);
            let held = splits.panes();
            let removed = dice.pick(&held);
            let before = splits.layout(EXACT);
            let neighbours = WAYS.map(|way| splits.neighbour(removed, way));

            let Some(heir) = splits.remove(removed) else {
                assert_eq!(held, [removed], "{splits:?}");
                continue;
            };
            assert!(neighbours.contains(&Some(heir)), "{splits:?}");
            let left: Vec<PaneId> = held.into_iter().filter(|&pane| pane != removed).collect();
            assert_eq!(splits.panes(), left);
            let after = splits.layout(EXACT);
            let (old, new) = (before.area(removed).unwrap(), after.area(heir).unwrap());
            let cols = old.col < new.col + new.cols && new.col < old.col + old.cols;
            let rows = old.row < new.row + new.rows && new.row < old.row + old.rows;
            assert!(cols && rows, "{new:?} is apart from {old:?}");
        }
    }

    // Neighbours.

    /// The four directions, in the order of the keys `h`, `j`, `k` and `l`.
    const WAYS: [Direction; 4] = [
        Direction::Left,
        Direction::Down,
        Direction::Up,
        Direction::Right,
    ];

    /// The numbers of the panes next to pane `number`, one for each of
    /// `WAYS`.
    fn neighbours(splits: &Splits, number: u32) -> [Option<u32>; 4] {
        let neighbour = |way| splits.neighbour(pane(number), way);
        WAYS.map(|way| neighbour(way).map(|pane| pane.0))
    }

    #[test]
    fn two_panes_are_neighbours_across_their_line_and_nowhere_else() {
        let beside = splits(&[(0, Right, 1)]);
        assert_eq!(neighbours(&beside, 0), [None, None, None, Some(1)]);
        assert_eq!(neighbours(&beside, 1), [Some(0), None, None, None]);

        let above = splits(&[(0, Down, 1)]);
        assert_eq!(neighbours(&above, 0), [None, Some(1), None, None]);
        assert_eq!(neighbours(&above, 1), [None, None, Some(0), None]);

        assert_eq!(neighbours(&Splits::new(pane(0)), 0), [None; 4]);
        assert_eq!(neighbours(&above, 7), [None; 4], "not a pane held");
    }

    #[test]
    fn a_pane_beside_two_has_the_upper_one_for_a_neighbour() {
        // 0000|1111
        // 0000|----
        // 0000|2222
        let splits = splits(&[(0, Right, 1), (1, Down, 2)]);
        assert_eq!(neighbours(&splits, 0), [None, None, None, Some(1)]);
        assert_eq!(neighbours(&splits, 1), [Some(0), Some(2), None, None]);
        assert_eq!(neighbours(&splits, 2), [Some(0), None, Some(1), None]);
    }

    #[test]
    fn four_panes_in_a_square_each_have_two_neighbours() {
        // 0000|1111
        // ----|----
        // 2222|3333
        let splits = splits(&[(0, Right, 1), (0, Down, 2), (1, Down, 3)]);
        assert_eq!(neighbours(&splits, 0), [None, Some(2), None, Some(1)]);
        assert_eq!(neighbours(&splits, 1), [Some(0), Some(3), None, None]);
        assert_eq!(neighbours(&splits, 2), [None, None, Some(0), Some(3)]);
        assert_eq!(neighbours(&splits, 3), [Some(2), None, Some(1), None]);
    }

    #[test]
    fn across_an_uneven_line_the_neighbour_is_level_with_the_top_edge() {
        // Two panes beside three, as `five` draws them.
        let splits = five();
        assert_eq!(neighbours(&splits, 0), [None, Some(2), None, Some(1)]);
        assert_eq!(neighbours(&splits, 2), [None, None, Some(0), Some(3)]);
        assert_eq!(neighbours(&splits, 1), [Some(0), Some(3), None, None]);
        assert_eq!(neighbours(&splits, 3), [Some(2), Some(4), Some(1), None]);
        assert_eq!(neighbours(&splits, 4), [Some(2), None, Some(3), None]);
    }

    #[test]
    fn above_and_below_the_neighbour_is_level_with_the_left_edge() {
        // 00000|11|22
        // -----------
        // 33333|44444
        let splits = splits(&[(0, Down, 3), (0, Right, 1), (1, Right, 2), (3, Right, 4)]);
        assert_eq!(
            drawn(&splits, 11, 3),
            ["00000|11|22", "-----------", "33333|44444"]
        );
        assert_eq!(neighbours(&splits, 0), [None, Some(3), None, Some(1)]);
        assert_eq!(neighbours(&splits, 1), [Some(0), Some(4), None, Some(2)]);
        assert_eq!(neighbours(&splits, 2), [Some(1), Some(4), None, None]);
        assert_eq!(neighbours(&splits, 3), [None, None, Some(0), Some(4)]);
        assert_eq!(neighbours(&splits, 4), [Some(3), None, Some(1), None]);
    }

    #[test]
    fn one_of_four_panes_along_a_line_is_the_neighbour() {
        // 000|555
        // ---|555
        // 222|555
        // ---|---
        // 333|666
        // ---|666
        // 444|666
        let splits = splits(&[
            (0, Right, 5),
            (0, Down, 3),
            (0, Down, 2),
            (3, Down, 4),
            (5, Down, 6),
        ]);
        assert_eq!(
            drawn(&splits, 7, 7),
            [
                "000|555", "---|555", "222|555", "---|---", "333|666", "---|666", "444|666"
            ]
        );
        assert_eq!(neighbours(&splits, 5), [Some(0), Some(6), None, None]);
        assert_eq!(neighbours(&splits, 6), [Some(3), None, Some(5), None]);
        assert_eq!(neighbours(&splits, 0), [None, Some(2), None, Some(5)]);
        assert_eq!(neighbours(&splits, 2), [None, Some(3), Some(0), Some(5)]);
        assert_eq!(neighbours(&splits, 3), [None, Some(4), Some(2), Some(6)]);
        assert_eq!(neighbours(&splits, 4), [None, None, Some(3), Some(6)]);
    }

    #[test]
    fn a_neighbour_is_the_pane_the_cells_show_across_the_line() {
        let mut dice = Dice(9);
        for _ in 0..300 {
            let splits = random(&mut dice, 10);
            let layout = splits.layout(EXACT);
            for pane in splits.panes() {
                for way in WAYS {
                    let shown = beside(&layout, pane, way);
                    let found = splits.neighbour(pane, way);
                    assert_eq!(found, shown, "{way:?} of {pane:?} in {splits:?}");
                }
            }
        }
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
        let wide_first = splits(&[(0, Right, 1), (1, Right, 2)]);
        assert_eq!(row(&wide_first, 5), "0|1|2");
        assert_eq!(row(&wide_first, 6), "00|1|2");
        assert_eq!(row(&wide_first, 7), "000|1|2");
        assert_eq!(row(&wide_first, 9), "0000|11|2");

        let wide_last = splits(&[(0, Right, 2), (0, Right, 1)]);
        assert_eq!(row(&wide_last, 5), "0|1|2");
        assert_eq!(row(&wide_last, 6), "0|1|22");
        assert_eq!(row(&wide_last, 8), "00|1|222");

        let stacked = splits(&[(0, Down, 1), (1, Down, 2)]);
        assert_eq!(drawn(&stacked, 1, 5), ["0", "-", "1", "-", "2"]);
    }

    #[test]
    fn a_grid_without_room_leaves_out_the_panes_below_and_on_the_right() {
        let wide_first = splits(&[(0, Right, 1), (1, Right, 2)]);
        assert_eq!(row(&wide_first, 4), "0|11");
        assert_eq!(row(&wide_first, 3), "0|1");
        assert_eq!(row(&wide_first, 2), "00");
        assert_eq!(row(&wide_first, 1), "0");

        let wide_last = splits(&[(0, Right, 2), (0, Right, 1)]);
        assert_eq!(row(&wide_last, 4), "00|1");
        assert_eq!(row(&wide_last, 3), "0|1");
        assert_eq!(row(&wide_last, 2), "00");
        assert_eq!(row(&wide_last, 1), "0");

        // Too few rows on one side of a line are that side's alone.
        let columns = splits(&[(0, Right, 1), (1, Down, 2)]);
        assert_eq!(drawn(&columns, 3, 3), ["0|1", "0|-", "0|2"]);
        assert_eq!(drawn(&columns, 3, 2), ["0|1", "0|1"]);
        assert_eq!(drawn(&columns, 3, 1), ["0|1"]);
        assert_eq!(drawn(&columns, 2, 3), ["00", "00", "00"]);

        // The pane left out is the one that was divided, where the new one
        // was put on its left or above it.
        let new_on_the_left = splits(&[(0, Left, 1)]);
        assert_eq!(row(&new_on_the_left, 3), "1|0");
        assert_eq!(row(&new_on_the_left, 2), "11");
        let new_above = splits(&[(0, Up, 1)]);
        assert_eq!(drawn(&new_above, 1, 3), ["1", "-", "0"]);
        assert_eq!(drawn(&new_above, 1, 2), ["1", "1"]);
    }

    #[test]
    fn one_cell_shows_one_pane_of_six() {
        let mut six = five();
        six.split(pane(2), Right, pane(5));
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

    /// Up to `most` panes, numbered from 0, split off one another at random,
    /// on any side.
    fn random(dice: &mut Dice, most: u64) -> Splits {
        let count = 1 + dice.roll(most) as u32;
        let mut splits = Splits::new(pane(0));
        for new in 1..count {
            let divided = dice.roll(u64::from(new)) as u32;
            splits.split(pane(divided), dice.pick(&WAYS), pane(new));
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
