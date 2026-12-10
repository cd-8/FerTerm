//! The tests of `arrange`: zoom, the lines between panes, reading order and
//! broadcast, on the model of tabs.

use super::*;

/// What a change that only affects the cells of the panes is.
const LAYOUT: Change = Change {
    opened: None,
    divided: None,
    closed: Vec::new(),
    layout: true,
    focus: false,
};

/// What a change that moves the focus and nothing else is.
const FOCUS: Change = Change {
    opened: None,
    divided: None,
    closed: Vec::new(),
    layout: false,
    focus: true,
};

/// What a change that moves the focus and the cells is.
const FOCUS_AND_LAYOUT: Change = Change {
    opened: None,
    divided: None,
    closed: Vec::new(),
    layout: true,
    focus: true,
};

/// The picture of `three` when pane 2 has all the cells.
fn zoomed_three() -> Vec<String> {
    vec!["222222222".to_string(); 5]
}

/// The picture of `three`.
fn plain_three() -> Vec<String> {
    drawn(&three())
}

/// What the panes of `three` are in `GRID` when the line between the
/// column of pane 0 and the other two is moved to leave `first` cells to
/// pane 0.
fn columns(first: usize) -> Vec<String> {
    let rows = ["1111111", "1111111", "-------", "2222222", "2222222"];
    let left = "0".repeat(first);
    rows.iter()
        .map(|row| format!("{left}|{}", &row[..8 - first]))
        .collect()
}

// Zoom.

#[test]
fn zooming_gives_the_focused_pane_every_cell_and_zooming_again_takes_it_back() {
    let mut tabs = three();
    assert!(!tabs.is_zoomed());
    assert_eq!(tabs.toggle_zoom(), LAYOUT);
    assert!(tabs.is_zoomed());
    assert_eq!(drawn(&tabs), zoomed_three());
    assert_eq!(tabs.layout(GRID).separators, []);
    // Nothing of the model went with it.
    assert_eq!(tabs.panes(), panes([0, 1, 2]));
    assert_eq!(focused(&tabs), Some(2));

    assert_eq!(tabs.toggle_zoom(), LAYOUT);
    assert!(!tabs.is_zoomed());
    assert_eq!(drawn(&tabs), plain_three());
}

#[test]
fn the_pane_zoomed_is_the_one_with_the_focus() {
    let mut tabs = three();
    assert_eq!(go(&mut tabs, Up), Some(1));
    assert_eq!(tabs.toggle_zoom(), LAYOUT);
    assert_eq!(drawn(&tabs), vec!["111111111".to_string(); 5]);
    assert_eq!(tabs.layout(GRID).panes, [(pane(1), Area::of(GRID))]);
}

#[test]
fn a_tab_of_one_pane_has_nothing_to_zoom_to() {
    let mut tabs = Tabs::new(pane(0));
    assert_eq!(tabs.toggle_zoom(), Change::NONE);
    assert!(!tabs.is_zoomed());
    assert_eq!(tabs.layout(GRID).panes, [(pane(0), Area::of(GRID))]);
}

#[test]
fn the_zoom_of_a_pane_ends_when_the_focus_moves() {
    for (way, to) in [(Left, 0), (Up, 1)] {
        let mut tabs = three();
        assert_eq!(tabs.toggle_zoom(), LAYOUT);
        assert_eq!(tabs.move_focus(way), FOCUS_AND_LAYOUT, "{way:?}");
        assert!(!tabs.is_zoomed());
        assert_eq!(focused(&tabs), Some(to));
        assert_eq!(drawn(&tabs), plain_three());
    }

    // Where there is no pane to go to the zoom ends all the same, and the
    // focus stays.
    let mut tabs = three();
    assert_eq!(tabs.toggle_zoom(), LAYOUT);
    assert_eq!(tabs.move_focus(Right), LAYOUT);
    assert_eq!(focused(&tabs), Some(2));
    assert_eq!(drawn(&tabs), plain_three());
    // And with no zoom the focus staying is no change at all.
    assert_eq!(tabs.move_focus(Right), Change::NONE);
}

