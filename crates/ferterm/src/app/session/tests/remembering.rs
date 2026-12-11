//! Tests of a session that opens on the tabs of a file, with the shells of
//! each tab started when it is first shown, of a tab that is opened again
//! after it was closed, and of when what the file holds is due.

use super::*;
use crate::app::remember::{DELAY, Restored, Start};
use crate::profiles::Profile;
use crate::render::Rgb;
use crate::state;

/// A profile that runs `cmd.exe` and is called `name`.
fn cmd(name: &str) -> Profile {
    Profile {
        name: name.to_owned(),
        ..Profile::program("cmd.exe", Vec::new())
    }
}

/// A profile that cannot be started.
fn missing(name: &str) -> Profile {
    Profile {
        name: name.to_owned(),
        ..Profile::program("ferterm-no-such-program.exe", Vec::new())
    }
}

/// What the file's pane is started with: the profile that has its name, which
/// cannot be started if the name starts with `Missing`, and when that is so
/// the profile `Usual` in its place, which cannot be started either if the
/// name starts with `Doomed`.
fn resolve(pane: &state::Pane) -> Start {
    let state::Program::Profile(name) = &pane.program else {
        return Start::of(Some(cmd("Usual")));
    };
    let (profile, fallback) = if name.starts_with("Doomed") {
        (missing(name), missing("Usual"))
    } else if name.starts_with("Missing") {
        (missing(name), cmd("Usual"))
    } else {
        (cmd(name), cmd("Usual"))
    };
    let directory = pane.directory.clone();
    Start {
        profile: Some(Profile { directory, ..profile }),
        fallback: Some(fallback),
    }
}

fn pane_of_file(name: &str) -> state::Node {
    state::Node::Pane(state::Pane {
        program: state::Program::Profile(name.to_owned()),
        directory: None,
    })
}

/// A tab of one pane for each of `names`, divided in a row.
fn tab_of(names: &[&str]) -> state::Tab {
    let (last, rest) = names.split_last().unwrap();
    let mut layout = pane_of_file(last);
    for name in rest.iter().rev() {
        layout = state::Node::Split(Box::new(state::Split {
            axis: state::Axis::Vertical,
            share: 30_000,
            first: pane_of_file(name),
            second: layout,
        }));
    }
    state::Tab {
        name: None,
        color: None,
        pinned: false,
        focus: 0,
        zoom: None,
        layout,
    }
}

fn file_of(tabs: Vec<state::Tab>, active: usize) -> state::Saved {
    state::Saved {
        tabs,
        active,
        window: None,
    }
}

/// A session that opens on `file`, and what it starts panes with.
fn opened_on(file: &state::Saved) -> (Session, Shells) {
    let restored = Restored::new(file, resolve).unwrap();
    let (spawn, shells) = spawner();
    let keymap = Keymap::default();
    let session = Session::restore(GRID, spawn, keymap, FONT_PX, ALPHABET, nowhere(), restored);
    (session.unwrap(), shells)
}

/// The names of the profiles that panes were started from, in order. The
/// first pane is not among them, as it is started the way new tabs are.
fn started_from(shells: &Shells) -> Vec<String> {
    let launched = shells.launched.borrow();
    launched.iter().map(|profile| profile.name.clone()).collect()
}

fn titles(session: &mut Session) -> Vec<String> {
    session.tab_titles().to_vec()
}

/// What `take_remembered` says at `now` seconds after `START`, with no
/// window to tell of.
fn asked_at(session: &mut Session, seconds: u64) -> Option<state::Saved> {
    session.take_remembered(at(seconds), || None)
}

fn at(seconds: u64) -> Instant {
    static START: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
    *START.get_or_init(Instant::now) + Duration::from_secs(seconds)
}

// Opening on the tabs of a file.

