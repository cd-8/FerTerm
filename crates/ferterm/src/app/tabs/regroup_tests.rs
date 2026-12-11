//! Tests of pinning tabs, of spreading the panes of a tab over tabs of their
//! own, and of gathering the panes of all the tabs in one.

use super::*;
use crate::command::Direction::{Down, Right};

const BLUE: Rgb = Rgb(0x02, 0x75, 0xd8);

fn pane(number: u32) -> PaneId {
    PaneId(number)
}

fn numbers(panes: Vec<PaneId>) -> Vec<u32> {
    panes.iter().map(|pane| pane.0).collect()
}

/// `count` tabs of one pane each, panes 0 up from there, with the last
/// active.
fn tabs_of(count: u32) -> Tabs {
    let mut tabs = Tabs::new(pane(0));
    for number in 1..count {
        let _ = tabs.new_tab(pane(number));
    }
    tabs
}

/// The row of tabs, each as the number of its focused pane.
fn row(tabs: &Tabs) -> Vec<u32> {
    tabs.tab_focuses().map(|pane| pane.0).collect()
}

/// The number of the pane the keyboard is for.
fn shown(tabs: &Tabs) -> Option<u32> {
    tabs.focused().map(|pane| pane.0)
}

/// Which tabs of the row are pinned.
fn pins(tabs: &Tabs) -> Vec<bool> {
    tabs.tab_marks().map(|mark| mark.pinned).collect()
}

/// Pins the tab whose pane is `number`.
fn pin(tabs: &mut Tabs, number: u32) {
    let index = tabs.tab_of(pane(number)).unwrap();
    assert!(tabs.pin_tab(index, true));
}

/// What a change that closes `panes` and nothing else is.
fn closed(panes: &[u32]) -> Change {
    Change {
        closed: panes.iter().copied().map(pane).collect(),
        ..Change::NONE
    }
}

/// What a change that only affects the cells of the panes is.
const LAYOUT: Change = Change {
    opened: None,
    divided: None,
    closed: Vec::new(),
    layout: true,
    focus: false,
};

/// Three tabs: pane 0; panes 1, 2 and 3, with 2 above 3 on the right of 1
/// and the focus in 3; and pane 4. The second is the active one.
fn mixed() -> Tabs {
    let mut tabs = Tabs::new(pane(0));
    let _ = tabs.new_tab(pane(1));
    let _ = tabs.split(Right, pane(2));
    let _ = tabs.split(Down, pane(3));
    let _ = tabs.new_tab(pane(4));
    let _ = tabs.select_tab(1);
    tabs
}

// Pinning.

#[test]
fn a_pinned_tab_goes_to_the_start_of_the_row_behind_those_pinned_before_it() {
    let mut tabs = tabs_of(5);
    assert!(!pins(&tabs).contains(&true));

    // Pinning another tab than the one on show leaves that one on show.
    assert!(tabs.pin_tab(3, true));
    assert_eq!(row(&tabs), [3, 0, 1, 2, 4]);
    assert_eq!(tabs.active(), Some(4));
    assert_eq!(shown(&tabs), Some(4));

    // And one that is on show stays on show, wherever it goes.
    assert!(tabs.toggle_pin_tab());
    assert_eq!(row(&tabs), [3, 4, 0, 1, 2]);
    assert_eq!(tabs.active(), Some(1));
    assert_eq!(shown(&tabs), Some(4));
    assert_eq!(pins(&tabs), [true, true, false, false, false]);
}

#[test]
fn a_tab_that_is_not_pinned_any_more_goes_behind_the_pinned_ones() {
    let mut tabs = tabs_of(5);
    pin(&mut tabs, 3);
    pin(&mut tabs, 1);
    pin(&mut tabs, 4);
    assert_eq!(row(&tabs), [3, 1, 4, 0, 2]);

    assert!(tabs.pin_tab(0, false));
    // Right behind those that are pinned still, and not where it was.
    assert_eq!(row(&tabs), [1, 4, 3, 0, 2]);
    assert_eq!(pins(&tabs), [true, true, false, false, false]);
    // The tab on show is the one it was.
    assert_eq!(shown(&tabs), Some(4));
    assert_eq!(tabs.active(), Some(1));
}

