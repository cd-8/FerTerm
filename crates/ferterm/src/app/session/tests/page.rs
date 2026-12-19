//! Tests of the page of settings as a session has it: the tab that shows
//! it, where keys and the mouse go in it, and what it asks for and is given.

use super::*;
use crate::app::mouse::{Event, Place};
use crate::app::settings_page::SettingChange;
use crate::config::{Literal, schemes};
use ferterm_core::{MouseButton, MouseKind};

const OPEN: Command = Command::OpenSettings;

/// A session that has the page open, in the tab it opened.
fn open_page() -> (Session, Shells) {
    let (mut session, shells) = session();
    session.execute(OPEN);
    (session, shells)
}

fn click(session: &mut Session, col: i32, row: i32) {
    let at = Place::new(col, row);
    let kind = MouseKind::Press(MouseButton::Left);
    session.mouse(
        Event {
            kind,
            at,
            clicks: 1,
        },
        NO_MODS,
    );
    let kind = MouseKind::Release(MouseButton::Left);
    session.mouse(
        Event {
            kind,
            at,
            clicks: 1,
        },
        NO_MODS,
    );
}

/// What the focused pane shows, as rows of text.
fn shown(session: &Session) -> Vec<String> {
    rows(pane(session))
}

fn has(session: &Session, text: &str) -> bool {
    shown(session).iter().any(|row| row.contains(text))
}

fn changes(session: &mut Session) -> Vec<SettingChange> {
    session.take_setting_changes()
}

#[test]
fn opening_the_page_adds_one_tab_called_settings_and_shows_it() {
    let (mut session, _shells) = session();
    let before = session.tab_titles().len();
    session.execute(OPEN);
    let (titles, active) = tabs(&mut session);
    assert_eq!(titles.len(), before + 1);
    assert_eq!(titles[active], "Settings");
    assert!(pane(&session).is_page());
    assert!(has(&session, "Settings"));
    assert!(has(&session, "Colours"));
    close(session);
}

#[test]
fn opening_it_again_shows_the_tab_it_has_and_makes_no_other() {
    let (mut session, _shells) = session();
    session.execute(OPEN);
    let page = session.tabs.focused().unwrap();
    let count = session.tab_titles().len();
    session.execute(Command::NewTab);
    assert!(!pane(&session).is_page());
    session.execute(OPEN);
    assert_eq!(session.tab_titles().len(), count + 1);
    assert_eq!(session.tabs.focused(), Some(page));
    session.execute(OPEN);
    assert_eq!(session.tab_titles().len(), count + 1);
    assert_eq!(session.tabs.focused(), Some(page));
    close(session);
}

#[test]
fn the_keys_for_it_are_the_chord_in_every_mode() {
    let (mut session, _shells) = session();
    for mode in [TO_NORMAL, Command::EnterMode(Mode::Visual)] {
        session.execute(mode);
        press(&mut session, "ctrl+,");
        assert!(pane(&session).is_page(), "{mode:?}");
    }
    // The page is open once, and the keys are its own: insert mode.
    assert_eq!(session.mode(), Mode::Insert);
    close(session);
}

#[test]
fn the_page_opens_in_insert_mode_so_that_its_keys_are_its_own() {
    let (mut session, _shells) = session();
    session.execute(TO_NORMAL);
    session.execute(OPEN);
    assert_eq!(session.mode(), Mode::Insert);
    close(session);
}

#[test]
fn the_keys_that_no_binding_takes_go_to_the_page_and_not_to_a_shell() {
    let (mut session, _shells) = open_page();
    press(&mut session, "ctrl+j ctrl+j");
    // Two sections on: Window.
    assert!(has(&session, "Settings"));
    assert!(has(&session, "columns"));
    assert!(!has(&session, "family"));
    close(session);
}

#[test]
fn what_is_typed_at_the_page_is_not_broadcast_to_the_shells() {
    let (mut session, shells) = session();
    session.execute(Command::NewTab);
    session.execute(Command::ToggleBroadcastAll);
    session.execute(OPEN);
    assert!(!session.is_broadcasting());
    assert!(!session.takes_text());
    press(&mut session, "/ x y z");
    session.select_tab(0);
    // Nothing that was typed at the page reached the first shell.
    assert!(!shown(&session).iter().any(|row| row.contains("xyz")));
    drop(shells);
    close(session);
}

#[test]
fn q_closes_the_tab_of_the_page() {
    let (mut session, _shells) = open_page();
    let count = session.tab_titles().len();
    press(&mut session, "q");
    assert_eq!(session.tab_titles().len(), count - 1);
    assert!(!pane(&session).is_page());
    close(session);
}

#[test]
fn ctrl_w_closes_it_as_it_does_any_tab() {
    let (mut session, _shells) = open_page();
    let count = session.tab_titles().len();
    press(&mut session, "ctrl+w");
    assert_eq!(session.tab_titles().len(), count - 1);
    close(session);
}