#[test]
fn the_zoom_ends_when_another_pane_is_given_the_focus_and_not_when_the_same_is() {
    let mut tabs = three();
    assert_eq!(tabs.toggle_zoom(), LAYOUT);
    // A click in the one pane there is on show.
    assert_eq!(tabs.focus(pane(2)), Change::NONE);
    assert!(tabs.is_zoomed());
    // Nothing that is not held, either.
    assert_eq!(tabs.focus(pane(9)), Change::NONE);
    assert!(tabs.is_zoomed());

    assert_eq!(tabs.focus(pane(0)), FOCUS_AND_LAYOUT);
    assert!(!tabs.is_zoomed());
    assert_eq!(focused(&tabs), Some(0));
}

#[test]
fn the_zoom_ends_when_a_pane_is_split_off_the_zoomed_one() {
    let mut tabs = three();
    assert_eq!(tabs.toggle_zoom(), LAYOUT);
    split(&mut tabs, Right, 3);
    assert!(!tabs.is_zoomed());
    assert_eq!(focused(&tabs), Some(3));
    assert_eq!(
        drawn(&tabs),
        [
            "0000|1111",
            "0000|1111",
            "0000|----",
            "0000|22|3",
            "0000|22|3"
        ]
    );
}

#[test]
fn the_zoom_ends_when_any_pane_of_the_tab_closes() {
    // The zoomed pane itself: the focus goes to its neighbour, and all
    // the panes are on show.
    let mut tabs = three();
    assert_eq!(tabs.toggle_zoom(), LAYOUT);
    assert_eq!(tabs.close(pane(2)), closed(&[2], true, true));
    assert!(!tabs.is_zoomed());
    assert_eq!(focused(&tabs), Some(1));
    assert_eq!(drawn(&tabs), ["0000|1111"; 5]);

    // One that was out of sight: the zoom ends and the focus stays.
    let mut tabs = three();
    assert_eq!(tabs.toggle_zoom(), LAYOUT);
    assert_eq!(tabs.close(pane(0)), closed(&[0], true, false));
    assert!(!tabs.is_zoomed());
    assert_eq!(focused(&tabs), Some(2));
    assert_eq!(
        drawn(&tabs),
        [
            "111111111",
            "111111111",
            "---------",
            "222222222",
            "222222222"
        ]
    );
}

#[test]
fn a_zoom_is_the_tabs_own_and_is_kept_while_another_tab_is_on_show() {
    let mut tabs = five_in_three_tabs();
    assert_eq!(tabs.select_tab(1), SHOWN);
    assert_eq!(focused(&tabs), Some(3));
    assert_eq!(tabs.toggle_zoom(), LAYOUT);
    assert!(tabs.is_zoomed());

    assert_eq!(tabs.select_tab(2), SHOWN);
    assert!(!tabs.is_zoomed(), "the tab on show is another");
    assert_eq!(tabs.toggle_zoom(), Change::NONE, "a tab of one pane");
    assert_eq!(tabs.select_tab(0), SHOWN);
    assert!(!tabs.is_zoomed());

    assert_eq!(tabs.select_tab(1), SHOWN);
    assert!(tabs.is_zoomed());
    assert_eq!(drawn(&tabs), zoomed_three_of(3));
}

/// The picture of a zoomed tab: all of the cells are pane `number`'s.
fn zoomed_three_of(number: u32) -> Vec<String> {
    vec![number.to_string().repeat(9); 5]
}

#[test]
fn a_pane_that_closes_in_a_zoomed_tab_out_of_sight_ends_its_zoom() {
    let mut tabs = five_in_three_tabs();
    assert_eq!(tabs.select_tab(1), SHOWN);
    assert_eq!(tabs.toggle_zoom(), LAYOUT);
    assert_eq!(tabs.select_tab(2), SHOWN);

    // Pane 2 is in the zoomed tab, which is not on show: nothing to look
    // at again.
    assert_eq!(tabs.close(pane(2)), closed(&[2], false, false));
    assert_eq!(tabs.select_tab(1), SHOWN);
    assert!(!tabs.is_zoomed());
}

