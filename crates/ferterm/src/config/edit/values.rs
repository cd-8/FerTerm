//! Any one key of the config file set to a value, or taken out of it, by a
//! change to the text and nothing else: what the settings page does when a
//! setting is changed or put back to its default.
//!
//! This is [`set_color_scheme`](super::set_color_scheme) for every key.
//! The tables are named by their path, `font` or `colors.ansi`, and the
//! key by its name in the last of them.
//!
//! # Setting
//!
//! - Where the file has the key, by whichever way of writing a table, only
//!   its value is replaced.
//! - Where it has the table without the key, a line `key = value` is the
//!   first line of the table, below its header. A table that is an inline
//!   table or is written by dotted keys gets its key in the same way.
//! - Where it has no such table, or only tables within it, the table is
//!   added at the end, after a blank line, with the line in it.
//!
//! A file that is empty gives a file that is only that table. The line
//! breaks the file has, `\n` or `\r\n`, are the ones that are added, and a
//! byte order mark stays where it is.
//!
//! # Taking out
//!
//! The line the key is on goes, with the lines that its value takes if it
//! takes several, and a comment at the end of them. Comments on lines of
//! their own stay, and so does the header of a table that is left with
//! nothing in it. A key in an inline table goes with the comma next to it.
//! A key that the file has not got is taken out already, and the text is
//! given back as it was.
//!
//! # Certainty
//!
//! What is written is checked before it is given back: it has to be TOML
//! that holds what the file did, whole table by whole table, but for the key,
//! which is what was asked for or is not there. A file that is not valid
//! TOML is not changed. Where no way of making the change checks out, the
//! answer says so, and what to do by hand.

use super::super::document::{self, Entry, Table, Value};
use super::super::read::on_a_big_stack;
use super::{Line, quoted};

/// What a key is set to, as the file's values are: a number is whole or
/// not, and what a setting calls a choice or a colour is text.
#[derive(Clone, Debug, PartialEq)]
pub enum Literal {
    Flag(bool),
    Integer(i64),
    Number(f64),
    Text(String),
    Texts(Vec<String>),
}

impl Literal {
    /// The value as TOML writes it. A string with a backslash in it and
    /// nothing that needs an escape is in single quotes, as the example
    /// file advises for a path; every other is in double quotes.
    ///
    /// # Errors
    ///
    /// A message for the user for a number that is not a number: TOML has
    /// those, and no setting takes them.
    pub fn toml(&self) -> Result<String, String> {
        Ok(match self {
            Literal::Flag(flag) => flag.to_string(),
            Literal::Integer(whole) => whole.to_string(),
            Literal::Number(number) if number.is_finite() => number.to_string(),
            Literal::Number(_) => return Err("that is not a number".to_owned()),
            Literal::Text(text) => string(text),
            Literal::Texts(items) => {
                let items: Vec<String> = items.iter().map(|item| string(item)).collect();
                format!("[{}]", items.join(", "))
            }
        })
    }

    /// Whether the value the file has read as is this one. A whole number
    /// is the same as a number that is not written with a fraction.
    fn matches(&self, value: &Value) -> bool {
        match (self, value) {
            (Literal::Flag(one), Value::Bool(other)) => one == other,
            (Literal::Integer(one), Value::Integer(other)) => one == other,
            (Literal::Number(one), Value::Number(other)) => one == other,
            (Literal::Number(one), Value::Integer(other)) => *one == *other as f64,
            (Literal::Text(one), Value::Text(other)) => one == other,
            (Literal::Texts(ones), Value::List(items)) => {
                ones.len() == items.len()
                    && ones
                        .iter()
                        .zip(items)
                        .all(|(one, item)| item.value == Value::Text(one.clone()))
            }
            _ => false,
        }
    }
}

/// `text` as a TOML string: in single quotes when it has a backslash and
/// nothing that cannot stand in them, which a path has, and otherwise as
/// [`quoted`] has it.
fn string(text: &str) -> String {
    let literal =
        text.contains('\\') && !text.contains('\'') && !text.chars().any(char::is_control);
    if literal {
        format!("'{text}'")
    } else {
        quoted(text)
    }
}

