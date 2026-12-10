//! A view of bytes as hexadecimal, for watching what a device sends when it is
//! not text.

use std::fmt::Write;

/// How many bytes make one line.
pub const BYTES_PER_LINE: usize = 16;

/// The bytes as lines of text for a terminal: up to [`BYTES_PER_LINE`] of them
/// to a line, each as two upper-case hexadecimal digits with a space between,
/// then two spaces and the same bytes as text, where a byte that is no printable
/// ASCII character is shown as a dot.
///
/// ```text
/// 48 65 6C 6C 6F 0D 0A  Hello..
/// ```
///
/// Every line, the last too, ends with `CR LF`, so that the terminal starts
/// the next one at its left edge. A line is not filled up with spaces: the text
/// follows the last byte straight away. Nothing is made of no bytes.
///
/// Each call starts a new line, so a device that sends a few bytes at a time
/// gives a line of its own for each piece it sends.
pub fn hex_dump(bytes: &[u8]) -> String {
    // Four characters for each byte, and the two spaces and the line end.
    let mut out = String::with_capacity(bytes.len() * 4 + bytes.len().div_ceil(BYTES_PER_LINE) * 4);
    for line in bytes.chunks(BYTES_PER_LINE) {
        for (index, byte) in line.iter().enumerate() {
            if index > 0 {
                out.push(' ');
            }
            // Writing to a string cannot fail.
            let _ = write!(out, "{byte:02X}");
        }
        out.push_str("  ");
        out.extend(line.iter().map(|&byte| shown(byte)));
        out.push_str("\r\n");
    }
    out
}

/// The character that shows `byte` in the text column.
fn shown(byte: u8) -> char {
    if byte.is_ascii_graphic() || byte == b' ' {
        char::from(byte)
    } else {
        '.'
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_short_piece_is_one_line_of_hex_and_text() {
        assert_eq!(hex_dump(b"Hello"), "48 65 6C 6C 6F  Hello\r\n");
    }

    #[test]
    fn nothing_makes_nothing() {
        assert_eq!(hex_dump(b""), "");
    }

    #[test]
    fn bytes_that_are_no_printable_ascii_are_dots_in_the_text() {
        assert_eq!(
            hex_dump(&[0x00, 0x0D, 0x0A, 0x1B, 0x7F, 0x80, 0xFF, b' ', b'~']),
            "00 0D 0A 1B 7F 80 FF 20 7E  ....... ~\r\n"
        );
    }

    #[test]
    fn a_full_line_is_sixteen_bytes() {
        let bytes: Vec<u8> = (b'A'..b'A' + 16).collect();
        assert_eq!(
            hex_dump(&bytes),
            "41 42 43 44 45 46 47 48 49 4A 4B 4C 4D 4E 4F 50  ABCDEFGHIJKLMNOP\r\n"
        );
    }

    #[test]
    fn more_than_a_line_goes_on_to_the_next_and_the_last_may_be_short() {
        let bytes: Vec<u8> = (b'A'..b'A' + 17).collect();
        assert_eq!(
            hex_dump(&bytes),
            "41 42 43 44 45 46 47 48 49 4A 4B 4C 4D 4E 4F 50  ABCDEFGHIJKLMNOP\r\n51  Q\r\n"
        );
    }

    #[test]
    fn every_line_but_the_last_has_sixteen_bytes() {
        let bytes: Vec<u8> = (0..=255).collect();
        let dump = hex_dump(&bytes);
        let lines: Vec<&str> = dump.split_terminator("\r\n").collect();
        assert_eq!(lines.len(), 16);
        for line in &lines {
            assert_eq!(line.len(), 16 * 3 - 1 + 2 + 16, "{line:?}");
        }
        assert!(dump.ends_with("\r\n"));
    }

    #[test]
    fn a_dump_is_pure_ascii_whatever_the_bytes() {
        let bytes: Vec<u8> = (0..=255).collect();
        assert!(hex_dump(&bytes).is_ascii());
    }
}
