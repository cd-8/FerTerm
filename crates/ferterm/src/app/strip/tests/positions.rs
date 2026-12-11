//! Tests of the strip drawn with its tab bar along each edge of the window.

use super::*;

const POSITIONS: [Position; 4] = [
    Position::Top,
    Position::Bottom,
    Position::Left,
    Position::Right,
];

/// What a strip drew in a window, on pixels that all held `MARK`.
struct Window {
    pixels: Vec<u32>,
    width: u32,
    height: u32,
}

/// Draws `strip` in a window of `size` with the tab bar along `position`.
fn paint(strip: &mut Strip, position: Position, (width, height): (u32, u32)) -> Window {
    strip.set_position(position);
    strip.set_size(width, height);
    let mut pixels = vec![MARK; (width * height) as usize];
    strip.draw(&mut Canvas::new(&mut pixels, width, height));
    Window {
        pixels,
        width,
        height,
    }
}

impl Window {
    fn area(&self, columns: Range<u32>, rows: Range<u32>) -> Vec<u32> {
        let mut pixels = Vec::new();
        for y in rows {
            let start = (y * self.width) as usize;
            pixels
                .extend(&self.pixels[start + columns.start as usize..start + columns.end as usize]);
        }
        assert!(!pixels.is_empty(), "an empty area proves nothing");
        pixels
    }

    fn at(&self, x: u32, y: u32) -> u32 {
        self.area(x..x + 1, y..y + 1)[0]
    }
}

/// A strip with a tab of each kind: a colour, a task that is half done,
/// activity, and none of those; the second one is the active one.
fn busy_strip(scale: f64) -> Option<Strip> {
    let mut strip = strip_in(scale, &theme())?;
    let tab = |title| TabLook::titled(title);
    strip.set_tabs(
        [
            TabLook {
                color: Some(Rgb(0x02, 0x75, 0xd8)),
                ..tab("one")
            },
            TabLook {
                progress: Some(Progress::Percent(50)),
                ..tab("two")
            },
            TabLook {
                activity: true,
                ..tab("three")
            },
            tab("a title that is much too long to fit in any tab at all"),
        ],
        1,
    );
    strip.set_window_title("a title of the window that is much too long to fit in the slim bar");
    Some(strip)
}

#[test]
fn the_strip_paints_every_pixel_of_its_regions_and_none_outside_them_wherever_the_tab_bar_is() {
    let tab_close = Some((Button::TabClose(1), Look::Hover));
    // The scale, the size of the window in pixels, and what the pointer has
    // hold of.
    let cases = [
        (1.0, (1000, 600), tab_close),
        (1.0, (640, 480), Some((Button::Close, Look::Pressed))),
        (1.0, (300, 200), Some((Button::Settings, Look::Hover))),
        (1.0, (138, 100), None),
        (1.0, (100, 50), tab_close),
        (1.0, (50, 20), Some((Button::Tab(0), Look::Hover))),
        (1.0, (1, 1), None),
        (2.0, (600, 400), tab_close),
        (2.0, (276, 200), None),
    ];
    for (scale, (width, height), mark) in cases {
        let Some(mut strip) = busy_strip(scale) else {
            return;
        };
        strip.mark(mark);
        for position in POSITIONS {
            let window = paint(&mut strip, position, (width, height));
            let regions = strip.regions();
            for y in 0..height {
                for x in 0..width {
                    let inside = regions.iter().flatten().any(|region| region.contains(x, y));
                    assert_eq!(
                        window.at(x, y) != MARK,
                        inside,
                        "({x}, {y}) of {width} by {height} at {scale}, {position:?}, {mark:?}"
                    );
                }
            }
        }
    }
    // A window without size is drawn as well.
    let Some(mut strip) = busy_strip(1.0) else {
        return;
    };
    for position in POSITIONS {
        strip.set_position(position);
        strip.set_size(0, 0);
        strip.draw(&mut Canvas::new(&mut [], 0, 0));
    }
}

