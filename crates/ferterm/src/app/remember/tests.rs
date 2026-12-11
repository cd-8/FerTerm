//! Tests of what a window remembers of its tabs: the notes of tabs and the
//! file's account of them, the numbering of tabs that are opened again, and
//! the closed tabs and the writing of the file that a session keeps.

use std::path::PathBuf;

use super::*;
use crate::app::tabs::Axis;
use crate::profiles::{OnExit, Run, Serial, Ssh, Telnet};

fn pane(number: u32) -> PaneId {
    PaneId(number)
}

fn leaf(number: u32) -> Box<Shape> {
    Box::new(Shape::Pane(pane(number)))
}

fn fork(axis: Axis, share: u32, first: Box<Shape>, second: Box<Shape>) -> Box<Shape> {
    Box::new(Shape::Split {
        axis,
        share,
        first,
        second,
    })
}

/// A profile that is called `name`, runs `cmd.exe` and starts in `directory`.
fn named(name: &str, directory: Option<&str>) -> Profile {
    Profile {
        name: name.to_owned(),
        directory: directory.map(PathBuf::from),
        ..Profile::program("cmd.exe", Vec::new())
    }
}

fn ssh(user: &str, host: &str, port: Option<u16>) -> Ssh {
    Ssh {
        user: Some(user.to_owned()),
        port,
        ..Ssh::to(host)
    }
}

/// A tab of the panes 1, 2 and 3, as `three_in_a_row` makes of them, with
/// what starts each: pane 1 the usual, 2 the profile "Build" in `C:\work`
/// and 3 a connection typed as `ada@example.com:2222`.
fn three() -> TabNote {
    let tab = TabShape {
        shape: *fork(
            Axis::Vertical,
            30_000,
            leaf(1),
            fork(Axis::Horizontal, 40_000, leaf(2), leaf(3)),
        ),
        focused: pane(2),
        zoomed: Some(pane(2)),
        name: Some("build & test".to_owned()),
        color: Some(Rgb(0x02, 0x75, 0xd8)),
        pinned: false,
    };
    let connection = Profile::connecting(ssh("ada", "example.com", Some(2222)));
    let starts = HashMap::from([
        (pane(1), Start::of(None)),
        (pane(2), Start::of(Some(named("Build", Some(r"C:\work"))))),
        (pane(3), Start::of(Some(connection))),
    ]);
    TabNote { tab, starts }
}

/// A tab of one pane that is started with `start`.
fn single(number: u32, start: Option<Start>) -> TabNote {
    TabNote {
        tab: TabShape {
            shape: Shape::Pane(pane(number)),
            focused: pane(number),
            zoomed: None,
            name: None,
            color: None,
            pinned: false,
        },
        starts: start.map(|start| (pane(number), start)).into_iter().collect(),
    }
}

fn usual() -> Start {
    Start::of(None)
}

fn saved_pane(program: state::Program, directory: Option<&str>) -> state::Pane {
    state::Pane {
        program,
        directory: directory.map(PathBuf::from),
    }
}

// What the file holds.

#[test]
fn a_tab_is_saved_with_the_names_of_what_ran_in_its_panes_and_where() {
    let file = saved(&[three()], 0, None);
    let expected = state::Tab {
        name: Some("build & test".to_owned()),
        color: Some([0x02, 0x75, 0xd8]),
        pinned: false,
        // The panes in the order they are listed in: 1, 2 and 3.
        focus: 1,
        zoom: Some(1),
        layout: state::Node::Split(Box::new(state::Split {
            axis: state::Axis::Vertical,
            share: 30_000,
            first: state::Node::Pane(saved_pane(state::Program::Default, None)),
            second: state::Node::Split(Box::new(state::Split {
                axis: state::Axis::Horizontal,
                share: 40_000,
                first: state::Node::Pane(saved_pane(
                    state::Program::Profile("Build".to_owned()),
                    Some(r"C:\work"),
                )),
                second: state::Node::Pane(saved_pane(
                    state::Program::Connect("ada@example.com:2222".to_owned()),
                    None,
                )),
            })),
        })),
    };
    assert_eq!(file.tabs, [expected]);
    assert_eq!((file.active, file.window), (0, None));
}

