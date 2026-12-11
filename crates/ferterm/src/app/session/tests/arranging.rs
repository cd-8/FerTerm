//! Tests of the commands that go across the panes and the tabs: pinning a
//! tab, putting the panes of a tab in tabs of their own and the panes of all
//! the tabs in one, running another profile in a pane, typing in every pane
//! of every tab, and the scripts that log in.
//!
//! The shells here are real `cmd.exe` ones. What shows that a shell was not
//! started again is a variable that only it has been told: it is set before
//! the panes are moved about, and is read back after.

use std::ffi::OsString;

use ferterm_core::{MouseButton, MouseKind};

use super::super::super::pane::tests::{FOUR, HEADER};
use super::modal::{nothing_is_up, patches};
use super::recording::recording_session_in;
use super::*;
use crate::app::mouse::{Event, Place};
use crate::app::setup::profile_theme;
use crate::profiles::{Catalog, LoginStep, OnExit, Profile};
use crate::render::Rgb;

/// A profile for `cmd.exe` with these arguments.
fn cmd(name: &str, args: &[&str]) -> Profile {
    let args: Vec<OsString> = args.iter().map(OsString::from).collect();
    Profile {
        name: name.to_owned(),
        ..Profile::program("cmd.exe", args)
    }
}

/// The profiles of a config file: one that says where it was started, one
/// that says it has begun, and one that asks for a login.
fn catalog() -> Catalog {
    let own = vec![
        cmd("Here", &["/d", "/k", "cd"]),
        cmd("Loud", &["/d", "/k", "echo", "loud-start"]),
    ];
    Catalog::new(own, None, OnExit::Auto)
}

fn tab_count(session: &mut Session) -> usize {
    session.tab_titles().len()
}

fn pins(session: &Session) -> Vec<bool> {
    session.tabs.tab_marks().map(|mark| mark.pinned).collect()
}

/// Applies output until a row of pane `number`, whether or not it is on
/// show or has the keyboard, says `line` and nothing else.
fn wait_in(session: &mut Session, shells: &Shells, number: u32, line: &str) {
    pump_until(session, shells, line, |session| {
        rows(pane_of(session, number)).iter().any(|row| row == line)
    });
}

/// What a terminal of a pane has on show, as text.
fn text_of(session: &mut Session, number: u32) -> String {
    screen(pane_of(session, number))
}

/// How many lines of pane `number`, in its scrollback and on its screen,
/// say `line` and nothing else.
fn times_said(session: &mut Session, number: u32, line: &str) -> usize {
    let terminal = pane_of(session, number).terminal();
    let said = terminal.lines().filter(|&at| {
        let text: String = terminal.line(at).iter().map(|cell| cell.ch).collect();
        text.trim_end() == line
    });
    said.count()
}

/// A session of `count` tabs of one pane each, panes 0 up from there, with
/// the tab of the first shown. Each shell has been told `KEPT=tab-<n>`,
/// which it prints back when asked `echo kept-%KEPT%`.
fn tabs_that_remember(count: u32) -> (Session, Shells) {
    let (mut session, shells) = session();
    for _ in 1..count {
        session.execute(Command::NewTab);
    }
    for number in 0..count {
        session.select_tab(number as usize);
        type_line(&mut session, &format!("set KEPT=tab-{number}"));
    }
    session.select_tab(0);
    (session, shells)
}

/// Tells every shell of the session to print what it keeps, which is a line
/// of its own, and waits for each to do so.
fn every_shell_says_what_it_keeps(session: &mut Session, shells: &Shells, count: u32) {
    press(session, "ctrl+shift+i");
    assert!(session.is_broadcasting());
    type_line(session, "echo kept-%KEPT%");
    press(session, "ctrl+shift+i");
    for number in 0..count {
        wait_in(session, shells, number, &format!("kept-tab-{number}"));
    }
}

// Pinning.

#[test]
fn a_tab_is_pinned_from_the_palette_and_the_menu_and_goes_to_the_start() {
    let (mut session, _shells) = session();
    for _ in 0..2 {
        session.execute(Command::NewTab);
    }
    // The tab on show is the last of the three.
    assert_eq!(pins(&session), [false, false, false]);
    press(&mut session, "ctrl+shift+p");
    session.type_text("toggle_pin_tab");
    press(&mut session, "enter");
    assert!(nothing_is_up(&mut session));
    assert_eq!(pins(&session), [true, false, false]);
    assert_eq!(session.tabs.active(), Some(0));

    // From the menu of the tab, on the next tab.
    session.select_tab(1);
    session.execute(Command::TabMenu);
    session.type_text("pin");
    press(&mut session, "enter");
    assert!(nothing_is_up(&mut session));
    assert_eq!(pins(&session), [true, true, false]);
    // It is let go by the same.
    session.execute(Command::TogglePinTab);
    assert_eq!(pins(&session), [true, false, false]);
    close(session);
}

