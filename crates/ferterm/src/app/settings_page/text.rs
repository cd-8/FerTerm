//! Text for the page, in cells: cut to a width, wrapped to one, and the
//! words for a value.
//!
//! A character is one cell wide here, as everything the page writes is: the
//! words of the example file, names, and a few marks.

use crate::config::Literal;
use crate::config::described::Kind;

/// The most that a description is wrapped to, so that one long comment
/// does not push every other row off the screen.
pub(super) const MOST_LINES: usize = 12;

/// `text` as it is if it fits in `width` cells, and otherwise its start
/// with an ellipsis in the last cell.
pub(super) fn cut(text: &str, width: usize) -> String {
    let count = text.chars().count();
    if count <= width {
        return text.to_owned();
    }
    let kept = width.saturating_sub(1);
    let mut cut: String = text.chars().take(kept).collect();
    if width > 0 {
        cut.push('\u{2026}');
    }
    cut
}

/// `text` in lines of at most `width` cells, broken between words where it
/// can be and inside a word where it cannot. A blank line in `text` stays
/// one, and a line break in it is a space. No more than [`MOST_LINES`]
/// lines come back, the last ending in an ellipsis if there were more.
pub(super) fn wrap(text: &str, width: usize) -> Vec<String> {
    let width = width.max(1);
    let mut lines: Vec<String> = Vec::new();
    for (index, paragraph) in text.split("\n\n").enumerate() {
        if index > 0 {
            lines.push(String::new());
        }
        let mut line = String::new();
        for word in paragraph.split_whitespace() {
            let mut word = word;
            // A word longer than the width is broken where the line ends.
            while word.chars().count() > width {
                if !line.is_empty() {
                    lines.push(std::mem::take(&mut line));
                }
                let at = word
                    .char_indices()
                    .nth(width)
                    .map_or(word.len(), |(at, _)| at);
                lines.push(word[..at].to_owned());
                word = &word[at..];
            }
            let joined = line.chars().count() + 1 + word.chars().count();
            if !line.is_empty() && joined > width {
                lines.push(std::mem::take(&mut line));
            }
            if !line.is_empty() {
                line.push(' ');
            }
            line.push_str(word);
        }
        if !line.is_empty() {
            lines.push(line);
        }
    }
    if lines.len() > MOST_LINES {
        lines.truncate(MOST_LINES);
        if let Some(last) = lines.last_mut() {
            *last = cut(&format!("{last} \u{2026}"), width);
            if !last.ends_with('\u{2026}') {
                last.pop();
                last.push('\u{2026}');
            }
        }
    }
    lines
}

/// The first sentence of `text`: up to and with the first full stop that
/// is followed by a space or the end, and all of it where there is none.
pub(super) fn first_sentence(text: &str) -> String {
    let end = text
        .char_indices()
        .find(|&(at, character)| {
            character == '.'
                && text[at + 1..]
                    .chars()
                    .next()
                    .is_none_or(char::is_whitespace)
        })
        .map_or(text.len(), |(at, _)| at + 1);
    text[..end].split_whitespace().collect::<Vec<_>>().join(" ")
}

/// What a value is called to a person: a flag as a box that is ticked or
/// not, a list as its items with commas, and what is empty as so.
pub(super) fn shown(kind: &Kind, value: &Literal) -> String {
    match (kind, value) {
        (_, Literal::Flag(true)) => "[x] on".to_owned(),
        (_, Literal::Flag(false)) => "[ ] off".to_owned(),
        (Kind::Choice(_), Literal::Text(word)) => format!("\u{2039} {word} \u{203a}"),
        (_, Literal::Text(text)) if text.is_empty() => "(empty)".to_owned(),
        (_, Literal::Text(text)) => text.clone(),
        (_, Literal::Texts(items)) if items.is_empty() => "(none)".to_owned(),
        (_, Literal::Texts(items)) => items.join(", "),
        (_, Literal::Integer(whole)) => whole.to_string(),
        (_, Literal::Number(number)) => number.to_string(),
    }
}

/// A value as it is said in a sentence, as in "cursor.shape is now beam":
/// the word of a choice without the marks that say it can be changed, a
/// switch as "on" or "off", and anything else as [`shown`] has it.
pub(super) fn said(kind: &Kind, value: &Literal) -> String {
    match (kind, value) {
        (_, Literal::Flag(true)) => "on".to_owned(),
        (_, Literal::Flag(false)) => "off".to_owned(),
        (Kind::Choice(_), Literal::Text(word)) => word.clone(),
        _ => shown(kind, value),
    }
}