#[test]
fn a_profile_with_no_name_is_the_usual_one_wherever_it_starts() {
    let plain = Start::of(Some(named("", Some(r"D:\here"))));
    let file = saved(&[single(0, Some(plain))], 0, None);
    assert_eq!(
        file.tabs[0].layout,
        state::Node::Pane(saved_pane(state::Program::Default, Some(r"D:\here")))
    );
}

#[test]
fn a_connection_is_saved_as_what_was_typed_only_where_that_makes_the_same_one() {
    let program = |profile: Profile| program_of(&profile);
    let typed = Profile::connecting(ssh("ada", "example.com", Some(22)));
    assert_eq!(
        program(typed.clone()),
        state::Program::Connect("ada@example.com:22".to_owned())
    );
    // An address with brackets reads as the host that it is.
    let v6 = Profile::connecting(ssh("ada", "::1", Some(22)));
    assert_eq!(
        program(v6),
        state::Program::Connect("ada@[::1]:22".to_owned())
    );
    // The on-exit that the catalog gave it, and the directory, are no
    // part of what was typed.
    let mut again = typed.clone();
    again.on_exit = OnExit::Keep;
    again.directory = Some(PathBuf::from(r"C:\x"));
    assert!(matches!(program(again), state::Program::Connect(_)));

    // A profile of the config file that connects, with the same name as
    // what it connects to or not, is the profile, found by its name.
    for different in [
        Profile {
            env: vec![("A".into(), "b".into())],
            ..typed.clone()
        },
        Profile {
            tab_color: Some([1, 2, 3]),
            ..typed.clone()
        },
        Profile {
            color_scheme: Some("Dracula".to_owned()),
            ..typed.clone()
        },
        Profile {
            name: "prod".to_owned(),
            ..typed.clone()
        },
        // It goes through a host, which what was typed would not.
        Profile::connecting(Ssh {
            jump_host: Some("bastion".to_owned()),
            ..ssh("ada", "example.com", Some(22))
        }),
    ] {
        assert_eq!(
            program(different.clone()),
            state::Program::Profile(different.name.clone())
        );
    }
}

#[test]
fn a_telnet_connection_and_a_serial_port_are_saved_as_what_was_typed_to_make_them() {
    let telnet = |host: &str, port: u16| {
        let host = host.to_owned();
        Profile::connection(Run::Telnet(Telnet { host, port }))
    };
    let port = |name: &str, baud: u32| {
        let mut serial = Serial::on(name);
        serial.settings.baud = baud;
        Profile::connection(Run::Serial(serial))
    };
    for (profile, typed) in [
        (telnet("example.com", 23), "telnet://example.com:23"),
        (telnet("example.com", 2323), "telnet://example.com:2323"),
        (telnet("::1", 23), "telnet://[::1]:23"),
        (port("COM3", 115_200), "COM3:115200"),
        (port("COM12", 9_600), "COM12:9600"),
    ] {
        assert_eq!(program_of(&profile), state::Program::Connect(typed.to_owned()));
        // What is typed makes the connection that it was, which is what
        // reading the file back does.
        let again = profiles::quick_connect(typed).unwrap();
        assert_eq!(again.run, profile.run, "{typed}");
    }

    // A port that is set up in ways that what is typed cannot say is a
    // profile, and is found by its name.
    let mut serial = Serial::on("COM3");
    serial.local_echo = true;
    let echoing = Profile::connection(Run::Serial(serial));
    assert_eq!(program_of(&echoing), state::Program::Profile("COM3".to_owned()));
    let mut serial = Serial::on("COM4");
    serial.settings.data_bits = crate::serial::DataBits::Seven;
    let sevens = Profile::connection(Run::Serial(serial));
    assert_eq!(program_of(&sevens), state::Program::Profile("COM4".to_owned()));
}

#[test]
fn a_directory_that_is_remembered_of_a_connection_is_none() {
    let typed = Profile::connecting(Ssh {
        port: Some(22),
        ..Ssh::to("example.com")
    });
    let here = Profile {
        directory: Some(PathBuf::from("/home/ada")),
        ..typed
    };
    let file = saved(&[single(0, Some(Start::of(Some(here))))], 0, None);
    assert_eq!(
        file.tabs[0].layout,
        state::Node::Pane(saved_pane(
            state::Program::Connect("example.com:22".to_owned()),
            None
        ))
    );
}