#[test]
fn the_commands_that_close_other_tabs_leave_a_pinned_one_and_close_tab_does_not() {
    let (mut session, _shells) = session();
    for _ in 0..3 {
        session.execute(Command::NewTab);
    }
    // The row is of four tabs: pin the second and the last.
    session.select_tab(1);
    session.execute(Command::TogglePinTab);
    session.select_tab(3);
    session.execute(Command::TogglePinTab);
    assert_eq!(pins(&session), [true, true, false, false]);

    session.select_tab(2);
    session.execute(Command::CloseOtherTabs);
    assert_eq!(pins(&session), [true, true, false]);
    assert_eq!(session.tabs.active(), Some(2));

    session.execute(Command::CloseTabsToTheLeft);
    session.execute(Command::CloseTabsToTheRight);
    assert_eq!(tab_count(&mut session), 3);

    // The tab itself is closed all the same.
    session.close_tab_at(0);
    assert_eq!(pins(&session), [true, false]);
    session.select_tab(0);
    session.execute(Command::CloseTab);
    assert_eq!(pins(&session), [false]);
    close(session);
}

#[test]
fn a_pinned_tab_that_is_closed_comes_back_pinned() {
    let (mut session, _shells) = session();
    session.execute(Command::NewTab);
    session.execute(Command::TogglePinTab);
    session.execute(Command::CloseTab);
    assert_eq!(pins(&session), [false]);
    session.execute(Command::ReopenClosedTab);
    assert_eq!(pins(&session), [true, false]);
    close(session);
}

// Exploding a tab.

#[test]
fn exploding_a_tab_makes_a_tab_of_each_pane_and_starts_no_shell() {
    let (mut session, shells) = session();
    session.execute(Command::Split(Right));
    session.execute(Command::Split(Down));
    // The panes are 0 on the left and 1 above 2, with the keyboard in 2.
    // Each shell is told a name of its own to keep.
    type_line(&mut session, "set KEPT=tab-2");
    press(&mut session, "alt+k");
    assert_eq!(focused(&mut session), Some(1));
    type_line(&mut session, "set KEPT=tab-1");
    press(&mut session, "alt+h");
    assert_eq!(focused(&mut session), Some(0));
    type_line(&mut session, "set KEPT=tab-0");
    press(&mut session, "alt+l");
    let at = focused(&mut session).unwrap();
    let launched = shells.launched.borrow().len();

    session.execute(Command::ExplodeTab);
    assert_eq!(tab_count(&mut session), 3);
    // The tab of the pane that had the keyboard is the one shown, and the
    // pane has the whole window now.
    assert_eq!(session.tabs.active(), Some(at as usize));
    assert_eq!(focused(&mut session), Some(at));
    let picture = drawn(&mut session);
    assert!(picture.iter().all(|row| *row == at.to_string().repeat(80)));
    assert!(!session.is_broadcasting());
    assert_eq!(shells.launched.borrow().len(), launched);

    // Every pane is in a tab of its own, with the shell it had.
    for number in 0..3 {
        session.select_tab(number as usize);
        assert_eq!(focused(&mut session), Some(number));
        type_line(&mut session, "echo kept-%KEPT%");
        wait_in(&mut session, &shells, number, &format!("kept-tab-{number}"));
    }
    close(session);
}

#[test]
fn a_tab_of_one_pane_is_not_exploded() {
    let (mut session, _shells) = session();
    session.execute(Command::ExplodeTab);
    assert_eq!(tab_count(&mut session), 1);
    close(session);
}

