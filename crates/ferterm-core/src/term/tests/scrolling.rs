use super::*;

/// A screen four rows high reading `a`, `b`, `c`, `d`, cursor after the `d`.
fn rows_abcd() -> Terminal {
    fed(5, 4, "a\r\nb\r\nc\r\nd")
}

#[test]
fn scroll_up_and_down_move_the_content_but_not_the_cursor() {
    let mut term = rows_abcd();
    term.advance(b"\x1b[S");
    assert_eq!(lines(&term), ["b", "c", "d", ""]);
    assert_eq!(at(&term), (1, 3));

    term.advance(b"\x1b[2T");
    assert_eq!(lines(&term), ["", "", "b", "c"]);
    assert_eq!(at(&term), (1, 3));

    term.advance(b"\x1b[999S");
    assert_eq!(lines(&term), ["", "", "", ""]);
}

#[test]
fn scroll_down_with_several_parameters_is_something_else() {
    let mut term = rows_abcd();
    term.advance(b"\x1b[1;1;1;1;1T");
    assert_eq!(lines(&term), ["a", "b", "c", "d"]);
}

#[test]
fn setting_a_scroll_region_sends_the_cursor_home() {
    let mut term = rows_abcd();
    term.advance(b"\x1b[2;3r");
    assert_eq!(at(&term), (0, 0));
}

#[test]
fn line_feed_at_the_bottom_of_the_region_scrolls_only_the_region() {
    let mut term = rows_abcd();
    term.advance(b"\x1b[2;3r\x1b[3;1H\nX");
    assert_eq!(lines(&term), ["a", "c", "X", "d"]);
    assert_eq!(at(&term), (1, 2));
}

#[test]
fn reverse_index_at_the_top_of_the_region_scrolls_only_the_region() {
    let mut term = rows_abcd();
    term.advance(b"\x1b[2;3r\x1b[2;1H\x1bMX");
    assert_eq!(lines(&term), ["a", "X", "b", "d"]);
}

#[test]
fn scroll_up_and_down_act_on_the_region() {
    let mut term = rows_abcd();
    term.advance(b"\x1b[2;3r\x1b[S");
    assert_eq!(lines(&term), ["a", "c", "", "d"]);
    term.advance(b"\x1b[T");
    assert_eq!(lines(&term), ["a", "", "c", "d"]);
}

#[test]
fn line_feed_below_the_region_stops_at_the_last_row() {
    let mut term = rows_abcd();
    term.advance(b"\x1b[1;2r\x1b[4;1H\n\nX");
    assert_eq!(lines(&term), ["a", "b", "c", "X"]);
}

#[test]
fn cursor_up_and_down_stop_at_the_region_from_inside_only() {
    let mut term = fed(5, 6, "\x1b[3;4r");

    term.advance(b"\x1b[3;1H\x1b[9A");
    assert_eq!(at(&term), (0, 2));
    term.advance(b"\x1b[9B");
    assert_eq!(at(&term), (0, 3));

    term.advance(b"\x1b[6;1H\x1b[9A");
    assert_eq!(at(&term), (0, 2));
    term.advance(b"\x1b[1;1H\x1b[9B");
    assert_eq!(at(&term), (0, 3));

    term.advance(b"\x1b[2;1H\x1b[9A");
    assert_eq!(at(&term), (0, 0));
    term.advance(b"\x1b[5;1H\x1b[9B");
    assert_eq!(at(&term), (0, 5));
}

#[test]
fn a_region_without_parameters_is_the_whole_screen() {
    let mut term = rows_abcd();
    term.advance(b"\x1b[2;3r\x1b[r\x1b[4;1H\n");
    assert_eq!(lines(&term), ["b", "c", "d", ""]);
}

#[test]
fn a_region_of_less_than_two_rows_is_refused() {
    let mut term = rows_abcd();
    term.advance(b"\x1b[2;3r\x1b[4;2H");
    // Each of these would leave fewer than two rows.
    term.advance(b"\x1b[3;3r\x1b[4;2r\x1b[9;12r");
    assert_eq!(at(&term), (1, 3));
    term.advance(b"\x1b[3;1H\nX");
    assert_eq!(lines(&term), ["a", "c", "X", "d"]);
}

#[test]
fn a_region_reaching_past_the_bottom_ends_at_the_last_row() {
    let mut term = rows_abcd();
    term.advance(b"\x1b[3;99r\x1b[4;1H\n");
    assert_eq!(lines(&term), ["a", "b", "d", ""]);
}
