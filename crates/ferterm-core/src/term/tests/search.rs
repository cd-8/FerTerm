use std::ops::Range;

use super::*;

/// A span from one cell to another, each given as its line and column.
fn span(start: (u64, u16), end: (u64, u16)) -> Span {
    Span {
        start: Point::new(start.0, start.1),
        end: Point::new(end.0, end.1),
    }
}

/// Where `needle` occurs in everything held.
fn found(term: &Terminal, needle: &str) -> Vec<Span> {
    term.find(needle, 0..u64::MAX)
}

/// The lines on which `needle` starts within `lines`.
fn found_on(term: &Terminal, needle: &str, lines: Range<u64>) -> Vec<u64> {
    let found = term.find(needle, lines);
    found.iter().map(|span| span.start.line).collect()
}

#[test]
fn every_occurrence_is_found_in_reading_order() {
    let term = fed(20, 3, "one two one\r\ntwo one");
    assert_eq!(
        found(&term, "one"),
        [
            span((0, 0), (0, 2)),
            span((0, 8), (0, 10)),
            span((1, 4), (1, 6))
        ]
    );
    assert_eq!(
        found(&term, "o o"),
        [span((0, 6), (0, 8)), span((1, 2), (1, 4))]
    );
    assert_eq!(
        found(&term, "e"),
        [(0, 2), (0, 10), (1, 6)].map(|at| span(at, at))
    );
}

#[test]
fn what_is_not_there_is_not_found() {
    let term = fed(20, 3, "one two one\r\ntwo one");
    assert_eq!(found(&term, "three"), []);
    assert_eq!(found(&term, "onee"), []);
    assert_eq!(found(&term, "one two one two"), []);
}

#[test]
fn an_empty_needle_finds_nothing() {
    let term = fed(20, 3, "one two one\r\ntwo one");
    assert_eq!(found(&term, ""), []);
    assert_eq!(found(&fed(5, 2, ""), ""), []);
}

#[test]
fn a_needle_without_upper_case_ignores_case() {
    let term = fed(20, 1, "Fox fox FOX");
    assert_eq!(
        found(&term, "fox"),
        [
            span((0, 0), (0, 2)),
            span((0, 4), (0, 6)),
            span((0, 8), (0, 10))
        ]
    );
    assert_eq!(
        found(&term, "x f"),
        [span((0, 2), (0, 4)), span((0, 6), (0, 8))]
    );
}

#[test]
fn a_needle_with_upper_case_is_matched_exactly() {
    let term = fed(20, 1, "Fox fox FOX");
    assert_eq!(found(&term, "Fox"), [span((0, 0), (0, 2))]);
    assert_eq!(found(&term, "FOX"), [span((0, 8), (0, 10))]);
    assert_eq!(found(&term, "foX"), []);
    // One upper-case letter is enough, wherever it is.
    assert_eq!(found(&term, "x F"), [span((0, 6), (0, 8))]);
}

#[test]
fn case_is_also_ignored_outside_ascii() {
    let term = fed(30, 1, "École école ÉCOLE ΣΑΣ");
    let starts = |needle: &str| -> Vec<u16> {
        let found = found(&term, needle);
        found.iter().map(|span| span.start.col).collect()
    };
    assert_eq!(starts("école"), [0, 6, 12]);
    assert_eq!(starts("École"), [0]);
    assert_eq!(starts("σασ"), [18]);
}

#[test]
fn characters_without_case_are_matched_either_way() {
    let term = fed(20, 1, "42 x 42 世 #42");
    assert_eq!(found(&term, "42").len(), 3);
    assert_eq!(found(&term, "#4"), [span((0, 11), (0, 12))]);
    assert_eq!(found(&term, "世"), [span((0, 8), (0, 9))]);
}

#[test]
fn a_double_width_character_is_matched_once_and_covered_whole() {
    // `世` is in columns 1 and 2 and again in 6 and 7, `界` in 3 and 4.
    let term = fed(10, 1, "a世界b世");
    assert_eq!(
        found(&term, "世"),
        [span((0, 1), (0, 2)), span((0, 6), (0, 7))]
    );
    assert_eq!(found(&term, "世界"), [span((0, 1), (0, 4))]);
    assert_eq!(found(&term, "界b"), [span((0, 3), (0, 5))]);
    assert_eq!(found(&term, "a世"), [span((0, 0), (0, 2))]);
    assert_eq!(found(&term, "b世"), [span((0, 5), (0, 7))]);
}

