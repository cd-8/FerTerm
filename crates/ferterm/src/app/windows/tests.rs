//! Tests of what the windows of the program decide among themselves without
//! a window to show them in: which window a wake is for, which one the
//! hotkey is for, and which window a tab let go of is offered to first.
//! Opening a window and following the pointer across the screen are the
//! system's, and are tried by hand.

use ferterm_core::Size;

use super::*;
use crate::app::hints::ALPHABET;
use crate::app::pane::tests::TIMEOUT;
use crate::app::panes::tests::{Shells, spawner};
use crate::app::recordings::Recordings;
use crate::input::Keymap;

const GRID: Size = Size::new(40, 10);

/// Two sessions, each as a window has one, whose panes are numbered by the
/// same counter: the first starts pane 0 and the other pane 1.
fn two_sessions() -> (Session, Session, Shells, Shells) {
    let ids = PaneIds::default();
    let (here, shells) = spawner();
    let (there, other_shells) = spawner();
    let session = |spawn| {
        let panes = Panes::sharing(spawn, ids.clone());
        let recordings = Recordings::new(None);
        Session::starting(panes, GRID, Keymap::default(), 16.0, ALPHABET, recordings).unwrap()
    };
    (session(here), session(there), shells, other_shells)
}

fn close(session: Session) {
    assert!(session.close(TIMEOUT), "a shell outlived its session");
}

#[test]
fn a_wake_goes_to_the_window_that_has_the_pane() {
    let (one, other, _shells, _others) = two_sessions();
    let windows = [&one, &other];
    assert_eq!(owner_of(windows, PaneId(0)), Some(0));
    assert_eq!(owner_of(windows, PaneId(1)), Some(1));
    close(one);
    close(other);
}

#[test]
fn a_wake_for_a_pane_that_no_window_has_goes_nowhere() {
    let (one, other, _shells, _others) = two_sessions();
    assert_eq!(owner_of([&one, &other], PaneId(9)), None);
    assert_eq!(owner_of([], PaneId(0)), None);
    close(one);
    close(other);
}

#[test]
fn a_wake_for_a_pane_that_was_moved_goes_to_the_window_it_was_moved_to() {
    let (mut one, mut other, _shells, _others) = two_sessions();
    one.execute(Command::NewTab);
    // The pane 2 is in the second tab of the first window.
    assert_eq!(owner_of([&one, &other], PaneId(2)), Some(0));

    let parts = one.take_tab(1).unwrap();
    // Between the two it is nobody's, and a wake for it then is a wake for
    // nothing, which it will be woken again for: it is looked at once it is
    // put.
    assert_eq!(owner_of([&one, &other], PaneId(2)), None);
    other.put_tab(parts, 1).unwrap();
    assert_eq!(owner_of([&one, &other], PaneId(2)), Some(1));
    // What stays is where it was.
    assert_eq!(owner_of([&one, &other], PaneId(0)), Some(0));
    assert_eq!(owner_of([&one, &other], PaneId(1)), Some(1));

    // And the tab can be moved back, whichever way the wakes came before.
    let parts = other.take_tab(1).unwrap();
    one.put_tab(parts, 1).unwrap();
    assert_eq!(owner_of([&one, &other], PaneId(2)), Some(0));
    close(one);
    close(other);
}

#[test]
fn the_hotkey_is_for_the_docked_window_whichever_had_the_keyboard() {
    assert_eq!(hotkey_target(&[(false, 9), (true, 0), (false, 4)]), Some(1));
    assert_eq!(hotkey_target(&[(true, 0), (false, 4)]), Some(0));
}

#[test]
fn the_hotkey_is_for_the_window_that_had_the_keyboard_last_where_none_is_docked() {
    assert_eq!(hotkey_target(&[(false, 3), (false, 9), (false, 4)]), Some(1));
    assert_eq!(hotkey_target(&[(false, 3)]), Some(0));
    // Ties and windows that never had it are the first.
    assert_eq!(hotkey_target(&[(false, 0), (false, 0)]), Some(0));
    assert_eq!(hotkey_target(&[(false, 5), (false, 5)]), Some(0));
    assert_eq!(hotkey_target(&[]), None);
}

#[test]
fn the_window_that_had_the_keyboard_last_is_the_greatest_clock() {
    assert_eq!(latest_focus(&[1, 7, 3]), Some(1));
    assert_eq!(latest_focus(&[0, 0, 0]), Some(0));
    assert_eq!(latest_focus(&[]), None);
}

#[test]
fn a_tab_let_go_of_is_offered_to_the_other_windows_the_one_that_had_the_keyboard_last_first() {
    assert_eq!(drop_order(&[3, 9, 5, 7], 1), [3, 2, 0]);
    assert_eq!(drop_order(&[3, 9, 5, 7], 0), [1, 3, 2]);
    // Never having had it is last, in the order the windows were opened in.
    assert_eq!(drop_order(&[0, 4, 0, 0], 1), [0, 2, 3]);
    assert_eq!(drop_order(&[5], 0), [] as [usize; 0]);
    assert_eq!(drop_order(&[], 0), [] as [usize; 0]);
}

// The file of the tabs of every window.

/// A moment when what changed a while ago is due to be written.
fn later() -> Instant {
    Instant::now() + crate::app::remember::DELAY * 2
}

/// What `windows_to_write` says of two sessions that are windows at no
/// place, as of `now`.
fn to_write(
    one: &mut Session,
    other: &mut Session,
    now: Instant,
    last: bool,
    changed: bool,
) -> Option<Vec<state::Saved>> {
    windows_to_write([(one, None), (other, None)], now, last, changed)
}

