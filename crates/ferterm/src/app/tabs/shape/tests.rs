//! Tests of describing the tabs as plain values and making them again, and
//! of the tabs that were closed being kept.

use ferterm_core::Size;

use super::super::testing::{Dice, picture};
use super::*;
use crate::app::tabs::Axis;
use crate::command::Direction::{Down, Right};

const BLUE: Rgb = Rgb(0x02, 0x75, 0xd8);
const RED: Rgb = Rgb(0xd9, 0x53, 0x4f);
const HALF: u32 = 1 << 15;

fn pane(number: u32) -> PaneId {
    PaneId(number)
}

fn leaf(number: u32) -> Box<Shape> {
    Box::new(Shape::Pane(pane(number)))
}

fn fork(axis: Axis, first: Box<Shape>, second: Box<Shape>) -> Box<Shape> {
    Box::new(Shape::Split {
        axis,
        share: HALF,
        first,
        second,
    })
}

/// A tab of the panes 1, 2 and 3, named and coloured, with 3 zoomed:
///
/// ```text
/// ┌───┬───┐
/// │   │ 2 │
/// │ 1 ├───┤
/// │   │ 3 │
/// └───┴───┘
/// ```
fn build_three() -> TabShape {
    TabShape {
        shape: *fork(
            Axis::Vertical,
            leaf(1),
            fork(Axis::Horizontal, leaf(2), leaf(3)),
        ),
        focused: pane(3),
        zoomed: Some(pane(3)),
        name: Some("build & test".to_owned()),
        color: Some(BLUE),
        pinned: false,
    }
}

/// Three tabs: pane 0, then the tab that `build_three` describes, then
/// pane 4. The middle one is shown.
fn three_tabs() -> Tabs {
    let mut tabs = Tabs::new(pane(0));
    let _ = tabs.new_tab(pane(1));
    let _ = tabs.split(Right, pane(2));
    let _ = tabs.split(Down, pane(3));
    assert!(tabs.rename_tab(1, "build & test"));
    assert!(tabs.set_tab_color(1, Some(BLUE)));
    let _ = tabs.toggle_zoom();
    let _ = tabs.new_tab(pane(4));
    let _ = tabs.select_tab(1);
    tabs
}

/// The shape of a tab of one pane.
fn single(number: u32) -> TabShape {
    TabShape {
        shape: Shape::Pane(pane(number)),
        focused: pane(number),
        zoomed: None,
        name: None,
        color: None,
        pinned: false,
    }
}

fn numbers(panes: Vec<PaneId>) -> Vec<u32> {
    panes.iter().map(|pane| pane.0).collect()
}

// Describing.

#[test]
fn every_tab_is_described_with_its_panes_its_focus_its_zoom_its_name_and_its_colour() {
    let tabs = three_tabs();
    assert_eq!(tabs.shapes(), [single(0), build_three(), single(4)]);
}

#[test]
fn a_tab_that_has_no_name_and_no_colour_is_described_without() {
    let tabs = Tabs::new(pane(9));
    assert_eq!(tabs.shapes(), [single(9)]);
    let mut empty = Tabs::new(pane(0));
    let _ = empty.close_tab();
    assert_eq!(empty.shapes(), []);
}

// Making tabs again.

#[test]
fn tabs_are_made_again_from_their_description_as_they_were() {
    let tabs = three_tabs();
    let shapes = tabs.shapes();
    let again = Tabs::restore(&shapes, 1).unwrap();
    assert_eq!(again.shapes(), shapes);
    assert_eq!(again.active(), Some(1));
    assert_eq!(again.focused(), tabs.focused());
    assert_eq!(numbers(again.panes()), numbers(tabs.panes()));
    for grid in [Size::new(80, 24), Size::new(7, 3), Size::new(1, 1), Size::new(0, 5)] {
        assert_eq!(again.layout(grid), tabs.layout(grid), "{grid:?}");
    }
    assert!(again.is_zoomed());
    let names: Vec<_> = again.tab_marks().map(|mark| mark.name).collect();
    assert_eq!(names, [None, Some("build & test"), None]);
}

#[test]
fn the_active_tab_is_the_one_that_was_asked_for_or_the_last() {
    let shapes = [single(0), single(1), single(2)];
    for (asked, expected) in [(0, 0), (1, 1), (2, 2), (3, 2), (usize::MAX, 2)] {
        let tabs = Tabs::restore(&shapes, asked).unwrap();
        assert_eq!(tabs.active(), Some(expected), "{asked}");
        assert_eq!(tabs.focused(), Some(pane(expected as u32)));
    }
}