#[test]
fn only_the_shells_of_the_tab_that_was_shown_are_started() {
    let tabs = vec![tab_of(&["a"]), tab_of(&["b", "c"]), tab_of(&["d"])];
    let (session, shells) = opened_on(&file_of(tabs, 1));
    // The tab that was shown has the pane that had the keyboard first, and
    // its other pane; the others come after.
    assert!(is_open(&session, 0) && is_open(&session, 1));
    assert!(!is_open(&session, 2) && !is_open(&session, 3));
    assert_eq!(started_from(&shells), ["c"]);
    assert_eq!(session.tabs.active(), Some(1));
    assert_eq!(session.tabs.focused(), Some(PaneId(0)));
    close(session);
}

#[test]
fn the_tabs_that_are_not_shown_are_in_the_row_with_the_names_of_what_they_will_run() {
    let tabs = vec![tab_of(&["a"]), tab_of(&["b"]), tab_of(&["d"])];
    let (mut session, _shells) = opened_on(&file_of(tabs, 1));
    let titles = titles(&mut session);
    assert_eq!(titles.len(), 3);
    assert_eq!((titles[0].as_str(), titles[2].as_str()), ("a", "d"));
    close(session);
}

#[test]
fn showing_a_tab_starts_its_shells_and_no_others() {
    let tabs = vec![tab_of(&["a"]), tab_of(&["b", "c"]), tab_of(&["d", "e"])];
    let (mut session, shells) = opened_on(&file_of(tabs, 1));
    assert_eq!(started_from(&shells), ["c"]);

    session.select_tab(0);
    assert!(is_open(&session, 2));
    assert_eq!(started_from(&shells), ["c", "a"]);
    assert!(!is_open(&session, 3) && !is_open(&session, 4));
    assert!(session.remember.held(PaneId(2)).is_none());
    assert!(session.remember.held(PaneId(3)).is_some());

    session.select_tab(2);
    assert!(is_open(&session, 3) && is_open(&session, 4));
    assert_eq!(started_from(&shells), ["c", "a", "d", "e"]);
    assert!(!session.remember.is_holding());

    // Going back starts nothing again.
    session.select_tab(0);
    session.select_tab(1);
    assert_eq!(started_from(&shells), ["c", "a", "d", "e"]);
    close(session);
}

#[test]
fn a_pane_that_has_the_tab_to_itself_by_zoom_is_the_only_one_started_until_the_zoom_ends() {
    let mut tab = tab_of(&["a", "b"]);
    tab.focus = 1;
    tab.zoom = Some(1);
    let (mut session, shells) = opened_on(&file_of(vec![tab], 0));
    // The pane that is zoomed is the first, and the other waits.
    assert!(is_open(&session, 0) && !is_open(&session, 1));
    assert!(started_from(&shells).is_empty());

    session.execute(Command::TogglePaneZoom);
    assert!(is_open(&session, 1));
    assert_eq!(started_from(&shells), ["a"]);
    close(session);
}

#[test]
fn what_a_tab_is_called_and_coloured_and_how_it_is_divided_is_what_the_file_says() {
    let mut named = tab_of(&["a", "b", "c"]);
    named.name = Some("work".to_owned());
    named.color = Some([0x02, 0x75, 0xd8]);
    let file = file_of(vec![tab_of(&["z"]), named], 0);
    let (mut session, _shells) = opened_on(&file);
    let titles = titles(&mut session);
    assert_eq!(titles[1], "work");
    let shapes = session.tabs.shapes();
    assert_eq!(shapes[1].color, Some(Rgb(0x02, 0x75, 0xd8)));
    assert_eq!(shapes[1].shape.panes().len(), 3);
    close(session);
}

#[test]
fn the_tabs_of_a_session_are_remembered_as_the_file_they_were_opened_from_says() {
    // The first pane is started the way new tabs are, and not with a
    // profile of its own, so it is the usual one wherever it was.
    let mut shown = tab_of(&["a", "b"]);
    shown.name = Some("shown".to_owned());
    let hidden = tab_of(&["c"]);
    let file = file_of(vec![hidden, shown], 1);
    let (session, _shells) = opened_on(&file);

    let mut expected = file.clone();
    let state::Node::Split(split) = &mut expected.tabs[1].layout else {
        panic!("a tab of two panes is a split");
    };
    split.first = state::Node::Pane(state::Pane {
        program: state::Program::Default,
        directory: None,
    });
    assert_eq!(session.remembered(None), expected);
    close(session);
}

