use super::*;

/// The directory a new terminal has been told it is in by `input`.
fn directory(input: &str) -> Option<String> {
    fed(20, 2, input).working_directory().map(str::to_string)
}

/// Checks that a terminal that was told it is in `/good` stays there when it
/// is sent `report`.
fn assert_ignored(report: &[u8]) {
    let mut term = fed(20, 2, "\x1b]7;file:///good\x07");
    term.advance(report);
    assert_eq!(
        term.working_directory(),
        Some("/good"),
        "{:?}",
        String::from_utf8_lossy(report)
    );
}

#[test]
fn there_is_no_working_directory_until_the_shell_reports_one() {
    assert_eq!(term(20, 2).working_directory(), None);
}

#[test]
fn a_file_url_reports_its_path_whatever_the_host() {
    assert_eq!(
        directory("\x1b]7;file:///home/me\x07").as_deref(),
        Some("/home/me")
    );
    assert_eq!(
        directory("\x1b]7;file://pc/home/me\x07").as_deref(),
        Some("/home/me")
    );
    assert_eq!(
        directory("\x1b]7;file://localhost/home/me\x07").as_deref(),
        Some("/home/me")
    );
    assert_eq!(directory("\x1b]7;file://pc/\x07").as_deref(), Some("/"));
}

#[test]
fn a_windows_path_in_a_file_url_is_given_as_it_is_written() {
    assert_eq!(
        directory("\x1b]7;file://pc/C:/Users/me\x07").as_deref(),
        Some("/C:/Users/me")
    );
}

#[test]
fn the_scheme_may_be_written_in_any_case() {
    assert_eq!(
        directory("\x1b]7;FILE://pc/home\x07").as_deref(),
        Some("/home")
    );
    assert_eq!(
        directory("\x1b]7;File://pc/home\x07").as_deref(),
        Some("/home")
    );
}

#[test]
fn a_report_ends_with_either_terminator() {
    assert_eq!(directory("\x1b]7;file:///a\x07").as_deref(), Some("/a"));
    assert_eq!(directory("\x1b]7;file:///b\x1b\\").as_deref(), Some("/b"));
}

#[test]
fn the_path_is_percent_decoded() {
    let path = |url: &str| directory(&format!("\x1b]7;file://{url}\x07"));
    assert_eq!(path("/my%20dir").as_deref(), Some("/my dir"));
    assert_eq!(path("/caf%C3%A9").as_deref(), Some("/café"));
    assert_eq!(path("/caf%c3%a9").as_deref(), Some("/café"));
    assert_eq!(path("/%E4%B8%96%E7%95%8C").as_deref(), Some("/世界"));
    assert_eq!(path("/100%25").as_deref(), Some("/100%"));
    assert_eq!(path("/a%2Fb%3Bc%23d%3Fe").as_deref(), Some("/a/b;c#d?e"));
    // Characters that are not escaped are taken as they are.
    assert_eq!(path("/café 世界").as_deref(), Some("/café 世界"));
}

#[test]
fn a_percent_sign_that_starts_no_escape_is_a_percent_sign() {
    let path = |url: &str| directory(&format!("\x1b]7;file://{url}\x07"));
    assert_eq!(path("/a%zz").as_deref(), Some("/a%zz"));
    assert_eq!(path("/a%").as_deref(), Some("/a%"));
    assert_eq!(path("/a%4").as_deref(), Some("/a%4"));
    assert_eq!(path("/a%4g").as_deref(), Some("/a%4g"));
    // The first percent sign starts nothing, and the second starts an escape.
    assert_eq!(path("/a%%41").as_deref(), Some("/a%A"));
}

#[test]
fn semicolons_in_a_path_belong_to_it() {
    assert_eq!(
        directory("\x1b]7;file:///a;b;;c\x07").as_deref(),
        Some("/a;b;;c")
    );
    assert_eq!(
        directory("\x1b]9;9;\"C:\\a;b\"\x07").as_deref(),
        Some("C:\\a;b")
    );
}

#[test]
fn a_report_in_pieces_is_taken_once_complete() {
    let mut term = term(20, 2);
    term.advance(b"\x1b]7;file://pc/ho");
    assert_eq!(term.working_directory(), None);
    term.advance(b"me/caf%C");
    assert_eq!(term.working_directory(), None);
    term.advance(b"3%A9");
    assert_eq!(term.working_directory(), None);
    term.advance(b"\x1b\\");
    assert_eq!(term.working_directory(), Some("/home/café"));
}

#[test]
fn the_latest_report_is_the_one_kept() {
    let mut term = fed(20, 2, "\x1b]7;file:///one\x07");
    term.advance(b"\x1b]7;file:///two\x07");
    assert_eq!(term.working_directory(), Some("/two"));
    term.advance(b"\x1b]9;9;C:\\three\x07");
    assert_eq!(term.working_directory(), Some("C:\\three"));
    term.advance(b"\x1b]7;file:///four\x07");
    assert_eq!(term.working_directory(), Some("/four"));
}

#[test]
fn a_report_that_names_no_directory_is_ignored() {
    for report in [
        "\x1b]7\x07",
        "\x1b]7;\x07",
        "\x1b]7;file://\x07",
        "\x1b]7;file://pc\x07",
        "\x1b]7;file:\x07",
        "\x1b]7;/home/me\x07",
        "\x1b]7;home\x07",
        "\x1b]7;http://pc/home\x07",
        "\x1b]7;xfile://pc/home\x07",
        "\x1b]7;file:/home/me\x07",
        "\x1b]9;9\x07",
        "\x1b]9;9;\x07",
        "\x1b]9;9;\"\"\x07",
    ] {
        assert_ignored(report.as_bytes());
    }
}

