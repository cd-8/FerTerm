//! Tests of where everything is for each of the places the tab bar can be
//! in, at several sizes of window.

use super::*;

const POSITIONS: [Position; 4] = [
    Position::Top,
    Position::Bottom,
    Position::Left,
    Position::Right,
];

/// Windows of every kind: without size, narrower than the window buttons,
/// as narrow as the list of tabs or narrower, too short for the list, and
/// large.
const SIZES: [(u32, u32); 10] = [
    (0, 0),
    (1, 1),
    (30, 30),
    (138, 60),
    (199, 90),
    (200, 300),
    (300, 200),
    (640, 480),
    (1000, 60),
    (1000, 700),
];

/// How many tabs: none, one, a few, as many as a list has room for, more,
/// and more than any window could show.
const COUNTS: [usize; 6] = [0, 1, 3, 14, 40, 700];

fn metrics() -> Metrics {
    Metrics::new(1.0)
}

/// The places in a window of `size`, at 100% scale, with the tab bar at
/// `position` and `tabs` tabs that have buttons to close them.
fn places(position: Position, size: (u32, u32), tabs: usize) -> Places {
    let contents = Contents {
        tabs,
        close_buttons: true,
    };
    Places::in_window(position, metrics(), size, contents)
}

fn rect(left: i32, top: i32, width: u32, height: u32) -> Rect {
    Rect {
        left,
        top,
        width,
        height,
    }
}

fn button(button: Button) -> Option<Part> {
    Some(Part::Button(button))
}

/// The pixels of a window of `size` to look at: all of them where there are
/// not many, and where there are, the ones along a few rows and columns
/// that come to the edges of every part and some in between.
fn pixels((width, height): (u32, u32)) -> Vec<(u32, u32)> {
    let mut pixels = Vec::new();
    let (across, down) = if u64::from(width) * u64::from(height) <= 100_000 {
        (1, 1)
    } else {
        (3, 7)
    };
    for y in (0..height).step_by(down) {
        for x in (0..width).step_by(across) {
            pixels.push((x, y));
        }
    }
    // The last row and the last column are always among them.
    pixels.extend((0..width).map(|x| (x, height - 1)));
    pixels.extend((0..height).map(|y| (width - 1, y)));
    pixels
}

/// The pixels of `rect` that are in a window of `size`: its corners and
/// edges, and a few of those between them.
fn in_window(rect: Rect, (width, height): (u32, u32)) -> Vec<(u32, u32)> {
    let clip = |from: i32, length: u32, end: u32| {
        let first = i64::from(from).max(0);
        let last = (i64::from(from) + i64::from(length)).min(i64::from(end));
        (first..last).map(|at| at as u32).collect::<Vec<_>>()
    };
    let (columns, rows) = (
        clip(rect.left, rect.width, width),
        clip(rect.top, rect.height, height),
    );
    let mut pixels = Vec::new();
    let take = |all: &[u32]| {
        let last = all.len().saturating_sub(1);
        let mut at: Vec<u32> = all.iter().copied().step_by(5).collect();
        at.extend(all.get(last));
        at
    };
    for &y in &take(&rows) {
        for &x in &take(&columns) {
            pixels.push((x, y));
        }
    }
    pixels
}

/// Every button that a strip may have, among those of `tabs` tabs and the
/// first one beyond them.
fn buttons(tabs: usize) -> Vec<Button> {
    let mut buttons = vec![
        Button::Minimize,
        Button::Maximize,
        Button::Close,
        Button::NewTab,
        Button::Profiles,
        Button::Settings,
    ];
    for tab in (0..=tabs).take(50) {
        buttons.push(Button::Tab(tab));
        buttons.push(Button::TabClose(tab));
    }
    buttons
}

#[test]
fn the_tab_bar_is_along_the_top_unless_it_is_put_elsewhere() {
    assert_eq!(Position::default(), Position::Top);
    let contents = Contents {
        tabs: 3,
        close_buttons: true,
    };
    let top = Places::new(metrics(), 1000, contents);
    assert_eq!(
        top,
        Places::in_window(Position::Top, metrics(), (1000, 38), contents)
    );
    assert_eq!(top.position(), Position::Top);
    // The height of the window is of no matter to a bar that is along the
    // top: it is as tall as it is.
    let tall = Places::in_window(Position::Top, metrics(), (1000, 900), contents);
    for button in buttons(3) {
        assert_eq!(top.rect(button), tall.rect(button), "{button:?}");
    }
    assert_eq!(top.regions(), [Some(rect(0, 0, 1000, 38)), None]);
    assert_eq!(top.part_at(500, 37), tall.part_at(500, 37));
    assert_eq!(tall.part_at(500, 38), None);
}

