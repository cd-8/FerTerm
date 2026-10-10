use super::*;
use crate::{Cell, Color};

#[test]
fn the_alternate_screen_starts_blank_and_leaves_the_main_one_untouched() {
    let mut term = fed(10, 3, "main\r\nscreen");
    term.advance(b"\x1b[?1049h");
    assert_eq!(lines(&term), ["", "", ""]);

    term.advance(b"\x1b[Halt");
    assert_eq!(lines(&term), ["alt", "", ""]);

    term.advance(b"\x1b[?1049l");
    assert_eq!(lines(&term), ["main", "screen", ""]);
}

#[test]
fn the_cursor_and_style_come_back_with_the_main_screen() {
    let mut term = fed(10, 3, "main\r\nscr\x1b[31m");
    assert_eq!(at(&term), (3, 1));
    term.advance(b"\x1b[?1049h");
    // Entering does not move the cursor.
    assert_eq!(at(&term), (3, 1));

    term.advance(b"\x1b[H\x1b[1;42malt\x1b[?1049l");
    assert_eq!(at(&term), (3, 1));
    term.advance(b"X");
    let cell = term.row(1)[3];
    assert_eq!(
        (cell.fg, cell.bg, cell.attrs),
        (Color::Indexed(1), Color::Default, Attrs::empty())
    );
}

#[test]
fn entering_again_finds_the_alternate_screen_erased() {
    let mut term = term(10, 2);
    term.advance(b"\x1b[?1049hold\x1b[?1049l\x1b[?1049h");
    assert_eq!(lines(&term), ["", ""]);
}

#[test]
fn the_plain_switch_keeps_the_alternate_screen_and_the_cursor() {
    let mut term = fed(10, 2, "main");
    term.advance(b"\x1b[?47h");
    assert_eq!(lines(&term), ["", ""]);
    term.advance(b"\x1b[Halt");
    term.advance(b"\x1b[?47l");
    assert_eq!(lines(&term), ["main", ""]);
    // The cursor is where the alternate screen left it.
    assert_eq!(at(&term), (3, 0));

    term.advance(b"\x1b[?47h");
    assert_eq!(lines(&term), ["alt", ""]);
}

#[test]
fn the_erasing_switch_erases_the_alternate_screen_on_the_way_out() {
    let mut term = fed(10, 2, "main");
    term.advance(b"\x1b[?1047h\x1b[Halt");
    assert_eq!(lines(&term), ["alt", ""]);
    term.advance(b"\x1b[?1047l");
    assert_eq!(lines(&term), ["main", ""]);
    term.advance(b"\x1b[?1047h");
    assert_eq!(lines(&term), ["", ""]);
}

#[test]
fn switching_to_the_screen_already_in_use_does_nothing() {
    let mut term = fed(10, 2, "\x1b[2;3Hmain\x1b[H");
    term.advance(b"\x1b[?1049l\x1b[?1047l\x1b[?47l");
    assert_eq!(lines(&term), ["", "  main"]);
    assert_eq!(at(&term), (0, 0));

    term.advance(b"\x1b[?1049halt\x1b[?1049h\x1b[?47h");
    assert_eq!(lines(&term), ["alt", ""]);
    assert_eq!(at(&term), (3, 0));
}

#[test]
fn each_screen_has_its_own_saved_cursor() {
    let mut term = term(10, 4);
    term.advance(b"\x1b[2;2H\x1b7\x1b[?47h\x1b[4;4H\x1b7\x1b[H\x1b8");
    assert_eq!(at(&term), (3, 3));
    term.advance(b"\x1b[?47l\x1b8");
    assert_eq!(at(&term), (1, 1));
}

#[test]
fn nothing_scrolls_from_the_alternate_screen_into_scrollback() {
    let mut term = fed(10, 2, "one\r\ntwo\r\nthree");
    term.advance(b"\x1b[?1049h\x1b[Ha\r\nb\r\nc\r\nd");
    assert_eq!(lines(&term), ["c", "d"]);
    // Scrollback cannot be looked at from here either.
    term.scroll_viewport(1);
    assert_eq!(lines(&term), ["c", "d"]);

    term.advance(b"\x1b[?1049l");
    term.scroll_viewport(10);
    assert_eq!(lines(&term), ["one", "two"]);
}

#[test]
fn entering_the_alternate_screen_returns_the_viewport_to_the_live_screen() {
    let mut term = fed(10, 2, "one\r\ntwo\r\nthree");
    term.scroll_viewport(1);
    assert_eq!(lines(&term), ["one", "two"]);
    term.advance(b"\x1b[?1049h");
    assert_eq!(lines(&term), ["", ""]);
    assert!(term.cursor().visible);
    term.advance(b"\x1b[?1049l");
    assert_eq!(lines(&term), ["two", "three"]);
}

#[test]
fn the_alternate_screen_is_erased_with_the_current_background() {
    let term = fed(3, 1, "\x1b[44m\x1b[?1049h");
    assert_eq!(
        term.row(0)[0],
        Cell {
            bg: Color::Indexed(4),
            ..Cell::default()
        }
    );
}
