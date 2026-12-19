//! Tests of what the session has to do with the git panel.

use std::fs;
use std::path::{Path, PathBuf};

use super::*;
use crate::app::recordings::tests::TempDir;
use crate::command::Direction::{Down, Left, Right};

/// The cells of the panes in a tab that has a git panel, where they have
/// `GRID` in any other.
const BESIDE: Size = Size::new(44, 24);

/// A session that knows its cells beside a git panel, and two directories
/// with a repository each, the first of which its pane is in.
fn session_in_repository() -> (Session, Shells, TempDir, [PathBuf; 2]) {
    let dir = TempDir::missing("git-panel");
    let repositories = ["one", "two"].map(|name| dir.0.join(name));
    for repository in &repositories {
        fs::create_dir_all(repository.join(".git")).unwrap();
    }
    let (mut session, shells) = session();
    session.resize(GRID, BESIDE);
    enter(&mut session, &repositories[0]);
    (session, shells, dir, repositories)
}

/// Has the focused pane say that it is in `directory`.
fn enter(session: &mut Session, directory: &Path) {
    print(session, &format!("\x1b]9;9;{}\x07", directory.display()));
}

/// The repository whose panel is on show.
fn shown(session: &Session) -> Option<&Path> {
    session.git_panel().map(|(_, repository)| repository)
}

fn size_of(session: &mut Session, number: u32) -> Size {
    pane_of(session, number).terminal().size()
}

#[test]
fn each_tab_has_a_panel_of_its_own_and_only_the_panes_beside_one_make_room() {
    let (mut session, _shells, _dir, [one, two]) = session_in_repository();
    session.execute(Command::ToggleGitPanel);
    assert_eq!(shown(&session), Some(&*one));
    assert_eq!(size_of(&mut session, 0), BESIDE);

    // A new tab has none, and all the cells.
    session.execute(Command::NewTab);
    assert_eq!(shown(&session), None);
    assert_eq!(size_of(&mut session, 1), GRID);
    enter(&mut session, &two);
    session.execute(Command::ToggleGitPanel);
    assert_eq!(shown(&session), Some(&*two));
    assert_eq!(size_of(&mut session, 1), BESIDE);

    // Each is still there when its tab is shown again.
    session.execute(Command::PreviousTab);
    assert_eq!(shown(&session), Some(&*one));
    // Taken away from one tab, the other keeps its own.
    session.execute(Command::ToggleGitPanel);
    assert_eq!(shown(&session), None);
    assert_eq!(size_of(&mut session, 0), GRID);
    session.execute(Command::NextTab);
    assert_eq!(shown(&session), Some(&*two));
    assert_eq!(size_of(&mut session, 1), BESIDE);
    close(session);
}

#[test]
fn the_panes_of_a_tab_out_of_sight_keep_their_size_while_the_window_changes() {
    let (mut session, _shells, _dir, _) = session_in_repository();
    session.execute(Command::ToggleGitPanel);
    session.execute(Command::NewTab);
    // The line of the panel was moved: nothing that is on show.
    let narrower = Size::new(30, 24);
    session.take_changed();
    session.resize(GRID, narrower);
    assert_eq!(size_of(&mut session, 0), BESIDE);
    assert_eq!(size_of(&mut session, 1), GRID);
    session.execute(Command::PreviousTab);
    assert_eq!(size_of(&mut session, 0), narrower);
    close(session);
}

#[test]
fn a_pane_outside_a_repository_gets_no_panel_and_the_user_is_told() {
    let (mut session, _shells, dir, _) = session_in_repository();
    // The directory of temporary files may itself be in a repository.
    if crate::git_panel::repository_of(&dir.0).is_some() {
        return;
    }
    enter(&mut session, &dir.0);
    session.execute(Command::ToggleGitPanel);
    assert_eq!(shown(&session), None);
    assert_eq!(size_of(&mut session, 0), GRID);
    let told = notice(&mut session).join(" ");
    assert!(told.ends_with("is not in a git repository"), "{told}");
    close(session);
}

#[test]
fn a_panel_that_ends_out_of_sight_is_gone_from_its_own_tab_only() {
    let (mut session, _shells, _dir, [_, two]) = session_in_repository();
    session.execute(Command::ToggleGitPanel);
    let (first, _) = session.git_panel().unwrap();
    session.execute(Command::NewTab);
    enter(&mut session, &two);
    session.execute(Command::ToggleGitPanel);

    session.git_panel_ended(first, "it has ended".to_owned());
    assert_eq!(notice(&mut session), ["it has ended"]);
    assert!(!session.has_git_panel(first));
    assert_eq!(shown(&session), Some(&*two));
    assert_eq!(size_of(&mut session, 1), BESIDE);
    session.execute(Command::PreviousTab);
    assert_eq!(shown(&session), None);
    assert_eq!(size_of(&mut session, 0), GRID);

    // That of a tab that is closed goes with it.
    session.execute(Command::NextTab);
    let (second, _) = session.git_panel().unwrap();
    session.execute(Command::CloseTab);
    assert!(!session.has_git_panel(second));
    close(session);
}

#[test]
fn a_tab_takes_its_panel_along_to_another_window() {
    let (mut session, _shells, _dir, [one, _]) = session_in_repository();
    session.execute(Command::ToggleGitPanel);
    let (before, _) = session.git_panel().unwrap();
    session.execute(Command::NewTab);
    let parts = session.take_tab(0).unwrap();
    assert!(!session.has_git_panel(before));

    let panes = Panes::new(spawner().0);
    let keymap = Keymap::default();
    let mut other = Session::empty(panes, SMALL, keymap, FONT_PX, ALPHABET, nowhere());
    other.resize(SMALL, Size::new(12, 7));
    assert!(other.put_tab(parts, 0).is_ok());
    assert_eq!(shown(&other), Some(&*one));
    assert_eq!(size_of(&mut other, 0), Size::new(12, 7));
    close(session);
    close(other);
}

fn press(chord: &str) -> KeyPress {
    chord.parse().unwrap()
}

#[test]
fn the_keyboard_goes_on_to_the_panel_from_the_last_pane_only() {
    let (mut session, _shells, _dir, _) = session_in_repository();
    session.execute(Command::Split(Right));
    // There is nothing to go on to in a tab without one.
    session.execute(Command::FocusPane(Right));
    assert_eq!(session.take_window_requests(), []);
    session.execute(Command::ToggleGitPanel);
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

#[test]
fn a_key_that_resizes_a_pane_moves_the_line_of_the_panel_where_no_pane_has_one() {
    let (mut session, _shells, _dir, _) = session_in_repository();
    session.execute(Command::ResizePane(Left));
    assert_eq!(session.take_window_requests(), []);
    session.execute(Command::ToggleGitPanel);
    session.execute(Command::ResizePane(Left));
    session.execute(Command::ResizePane(Right));
    session.execute(Command::ResizePane(Down));
    assert_eq!(
        session.take_window_requests(),
        [
            WindowRequest::MoveGitPanelLine(-4),
            WindowRequest::MoveGitPanelLine(4)
        ]
    );
    // A line between two panes is moved before it, also when it has come as
    // far as it goes.
    session.execute(Command::Split(Right));
    for _ in 0..50 {
        session.execute(Command::ResizePane(Right));
    }
    assert_eq!(session.take_window_requests(), []);
    close(session);
}