#[test]
fn a_tab_that_is_pinned_and_unpinned_at_the_end_of_the_pinned_ones_does_not_move() {
    let mut tabs = tabs_of(4);
    assert!(tabs.pin_tab(0, true));
    assert!(tabs.pin_tab(0, false));
    assert_eq!(row(&tabs), [0, 1, 2, 3]);
    assert_eq!(pins(&tabs), [false; 4]);
}

#[test]
fn pinning_what_is_pinned_or_a_tab_that_is_not_there_does_nothing() {
    let mut tabs = tabs_of(3);
    assert!(tabs.pin_tab(2, true));
    assert!(!tabs.pin_tab(0, true), "the tab that went there is pinned");
    assert!(!tabs.pin_tab(1, false), "not pinned to start with");
    assert!(!tabs.pin_tab(3, true));
    assert_eq!(row(&tabs), [2, 0, 1]);

    let mut empty = tabs_of(1);
    let _ = empty.close_tab();
    assert!(!empty.toggle_pin_tab());
    assert!(!empty.pin_tab(0, true));
}

#[test]
fn the_marks_say_which_tabs_are_pinned() {
    let mut tabs = tabs_of(3);
    assert!(tabs.pin_tab(1, true));
    let pinned: Vec<(bool, bool)> = tabs
        .tab_marks()
        .map(|mark| (mark.pinned, mark.activity))
        .collect();
    assert_eq!(pinned, [(true, false), (false, false), (false, false)]);
}

#[test]
fn closing_the_other_tabs_leaves_the_pinned_ones() {
    let mut tabs = tabs_of(5);
    pin(&mut tabs, 1);
    pin(&mut tabs, 3);
    assert_eq!(row(&tabs), [1, 3, 0, 2, 4]);
    let _ = tabs.select_tab(3);
    assert_eq!(shown(&tabs), Some(2));

    // The panes of the tabs that closed, in the order of the tabs.
    assert_eq!(tabs.close_other_tabs(), closed(&[0, 4]));
    assert_eq!(row(&tabs), [1, 3, 2]);
    assert_eq!(tabs.active(), Some(2));
    assert_eq!(shown(&tabs), Some(2));
    assert_eq!(pins(&tabs), [true, true, false]);
}

#[test]
fn closing_the_other_tabs_from_a_pinned_tab_leaves_the_other_pinned_ones_too() {
    let mut tabs = tabs_of(4);
    pin(&mut tabs, 0);
    pin(&mut tabs, 2);
    assert_eq!(row(&tabs), [0, 2, 1, 3]);
    let _ = tabs.select_tab(1);

    assert_eq!(tabs.close_other_tabs(), closed(&[1, 3]));
    assert_eq!(row(&tabs), [0, 2]);
    assert_eq!(shown(&tabs), Some(2));
}

#[test]
fn closing_the_tabs_to_the_right_leaves_the_pinned_ones_there_and_only_those() {
    let mut tabs = tabs_of(5);
    pin(&mut tabs, 2);
    pin(&mut tabs, 4);
    // Pinned tabs come first, so only one that is on the left of a tab that
    // is not pinned can be to its right if that is pinned itself.
    assert_eq!(row(&tabs), [2, 4, 0, 1, 3]);
    let _ = tabs.select_tab(0);
    assert_eq!(tabs.close_tabs_to_the_right(), closed(&[0, 1, 3]));
    assert_eq!(row(&tabs), [2, 4]);
    assert_eq!(shown(&tabs), Some(2));

    // With none of them pinned, they all close.
    let mut tabs = tabs_of(4);
    let _ = tabs.select_tab(1);
    assert_eq!(tabs.close_tabs_to_the_right(), closed(&[2, 3]));
    assert_eq!(row(&tabs), [0, 1]);
}

