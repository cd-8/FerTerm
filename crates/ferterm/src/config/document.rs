//! A config file as TOML: its tables, keys and values, and where each one is
//! in the text.
//!
//! This is the only file that knows which crate reads TOML. The crate's
//! types stay in here; what comes out is the little that reading settings
//! takes, with every key and value placed in the text so that a warning can
//! say where it is.

use std::ops::Range;

use toml::Spanned;
use toml::de::{DeTable, DeValue};

/// The keys of one table with their values, in the order the file has them.
#[derive(Debug, PartialEq)]
pub(super) struct Table(pub Vec<Entry>);

#[derive(Debug, PartialEq)]
pub(super) struct Entry {
    pub key: String,
    /// Where the key starts, as a byte offset into the text.
    pub key_at: usize,
    pub item: Item,
}

#[derive(Debug, PartialEq)]
pub(super) struct Item {
    /// The bytes of the text the value was read from.
    pub at: Range<usize>,
    pub value: Value,
}

#[derive(Debug, PartialEq)]
pub(super) enum Value {
    Text(String),
    Integer(i64),
    /// A number written with a fraction or an exponent.
    Number(f64),
    List(Vec<Item>),
    Table(Table),
    /// `true` or `false`.
    Bool(bool),
    /// What no setting takes: dates and times, and whole numbers too large
    /// to hold.
    Other,
}

/// Why a text is not TOML.
#[derive(Debug, PartialEq)]
pub(super) struct SyntaxError {
    /// Where the text stops being TOML, as a byte offset into it.
    pub at: Option<usize>,
    /// What the parser found there, as a phrase.
    pub message: String,
}

/// Reads `text` as a TOML document. Anything that is valid TOML is read,
/// whether or not a setting takes it.
///
/// The parser, this function and the dropping of the table it returns all
/// take stack for every level that tables are nested to, and TOML allows
/// thousands of levels. The caller has to have the stack for it.
pub(super) fn parse(text: &str) -> Result<Table, SyntaxError> {
    match DeTable::parse(text) {
        Ok(root) => Ok(table(root.get_ref())),
        Err(error) => Err(SyntaxError {
            at: error.span().map(|span| span.start),
            message: error.message().to_owned(),
        }),
    }
}

/// The line and the column of the byte at `offset` in `text`, both counted
/// from one, as an editor shows them. The column counts characters, and not
/// a byte order mark at the start of the text.
pub(super) fn position(text: &str, offset: usize) -> (usize, usize) {
    let mut end = offset.min(text.len());
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    let before = &text[..end];
    let before = before.strip_prefix('\u{feff}').unwrap_or(before);
    let line_start = before.rfind('\n').map_or(0, |newline| newline + 1);
    let line = 1 + before.bytes().filter(|&byte| byte == b'\n').count();
    (line, 1 + before[line_start..].chars().count())
}

/// Where the lines of a text start: finds the line of many places in the
/// text without reading it again for each.
pub(super) struct Lines(Vec<usize>);

impl Lines {
    pub(super) fn of(text: &str) -> Lines {
        let after_breaks = text.match_indices('\n').map(|(at, _)| at + 1);
        Lines([0].into_iter().chain(after_breaks).collect())
    }

    /// The line of the byte at `offset`, counted from one. The same line
    /// as [`position`] gives.
    pub(super) fn line(&self, offset: usize) -> usize {
        self.0.partition_point(|&start| start <= offset)
    }
}

fn table(table: &DeTable<'_>) -> Table {
    let mut entries: Vec<Entry> = table
        .iter()
        .map(|(key, value)| Entry {
            key: key.get_ref().to_string(),
            key_at: key.span().start,
            item: item(value),
        })
        .collect();
    // The parser hands the keys out in alphabetical order. No two start at
    // the same place, so a sort that may swap equals will do.
    entries.sort_unstable_by_key(|entry| entry.key_at);
    Table(entries)
}