#[test]
fn a_pane_that_plays_a_recording_is_left_out_with_its_split() {
    // Pane 2, which has the focus and the zoom, is the one that has no start.
    let mut note = three();
    note.starts.remove(&pane(2));
    let file = saved(&[note], 0, None);
    let tab = &file.tabs[0];
    // What is left of the split of 2 and 3 is 3, beside 1, and the share of
    // the line between them is kept.
    let state::Node::Split(split) = &tab.layout else {
        panic!("{tab:?}");
    };
    assert_eq!((split.axis, split.share), (state::Axis::Vertical, 30_000));
    assert!(matches!(split.second, state::Node::Pane(_)));
    assert_eq!(tab.layout.count(), 2);
    // The focus goes to the first pane, and nothing is zoomed.
    assert_eq!((tab.focus, tab.zoom), (0, None));
}

#[test]
fn a_tab_with_nothing_to_start_again_is_left_out_and_the_shown_one_moves_on() {
    let notes = [
        single(0, Some(usual())),
        single(1, None),
        single(2, None),
        single(3, Some(usual())),
    ];
    // The shown tab is one that is left out: the next that is not.
    assert_eq!(saved(&notes, 1, None).active, 1);
    assert_eq!(saved(&notes, 2, None).active, 1);
    assert_eq!(saved(&notes, 0, None).active, 0);
    // Past every tab there is: the last.
    assert_eq!(saved(&notes, 9, None).active, 1);
    assert_eq!(saved(&notes, 0, None).tabs.len(), 2);

    let none = saved(&[single(0, None)], 0, None);
    assert_eq!((none.tabs.len(), none.active), (0, 0));
    assert_eq!(saved(&[], 0, None), state::Saved::default());
}

#[test]
fn the_window_is_saved_as_it_is_given() {
    let window = state::Window {
        width: 1000,
        height: 700,
        position: Some((-20, 30)),
        maximised: true,
    };
    assert_eq!(saved(&[], 0, Some(window)).window, Some(window));
}

#[test]
fn a_tab_with_more_panes_or_splits_than_the_file_is_read_back_with_is_left_out() {
    // A tab of `count` panes, each divided off the one before.
    let row = |count: u32| {
        let mut shape = Shape::Pane(pane(count - 1));
        for number in (0..count - 1).rev() {
            shape = *fork(Axis::Vertical, 100, leaf(number), Box::new(shape));
        }
        let starts = shape.panes().into_iter().map(|pane| (pane, usual()));
        let starts = starts.collect();
        let tab = TabShape {
            shape,
            focused: pane(0),
            zoomed: None,
            name: None,
            color: None,
            pinned: false,
        };
        TabNote { tab, starts }
    };

    // Too many panes: the tab is left out and the others are not.
    let file = saved(&[row(state::MAX_PANES as u32 + 1), single(0, Some(usual()))], 1, None);
    assert_eq!(file.tabs.len(), 1);
    assert_eq!(file.active, 0);

    // Nested deeper than the file is read back: the deepest panes are left
    // out, and the file can be read back with the rest.
    let deep = state::MAX_DEPTH as u32 + 10;
    assert!(deep < state::MAX_PANES as u32);
    let file = saved(&[row(deep), single(0, Some(usual()))], 0, None);
    assert_eq!(file.tabs.len(), 2);
    assert_eq!(file.tabs[0].layout.count(), state::MAX_DEPTH);
    let folder = std::env::temp_dir().join(format!("ferterm-remember-{}", std::process::id()));
    let path = state::file_in(&folder);
    state::save(&path, std::slice::from_ref(&file)).unwrap();
    let read = state::load(&path);
    let _ = std::fs::remove_dir_all(&folder);
    assert_eq!(read, Some(vec![file]));

    // More tabs than the file is read back with.
    let notes: Vec<TabNote> = (0..state::MAX_TABS as u32 + 5)
        .map(|number| single(number, Some(usual())))
        .collect();
    assert_eq!(saved(&notes, 0, None).tabs.len(), state::MAX_TABS);
}

// Tabs made again.

/// The profile that `resolve` makes of what a file says ran in a pane,
/// without any catalog: its name is what was in the file.
fn resolve(pane: &state::Pane) -> Start {
    let profile = match &pane.program {
        state::Program::Default => named("", None),
        state::Program::Profile(name) => named(name, None),
        state::Program::Connect(target) => {
            let quick = profiles::quick_connect(target).unwrap();
            Profile::connection(quick.run)
        }
    };
    let directory = pane.directory.clone();
    Start::of(Some(Profile { directory, ..profile }))
}