#[test]
fn the_title_of_the_window_is_in_the_slim_bar_where_there_is_one_and_nowhere_else() {
    let Some(mut strip) = strip() else { return };
    strip.set_window_title("A title of the window");
    let top = paint(&mut strip, Position::Top, (1000, 600));
    // Along the top, no pixel of the strip is not the strip's own colour
    // but those of its buttons and of the window buttons.
    assert!(all(&top.area(100..800, 0..38), BAR));

    for position in [Position::Bottom, Position::Left, Position::Right] {
        let window = paint(&mut strip, position, (1000, 600));
        // Where the title is, which starts 15 pixels from the left edge
        // and ends before the window buttons, 30 from them.
        let title = window.area(15..832, 0..30);
        assert!(brightest(&title) >= 0x80, "{position:?}");
        assert!(count(&title, BAR) * 2 > title.len());
        // Nothing before it, and nothing after it until the window buttons.
        assert!(all(&window.area(0..15, 0..30), BAR), "{position:?}");
        assert!(all(&window.area(847..862, 0..30), BAR), "{position:?}");
        // It is dimmer than text of the foreground: of the strip's text.
        assert!(brightest(&title) <= 0xa6, "{position:?}");
    }

    // No title is none, and a title too long for the room is cut off.
    strip.set_window_title("");
    let bare = paint(&mut strip, Position::Bottom, (1000, 600));
    assert!(all(&bare.area(15..847, 0..30), BAR));
    strip.set_window_title(&"w".repeat(500));
    let long = paint(&mut strip, Position::Bottom, (1000, 600));
    assert!(brightest(&long.area(15..847, 0..30)) >= 0x80);
    assert!(all(&long.area(847..862, 0..30), BAR));
    let narrow = paint(&mut strip, Position::Bottom, (170, 600));
    assert!(
        all(&narrow.area(0..32, 0..30), BAR),
        "no room for a character"
    );
}

#[test]
fn the_slim_bar_has_window_buttons_that_are_as_tall_as_it_is() {
    let Some(mut strip) = strip_with(["one"], 0) else {
        return;
    };
    for position in [Position::Bottom, Position::Left, Position::Right] {
        strip.mark(Some((Button::Close, Look::Hover)));
        let window = paint(&mut strip, position, (1000, 600));
        let red = pixel(theme().close_hover);
        // The whole of the button but its icon, and nothing below it.
        assert_eq!(window.at(955, 1), red, "{position:?}");
        assert_eq!(window.at(998, 28), red);
        assert_ne!(window.at(955, 31), red);
        // The icon is in the middle of it.
        let icon = window.area(969..985, 7..23);
        assert!(
            count(&icon, pixel(Rgb(0xFF, 0xFF, 0xFF))) > 0,
            "{position:?}"
        );
    }
    // Along the top the button is as tall as the tab bar.
    let window = paint(&mut strip, Position::Top, (1000, 600));
    assert_eq!(window.at(955, 36), pixel(theme().close_hover));
}

#[test]
fn along_the_bottom_the_tabs_look_as_they_do_along_the_top_and_are_in_the_bottom_row() {
    let Some(mut strip) = busy_strip(1.0) else {
        return;
    };
    let window = paint(&mut strip, Position::Bottom, (1000, 600));
    // The tab bar is the last 38 rows: the line along the top of the tab
    // that is shown, the bar of the colour along the bottom of the first,
    // and the bar of the task along the top of the second.
    assert!(all(&window.area(0..200, 597..600), 0x0275d8));
    assert!(all(&window.area(200..300, 562..565), BLUE));
    assert!(all(&window.area(300..400, 562..564), LINE));
    assert!(all(&window.area(210..390, 565..570), PAPER));
    // Activity: two thick, four above the bottom of the third tab.
    assert!(all(&window.area(410..590, 594..596), ACTIVITY));
    // The buttons after the tabs are in the same row, and the one for the
    // settings is at its right end, with the strip's colour around.
    assert!(count(&window.area(800..962, 562..600), BAR) > 0);
    assert!(brightest(&window.area(962..1000, 562..600)) > 0x0d);
    // The panes' part of the window is left alone.
    assert!(all(&window.area(0..1000, 30..562), MARK));
}

