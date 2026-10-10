use super::*;

#[test]
fn backspace_moves_left_and_stops_at_the_margin() {
    let term = fed(10, 1, "abc\x08\x08X");
    assert_eq!(line(&term, 0), "aXc");

    let term = fed(10, 1, "a\x08\x08\x08X");
    assert_eq!(line(&term, 0), "X");
}

#[test]
fn carriage_return_goes_to_the_first_column() {
    let term = fed(10, 1, "abc\rX");
    assert_eq!(line(&term, 0), "Xbc");
}

#[test]
fn line_feed_vertical_tab_and_form_feed_move_down_keeping_the_column() {
    let term = fed(10, 4, "a\nb\x0bc\x0cd");
    assert_eq!(lines(&term), ["a", " b", "  c", "   d"]);
}

#[test]
fn line_feed_on_the_last_row_scrolls() {
    let term = fed(10, 2, "a\r\nb\r\nc");
    assert_eq!(lines(&term), ["b", "c"]);
    assert_eq!(at(&term), (1, 1));
}

#[test]
fn tab_moves_to_the_next_stop_without_erasing() {
    let term = fed(20, 1, "abcdefghij\r\tX\tY\tZ");
    assert_eq!(line(&term, 0), "abcdefghXj      Y  Z");
    assert_eq!(at(&term), (19, 0));
}

#[test]
fn tab_stops_can_be_set_and_cleared() {
    // Set a stop at column 3, then remove the one at column 8.
    let term = fed(20, 1, "\x1b[4G\x1bH\x1b[9G\x1b[g\r\tA\tB");
    assert_eq!(line(&term, 0), "   A            B");

    let term = fed(20, 1, "\x1b[3g\tX");
    assert_eq!(at(&term), (19, 0));
}

#[test]
fn tabs_can_be_taken_several_at_a_time_and_backwards() {
    let term = fed(40, 1, "\x1b[2I");
    assert_eq!(at(&term), (16, 0));

    let term = fed(40, 1, "\x1b[30G\x1b[Z");
    assert_eq!(at(&term), (24, 0));

    let term = fed(40, 1, "\x1b[30G\x1b[2Z");
    assert_eq!(at(&term), (16, 0));

    let term = fed(40, 1, "\x1b[30G\x1b[99Z");
    assert_eq!(at(&term), (0, 0));
}

#[test]
fn relative_moves_default_to_one_and_stop_at_the_edges() {
    let mut term = fed(10, 5, "\x1b[3;4H");
    assert_eq!(at(&term), (3, 2));
    term.advance(b"\x1b[A");
    assert_eq!(at(&term), (3, 1));
    term.advance(b"\x1b[2B");
    assert_eq!(at(&term), (3, 3));
    term.advance(b"\x1b[C");
    assert_eq!(at(&term), (4, 3));
    term.advance(b"\x1b[3D");
    assert_eq!(at(&term), (1, 3));
    term.advance(b"\x1b[0A");
    assert_eq!(at(&term), (1, 2));

    term.advance(b"\x1b[99A");
    assert_eq!(at(&term), (1, 0));
    term.advance(b"\x1b[99B");
    assert_eq!(at(&term), (1, 4));
    term.advance(b"\x1b[99C");
    assert_eq!(at(&term), (9, 4));
    term.advance(b"\x1b[99D");
    assert_eq!(at(&term), (0, 4));
    term.advance(b"\x1b[65535;65535H");
    assert_eq!(at(&term), (9, 4));
}

#[test]
fn next_line_and_previous_line_go_to_the_first_column() {
    let mut term = fed(10, 5, "\x1b[3;4H\x1b[E");
    assert_eq!(at(&term), (0, 3));
    term.advance(b"\x1b[4C\x1b[2F");
    assert_eq!(at(&term), (0, 1));
}

#[test]
fn absolute_moves_count_from_one() {
    let mut term = fed(10, 5, "\x1b[2;3H");
    assert_eq!(at(&term), (2, 1));
    term.advance(b"\x1b[H");
    assert_eq!(at(&term), (0, 0));
    term.advance(b"\x1b[4;5f");
    assert_eq!(at(&term), (4, 3));
    term.advance(b"\x1b[;7H");
    assert_eq!(at(&term), (6, 0));
    term.advance(b"\x1b[3H");
    assert_eq!(at(&term), (0, 2));
    term.advance(b"\x1b[8G");
    assert_eq!(at(&term), (7, 2));
    term.advance(b"\x1b[5d");
    assert_eq!(at(&term), (7, 4));
    term.advance(b"\x1b[G\x1b[d");
    assert_eq!(at(&term), (0, 0));
}

#[test]
fn index_and_reverse_index_scroll_at_the_edges() {
    let mut term = fed(10, 3, "a\r\nb\r\nc");
    term.advance(b"\x1bD");
    assert_eq!(lines(&term), ["b", "c", ""]);
    assert_eq!(at(&term), (1, 2));

    term.advance(b"\x1bM\x1bM");
    assert_eq!(lines(&term), ["b", "c", ""]);
    assert_eq!(at(&term), (1, 0));
    term.advance(b"\x1bM");
    assert_eq!(lines(&term), ["", "b", "c"]);
    assert_eq!(at(&term), (1, 0));
}

#[test]
fn next_line_escape_is_a_line_break() {
    let term = fed(10, 2, "ab\x1bEcd\x1bEef");
    assert_eq!(lines(&term), ["cd", "ef"]);
    assert_eq!(at(&term), (2, 1));
}

#[test]
fn a_control_inside_a_sequence_acts_without_ending_it() {
    let term = fed(10, 3, "ab\x1b[\n2Cx");
    assert_eq!(lines(&term), ["ab", "    x", ""]);
}

#[test]
fn sequences_with_unknown_markers_do_nothing() {
    let term = fed(10, 3, "a\x1b[?5C\x1b[>3B\x1b[2 Cb");
    assert_eq!(lines(&term), ["ab", "", ""]);
}
