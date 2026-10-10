use super::*;

/// The text from one cell to another, each given as its line and column.
fn text(term: &Terminal, start: (u64, u16), end: (u64, u16)) -> String {
    term.text(Span {
        start: Point::new(start.0, start.1),
        end: Point::new(end.0, end.1),
    })
}

/// The text of every line held.
fn all(term: &Terminal) -> String {
    text(term, (0, 0), (u64::MAX, u16::MAX))
}

#[test]
fn a_span_includes_the_cells_at_both_its_ends() {
    let term = fed(10, 2, "hello");
    assert_eq!(text(&term, (0, 1), (0, 3)), "ell");
    assert_eq!(text(&term, (0, 0), (0, 0)), "h");
    assert_eq!(text(&term, (0, 4), (0, 4)), "o");
}

#[test]
fn lines_are_joined_with_line_breaks() {
    let term = fed(10, 3, "one\r\ntwo\r\nthree");
    assert_eq!(text(&term, (0, 1), (2, 2)), "ne\ntwo\nthr");
    assert_eq!(text(&term, (0, 0), (1, 0)), "one\nt");
}

#[test]
fn a_line_that_wrapped_is_joined_to_the_next_with_nothing() {
    let term = fed(5, 4, "abcdefghijkl\r\nxy");
    assert_eq!(lines(&term), ["abcde", "fghij", "kl", "xy"]);
    assert_eq!(all(&term), "abcdefghijkl\nxy");
    assert_eq!(text(&term, (0, 3), (1, 1)), "defg");
}

#[test]
fn padding_after_the_last_character_of_a_line_is_left_out() {
    let term = fed(10, 3, "ab  cd\r\n\r\n  x");
    assert_eq!(text(&term, (0, 0), (0, 9)), "ab  cd");
    assert_eq!(all(&term), "ab  cd\n\n  x");
    // A span that starts in the padding still ends its line.
    assert_eq!(text(&term, (0, 8), (2, 2)), "\n\n  x");
    // And one that lies wholly in it is empty.
    assert_eq!(text(&term, (0, 6), (0, 9)), "");
    assert_eq!(text(&term, (1, 0), (1, 9)), "");
}

#[test]
fn padding_is_padding_whatever_its_colour() {
    let term = fed(10, 2, "ab\x1b[44m\x1b[K\x1b[4m  \r\ncd");
    assert_eq!(all(&term), "ab\ncd");
}

#[test]
fn blanks_at_the_end_of_a_line_that_wrapped_are_text() {
    let term = fed(5, 2, "ab   cd");
    assert_eq!(lines(&term), ["ab", "cd"]);
    assert_eq!(all(&term), "ab   cd");
}

#[test]
fn a_double_width_character_is_one_character() {
    let term = fed(10, 1, "a世b界");
    assert_eq!(all(&term), "a世b界");
    assert_eq!(text(&term, (0, 1), (0, 3)), "世b");
}

#[test]
fn a_span_on_half_of_a_double_width_character_includes_it_whole() {
    // `世` is in columns 1 and 2, `界` in columns 4 and 5.
    let term = fed(10, 1, "a世b界");
    // Starting on a second half.
    assert_eq!(text(&term, (0, 2), (0, 3)), "世b");
    // Ending on a first half, and on a second half.
    assert_eq!(text(&term, (0, 0), (0, 1)), "a世");
    assert_eq!(text(&term, (0, 0), (0, 2)), "a世");
    assert_eq!(text(&term, (0, 3), (0, 4)), "b界");
    // Either half alone.
    assert_eq!(text(&term, (0, 1), (0, 1)), "世");
    assert_eq!(text(&term, (0, 2), (0, 2)), "世");
    assert_eq!(text(&term, (0, 5), (0, 9)), "界");
}

#[test]
fn double_width_characters_are_read_across_a_wrap() {
    let term = fed(4, 2, "世界你好");
    assert_eq!(lines(&term), ["世界", "你好"]);
    assert_eq!(all(&term), "世界你好");
    assert_eq!(text(&term, (0, 3), (1, 0)), "界你");
}

#[test]
fn text_is_read_from_scrollback_wherever_the_viewport_is() {
    let mut term = fed(10, 2, "one\r\ntwo\r\nthree\r\nfour\r\nfive");
    let everything = "one\ntwo\nthree\nfour\nfive";
    assert_eq!(all(&term), everything);
    assert_eq!(text(&term, (1, 1), (3, 1)), "wo\nthree\nfo");

    term.scroll_viewport(2);
    assert_eq!(all(&term), everything);
    assert_eq!(text(&term, (1, 1), (3, 1)), "wo\nthree\nfo");
}

#[test]
fn a_span_keeps_its_text_while_output_arrives() {
    let mut term = fed(5, 2, "abcdefg\r\nxyz");
    let before = text(&term, (0, 2), (2, 1));
    assert_eq!(before, "cdefg\nxy");

    term.advance(b"\r\nmore\r\nand more");
    assert_eq!(text(&term, (0, 2), (2, 1)), before);
}

#[test]
fn a_span_that_runs_backwards_is_read_forwards() {
    let term = fed(10, 3, "one\r\ntwo\r\nthree");
    assert_eq!(text(&term, (2, 2), (0, 1)), "ne\ntwo\nthr");
    assert_eq!(text(&term, (1, 2), (1, 1)), "wo");
}

#[test]
fn a_column_past_the_last_one_stands_for_the_last() {
    let term = fed(4, 2, "abcdefg");
    assert_eq!(text(&term, (0, 2), (0, 500)), "cd");
    assert_eq!(text(&term, (0, u16::MAX), (1, 0)), "de");
    assert_eq!(text(&term, (0, 9), (0, 400)), "d");
}

#[test]
fn a_point_past_the_last_line_stands_for_the_last_cell_held() {
    let term = fed(10, 2, "one\r\ntwo\r\nthree");
    assert_eq!(term.lines(), 0..3);
    assert_eq!(text(&term, (1, 1), (3, 0)), "wo\nthree");
    assert_eq!(text(&term, (1, 1), (u64::MAX, 0)), "wo\nthree");
    // Both ends there: the last cell alone, which is padding.
    assert_eq!(text(&term, (7, 0), (9, 0)), "");
}

#[test]
fn a_point_on_a_line_that_has_left_stands_for_the_first_cell_held() {
    let mut term = Terminal::with_scrollback(Size::new(10, 2), 1);
    term.advance(b"one\r\ntwo\r\nthree\r\nfour");
    assert_eq!(term.lines(), 1..4);
    assert_eq!(text(&term, (0, 2), (2, 1)), "two\nth");
    // Both ends there: the first cell alone.
    assert_eq!(text(&term, (0, 1), (0, 2)), "t");
}

#[test]
fn on_the_alternate_screen_only_its_rows_are_read() {
    let mut term = fed(10, 2, "one\r\ntwo\r\nthree");
    term.advance(b"\x1b[?1049h\x1b[Halt\r\nscreen");
    assert_eq!(term.lines(), 3..5);
    assert_eq!(all(&term), "alt\nscreen");
    assert_eq!(text(&term, (1, 0), (3, 1)), "al");

    term.advance(b"\x1b[?1049l");
    assert_eq!(all(&term), "one\ntwo\nthree");
}

#[test]
fn the_smallest_terminal_has_text_too() {
    let term = fed(1, 1, "a");
    assert_eq!(all(&term), "a");
    let term = fed(1, 3, "abc");
    assert_eq!(all(&term), "abc");
    assert_eq!(text(&term, (1, 0), (2, 0)), "bc");
}