#[test]
fn the_bars_take_the_edges_of_the_window_that_they_are_along() {
    let metrics = metrics();
    let insets = |top, bottom, left, right| Insets {
        top,
        bottom,
        left,
        right,
    };
    assert_eq!(metrics.insets(Position::Top), insets(38, 0, 0, 0));
    assert_eq!(metrics.insets(Position::Bottom), insets(30, 38, 0, 0));
    assert_eq!(metrics.insets(Position::Left), insets(30, 0, 200, 0));
    assert_eq!(metrics.insets(Position::Right), insets(30, 0, 0, 200));
    // On a display of another scale, they are as large as it makes them.
    let metrics = Metrics::new(2.0);
    assert_eq!(metrics.insets(Position::Bottom), insets(60, 76, 0, 0));
    assert_eq!(metrics.insets(Position::Left), insets(60, 0, 400, 0));
    assert_eq!(
        (
            metrics.title_height,
            metrics.title_inset,
            metrics.column_width
        ),
        (60, 30, 400)
    );
}

#[test]
fn a_pixel_is_a_part_of_the_strip_where_it_is_in_a_region_of_it_and_nowhere_else() {
    for position in POSITIONS {
        for size in SIZES {
            for tabs in COUNTS {
                let places = places(position, size, tabs);
                let regions = places.regions();
                for (x, y) in pixels(size) {
                    let inside = regions.iter().flatten().any(|region| region.contains(x, y));
                    assert_eq!(
                        places.part_at(x, y).is_some(),
                        inside,
                        "({x}, {y}) of {size:?} with {tabs} tabs, {position:?}"
                    );
                }
                // Right of the window there is nothing.
                assert_eq!(places.part_at(size.0, 0), None);
                assert_eq!(places.part_at(u32::MAX, 0), None);
            }
        }
    }
}

#[test]
fn a_button_is_found_everywhere_in_its_rect_that_is_in_the_window() {
    for position in POSITIONS {
        for size in SIZES {
            for tabs in COUNTS {
                let places = places(position, size, tabs);
                for what in buttons(tabs) {
                    let Some(at) = places.rect(what) else {
                        continue;
                    };
                    for (x, y) in in_window(at, size) {
                        assert!(at.contains(x, y));
                        let found = places.part_at(x, y);
                        // The button that closes a tab is on the tab.
                        let on_close = matches!(what, Button::Tab(tab)
                            if found == button(Button::TabClose(tab)));
                        assert!(
                            found == button(what) || on_close,
                            "{what:?} at ({x}, {y}) of {size:?} with {tabs} tabs, {position:?}: \
                             {found:?}"
                        );
                    }
                }
            }
        }
    }
}

#[test]
fn only_the_tabs_there_are_have_places() {
    for position in POSITIONS {
        for size in SIZES {
            for tabs in COUNTS {
                let places = places(position, size, tabs);
                assert!(places.rect(Button::Tab(tabs)).is_none());
                assert!(places.rect(Button::TabClose(tabs)).is_none());
                assert!(places.rect(Button::Tab(usize::MAX)).is_none());
                assert_eq!(places.title_end(tabs), None);
                assert_eq!(places.across(tabs, 0.0, 0.0), None);
                if tabs > 0 {
                    assert!(places.rect(Button::Tab(tabs - 1)).is_some());
                    assert!(places.title_end(tabs - 1).is_some());
                }
            }
        }
    }
}

#[test]
fn strips_for_more_tabs_than_there_are_pixels_work_all_the_same() {
    for position in POSITIONS {
        for size in SIZES {
            let places = places(position, size, usize::MAX);
            assert_eq!(places.tabs(), usize::MAX);
            for (x, y) in pixels(size).into_iter().step_by(97) {
                let _ = places.part_at(x, y);
            }
            let last = places.rect(Button::Tab(usize::MAX - 1));
            assert!(last.is_some_and(|last| last.width == 0 || last.height == 0));
            assert_eq!(places.across(usize::MAX - 1, 5.0, 5.0), None);
        }
    }
}

