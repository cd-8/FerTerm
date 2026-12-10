//! The words of one line of the file: plain words, and text in quotes.
//!
//! A line of the file is a word that says what it is and then what it
//! says, separated by blanks. What is not a plain word, a name or a path,
//! is put in double quotes so that it can hold anything: blanks, quotes,
//! backslashes, line breaks and every character of Unicode. Inside the
//! quotes a few characters are written as escapes, so that the text is one
//! line of the file whatever it holds:
//!
//! ```text
//! \\   a backslash          \"   a quote
//! \n   a line feed          \r   a carriage return     \t   a tab
//! \u{2028}   any character, by its number in hexadecimal
//! ```
//!
//! Every control character, and the two characters that Unicode makes line
//! separators, are written by number. Anything else is as it is.

use std::fmt::Write;

/// One word of a line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Token<'a> {
    /// A word with no quotes, which holds no blank and no quote.
    Word(&'a str),
    /// Text that was in quotes, as it was before it was escaped.
    Text(String),
}

impl Token<'_> {
    /// The word, if this is a plain one.
    pub fn word(&self) -> Option<&str> {
        match self {
            Token::Word(word) => Some(word),
            Token::Text(_) => None,
        }
    }

    /// The text, if this was in quotes.
    pub fn text(&self) -> Option<&str> {
        match self {
            Token::Text(text) => Some(text),
            Token::Word(_) => None,
        }
    }
}

/// Adds `text` to `out` in quotes, escaped so that it is one line whatever
/// it holds.
pub fn quote(out: &mut String, text: &str) {
    out.push('"');
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c.is_control() || matches!(c, '\u{2028}' | '\u{2029}') => {
                // Writing to a string cannot fail.
                let _ = write!(out, "\\u{{{:x}}}", u32::from(c));
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

/// The words of `line`, or `None` if it is not made of words as `quote`
/// makes them: a quote that is never closed, an escape that is not one, or
/// text that runs into the next word with no blank between.
pub fn tokens(line: &str) -> Option<Vec<Token<'_>>> {
    let mut words = Vec::new();
    let mut rest = line.trim_start();
    while !rest.is_empty() {
        let (token, after) = match rest.strip_prefix('"') {
            Some(inside) => {
                let (text, after) = unquote(inside)?;
                (Token::Text(text), after)
            }
            None => {
                let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
                let word = &rest[..end];
                // A quote in the middle of a word is a line that was
                // damaged, not text that is quoted.
                if word.contains('"') {
                    return None;
                }
                (Token::Word(word), &rest[end..])
            }
        };
        words.push(token);
        // Text is followed by a blank or by the end of the line.
        if !after.is_empty() && !after.starts_with(char::is_whitespace) {
            return None;
        }
        rest = after.trim_start();
    }
    Some(words)
}

/// The text that `inside`, which is what follows an opening quote, begins
/// with, and what follows its closing quote. `None` if there is no closing
/// quote or an escape is not one.
fn unquote(inside: &str) -> Option<(String, &str)> {
    let mut text = String::new();
    let mut chars = inside.char_indices();
    while let Some((at, c)) = chars.next() {
        match c {
            '"' => return Some((text, &inside[at + 1..])),
            '\\' => match chars.next()?.1 {
                '\\' => text.push('\\'),
                '"' => text.push('"'),
                'n' => text.push('\n'),
                'r' => text.push('\r'),
                't' => text.push('\t'),
                'u' => {
                    if chars.next()?.1 != '{' {
                        return None;
                    }
                    let mut number = 0u32;
                    let mut digits = 0;
                    loop {
                        let digit = chars.next()?.1;
                        if digit == '}' {
                            break;
                        }
                        number = number * 16 + digit.to_digit(16)?;
                        digits += 1;
                        // More digits than the largest character has.
                        if digits > 6 {
                            return None;
                        }
                    }
                    if digits == 0 {
                        return None;
                    }
                    text.push(char::from_u32(number)?);
                }
                _ => return None,
            },
            c => text.push(c),
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn quoted(text: &str) -> String {
        let mut out = String::new();
        quote(&mut out, text);
        out
    }

    /// What `text` is written as and read back as.
    fn round_trip(text: &str) -> String {
        let line = quoted(text);
        assert!(!line.contains('\n') && !line.contains('\r'), "{line:?}");
        let words = tokens(&line).unwrap_or_else(|| panic!("{line:?} cannot be read"));
        assert_eq!(words.len(), 1, "{line:?}");
        words[0].text().unwrap().to_owned()
    }

    #[test]
    fn text_of_every_kind_is_written_as_one_line_and_read_back_as_it_was() {
        for text in [
            "",
            "plain",
            "with spaces  and\ttabs",
            "a \"quoted\" word",
            r"C:\Users\ada\My Documents\",
            r"back\slash at the end\",
            "two\nlines\r\nand a third",
            "bell \u{7} and nul \u{0} and escape \u{1b}",
            "unicode: caf\u{e9} \u{65e5}\u{672c}\u{8a9e} \u{1f600} \u{5d0}\u{5d1}",
            "separators \u{2028} \u{2029} and \u{85}",
            "delete \u{7f}",
            "\\u{41} is not an escape when it was written like that",
            "ends in a quote\"",
            "\"",
        ] {
            assert_eq!(round_trip(text), text);
        }
    }

    #[test]
    fn what_has_no_need_to_be_escaped_is_not() {
        assert_eq!(quoted("caf\u{e9} \u{1f600}"), "\"caf\u{e9} \u{1f600}\"");
        assert_eq!(quoted("a\nb"), r#""a\nb""#);
        assert_eq!(quoted("\u{1b}"), r#""\u{1b}""#);
    }

    #[test]
    fn a_line_is_words_and_text_in_any_order() {
        let words = tokens(r#"pane profile "Power Shell"   dir "C:\\x" "#).unwrap();
        assert_eq!(
            words,
            [
                Token::Word("pane"),
                Token::Word("profile"),
                Token::Text("Power Shell".to_owned()),
                Token::Word("dir"),
                Token::Text(r"C:\x".to_owned()),
            ]
        );
        assert_eq!(tokens("").unwrap(), []);
        assert_eq!(tokens("   \t ").unwrap(), []);
        assert_eq!(words[0].word(), Some("pane"));
        assert_eq!(words[0].text(), None);
        assert_eq!(words[2].text(), Some("Power Shell"));
        assert_eq!(words[2].word(), None);
    }

    #[test]
    fn a_line_that_is_damaged_has_no_words() {
        for line in [
            // A quote that is never closed.
            r#"name "never closed"#,
            r#"name ""#,
            // A closing quote that is escaped.
            r#"name "a\""#,
            // Escapes that are none.
            r#"name "a\q""#,
            r#"name "a\u41""#,
            r#"name "a\u{}""#,
            r#"name "a\u{zz}""#,
            r#"name "a\u{1234567}""#,
            // A character there is none of.
            r#"name "a\u{d800}""#,
            r#"name "a\u{110000}""#,
            // The end of the line in the middle of an escape.
            r#"name "a\"#,
            // Text with no blank after it, and a quote inside a word.
            r#"name "a"b"#,
            r#"name a"b"#,
        ] {
            assert_eq!(tokens(line), None, "{line}");
        }
    }
}
