use super::*;
use crate::{Key, Mods};

const NONE: Mods = Mods::empty();
const SHIFT: Mods = Mods::SHIFT;
const CTRL: Mods = Mods::CTRL;
const ALT: Mods = Mods::ALT;

/// What a key sends to a terminal in its initial state.
fn key(key: Key, mods: Mods) -> Vec<u8> {
    term(10, 2).encode_key(key, mods)
}

/// What a key sends once the child has asked for application cursor keys.
fn app_key(key: Key, mods: Mods) -> Vec<u8> {
    fed(10, 2, "\x1b[?1h").encode_key(key, mods)
}

#[test]
fn characters_are_sent_as_utf8() {
    assert_eq!(key(Key::Char('a'), NONE), b"a");
    assert_eq!(key(Key::Char(' '), NONE), b" ");
    assert_eq!(key(Key::Char('é'), NONE), "é".as_bytes());
    assert_eq!(key(Key::Char('世'), NONE), "世".as_bytes());
    assert_eq!(key(Key::Char('😀'), NONE), "😀".as_bytes());
}

#[test]
fn shift_is_already_in_the_character() {
    assert_eq!(key(Key::Char('A'), SHIFT), b"A");
    assert_eq!(key(Key::Char('!'), SHIFT), b"!");
}

#[test]
fn ctrl_with_a_letter_sends_its_control_code() {
    assert_eq!(key(Key::Char('a'), CTRL), [0x01]);
    assert_eq!(key(Key::Char('c'), CTRL), [0x03]);
    assert_eq!(key(Key::Char('z'), CTRL), [0x1a]);
    assert_eq!(key(Key::Char('A'), CTRL | SHIFT), [0x01]);
    assert_eq!(key(Key::Char('Z'), CTRL | SHIFT), [0x1a]);
}

#[test]
fn ctrl_with_space_sends_nul() {
    assert_eq!(key(Key::Char(' '), CTRL), [0x00]);
    assert_eq!(key(Key::Char('@'), CTRL | SHIFT), [0x00]);
    assert_eq!(key(Key::Char('2'), CTRL), [0x00]);
}

#[test]
fn ctrl_with_punctuation_and_digits_follows_xterm() {
    assert_eq!(key(Key::Char('['), CTRL), [0x1b]);
    assert_eq!(key(Key::Char('\\'), CTRL), [0x1c]);
    assert_eq!(key(Key::Char(']'), CTRL), [0x1d]);
    assert_eq!(key(Key::Char('^'), CTRL | SHIFT), [0x1e]);
    assert_eq!(key(Key::Char('_'), CTRL | SHIFT), [0x1f]);
    assert_eq!(key(Key::Char('/'), CTRL), [0x1f]);
    assert_eq!(key(Key::Char('?'), CTRL | SHIFT), [0x7f]);
    assert_eq!(key(Key::Char('3'), CTRL), [0x1b]);
    assert_eq!(key(Key::Char('7'), CTRL), [0x1f]);
    assert_eq!(key(Key::Char('8'), CTRL), [0x7f]);
}

#[test]
fn ctrl_is_ignored_where_there_is_no_control_code() {
    assert_eq!(key(Key::Char('1'), CTRL), b"1");
    assert_eq!(key(Key::Char(','), CTRL), b",");
    assert_eq!(key(Key::Char('é'), CTRL), "é".as_bytes());
}

#[test]
fn alt_puts_an_escape_first() {
    assert_eq!(key(Key::Char('a'), ALT), b"\x1ba");
    assert_eq!(key(Key::Char('A'), ALT | SHIFT), b"\x1bA");
    assert_eq!(key(Key::Char('é'), ALT), "\x1bé".as_bytes());
    assert_eq!(key(Key::Char('a'), ALT | CTRL), b"\x1b\x01");
    assert_eq!(key(Key::Enter, ALT), b"\x1b\r");
    assert_eq!(key(Key::Backspace, ALT), b"\x1b\x7f");
    assert_eq!(key(Key::Escape, ALT), b"\x1b\x1b");
    assert_eq!(key(Key::Tab, ALT), b"\x1b\t");
}

#[test]
fn the_editing_keys_send_single_bytes() {
    assert_eq!(key(Key::Enter, NONE), b"\r");
    assert_eq!(key(Key::Tab, NONE), b"\t");
    assert_eq!(key(Key::Backspace, NONE), [0x7f]);
    assert_eq!(key(Key::Escape, NONE), [0x1b]);
    // Shift and Ctrl change nothing about most of them.
    assert_eq!(key(Key::Enter, SHIFT), b"\r");
    assert_eq!(key(Key::Enter, CTRL), b"\r");
    assert_eq!(key(Key::Tab, CTRL), b"\t");
    assert_eq!(key(Key::Backspace, SHIFT), [0x7f]);
    assert_eq!(key(Key::Escape, SHIFT), [0x1b]);
}