#[test]
fn no_tabs_and_panes_held_twice_are_no_tabs() {
    assert!(Tabs::restore(&[], 0).is_none());
    // Twice in one tab.
    let twice = TabShape {
        shape: *fork(Axis::Vertical, leaf(1), leaf(1)),
        ..single(1)
    };
    assert!(Tabs::restore(&[twice], 0).is_none());
    // Once in each of two tabs.
    assert!(Tabs::restore(&[single(1), single(2), single(1)], 0).is_none());
}

#[test]
fn a_focus_that_is_not_in_the_tab_goes_to_the_first_pane_and_a_zoom_goes_with_the_focus() {
    let lost = TabShape {
        focused: pane(7),
        zoomed: None,
        ..build_three()
    };
    let tabs = Tabs::restore(&[lost], 0).unwrap();
    assert_eq!(tabs.focused(), Some(pane(1)));

    // A pane that is zoomed while another has the focus is not zoomed.
    let strange = TabShape {
        focused: pane(1),
        zoomed: Some(pane(3)),
        ..build_three()
    };
    let tabs = Tabs::restore(&[strange], 0).unwrap();
    assert_eq!(tabs.focused(), Some(pane(1)));
    assert!(!tabs.is_zoomed());

    // Nor is the only pane that there is.
    let alone = TabShape {
        zoomed: Some(pane(5)),
        ..single(5)
    };
    assert!(!Tabs::restore(&[alone], 0).unwrap().is_zoomed());
}

#[test]
fn tabs_that_are_made_again_go_on_as_any_do() {
    let mut tabs = Tabs::restore(&three_tabs().shapes(), 1).unwrap();
    // Nothing is left of the tab that was shown before, and none has any
    // activity.
    assert_eq!(tabs.toggle_last_tab(), Change::NONE);
    assert!(tabs.tab_marks().all(|mark| !mark.activity));

    // New tabs and panes are told apart from those that were made again.
    let opened = tabs.new_tab(pane(10));
    assert_eq!(opened.opened, Some(pane(10)));
    let _ = tabs.split(Right, pane(11));
    let ids: HashSet<u64> = tabs.tabs.iter().map(|tab| tab.id).collect();
    assert_eq!(ids.len(), 4);
    assert_eq!(tabs.tab_count(), 4);

    // And one of them can be closed with the shell that goes with it.
    let closed = tabs.close(pane(2));
    assert_eq!(numbers(closed.closed), [2]);
    assert_eq!(tabs.tab_of(pane(2)), None);
}

// The tabs that go.

#[test]
fn a_tab_that_is_closed_is_described_as_it_was_and_where_it_was() {
    let mut tabs = three_tabs();
    let _ = tabs.close_tab();
    assert_eq!(
        tabs.take_closed(),
        [Closed {
            index: 1,
            tab: build_three()
        }]
    );
    // It is told of once.
    assert_eq!(tabs.take_closed(), []);

    let _ = tabs.close_tab_at(0);
    assert_eq!(
        tabs.take_closed(),
        [Closed {
            index: 0,
            tab: single(0)
        }]
    );
}

#[test]
fn a_tab_goes_when_its_last_pane_closes_and_not_before() {
    let mut tabs = three_tabs();
    // Two of the three panes of the tab: the tab is still there.
    let _ = tabs.close(pane(2));
    let _ = tabs.close(pane(3));
    assert_eq!(tabs.take_closed(), []);
    // The last of them, and the tab goes, as it had become.
    let _ = tabs.close(pane(1));
    let closed = tabs.take_closed();
    assert_eq!(closed.len(), 1);
    assert_eq!(closed[0].index, 1);
    assert_eq!(closed[0].tab.shape, Shape::Pane(pane(1)));
    assert_eq!(closed[0].tab.name.as_deref(), Some("build & test"));
    assert_eq!(closed[0].tab.color, Some(BLUE));
}

