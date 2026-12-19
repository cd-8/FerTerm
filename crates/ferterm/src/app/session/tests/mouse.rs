//! Tests of what the mouse does to the panes of a session: the wheel,
//! marking text, the clicks, what programs are told, links, the lines between
//! panes and the focus.
//!
//! What a program is told is read from what the session sent to its pane,
//! which tests keep a list of. Which program has asked for what is as a
//! shell would have set it: with the escape sequences, printed to its
//! terminal.

use ferterm_core::{MouseButton, MouseKind};

use super::*;
use crate::app::mouse::{Event, Place, PointerShape};
use crate::config::{Mouse, RightClick};
use crate::open;

const LEFT: MouseButton = MouseButton::Left;
const MIDDLE: MouseButton = MouseButton::Middle;
const RIGHT: MouseButton = MouseButton::Right;

/// What a program sets to be told of presses and releases, and in the form
/// that names any cell.
const CLICKS: &str = "\x1b[?1000h\x1b[?1006h";
/// What a program sets to be told of the pointer moving with a button held.
const DRAGS: &str = "\x1b[?1002h\x1b[?1006h";
/// What a program sets to be told of all the pointer does.
const MOTION: &str = "\x1b[?1003h\x1b[?1006h";

fn at(col: i32, row: i32) -> Place {
    Place::new(col, row)
}

fn event(kind: MouseKind, col: i32, row: i32, clicks: u8) -> Event {
    Event {
        kind,
        at: at(col, row),
        clicks,
    }
}

/// The button goes down at (col, row).
fn down(session: &mut Session, button: MouseButton, col: i32, row: i32, mods: Mods) {
    session.mouse(event(MouseKind::Press(button), col, row, 1), mods);
}

/// The button goes down at (col, row), as the `clicks`th time in a row.
fn down_again(session: &mut Session, col: i32, row: i32, clicks: u8) {
    session.mouse(event(MouseKind::Press(LEFT), col, row, clicks), NO_MODS);
}

fn up(session: &mut Session, button: MouseButton, col: i32, row: i32, mods: Mods) {
    session.mouse(event(MouseKind::Release(button), col, row, 1), mods);
}

/// The pointer comes to (col, row), with the button held down or none.
fn moved(session: &mut Session, held: Option<MouseButton>, col: i32, row: i32, mods: Mods) {
    session.mouse(event(MouseKind::Motion(held), col, row, 1), mods);
}

/// A click of the left button: down and up, at once, in one place.
fn click(session: &mut Session, col: i32, row: i32) {
    down(session, LEFT, col, row, NO_MODS);
    up(session, LEFT, col, row, NO_MODS);
}

/// The text from (col0, row0) to (col1, row1), marked as by dragging.
fn drag(session: &mut Session, from: (i32, i32), to: (i32, i32)) {
    down(session, LEFT, from.0, from.1, NO_MODS);
    moved(session, Some(LEFT), to.0, to.1, NO_MODS);
    up(session, LEFT, to.0, to.1, NO_MODS);
}

/// What the session has sent to the shells as reports since last asked, as
/// (pane number, what).
fn sent(session: &mut Session) -> Vec<(u32, String)> {
    let all = std::mem::take(&mut session.mouse.sent);
    let text = |bytes: Vec<u8>| String::from_utf8(bytes).unwrap();
    all.into_iter()
        .map(|(pane, bytes)| (pane.0, text(bytes)))
        .collect()
}

/// Makes the program of pane `number` set `modes`, as if it had printed them.
fn set_modes(session: &mut Session, number: u32, modes: &str) {
    pane_of(session, number)
        .terminal_mut()
        .advance(modes.as_bytes());
}

/// The highlight of the cells `cols` of `row`, as the selection has it.
fn selected(row: u16, cols: std::ops::RangeInclusive<u16>) -> Highlight {
    Highlight {
        row,
        cols,
        kind: HighlightKind::Selection,
    }
}

/// A session of one pane in which the shell has printed two lines of text:
///
/// ```text
/// hello world
/// second line
/// ```
fn two_lines() -> Session {
    let (mut session, _shells) = session();
    print(&mut session, "hello world\r\nsecond line");
    clipboard::set_text("").unwrap();
    session
}

/// How many lines the view of the focused pane has scrolled back.
fn scrolled_back(session: &Session) -> u64 {
    let terminal = pane(session).terminal();
    terminal.lines().end - u64::from(terminal.size().rows) - terminal.viewport_top()
}

// The wheel.

#[test]
fn the_wheel_scrolls_the_scrollback_three_lines_to_a_notch() {
    let mut session = scrolled_session();
    session.wheel(at(5, 5), 1.0, NO_MODS);
    assert_eq!(top_row(&session), "line-74");
    session.wheel(at(5, 5), 2.0, NO_MODS);
    assert_eq!(top_row(&session), "line-68");
    session.wheel(at(5, 5), -1.0, NO_MODS);
    assert_eq!(top_row(&session), "line-71");
    // Past the newest and the oldest line the view stops.
    session.wheel(at(5, 5), -50.0, NO_MODS);
    assert_eq!(top_row(&session), "line-77");
    session.wheel(at(5, 5), 500.0, NO_MODS);
    assert_eq!(top_row(&session), "line-0");
    close(session);
}

