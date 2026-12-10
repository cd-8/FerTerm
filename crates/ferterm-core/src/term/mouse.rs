//! What the mouse sends to the child process when the child asked to be told
//! of it, following the conventions of xterm.

use crate::{Mods, MouseButton, MouseEvent, MouseKind, MouseReporting, Size};

const ESC: u8 = 0x1b;

/// The most columns or rows that the legacy encoding can name: each is sent as
/// one byte that is 32 more than the number, counted from one.
const LEGACY_LIMIT: usize = 255 - 32;

/// What the legacy and urxvt encodings send for a button that came up,
/// whichever it was, and for motion with no button held.
const NO_BUTTON: u8 = 3;

/// A mouse switch the child can turn on and off.
#[derive(Clone, Copy, Debug)]
pub(super) enum MouseMode {
    /// Button presses are reported (mode 9).
    Presses,
    /// Presses and releases are reported (mode 1000).
    Clicks,
    /// Motion with a button held is reported too (mode 1002).
    Drags,
    /// All motion is reported too (mode 1003).
    Motion,
    /// Reports are written as `ESC [ < button ; column ; row` and `M` or
    /// `m` (mode 1006).
    Sgr,
    /// Reports are written as `ESC [ button ; column ; row M` (mode 1015).
    Urxvt,
}

/// Which mouse switches the child has turned on.
///
/// Each switch is its own, as in other terminals. The highest level of
/// reporting that is on is the one that counts, so turning off a level that
/// was turned on later falls back to the one under it. Likewise the most
/// capable encoding that is on is the one used.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct MouseModes {
    on: [bool; 6],
}

impl MouseModes {
    pub fn set(&mut self, mode: MouseMode, on: bool) {
        self.on[mode as usize] = on;
    }

    fn is_on(&self, mode: MouseMode) -> bool {
        self.on[mode as usize]
    }

    pub fn reporting(&self) -> MouseReporting {
        [
            (MouseMode::Motion, MouseReporting::Motion),
            (MouseMode::Drags, MouseReporting::Drags),
            (MouseMode::Clicks, MouseReporting::Clicks),
            (MouseMode::Presses, MouseReporting::Presses),
        ]
        .into_iter()
        .find(|&(mode, _)| self.is_on(mode))
        .map_or(MouseReporting::Off, |(_, reporting)| reporting)
    }

    fn encoding(&self) -> Encoding {
        if self.is_on(MouseMode::Sgr) {
            Encoding::Sgr
        } else if self.is_on(MouseMode::Urxvt) {
            Encoding::Urxvt
        } else {
            Encoding::Legacy
        }
    }
}

/// How a report names the button and the place.
#[derive(Clone, Copy, Debug)]
enum Encoding {
    /// `ESC [ M` and three bytes that are 32 more than the button and than
    /// the column and the row, counted from one. A release does not say which
    /// button.
    Legacy,
    /// `ESC [ button ; column ; row M`, in decimal, with the button as in
    /// `Legacy`, 32 more.
    Urxvt,
    /// `ESC [ < button ; column ; row`, in decimal, ended by `M`, or by `m`
    /// for a release, which then says which button.
    Sgr,
}

/// The bytes that tell the child of `event`, on a screen of `size`. Empty
/// when the modes the child set do not report such an event, and when the
/// place cannot be written in the encoding it uses.
pub(super) fn encode_mouse(event: MouseEvent, modes: MouseModes, size: Size) -> Vec<u8> {
    let reporting = modes.reporting();
    // Combinations with the Super key belong to the system and the
    // application around the terminal, never to the child.
    if event.mods.contains(Mods::SUPER) || !is_reported(reporting, event.kind) {
        return Vec::new();
    }

    let (button, released) = button_code(event.kind);
    // The place is as far on the screen as it can be, so a pointer dragged
    // out of the window reports the cell at its edge.
    let col = usize::from(event.col.min(size.cols.saturating_sub(1))) + 1;
    let row = usize::from(event.row.min(size.rows.saturating_sub(1))) + 1;
    // The oldest mode, in which only presses are reported, knows nothing of
    // modifiers.
    let modifiers = if reporting > MouseReporting::Presses {
        modifier_bits(event.mods)
    } else {
        0
    };

    match modes.encoding() {
        Encoding::Sgr => {
            let last = if released { 'm' } else { 'M' };
            format!("\x1b[<{};{col};{row}{last}", button + modifiers).into_bytes()
        }
        Encoding::Urxvt => {
            let button = if released { NO_BUTTON } else { button };
            format!("\x1b[{};{col};{row}M", 32 + button + modifiers).into_bytes()
        }
        Encoding::Legacy => {
            if col > LEGACY_LIMIT || row > LEGACY_LIMIT {
                return Vec::new();
            }
            let button = if released { NO_BUTTON } else { button };
            // The limit above keeps these within a byte.
            vec![
                ESC,
                b'[',
                b'M',
                32 + button + modifiers,
                32 + col as u8,
                32 + row as u8,
            ]
        }
    }
}

/// Whether a child that asked for `reporting` is told of an event of `kind`.
fn is_reported(reporting: MouseReporting, kind: MouseKind) -> bool {
    let needed = match kind {
        MouseKind::Press(_) => MouseReporting::Presses,
        MouseKind::Release(_)
        | MouseKind::WheelUp
        | MouseKind::WheelDown
        | MouseKind::WheelLeft
        | MouseKind::WheelRight => MouseReporting::Clicks,
        MouseKind::Motion(Some(_)) => MouseReporting::Drags,
        MouseKind::Motion(None) => MouseReporting::Motion,
    };
    reporting >= needed
}

/// The number that names what happened, before modifiers are added, and
/// whether it was a release.
fn button_code(kind: MouseKind) -> (u8, bool) {
    /// Added for a pointer that moved.
    const MOTION: u8 = 32;
    /// Added for the wheel, which counts as buttons 4 to 7.
    const WHEEL: u8 = 64;
    let button = |button| match button {
        MouseButton::Left => 0,
        MouseButton::Middle => 1,
        MouseButton::Right => 2,
    };
    match kind {
        MouseKind::Press(pressed) => (button(pressed), false),
        MouseKind::Release(released) => (button(released), true),
        MouseKind::Motion(held) => (MOTION + held.map_or(NO_BUTTON, button), false),
        MouseKind::WheelUp => (WHEEL, false),
        MouseKind::WheelDown => (WHEEL + 1, false),
        MouseKind::WheelLeft => (WHEEL + 2, false),
        MouseKind::WheelRight => (WHEEL + 3, false),
    }
}

/// What the modifiers held add to the number that names the button: 4 for
/// Shift, 8 for Alt and 16 for Ctrl.
fn modifier_bits(mods: Mods) -> u8 {
    [(Mods::SHIFT, 4), (Mods::ALT, 8), (Mods::CTRL, 16)]
        .into_iter()
        .filter(|&(modifier, _)| mods.contains(modifier))
        .map(|(_, bits)| bits)
        .sum()
}