#[test]
fn the_second_half_of_a_double_width_character_is_not_a_space() {
    let term = fed(10, 1, "世 界x");
    assert_eq!(found(&term, " "), [span((0, 2), (0, 2))]);
    assert_eq!(found(&term, "世界"), []);
    assert_eq!(found(&term, "世 界"), [span((0, 0), (0, 4))]);
    assert_eq!(found(&term, "界 "), []);

    let term = fed(10, 1, "世界x");
    assert_eq!(found(&term, " "), []);
}

#[test]
fn an_occurrence_may_continue_where_a_line_wrapped() {
    let term = fed(5, 3, "abcdefgh\r\nxy");
    assert_eq!(found(&term, "defg"), [span((0, 3), (1, 1))]);
    assert_eq!(found(&term, "ef"), [span((0, 4), (1, 0))]);
    assert_eq!(found(&term, "abcdefgh"), [span((0, 0), (1, 2))]);

    // Over more than two lines.
    let term = fed(3, 4, "abcdefgh");
    assert_eq!(found(&term, "bcdefg"), [span((0, 1), (2, 0))]);
}

#[test]
fn double_width_characters_are_found_across_a_wrap() {
    let term = fed(4, 2, "世界你好");
    assert_eq!(found(&term, "界你"), [span((0, 2), (1, 1))]);
}

#[test]
fn nothing_is_found_across_a_line_break() {
    let term = fed(5, 3, "abc\r\ndef");
    assert_eq!(found(&term, "cd"), []);
    assert_eq!(found(&term, "c d"), []);
    assert_eq!(found(&term, "c\nd"), []);
    assert_eq!(found(&term, "c"), [span((0, 2), (0, 2))]);

    // A full line that ended with a line break did not wrap.
    let term = fed(5, 2, "abcde\r\nfgh");
    assert_eq!(found(&term, "ef"), []);
    assert_eq!(found(&term, "abcde"), [span((0, 0), (0, 4))]);
}

#[test]
fn padding_after_the_last_character_of_a_line_is_not_searched() {
    let term = fed(10, 2, "a b\r\ncd");
    assert_eq!(found(&term, " "), [span((0, 1), (0, 1))]);
    assert_eq!(found(&term, "b "), []);
    assert_eq!(found(&term, "a b"), [span((0, 0), (0, 2))]);
    // A blank screen is padding throughout.
    assert_eq!(found(&fed(10, 2, ""), " "), []);
}

#[test]
fn blanks_at_the_end_of_a_line_that_wrapped_are_searched() {
    let term = fed(5, 2, "ab   cd");
    assert_eq!(found(&term, " c"), [span((0, 4), (1, 0))]);
    assert_eq!(found(&term, "b   c"), [span((0, 1), (1, 0))]);
}

#[test]
fn occurrences_do_not_overlap() {
    let term = fed(10, 1, "aaaaa");
    assert_eq!(
        found(&term, "aa"),
        [span((0, 0), (0, 1)), span((0, 2), (0, 3))]
    );

    let term = fed(10, 1, "abababa");
    assert_eq!(
        found(&term, "aba"),
        [span((0, 0), (0, 2)), span((0, 4), (0, 6))]
    );
}

#[test]
fn an_occurrence_may_start_inside_a_failed_attempt() {
    let term = fed(10, 1, "aaab");
    assert_eq!(found(&term, "aab"), [span((0, 1), (0, 3))]);

    let term = fed(3, 2, "ababac");
    assert_eq!(found(&term, "abac"), [span((0, 2), (1, 2))]);
}

#[test]
fn the_last_cell_held_can_end_an_occurrence() {
    let term = fed(3, 1, "abc");
    assert_eq!(found(&term, "c"), [span((0, 2), (0, 2))]);
    assert_eq!(found(&term, "bc"), [span((0, 1), (0, 2))]);
    assert_eq!(found(&term, "bcd"), []);
}

#[test]
fn only_occurrences_that_start_on_the_lines_asked_for_are_found() {
    let term = fed(10, 2, "ax\r\nbx\r\ncx\r\ndx\r\nex");
    assert_eq!(term.lines(), 0..5);
    assert_eq!(found_on(&term, "x", 0..5), [0, 1, 2, 3, 4]);
    assert_eq!(found_on(&term, "x", 1..3), [1, 2]);
    assert_eq!(found_on(&term, "x", 4..5), [4]);
    assert_eq!(found_on(&term, "x", 3..3), []);
}

