//! The little of JSON that a recording needs, written and read by hand.
//!
//! Writing is one function, [`escape`]: a text as it stands between the
//! quotes of a JSON string. Reading is a [`Scanner`] over one line. It is
//! asked for what should come next, a number, a string or one given
//! character, and answers `None` or `false` when that is not what is there.
//! It fails in no other way, whatever the bytes are, and it takes time and
//! memory in step with the length of the line and no more.
//!
//! The scanner is more lenient than JSON where being strict would buy
//! nothing: a string may hold bytes that are not UTF-8 and control
//! characters as they are, half of a surrogate pair reads as U+FFFD, and a
//! number may be written in a few ways that JSON does not have, such as
//! `.5`. A file that another program wrote a little wrongly still plays.

use std::str;

const HEX_DIGITS: &[u8; 16] = b"0123456789abcdef";

/// Appends `text` to `out` as it stands between the quotes of a JSON string.
///
/// Every character that does not print is written as an escape: the control
/// characters of ASCII, DEL and U+0080 to U+009F. The result is printable
/// text on one line, whatever `text` holds, so a file made of such strings
/// can be shown in a terminal without doing anything to it.
pub(super) fn escape(out: &mut Vec<u8>, text: &str) {
    let bytes = text.as_bytes();
    // Where the bytes not yet copied start.
    let mut copied = 0;
    let mut index = 0;
    while let Some(&byte) = bytes.get(index) {
        // How many bytes the character here takes, if it is one to escape.
        let length = match byte {
            b'"' | b'\\' | 0x00..=0x1F | 0x7F => 1,
            // U+0080 to U+009F: this byte, and a second with the value of
            // the character.
            0xC2 if matches!(bytes.get(index + 1), Some(0x80..=0x9F)) => 2,
            _ => {
                index += 1;
                continue;
            }
        };
        out.extend_from_slice(&bytes[copied..index]);
        match bytes[index + length - 1] {
            b'"' => out.extend_from_slice(b"\\\""),
            b'\\' => out.extend_from_slice(b"\\\\"),
            b'\n' => out.extend_from_slice(b"\\n"),
            b'\r' => out.extend_from_slice(b"\\r"),
            b'\t' => out.extend_from_slice(b"\\t"),
            code => {
                out.extend_from_slice(b"\\u00");
                out.push(HEX_DIGITS[usize::from(code >> 4)]);
                out.push(HEX_DIGITS[usize::from(code & 0x0F)]);
            }
        }
        index += length;
        copied = index;
    }
    out.extend_from_slice(&bytes[copied..]);
}

/// Appends `bytes` to `out` as hexadecimal digits, two for each.
pub(super) fn hex(out: &mut Vec<u8>, bytes: &[u8]) {
    for &byte in bytes {
        out.push(HEX_DIGITS[usize::from(byte >> 4)]);
        out.push(HEX_DIGITS[usize::from(byte & 0x0F)]);
    }
}

/// Replaces the hexadecimal digits in `digits` with the bytes they stand
/// for, or returns `None` if that is not what `digits` holds: then its
/// contents are of no use.
pub(super) fn unhex(digits: &mut Vec<u8>) -> Option<()> {
    if !digits.len().is_multiple_of(2) {
        return None;
    }
    for index in 0..digits.len() / 2 {
        let high = char::from(digits[2 * index]).to_digit(16)?;
        let low = char::from(digits[2 * index + 1]).to_digit(16)?;
        digits[index] = (high * 16 + low) as u8;
    }
    digits.truncate(digits.len() / 2);
    Some(())
}

/// Reads JSON off the front of a text, a value at a time.
///
/// Each method passes any white space, then takes what it is named for if
/// that comes next. When it does not, the method says so, and unless it
/// promises otherwise it may have taken part of what was there: whoever is
/// reading gives the text up.
#[derive(Clone)]
pub(super) struct Scanner<'a> {
    /// What has not been read yet.
    rest: &'a [u8],
}

impl<'a> Scanner<'a> {
    pub fn new(text: &'a [u8]) -> Self {
        Self { rest: text }
    }

