//! Tests of what a session tells the user without being asked: the bell of
//! a pane, the tabs that are asked to tell of their output, and the cursor
//! with its blink.
//!
//! The session is told what time it is, so these tests set the clock
//! themselves: the moments are `start` and some time after it, and nothing
//! waits.

use super::super::super::frame::CursorLook;
use super::super::super::pane::PaneId;
use super::modal::patches;
use super::*;
use crate::beep;
use crate::config::{Bell, BellMode, CursorStyle, Paste};
use ferterm_core::CursorShape;

const BEL: &[u8] = b"\x07";

fn after(start: Instant, millis: u64) -> Instant {
    start + Duration::from_millis(millis)
}

fn set_bell(session: &mut Session, mode: BellMode, flash_taskbar: bool) {
    let bell = Bell {
        mode,
        flash_taskbar,
    };
    session.set_signals(bell, CursorStyle::default(), Paste::default());
}

fn set_cursor(session: &mut Session, shape: CursorShape, blink: bool) {
    let cursor = CursorStyle { shape, blink };
    session.set_signals(Bell::default(), cursor, Paste::default());
}

/// Has pane `number` print a bell, as its reader would wake the session for
/// it, and applies it.
fn ring(session: &mut Session, number: u32) {
    pane_of(session, number).terminal_mut().advance(BEL);
    session.woken(PaneId(number));
    while session.pump(Duration::from_millis(4)) {}
}

/// How each pane on show is told to be drawn besides what its terminal
/// says: (number, look of its cursor, flashed).
fn looks_of(session: &mut Session, active: bool) -> Vec<(u32, CursorLook, bool)> {
    let (panes, _) = session.scene(active);
    panes
        .map(|(view, _)| (view.id.0, view.cursor, view.flash))
        .collect()
}

/// The look of the cursor of the pane with the keyboard.
fn cursor_look(session: &mut Session) -> CursorLook {
    looks_of(session, true)[0].1
}

fn flashed(session: &mut Session) -> Vec<u32> {
    let flashed = |(number, _, flash): (u32, CursorLook, bool)| flash.then_some(number);
    looks_of(session, true)
        .into_iter()
        .filter_map(flashed)
        .collect()
}

/// What the pane with the keyboard shows as a cursor: a visible block that
/// blinks, whatever the shell said when it started.
fn plain_cursor(session: &mut Session) {
    let terminal = pane_mut(session).terminal_mut();
    terminal.advance(b"\x1b[?25h\x1b[0 q");
}

/// The activity of each tab, from the first.
fn activity(session: &Session) -> Vec<bool> {
    session.tabs.tab_marks().map(|mark| mark.activity).collect()
}

/// What the window was asked for since it was last asked.
fn asked(session: &mut Session) -> Vec<WindowRequest> {
    session.take_window_requests()
}

/// Shows the tab that is `number`th from the first, which is the one 1.
fn go_to(session: &mut Session, number: u8) {
    session.execute(Command::GoToTab(number));
}

/// A session with `count` tabs, the first of them on show, the window in
/// front at `start`.
fn tabs_of(count: usize, start: Instant) -> (Session, Shells) {
    let (mut session, shells) = session();
    for _ in 1..count {
        session.execute(Command::NewTab);
    }
    go_to(&mut session, 1);
    session.tick(start, true);
    (session, shells)
}

// The bell.

#[test]
fn a_visual_bell_flashes_the_pane_for_a_moment_and_wakes_for_the_end_of_it() {
    let (mut session, _shells) = session();
    set_bell(&mut session, BellMode::Visual, true);
    let start = Instant::now();
    session.tick(start, false);
    assert_eq!(flashed(&mut session), [] as [u32; 0]);

    ring(&mut session, 0);
    assert_eq!(flashed(&mut session), [0]);
    // Nothing is woken for but the end of it, with the window not in front.
    assert_eq!(session.due(), Some(after(start, 150)));
    session.tick(after(start, 149), false);
    assert_eq!(flashed(&mut session), [0]);
    session.tick(after(start, 150), false);
    assert_eq!(flashed(&mut session), [] as [u32; 0]);
    assert_eq!(session.due(), None);
    close(session);
}

