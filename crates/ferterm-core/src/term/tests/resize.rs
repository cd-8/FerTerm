use super::*;

fn resized(mut term: Terminal, cols: u16, rows: u16) -> Terminal {
    term.resize(Size::new(cols, rows));
    term
}

#[test]
fn the_size_is_reported_and_every_row_follows_it() {
    let term = resized(fed(4, 2, "abcd"), 7, 3);
    assert_eq!(term.size(), Size::new(7, 3));
    for row in 0..3 {
        assert_eq!(term.row(row).len(), 7);
    }
}

#[test]
fn widening_pads_and_narrowing_cuts_without_rewrapping() {
    let term = resized(fed(6, 2, "abcdef\r\ngh"), 8, 2);
    assert_eq!(lines(&term), ["abcdef", "gh"]);

    let term = resized(term, 3, 2);
    assert_eq!(lines(&term), ["abc", "gh"]);

    // What was cut off does not come back.
    let term = resized(term, 6, 2);
    assert_eq!(lines(&term), ["abc", "gh"]);
}

#[test]
fn narrowing_through_a_double_width_character_removes_it() {
    let term = resized(fed(6, 1, "ab世界"), 3, 1);
    assert_eq!(line(&term, 0), "ab");
    assert_eq!(term.row(0)[2].attrs, Attrs::empty());
}

#[test]
fn the_cursor_is_brought_back_onto_a_narrower_screen() {
    let mut term = resized(fed(10, 2, "abcdefgh"), 4, 2);
    assert_eq!(at(&term), (3, 0));
    term.advance(b"X");
    assert_eq!(lines(&term), ["abcX", ""]);
}

#[test]
fn removing_rows_below_the_cursor_loses_nothing_above() {
    let mut term = resized(fed(10, 4, "one\r\ntwo"), 10, 2);
    assert_eq!(lines(&term), ["one", "two"]);
    assert_eq!(at(&term), (3, 1));
    term.scroll_viewport(1000);
    assert_eq!(lines(&term), ["one", "two"]);
}

#[test]
fn removing_rows_moves_top_lines_into_scrollback_to_keep_the_cursor() {
    let mut term = resized(fed(10, 4, "one\r\ntwo\r\nthree\r\nfour"), 10, 2);
    assert_eq!(lines(&term), ["three", "four"]);
    assert_eq!(at(&term), (4, 1));
    term.scroll_viewport(1000);
    assert_eq!(lines(&term), ["one", "two"]);
}

#[test]
fn adding_rows_brings_lines_back_from_scrollback() {
    let mut term = resized(fed(10, 2, "one\r\ntwo\r\nthree\r\nfour"), 10, 3);
    assert_eq!(lines(&term), ["two", "three", "four"]);
    assert_eq!(at(&term), (4, 2));

    // Once scrollback is used up, blank rows are added at the bottom.
    term.resize(Size::new(10, 6));
    assert_eq!(lines(&term), ["one", "two", "three", "four", "", ""]);
    assert_eq!(at(&term), (4, 3));
}

#[test]
fn adding_rows_to_a_screen_that_never_scrolled_adds_them_below() {
    let term = resized(fed(10, 2, "one\r\ntwo"), 10, 4);
    assert_eq!(lines(&term), ["one", "two", "", ""]);
    assert_eq!(at(&term), (3, 1));
}

#[test]
fn shrinking_and_growing_again_restores_the_screen() {
    let term = fed(10, 4, "one\r\ntwo\r\nthree\r\nfour");
    let term = resized(resized(term, 10, 1), 10, 4);
    assert_eq!(lines(&term), ["one", "two", "three", "four"]);
    assert_eq!(at(&term), (4, 3));
}

#[test]
fn lines_in_scrollback_change_width_too() {
    let mut term = resized(fed(6, 1, "abcdef\r\nx"), 3, 1);
    term.scroll_viewport(1);
    assert_eq!(term.row(0).len(), 3);
    assert_eq!(line(&term, 0), "abc");

    term.resize(Size::new(5, 1));
    assert_eq!(term.row(0).len(), 5);
    assert_eq!(line(&term, 0), "abc");
}

