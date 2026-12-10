//! What the text of some operating system commands says: where the shell is,
//! and how far along its work is.
//!
//! The text is the child's, and is believed no further than it is checked
//! here. Each function gives `None` for text that does not say what it should,
//! and the report is then ignored.

use super::ProgressState;

/// The path in the URL of a working directory report (OSC 7), as the URL
/// gives it, percent-decoded: `file://host/C:/Users/me` is `/C:/Users/me`.
/// Turning that into a path of the system is for whoever uses it.
///
/// `parts` is the text after the command number. It was split wherever it
/// contains the parameter separator, which a path may well contain, so the
/// parts are put together again.
pub(super) fn file_url_path(parts: &[&[u8]]) -> Option<String> {
    let url = parts.join(&b';');
    let rest = after_prefix(&url, b"file://")?;
    // The host may be empty, and goes on until the path begins.
    let path = &rest[rest.iter().position(|&byte| byte == b'/')?..];
    directory(percent_decoded(path))
}

/// The directory of a working directory report in the form of ConEmu and
/// Windows Terminal (OSC 9;9): a path as it is on Windows, with or without
/// quotes around it.
pub(super) fn quoted_path(parts: &[&[u8]]) -> Option<String> {
    let text = parts.join(&b';');
    let path = match text.as_slice() {
        [b'"', inside @ .., b'"'] => inside,
        unquoted => unquoted,
    };
    directory(path.to_vec())
}

/// A path that is worth keeping as a working directory: not empty, text, and
/// with no control characters. Those could end up on a line that is not only
/// to be shown, or take a place in what is shown that is not theirs.
fn directory(bytes: Vec<u8>) -> Option<String> {
    let path = String::from_utf8(bytes).ok()?;
    (!path.is_empty() && !path.chars().any(char::is_control)).then_some(path)
}

/// `text` with every `%` and the two hexadecimal digits after it taken for the
/// byte that they stand for. A `%` without two such digits is only a `%`.
fn percent_decoded(text: &[u8]) -> Vec<u8> {
    let mut decoded = Vec::with_capacity(text.len());
    let mut rest = text;
    while let Some((&byte, tail)) = rest.split_first() {
        rest = tail;
        if byte == b'%'
            && let [high, low, ..] = *rest
            && let (Some(high), Some(low)) = (hex_digit(high), hex_digit(low))
        {
            decoded.push(high << 4 | low);
            rest = &rest[2..];
        } else {
            decoded.push(byte);
        }
    }
    decoded
}

fn hex_digit(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

/// What a progress report (OSC 9;4) says: the state, with `None` for taking
/// the indication away, and the percent, which is zero when the report left it
/// out, and never more than 100 here.
///
/// `parts` is the text after the command number: `state` and `percent`,
/// separated by the parameter separator. A state that is not one of the five
/// numbers, and a state or percent that is not a number, make the report not
/// understood.
pub(super) fn progress(parts: &[&[u8]]) -> Option<(Option<ProgressState>, u8)> {
    let (state, percent) = match parts {
        [state] => (*state, &b""[..]),
        [state, percent, ..] => (*state, *percent),
        [] => return None,
    };
    let state = match number(state)? {
        0 => None,
        1 => Some(ProgressState::Normal),
        2 => Some(ProgressState::Error),
        3 => Some(ProgressState::Indeterminate),
        4 => Some(ProgressState::Paused),
        _ => return None,
    };
    let percent = if percent.is_empty() {
        0
    } else {
        number(percent)?
    };
    Some((state, percent.min(100) as u8))
}

/// The number that `digits` spell: one or more decimal digits and nothing
/// else. A number too large to count is the largest that can be.
fn number(digits: &[u8]) -> Option<u32> {
    if digits.is_empty() || !digits.iter().all(u8::is_ascii_digit) {
        return None;
    }
    Some(digits.iter().fold(0, |number: u32, digit| {
        number
            .saturating_mul(10)
            .saturating_add(u32::from(digit - b'0'))
    }))
}

/// What follows `prefix` at the start of `text`, where upper and lower case
/// ASCII letters are the same, or `None` if `text` does not start with it.
fn after_prefix<'a>(text: &'a [u8], prefix: &[u8]) -> Option<&'a [u8]> {
    let (start, rest) = text.split_at_checked(prefix.len())?;
    start.eq_ignore_ascii_case(prefix).then_some(rest)
}
