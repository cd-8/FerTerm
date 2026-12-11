//! Changes to the text of a config file that the program makes itself.
//!
//! The file is the user's: they wrote it, and it has their comments, their
//! order, and their own way with quotes and blanks. A change made to it
//! is a change to its text and to nothing else, and where the text cannot
//! be changed with certainty it is left alone and the user is told, to do
//! it by hand.
//!
//! The changes there are:
//!
//! - the colour scheme, which is chosen from a list while the program runs:
//!   [`set_color_scheme`];
//! - any one key, which the settings page sets or takes out, as the user
//!   changes a setting or puts it back to its default: `values`;
//! - the profiles, which are tables of their own: `profiles`.

use super::document::{self, Entry, Table, Value};
use super::read::on_a_big_stack;

// Profiles as `[[profiles]]` tables: put in, replaced and taken out.
mod profiles;

pub use profiles::{profile_problems, put_profile, take_profile};

// Any one key set to a value, or taken out.
mod values;

pub use values::{Literal, remove_value, set_value};

/// The text of a config file with its colour scheme set to `name`, and
/// everything else in it as it was, character for character.
///
/// - Where the file has a `scheme` key in `[colors]`, by whichever way of
///   writing a table, only its value is replaced.
/// - Where it has a `[colors]` table without one, a line `scheme = "name"`
///   is the first line of the table, below its header. A `colors` that is an
///   inline table or written by dotted keys gets its key in the same way.
/// - Where it has no `colors` at all, or only tables within it, such as
///   `[colors.ansi]`, a `[colors]` table with the line is added at the end,
///   after a blank line.
///
/// A file that is empty gives a file that is only that table. The line
/// breaks the file has, `\n` or `\r\n`, are the ones that are added, and a
/// byte order mark stays where it is.
///
/// What is written is checked before it is given back: it has to be TOML
/// that is as the file was in everything but the scheme.
///
/// # Errors
///
/// Returns a message for the user, which says what to do by hand, if the
/// file is not valid TOML or it is written so that the scheme cannot be
/// put in with certainty.
pub fn set_color_scheme(text: &str, name: &str) -> Result<String, String> {
    // On the stack that any TOML text may need, as when it is read.
    let done = on_a_big_stack(|| edited(text, name))??;
    done.ok_or_else(|| {
        format!(
            "the scheme cannot be put in the file with certainty: add the line \
             scheme = {} to its [colors] table by hand",
            quoted(name)
        )
    })
}

/// What [`set_color_scheme`] does, on the stack of the thread it is called
/// on. `Ok(None)` is a file that is valid and in which no way of putting
/// the scheme in was found that checks out.
fn edited(text: &str, name: &str) -> Result<Option<String>, String> {
    let root = document::parse(text).map_err(|error| {
        format!(
            "the file is not valid TOML ({}), so the scheme cannot be put in it: put \
             that right first",
            error.message
        )
    })?;
    let line = Line::of(text);
    let candidates = match root.0.iter().find(|entry| entry.key == "colors") {
        None => vec![appended(text, name, line)],
        Some(colors) => match &colors.item.value {
            Value::Table(table) => match table.0.iter().find(|entry| entry.key == "scheme") {
                Some(scheme) => vec![replaced(text, scheme, name)],
                None => insertions(text, colors, name, line),
            },
            // `colors = 3`: not a table to put a scheme in.
            _ => return Ok(None),
        },
    };
    for candidate in candidates.into_iter().flatten() {
        if is_as_before_but_the_scheme(&root, &candidate, name) {
            return Ok(Some(candidate));
        }
    }
    Ok(None)
}

/// The text with the value of the key `scheme` replaced.
fn replaced(text: &str, scheme: &Entry, name: &str) -> Option<String> {
    let at = &scheme.item.at;
    let (before, after) = (text.get(..at.start)?, text.get(at.end..)?);
    Some(format!("{before}{}{after}", quoted(name)))
}

/// The ways there are of putting the key `scheme` into the table `colors`,
/// which has none, from the likeliest to the least. Each is a text; the one
/// that turns out right is the one that is used.
fn insertions(text: &str, colors: &Entry, name: &str, line: Line) -> Vec<Option<String>> {
    let setting = format!("scheme = {}", quoted(name));
    vec![
        // Below the header `[colors]`, wherever the file has it.
        after_header(text, &setting, line),
        // Within an inline table: `colors = { ... }`.
        in_inline_table(text, colors, &setting),
        // Among dotted keys at the top of the file: `colors.cursor = ...`.
        among_dotted_keys(text, colors, name, line),
        // Where there is no `[colors]` of its own, only tables below it, a
        // table of its own that follows them all.
        appended(text, name, line),
    ]
}

