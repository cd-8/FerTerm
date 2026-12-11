//! Tests of a tab that goes from one session to another, as when it is
//! dragged out of one window into another: its panes keep their shells and
//! their numbers, and the tab keeps what is its own.

use super::super::super::pane::tests::shell;
use super::*;
use crate::app::panes::PaneIds;
use crate::app::remember::{Restored, Start};
use crate::render::Rgb;
use crate::state;

/// Two sessions, each in a window of its own, that start panes with the
/// numbers of one program. The first has `GRID` cells for its panes, the
/// other `SMALL`.
fn two_windows() -> (Session, Session, Shells, Shells) {
    let ids = PaneIds::default();
    let (here, shells) = spawner();
    let (there, other_shells) = spawner();
    let session = |spawn, grid| {
        let panes = Panes::sharing(spawn, ids.clone());
        Session::starting(panes, grid, Keymap::default(), FONT_PX, ALPHABET, nowhere()).unwrap()
    };
    let one = session(here, GRID);
    let other = session(there, SMALL);
    (one, other, shells, other_shells)
}

/// A session with no tab, whose panes are numbered from 0.
fn empty_window() -> Session {
    let panes = Panes::new(spawner().0);
    Session::empty(panes, GRID, Keymap::default(), FONT_PX, ALPHABET, nowhere())
}

/// The numbers of the panes of the tab at `index`.
fn numbers(session: &Session, index: usize) -> Vec<u32> {
    let panes = session.tabs.panes_of(index).unwrap();
    panes.iter().map(|pane| pane.0).collect()
}

/// What the strip shows of each tab: its title and colour.
fn looks_of(session: &mut Session) -> Vec<(String, Option<Rgb>)> {
    let looks = session.tab_looks(false);
    looks
        .map(|look| (look.title.to_owned(), look.color))
        .collect()
}

/// The first window of `two_windows` with three tabs, in this order: the
/// tab of panes 2 and 3 side by side, named, coloured, pinned and zoomed on
/// pane 3; the tab of pane 0; the tab of pane 4, which is shown. The other
/// window has the pane 1.
fn busy_window() -> (Session, Session, Shells, Shells) {
    let (mut one, other, shells, other_shells) = two_windows();
    one.execute(Command::NewTab);
    one.execute(Command::Split(Right));
    assert!(one.tabs.rename_tab(1, "build"));
    assert!(one.tabs.set_tab_color(1, Some(Rgb(1, 2, 3))));
    assert!(one.tabs.pin_tab(1, true));
    one.execute(Command::TogglePaneZoom);
    one.select_tab(1);
    one.execute(Command::NewTab);
    assert_eq!(numbers(&one, 0), [2, 3]);
    assert_eq!(numbers(&one, 1), [0]);
    assert_eq!(numbers(&one, 2), [4]);
    (one, other, shells, other_shells)
}

#[test]
fn a_tab_moved_to_another_session_has_all_it_had_and_is_shown() {
    let (mut one, mut other, _shells, _others) = busy_window();
    one.select_tab(0);
    for (number, text) in [(2, "in-one"), (3, "in-two")] {
        pane_of(&mut one, number)
            .terminal_mut()
            .advance(text.as_bytes());
    }

    let parts = one.take_tab(0).expect("there is a tab");
    assert_eq!(parts.panes(), [PaneId(2), PaneId(3)]);
    // It is gone from the one, and the tab after it is shown.
    assert_eq!(one.tabs.tab_count(), 2);
    assert!(!one.owns(PaneId(2)) && !one.owns(PaneId(3)) && one.owns(PaneId(4)));
    assert!(!is_open(&one, 2) && !is_open(&one, 3));
    assert_eq!((one.active_tab(), one.tabs.focused()), (0, Some(PaneId(0))));
    assert_eq!(drawn(&mut one)[0], "0".repeat(usize::from(GRID.cols)));

    assert!(other.put_tab(parts, 9).is_ok());
    assert_eq!(other.tabs.tab_count(), 2);
    assert_eq!(other.active_tab(), 0, "a pinned tab is first of the row");
    assert_eq!(numbers(&other, 0), [2, 3]);
    assert!(other.owns(PaneId(2)) && other.owns(PaneId(3)));
    // The panes are the same panes: the numbers, and what their terminals
    // show, the zoom, the focus, and what the strip says of the tab.
    assert_eq!(rows(pane_of(&mut other, 2))[0], "in-one");
    assert_eq!(rows(pane_of(&mut other, 3))[0], "in-two");
    assert!(other.tabs.is_zoomed());
    assert_eq!(other.tabs.focused(), Some(PaneId(3)));
    let looked = looks_of(&mut other);
    assert_eq!(looked[0], ("build".to_owned(), Some(Rgb(1, 2, 3))));
    assert!(other.tabs.tab_marks().next().unwrap().pinned);
    // Nothing of it was closed: it is not one to open again in either.
    assert_eq!(one.remember.buried(), 0);
    assert_eq!(other.remember.buried(), 0);
}