#[test]
fn several_tabs_closed_together_are_each_described_with_the_place_they_had() {
    let mut tabs = Tabs::new(pane(0));
    for number in 1..5 {
        let _ = tabs.new_tab(pane(number));
    }
    assert!(tabs.rename_tab(3, "three"));
    let _ = tabs.select_tab(2);
    let _ = tabs.close_tabs_to_the_right();
    let closed = tabs.take_closed();
    let places: Vec<(usize, Vec<u32>)> = closed
        .iter()
        .map(|closed| (closed.index, numbers(closed.tab.shape.panes())))
        .collect();
    assert_eq!(places, [(3, vec![3]), (4, vec![4])]);
    assert_eq!(closed[0].tab.name.as_deref(), Some("three"));

    let _ = tabs.close_tabs_to_the_left();
    let places: Vec<(usize, Vec<u32>)> = tabs
        .take_closed()
        .iter()
        .map(|closed| (closed.index, numbers(closed.tab.shape.panes())))
        .collect();
    assert_eq!(places, [(0, vec![0]), (1, vec![1])]);

    let mut tabs = Tabs::new(pane(0));
    for number in 1..4 {
        let _ = tabs.new_tab(pane(number));
    }
    let _ = tabs.select_tab(1);
    let _ = tabs.close_other_tabs();
    let kept: Vec<Vec<u32>> = tabs
        .take_closed()
        .iter()
        .map(|closed| numbers(closed.tab.shape.panes()))
        .collect();
    assert_eq!(kept, [vec![0], vec![2], vec![3]]);
}

#[test]
fn only_the_latest_of_the_tabs_that_went_are_held_for_whoever_asks() {
    let mut tabs = Tabs::new(pane(0));
    for number in 1..=(CLOSED_KEPT as u32 + 8) {
        let _ = tabs.new_tab(pane(number));
        let _ = tabs.close_tab();
    }
    let closed = tabs.take_closed();
    assert_eq!(closed.len(), CLOSED_KEPT);
    let first = closed.first().unwrap().tab.shape.panes()[0].0;
    let last = closed.last().unwrap().tab.shape.panes()[0].0;
    assert_eq!((first, last), (9, CLOSED_KEPT as u32 + 8));
}

// Opening a tab again.

#[test]
fn a_tab_that_was_closed_is_opened_where_it_was_and_shown() {
    let mut tabs = three_tabs();
    let _ = tabs.close_tab();
    let closed = tabs.take_closed().remove(0);
    // Closing it showed another tab.
    assert_eq!(tabs.shapes(), [single(0), single(4)]);

    let change = tabs.insert_tab(closed.index, &closed.tab);
    assert!(change.layout && change.focus);
    assert_eq!(tabs.shapes(), [single(0), build_three(), single(4)]);
    assert_eq!(tabs.active(), Some(1));
    assert_eq!(tabs.focused(), Some(pane(3)));
    // The tab that was shown is the one to go back to.
    let _ = tabs.toggle_last_tab();
    assert_eq!(tabs.focused(), Some(pane(4)));
    let _ = tabs.toggle_last_tab();
    assert_eq!(tabs.focused(), Some(pane(3)));
}

#[test]
fn a_tab_is_opened_last_if_the_row_is_shorter_than_where_it_was() {
    let mut tabs = Tabs::new(pane(0));
    let change = tabs.insert_tab(40, &single(1));
    assert!(change.layout);
    assert_eq!(tabs.shapes(), [single(0), single(1)]);
    assert_eq!(tabs.active(), Some(1));
}

#[test]
fn a_tab_that_is_opened_before_the_active_one_leaves_that_one_where_it_is_in_the_row() {
    let mut tabs = Tabs::new(pane(0));
    let _ = tabs.new_tab(pane(1));
    let _ = tabs.new_tab(pane(2));
    assert_eq!(tabs.active(), Some(2));
    let _ = tabs.insert_tab(0, &single(7));
    assert_eq!(tabs.active(), Some(0));
    let _ = tabs.toggle_last_tab();
    // The tab with pane 2, which has moved up one.
    assert_eq!(tabs.active(), Some(3));
    assert_eq!(tabs.focused(), Some(pane(2)));
}

#[test]
fn a_tab_whose_panes_are_held_is_not_opened() {
    let mut tabs = three_tabs();
    let before = tabs.shapes();
    // One pane of it is, and the tab has two of one pane.
    assert_eq!(tabs.insert_tab(0, &single(4)), Change::NONE);
    let twice = TabShape {
        shape: *fork(Axis::Vertical, leaf(8), leaf(8)),
        ..single(8)
    };
    assert_eq!(tabs.insert_tab(0, &twice), Change::NONE);
    assert_eq!(tabs.shapes(), before);
}

#[test]
fn a_tab_is_opened_in_a_model_that_has_none() {
    let mut tabs = Tabs::new(pane(0));
    let _ = tabs.close_tab();
    assert!(tabs.is_empty());
    let change = tabs.insert_tab(3, &build_three());
    assert!(change.layout);
    assert_eq!(tabs.shapes(), [build_three()]);
    assert_eq!(tabs.active(), Some(0));
}

// Any order.