// Panes that cannot be started.

#[test]
fn a_profile_that_cannot_be_started_is_replaced_by_the_default_one_and_a_notice_says_so() {
    let tabs = vec![tab_of(&["a"]), tab_of(&["Missing"])];
    let (mut session, shells) = opened_on(&file_of(tabs, 0));
    assert!(notice(&mut session).is_empty());

    session.select_tab(1);
    assert!(is_open(&session, 1));
    assert_eq!(started_from(&shells), ["Missing", "Usual"]);
    let told = notice(&mut session);
    assert_eq!(told.len(), 1);
    assert!(told[0].contains("ferterm-no-such-program"), "{told:?}");
    assert_eq!(session.tabs.tab_count(), 2);
    close(session);
}

#[test]
fn a_pane_that_cannot_be_started_at_all_is_closed_and_a_tab_with_no_pane_goes() {
    let tabs = vec![tab_of(&["a"]), tab_of(&["Doomed"])];
    let (mut session, shells) = opened_on(&file_of(tabs, 0));
    shells.fail();
    assert_eq!(session.tabs.tab_count(), 2);

    session.select_tab(1);
    assert!(!is_open(&session, 1));
    assert_eq!(session.tabs.tab_count(), 1);
    assert_eq!(session.tabs.active(), Some(0));
    assert!(!session.remember.is_holding());
    assert!(!notice(&mut session).is_empty());
    // The tab that was never there is not one that can be opened again.
    session.execute(Command::ReopenClosedTab);
    assert_eq!(session.tabs.tab_count(), 1);
    close(session);
}

#[test]
fn a_pane_of_a_tab_that_is_closed_unseen_is_not_started_by_anything() {
    let tabs = vec![tab_of(&["a"]), tab_of(&["b", "c"])];
    let (mut session, shells) = opened_on(&file_of(tabs, 0));
    session.close_tab_at(1);
    assert_eq!(session.tabs.tab_count(), 1);
    assert!(!session.remember.is_holding());
    assert!(started_from(&shells).is_empty());
    close(session);
}

// A tab that is opened again.

/// A session of three tabs with `a`, `b` and `c` in them, that has shown
/// them all.
fn three_tabs() -> (Session, Shells) {
    let mut second = tab_of(&["b1", "b2"]);
    second.name = Some("second".to_owned());
    second.color = Some([1, 2, 3]);
    second.focus = 1;
    let file = file_of(vec![tab_of(&["a"]), second, tab_of(&["c"])], 0);
    let (mut session, shells) = opened_on(&file);
    session.select_tab(1);
    session.select_tab(2);
    session.select_tab(0);
    (session, shells)
}

#[test]
fn the_tab_that_was_closed_comes_back_where_it_was_with_all_that_it_had() {
    let (mut session, shells) = three_tabs();
    let before = session.tabs.shapes()[1].clone();
    let started = started_from(&shells).len();
    session.close_tab_at(1);
    assert_eq!(session.tabs.tab_count(), 2);

    session.execute(Command::ReopenClosedTab);
    assert_eq!(session.tabs.tab_count(), 3);
    assert_eq!(session.tabs.active(), Some(1));
    let back = session.tabs.shapes()[1].clone();
    assert_eq!((back.name.as_deref(), back.color), (Some("second"), before.color));
    assert_eq!(back.shape.panes().len(), 2);
    // Its panes are new, and its shells are started with the profiles they
    // ran before, one of them as the first of the tab.
    let old = before.shape.panes();
    assert!(back.shape.panes().iter().all(|pane| !old.contains(pane)));
    assert_eq!(started_from(&shells)[started..], ["b1", "b2"]);
    // The pane that had the keyboard has it again.
    let focused = session.tabs.focused().unwrap();
    assert_eq!(back.shape.panes().iter().position(|pane| *pane == focused), Some(1));
    close(session);
}