#[test]
fn a_path_that_is_not_text_once_decoded_is_ignored() {
    assert_ignored(b"\x1b]7;file:///a%FFb\x07");
    // The first byte of a character, and no more of it.
    assert_ignored(b"\x1b]7;file:///a%C3\x07");
    assert_ignored(b"\x1b]7;file:///a%C3%28\x07");
    assert_ignored(b"\x1b]7;file:///a\xffb\x07");
    assert_ignored(b"\x1b]9;9;C:\\a\xffb\x07");
    assert_ignored(b"\x1b]9;9;\"C:\\\xc3\"\x07");
}

#[test]
fn a_path_with_a_control_character_is_ignored() {
    for escaped in [
        "%00", "%07", "%08", "%09", "%0A", "%0D", "%1B", "%7F", "%C2%9B",
    ] {
        assert_ignored(format!("\x1b]7;file:///a{escaped}b\x07").as_bytes());
    }
    // As the C1 character itself, written in UTF-8, in both forms.
    assert_ignored("\x1b]7;file:///a\u{9b}b\x07".as_bytes());
    assert_ignored("\x1b]9;9;C:\\a\u{9b}b\x07".as_bytes());
}

#[test]
fn a_report_too_long_to_have_arrived_whole_is_ignored() {
    // The terminal keeps a kilobyte of a command. What does not fit is lost
    // without a word, and a path with its end cut off is another path.
    let report = |path_length: usize| format!("\x1b]7;file:///{}\x07", "a".repeat(path_length));

    // The command is `7` and `file:///`, which come to 9 bytes, and then the
    // path, which is one more byte than the `a`s because of its first slash.
    assert_eq!(directory(&report(1014)).map(|path| path.len()), Some(1015));
    assert_eq!(directory(&report(1015)), None);
    assert_eq!(directory(&report(5000)), None);

    // Nor does the cut path take the place of one that was kept.
    assert_ignored(report(5000).as_bytes());
    assert_ignored(format!("\x1b]9;9;\"{}\"\x07", "a".repeat(2000)).as_bytes());

    // The terminal is itself again afterwards.
    let mut term = fed(20, 2, &report(5000));
    term.advance(b"\x1b]7;file:///short\x07");
    assert_eq!(term.working_directory(), Some("/short"));
}

#[test]
fn a_report_in_more_parts_than_are_kept_is_ignored() {
    // A path with semicolons in it comes in several parts, of which the
    // parser keeps 16, and loses what follows.
    let report = |semicolons: usize| format!("\x1b]7;file:///{}\x07", ";x".repeat(semicolons));
    assert_eq!(
        directory(&report(5)).as_deref(),
        Some("/;x;x;x;x;x"),
        "five semicolons"
    );
    assert_eq!(directory(&report(13)).map(|path| path.len()), Some(27));
    assert_ignored(report(20).as_bytes());
    assert_ignored(report(1000).as_bytes());
}

#[test]
fn the_conemu_form_gives_a_path_with_or_without_quotes() {
    let path = |report: &str| directory(&format!("\x1b]9;9;{report}\x07"));
    assert_eq!(path("\"C:\\Users\\me\"").as_deref(), Some("C:\\Users\\me"));
    assert_eq!(path("C:\\Users\\me").as_deref(), Some("C:\\Users\\me"));
    assert_eq!(
        path("\"C:\\Program Files\\x\"").as_deref(),
        Some("C:\\Program Files\\x")
    );
    assert_eq!(
        path("C:\\Program Files").as_deref(),
        Some("C:\\Program Files")
    );
    assert_eq!(
        path("\"\\\\wsl$\\Ubuntu\\home\\me\"").as_deref(),
        Some("\\\\wsl$\\Ubuntu\\home\\me")
    );
    assert_eq!(path("\"/home/me\"").as_deref(), Some("/home/me"));
    assert_eq!(path("\"C:\\caf\u{e9}\"").as_deref(), Some("C:\\caf\u{e9}"));
}

#[test]
fn the_conemu_form_is_not_percent_decoded() {
    assert_eq!(
        directory("\x1b]9;9;\"C:\\100%25\\a%20b\"\x07").as_deref(),
        Some("C:\\100%25\\a%20b")
    );
}

#[test]
fn a_report_prints_nothing_and_is_not_answered_or_taken_for_a_title() {
    let mut term = fed(20, 2, "\x1b]2;title\x07abc");
    term.advance(b"\x1b]7;file://pc/home/me\x07\x1b]9;9;\"C:\\me\"\x1b\\");
    assert_eq!(term.working_directory(), Some("C:\\me"));
    assert_eq!(term.title(), "title");
    assert_eq!(lines(&term), ["abc", ""]);
    assert_eq!(at(&term), (3, 0));
    assert_eq!(term.take_replies(), b"");
    assert!(!term.take_bell());
}

#[test]
fn a_full_reset_forgets_the_working_directory() {
    let mut term = fed(20, 2, "\x1b]7;file:///home/me\x07");
    term.advance(b"\x1bc");
    assert_eq!(term.working_directory(), None);

    term.advance(b"\x1b]7;file:///again\x07");
    assert_eq!(term.working_directory(), Some("/again"));
}

#[test]
fn what_the_shell_reports_does_not_grow_without_limit() {
    let mut term = term(20, 2);
    for _ in 0..200 {
        term.advance(b"\x1b]7;file:///");
        term.advance(&[b'a'; 4000]);
        term.advance(b"\x07");
    }
    assert_eq!(term.working_directory(), None);

    for _ in 0..200 {
        term.advance(b"\x1b]9;9;");
        for _ in 0..100 {
            term.advance(b";;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;");
        }
        term.advance(b"\x1b\\");
    }
    assert_eq!(term.working_directory(), None);
}
