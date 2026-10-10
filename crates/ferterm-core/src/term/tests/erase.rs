use super::*;

/// A 3x3 screen reading `abc`, `def`, `ghi` with the cursor on the `e`.
fn grid() -> Terminal {
    fed(3, 3, "abc\r\ndef\r\nghi\x1b[2;2H")
}

#[test]
fn erase_display_below_starts_at_the_cursor() {
    let mut term = grid();
    term.advance(b"\x1b[J");
    assert_eq!(lines(&term), ["abc", "d", ""]);
    assert_eq!(at(&term), (1, 1));

    let mut term = grid();
    term.advance(b"\x1b[0J");
    assert_eq!(lines(&term), ["abc", "d", ""]);
}

#[test]
fn erase_display_above_includes_the_cursor() {
    let mut term = grid();
    term.advance(b"\x1b[1J");
    assert_eq!(lines(&term), ["", "  f", "ghi"]);
    assert_eq!(at(&term), (1, 1));
}

#[test]
fn erase_display_all_leaves_the_cursor_where_it_was() {
    let mut term = grid();
    term.advance(b"\x1b[2J");
    assert_eq!(lines(&term), ["", "", ""]);
    assert_eq!(at(&term), (1, 1));
}

#[test]
fn erase_line_has_the_same_three_forms() {
    let mut term = grid();
    term.advance(b"\x1b[K");
    assert_eq!(lines(&term), ["abc", "d", "ghi"]);

    let mut term = grid();
    term.advance(b"\x1b[1K");
    assert_eq!(lines(&term), ["abc", "  f", "ghi"]);

    let mut term = grid();
    term.advance(b"\x1b[2K");
    assert_eq!(lines(&term), ["abc", "", "ghi"]);
    assert_eq!(at(&term), (1, 1));
}

#[test]
fn erase_characters_blanks_in_place_without_shifting() {
    let term = fed(6, 1, "abcdef\x1b[2G\x1b[2X");
    assert_eq!(line(&term, 0), "a  def");
    assert_eq!(at(&term), (1, 0));

    let term = fed(6, 1, "abcdef\x1b[2G\x1b[X");
    assert_eq!(line(&term, 0), "a cdef");

    let term = fed(6, 1, "abcdef\x1b[2G\x1b[999X");
    assert_eq!(line(&term, 0), "a");
}

#[test]
fn unknown_erase_forms_and_private_variants_do_nothing() {
    let mut term = grid();
    term.advance(b"\x1b[7J\x1b[7K\x1b[?2J\x1b[?2K");
    assert_eq!(lines(&term), ["abc", "def", "ghi"]);
}

#[test]
fn erasing_half_of_a_double_width_character_blanks_all_of_it() {
    let term = fed(6, 1, "世界\x1b[2G\x1b[X");
    assert_eq!(line(&term, 0), "  界");
    assert_eq!(term.row(0)[0].attrs, Attrs::empty());

    let term = fed(6, 1, "世界\x1b[3G\x1b[1K");
    assert_eq!(line(&term, 0), "");
    assert_eq!(term.row(0)[3].attrs, Attrs::empty());
}

#[test]
fn erasing_cancels_a_deferred_wrap() {
    let term = fed(3, 2, "abc\x1b[KX");
    assert_eq!(lines(&term), ["abX", ""]);
}

#[test]
fn erasing_to_the_end_of_a_wrapped_line_unmarks_it() {
    let mut term = fed(3, 2, "abcd");
    assert!(term.row_wrapped(0));
    term.advance(b"\x1b[1;2H\x1b[K");
    assert!(!term.row_wrapped(0));
}