#[test]
fn down_a_side_the_tabs_are_one_below_the_other_with_their_bars_on_the_edges() {
    let Some(mut strip) = busy_strip(1.0) else {
        return;
    };
    let blue = 0x0275d8;

    // On the left the list is at the left edge, 200 wide under the slim bar,
    // and a tab is 38 tall.
    let window = paint(&mut strip, Position::Left, (1000, 600));
    // The colour of the first tab is a bar along its outer edge, which
    // is the left one, from top to bottom of the tab.
    assert!(all(&window.area(0..3, 30..68), blue));
    assert!(all(&window.area(3..10, 30..68), BAR));
    assert!(all(&window.area(197..200, 30..68), BAR));
    // The second tab is the one that is shown, in the terminal's colour,
    // with its line along the edge that is toward the terminal.
    assert!(all(&window.area(198..200, 68..106), LINE));
    assert!(all(&window.area(0..10, 71..106), PAPER));
    assert!(all(&window.area(171..198, 71..106), PAPER));
    // Half of it is done: a bar along the top, from its first column.
    assert!(all(&window.area(0..100, 68..71), BLUE));
    assert!(all(&window.area(100..198, 68..71), PAPER));
    // The third has had activity: the bar as in a tab of a bar.
    assert!(all(&window.area(10..190, 138..140), ACTIVITY));
    assert!(all(&window.area(0..10, 138..140), BAR));
    // Below the tabs the list is plain, and beside it the window is the
    // panes'.
    assert!(all(&window.area(0..200, 182..562), BAR));
    assert!(all(&window.area(200..1000, 30..600), MARK));

    // On the right it is the other way round.
    let window = paint(&mut strip, Position::Right, (1000, 600));
    assert!(all(&window.area(997..1000, 30..68), blue));
    assert!(all(&window.area(990..997, 30..68), BAR));
    assert!(all(&window.area(800..802, 71..106), LINE));
    assert!(all(&window.area(802..810, 71..106), PAPER));
    assert!(all(&window.area(800..900, 68..71), BLUE));
    assert!(all(&window.area(810..990, 138..140), ACTIVITY));
    assert!(all(&window.area(800..1000, 182..562), BAR));
    assert!(all(&window.area(0..800, 30..600), MARK));

    // A window narrower than the list has a list as wide as it is.
    let narrow = paint(&mut strip, Position::Left, (180, 400));
    assert!(all(&narrow.area(0..3, 30..68), blue));
    assert!(all(&narrow.area(176..180, 30..68), BAR));
    let narrow = paint(&mut strip, Position::Right, (180, 400));
    assert!(all(&narrow.area(177..180, 30..68), blue));
}

#[test]
fn a_tab_in_a_list_has_its_button_to_close_it_and_its_title_ends_before_it() {
    let Some(mut strip) = strip_with(["one", "a title much too long for a tab, so it is cut"], 0)
    else {
        return;
    };
    strip.mark(Some((Button::TabClose(1), Look::Hover)));
    let window = paint(&mut strip, Position::Left, (1000, 600));
    // 26 pixels square, 2 below the top of the tab and 3 from its right edge.
    let darker_than_tab = pixel(darker(Rgb(0x0d, 0x0d, 0x0d), Some(Look::Hover)));
    assert_eq!(window.at(172, 71), darker_than_tab);
    assert_eq!(window.at(196, 93), darker_than_tab);
    assert_eq!(window.at(170, 71), BAR);
    assert!(
        brightest(&window.area(172..196, 70..96)) > 0x40,
        "the cross"
    );
    // The title is cut off before it, with nothing of it under the button.
    assert!(count(&window.area(172..196, 70..72), DIMMED) == 0);
    assert!(all(&window.area(168..171, 69..105), BAR));

    // Told that the tabs have no buttons to close them, the title goes on.
    strip.set_close_buttons(false);
    let window = paint(&mut strip, Position::Left, (1000, 600));
    assert!(count(&window.area(150..190, 69..105), BAR) > 0);
    assert_eq!(window.at(172, 71), BAR);
}

#[test]
fn the_buttons_after_the_tabs_and_for_the_settings_have_their_icons_in_the_tab_bar_wherever_it_is()
{
    let Some(mut strip) = strip_with(["one"], 0) else {
        return;
    };
    for position in POSITIONS {
        let window = paint(&mut strip, position, (1000, 600));
        let places = strip.places();
        for button in [Button::NewTab, Button::Profiles, Button::Settings] {
            let rect = places.rect(button).expect("a button that is shown");
            let columns = rect.left as u32..rect.left as u32 + rect.width;
            let rows = rect.top as u32..rect.top as u32 + rect.height;
            let pixels = window.area(columns, rows);
            assert!(
                count(&pixels, BAR) > pixels.len() / 2,
                "{button:?}, {position:?}"
            );
            assert!(brightest(&pixels) > 0x40, "{button:?}, {position:?}");
        }
    }
    // The pointer on one makes it darker, over the whole button.
    strip.mark(Some((Button::Settings, Look::Hover)));
    let window = paint(&mut strip, Position::Right, (1000, 600));
    let darker_bar = pixel(darker(Rgb(0x0d, 0x0d, 0x0d), Some(Look::Hover)));
    assert_eq!(window.at(962, 562), darker_bar);
    assert_eq!(window.at(999, 599), darker_bar);
}