#[test]
fn the_pieces_of_a_tab_keep_what_the_tab_was_given() {
    let (mut session, _shells) = session();
    session.execute(Command::Split(Right));
    session.rename_active_tab("work");
    session.color_active_tab(Some(Rgb(1, 2, 3)));
    session.execute(Command::TogglePinTab);
    session.execute(Command::ExplodeTab);
    let marks: Vec<_> = session
        .tabs
        .tab_marks()
        .map(|mark| (mark.name.map(str::to_owned), mark.color, mark.pinned))
        .collect();
    // The tab of the pane that has the keyboard is the one that was there,
    // with its name; the other has none.
    assert_eq!(
        marks,
        [
            (None, Some(Rgb(1, 2, 3)), true),
            (Some("work".to_owned()), Some(Rgb(1, 2, 3)), true),
        ]
    );
    close(session);
}

// Combining the tabs.

#[test]
fn combining_the_tabs_puts_every_pane_in_the_tab_and_starts_no_shell() {
    let (mut session, shells) = tabs_that_remember(3);
    session.select_tab(2);
    let launched = shells.launched.borrow().len();

    session.execute(Command::CombineTabs);
    assert_eq!(tab_count(&mut session), 1);
    // The tab that was shown has the keyboard still, and what the other
    // tabs had is on its right, in the order of the row.
    assert_eq!(focused(&mut session), Some(2));
    let first = drawn(&mut session)[0].clone();
    let mut order: Vec<char> = first.chars().filter(char::is_ascii_digit).collect();
    order.dedup();
    assert_eq!(order.into_iter().collect::<String>(), "201");
    // Each has a third of the width, less the lines between them.
    for digit in ['0', '1', '2'] {
        let width = first.chars().filter(|&c| c == digit).count();
        assert!((25..=27).contains(&width), "{digit} is {width} wide");
    }
    assert_eq!(shells.launched.borrow().len(), launched);

    // Every shell is the one that was in its tab.
    every_shell_says_what_it_keeps(&mut session, &shells, 3);
    close(session);
}

#[test]
fn what_is_combined_can_be_exploded_again() {
    let (mut session, shells) = tabs_that_remember(3);
    session.execute(Command::CombineTabs);
    session.execute(Command::ExplodeTab);
    assert_eq!(tab_count(&mut session), 3);
    for number in 0..3 {
        session.select_tab(number as usize);
        type_line(&mut session, "echo kept-%KEPT%");
        wait_in(&mut session, &shells, number, &format!("kept-tab-{number}"));
    }
    close(session);
}

#[test]
fn one_tab_has_nothing_to_combine() {
    let (mut session, _shells) = session();
    session.execute(Command::CombineTabs);
    assert_eq!(tab_count(&mut session), 1);
    close(session);
}

// Typing in every tab.

/// Marks what is on the screen of the pane that has the keyboard, from its
/// first cell to its fifth, as by dragging the mouse over it.
fn mark_with_the_mouse(session: &mut Session) {
    let event = |kind, col| Event {
        kind,
        at: Place::new(col, 0),
        clicks: 1,
    };
    let left = MouseButton::Left;
    session.mouse(event(MouseKind::Press(left), 0), NO_MODS);
    session.mouse(event(MouseKind::Motion(Some(left)), 4), NO_MODS);
    session.mouse(event(MouseKind::Release(left), 4), NO_MODS);
}

/// What a window is told of each pane on show, as (number, takes what is
/// typed along with the focused one).
fn takes_what_is_typed(session: &mut Session) -> Vec<(u32, bool)> {
    let (panes, _) = session.scene(true);
    panes.map(|(view, _)| (view.id.0, view.broadcast)).collect()
}

#[test]
fn what_is_typed_goes_to_every_pane_of_every_tab_while_all_of_them_broadcast() {
    let (mut session, shells) = session();
    session.execute(Command::Split(Right));
    session.execute(Command::NewTab);
    // Three panes: 0 and 1 in the first tab, 2 in the second.
    assert!(!session.is_broadcasting());
    assert_eq!(takes_what_is_typed(&mut session), [(2, false)]);

    press(&mut session, "ctrl+alt+shift+i");
    assert!(session.is_broadcasting());
    assert!(!session.tabs.is_broadcasting(), "the tab is not set to");
    assert_eq!(takes_what_is_typed(&mut session), [(2, true)]);
    type_line(&mut session, "echo keys-1");
    session.type_text("echo ");
    session.type_text("text-2");
    press(&mut session, "enter");
    clipboard::set_text("echo pasted-ac-71").unwrap();
    press(&mut session, "ctrl+shift+v enter");
    for number in 0..3 {
        for line in ["keys-1", "text-2", "pasted-ac-71"] {
            wait_in(&mut session, &shells, number, line);
        }
    }

    // It stays on in the other tab, and marks the panes there that take it.
    session.select_tab(0);
    assert!(session.is_broadcasting());
    assert_eq!(takes_what_is_typed(&mut session), [(0, true), (1, true)]);

    // Off again, what is typed is the focused pane's alone.
    press(&mut session, "ctrl+alt+shift+i");
    assert!(!session.is_broadcasting());
    assert_eq!(takes_what_is_typed(&mut session), [(0, false), (1, false)]);
    type_line(&mut session, "echo alone-3");
    wait_in(&mut session, &shells, 1, "alone-3");
    for number in [0, 2] {
        let text = text_of(&mut session, number);
        assert!(!text.contains("alone-3"), "{text}");
    }
    close(session);
}