#[test]
fn the_slim_bar_has_the_window_buttons_wherever_the_tab_bar_is_but_along_the_top() {
    let windows = [Button::Minimize, Button::Maximize, Button::Close];
    for position in POSITIONS {
        let places = places(position, (1000, 600), 3);
        let height = if position == Position::Top { 38 } else { 30 };
        for (index, window) in windows.into_iter().enumerate() {
            let left = 1000 - 46 * (3 - index as i32);
            assert_eq!(
                places.rect(window),
                Some(rect(left, 0, 46, height)),
                "{window:?}, {position:?}"
            );
            let middle = (left as u32 + 23, height / 2);
            assert_eq!(places.part_at(middle.0, middle.1), button(window));
            // Right below the bar is something else.
            let below = places.part_at(middle.0, height);
            assert_ne!(below, button(window), "{window:?}, {position:?}");
        }
    }
}

#[test]
fn along_the_bottom_the_tabs_and_their_buttons_are_a_bar_below_the_panes() {
    let places = places(Position::Bottom, (1000, 600), 3);
    assert_eq!(
        places.regions(),
        [Some(rect(0, 0, 1000, 30)), Some(rect(0, 562, 1000, 38))]
    );
    for tab in 0..3 {
        let at = rect(200 * tab, 562, 200, 38);
        assert_eq!(places.rect(Button::Tab(tab as usize)), Some(at));
        let close = rect(200 * tab + 171, 564, 26, 26);
        assert_eq!(places.rect(Button::TabClose(tab as usize)), Some(close));
        assert_eq!(places.title_end(tab as usize), Some(200 * tab + 171));
    }
    assert_eq!(places.rect(Button::NewTab), Some(rect(600, 562, 38, 38)));
    assert_eq!(places.rect(Button::Profiles), Some(rect(638, 562, 38, 38)));
    assert_eq!(places.rect(Button::Settings), Some(rect(962, 562, 38, 38)));

    // What is in the slim bar and the bar, and what is between them.
    assert_eq!(places.part_at(500, 15), Some(Part::Grip));
    assert_eq!(places.part_at(50, 29), Some(Part::Grip));
    assert_eq!(places.part_at(500, 30), None);
    assert_eq!(places.part_at(500, 561), None);
    assert_eq!(places.part_at(500, 562), button(Button::Tab(2)));
    assert_eq!(places.part_at(800, 580), Some(Part::Grip));
    assert_eq!(places.part_at(999, 599), button(Button::Settings));
    assert_eq!(places.part_at(0, 600), None);
    assert_eq!(places.part_at(190, 570), button(Button::TabClose(0)));

    // The title has the room that the window buttons leave in the slim bar.
    assert_eq!(places.title(), Some(rect(15, 0, 1000 - 138 - 30, 30)));
}

#[test]
fn along_the_bottom_the_tabs_share_the_room_as_they_do_along_the_top() {
    let contents = |tabs| Contents {
        tabs,
        close_buttons: false,
    };
    for tabs in [1, 3, 5, 10, 40, 100] {
        let bottom = Places::in_window(Position::Bottom, metrics(), (1000, 600), contents(tabs));
        // The window buttons are not in this bar: it has them 138 pixels
        // more room than the same bar along the top.
        let top = Places::new(metrics(), 1000 + 138, contents(tabs));
        for tab in 0..tabs {
            let (below, above) = (bottom.rect(Button::Tab(tab)), top.rect(Button::Tab(tab)));
            let (below, above) = (below.unwrap(), above.unwrap());
            assert_eq!(
                (below.left, below.width),
                (above.left, above.width),
                "{tab}"
            );
            assert_eq!((below.top, below.height), (562, 38));
        }
        assert_eq!(
            bottom.rect(Button::NewTab).map(|rect| rect.left),
            top.rect(Button::NewTab).map(|rect| rect.left),
            "{tabs} tabs"
        );
        let settings = bottom.rect(Button::Settings).unwrap();
        assert_eq!(settings.left + settings.width as i32, 1000);
    }
}