#[test]
fn lines_that_are_not_held_have_nothing_in_them() {
    let mut term = Terminal::with_scrollback(Size::new(10, 2), 1);
    term.advance(b"ax\r\nbx\r\ncx\r\ndx\r\nex");
    assert_eq!(term.lines(), 2..5);
    assert_eq!(found_on(&term, "x", 0..u64::MAX), [2, 3, 4]);
    assert_eq!(found_on(&term, "x", 0..3), [2]);
    assert_eq!(found_on(&term, "x", 0..2), []);
    assert_eq!(found_on(&term, "x", 4..100), [4]);
    assert_eq!(found_on(&term, "x", 5..100), []);
    assert_eq!(found_on(&term, "x", u64::MAX..u64::MAX), []);

    // A range that runs backwards holds no lines.
    let (from, to) = (4, 2);
    assert_eq!(found_on(&term, "x", from..to), []);
}

#[test]
fn an_occurrence_may_end_past_the_lines_asked_for_but_not_start_before_them() {
    let term = fed(3, 3, "abcdefgh");
    assert_eq!(lines(&term), ["abc", "def", "gh"]);
    assert_eq!(term.find("cde", 0..1), [span((0, 2), (1, 1))]);
    assert_eq!(term.find("cdefg", 0..1), [span((0, 2), (2, 0))]);
    assert_eq!(term.find("cde", 1..3), []);
    assert_eq!(term.find("def", 1..2), [span((1, 0), (1, 2))]);
    assert_eq!(term.find("d", 0..1), []);
}

#[test]
fn scrollback_is_searched_wherever_the_viewport_is() {
    let mut term = fed(10, 2, "one\r\ntwo\r\nthree\r\nfour\r\nfive");
    let everywhere = [
        span((0, 0), (0, 0)),
        span((1, 2), (1, 2)),
        span((3, 1), (3, 1)),
    ];
    assert_eq!(found(&term, "o"), everywhere);

    term.scroll_viewport(3);
    assert_eq!(found(&term, "o"), everywhere);
}

#[test]
fn what_was_found_stays_where_it_was_while_output_arrives() {
    let mut term = fed(5, 2, "abcdefg\r\nxyz");
    let before = found(&term, "efg");
    assert_eq!(before, [span((0, 4), (1, 1))]);

    term.advance(b"\r\nmore\r\nefg");
    let after = found(&term, "efg");
    assert_eq!(after, [span((0, 4), (1, 1)), span((4, 0), (4, 2))]);
    assert_eq!(term.text(after[0]), "efg");
}

#[test]
fn the_text_of_an_occurrence_is_the_needle_as_written_there() {
    let term = fed(6, 3, "The fox, THE 世界 FoX");
    let texts = |needle: &str| -> Vec<String> {
        let found = found(&term, needle);
        found.iter().map(|&span| term.text(span)).collect()
    };
    assert_eq!(texts("fox"), ["fox", "FoX"]);
    assert_eq!(texts("the"), ["The", "THE"]);
    assert_eq!(texts("e 世界 f"), ["E 世界 F"]);
}

#[test]
fn on_the_alternate_screen_only_its_rows_are_searched() {
    let mut term = fed(10, 2, "one\r\ntwo\r\nthree");
    assert_eq!(found_on(&term, "t", 0..u64::MAX), [1, 2]);

    term.advance(b"\x1b[?1049h\x1b[Halt\r\nnot");
    assert_eq!(term.lines(), 3..5);
    assert_eq!(
        found(&term, "t"),
        [span((3, 2), (3, 2)), span((4, 2), (4, 2))]
    );
    assert_eq!(found(&term, "one"), []);

    term.advance(b"\x1b[?1049l");
    assert_eq!(term.lines(), 5..8);
    assert_eq!(found_on(&term, "t", 0..u64::MAX), [6, 7]);
    assert_eq!(found(&term, "alt"), []);
}

#[test]
fn the_narrowest_terminal_can_be_searched() {
    let term = fed(1, 3, "abc");
    assert_eq!(found(&term, "abc"), [span((0, 0), (2, 0))]);
    assert_eq!(found(&term, "c"), [span((2, 0), (2, 0))]);
}