    /// Takes `byte` if it comes next, and says whether it did. For the
    /// brackets, commas and colons between values.
    pub fn take(&mut self, byte: u8) -> bool {
        self.skip_white_space();
        match self.rest.split_first() {
            Some((&first, rest)) if first == byte => {
                self.rest = rest;
                true
            }
            _ => false,
        }
    }

    /// True when nothing but white space is left.
    pub fn at_end(&mut self) -> bool {
        self.skip_white_space();
        self.rest.is_empty()
    }

    /// Takes a number, or nothing but white space if no number comes next.
    /// One too large for an `f64` reads as infinite.
    pub fn number(&mut self) -> Option<f64> {
        self.skip_white_space();
        let written = |byte: &&u8| matches!(byte, b'0'..=b'9' | b'-' | b'+' | b'.' | b'e' | b'E');
        let length = self.rest.iter().take_while(written).count();
        let (digits, rest) = self.rest.split_at(length);
        let number = str::from_utf8(digits).ok()?.parse().ok()?;
        self.rest = rest;
        Some(number)
    }

    /// Takes a string and appends what it holds to `out`: its bytes as they
    /// are, and each escape as the character it stands for, in UTF-8.
    pub fn string(&mut self, out: &mut Vec<u8>) -> Option<()> {
        if !self.take(b'"') {
            return None;
        }
        loop {
            let special = |&byte: &u8| byte == b'"' || byte == b'\\';
            let plain = self.rest.iter().position(special)?;
            out.extend_from_slice(&self.rest[..plain]);
            let ends = self.rest[plain] == b'"';
            self.rest = &self.rest[plain + 1..];
            if ends {
                return Some(());
            }
            self.escaped(out)?;
        }
    }

    /// Takes a value of any kind without looking at what it holds.
    ///
    /// What is inside an array or an object is not checked to be put
    /// together as JSON asks, only to have its brackets and its strings
    /// closed.
    pub fn skip_value(&mut self) -> Option<()> {
        // How many arrays and objects are open.
        let mut depth = 0_usize;
        loop {
            self.skip_white_space();
            let (&first, rest) = self.rest.split_first()?;
            match first {
                b'"' => self.skip_string()?,
                b'[' | b'{' => {
                    depth += 1;
                    self.rest = rest;
                }
                b']' | b'}' => {
                    depth = depth.checked_sub(1)?;
                    self.rest = rest;
                }
                b',' | b':' if depth > 0 => self.rest = rest,
                // A number, `true`, `false` or `null`.
                _ => {
                    let written = |byte: &&u8| {
                        byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'+' | b'.')
                    };
                    let length = self.rest.iter().take_while(written).count();
                    if length == 0 {
                        return None;
                    }
                    self.rest = &self.rest[length..];
                }
            }
            if depth == 0 {
                return Some(());
            }
        }
    }

    /// Takes an object, calling `member` for each of its members with the
    /// member's name, the scanner standing before the member's value.
    /// `member` has to take that value, or skip it, and returns `None` to
    /// give the object up.
    pub fn object(&mut self, mut member: impl FnMut(&mut Self, &[u8]) -> Option<()>) -> Option<()> {
        if !self.take(b'{') {
            return None;
        }
        if self.take(b'}') {
            return Some(());
        }
        let mut name = Vec::new();
        loop {
            name.clear();
            self.string(&mut name)?;
            if !self.take(b':') {
                return None;
            }
            member(self, &name)?;
            if self.take(b'}') {
                return Some(());
            }
            if !self.take(b',') {
                return None;
            }
        }
    }

    fn skip_white_space(&mut self) {
        let white = |byte: &&u8| matches!(byte, b' ' | b'\t' | b'\n' | b'\r');
        let length = self.rest.iter().take_while(white).count();
        self.rest = &self.rest[length..];
    }

    /// Takes the rest of an escape, whose backslash has been taken, and
    /// appends the character it stands for.
    fn escaped(&mut self, out: &mut Vec<u8>) -> Option<()> {
        let (&letter, rest) = self.rest.split_first()?;
        self.rest = rest;
        let byte = match letter {
            b'"' | b'\\' | b'/' => letter,
            b'b' => 0x08,
            b'f' => 0x0C,
            b'n' => b'\n',
            b'r' => b'\r',
            b't' => b'\t',
            b'u' => {
                let character = self.escaped_character()?;
                out.extend_from_slice(character.encode_utf8(&mut [0; 4]).as_bytes());
                return Some(());
            }
            _ => return None,
        };
        out.push(byte);
        Some(())
    }

    /// Takes the four digits of a `\u` escape and returns its character. A
    /// character beyond U+FFFF is written as two escapes, a surrogate pair,
    /// and the second is taken as well. Half of a pair by itself is no
    /// character and reads as U+FFFD.
    fn escaped_character(&mut self) -> Option<char> {
        let (unit, rest) = four_hex_digits(self.rest)?;
        self.rest = rest;
        let mut code = unit;
        if let 0xD800..=0xDBFF = unit
            && let Some(second) = self.rest.strip_prefix(b"\\u")
            && let Some((low @ 0xDC00..=0xDFFF, rest)) = four_hex_digits(second)
        {
            self.rest = rest;
            code = 0x1_0000 + ((unit - 0xD800) << 10) + (low - 0xDC00);
        }
        Some(char::from_u32(code).unwrap_or(char::REPLACEMENT_CHARACTER))
    }

    /// Takes a string without keeping what it holds.
    fn skip_string(&mut self) -> Option<()> {
        if !self.take(b'"') {
            return None;
        }
        loop {
            let special = |&byte: &u8| byte == b'"' || byte == b'\\';
            let plain = self.rest.iter().position(special)?;
            let ends = self.rest[plain] == b'"';
            self.rest = &self.rest[plain + 1..];
            if ends {
                return Some(());
            }
            // Whatever is escaped, a quote above all, is not the end.
            self.rest = self.rest.get(1..)?;
        }
    }
}

