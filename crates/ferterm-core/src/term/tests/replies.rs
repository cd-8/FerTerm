use super::*;

/// What the terminal answers to `input`.
fn reply(input: &[u8]) -> String {
    let mut term = term(20, 10);
    term.advance(input);
    String::from_utf8(term.take_replies()).unwrap()
}

#[test]
fn a_status_query_is_answered_with_ok() {
    assert_eq!(reply(b"\x1b[5n"), "\x1b[0n");
}

#[test]
fn a_position_query_is_answered_counting_from_one() {
    assert_eq!(reply(b"\x1b[6n"), "\x1b[1;1R");
    assert_eq!(reply(b"\x1b[3;7H\x1b[6n"), "\x1b[3;7R");
}

#[test]
fn in_origin_mode_the_position_is_relative_to_the_region() {
    assert_eq!(reply(b"\x1b[3;6r\x1b[?6h\x1b[2;4H\x1b[6n"), "\x1b[2;4R");
    assert_eq!(reply(b"\x1b[3;6r\x1b[2;4H\x1b[6n"), "\x1b[2;4R");
    assert_eq!(reply(b"\x1b[3;6r\x1b[4;4H\x1b[6n"), "\x1b[4;4R");
}

#[test]
fn a_device_attributes_query_is_answered() {
    assert_eq!(reply(b"\x1b[c"), "\x1b[?6c");
    assert_eq!(reply(b"\x1b[0c"), "\x1b[?6c");
}

#[test]
fn replies_queue_in_order_and_are_taken_once() {
    let mut term = term(20, 10);
    term.advance(b"\x1b[5n\x1b[2;2H");
    term.advance(b"\x1b[6n");
    assert_eq!(term.take_replies(), b"\x1b[0n\x1b[2;2R");
    assert_eq!(term.take_replies(), b"");
}

#[test]
fn other_queries_get_no_answer() {
    assert_eq!(reply(b"\x1b[n\x1b[7n\x1b[?6n\x1b[?5n"), "");
    assert_eq!(reply(b"\x1b[1c\x1b[>c\x1b[>0c\x1b[=c"), "");
    assert_eq!(reply(b"\x05"), "");
}

#[test]
fn nothing_the_child_wrote_is_ever_sent_back() {
    let mut term = term(20, 10);
    term.advance(b"\x1b]2;echo pwned\x07secret");
    // Title and icon-label reports, colour and clipboard queries, a status
    // string request, a terminfo request, a checksum request.
    term.advance(b"\x1b[21t\x1b[20t\x1b[14t\x1b[18t");
    term.advance(b"\x1b]10;?\x07\x1b]11;?\x1b\\\x1b]4;1;?\x07\x1b]52;c;?\x07\x1b]2;?\x07");
    term.advance(b"\x1bP$qm\x1b\\\x1bP+q544e\x1b\\\x1b[1;1;1;1;1;1*y");
    term.advance(b"\x1b[?1$p\x1b[4$p\x1b[>q\x1b[?u");
    assert_eq!(term.take_replies(), b"");
}

#[test]
fn unanswered_queries_cannot_pile_up_without_limit() {
    let mut term = term(20, 10);
    for _ in 0..100_000 {
        term.advance(b"\x1b[5n");
    }
    let replies = term.take_replies();
    assert!(!replies.is_empty() && replies.len() <= 1024);
    assert_eq!(replies.len() % 4, 0);
    assert!(replies.chunks(4).all(|answer| answer == b"\x1b[0n"));

    // Taking the replies makes room again.
    term.advance(b"\x1b[5n");
    assert_eq!(term.take_replies(), b"\x1b[0n");
}

#[test]
fn the_title_can_be_set_in_two_ways() {
    let mut term = term(20, 2);
    assert_eq!(term.title(), "");
    term.advance(b"\x1b]0;first\x07");
    assert_eq!(term.title(), "first");
    term.advance(b"\x1b]2;second\x1b\\");
    assert_eq!(term.title(), "second");
    // Setting the title prints nothing.
    assert_eq!(lines(&term), ["", ""]);
}

#[test]
fn a_title_may_contain_semicolons_and_any_script() {
    let mut term = term(20, 2);
    term.advance("\x1b]2;a;b;;c — 世界\x07".as_bytes());
    assert_eq!(term.title(), "a;b;;c — 世界");
}

#[test]
fn a_title_can_be_emptied() {
    let mut term = fed(20, 2, "\x1b]2;title\x07");
    term.advance(b"\x1b]2;\x07");
    assert_eq!(term.title(), "");
}

#[test]
fn a_title_arriving_in_pieces_is_set_once_complete() {
    let mut term = term(20, 2);
    term.advance(b"\x1b]2;hel");
    assert_eq!(term.title(), "");
    term.advance(b"lo\x1b");
    term.advance(b"\\");
    assert_eq!(term.title(), "hello");
}

#[test]
fn other_commands_leave_the_title_alone() {
    let mut term = fed(20, 2, "\x1b]2;title\x07");
    term.advance(b"\x1b]1;icon\x07\x1b]7;file:///tmp\x07\x1b]8;;http://x\x07\x1b]2\x07\x1b]\x07");
    term.advance(b"\x1b]52;c;aGk=\x07\x1b]20;x\x07\x1b]22;x\x07");
    assert_eq!(term.title(), "title");
    assert_eq!(lines(&term), ["", ""]);
}

#[test]
fn a_title_holds_no_control_characters_and_survives_bad_utf8() {
    let mut term = term(20, 2);
    term.advance(b"\x1b]2;a\x01b\x7fc\xc2\x9bd\xff\x07");
    assert_eq!(term.title(), "abcd\u{fffd}");
}

#[test]
fn an_endless_title_is_cut_short() {
    let mut term = term(20, 2);
    term.advance(b"\x1b]2;");
    for _ in 0..10_000 {
        term.advance(b"0123456789");
    }
    term.advance(b"\x07");
    assert!(term.title().starts_with("0123456789"));
    assert!(term.title().len() <= 1024);
}