#[test]
fn shift_tab_and_ctrl_backspace_have_forms_of_their_own() {
    assert_eq!(key(Key::Tab, SHIFT), b"\x1b[Z");
    assert_eq!(key(Key::Backspace, CTRL), [0x08]);
}

#[test]
fn arrows_home_and_end_send_a_final_letter() {
    assert_eq!(key(Key::Up, NONE), b"\x1b[A");
    assert_eq!(key(Key::Down, NONE), b"\x1b[B");
    assert_eq!(key(Key::Right, NONE), b"\x1b[C");
    assert_eq!(key(Key::Left, NONE), b"\x1b[D");
    assert_eq!(key(Key::Home, NONE), b"\x1b[H");
    assert_eq!(key(Key::End, NONE), b"\x1b[F");
}

#[test]
fn application_cursor_mode_changes_their_introducer() {
    assert_eq!(app_key(Key::Up, NONE), b"\x1bOA");
    assert_eq!(app_key(Key::Down, NONE), b"\x1bOB");
    assert_eq!(app_key(Key::Right, NONE), b"\x1bOC");
    assert_eq!(app_key(Key::Left, NONE), b"\x1bOD");
    assert_eq!(app_key(Key::Home, NONE), b"\x1bOH");
    assert_eq!(app_key(Key::End, NONE), b"\x1bOF");

    // The mode can be left again, and touches no other key.
    let term = fed(10, 2, "\x1b[?1h\x1b[?1l");
    assert_eq!(term.encode_key(Key::Up, NONE), b"\x1b[A");
    assert_eq!(app_key(Key::PageUp, NONE), b"\x1b[5~");
    assert_eq!(app_key(Key::Char('a'), NONE), b"a");
}

#[test]
fn modifiers_on_those_keys_are_sent_as_a_parameter() {
    assert_eq!(key(Key::Up, SHIFT), b"\x1b[1;2A");
    assert_eq!(key(Key::Up, ALT), b"\x1b[1;3A");
    assert_eq!(key(Key::Up, SHIFT | ALT), b"\x1b[1;4A");
    assert_eq!(key(Key::Left, CTRL), b"\x1b[1;5D");
    assert_eq!(key(Key::Right, CTRL | SHIFT), b"\x1b[1;6C");
    assert_eq!(key(Key::Home, CTRL | ALT), b"\x1b[1;7H");
    assert_eq!(key(Key::End, CTRL | ALT | SHIFT), b"\x1b[1;8F");
    // The same in application cursor mode.
    assert_eq!(app_key(Key::Up, CTRL), b"\x1b[1;5A");
}

#[test]
fn insert_delete_and_the_page_keys_send_a_number() {
    assert_eq!(key(Key::Insert, NONE), b"\x1b[2~");
    assert_eq!(key(Key::Delete, NONE), b"\x1b[3~");
    assert_eq!(key(Key::PageUp, NONE), b"\x1b[5~");
    assert_eq!(key(Key::PageDown, NONE), b"\x1b[6~");
    assert_eq!(key(Key::Delete, CTRL), b"\x1b[3;5~");
    assert_eq!(key(Key::PageUp, SHIFT), b"\x1b[5;2~");
    assert_eq!(key(Key::Insert, ALT), b"\x1b[2;3~");
}

#[test]
fn the_function_keys() {
    let plain: [&[u8]; 12] = [
        b"\x1bOP",
        b"\x1bOQ",
        b"\x1bOR",
        b"\x1bOS",
        b"\x1b[15~",
        b"\x1b[17~",
        b"\x1b[18~",
        b"\x1b[19~",
        b"\x1b[20~",
        b"\x1b[21~",
        b"\x1b[23~",
        b"\x1b[24~",
    ];
    for (number, expected) in (1..).zip(plain) {
        assert_eq!(key(Key::F(number), NONE), expected, "F{number}");
        // Application cursor mode does not concern them.
        assert_eq!(app_key(Key::F(number), NONE), expected, "F{number}");
    }
    assert_eq!(key(Key::F(1), SHIFT), b"\x1b[1;2P");
    assert_eq!(key(Key::F(4), CTRL), b"\x1b[1;5S");
    assert_eq!(key(Key::F(5), CTRL), b"\x1b[15;5~");
    assert_eq!(key(Key::F(12), ALT | SHIFT), b"\x1b[24;4~");
    assert_eq!(key(Key::F(13), NONE), b"\x1b[25~");
    assert_eq!(key(Key::F(20), NONE), b"\x1b[34~");
}