#[test]
fn the_panes_of_a_tab_moved_fit_the_cells_of_the_window_they_go_to() {
    let (mut one, mut other, _shells, _others) = busy_window();
    // Unzoomed, the two panes share the cells of the window they are in.
    one.select_tab(0);
    one.execute(Command::TogglePaneZoom);
    assert_eq!(pane_of(&mut one, 2).terminal().size().cols, 40);
    assert!(drawn(&mut one)[0].starts_with(&"2".repeat(40)));

    let parts = one.take_tab(0).unwrap();
    other.put_tab(parts, 0).unwrap();
    let after = drawn(&mut other);
    assert_eq!(after.len(), usize::from(SMALL.rows));
    assert_eq!(after[0], "2222222222|3333333333");
    for number in [2, 3] {
        let size = pane_of(&mut other, number).terminal().size();
        assert_eq!(size, Size::new(10, 7), "pane {number}");
    }
}

#[test]
fn the_tab_that_was_shown_is_the_one_that_goes_and_the_one_next_to_it_takes_its_place() {
    let (mut one, mut other, _shells, _others) = busy_window();
    assert_eq!(one.active_tab(), 2);
    let parts = one.take_tab(2).unwrap();
    assert_eq!(parts.panes(), [PaneId(4)]);
    assert_eq!(one.tabs.tab_count(), 2);
    assert_eq!((one.active_tab(), one.tabs.focused()), (1, Some(PaneId(0))));
    // The pane with the focus is the one that is typed to.
    assert_eq!(pane(&one).id(), PaneId(0));
    other.put_tab(parts, 0).unwrap();
    assert_eq!(numbers(&other, 0), [4]);
    assert_eq!(other.tabs.focused(), Some(PaneId(4)));
    assert_eq!(drawn(&mut other)[0], "4".repeat(usize::from(SMALL.cols)));

    // A tab that was out of sight leaves the tab on show as it was.
    let parts = one.take_tab(0).unwrap();
    assert_eq!(parts.panes(), [PaneId(2), PaneId(3)]);
    assert_eq!((one.active_tab(), one.tabs.focused()), (0, Some(PaneId(0))));
    assert_eq!(one.tabs.tab_count(), 1);
}

#[test]
fn the_only_tab_can_be_taken_and_leaves_a_session_that_is_over() {
    let (mut one, _other, _shells, _others) = two_windows();
    assert!(one.take_tab(1).is_none(), "there is no such tab");
    let parts = one.take_tab(0).unwrap();
    assert!(one.is_over());
    assert!(!one.quit_asked());
    assert!(!one.owns(PaneId(0)));

    // A window of no tab at all is given the tab.
    let mut empty = empty_window();
    assert!(empty.is_over());
    assert!(empty.put_tab(parts, 0).is_ok());
    assert!(!empty.is_over());
    assert_eq!(empty.tabs.tab_count(), 1);
    assert_eq!(empty.tabs.focused(), Some(PaneId(0)));
    assert_eq!(drawn(&mut empty)[0], "0".repeat(usize::from(GRID.cols)));
    assert!(empty.close(TIMEOUT));
}

#[test]
fn a_tab_is_taken_back_by_the_session_it_came_from() {
    let (mut one, _other, _shells, _others) = busy_window();
    let parts = one.take_tab(1).unwrap();
    assert_eq!(one.tabs.tab_count(), 2);
    assert!(one.put_tab(parts, 1).is_ok());
    assert_eq!(one.tabs.tab_count(), 3);
    assert_eq!(one.active_tab(), 1);
    assert!(one.owns(PaneId(0)));
}