#[test]
fn a_page_to_a_notch_with_shift_held() {
    let mut session = scrolled_session();
    session.wheel(at(5, 5), 1.0, Mods::SHIFT);
    // One line of the 24 stays in view, to read on from.
    assert_eq!(top_row(&session), "line-54");
    session.wheel(at(5, 5), -1.0, Mods::SHIFT);
    assert_eq!(top_row(&session), "line-77");
    close(session);
}

#[test]
fn parts_of_a_notch_add_up_to_lines() {
    let mut session = scrolled_session();
    // Half a notch is a line and a half: one line now, and the rest with
    // the next.
    session.wheel(at(5, 5), 0.5, NO_MODS);
    assert_eq!(top_row(&session), "line-76");
    session.wheel(at(5, 5), 0.5, NO_MODS);
    assert_eq!(top_row(&session), "line-74");
    // A turn the other way is a new stroke.
    session.wheel(at(5, 5), 0.2, NO_MODS);
    session.wheel(at(5, 5), -0.2, NO_MODS);
    assert_eq!(top_row(&session), "line-74");
    close(session);
}

#[test]
fn the_wheel_turns_the_pane_under_the_pointer_whether_or_not_it_has_the_keyboard() {
    let (mut session, _shells) = three_panes();
    let lines: String = (0..20).map(|line| format!("line-{line}\r\n")).collect();
    pane_of(&mut session, 0)
        .terminal_mut()
        .advance(lines.as_bytes());
    let top = |session: &mut Session, number| pane_of(session, number).terminal().viewport_top();
    let (before, other) = (top(&mut session, 0), top(&mut session, 1));
    assert_eq!(focused(&mut session), Some(2));

    session.wheel(at(3, 3), 1.0, NO_MODS);
    assert_eq!(top(&mut session, 0), before - 3);
    assert_eq!(top(&mut session, 1), other);
    // The pane that had the keyboard has it still.
    assert_eq!(focused(&mut session), Some(2));
    // Over a line between panes there is nothing to turn.
    session.wheel(at(10, 3), 1.0, NO_MODS);
    assert_eq!(top(&mut session, 0), before - 3);
    close(session);
}

#[test]
fn the_wheel_takes_the_cursor_of_normal_mode_along() {
    let mut session = scrolled_session();
    press(&mut session, "ctrl+shift+space");
    let before = cursor(&mut session);
    session.wheel(at(5, 5), 1.0, NO_MODS);
    assert_eq!(top_row(&session), "line-74");
    // The cursor kept its place on the screen as far as it could, and is in
    // view.
    assert_eq!(session.mode(), Mode::Normal);
    assert_eq!(
        cursor(&mut session).map(|(_, row)| row),
        before.map(|(_, row)| row)
    );
    close(session);
}

#[test]
fn the_wheel_is_told_to_a_program_that_asked_for_the_mouse() {
    let mut session = scrolled_session();
    set_modes(&mut session, 0, CLICKS);
    session.wheel(at(4, 2), 1.0, NO_MODS);
    assert_eq!(sent(&mut session), [(0, "\x1b[<64;5;3M".to_owned())]);
    // A report for each notch, and down is the other button.
    session.wheel(at(4, 2), -2.0, NO_MODS);
    let down = "\x1b[<65;5;3M".to_owned();
    assert_eq!(sent(&mut session), [(0, down.clone()), (0, down)]);
    // Modifiers are part of it, and the view is where it was.
    session.wheel(at(4, 2), 1.0, Mods::CTRL);
    assert_eq!(sent(&mut session), [(0, "\x1b[<80;5;3M".to_owned())]);
    assert_eq!(top_row(&session), "line-77");
    close(session);
}

#[test]
fn the_wheel_is_arrow_keys_on_the_alternate_screen_for_a_program_that_asked_for_nothing() {
    let (mut session, _shells) = session();
    set_modes(&mut session, 0, "\x1b[?1049h");
    session.wheel(at(4, 2), 1.0, NO_MODS);
    assert_eq!(sent(&mut session), [(0, "\x1b[A\x1b[A\x1b[A".to_owned())]);
    session.wheel(at(4, 2), -1.0, NO_MODS);
    assert_eq!(sent(&mut session), [(0, "\x1b[B\x1b[B\x1b[B".to_owned())]);
    // A line at a time as the wheel turns that much.
    session.wheel(at(4, 2), 0.4, NO_MODS);
    assert_eq!(sent(&mut session), [(0, "\x1b[A".to_owned())]);

    // As the program has asked for its cursor keys to be written.
    set_modes(&mut session, 0, "\x1b[?1h");
    session.wheel(at(4, 2), 1.0, NO_MODS);
    assert_eq!(sent(&mut session), [(0, "\x1bOA\x1bOA\x1bOA".to_owned())]);

    // Unless it turned that off.
    set_modes(&mut session, 0, "\x1b[?1007l");
    session.wheel(at(4, 2), 1.0, NO_MODS);
    assert_eq!(sent(&mut session), []);
    close(session);
}

#[test]
fn the_wheel_is_arrow_keys_for_a_program_that_asked_for_presses_only_and_for_shift() {
    let (mut session, _shells) = session();
    set_modes(&mut session, 0, "\x1b[?1049h\x1b[?9h");
    session.wheel(at(4, 2), 1.0, NO_MODS);
    assert_eq!(sent(&mut session), [(0, "\x1b[A\x1b[A\x1b[A".to_owned())]);

    // Shift takes the mouse back from a program that has asked for all of it.
    set_modes(&mut session, 0, "\x1b[?9l\x1b[?1003h\x1b[?1006h");
    session.wheel(at(4, 2), 1.0, Mods::SHIFT);
    assert_eq!(sent(&mut session), [(0, "\x1b[A\x1b[A\x1b[A".to_owned())]);
    session.wheel(at(4, 2), 1.0, NO_MODS);
    assert_eq!(sent(&mut session), [(0, "\x1b[<64;5;3M".to_owned())]);
    close(session);
}