#[test]
fn a_tab_that_is_opened_again_has_its_divisions_and_the_zoom_it_had() {
    let mut tab = tab_of(&["a", "b", "c"]);
    tab.zoom = Some(0);
    let (mut session, _shells) = opened_on(&file_of(vec![tab_of(&["z"]), tab], 1));
    let before = session.tabs.shapes()[1].clone();
    session.close_tab_at(1);
    session.execute(Command::ReopenClosedTab);
    let after = session.tabs.shapes()[1].clone();
    let shape = |tab: &crate::app::tabs::TabShape| format!("{:?}", tab.shape);
    // The same shape, as far as the numbers of the panes go.
    let digits = |text: String| text.replace(|c: char| c.is_ascii_digit(), "#");
    assert_eq!(digits(shape(&after)), digits(shape(&before)));
    assert!(after.zoomed.is_some());
    close(session);
}

#[test]
fn closed_tabs_come_back_the_last_one_first_and_then_there_are_none() {
    let (mut session, _shells) = three_tabs();
    session.close_tab_at(2);
    session.close_tab_at(1);
    assert_eq!(session.tabs.tab_count(), 1);

    session.execute(Command::ReopenClosedTab);
    assert_eq!(titles(&mut session)[1], "second");
    session.execute(Command::ReopenClosedTab);
    assert_eq!(session.tabs.tab_count(), 3);
    assert_eq!(titles(&mut session)[2], "c");

    session.execute(Command::ReopenClosedTab);
    assert_eq!(session.tabs.tab_count(), 3);
    close(session);
}

#[test]
fn only_the_last_ten_closed_tabs_can_be_opened_again() {
    let (mut session, _shells) = session();
    for _ in 0..13 {
        session.execute(Command::NewTab);
    }
    assert_eq!(session.tabs.tab_count(), 14);
    for _ in 0..13 {
        session.close_tab_at(1);
    }
    assert_eq!(session.tabs.tab_count(), 1);
    for _ in 0..13 {
        session.execute(Command::ReopenClosedTab);
    }
    assert_eq!(session.tabs.tab_count(), 11);
    close(session);
}

#[test]
fn a_tab_that_was_closed_before_it_was_shown_is_opened_again_with_what_it_was_to_run() {
    let tabs = vec![tab_of(&["a"]), tab_of(&["b", "c"])];
    let (mut session, shells) = opened_on(&file_of(tabs, 0));
    session.close_tab_at(1);
    session.execute(Command::ReopenClosedTab);
    assert_eq!(session.tabs.tab_count(), 2);
    assert_eq!(started_from(&shells), ["b", "c"]);
    close(session);
}

#[test]
fn a_pane_that_plays_a_recording_is_not_opened_again_and_a_tab_of_only_that_is_not_kept() {
    let (mut session, _shells) = session();
    session.execute(Command::NewTab);
    let pane = session.tabs.focused().unwrap();
    // The pane is made to play a recording by being replaced by one that
    // has no program, as `Pane::replay` makes it.
    let file = std::env::temp_dir().join(format!("ferterm-reopen-{}.cast", std::process::id()));
    std::fs::write(&file, "{\"version\": 2, \"width\": 80, \"height\": 24}\n").unwrap();
    session.panes.end(pane);
    let size = Size::new(80, 24);
    let started = session.panes.start_as(pane, size, Source::Recording(&file));
    assert!(started.is_ok());
    session.close_tab_at(1);
    let _ = std::fs::remove_file(&file);
    assert_eq!(session.tabs.tab_count(), 1);

    session.execute(Command::ReopenClosedTab);
    assert_eq!(session.tabs.tab_count(), 1);
    close(session);
}

// When the file is due.

#[test]
fn nothing_is_due_while_the_tabs_are_not_written_and_nothing_has_changed() {
    let (mut session, _shells) = session();
    session.execute(Command::NewTab);
    assert_eq!(session.due(), None);
    assert_eq!(asked_at(&mut session, 100), None);

    session.set_remembering(true);
    assert_eq!(session.due(), None);
    assert_eq!(asked_at(&mut session, 100), None);
    close(session);
}