/// The text of a config file with the key `key` of the table at the path
/// `table` set to `value`, and everything else in it as it was, character for
/// character.
///
/// # Errors
///
/// Returns a message for the user, which says what to do by hand, if the
/// file is not valid TOML, or it is written so that the key cannot be put
/// in with certainty, or the value is a number that is none.
pub fn set_value(text: &str, table: &str, key: &str, value: &Literal) -> Result<String, String> {
    let written = value.toml()?;
    let done = on_a_big_stack(|| set(text, table, key, value, &written))??;
    done.ok_or_else(|| {
        format!(
            "the setting cannot be put in the file with certainty: add the line \
             {key} = {written} to its [{table}] table by hand"
        )
    })
}

/// The text of a config file without the key `key` of the table at the path
/// `table`, and everything else in it as it was. A text that has no such key
/// is given back as it is.
///
/// # Errors
///
/// Returns a message for the user, which says what to do by hand, if the
/// file is not valid TOML, or the key is written so that it cannot be taken
/// out with certainty.
pub fn remove_value(text: &str, table: &str, key: &str) -> Result<String, String> {
    let done = on_a_big_stack(|| remove(text, table, key))??;
    done.ok_or_else(|| {
        format!(
            "the setting cannot be taken out of the file with certainty: delete \
             {key} from its [{table}] table by hand"
        )
    })
}

/// What [`set_value`] does, on the stack of the thread it is called on.
/// `Ok(None)` is a file that is valid and in which no way of putting the
/// value in was found that checks out.
fn set(
    text: &str,
    table: &str,
    key: &str,
    value: &Literal,
    written: &str,
) -> Result<Option<String>, String> {
    let root = parsed(text, "set")?;
    let tables: Vec<&str> = table.split('.').collect();
    let line = Line::of(text);
    let setting = format!("{key} = {written}");
    let candidates = match find(&root, &tables, key) {
        Found::Blocked => return Ok(None),
        Found::Key(entry) if matches!(entry.item.value, Value::Table(_)) => return Ok(None),
        Found::Key(entry) => vec![replaced(text, entry, written)],
        Found::Table(holder) => vec![
            // Below the header `[table]`, wherever the file has it.
            after_header(text, &tables, &setting, line),
            // Within an inline table: `table = { ... }`.
            in_inline_table(text, holder, &setting),
            // Among dotted keys at the top of the file: `table.key = ...`.
            among_dotted_keys(text, &root, &tables, &setting, line),
            appended(text, &tables, &setting, line),
        ],
        // Somewhere along the path there is no table, which is then a table
        // of its own, or one that is among dotted keys.
        Found::Missing => vec![
            among_dotted_keys(text, &root, &tables, &setting, line),
            appended(text, &tables, &setting, line),
        ],
    };
    let mut path = tables;
    path.push(key);
    for candidate in candidates.into_iter().flatten() {
        if is_as_before_but_the_key(&root, &candidate, &path, Some(value)) {
            return Ok(Some(candidate));
        }
    }
    Ok(None)
}

/// What [`remove_value`] does, on the stack of the thread it is called on.
fn remove(text: &str, table: &str, key: &str) -> Result<Option<String>, String> {
    let root = parsed(text, "taken out")?;
    let tables: Vec<&str> = table.split('.').collect();
    let entry = match find(&root, &tables, key) {
        Found::Key(entry) => entry,
        Found::Blocked => return Ok(None),
        // Nothing to take out.
        Found::Table(_) | Found::Missing => return Ok(Some(text.to_owned())),
    };
    let mut path = tables;
    path.push(key);
    let candidates = [
        whole_lines(text, entry),
        with_next_comma(text, entry),
        with_previous_comma(text, entry),
        alone(text, entry),
    ];
    for candidate in candidates.into_iter().flatten() {
        if is_as_before_but_the_key(&root, &candidate, &path, None) {
            return Ok(Some(candidate));
        }
    }
    Ok(None)
}