#[test]
fn what_is_typed_with_text_marked_by_the_mouse_drops_it_as_in_a_tab_that_broadcasts() {
    let (mut session, shells) = session();
    session.execute(Command::NewTab);
    session.execute(Command::ToggleBroadcastAll);
    print(&mut session, "hello world");
    mark_with_the_mouse(&mut session);
    assert_eq!(session.overlay().highlights.len(), 1);
    type_line(&mut session, "echo typed-ac-72");
    assert!(session.overlay().highlights.is_empty());
    for number in 0..2 {
        wait_in(&mut session, &shells, number, "typed-ac-72");
    }

    // As does text that an input method commits.
    mark_with_the_mouse(&mut session);
    assert_eq!(session.overlay().highlights.len(), 1);
    session.type_text("x");
    assert!(session.overlay().highlights.is_empty());
    close(session);
}

#[test]
fn a_key_that_is_bound_is_not_sent_to_the_panes_of_any_tab() {
    let (mut session, shells) = session();
    session.execute(Command::NewTab);
    session.execute(Command::ToggleBroadcastAll);
    // Going to a tab is a key that is bound, and a command, and not typed.
    press(&mut session, "alt+1");
    assert_eq!(session.tabs.active(), Some(0));
    press(&mut session, "alt+2");
    assert_eq!(session.tabs.active(), Some(1));
    type_line(&mut session, "echo after-4");
    for number in 0..2 {
        wait_in(&mut session, &shells, number, "after-4");
    }
    close(session);
}

#[test]
fn it_is_independent_of_the_tab_that_broadcasts() {
    let (mut session, _shells) = session();
    session.execute(Command::Split(Right));
    session.execute(Command::NewTab);
    session.execute(Command::ToggleBroadcastAll);
    // A tab of one pane does not broadcast by itself, whatever it is told.
    press(&mut session, "ctrl+shift+i");
    assert!(!session.tabs.is_broadcasting());
    session.select_tab(0);
    press(&mut session, "ctrl+shift+i");
    assert!(session.tabs.is_broadcasting());
    // Turning one off leaves the other on.
    session.execute(Command::ToggleBroadcastAll);
    assert!(session.is_broadcasting());
    press(&mut session, "ctrl+shift+i");
    assert!(!session.is_broadcasting());
    session.execute(Command::ToggleBroadcastAll);
    assert!(session.is_broadcasting());
    close(session);
}

#[test]
fn a_pane_that_plays_a_recording_takes_none_of_what_is_typed_in_every_tab() {
    let (mut session, shells, dir) = recording_session_in(GRID);
    let file = dir.write("demo.cast", &format!("{HEADER}{FOUR}"));
    session.play(&file);
    let read = |session: &mut Session| !session.title().starts_with("opening ");
    pump_until(&mut session, &shells, "the recording to be read", read);
    // Pane 1 plays, in a tab of its own, and a shell is split off it.
    session.execute(Command::Split(Right));
    assert_eq!(focused(&mut session), Some(2));
    session.execute(Command::ToggleBroadcastAll);
    assert_eq!(takes_what_is_typed(&mut session), [(1, false), (2, true)]);

    // A `q` that reached the player would close its pane.
    type_line(&mut session, "echo q-7");
    wait_in(&mut session, &shells, 2, "q-7");
    wait_in(&mut session, &shells, 0, "q-7");
    assert!(is_open(&session, 1));

    // Where the keyboard is in the player, nothing is broadcast, and the
    // shells are sent none of its keys.
    press(&mut session, "alt+h");
    assert_eq!(focused(&mut session), Some(1));
    assert!(!session.is_broadcasting());
    press(&mut session, "e c h o space z z enter");
    press(&mut session, "alt+l");
    type_line(&mut session, "echo done-8");
    wait_in(&mut session, &shells, 2, "done-8");
    wait_in(&mut session, &shells, 0, "done-8");
    assert!(!text_of(&mut session, 2).contains("zz"));
    close(session);
}