#[test]
fn the_wheel_does_nothing_while_a_list_is_up() {
    let mut session = scrolled_session();
    session.execute(Command::Palette);
    session.wheel(at(5, 5), 1.0, NO_MODS);
    assert_eq!(top_row(&session), "line-77");
    close(session);
}

// What a program is told of.

#[test]
fn a_press_a_drag_and_a_release_go_to_a_program_that_asked_for_them() {
    let mut session = two_lines();
    set_modes(&mut session, 0, DRAGS);
    down(&mut session, LEFT, 4, 1, NO_MODS);
    assert_eq!(sent(&mut session), [(0, "\x1b[<0;5;2M".to_owned())]);
    // Motion within the cell is not news, and to another is.
    moved(&mut session, Some(LEFT), 4, 1, NO_MODS);
    assert_eq!(sent(&mut session), []);
    moved(&mut session, Some(LEFT), 6, 1, NO_MODS);
    assert_eq!(sent(&mut session), [(0, "\x1b[<32;7;2M".to_owned())]);
    up(&mut session, LEFT, 6, 1, NO_MODS);
    assert_eq!(sent(&mut session), [(0, "\x1b[<0;7;2m".to_owned())]);

    // None of it marked anything.
    assert!(session.overlay().highlights.is_empty());
    assert_eq!(clipboard(), "");
    // And the program is not told of the pointer that comes by.
    moved(&mut session, None, 8, 1, NO_MODS);
    assert_eq!(sent(&mut session), []);
    close(session);
}

#[test]
fn a_program_is_told_of_the_other_buttons_and_of_a_release_after_the_pointer_left() {
    let mut session = two_lines();
    set_modes(&mut session, 0, CLICKS);
    down(&mut session, RIGHT, 1, 0, NO_MODS);
    down(&mut session, MIDDLE, 1, 0, Mods::ALT);
    up(&mut session, RIGHT, 1, 0, NO_MODS);
    // Out of the window to the lower right: the nearest cell of the pane.
    up(&mut session, MIDDLE, 300, 90, NO_MODS);
    assert_eq!(
        sent(&mut session),
        [
            (0, "\x1b[<2;2;1M".to_owned()),
            (0, "\x1b[<9;2;1M".to_owned()),
            (0, "\x1b[<2;2;1m".to_owned()),
            (0, "\x1b[<1;80;24m".to_owned()),
        ]
    );
    // Only presses and releases were asked for.
    down(&mut session, LEFT, 4, 1, NO_MODS);
    moved(&mut session, Some(LEFT), 6, 1, NO_MODS);
    up(&mut session, LEFT, 6, 1, NO_MODS);
    let told: Vec<String> = sent(&mut session)
        .into_iter()
        .map(|(_, bytes)| bytes)
        .collect();
    assert_eq!(told, ["\x1b[<0;5;2M", "\x1b[<0;7;2m"]);
    close(session);
}

#[test]
fn a_program_that_asked_for_all_motion_is_told_once_for_each_cell() {
    let mut session = two_lines();
    set_modes(&mut session, 0, MOTION);
    moved(&mut session, None, 3, 1, NO_MODS);
    assert_eq!(sent(&mut session), [(0, "\x1b[<35;4;2M".to_owned())]);
    moved(&mut session, None, 3, 1, NO_MODS);
    assert_eq!(sent(&mut session), []);
    moved(&mut session, None, 4, 1, NO_MODS);
    assert_eq!(sent(&mut session), [(0, "\x1b[<35;5;2M".to_owned())]);
    // Shift takes it back.
    moved(&mut session, None, 5, 1, Mods::SHIFT);
    assert_eq!(sent(&mut session), []);
    close(session);
}

#[test]
fn a_program_that_asked_for_less_is_not_told_of_motion_with_no_button() {
    for modes in [CLICKS, DRAGS] {
        let mut session = two_lines();
        set_modes(&mut session, 0, modes);
        moved(&mut session, None, 3, 1, NO_MODS);
        moved(&mut session, None, 4, 1, NO_MODS);
        assert_eq!(sent(&mut session), [], "{modes:?}");
        close(session);
    }
}

#[test]
fn a_press_with_shift_held_marks_text_in_a_program_that_asked_for_the_mouse() {
    let mut session = two_lines();
    set_modes(&mut session, 0, MOTION);
    down(&mut session, LEFT, 0, 0, Mods::SHIFT);
    moved(&mut session, Some(LEFT), 4, 0, Mods::SHIFT);
    up(&mut session, LEFT, 4, 0, Mods::SHIFT);
    assert_eq!(sent(&mut session), []);
    assert_eq!(clipboard(), "hello");
    assert_eq!(session.overlay().highlights, [selected(0, 0..=4)]);
    close(session);
}

#[test]
fn a_program_that_got_the_press_gets_the_release_whatever_is_held_by_then() {
    let mut session = two_lines();
    set_modes(&mut session, 0, CLICKS);
    down(&mut session, LEFT, 2, 0, NO_MODS);
    up(&mut session, LEFT, 2, 0, Mods::SHIFT);
    let told: Vec<String> = sent(&mut session)
        .into_iter()
        .map(|(_, bytes)| bytes)
        .collect();
    assert_eq!(told, ["\x1b[<0;3;1M", "\x1b[<4;3;1m"]);
    close(session);
}