/// The text read as TOML, or why it is not, for a user who is told that the
/// key cannot be `done` to it.
fn parsed(text: &str, done: &str) -> Result<Table, String> {
    document::parse(text).map_err(|error| {
        format!(
            "the file is not valid TOML ({}), so the setting cannot be {done} in it: put \
             that right first",
            error.message
        )
    })
}

/// What the file has at a path of tables and a key.
enum Found<'a> {
    /// The key, with its value.
    Key(&'a Entry),
    /// The table that has no such key, as the entry that holds it. A table
    /// at the top of the file is held by the entry of the same name.
    Table(&'a Entry),
    /// Some table of the path is not in the file.
    Missing,
    /// Something of the path is in the file and is not a table.
    Blocked,
}

fn find<'a>(root: &'a Table, tables: &[&str], key: &str) -> Found<'a> {
    let mut within = root;
    let mut holder = None;
    for name in tables {
        let Some(entry) = within.0.iter().find(|entry| entry.key == *name) else {
            return Found::Missing;
        };
        let Value::Table(inner) = &entry.item.value else {
            return Found::Blocked;
        };
        within = inner;
        holder = Some(entry);
    }
    match (within.0.iter().find(|entry| entry.key == key), holder) {
        (Some(entry), _) => Found::Key(entry),
        (None, Some(holder)) => Found::Table(holder),
        // No table in the path: keys at the top of the file, which no
        // setting has.
        (None, None) => Found::Missing,
    }
}

/// The text with the value of `entry` replaced.
fn replaced(text: &str, entry: &Entry, written: &str) -> Option<String> {
    let at = &entry.item.at;
    let (before, after) = (text.get(..at.start)?, text.get(at.end..)?);
    Some(format!("{before}{written}{after}"))
}

/// The text with `setting` on a line of its own below the header of the
/// table at the path `tables`, the first the text has.
fn after_header(text: &str, tables: &[&str], setting: &str, line: Line) -> Option<String> {
    let mut start = 0;
    for each in text.split_inclusive('\n') {
        let end = start + each.len();
        if is_header_of(each, tables) {
            let (before, after) = (text.get(..end)?, text.get(end..)?);
            // The header may be the last line, with nothing after it.
            let mut inserted = before.to_owned();
            if !each.ends_with('\n') {
                inserted.push_str(line.0);
            }
            inserted.push_str(setting);
            inserted.push_str(line.0);
            inserted.push_str(after);
            return Some(inserted);
        }
        start = end;
    }
    None
}

/// Whether a line of a file is the header `[a.b]` of the table at the path
/// `tables`, as TOML has it: within the brackets each key may be quoted and
/// have blanks around it, and a comment may follow. The header of an array
/// of tables is none.
fn is_header_of(line: &str, tables: &[&str]) -> bool {
    let line = line.trim_start_matches('\u{feff}').trim();
    let Some(inside) = line
        .strip_prefix('[')
        .filter(|inside| !inside.starts_with('['))
    else {
        return false;
    };
    let Some((names, rest)) = inside.split_once(']') else {
        return false;
    };
    let rest = rest.trim_start();
    if !(rest.is_empty() || rest.starts_with('#')) {
        return false;
    }
    let unquoted = |name: &str| {
        let name = name.trim();
        [('"', '"'), ('\'', '\'')]
            .iter()
            .find_map(|(open, close)| name.strip_prefix(*open)?.strip_suffix(*close))
            .unwrap_or(name)
            .to_owned()
    };
    names
        .split('.')
        .map(unquoted)
        .eq(tables.iter().map(|name| (*name).to_owned()))
}

/// The text with `setting` first in the inline table that `holder` is, if it
/// is one.
fn in_inline_table(text: &str, holder: &Entry, setting: &str) -> Option<String> {
    let Value::Table(table) = &holder.item.value else {
        return None;
    };
    let at = holder.item.at.clone();
    let braces = text.get(at.clone())?;
    if !braces.starts_with('{') || !braces.ends_with('}') {
        return None;
    }
    let inner = at.start + 1..at.end - 1;
    let (before, after) = (text.get(..inner.start)?, text.get(inner.end..)?);
    let kept = text.get(inner)?;
    let others = if table.0.is_empty() {
        String::new()
    } else {
        format!(",{kept}")
    };
    // One space either side, which is how an inline table is written.
    let spaced = if table.0.is_empty() { " " } else { "" };
    Some(format!("{before} {setting}{others}{spaced}{after}"))
}