#[test]
fn what_is_pasted_to_every_tab_is_asked_about_when_any_shell_would_take_it_as_lines_typed() {
    let (mut session, _shells) = session();
    session.execute(Command::NewTab);
    session.execute(Command::ToggleBroadcastAll);
    clipboard::set_text("a\r\nb").unwrap();
    let asked = |session: &mut Session| session.overlay().prompt.is_some();

    // Only the pane of the tab shown has asked for bracketed paste.
    pane_of(&mut session, 1)
        .terminal_mut()
        .advance(b"\x1b[?2004h");
    session.execute(Command::Paste);
    assert!(asked(&mut session));
    press(&mut session, "esc");
    assert!(!asked(&mut session));

    // Both have.
    pane_of(&mut session, 0)
        .terminal_mut()
        .advance(b"\x1b[?2004h");
    session.execute(Command::Paste);
    assert!(!asked(&mut session));
    close(session);
}

// Switching the profile of a pane.

/// A session with two panes, `catalog` for its profiles and the first pane
/// told it is in the folder `C:\Windows`.
fn two_panes_in_a_folder() -> (Session, Shells) {
    let (mut session, shells) = session();
    session.set_profiles(catalog());
    session.execute(Command::Split(Right));
    pane_of(&mut session, 1)
        .terminal_mut()
        .advance(b"\x1b]9;9;C:\\Windows\x07");
    (session, shells)
}

#[test]
fn a_profile_chosen_runs_in_the_pane_and_in_its_folder_and_no_other_pane_is_touched() {
    let (mut session, shells) = two_panes_in_a_folder();
    type_line(&mut session, "echo before-switch");
    wait_for_line(&mut session, &shells, "before-switch");
    pane_of(&mut session, 0).send_text("echo other-pane\r");
    wait_in(&mut session, &shells, 0, "other-pane");
    let launched = shells.launched.borrow().len();

    session.execute(Command::SwitchProfile);
    let rows = patches(&mut session);
    assert!(rows[0].starts_with("switch to:"), "{rows:?}");
    press(&mut session, "h e r e enter");
    assert!(nothing_is_up(&mut session));
    assert_eq!(session.mode(), Mode::Insert);
    assert_eq!(tab_count(&mut session), 1);

    // The program there is the profile's, started in the folder that the
    // pane said it was in, and what was shown is kept above it.
    wait_for_line(&mut session, &shells, r"C:\Windows");
    let profile = pane(&session).profile().map(|p| p.name.clone());
    assert_eq!(profile.as_deref(), Some("Here"));
    assert_eq!(times_said(&mut session, 1, "before-switch"), 1);
    // The session started nothing: the pane did, in its own place.
    assert_eq!(shells.launched.borrow().len(), launched);
    // The other pane has its shell, with what it showed.
    assert!(pane_of(&mut session, 0).profile().is_none());
    assert_eq!(times_said(&mut session, 0, "other-pane"), 1);
    assert_eq!(times_said(&mut session, 0, r"C:\Windows"), 0);
    pane_of(&mut session, 0).send_text("echo still-here\r");
    wait_in(&mut session, &shells, 0, "still-here");
    close(session);
}

#[test]
fn a_place_typed_is_connected_to_in_the_pane_and_escape_leaves_it_as_it_was() {
    let (mut session, _shells) = two_panes_in_a_folder();
    session.execute(Command::SwitchProfile);
    session.type_text("ada@example.com");
    let rows = patches(&mut session);
    assert_eq!(rows[0], "switch to: ada@example.com");
    assert!(rows[1].contains("Connect to ada@example.com"), "{rows:?}");
    press(&mut session, "esc");
    assert!(nothing_is_up(&mut session));
    assert!(pane(&session).profile().is_none());
    assert_eq!(tab_count(&mut session), 1);
    close(session);
}