#[test]
fn closing_the_tabs_to_the_left_leaves_the_pinned_ones_and_keeps_the_active_one_active() {
    let mut tabs = tabs_of(5);
    pin(&mut tabs, 1);
    pin(&mut tabs, 3);
    assert_eq!(row(&tabs), [1, 3, 0, 2, 4]);
    assert_eq!(tabs.active(), Some(4));

    assert_eq!(tabs.close_tabs_to_the_left(), closed(&[0, 2]));
    assert_eq!(row(&tabs), [1, 3, 4]);
    assert_eq!(tabs.active(), Some(2));
    assert_eq!(shown(&tabs), Some(4));
}

#[test]
fn the_tab_to_go_back_to_is_still_there_if_it_was_pinned_and_forgotten_if_it_was_closed() {
    let mut tabs = tabs_of(3);
    pin(&mut tabs, 0);
    // The pinned tab is the one shown before the tab of pane 1 is.
    let _ = tabs.select_tab(0);
    let _ = tabs.select_tab(1);
    assert_eq!(tabs.close_other_tabs(), closed(&[2]));
    assert_eq!(row(&tabs), [0, 1]);
    assert_eq!(tabs.toggle_last_tab(), Change::SHOWN);
    assert_eq!(shown(&tabs), Some(0));

    // The tab shown before was not pinned, and is closed.
    let mut tabs = tabs_of(3);
    pin(&mut tabs, 0);
    let _ = tabs.select_tab(1);
    assert_eq!(tabs.close_other_tabs(), closed(&[2]));
    assert_eq!(tabs.toggle_last_tab(), Change::NONE);
}

#[test]
fn a_pinned_tab_is_closed_by_closing_that_tab() {
    let mut tabs = tabs_of(4);
    pin(&mut tabs, 2);
    pin(&mut tabs, 0);
    assert_eq!(row(&tabs), [2, 0, 1, 3]);

    // By its place in the row, as the button on the tab does.
    assert_eq!(
        tabs.close_tab_at(1),
        Change {
            closed: vec![pane(0)],
            ..Change::NONE
        }
    );
    assert_eq!(row(&tabs), [2, 1, 3]);
    assert_eq!(pins(&tabs), [true, false, false]);

    // And the active one, if it is pinned.
    let _ = tabs.select_tab(0);
    assert!(tabs.close_tab().closed == [pane(2)]);
    assert_eq!(row(&tabs), [1, 3]);
    assert_eq!(pins(&tabs), [false, false]);
}

#[test]
fn a_new_tab_goes_behind_the_pinned_ones_when_the_active_tab_is_among_them() {
    let mut tabs = tabs_of(3);
    pin(&mut tabs, 0);
    pin(&mut tabs, 1);
    assert_eq!(row(&tabs), [0, 1, 2]);
    let _ = tabs.select_tab(0);

    let _ = tabs.new_tab(pane(9));
    // Not between the two that are pinned.
    assert_eq!(row(&tabs), [0, 1, 9, 2]);
    assert_eq!(tabs.active(), Some(2));
    assert_eq!(pins(&tabs), [true, true, false, false]);
}