// --- What it asks for ---

#[test]
fn a_change_made_on_the_page_is_recorded_for_the_app_once() {
    let (mut session, _shells) = open_page();
    // Colours, Font, Window, Scrollback, Bell: `mode` is the first row.
    press(&mut session, "ctrl+j ctrl+j ctrl+j ctrl+j right");
    let change = SettingChange {
        table: "bell".to_owned(),
        key: "mode".to_owned(),
        to: Some(Literal::Text("visual".to_owned())),
    };
    assert_eq!(changes(&mut session), [change]);
    assert_eq!(changes(&mut session), []);
    close(session);
}

#[test]
fn a_setting_is_taken_out_of_the_file_by_a_change_with_no_value() {
    let (mut session, _shells) = open_page();
    session.set_settings_file(None, Ok(Some("[bell]\nmode = \"visual\"\n".to_owned())));
    press(&mut session, "ctrl+j ctrl+j ctrl+j ctrl+j delete");
    let change = SettingChange {
        table: "bell".to_owned(),
        key: "mode".to_owned(),
        to: None,
    };
    assert_eq!(changes(&mut session), [change]);
    close(session);
}

#[test]
fn the_page_is_given_the_file_when_it_opens_and_when_it_may_have_changed() {
    let (mut session, _shells) = session();
    // There is no page to give it to.
    assert!(!session.take_settings_wanted());
    session.settings_file_changed();
    assert!(!session.take_settings_wanted());
    session.execute(OPEN);
    assert!(session.take_settings_wanted());
    assert!(!session.take_settings_wanted());
    session.settings_file_changed();
    assert!(session.take_settings_wanted());
    close(session);
}

#[test]
fn what_the_page_is_given_of_the_file_is_what_it_shows() {
    let (mut session, _shells) = open_page();
    session.set_settings_file(
        Some("C:\\config\\ferterm.toml".to_owned()),
        Ok(Some("[font]\nsize = 18\n".to_owned())),
    );
    // The Font section, and `size`, which is its third row.
    press(&mut session, "ctrl+j down down");
    assert!(has(&session, "18"));
    assert!(has(&session, "[reset]"));
    session.set_settings_file(None, Ok(None));
    assert!(!has(&session, "[reset]"));
    close(session);
}

#[test]
fn a_change_that_cannot_be_written_is_told_on_the_page() {
    let (mut session, _shells) = open_page();
    session.setting_refused("cannot write the file: it is read-only");
    assert!(has(&session, "cannot write the file: it is read-only"));
    close(session);
}

#[test]
fn what_is_given_to_a_session_with_no_page_is_nowhere() {
    let (mut session, _shells) = session();
    session.set_settings_file(None, Ok(None));
    session.setting_refused("no page to say it on");
    assert_eq!(changes(&mut session), []);
    close(session);
}

#[test]
fn the_page_lists_the_bindings_the_session_has() {
    let (mut session, _shells) = open_page();
    let mut keymap = Keymap::new();
    keymap.bind(Mode::Insert, "f2", Command::NewTab).unwrap();
    session.set_keymap(keymap);
    // The sections: Keys is the one before the last.
    for _ in 0..13 {
        press(&mut session, "ctrl+j");
    }
    assert!(has(&session, "f2"));
    assert!(has(&session, "new_tab"));
    assert!(!has(&session, "ctrl+shift+space"));
    close(session);
}

#[test]
fn the_row_that_opens_the_file_asks_the_window_to_open_it() {
    let (mut session, _shells) = open_page();
    for _ in 0..13 {
        press(&mut session, "ctrl+j");
    }
    assert_eq!(session.take_window_requests(), []);
    press(&mut session, "enter");
    assert_eq!(
        session.take_window_requests(),
        [WindowRequest::OpenSettings]
    );
    close(session);
}

#[test]
fn the_rows_of_the_profile_form_run_its_commands() {
    let (mut session, _shells) = open_page();
    for _ in 0..14 {
        press(&mut session, "ctrl+j");
    }
    press(&mut session, "enter");
    // The form is a modal over the page.
    assert!(session.modal.is_some());
    close(session);
}

// --- The colour schemes ---

#[test]
fn the_window_is_shown_in_the_scheme_that_the_page_is_on_and_put_back_when_it_leaves() {
    let (mut session, _shells) = open_page();
    session.set_color_scheme(schemes::find("Nord").unwrap());
    assert_eq!(session.color_scheme().name, "Nord");
    // The first row is the setting, and the schemes follow it.
    press(&mut session, "down");
    assert_eq!(session.color_scheme().name, "Tabby Default");
    press(&mut session, "down down");
    assert_eq!(session.color_scheme().name, "Campbell");
    // Another section: it is the scheme in use again.
    press(&mut session, "ctrl+j");
    assert_eq!(session.color_scheme().name, "Nord");
    close(session);
}

