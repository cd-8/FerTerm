use super::*;
use crate::{Progress, ProgressState};

/// What a new terminal says about progress after `input`.
fn progress(input: &str) -> Option<Progress> {
    fed(20, 2, input).progress()
}

fn at_percent(state: ProgressState, percent: u8) -> Option<Progress> {
    Some(Progress { state, percent })
}

#[test]
fn there_is_no_progress_until_a_program_reports_some() {
    assert_eq!(term(20, 2).progress(), None);
}

#[test]
fn each_state_is_reported() {
    assert_eq!(
        progress("\x1b]9;4;1;42\x07"),
        at_percent(ProgressState::Normal, 42)
    );
    assert_eq!(
        progress("\x1b]9;4;2;30\x07"),
        at_percent(ProgressState::Error, 30)
    );
    assert_eq!(
        progress("\x1b]9;4;3\x07"),
        at_percent(ProgressState::Indeterminate, 0)
    );
    assert_eq!(
        progress("\x1b]9;4;4;80\x07"),
        at_percent(ProgressState::Paused, 80)
    );
}

#[test]
fn a_report_ends_with_either_terminator() {
    assert_eq!(
        progress("\x1b]9;4;1;7\x1b\\"),
        at_percent(ProgressState::Normal, 7)
    );
}

#[test]
fn state_zero_takes_the_progress_away() {
    let mut term = fed(20, 2, "\x1b]9;4;1;50\x07");
    assert!(term.progress().is_some());
    term.advance(b"\x1b]9;4;0\x07");
    assert_eq!(term.progress(), None);

    // Whatever else the report says.
    term.advance(b"\x1b]9;4;2;60\x07\x1b]9;4;0;77\x07");
    assert_eq!(term.progress(), None);
}

#[test]
fn a_percent_over_a_hundred_is_a_hundred() {
    assert_eq!(
        progress("\x1b]9;4;1;100\x07"),
        at_percent(ProgressState::Normal, 100)
    );
    assert_eq!(
        progress("\x1b]9;4;1;101\x07"),
        at_percent(ProgressState::Normal, 100)
    );
    assert_eq!(
        progress("\x1b]9;4;2;250\x07"),
        at_percent(ProgressState::Error, 100)
    );
    assert_eq!(
        progress("\x1b]9;4;1;99999999999999999999999\x07"),
        at_percent(ProgressState::Normal, 100)
    );
}

#[test]
fn a_percent_left_out_is_zero() {
    assert_eq!(
        progress("\x1b]9;4;1\x07"),
        at_percent(ProgressState::Normal, 0)
    );
    assert_eq!(
        progress("\x1b]9;4;1;\x07"),
        at_percent(ProgressState::Normal, 0)
    );
    assert_eq!(
        progress("\x1b]9;4;1;0\x07"),
        at_percent(ProgressState::Normal, 0)
    );
}

#[test]
fn an_error_or_a_pause_without_a_percent_keeps_the_one_before() {
    let mut term = fed(20, 2, "\x1b]9;4;1;40\x07\x1b]9;4;2\x07");
    assert_eq!(term.progress(), at_percent(ProgressState::Error, 40));
    term.advance(b"\x1b]9;4;4;0\x07");
    assert_eq!(term.progress(), at_percent(ProgressState::Paused, 40));
    term.advance(b"\x1b]9;4;2;70\x07");
    assert_eq!(term.progress(), at_percent(ProgressState::Error, 70));
    term.advance(b"\x1b]9;4;4\x07");
    assert_eq!(term.progress(), at_percent(ProgressState::Paused, 70));

    // Normal progress says what it says, zero included.
    term.advance(b"\x1b]9;4;1;0\x07");
    assert_eq!(term.progress(), at_percent(ProgressState::Normal, 0));
}

#[test]
fn indeterminate_progress_keeps_the_percent_known() {
    let term = fed(20, 2, "\x1b]9;4;1;40\x07\x1b]9;4;3;90\x07");
    assert_eq!(
        term.progress(),
        at_percent(ProgressState::Indeterminate, 40)
    );
}

#[test]
fn nothing_is_known_after_the_progress_was_taken_away() {
    let term = fed(20, 2, "\x1b]9;4;1;40\x07\x1b]9;4;0\x07\x1b]9;4;2\x07");
    assert_eq!(term.progress(), at_percent(ProgressState::Error, 0));
}

#[test]
fn a_report_that_is_not_understood_is_ignored() {
    for report in [
        "\x1b]9;4\x07",
        "\x1b]9;4;\x07",
        "\x1b]9;4;5;10\x07",
        "\x1b]9;4;x\x07",
        "\x1b]9;4;-1\x07",
        "\x1b]9;4;1;ab\x07",
        "\x1b]9;4;1;-5\x07",
        "\x1b]9;4;1;5%\x07",
        "\x1b]9;4;1;1.5\x07",
        "\x1b]9;4;99999999999999999999\x07",
        "\x1b]9;4;+1;10\x07",
        "\x1b]9;4;1 ;10\x07",
        "\x1b]4;1;10\x07",
        "\x1b]9;5;1;10\x07",
        "\x1b]9;hello\x07",
        "\x1b]9;4;1;10",
    ] {
        let mut term = fed(20, 2, "\x1b]9;4;2;20\x07");
        term.advance(report.as_bytes());
        assert_eq!(
            term.progress(),
            at_percent(ProgressState::Error, 20),
            "{report:?}"
        );
    }
}

#[test]
fn what_follows_the_percent_is_ignored() {
    assert_eq!(
        progress("\x1b]9;4;1;50;more;and;more\x07"),
        at_percent(ProgressState::Normal, 50)
    );
}

#[test]
fn a_report_in_pieces_is_taken_once_complete() {
    let mut term = term(20, 2);
    term.advance(b"\x1b]9;4;1;5");
    assert_eq!(term.progress(), None);
    term.advance(b"0");
    assert_eq!(term.progress(), None);
    term.advance(b"\x1b\\");
    assert_eq!(term.progress(), at_percent(ProgressState::Normal, 50));
}

#[test]
fn a_full_reset_takes_the_progress_away() {
    let mut term = fed(20, 2, "\x1b]9;4;1;50\x07");
    term.advance(b"\x1bc");
    assert_eq!(term.progress(), None);

    // What was known before does not come back.
    term.advance(b"\x1b]9;4;2\x07");
    assert_eq!(term.progress(), at_percent(ProgressState::Error, 0));
}

#[test]
fn a_report_prints_nothing_and_is_not_answered_or_taken_for_a_title() {
    let mut term = fed(20, 2, "\x1b]2;title\x07abc");
    term.advance(b"\x1b]9;4;1;30\x07");
    assert_eq!(term.title(), "title");
    assert_eq!(lines(&term), ["abc", ""]);
    assert_eq!(at(&term), (3, 0));
    assert_eq!(term.take_replies(), b"");
    assert!(!term.take_bell());
    assert_eq!(term.working_directory(), None);
}

#[test]
fn other_commands_of_the_same_number_leave_the_progress_alone() {
    let mut term = fed(20, 2, "\x1b]9;4;1;30\x07");
    term.advance(b"\x1b]9;a message for you\x07\x1b]9;1;100\x07\x1b]9;9;C:\\x\x07\x1b]9\x07");
    assert_eq!(term.progress(), at_percent(ProgressState::Normal, 30));
}
