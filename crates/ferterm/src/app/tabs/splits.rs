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
//! A split holds a proportion and never a number of cells. Three things are
//! worked out from the proportions, each in its own measure:
//!
//! - The cells every pane takes ([`Splits::layout`]), for the grid there is
//!   at that moment. They are not remembered.
//! - Which pane lies next to another ([`Splits::neighbour`]), and which
//!   comes after which as a page is read ([`Splits::reading_order`]). These
//!   are measured in parts of the whole tab, as if the grid were as fine as
//!   could be. They are then the same in a window of any size, and a pane
//!   that a small grid has no room for is found like any other.
//! - Where a line between two panes is, which is what a user moves, by keys
//!   ([`Splits::resize`]) or with the mouse ([`Splits::drag_line`]). A user
//!   thinks of that in cells, so the line is moved to a number of cells in
//!   the grid there is, and the proportion that gives that number there is
//!   kept. In a window of another size the proportion is what follows, so
//!   the lines stay where they were put, relatively, as the window is
//!   resized.
//!
//! # What else a tab's panes are
//!
//! Two states of the panes of a tab are not about where a split is, but
//! are kept here, as they are about the panes and not about the tab:
//!
//! - One pane can be zoomed ([`Splits::zoom`]): it takes all the cells of
//!   the tab, and every other pane is left out of the layout as one is that
//!   a grid has no room for, so it goes on running at the size it had. The
//!   splits themselves are not touched, and the layout they give comes back
//!   when the zoom ends ([`Splits::unzoom`]). It ends by itself when a pane
//!   is split or removed, the only changes that make the zoom mean
//!   something else; whatever else is done to the tab is for its owner to
//!   decide.
//! - What is typed can be broadcast ([`Splits::set_broadcast`]) to every
//!   pane of the tab. That is for the owner to do and this only says so.
//!   It goes off by itself when only one pane is left.

use std::collections::HashSet;
use std::mem;
use std::ops::RangeInclusive;

use ferterm_core::Size;

use super::shape::Shape;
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
    /// The pane that takes all the cells of the tab. One of the panes, and
    /// never the only one.
    zoomed: Option<PaneId>,
    /// What is typed goes to every pane. Never so with one pane only.
    broadcast: bool,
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
    /// split is made with half. Moving the line of a split is a change to
    /// this number and to nothing else.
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

/// A split with a line, on the way from the top of the tree to a pane.
struct Fork {
    /// The way the line runs.
    axis: Axis,
    /// The side of the split that the way to the pane takes.
    side: Side,
    /// The cells of the line, as the layout has them.
    line: Area,
}

/// What the line of a split can do, in the cells it has.
struct Room {
    /// How many cells the first side has now.
    first: u16,
    /// How many cells the split has along its axis: both sides and the
    /// line.
    cells: u16,
    /// How many cells the first side can have: from what its panes need to
    /// what leaves the second side what its own panes need.
    range: RangeInclusive<u32>,
}

impl Splits {
    /// One pane, with all of the space.
    pub fn new(pane: PaneId) -> Splits {
        Splits {
            root: Node::Pane(pane),
            zoomed: None,
            broadcast: false,
        }
    }

    /// The panes as the tree they are in, with what each split shares out,
    /// as plain values: [`Splits::from_shape`] makes the same splits again.
    /// The zoom is not part of it, and is asked for by [`Splits::zoomed`].
    pub fn shape(&self) -> Shape {
        self.root.shape()
    }

    /// The splits that `shape` describes, with `zoomed` zoomed. `None` if
    /// the description is not of splits that can be: it holds a pane twice.
    ///
    /// A share that is more than a side can have, or none at all, is made
    /// the nearest that a side can. A `zoomed` that is not held, or is the
    /// only pane, zooms nothing. Nothing is broadcast.
    pub fn from_shape(shape: &Shape, zoomed: Option<PaneId>) -> Option<Splits> {
        let root = Node::from_shape(shape);
        let panes = root.count();
        let mut seen = HashSet::with_capacity(panes);
        let mut list = Vec::with_capacity(panes);
        root.list(&mut list);
        if !list.into_iter().all(|pane| seen.insert(pane)) {
            return None;
        }
        let mut splits = Splits {
            root,
            zoomed: None,
            broadcast: false,
        };
        if let Some(pane) = zoomed {
            splits.zoom(pane);
        }
        Some(splits)
    }