#[test]
fn a_change_of_the_tabs_makes_the_file_due_a_moment_later_and_once() {
    let (mut session, _shells) = session();
    session.set_remembering(true);
    let before = Instant::now();
    session.execute(Command::NewTab);
    let due = session.due().expect("a tab was opened");
    assert!(due >= before + DELAY);

    // Not yet.
    assert_eq!(asked_at(&mut session, 0), None);
    let saved = session.take_remembered(due, || None).expect("it is due");
    assert_eq!(saved.tabs.len(), 2);
    assert_eq!(saved, session.remembered(None));
    session.wrote(saved);
    assert_eq!(session.due(), None);
    close(session);
}

#[test]
fn a_change_that_leaves_the_file_as_it_was_is_not_written() {
    let (mut session, _shells) = session();
    session.set_remembering(true);
    session.execute(Command::NewTab);
    let due = session.due().unwrap();
    let saved = session.take_remembered(due, || None).unwrap();
    session.wrote(saved);

    // Going to a tab and back changes nothing that the file holds, but for
    // which tab is shown, and that is back as it was.
    session.execute(Command::PreviousTab);
    session.execute(Command::NextTab);
    let due = session.due().expect("the tabs were touched");
    assert_eq!(session.take_remembered(due, || None), None);
    assert_eq!(session.due(), None);
    close(session);
}

#[test]
fn naming_and_colouring_and_moving_a_tab_each_make_the_file_due() {
    let (mut session, _shells) = session();
    session.execute(Command::NewTab);
    session.set_remembering(true);
    assert_eq!(session.due(), None);

    session.rename_active_tab("named");
    assert!(session.due().is_some());
    let saved = session.take_remembered(session.due().unwrap(), || None).unwrap();
    session.wrote(saved);
    assert_eq!(session.due(), None);

    session.execute(Command::MoveTabLeft);
    assert!(session.due().is_some());
    let saved = session.take_remembered(session.due().unwrap(), || None).unwrap();
    session.wrote(saved);

    session.color_active_tab(Some(Rgb(1, 2, 3)));
    assert!(session.due().is_some());
    close(session);
}

#[test]
fn the_last_state_is_given_whether_or_not_it_is_due_and_only_if_it_is_new() {
    let (mut session, _shells) = session();
    assert_eq!(session.take_last_remembered(None), None, "not written");

    session.set_remembering(true);
    let saved = session.take_last_remembered(None).expect("nothing was written");
    session.wrote(saved);
    assert_eq!(session.take_last_remembered(None), None);

    session.execute(Command::NewTab);
    let saved = session.take_last_remembered(None).expect("a tab was opened");
    assert_eq!(saved.tabs.len(), 2);
    close(session);
}

#[test]
fn the_window_is_asked_for_only_when_the_file_is_due() {
    let (mut session, _shells) = session();
    session.set_remembering(true);
    session.execute(Command::NewTab);
    let window = state::Window {
        width: 640,
        height: 480,
        position: None,
        maximised: false,
    };
    let mut asked = 0;
    assert_eq!(
        session.take_remembered(at(0), || {
            asked += 1;
            Some(window)
        }),
        None
    );
    assert_eq!(asked, 0);
    let due = session.due().unwrap();
    let saved = session.take_remembered(due, || Some(window)).unwrap();
    assert_eq!(saved.window, Some(window));
    close(session);
}

// Pinned tabs, and tabs that are put together and taken apart while some of
// their panes have not been started.

#[test]
fn a_pinned_tab_is_in_the_file_pinned_and_is_opened_pinned_again() {
    let pins = |session: &Session| -> Vec<bool> {
        session.tabs.tab_marks().map(|mark| mark.pinned).collect()
    };
    let mut second = tab_of(&["b"]);
    second.pinned = true;
    let file = file_of(vec![tab_of(&["a"]), second, tab_of(&["c"])], 0);
    let (mut session, _shells) = opened_on(&file);
    // The pinned tab is the first of the row, and the tab that was shown is
    // still the one.
    assert_eq!(pins(&session), [true, false, false]);
    assert_eq!(session.tabs.active(), Some(1));
    let remembered = session.remembered(None);
    let saved: Vec<bool> = remembered.tabs.iter().map(|tab| tab.pinned).collect();
    assert_eq!(saved, [true, false, false]);
    assert_eq!(remembered.active, 1);

    // Closed, the tab is brought back pinned, in its place among the pinned
    // tabs, and the file is due.
    session.set_remembering(true);
    session.close_tab_at(0);
    assert_eq!(pins(&session), [false, false]);
    session.execute(Command::ReopenClosedTab);
    assert_eq!(pins(&session), [true, false, false]);
    assert_eq!(session.tabs.active(), Some(0));
    assert!(session.due().is_some());
    close(session);
}

