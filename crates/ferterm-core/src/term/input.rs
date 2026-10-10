//! What the keyboard and the clipboard send to the child process, following
//! the conventions of xterm.

use crate::{Key, Mods};

const ESC: u8 = 0x1b;

/// The bytes a key press sends. `application_cursor_keys` is the mode the
/// child sets to get the other form of the arrow, Home and End keys. Empty
/// for a key that sends nothing.
pub(super) fn encode_key(key: Key, mods: Mods, application_cursor_keys: bool) -> Vec<u8> {
    let mut out = Vec::new();
    // Combinations with the Super key belong to the system and the
    // application around the terminal, never to the child.
    if mods.contains(Mods::SUPER) {
        return out;
    }
    let ctrl = mods.contains(Mods::CTRL);
    match key {
        // The character arrives with Shift already applied. Ctrl turns it
        // into a control character where there is one, and is ignored where
        // there is none.
        Key::Char(c) => match control_code(c).filter(|_| ctrl) {
            Some(code) => plain_key(&mut out, mods, &[code]),
            None => plain_key(&mut out, mods, c.encode_utf8(&mut [0; 4]).as_bytes()),
        },
        Key::Enter => plain_key(&mut out, mods, b"\r"),
        Key::Tab if mods.contains(Mods::SHIFT) => plain_key(&mut out, mods, b"\x1b[Z"),
        Key::Tab => plain_key(&mut out, mods, b"\t"),
        Key::Backspace if ctrl => plain_key(&mut out, mods, b"\x08"),
        Key::Backspace => plain_key(&mut out, mods, b"\x7f"),
        Key::Escape => plain_key(&mut out, mods, b"\x1b"),
        Key::Up => letter_key(&mut out, mods, b'A', application_cursor_keys),
        Key::Down => letter_key(&mut out, mods, b'B', application_cursor_keys),
        Key::Right => letter_key(&mut out, mods, b'C', application_cursor_keys),
        Key::Left => letter_key(&mut out, mods, b'D', application_cursor_keys),
        Key::Home => letter_key(&mut out, mods, b'H', application_cursor_keys),
        Key::End => letter_key(&mut out, mods, b'F', application_cursor_keys),
        Key::Insert => number_key(&mut out, mods, 2),
        Key::Delete => number_key(&mut out, mods, 3),
        Key::PageUp => number_key(&mut out, mods, 5),
        Key::PageDown => number_key(&mut out, mods, 6),
        // F1 to F4 always use the form that application mode gives the
        // cursor keys.
        Key::F(1) => letter_key(&mut out, mods, b'P', true),
        Key::F(2) => letter_key(&mut out, mods, b'Q', true),
        Key::F(3) => letter_key(&mut out, mods, b'R', true),
        Key::F(4) => letter_key(&mut out, mods, b'S', true),
        Key::F(n) => {
            if let Some(&number) = usize::from(n)
                .checked_sub(5)
                .and_then(|index| FUNCTION_KEY_NUMBERS.get(index))
            {
                number_key(&mut out, mods, number);
            }
        }
    }
    out
}

/// The numbers that F5 to F20 send. The gaps are historical.
const FUNCTION_KEY_NUMBERS: [u8; 16] = [
    15, 17, 18, 19, 20, 21, 23, 24, 25, 26, 28, 29, 31, 32, 33, 34,
];

/// A key that sends `bytes` as they are, after an escape when Alt is held.
fn plain_key(out: &mut Vec<u8>, mods: Mods, bytes: &[u8]) {
    if mods.contains(Mods::ALT) {
        out.push(ESC);
    }
    out.extend_from_slice(bytes);
}

/// A key named by a final letter: `ESC [ letter`, or `ESC O letter` when
/// `application` is set. With modifiers it is `ESC [ 1 ; modifiers letter` in
/// either case.
fn letter_key(out: &mut Vec<u8>, mods: Mods, letter: u8, application: bool) {
    match modifier_code(mods) {
        Some(code) => out.extend_from_slice(&[ESC, b'[', b'1', b';', code, letter]),
        None if application => out.extend_from_slice(&[ESC, b'O', letter]),
        None => out.extend_from_slice(&[ESC, b'[', letter]),
    }
}

/// A key named by a number: `ESC [ number ~`, or with modifiers
/// `ESC [ number ; modifiers ~`.
fn number_key(out: &mut Vec<u8>, mods: Mods, number: u8) {
    out.extend_from_slice(b"\x1b[");
    out.extend_from_slice(number.to_string().as_bytes());
    if let Some(code) = modifier_code(mods) {
        out.extend_from_slice(&[b';', code]);
    }
    out.push(b'~');
}

/// The digit that stands for the modifiers held, or `None` when none is: one
/// more than the sum of 1 for Shift, 2 for Alt and 4 for Ctrl.
fn modifier_code(mods: Mods) -> Option<u8> {
    let mut bits = 0;
    for (modifier, bit) in [(Mods::SHIFT, 1), (Mods::ALT, 2), (Mods::CTRL, 4)] {
        if mods.contains(modifier) {
            bits |= bit;
        }
    }
    (bits != 0).then_some(b'1' + bits)
}

/// The control character that Ctrl makes of `c`, if it makes one.
fn control_code(c: char) -> Option<u8> {
    match c {
        // Ctrl keeps the low five bits: `a` and `A` both give 0x01.
        '@'..='~' => Some(c as u8 & 0x1f),
        ' ' | '2' => Some(0x00),
        '3'..='7' => Some(c as u8 - b'3' + 0x1b),
        '/' => Some(0x1f),
        '8' | '?' => Some(0x7f),
        _ => None,
    }
}

/// The bytes that pasting `text` sends. Line breaks of every kind become
/// carriage returns, which is what the Enter key sends. With `bracketed` set,
/// the text goes between the markers that tell the child it was pasted.
///
/// The marker that ends a paste never occurs in what is sent between the
/// markers, so the text cannot pretend that the paste is over and have its
/// remainder taken for typed input.
pub(super) fn encode_paste(text: &str, bracketed: bool) -> Vec<u8> {
    const START: &[u8] = b"\x1b[200~";
    const END: &[u8] = b"\x1b[201~";

    let mut out = Vec::with_capacity(text.len() + START.len() + END.len());
    if bracketed {
        out.extend_from_slice(START);
    }
    let body = out.len();
    let mut after_carriage_return = false;
    for &byte in text.as_bytes() {
        match byte {
            b'\n' if after_carriage_return => {}
            b'\n' => out.push(b'\r'),
            _ => out.push(byte),
        }
        after_carriage_return = byte == b'\r';
        // Checking after every byte also catches an end marker that only
        // comes together once another one has been taken out of its middle.
        if out[body..].ends_with(END) {
            out.truncate(out.len() - END.len());
        }
    }
    if bracketed {
        out.extend_from_slice(END);
    }
    out
}
