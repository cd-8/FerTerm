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

#[test]
fn a_line_is_in_scrollback_cell_for_cell_what_it_was_on_the_screen() {
    // Colours of every form in either place, every attribute, characters
    // of both widths and of one byte and of more, and blank cells that
    // show because they have a background.
    let line = concat!(
        "plain \x1b[31mred\x1b[m \x1b[38;5;200mpalette\x1b[m ",
        "\x1b[38;2;1;2;3;48;2;4;5;6mdirect\x1b[m \x1b[97;100mboth\x1b[m ",
        "\x1b[1mb\x1b[22;2md\x1b[22;3mi\x1b[23;4mu\x1b[24;7mr\x1b[27;8mh\x1b[28;9ms\x1b[m ",
        "世界 é│ \x1b[1;4;45m世\x1b[m  \x1b[44m  \x1b[K\x1b[m",
    );
    let mut term = fed(80, 2, line);
    let on_screen = term.row(0).to_vec();
    let wide = Attrs::BOLD | Attrs::UNDERLINE | Attrs::WIDE;
    assert_eq!((on_screen[46].ch, on_screen[46].attrs), ('世', wide));
    assert_eq!(on_screen[79].bg, crate::Color::Indexed(4));

    term.advance(b"\r\n\r\n");
    assert_eq!((term.lines(), term.viewport_top()), (0..3, 1));
    assert_eq!(*term.line(0), on_screen);
    term.scroll_viewport(1);
    assert_eq!(term.row(0), on_screen);
}

/// The text of every line held.
fn all_text(term: &Terminal) -> String {
    term.text(Span {
        start: Point::new(0, 0),
        end: Point::new(u64::MAX, u16::MAX),
    })
}

#[test]
fn a_double_width_character_at_the_end_of_a_row_is_whole_in_scrollback() {
    // `ab世` fills the row, and the line goes on with `界c`.
    let term = fed(4, 1, "ab世界c");
    assert_eq!(term.lines(), 0..2);
    let cells = term.line(0);
    assert_eq!(text_in(&cells), "ab世");
    assert!(cells[2].attrs.contains(Attrs::WIDE));
    assert!(cells[3].attrs.contains(Attrs::WIDE_SPACER));
    assert!(term.line_wrapped(0));

    assert_eq!(all_text(&term), "ab世界c");
    let found = Span {
        start: Point::new(0, 2),
        end: Point::new(1, 1),
    };
    assert_eq!(term.find("世界", 0..2), [found]);
}

#[test]
fn the_cell_left_blank_before_a_character_too_wide_for_it_is_kept() {
    // `世` does not fit in the one column left, which stays blank. That
    // blank is part of the line, since the line goes on.
    let term = fed(5, 1, "abcd世e");
    assert_eq!(term.lines(), 0..2);
    assert_eq!(term.line(0)[4], Cell::default());
    assert!(term.line_wrapped(0));
    assert_eq!(all_text(&term), "abcd 世e");
    let found = Span {
        start: Point::new(0, 3),
        end: Point::new(1, 1),
    };
    assert_eq!(term.find("d 世", 0..1), [found]);
}

#[test]
fn a_long_scrollback_gives_back_every_line() {
    let mut term = Terminal::with_scrollback(Size::new(12, 2), 1000);
    for line in 0..3000 {
        term.advance(format!("line {line}\r\n").as_bytes());
    }
    // The newest thousand lines that scrolled off, and the two rows.
    assert_eq!(term.lines(), 1999..3001);
    for line in 1999..3000 {
        assert_eq!(text_in(&term.line(line)), format!("line {line}"));
    }

    term.scroll_viewport(i32::MAX);
    assert_eq!(lines(&term), ["line 1999", "line 2000"]);
    term.scroll_viewport(-500);
    assert_eq!(lines(&term), ["line 2499", "line 2500"]);
    assert_eq!(term.find("line 2499", term.lines()).len(), 1);
}

#[test]
fn scrollback_fills_again_after_it_was_erased() {
    let mut term = term(12, 2);
    for line in 0..700 {
        term.advance(format!("old {line}\r\n").as_bytes());
    }
    term.advance(b"\x1b[3J");
    assert_eq!(term.lines(), 699..701);

    for line in 0..700 {
        term.advance(format!("new {line}\r\n").as_bytes());
    }
    assert_eq!(term.lines(), 699..1401);
    assert_eq!(text_in(&term.line(699)), "old 699");
    for line in 0..700 {
        assert_eq!(text_in(&term.line(700 + line)), format!("new {line}"));
    }
}

#[test]
fn narrowing_cuts_a_double_width_character_in_scrollback_as_on_the_screen() {
    let mut term = fed(6, 1, "ab世界\r\nx");
    term.resize(Size::new(3, 1));
    let cells = term.line(0);
    assert_eq!(text_in(&cells), "ab");
    assert_eq!(cells[2], Cell::default());

    // What was cut off does not come back.
    term.resize(Size::new(6, 1));
    assert_eq!(text_in(&term.line(0)), "ab");
    assert_eq!(term.line(0)[2..], [Cell::default(); 4]);
}

#[test]
fn the_scrollback_can_be_cleared_from_outside() {
    let mut term = five_lines();
    term.scroll_viewport(2);
    term.clear_scrollback();
    assert_eq!(lines(&term), ["four", "five"]);
    assert_eq!(at(&term), (4, 1));
    assert_eq!(term.lines(), 3..5);
    assert_eq!(term.viewport_top(), 3);
    assert_rows_are_lines(&term);
    term.scroll_viewport(1000);
    assert_eq!(lines(&term), ["four", "five"]);

    // Output goes on as it did, with the numbers going on from where they were.
    term.advance(b"\r\nsix");
    assert_eq!(term.lines(), 3..6);
    assert_eq!(lines(&term), ["five", "six"]);
}

#[test]
fn clearing_the_scrollback_of_a_screen_that_has_none_changes_nothing() {
    let mut term = fed(10, 2, "one\r\ntwo");
    term.clear_scrollback();
    assert_eq!(lines(&term), ["one", "two"]);
    assert_eq!(term.lines(), 0..2);
}

#[test]
fn clearing_the_scrollback_has_the_whole_viewport_drawn_again() {
    let damaged = |term: &mut Terminal| term.take_damage().rows().collect::<Vec<_>>();

    // Also when the viewport was on the live screen, which shows the same.
    let mut term = five_lines();
    term.take_damage();
    term.clear_scrollback();
    assert_eq!(damaged(&mut term), [0, 1]);
    assert!(term.take_damage().is_empty());

    let mut term = five_lines();
    term.scroll_viewport(3);
    term.take_damage();
    term.clear_scrollback();
    assert_eq!(damaged(&mut term), [0, 1]);
}

#[test]
fn the_scrollback_can_be_cleared_while_a_full_screen_program_runs() {
    let mut term = five_lines();
    term.advance(b"\x1b[?1049h\x1b[Hmenu");
    term.clear_scrollback();
    assert_eq!(lines(&term), ["menu", ""]);

    term.advance(b"\x1b[?1049l");
    assert_eq!(lines(&term), ["four", "five"]);
    term.scroll_viewport(1000);
    assert_eq!(lines(&term), ["four", "five"]);
}
