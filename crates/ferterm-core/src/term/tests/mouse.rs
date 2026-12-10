use super::*;
use crate::{Mods, MouseButton, MouseEvent, MouseKind, MouseReporting};

const NONE: Mods = Mods::empty();
const SHIFT: Mods = Mods::SHIFT;
const CTRL: Mods = Mods::CTRL;
const ALT: Mods = Mods::ALT;

const LEFT: MouseButton = MouseButton::Left;
const MIDDLE: MouseButton = MouseButton::Middle;
const RIGHT: MouseButton = MouseButton::Right;

const CLICKS: &str = "\x1b[?1000h";
const SGR: &str = "\x1b[?1006h";
const URXVT: &str = "\x1b[?1015h";

fn event(kind: MouseKind, col: u16, row: u16, mods: Mods) -> MouseEvent {
    MouseEvent {
        kind,
        col,
        row,
        mods,
    }
}

/// A terminal wide and tall enough to have cells that the original encoding
/// cannot name, which has received `input`.
fn big(input: &str) -> Terminal {
    fed(300, 250, input)
}

/// What a terminal that has received `input` sends for a press of the left
/// button at the given cell.
fn press(input: &str, col: u16, row: u16) -> Vec<u8> {
    big(input).encode_mouse(event(MouseKind::Press(LEFT), col, row, NONE))
}

/// What a terminal that has received `input` sends for an event at the top
/// left.
fn sent(input: &str, kind: MouseKind, mods: Mods) -> Vec<u8> {
    big(input).encode_mouse(event(kind, 0, 0, mods))
}

#[test]
fn the_mouse_is_the_terminals_until_a_program_asks() {
    let term = term(80, 24);
    assert_eq!(term.mouse_reporting(), MouseReporting::Off);
    assert_eq!(
        term.encode_mouse(event(MouseKind::Press(LEFT), 3, 4, NONE)),
        b""
    );
}

#[test]
fn each_mode_asks_for_its_own_level() {
    let reporting = |input: &str| fed(80, 24, input).mouse_reporting();
    assert_eq!(reporting("\x1b[?9h"), MouseReporting::Presses);
    assert_eq!(reporting("\x1b[?1000h"), MouseReporting::Clicks);
    assert_eq!(reporting("\x1b[?1002h"), MouseReporting::Drags);
    assert_eq!(reporting("\x1b[?1003h"), MouseReporting::Motion);
    // The mode must be the private one, and a mode of its own.
    assert_eq!(reporting("\x1b[1000h"), MouseReporting::Off);
    assert_eq!(reporting("\x1b[?1001h"), MouseReporting::Off);
    assert_eq!(
        reporting("\x1b[?1005h\x1b[?1006h\x1b[?1015h"),
        MouseReporting::Off
    );
}

#[test]
fn a_program_can_stop_asking() {
    for mode in [9, 1000, 1002, 1003] {
        let term = fed(80, 24, &format!("\x1b[?{mode}h\x1b[?{mode}l"));
        assert_eq!(term.mouse_reporting(), MouseReporting::Off, "mode {mode}");
    }
}

#[test]
fn modes_can_be_set_together_in_one_sequence() {
    let term = fed(80, 24, "\x1b[?1000;1006h");
    assert_eq!(term.mouse_reporting(), MouseReporting::Clicks);
    assert_eq!(
        term.encode_mouse(event(MouseKind::Press(LEFT), 0, 0, NONE)),
        b"\x1b[<0;1;1M"
    );
}

#[test]
fn the_most_that_was_asked_for_counts_and_what_was_asked_before_comes_back() {
    let mut term = fed(80, 24, "\x1b[?1000h\x1b[?1003h");
    assert_eq!(term.mouse_reporting(), MouseReporting::Motion);
    term.advance(b"\x1b[?1002h");
    assert_eq!(term.mouse_reporting(), MouseReporting::Motion);
    term.advance(b"\x1b[?1003l");
    assert_eq!(term.mouse_reporting(), MouseReporting::Drags);
    term.advance(b"\x1b[?1002l");
    assert_eq!(term.mouse_reporting(), MouseReporting::Clicks);
    term.advance(b"\x1b[?9h\x1b[?1000l");
    assert_eq!(term.mouse_reporting(), MouseReporting::Presses);
    term.advance(b"\x1b[?9l");
    assert_eq!(term.mouse_reporting(), MouseReporting::Off);
}

