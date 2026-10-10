use super::*;

/// The rows reported as changed since damage was last taken.
fn damaged(term: &mut Terminal) -> Vec<u16> {
    term.take_damage().rows().collect()
}

/// A 10x4 terminal with nothing left to redraw.
fn clean() -> Terminal {
    let mut term = term(10, 4);
    term.take_damage();
    term
}

#[test]
fn a_new_terminal_needs_drawing_in_full_once() {
    let mut term = term(10, 4);
    let damage = term.take_damage();
    assert!(!damage.is_empty());
    assert_eq!(damage.rows().collect::<Vec<_>>(), [0, 1, 2, 3]);

    let damage = term.take_damage();
    assert!(damage.is_empty());
    assert_eq!(damage.rows().count(), 0);
    assert_eq!(damage, Damage::default());
}

#[test]
fn printing_damages_the_row_printed_on() {
    let mut term = clean();
    term.advance(b"\x1b[3;1H");
    term.take_damage();
    term.advance(b"abc");
    assert_eq!(damaged(&mut term), [2]);
}

#[test]
fn rows_are_reported_once_and_in_order() {
    let mut term = clean();
    term.advance(b"\x1b[4;1Hd\x1b[2;1Hb\x1b[4;1Hd\x1b[2;1Hb");
    // Row 0 is where the cursor was, rows 1 and 3 were printed on.
    assert_eq!(damaged(&mut term), [0, 1, 3]);
}

#[test]
fn moving_the_cursor_damages_the_row_it_left_and_the_row_it_reached() {
    let mut term = clean();
    term.advance(b"\x1b[3;5H");
    assert_eq!(damaged(&mut term), [0, 2]);
    term.advance(b"\x1b[3;7H");
    assert_eq!(damaged(&mut term), [2]);
    term.advance(b"\x1b[3;7H");
    assert_eq!(damaged(&mut term), []);
}

#[test]
fn hiding_showing_and_reshaping_the_cursor_damage_its_row() {
    let mut term = clean();
    term.advance(b"\x1b[2;1H");
    term.take_damage();
    term.advance(b"\x1b[?25l");
    assert_eq!(damaged(&mut term), [1]);
    term.advance(b"\x1b[?25h");
    assert_eq!(damaged(&mut term), [1]);
    term.advance(b"\x1b[5 q");
    assert_eq!(damaged(&mut term), [1]);
}

#[test]
fn a_hidden_cursor_moves_without_damage() {
    let mut term = clean();
    term.advance(b"\x1b[?25l");
    term.take_damage();
    term.advance(b"\x1b[3;3H");
    assert_eq!(damaged(&mut term), []);
}

#[test]
fn output_that_changes_nothing_on_screen_damages_nothing() {
    let mut term = clean();
    term.advance(b"\x1b[1;31m\x1b]2;title\x07\x1b[5n\x1b[?1h\x07");
    assert_eq!(damaged(&mut term), []);
}

#[test]
fn erasing_damages_the_rows_erased() {
    let mut term = clean();
    term.advance(b"\x1b[2;1H");
    term.take_damage();
    term.advance(b"\x1b[K");
    assert_eq!(damaged(&mut term), [1]);
    term.advance(b"\x1b[J");
    assert_eq!(damaged(&mut term), [1, 2, 3]);
    term.advance(b"\x1b[1J");
    assert_eq!(damaged(&mut term), [0, 1]);
}

#[test]
fn scrolling_damages_the_rows_that_moved() {
    let mut term = clean();
    term.advance(b"\x1b[4;1H");
    term.take_damage();
    term.advance(b"\n");
    assert_eq!(damaged(&mut term), [0, 1, 2, 3]);

    term.advance(b"\x1b[2;3r\x1b[3;1H");
    term.take_damage();
    term.advance(b"\n");
    assert_eq!(damaged(&mut term), [1, 2]);
}

#[test]
fn moving_the_viewport_damages_every_row_unless_it_did_not_move() {
    let mut term = fed(10, 2, "one\r\ntwo\r\nthree");
    term.take_damage();
    term.scroll_viewport(1);
    assert_eq!(damaged(&mut term), [0, 1]);
    term.scroll_viewport(1);
    assert_eq!(damaged(&mut term), []);
    term.scroll_to_bottom();
    assert_eq!(damaged(&mut term), [0, 1]);
    term.scroll_to_bottom();
    assert_eq!(damaged(&mut term), []);
}

#[test]
fn output_below_a_scrolled_back_viewport_damages_nothing() {
    let mut term = fed(10, 2, "one\r\ntwo\r\nthree\r\nfour\r\nfive");
    term.scroll_viewport(3);
    term.take_damage();
    term.advance(b"\r\nsix\r\nseven");
    assert_eq!(damaged(&mut term), []);
}

#[test]
fn output_partly_below_a_scrolled_back_viewport_damages_what_shows() {
    let mut term = fed(10, 2, "one\r\ntwo\r\nthree");
    term.scroll_viewport(1);
    term.take_damage();
    // The viewport shows `one` and, below it, the first live row.
    term.advance(b"\x1b[1;1HX\x1b[2;1HY");
    assert_eq!(damaged(&mut term), [1]);
    assert_eq!(lines(&term), ["one", "Xwo"]);
}

#[test]
fn resizing_damages_every_row_of_the_new_size() {
    let mut term = clean();
    term.resize(Size::new(10, 6));
    assert_eq!(damaged(&mut term), [0, 1, 2, 3, 4, 5]);
    term.resize(Size::new(10, 2));
    assert_eq!(damaged(&mut term), [0, 1]);
    // Asking for the size it already has changes nothing.
    term.resize(Size::new(10, 2));
    assert_eq!(damaged(&mut term), []);
}

#[test]
fn switching_screens_damages_every_row() {
    let mut term = clean();
    term.advance(b"\x1b[?1049h");
    assert_eq!(damaged(&mut term), [0, 1, 2, 3]);
    term.advance(b"\x1b[?1049l");
    assert_eq!(damaged(&mut term), [0, 1, 2, 3]);
}