/// The text with the setting, as a dotted key, on a line of its own above the
/// line that has the first dotted key of the first table of the path, if
/// that is how the file has it.
fn among_dotted_keys(
    text: &str,
    root: &Table,
    tables: &[&str],
    setting: &str,
    line: Line,
) -> Option<String> {
    let first = root.0.iter().find(|entry| entry.key == tables[0])?;
    let start = text.get(..first.key_at)?.rfind('\n').map_or(0, |at| at + 1);
    // A byte order mark is not on a line of its own.
    let mark = if start == 0 && text.starts_with('\u{feff}') {
        '\u{feff}'.len_utf8()
    } else {
        0
    };
    let start = start + mark;
    let before = text.get(start..first.key_at)?;
    let after = text.get(first.key_at..)?;
    // The key is the first thing on its line and continues as a dotted one.
    let dotted = after.starts_with(&format!("{}.", tables[0]))
        || after.starts_with(&format!("\"{}\".", tables[0]));
    if !before.trim().is_empty() || !dotted {
        return None;
    }
    let mut inserted = text.get(..start)?.to_owned();
    inserted.push_str(&format!("{}.{setting}{}", tables.join("."), line.0));
    inserted.push_str(text.get(start..)?);
    Some(inserted)
}

/// The text with the table at the path `tables`, that holds the setting,
/// added at the end, after a blank line unless the file has none or is
/// blank. A file of nothing but blanks is replaced by the table.
fn appended(text: &str, tables: &[&str], setting: &str, line: Line) -> Option<String> {
    let mut appended = String::new();
    if !text.trim().is_empty() {
        appended.push_str(text);
        if !appended.ends_with('\n') {
            appended.push_str(line.0);
        }
        if !appended.ends_with("\n\n") && !appended.ends_with("\r\n\r\n") {
            appended.push_str(line.0);
        }
    }
    let ending = line.0;
    appended.push_str(&format!("[{}]{ending}{setting}{ending}", tables.join(".")));
    Some(appended)
}

/// The text without the lines that `entry` is on: from the start of the
/// line that its key is on to the end of the line that its value ends on,
/// with the line break. Only where nothing else is on them but a comment
/// and the dotted keys that lead to the key.
fn whole_lines(text: &str, entry: &Entry) -> Option<String> {
    let mark = if text.starts_with('\u{feff}') {
        '\u{feff}'.len_utf8()
    } else {
        0
    };
    let start = text
        .get(..entry.key_at)?
        .rfind('\n')
        .map_or(mark, |at| at + 1);
    let leading = text.get(start..entry.key_at)?;
    let own = |c: char| c.is_alphanumeric() || c.is_whitespace() || "._-\"'".contains(c);
    if !leading.chars().all(own) {
        return None;
    }
    let value_end = entry.item.at.end;
    let end = text
        .get(value_end..)?
        .find('\n')
        .map_or(text.len(), |at| value_end + at + 1);
    let trailing = text.get(value_end..end)?.trim();
    if !(trailing.is_empty() || trailing.starts_with('#')) {
        return None;
    }
    Some(format!("{}{}", text.get(..start)?, text.get(end..)?))
}

/// The text without `entry`, from its key to the end of its value and the
/// comma that follows, for a key in an inline table that is not the last.
fn with_next_comma(text: &str, entry: &Entry) -> Option<String> {
    let end = entry.item.at.end;
    let rest = text.get(end..)?;
    let after_blanks = rest.trim_start();
    let comma = after_blanks.strip_prefix(',')?;
    let kept = comma.trim_start_matches([' ', '\t']);
    let next = text.len() - kept.len();
    Some(format!(
        "{}{}",
        text.get(..entry.key_at)?,
        text.get(next..)?
    ))
}