#[test]
fn a_pinned_tab_is_moved_among_the_pinned_ones_and_any_other_among_the_others() {
    let mut tabs = tabs_of(5);
    pin(&mut tabs, 0);
    pin(&mut tabs, 1);
    assert_eq!(row(&tabs), [0, 1, 2, 3, 4]);

    // Past the line, a tab stops at it.
    assert!(tabs.move_tab(4, 0));
    assert_eq!(row(&tabs), [0, 1, 4, 2, 3]);
    assert!(tabs.move_tab(0, 4));
    assert_eq!(row(&tabs), [1, 0, 4, 2, 3]);
    assert_eq!(pins(&tabs), [true, true, false, false, false]);

    // The first of the others goes no further to the left.
    let _ = tabs.select_tab(2);
    assert!(!tabs.move_tab_left());
    assert_eq!(row(&tabs), [1, 0, 4, 2, 3]);
    assert!(tabs.move_tab_right());
    assert_eq!(row(&tabs), [1, 0, 2, 4, 3]);
    assert_eq!(tabs.active(), Some(3));

    // And the last of the pinned ones goes no further to the right.
    let _ = tabs.select_tab(1);
    assert!(!tabs.move_tab_right());
    assert!(tabs.move_tab_left());
    assert_eq!(row(&tabs), [0, 1, 2, 4, 3]);
    assert_eq!(tabs.active(), Some(0));
}

// Exploding a tab.

#[test]
fn exploding_a_tab_gives_each_of_its_panes_a_tab_in_its_place() {
    let mut tabs = mixed();
    let before = numbers(tabs.panes());
    assert_eq!(before, [0, 1, 2, 3, 4]);
    assert_eq!(tabs.focused(), Some(pane(3)));

    // No pane is opened or closed: no shell is started or ended.
    assert_eq!(tabs.explode_tab(), LAYOUT);
    assert_eq!(row(&tabs), [0, 1, 2, 3, 4]);
    assert_eq!(numbers(tabs.panes()), before);
    assert_eq!(tabs.tab_count(), 5);
    // The tab of the pane that had the keyboard is on show.
    assert_eq!(tabs.active(), Some(3));
    assert_eq!(tabs.focused(), Some(pane(3)));
    for number in 0..5 {
        assert_eq!(tabs.tab_of(pane(number)), Some(number as usize));
    }
    let layout = tabs.layout(Size::new(9, 5));
    assert_eq!(layout.panes.len(), 1);
    assert_eq!(layout.separators, []);
}

#[test]
fn exploding_a_tab_whose_first_pane_has_the_focus_puts_the_other_tabs_after_it() {
    let mut tabs = mixed();
    let _ = tabs.focus(pane(1));
    assert_eq!(tabs.explode_tab(), LAYOUT);
    assert_eq!(row(&tabs), [0, 1, 2, 3, 4]);
    assert_eq!(tabs.active(), Some(1));
    assert_eq!(shown(&tabs), Some(1));
}

#[test]
fn the_tab_of_the_focused_pane_is_the_tab_that_was_there() {
    let mut tabs = mixed();
    assert!(tabs.rename_tab(1, "build"));
    assert!(tabs.set_tab_color(1, Some(BLUE)));
    let _ = tabs.focus(pane(2));
    let _ = tabs.explode_tab();

    let marks: Vec<(Option<&str>, Option<Rgb>)> = tabs
        .tab_marks()
        .map(|mark| (mark.name, mark.color))
        .collect();
    assert_eq!(
        marks,
        [
            (None, None),
            // The pieces share the colour, and have no name.
            (None, Some(BLUE)),
            (Some("build"), Some(BLUE)),
            (None, Some(BLUE)),
            (None, None),
        ]
    );
    assert_eq!(tabs.active(), Some(2));
}

#[test]
fn the_pieces_of_a_pinned_tab_are_pinned() {
    let mut tabs = mixed();
    assert!(tabs.toggle_pin_tab());
    assert_eq!(row(&tabs), [3, 0, 4]);
    let _ = tabs.explode_tab();
    assert_eq!(row(&tabs), [1, 2, 3, 0, 4]);
    assert_eq!(pins(&tabs), [true, true, true, false, false]);
    assert_eq!(tabs.active(), Some(2));
}