#[test]
fn the_scroll_region_and_a_deferred_wrap_do_not_survive_a_resize() {
    let mut term = fed(5, 4, "\x1b[2;3r\x1b[4;1Habcde");
    term.resize(Size::new(5, 3));
    // The cursor is on the last row and column; nothing is pending.
    term.advance(b"X");
    assert_eq!(lines(&term), ["", "", "abcdX"]);
    // A line feed there scrolls the whole screen.
    term.advance(b"\nY");
    assert_eq!(lines(&term), ["", "abcdX", "    Y"]);
}

#[test]
fn new_columns_get_default_tab_stops() {
    let mut term = resized(term(10, 1), 30, 1);
    term.advance(b"\x1b[10G\t");
    assert_eq!(at(&term), (16, 0));
    term.advance(b"\t");
    assert_eq!(at(&term), (24, 0));
}

#[test]
fn a_size_of_zero_is_treated_as_one() {
    let mut term = Terminal::new(Size::new(0, 0));
    assert_eq!(term.size(), Size::new(1, 1));
    term.advance(b"ab");
    assert_eq!(lines(&term), ["b"]);

    term.resize(Size::new(5, 0));
    assert_eq!(term.size(), Size::new(5, 1));
    term.resize(Size::new(0, 5));
    assert_eq!(term.size(), Size::new(1, 5));
    assert_eq!(term.row(0).len(), 1);
}

#[test]
fn the_main_screen_is_resized_while_the_alternate_one_is_in_use() {
    let mut term = fed(10, 4, "one\r\ntwo\r\nthree\r\nfour\x1b[?1049h\x1b[Halt");
    term.resize(Size::new(10, 2));
    assert_eq!(lines(&term), ["alt", ""]);

    term.advance(b"\x1b[?1049l");
    assert_eq!(lines(&term), ["three", "four"]);
    // The restored cursor is still after `four`.
    assert_eq!(at(&term), (4, 1));
    term.scroll_viewport(1000);
    assert_eq!(lines(&term), ["one", "two"]);
}

#[test]
fn the_alternate_screen_keeps_the_cursor_row_too_but_nothing_else() {
    // The cursor is on the last row, so the top row has to go.
    let mut term = fed(10, 3, "\x1b[?1049h\x1b[Ha\r\nb\r\nc");
    term.resize(Size::new(10, 2));
    assert_eq!(lines(&term), ["b", "c"]);
    assert_eq!(at(&term), (1, 1));

    // It went nowhere: there is nothing to bring back or to scroll back to.
    term.resize(Size::new(10, 4));
    assert_eq!(lines(&term), ["b", "c", "", ""]);
    assert_eq!(at(&term), (1, 1));
    term.scroll_viewport(1000);
    assert_eq!(lines(&term), ["b", "c", "", ""]);
}

#[test]
fn the_alternate_screen_loses_rows_below_the_cursor_first() {
    let term = resized(fed(10, 3, "\x1b[?1049h\x1b[Ha\r\nb\r\nc\x1b[H"), 10, 2);
    assert_eq!(lines(&term), ["a", "b"]);
    assert_eq!(at(&term), (0, 0));
}

#[test]
fn a_saved_cursor_follows_its_line() {
    let mut term = fed(10, 4, "one\r\ntwo\r\nthree\x1b7\r\nfour");
    term.resize(Size::new(10, 2));
    term.advance(b"\x1b8!");
    assert_eq!(lines(&term), ["three!", "four"]);
}

#[test]
fn a_scrolled_back_viewport_stays_on_its_lines_through_a_resize() {
    let mut term = fed(10, 2, "one\r\ntwo\r\nthree\r\nfour\r\nfive\r\nsix");
    term.scroll_viewport(2);
    assert_eq!(lines(&term), ["three", "four"]);
    term.resize(Size::new(10, 1));
    assert_eq!(lines(&term), ["three"]);
    term.resize(Size::new(10, 2));
    assert_eq!(lines(&term), ["three", "four"]);
}