/// The text without `entry`, from the comma before its key to the end of its
/// value, for the last key of an inline table.
fn with_previous_comma(text: &str, entry: &Entry) -> Option<String> {
    let before = text.get(..entry.key_at)?;
    let kept = before.trim_end().strip_suffix(',')?;
    Some(format!("{kept}{}", text.get(entry.item.at.end..)?))
}

/// The text without `entry`, from its key to the end of its value and nothing
/// else, for the only key of an inline table.
fn alone(text: &str, entry: &Entry) -> Option<String> {
    Some(format!(
        "{}{}",
        text.get(..entry.key_at)?,
        text.get(entry.item.at.end..)?
    ))
}

/// Whether `candidate` is valid TOML that holds what `before` does, but for
/// the key at the end of `path`, which is `value` in it, or is not there with
/// `None`.
fn is_as_before_but_the_key(
    before: &Table,
    candidate: &str,
    path: &[&str],
    value: Option<&Literal>,
) -> bool {
    let Ok(after) = document::parse(candidate) else {
        return false;
    };
    let mut at = &after;
    let (key, tables) = path
        .split_last()
        .map_or(("", &[][..]), |(key, tables)| (*key, tables));
    for name in tables {
        let inner = at.0.iter().find(|entry| entry.key == *name);
        match inner.map(|entry| &entry.item.value) {
            Some(Value::Table(table)) => at = table,
            _ => return false,
        }
    }
    let has = at.0.iter().find(|entry| entry.key == key);
    let key_is_right = match (value, has) {
        (Some(literal), Some(entry)) => literal.matches(&entry.item.value),
        (None, None) => true,
        _ => false,
    };
    key_is_right && same_but(before, &after, path)
}

/// Whether two tables hold the same, but for the key at the end of `path`,
/// which is whatever either has, within the tables that lead to it. A table
/// of the path that `before` has not is an empty one.
fn same_but(before: &Table, after: &Table, path: &[&str]) -> bool {
    let Some((head, rest)) = path.split_first() else {
        return same_table(before, after);
    };
    let others = |table: &Table| table.0.iter().filter(|entry| entry.key != *head).count();
    let same_others = others(before) == others(after)
        && before
            .0
            .iter()
            .filter(|entry| entry.key != *head)
            .all(|entry| {
                let twin = after.0.iter().find(|other| other.key == entry.key);
                twin.is_some_and(|twin| same_value(&entry.item.value, &twin.item.value))
            });
    if rest.is_empty() {
        return same_others;
    }
    let (Ok(was), Ok(Some(is))) = (table_in(before, head), table_in(after, head)) else {
        return false;
    };
    let empty = Table(Vec::new());
    same_others && same_but(was.unwrap_or(&empty), is, rest)
}

/// The table called `name` in `table`: none if there is no such key, and an
/// error if what is there is not a table.
fn table_in<'a>(table: &'a Table, name: &str) -> Result<Option<&'a Table>, ()> {
    match table.0.iter().find(|entry| entry.key == name) {
        None => Ok(None),
        Some(entry) => match &entry.item.value {
            Value::Table(inner) => Ok(Some(inner)),
            _ => Err(()),
        },
    }
}

/// Whether two tables hold the same keys with the same values, wherever
/// the text has them.
fn same_table(one: &Table, other: &Table) -> bool {
    one.0.len() == other.0.len()
        && one.0.iter().all(|entry| {
            let twin = other.0.iter().find(|twin| twin.key == entry.key);
            twin.is_some_and(|twin| same_value(&entry.item.value, &twin.item.value))
        })
}

/// Whether two values are the same, wherever the text has them.
fn same_value(one: &Value, other: &Value) -> bool {
    match (one, other) {
        (Value::List(ones), Value::List(others)) => {
            ones.len() == others.len()
                && ones
                    .iter()
                    .zip(others)
                    .all(|(one, other)| same_value(&one.value, &other.value))
        }
        (Value::Table(one), Value::Table(other)) => same_table(one, other),
        (one, other) => one == other,
    }
}

#[cfg(test)]
mod tests;