#[test]
fn a_click_in_a_pane_without_the_keyboard_gives_it_the_keyboard_and_is_told_to_its_program() {
    let (mut session, _shells) = three_panes();
    set_modes(&mut session, 0, CLICKS);
    assert_eq!(focused(&mut session), Some(2));
    down(&mut session, LEFT, 3, 3, NO_MODS);
    assert_eq!(focused(&mut session), Some(0));
    up(&mut session, LEFT, 3, 3, NO_MODS);
    assert_eq!(
        sent(&mut session),
        [
            (0, "\x1b[<0;4;4M".to_owned()),
            (0, "\x1b[<0;4;4m".to_owned())
        ]
    );
    close(session);
}

#[test]
fn a_cell_is_counted_from_the_corner_of_the_pane_it_is_in() {
    let (mut session, _shells) = three_panes();
    set_modes(&mut session, 2, CLICKS);
    // The lower right pane starts at column 11 and row 4.
    click(&mut session, 11, 4);
    click(&mut session, 20, 6);
    // In the space around the grid, which belongs to the nearest cell.
    click(&mut session, 40, 90);
    let told: Vec<String> = sent(&mut session)
        .into_iter()
        .map(|(_, bytes)| bytes)
        .collect();
    assert_eq!(
        told,
        [
            "\x1b[<0;1;1M",
            "\x1b[<0;1;1m",
            "\x1b[<0;10;3M",
            "\x1b[<0;10;3m",
            "\x1b[<0;10;3M",
            "\x1b[<0;10;3m",
        ]
    );
    close(session);
}

// Marking text.

#[test]
fn dragging_marks_text_and_copies_it_when_the_button_comes_up() {
    let mut session = two_lines();
    down(&mut session, LEFT, 0, 0, NO_MODS);
    assert!(session.overlay().highlights.is_empty());
    moved(&mut session, Some(LEFT), 4, 0, NO_MODS);
    assert_eq!(session.overlay().highlights, [selected(0, 0..=4)]);
    // Not copied before the button is up.
    assert_eq!(clipboard(), "");
    up(&mut session, LEFT, 4, 0, NO_MODS);
    assert_eq!(clipboard(), "hello");
    // The mode is as it was, and so is the selection, which is shown.
    assert_eq!(session.mode(), Mode::Insert);
    assert_eq!(session.overlay().highlights, [selected(0, 0..=4)]);
    assert_eq!(session.overlay().cursor, None);
    close(session);
}

#[test]
fn dragging_across_rows_marks_to_the_end_of_each() {
    let mut session = two_lines();
    drag(&mut session, (3, 0), (5, 1));
    assert_eq!(clipboard(), "lo world\nsecond");
    assert_eq!(
        session.overlay().highlights,
        [selected(0, 3..=79), selected(1, 0..=5)]
    );
    // Dragged back to before where it started, the other way.
    drag(&mut session, (5, 1), (3, 0));
    assert_eq!(clipboard(), "lo world\nsecond");
    close(session);
}

#[test]
fn a_click_marks_nothing_and_drops_what_was_marked() {
    let mut session = two_lines();
    drag(&mut session, (0, 0), (4, 0));
    assert_eq!(clipboard(), "hello");
    clipboard::set_text("kept").unwrap();
    down(&mut session, LEFT, 7, 1, NO_MODS);
    up(&mut session, LEFT, 7, 1, NO_MODS);
    assert!(session.overlay().highlights.is_empty());
    assert_eq!(clipboard(), "kept");
    assert_eq!(session.mode(), Mode::Insert);
    close(session);
}

#[test]
fn a_double_click_marks_a_word_and_a_triple_click_a_line() {
    let mut session = two_lines();
    down_again(&mut session, 7, 0, 2);
    assert_eq!(session.overlay().highlights, [selected(0, 6..=10)]);
    up(&mut session, LEFT, 7, 0, NO_MODS);
    assert_eq!(clipboard(), "world");

    down_again(&mut session, 7, 0, 3);
    up(&mut session, LEFT, 7, 0, NO_MODS);
    assert_eq!(clipboard(), "hello world");
    assert_eq!(session.overlay().highlights, [selected(0, 0..=79)]);

    // Dragged on from a double click, it goes by words.
    down_again(&mut session, 1, 0, 2);
    moved(&mut session, Some(LEFT), 8, 1, NO_MODS);
    up(&mut session, LEFT, 8, 1, NO_MODS);
    assert_eq!(clipboard(), "hello world\nsecond line");
    close(session);
}

#[test]
fn what_ends_a_word_is_what_the_settings_say() {
    let mut session = two_lines();
    print(&mut session, "\r\nsrc/app/mouse.rs (here)");
    session.set_mouse(Mouse {
        word_separators: " /()".to_owned(),
        ..Mouse::default()
    });
    down_again(&mut session, 6, 2, 2);
    up(&mut session, LEFT, 6, 2, NO_MODS);
    assert_eq!(clipboard(), "app");
    down_again(&mut session, 18, 2, 2);
    up(&mut session, LEFT, 18, 2, NO_MODS);
    assert_eq!(clipboard(), "here");

    session.set_mouse(Mouse::default());
    down_again(&mut session, 6, 2, 2);
    up(&mut session, LEFT, 6, 2, NO_MODS);
    assert_eq!(clipboard(), "src/app/mouse.rs");
    close(session);
}