// Reading order.

#[test]
fn the_focus_goes_to_the_next_pane_in_reading_order_and_round_to_the_first() {
    let mut tabs = three();
    assert_eq!(focused(&tabs), Some(2));
    // 0 is the one on the left, then 1 above 2.
    assert_eq!(tabs.focus_next(), FOCUS);
    assert_eq!(focused(&tabs), Some(0));
    assert_eq!(tabs.focus_next(), FOCUS);
    assert_eq!(focused(&tabs), Some(1));
    assert_eq!(tabs.focus_next(), FOCUS);
    assert_eq!(focused(&tabs), Some(2));
    assert_eq!(tabs.focus_next(), FOCUS);
    assert_eq!(focused(&tabs), Some(0));
}

#[test]
fn the_focus_goes_to_the_previous_pane_and_round_to_the_last() {
    let mut tabs = three();
    for expected in [1, 0, 2, 1] {
        assert_eq!(tabs.focus_previous(), FOCUS);
        assert_eq!(focused(&tabs), Some(expected));
    }
}

#[test]
fn panes_are_read_by_where_they_are_and_not_by_when_they_were_made() {
    // Pane 1 on the left of 0, and 2 above 0: the one on the left is read
    // first, then the one that begins as far up on its right, then the one
    // below it.
    let mut tabs = Tabs::new(pane(0));
    split(&mut tabs, Left, 1);
    assert_eq!(go(&mut tabs, Right), Some(0));
    split(&mut tabs, Up, 2);
    assert_eq!(
        drawn(&tabs),
        [
            "1111|2222",
            "1111|2222",
            "1111|----",
            "1111|0000",
            "1111|0000"
        ]
    );
    assert_eq!(tabs.focus(pane(1)), FOCUS);
    let mut seen = Vec::new();
    for _ in 0..3 {
        assert_eq!(tabs.focus_next(), FOCUS);
        seen.push(focused(&tabs).unwrap());
    }
    assert_eq!(seen, [2, 0, 1]);
}

#[test]
fn the_next_pane_is_one_the_grid_has_no_room_for_as_well() {
    let mut tabs = Tabs::new(pane(0));
    for number in 1..5 {
        split(&mut tabs, Right, number);
    }
    // Three cells have room for two of the five panes.
    let narrow = Size::new(3, 1);
    assert_eq!(tabs.layout(narrow).panes.len(), 2);
    let mut seen = vec![focused(&tabs).unwrap()];
    for _ in 0..5 {
        assert_eq!(tabs.focus_next(), FOCUS);
        seen.push(focused(&tabs).unwrap());
    }
    assert_eq!(seen, [4, 0, 1, 2, 3, 4]);
}

#[test]
fn a_tab_of_one_pane_has_no_next_pane() {
    let mut tabs = Tabs::new(pane(0));
    assert_eq!(tabs.focus_next(), Change::NONE);
    assert_eq!(tabs.focus_previous(), Change::NONE);
    assert_eq!(focused(&tabs), Some(0));
}

#[test]
fn the_next_pane_ends_a_zoom() {
    let mut tabs = three();
    assert_eq!(tabs.toggle_zoom(), LAYOUT);
    assert_eq!(tabs.focus_next(), FOCUS_AND_LAYOUT);
    assert!(!tabs.is_zoomed());
    assert_eq!(focused(&tabs), Some(0));
    assert_eq!(drawn(&tabs), plain_three());

    assert_eq!(tabs.toggle_zoom(), LAYOUT);
    assert_eq!(tabs.focus_previous(), FOCUS_AND_LAYOUT);
    assert_eq!(focused(&tabs), Some(2));
    assert!(!tabs.is_zoomed());
}