/// Three tabs: one pane, three panes, two panes.
fn session_on_file() -> state::Saved {
    let one = state::Tab::of(saved_pane(state::Program::Default, Some(r"C:\a")));
    let pane = |name: &str| {
        state::Node::Pane(saved_pane(
            state::Program::Profile(name.to_owned()),
            Some(r"C:\b"),
        ))
    };
    let split = |axis, share, first, second| {
        state::Node::Split(Box::new(state::Split {
            axis,
            share,
            first,
            second,
        }))
    };
    let three = state::Tab {
        name: Some("three".to_owned()),
        color: Some([9, 8, 7]),
        pinned: false,
        focus: 2,
        zoom: Some(2),
        layout: split(
            state::Axis::Vertical,
            20_000,
            pane("a"),
            split(state::Axis::Horizontal, 50_000, pane("b"), pane("c")),
        ),
    };
    let two = state::Tab {
        name: None,
        color: None,
        pinned: false,
        focus: 0,
        zoom: None,
        layout: split(state::Axis::Horizontal, 9, pane("d"), pane("e")),
    };
    state::Saved {
        tabs: vec![one, three, two],
        active: 1,
        window: None,
    }
}

#[test]
fn the_pane_with_the_focus_in_the_tab_that_was_shown_is_the_first_pane() {
    let restored = Restored::new(&session_on_file(), resolve).unwrap();
    assert_eq!(restored.active, 1);
    let shown = &restored.tabs[1];
    assert_eq!(shown.tab.focused, FIRST_PANE);
    assert_eq!(shown.tab.zoomed, Some(FIRST_PANE));
    // The panes of the tab that was shown are numbered next, in order, and
    // those of the others after them, tab by tab.
    assert_eq!(shown.tab.shape.panes(), [pane(1), pane(2), pane(0)]);
    assert_eq!(restored.tabs[0].tab.shape.panes(), [pane(3)]);
    assert_eq!(restored.tabs[2].tab.shape.panes(), [pane(4), pane(5)]);
    assert_eq!(restored.pane_count(), 6);
}

#[test]
fn every_pane_gets_the_start_of_what_the_file_says_ran_in_it() {
    let restored = Restored::new(&session_on_file(), resolve).unwrap();
    let start = |number: u32| {
        let found = restored.tabs.iter().find_map(|tab| tab.starts.get(&pane(number)));
        let profile = found.unwrap().profile.as_ref().unwrap();
        (profile.name.clone(), profile.directory.clone())
    };
    assert_eq!(start(0), ("c".to_owned(), Some(PathBuf::from(r"C:\b"))));
    assert_eq!(start(1).0, "a");
    assert_eq!(start(2).0, "b");
    assert_eq!(start(3), (String::new(), Some(PathBuf::from(r"C:\a"))));
    assert_eq!(start(4).0, "d");
    assert_eq!(start(5).0, "e");
    // The first of them is the one that has the window to open on.
    assert_eq!(restored.first().unwrap().profile.as_ref().unwrap().name, "c");
}

#[test]
fn the_panes_of_the_tab_that_was_shown_are_told_from_those_of_the_others() {
    let restored = Restored::new(&session_on_file(), resolve).unwrap();
    let mut shown: Vec<u32> = restored.shown().map(|(pane, _)| pane.0).collect();
    shown.sort_unstable();
    assert_eq!(shown, [0, 1, 2]);
    let mut hidden: Vec<u32> = restored.hidden().map(|(pane, _)| pane.0).collect();
    hidden.sort_unstable();
    assert_eq!(hidden, [3, 4, 5]);
}

#[test]
fn what_the_file_says_of_a_tab_is_what_the_tab_is() {
    let restored = Restored::new(&session_on_file(), resolve).unwrap();
    let tab = &restored.tabs[1].tab;
    assert_eq!(tab.name.as_deref(), Some("three"));
    assert_eq!(tab.color, Some(Rgb(9, 8, 7)));
    assert_eq!(
        tab.shape,
        *fork(
            Axis::Vertical,
            20_000,
            leaf(1),
            fork(Axis::Horizontal, 50_000, leaf(2), leaf(0))
        )
    );
    assert_eq!(restored.tabs[2].tab.name, None);
}

