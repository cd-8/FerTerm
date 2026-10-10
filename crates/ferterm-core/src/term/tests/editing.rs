use super::*;

/// A screen four rows high reading `a`, `b`, `c`, `d`, cursor on the `b`.
fn rows_abcd() -> Terminal {
    fed(5, 4, "a\r\nb\r\nc\r\nd\x1b[2;2H")
}

#[test]
fn insert_characters_pushes_the_rest_of_the_line_right() {
    let term = fed(6, 1, "abcdef\x1b[3G\x1b[2@");
    assert_eq!(line(&term, 0), "ab  cd");
    assert_eq!(at(&term), (2, 0));

    let term = fed(6, 1, "abcdef\x1b[3G\x1b[@");
    assert_eq!(line(&term, 0), "ab cde");

    let term = fed(6, 1, "abcdef\x1b[3G\x1b[999@");
    assert_eq!(line(&term, 0), "ab");
}

#[test]
fn delete_characters_pulls_the_rest_of_the_line_left() {
    let term = fed(6, 1, "abcdef\x1b[2G\x1b[2P");
    assert_eq!(line(&term, 0), "adef");
    assert_eq!(at(&term), (1, 0));

    let term = fed(6, 1, "abcdef\x1b[2G\x1b[P");
    assert_eq!(line(&term, 0), "acdef");

    let term = fed(6, 1, "abcdef\x1b[2G\x1b[999P");
    assert_eq!(line(&term, 0), "a");
}

#[test]
fn shifting_a_line_never_leaves_half_a_double_width_character() {
    // The last pair is pushed half way off the row.
    let term = fed(6, 1, "a世界\x1b[1G\x1b[2@");
    assert_eq!(line(&term, 0), "  a世");
    assert_eq!(term.row(0)[5].attrs, Attrs::empty());

    // Deleting the first half takes the second with it.
    let term = fed(6, 1, "世界x\x1b[1G\x1b[P");
    assert_eq!(line(&term, 0), " 界x");
    assert_eq!(term.row(0)[0].attrs, Attrs::empty());
}

#[test]
fn insert_lines_pushes_lines_down_and_returns_to_the_first_column() {
    let mut term = rows_abcd();
    term.advance(b"\x1b[L");
    assert_eq!(lines(&term), ["a", "", "b", "c"]);
    assert_eq!(at(&term), (0, 1));

    let mut term = rows_abcd();
    term.advance(b"\x1b[2L");
    assert_eq!(lines(&term), ["a", "", "", "b"]);

    let mut term = rows_abcd();
    term.advance(b"\x1b[999L");
    assert_eq!(lines(&term), ["a", "", "", ""]);
}

#[test]
fn delete_lines_pulls_lines_up_and_returns_to_the_first_column() {
    let mut term = rows_abcd();
    term.advance(b"\x1b[M");
    assert_eq!(lines(&term), ["a", "c", "d", ""]);
    assert_eq!(at(&term), (0, 1));

    let mut term = rows_abcd();
    term.advance(b"\x1b[2M");
    assert_eq!(lines(&term), ["a", "d", "", ""]);

    let mut term = rows_abcd();
    term.advance(b"\x1b[999M");
    assert_eq!(lines(&term), ["a", "", "", ""]);
}

#[test]
fn line_editing_stays_inside_the_scroll_region() {
    // Region is rows 2 to 3; the cursor goes to row 2.
    let mut term = rows_abcd();
    term.advance(b"\x1b[2;3r\x1b[2;1H\x1b[L");
    assert_eq!(lines(&term), ["a", "", "b", "d"]);

    let mut term = rows_abcd();
    term.advance(b"\x1b[2;3r\x1b[2;1H\x1b[M");
    assert_eq!(lines(&term), ["a", "c", "", "d"]);
}

#[test]
fn line_editing_outside_the_scroll_region_does_nothing() {
    let mut term = rows_abcd();
    term.advance(b"\x1b[2;3r\x1b[4;3H\x1b[L\x1b[M");
    assert_eq!(lines(&term), ["a", "b", "c", "d"]);
    assert_eq!(at(&term), (2, 3));

    term.advance(b"\x1b[1;3H\x1b[L\x1b[M");
    assert_eq!(lines(&term), ["a", "b", "c", "d"]);
}
