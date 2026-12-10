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

#[test]
fn the_cursor_blinks_unless_asked_not_to() {
    let blinking = |input: &str| fed(5, 1, input).cursor().blinking;
    assert!(blinking(""));
    assert!(blinking("\x1b[0 q"));
    assert!(blinking("\x1b[ q"));
    assert!(blinking("\x1b[1 q"));
    assert!(!blinking("\x1b[2 q"));
    assert!(blinking("\x1b[3 q"));
    assert!(!blinking("\x1b[4 q"));
    assert!(blinking("\x1b[5 q"));
    assert!(!blinking("\x1b[6 q"));
}

#[test]
fn the_blinking_asked_for_last_is_the_one_kept() {
    let blinking = |input: &str| fed(5, 1, input).cursor().blinking;
    assert!(blinking("\x1b[2 q\x1b[1 q"));
    assert!(!blinking("\x1b[1 q\x1b[6 q"));
    assert!(blinking("\x1b[6 q\x1b[0 q"));
    // A request that is not understood changes nothing, and neither does one
    // that is not of this kind.
    assert!(!blinking("\x1b[2 q\x1b[9 q"));
    assert!(!blinking("\x1b[2 q\x1b[1q"));
}

#[test]
fn blinking_does_not_change_what_the_shape_is() {
    let style = |input: &str| {
        let cursor = fed(5, 1, input).cursor();
        (cursor.shape, cursor.blinking)
    };
    assert_eq!(style("\x1b[1 q"), (CursorShape::Block, true));
    assert_eq!(style("\x1b[2 q"), (CursorShape::Block, false));
    assert_eq!(style("\x1b[3 q"), (CursorShape::Underline, true));
    assert_eq!(style("\x1b[4 q"), (CursorShape::Underline, false));
    assert_eq!(style("\x1b[5 q"), (CursorShape::Bar, true));
    assert_eq!(style("\x1b[6 q"), (CursorShape::Bar, false));
}

#[test]
fn a_full_reset_makes_the_cursor_blink_again() {
    let cursor = fed(5, 1, "\x1b[6 q\x1bc").cursor();
    assert_eq!((cursor.shape, cursor.blinking), (CursorShape::Block, true));
}

#[test]
fn a_change_of_blinking_alone_has_the_cursor_drawn_again() {
    let mut term = fed(5, 3, "\x1b[2;3H");
    term.take_damage();
    term.advance(b"\x1b[2 q");
    assert_eq!(term.take_damage().rows().collect::<Vec<_>>(), [1]);
    term.advance(b"\x1b[2 q");
    assert!(term.take_damage().is_empty());
}

#[test]
fn focus_is_reported_only_to_a_child_that_asked() {
    let mut term = term(5, 2);
    assert_eq!(term.encode_focus(true), b"");
    assert_eq!(term.encode_focus(false), b"");

    term.advance(b"\x1b[?1004h");
    assert_eq!(term.encode_focus(true), b"\x1b[I");
    assert_eq!(term.encode_focus(false), b"\x1b[O");

    term.advance(b"\x1b[?1004l");
    assert_eq!(term.encode_focus(true), b"");
    assert_eq!(term.encode_focus(false), b"");
}

#[test]
fn a_full_reset_stops_the_reporting_of_focus() {
    let mut term = fed(5, 2, "\x1b[?1004h");
    term.advance(b"\x1bc");
    assert_eq!(term.encode_focus(true), b"");
}

#[test]
fn asking_for_focus_prints_nothing_and_is_not_answered() {
    let mut term = fed(5, 2, "a\x1b[?1004h");
    assert_eq!(lines(&term), ["a", ""]);
    assert_eq!(term.take_replies(), b"");
}

#[test]
fn the_alternate_screen_can_be_told_from_the_main_one() {
    let mut term = term(5, 2);
    assert!(!term.is_alternate_screen());
    for (on, off) in [
        ("47", "47"),
        ("1047", "1047"),
        ("1049", "1049"),
        ("47", "1049"),
    ] {
        term.advance(format!("\x1b[?{on}h").as_bytes());
        assert!(term.is_alternate_screen(), "{on}");
        term.advance(format!("\x1b[?{off}l").as_bytes());
        assert!(!term.is_alternate_screen(), "{off}");
    }
}

#[test]
fn a_full_reset_leaves_the_alternate_screen_for_the_main_one() {
    let mut term = fed(5, 2, "\x1b[?1049h");
    term.advance(b"\x1bc");
    assert!(!term.is_alternate_screen());
}

#[test]
fn the_wheel_stands_in_for_the_arrows_unless_the_program_says_not() {
    let mut term = term(5, 2);
    assert!(term.alternate_scroll());
    term.advance(b"\x1b[?1007l");
    assert!(!term.alternate_scroll());
    term.advance(b"\x1b[?1007h");
    assert!(term.alternate_scroll());

    // It is a mode of its own, which neither the screen nor the mouse touch.
    term.advance(b"\x1b[?1007l\x1b[?1049h\x1b[?1000h\x1b[?1000l\x1b[?1049l");
    assert!(!term.alternate_scroll());
}

#[test]
fn a_full_reset_gives_the_wheel_back_to_the_arrows() {
    let mut term = fed(5, 2, "\x1b[?1007l");
    term.advance(b"\x1bc");
    assert!(term.alternate_scroll());
}