#[test]
fn a_press_with_shift_held_moves_the_end_of_what_is_marked() {
    let mut session = two_lines();
    drag(&mut session, (0, 0), (4, 0));
    down(&mut session, LEFT, 10, 0, Mods::SHIFT);
    up(&mut session, LEFT, 10, 0, Mods::SHIFT);
    assert_eq!(clipboard(), "hello world");
    assert_eq!(session.overlay().highlights, [selected(0, 0..=10)]);
    // Without anything marked it is a press like any other.
    session.execute(Command::Yank);
    drag(&mut session, (0, 1), (0, 1));
    clipboard::set_text("kept").unwrap();
    down(&mut session, LEFT, 3, 1, Mods::SHIFT);
    up(&mut session, LEFT, 3, 1, Mods::SHIFT);
    assert!(session.overlay().highlights.is_empty());
    assert_eq!(clipboard(), "kept");
    close(session);
}

#[test]
fn what_is_marked_is_not_copied_unless_the_settings_say_so() {
    let mut session = two_lines();
    session.set_mouse(Mouse {
        copy_on_select: false,
        ..Mouse::default()
    });
    drag(&mut session, (0, 0), (4, 0));
    assert_eq!(clipboard(), "");
    assert_eq!(session.overlay().highlights, [selected(0, 0..=4)]);
    // The command to copy does, and keeps what is marked.
    session.execute(Command::Copy);
    assert_eq!(clipboard(), "hello");
    assert_eq!(session.overlay().highlights, [selected(0, 0..=4)]);
    // And yank drops it too.
    clipboard::set_text("").unwrap();
    session.execute(Command::Yank);
    assert_eq!(clipboard(), "hello");
    assert!(session.overlay().highlights.is_empty());
    close(session);
}

#[test]
fn typing_drops_what_is_marked_and_goes_to_the_shell() {
    let (mut session, shells) = session();
    print(&mut session, "hello world");
    drag(&mut session, (0, 0), (4, 0));
    assert_eq!(session.overlay().highlights.len(), 1);
    type_line(&mut session, "echo typed-61");
    assert!(session.overlay().highlights.is_empty());
    wait_for_line(&mut session, &shells, "typed-61");
    assert_eq!(session.mode(), Mode::Insert);

    // As does text that an input method commits.
    drag(&mut session, (0, 0), (4, 0));
    session.type_text("x");
    assert!(session.overlay().highlights.is_empty());
    close(session);
}

#[test]
fn pasting_and_entering_a_mode_drop_what_is_marked() {
    let mut session = two_lines();
    drag(&mut session, (0, 0), (4, 0));
    clipboard::set_text("echo pasted-62").unwrap();
    session.execute(Command::Paste);
    assert!(session.overlay().highlights.is_empty());

    drag(&mut session, (0, 0), (4, 0));
    press(&mut session, "ctrl+shift+space");
    assert_eq!(session.mode(), Mode::Normal);
    assert!(session.overlay().highlights.is_empty());
    close(session);
}

#[test]
fn a_selection_is_one_at_a_time_and_the_one_of_visual_mode_gives_way() {
    let mut session = two_lines();
    press(&mut session, "ctrl+shift+space v h");
    assert_eq!(session.mode(), Mode::Visual);
    drag(&mut session, (0, 0), (4, 0));
    // The keyboard is where it was, in normal mode, and the selection is the
    // mouse's.
    assert_eq!(session.mode(), Mode::Normal);
    assert_eq!(session.title(), "FerTerm [NORMAL]");
    assert_eq!(session.overlay().highlights, [selected(0, 0..=4)]);
    // Copying copies what is shown.
    clipboard::set_text("").unwrap();
    session.execute(Command::Copy);
    assert_eq!(clipboard(), "hello");

    // Visual mode again takes the lead: it starts a selection of its own.
    press(&mut session, "v");
    assert_eq!(session.mode(), Mode::Visual);
    assert!(
        session
            .overlay()
            .highlights
            .iter()
            .all(|run| run.row != 0 || run.cols != (0..=4))
    );
    close(session);
}

#[test]
fn what_is_marked_stays_with_its_text_as_output_scrolls_it() {
    let (mut session, _shells) = session();
    print(&mut session, "hello world\r\nsecond line");
    drag(&mut session, (0, 1), (5, 1));
    assert_eq!(session.overlay().highlights, [selected(1, 0..=5)]);
    // Three more lines push everything up three rows.
    print(&mut session, "\r\n1\r\n2\r\n3");
    assert_eq!(session.overlay().highlights, [selected(1, 0..=5)]);
    let mut filler = String::new();
    for line in 0..30 {
        filler.push_str(&format!("\r\nfiller-{line}"));
    }
    print(&mut session, &filler);
    // Out of view, and so not drawn, but not lost either.
    assert!(session.overlay().highlights.is_empty());
    session.execute(Command::Copy);
    assert_eq!(clipboard(), "second");
    close(session);
}

#[test]
fn marking_goes_on_to_the_edge_of_the_pane_the_pointer_leaves_by() {
    let mut session = two_lines();
    down(&mut session, LEFT, 6, 0, NO_MODS);
    // Past the right edge of the window and below the first line.
    moved(&mut session, Some(LEFT), 400, 1, NO_MODS);
    up(&mut session, LEFT, 400, 1, NO_MODS);
    assert_eq!(clipboard(), "world\nsecond line");
    close(session);
}