#[test]
fn the_focus_of_another_tab_is_not_moved_by_it() {
    let mut tabs = five_in_three_tabs();
    assert_eq!(tabs.select_tab(1), SHOWN);
    assert_eq!(tabs.focus_next(), FOCUS);
    // The focus was on 3, the last of three, and went round to 1.
    assert_eq!(focuses(&tabs), [0, 1, 4]);
}

// Moving the lines.

#[test]
fn a_pane_is_made_larger_or_smaller_by_the_key_for_the_way_the_line_goes() {
    // Pane 2 has the line between it and 0 on its left, and 1 above it.
    let mut tabs = three();
    assert_eq!(tabs.resize_pane(Left, GRID, 2), LAYOUT);
    assert_eq!(drawn(&tabs), columns(2));

    // The pane has no line on its right: the one on its left is moved
    // that way, and the pane gets smaller.
    assert_eq!(tabs.resize_pane(Right, GRID, 4), LAYOUT);
    assert_eq!(drawn(&tabs), columns(6));

    // Above it there is the line of pane 1, and none below.
    let mut tabs = three();
    assert_eq!(tabs.resize_pane(Up, GRID, 1), LAYOUT);
    assert_eq!(
        drawn(&tabs),
        [
            "0000|1111",
            "0000|----",
            "0000|2222",
            "0000|2222",
            "0000|2222"
        ]
    );
    assert_eq!(tabs.resize_pane(Down, GRID, 2), LAYOUT);
    assert_eq!(
        drawn(&tabs),
        [
            "0000|1111",
            "0000|1111",
            "0000|1111",
            "0000|----",
            "0000|2222"
        ]
    );
}

#[test]
fn it_is_the_focused_pane_whose_line_is_moved_and_the_focus_stays() {
    let mut tabs = three();
    assert_eq!(go(&mut tabs, Left), Some(0));
    // Pane 0 has its line on its right.
    assert_eq!(tabs.resize_pane(Right, GRID, 3), LAYOUT);
    assert_eq!(drawn(&tabs), columns(7));
    assert_eq!(focused(&tabs), Some(0));
    assert_eq!(tabs.resize_pane(Left, GRID, 3), LAYOUT);
    assert_eq!(drawn(&tabs), columns(4));
}

#[test]
fn a_line_stops_where_each_pane_has_a_cell_and_a_key_that_moves_nothing_changes_nothing() {
    let mut tabs = three();
    assert_eq!(tabs.resize_pane(Left, GRID, 100), LAYOUT);
    assert_eq!(drawn(&tabs), columns(1));
    assert_eq!(tabs.resize_pane(Left, GRID, 1), Change::NONE);
    assert_eq!(tabs.resize_pane(Right, GRID, 100), LAYOUT);
    assert_eq!(drawn(&tabs), columns(7));
    assert_eq!(tabs.resize_pane(Right, GRID, 1), Change::NONE);
    assert_eq!(tabs.resize_pane(Left, GRID, 0), Change::NONE);
}

#[test]
fn a_line_that_runs_the_other_way_is_not_moved_and_nor_is_one_in_a_tab_of_one_pane() {
    let mut tabs = Tabs::new(pane(0));
    for way in WAYS {
        assert_eq!(tabs.resize_pane(way, GRID, 1), Change::NONE);
    }
    split(&mut tabs, Right, 1);
    assert_eq!(tabs.resize_pane(Up, GRID, 1), Change::NONE);
    assert_eq!(tabs.resize_pane(Down, GRID, 1), Change::NONE);
    assert_eq!(drawn(&tabs), ["0000|1111"; 5]);
}

#[test]
fn a_line_moved_by_cells_stays_in_proportion_when_the_window_changes() {
    let mut tabs = Tabs::new(pane(0));
    split(&mut tabs, Right, 1);
    let wide = Size::new(41, 1);
    assert_eq!(tabs.resize_pane(Left, wide, 4), LAYOUT);
    let first = |tabs: &Tabs, grid| tabs.layout(grid).area(pane(0)).unwrap().cols;
    assert_eq!(first(&tabs, wide), 16);
    assert_eq!(first(&tabs, Size::new(81, 1)), 32);
    assert_eq!(first(&tabs, wide), 16, "back to the size it was");
}