#[test]
fn along_a_side_the_tabs_are_a_list_one_below_the_other_with_the_buttons_under_it() {
    for (position, left) in [(Position::Left, 0), (Position::Right, 800)] {
        let places = places(position, (1000, 600), 3);
        assert_eq!(
            places.regions(),
            [Some(rect(0, 0, 1000, 30)), Some(rect(left, 30, 200, 570))],
            "{position:?}"
        );
        for tab in 0..3 {
            let at = rect(left, 30 + 38 * tab, 200, 38);
            assert_eq!(places.rect(Button::Tab(tab as usize)), Some(at), "{tab}");
            let close = rect(left + 171, 32 + 38 * tab, 26, 26);
            assert_eq!(places.rect(Button::TabClose(tab as usize)), Some(close));
            assert_eq!(places.title_end(tab as usize), Some(left + 171));
        }
        let (new_tab, profiles, settings) = (
            rect(left, 562, 38, 38),
            rect(left + 38, 562, 38, 38),
            rect(left + 162, 562, 38, 38),
        );
        assert_eq!(places.rect(Button::NewTab), Some(new_tab));
        assert_eq!(places.rect(Button::Profiles), Some(profiles));
        assert_eq!(places.rect(Button::Settings), Some(settings));

        let at = |x: i32, y: u32| places.part_at((left + x) as u32, y);
        assert_eq!(at(100, 30), button(Button::Tab(0)));
        assert_eq!(at(100, 143), button(Button::Tab(2)));
        assert_eq!(at(180, 40), button(Button::TabClose(0)));
        // The list below the tabs is plain, and so is the row of buttons
        // between the buttons.
        assert_eq!(at(100, 144), Some(Part::Grip));
        assert_eq!(at(100, 561), Some(Part::Grip));
        assert_eq!(at(10, 570), button(Button::NewTab));
        assert_eq!(at(60, 570), button(Button::Profiles));
        assert_eq!(at(100, 570), Some(Part::Grip));
        assert_eq!(at(199, 599), button(Button::Settings));
        // The slim bar is above it all, and the panes are beside it.
        assert_eq!(at(20, 29), Some(Part::Grip));
        let beside = if position == Position::Left { 200 } else { -1 };
        assert_eq!(at(beside, 300), None);
        assert_eq!(places.title(), Some(rect(15, 0, 832, 30)), "{position:?}");
    }
}

#[test]
fn tabs_in_a_list_share_the_height_it_has_and_lose_their_buttons_to_close_when_small() {
    let contents = |tabs| Contents {
        tabs,
        close_buttons: true,
    };
    let list = |tabs| Places::in_window(Position::Left, metrics(), (1000, 600), contents(tabs));
    // A list from the slim bar to the row of buttons is 532 pixels tall.
    for (tabs, each, closes) in [
        (1, 38, true),
        (14, 38, true),
        (15, 35, true),
        (17, 31, true),
        (18, 29, false),
        (20, 26, false),
        (100, 5, false),
        (700, 0, false),
    ] {
        let places = list(tabs);
        let last = places.rect(Button::Tab(tabs - 1)).unwrap();
        assert_eq!(last.height, each, "{tabs} tabs");
        assert_eq!(last.top, 30 + (each as usize * (tabs - 1)) as i32);
        assert!(last.top as u32 + last.height <= 562, "{tabs} tabs");
        assert_eq!(
            places.rect(Button::TabClose(tabs - 1)).is_some(),
            closes,
            "{tabs} tabs"
        );
    }
    // The buttons to close stay out of tabs that are told to have none.
    let none = Contents {
        tabs: 3,
        close_buttons: false,
    };
    let places = Places::in_window(Position::Left, metrics(), (1000, 600), none);
    assert!(places.rect(Button::TabClose(0)).is_none());
    assert_eq!(places.title_end(0), Some(190));
}

#[test]
fn where_a_tab_is_across_goes_the_way_the_tabs_are_laid_out() {
    // In a bar, along it.
    for position in [Position::Top, Position::Bottom] {
        let places = places(position, (1000, 600), 3);
        for y in [0.0, 19.0, 590.0] {
            assert_eq!(places.across(1, 200.0, y), Some(0.0));
            assert_eq!(places.across(1, 300.0, y), Some(0.5));
            assert_eq!(places.across(1, 400.0, y), Some(1.0));
            assert_eq!(places.across(1, 100.0, y), Some(-0.5));
        }
        assert_eq!(places.across(3, 300.0, 5.0), None);
    }
    // In a list, down it.
    for position in [Position::Left, Position::Right] {
        let places = places(position, (1000, 600), 3);
        for x in [0.0, 100.0, 990.0] {
            assert_eq!(places.across(1, x, 68.0), Some(0.0), "{position:?}");
            assert_eq!(places.across(1, x, 87.0), Some(0.5));
            assert_eq!(places.across(1, x, 106.0), Some(1.0));
            assert_eq!(places.across(1, x, 49.0), Some(-0.5));
        }
        assert_eq!(places.across(3, 100.0, 87.0), None);
    }
    // A tab that has no length has no middle.
    let crowded = places(Position::Left, (1000, 60), 5);
    assert_eq!(crowded.across(2, 100.0, 40.0), None);
    let crowded = places(Position::Bottom, (100, 600), 5);
    assert_eq!(crowded.across(2, 50.0, 580.0), None);
}