#[test]
fn a_flash_is_of_the_pane_that_rang_and_of_no_other() {
    let (mut session, _shells) = three_panes();
    set_bell(&mut session, BellMode::Visual, true);
    session.tick(Instant::now(), true);
    ring(&mut session, 1);
    assert_eq!(flashed(&mut session), [1]);
    close(session);
}

#[test]
fn a_bell_that_is_off_flashes_and_sounds_nothing() {
    let (mut session, _shells) = session();
    beep::sounded();
    session.tick(Instant::now(), true);
    // Off is what it is without a setting.
    ring(&mut session, 0);
    assert_eq!(flashed(&mut session), [] as [u32; 0]);
    assert_eq!(beep::sounded(), 0);
    // And a bell that was rung is not rung again by turning it on.
    set_bell(&mut session, BellMode::Audible, true);
    session.tick(Instant::now(), true);
    assert_eq!(beep::sounded(), 0);
    assert_eq!(flashed(&mut session), [] as [u32; 0]);
    close(session);
}

#[test]
fn an_audible_bell_plays_the_sound_once_and_flashes_nothing() {
    let (mut session, _shells) = session();
    set_bell(&mut session, BellMode::Audible, true);
    beep::sounded();
    session.tick(Instant::now(), true);
    ring(&mut session, 0);
    assert_eq!(beep::sounded(), 1);
    assert_eq!(flashed(&mut session), [] as [u32; 0]);
    close(session);
}

#[test]
fn a_visual_bell_makes_no_sound() {
    let (mut session, _shells) = session();
    set_bell(&mut session, BellMode::Visual, true);
    beep::sounded();
    session.tick(Instant::now(), true);
    ring(&mut session, 0);
    assert_eq!(beep::sounded(), 0);
    close(session);
}

#[test]
fn a_pane_is_told_of_its_bell_at_most_five_times_a_second() {
    let (mut session, _shells) = session();
    set_bell(&mut session, BellMode::Audible, true);
    beep::sounded();
    let start = Instant::now();
    session.tick(start, true);
    for millis in [0, 50, 100, 199] {
        session.tick(after(start, millis), true);
        ring(&mut session, 0);
    }
    assert_eq!(beep::sounded(), 1);
    // The count was taken by the line above, so this is one more.
    session.tick(after(start, 200), true);
    ring(&mut session, 0);
    assert_eq!(beep::sounded(), 1);
    close(session);
}

#[test]
fn every_pane_has_a_rate_of_its_own() {
    let (mut session, _shells) = three_panes();
    set_bell(&mut session, BellMode::Audible, true);
    beep::sounded();
    session.tick(Instant::now(), true);
    ring(&mut session, 0);
    ring(&mut session, 1);
    ring(&mut session, 0);
    assert_eq!(beep::sounded(), 2);
    close(session);
}

#[test]
fn a_bell_in_a_tab_that_is_not_shown_marks_the_tab_whatever_the_mode_is() {
    for mode in [BellMode::Off, BellMode::Visual, BellMode::Audible] {
        let start = Instant::now();
        let (mut session, _shells) = tabs_of(2, start);
        set_bell(&mut session, mode, true);
        assert_eq!(activity(&session), [false, false]);
        ring(&mut session, 1);
        assert_eq!(activity(&session), [false, true], "{mode:?}");
        // Showing the tab is seeing it.
        go_to(&mut session, 2);
        assert_eq!(activity(&session), [false, false]);
        close(session);
    }
}

#[test]
fn a_bell_in_the_tab_that_is_shown_marks_no_tab() {
    let start = Instant::now();
    let (mut session, _shells) = tabs_of(2, start);
    ring(&mut session, 0);
    assert_eq!(activity(&session), [false, false]);
    close(session);
}