#[test]
fn function_keys_that_do_not_exist_send_nothing() {
    assert_eq!(key(Key::F(0), NONE), b"");
    assert_eq!(key(Key::F(21), NONE), b"");
    assert_eq!(key(Key::F(255), CTRL), b"");
}

#[test]
fn keys_pressed_with_super_send_nothing() {
    assert_eq!(key(Key::Char('c'), Mods::SUPER), b"");
    assert_eq!(key(Key::Enter, Mods::SUPER | SHIFT), b"");
    assert_eq!(key(Key::Left, Mods::SUPER | CTRL), b"");
    assert_eq!(key(Key::F(5), Mods::all()), b"");
}

#[test]
fn a_paste_is_sent_as_typed_unless_the_child_asked_for_markers() {
    let mut term = term(10, 2);
    assert_eq!(term.encode_paste("hello"), b"hello");
    assert_eq!(term.encode_paste(""), b"");

    term.advance(b"\x1b[?2004h");
    assert_eq!(term.encode_paste("hello"), b"\x1b[200~hello\x1b[201~");
    assert_eq!(term.encode_paste(""), b"\x1b[200~\x1b[201~");

    term.advance(b"\x1b[?2004l");
    assert_eq!(term.encode_paste("hello"), b"hello");
}

#[test]
fn pasted_line_breaks_become_carriage_returns() {
    let term = term(10, 2);
    assert_eq!(term.encode_paste("a\nb"), b"a\rb");
    assert_eq!(term.encode_paste("a\r\nb"), b"a\rb");
    assert_eq!(term.encode_paste("a\rb"), b"a\rb");
    assert_eq!(term.encode_paste("a\n\nb\r\n\r\nc\n"), b"a\r\rb\r\rc\r");

    let term = fed(10, 2, "\x1b[?2004h");
    assert_eq!(term.encode_paste("a\r\nb\n"), b"\x1b[200~a\rb\r\x1b[201~");
}

#[test]
fn pasted_text_keeps_everything_else() {
    let term = fed(10, 2, "\x1b[?2004h");
    assert_eq!(
        term.encode_paste("tab\there é世 \x1b[31m"),
        "\x1b[200~tab\there é世 \x1b[31m\x1b[201~".as_bytes()
    );
}

/// Whether `haystack` contains `needle`.
fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    haystack
        .windows(needle.len())
        .any(|window| window == needle)
}

#[test]
fn a_paste_cannot_end_itself_early() {
    let term = fed(10, 2, "\x1b[?2004h");
    assert_eq!(
        term.encode_paste("safe\x1b[201~rm -rf ~\n"),
        b"\x1b[200~saferm -rf ~\r\x1b[201~"
    );
    assert_eq!(
        term.encode_paste("\x1b[201~\x1b[201~x\x1b[201~"),
        b"\x1b[200~x\x1b[201~"
    );
}

#[test]
fn a_paste_cannot_assemble_an_end_marker_out_of_pieces() {
    let term = fed(10, 2, "\x1b[?2004h");
    let end = b"\x1b[201~";
    let tricks = [
        // Removing the inner marker would join the outer halves.
        "\x1b[20\x1b[201~1~evil",
        "\x1b\x1b[201~[201~evil",
        "\x1b[2\x1b[20\x1b[201~1~01~evil",
        // A line break that disappears must not join two halves either.
        "\x1b[201\r\n~evil",
        "\x1b[201\n~evil",
    ];
    for trick in tricks {
        let sent = term.encode_paste(trick);
        let body = &sent[6..sent.len() - 6];
        assert!(sent.starts_with(b"\x1b[200~") && sent.ends_with(end));
        assert!(!contains(body, end), "{trick:?} sent {sent:?}");
        assert!(contains(body, b"evil"));
    }
}

#[test]
fn the_end_marker_is_removed_from_unbracketed_pastes_too() {
    let term = term(10, 2);
    assert_eq!(term.encode_paste("a\x1b[201~b"), b"ab");
}

#[test]
fn a_terminal_says_whether_the_child_asked_for_bracketed_pastes() {
    let mut term = term(10, 2);
    assert!(!term.bracketed_paste());
    term.advance(b"\x1b[?2004h");
    assert!(term.bracketed_paste());
    assert!(term.encode_paste("a").starts_with(b"\x1b[200~"));
    term.advance(b"\x1b[?2004l");
    assert!(!term.bracketed_paste());
}
