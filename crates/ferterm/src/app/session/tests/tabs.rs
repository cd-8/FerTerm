//! Tests of what a session does for the commands about the row of tabs:
//! naming a tab and colouring it, moving it, going to one, closing some,
//! the menu of a tab, and what the strip is told of each tab.

use super::super::super::pane::tests::rows;
use super::modal::{nothing_is_up, patches};
use super::*;
use crate::profiles::Profile;
use crate::render::Rgb;

/// What a tab is drawn as, as (title, colour, has had activity, progress).
type Look = (String, Option<Rgb>, bool, Option<Progress>);

/// What the strip is told of each tab, with the numbers on.
fn looks(session: &mut Session) -> Vec<Look> {
    let look = |look: TabLook<'_>| {
        (
            look.title.to_owned(),
            look.color,
            look.activity,
            look.progress,
        )
    };
    session.tab_looks(true).map(look).collect()
}

/// The colours of the tabs, from the first.
fn colors(session: &mut Session) -> Vec<Option<Rgb>> {
    looks(session).into_iter().map(|look| look.1).collect()
}

/// A session in `SMALL` with a tab for each of `names`, named so, in insert
/// mode in the last of them. The panes are numbered as the tabs are.
fn named_tabs(names: &[&str]) -> (Session, Shells) {
    named_tabs_in(SMALL, names)
}

/// As `named_tabs`, in a window with `grid` cells for its panes.
fn named_tabs_in(grid: Size, names: &[&str]) -> (Session, Shells) {
    let (mut session, shells) = session_in(grid);
    for _ in 1..names.len() {
        session.execute(Command::NewTab);
    }
    for (index, name) in names.iter().enumerate() {
        assert!(session.tabs.rename_tab(index, name));
    }
    session.titles_stale = true;
    (session, shells)
}

/// The line that is asked for a name, if one is up.
fn prompt(session: &mut Session) -> Option<String> {
    session.overlay().prompt.clone()
}

/// The names of the commands that a list of the tab's things shows, from
/// its first row, and what is typed in it, which is its first row.
fn listed(session: &mut Session) -> (String, Vec<String>) {
    let mut rows = patches(session).into_iter();
    let typed = rows.next().expect("no list is up");
    let name = |row: String| {
        let name = row.trim_start();
        let end = name.find("  ").unwrap_or(name.len());
        name[..end].to_owned()
    };
    (typed, rows.map(name).collect())
}

const RED: Rgb = Rgb(0xd9, 0x53, 0x4f);
const BLUE: Rgb = Rgb(0x02, 0x75, 0xd8);

// Renaming.

#[test]
fn a_tab_is_renamed_in_a_line_that_starts_with_the_name_it_has() {
    let (mut session, _shells) = named_tabs(&["a", "b", "c"]);
    session.select_tab(1);
    assert_eq!(prompt(&mut session), None);
    session.execute(Command::RenameTab);
    assert_eq!(prompt(&mut session).as_deref(), Some("rename tab: b"));
    assert!(session.takes_text());

    // The name is changed as a line of text is: by typing at its end, and
    // by taking it back.
    press(&mut session, "backspace n e w");
    session.type_text(" one");
    assert_eq!(prompt(&mut session).as_deref(), Some("rename tab: new one"));
    press(&mut session, "enter");
    assert_eq!(prompt(&mut session), None);
    assert_eq!(tabs(&mut session), named(["a", "new one", "c"], 1));
    // Typing is the shell's again.
    assert!(session.takes_text());
    assert_eq!(session.mode(), Mode::Insert);
    close(session);
}

#[test]
fn a_tab_that_is_not_named_starts_the_line_with_the_title_of_its_shell() {
    let (mut session, _shells) = session_in(SMALL);
    print(&mut session, "\x1b]0;build\x07");
    session.execute(Command::RenameTab);
    assert_eq!(prompt(&mut session).as_deref(), Some("rename tab: build"));
    press(&mut session, "ctrl+u t e s t enter");
    assert_eq!(tabs(&mut session), named(["test"], 0));
    close(session);
}

