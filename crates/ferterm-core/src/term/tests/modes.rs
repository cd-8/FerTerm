use super::*;
use crate::{Cell, Color, CursorShape};

#[test]
fn origin_mode_addresses_rows_from_the_top_of_the_region() {
    let mut term = fed(10, 6, "\x1b[3;4r\x1b[?6h");
    assert_eq!(at(&term), (0, 2));

    term.advance(b"\x1b[2;5H");
    assert_eq!(at(&term), (4, 3));
    // The cursor cannot be addressed out of the region.
    term.advance(b"\x1b[9;1H");
    assert_eq!(at(&term), (0, 3));
    term.advance(b"\x1b[1d");
    assert_eq!(at(&term), (0, 2));

    term.advance(b"\x1b[?6l");
    assert_eq!(at(&term), (0, 0));
    term.advance(b"\x1b[2;5H");
    assert_eq!(at(&term), (4, 1));
}

#[test]
fn without_autowrap_the_last_column_is_overwritten() {
    let mut term = fed(5, 2, "\x1b[?7labcdefg");
    assert_eq!(lines(&term), ["abcdg", ""]);
    assert_eq!(at(&term), (4, 0));

    term.advance(b"\x1b[?7hxy");
    assert_eq!(lines(&term), ["abcdx", "y"]);
}

#[test]
fn without_autowrap_a_double_width_character_that_does_not_fit_is_dropped() {
    let term = fed(5, 2, "\x1b[?7labcd世");
    assert_eq!(lines(&term), ["abcd", ""]);
    assert_eq!(term.row(0)[4], Cell::default());
}

#[test]
fn turning_autowrap_off_cancels_a_deferred_wrap() {
    let term = fed(5, 2, "abcde\x1b[?7lX");
    assert_eq!(lines(&term), ["abcdX", ""]);
}

#[test]
fn the_cursor_can_be_hidden_and_shown() {
    let mut term = term(5, 2);
    assert!(term.cursor().visible);
    term.advance(b"\x1b[?25l");
    assert!(!term.cursor().visible);
    term.advance(b"\x1b[?25h");
    assert!(term.cursor().visible);
}

#[test]
fn insert_mode_pushes_the_line_right_as_text_is_printed() {
    let mut term = fed(6, 1, "abcd\r\x1b[4hXY");
    assert_eq!(line(&term, 0), "XYabcd");
    assert_eq!(at(&term), (2, 0));

    term.advance(b"\x1b[4lZ");
    assert_eq!(line(&term, 0), "XYZbcd");
}

#[test]
fn insert_mode_makes_room_for_both_halves_of_a_double_width_character() {
    let term = fed(6, 1, "abcd\r\x1b[4h世");
    assert_eq!(line(&term, 0), "世abcd");
}

#[test]
fn several_modes_fit_in_one_sequence() {
    let term = fed(5, 2, "\x1b[?7;25;9999labcdefg");
    assert_eq!(lines(&term), ["abcdg", ""]);
    assert!(!term.cursor().visible);
}

#[test]
fn a_private_mode_number_without_its_marker_is_another_mode() {
    let term = fed(5, 2, "\x1b[7l\x1b[25labcdef");
    assert_eq!(lines(&term), ["abcde", "f"]);
    assert!(term.cursor().visible);
}

#[test]
fn the_cursor_shape_can_be_chosen() {
    let shape = |input: &str| fed(5, 1, input).cursor().shape;
    assert_eq!(shape(""), CursorShape::Block);
    assert_eq!(shape("\x1b[3 q"), CursorShape::Underline);
    assert_eq!(shape("\x1b[4 q"), CursorShape::Underline);
    assert_eq!(shape("\x1b[5 q"), CursorShape::Bar);
    assert_eq!(shape("\x1b[6 q"), CursorShape::Bar);
    assert_eq!(shape("\x1b[5 q\x1b[1 q"), CursorShape::Block);
    assert_eq!(shape("\x1b[5 q\x1b[2 q"), CursorShape::Block);
    assert_eq!(shape("\x1b[5 q\x1b[ q"), CursorShape::Block);
    assert_eq!(shape("\x1b[5 q\x1b[9 q"), CursorShape::Bar);
    assert_eq!(shape("\x1b[5q"), CursorShape::Block);
}

