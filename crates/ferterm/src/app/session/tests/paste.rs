//! Tests of what a session does with text that is pasted: leaving off what
//! is at its end, asking before several lines are run at a shell at once,
//! and the keys that paste.

use super::modal::nothing_is_up;
use super::*;
use crate::config::{Bell, CursorStyle, Paste};

/// What a session asks of the user, as the line over the bottom of its
/// pane, if there is one.
fn question(session: &mut Session) -> Option<String> {
    session.overlay().prompt.clone()
}

/// Has the session paste as `trim` and `warn` say.
fn paste_as(session: &mut Session, trim_trailing_whitespace: bool, warn_on_multiline: bool) {
    let paste = Paste {
        warn_on_multiline,
        trim_trailing_whitespace,
    };
    session.set_signals(Bell::default(), CursorStyle::default(), paste);
}

/// What the focused pane's screen has on it, as text.
fn on_screen(session: &Session) -> String {
    screen(pane(session))
}

const ASKS_FOR_TWO: &str = "Paste 2 lines? Enter to paste, Esc to cancel";

#[test]
fn a_paste_of_one_line_is_sent_at_once_without_what_ends_it() {
    let (mut session, shells) = session();
    clipboard::set_text("echo one-81  \r\n\r\n").unwrap();
    session.execute(Command::Paste);
    assert_eq!(question(&mut session), None);
    // The line break at the end of it was left off, so the command waits
    // for a key of the user's own to run.
    assert!(!on_screen(&session).contains("one-81\r"));
    press(&mut session, "enter");
    wait_for_line(&mut session, &shells, "one-81");
    close(session);
}

#[test]
fn a_paste_is_sent_whole_when_it_is_set_not_to_be_trimmed() {
    let (mut session, shells) = session();
    paste_as(&mut session, false, true);
    clipboard::set_text("echo whole-82\r\n").unwrap();
    session.execute(Command::Paste);
    // Its line break runs the command, with no key of the user's.
    wait_for_line(&mut session, &shells, "whole-82");
    close(session);
}

#[test]
fn a_paste_of_nothing_but_blanks_is_not_sent_and_leaves_the_mode_alone() {
    let (mut session, _shells) = session();
    press(&mut session, "ctrl+shift+space");
    clipboard::set_text(" \t\r\n\r\n").unwrap();
    press(&mut session, "p");
    assert_eq!(session.mode(), Mode::Normal);
    assert_eq!(question(&mut session), None);
    close(session);
}

#[test]
fn a_paste_of_several_lines_asks_first_and_enter_sends_it() {
    let (mut session, shells) = session();
    clipboard::set_text("echo many-83\r\necho many-84\r\n").unwrap();
    session.execute(Command::Paste);
    assert_eq!(question(&mut session).as_deref(), Some(ASKS_FOR_TWO));
    // Nothing has reached the shell, and keys other than the two answers
    // are not typed to it either.
    press(&mut session, "x");
    assert_eq!(question(&mut session).as_deref(), Some(ASKS_FOR_TWO));
    session.type_text("typed");
    assert_eq!(question(&mut session).as_deref(), Some(ASKS_FOR_TWO));

    press(&mut session, "enter");
    assert!(nothing_is_up(&mut session));
    assert_eq!(session.mode(), Mode::Insert);
    press(&mut session, "enter");
    wait_for_line(&mut session, &shells, "many-83");
    wait_for_line(&mut session, &shells, "many-84");
    assert!(!on_screen(&session).contains("typed"));
    close(session);
}

#[test]
fn escape_answers_the_question_with_a_no_and_nothing_is_sent() {
    let (mut session, shells) = session();
    clipboard::set_text("echo many-85\r\necho many-86").unwrap();
    session.execute(Command::Paste);
    assert_eq!(question(&mut session).as_deref(), Some(ASKS_FOR_TWO));
    press(&mut session, "esc");
    assert!(nothing_is_up(&mut session));
    assert_eq!(question(&mut session), None);

    // The keys are the shell's again, and it has had none of the paste.
    type_line(&mut session, "echo after-87");
    wait_for_line(&mut session, &shells, "after-87");
    let screen = on_screen(&session);
    assert!(
        !screen.contains("many-85") && !screen.contains("many-86"),
        "{screen}"
    );
    close(session);
}