#[test]
fn a_bell_flashes_the_taskbar_while_the_window_does_not_have_the_keyboard() {
    let start = Instant::now();
    let (mut session, _shells) = session();
    session.tick(start, false);
    assert!(asked(&mut session).is_empty());
    ring(&mut session, 0);
    assert_eq!(asked(&mut session), [WindowRequest::Attention]);
    // Once for a bell, and not again until another.
    assert!(asked(&mut session).is_empty());
    // Whatever the mode is.
    set_bell(&mut session, BellMode::Visual, true);
    session.tick(after(start, 300), false);
    ring(&mut session, 0);
    assert_eq!(asked(&mut session), [WindowRequest::Attention]);
    close(session);
}

#[test]
fn a_bell_flashes_no_taskbar_while_the_window_has_the_keyboard_or_the_setting_is_off() {
    let start = Instant::now();
    let (mut session, _shells) = session();
    session.tick(start, true);
    ring(&mut session, 0);
    assert!(asked(&mut session).is_empty());

    set_bell(&mut session, BellMode::Off, false);
    session.tick(after(start, 300), false);
    ring(&mut session, 0);
    assert!(asked(&mut session).is_empty());
    close(session);
}

// The notifications of a tab.

#[test]
fn the_commands_turn_each_notification_on_and_off_for_the_tab_on_show_and_say_so() {
    let (mut session, _shells) = tabs_of(2, Instant::now());
    assert!(!session.tabs.watch().on_activity());
    session.execute(Command::ToggleNotifyOnActivity);
    assert!(session.tabs.watch().on_activity() && !session.tabs.watch().when_done());
    assert_eq!(
        notice(&mut session),
        ["Notify on activity is on for this tab"]
    );
    session.execute(Command::ToggleNotifyWhenDone);
    assert!(session.tabs.watch().when_done());
    assert_eq!(
        notice(&mut session),
        ["Notify when done is on for this tab"]
    );
    session.execute(Command::ToggleNotifyOnActivity);
    assert!(!session.tabs.watch().on_activity());
    assert_eq!(
        notice(&mut session),
        ["Notify on activity is off for this tab"]
    );

    // It is the tab's own.
    go_to(&mut session, 2);
    assert!(!session.tabs.watch().when_done());
    go_to(&mut session, 1);
    assert!(session.tabs.watch().when_done());
    close(session);
}

#[test]
fn output_that_comes_to_a_tab_that_is_not_shown_is_told_once_and_marks_the_tab() {
    let start = Instant::now();
    let (mut session, _shells) = tabs_of(2, start);
    session.execute(Command::ToggleNotifyOnActivity);
    go_to(&mut session, 2);
    session.tick(after(start, 10), false);
    assert!(asked(&mut session).is_empty());

    session.woken(PaneId(0));
    session.tick(after(start, 20), false);
    assert_eq!(asked(&mut session), [WindowRequest::Attention]);
    assert_eq!(activity(&session), [true, false]);
    // The first output is the news.
    session.woken(PaneId(0));
    session.tick(after(start, 30), false);
    assert!(asked(&mut session).is_empty());
    close(session);
}

#[test]
fn a_tab_that_is_not_asked_to_tell_marks_itself_as_it_did_and_flashes_nothing() {
    let start = Instant::now();
    let (mut session, _shells) = tabs_of(2, start);
    go_to(&mut session, 2);
    session.tick(after(start, 10), false);
    session.woken(PaneId(0));
    session.tick(after(start, 20), false);
    assert!(asked(&mut session).is_empty());
    close(session);
}

#[test]
fn a_tab_on_show_tells_of_output_only_while_the_window_is_not_in_front() {
    let start = Instant::now();
    let (mut session, _shells) = tabs_of(1, start);
    session.execute(Command::ToggleNotifyOnActivity);
    session.woken(PaneId(0));
    session.tick(after(start, 10), true);
    assert!(asked(&mut session).is_empty());

    session.tick(after(start, 20), false);
    session.woken(PaneId(0));
    session.tick(after(start, 30), false);
    assert_eq!(asked(&mut session), [WindowRequest::Attention]);
    // No tab can be marked that is on show.
    assert_eq!(activity(&session), [false]);

    // The window comes back: what was told is seen, so the next is told.
    session.tick(after(start, 40), true);
    session.tick(after(start, 50), false);
    session.woken(PaneId(0));
    session.tick(after(start, 60), false);
    assert_eq!(asked(&mut session), [WindowRequest::Attention]);
    close(session);
}