/// What a value is when it is typed to be changed: as the file has it,
/// without quotes.
pub(super) fn typed(value: &Literal) -> String {
    match value {
        Literal::Flag(flag) => flag.to_string(),
        Literal::Integer(whole) => whole.to_string(),
        Literal::Number(number) => number.to_string(),
        Literal::Text(text) => text.clone(),
        Literal::Texts(items) => items.join(", "),
    }
}

/// The red, green and blue of a colour written as `#RRGGBB`.
pub(super) fn rgb(text: &str) -> Option<[u8; 3]> {
    let digits = text.strip_prefix('#').filter(|digits| digits.len() == 6)?;
    let part = |at: usize| u8::from_str_radix(digits.get(at..at + 2)?, 16).ok();
    Some([part(0)?, part(2)?, part(4)?])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_that_fits_is_not_cut() {
        assert_eq!(cut("size", 4), "size");
        assert_eq!(cut("size", 9), "size");
        assert_eq!(cut("", 0), "");
    }

    #[test]
    fn text_that_does_not_fit_ends_in_an_ellipsis_in_the_last_cell() {
        assert_eq!(cut("columns", 4), "col\u{2026}");
        assert_eq!(cut("columns", 1), "\u{2026}");
        assert_eq!(cut("columns", 0), "");
    }

    #[test]
    fn text_is_wrapped_between_words() {
        assert_eq!(
            wrap("the size of the text", 10),
            ["the size", "of the", "text"]
        );
        assert_eq!(wrap("one two", 7), ["one two"]);
        assert_eq!(wrap("one two", 6), ["one", "two"]);
        assert_eq!(wrap("", 10), Vec::<String>::new());
    }

    #[test]
    fn a_word_longer_than_the_width_is_broken() {
        assert_eq!(wrap("abcdefgh x", 3), ["abc", "def", "gh", "x"]);
    }

    #[test]
    fn paragraphs_stay_apart_by_a_blank_line() {
        assert_eq!(wrap("one\n\ntwo three", 20), ["one", "", "two three"]);
    }

    #[test]
    fn too_many_lines_end_in_an_ellipsis() {
        let long = "word ".repeat(100);
        let lines = wrap(&long, 10);
        assert_eq!(lines.len(), MOST_LINES);
        assert!(lines[MOST_LINES - 1].ends_with('\u{2026}'));
        assert!(lines.iter().all(|line| line.chars().count() <= 10));
    }

    #[test]
    fn the_first_sentence_ends_at_a_full_stop_that_is_followed_by_a_space() {
        assert_eq!(first_sentence("One. Two."), "One.");
        assert_eq!(first_sentence("One 1.5 two. Three"), "One 1.5 two.");
        assert_eq!(first_sentence("No stop"), "No stop");
        assert_eq!(first_sentence("Ends.\n\nNext."), "Ends.");
        assert_eq!(first_sentence(""), "");
    }

    #[test]
    fn values_are_shown_as_a_person_reads_them() {
        let choice = Kind::Choice(&["off", "visual"]);
        assert_eq!(shown(&Kind::Flag, &Literal::Flag(true)), "[x] on");
        assert_eq!(shown(&Kind::Flag, &Literal::Flag(false)), "[ ] off");
        assert_eq!(
            shown(&choice, &Literal::Text("off".into())),
            "\u{2039} off \u{203a}"
        );
        assert_eq!(shown(&Kind::Text, &Literal::Text(String::new())), "(empty)");
        assert_eq!(shown(&Kind::Texts, &Literal::Texts(vec![])), "(none)");
        assert_eq!(
            shown(&Kind::Texts, &Literal::Texts(vec!["a".into(), "b".into()])),
            "a, b"
        );
        assert_eq!(
            shown(&Kind::Number(1.0..=2.0), &Literal::Number(14.0)),
            "14"
        );
        assert_eq!(
            shown(&Kind::Number(1.0..=2.0), &Literal::Number(1.5)),
            "1.5"
        );
    }

    #[test]
    fn a_colour_is_read_from_its_hex() {
        assert_eq!(rgb("#0A1B2C"), Some([10, 27, 44]));
        assert_eq!(rgb("0A1B2C"), None);
        assert_eq!(rgb("#0A1B2"), None);
        assert_eq!(rgb("#GGGGGG"), None);
    }
}
