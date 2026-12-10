use super::*;

#[test]
fn the_bell_does_not_ring_until_it_is_asked_to() {
    let mut term = fed(20, 2, "text\r\n\x1b[1mmore\x1b[m\t\x08");
    assert!(!term.take_bell());
}

#[test]
fn a_bel_character_rings_the_bell_once() {
    let mut term = fed(20, 2, "\x07");
    assert!(term.take_bell());
    assert!(!term.take_bell());

    term.advance(b"\x07");
    assert!(term.take_bell());
}

#[test]
fn a_bell_rung_again_before_it_was_taken_still_counts_once() {
    let mut term = fed(20, 2, "\x07a\x07b\x07");
    assert!(term.take_bell());
    assert!(!term.take_bell());
}

#[test]
fn the_bell_prints_nothing_and_moves_nothing() {
    let mut term = fed(20, 2, "ab\x07cd");
    assert_eq!(lines(&term), ["abcd", ""]);
    assert_eq!(at(&term), (4, 0));
    assert_eq!(term.take_replies(), b"");
    assert!(term.take_bell());
}

#[test]
fn the_bel_that_ends_a_command_string_is_not_a_bell() {
    let mut term = fed(20, 2, "\x1b]2;title\x07");
    term.advance(b"\x1b]7;file:///home\x07\x1b]9;4;1;5\x07\x1b]8;;http://x\x07");
    assert_eq!(term.title(), "title");
    assert!(!term.take_bell());

    // The string that ends another way does not ring it either.
    term.advance(b"\x1b]2;title\x1b\\\x1b]2;title\x18");
    assert!(!term.take_bell());
}

#[test]
fn a_bell_after_a_command_string_is_a_bell() {
    let mut term = fed(20, 2, "\x1b]2;title\x07\x07");
    assert!(term.take_bell());
}

#[test]
fn a_bell_in_the_middle_of_a_control_sequence_rings_without_spoiling_it() {
    let mut term = fed(20, 2, "\x1b[1\x07mA");
    assert!(term.take_bell());
    assert_eq!(term.row(0)[0].ch, 'A');
    assert!(term.row(0)[0].attrs.contains(Attrs::BOLD));
}

#[test]
fn a_bell_rung_before_a_full_reset_is_not_lost() {
    let mut term = fed(20, 2, "\x07\x1bc");
    assert!(term.take_bell());
    assert!(!term.take_bell());
}

#[test]
fn a_bell_in_output_that_arrives_in_pieces_rings_once() {
    let mut term = term(20, 2);
    term.advance(b"\x1b]2;ti");
    term.advance(b"tle\x07");
    assert!(!term.take_bell());
    term.advance(b"\x07");
    assert!(term.take_bell());
}