#[test]
fn the_view_scrolls_by_itself_while_text_is_marked_with_the_pointer_held_above_the_pane() {
    let mut session = scrolled_session();
    assert_eq!(session.due(), None);
    down(&mut session, LEFT, 2, 3, NO_MODS);
    moved(&mut session, Some(LEFT), 2, -1, NO_MODS);
    let due = session.due().expect("the view is to scroll");
    // Before it is time nothing happens.
    session.mouse_tick(due - Duration::from_millis(1));
    assert_eq!(top_row(&session), "line-77");
    session.mouse_tick(due);
    assert_eq!(top_row(&session), "line-76");
    // And it goes on, a step after a step, as long as the pointer is there.
    let next = session.due().expect("the next step");
    assert!(next > due);
    session.mouse_tick(next);
    assert_eq!(top_row(&session), "line-75");
    // What is marked reaches from the cell pressed to the top row.
    up(&mut session, LEFT, 2, -1, NO_MODS);
    assert_eq!(session.due(), None);
    assert_eq!(
        clipboard(),
        "ne-75\nline-76\nline-77\nline-78\nline-79\nlin"
    );
    close(session);
}

#[test]
fn the_view_scrolls_the_other_way_with_the_pointer_held_below_the_pane() {
    let mut session = scrolled_session();
    session.wheel(at(5, 5), 5.0, NO_MODS);
    assert_eq!(top_row(&session), "line-62");
    down(&mut session, LEFT, 2, 3, NO_MODS);
    moved(&mut session, Some(LEFT), 2, 30, NO_MODS);
    let due = session.due().expect("the view is to scroll");
    session.mouse_tick(due);
    // Seven rows below the pane is four lines a step: the further away, the faster.
    assert_eq!(top_row(&session), "line-66");
    // Back in the pane it stops.
    moved(&mut session, Some(LEFT), 2, 10, NO_MODS);
    assert_eq!(session.due(), None);
    up(&mut session, LEFT, 2, 10, NO_MODS);
    close(session);
}

// The right and the middle button.

#[test]
fn the_right_button_copies_what_is_marked_and_pastes_when_nothing_is() {
    let (mut session, shells) = session();
    print(&mut session, "hello world");
    drag(&mut session, (0, 0), (4, 0));
    clipboard::set_text("echo pasted-63\r\n").unwrap();
    // What is marked is copied, and dropped, and not pasted over.
    down(&mut session, RIGHT, 2, 0, NO_MODS);
    up(&mut session, RIGHT, 2, 0, NO_MODS);
    assert_eq!(clipboard(), "hello");
    assert!(session.overlay().highlights.is_empty());

    // With nothing marked it pastes.
    clipboard::set_text("echo pasted-63\r\n").unwrap();
    down(&mut session, RIGHT, 2, 0, NO_MODS);
    up(&mut session, RIGHT, 2, 0, NO_MODS);
    // The line break at the end of what is pasted is left off.
    press(&mut session, "enter");
    wait_for_line(&mut session, &shells, "pasted-63");
    close(session);
}

#[test]
fn the_right_button_can_be_set_to_paste_always_or_to_do_nothing() {
    let (mut session, shells) = session();
    print(&mut session, "hello world");
    session.set_mouse(Mouse {
        right_click: RightClick::Paste,
        ..Mouse::default()
    });
    drag(&mut session, (0, 0), (4, 0));
    assert_eq!(clipboard(), "hello");
    clipboard::set_text("echo pasted-64\r\n").unwrap();
    down(&mut session, RIGHT, 2, 0, NO_MODS);
    // The line break at the end of what is pasted is left off.
    press(&mut session, "enter");
    wait_for_line(&mut session, &shells, "pasted-64");
    assert!(session.overlay().highlights.is_empty());

    session.set_mouse(Mouse {
        right_click: RightClick::Off,
        ..Mouse::default()
    });
    drag(&mut session, (0, 0), (4, 0));
    clipboard::set_text("untouched").unwrap();
    down(&mut session, RIGHT, 2, 0, NO_MODS);
    up(&mut session, RIGHT, 2, 0, NO_MODS);
    assert_eq!(clipboard(), "untouched");
    assert_eq!(session.overlay().highlights.len(), 1);
    close(session);
}

#[test]
fn the_middle_button_pastes_only_when_the_settings_say_so() {
    let (mut session, shells) = session();
    clipboard::set_text("echo pasted-65\r\n").unwrap();
    down(&mut session, MIDDLE, 2, 0, NO_MODS);
    up(&mut session, MIDDLE, 2, 0, NO_MODS);
    // Nothing arrived: it would show by now.
    assert_eq!(pane(&session).terminal().text(whole_screen()).trim(), "");
    session.set_mouse(Mouse {
        middle_click_paste: true,
        ..Mouse::default()
    });
    down(&mut session, MIDDLE, 2, 0, NO_MODS);
    // The line break at the end of what is pasted is left off.
    press(&mut session, "enter");
    wait_for_line(&mut session, &shells, "pasted-65");
    close(session);
}

#[test]
fn a_press_of_the_right_button_in_a_program_that_asked_for_the_mouse_is_the_programs() {
    let (mut session, _shells) = session();
    set_modes(&mut session, 0, CLICKS);
    clipboard::set_text("untouched").unwrap();
    down(&mut session, RIGHT, 2, 0, NO_MODS);
    up(&mut session, RIGHT, 2, 0, NO_MODS);
    assert_eq!(sent(&mut session).len(), 2);
    assert_eq!(clipboard(), "untouched");
    close(session);
}