#[test]
fn a_tab_with_a_pane_of_the_session_is_given_back_and_nothing_changes() {
    let (mut one, _other, _shells, _others) = busy_window();
    // Pane 0 of both is the same number, which the sessions of the program
    // never have: a tab that holds it cannot join the session that has it.
    let (mut also, ..) = two_windows();
    let parts = also.take_tab(0).unwrap();
    assert_eq!(parts.panes(), [PaneId(0)]);
    let before = numbers(&one, 1);
    let Err(parts) = one.put_tab(parts, 0) else {
        panic!("a pane that is held was put in");
    };
    assert_eq!(parts.panes(), [PaneId(0)]);
    assert_eq!(one.tabs.tab_count(), 3);
    assert_eq!(numbers(&one, 1), before);
}

#[test]
fn a_shell_goes_on_running_in_the_session_it_was_moved_to_and_wakes_it() {
    let (mut one, mut other, shells, _others) = two_windows();
    *shells.program.borrow_mut() = shell("cmd.exe", &["/k", "echo before-the-move"]);
    one.execute(Command::NewTab);
    let moving = PaneId(2);
    let shows = |session: &mut Session, text: &str| {
        let rows = rows(pane_of(session, moving.0));
        rows.iter().any(|row| row == text)
    };
    // Its output is applied where the tab is.
    while !shows(&mut one, "before-the-move") {
        let woken = shells.wake();
        one.woken(woken);
        while one.pump(Duration::from_millis(4)) {}
    }

    let parts = one.take_tab(1).unwrap();
    other.put_tab(parts, 1).unwrap();
    assert!(!one.owns(moving) && other.owns(moving));
    assert!(shows(&mut other, "before-the-move"));

    // What the program prints from now on is heard by the session that has
    // the pane now: the wake is for the number of the pane, and that is
    // still the one it was started with. The wakes of the other pane, which
    // did not move, are still the first session's.
    pane_of(&mut other, moving.0).send_text("echo after-the-move\r");
    while !shows(&mut other, "after-the-move") {
        let woken = shells.wake();
        let owner = if other.owns(woken) {
            &mut other
        } else {
            &mut one
        };
        assert!(owner.owns(woken), "{woken:?}");
        owner.woken(woken);
        while owner.pump(Duration::from_millis(4)) {}
    }
    assert!(one.close(TIMEOUT));
    assert!(other.close(TIMEOUT));
}

#[test]
fn a_pane_that_has_no_shell_yet_goes_with_what_starts_it_and_is_started_where_it_is_shown() {
    // Two tabs, of which the second was not shown since the program
    // started: its pane is held back, with what starts it.
    let tab = |name: &str| {
        let pane = state::Pane {
            program: state::Program::Profile(name.to_owned()),
            directory: None,
        };
        state::Tab::of(pane)
    };
    let file = state::Saved {
        tabs: vec![tab("a"), tab("b")],
        active: 0,
        window: None,
    };
    let restored = Restored::new(&file, |_| Start::of(None)).unwrap();
    let (spawn, _shells) = spawner();
    let keymap = Keymap::default();
    let mut one =
        Session::restore(GRID, spawn, keymap, FONT_PX, ALPHABET, nowhere(), restored).unwrap();
    assert!(!is_open(&one, 1) && one.owns(PaneId(1)));

    let parts = one.take_tab(1).unwrap();
    assert_eq!(parts.panes(), [PaneId(1)]);
    assert!(!one.owns(PaneId(1)) && one.remember.held(PaneId(1)).is_none());

    let mut other = empty_window();
    other.panes.reserve(10);
    assert!(other.put_tab(parts, 0).is_ok());
    // Shown, so started, in the cells it has there.
    assert!(is_open(&other, 1));
    assert_eq!(drawn(&mut other)[0], "1".repeat(usize::from(GRID.cols)));
    // The numbers that the session gives out are not those of a pane it has.
    assert_eq!(other.panes.next_id(), PaneId(10));
    assert!(other.close(TIMEOUT));
    assert!(one.close(TIMEOUT));
}