#[test]
fn an_empty_name_gives_the_tab_the_title_of_its_shell_again() {
    let (mut session, _shells) = named_tabs(&["a", "b"]);
    session.execute(Command::RenameTab);
    press(&mut session, "ctrl+u enter");
    assert_eq!(tabs(&mut session), named(["a", "FerTerm"], 1));
    // A name of blanks is none as well.
    session.execute(Command::RenameTab);
    press(&mut session, "ctrl+u space space enter");
    assert_eq!(tabs(&mut session), named(["a", "FerTerm"], 1));
    // And it follows the shell from there.
    print(&mut session, "\x1b]0;later\x07");
    assert_eq!(tabs(&mut session), named(["a", "later"], 1));
    close(session);
}

#[test]
fn a_name_left_as_it_was_offered_does_not_make_the_title_stay() {
    let (mut session, _shells) = session_in(SMALL);
    session.execute(Command::RenameTab);
    press(&mut session, "enter");
    print(&mut session, "\x1b]0;moved on\x07");
    assert_eq!(tabs(&mut session), named(["moved on"], 0));

    // A name that is typed is kept, whatever the shell calls itself.
    session.execute(Command::RenameTab);
    press(&mut session, "ctrl+u k e p t enter");
    print(&mut session, "\x1b]0;and on\x07");
    assert_eq!(tabs(&mut session), named(["kept"], 0));
    close(session);
}

#[test]
fn escape_leaves_the_name_as_it_was() {
    let (mut session, _shells) = named_tabs(&["a", "b"]);
    session.execute(Command::RenameTab);
    press(&mut session, "x y z");
    assert_eq!(prompt(&mut session).as_deref(), Some("rename tab: bxyz"));
    press(&mut session, "esc");
    assert_eq!(prompt(&mut session), None);
    assert_eq!(tabs(&mut session), named(["a", "b"], 1));
    close(session);
}

#[test]
fn no_binding_is_looked_up_while_a_name_is_typed() {
    let (mut session, _shells) = named_tabs(&["a", "b"]);
    session.execute(Command::RenameTab);
    // The chords of tabs and the keys of normal mode are no commands now.
    press(&mut session, "ctrl+t ctrl+w alt+1 g r ctrl+shift+space");
    assert_eq!(tabs(&mut session), named(["a", "b"], 1));
    assert_eq!(session.mode(), Mode::Insert);
    assert_eq!(prompt(&mut session).as_deref(), Some("rename tab: bgr"));
    press(&mut session, "enter");
    assert_eq!(tabs(&mut session), named(["a", "bgr"], 1));
    close(session);
}

#[test]
fn the_keys_of_normal_mode_rename_the_tab_from_there() {
    let (mut session, _shells) = named_tabs(&["a", "b"]);
    // In insert mode the keys go to the shell, and no line is asked for.
    press(&mut session, "g r");
    assert_eq!(prompt(&mut session), None);

    press(&mut session, "ctrl+shift+space g r");
    assert_eq!(prompt(&mut session).as_deref(), Some("rename tab: b"));
    press(&mut session, "ctrl+u n e w enter");
    assert_eq!(session.mode(), Mode::Normal);
    assert_eq!(tabs(&mut session), named(["a", "new [NORMAL]"], 1));
    close(session);
}

#[test]
fn a_line_that_is_up_goes_when_another_command_is_run() {
    let (mut session, _shells) = named_tabs(&["a", "b"]);
    session.execute(Command::RenameTab);
    session.execute(Command::PreviousTab);
    assert_eq!(prompt(&mut session), None);
    assert_eq!(tabs(&mut session), named(["a", "b"], 0));
    close(session);
}

// Colours.

#[test]
fn the_colours_are_listed_with_none_first_and_one_is_chosen_for_the_tab() {
    let (mut session, _shells) = named_tabs_in(GRID, &["a", "b"]);
    session.execute(Command::SetTabColor);
    let (typed, names) = listed(&mut session);
    assert_eq!(typed, "colour:");
    assert_eq!(
        names,
        [
            "No colour",
            "Blue",
            "Green",
            "Orange",
            "Purple",
            "Red",
            "Yellow"
        ]
    );
    // What is typed finds one, and Enter gives it to the tab on show.
    session.type_text("red");
    press(&mut session, "enter");
    assert_eq!(colors(&mut session), [None, Some(RED)]);
    assert!(nothing_is_up(&mut session));

    // Another tab has it by the same, and not the one that was.
    session.execute(Command::PreviousTab);
    session.execute(Command::SetTabColor);
    session.type_text("blue");
    press(&mut session, "enter");
    assert_eq!(colors(&mut session), [Some(BLUE), Some(RED)]);
    close(session);
}