#[test]
fn resizing_ends_a_zoom_and_moves_the_line_where_it_is_then() {
    let mut tabs = three();
    assert_eq!(tabs.toggle_zoom(), LAYOUT);
    assert_eq!(tabs.resize_pane(Left, GRID, 2), LAYOUT);
    assert!(!tabs.is_zoomed());
    assert_eq!(drawn(&tabs), columns(2));

    // Where no line moves the zoom ends all the same.
    let mut tabs = three();
    assert_eq!(tabs.toggle_zoom(), LAYOUT);
    assert_eq!(tabs.resize_pane(Up, Size::new(1, 1), 3), LAYOUT);
    assert!(!tabs.is_zoomed());
}

#[test]
fn only_the_active_tab_is_resized() {
    let mut tabs = five_in_three_tabs();
    assert_eq!(tabs.select_tab(1), SHOWN);
    assert_eq!(tabs.resize_pane(Left, GRID, 2), LAYOUT);
    assert_eq!(tabs.select_tab(0), SHOWN);
    assert_eq!(tabs.resize_pane(Left, GRID, 2), Change::NONE);
    assert_eq!(tabs.select_tab(1), SHOWN);
    // (Its panes are 1, 2 and 3.)
    assert_eq!(
        drawn(&tabs),
        [
            "11|222222",
            "11|222222",
            "11|------",
            "11|333333",
            "11|333333"
        ]
    );
}

// Dragging a line.

#[test]
fn a_line_dragged_goes_to_the_cell_and_says_where_it_is() {
    let mut tabs = three();
    let down = Area::new(4, 0, 1, 5);
    assert_eq!(
        tabs.drag_separator(GRID, down, (6, 4)),
        (LAYOUT, Area::new(6, 0, 1, 5))
    );
    assert_eq!(drawn(&tabs), columns(6));
    // Where it is, it stays: nothing changed.
    let now = Area::new(6, 0, 1, 5);
    assert_eq!(tabs.drag_separator(GRID, now, (6, 0)), (Change::NONE, now));
    // Dragged further than the panes allow, it goes as far as they do.
    let far = Area::new(7, 0, 1, 5);
    assert_eq!(tabs.drag_separator(GRID, now, (99, 0)), (LAYOUT, far));
    assert_eq!(
        tabs.drag_separator(GRID, far, (0, 0)).1,
        Area::new(1, 0, 1, 5)
    );

    // The line across, between 1 and 2, goes with the row.
    let mut tabs = three();
    let across = Area::new(5, 2, 4, 1);
    assert_eq!(
        tabs.drag_separator(GRID, across, (0, 3)),
        (LAYOUT, Area::new(5, 3, 4, 1))
    );
    assert_eq!(
        drawn(&tabs),
        [
            "0000|1111",
            "0000|1111",
            "0000|1111",
            "0000|----",
            "0000|2222"
        ]
    );
}

#[test]
fn a_line_that_is_not_there_is_left_alone() {
    let mut tabs = three();
    let nowhere = Area::new(2, 2, 1, 1);
    assert_eq!(
        tabs.drag_separator(GRID, nowhere, (6, 0)),
        (Change::NONE, nowhere)
    );
    assert_eq!(drawn(&tabs), plain_three());

    // A zoom has no lines on show to drag.
    let down = Area::new(4, 0, 1, 5);
    assert_eq!(tabs.toggle_zoom(), LAYOUT);
    assert_eq!(
        tabs.drag_separator(GRID, down, (6, 0)),
        (Change::NONE, down)
    );
    assert!(tabs.is_zoomed());

    let mut empty = Tabs::new(pane(0));
    assert_eq!(empty.close_tab().closed, [pane(0)]);
    assert_eq!(
        empty.drag_separator(GRID, down, (6, 0)),
        (Change::NONE, down)
    );
}

// Equal shares.