/// The cells of a screen of `GRID`, all of them.
fn whole_screen() -> ferterm_core::Span {
    ferterm_core::Span {
        start: ferterm_core::Point::new(0, 0),
        end: ferterm_core::Point::new(1000, GRID.cols - 1),
    }
}

// Addresses.

#[test]
fn a_click_with_ctrl_held_on_an_address_opens_it() {
    let mut session = two_lines();
    print(&mut session, "\r\nsee https://example.com/page now");
    open::opened();
    // Without Ctrl it marks, and opens nothing.
    click(&mut session, 10, 2);
    assert_eq!(open::opened(), [] as [&str; 0]);

    down(&mut session, LEFT, 10, 2, Mods::CTRL);
    // Not before the button is up, and it marks nothing.
    assert_eq!(open::opened(), [] as [&str; 0]);
    assert!(session.overlay().highlights.is_empty());
    up(&mut session, LEFT, 10, 2, Mods::CTRL);
    assert_eq!(open::opened(), ["https://example.com/page"]);

    // Not on a word that is no address, and not when the pointer left the
    // address before the button was let go of.
    click_with(&mut session, 1, 2, Mods::CTRL);
    down(&mut session, LEFT, 10, 2, Mods::CTRL);
    up(&mut session, LEFT, 60, 2, Mods::CTRL);
    assert_eq!(open::opened(), [] as [&str; 0]);
    close(session);
}

fn click_with(session: &mut Session, col: i32, row: i32, mods: Mods) {
    down(session, LEFT, col, row, mods);
    up(session, LEFT, col, row, mods);
}

#[test]
fn an_address_that_cannot_be_opened_is_a_notice() {
    let mut session = two_lines();
    print(&mut session, "\r\nhttps://example.com/x");
    open::opened();
    open::fail_next();
    click_with(&mut session, 5, 2, Mods::CTRL);
    assert_eq!(open::opened(), [] as [&str; 0]);
    assert!(notice(&mut session)[0].starts_with("Cannot open https://example.com/x"));
    close(session);
}

// The lines between panes.

#[test]
fn dragging_the_line_between_panes_moves_it() {
    let (mut session, _shells) = three_panes();
    assert_eq!(drawn(&mut session)[0], "0000000000|1111111111");
    down(&mut session, LEFT, 10, 2, NO_MODS);
    moved(&mut session, Some(LEFT), 8, 2, NO_MODS);
    assert_eq!(drawn(&mut session)[0], "00000000|111111111111");
    moved(&mut session, Some(LEFT), 6, 5, NO_MODS);
    assert_eq!(drawn(&mut session)[0], "000000|11111111111111");
    up(&mut session, LEFT, 6, 5, NO_MODS);
    // And the terminals have the sizes of their cells.
    assert_eq!(pane_of(&mut session, 0).terminal().size(), Size::new(6, 7));
    assert_eq!(pane_of(&mut session, 1).terminal().size(), Size::new(14, 3));
    // Nothing is marked, and nothing is reported.
    assert!(session.overlay().highlights.is_empty());
    // Once it is let go of it stays.
    moved(&mut session, None, 2, 2, NO_MODS);
    assert_eq!(drawn(&mut session)[0], "000000|11111111111111");
    close(session);
}

#[test]
fn a_line_between_panes_that_runs_across_moves_up_and_down() {
    let (mut session, _shells) = three_panes();
    assert_eq!(drawn(&mut session)[3], "0000000000|----------");
    down(&mut session, LEFT, 15, 3, NO_MODS);
    moved(&mut session, Some(LEFT), 15, 5, NO_MODS);
    up(&mut session, LEFT, 15, 5, NO_MODS);
    assert_eq!(drawn(&mut session)[5], "0000000000|----------");
    close(session);
}

#[test]
fn the_buttons_other_than_the_left_do_not_move_a_line() {
    let (mut session, _shells) = three_panes();
    let before = drawn(&mut session);
    down(&mut session, RIGHT, 10, 2, NO_MODS);
    moved(&mut session, Some(RIGHT), 6, 2, NO_MODS);
    up(&mut session, RIGHT, 6, 2, NO_MODS);
    assert_eq!(drawn(&mut session), before);
    close(session);
}

#[test]
fn the_pointer_is_an_arrow_over_a_line_between_panes_that_says_which_way_it_moves() {
    let (mut session, _shells) = three_panes();
    assert_eq!(
        session.pointer_shape(at(10, 2), NO_MODS),
        PointerShape::ResizeAcross
    );
    assert_eq!(
        session.pointer_shape(at(15, 3), NO_MODS),
        PointerShape::ResizeDown
    );
    // While the line is held it stays so, wherever the pointer goes.
    down(&mut session, LEFT, 10, 2, NO_MODS);
    moved(&mut session, Some(LEFT), 6, 2, NO_MODS);
    assert_eq!(
        session.pointer_shape(at(15, 0), NO_MODS),
        PointerShape::ResizeAcross
    );
    up(&mut session, LEFT, 6, 2, NO_MODS);
    // The line moved with the pointer, and is under it still; away from it is text.
    assert_eq!(
        session.pointer_shape(at(6, 2), NO_MODS),
        PointerShape::ResizeAcross
    );
    assert_eq!(session.pointer_shape(at(2, 2), NO_MODS), PointerShape::Text);
    assert_eq!(
        session.pointer_shape(at(10, 2), NO_MODS),
        PointerShape::Text
    );
    close(session);
}