#[test]
fn the_first_of_the_colours_takes_the_colour_away_and_escape_leaves_it() {
    let (mut session, _shells) = named_tabs(&["a", "b"]);
    session.tabs.set_tab_color(1, Some(RED));
    session.execute(Command::SetTabColor);
    press(&mut session, "esc");
    assert!(nothing_is_up(&mut session));
    assert_eq!(colors(&mut session), [None, Some(RED)]);

    session.execute(Command::SetTabColor);
    press(&mut session, "enter");
    assert_eq!(colors(&mut session), [None, None]);
    close(session);
}

// The menu.

#[test]
fn the_menu_of_a_tab_lists_what_can_be_done_to_it_and_a_choice_has_it_done() {
    let (mut session, _shells) = named_tabs_in(GRID, &["a", "b", "c"]);
    session.execute(Command::TabMenu);
    let (typed, names) = listed(&mut session);
    assert_eq!(typed, "tab:");
    // The list shows ten rows at a time.
    assert_eq!(
        names,
        [
            "Rename tab",
            "Colour\u{2026}",
            "Move left",
            "Move right",
            "Pin or unpin tab",
            "Duplicate tab",
            "Move to new window",
            "Copy current path",
            "[ ] Notify on activity",
            "[ ] Notify when done",
        ]
    );
    press(&mut session, "end");
    let (_, names) = listed(&mut session);
    assert_eq!(
        names[names.len() - 2..],
        ["Close tabs to the right", "Close tabs to the left"]
    );
    press(&mut session, "home");

    session.type_text("move left");
    assert_eq!(listed(&mut session).1[0], "Move left");
    press(&mut session, "enter");
    assert!(nothing_is_up(&mut session));
    assert_eq!(tabs(&mut session), named(["a", "c", "b"], 1));

    // A choice that asks for more puts that up in the place of the menu.
    session.execute(Command::TabMenu);
    session.type_text("rename tab");
    press(&mut session, "enter");
    assert_eq!(prompt(&mut session).as_deref(), Some("rename tab: c"));
    press(&mut session, "esc");

    session.execute(Command::TabMenu);
    session.type_text("colour");
    press(&mut session, "enter");
    assert_eq!(listed(&mut session).0, "colour:");
    close(session);
}

#[test]
fn the_menu_shows_the_keys_the_commands_have_in_the_mode_it_was_opened_from() {
    let (mut session, _shells) = named_tabs_in(GRID, &["a", "b"]);
    session.execute(Command::TabMenu);
    let rows = patches(&mut session);
    assert!(
        rows[1].contains("Rename tab") && !rows[1].contains("g r"),
        "{rows:?}"
    );
    assert!(rows[3].contains("ctrl+shift+pageup"), "{rows:?}");

    session.execute(TO_NORMAL);
    session.execute(Command::TabMenu);
    let rows = patches(&mut session);
    assert!(rows[1].contains("g r"), "{rows:?}");
    close(session);
}

#[test]
fn a_right_click_shows_the_tab_and_opens_its_menu_for_it() {
    let (mut session, _shells) = named_tabs_in(GRID, &["a", "b", "c", "d"]);
    // What the window does: shows the tab, and then runs the command.
    session.select_tab(1);
    session.execute(Command::TabMenu);
    session.type_text("to the right");
    assert_eq!(listed(&mut session).1[0], "Close tabs to the right");
    press(&mut session, "enter");
    assert_eq!(tabs(&mut session), named(["a", "b"], 1));

    // A tab with none on its left has nothing closed by that.
    session.select_tab(0);
    session.execute(Command::TabMenu);
    session.type_text("to the left");
    assert_eq!(listed(&mut session).1[0], "Close tabs to the left");
    press(&mut session, "enter");
    assert_eq!(tabs(&mut session), named(["a", "b"], 0));

    session.select_tab(1);
    session.execute(Command::TabMenu);
    session.type_text("to the left");
    press(&mut session, "enter");
    assert_eq!(tabs(&mut session), named(["b"], 0));
    close(session);
}