#[test]
fn the_window_is_put_back_when_the_keyboard_leaves_the_page() {
    let (mut session, _shells) = open_page();
    press(&mut session, "down down");
    assert_ne!(session.color_scheme().name, "Tabby Default");
    session.execute(Command::NewTab);
    assert_eq!(session.color_scheme().name, "Tabby Default");
    session.execute(Command::PreviousTab);
    assert_ne!(session.color_scheme().name, "Tabby Default");
    close(session);
}

#[test]
fn a_scheme_that_is_chosen_on_the_page_is_kept_as_one_from_the_list_is() {
    let (mut session, _shells) = open_page();
    press(&mut session, "down down enter");
    let kept = session.take_kept_scheme().unwrap();
    assert_eq!(kept.name, "Tabby Default Light");
    assert_eq!(session.take_kept_scheme(), None);
    // It is in use, so the window stays in it and the page marks it.
    assert_eq!(session.color_scheme().name, "Tabby Default Light");
    assert!(session.take_settings_wanted());
    close(session);
}

#[test]
fn the_page_marks_the_scheme_that_the_session_is_told_is_in_use() {
    let (mut session, _shells) = open_page();
    session.set_color_scheme(schemes::find("Nord").unwrap());
    press(&mut session, "enter");
    assert_eq!(session.color_scheme().name, "Nord");
    let rows = shown(&session);
    let marked = rows.iter().find(|row| row.contains('\u{25cf}')).unwrap();
    assert!(marked.contains("Nord"), "{marked:?}");
    close(session);
}

// --- The mouse ---

#[test]
fn a_click_in_the_page_is_the_pages_and_marks_no_text() {
    let (mut session, _shells) = open_page();
    let rows = shown(&session);
    let row = rows.iter().position(|row| row.contains("Window")).unwrap();
    let col = rows[row].find("Window").unwrap();
    click(&mut session, col as i32, row as i32);
    assert!(has(&session, "columns"));
    assert!(session.mouse.marked.is_none());
    close(session);
}

#[test]
fn the_wheel_scrolls_the_page_and_not_the_scrollback() {
    let (mut session, _shells) = open_page();
    let before = shown(&session);
    session.wheel(Place::new(40, 10), -2.0, NO_MODS);
    assert_ne!(shown(&session), before);
    session.wheel(Place::new(40, 10), 20.0, NO_MODS);
    assert_eq!(shown(&session), before);
    close(session);
}

#[test]
fn the_pointer_over_the_page_is_the_arrow() {
    let (mut session, _shells) = open_page();
    let shape = session.pointer_shape(Place::new(30, 10), NO_MODS);
    assert_eq!(shape, crate::app::mouse::PointerShape::Arrow);
    close(session);
}

// --- What becomes of the tab ---

#[test]
fn the_tab_of_the_page_is_not_written_down_and_is_not_opened_again() {
    let (mut session, _shells) = open_page();
    session.set_remembering(true);
    let saved = session.remembered(None);
    // Only the tab of the shell is held.
    assert_eq!(saved.tabs.len(), 1);
    press(&mut session, "q");
    session.execute(Command::ReopenClosedTab);
    assert_eq!(session.tab_titles().len(), 1);
    close(session);
}

#[test]
fn a_tab_that_is_made_like_the_page_is_a_tab_of_the_usual_shell() {
    let (mut session, _shells) = open_page();
    let count = session.tab_titles().len();
    session.execute(Command::DuplicateTab);
    assert_eq!(session.tab_titles().len(), count + 1);
    assert!(!pane(&session).is_page());
    close(session);
}

#[test]
fn a_pane_can_be_split_off_the_page() {
    let (mut session, _shells) = open_page();
    session.execute(Command::Split(Right));
    assert!(!pane(&session).is_page());
    // The page is still there, beside the shell, with the room it has left.
    let pages = session
        .panes
        .iter_mut()
        .filter(|pane| pane.is_page())
        .count();
    assert_eq!(pages, 1);
    close(session);
}

#[test]
fn commands_that_need_a_shell_say_so_of_the_page() {
    let (mut session, _shells) = open_page();
    session.execute(Command::RestartPane);
    assert!(
        session
            .overlay()
            .notice
            .iter()
            .any(|line| line.contains("no program"))
    );
    session.execute(Command::ToggleRecording);
    assert!(
        session
            .overlay()
            .notice
            .iter()
            .any(|line| line.contains("shows the settings"))
    );
    close(session);
}

#[test]
fn the_page_follows_the_size_of_its_pane() {
    let (mut session, _shells) = open_page();
    resize(&mut session, Size::new(40, 12));
    let rows = shown(&session);
    assert_eq!(rows.len(), 12);
    assert!(rows.iter().all(|row| row.chars().count() <= 40));
    close(session);
}