#[test]
fn save_and_restore_cover_position_style_character_set_and_origin() {
    // Save at row 2, column 3 with a red bold pen and the line-drawing set,
    // then change all of it and restore.
    let mut term = fed(10, 4, "\x1b[2;3H\x1b[1;31m\x1b(0\x1b7");
    term.advance(b"\x1b[2;3r\x1b[?6h\x1b[m\x1b(Bx");
    term.advance(b"\x1b8q");

    assert_eq!(at(&term), (3, 1));
    let cell = term.row(1)[2];
    assert_eq!(cell.ch, '─');
    assert_eq!((cell.fg, cell.attrs), (Color::Indexed(1), Attrs::BOLD));
    // Origin mode is off again: this address is absolute.
    term.advance(b"\x1b[1;1H");
    assert_eq!(at(&term), (0, 0));
}

#[test]
fn the_other_save_and_restore_sequences_do_the_same() {
    let term = fed(10, 4, "\x1b[2;3H\x1b[s\x1b[H\x1b[uX");
    assert_eq!(lines(&term), ["", "  X", "", ""]);
}

#[test]
fn restoring_with_nothing_saved_goes_home_with_defaults() {
    let term = fed(10, 4, "\x1b[2;3H\x1b[1;31m\x1b8X");
    assert_eq!(
        term.row(0)[0],
        Cell {
            ch: 'X',
            ..Cell::default()
        }
    );
}

#[test]
fn a_deferred_wrap_is_saved_and_restored() {
    let term = fed(5, 2, "abcde\x1b7\x1b[H\x1b8X");
    assert_eq!(lines(&term), ["abcde", "X"]);
}

#[test]
fn a_full_reset_returns_to_the_initial_state() {
    let mut term = term(10, 4);
    term.advance(b"\x1b]2;title\x07\x1b[1;31m\x1b[2;3r\x1b[?6;7;25l\x1b[?6h\x1b[4h");
    term.advance(b"\x1b(0\x1b[5 q\x1b[3g\x1b7one\r\ntwo\r\nthree\r\nfour\r\nfive");
    term.advance(b"\x1bc");

    assert_eq!(lines(&term), ["", "", "", ""]);
    assert_eq!(at(&term), (0, 0));
    assert_eq!(term.title(), "");
    assert_eq!(term.cursor().shape, CursorShape::Block);
    assert!(term.cursor().visible);

    // A plain pen, the ASCII set and the default tab stops.
    term.advance(b"q\t");
    assert_eq!(
        term.row(0)[0],
        Cell {
            ch: 'q',
            ..Cell::default()
        }
    );
    assert_eq!(at(&term), (8, 0));
    // Autowrap is on and insert mode is off.
    term.advance(b"abc\rX");
    assert_eq!(lines(&term), ["q       ab", "X", "", ""]);
    // The whole screen scrolls, and addresses are absolute.
    term.advance(b"\x1b[4;1H\n");
    assert_eq!(lines(&term), ["X", "", "", ""]);
    assert_eq!(at(&term), (0, 3));
    // Nothing is saved.
    term.advance(b"\x1b[2;2H\x1b8");
    assert_eq!(at(&term), (0, 0));
}

#[test]
fn a_full_reset_leaves_the_alternate_screen_and_clears_scrollback() {
    let mut term = fed(10, 2, "one\r\ntwo\r\nthree\x1b[?1049h");
    term.advance(b"\x1bc");
    term.scroll_viewport(10);
    assert_eq!(lines(&term), ["", ""]);

    // Scrolling off the top is recorded again, so this is the main screen.
    term.scroll_to_bottom();
    term.advance(b"a\r\nb\r\nc");
    term.scroll_viewport(10);
    assert_eq!(lines(&term), ["a", "b"]);
}