/// `shape` with its panes numbered from `first` in the order they are
/// listed, as a tab that is opened again is given the numbers of new panes.
fn renumbered(shape: &TabShape, first: u32) -> TabShape {
    let old = shape.shape.panes();
    let new = |pane: PaneId| {
        let at = old.iter().position(|&held| held == pane).unwrap();
        PaneId(first + at as u32)
    };
    fn walk(shape: &Shape, new: &dyn Fn(PaneId) -> PaneId) -> Shape {
        match shape {
            Shape::Pane(pane) => Shape::Pane(new(*pane)),
            Shape::Split {
                axis,
                share,
                first,
                second,
            } => Shape::Split {
                axis: *axis,
                share: *share,
                first: Box::new(walk(first, new)),
                second: Box::new(walk(second, new)),
            },
        }
    }
    TabShape {
        shape: walk(&shape.shape, &new),
        focused: new(shape.focused),
        zoomed: shape.zoomed.map(new),
        ..shape.clone()
    }
}


// Pinned tabs.

/// The shape of a tab of one pane that is pinned.
fn pinned_single(number: u32) -> TabShape {
    TabShape {
        pinned: true,
        ..single(number)
    }
}

/// The panes of the tabs, each tab as its focused pane, and which of them
/// are pinned.
fn row_of(tabs: &Tabs) -> (Vec<u32>, Vec<bool>) {
    let row = tabs.tab_focuses().map(|pane| pane.0).collect();
    (row, tabs.tab_marks().map(|mark| mark.pinned).collect())
}

#[test]
fn a_pinned_tab_is_described_pinned_and_made_again_pinned() {
    let mut tabs = three_tabs();
    assert!(tabs.toggle_pin_tab());
    let shapes = tabs.shapes();
    // The pinned tab is the first of the row now, and the only one.
    assert!(shapes[0].pinned);
    assert_eq!(shapes[0].shape.panes(), build_three().shape.panes());
    assert!(shapes[1..].iter().all(|shape| !shape.pinned));
    let again = Tabs::restore(&shapes, 0).unwrap();
    assert_eq!(again.shapes(), shapes);
    assert_eq!(row_of(&again), (vec![3, 0, 4], vec![true, false, false]));
}

#[test]
fn tabs_described_with_a_pinned_one_after_one_that_is_not_are_made_with_the_pinned_ones_first() {
    // What a file that was edited by hand, or another version, may hold.
    let shapes = [single(0), pinned_single(1), single(2), pinned_single(3)];
    let tabs = Tabs::restore(&shapes, 2).unwrap();
    assert_eq!(
        row_of(&tabs),
        (vec![1, 3, 0, 2], vec![true, true, false, false])
    );
    // The tab that was shown is still the one, wherever it is now.
    assert_eq!(tabs.focused(), Some(pane(2)));
    assert_eq!(tabs.active(), Some(3));
    // Every pane is where it was, and no pane is twice or lost.
    assert_eq!(numbers(tabs.panes()), [1, 3, 0, 2]);
}

#[test]
fn a_pinned_tab_that_was_closed_is_opened_again_pinned_among_the_pinned_ones() {
    let mut tabs = Tabs::new(pane(0));
    for number in 1..5 {
        let _ = tabs.new_tab(pane(number));
    }
    let _ = tabs.select_tab(3);
    assert!(tabs.toggle_pin_tab());
    // The row is 3, 0, 1, 2, 4 now: the tab of pane 1 is the third.
    let _ = tabs.select_tab(2);
    assert!(tabs.toggle_pin_tab());
    // Pinned first, in the order they were pinned: 3 and 1.
    assert_eq!(row_of(&tabs).0, [3, 1, 0, 2, 4]);
    let _ = tabs.close_tab_at(0);
    let closed = tabs.take_closed().remove(0);
    assert_eq!((closed.index, closed.tab.pinned), (0, true));
    // The tab that was pinned first is the first again, and is still pinned.
    let _ = tabs.insert_tab(closed.index, &closed.tab);
    assert_eq!(
        row_of(&tabs),
        (vec![3, 1, 0, 2, 4], vec![true, true, false, false, false])
    );
}

#[test]
fn a_tab_is_opened_where_it_was_but_never_among_the_pinned_ones_unless_it_is_pinned() {
    let mut tabs = Tabs::new(pane(0));
    for number in 1..4 {
        let _ = tabs.new_tab(pane(number));
    }
    let _ = tabs.select_tab(1);
    assert!(tabs.toggle_pin_tab());
    let _ = tabs.select_tab(2);
    assert!(tabs.toggle_pin_tab());
    assert_eq!(row_of(&tabs).0, [1, 2, 0, 3]);
    // A tab that was not pinned and was at the start of the row.
    let _ = tabs.insert_tab(0, &single(8));
    assert_eq!(row_of(&tabs).0, [1, 2, 8, 0, 3]);
    // A tab that was pinned, and went when the row was longer, is last of
    // the pinned.
    let _ = tabs.insert_tab(40, &pinned_single(9));
    assert_eq!(row_of(&tabs).0, [1, 2, 9, 8, 0, 3]);
    assert_eq!(row_of(&tabs).1, [true, true, true, false, false, false]);
    // And the tab that was shown is the one that was opened.
    assert_eq!(tabs.focused(), Some(pane(9)));
}