#[test]
fn equal_shares_take_back_what_the_lines_were_moved_by_and_are_no_change_if_none_was() {
    let mut tabs = three();
    assert_eq!(tabs.equalize(), Change::NONE);
    assert_eq!(tabs.resize_pane(Left, GRID, 2), LAYOUT);
    assert_eq!(
        tabs.drag_separator(GRID, Area::new(3, 2, 6, 1), (0, 3)).0,
        LAYOUT
    );
    assert_ne!(drawn(&tabs), plain_three());
    assert_eq!(tabs.equalize(), LAYOUT);
    assert_eq!(drawn(&tabs), plain_three());
    assert_eq!(tabs.equalize(), Change::NONE);
}

#[test]
fn equal_shares_make_panes_in_a_row_as_wide_as_each_other() {
    let mut tabs = Tabs::new(pane(0));
    split(&mut tabs, Right, 1);
    split(&mut tabs, Right, 2);
    let grid = Size::new(11, 1);
    let widths = |tabs: &Tabs| -> Vec<u16> {
        tabs.layout(grid)
            .panes
            .iter()
            .map(|(_, area)| area.cols)
            .collect()
    };
    assert_eq!(widths(&tabs), [5, 2, 2]);
    assert_eq!(tabs.equalize(), LAYOUT);
    assert_eq!(widths(&tabs), [3, 3, 3]);
}

#[test]
fn equal_shares_end_a_zoom() {
    let mut tabs = three();
    assert_eq!(tabs.toggle_zoom(), LAYOUT);
    assert_eq!(tabs.equalize(), LAYOUT);
    assert!(!tabs.is_zoomed());
    assert_eq!(drawn(&tabs), plain_three());
}

#[test]
fn an_empty_model_has_nothing_to_arrange() {
    let mut tabs = Tabs::new(pane(0));
    assert_eq!(tabs.close_tab().closed, [pane(0)]);
    assert!(tabs.is_empty());
    assert_eq!(tabs.toggle_zoom(), Change::NONE);
    assert!(!tabs.is_zoomed());
    assert_eq!(tabs.focus_next(), Change::NONE);
    assert_eq!(tabs.focus_previous(), Change::NONE);
    assert_eq!(tabs.resize_pane(Left, GRID, 1), Change::NONE);
    assert_eq!(tabs.equalize(), Change::NONE);
    assert!(!tabs.toggle_broadcast());
    assert!(!tabs.is_broadcasting());
    assert_eq!(tabs.active_panes(), []);
}

// Broadcast.

#[test]
fn a_tab_broadcasts_when_it_is_told_to_and_stops_when_it_is_told_again() {
    let mut tabs = three();
    assert!(!tabs.is_broadcasting(), "not to start with");
    assert!(tabs.toggle_broadcast());
    assert!(tabs.is_broadcasting());
    assert!(tabs.toggle_broadcast());
    assert!(!tabs.is_broadcasting());
}

#[test]
fn a_tab_of_one_pane_does_not_broadcast() {
    let mut tabs = Tabs::new(pane(0));
    assert!(!tabs.toggle_broadcast());
    assert!(!tabs.is_broadcasting());
}

#[test]
fn broadcast_is_a_tabs_own_and_a_new_tab_has_none() {
    let mut tabs = five_in_three_tabs();
    assert_eq!(tabs.select_tab(1), SHOWN);
    assert!(tabs.toggle_broadcast());
    assert_eq!(tabs.select_tab(0), SHOWN);
    assert!(!tabs.is_broadcasting());
    assert_eq!(tabs.select_tab(1), SHOWN);
    assert!(tabs.is_broadcasting());

    assert_eq!(tabs.new_tab(pane(9)), opened(9));
    assert!(!tabs.is_broadcasting());
    assert_eq!(tabs.select_tab(1), SHOWN);
    assert!(tabs.is_broadcasting(), "the tab kept it");
}