/// The number that the first four bytes of `text` write in hexadecimal, and
/// what comes after them.
fn four_hex_digits(text: &[u8]) -> Option<(u32, &[u8])> {
    let (digits, rest) = text.split_at_checked(4)?;
    let mut value = 0;
    for &digit in digits {
        value = value * 16 + char::from(digit).to_digit(16)?;
    }
    Some((value, rest))
}

#[cfg(test)]
mod tests {
    use super::super::tests::Lcg;
    use super::*;

    fn escaped(text: &str) -> String {
        let mut out = Vec::new();
        escape(&mut out, text);
        String::from_utf8(out).unwrap()
    }

    /// What the string at the start of `text` holds, and what is left
    /// after it.
    fn string(text: &[u8]) -> Option<(Vec<u8>, &[u8])> {
        let mut scanner = Scanner::new(text);
        let mut out = Vec::new();
        scanner.string(&mut out)?;
        Some((out, scanner.rest))
    }

    fn string_of(text: &str) -> Option<String> {
        let (held, rest) = string(text.as_bytes())?;
        assert_eq!(rest, b"", "{text}");
        Some(String::from_utf8(held).unwrap())
    }

    #[test]
    fn what_does_not_print_is_escaped_and_the_rest_is_left_alone() {
        assert_eq!(escaped("plain text, 100%"), "plain text, 100%");
        assert_eq!(escaped("a\"b\\c"), "a\\\"b\\\\c");
        assert_eq!(escaped("\r\n\t"), "\\r\\n\\t");
        assert_eq!(
            escaped("\x1b[1m\x07\x00\x7f"),
            "\\u001b[1m\\u0007\\u0000\\u007f"
        );
        assert_eq!(escaped("\u{80}\u{85}\u{9f}"), "\\u0080\\u0085\\u009f");
        // The neighbours of those, and other characters of several bytes.
        assert_eq!(escaped("\u{a0}\u{7e}é世😀"), "\u{a0}\u{7e}é世😀");
        assert_eq!(escaped(""), "");
    }

    #[test]
    fn an_escaped_text_is_one_line_of_printable_characters() {
        let every_kind: String = (0..0x3000).filter_map(char::from_u32).collect();
        let escaped = escaped(&every_kind);
        assert!(!escaped.chars().any(char::is_control));
    }

    #[test]
    fn every_character_comes_back_from_its_escape() {
        let mut text: String = (0..0x3000).filter_map(char::from_u32).collect();
        text.extend(['\u{d7ff}', '\u{e000}', '\u{fffd}', '\u{ffff}', '\u{10000}']);
        text.extend(['😀', '\u{10ffff}']);
        assert_eq!(string_of(&format!("\"{}\"", escaped(&text))), Some(text));
    }