#[test]
fn a_profile_that_cannot_be_started_leaves_the_pane_as_it_was_and_says_why() {
    let (mut session, shells) = two_panes_in_a_folder();
    let broken = Profile {
        name: "Broken".to_owned(),
        ..Profile::program("ferterm-no-such-program.exe", Vec::new())
    };
    session.switch_to(&broken);
    let told = session.overlay().notice.join(" ");
    assert!(told.contains("ferterm-no-such-program"), "{told}");
    assert!(pane(&session).profile().is_none());
    // The shell is the one it was.
    type_line(&mut session, "echo alive-6");
    wait_for_line(&mut session, &shells, "alive-6");
    close(session);
}

#[test]
fn a_pane_that_plays_a_recording_has_no_program_to_change() {
    let (mut session, shells, dir) = recording_session_in(GRID);
    let file = dir.write("demo.cast", &format!("{HEADER}{FOUR}"));
    session.play(&file);
    let read = |session: &mut Session| !session.title().starts_with("opening ");
    pump_until(&mut session, &shells, "the recording to be read", read);
    session.execute(Command::SwitchProfile);
    press(&mut session, "l o u d enter");
    let told = session.overlay().notice.join(" ");
    assert!(told.contains("recording"), "{told}");
    assert_eq!(tab_count(&mut session), 2);
    close(session);
}

#[test]
fn a_switched_pane_is_the_profile_for_a_split_and_for_a_restart() {
    let (mut session, shells) = two_panes_in_a_folder();
    session.switch_to(&cmd("Loud", &["/d", "/k", "echo", "loud-start"]));
    wait_for_line(&mut session, &shells, "loud-start");
    // A split starts what the pane runs.
    session.execute(Command::Split(Down));
    let last = shells.launched.borrow().last().map(|p| p.name.clone());
    assert_eq!(last.as_deref(), Some("Loud"));
    // And so does starting it again.
    session.execute(Command::FocusPane(Up));
    assert_eq!(focused(&mut session), Some(1));
    session.execute(Command::RestartPane);
    pump_until(&mut session, &shells, "the second run", |session| {
        times_said(session, 1, "loud-start") == 2
    });
    close(session);
}

/// A profile for `cmd.exe` that is drawn in the colour scheme `scheme`.
fn drawn_in(scheme: &str) -> Profile {
    Profile {
        color_scheme: Some(scheme.to_owned()),
        ..cmd(scheme, &["/d", "/k"])
    }
}

#[test]
fn a_pane_switched_to_a_profile_is_drawn_in_the_colour_scheme_of_that_profile() {
    let (mut session, _shells) = session();
    let dracula = drawn_in("Dracula");
    let expected = profile_theme(&dracula);
    assert!(expected.is_some(), "there is a scheme of that name");
    assert_eq!(pane(&session).theme(), None);

    session.switch_to(&dracula);
    assert_eq!(pane(&session).theme(), expected.as_ref());
    // Another scheme replaces it, and a profile with none has the pane in
    // the colours of the window again.
    session.switch_to(&drawn_in("Nord"));
    assert_ne!(pane(&session).theme(), expected.as_ref());
    assert!(pane(&session).theme().is_some());
    session.switch_to(&cmd("Plain", &["/d", "/k"]));
    assert_eq!(pane(&session).theme(), None);

    // A profile that cannot be started changes none of it.
    session.switch_to(&dracula);
    let broken = Profile {
        color_scheme: Some("Nord".to_owned()),
        ..Profile::program("ferterm-no-such-program.exe", Vec::new())
    };
    session.switch_to(&broken);
    assert_eq!(pane(&session).theme(), expected.as_ref());
    close(session);
}

#[test]
fn the_other_panes_keep_their_colours_when_one_is_switched() {
    let (mut session, _shells) = session();
    session.execute(Command::Split(Right));
    let dracula = drawn_in("Dracula");
    pane_of(&mut session, 0).set_theme(profile_theme(&dracula));
    session.switch_to(&drawn_in("Nord"));
    assert_eq!(pane_of(&mut session, 0).theme(), profile_theme(&dracula).as_ref());
    assert_eq!(pane_of(&mut session, 1).theme(), profile_theme(&drawn_in("Nord")).as_ref());
    close(session);
}