#[test]
fn a_tab_that_is_done_is_told_after_five_quiet_seconds_and_once() {
    let start = Instant::now();
    let (mut session, _shells) = tabs_of(2, start);
    session.execute(Command::ToggleNotifyWhenDone);
    go_to(&mut session, 2);
    session.tick(after(start, 10), false);

    session.woken(PaneId(0));
    session.tick(after(start, 20), false);
    assert!(asked(&mut session).is_empty());
    // The one time to wake up at, with nothing else to wake for.
    assert_eq!(session.due(), Some(after(start, 5_020)));
    session.tick(after(start, 5_019), false);
    assert!(asked(&mut session).is_empty());
    assert_eq!(activity(&session), [false, false]);
    session.tick(after(start, 5_020), false);
    assert_eq!(asked(&mut session), [WindowRequest::Attention]);
    assert_eq!(activity(&session), [true, false]);
    assert_eq!(session.due(), None);
    session.tick(after(start, 9_000), false);
    assert!(asked(&mut session).is_empty());
    close(session);
}

#[test]
fn more_output_puts_off_being_done_and_a_tab_that_was_looked_at_is_not() {
    let start = Instant::now();
    let (mut session, _shells) = tabs_of(2, start);
    session.execute(Command::ToggleNotifyWhenDone);
    go_to(&mut session, 2);
    session.tick(after(start, 10), false);
    session.woken(PaneId(0));
    session.tick(after(start, 20), false);
    session.woken(PaneId(0));
    session.tick(after(start, 4_000), false);
    assert_eq!(session.due(), Some(after(start, 9_000)));
    session.tick(after(start, 5_100), false);
    assert!(asked(&mut session).is_empty());

    // Looked at before it is quiet.
    go_to(&mut session, 1);
    assert_eq!(session.due(), None);
    session.tick(after(start, 20_000), false);
    assert!(asked(&mut session).is_empty());
    close(session);
}

#[test]
fn the_tab_menu_has_the_two_notifications_with_a_box_each_and_chooses_them_as_commands() {
    let (mut session, _shells) = tabs_of(2, Instant::now());
    // The names of the entries about notifying, as the menu shows them, in
    // the order of their names.
    let boxes = |session: &mut Session| -> Vec<String> {
        session.execute(Command::TabMenu);
        session.type_text("notify");
        let rows = patches(session);
        press(session, "esc");
        let name = |row: &String| row.trim().split("  ").next().unwrap_or("").to_owned();
        let mut names: Vec<String> = rows[1..].iter().map(name).collect();
        names.sort_by_key(|name| name[4..].to_owned());
        names
    };
    assert_eq!(
        boxes(&mut session),
        ["[ ] Notify on activity", "[ ] Notify when done"]
    );

    session.execute(Command::TabMenu);
    session.type_text("notify on");
    press(&mut session, "enter");
    assert!(session.tabs.watch().on_activity());
    assert_eq!(
        boxes(&mut session),
        ["[x] Notify on activity", "[ ] Notify when done"]
    );

    // Another tab's menu is its own.
    go_to(&mut session, 2);
    assert_eq!(
        boxes(&mut session),
        ["[ ] Notify on activity", "[ ] Notify when done"]
    );
    close(session);
}

// The cursor.

#[test]
fn the_cursor_is_the_shape_and_blink_the_user_set_until_the_program_asks_for_another() {
    let (mut session, _shells) = session();
    session.tick(Instant::now(), true);
    plain_cursor(&mut session);
    // The defaults: a block that blinks, shown at first.
    assert_eq!(
        cursor_look(&mut session),
        CursorLook {
            shape: Some(CursorShape::Block),
            hidden: false
        }
    );

    set_cursor(&mut session, CursorShape::Bar, false);
    assert_eq!(cursor_look(&mut session).shape, Some(CursorShape::Bar));

    // A steady underline, as an editor asks for it: the user's shape is
    // not drawn, and the terminal's is.
    pane_mut(&mut session).terminal_mut().advance(b"\x1b[4 q");
    assert_eq!(cursor_look(&mut session).shape, None);
    assert_eq!(
        pane(&session).terminal().cursor().shape,
        CursorShape::Underline
    );
    // Until it asks for the default again.
    pane_mut(&mut session).terminal_mut().advance(b"\x1b[0 q");
    assert_eq!(cursor_look(&mut session).shape, Some(CursorShape::Bar));
    close(session);
}