#[test]
fn tabs_closed_together_leave_the_pinned_ones_and_are_described_where_they_were() {
    let mut tabs = Tabs::new(pane(0));
    for number in 1..5 {
        let _ = tabs.new_tab(pane(number));
    }
    let _ = tabs.select_tab(3);
    assert!(tabs.toggle_pin_tab());
    // The row is 3, 0, 1, 2, 4 with 3 pinned and shown; 1 is pinned too.
    let _ = tabs.select_tab(2);
    assert!(tabs.toggle_pin_tab());
    let _ = tabs.select_tab(2);
    assert_eq!(row_of(&tabs).0, [3, 1, 0, 2, 4]);
    let _ = tabs.close_other_tabs();
    let went: Vec<(usize, Vec<u32>)> = tabs
        .take_closed()
        .iter()
        .map(|closed| (closed.index, numbers(closed.tab.shape.panes())))
        .collect();
    // The two that are not pinned and are not the one shown.
    assert_eq!(went, [(3, vec![2]), (4, vec![4])]);
    assert_eq!(row_of(&tabs), (vec![3, 1, 0], vec![true, true, false]));
}
#[test]
fn whatever_is_done_to_the_tabs_they_are_described_and_made_again_as_they_are() {
    let mut dice = Dice(11);
    let mut tabs = Tabs::new(pane(0));
    let mut next = 1;
    let mut buried: Vec<Closed> = Vec::new();
    for step in 0..600 {
        let held = tabs.panes();
        let before: HashSet<PaneId> = held.iter().copied().collect();
        next += 1;
        let fresh = pane(next);
        let change = if tabs.is_empty() {
            tabs.new_tab(fresh)
        } else {
            match dice.roll(14) {
                0 | 1 => tabs.new_tab(fresh),
                2 | 3 => tabs.split(dice.pick(&[Right, Down]), fresh),
                4 => tabs.close(held[dice.roll(held.len() as u64) as usize]),
                5 => tabs.close_tab(),
                6 => tabs.close_tab_at(dice.roll(6) as usize),
                7 => tabs.close_other_tabs(),
                8 => tabs.close_tabs_to_the_right(),
                9 => tabs.close_tabs_to_the_left(),
                10 => tabs.toggle_zoom(),
                11 => {
                    tabs.rename_tab(dice.roll(4) as usize, "named");
                    Change::NONE
                }
                12 => {
                    tabs.set_tab_color(dice.roll(4) as usize, Some(RED));
                    Change::NONE
                }
                _ => match buried.pop() {
                    Some(closed) => {
                        let tab = renumbered(&closed.tab, next + 1);
                        next += tab.shape.panes().len() as u32;
                        tabs.insert_tab(closed.index, &tab)
                    }
                    None => Change::NONE,
                },
            }
        };

        // What went is a tab described whole, and nothing that is held.
        let gone = tabs.take_closed();
        for closed in &gone {
            for pane in closed.tab.shape.panes() {
                assert!(change.closed.contains(&pane), "step {step}: {pane:?}");
                assert!(tabs.tab_of(pane).is_none(), "step {step}: {pane:?}");
                assert!(before.contains(&pane), "step {step}: {pane:?}");
            }
        }
        buried.extend(gone);
        let excess = buried.len().saturating_sub(8);
        buried.drain(..excess);

        // What is held is described, and described again as it is.
        let shapes = tabs.shapes();
        assert_eq!(shapes.len(), tabs.tab_count(), "step {step}");
        if let Some(active) = tabs.active() {
            let again = Tabs::restore(&shapes, active).unwrap();
            assert_eq!(again.shapes(), shapes, "step {step}");
            assert_eq!(again.focused(), tabs.focused(), "step {step}");
            for grid in [Size::new(40, 12), Size::new(9, 4)] {
                let layout = again.layout(grid);
                picture(&layout, grid);
                assert_eq!(layout, tabs.layout(grid), "step {step}");
            }
        } else {
            assert!(Tabs::restore(&shapes, 0).is_none());
        }
    }
}