#[test]
fn a_tab_is_duplicated_from_its_menu() {
    let (mut session, _shells) = named_tabs_in(GRID, &["a", "b"]);
    session.select_tab(0);
    session.execute(Command::TabMenu);
    session.type_text("duplicate");
    assert_eq!(listed(&mut session).1[0], "Duplicate tab");
    press(&mut session, "enter");
    // A tab of the usual shell follows the one it was made from, as no
    // profile started the pane of that one, and it is the one shown.
    assert!(nothing_is_up(&mut session));
    assert_eq!(tabs(&mut session).0.len(), 3);
    assert_eq!(session.active_tab(), 1);
    close(session);
}

#[test]
fn a_tab_opened_with_a_profile_that_has_a_colour_has_it() {
    let (mut session, _shells) = named_tabs(&["a"]);
    let plain = Profile::program("cmd.exe", Vec::new());
    let coloured = Profile {
        tab_color: Some([0xe9, 0x54, 0x20]),
        ..plain.clone()
    };
    session.launch(&plain);
    session.launch(&coloured);
    let orange = Some(Rgb(0xe9, 0x54, 0x20));
    assert_eq!(colors(&mut session), [None, None, orange]);
    assert_eq!(session.active_tab(), 2);

    // A tab that could not be opened gives its colour to none, and the
    // one on show keeps what it had.
    let missing = Profile {
        tab_color: Some([1, 2, 3]),
        ..Profile::program("ferterm-no-such-program.exe", Vec::new())
    };
    session.launch(&missing);
    assert_eq!(colors(&mut session), [None, None, orange]);
    close(session);
}

#[test]
fn escape_takes_the_menu_down_and_changes_nothing() {
    let (mut session, _shells) = named_tabs(&["a", "b"]);
    session.execute(Command::TabMenu);
    press(&mut session, "esc");
    assert!(nothing_is_up(&mut session));
    assert_eq!(tabs(&mut session), named(["a", "b"], 1));
    close(session);
}

// Moving.

#[test]
fn a_tab_moves_one_place_at_a_time_and_stops_at_the_ends() {
    let (mut session, _shells) = named_tabs(&["a", "b", "c"]);
    session.select_tab(1);
    session.execute(Command::MoveTabLeft);
    assert_eq!(tabs(&mut session), named(["b", "a", "c"], 0));
    // The one on show stays the one on show, and the first has no more to
    // go.
    session.execute(Command::MoveTabLeft);
    assert_eq!(tabs(&mut session), named(["b", "a", "c"], 0));
    assert_eq!(session.title(), "b");

    session.execute(Command::MoveTabRight);
    session.execute(Command::MoveTabRight);
    assert_eq!(tabs(&mut session), named(["a", "c", "b"], 2));
    session.execute(Command::MoveTabRight);
    assert_eq!(tabs(&mut session), named(["a", "c", "b"], 2));
    // Its shell goes with it.
    assert_eq!(focused(&mut session), Some(1));
    close(session);
}

#[test]
fn the_chords_that_move_a_tab_do_so_in_every_mode() {
    let (mut session, _shells) = named_tabs(&["a", "b", "c"]);
    // The titles, without the mode that the one on show has in its.
    let order = |session: &mut Session| -> String {
        let titles = session.tab_titles().to_vec();
        titles.iter().map(|title| &title[..1]).collect()
    };
    for mode in [
        Command::EnterMode(Mode::Insert),
        TO_NORMAL,
        Command::EnterMode(Mode::Visual),
    ] {
        session.execute(mode);
        press(&mut session, "ctrl+shift+pageup");
        assert_eq!(order(&mut session), "acb", "{mode:?}");
        assert_eq!(session.active_tab(), 1, "{mode:?}");
        press(&mut session, "ctrl+shift+pagedown");
        assert_eq!(order(&mut session), "abc", "{mode:?}");
        assert_eq!(session.active_tab(), 2, "{mode:?}");
    }
    close(session);
}

#[test]
fn a_tab_that_is_dragged_goes_to_the_place_and_keeps_the_one_on_show_on_show() {
    let (mut session, _shells) = named_tabs(&["a", "b", "c", "d"]);
    session.select_tab(1);
    session.move_tab(0, 2);
    assert_eq!(tabs(&mut session), named(["b", "c", "a", "d"], 0));
    session.move_tab(3, 0);
    assert_eq!(tabs(&mut session), named(["d", "b", "c", "a"], 1));
    // A place with no tab, and the place the tab has, move nothing.
    session.move_tab(1, 1);
    session.move_tab(1, 9);
    session.move_tab(9, 1);
    assert_eq!(tabs(&mut session), named(["d", "b", "c", "a"], 1));
    close(session);
}