#[test]
fn the_question_is_asked_from_normal_mode_too_and_yes_goes_to_insert_mode() {
    let (mut session, _shells) = session();
    press(&mut session, "ctrl+shift+space");
    clipboard::set_text("a\r\nb").unwrap();
    press(&mut session, "p");
    assert_eq!(question(&mut session).as_deref(), Some(ASKS_FOR_TWO));
    assert_eq!(session.mode(), Mode::Normal);
    press(&mut session, "enter");
    assert_eq!(session.mode(), Mode::Insert);
    close(session);
}

#[test]
fn the_number_of_lines_is_in_the_question() {
    let (mut session, _shells) = session();
    clipboard::set_text("a\nb\r\nc\rd\n\n").unwrap();
    session.execute(Command::Paste);
    assert_eq!(
        question(&mut session).as_deref(),
        Some("Paste 4 lines? Enter to paste, Esc to cancel")
    );
    close(session);
}

#[test]
fn several_lines_are_not_asked_about_when_it_is_set_not_to() {
    let (mut session, shells) = session();
    paste_as(&mut session, true, false);
    clipboard::set_text("echo many-88\r\necho many-89").unwrap();
    session.execute(Command::Paste);
    assert_eq!(question(&mut session), None);
    press(&mut session, "enter");
    wait_for_line(&mut session, &shells, "many-88");
    wait_for_line(&mut session, &shells, "many-89");
    close(session);
}

#[test]
fn a_shell_that_asked_for_bracketed_paste_is_not_asked_about() {
    let (mut session, _shells) = session();
    pane_mut(&mut session)
        .terminal_mut()
        .advance(b"\x1b[?2004h");
    clipboard::set_text("a\r\nb").unwrap();
    session.execute(Command::Paste);
    assert_eq!(question(&mut session), None);
    // And when it asks no more, it is asked about again.
    pane_mut(&mut session)
        .terminal_mut()
        .advance(b"\x1b[?2004l");
    session.execute(Command::Paste);
    assert_eq!(question(&mut session).as_deref(), Some(ASKS_FOR_TWO));
    close(session);
}

#[test]
fn a_paste_to_several_shells_is_asked_about_if_any_of_them_has_not_asked_for_bracketed_paste() {
    let (mut session, _shells) = session();
    session.execute(Command::Split(Right));
    press(&mut session, "ctrl+shift+i");
    assert!(session.is_broadcasting());
    clipboard::set_text("a\r\nb").unwrap();

    // Only the pane that has the keyboard has asked.
    pane_mut(&mut session)
        .terminal_mut()
        .advance(b"\x1b[?2004h");
    session.execute(Command::Paste);
    assert_eq!(question(&mut session).as_deref(), Some(ASKS_FOR_TWO));
    press(&mut session, "esc");

    // Both have.
    pane_of(&mut session, 0)
        .terminal_mut()
        .advance(b"\x1b[?2004h");
    session.execute(Command::Paste);
    assert_eq!(question(&mut session), None);
    close(session);
}

#[test]
fn shift_insert_pastes_in_insert_mode_as_the_chord_that_is_bound_to_it_does() {
    let (mut session, shells) = session();
    clipboard::set_text("echo inserted-90").unwrap();
    press(&mut session, "shift+insert");
    assert_eq!(session.mode(), Mode::Insert);
    press(&mut session, "enter");
    wait_for_line(&mut session, &shells, "inserted-90");
    close(session);
}

#[test]
fn the_settings_of_a_paste_given_to_a_running_session_are_the_next_paste_s() {
    let (mut session, _shells) = session();
    clipboard::set_text("a\r\nb").unwrap();
    session.execute(Command::Paste);
    assert_eq!(question(&mut session).as_deref(), Some(ASKS_FOR_TWO));
    press(&mut session, "esc");

    paste_as(&mut session, true, false);
    session.execute(Command::Paste);
    assert_eq!(question(&mut session), None);
    close(session);
}