#[test]
fn what_is_restored_is_saved_as_it_was() {
    let window = state::Window {
        width: 900,
        height: 600,
        position: None,
        maximised: false,
    };
    let mut file = session_on_file();
    file.window = Some(window);
    let restored = Restored::new(&file, resolve).unwrap();
    let again = saved(&restored.tabs, restored.active, file.window);
    assert_eq!(again, file);
}

#[test]
fn a_session_of_no_tabs_restores_nothing() {
    assert!(Restored::new(&state::Saved::default(), resolve).is_none());
}

#[test]
fn a_tab_that_is_shown_past_the_last_is_the_last() {
    let mut file = session_on_file();
    file.active = 40;
    assert_eq!(Restored::new(&file, resolve).unwrap().active, 2);
}

#[test]
fn a_tab_restored_makes_the_model_of_tabs_it_describes() {
    use crate::app::tabs::Tabs;

    let restored = Restored::new(&session_on_file(), resolve).unwrap();
    let shapes: Vec<TabShape> = restored.tabs.iter().map(|note| note.tab.clone()).collect();
    let tabs = Tabs::restore(&shapes, restored.active).unwrap();
    assert_eq!(tabs.shapes(), shapes);
    assert_eq!(tabs.focused(), Some(FIRST_PANE));
    assert_eq!(tabs.tab_count(), 3);
    assert!(tabs.is_zoomed());
    let mut held: Vec<u32> = tabs.panes().iter().map(|pane| pane.0).collect();
    held.sort_unstable();
    assert_eq!(held, (0..restored.pane_count()).collect::<Vec<_>>());
}

#[test]
fn a_tab_that_is_opened_again_has_panes_of_its_own() {
    let note = three();
    let again = note.renumbered(10);
    assert_eq!(again.tab.shape.panes(), [pane(10), pane(11), pane(12)]);
    // Everything that went with a pane goes with its number.
    assert_eq!(again.tab.focused, pane(11));
    assert_eq!(again.tab.zoomed, Some(pane(11)));
    assert_eq!(again.starts[&pane(10)], note.starts[&pane(1)]);
    assert_eq!(again.starts[&pane(11)], note.starts[&pane(2)]);
    assert_eq!(again.starts[&pane(12)], note.starts[&pane(3)]);
    assert_eq!(again.starts.len(), 3);
    assert_eq!((&again.tab.name, again.tab.color), (&note.tab.name, note.tab.color));
    // It is the same tab, and is saved as the same.
    assert_eq!(saved(&[again], 0, None), saved(&[note], 0, None));
}

// What a session keeps.

fn at(seconds: u64) -> Instant {
    static START: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
    *START.get_or_init(Instant::now) + Duration::from_secs(seconds)
}

#[test]
fn the_tabs_that_were_closed_come_back_the_last_one_first() {
    let mut remember = Remember::default();
    assert!(remember.raise().is_none());
    remember.bury(0, single(0, Some(usual())));
    remember.bury(3, single(1, Some(usual())));
    assert_eq!(remember.buried(), 2);
    let (index, note) = remember.raise().unwrap();
    assert_eq!((index, note.tab.focused), (3, pane(1)));
    let (index, note) = remember.raise().unwrap();
    assert_eq!((index, note.tab.focused), (0, pane(0)));
    assert!(remember.raise().is_none());
}

#[test]
fn only_the_last_ten_tabs_that_were_closed_are_kept() {
    let mut remember = Remember::default();
    for number in 0..CLOSED_TABS as u32 + 4 {
        remember.bury(number as usize, single(number, Some(usual())));
    }
    assert_eq!(remember.buried(), CLOSED_TABS);
    let mut raised = Vec::new();
    while let Some((index, _)) = remember.raise() {
        raised.push(index);
    }
    let last = CLOSED_TABS + 3;
    assert_eq!(raised, (4..=last).rev().collect::<Vec<_>>());
}

#[test]
fn a_pane_is_held_back_until_it_is_let_go_of_and_not_after_it_is_forgotten() {
    let mut remember = Remember::default();
    assert!(!remember.is_holding());
    remember.hold(pane(4), usual());
    remember.hold(pane(5), Start::of(Some(named("x", None))));
    assert!(remember.is_holding());
    assert_eq!(remember.held(pane(4)), Some(&usual()));
    assert_eq!(remember.held(pane(6)), None);

    assert_eq!(remember.release(pane(4)), Some(usual()));
    assert_eq!(remember.release(pane(4)), None);
    remember.forget(pane(5));
    assert!(!remember.is_holding());
    assert_eq!(remember.release(pane(5)), None);
}

