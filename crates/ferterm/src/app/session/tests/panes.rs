//! Tests of what a session does with the panes of a tab beyond splitting
//! and closing them: zoom, the lines between them, reading them in turn and
//! typing in all of them at once, from the keys that ask for each.

use super::super::super::pane::tests::{FOUR, HEADER};
use super::recording::recording_session_in;
use super::*;

/// What a window is told of each pane on show, as (number, has the
/// keyboard, takes what is typed along with the focused one, is zoomed).
fn marks(session: &mut Session, active: bool) -> Vec<(u32, bool, bool, bool)> {
    let (panes, _) = session.scene(active);
    let mark =
        |(view, _): (PaneView<'_>, _)| (view.id.0, view.focused, view.broadcast, view.zoomed);
    panes.map(mark).collect()
}

/// Presses the keys of `keys`, none at all if it is empty.
fn press_all(session: &mut Session, keys: &str) {
    if !keys.is_empty() {
        press(session, keys);
    }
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

/// The size of the terminal of pane `number`.
fn size_of(session: &mut Session, number: u32) -> Size {
    pane_of(session, number).terminal().size()
}

/// The picture of `three_panes` with the line between the column of pane 0
/// and the two others after `first` columns, and `upper` rows for pane 1.
fn picture(first: usize, upper: usize) -> Vec<String> {
    let (left, rest) = ("0".repeat(first), 20 - first);
    let row = |mark: &str| format!("{left}|{}", mark.repeat(rest));
    let mut picture = vec![row("1"); upper];
    // A line of one cell is told from the way it runs by nothing here.
    picture.push(row(if rest == 1 { "|" } else { "-" }));
    picture.extend(vec![row("2"); 6 - upper]);
    picture
}

/// The picture of `three_panes` with the line between the column of pane 0
/// and the two others after `first` columns.
fn columns(first: usize) -> Vec<String> {
    picture(first, 3)
}

/// The picture of `three_panes` with `upper` rows for pane 1.
fn rows_of_upper(upper: usize) -> Vec<String> {
    picture(10, upper)
}

// Zoom.

#[test]
fn a_zoomed_pane_takes_every_cell_and_the_others_keep_their_size_and_their_shells() {
    let (mut session, shells) = three_shells();
    assert_eq!(
        marks(&mut session, true),
        [
            (0, false, false, false),
            (1, false, false, false),
            (2, true, false, false)
        ]
    );
    let (left, upper, lower) = (Size::new(40, 24), Size::new(39, 12), Size::new(39, 11));
    assert_eq!(size_of(&mut session, 0), left);
    assert_eq!(size_of(&mut session, 2), lower);

    press(&mut session, "ctrl+shift+enter");
    assert_eq!(marks(&mut session, true), [(2, true, false, true)]);
    assert_eq!(session.scene(true).1, []);
    assert_eq!(size_of(&mut session, 2), GRID);
    // The panes out of sight are as they were, and are still shells.
    assert_eq!(size_of(&mut session, 0), left);
    assert_eq!(size_of(&mut session, 1), upper);
    pane_of(&mut session, 0).send_text("echo hidden-1\r");
    wait_in(&mut session, &shells, 0, "hidden-1");

    // And the keyboard is still in the one that has the cells.
    assert_eq!(
        (focused(&mut session), session.mode()),
        (Some(2), Mode::Insert)
    );
    type_line(&mut session, "echo zoomed-2");
    wait_for_line(&mut session, &shells, "zoomed-2");

    press(&mut session, "ctrl+shift+enter");
    assert_eq!(marks(&mut session, true).len(), 3);
    assert_eq!(size_of(&mut session, 2), lower);
    assert!(text_of(&mut session, 0).contains("hidden-1"));
    assert!(text_of(&mut session, 2).contains("zoomed-2"));
    close(session);
}

#[test]
fn the_zoom_is_asked_for_from_every_mode_and_leaves_the_mode_alone() {
    for keys in ["", "ctrl+shift+space", "ctrl+shift+space v"] {
        let (mut session, _shells) = three_panes();
        press_all(&mut session, keys);
        let mode = session.mode();
        session.execute(Command::TogglePaneZoom);
        assert_eq!(drawn(&mut session), ["222222222222222222222"; 7], "{keys}");
        assert_eq!(session.mode(), mode, "{keys}");
        session.execute(Command::TogglePaneZoom);
        assert_eq!(drawn(&mut session), rows_of_upper(3), "{keys}");
        assert_eq!(session.mode(), mode, "{keys}");
        close(session);
    }
}

#[test]
fn a_pane_alone_has_nothing_to_zoom() {
    let (mut session, _shells) = session_in(SMALL);
    session.execute(Command::TogglePaneZoom);
    assert_eq!(drawn(&mut session), ["000000000000000000000"; 7]);
    assert_eq!(marks(&mut session, true), [(0, true, false, false)]);
    close(session);
}

#[test]
fn the_zoom_ends_when_the_keyboard_goes_to_another_pane_by_any_way() {
    let ends = [
        // By direction, also where there is no pane to go to.
        ("alt+h", Some(0)),
        ("alt+l", Some(2)),
        ("alt+left", Some(0)),
        ("alt+right", Some(2)),
        // In turn.
        ("alt+]", Some(0)),
        ("alt+[", Some(1)),
    ];
    for (keys, focus) in ends {
        let (mut session, _shells) = three_panes();
        press(&mut session, "ctrl+shift+enter");
        press(&mut session, keys);
        assert_eq!(drawn(&mut session), rows_of_upper(3), "{keys}");
        assert_eq!(focused(&mut session), focus, "{keys}");
        assert!(
            marks(&mut session, true).iter().all(|mark| !mark.3),
            "{keys}"
        );
        close(session);
    }

    // By a click, on a pane that is not shown as well as on the one that is.
    let (mut session, _shells) = three_panes();
    press(&mut session, "ctrl+shift+enter");
    session.focus_pane(PaneId(2));
    assert_eq!(
        marks(&mut session, true).len(),
        1,
        "the same pane is no change"
    );
    session.focus_pane(PaneId(1));
    assert_eq!(drawn(&mut session), rows_of_upper(3));
    assert_eq!(focused(&mut session), Some(1));
    close(session);
}

#[test]
fn the_zoom_ends_when_a_pane_is_split_off_the_zoomed_one_or_any_pane_closes() {
    let (mut session, _shells) = three_panes();
    press(&mut session, "ctrl+shift+enter ctrl+shift+l");
    let split = ["0000000000|1111111111"; 3]
        .into_iter()
        .chain(["0000000000|----------"])
        .chain(["0000000000|22222|3333"; 3]);
    assert_eq!(drawn(&mut session), split.collect::<Vec<_>>());
    assert_eq!(focused(&mut session), Some(3));
    assert!(marks(&mut session, true).iter().all(|mark| !mark.3));
    close(session);

    // The zoomed pane itself, whose neighbour has the keyboard after it.
    let (mut session, _shells) = three_panes();
    press(&mut session, "ctrl+shift+enter ctrl+shift+w");
    assert_eq!(drawn(&mut session), ["0000000000|1111111111"; 7]);
    assert_eq!(focused(&mut session), Some(1));
    close(session);

    // One that was out of sight: its shell exits while the other is zoomed.
    let (mut session, shells) = three_panes();
    press(&mut session, "ctrl+shift+enter");
    pane_of(&mut session, 0).send_text("exit\r");
    let closed = |session: &mut Session| !is_open(session, 0);
    pump_until(&mut session, &shells, "the pane to close", closed);
    let (one, line, two) = ("1".repeat(21), "-".repeat(21), "2".repeat(21));
    let stacked = [&one, &one, &one, &line, &two, &two, &two].map(String::as_str);
    assert_eq!(drawn(&mut session), stacked);
    assert_eq!(focused(&mut session), Some(2));
    close(session);
}

#[test]
fn a_split_that_cannot_be_made_leaves_the_zoom_as_it_was() {
    // Three rows are a pane, a line and a pane: there is no room to divide
    // either of them again.
    let (mut session, _shells) = session_in(Size::new(20, 3));
    session.execute(Command::Split(Down));
    press(&mut session, "ctrl+shift+enter");
    assert_eq!(drawn(&mut session), ["11111111111111111111"; 3]);
    session.execute(Command::Split(Down));
    assert_eq!(drawn(&mut session), ["11111111111111111111"; 3]);
    assert_eq!(marks(&mut session, true), [(1, true, false, true)]);
    assert_eq!(focused(&mut session), Some(1));
    close(session);
}

#[test]
fn a_zoom_is_the_tabs_own_and_stays_while_another_tab_is_shown() {
    let (mut session, _shells) = three_panes();
    press(&mut session, "ctrl+shift+enter ctrl+t");
    assert_eq!(drawn(&mut session), ["333333333333333333333"; 7]);
    assert_eq!(marks(&mut session, true), [(3, true, false, false)]);
    session.execute(Command::PreviousTab);
    assert_eq!(drawn(&mut session), ["222222222222222222222"; 7]);
    assert_eq!(marks(&mut session, true), [(2, true, false, true)]);
    close(session);
}

#[test]
fn a_zoomed_pane_is_marked_only_while_the_window_has_the_keyboard() {
    let (mut session, _shells) = three_panes();
    press(&mut session, "ctrl+shift+enter");
    assert_eq!(marks(&mut session, false), [(2, false, false, false)]);
    assert_eq!(marks(&mut session, true), [(2, true, false, true)]);
    close(session);
}

// Moving the lines.

#[test]
fn the_keys_for_resizing_move_the_line_of_the_pane_in_every_mode() {
    for keys in ["", "ctrl+shift+space", "ctrl+shift+space v"] {
        let (mut session, _shells) = three_panes();
        press_all(&mut session, keys);
        let mode = session.mode();
        // The pane in the lower right corner has the line between it and
        // pane 0 on its left, and moves it four columns each way.
        press(&mut session, "alt+shift+h");
        assert_eq!(drawn(&mut session), columns(6), "{keys}");
        press(&mut session, "alt+shift+l alt+shift+l");
        assert_eq!(drawn(&mut session), columns(14), "{keys}");
        press(&mut session, "alt+shift+h alt+shift+h");
        assert_eq!(drawn(&mut session), columns(6), "{keys}");
        // And the line above it two rows.
        press(&mut session, "alt+shift+k");
        assert_eq!(drawn(&mut session), picture(6, 1), "{keys}");
        assert_eq!(session.mode(), mode, "{keys}");
        assert_eq!(focused(&mut session), Some(2), "{keys}");
        close(session);
    }
}

#[test]
fn resizing_moves_lines_by_cells_across_and_down_and_stops_at_a_cell_per_pane() {
    let (mut session, _shells) = three_panes();
    // Pane 2 is at the bottom, and has no line below it: the line above it
    // goes down when the key says down, and pane 2 shrinks.
    press(&mut session, "alt+shift+k");
    assert_eq!(drawn(&mut session), rows_of_upper(1));
    press(&mut session, "alt+shift+j");
    assert_eq!(drawn(&mut session), rows_of_upper(3));
    press(&mut session, "alt+shift+j alt+shift+j alt+shift+j");
    assert_eq!(drawn(&mut session), rows_of_upper(5));
    press(&mut session, "alt+shift+j");
    assert_eq!(
        drawn(&mut session),
        rows_of_upper(5),
        "a row is left to pane 2"
    );

    // Across, the same to either side.
    let (mut session, _shells) = three_panes();
    for _ in 0..10 {
        press(&mut session, "alt+shift+h");
    }
    assert_eq!(drawn(&mut session), columns(1));
    for _ in 0..10 {
        press(&mut session, "alt+shift+l");
    }
    assert_eq!(drawn(&mut session), columns(19));
    close(session);
}

#[test]
fn the_chords_for_resizing_are_not_typed_at_the_shell() {
    let (mut session, shells) = three_shells();
    let before = size_of(&mut session, 2);
    press(
        &mut session,
        "alt+shift+h alt+shift+l alt+shift+k alt+shift+j",
    );
    assert_eq!(size_of(&mut session, 2), before);
    // A chord that reached a shell would be an escape and a letter, and
    // the letter the start of the line typed there next, which then would
    // not be a command that echoes anything.
    for (keys, line) in [("alt+shift+h", "r-1"), ("alt+shift+l", "r-2")] {
        press(&mut session, keys);
        session.type_text("echo ");
        type_line(&mut session, line);
        wait_for_line(&mut session, &shells, line);
    }
    close(session);
}

#[test]
fn a_line_resized_stays_where_it_is_in_proportion_when_the_window_is_resized() {
    let (mut session, _shells) = session_in(Size::new(41, 7));
    session.execute(Command::Split(Right));
    press(&mut session, "alt+shift+h");
    let widths = |session: &mut Session| -> Vec<u16> {
        session
            .scene(true)
            .0
            .map(|(view, _)| view.area.cols)
            .collect()
    };
    assert_eq!(widths(&mut session), [16, 24]);
    resize(&mut session, Size::new(81, 7));
    assert_eq!(widths(&mut session), [32, 48]);
    resize(&mut session, Size::new(41, 7));
    assert_eq!(widths(&mut session), [16, 24]);
    close(session);
}

#[test]
fn resizing_a_zoomed_pane_brings_back_the_panes_and_moves_the_line_among_them() {
    let (mut session, _shells) = three_panes();
    press(&mut session, "ctrl+shift+enter alt+shift+h");
    assert_eq!(drawn(&mut session), columns(6));
    assert!(marks(&mut session, true).iter().all(|mark| !mark.3));
    close(session);
}

#[test]
fn a_line_dragged_goes_to_the_cell_and_the_terminals_follow() {
    let (mut session, _shells) = three_panes();
    let down = Area::new(10, 0, 1, 7);
    assert_eq!(session.drag_separator(down, (6, 5)), Area::new(6, 0, 1, 7));
    assert_eq!(drawn(&mut session), columns(6));
    // The line goes on from where it is.
    assert_eq!(
        session.drag_separator(Area::new(6, 0, 1, 7), (14, 0)),
        Area::new(14, 0, 1, 7)
    );
    assert_eq!(drawn(&mut session), columns(14));
    // As far as the panes allow.
    let far = session.drag_separator(Area::new(14, 0, 1, 7), (99, 0));
    assert_eq!(far, Area::new(19, 0, 1, 7));
    // Where there is no such line, it stays where it is said to be.
    let nowhere = Area::new(3, 3, 1, 1);
    assert_eq!(session.drag_separator(nowhere, (6, 5)), nowhere);
    assert_eq!(drawn(&mut session), columns(19));

    // A zoom has no lines to drag.
    press(&mut session, "ctrl+shift+enter");
    assert_eq!(session.drag_separator(far, (6, 5)), far);
    assert_eq!(drawn(&mut session), ["222222222222222222222"; 7]);
    close(session);
}

#[test]
fn equal_shares_are_given_by_the_command_in_every_mode() {
    for keys in ["", "ctrl+shift+space"] {
        let (mut session, _shells) = three_panes();
        press_all(&mut session, keys);
        press(&mut session, "alt+shift+h alt+shift+k");
        assert_ne!(drawn(&mut session), rows_of_upper(3), "{keys}");
        let mode = session.mode();
        session.execute(Command::EqualizePanes);
        assert_eq!(drawn(&mut session), rows_of_upper(3), "{keys}");
        assert_eq!(session.mode(), mode, "{keys}");
        close(session);
    }
}

// Reading the panes in turn.

#[test]
fn the_keyboard_goes_to_the_next_pane_in_reading_order_and_round_to_the_first() {
    let (mut session, _shells) = three_panes();
    // 0 on the left, then 1 above 2.
    for pane in [0, 1, 2, 0] {
        press(&mut session, "alt+]");
        assert_eq!(focused(&mut session), Some(pane));
        assert_eq!(session.mode(), Mode::Insert);
    }
    for pane in [2, 1, 0, 2] {
        press(&mut session, "alt+[");
        assert_eq!(focused(&mut session), Some(pane));
    }
    close(session);
}

#[test]
fn the_next_pane_starts_normal_mode_over_there_as_a_move_by_direction_does() {
    let (mut session, _shells) = three_panes();
    press(&mut session, "ctrl+shift+space");
    assert_eq!(cursor(&mut session), Some((1, 0)));
    press(&mut session, "alt+]");
    assert_eq!(focused(&mut session), Some(0));
    assert_eq!(session.mode(), Mode::Normal);
    assert_eq!(cursor(&mut session), Some((3, 0)));
    press(&mut session, "alt+[");
    assert_eq!(focused(&mut session), Some(2));
    assert_eq!(cursor(&mut session), Some((1, 0)));
    close(session);
}

#[test]
fn the_keys_for_the_next_pane_are_not_typed_and_a_pane_alone_has_no_next() {
    let (mut session, shells) = three_shells();
    for (keys, pane, line) in [("alt+]", 0, "turn-0"), ("alt+]", 1, "turn-1")] {
        press(&mut session, keys);
        assert_eq!(focused(&mut session), Some(pane));
        session.type_text("echo ");
        type_line(&mut session, line);
        wait_for_line(&mut session, &shells, line);
    }
    close(session);

    let (mut session, _shells) = session_in(SMALL);
    press(&mut session, "alt+] alt+[");
    assert_eq!(focused(&mut session), Some(0));
    close(session);
}

// Typing in every pane.

/// Three panes in `GRID` with `cmd.exe` in each, the keyboard in pane 2:
/// 0 on the left, 1 above 2.
fn three_shells() -> (Session, Shells) {
    let (mut session, shells) = session();
    session.execute(Command::Split(Right));
    session.execute(Command::Split(Down));
    (session, shells)
}

#[test]
fn a_tab_that_broadcasts_sends_what_is_typed_to_every_shell() {
    let (mut session, shells) = three_shells();
    assert!(!session.is_broadcasting());
    press(&mut session, "ctrl+shift+i");
    assert!(session.is_broadcasting());

    // Key presses.
    type_line(&mut session, "echo keys-1");
    for pane in 0..3 {
        wait_in(&mut session, &shells, pane, "keys-1");
    }
    // Text that is not a key press, as an input method commits it.
    session.type_text("echo ");
    session.type_text("text-2");
    press(&mut session, "enter");
    for pane in 0..3 {
        wait_in(&mut session, &shells, pane, "text-2");
    }
    // And a paste, from the clipboard.
    clipboard::set_text("echo pasted-bc-61").unwrap();
    press(&mut session, "ctrl+shift+v enter");
    for pane in 0..3 {
        wait_in(&mut session, &shells, pane, "pasted-bc-61");
    }

    // With it off again, only the focused pane has what is typed.
    press(&mut session, "ctrl+shift+i");
    assert!(!session.is_broadcasting());
    type_line(&mut session, "echo alone-3");
    wait_in(&mut session, &shells, 2, "alone-3");
    type_line(&mut session, "echo after-4");
    wait_in(&mut session, &shells, 2, "after-4");
    for pane in 0..2 {
        let text = text_of(&mut session, pane);
        assert!(
            !text.contains("alone-3") && !text.contains("after-4"),
            "{text}"
        );
    }
    close(session);
}

#[test]
fn a_paste_from_normal_mode_goes_to_every_shell_too() {
    let (mut session, shells) = three_shells();
    press(&mut session, "ctrl+shift+i");
    clipboard::set_text("echo pasted-bc-62\r").unwrap();
    press(&mut session, "ctrl+shift+space p");
    assert_eq!(session.mode(), Mode::Insert);
    // The carriage return at the end of the paste is left off.
    press(&mut session, "enter");
    for pane in 0..3 {
        wait_in(&mut session, &shells, pane, "pasted-bc-62");
    }
    close(session);
}

#[test]
fn a_key_that_is_bound_is_not_broadcast_and_a_command_acts_on_the_focused_pane_only() {
    let (mut session, shells) = three_shells();
    press(&mut session, "ctrl+shift+i");
    // The chords of the focus pass through every pane without reaching a
    // shell: one that did would be an escape and a letter, and the letter
    // the start of the line typed next, which then would not echo.
    press(
        &mut session,
        "alt+k alt+h alt+l alt+j alt+] alt+[ alt+shift+h alt+shift+l",
    );
    assert_eq!(focused(&mut session), Some(2));
    assert!(
        session.is_broadcasting(),
        "moving the keyboard leaves it on"
    );
    type_line(&mut session, "echo bound-5");
    for pane in 0..3 {
        wait_in(&mut session, &shells, pane, "bound-5");
    }

    // A split starts one shell, and a pane closed is one pane.
    press(&mut session, "ctrl+shift+l");
    assert!(is_open(&session, 3) && !is_open(&session, 4));
    assert_eq!(focused(&mut session), Some(3));
    press(&mut session, "ctrl+shift+w");
    for pane in 0..3 {
        assert!(is_open(&session, pane), "pane {pane}");
    }
    assert!(!is_open(&session, 3));
    close(session);
}

#[test]
fn every_pane_that_takes_what_is_typed_is_marked_as_the_focused_one_is() {
    let (mut session, _shells) = three_panes();
    press(&mut session, "ctrl+shift+i");
    assert_eq!(
        marks(&mut session, true),
        [
            (0, false, true, false),
            (1, false, true, false),
            (2, true, true, false)
        ]
    );
    // Not while the window does not have the keyboard.
    assert!(
        marks(&mut session, false)
            .iter()
            .all(|&(_, focused, broadcast, _)| !focused && !broadcast)
    );
    // Zoomed, the one pane on show is both.
    press(&mut session, "ctrl+shift+enter");
    assert_eq!(marks(&mut session, true), [(2, true, true, true)]);
    // Another tab is another thing: it has none, and the first has it still.
    press(&mut session, "ctrl+t");
    assert_eq!(marks(&mut session, true), [(3, true, false, false)]);
    assert!(!session.is_broadcasting());
    session.execute(Command::PreviousTab);
    assert!(session.is_broadcasting());
    close(session);
}

#[test]
fn broadcast_goes_off_when_the_tab_is_left_with_one_pane_and_stays_off() {
    let (mut session, shells) = three_shells();
    press(&mut session, "ctrl+shift+i ctrl+shift+w");
    assert!(session.is_broadcasting(), "two panes are left");
    press(&mut session, "ctrl+shift+w");
    assert!(!session.is_broadcasting());
    session.execute(Command::Split(Right));
    assert!(!session.is_broadcasting(), "a new pane does not start it");
    type_line(&mut session, "echo solo-6");
    wait_in(&mut session, &shells, 3, "solo-6");
    assert!(!text_of(&mut session, 0).contains("solo-6"));
    // It goes on being possible, with two.
    press(&mut session, "ctrl+shift+i");
    assert!(session.is_broadcasting());
    close(session);
}

#[test]
fn a_tab_of_one_pane_does_not_broadcast() {
    let (mut session, _shells) = session_in(SMALL);
    press(&mut session, "ctrl+shift+i");
    assert!(!session.is_broadcasting());
    assert_eq!(marks(&mut session, true), [(0, true, false, false)]);
    close(session);
}

#[test]
fn a_pane_that_plays_a_recording_takes_no_broadcast_and_sends_none() {
    let (mut session, shells, dir) = recording_session_in(GRID);
    let file = dir.write("demo.cast", &format!("{HEADER}{FOUR}"));
    session.play(&file);
    let read = |session: &mut Session| !session.title().starts_with("opening ");
    pump_until(&mut session, &shells, "the recording to be read", read);
    // Pane 1 plays, in a tab of its own; a shell is split off it.
    session.execute(Command::Split(Right));
    assert_eq!(focused(&mut session), Some(2));
    press(&mut session, "ctrl+shift+i");
    assert!(session.is_broadcasting());
    assert_eq!(
        marks(&mut session, true),
        [(1, false, false, false), (2, true, true, false)]
    );

    // A `q` that reached the player would close its pane.
    type_line(&mut session, "echo q-7");
    wait_in(&mut session, &shells, 2, "q-7");
    assert!(is_open(&session, 1));

    // Where the keyboard is in the player, its keys are its own, and the
    // shell is sent nothing of them.
    press(&mut session, "alt+h");
    assert_eq!(focused(&mut session), Some(1));
    assert!(!session.is_broadcasting());
    assert!(marks(&mut session, true).iter().all(|mark| !mark.2));
    press(&mut session, "e c h o space z z enter");
    press(&mut session, "alt+l");
    type_line(&mut session, "echo done-8");
    wait_in(&mut session, &shells, 2, "done-8");
    assert!(!text_of(&mut session, 2).contains("zz"));
    close(session);
}