fn item(value: &Spanned<DeValue<'_>>) -> Item {
    let read = match value.get_ref() {
        DeValue::String(text) => Value::Text(text.to_string()),
        // The parser leaves numbers as text: digits in some base, without
        // the underscores.
        DeValue::Integer(integer) => i64::from_str_radix(integer.as_str(), integer.radix())
            .map_or(Value::Other, Value::Integer),
        DeValue::Float(float) => float.as_str().parse().map_or(Value::Other, Value::Number),
        DeValue::Array(items) => Value::List(items.iter().map(item).collect()),
        DeValue::Table(inner) => Value::Table(table(inner)),
        DeValue::Boolean(flag) => Value::Bool(*flag),
        DeValue::Datetime(_) => Value::Other,
    };
    Item {
        at: value.span(),
        value: read,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn root(text: &str) -> Table {
        parse(text).unwrap_or_else(|error| panic!("{text:?}: {error:?}"))
    }

    /// The keys of a table with the line each is on.
    fn keys(text: &str, table: &Table) -> Vec<(String, usize)> {
        let lines = table.0.iter().map(|entry| position(text, entry.key_at).0);
        table
            .0
            .iter()
            .map(|entry| entry.key.clone())
            .zip(lines)
            .collect()
    }

    fn value<'a>(table: &'a Table, key: &str) -> &'a Value {
        let entry = table.0.iter().find(|entry| entry.key == key);
        &entry.unwrap_or_else(|| panic!("no key `{key}`")).item.value
    }

    fn subtable<'a>(table: &'a Table, key: &str) -> &'a Table {
        match value(table, key) {
            Value::Table(table) => table,
            other => panic!("`{key}` is {other:?}"),
        }
    }

    #[test]
    fn an_empty_text_is_an_empty_table() {
        assert_eq!(root(""), Table(Vec::new()));
        assert_eq!(root("\n# nothing but a comment\n\n"), Table(Vec::new()));
    }

    #[test]
    fn every_kind_of_value_is_read() {
        let text = "a = \"text\"\nb = 'more'\nc = -3\nd = 0x1F\ne = 1_000\nf = 1.5\ng = 2e3\n\
                    h = [1, \"two\"]\ni = { j = 4 }\nk = true\nl = 1979-05-27\nm = 07:32:00\nn = false\n";
        let table = root(text);
        assert_eq!(value(&table, "a"), &Value::Text("text".to_owned()));
        assert_eq!(value(&table, "b"), &Value::Text("more".to_owned()));
        assert_eq!(value(&table, "c"), &Value::Integer(-3));
        assert_eq!(value(&table, "d"), &Value::Integer(31));
        assert_eq!(value(&table, "e"), &Value::Integer(1000));
        assert_eq!(value(&table, "f"), &Value::Number(1.5));
        assert_eq!(value(&table, "g"), &Value::Number(2000.0));
        let Value::List(items) = value(&table, "h") else {
            panic!("`h` is not a list");
        };
        assert_eq!(items[0].value, Value::Integer(1));
        assert_eq!(items[1].value, Value::Text("two".to_owned()));
        assert_eq!(value(subtable(&table, "i"), "j"), &Value::Integer(4));
        assert_eq!(value(&table, "k"), &Value::Bool(true));
        assert_eq!(value(&table, "n"), &Value::Bool(false));
        for key in ["l", "m"] {
            assert_eq!(value(&table, key), &Value::Other, "{key}");
        }
    }

    #[test]
    fn numbers_beyond_a_number_are_read_as_what_they_are() {
        let table = root("a = inf\nb = -inf\nc = nan\nd = 1e999\ne = 99999999999999999999\n");
        assert_eq!(value(&table, "a"), &Value::Number(f64::INFINITY));
        assert_eq!(value(&table, "b"), &Value::Number(f64::NEG_INFINITY));
        assert!(matches!(value(&table, "c"), Value::Number(number) if number.is_nan()));
        // A number with an exponent that is too large to hold is the
        // largest there is.
        assert_eq!(value(&table, "d"), &Value::Number(f64::INFINITY));
        // A whole number too large to hold is still valid TOML to an
        // editor, so it does not make the file unreadable.
        assert_eq!(value(&table, "e"), &Value::Other);
    }

    #[test]
    fn strings_come_out_as_they_are_meant() {
        let text = "a = \"tab\\there \\\"quoted\\\" \\u00e9\"\nb = 'C:\\Users\\me'\n\
                    c = \"\"\"\nfirst\nsecond\"\"\"\nd = \"\"\n";
        let table = root(text);
        assert_eq!(
            value(&table, "a"),
            &Value::Text("tab\there \"quoted\" é".to_owned())
        );
        assert_eq!(value(&table, "b"), &Value::Text(r"C:\Users\me".to_owned()));
        assert_eq!(value(&table, "c"), &Value::Text("first\nsecond".to_owned()));
        assert_eq!(value(&table, "d"), &Value::Text(String::new()));
    }

    #[test]
    fn keys_are_in_the_order_of_the_file_with_their_lines() {
        let text = "zeta = 1\nalpha = 2\n\n[table]\n\"quoted key\" = 3\nbare = 4\n";
        let table = root(text);
        assert_eq!(
            keys(text, &table),
            [
                ("zeta".to_owned(), 1),
                ("alpha".to_owned(), 2),
                ("table".to_owned(), 4)
            ]
        );
        assert_eq!(
            keys(text, subtable(&table, "table")),
            [("quoted key".to_owned(), 5), ("bare".to_owned(), 6)]
        );
    }

    #[test]
    fn every_way_of_writing_a_table_gives_the_same_table() {
        let headers = "[a.b]\nc = 1\nd = 2\n";
        let dotted = "a.b.c = 1\na.b.d = 2\n";
        let inline = "a = { b = { c = 1, d = 2 } }\n";
        let quoted = "[\"a\".'b']\n\"c\" = 1\n'd' = 2\n";
        for text in [headers, dotted, inline, quoted] {
            let table = root(text);
            let inner = subtable(subtable(&table, "a"), "b");
            assert_eq!(value(inner, "c"), &Value::Integer(1), "{text}");
            assert_eq!(value(inner, "d"), &Value::Integer(2), "{text}");
        }
    }

    #[test]
    fn a_table_that_is_added_to_later_keeps_the_order_of_the_file() {
        let text = "[a]\nx = 1\n[b]\ny = 2\n[a.c]\nz = 3\n";
        let table = root(text);
        assert_eq!(
            keys(text, &table),
            [("a".to_owned(), 1), ("b".to_owned(), 3)]
        );
        assert_eq!(
            keys(text, subtable(&table, "a")),
            [("x".to_owned(), 2), ("c".to_owned(), 5)]
        );
    }

    #[test]
    fn an_array_of_tables_is_a_list_of_tables() {
        let table = root("[[a]]\nb = 1\n[[a]]\nb = 2\n");
        let Value::List(items) = value(&table, "a") else {
            panic!("`a` is not a list");
        };
        assert_eq!(items.len(), 2);
        assert!(
            items
                .iter()
                .all(|item| matches!(item.value, Value::Table(_)))
        );
    }

    #[test]
    fn a_value_is_placed_where_it_is_written() {
        let text = "a = \"text\"  # comment\nb = [\n  1,\n  22,\n]\n";
        let table = root(text);
        let at = |key: &str| {
            let entry = table.0.iter().find(|entry| entry.key == key).unwrap();
            entry.item.at.clone()
        };
        assert_eq!(&text[at("a")], "\"text\"");
        let Value::List(items) = value(&table, "b") else {
            panic!("`b` is not a list");
        };
        assert_eq!(&text[items[1].at.clone()], "22");
        assert_eq!(position(text, items[1].at.start), (4, 3));
    }

    #[test]
    fn windows_line_endings_and_a_byte_order_mark_change_nothing() {
        let text = "\u{feff}[a]\r\nb = 1\r\nc = \"x\"\r\n";
        let table = root(text);
        let inner = subtable(&table, "a");
        assert_eq!(value(inner, "b"), &Value::Integer(1));
        assert_eq!(value(inner, "c"), &Value::Text("x".to_owned()));
        assert_eq!(
            keys(text, inner),
            [("b".to_owned(), 2), ("c".to_owned(), 3)]
        );
    }

    /// Which column of the line a mistake is put at is the parser's choice
    /// and may change with it. The line is what a user goes by.
    #[test]
    fn a_text_that_is_not_toml_says_where_it_stops_being_toml() {
        let cases = [
            ("a = 1\nb = Cascadia Mono\n", 2),
            ("a = 1\n\n[table\nb = 2\n", 3),
            ("a = \"open\nb = 2\n", 1),
            ("a = 1\na = 2\n", 2),
            ("[a]\nb = 1\n[a]\nc = 2\n", 3),
            ("a b = 1\n", 1),
            ("a = #CCCCCC\n", 1),
            ("a = \"C:\\Fonts\\Mono.ttf\"\n", 1),
            ("a = [1, 2\nb = 3\n", 2),
            ("a = 1\n[b]\nc = 1\n\n\n[b]\n", 6),
        ];
        for (text, line) in cases {
            let error = parse(text).expect_err(text);
            let at = error.at.unwrap_or_else(|| panic!("{text:?} has no place"));
            let (found, column) = position(text, at);
            assert_eq!(found, line, "{text:?}: {}", error.message);
            let width = text.lines().nth(line - 1).unwrap().chars().count();
            assert!(
                (1..=width + 1).contains(&column),
                "{text:?}: column {column}"
            );
            assert!(!error.message.is_empty(), "{text:?}");
        }
    }

    #[test]
    fn position_counts_lines_and_characters_from_one() {
        let text = "ab\ncdé f\n";
        assert_eq!(position(text, 0), (1, 1));
        assert_eq!(position(text, 2), (1, 3));
        assert_eq!(position(text, 3), (2, 1));
        // `é` takes two bytes and one column.
        assert_eq!(position(text, 8), (2, 5));
        // Past the end, and inside a character.
        assert_eq!(position(text, 500), (3, 1));
        assert_eq!(position(text, 6), (2, 3));
        assert_eq!(position("", 0), (1, 1));
    }

    /// The mark takes three bytes of the text and no place on the screen.
    #[test]
    fn position_does_not_count_a_byte_order_mark() {
        let text = "\u{feff}ab\ncd\n";
        assert_eq!(position(text, 0), (1, 1));
        assert_eq!(position(text, 3), (1, 1));
        assert_eq!(position(text, 4), (1, 2));
        assert_eq!(position(text, 6), (2, 1));
        assert_eq!(position(text, 7), (2, 2));
        // Only at the very start is it a mark.
        assert_eq!(position("a\n\u{feff}b", 6), (2, 3));
    }

    #[test]
    fn the_lines_of_a_text_are_those_position_gives() {
        let texts = ["", "\n", "ab", "ab\ncdé f\n", "\u{feff}a\r\n\r\nb\n\n"];
        for text in texts {
            let lines = Lines::of(text);
            for offset in 0..text.len() + 3 {
                let line = position(text, offset).0;
                assert_eq!(lines.line(offset), line, "{text:?} at {offset}");
            }
        }
        // A megabyte of short lines, each looked up.
        let long = "a=1\n".repeat(250_000);
        let lines = Lines::of(&long);
        assert_eq!(lines.line(0), 1);
        assert_eq!(lines.line(3), 1);
        assert_eq!(lines.line(4), 2);
        assert_eq!(lines.line(long.len() - 1), 250_000);
        assert_eq!(lines.line(long.len()), 250_001);
    }
}
