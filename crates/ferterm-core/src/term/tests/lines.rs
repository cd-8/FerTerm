use std::ops::Range;

use super::*;

/// A 10x2 terminal that has printed `one` to `five` on separate lines, so
/// that three of them have scrolled off.
fn five_lines() -> Terminal {
    fed(10, 2, "one\r\ntwo\r\nthree\r\nfour\r\nfive")
}

/// The text of the lines with the given numbers.
fn texts(term: &Terminal, lines: Range<u64>) -> Vec<String> {
    lines.map(|line| text_in(&term.line(line))).collect()
}

/// True when the viewport ends where the lines held do.
fn on_live_screen(term: &Terminal) -> bool {
    term.viewport_top() + u64::from(term.size().rows) == term.lines().end
}

#[test]
fn a_new_terminal_holds_its_rows_numbered_from_zero() {
    let term = term(10, 3);
    assert_eq!(term.lines(), 0..3);
    assert_eq!(term.viewport_top(), 0);
    assert_rows_are_lines(&term);
}

#[test]
fn lines_are_numbered_from_the_oldest_in_scrollback_to_the_bottom_of_the_screen() {
    let term = five_lines();
    assert_eq!(term.lines(), 0..5);
    assert_eq!(texts(&term, 0..5), ["one", "two", "three", "four", "five"]);
}

#[test]
fn a_line_keeps_its_number_while_output_arrives() {
    let mut term = five_lines();
    term.advance(b"\r\nsix\r\nseven");
    assert_eq!(term.lines(), 0..7);
    assert_eq!(
        texts(&term, 0..7),
        ["one", "two", "three", "four", "five", "six", "seven"]
    );
}

#[test]
fn the_viewport_shows_the_lines_from_its_top_on() {
    let mut term = five_lines();
    assert_eq!(term.viewport_top(), 3);
    assert!(on_live_screen(&term));
    assert_rows_are_lines(&term);

    for (scroll, top) in [(1, 2), (2, 0), (1000, 0), (-1, 1), (-1000, 3)] {
        term.scroll_viewport(scroll);
        assert_eq!(term.viewport_top(), top, "after scrolling by {scroll}");
        assert_eq!(on_live_screen(&term), top == 3);
        assert_rows_are_lines(&term);
    }

    term.scroll_viewport(2);
    term.scroll_to_bottom();
    assert_eq!(term.viewport_top(), 3);
}

#[test]
fn a_scrolled_back_viewport_keeps_its_top_line_while_output_arrives() {
    let mut term = five_lines();
    term.scroll_viewport(2);
    assert_eq!(term.viewport_top(), 1);

    term.advance(b"\r\nsix\r\nseven");
    assert_eq!(term.viewport_top(), 1);
    assert_eq!(term.lines(), 0..7);
    assert_rows_are_lines(&term);

    term.scroll_to_bottom();
    assert_eq!(term.viewport_top(), 5);
    assert!(on_live_screen(&term));
    assert_rows_are_lines(&term);
}

#[test]
fn lines_leave_from_the_front_when_scrollback_is_full() {
    let mut term = Terminal::with_scrollback(Size::new(10, 2), 2);
    term.advance(b"one\r\ntwo\r\nthree\r\nfour");
    assert_eq!(term.lines(), 0..4);

    // `one` has to make room.
    term.advance(b"\r\nfive");
    assert_eq!(term.lines(), 1..5);
    assert_eq!(texts(&term, 0..5), ["", "two", "three", "four", "five"]);

    term.advance(b"\r\nsix\r\nseven");
    assert_eq!(term.lines(), 3..7);
    assert_eq!(texts(&term, 3..7), ["four", "five", "six", "seven"]);
    assert!(on_live_screen(&term));
    assert_rows_are_lines(&term);
}

#[test]
fn a_viewport_on_the_oldest_line_moves_on_when_that_line_leaves() {
    let mut term = Terminal::with_scrollback(Size::new(10, 2), 2);
    term.advance(b"one\r\ntwo\r\nthree\r\nfour");
    term.scroll_viewport(1000);
    assert_eq!(term.viewport_top(), 0);

    term.advance(b"\r\nfive");
    assert_eq!(term.viewport_top(), 1);
    assert_eq!(term.lines().start, 1);
    assert_rows_are_lines(&term);
}

#[test]
fn a_viewport_further_down_stays_while_older_lines_leave() {
    let mut term = Terminal::with_scrollback(Size::new(10, 2), 2);
    term.advance(b"one\r\ntwo\r\nthree\r\nfour");
    term.scroll_viewport(1);
    assert_eq!(term.viewport_top(), 1);

    term.advance(b"\r\nfive");
    assert_eq!(term.viewport_top(), 1);
    assert_eq!(lines(&term), ["two", "three"]);
    assert_rows_are_lines(&term);
}