    #[test]
    fn every_escape_of_json_is_read() {
        let read = string_of(r#""\" \\ \/ \b \f \n \r \t \u0041 \u00e9 \u4E16""#);
        assert_eq!(read.as_deref(), Some("\" \\ / \u{8} \u{c} \n \r \t A é 世"));
    }

    #[test]
    fn a_surrogate_pair_is_one_character_and_half_of_one_is_none() {
        assert_eq!(string_of(r#""\ud83d\ude00""#).as_deref(), Some("😀"));
        assert_eq!(string_of(r#""\uD83D\uDE00""#).as_deref(), Some("😀"));
        // A first half with no second, with something else, at the end.
        assert_eq!(string_of(r#""\ud83dx""#).as_deref(), Some("\u{fffd}x"));
        assert_eq!(string_of(r#""\ud83d\u0041""#).as_deref(), Some("\u{fffd}A"));
        assert_eq!(string_of(r#""\ud83d""#).as_deref(), Some("\u{fffd}"));
        assert_eq!(
            string_of(r#""\ud83d\ud83d\ude00""#).as_deref(),
            Some("\u{fffd}😀")
        );
        // A second half with no first.
        assert_eq!(string_of(r#""\ude00!""#).as_deref(), Some("\u{fffd}!"));
    }

    #[test]
    fn a_string_keeps_bytes_that_json_would_not_have_in_it() {
        let (held, rest) = string(b"\"\xff\x00\x1b\xc3\"rest").unwrap();
        assert_eq!(held, b"\xff\x00\x1b\xc3");
        assert_eq!(rest, b"rest");
    }

    #[test]
    fn a_string_that_is_not_one_is_refused() {
        for text in [
            "",
            "x",
            "\"never closed",
            "\"closed by an escaped quote\\\"",
            "\"\\",
            "\"\\x\"",
            "\"\\u12\"",
            "\"\\u12",
            "\"\\u12g4\"",
            "\"\\u+123\"",
        ] {
            assert_eq!(string(text.as_bytes()), None, "{text}");
        }
    }

    #[test]
    fn numbers_are_read_however_json_writes_them() {
        let number = |text: &str| Scanner::new(text.as_bytes()).number();
        assert_eq!(number("0"), Some(0.0));
        assert_eq!(number("  12.5"), Some(12.5));
        assert_eq!(number("-3"), Some(-3.0));
        assert_eq!(number("1e-05"), Some(0.00001));
        assert_eq!(number("12E3"), Some(12000.0));
        assert_eq!(number("1.25e+2"), Some(125.0));
        assert_eq!(number("1e999"), Some(f64::INFINITY));
        for text in ["", "abc", "-", "e5", "1e", "--1", "1.2.3", "\"1\"", "null"] {
            assert_eq!(number(text), None, "{text}");
        }
    }

    #[test]
    fn a_number_stops_where_it_ends_and_takes_nothing_when_there_is_none() {
        let mut scanner = Scanner::new(b" 1.5, 2");
        assert_eq!(scanner.number(), Some(1.5));
        assert!(scanner.take(b','));
        assert_eq!(scanner.number(), Some(2.0));
        assert!(scanner.at_end());

        let mut scanner = Scanner::new(b" \"text\"");
        assert_eq!(scanner.number(), None);
        assert_eq!(scanner.string(&mut Vec::new()), Some(()));
    }

    #[test]
    fn any_value_is_skipped_whole() {
        for value in [
            "1",
            "-1.5e3",
            "true",
            "null",
            "\"a string with ] and } and \\\" in it\"",
            "[]",
            "{}",
            "[1, [2, [3, {\"a\": [\"]\"]}]]]",
            "{\"env\": {\"SHELL\": \"/bin/sh\", \"TERM\": null}, \"n\": [1, 2]}",
        ] {
            let text = format!(" {value} , after");
            let mut scanner = Scanner::new(text.as_bytes());
            assert_eq!(scanner.skip_value(), Some(()), "{value}");
            assert_eq!(scanner.rest, b" , after", "{value}");
        }
    }

    #[test]
    fn what_is_not_a_value_is_not_skipped() {
        for text in [
            "",
            "   ",
            "]",
            "}",
            ",",
            ":",
            "[1, 2",
            "{\"a\": [}",
            "\"open",
            "[\"open]",
        ] {
            assert_eq!(Scanner::new(text.as_bytes()).skip_value(), None, "{text}");
        }
    }

    /// The members of the object that `text` is, each with its value if
    /// that is a number.
    fn members(text: &str) -> Option<Vec<(String, Option<f64>)>> {
        let mut members = Vec::new();
        let mut scanner = Scanner::new(text.as_bytes());
        scanner.object(|scanner, name| {
            let number = scanner.number();
            if number.is_none() {
                scanner.skip_value()?;
            }
            members.push((String::from_utf8_lossy(name).into_owned(), number));
            Some(())
        })?;
        scanner.at_end().then_some(members)
    }

    #[test]
    fn the_members_of_an_object_are_given_one_by_one() {
        assert_eq!(members("{}"), Some(Vec::new()));
        assert_eq!(members(" { } "), Some(Vec::new()));
        assert_eq!(
            members(r#"{"a": 1, "b\n": {"c": [2, 3]}, "": "x", "d":4}"#),
            Some(vec![
                ("a".to_string(), Some(1.0)),
                ("b\n".to_string(), None),
                (String::new(), None),
                ("d".to_string(), Some(4.0)),
            ])
        );
    }

    #[test]
    fn what_is_not_an_object_is_refused() {
        for text in [
            "",
            "[]",
            "{",
            "{\"a\"}",
            "{\"a\": }",
            "{\"a\": 1,}",
            "{\"a\": 1 \"b\": 2}",
            "{a: 1}",
            "{\"a\": 1} trailing",
        ] {
            assert_eq!(members(text), None, "{text}");
        }
    }

    #[test]
    fn bytes_come_back_from_their_hexadecimal_digits() {
        let bytes: Vec<u8> = (0..=255).collect();
        let mut digits = Vec::new();
        hex(&mut digits, &bytes);
        assert_eq!(&digits[..8], b"00010203");
        assert_eq!(unhex(&mut digits), Some(()));
        assert_eq!(digits, bytes);

        let unhexed = |text: &str| {
            let mut digits = text.as_bytes().to_vec();
            unhex(&mut digits).map(|()| digits)
        };
        assert_eq!(unhexed(""), Some(Vec::new()));
        assert_eq!(unhexed("fF0a"), Some(vec![0xff, 0x0a]));
        assert_eq!(unhexed("f"), None);
        assert_eq!(unhexed("fg"), None);
        assert_eq!(unhexed("+1"), None);
        assert_eq!(unhexed("é"), None);
    }

    /// Bytes that are JSON more often than chance would have it.
    fn random_text(rng: &mut Lcg) -> Vec<u8> {
        const PIECES: &[&[u8]] = &[
            b"\"", b"\\", b"\\u", b"\\ud83d", b"[", b"]", b"{", b"}", b",", b":", b" ", b"1", b"-",
            b".", b"e", b"true", b"null", b"\"o\"", b"\xff", b"\x00", b"12ab",
        ];
        let mut text = Vec::new();
        for _ in 0..rng.below(24) {
            match rng.below(4) {
                0 => text.push(rng.below(256) as u8),
                _ => text.extend_from_slice(rng.pick(PIECES)),
            }
        }
        text
    }

    #[test]
    fn no_text_makes_the_scanner_panic_or_run_past_its_end() {
        let mut rng = Lcg(11);
        for _ in 0..20_000 {
            let text = random_text(&mut rng);
            let mut out = Vec::new();
            let _ = Scanner::new(&text).number();
            let _ = Scanner::new(&text).string(&mut out);
            let _ = Scanner::new(&text).skip_value();
            let _ = Scanner::new(&text).object(|scanner, _| scanner.skip_value());
            let _ = Scanner::new(&text).object(|scanner, _| scanner.string(&mut Vec::new()));
            let _ = unhex(&mut text.clone());
            // What a string held never takes more room than its text did.
            assert!(out.len() <= text.len());
        }
    }
}