    /// Divides `pane` in two and gives `new` the half that lies in
    /// `direction`: the one on the left or on the right of a line down the
    /// pane, or the one above or below a line across it. `pane` keeps the
    /// other half, and so has `new` for its neighbour in `direction`; no
    /// other pane moves.
    ///
    /// Does nothing if `pane` is not held. `new` must not be.
    ///
    /// The zoom, if there is one, ends: the new pane is half of the space
    /// that `pane` has with the others on show.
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
            self.zoomed = None;
        }
    }

    /// Takes `pane` out and gives its space to the other side of the split
    /// it was a side of, which is taken back with it.
    ///
    /// Returns the pane on that other side which was its neighbour: the one
    /// [`Splits::neighbour`] gave for `pane` in the direction of that side.
    /// Returns `None` and changes nothing if `pane` is not held, or is the
    /// only pane.
    ///
    /// The zoom, if there is one, ends, whichever pane goes. Broadcasting
    /// ends too if one pane is left.
    pub fn remove(&mut self, pane: PaneId) -> Option<PaneId> {
        let heir = self.neighbour(pane, self.root.towards_other_side(pane)?)?;
        self.root.remove(pane);
        self.zoomed = None;
        self.broadcast &= self.root.count() > 1;
        Some(heir)
    }

    /// Puts all the panes of `other`, as they are arranged there, to the
    /// right of all of these, with a line down between the two. Each side
    /// gets as much of the width as it has panes side by side, as
    /// [`Splits::equalize`] counts them, so that tabs joined one after the
    /// other end up as wide as each other, whatever each was before. Nothing
    /// inside either is moved or resized.
    ///
    /// The zoom, if there is one, ends: the panes of `other` are on show
    /// too. Broadcasting is as these had it, and `other`'s is dropped.
    pub fn join_right(&mut self, other: Splits) {
        let first = u64::from(self.root.slots(Axis::Vertical));
        let both = first + u64::from(other.root.slots(Axis::Vertical));
        let share = (first * u64::from(WHOLE) + both / 2) / both;
        // The leaf stands in for the root for as long as it takes to build
        // the split that has the root for a side.
        let stand_in = Node::Pane(self.root.first_pane());
        let left = mem::replace(&mut self.root, stand_in);
        self.root = Node::Split(Box::new(Split {
            axis: Axis::Vertical,
            share: share as u32,
            first: left,
            second: other.root,
        }));
        self.zoomed = None;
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
    /// [`Layout`] sets out. With a pane zoomed, that pane has all the cells
    /// and no other has any, with no line between.
    pub fn layout(&self, grid: Size) -> Layout {
        let mut layout = Layout::default();
        // From here down every area has cells: a split never hands a side
        // an area without any.
        if grid.cols > 0 && grid.rows > 0 {
            match self.zoomed {
                Some(pane) => layout.panes.push((pane, Area::of(grid))),
                None => self.root.place(Area::of(grid), &mut layout),
            }
        }
        layout
    }

    /// Every pane in the order they are read in, as the lines of a page
    /// are: the one at the top left first, then those that begin as far
    /// up, from the left to the right, then those that begin lower down.
    /// A pane counts from its top left corner.
    ///
    /// This goes by the proportions of the splits and by no grid, as
    /// [`Splits::neighbour`] does. A pane that begins where another does,
    /// which the proportions cannot say when splits are nested very deep,
    /// comes after it if it is listed after it by [`Splits::panes`].
    pub fn reading_order(&self) -> Vec<PaneId> {
        let mut placed = Vec::new();
        self.root.regions(Region::ALL, &mut placed);
        placed.sort_by_key(|(_, region)| (region.top, region.left));
        placed.into_iter().map(|(pane, _)| pane).collect()
    }

    /// Gives `pane` all the cells of the tab, in place of the one that has
    /// them if there is one. Returns false and changes nothing if `pane`
    /// is not held, is the only pane, or has them already.
    pub fn zoom(&mut self, pane: PaneId) -> bool {
        let worth_it = self.root.count() > 1 && self.root.holds(pane);
        if !worth_it || self.zoomed == Some(pane) {
            return false;
        }
        self.zoomed = Some(pane);
        true
    }

    /// Gives the panes the cells their splits give them again. Returns
    /// false if no pane was zoomed.
    pub fn unzoom(&mut self) -> bool {
        self.zoomed.take().is_some()
    }

    /// The pane that has all the cells, if one has.
    pub fn zoomed(&self) -> Option<PaneId> {
        self.zoomed
    }

    /// Says whether what is typed goes to every pane. Returns false and
    /// changes nothing if that is so already, or if it is to start with
    /// one pane only, to which it goes in any case.
    pub fn set_broadcast(&mut self, on: bool) -> bool {
        let on = on && self.root.count() > 1;
        mem::replace(&mut self.broadcast, on) != on
    }

    /// Whether what is typed goes to every pane.
    pub fn is_broadcasting(&self) -> bool {
        self.broadcast
    }

    /// Moves the line that `pane` has on its `direction` side by `cells`
    /// cells that way, in a grid of `grid` cells. That is the line of the
    /// nearest split that runs across `direction` and has `pane` on the
    /// side that is away from `direction`: a pane that is made larger on
    /// its right moves the line there to the right, and a pane that is
    /// made larger on its left, to the left. Where `pane` reaches the edge
    /// of the tab on that side, there is no such line, and the nearest line
    /// on its other side is moved the same way, which makes `pane` smaller:
    /// a key that says left moves a line to the left, whichever pane it is
    /// pressed in.
    ///
    /// The line stops where a side has no more cells than every pane in it
    /// needs, as the layout counts them: the way `cells` says is as far as
    /// it goes, and nothing is left of a move that has no room at all.
    ///
    /// Returns whether the line moved. Nothing moves if `pane` is not held
    /// or is not on show in `grid`, nor if the grid is too small to have a
    /// line between the panes to move, or no split runs that way.
    pub fn resize(&mut self, pane: PaneId, direction: Direction, grid: Size, cells: u16) -> bool {
        let Some(line) = self.line_to_move(pane, direction, grid) else {
            return false;
        };
        let (_, towards) = line_across(direction);
        let by = i64::from(cells);
        let by = if towards == Side::Second { by } else { -by };
        let moved = self.shift_line(grid, line, |_, _, first| i64::from(first) + by);
        moved.is_some_and(|now| now != line)
    }

    /// Moves the line of the split whose separator is `line` in the layout
    /// for `grid`, so that it lies in the column `to.0` if it runs down, or
    /// in the row `to.1` if it runs across: where a pointer that drags it
    /// is, as (column, row).
    ///
    /// The line stops where a side has no more cells than every pane in it
    /// needs, as [`Splits::resize`] has it, so a pointer that goes further
    /// leaves it at the last place there is room for. Returns where the
    /// separator is after that, which is where it was if it could not
    /// move, and `None` if there is no such separator in the layout for
    /// `grid`: a split without room for the panes of both its sides has
    /// none that can move. A drag is a number of calls, each given the
    /// separator that the one before returned.
    pub fn drag_line(&mut self, grid: Size, line: Area, to: (u16, u16)) -> Option<Area> {
        self.shift_line(grid, line, |axis, area, _| match axis {
            Axis::Vertical => i64::from(to.0) - i64::from(area.col),
            Axis::Horizontal => i64::from(to.1) - i64::from(area.row),
        })
    }

    /// Gives every split the shares that make the panes in a row or in a
    /// column as large as each other: each side of a split gets the room of
    /// as many panes as there are in it along the way the split divides,
    /// where a stack of panes across that way counts as its widest row.
    /// Three panes side by side get a third each, however they were
    /// divided before, and the panes of a grid of four, a quarter each.
    ///
    /// Returns whether any share was not what it is now.
    pub fn equalize(&mut self) -> bool {
        self.root.equalize()
    }

    /// Whether [`Splits::resize`] has a line to move for `pane` and
    /// `direction`, be there room to move it or not.
    pub fn has_line_to_move(&self, pane: PaneId, direction: Direction, grid: Size) -> bool {
        self.line_to_move(pane, direction, grid).is_some()
    }

    /// The line to move to make `pane` larger or smaller to `direction`, as
    /// [`Splits::resize`] has it, among the lines of the layout for `grid`.
    fn line_to_move(&self, pane: PaneId, direction: Direction, grid: Size) -> Option<Area> {
        if grid.cols == 0 || grid.rows == 0 {
            return None;
        }
        // The splits above the pane that have a line: the nearest first.
        let mut steps = Vec::new();
        if !self.root.steps_to(pane, Area::of(grid), &mut steps) {
            return None;
        }
        let (axis, towards) = line_across(direction);
        let mut along = steps.iter().filter(|step| step.axis == axis);
        let beyond = along.clone().find(|step| step.side != towards);
        beyond.or(along.next()).map(|step| step.line)
    }

    /// Moves the line `line` of a split, which is one of those the layout
    /// for `grid` has, so that the first side of that split has the number
    /// of cells that `wanted` says, or the nearest number it can have. It
    /// is given the way the line runs, the cells the split has, and how many
    /// cells the first side has now.
    ///
    /// Returns where the line is now, or `None` if the layout has no such
    /// line, or has it without room to move: some pane would be left out
    /// whatever it was.
    fn shift_line(
        &mut self,
        grid: Size,
        line: Area,
        wanted: impl FnOnce(Axis, Area, u16) -> i64,
    ) -> Option<Area> {
        if grid.cols == 0 || grid.rows == 0 {
            return None;
        }
        let (split, area) = self.root.line_mut(Area::of(grid), line)?;
        let room = split.room(area)?;
        let (least, most) = (*room.range.start(), *room.range.end());
        let first = wanted(split.axis, area, room.first).clamp(i64::from(least), i64::from(most));
        // Within what a `u16` held.
        let first = first as u16;
        if first != room.first {
            split.put_first(room.cells, first);
        }
        Some(strip(area, split.axis, first, 1))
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

    /// The pane at the top left: the first that `list` has.
    fn first_pane(&self) -> PaneId {
        match self {
            Node::Pane(pane) => *pane,
            Node::Split(split) => split.first.first_pane(),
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

    /// This node as plain values.
    fn shape(&self) -> Shape {
        match self {
            Node::Pane(pane) => Shape::Pane(*pane),
            Node::Split(split) => Shape::Split {
                axis: split.axis,
                share: split.share,
                first: Box::new(split.first.shape()),
                second: Box::new(split.second.shape()),
            },
        }
    }

    /// The node that `shape` describes, with every share kept within what
    /// leaves each side some of the space: `regions` takes the share of the
    /// space away from the whole of it, and cannot take more than there is.
    fn from_shape(shape: &Shape) -> Node {
        match shape {
            Shape::Pane(pane) => Node::Pane(*pane),
            Shape::Split {
                axis,
                share,
                first,
                second,
            } => Node::Split(Box::new(Split {
                axis: *axis,
                share: (*share).clamp(1, WHOLE - 1),
                first: Node::from_shape(first),
                second: Node::from_shape(second),
            })),
        }
    }

    /// How many panes there are below this node.
    fn count(&self) -> usize {
        match self {
            Node::Pane(_) => 1,
            Node::Split(split) => split.first.count() + split.second.count(),
        }
    }

    /// Adds to `placed` every pane below this node, which takes up
    /// `region`, each with the region it has, in the order `list` has them.
    fn regions(&self, region: Region, placed: &mut Vec<(PaneId, Region)>) {
        match self {
            Node::Pane(pane) => placed.push((*pane, region)),
            Node::Split(split) => {
                let (first, second) = split.regions(region);
                split.first.regions(first, placed);
                split.second.regions(second, placed);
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
        let (first, rest) = split.divide(area);
        split.first.place(first, layout);
        if let Some((line, rest)) = rest {
            layout.separators.push(Separator {
                area: line,
                axis: split.axis,
            });
            split.second.place(rest, layout);
        }
    }

    /// How many panes of the row or column along `axis` that this node is
    /// part of it takes up: a pane is one, the two sides of a split that
    /// runs across `axis` are as many as they have, and those of a split
    /// that runs the other way are as many as its wider side has.
    fn slots(&self, axis: Axis) -> u32 {
        match self {
            Node::Pane(_) => 1,
            Node::Split(split) => {
                let (first, second) = (split.first.slots(axis), split.second.slots(axis));
                if split.axis == axis {
                    first + second
                } else {
                    first.max(second)
                }
            }
        }
    }

    /// Gives every split below this node the share of its first side that
    /// `slots` says is fair. Returns whether any was another.
    fn equalize(&mut self) -> bool {
        let Node::Split(split) = self else {
            return false;
        };
        let first = u64::from(split.first.slots(split.axis));
        let both = first + u64::from(split.second.slots(split.axis));
        let fair = (first * u64::from(WHOLE) + both / 2) / both;
        let moved = mem::replace(&mut split.share, fair as u32) != fair as u32;
        // Both sides, whether or not this split was moved.
        let (first, second) = (split.first.equalize(), split.second.equalize());
        moved | first | second
    }

    /// Looks below this node, which takes up `area`, for `pane`, and adds
    /// to `steps` the splits on the way to it that have a line in the
    /// layout, those nearest to it first. Returns false if `pane` is not
    /// below the node, or the cells have no room for it.
    fn steps_to(&self, pane: PaneId, area: Area, steps: &mut Vec<Fork>) -> bool {
        let Node::Split(split) = self else {
            return self.is(pane);
        };
        let (first, rest) = split.divide(area);
        let side = if split.first.steps_to(pane, first, steps) {
            Side::First
        } else if let Some((_, rest)) = rest
            && split.second.steps_to(pane, rest, steps)
        {
            Side::Second
        } else {
            return false;
        };
        if let Some((line, _)) = rest {
            let axis = split.axis;
            steps.push(Fork { axis, side, line });
        }
        true
    }

    /// The split below this node, which takes up `area`, that has the
    /// separator `line` in the layout, and the cells that split takes up.
    fn line_mut(&mut self, area: Area, line: Area) -> Option<(&mut Split, Area)> {
        let Node::Split(split) = self else {
            return None;
        };
        let (first, rest) = split.divide(area);
        if rest.is_some_and(|(this, _)| this == line) {
            return Some((split, area));
        }
        let Split {
            first: one,
            second: other,
            ..
        } = &mut **split;
        let found = one.line_mut(first, line);
        found.or_else(|| rest.and_then(|(_, rest)| other.line_mut(rest, line)))
    }
}

impl Split {
    /// Where the two sides of this split are in `area`, which has cells and
    /// is what the split has: the area of the first side, and, if the
    /// second side has room, the separator between the two and the area of
    /// the second side. The layout is made of what this gives.
    fn divide(&self, area: Area) -> (Area, Option<(Area, Area)>) {
        let axis = self.axis;
        let cells = match axis {
            Axis::Vertical => area.cols,
            Axis::Horizontal => area.rows,
        };
        let least = (self.first.least(axis), self.second.least(axis));
        let (first, second) = share_out(cells, self.share, least);
        let rest = second.map(|second| {
            let line = strip(area, axis, first, 1);
            (line, strip(area, axis, first + 1, second))
        });
        (strip(area, axis, 0, first), rest)
    }

    /// What the line of this split can do in `area`, which is what the
    /// split has. `None` if the area has no room for every pane of both
    /// sides, in which case there is nowhere for the line to go.
    fn room(&self, area: Area) -> Option<Room> {
        let cells = match self.axis {
            Axis::Vertical => area.cols,
            Axis::Horizontal => area.rows,
        };
        let least = (self.first.least(self.axis), self.second.least(self.axis));
        // The line and a cell for each pane at least.
        if u32::from(cells) <= least.0 + least.1 {
            return None;
        }
        let (first, _) = share_out(cells, self.share, least);
        Some(Room {
            first,
            cells,
            range: least.0..=u32::from(cells) - 1 - least.1,
        })
    }

    /// Sets the share so that, of the `cells` that this split has, `first`
    /// go to its first side. That is what `share_out` gives back as long as
    /// `first` is within what `room` says.
    fn put_first(&mut self, cells: u16, first: u16) {
        // What the two sides share, and no more than the line is off it.
        let free = u64::from(cells) - 1;
        let share = (u64::from(first) * u64::from(WHOLE) + free / 2) / free;
        self.share = share as u32;
    }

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

    // Zooming.

    #[test]
    fn a_zoomed_pane_takes_every_cell_and_the_others_are_left_out() {
        let mut splits = five();
        let whole = drawn(&splits, 9, 7);
        assert!(splits.zoom(pane(3)));
        assert_eq!(splits.zoomed(), Some(pane(3)));

        let all = Area::new(0, 0, 9, 7);
        let layout = splits.layout(all.size());
        assert_eq!(layout.panes, [(pane(3), all)]);
        assert_eq!(layout.separators, []);
        assert_eq!(drawn(&splits, 9, 7), ["333333333"; 7]);
        // Even in a grid with room for one cell.
        assert_eq!(drawn(&splits, 1, 1), ["3"]);
        assert_eq!(splits.layout(Size::new(0, 5)), Layout::default());

        // The others are held all the same, where they were.
        assert_eq!(splits.panes(), [0, 2, 1, 3, 4].map(pane));
        assert_eq!(splits.neighbour(pane(3), Left), Some(pane(2)));

        assert!(splits.unzoom());
        assert_eq!(splits.zoomed(), None);
        assert_eq!(drawn(&splits, 9, 7), whole);
        assert!(!splits.unzoom(), "a second time");
    }

    #[test]
    fn only_a_pane_with_another_beside_it_can_be_zoomed_and_one_is_zoomed_at_a_time() {
        let mut one = Splits::new(pane(0));
        assert!(!one.zoom(pane(0)));
        assert_eq!(one.zoomed(), None);

        let mut splits = splits(&[(0, Right, 1)]);
        assert!(!splits.zoom(pane(7)), "not held");
        assert!(splits.zoom(pane(0)));
        assert!(!splits.zoom(pane(0)), "zoomed already");
        assert!(splits.zoom(pane(1)), "another takes the place of the first");
        assert_eq!(drawn(&splits, 9, 2), ["111111111"; 2]);
    }

    #[test]
    fn splitting_or_removing_a_pane_ends_the_zoom() {
        let mut splits = five();
        assert!(splits.zoom(pane(3)));
        splits.split(pane(3), Right, pane(5));
        assert_eq!(splits.zoomed(), None);
        assert_eq!(splits.panes().len(), 6);

        // Any pane, the zoomed one or another.
        for removed in [3, 0] {
            let mut splits = five();
            assert!(splits.zoom(pane(3)));
            assert!(splits.remove(pane(removed)).is_some());
            assert_eq!(splits.zoomed(), None, "without {removed}");
        }
        // Where there is nothing to remove, the zoom is left alone.
        assert!(splits.zoom(pane(1)));
        assert_eq!(splits.remove(pane(9)), None);
        assert_eq!(splits.zoomed(), Some(pane(1)));
        let mut one = Splits::new(pane(0));
        assert_eq!(one.remove(pane(0)), None);

        // A split that did nothing leaves it too.
        splits.split(pane(9), Down, pane(10));
        assert_eq!(splits.zoomed(), Some(pane(1)));
    }

    #[test]
    fn a_zoomed_tab_tiles_a_grid_of_any_size() {
        let mut splits = five();
        for number in 0..5 {
            assert!(splits.zoom(pane(number)) || splits.zoomed() == Some(pane(number)));
            for cols in 0..=6 {
                for rows in 0..=4 {
                    let grid = Size::new(cols, rows);
                    let layout = splits.layout(grid);
                    picture(&layout, grid);
                    let shown = if cols == 0 || rows == 0 { 0 } else { 1 };
                    assert_eq!(layout.panes.len(), shown, "{grid:?}");
                    assert_eq!(layout.separators, []);
                }
            }
        }
    }

    // Broadcasting.

    #[test]
    fn what_is_typed_goes_to_every_pane_only_while_there_are_two() {
        let mut one = Splits::new(pane(0));
        assert!(!one.set_broadcast(true));
        assert!(!one.is_broadcasting());

        let mut splits = splits(&[(0, Right, 1)]);
        assert!(!splits.is_broadcasting(), "off to start with");
        assert!(splits.set_broadcast(true));
        assert!(splits.is_broadcasting());
        assert!(!splits.set_broadcast(true), "on already");
        // A third pane changes nothing, and neither does a pane that goes
        // while two are left.
        splits.split(pane(1), Down, pane(2));
        assert!(splits.is_broadcasting());
        assert!(splits.remove(pane(2)).is_some());
        assert!(splits.is_broadcasting());
        // The last but one goes: one pane is left, and it stays off after.
        assert!(splits.remove(pane(1)).is_some());
        assert!(!splits.is_broadcasting());
        splits.split(pane(0), Right, pane(3));
        assert!(!splits.is_broadcasting());

        assert!(splits.set_broadcast(true));
        assert!(splits.set_broadcast(false));
        assert!(!splits.set_broadcast(false), "off already");
    }

    // Reading order.

    #[test]
    fn panes_are_read_from_the_left_and_from_the_top_row_by_row() {
        // Tree order goes down the left column before it starts on the
        // right one: 0 2 1 3 4.
        assert_eq!(five().reading_order(), [0, 1, 2, 3, 4].map(pane));
        assert_eq!(Splits::new(pane(7)).reading_order(), [pane(7)]);

        // A tall pane on the left and two on its right, and the other way
        // round, with the new pane on whichever side.
        let beside_two = splits(&[(0, Right, 1), (1, Down, 2)]);
        assert_eq!(beside_two.reading_order(), [0, 1, 2].map(pane));
        let above_two = splits(&[(0, Down, 1), (0, Right, 2)]);
        assert_eq!(above_two.reading_order(), [0, 2, 1].map(pane));
        let left = splits(&[(0, Left, 1)]);
        assert_eq!(left.reading_order(), [1, 0].map(pane));
        let above = splits(&[(0, Up, 1)]);
        assert_eq!(above.reading_order(), [1, 0].map(pane));

        // Three high on the left, one on the right: the pane on the right
        // is read after the first of the three, which is as far up.
        let tall_right = splits(&[(0, Right, 3), (0, Down, 1), (1, Down, 2)]);
        assert_eq!(tall_right.reading_order(), [0, 3, 1, 2].map(pane));
    }

    #[test]
    fn the_reading_order_is_that_of_the_top_left_corners_of_the_cells() {
        let mut dice = Dice(21);
        for _ in 0..300 {
            let splits = random(&mut dice, 10);
            let layout = splits.layout(EXACT);
            let mut by_cells = layout.panes.clone();
            by_cells.sort_by_key(|(_, area)| (area.row, area.col));
            let by_cells: Vec<PaneId> = by_cells.into_iter().map(|(pane, _)| pane).collect();
            assert_eq!(splits.reading_order(), by_cells, "{splits:?}");
        }
    }

    // Moving the lines.

    /// The grid the lines of a single split are moved in: nine cells each
    /// way, which leaves four to each side of the line and, with 1 to
    /// 3 panes, shows them all.
    const NINE: Size = Size::new(9, 9);

    /// A row of `splits` in a grid nine cells wide.
    fn across(splits: &Splits) -> String {
        row(splits, 9)
    }

    #[test]
    fn a_line_moves_the_way_the_key_says_whichever_side_of_it_the_pane_is_on() {
        let beside = splits(&[(0, Right, 1)]);
        assert_eq!(across(&beside), "0000|1111");
        // (The pane the key is pressed in, the way, and what that makes.)
        let moves = [
            (0, Right, "000000|11"),
            (1, Right, "000000|11"),
            (0, Left, "00|111111"),
            (1, Left, "00|111111"),
        ];
        for (number, way, picture) in moves {
            let mut splits = splits(&[(0, Right, 1)]);
            assert!(
                splits.resize(pane(number), way, NINE, 2),
                "{number} {way:?}"
            );
            assert_eq!(across(&splits), picture, "{number} {way:?}");
        }

        let stacked = [
            (0, Down, ["0", "0", "0", "0", "0", "0", "-", "1", "1"]),
            (1, Down, ["0", "0", "0", "0", "0", "0", "-", "1", "1"]),
            (0, Up, ["0", "0", "-", "1", "1", "1", "1", "1", "1"]),
            (1, Up, ["0", "0", "-", "1", "1", "1", "1", "1", "1"]),
        ];
        for (number, way, picture) in stacked {
            let mut splits = splits(&[(0, Down, 1)]);
            assert!(
                splits.resize(pane(number), way, NINE, 2),
                "{number} {way:?}"
            );
            assert_eq!(drawn(&splits, 1, 9), picture, "{number} {way:?}");
        }
    }

    #[test]
    fn a_line_that_runs_the_other_way_is_not_moved() {
        let mut beside = splits(&[(0, Right, 1)]);
        for way in [Up, Down] {
            assert!(!beside.resize(pane(0), way, NINE, 2));
        }
        assert_eq!(across(&beside), "0000|1111");
        let mut one = Splits::new(pane(0));
        for way in WAYS {
            assert!(!one.resize(pane(0), way, NINE, 2));
        }
    }

    #[test]
    fn it_is_the_nearest_line_on_that_side_that_moves() {
        // 00000|11|22
        let mut row3 = splits(&[(0, Right, 1), (1, Right, 2)]);
        assert_eq!(row(&row3, 11), "00000|11|22");
        let grid = Size::new(11, 1);
        // Pane 1 has a line on each side. To the left it is the line it
        // shares with pane 0, to the right the one with pane 2.
        assert!(row3.resize(pane(1), Left, grid, 2));
        assert_eq!(row(&row3, 11), "000|111|222");
        let mut row3 = splits(&[(0, Right, 1), (1, Right, 2)]);
        assert!(row3.resize(pane(1), Right, grid, 2));
        assert_eq!(row(&row3, 11), "00000|111|2");
        // Pane 2 has none on its right: the line on its left moves instead,
        // as far as it can go before pane 1 is out of cells.
        assert!(!row3.resize(pane(2), Right, grid, 2));
        assert!(row3.resize(pane(2), Left, grid, 5));
        assert_eq!(row(&row3, 11), "00000|1|222");
        // And pane 0 has none on its left, and the first line moves left.
        assert!(row3.resize(pane(0), Left, grid, 2));
        assert_eq!(row(&row3, 11), "000|11|2222");
    }

    #[test]
    fn a_line_stops_where_a_side_has_no_more_cells_than_its_panes_need() {
        let mut splits = splits(&[(0, Right, 1)]);
        assert!(splits.resize(pane(0), Right, NINE, 100));
        assert_eq!(across(&splits), "0000000|1");
        assert!(!splits.resize(pane(0), Right, NINE, 1), "no room is left");
        assert!(splits.resize(pane(0), Left, NINE, 100));
        assert_eq!(across(&splits), "0|1111111");
        assert!(!splits.resize(pane(1), Left, NINE, 1));
        assert!(!splits.resize(pane(0), Left, NINE, 0), "no cells to move");

        // Each pane of a side needs a cell, and so does each line between.
        let mut three = splits_of_three();
        assert_eq!(across(&three), "0000|11|2");
        assert!(three.resize(pane(0), Right, NINE, 100));
        assert_eq!(across(&three), "00000|1|2");
        assert!(!three.resize(pane(2), Left, NINE, 100));
        assert_eq!(across(&three), "00000|1|2");
    }

    /// Three panes side by side: 0 and then 1 and 2, whose line is the
    /// nearer of the two to the right.
    fn splits_of_three() -> Splits {
        splits(&[(0, Right, 1), (1, Right, 2)])
    }

    #[test]
    fn a_pane_the_grid_has_no_room_for_or_no_grid_moves_no_line() {
        let mut splits = splits_of_three();
        // Two columns of three have room for the first two panes only.
        let narrow = Size::new(3, 1);
        assert!(!splits.resize(pane(2), Left, narrow, 1));
        assert!(!splits.resize(pane(7), Left, NINE, 1), "not held");
        assert!(!splits.resize(pane(0), Right, Size::new(0, 0), 1));
        assert!(!splits.resize(pane(0), Right, Size::new(9, 0), 1));
        // Nowhere for the line of the first two to go in three cells.
        assert!(!splits.resize(pane(0), Right, narrow, 1));
        assert_eq!(across(&splits), "0000|11|2");
    }

    #[test]
    fn moving_a_line_leaves_the_other_lines_alone() {
        let grid = Size::new(41, 25);
        let mut splits = five();
        let before = splits.layout(grid);
        // The line between the two columns: the rows are not touched.
        assert!(splits.resize(pane(0), Right, grid, 4));
        let after = splits.layout(grid);
        for number in 0..5 {
            let (was, is) = (before.area(pane(number)), after.area(pane(number)));
            let (was, is) = (was.unwrap(), is.unwrap());
            assert_eq!((was.row, was.rows), (is.row, is.rows), "pane {number}");
        }
        assert_eq!(after.area(pane(0)).unwrap().cols, 24);
        assert_eq!(after.area(pane(1)).unwrap().cols, 16);

        // The line between the last two panes of the right column is a
        // part of that column only.
        let mut splits = five();
        assert!(splits.resize(pane(3), Down, grid, 1));
        let after = splits.layout(grid);
        for number in [0, 1, 2] {
            assert_eq!(after.area(pane(number)), before.area(pane(number)));
        }
        let rows = |layout: &Layout, number| layout.area(pane(number)).unwrap().rows;
        assert_eq!(rows(&after, 3), rows(&before, 3) + 1);
        assert_eq!(rows(&after, 4), rows(&before, 4) - 1);
    }

    #[test]
    fn a_line_is_moved_by_cells_and_follows_the_window_in_proportion() {
        let mut splits = splits(&[(0, Right, 1)]);
        assert!(splits.resize(pane(0), Right, Size::new(41, 1), 4));
        assert_eq!(
            row(&splits, 41),
            format!("{}|{}", "0".repeat(24), "1".repeat(16))
        );
        // Three fifths of the cells, in a window that has twice as many.
        assert_eq!(
            row(&splits, 81),
            format!("{}|{}", "0".repeat(48), "1".repeat(32))
        );
        assert_eq!(
            row(&splits, 41),
            format!("{}|{}", "0".repeat(24), "1".repeat(16))
        );
        // Another step is from the cells there are in the grid it is made in.
        assert!(splits.resize(pane(0), Right, Size::new(81, 1), 4));
        assert_eq!(
            row(&splits, 81),
            format!("{}|{}", "0".repeat(52), "1".repeat(28))
        );
    }

    #[test]
    fn the_cells_a_line_is_moved_to_are_the_cells_it_gets_whatever_the_grid() {
        // `put_first` and `share_out` undo each other.
        let mut sizes: Vec<u16> = (3..=70).collect();
        sizes.extend([99, 100, 1000, 32767, 32768, 40000, u16::MAX - 1, u16::MAX]);
        for cells in sizes {
            for (least_first, least_second) in [(1, 1), (1, 2), (3, 1), (2, 5)] {
                let Some(most) = (u32::from(cells) - 1).checked_sub(least_second) else {
                    continue;
                };
                if most < least_first {
                    continue;
                }
                let step = ((most - least_first) / 60).max(1);
                for first in (least_first..=most).step_by(step as usize).chain([most]) {
                    let mut split = Split {
                        axis: Vertical,
                        share: HALF,
                        first: Node::Pane(pane(0)),
                        second: Node::Pane(pane(1)),
                    };
                    split.put_first(cells, first as u16);
                    let least = (least_first, least_second);
                    let shared = share_out(cells, split.share, least);
                    assert_eq!(u32::from(shared.0), first, "{cells} cells, {least:?}");
                    assert!(split.share <= WHOLE);
                }
            }
        }
    }

    // Dragging a line.

    /// A grid for dragging lines of nine cells across and five down, which
    /// is that of `a_separator_is_as_long_as_the_sides_it_is_between`.
    const DRAG: Size = Size::new(9, 5);

    #[test]
    fn a_line_dragged_to_a_cell_goes_there_and_no_further_than_its_panes_allow() {
        let mut splits = splits(&[(0, Right, 1)]);
        let at_4 = Area::new(4, 0, 1, 5);
        // The row of the cell does not matter to a line that runs down.
        assert_eq!(
            splits.drag_line(DRAG, at_4, (6, 3)),
            Some(Area::new(6, 0, 1, 5))
        );
        assert_eq!(drawn(&splits, 9, 2), ["000000|11"; 2]);
        // Where it is, it stays.
        let at_6 = Area::new(6, 0, 1, 5);
        assert_eq!(splits.drag_line(DRAG, at_6, (6, 0)), Some(at_6));
        // The cells of the panes on either side are the last it goes to.
        assert_eq!(
            splits.drag_line(DRAG, at_6, (0, 0)),
            Some(Area::new(1, 0, 1, 5))
        );
        assert_eq!(
            splits.drag_line(DRAG, Area::new(1, 0, 1, 5), (99, 0)),
            Some(Area::new(7, 0, 1, 5))
        );
        assert_eq!(drawn(&splits, 9, 2), ["0000000|1"; 2]);

        let mut stacked = splits_stacked();
        let at_2 = Area::new(0, 2, 9, 1);
        // The column does not matter to a line that runs across.
        assert_eq!(
            stacked.drag_line(DRAG, at_2, (0, 3)),
            Some(Area::new(0, 3, 9, 1))
        );
        assert_eq!(drawn(&stacked, 2, 5), ["00", "00", "00", "--", "11"]);
    }

    fn splits_stacked() -> Splits {
        splits(&[(0, Down, 1)])
    }

    #[test]
    fn a_line_that_is_not_in_the_layout_is_not_dragged() {
        let mut splits = splits(&[(0, Right, 1), (1, Down, 2)]);
        let before = splits.layout(DRAG);
        assert_eq!(
            before
                .separators
                .iter()
                .map(|line| line.area)
                .collect::<Vec<_>>(),
            [Area::new(4, 0, 1, 5), Area::new(5, 2, 4, 1)]
        );
        let not_lines = [
            // A pane, a cell off a line, a line of another grid, a line
            // that is longer than it is, and nothing.
            Area::new(0, 0, 4, 5),
            Area::new(5, 0, 1, 5),
            Area::new(4, 0, 1, 9),
            Area::new(5, 2, 3, 1),
            Area::new(0, 0, 0, 0),
        ];
        for line in not_lines {
            assert_eq!(splits.drag_line(DRAG, line, (7, 3)), None, "{line:?}");
        }
        assert_eq!(splits.layout(DRAG), before);
        // A grid with no cells has no lines.
        let first = Area::new(4, 0, 1, 5);
        assert_eq!(splits.drag_line(Size::new(0, 5), first, (7, 3)), None);
    }

    #[test]
    fn a_line_inside_one_side_of_another_moves_within_that_side() {
        // 0000|1111
        // 0000|1111
        // 0000|----
        // 0000|2222
        let mut splits = splits(&[(0, Right, 1), (1, Down, 2)]);
        let across = Area::new(5, 2, 4, 1);
        assert_eq!(
            splits.drag_line(DRAG, across, (0, 3)),
            Some(Area::new(5, 3, 4, 1))
        );
        assert_eq!(
            drawn(&splits, 9, 5),
            [
                "0000|1111",
                "0000|1111",
                "0000|1111",
                "0000|----",
                "0000|2222"
            ]
        );
        // The line down is dragged, and the one across goes with its side.
        let down = Area::new(4, 0, 1, 5);
        assert_eq!(
            splits.drag_line(DRAG, down, (6, 0)),
            Some(Area::new(6, 0, 1, 5))
        );
        let layout = splits.layout(DRAG);
        assert_eq!(layout.area(pane(2)), Some(Area::new(7, 4, 2, 1)));
        assert!(
            layout
                .separators
                .iter()
                .any(|line| line.area == Area::new(7, 3, 2, 1))
        );
    }

    #[test]
    fn a_line_of_one_cell_is_told_apart_by_the_split_it_belongs_to() {
        // Panes one column wide: a line across them is one cell, as a
        // line down a pane that is one row high is.
        let mut stacked = splits(&[(0, Down, 1), (1, Down, 2)]);
        let grid = Size::new(1, 9);
        let lines: Vec<Area> = stacked
            .layout(grid)
            .separators
            .iter()
            .map(|line| line.area)
            .collect();
        assert_eq!(lines, [Area::new(0, 4, 1, 1), Area::new(0, 7, 1, 1)]);
        // Only the row is looked at, as for any line that runs across.
        assert_eq!(
            stacked.drag_line(grid, lines[0], (7, 2)),
            Some(Area::new(0, 2, 1, 1))
        );
        assert_eq!(
            drawn(&stacked, 1, 9),
            ["0", "0", "-", "1", "1", "1", "-", "2", "2"]
        );

        let mut beside = splits(&[(0, Right, 1), (1, Right, 2)]);
        let grid = Size::new(9, 1);
        let lines: Vec<Area> = beside
            .layout(grid)
            .separators
            .iter()
            .map(|line| line.area)
            .collect();
        assert_eq!(lines, [Area::new(4, 0, 1, 1), Area::new(7, 0, 1, 1)]);
        assert_eq!(
            beside.drag_line(grid, lines[1], (6, 7)),
            Some(Area::new(6, 0, 1, 1))
        );
    }

    #[test]
    fn lines_moved_at_random_leave_every_pane_a_cell_and_the_cells_tiled() {
        let mut dice = Dice(33);
        for round in 0..400 {
            let mut splits = random(&mut dice, 8);
            let count = splits.panes().len();
            // Room for every pane, so that every line has room to move.
            let cols = splits.root.least(Vertical) as u16 + dice.roll(40) as u16;
            let rows = splits.root.least(Horizontal) as u16 + dice.roll(20) as u16;
            let grid = Size::new(cols, rows);
            for _ in 0..8 {
                let before = splits.layout(grid);
                assert_eq!(before.panes.len(), count);
                let held = splits.panes();
                let target = (dice.roll(60) as u16, dice.roll(30) as u16);
                let moved = if dice.roll(2) == 0 {
                    // A line dragged, which is one that the layout has.
                    let lines = &before.separators;
                    let Some(line) = lines.get(dice.roll(lines.len().max(1) as u64) as usize)
                    else {
                        continue;
                    };
                    let now = splits.drag_line(grid, line.area, target);
                    let now = now.unwrap_or_else(|| panic!("{line:?} in {splits:?}"));
                    let after = splits.layout(grid);
                    assert!(
                        after.separators.iter().any(|line| line.area == now),
                        "round {round}: {now:?} is not a line of {after:?}"
                    );
                    now != line.area
                } else {
                    let (pane, way) = (dice.pick(&held), dice.pick(&WAYS));
                    splits.resize(pane, way, grid, 1 + dice.roll(5) as u16)
                };
                let after = splits.layout(grid);
                picture(&after, grid);
                assert_eq!(
                    after.panes.len(),
                    count,
                    "round {round}: a pane lost its cells"
                );
                assert_eq!(moved, after != before, "round {round}");
                assert_eq!(splits.panes(), held);
            }
        }
    }

    // Equal shares.

    #[test]
    fn panes_side_by_side_get_the_same_room_however_they_were_divided() {
        let mut row3 = splits_of_three();
        assert_eq!(row(&row3, 11), "00000|11|22");
        assert!(row3.equalize());
        assert_eq!(row(&row3, 11), "000|111|222");
        assert!(!row3.equalize(), "nothing is left to change");

        // The same in a column, and with a pane in the middle divided last.
        let mut column = splits(&[(0, Down, 1), (1, Down, 2)]);
        assert!(column.equalize());
        assert_eq!(
            drawn(&column, 1, 11),
            ["0", "0", "0", "-", "1", "1", "1", "-", "2", "2", "2"]
        );
        let mut middle = splits(&[(0, Right, 2), (0, Right, 1), (1, Right, 3)]);
        assert_eq!(row(&middle, 15), "000|1|3|2222222");
        assert!(middle.resize(pane(2), Left, Size::new(15, 1), 6));
        assert!(middle.equalize());
        assert_eq!(row(&middle, 15), "000|111|333|222");
    }

    #[test]
    fn a_split_is_made_with_equal_shares_and_four_panes_in_a_grid_stay_so() {
        let mut quarters = splits(&[(0, Right, 1), (0, Down, 2), (1, Down, 3)]);
        assert!(!quarters.equalize());
        // A stack across counts as the widest row it has: here the stack of
        // 1 over 3 is one pane wide beside 2, so 0, the stack and 2 are as
        // wide as each other along the top.
        let mut stack = splits(&[(0, Right, 1), (1, Right, 2), (1, Down, 3)]);
        assert!(stack.equalize());
        let picture = ["000|111|222", "000|---|222", "000|333|222"];
        assert_eq!(drawn(&stack, 11, 3), picture);
    }

    #[test]
    fn equal_shares_leave_a_row_of_panes_within_two_cells_of_each_other() {
        for count in 2..=8_u32 {
            for extra in 0..3 {
                let steps: Vec<Step> = (1..count).map(|new| (new - 1, Right, new)).collect();
                let mut splits = splits(&steps);
                // Panes of twenty cells or more, where a share can come as
                // close to the cells as that.
                let cols = 21 * count as u16 + extra;
                let grid = Size::new(cols, 1);
                // Skewed first, so that the equal shares are the doing of
                // `equalize`.
                assert!(splits.resize(pane(0), Right, grid, 3));
                assert!(splits.equalize());
                let widths: Vec<u16> = splits
                    .layout(grid)
                    .panes
                    .iter()
                    .map(|(_, area)| area.cols)
                    .collect();
                let (least, most) = (widths.iter().min().unwrap(), widths.iter().max().unwrap());
                // A share cannot take the lines between panes into account,
                // which the cells make up for by a cell or two.
                assert!(
                    most - least <= 2,
                    "{count} panes in {cols} cells: {widths:?}"
                );
            }
        }
    }

    #[test]
    fn equal_shares_leave_the_panes_tiling_every_grid() {
        let mut dice = Dice(8);
        for _ in 0..200 {
            let mut splits = random(&mut dice, 10);
            let held = splits.panes();
            splits.equalize();
            assert!(!splits.equalize());
            assert_eq!(splits.panes(), held);
            for _ in 0..4 {
                let grid = Size::new(dice.roll(40) as u16, dice.roll(20) as u16);
                picture(&splits.layout(grid), grid);
            }
        }
    }

    // Describing the splits and making them again.

    #[test]
    fn a_description_makes_the_same_splits_again() {
        let mut dice = Dice(5);
        for _ in 0..100 {
            let mut original = random(&mut dice, 10);
            // Lines that are not halves.
            for _ in 0..3 {
                let grid = Size::new(60, 30);
                let panes = original.panes();
                let which = panes[dice.roll(panes.len() as u64) as usize];
                let direction = dice.pick(&[Left, Right, Up, Down]);
                original.resize(which, direction, grid, 1 + dice.roll(5) as u16);
            }
            let shape = original.shape();
            let again = Splits::from_shape(&shape, None).unwrap();
            assert_eq!(again.shape(), shape);
            assert_eq!(again.panes(), original.panes());
            for _ in 0..4 {
                let grid = Size::new(dice.roll(60) as u16, dice.roll(30) as u16);
                assert_eq!(again.layout(grid), original.layout(grid), "{grid:?}");
            }
        }
    }

    #[test]
    fn the_shape_of_one_pane_is_that_pane_and_of_five_is_their_tree() {
        assert_eq!(Splits::new(pane(7)).shape(), Shape::Pane(pane(7)));

        let leaf = |number| Box::new(Shape::Pane(pane(number)));
        let fork = |axis, first, second| {
            Box::new(Shape::Split {
                axis,
                share: HALF,
                first,
                second,
            })
        };
        // Two columns: the left one of 0 above 2, and the right one of 1
        // above a row of 3 above 4.
        let left = fork(Horizontal, leaf(0), leaf(2));
        let right = fork(Horizontal, leaf(1), fork(Horizontal, leaf(3), leaf(4)));
        assert_eq!(five().shape(), *fork(Vertical, left, right));
    }

    #[test]
    fn a_pane_is_zoomed_when_the_description_says_so_and_it_is_one_of_several() {
        let shape = five().shape();
        let zoomed = Splits::from_shape(&shape, Some(pane(3))).unwrap();
        assert_eq!(zoomed.zoomed(), Some(pane(3)));
        // A pane that is not held, and a pane that is alone.
        let strange = Splits::from_shape(&shape, Some(pane(99))).unwrap();
        assert_eq!(strange.zoomed(), None);
        let alone = Splits::from_shape(&Shape::Pane(pane(0)), Some(pane(0))).unwrap();
        assert_eq!(alone.zoomed(), None);
        assert!(!alone.is_broadcasting());
    }

    #[test]
    fn a_description_that_holds_a_pane_twice_is_no_splits() {
        let twice = Shape::Split {
            axis: Vertical,
            share: HALF,
            first: Box::new(Shape::Pane(pane(1))),
            second: Box::new(Shape::Pane(pane(1))),
        };
        assert!(Splits::from_shape(&twice, None).is_none());
        let deeper = Shape::Split {
            axis: Horizontal,
            share: HALF,
            first: Box::new(Shape::Pane(pane(2))),
            second: Box::new(twice),
        };
        assert!(Splits::from_shape(&deeper, None).is_none());
    }

    #[test]
    fn a_share_that_leaves_a_side_nothing_is_brought_within_what_a_side_can_have() {
        for share in [0, 1, WHOLE - 1, WHOLE, WHOLE + 1, u32::MAX] {
            let shape = Shape::Split {
                axis: Vertical,
                share,
                first: Box::new(Shape::Pane(pane(0))),
                second: Box::new(Shape::Pane(pane(1))),
            };
            let splits = Splits::from_shape(&shape, None).unwrap();
            let Shape::Split { share: kept, .. } = splits.shape() else {
                panic!("a split is not one");
            };
            assert!((1..WHOLE).contains(&kept), "{share} became {kept}");
            for cols in 0..40 {
                let grid = Size::new(cols, 3);
                let layout = splits.layout(grid);
                picture(&layout, grid);
                // However little a side is given, a grid with room for both
                // panes gives both of them cells.
                if cols >= 3 {
                    assert_eq!(layout.panes.len(), 2, "{share} in {cols} columns");
                }
            }
        }
    }
}