#[test]
fn the_title_of_the_window_is_in_the_slim_bar_and_only_where_there_is_room_for_it() {
    assert_eq!(places(Position::Top, (1000, 600), 3).title(), None);
    for position in [Position::Bottom, Position::Left, Position::Right] {
        for (width, title) in [
            (1000, Some(rect(15, 0, 832, 30))),
            (200, Some(rect(15, 0, 32, 30))),
            (169, Some(rect(15, 0, 1, 30))),
            (168, None),
            (138, None),
            (0, None),
        ] {
            let places = places(position, (width, 600), 3);
            assert_eq!(places.title(), title, "{position:?} at {width}");
        }
    }
}

#[test]
fn a_list_in_a_window_narrower_than_it_is_has_the_width_of_the_window() {
    let left = places(Position::Left, (100, 300), 2);
    assert_eq!(left.regions()[1], Some(rect(0, 30, 100, 270)));
    assert_eq!(left.rect(Button::Tab(1)), Some(rect(0, 68, 100, 38)));
    // The buttons that fit: the one for the settings only.
    assert_eq!(left.rect(Button::Settings), Some(rect(62, 262, 38, 38)));
    assert_eq!(left.rect(Button::NewTab), None);
    assert_eq!(left.rect(Button::Profiles), None);

    // Against the right edge, whatever the width.
    let right = places(Position::Right, (100, 300), 2);
    assert_eq!(right.regions()[1], Some(rect(0, 30, 100, 270)));
    assert_eq!(right.rect(Button::Settings), left.rect(Button::Settings));
}

#[test]
fn the_plain_parts_of_the_strip_are_where_the_window_is_taken_hold_of() {
    for position in POSITIONS {
        let places = places(position, (1000, 600), 1);
        let grips = pixels((1000, 600))
            .into_iter()
            .filter(|&(x, y)| places.part_at(x, y) == Some(Part::Grip))
            .count();
        assert!(grips > 1000, "{position:?}: {grips}");
    }
    // The slim bar is plain between the title and the window buttons.
    for position in [Position::Bottom, Position::Left, Position::Right] {
        let places = places(position, (1000, 600), 1);
        assert_eq!(places.part_at(0, 0), Some(Part::Grip));
        assert_eq!(places.part_at(861, 29), Some(Part::Grip));
        assert_eq!(places.part_at(862, 29), button(Button::Minimize));
    }
}

#[test]
fn a_bar_or_a_list_that_is_cut_off_by_the_window_is_cut_off_as_far_as_the_window_goes() {
    // A window shorter than the slim bar and the row of buttons: what is
    // in the window is that of the slim bar, whole as far as it is there.
    for position in [Position::Bottom, Position::Left, Position::Right] {
        let places = places(position, (1000, 20), 3);
        assert_eq!(places.part_at(500, 19), Some(Part::Grip), "{position:?}");
        assert_eq!(places.part_at(999, 19), button(Button::Close));
        assert_eq!(places.rect(Button::Close), Some(rect(954, 0, 46, 30)));
    }
}

// Where a tab that is dragged out of the strip is, and where it would be put.

#[test]
fn a_rectangle_is_as_far_from_a_point_as_the_way_to_its_nearest_edge() {
    let area = rect(10, 20, 100, 40);
    // In it and on its edges, where there is no way to go.
    for (x, y) in [(10.0, 20.0), (60.0, 40.0), (110.0, 60.0), (109.9, 59.9)] {
        assert_eq!(area.distance_to(x, y), 0.0, "{x} {y}");
    }
    // Beside it, straight.
    assert_eq!(area.distance_to(60.0, 80.0), 20.0);
    assert_eq!(area.distance_to(60.0, 0.0), 20.0);
    assert_eq!(area.distance_to(-5.0, 30.0), 15.0);
    assert_eq!(area.distance_to(150.0, 30.0), 40.0);
    // Past a corner, the way to that corner.
    assert_eq!(area.distance_to(113.0, 64.0), 5.0);
    assert_eq!(area.distance_to(7.0, 16.0), 5.0);
    // A rectangle that is partly outside the window is the same.
    assert_eq!(rect(-50, -10, 100, 30).distance_to(-60.0, -10.0), 10.0);
}

