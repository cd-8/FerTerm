//! Tests of what the commands for the window come to in a session: nothing
//! that the session shows, and a request that the window takes.

use super::modal::{nothing_is_up, patches};
use super::*;

const ALWAYS_ON_TOP: Command = Command::ToggleAlwaysOnTop;
const FULLSCREEN: Command = Command::ToggleFullscreen;
const NEW_WINDOW: Command = Command::NewWindow;
const OPEN_SETTINGS: Command = Command::OpenSettings;

#[test]
fn a_session_that_has_been_asked_nothing_asks_nothing_of_the_window() {
    let (mut session, _shells) = session();
    assert_eq!(session.take_window_requests(), []);
    session.execute(Command::NewTab);
    session.key_press(Key::Char('a'), NO_MODS);
    assert_eq!(session.take_window_requests(), []);
    close(session);
}

#[test]
fn each_command_for_the_window_is_a_request_of_its_own() {
    let (mut session, _shells) = session();
    for (command, request) in [
        (ALWAYS_ON_TOP, WindowRequest::ToggleAlwaysOnTop),
        (FULLSCREEN, WindowRequest::ToggleFullscreen),
        (NEW_WINDOW, WindowRequest::NewWindow),
        (OPEN_SETTINGS, WindowRequest::OpenSettings),
    ] {
        session.execute(command);
        assert_eq!(session.take_window_requests(), [request], "{command:?}");
    }
    close(session);
}

#[test]
fn what_was_asked_is_given_once_and_in_the_order_it_was_asked() {
    let (mut session, _shells) = session();
    session.execute(FULLSCREEN);
    session.execute(NEW_WINDOW);
    session.execute(FULLSCREEN);
    session.execute(ALWAYS_ON_TOP);
    assert_eq!(
        session.take_window_requests(),
        [
            WindowRequest::ToggleFullscreen,
            WindowRequest::NewWindow,
            WindowRequest::ToggleFullscreen,
            WindowRequest::ToggleAlwaysOnTop,
        ]
    );
    // Taken, they are gone: the window is not asked twice.
    assert_eq!(session.take_window_requests(), []);
    session.execute(NEW_WINDOW);
    assert_eq!(session.take_window_requests(), [WindowRequest::NewWindow]);
    close(session);
}

/// The keys of the window are the same in every mode, and ask for what
/// their commands do.
#[test]
fn the_keys_for_the_window_ask_for_it_in_every_mode() {
    let (mut session, _shells) = session();
    for mode in [
        Command::EnterMode(Mode::Insert),
        TO_NORMAL,
        Command::EnterMode(Mode::Visual),
    ] {
        session.execute(mode);
        press(&mut session, "f11");
        assert_eq!(
            session.take_window_requests(),
            [WindowRequest::ToggleFullscreen],
            "{mode:?}"
        );
        press(&mut session, "ctrl+shift+n");
        assert_eq!(
            session.take_window_requests(),
            [WindowRequest::NewWindow],
            "{mode:?}"
        );
        press(&mut session, "ctrl+,");
        assert_eq!(
            session.take_window_requests(),
            [WindowRequest::OpenSettings],
            "{mode:?}"
        );
    }
    close(session);
}

/// What the window is asked is no change to what the session shows: the
/// mode, the tabs and the panes stay as they were, and nothing is typed.
#[test]
fn a_request_of_the_window_changes_nothing_in_the_session() {
    let (mut session, _shells) = session_in(SMALL);
    session.execute(Command::Split(Right));
    session.execute(TO_NORMAL);
    let before = (tabs(&mut session), drawn(&mut session), session.mode());
    session.take_changed();
    for command in [ALWAYS_ON_TOP, FULLSCREEN, NEW_WINDOW] {
        session.execute(command);
        let after = (tabs(&mut session), drawn(&mut session), session.mode());
        assert_eq!(after, before, "{command:?}");
        assert!(!session.is_over(), "{command:?}");
    }
    close(session);
}

/// The command without keys is found in the list of commands by what it
/// does, and run from there.
#[test]
fn the_command_without_keys_is_run_from_the_palette() {
    let (mut session, _shells) = session();
    press(&mut session, "ctrl+shift+p");
    session.type_text("toggle_always");
    press(&mut session, "enter");
    assert_eq!(
        session.take_window_requests(),
        [WindowRequest::ToggleAlwaysOnTop]
    );
    // The list is gone, and the mode is where it was.
    assert_eq!(session.mode(), Mode::Insert);
    assert!(nothing_is_up(&mut session));
    close(session);
}

/// Each of the three is in the list, with what it does and the keys it has.
#[test]
fn the_palette_lists_the_commands_for_the_window_with_their_keys() {
    for (command, keys) in [
        (ALWAYS_ON_TOP, None),
        (FULLSCREEN, Some("f11")),
        (NEW_WINDOW, Some("ctrl+shift+n")),
    ] {
        let (mut session, _shells) = session();
        press(&mut session, "ctrl+shift+p");
        session.type_text(command.name());
        let rows = patches(&mut session);
        let row = rows
            .iter()
            .find(|row| row.trim_start().starts_with(command.name()))
            .unwrap_or_else(|| panic!("{} is not listed: {rows:?}", command.name()));
        // What the description is cut to is the window's to say. Of the
        // description, what comes first is there.
        let start: String = command.description().chars().take(20).collect();
        assert!(row.contains(&start), "{row}");
        if let Some(keys) = keys {
            assert!(row.contains(keys), "{row}");
        }
        close(session);
    }
}