#[test]
fn a_change_of_place_or_size_makes_the_strip_stale_and_what_does_not_show_does_not() {
    let Some(mut strip) = strip_with(["one", "two"], 0) else {
        return;
    };
    paint(&mut strip, Position::Top, (1000, 600));
    assert!(!strip.is_stale());
    strip.set_position(Position::Top);
    strip.set_size(1000, 600);
    assert!(!strip.is_stale());
    // Along the top the title of the window is not shown.
    strip.set_window_title("a new title");
    assert!(!strip.is_stale());

    strip.set_position(Position::Left);
    assert!(strip.is_stale());
    assert_eq!(strip.position(), Position::Left);
    paint(&mut strip, Position::Left, (1000, 600));
    assert!(!strip.is_stale());
    strip.set_window_title("a newer title");
    assert!(strip.is_stale());
    paint(&mut strip, Position::Left, (1000, 600));
    strip.set_window_title("a newer title");
    assert!(!strip.is_stale());
    // The height of the window is where the list ends.
    strip.set_size(1000, 700);
    assert!(strip.is_stale());
}

#[test]
fn what_a_place_is_agrees_with_where_things_are_drawn_wherever_the_tab_bar_is() {
    let Some(mut strip) = busy_strip(1.0) else {
        return;
    };
    for position in POSITIONS {
        let window = paint(&mut strip, position, (1000, 600));
        for y in (0..600).step_by(3) {
            for x in (0..1000).step_by(3) {
                // What is the strip's is painted, and what is not is not.
                let part = strip.part_at(x, y);
                assert_eq!(
                    part.is_some(),
                    window.at(x, y) != MARK,
                    "({x}, {y}), {position:?}"
                );
            }
        }
    }
}

#[test]
fn the_strip_says_where_a_tab_is_across_in_the_direction_the_tabs_are_laid_out() {
    let Some(mut strip) = strip_with(["one", "two", "three"], 0) else {
        return;
    };
    strip.set_size(1000, 600);
    strip.set_position(Position::Bottom);
    assert_eq!(strip.across_tab(1, 300.0, 580.0), Some(0.5));
    assert_eq!(strip.across_tab(1, 300.0, 0.0), Some(0.5));
    strip.set_position(Position::Left);
    assert_eq!(strip.across_tab(1, 0.0, 87.0), Some(0.5));
    assert_eq!(strip.across_tab(1, 300.0, 87.0), Some(0.5));
    assert_eq!(strip.across_tab(1, 0.0, 106.0), Some(1.0));
    strip.set_position(Position::Right);
    assert_eq!(strip.across_tab(2, 900.0, 125.0), Some(0.5));
    assert_eq!(strip.across_tab(3, 900.0, 125.0), None);
}

#[test]
fn a_pinned_tab_in_a_list_shows_its_pin_where_its_button_to_close_it_would_be() {
    let Some(mut strip) = strip() else { return };
    let pinned = |title| TabLook {
        pinned: true,
        ..TabLook::titled(title)
    };
    strip.set_tabs([pinned("one"), TabLook::titled("two"), pinned("three")], 0);
    for position in [Position::Left, Position::Right] {
        let window = paint(&mut strip, position, (1000, 600));
        let button = |tab: usize| strip.places().rect(Button::TabClose(tab)).unwrap();
        let inside = |window: &Window, tab: usize| {
            let rect = button(tab);
            let (left, top) = (rect.left as u32, rect.top as u32);
            window.area(left..left + rect.width, top..top + rect.height)
        };
        // Below the first tab, and not at the top of the strip.
        assert!(button(1).top > button(0).top, "{position:?}");
        // The pin is in the ink of the title: bright on the tab that is
        // shown and dimmer on another, and the tab that is not pinned has
        // neither where its cross would be.
        assert!(count(&inside(&window, 0), BRIGHT) >= 10, "{position:?}");
        assert!(count(&inside(&window, 2), DIMMED) >= 10, "{position:?}");
        assert_eq!(count(&inside(&window, 1), BRIGHT), 0, "{position:?}");
        assert_eq!(count(&inside(&window, 1), DIMMED), 0, "{position:?}");
        // It is the pin of the icon, in the middle of the square of the
        // button.
        let rect = button(2);
        let (left, top) = (rect.left as u32 + 8, rect.top as u32 + 8);
        let pin = window.area(left..left + 10, top..top + 10);
        assert_eq!(count(&pin, DIMMED), 5 + 5 + 3 + 3 + 3 + 9 + 3, "{position:?}");

        // And it is a place on the tab, where the cross would close it.
        let (x, y) = (rect.left as u32 + 2, rect.top as u32 + 2);
        assert_eq!(strip.part_at(x, y), Some(Part::Button(Button::Tab(2))));
        let other = button(1);
        let (x, y) = (other.left as u32 + 2, other.top as u32 + 2);
        assert_eq!(strip.part_at(x, y), Some(Part::Button(Button::TabClose(1))));
    }
}
