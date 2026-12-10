//! Tests of what a session takes up of settings that change while it runs.

use super::super::super::recordings::tests::TempDir;
use super::*;

#[test]
fn keys_that_the_new_keymap_binds_run_what_it_says_and_the_old_ones_are_the_shells() {
    let (mut session, _shells) = session();
    let mut keymap = Keymap::new();
    keymap.bind(Mode::Insert, "f2", Command::NewTab).unwrap();
    keymap.bind(Mode::Insert, "f3", TO_NORMAL).unwrap();

    // The built-in keys are bound until the session is given another keymap.
    press(&mut session, "ctrl+shift+space");
    assert_eq!(session.mode(), Mode::Normal);
    press(&mut session, "i");
    assert_eq!(session.mode(), Mode::Insert);

    session.set_keymap(keymap);
    press(&mut session, "ctrl+shift+space");
    // Not bound any more, so the key is the shell's and the mode is as it
    // was.
    assert_eq!(session.mode(), Mode::Insert);
    press(&mut session, "f3");
    assert_eq!(session.mode(), Mode::Normal);
    // Normal mode has no bindings in the new keymap: no key does anything.
    press(&mut session, "i");
    assert_eq!(session.mode(), Mode::Normal);
    close(session);
}

#[test]
fn a_key_sequence_that_was_half_typed_is_forgotten_with_the_old_keymap() {
    let (mut session, _shells) = session();
    session.execute(Command::NewTab);
    session.select_tab(0);
    press(&mut session, "ctrl+shift+space");
    // `g t` is the next tab in normal mode.
    press(&mut session, "g t");
    assert_eq!(session.active_tab(), 1);
    session.select_tab(0);
    press(&mut session, "g");
    session.set_keymap(Keymap::default());
    press(&mut session, "t");
    assert_eq!(session.active_tab(), 0);
    press(&mut session, "g t");
    assert_eq!(session.active_tab(), 1);
    close(session);
}

#[test]
fn a_session_given_a_keymap_keeps_its_panes_its_mode_and_what_they_show() {
    let (mut session, _shells) = three_panes();
    press(&mut session, "ctrl+shift+space");
    let before = (
        drawn(&mut session),
        session.overlay().clone(),
        session.mode(),
    );
    session.set_keymap(Keymap::default());
    let after = (
        drawn(&mut session),
        session.overlay().clone(),
        session.mode(),
    );
    assert_eq!(before, after);
    close(session);
}

#[test]
fn panes_opened_after_new_spawning_are_started_that_way_and_open_ones_go_on() {
    let (mut session, shells) = session();
    type_line(&mut session, "echo before-1");
    wait_for_line(&mut session, &shells, "before-1");

    let (spawn, others) = spawner();
    others.fail();
    session.set_spawn(spawn);
    // A new tab is started by the new spawn, which cannot start a shell.
    session.execute(Command::NewTab);
    assert_eq!(session.tab_titles().len(), 1);
    assert_eq!(session.panes.next_id(), PaneId(1));

    // The shell that is open is the old one's, which goes on.
    type_line(&mut session, "echo after-2");
    wait_for_line(&mut session, &shells, "after-2");
    close(session);

    // A spawn that works makes the pane.
    let (mut session, _shells) = session_in(GRID);
    let (spawn, _others) = spawner();
    session.set_spawn(spawn);
    session.execute(Command::NewTab);
    assert_eq!(session.tab_titles().len(), 2);
    close(session);
}

#[test]
fn the_labels_of_hint_mode_are_made_of_the_alphabet_a_session_is_last_given() {
    let (mut session, _shells) = session();
    print(&mut session, FOUND_TWO);
    press(&mut session, "ctrl+shift+f");
    assert_eq!(super::modal::patches(&mut session), ["a", "s"]);
    press(&mut session, "esc");

    session.set_hint_alphabet("jk");
    press(&mut session, "ctrl+shift+f");
    assert_eq!(super::modal::patches(&mut session), ["j", "k"]);
    press(&mut session, "esc");
    close(session);
}

/// A line with an address and a path on it, which hint mode labels twice.
const FOUND_TWO: &str = "see https://example.com/E0425 and src/main.rs:12:5\r\n";

#[test]
fn recordings_are_made_in_the_folder_a_session_is_last_given() {
    let (mut session, shells) = session();
    let (first, second) = (
        TempDir::missing("settings-first"),
        TempDir::missing("settings-second"),
    );
    session.set_recordings(first.recordings());
    session.set_recordings(second.recordings());
    press(&mut session, "ctrl+shift+r");
    type_line(&mut session, "echo recorded-5");
    wait_for_line(&mut session, &shells, "recorded-5");
    press(&mut session, "ctrl+shift+r");
    assert_eq!(second.names().len(), 1);
    assert!(!first.0.exists());
    close(session);
}

#[test]
fn the_font_size_of_the_settings_is_the_size_now_and_the_one_to_reset_to() {
    let (mut session, _shells) = session();
    session.execute(Command::IncreaseFontSize);
    assert_eq!(session.font_px(), FONT_PX + 1.0);

    session.set_usual_font_px(20.0);
    assert_eq!(session.font_px(), 20.0);
    session.execute(Command::DecreaseFontSize);
    assert_eq!(session.font_px(), 19.0);
    session.execute(Command::ResetFontSize);
    assert_eq!(session.font_px(), 20.0);

    // Within the sizes that text can be set to, as in the file.
    session.set_usual_font_px(500.0);
    assert_eq!(session.font_px(), *config::Font::SIZES.end());
    session.set_usual_font_px(1.0);
    assert_eq!(session.font_px(), *config::Font::SIZES.start());
    close(session);
}
