//! What is told of a text before it is pasted: how many lines it has, and
//! the part of it that is worth pasting.
//!
//! A line break in a paste reaches a shell as the Enter key, so a paste of
//! several lines runs several commands, the first before the user has seen
//! the last. Copying a command from a page, with the line break that ended
//! it, is the same mistake in the small. Two settings ask for the care that
//! makes up for it: `trim_trailing_whitespace` leaves off what is at the end
//! of the text, and `warn_on_multiline` asks first about a text of more than
//! one line. Nothing here reads either: it only answers about a text.

/// The text without the blanks and line breaks at its end, which are no
/// part of what was meant to be pasted. What is at its start is.
pub fn trimmed(text: &str) -> &str {
    text.trim_end()
}

/// How many lines `text` has: the places a line break divides it into. A
/// line break is `\r\n`, `\n` or `\r`, each counting once. A break at the
/// end of the text ends its last line and does not begin another, so `"ls\n"`
/// is one line, and an empty text has none.
pub fn lines(text: &str) -> usize {
    let mut breaks = 0;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\r' => {
                breaks += 1;
                // A line feed after it is the same break.
                if chars.peek() == Some(&'\n') {
                    chars.next();
                }
            }
            '\n' => breaks += 1,
            _ => {}
        }
    }
    if text.is_empty() {
        return 0;
    }
    let ends_with_break = text.ends_with(['\r', '\n']);
    breaks + 1 - usize::from(ends_with_break)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_blanks_and_line_breaks_at_the_end_are_left_off() {
        assert_eq!(trimmed("ls -l"), "ls -l");
        assert_eq!(trimmed("ls -l\n"), "ls -l");
        assert_eq!(trimmed("ls -l\r\n"), "ls -l");
        assert_eq!(trimmed("ls -l  \t\r\n\r\n\n"), "ls -l");
        assert_eq!(trimmed("a\nb\n\n"), "a\nb");
    }

    #[test]
    fn what_is_at_the_start_and_inside_is_not_touched() {
        assert_eq!(trimmed("  indented\n"), "  indented");
        assert_eq!(trimmed("\n\nafter two"), "\n\nafter two");
        assert_eq!(trimmed("a  \n  b"), "a  \n  b");
    }

    #[test]
    fn a_text_of_nothing_but_blanks_is_nothing() {
        assert_eq!(trimmed(""), "");
        assert_eq!(trimmed(" \t\r\n"), "");
    }

    #[test]
    fn a_line_break_of_any_kind_divides_a_text_in_two() {
        assert_eq!(lines(""), 0);
        assert_eq!(lines("ls"), 1);
        assert_eq!(lines("a\nb"), 2);
        assert_eq!(lines("a\r\nb"), 2);
        assert_eq!(lines("a\rb"), 2);
        assert_eq!(lines("a\nb\nc"), 3);
    }

    #[test]
    fn a_pair_of_a_carriage_return_and_a_line_feed_is_one_break() {
        assert_eq!(lines("a\r\nb\r\nc"), 3);
        // But a line feed and then a carriage return are two.
        assert_eq!(lines("a\n\rb"), 3);
        assert_eq!(lines("a\r\r\nb"), 3);
    }

    #[test]
    fn a_line_break_at_the_end_ends_the_last_line_and_starts_none() {
        assert_eq!(lines("ls\n"), 1);
        assert_eq!(lines("ls\r\n"), 1);
        assert_eq!(lines("ls\r"), 1);
        assert_eq!(lines("a\nb\n"), 2);
        assert_eq!(lines("\n"), 1);
    }

    #[test]
    fn an_empty_line_is_a_line() {
        assert_eq!(lines("a\n\nb"), 3);
        assert_eq!(lines("\n\n"), 2);
        assert_eq!(lines("\nb"), 2);
    }
}