#[test]
fn levels_of_reporting_can_be_compared() {
    assert!(MouseReporting::Off < MouseReporting::Presses);
    assert!(MouseReporting::Presses < MouseReporting::Clicks);
    assert!(MouseReporting::Clicks < MouseReporting::Drags);
    assert!(MouseReporting::Drags < MouseReporting::Motion);
}

#[test]
fn the_original_encoding_adds_32_to_the_button_and_to_the_place_counted_from_one() {
    assert_eq!(press(CLICKS, 0, 0), b"\x1b[M !!");
    assert_eq!(press(CLICKS, 4, 9), b"\x1b[M %*");
    let middle = big(CLICKS).encode_mouse(event(MouseKind::Press(MIDDLE), 0, 0, NONE));
    assert_eq!(middle, b"\x1b[M!!!");
    let right = big(CLICKS).encode_mouse(event(MouseKind::Press(RIGHT), 0, 0, NONE));
    assert_eq!(right, b"\x1b[M\"!!");
}

#[test]
fn in_the_original_encoding_a_release_is_button_3_whichever_button_it_was() {
    for button in [LEFT, MIDDLE, RIGHT] {
        assert_eq!(
            sent(CLICKS, MouseKind::Release(button), NONE),
            b"\x1b[M#!!",
            "{button:?}"
        );
    }
}

#[test]
fn modifiers_add_4_8_and_16_to_the_button() {
    let with = |mods: Mods| sent(CLICKS, MouseKind::Press(LEFT), mods);
    assert_eq!(with(SHIFT), [0x1b, b'[', b'M', 32 + 4, 33, 33]);
    assert_eq!(with(ALT), [0x1b, b'[', b'M', 32 + 8, 33, 33]);
    assert_eq!(with(CTRL), [0x1b, b'[', b'M', 32 + 16, 33, 33]);
    assert_eq!(
        with(SHIFT | ALT | CTRL),
        [0x1b, b'[', b'M', 32 + 28, 33, 33]
    );
    assert_eq!(
        sent(CLICKS, MouseKind::Release(RIGHT), CTRL),
        [0x1b, b'[', b'M', 32 + 3 + 16, 33, 33]
    );
}

#[test]
fn motion_adds_32_and_motion_with_no_button_is_button_3() {
    let drag = sent("\x1b[?1002h", MouseKind::Motion(Some(LEFT)), NONE);
    assert_eq!(drag, [0x1b, b'[', b'M', 32 + 32, 33, 33]);
    let drag = sent("\x1b[?1002h", MouseKind::Motion(Some(RIGHT)), NONE);
    assert_eq!(drag, [0x1b, b'[', b'M', 32 + 34, 33, 33]);
    let moved = sent("\x1b[?1003h", MouseKind::Motion(None), NONE);
    assert_eq!(moved, [0x1b, b'[', b'M', 32 + 35, 33, 33]);
}

#[test]
fn the_wheel_is_buttons_4_to_7() {
    let wheel = |kind| sent(CLICKS, kind, NONE);
    assert_eq!(
        wheel(MouseKind::WheelUp),
        [0x1b, b'[', b'M', 32 + 64, 33, 33]
    );
    assert_eq!(
        wheel(MouseKind::WheelDown),
        [0x1b, b'[', b'M', 32 + 65, 33, 33]
    );
    assert_eq!(
        wheel(MouseKind::WheelLeft),
        [0x1b, b'[', b'M', 32 + 66, 33, 33]
    );
    assert_eq!(
        wheel(MouseKind::WheelRight),
        [0x1b, b'[', b'M', 32 + 67, 33, 33]
    );
    assert_eq!(
        sent(CLICKS, MouseKind::WheelUp, CTRL),
        [0x1b, b'[', b'M', 32 + 64 + 16, 33, 33]
    );
}