#[test]
fn a_tab_left_with_one_pane_stops_broadcasting_for_good() {
    let mut tabs = three();
    assert!(tabs.toggle_broadcast());
    // Two panes are left: it goes on.
    assert_eq!(tabs.close(pane(0)), closed(&[0], true, false));
    assert!(tabs.is_broadcasting());
    assert_eq!(tabs.close(pane(2)), closed(&[2], true, true));
    assert!(!tabs.is_broadcasting());
    // A second pane does not start it again.
    split(&mut tabs, Right, 3);
    assert!(!tabs.is_broadcasting());
}

#[test]
fn splitting_a_tab_that_broadcasts_leaves_it_so() {
    let mut tabs = three();
    assert!(tabs.toggle_broadcast());
    split(&mut tabs, Down, 3);
    assert!(tabs.is_broadcasting());
}

#[test]
fn a_tab_out_of_sight_that_is_left_with_one_pane_stops_broadcasting() {
    let mut tabs = five_in_three_tabs();
    assert_eq!(tabs.select_tab(1), SHOWN);
    assert!(tabs.toggle_broadcast());
    assert_eq!(tabs.select_tab(2), SHOWN);
    assert_eq!(tabs.close(pane(3)), closed(&[3], false, false));
    assert_eq!(tabs.close(pane(2)), closed(&[2], false, false));
    assert_eq!(tabs.select_tab(1), SHOWN);
    assert!(!tabs.is_broadcasting());
}

#[test]
fn the_active_panes_are_those_of_the_tab_on_show_zoomed_or_not() {
    let mut tabs = five_in_three_tabs();
    assert_eq!(tabs.active_panes(), [pane(4)]);
    assert_eq!(tabs.select_tab(1), SHOWN);
    assert_eq!(tabs.active_panes(), panes([1, 2, 3]));
    assert_eq!(tabs.toggle_zoom(), LAYOUT);
    assert_eq!(tabs.active_panes().len(), 3);
}

// Any order.

#[test]
fn whatever_is_done_to_the_panes_every_tab_stays_laid_out_and_zoomed_on_the_focus() {
    let mut dice = Dice(41);
    let grid = Size::new(60, 30);
    for _ in 0..30 {
        let mut tabs = Tabs::new(pane(0));
        let mut next = 1;
        for _ in 0..300 {
            let held = tabs.active_panes();
            match dice.roll(11) {
                0 | 1 if held.len() < 8 => {
                    let _ = tabs.split(dice.pick(&WAYS), pane(next));
                    next += 1;
                }
                2 => {
                    let _ = tabs.close(dice.pick(&held));
                }
                3 => {
                    let _ = tabs.toggle_zoom();
                }
                4 => {
                    let _ = tabs.move_focus(dice.pick(&WAYS));
                }
                5 => {
                    let _ = tabs.focus_next();
                }
                6 => {
                    let _ = tabs.focus_previous();
                }
                7 => {
                    let _ = tabs.resize_pane(dice.pick(&WAYS), grid, 1 + dice.roll(6) as u16);
                }
                8 => {
                    let _ = tabs.equalize();
                }
                9 => {
                    let _ = tabs.toggle_broadcast();
                }
                _ => {
                    let lines = tabs.layout(grid).separators;
                    if let Some(line) = lines.first() {
                        let to = (dice.roll(60) as u16, dice.roll(30) as u16);
                        let _ = tabs.drag_separator(grid, line.area, to);
                    }
                }
            }
            if tabs.is_empty() {
                break;
            }
            let layout = tabs.layout(grid);
            let held = tabs.active_panes();
            picture(&layout, grid);
            assert!(tabs.focused().is_some_and(|pane| held.contains(&pane)));
            if tabs.is_zoomed() {
                assert_eq!(layout.panes, [(tabs.focused().unwrap(), Area::of(grid))]);
            } else {
                assert_eq!(layout.panes.len(), held.len());
            }
            // Broadcasting has two panes to type in at least.
            assert!(!tabs.is_broadcasting() || held.len() > 1);
            assert!(!tabs.is_zoomed() || held.len() > 1);
        }
    }
}