#[test]
fn every_pane_keeps_the_colours_it_is_drawn_in_when_a_tab_is_exploded_and_combined() {
    let (mut session, _shells) = session();
    session.execute(Command::Split(Right));
    session.execute(Command::Split(Down));
    let (dracula, nord) = (drawn_in("Dracula"), drawn_in("Nord"));
    pane_of(&mut session, 0).set_theme(profile_theme(&dracula));
    pane_of(&mut session, 2).set_theme(profile_theme(&nord));
    let themes = |session: &mut Session| -> Vec<bool> {
        (0..3).map(|n| pane_of(session, n).theme().is_some()).collect()
    };
    for step in [Command::ExplodeTab, Command::CombineTabs] {
        session.execute(step);
        assert_eq!(themes(&mut session), [true, false, true]);
        assert_eq!(pane_of(&mut session, 0).theme(), profile_theme(&dracula).as_ref());
        assert_eq!(pane_of(&mut session, 2).theme(), profile_theme(&nord).as_ref());
    }
    assert_eq!(tab_count(&mut session), 1);
    close(session);
}

#[test]
fn the_tab_of_a_switched_pane_is_called_after_the_new_profile_as_any_pane_of_it_is() {
    let (mut session, shells) = session();
    session.switch_to(&cmd("Loud", &["/d", "/k", "echo", "loud-start"]));
    wait_for_line(&mut session, &shells, "loud-start");
    // The console reports the program first, and that is no name for a tab.
    print(&mut session, "\x1b]0;C:\\Windows\\System32\\cmd.exe\x07");
    assert_eq!(session.tab_titles()[0], "Loud");
    print(&mut session, "\x1b]0;building\x07");
    assert_eq!(session.tab_titles()[0], "building");

    // A profile that keeps its name in the tab does so whatever is set.
    let fixed = Profile {
        dynamic_title: false,
        ..cmd("Fixed", &["/d", "/k"])
    };
    session.switch_to(&fixed);
    assert_eq!(session.tab_titles()[0], "Fixed");
    print(&mut session, "\x1b]0;and on\x07");
    assert_eq!(session.tab_titles()[0], "Fixed");
    close(session);
}

// Scripts that log in.

/// A profile that prints `login:` and then lets the shell take what comes,
/// with a script of `steps`.
fn asking(steps: &[(&str, &str, bool)]) -> Profile {
    Profile {
        login_script: steps
            .iter()
            .map(|&(expect, send, optional)| LoginStep {
                expect: expect.to_owned(),
                send: send.to_owned(),
                optional,
            })
            .collect(),
        ..cmd("Asking", &["/d", "/k", "echo", "login:"])
    }
}

#[test]
fn what_a_script_sends_reaches_the_shell_when_the_text_it_waits_for_is_printed() {
    let (mut session, shells) = session();
    session.launch(&asking(&[("login:", "echo sent-marker\r", false)]));
    wait_for_line(&mut session, &shells, "sent-marker");
    // It is typed and not pasted: the shell has run the line.
    assert_eq!(session.tabs.active(), Some(1));
    close(session);
}

#[test]
fn a_script_goes_from_step_to_step_and_skips_an_optional_one_that_never_comes() {
    let (mut session, shells) = session();
    let script = [
        ("never-printed", "echo not-sent\r", true),
        ("login:", "echo first-sent\r", false),
        ("first-sent", "echo second-sent\r", false),
    ];
    session.launch(&asking(&script));
    wait_for_line(&mut session, &shells, "second-sent");
    let text = screen(pane(&session));
    assert!(!text.contains("not-sent"), "{text}");
    close(session);
}

#[test]
fn a_script_runs_again_when_the_pane_is_started_again_and_not_before() {
    let (mut session, shells) = session();
    session.launch(&asking(&[("login:", "echo sent-marker\r", false)]));
    pump_until(&mut session, &shells, "the first login", |session| {
        times_said(session, 1, "sent-marker") == 1
    });

    // What the shell prints later is not waited for any more.
    type_line(&mut session, "echo login:");
    pump_until(&mut session, &shells, "an echo", |session| {
        times_said(session, 1, "login:") == 2
    });
    assert_eq!(times_said(&mut session, 1, "sent-marker"), 1);

    session.execute(Command::RestartPane);
    pump_until(&mut session, &shells, "the second login", |session| {
        times_said(session, 1, "sent-marker") == 2
    });
    close(session);
}

#[test]
fn a_script_does_not_run_in_a_pane_that_has_none() {
    let (mut session, shells) = session();
    session.launch(&Profile {
        login_script: Vec::new(),
        ..asking(&[])
    });
    wait_for_line(&mut session, &shells, "login:");
    close(session);
}