#[test]
fn the_original_encoding_cannot_name_a_place_past_the_223rd_column_or_row() {
    // The 223rd is the last that 32 and the number can make a byte of.
    assert_eq!(press(CLICKS, 222, 0), [0x1b, b'[', b'M', 32, 255, 33]);
    assert_eq!(press(CLICKS, 0, 222), [0x1b, b'[', b'M', 32, 33, 255]);
    assert_eq!(press(CLICKS, 222, 222), [0x1b, b'[', b'M', 32, 255, 255]);
    assert_eq!(press(CLICKS, 223, 0), b"");
    assert_eq!(press(CLICKS, 0, 223), b"");
    assert_eq!(press(CLICKS, 299, 249), b"");
}

#[test]
fn the_sgr_encoding_writes_the_button_and_place_in_decimal() {
    let input = format!("{CLICKS}{SGR}");
    assert_eq!(press(&input, 0, 0), b"\x1b[<0;1;1M");
    assert_eq!(press(&input, 4, 9), b"\x1b[<0;5;10M");
    assert_eq!(press(&input, 299, 249), b"\x1b[<0;300;250M");
    let middle = big(&input).encode_mouse(event(MouseKind::Press(MIDDLE), 1, 2, NONE));
    assert_eq!(middle, b"\x1b[<1;2;3M");
    let right = big(&input).encode_mouse(event(MouseKind::Press(RIGHT), 1, 2, NONE));
    assert_eq!(right, b"\x1b[<2;2;3M");
}

#[test]
fn the_sgr_encoding_says_which_button_came_up() {
    let input = format!("{CLICKS}{SGR}");
    let release = |button, mods| sent(&input, MouseKind::Release(button), mods);
    assert_eq!(release(LEFT, NONE), b"\x1b[<0;1;1m");
    assert_eq!(release(MIDDLE, NONE), b"\x1b[<1;1;1m");
    assert_eq!(release(RIGHT, NONE), b"\x1b[<2;1;1m");
    assert_eq!(release(RIGHT, CTRL), b"\x1b[<18;1;1m");
}

#[test]
fn the_sgr_encoding_has_modifiers_motion_and_the_wheel() {
    let input = format!("\x1b[?1003h{SGR}");
    let event = |kind, mods| sent(&input, kind, mods);
    assert_eq!(event(MouseKind::Press(LEFT), SHIFT), b"\x1b[<4;1;1M");
    assert_eq!(event(MouseKind::Press(LEFT), ALT), b"\x1b[<8;1;1M");
    assert_eq!(
        event(MouseKind::Press(MIDDLE), SHIFT | ALT | CTRL),
        b"\x1b[<29;1;1M"
    );
    assert_eq!(event(MouseKind::Motion(Some(LEFT)), NONE), b"\x1b[<32;1;1M");
    assert_eq!(
        event(MouseKind::Motion(Some(RIGHT)), CTRL),
        b"\x1b[<50;1;1M"
    );
    assert_eq!(event(MouseKind::Motion(None), NONE), b"\x1b[<35;1;1M");
    assert_eq!(event(MouseKind::WheelUp, NONE), b"\x1b[<64;1;1M");
    assert_eq!(event(MouseKind::WheelDown, NONE), b"\x1b[<65;1;1M");
    assert_eq!(event(MouseKind::WheelLeft, NONE), b"\x1b[<66;1;1M");
    assert_eq!(event(MouseKind::WheelRight, NONE), b"\x1b[<67;1;1M");
    assert_eq!(event(MouseKind::WheelDown, SHIFT), b"\x1b[<69;1;1M");
}

#[test]
fn the_urxvt_encoding_writes_the_original_button_and_the_place_in_decimal() {
    let input = format!("{CLICKS}{URXVT}");
    assert_eq!(press(&input, 0, 0), b"\x1b[32;1;1M");
    assert_eq!(press(&input, 299, 249), b"\x1b[32;300;250M");
    assert_eq!(
        sent(&input, MouseKind::Release(RIGHT), NONE),
        b"\x1b[35;1;1M"
    );
    assert_eq!(sent(&input, MouseKind::Press(RIGHT), CTRL), b"\x1b[50;1;1M");
    assert_eq!(sent(&input, MouseKind::WheelUp, NONE), b"\x1b[96;1;1M");
}