#[test]
fn the_cursor_has_its_shape_in_the_pane_that_has_the_keyboard_only() {
    let (mut session, _shells) = three_panes();
    set_cursor(&mut session, CursorShape::Underline, true);
    session.tick(Instant::now(), true);
    let looks = looks_of(&mut session, true);
    let mut shapes: Vec<(u32, Option<CursorShape>)> = looks
        .iter()
        .map(|(number, look, _)| (*number, look.shape))
        .collect();
    shapes.sort_by_key(|(number, _)| *number);
    assert_eq!(
        shapes,
        [(0, None), (1, None), (2, Some(CursorShape::Underline)),]
    );
    // None of them while the window does not have the keyboard.
    assert!(
        looks_of(&mut session, false)
            .iter()
            .all(|(_, look, _)| *look == CursorLook::default())
    );
    close(session);
}

#[test]
fn a_blinking_cursor_is_shown_for_half_a_second_and_hidden_for_as_long() {
    let (mut session, _shells) = session();
    let start = Instant::now();
    session.tick(start, true);
    plain_cursor(&mut session);
    assert!(!cursor_look(&mut session).hidden);
    assert_eq!(session.due(), Some(after(start, 530)));

    for (millis, hidden) in [(529, false), (530, true), (1_059, true), (1_060, false)] {
        session.tick(after(start, millis), true);
        assert_eq!(cursor_look(&mut session).hidden, hidden, "at {millis}");
    }
    close(session);
}

#[test]
fn a_cursor_that_is_set_not_to_blink_or_is_asked_not_to_stays_shown_and_wakes_nothing() {
    let (mut session, _shells) = session();
    let start = Instant::now();
    set_cursor(&mut session, CursorShape::Block, false);
    session.tick(start, true);
    plain_cursor(&mut session);
    assert_eq!(session.due(), None);
    session.tick(after(start, 600), true);
    assert!(!cursor_look(&mut session).hidden);

    // A program that asks for a steady one has it, whatever is set.
    set_cursor(&mut session, CursorShape::Block, true);
    pane_mut(&mut session).terminal_mut().advance(b"\x1b[2 q");
    session.tick(after(start, 700), true);
    assert_eq!(session.due(), None);
    // And one that asks for a blinking one has that.
    set_cursor(&mut session, CursorShape::Block, false);
    pane_mut(&mut session).terminal_mut().advance(b"\x1b[3 q");
    session.tick(after(start, 800), true);
    assert!(session.due().is_some());
    close(session);
}

#[test]
fn the_cursor_stops_blinking_after_ten_seconds_and_nothing_is_woken_for_then() {
    let (mut session, _shells) = session();
    let start = Instant::now();
    session.tick(start, true);
    plain_cursor(&mut session);
    // The last change is to shown, at the tenth second.
    session.tick(after(start, 9_600), true);
    assert_eq!(session.due(), Some(after(start, 10_000)));
    session.tick(after(start, 10_000), true);
    assert!(!cursor_look(&mut session).hidden);
    assert_eq!(session.due(), None);
    // However long the window then sits there.
    session.tick(after(start, 60_000), true);
    assert!(!cursor_look(&mut session).hidden);
    assert_eq!(session.due(), None);
    close(session);
}

#[test]
fn a_key_press_shows_the_cursor_and_starts_it_blinking_again() {
    let (mut session, _shells) = session();
    let start = Instant::now();
    session.tick(start, true);
    plain_cursor(&mut session);
    session.tick(after(start, 11_000), true);
    assert_eq!(session.due(), None);

    session.key_press(Key::Char('x'), NO_MODS);
    session.tick(after(start, 11_100), true);
    assert!(!cursor_look(&mut session).hidden);
    assert_eq!(session.due(), Some(after(start, 11_630)));
    session.tick(after(start, 11_700), true);
    assert!(cursor_look(&mut session).hidden);
    close(session);
}