#[test]
fn the_tab_area_is_the_bar_that_holds_the_tabs_or_the_list_of_them() {
    let size = (640, 480);
    let height = metrics().height;
    let slim = metrics().title_height;
    assert_eq!(
        places(Position::Top, size, 3).tab_area(),
        rect(0, 0, 640, height)
    );
    assert_eq!(
        places(Position::Bottom, size, 3).tab_area(),
        rect(0, 480 - height as i32, 640, height)
    );
    let list = places(Position::Left, size, 3).tab_area();
    assert_eq!((list.left, list.top), (0, slim as i32));
    assert_eq!(list.height, 480 - slim);
    let right = places(Position::Right, size, 3).tab_area();
    assert_eq!(right.left + right.width as i32, 640);
    assert_eq!(right.top, slim as i32);
}

#[test]
fn the_tab_area_is_there_for_every_window_and_is_in_the_strip() {
    for position in POSITIONS {
        for size in SIZES {
            for tabs in COUNTS {
                let places = places(position, size, tabs);
                let area = places.tab_area();
                assert!(
                    places.regions().iter().flatten().any(|region| *region == area),
                    "{position:?} {size:?} {tabs}"
                );
            }
        }
    }
}

#[test]
fn a_tab_is_put_down_at_the_edge_between_two_tabs_that_the_pointer_is_nearest() {
    let places = places(Position::Top, (1000, 600), 3);
    let width = f64::from(places.tab(0).unwrap().width);
    // Before the first, between each two, and after the last.
    for (slot, edge) in [(0, 0.0), (1, 1.0), (2, 2.0), (3, 3.0)] {
        assert_eq!(places.slot_at(edge * width, 10.0), slot, "at an edge");
    }
    // Not yet past the middle of a tab is the edge before it.
    assert_eq!(places.slot_at(0.4 * width, 10.0), 0);
    assert_eq!(places.slot_at(0.6 * width, 10.0), 1);
    assert_eq!(places.slot_at(1.4 * width, 10.0), 1);
    assert_eq!(places.slot_at(2.6 * width, 10.0), 3);
    // How far from the bar it is does not matter, and past the ends is the
    // end.
    assert_eq!(places.slot_at(1.6 * width, 500.0), 2);
    assert_eq!(places.slot_at(-300.0, 10.0), 0);
    assert_eq!(places.slot_at(5000.0, 10.0), 3);
}

#[test]
fn in_a_list_a_tab_is_put_down_by_how_far_down_the_pointer_is() {
    for position in [Position::Left, Position::Right] {
        let places = places(position, (640, 600), 4);
        let first = places.tab(0).unwrap();
        let height = f64::from(first.height);
        let top = f64::from(first.top);
        assert_eq!(places.slot_at(5.0, top), 0, "{position:?}");
        assert_eq!(places.slot_at(5.0, top + 1.4 * height), 1);
        assert_eq!(places.slot_at(5.0, top + 1.6 * height), 2);
        assert_eq!(places.slot_at(900.0, top + 10.0 * height), 4);
        assert_eq!(places.slot_at(5.0, 0.0), 0);
    }
}

#[test]
fn with_no_tab_or_no_room_for_one_the_place_is_the_first_or_the_end() {
    for position in POSITIONS {
        assert_eq!(places(position, (640, 480), 0).slot_at(300.0, 20.0), 0);
        // A list of 14 tabs in a window that has no room for any.
        let crowded = places(position, (30, 30), 14);
        assert!(crowded.slot_at(10.0, 10.0) <= 14, "{position:?}");
    }
    for position in POSITIONS {
        for size in SIZES {
            for tabs in COUNTS {
                let slot = places(position, size, tabs).slot_at(123.0, 45.0);
                assert!(slot <= tabs, "{position:?} {size:?} {tabs}");
            }
        }
    }
}