// What the pointer looks like.

#[test]
fn the_pointer_is_an_i_beam_over_text_and_a_hand_over_an_address_with_ctrl_held() {
    let mut session = two_lines();
    print(&mut session, "\r\nhttps://example.com/x");
    assert_eq!(session.pointer_shape(at(5, 0), NO_MODS), PointerShape::Text);
    assert_eq!(session.pointer_shape(at(5, 2), NO_MODS), PointerShape::Text);
    assert_eq!(
        session.pointer_shape(at(5, 2), Mods::CTRL),
        PointerShape::Link
    );
    assert_eq!(
        session.pointer_shape(at(5, 0), Mods::CTRL),
        PointerShape::Text
    );
    // In the space around the grid, which is the nearest pane's.
    assert_eq!(
        session.pointer_shape(at(-1, 0), NO_MODS),
        PointerShape::Text
    );
    close(session);
}

#[test]
fn the_pointer_is_the_plain_arrow_over_a_program_that_has_the_mouse() {
    let mut session = two_lines();
    set_modes(&mut session, 0, CLICKS);
    assert_eq!(
        session.pointer_shape(at(5, 0), NO_MODS),
        PointerShape::Arrow
    );
    // Shift takes the mouse back, and with it the I-beam.
    assert_eq!(
        session.pointer_shape(at(5, 0), Mods::SHIFT),
        PointerShape::Text
    );
    close(session);
}

// The focus.

#[test]
fn programs_are_told_when_the_window_gains_and_loses_the_keyboard() {
    let (mut session, _shells) = three_panes();
    set_modes(&mut session, 0, "\x1b[?1004h");
    set_modes(&mut session, 2, "\x1b[?1004h");
    // The window has not told that it has it.
    session.focus_pane(PaneId(1));
    session.focus_pane(PaneId(2));
    assert_eq!(sent(&mut session), []);

    session.set_window_active(true);
    assert_eq!(sent(&mut session), [(2, "\x1b[I".to_owned())]);
    session.set_window_active(true);
    assert_eq!(sent(&mut session), []);
    session.set_window_active(false);
    assert_eq!(sent(&mut session), [(2, "\x1b[O".to_owned())]);
    close(session);
}

#[test]
fn programs_are_told_when_the_focus_moves_between_panes_while_the_window_has_the_keyboard() {
    let (mut session, _shells) = three_panes();
    set_modes(&mut session, 0, "\x1b[?1004h");
    set_modes(&mut session, 2, "\x1b[?1004h");
    session.set_window_active(true);
    sent(&mut session);

    // By a click, and by the keys that move the focus.
    click(&mut session, 3, 3);
    assert_eq!(
        sent(&mut session),
        [(2, "\x1b[O".to_owned()), (0, "\x1b[I".to_owned())]
    );
    // To a pane whose program asked for nothing: only the one that did is
    // told.
    session.execute(Command::FocusNextPane);
    assert_eq!(sent(&mut session), [(0, "\x1b[O".to_owned())]);
    session.execute(Command::FocusNextPane);
    assert_eq!(sent(&mut session), [(2, "\x1b[I".to_owned())]);

    // The same pane is not told again.
    session.focus_pane(PaneId(2));
    assert_eq!(sent(&mut session), []);
    // Nobody is while the window does not have the keyboard.
    session.set_window_active(false);
    sent(&mut session);
    session.focus_pane(PaneId(0));
    assert_eq!(sent(&mut session), []);
    close(session);
}

#[test]
fn nothing_stays_due_once_there_is_no_scrolling_left_to_do() {
    let mut session = scrolled_session();
    down(&mut session, LEFT, 2, 3, NO_MODS);
    moved(&mut session, Some(LEFT), 2, 30, NO_MODS);
    let due = session.due().expect("the view is to scroll");
    // The window grows, and the pointer is inside the pane that is made.
    resize(&mut session, Size::new(80, 40));
    session.mouse_tick(due);
    assert_eq!(
        session.due(),
        None,
        "the event loop would wake for it again"
    );
    up(&mut session, LEFT, 2, 30, NO_MODS);
    close(session);
}

#[test]
fn nothing_is_due_for_a_pointer_that_never_left_the_pane() {
    let mut session = scrolled_session();
    down(&mut session, LEFT, 2, 3, NO_MODS);
    moved(&mut session, Some(LEFT), 9, 5, NO_MODS);
    assert_eq!(session.due(), None);
    session.mouse_tick(Instant::now() + Duration::from_secs(60));
    assert_eq!(top_row(&session), "line-77");
    up(&mut session, LEFT, 9, 5, NO_MODS);
    close(session);
}

#[test]
fn selecting_all_and_forgetting_the_scrollback_drop_what_is_marked() {
    let mut session = two_lines();
    drag(&mut session, (0, 0), (4, 0));
    assert_eq!(session.overlay().highlights, [selected(0, 0..=4)]);
    session.execute(Command::SelectAll);
    // One selection at a time: the one of visual mode, and not the other.
    assert_eq!(session.mode(), Mode::Visual);
    assert!(!session.overlay().highlights.contains(&selected(0, 0..=4)));
    session.execute(Command::EnterMode(Mode::Insert));

    drag(&mut session, (0, 0), (4, 0));
    session.execute(Command::ClearScrollback);
    assert!(session.overlay().highlights.is_empty());
    clipboard::set_text("kept").unwrap();
    session.execute(Command::Copy);
    assert_eq!(clipboard(), "kept");
    close(session);
}