#[test]
fn the_pieces_of_a_tab_that_tells_of_activity_tell_of_it_too() {
    let mut tabs = mixed();
    assert_eq!(tabs.toggle_notify_on_activity(), Some(true));
    let _ = tabs.explode_tab();
    for _ in 0..tabs.tabs.len() {
        let _ = tabs.next_tab();
        let told = tabs.watch().on_activity();
        // Only the tab that was exploded had it, and its pieces.
        let pieces = [1, 2, 3].contains(&shown(&tabs).unwrap());
        assert_eq!(told, pieces, "{:?}", shown(&tabs));
    }
}

#[test]
fn exploding_ends_what_a_tab_had_of_zoom_and_broadcast() {
    let mut tabs = mixed();
    let _ = tabs.toggle_zoom();
    assert!(tabs.is_zoomed());
    let _ = tabs.explode_tab();
    assert!(!tabs.is_zoomed());
    assert!(!tabs.is_broadcasting());

    let mut tabs = mixed();
    assert!(tabs.toggle_broadcast());
    let _ = tabs.explode_tab();
    assert!(!tabs.is_broadcasting());
    assert_eq!(tabs.active_panes(), [pane(3)]);
}

#[test]
fn a_tab_that_goes_back_is_still_there_after_the_tab_before_it_is_exploded() {
    let mut tabs = mixed();
    // Tab 0 was shown before tab 1.
    let _ = tabs.select_tab(0);
    let _ = tabs.select_tab(2);
    let _ = tabs.select_tab(1);
    let _ = tabs.explode_tab();
    // Pane 4 was shown last; it is in the tab after the pieces now.
    let _ = tabs.toggle_last_tab();
    assert_eq!(shown(&tabs), Some(4));
    assert_eq!(tabs.active(), Some(4));
}

#[test]
fn a_tab_of_one_pane_cannot_be_exploded_and_nor_can_nothing() {
    let mut tabs = tabs_of(3);
    assert_eq!(tabs.explode_tab(), Change::NONE);
    assert_eq!(row(&tabs), [0, 1, 2]);

    let mut empty = Tabs::new(pane(0));
    let _ = empty.close_tab();
    assert_eq!(empty.explode_tab(), Change::NONE);
    assert!(empty.is_empty());
}

// Combining tabs.

#[test]
fn combining_brings_the_panes_of_every_tab_into_the_active_one() {
    let mut tabs = mixed();
    assert_eq!(tabs.combine_tabs(), LAYOUT);
    assert_eq!(tabs.tab_count(), 1);
    assert_eq!(tabs.active(), Some(0));
    // The panes of the active tab, and then each of the others.
    assert_eq!(numbers(tabs.panes()), [1, 2, 3, 0, 4]);
    assert_eq!(numbers(tabs.active_panes()), [1, 2, 3, 0, 4]);
    // The pane that had the keyboard has it still.
    assert_eq!(tabs.focused(), Some(pane(3)));
    for number in 0..5 {
        assert_eq!(tabs.tab_of(pane(number)), Some(0));
    }
}

#[test]
fn the_tabs_are_added_to_the_right_one_after_the_other_as_wide_as_each_other() {
    let mut tabs = mixed();
    let _ = tabs.combine_tabs();
    let grid = Size::new(43, 5);
    let layout = tabs.layout(grid);
    assert_eq!(layout.panes.len(), 5);

    let area = |number: u32| layout.area(pane(number)).unwrap();
    // The tab that was active, with its panes arranged as they were, and
    // then the tabs that were beside it, from the left to the right.
    assert_eq!(area(1).row, 0);
    assert_eq!(area(1).rows, 5);
    assert_eq!(area(2).col, area(3).col);
    assert_eq!(area(2).cols, area(3).cols);
    assert_eq!(area(2).row, 0);
    assert!(area(3).row > area(2).row);
    let columns = [area(1), area(2), area(0), area(4)];
    for pair in columns.windows(2) {
        assert!(pair[0].col + pair[0].cols < pair[1].col, "{pair:?}");
    }
    // Four panes side by side, as a user would count them.
    let widest = columns.iter().map(|area| area.cols).max().unwrap();
    let narrowest = columns.iter().map(|area| area.cols).min().unwrap();
    assert!(widest - narrowest <= 1, "{columns:?}");
    assert_eq!(layout.separators.len(), 4);
}