#[test]
fn text_that_is_typed_and_output_of_the_pane_do_the_same() {
    let (mut session, _shells) = session();
    let start = Instant::now();
    session.tick(start, true);
    plain_cursor(&mut session);
    session.tick(after(start, 11_000), true);

    session.type_text("x");
    session.tick(after(start, 11_100), true);
    assert_eq!(session.due(), Some(after(start, 11_630)));

    // The pane with the keyboard printing something.
    session.tick(after(start, 12_000), true);
    assert!(cursor_look(&mut session).hidden);
    session.woken(PaneId(0));
    session.tick(after(start, 12_100), true);
    assert!(!cursor_look(&mut session).hidden);
    assert_eq!(session.due(), Some(after(start, 12_630)));
    close(session);
}

#[test]
fn output_of_a_pane_that_does_not_have_the_keyboard_does_not_start_the_cursor_again() {
    let (mut session, _shells) = three_panes();
    let start = Instant::now();
    session.tick(start, true);
    plain_cursor(&mut session);
    session.tick(after(start, 11_000), true);
    assert_eq!(session.due(), None);
    session.woken(PaneId(0));
    session.tick(after(start, 11_100), true);
    assert_eq!(session.due(), None);
    close(session);
}

#[test]
fn a_window_that_gets_the_keyboard_has_the_cursor_shown_and_blinking_and_one_that_loses_it_not() {
    let (mut session, _shells) = session();
    let start = Instant::now();
    session.tick(start, false);
    plain_cursor(&mut session);
    assert_eq!(session.due(), None, "no blink without the keyboard");

    session.tick(after(start, 5_000), true);
    assert!(!cursor_look(&mut session).hidden);
    assert_eq!(session.due(), Some(after(start, 5_530)));
    session.tick(after(start, 5_600), true);
    assert!(cursor_look(&mut session).hidden);

    // Where it is hidden it does not go on being hidden once the window is
    // left: a window that is not in front draws the outline of the cursor.
    session.tick(after(start, 5_700), false);
    assert_eq!(session.due(), None);
    assert!(
        looks_of(&mut session, false)
            .iter()
            .all(|(_, look, _)| !look.hidden)
    );
    close(session);
}

#[test]
fn normal_mode_and_the_modals_have_a_cursor_of_their_own_which_is_steady() {
    let (mut session, _shells) = session();
    let start = Instant::now();
    session.tick(start, true);
    plain_cursor(&mut session);
    assert!(session.due().is_some());

    press(&mut session, "ctrl+shift+space");
    session.tick(after(start, 600), true);
    assert_eq!(session.mode(), Mode::Normal);
    assert_eq!(cursor_look(&mut session), CursorLook::default());
    assert_eq!(session.due(), None);

    press(&mut session, "i");
    session.execute(Command::Palette);
    session.tick(after(start, 700), true);
    assert_eq!(cursor_look(&mut session), CursorLook::default());
    assert_eq!(session.due(), None);
    close(session);
}

#[test]
fn a_cursor_the_program_hides_is_not_blinked() {
    let (mut session, _shells) = session();
    let start = Instant::now();
    session.tick(start, true);
    pane_mut(&mut session).terminal_mut().advance(b"\x1b[?25l");
    assert_eq!(session.due(), None);
    close(session);
}

#[test]
fn the_settings_that_are_given_to_a_running_session_take_effect_at_once() {
    let (mut session, _shells) = session();
    session.tick(Instant::now(), true);
    plain_cursor(&mut session);
    assert_eq!(cursor_look(&mut session).shape, Some(CursorShape::Block));
    let _ = session.overlay();
    set_cursor(&mut session, CursorShape::Underline, true);
    assert_eq!(
        cursor_look(&mut session).shape,
        Some(CursorShape::Underline)
    );
    set_cursor(&mut session, CursorShape::Block, true);
    assert_eq!(cursor_look(&mut session).shape, Some(CursorShape::Block));
    close(session);
}