#[test]
fn tabs_opened_in_a_window_of_no_tab_are_numbered_after_the_panes_there_are() {
    let tab = |names: &[&str]| {
        let pane = |name: &str| {
            state::Node::Pane(state::Pane {
                program: state::Program::Profile(name.to_owned()),
                directory: None,
            })
        };
        let (last, rest) = names.split_last().unwrap();
        let mut layout = pane(last);
        for name in rest.iter().rev() {
            layout = state::Node::Split(Box::new(state::Split {
                axis: state::Axis::Vertical,
                share: 30_000,
                first: pane(name),
                second: layout,
            }));
        }
        state::Tab {
            layout,
            ..state::Tab::of(state::Pane {
                program: state::Program::Default,
                directory: None,
            })
        }
    };
    let file = state::Saved {
        tabs: vec![tab(&["a"]), tab(&["b", "c"])],
        active: 1,
        window: None,
    };
    let restored = Restored::new(&file, |_| Start::of(None)).unwrap();

    // One window has the pane 0 already, and another is opened.
    let (one, other, _shells, _others) = two_windows();
    assert_eq!(one.panes.next_id(), PaneId(2));
    let mut empty = Session::empty(
        Panes::sharing(spawner().0, PaneIds::default()),
        GRID,
        Keymap::default(),
        FONT_PX,
        ALPHABET,
        nowhere(),
    );
    empty.panes.reserve(2);
    empty.open_restored(&restored);

    // The tab of the file that was shown, and the tabs after the panes 0
    // and 1 that the other windows have.
    assert_eq!(empty.tabs.tab_count(), 2);
    assert_eq!(empty.tabs.active(), Some(1));
    assert_eq!(numbers(&empty, 0), [2]);
    assert_eq!(numbers(&empty, 1), [3, 4]);
    assert_eq!(empty.panes.next_id(), PaneId(5));
    // Only the tab that is shown has shells yet.
    assert!(!is_open(&empty, 2) && is_open(&empty, 3) && is_open(&empty, 4));
    assert!(empty.owns(PaneId(2)));
    assert!(!one.owns(PaneId(2)) && !other.owns(PaneId(3)));
    empty.select_tab(0);
    assert!(is_open(&empty, 2));
    assert!(empty.close(TIMEOUT));
    assert!(one.close(TIMEOUT));
    assert!(other.close(TIMEOUT));
}

#[test]
fn the_command_to_move_a_tab_out_asks_the_window_for_the_tab_that_is_on_show() {
    let (mut one, _other, _shells, _others) = busy_window();
    one.select_tab(1);
    one.execute(Command::MoveTabToNewWindow);
    assert_eq!(
        one.take_window_requests(),
        [WindowRequest::TabToNewWindow(1)]
    );
    // The tab is still where it is: the window moves it.
    assert_eq!(one.tabs.tab_count(), 3);
    assert!(one.owns(PaneId(0)));

    // Through the menu of the tab, which shows it first.
    one.select_tab(0);
    one.execute(Command::MoveTabToNewWindow);
    assert_eq!(
        one.take_window_requests(),
        [WindowRequest::TabToNewWindow(0)]
    );
}

#[test]
fn a_window_of_one_tab_says_that_it_is_the_window_already_and_asks_for_nothing() {
    let (mut one, _other, _shells, _others) = two_windows();
    one.execute(Command::MoveTabToNewWindow);
    assert_eq!(one.take_window_requests(), []);
    let told = one.overlay().notice.join(" ");
    assert_eq!(told, "this is the only tab of its window");
    assert_eq!(one.tabs.tab_count(), 1);
}

#[test]
fn a_tab_that_shows_the_settings_goes_on_showing_them_in_the_window_it_goes_to() {
    let (mut one, mut other, _shells, _others) = two_windows();
    one.execute(Command::OpenSettings);
    assert_eq!(one.tabs.tab_count(), 2);
    assert!(one.take_settings_wanted());
    let page = one.tabs.panes_of(1).unwrap()[0];
    assert!(pane_of(&mut one, page.0).is_page());

    let parts = one.take_tab(1).unwrap();
    // The tab has no shell to be held for or to start, and is not one that
    // the file of tabs remembers.
    assert_eq!(parts.panes(), [page]);
    assert_eq!(one.tabs.tab_count(), 1);
    assert_eq!(one.remembered(None).tabs.len(), 1);
    other.put_tab(parts, 1).unwrap();

    assert_eq!(other.tabs.tab_count(), 2);
    assert_eq!(other.active_tab(), 1);
    assert!(pane_of(&mut other, page.0).is_page());
    assert_eq!(other.remembered(None).tabs.len(), 1);
    // It is given the file again, as a page that is opened is, and what this
    // window knows.
    assert!(other.take_settings_wanted());
    assert_eq!(other.title(), "Settings");
    // Keys are the page's still.
    press(&mut other, "j");
    assert!(pane_of(&mut other, page.0).is_page());
}