#[test]
fn without_scrollback_only_the_screen_is_held() {
    let mut term = Terminal::with_scrollback(Size::new(10, 2), 0);
    term.advance(b"one\r\ntwo\r\nthree\r\nfour\r\nfive");
    assert_eq!(term.lines(), 3..5);
    assert_eq!(term.viewport_top(), 3);
    assert_eq!(texts(&term, 2..5), ["", "four", "five"]);
    assert_rows_are_lines(&term);
}

#[test]
fn clearing_scrollback_makes_its_lines_leave() {
    let mut term = five_lines();
    term.scroll_viewport(2);
    term.advance(b"\x1b[3J");
    assert_eq!(term.lines(), 3..5);
    assert_eq!(term.viewport_top(), 3);
    assert_eq!(texts(&term, 2..5), ["", "four", "five"]);
    assert_rows_are_lines(&term);

    // The numbers go on from where they were.
    term.advance(b"\r\nsix");
    assert_eq!(term.lines(), 3..6);
    assert_eq!(texts(&term, 3..6), ["four", "five", "six"]);
}

#[test]
fn scrolling_part_of_the_screen_numbers_nothing_anew() {
    let term = fed(10, 3, "one\r\ntwo\r\nthree\x1b[1;2r\x1b[2;1H\n\n");
    assert_eq!(term.lines(), 0..3);
    assert_eq!(texts(&term, 0..3), ["", "", "three"]);
}

#[test]
fn a_line_knows_whether_it_wrapped() {
    let mut term = Terminal::with_scrollback(Size::new(3, 2), 1);
    term.advance(b"abcdefghi");
    assert_eq!(term.lines(), 0..3);
    assert_eq!(texts(&term, 0..3), ["abc", "def", "ghi"]);
    assert!(term.line_wrapped(0));
    assert!(term.line_wrapped(1));
    assert!(!term.line_wrapped(2));

    // `abc` leaves, and with it what was known about it.
    term.advance(b"j");
    assert_eq!(term.lines(), 1..4);
    assert!(!term.line_wrapped(0));
    assert!(term.line_wrapped(2));
}

#[test]
fn a_line_that_is_not_held_reads_as_blank() {
    let mut term = Terminal::with_scrollback(Size::new(3, 2), 0);
    term.advance(b"abcdefghi");
    assert_eq!(term.lines(), 1..3);
    for line in [0, 3, 4, u64::MAX] {
        assert_eq!(*term.line(line), [Cell::default(); 3], "line {line}");
        assert!(!term.line_wrapped(line), "line {line}");
    }
}

#[test]
fn lines_keep_their_numbers_when_the_screen_changes_height() {
    let mut term = fed(10, 4, "one\r\ntwo\r\nthree\r\nfour");
    assert_eq!((term.lines(), term.viewport_top()), (0..4, 0));

    // The top two rows move into scrollback to keep the cursor's row.
    term.resize(Size::new(10, 2));
    assert_eq!((term.lines(), term.viewport_top()), (0..4, 2));
    assert_eq!(texts(&term, 0..4), ["one", "two", "three", "four"]);
    assert_rows_are_lines(&term);

    // One of them comes back.
    term.resize(Size::new(10, 3));
    assert_eq!((term.lines(), term.viewport_top()), (0..4, 1));
    assert_rows_are_lines(&term);

    // Once scrollback is used up, new rows are new lines.
    term.resize(Size::new(10, 6));
    assert_eq!((term.lines(), term.viewport_top()), (0..6, 0));
    assert_eq!(texts(&term, 0..6), ["one", "two", "three", "four", "", ""]);
    assert!(on_live_screen(&term));
    assert_rows_are_lines(&term);
}

#[test]
fn rows_removed_below_the_cursor_leave_from_the_end() {
    let mut term = fed(10, 4, "one\r\ntwo");
    term.resize(Size::new(10, 2));
    assert_eq!(term.lines(), 0..2);
    assert_eq!(texts(&term, 0..4), ["one", "two", "", ""]);
    assert_rows_are_lines(&term);

    // The next row to be added takes the first of their numbers.
    term.advance(b"\r\nthree");
    assert_eq!(term.lines(), 0..3);
    assert_eq!(texts(&term, 0..3), ["one", "two", "three"]);
}

#[test]
fn every_line_follows_the_width_of_the_grid() {
    let mut term = five_lines();
    term.resize(Size::new(4, 2));
    for line in 0..7 {
        assert_eq!(term.line(line).len(), 4, "line {line}");
    }
    assert_eq!(texts(&term, 0..5), ["one", "two", "thre", "four", "five"]);
    assert_rows_are_lines(&term);
}

#[test]
fn a_scrolled_back_viewport_keeps_its_top_line_through_a_resize() {
    let mut term = fed(10, 2, "one\r\ntwo\r\nthree\r\nfour\r\nfive\r\nsix");
    term.scroll_viewport(2);
    assert_eq!(term.viewport_top(), 2);

    term.resize(Size::new(10, 1));
    assert_eq!(term.viewport_top(), 2);
    assert_rows_are_lines(&term);

    term.resize(Size::new(10, 2));
    assert_eq!(term.viewport_top(), 2);
    assert_eq!(term.lines(), 0..6);
    assert_rows_are_lines(&term);
}