// Going to a tab.

#[test]
fn the_tab_at_a_place_is_shown_and_a_place_with_no_tab_does_nothing() {
    let (mut session, _shells) = named_tabs(&["a", "b", "c"]);
    for (place, active) in [(1, 0), (3, 2), (2, 1), (4, 1), (10, 1)] {
        session.execute(Command::GoToTab(place));
        assert_eq!(session.active_tab(), active, "place {place}");
    }
    assert_eq!(focused(&mut session), Some(1));
    close(session);
}

#[test]
fn the_keys_for_the_places_show_the_tabs_in_every_mode_up_to_the_tenth() {
    let (mut session, _shells) = named_tabs(&["a", "b", "c", "d", "e", "f", "g", "h", "i", "j"]);
    for mode in [
        Command::EnterMode(Mode::Insert),
        TO_NORMAL,
        Command::EnterMode(Mode::Visual),
    ] {
        session.execute(mode);
        for (keys, active) in [
            ("alt+1", 0),
            ("alt+5", 4),
            ("alt+9", 8),
            ("alt+0", 9),
            ("alt+2", 1),
        ] {
            press(&mut session, keys);
            assert_eq!(session.active_tab(), active, "{keys} in {mode:?}");
        }
    }
    close(session);
}

#[test]
fn the_command_toggles_between_the_tab_on_show_and_the_one_before() {
    let (mut session, _shells) = named_tabs(&["a", "b", "c"]);
    // The tab before the last was shown just before it was opened.
    session.execute(Command::ToggleLastTab);
    assert_eq!(session.active_tab(), 1);
    session.execute(Command::ToggleLastTab);
    assert_eq!(session.active_tab(), 2);
    session.select_tab(0);
    session.execute(Command::ToggleLastTab);
    assert_eq!(session.active_tab(), 2);
    session.execute(Command::ToggleLastTab);
    assert_eq!(session.active_tab(), 0);
    session.execute(Command::NextTab);
    session.execute(Command::ToggleLastTab);
    assert_eq!(session.active_tab(), 0);
    // The one that was shown is closed, and so is not gone back to.
    session.select_tab(2);
    session.close_tab_at(0);
    assert_eq!(tabs(&mut session), named(["b", "c"], 1));
    session.execute(Command::ToggleLastTab);
    assert_eq!(tabs(&mut session), named(["b", "c"], 1));
    close(session);
}

// Closing.

#[test]
fn the_other_tabs_close_with_every_pane_in_them() {
    let (mut session, _shells) = named_tabs(&["a", "b", "c", "d"]);
    session.select_tab(1);
    session.execute(Command::Split(Right));
    assert!(is_open(&session, 4));
    session.select_tab(2);
    session.execute(Command::CloseOtherTabs);
    assert_eq!(tabs(&mut session), named(["c"], 0));
    assert_eq!(focused(&mut session), Some(2));
    for number in [0, 1, 3, 4] {
        assert!(!is_open(&session, number), "pane {number}");
    }
    assert!(is_open(&session, 2));
    // With one tab, the others are none.
    session.execute(Command::CloseOtherTabs);
    assert_eq!(tabs(&mut session), named(["c"], 0));
    close(session);
}

#[test]
fn the_tabs_on_a_side_close_and_the_one_on_show_stays_on_show() {
    let (mut session, _shells) = named_tabs(&["a", "b", "c", "d"]);
    session.select_tab(1);
    session.execute(Command::CloseTabsToTheRight);
    assert_eq!(tabs(&mut session), named(["a", "b"], 1));
    assert!(!is_open(&session, 2) && !is_open(&session, 3));
    // There is nothing to the right of the last one.
    session.execute(Command::CloseTabsToTheRight);
    assert_eq!(tabs(&mut session), named(["a", "b"], 1));

    session.execute(Command::NewTab);
    session.select_tab(1);
    session.execute(Command::CloseTabsToTheLeft);
    assert_eq!(tabs(&mut session).0.len(), 2);
    assert_eq!(session.active_tab(), 0);
    assert_eq!(session.title(), "b");
    assert!(!is_open(&session, 0));
    session.execute(Command::CloseTabsToTheLeft);
    assert_eq!(session.active_tab(), 0);
    close(session);
}