#[test]
fn pinning_a_tab_makes_the_file_due_and_the_file_says_so() {
    let (mut session, _shells) = session();
    session.execute(Command::NewTab);
    session.set_remembering(true);
    assert_eq!(session.due(), None);

    session.execute(Command::TogglePinTab);
    let due = session.due().expect("a tab was pinned");
    let saved = session.take_remembered(due, || None).unwrap();
    let pins: Vec<bool> = saved.tabs.iter().map(|tab| tab.pinned).collect();
    assert_eq!(pins, [true, false]);
    assert_eq!(saved.active, 0);
    session.wrote(saved);

    // And letting it go.
    session.execute(Command::TogglePinTab);
    let due = session.due().expect("a tab was let go");
    let saved = session.take_remembered(due, || None).unwrap();
    assert!(saved.tabs.iter().all(|tab| !tab.pinned));
    close(session);
}

#[test]
fn tabs_that_are_combined_bring_the_panes_that_were_not_started_and_they_start_when_there_is_room() {
    let tabs = vec![tab_of(&["a"]), tab_of(&["b", "c"]), tab_of(&["d"])];
    let (mut session, shells) = opened_on(&file_of(tabs, 1));
    assert_eq!(started_from(&shells), ["c"]);
    assert!(!is_open(&session, 2) && !is_open(&session, 3));

    session.execute(Command::CombineTabs);
    assert_eq!(session.tabs.tab_count(), 1);
    // Every pane of the one tab has cells, so every shell is started, in
    // the order of the row of the tabs that were joined.
    for number in 0..4 {
        assert!(is_open(&session, number), "pane {number}");
    }
    assert_eq!(started_from(&shells), ["c", "a", "d"]);
    assert!(!session.remember.is_holding());
    // The panes are side by side, the first of the tab first and the tabs
    // that were joined after it in the order of the row.
    let mut seen: Vec<char> = drawn(&mut session)[0].chars().filter(char::is_ascii_digit).collect();
    seen.dedup();
    assert_eq!(seen.into_iter().collect::<String>(), "0123");
    close(session);
}

#[test]
fn a_tab_that_is_exploded_has_a_tab_for_each_pane_and_those_not_started_start_when_shown() {
    // A tab of three panes with the one that was zoomed the only one that
    // is started.
    let mut tab = tab_of(&["a", "b", "c"]);
    tab.focus = 1;
    tab.zoom = Some(1);
    let (mut session, shells) = opened_on(&file_of(vec![tab], 0));
    assert!(is_open(&session, 0));
    assert!(!is_open(&session, 1) && !is_open(&session, 2));
    assert!(started_from(&shells).is_empty());

    session.execute(Command::ExplodeTab);
    assert_eq!(session.tabs.tab_count(), 3);
    assert_eq!(session.tabs.active(), Some(1));
    assert_eq!(session.tabs.focused(), Some(PaneId(0)));
    // Nothing is started by it: those panes are waiting, as they were.
    assert!(started_from(&shells).is_empty());
    assert!(session.remember.held(PaneId(1)).is_some());
    assert!(session.remember.held(PaneId(2)).is_some());

    // Each starts when its tab is shown, and with what the file said ran.
    session.select_tab(0);
    assert!(is_open(&session, 1) && !is_open(&session, 2));
    session.select_tab(2);
    assert!(is_open(&session, 1) && is_open(&session, 2));
    assert_eq!(started_from(&shells), ["a", "c"]);
    assert!(!session.remember.is_holding());
    close(session);
}