/// The text with `setting` on a line of its own below the header
/// `[colors]`, the first the text has.
fn after_header(text: &str, setting: &str, line: Line) -> Option<String> {
    let mut start = 0;
    for each in text.split_inclusive('\n') {
        let end = start + each.len();
        if is_header_of_colors(each) {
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

/// Whether a line of a file is `[colors]`, as TOML has it: within the
/// brackets the key may be quoted and have blanks around it, and a comment
/// may follow.
fn is_header_of_colors(line: &str) -> bool {
    let line = line.trim_start_matches('\u{feff}').trim();
    let Some(inside) = line.strip_prefix('[') else {
        return false;
    };
    let Some((key, rest)) = inside.split_once(']') else {
        return false;
    };
    let rest = rest.trim_start();
    if !(rest.is_empty() || rest.starts_with('#')) {
        return false;
    }
    let key = key.trim();
    let unquoted = [('"', '"'), ('\'', '\'')]
        .iter()
        .find_map(|(open, close)| key.strip_prefix(*open)?.strip_suffix(*close))
        .unwrap_or(key);
    unquoted == "colors"
}

/// The text with `setting` first in the inline table that `colors` is, if
/// it is one.
fn in_inline_table(text: &str, colors: &Entry, setting: &str) -> Option<String> {
    let Value::Table(table) = &colors.item.value else {
        return None;
    };
    let at = colors.item.at.clone();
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

/// The text with `colors.scheme = "name"` on a line of its own above the
/// line that has the first dotted key of `colors`, if that is how the file
/// has it.
fn among_dotted_keys(text: &str, colors: &Entry, name: &str, line: Line) -> Option<String> {
    let start = text
        .get(..colors.key_at)?
        .rfind('\n')
        .map_or(0, |at| at + 1);
    // A byte order mark is not on a line of its own.
    let mark = if start == 0 && text.starts_with('\u{feff}') {
        '\u{feff}'.len_utf8()
    } else {
        0
    };
    let start = start + mark;
    let before = text.get(start..colors.key_at)?;
    let after = text.get(colors.key_at..)?;
    // The key is the first thing on its line and continues as a dotted one.
    let dotted = after.starts_with("colors.") || after.starts_with("\"colors\".");
    if !before.trim().is_empty() || !dotted {
        return None;
    }
    let mut inserted = text.get(..start)?.to_owned();
    inserted.push_str(&format!("colors.scheme = {}{}", quoted(name), line.0));
    inserted.push_str(text.get(start..)?);
    Some(inserted)
}

/// The text with a table `[colors]` that holds the scheme added at the end,
/// after a blank line unless the file has none or is blank. A file of
/// nothing but blanks is replaced by the table.
fn appended(text: &str, name: &str, line: Line) -> Option<String> {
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
    let setting = format!("scheme = {}", quoted(name));
    appended.push_str(&format!("[colors]{ending}{setting}{ending}"));
    Some(appended)
}

/// What a line of the file ends with: the ending of the first line that
/// has one, which the lines that are added are given too.
#[derive(Clone, Copy)]
struct Line(&'static str);

impl Line {
    fn of(text: &str) -> Line {
        match text.find('\n') {
            Some(at) if text[..at].ends_with('\r') => Line("\r\n"),
            _ => Line("\n"),
        }
    }
}

/// `name` as a TOML string, in double quotes.
fn quoted(name: &str) -> String {
    let mut quoted = String::from('"');
    for character in name.chars() {
        match character {
            '"' => quoted.push_str("\\\""),
            '\\' => quoted.push_str("\\\\"),
            '\n' => quoted.push_str("\\n"),
            '\r' => quoted.push_str("\\r"),
            '\t' => quoted.push_str("\\t"),
            control if control.is_control() => {
                quoted.push_str(&format!("\\u{:04X}", u32::from(control)));
            }
            other => quoted.push(other),
        }
    }
    quoted.push('"');
    quoted
}

/// Whether `candidate` is valid TOML that holds what `before` does, but
/// for `colors.scheme`, which is `name` in it.
fn is_as_before_but_the_scheme(before: &Table, candidate: &str, name: &str) -> bool {
    let Ok(after) = document::parse(candidate) else {
        return false;
    };
    let scheme_is_set = after
        .0
        .iter()
        .find(|entry| entry.key == "colors")
        .and_then(|colors| match &colors.item.value {
            Value::Table(table) => table.0.iter().find(|entry| entry.key == "scheme"),
            _ => None,
        })
        .is_some_and(|scheme| scheme.item.value == Value::Text(name.to_owned()));
    // The tables that `colors` is, and `scheme`, are what may differ.
    let others = |table: &Table| {
        let mut all = Vec::new();
        flatten(table, "", &mut all);
        all.retain(|(path, _)| path != "colors" && path != "colors.scheme");
        all
    };
    scheme_is_set && others(before) == others(&after)
}

/// Every key of `table` and of the tables below it, as a path of keys with
/// what the key has, which is the value as text and none of its places in
/// the text.
fn flatten(table: &Table, path: &str, into: &mut Vec<(String, String)>) {
    for entry in &table.0 {
        let here = if path.is_empty() {
            entry.key.clone()
        } else {
            format!("{path}.{}", entry.key)
        };
        into.push((here.clone(), shown(&entry.item.value)));
        if let Value::Table(inner) = &entry.item.value {
            flatten(inner, &here, into);
        }
    }
}

/// A value as text, without where it was.
fn shown(value: &Value) -> String {
    match value {
        Value::List(items) => {
            let items: Vec<String> = items.iter().map(|item| shown(&item.value)).collect();
            format!("[{}]", items.join(", "))
        }
        Value::Table(_) => "table".to_owned(),
        other => format!("{other:?}"),
    }
}

#[cfg(test)]
mod tests;