#[test]
fn the_tab_at_a_place_is_closed_whether_or_not_it_is_shown() {
    let (mut session, _shells) = named_tabs(&["a", "b", "c"]);
    session.close_tab_at(0);
    assert_eq!(tabs(&mut session), named(["b", "c"], 1));
    assert!(!is_open(&session, 0));
    // The one on show goes, and the next takes its place.
    session.close_tab_at(1);
    assert_eq!(tabs(&mut session), named(["b"], 0));
    session.close_tab_at(5);
    assert_eq!(tabs(&mut session), named(["b"], 0));
    assert!(!session.is_over());
    close(session);
}

// What the strip is told.

#[test]
fn the_strip_is_told_the_title_the_colour_and_the_progress_of_each_tab() {
    let (mut session, _shells) = named_tabs(&["a", "b", "c"]);
    session.tabs.set_tab_color(0, Some(BLUE));
    pane_of(&mut session, 1)
        .terminal_mut()
        .advance(b"\x1b]9;4;1;42\x07");
    pane_of(&mut session, 2)
        .terminal_mut()
        .advance(b"\x1b]9;4;3\x07");
    session.titles_stale = true;
    assert_eq!(
        looks(&mut session),
        [
            ("a".to_owned(), Some(BLUE), false, None),
            ("b".to_owned(), None, false, Some(Progress::Percent(42))),
            ("c".to_owned(), None, false, Some(Progress::Indeterminate)),
        ]
    );
    // The number is for the strip to show or not.
    assert!(session.tab_looks(true).all(|look| look.number));
    assert!(session.tab_looks(false).all(|look| !look.number));
    // The progress of a tab is that of its focused pane: the one the
    // keyboard was in when the tab was left.
    session.select_tab(1);
    session.execute(Command::Split(Right));
    assert_eq!(looks(&mut session)[1].3, None);
    close(session);
}

#[test]
fn the_title_of_the_active_tab_has_the_mode_in_it_and_a_name_is_the_name() {
    let (mut session, _shells) = named_tabs(&["a", "b"]);
    press(&mut session, "ctrl+shift+space");
    let titles: Vec<String> = looks(&mut session).into_iter().map(|look| look.0).collect();
    assert_eq!(titles, ["a", "b [NORMAL]"]);
    close(session);
}

/// Applies output until the last row of pane `number` that has anything on
/// it is a prompt, which is where a shell is when it has nothing more to
/// print.
fn wait_for_prompt(session: &mut Session, shells: &Shells, number: u32) {
    pump_until(session, shells, "a prompt", |session| {
        let rows = rows(pane_of(session, number));
        let last = rows.iter().rev().find(|row| !row.trim().is_empty());
        last.is_some_and(|row| row.trim_end().ends_with('>'))
    });
}

/// Has pane `number` print `line`, and applies output until it has.
fn print_in(session: &mut Session, shells: &Shells, number: u32, line: &str) {
    pane_of(session, number).send_text(&format!("echo {line}\r"));
    pump_until(session, shells, line, |session| {
        rows(pane_of(session, number)).iter().any(|row| row == line)
    });
    wait_for_prompt(session, shells, number);
}

fn activity(session: &mut Session) -> Vec<bool> {
    looks(session).into_iter().map(|look| look.2).collect()
}

#[test]
fn a_tab_that_is_not_shown_has_activity_when_a_pane_in_it_prints_until_it_is_shown() {
    let (mut session, shells) = session_in(SMALL);
    wait_for_prompt(&mut session, &shells, 0);
    session.execute(Command::NewTab);
    wait_for_prompt(&mut session, &shells, 1);
    // Whatever the shells printed on starting, the tabs are shown once.
    session.select_tab(0);
    session.select_tab(1);
    assert_eq!(activity(&mut session), [false, false]);

    print_in(&mut session, &shells, 0, "marked-1");
    assert_eq!(activity(&mut session), [true, false]);
    assert_eq!(session.active_tab(), 1);

    // What the shown tab prints is not activity.
    print_in(&mut session, &shells, 1, "marked-2");
    assert_eq!(activity(&mut session), [true, false]);

    // Showing the tab is what takes the mark away, and it stays away
    // while the tab is shown.
    session.select_tab(0);
    assert_eq!(activity(&mut session), [false, false]);
    print_in(&mut session, &shells, 0, "marked-3");
    assert_eq!(activity(&mut session), [false, false]);
    close(session);
}