#[test]
fn sgr_wins_over_urxvt_and_over_the_original_whatever_the_order() {
    let sgr_first = format!("{CLICKS}{SGR}{URXVT}");
    let urxvt_first = format!("{CLICKS}{URXVT}{SGR}");
    assert_eq!(press(&sgr_first, 0, 0), b"\x1b[<0;1;1M");
    assert_eq!(press(&urxvt_first, 0, 0), b"\x1b[<0;1;1M");

    // Turning one off leaves what is under it.
    let mut term = fed(80, 24, &sgr_first);
    let left_press = event(MouseKind::Press(LEFT), 0, 0, NONE);
    term.advance(b"\x1b[?1006l");
    assert_eq!(term.encode_mouse(left_press), b"\x1b[32;1;1M");
    term.advance(b"\x1b[?1015l");
    assert_eq!(term.encode_mouse(left_press), b"\x1b[M !!");
}

#[test]
fn an_encoding_asks_for_no_reporting() {
    let mut term = fed(80, 24, "\x1b[?1006h\x1b[?1015h");
    assert_eq!(term.mouse_reporting(), MouseReporting::Off);
    assert_eq!(
        term.encode_mouse(event(MouseKind::Press(LEFT), 0, 0, NONE)),
        b""
    );

    term.advance(b"\x1b[?1000h");
    assert_eq!(
        term.encode_mouse(event(MouseKind::Press(LEFT), 0, 0, NONE)),
        b"\x1b[<0;1;1M"
    );
}

/// Every event that there is, at the top left, with no modifiers.
fn every_kind() -> Vec<MouseKind> {
    let mut kinds = vec![
        MouseKind::Motion(None),
        MouseKind::WheelUp,
        MouseKind::WheelDown,
        MouseKind::WheelLeft,
        MouseKind::WheelRight,
    ];
    for button in [LEFT, MIDDLE, RIGHT] {
        kinds.push(MouseKind::Press(button));
        kinds.push(MouseKind::Release(button));
        kinds.push(MouseKind::Motion(Some(button)));
    }
    kinds
}

/// Which of the events of `every_kind` are told of to a program that set the
/// modes of `input`.
fn reported(input: &str) -> Vec<MouseKind> {
    let term = big(input);
    every_kind()
        .into_iter()
        .filter(|&kind| !term.encode_mouse(event(kind, 0, 0, NONE)).is_empty())
        .collect()
}

#[test]
fn a_program_that_asked_for_no_reporting_is_told_of_nothing() {
    assert_eq!(reported(""), []);
    assert_eq!(reported(&format!("{SGR}{URXVT}")), []);
}

#[test]
fn presses_are_all_that_the_oldest_mode_reports() {
    assert_eq!(
        reported("\x1b[?9h"),
        [
            MouseKind::Press(LEFT),
            MouseKind::Press(MIDDLE),
            MouseKind::Press(RIGHT)
        ]
    );
}

#[test]
fn the_oldest_mode_knows_nothing_of_modifiers() {
    let presses = |mods| sent("\x1b[?9h", MouseKind::Press(LEFT), mods);
    assert_eq!(presses(NONE), b"\x1b[M !!");
    assert_eq!(presses(SHIFT | ALT | CTRL), b"\x1b[M !!");
    assert_eq!(
        sent(&format!("\x1b[?9h{SGR}"), MouseKind::Press(RIGHT), CTRL),
        b"\x1b[<2;1;1M"
    );
}

#[test]
fn clicks_are_presses_releases_and_the_wheel() {
    let told = reported(CLICKS);
    assert_eq!(told.len(), 3 + 3 + 4);
    assert!(told.contains(&MouseKind::Press(MIDDLE)));
    assert!(told.contains(&MouseKind::Release(RIGHT)));
    assert!(told.contains(&MouseKind::WheelLeft));
    assert!(
        told.iter()
            .all(|kind| !matches!(kind, MouseKind::Motion(_)))
    );
}

#[test]
fn drags_are_clicks_and_motion_with_a_button_held() {
    let told = reported("\x1b[?1002h");
    assert_eq!(told.len(), 3 + 3 + 4 + 3);
    assert!(told.contains(&MouseKind::Motion(Some(LEFT))));
    assert!(told.contains(&MouseKind::Motion(Some(MIDDLE))));
    assert!(!told.contains(&MouseKind::Motion(None)));
}