#[test]
fn nothing_is_due_until_something_has_changed_and_then_not_before_the_delay() {
    let mut remember = Remember::default();
    remember.set_writing(true);
    assert_eq!(remember.due(), None);
    assert!(!remember.is_due(at(1000)));

    remember.touch(at(10));
    assert_eq!(remember.due(), Some(at(10) + DELAY));
    assert!(!remember.is_due(at(10)));
    assert!(remember.is_due(at(10) + DELAY));
}

#[test]
fn later_changes_do_not_put_the_write_off() {
    let mut remember = Remember::default();
    remember.set_writing(true);
    remember.touch(at(10));
    remember.touch(at(11));
    remember.touch(at(12));
    assert_eq!(remember.due(), Some(at(10) + DELAY));
}

#[test]
fn nothing_is_due_where_the_tabs_are_not_written() {
    let mut remember = Remember::default();
    assert!(!remember.is_writing());
    remember.touch(at(10));
    remember.saw_directory(pane(0), Some("file:///C:/x"), at(10));
    assert_eq!(remember.due(), None);

    remember.set_writing(true);
    remember.touch(at(10));
    assert!(remember.due().is_some());
    remember.set_writing(false);
    assert_eq!(remember.due(), None);
}

#[test]
fn what_is_written_is_written_only_if_it_is_not_what_was_written() {
    let mut remember = Remember::default();
    remember.set_writing(true);
    let one = saved(&[single(0, Some(usual()))], 0, None);
    let other = saved(&[three()], 0, None);

    remember.touch(at(1));
    assert!(remember.settle(&one), "nothing was written before");
    // The wait is over whether it was written or not.
    assert_eq!(remember.due(), None);
    remember.wrote(one.clone());

    remember.touch(at(5));
    assert!(!remember.settle(&one));
    remember.touch(at(9));
    assert!(remember.settle(&other));
    // A write that did not succeed is not what was written.
    assert!(remember.settle(&other));
    remember.wrote(other.clone());
    assert!(!remember.settle(&other));
    assert!(remember.settle(&one));
}

#[test]
fn a_shell_that_says_another_directory_is_a_change_and_one_that_says_the_same_is_not() {
    let mut remember = Remember::default();
    remember.set_writing(true);
    remember.saw_directory(pane(0), None, at(1));
    assert_eq!(remember.due(), None, "it never said");

    remember.saw_directory(pane(0), Some("file:///C:/a"), at(2));
    assert_eq!(remember.due(), Some(at(2) + DELAY));
    remember.settle(&state::Saved::default());

    remember.saw_directory(pane(0), Some("file:///C:/a"), at(3));
    assert_eq!(remember.due(), None, "the same again");
    // Another pane has its own.
    remember.saw_directory(pane(1), Some("file:///C:/a"), at(4));
    assert_eq!(remember.due(), Some(at(4) + DELAY));
    remember.settle(&state::Saved::default());

    remember.saw_directory(pane(0), Some("file:///C:/b"), at(5));
    assert_eq!(remember.due(), Some(at(5) + DELAY));
    remember.settle(&state::Saved::default());
    // A directory that it forgot, as a full reset does.
    remember.saw_directory(pane(0), None, at(6));
    assert_eq!(remember.due(), Some(at(6) + DELAY));
    remember.settle(&state::Saved::default());

    // A pane that is gone is not remembered by its number.
    remember.forget(pane(1));
    remember.saw_directory(pane(1), Some("file:///C:/a"), at(7));
    assert!(remember.due().is_some());
}

// The windows that there are.

#[test]
fn a_window_that_came_or_went_makes_the_file_due_a_moment_later_and_once() {
    let mut roster = Roster::default();
    assert_eq!(roster.due(), None);
    assert!(!roster.is_changed());

    roster.touch(at(10));
    assert_eq!(roster.due(), Some(at(10) + DELAY));
    assert!(roster.is_changed());
    // A second one does not put it off.
    roster.touch(at(11));
    assert_eq!(roster.due(), Some(at(10) + DELAY));
    assert!(!roster.is_due(at(10)));
    assert!(roster.is_due(at(10) + DELAY));

    roster.settle();
    assert_eq!(roster.due(), None);
    assert!(!roster.is_due(at(100)));
    roster.touch(at(20));
    assert_eq!(roster.due(), Some(at(20) + DELAY));
}