#[test]
fn the_active_tab_keeps_its_name_its_colour_and_its_pin_when_it_is_combined() {
    let mut tabs = mixed();
    assert!(tabs.rename_tab(1, "work"));
    assert!(tabs.set_tab_color(1, Some(BLUE)));
    assert!(tabs.rename_tab(0, "other"));
    assert!(tabs.pin_tab(2, true));
    let _ = tabs.toggle_pin_tab();
    assert_eq!(tabs.active(), Some(1));
    assert_eq!(pins(&tabs), [true, true, false]);

    let _ = tabs.combine_tabs();
    let marks: Vec<_> = tabs.tab_marks().collect();
    assert_eq!(marks.len(), 1);
    assert_eq!(marks[0].name, Some("work"));
    assert_eq!(marks[0].color, Some(BLUE));
    assert!(marks[0].pinned);
}

#[test]
fn tabs_before_the_active_one_are_added_to_its_right_too() {
    let mut tabs = tabs_of(3);
    let _ = tabs.select_tab(1);
    let _ = tabs.combine_tabs();
    assert_eq!(numbers(tabs.panes()), [1, 0, 2]);
    assert_eq!(shown(&tabs), Some(1));
    let layout = tabs.layout(Size::new(21, 3));
    let col = |number: u32| layout.area(pane(number)).unwrap().col;
    assert!(col(1) < col(0) && col(0) < col(2));
}

#[test]
fn combining_ends_the_zoom_and_drops_the_broadcast_of_the_tabs_that_are_joined() {
    let mut tabs = mixed();
    assert!(tabs.toggle_broadcast());
    let _ = tabs.toggle_zoom();
    let _ = tabs.select_tab(0);
    let _ = tabs.select_tab(1);
    assert!(tabs.is_zoomed());
    let _ = tabs.combine_tabs();
    assert!(!tabs.is_zoomed());
    // It was the active tab's, which it keeps.
    assert!(tabs.is_broadcasting());
    assert_eq!(tabs.layout(Size::new(43, 5)).panes.len(), 5);

    // Another tab's broadcast goes with that tab.
    let mut tabs = mixed();
    let _ = tabs.select_tab(1);
    assert!(tabs.toggle_broadcast());
    let _ = tabs.select_tab(0);
    let _ = tabs.combine_tabs();
    assert!(!tabs.is_broadcasting());
}

#[test]
fn nothing_is_left_to_go_back_to_after_combining() {
    let mut tabs = mixed();
    let _ = tabs.select_tab(2);
    let _ = tabs.combine_tabs();
    assert_eq!(tabs.toggle_last_tab(), Change::NONE);
    assert_eq!(tabs.next_tab(), Change::NONE);
}

#[test]
fn one_tab_has_nothing_to_combine() {
    let mut tabs = Tabs::new(pane(0));
    let _ = tabs.split(Right, pane(1));
    assert_eq!(tabs.combine_tabs(), Change::NONE);
    assert_eq!(numbers(tabs.panes()), [0, 1]);

    let mut empty = tabs_of(1);
    let _ = empty.close_tab();
    assert_eq!(empty.combine_tabs(), Change::NONE);
}

#[test]
fn combining_and_exploding_again_gives_each_pane_a_tab() {
    let mut tabs = mixed();
    let _ = tabs.combine_tabs();
    let panes = numbers(tabs.panes());
    let _ = tabs.explode_tab();
    assert_eq!(tabs.tab_count(), 5);
    assert_eq!(numbers(tabs.panes()), panes);
    assert_eq!(row(&tabs), panes);
    assert_eq!(shown(&tabs), Some(3));
}