#[test]
fn all_motion_is_every_event() {
    assert_eq!(reported("\x1b[?1003h").len(), every_kind().len());
}

#[test]
fn super_keeps_an_event_from_the_program() {
    let sgr_clicks = format!("{CLICKS}{SGR}");
    for input in ["\x1b[?9h", CLICKS, "\x1b[?1003h", &sgr_clicks] {
        for kind in every_kind() {
            assert_eq!(sent(input, kind, Mods::SUPER), b"");
            assert_eq!(sent(input, kind, Mods::SUPER | SHIFT), b"");
        }
    }
}

#[test]
fn a_cell_off_the_screen_is_taken_for_the_nearest_one_on_it() {
    let term = fed(80, 24, &format!("{CLICKS}{SGR}"));
    let press = |col, row| term.encode_mouse(event(MouseKind::Press(LEFT), col, row, NONE));
    assert_eq!(press(79, 23), b"\x1b[<0;80;24M");
    assert_eq!(press(80, 24), b"\x1b[<0;80;24M");
    assert_eq!(press(500, 3), b"\x1b[<0;80;4M");
    assert_eq!(press(u16::MAX, u16::MAX), b"\x1b[<0;80;24M");

    // The original encoding gets the nearest cell too, which it can name.
    let term = fed(300, 24, CLICKS);
    let press = |col| term.encode_mouse(event(MouseKind::Press(LEFT), col, 0, NONE));
    assert_eq!(press(299), b"");
    let term = fed(100, 24, CLICKS);
    let press = |col| term.encode_mouse(event(MouseKind::Press(LEFT), col, 0, NONE));
    assert_eq!(press(u16::MAX), [0x1b, b'[', b'M', 32, 32 + 100, 33]);
}

#[test]
fn the_places_follow_the_size_of_the_screen() {
    let mut term = fed(80, 24, &format!("{CLICKS}{SGR}"));
    term.resize(crate::Size::new(10, 5));
    let press = |col, row| term.encode_mouse(event(MouseKind::Press(LEFT), col, row, NONE));
    assert_eq!(press(79, 23), b"\x1b[<0;10;5M");
}

#[test]
fn a_full_reset_stops_the_reporting_in_every_form() {
    let mut term = fed(
        80,
        24,
        "\x1b[?1000h\x1b[?1002h\x1b[?1003h\x1b[?9h\x1b[?1006h\x1b[?1015h",
    );
    assert_eq!(term.mouse_reporting(), MouseReporting::Motion);
    term.advance(b"\x1bc");
    assert_eq!(term.mouse_reporting(), MouseReporting::Off);

    // The forms are gone with it: the original one is used again.
    term.advance(CLICKS.as_bytes());
    assert_eq!(
        term.encode_mouse(event(MouseKind::Press(LEFT), 0, 0, NONE)),
        b"\x1b[M !!"
    );
}

#[test]
fn the_mouse_modes_belong_to_neither_screen() {
    let mut term = fed(80, 24, &format!("{CLICKS}{SGR}"));
    term.advance(b"\x1b[?1049h");
    assert_eq!(term.mouse_reporting(), MouseReporting::Clicks);
    term.advance(b"\x1b[?1049l");
    assert_eq!(term.mouse_reporting(), MouseReporting::Clicks);
}

#[test]
fn modes_set_in_pieces_are_set_once_the_sequence_is_complete() {
    let mut term = term(80, 24);
    term.advance(b"\x1b[?10");
    assert_eq!(term.mouse_reporting(), MouseReporting::Off);
    term.advance(b"00");
    assert_eq!(term.mouse_reporting(), MouseReporting::Off);
    term.advance(b"h");
    assert_eq!(term.mouse_reporting(), MouseReporting::Clicks);
}

#[test]
fn asking_for_the_mouse_prints_nothing_and_is_not_answered() {
    let mut term = fed(80, 24, "ab");
    term.advance(b"\x1b[?1000h\x1b[?1006h\x1b[?1003h\x1b[?1002l");
    assert_eq!(lines(&term)[0], "ab");
    assert_eq!(at(&term), (2, 0));
    assert_eq!(term.take_replies(), b"");
}