/// Says that what was to be written was, as a window does that has
/// written it.
fn wrote(one: &mut Session, other: &mut Session, saved: Vec<state::Saved>) {
    let mut saved = saved.into_iter();
    one.wrote(saved.next().unwrap());
    other.wrote(saved.next().unwrap());
}

#[test]
fn nothing_is_written_while_nothing_has_changed_or_it_is_not_yet_time() {
    let (mut one, mut other, _shells, _others) = two_sessions();
    one.set_remembering(true);
    other.set_remembering(true);
    assert!(to_write(&mut one, &mut other, later(), false, false).is_none());

    one.execute(Command::NewTab);
    // Not for a moment yet.
    assert!(to_write(&mut one, &mut other, Instant::now(), false, false).is_none());
    assert!(to_write(&mut one, &mut other, later(), false, false).is_some());
    close(one);
    close(other);
}

#[test]
fn what_is_written_is_every_window_in_the_order_they_were_opened_in() {
    let (mut one, mut other, _shells, _others) = two_sessions();
    one.set_remembering(true);
    other.set_remembering(true);
    one.execute(Command::NewTab);
    other.execute(Command::NewTab);
    other.execute(Command::NewTab);
    let saved = to_write(&mut one, &mut other, later(), false, false).unwrap();

    // Both are in it, each with its tabs, the first window first.
    assert_eq!(saved.len(), 2);
    assert_eq!(saved[0].tabs.len(), 2);
    assert_eq!(saved[1].tabs.len(), 3);
    close(one);
    close(other);
}

#[test]
fn a_window_that_has_nothing_new_is_in_the_file_as_it_is_when_another_has() {
    let (mut one, mut other, _shells, _others) = two_sessions();
    one.set_remembering(true);
    other.set_remembering(true);
    other.execute(Command::NewTab);
    let saved = to_write(&mut one, &mut other, later(), false, false).unwrap();
    wrote(&mut one, &mut other, saved);

    // Only the first changes, and the second is what it was.
    one.execute(Command::NewTab);
    let saved = to_write(&mut one, &mut other, later(), false, false).unwrap();
    assert_eq!(saved[0].tabs.len(), 2);
    assert_eq!(saved[1].tabs.len(), 2);
    close(one);
    close(other);
}

#[test]
fn a_file_that_says_what_it_says_already_is_not_written_again() {
    let (mut one, mut other, _shells, _others) = two_sessions();
    one.set_remembering(true);
    other.set_remembering(true);
    one.execute(Command::NewTab);
    let saved = to_write(&mut one, &mut other, later(), false, false).unwrap();
    wrote(&mut one, &mut other, saved);
    assert!(to_write(&mut one, &mut other, later(), false, false).is_none());
    assert!(to_write(&mut one, &mut other, later(), true, false).is_none());

    // Going to a tab and back changes what is shown and nothing the file
    // holds.
    one.execute(Command::PreviousTab);
    one.execute(Command::NextTab);
    assert!(to_write(&mut one, &mut other, later(), false, false).is_none());
    close(one);
    close(other);
}

#[test]
fn a_window_that_came_or_went_makes_the_file_say_so_though_no_window_changed() {
    let (mut one, mut other, _shells, _others) = two_sessions();
    one.set_remembering(true);
    other.set_remembering(true);
    let saved = to_write(&mut one, &mut other, later(), true, false).unwrap();
    wrote(&mut one, &mut other, saved);
    assert!(to_write(&mut one, &mut other, later(), false, false).is_none());

    // The roster says that there is one more, or one less: the same two
    // sessions are written for it.
    let saved = to_write(&mut one, &mut other, later(), false, true).unwrap();
    assert_eq!(saved.len(), 2);
    // And one that is gone is no window of the file.
    let few = windows_to_write([(&mut one, None)], later(), false, true).unwrap();
    assert_eq!(few.len(), 1);
    close(one);
    close(other);
}

#[test]
fn as_the_program_ends_what_changed_is_written_whether_or_not_it_is_time() {
    let (mut one, mut other, _shells, _others) = two_sessions();
    one.set_remembering(true);
    other.set_remembering(true);
    let saved = to_write(&mut one, &mut other, later(), true, false).unwrap();
    wrote(&mut one, &mut other, saved);
    one.execute(Command::NewTab);
    assert!(to_write(&mut one, &mut other, Instant::now(), false, false).is_none());
    let saved = to_write(&mut one, &mut other, Instant::now(), true, false).unwrap();
    assert_eq!(saved[0].tabs.len(), 2);
    close(one);
    close(other);
}

#[test]
fn where_the_tabs_are_not_written_down_nothing_is() {
    let (mut one, mut other, _shells, _others) = two_sessions();
    one.execute(Command::NewTab);
    assert!(to_write(&mut one, &mut other, later(), false, false).is_none());
    assert!(to_write(&mut one, &mut other, later(), true, false).is_none());
    close(one);
    close(other);
}

#[test]
fn a_tab_that_moved_to_another_window_is_in_that_window_of_the_file() {
    let (mut one, mut other, _shells, _others) = two_sessions();
    one.set_remembering(true);
    other.set_remembering(true);
    one.execute(Command::NewTab);
    let saved = to_write(&mut one, &mut other, later(), false, false).unwrap();
    wrote(&mut one, &mut other, saved);

    let parts = one.take_tab(1).unwrap();
    other.put_tab(parts, 1).unwrap();
    let saved = to_write(&mut one, &mut other, later(), false, false).unwrap();
    assert_eq!(saved[0].tabs.len(), 1);
    assert_eq!(saved[1].tabs.len(), 2);
    close(one);
    close(other);
}
