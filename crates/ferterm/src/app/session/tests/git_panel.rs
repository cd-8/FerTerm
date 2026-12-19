//! Tests of what the session has to do with the git panel.

use super::*;
use crate::command::Direction::{Left, Right};

fn press(chord: &str) -> KeyPress {
    chord.parse().unwrap()
}

#[test]
fn the_keyboard_goes_on_to_the_panel_from_the_last_pane_only() {
    let (mut session, _shells) = session();
    session.execute(Command::Split(Right));
    session.execute(Command::FocusPane(Left));
    assert_eq!(session.take_window_requests(), []);
    session.execute(Command::FocusPane(Right));
    assert_eq!(session.take_window_requests(), []);
    session.execute(Command::FocusPane(Right));
    assert_eq!(
        session.take_window_requests(),
        [WindowRequest::FocusGitPanel]
    );
    close(session);
}

#[test]
fn a_press_in_the_panel_is_the_command_it_is_bound_to_and_types_nothing() {
    let (mut session, _shells) = session();
    let toggle = Some(Command::ToggleGitPanel);
    assert_eq!(session.command_of(press("ctrl+shift+g")), toggle);
    assert_eq!(
        session.command_of(press("alt+h")),
        Some(Command::FocusPane(Left))
    );
    assert_eq!(session.command_of(press("alt+x")), None);
    // Whatever mode the session is in.
    session.execute(Command::EnterMode(Mode::Normal));
    assert_eq!(session.command_of(press("ctrl+shift+g")), toggle);
    close(session);
}