#[test]
fn the_alternate_screen_is_numbered_after_every_line_held_before() {
    let mut term = five_lines();
    term.scroll_viewport(1);
    term.advance(b"\x1b[?1049h\x1b[Halt");
    assert_eq!(term.lines(), 5..7);
    assert_eq!(term.viewport_top(), 5);
    // The main screen and its scrollback are out of reach.
    assert_eq!(texts(&term, 0..7), ["", "", "", "", "", "alt", ""]);
    assert_rows_are_lines(&term);
}

#[test]
fn the_rows_of_the_alternate_screen_keep_their_numbers_as_it_scrolls() {
    let mut term = five_lines();
    term.advance(b"\x1b[?1049h\x1b[Ha\r\nb\r\nc\r\nd");
    assert_eq!(term.lines(), 5..7);
    assert_eq!(texts(&term, 5..7), ["c", "d"]);
    assert_rows_are_lines(&term);
}

#[test]
fn the_main_screen_comes_back_numbered_anew() {
    let mut term = five_lines();
    term.advance(b"\x1b[?1049h\x1b[Halt\x1b[?1049l");
    assert_eq!(term.lines(), 7..12);
    assert_eq!(term.viewport_top(), 10);
    assert_eq!(texts(&term, 7..12), ["one", "two", "three", "four", "five"]);
    // No number from before either switch means anything now.
    assert_eq!(texts(&term, 0..7), [""; 7]);
    assert_rows_are_lines(&term);

    // The plain switch counts in the same way.
    term.advance(b"\x1b[?47h");
    assert_eq!(term.lines(), 12..14);
    term.advance(b"\x1b[?47l");
    assert_eq!(term.lines(), 14..19);
}

#[test]
fn switching_to_the_screen_already_in_use_renumbers_nothing() {
    let mut term = five_lines();
    term.advance(b"\x1b[?1049l\x1b[?1047l\x1b[?47l");
    assert_eq!(term.lines(), 0..5);

    term.advance(b"\x1b[?1049h\x1b[?1049h\x1b[?47h");
    assert_eq!(term.lines(), 5..7);
}

#[test]
fn rows_leaving_the_top_of_the_alternate_screen_leave_for_good() {
    // The cursor is on the last row, so removing a row takes the top one.
    let mut term = fed(10, 3, "\x1b[?1049h\x1b[Ha\r\nb\r\nc");
    assert_eq!(term.lines(), 3..6);

    term.resize(Size::new(10, 2));
    assert_eq!(term.lines(), 4..6);
    assert_eq!(texts(&term, 3..6), ["", "b", "c"]);

    term.resize(Size::new(10, 4));
    assert_eq!(term.lines(), 4..8);
    assert_eq!(texts(&term, 4..8), ["b", "c", "", ""]);
    assert_rows_are_lines(&term);
}

#[test]
fn a_main_screen_resized_while_out_of_use_is_numbered_when_it_comes_back() {
    let mut term = fed(10, 4, "one\r\ntwo\r\nthree\r\nfour\x1b[?1049h\x1b[H");
    assert_eq!(term.lines(), 4..8);

    term.resize(Size::new(10, 2));
    assert_eq!(term.lines(), 4..6);
    assert_rows_are_lines(&term);

    term.advance(b"\x1b[?1049l");
    assert_eq!((term.lines(), term.viewport_top()), (6..10, 8));
    assert_eq!(texts(&term, 6..10), ["one", "two", "three", "four"]);
    assert_rows_are_lines(&term);
}

#[test]
fn clearing_scrollback_from_the_alternate_screen_changes_no_number_there() {
    let mut term = five_lines();
    term.advance(b"\x1b[?1049h\x1b[3J");
    assert_eq!(term.lines(), 5..7);

    term.advance(b"\x1b[?1049l");
    assert_eq!(term.lines(), 7..9);
    assert_eq!(texts(&term, 7..9), ["four", "five"]);
}

#[test]
fn a_full_reset_numbers_the_blank_screen_after_the_lines_it_removed() {
    let mut term = five_lines();
    term.advance(b"\x1bc");
    assert_eq!(term.lines(), 5..7);
    assert_eq!(term.viewport_top(), 5);
    assert_eq!(texts(&term, 0..7), [""; 7]);
    assert_rows_are_lines(&term);

    // From the alternate screen too.
    term.advance(b"\x1b[?1049h\x1bc");
    assert_eq!(term.lines(), 9..11);
    term.advance(b"a\r\nb\r\nc");
    assert_eq!(term.lines(), 9..12);
    assert_eq!(texts(&term, 9..12), ["a", "b", "c"]);
}
