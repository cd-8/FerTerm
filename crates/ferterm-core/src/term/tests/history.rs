use super::*;

/// A 10x2 terminal that has printed `one` to `five` on separate lines, so
/// that three of them have scrolled off.
fn five_lines() -> Terminal {
    fed(10, 2, "one\r\ntwo\r\nthree\r\nfour\r\nfive")
}

#[test]
fn lines_that_scroll_off_the_top_can_be_scrolled_back_to() {
    let mut term = five_lines();
    assert_eq!(lines(&term), ["four", "five"]);

    term.scroll_viewport(1);
    assert_eq!(lines(&term), ["three", "four"]);
    term.scroll_viewport(2);
    assert_eq!(lines(&term), ["one", "two"]);
    term.scroll_viewport(-1);
    assert_eq!(lines(&term), ["two", "three"]);
}

#[test]
fn the_viewport_stops_at_both_ends() {
    let mut term = five_lines();
    term.scroll_viewport(1000);
    assert_eq!(lines(&term), ["one", "two"]);
    term.scroll_viewport(i32::MAX);
    assert_eq!(lines(&term), ["one", "two"]);
    term.scroll_viewport(-1000);
    assert_eq!(lines(&term), ["four", "five"]);
    term.scroll_viewport(i32::MIN);
    assert_eq!(lines(&term), ["four", "five"]);
}

#[test]
fn scroll_to_bottom_returns_to_the_live_screen() {
    let mut term = five_lines();
    term.scroll_viewport(3);
    term.scroll_to_bottom();
    assert_eq!(lines(&term), ["four", "five"]);
}

#[test]
fn the_cursor_moves_with_the_live_screen_and_hides_when_off_view() {
    let mut term = five_lines();
    assert_eq!(at(&term), (4, 1));
    assert!(term.cursor().visible);

    term.scroll_viewport(1);
    assert!(!term.cursor().visible);
    assert!(term.cursor().row < 2);

    term.advance(b"\x1b[1;2H");
    assert_eq!(at(&term), (1, 1));
    assert!(term.cursor().visible);

    term.scroll_viewport(1);
    assert!(!term.cursor().visible);
}

#[test]
fn a_scrolled_back_viewport_stays_put_while_output_arrives() {
    let mut term = five_lines();
    term.scroll_viewport(2);
    assert_eq!(lines(&term), ["two", "three"]);

    term.advance(b"\r\nsix\r\nseven");
    assert_eq!(lines(&term), ["two", "three"]);

    term.scroll_to_bottom();
    assert_eq!(lines(&term), ["six", "seven"]);
}

#[test]
fn only_the_newest_lines_are_kept() {
    let mut term = Terminal::with_scrollback(Size::new(10, 2), 2);
    term.advance(b"one\r\ntwo\r\nthree\r\nfour\r\nfive");
    term.scroll_viewport(1000);
    assert_eq!(lines(&term), ["two", "three"]);
}

#[test]
fn a_viewport_at_the_oldest_line_follows_it_out() {
    let mut term = Terminal::with_scrollback(Size::new(10, 2), 2);
    term.advance(b"one\r\ntwo\r\nthree\r\nfour");
    term.scroll_viewport(1000);
    assert_eq!(lines(&term), ["one", "two"]);
    term.advance(b"\r\nfive");
    assert_eq!(lines(&term), ["two", "three"]);
}

#[test]
fn with_no_scrollback_nothing_is_kept() {
    let mut term = Terminal::with_scrollback(Size::new(10, 2), 0);
    term.advance(b"one\r\ntwo\r\nthree\r\nfour\r\nfive");
    term.scroll_viewport(1000);
    assert_eq!(lines(&term), ["four", "five"]);
}

#[test]
fn the_default_limit_is_ten_thousand_lines() {
    let mut term = term(10, 1);
    for line in 0..10_050 {
        term.advance(format!("{line}\r\n").as_bytes());
    }
    term.scroll_viewport(i32::MAX);
    // 10,050 lines scrolled off; the newest 10,000 of them remain.
    assert_eq!(line(&term, 0), "50");
}

#[test]
fn scrolling_the_whole_screen_by_request_also_keeps_the_lines() {
    let mut term = fed(10, 2, "one\r\ntwo\x1b[S");
    term.scroll_viewport(1);
    assert_eq!(lines(&term), ["one", "two"]);
}

#[test]
fn a_smaller_scroll_region_keeps_nothing() {
    let mut term = fed(10, 3, "one\r\ntwo\r\nthree\x1b[1;2r\x1b[2;1H\n\n\x1b[2S");
    assert_eq!(lines(&term), ["", "", "three"]);
    term.scroll_viewport(1000);
    assert_eq!(lines(&term), ["", "", "three"]);
}

#[test]
fn deleted_lines_are_not_kept() {
    let mut term = fed(10, 2, "one\r\ntwo\x1b[H\x1b[M");
    assert_eq!(lines(&term), ["two", ""]);
    term.scroll_viewport(1000);
    assert_eq!(lines(&term), ["two", ""]);
}

#[test]
fn erase_scrollback_forgets_history_and_leaves_the_screen() {
    let mut term = five_lines();
    term.scroll_viewport(2);
    term.advance(b"\x1b[3J");
    assert_eq!(lines(&term), ["four", "five"]);
    assert_eq!(at(&term), (4, 1));
    term.scroll_viewport(1000);
    assert_eq!(lines(&term), ["four", "five"]);
}

#[test]
fn erasing_the_screen_does_not_touch_scrollback() {
    let mut term = five_lines();
    term.advance(b"\x1b[2J");
    term.scroll_viewport(1);
    assert_eq!(lines(&term), ["three", ""]);
}

#[test]
fn wrapped_lines_keep_their_mark_in_scrollback() {
    let mut term = fed(3, 2, "abcdef\r\nx\r\ny");
    term.scroll_viewport(1000);
    assert_eq!(lines(&term), ["abc", "def"]);
    assert!(term.row_wrapped(0));
    assert!(!term.row_wrapped(1));
    // Rows that are not on show are not wrapped.
    assert!(!term.row_wrapped(2));
}

#[test]
fn lines_keep_their_style_in_scrollback() {
    let mut term = fed(10, 1, "\x1b[1;31mred\x1b[m\r\nplain");
    term.scroll_viewport(1);
    let cell = term.row(0)[0];
    assert_eq!(
        (cell.ch, cell.fg, cell.attrs),
        ('r', crate::Color::Indexed(1), Attrs::BOLD)
    );
}
