use super::*;

#[test]
fn text_is_printed_at_the_cursor_which_advances() {
    let term = fed(10, 2, "hi");
    assert_eq!(lines(&term), ["hi", ""]);
    assert_eq!(at(&term), (2, 0));
}

#[test]
fn every_row_is_as_wide_as_the_grid() {
    let term = fed(7, 3, "hi");
    for row in 0..5 {
        assert_eq!(term.row(row).len(), 7);
    }
}

#[test]
fn utf8_is_decoded() {
    let term = fed(10, 1, "héllo ✓");
    assert_eq!(line(&term, 0), "héllo ✓");
    assert_eq!(at(&term), (7, 0));
}

#[test]
fn invalid_utf8_prints_the_replacement_character() {
    let mut term = term(10, 1);
    term.advance(b"a\xffb");
    assert_eq!(line(&term, 0), "a\u{fffd}b");
}

#[test]
fn a_character_split_between_two_pieces_of_output_is_put_together() {
    let text = "é è 世界 😀!";
    for cut in 1..text.len() {
        let mut term = term(20, 1);
        let (head, tail) = text.as_bytes().split_at(cut);
        term.advance(head);
        term.advance(tail);
        assert_eq!(line(&term, 0), text, "cut after byte {cut}");
    }
}

#[test]
fn what_follows_a_split_character_is_not_lost() {
    // The second piece completes `é` and goes on with a line feed and
    // another character.
    let term = term_fed_in_pieces(&[b"\xc3", b"\xa9\n\xe4\xb8\x96"]);
    assert_eq!(lines(&term), ["é", " 世"]);

    // The same with the following characters split as well.
    let term = term_fed_in_pieces(&[
        b"\xc3",
        b"\xa9x\xe4",
        b"\xb8",
        b"\x96y\xf0\x9f",
        b"\x98\x80z",
    ]);
    assert_eq!(lines(&term), ["éx世y😀z", ""]);
}

fn term_fed_in_pieces(pieces: &[&[u8]]) -> Terminal {
    let mut term = term(20, 2);
    for piece in pieces {
        term.advance(piece);
    }
    term
}

#[test]
fn an_unfinished_character_before_a_sequence_is_replaced() {
    let mut term = term(20, 1);
    term.advance(b"a\xe4");
    term.advance(b"\xb8\x1b[1mb");
    assert_eq!(line(&term, 0), "a\u{fffd}b");
    assert_eq!(term.row(0)[2].attrs, Attrs::BOLD);
}

#[test]
fn delete_and_other_controls_print_nothing() {
    let term = fed(10, 1, "a\x7f\x00\x01\x07b");
    assert_eq!(line(&term, 0), "ab");
    assert_eq!(at(&term), (2, 0));
}

#[test]
fn the_wrap_at_the_last_column_is_deferred() {
    let mut term = fed(5, 2, "abcde");
    assert_eq!(lines(&term), ["abcde", ""]);
    assert_eq!(at(&term), (4, 0));
    assert!(!term.row_wrapped(0));

    term.advance(b"f");
    assert_eq!(lines(&term), ["abcde", "f"]);
    assert_eq!(at(&term), (1, 1));
    assert!(term.row_wrapped(0));
    assert!(!term.row_wrapped(1));
}

#[test]
fn moving_the_cursor_cancels_a_deferred_wrap() {
    let term = fed(5, 2, "abcde\rX");
    assert_eq!(lines(&term), ["Xbcde", ""]);

    let term = fed(5, 2, "abcde\x08X");
    assert_eq!(lines(&term), ["abcXe", ""]);

    let term = fed(5, 2, "abcde\nX");
    assert_eq!(lines(&term), ["abcde", "    X"]);
    assert!(!term.row_wrapped(0));
}

#[test]
fn an_explicit_line_break_is_not_a_wrap() {
    let term = fed(5, 2, "abcde\r\nf");
    assert_eq!(lines(&term), ["abcde", "f"]);
    assert!(!term.row_wrapped(0));
}

#[test]
fn printing_past_the_bottom_scrolls() {
    let term = fed(3, 2, "abcdefg");
    assert_eq!(lines(&term), ["def", "g"]);
    assert_eq!(at(&term), (1, 1));
}

#[test]
fn a_double_width_character_fills_two_cells() {
    let term = fed(10, 1, "a世b");
    assert_eq!(line(&term, 0), "a世b");
    let row = term.row(0);
    assert_eq!(row[1].ch, '世');
    assert_eq!(row[1].attrs, Attrs::WIDE);
    assert_eq!(row[2].ch, ' ');
    assert_eq!(row[2].attrs, Attrs::WIDE_SPACER);
    assert_eq!(row[3].ch, 'b');
    assert_eq!(at(&term), (4, 0));
}

#[test]
fn a_double_width_character_that_does_not_fit_wraps_whole() {
    let term = fed(5, 2, "abcd世");
    assert_eq!(lines(&term), ["abcd", "世"]);
    assert!(term.row_wrapped(0));
    assert_eq!(at(&term), (2, 1));
}

#[test]
fn a_double_width_character_can_end_a_row() {
    let mut term = fed(4, 2, "ab世");
    assert_eq!(lines(&term), ["ab世", ""]);
    assert_eq!(at(&term), (3, 0));
    term.advance(b"c");
    assert_eq!(lines(&term), ["ab世", "c"]);
}

#[test]
fn overwriting_half_of_a_double_width_character_blanks_the_other_half() {
    let term = fed(10, 1, "世界\rx");
    assert_eq!(line(&term, 0), "x 界");
    assert_eq!(term.row(0)[1].attrs, Attrs::empty());

    let term = fed(10, 1, "世界\x1b[2Gx");
    assert_eq!(line(&term, 0), " x界");
    assert_eq!(term.row(0)[0].attrs, Attrs::empty());
}

#[test]
fn a_double_width_character_never_fits_a_single_column() {
    let term = fed(1, 3, "a世b");
    assert_eq!(lines(&term), ["a", "b", ""]);
}

#[test]
fn characters_without_a_column_of_their_own_are_dropped() {
    let term = fed(10, 1, "e\u{301}x\u{200b}y");
    assert_eq!(line(&term, 0), "exy");
    assert_eq!(at(&term), (3, 0));
}

#[test]
fn the_line_drawing_set_replaces_letters_until_switched_back() {
    let term = fed(20, 1, "\x1b(0lqk\x1b(Blqk");
    assert_eq!(line(&term, 0), "┌─┐lqk");
}

#[test]
fn shift_out_and_shift_in_choose_between_two_sets() {
    let term = fed(20, 1, "\x1b)0x\x0ex\x0fx");
    assert_eq!(line(&term, 0), "x│x");
}

#[test]
fn the_last_character_can_be_repeated() {
    let term = fed(10, 2, "ab\x1b[3b");
    assert_eq!(line(&term, 0), "abbbb");

    let term = fed(4, 2, "世\x1b[2b");
    assert_eq!(lines(&term), ["世世", "世"]);

    let term = fed(4, 2, "\x1b[5b");
    assert_eq!(lines(&term), ["", ""]);
}
