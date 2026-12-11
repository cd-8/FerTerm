//! Every setting of the config file said for a person: what it is called,
//! what it takes, what it does, what it is without being set, and what the
//! user's file has set it to.
//!
//! None of that is written a second time. The names and what each key takes
//! are the layout's (`layout`), and what a key does and what it is at its
//! default are in `docs/config.example.toml`, which is compiled in as the
//! example for new files is: each key has the comment above it, and the line
//! that sets it, which is commented out where the colour of the scheme is
//! the default. The tests hold the three to one another: a key that the
//! layout has and the example has no words for is a failed test.
//!
//! # What the example says of a key
//!
//! The lines of comment directly above the key's line, up to a blank line or
//! the line of another key. A comment is a few paragraphs; a paragraph that
//! is indented, as a list or a table is, is left out with the sentence
//! before it that ends in a colon, which only leads into it. A key with no
//! comment of its own, as the colours of `[colors.ansi]` have none, is
//! described by the comment above its table.
//!
//! # What the user's file says of it
//!
//! [`given_in`] reads the text of a file, as the settings are read from it,
//! and says for each setting whether the file sets it, and to what. A value
//! that the file has and the key cannot take is [`Given::Invalid`]: it is
//! warned of when the file is read, and the setting is at its default.
//!
//! # Writing
//!
//! What is typed for a setting is made a [`Literal`] by [`Setting::parse`],
//! with the limits of the key checked, and the text edits of `edit` put it in
//! the file.

use std::ops::RangeInclusive;
use std::sync::OnceLock;

use super::document::{self, Value};
use super::edit::Literal;
use super::layout::{ROOT, Takes};
use super::read::on_a_big_stack;
use super::schemes;

/// The file that users copy from, which this is made from.
const EXAMPLE: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../docs/config.example.toml"
));

/// The table that is the first section, since colours are what is most
/// often changed. The others follow in the order the example has them.
const FIRST: &str = "colors";

/// What a setting takes, as far as a person is concerned: how it is changed,
/// and within which limits.
#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    /// `true` or `false`.
    Flag,
    /// One of a few words.
    Choice(&'static [&'static str]),
    /// A whole number between two limits.
    Count(RangeInclusive<i64>),
    /// A number between two limits, whole or not.
    Number(RangeInclusive<f32>),
    /// A string.
    Text,
    /// An array of strings.
    Texts,
    /// So many keys to type, between two limits, that are all different.
    Alphabet(RangeInclusive<usize>),
    /// A colour, written as `#RRGGBB`.
    Color,
    /// The name of a colour scheme.
    Scheme,
}

/// What the user's file has for a setting.
#[derive(Clone, Debug, PartialEq)]
pub enum Given {
    /// A value that the key takes.
    Valid(Literal),
    /// Something that the key does not take, as the file has it.
    Invalid(String),
}

/// One key of the config file.
pub struct Setting {
    /// The table the key is in, by its path: `font`, or `colors.ansi`.
    pub table: String,
    /// The key's name in that table.
    pub key: &'static str,
    /// The name to show: the key's, with the tables of its section that it
    /// is in before it.
    pub label: String,
    pub kind: Kind,
    /// What the key does, in the words of the example file: paragraphs with
    /// a blank line between them, each a single line.
    pub about: String,
    /// What the key is without a setting of the user's.
    pub default: Literal,
    takes: &'static Takes,
}

/// The settings of one table of the file and the tables within it.
pub struct Section {
    /// The table, as the file names it.
    pub table: &'static str,
    /// What the section is called.
    pub title: String,
    /// What the example says of the table, as it does of a key: empty where
    /// it says nothing.
    pub about: String,
    /// Every key of the table and of the tables within it, in the order the
    /// example has them.
    pub settings: Vec<Setting>,
}

/// Every section there is, the first being that of the colours and the
/// others being in the order of the example file. Worked out once.
pub fn sections() -> &'static [Section] {
    static SECTIONS: OnceLock<Vec<Section>> = OnceLock::new();
    SECTIONS.get_or_init(|| described(EXAMPLE))
}

impl Setting {
    /// Where the key is in the file, as a dotted path: `font.size`.
    pub fn path(&self) -> String {
        format!("{}.{}", self.table, self.key)
    }

    /// What the key takes, in the words a warning has for it: `a whole
    /// number from 20 to 1000`.
    pub fn expected(&self) -> String {
        self.takes.expected()
    }

    /// What the key is made of what is typed, with the limits of the key
    /// checked and a colour or a scheme put as the file writes it.
    ///
    /// # Errors
    ///
    /// What the key takes, in words, where what was typed is not that.
    pub fn parse(&self, typed: &str) -> Result<Literal, String> {
        let wrong = || Err(format!("expected {}", self.takes.expected()));
        match &self.kind {
            Kind::Flag => match typed.trim().to_ascii_lowercase().as_str() {
                "true" => Ok(Literal::Flag(true)),
                "false" => Ok(Literal::Flag(false)),
                _ => wrong(),
            },
            Kind::Choice(words) => {
                let typed = typed.trim();
                let word = words.iter().find(|word| word.eq_ignore_ascii_case(typed));
                word.map_or_else(wrong, |word| Ok(Literal::Text((*word).to_owned())))
            }
            Kind::Count(limits) => match typed.trim().parse::<i64>() {
                Ok(count) if limits.contains(&count) => Ok(Literal::Integer(count)),
                _ => wrong(),
            },
            Kind::Number(limits) => match typed.trim().parse::<f64>() {
                Ok(number) if number.is_finite() && limits.contains(&(number as f32)) => {
                    Ok(Literal::Number(number))
                }
                _ => wrong(),
            },
            Kind::Text => Ok(Literal::Text(typed.to_owned())),
            Kind::Texts => {
                let items = typed
                    .split(',')
                    .map(str::trim)
                    .filter(|item| !item.is_empty());
                Ok(Literal::Texts(items.map(str::to_owned).collect()))
            }
            Kind::Alphabet(limits) => {
                let keys: Vec<char> = typed.chars().collect();
                if is_alphabet(&keys, limits) {
                    Ok(Literal::Text(typed.to_owned()))
                } else {
                    wrong()
                }
            }
            Kind::Color => match color(typed.trim()) {
                Some(color) => Ok(Literal::Text(color)),
                None => wrong(),
            },
            Kind::Scheme => match schemes::find(typed.trim()) {
                Some(scheme) => Ok(Literal::Text(scheme.name.to_owned())),
                None => wrong(),
            },
        }
    }

    /// What `value` is for this key, if the key takes it.
    fn read(&self, value: &Value) -> Option<Literal> {
        match (&self.kind, value) {
            (Kind::Flag, Value::Bool(flag)) => Some(Literal::Flag(*flag)),
            (Kind::Choice(words), Value::Text(word)) => words
                .contains(&word.as_str())
                .then(|| Literal::Text(word.clone())),
            (Kind::Count(limits), Value::Integer(count)) => {
                limits.contains(count).then_some(Literal::Integer(*count))
            }
            (Kind::Number(limits), Value::Integer(whole)) => {
                let number = *whole as f64;
                limits
                    .contains(&(number as f32))
                    .then_some(Literal::Number(number))
            }
            (Kind::Number(limits), Value::Number(number)) => limits
                .contains(&(*number as f32))
                .then_some(Literal::Number(*number)),
            (Kind::Text, Value::Text(text)) => Some(Literal::Text(text.clone())),
            (Kind::Texts, Value::List(items)) => {
                let texts = items.iter().map(|item| match &item.value {
                    Value::Text(text) => Some(text.clone()),
                    _ => None,
                });
                texts.collect::<Option<Vec<_>>>().map(Literal::Texts)
            }
            (Kind::Alphabet(limits), Value::Text(keys)) => {
                let chars: Vec<char> = keys.chars().collect();
                is_alphabet(&chars, limits).then(|| Literal::Text(keys.clone()))
            }
            (Kind::Color, Value::Text(text)) => color(text).map(Literal::Text),
            (Kind::Scheme, Value::Text(name)) => {
                schemes::find(name).map(|scheme| Literal::Text(scheme.name.to_owned()))
            }
            _ => None,
        }
    }
}

/// What the user's file has for each setting of each section, in their
/// order: `None` where it sets none.
///
/// # Errors
///
/// A message for the user if the text is not valid TOML.
pub fn given_in(text: &str) -> Result<Vec<Vec<Option<Given>>>, String> {
    let root = on_a_big_stack(|| {
        let root = document::parse(text).map_err(|error| {
            format!(
                "the file is not valid TOML ({}): put that right first",
                error.message
            )
        })?;
        Ok::<_, String>(
            sections()
                .iter()
                .map(|section| given_of(section, text, &root))
                .collect(),
        )
    })??;
    Ok(root)
}

/// The settings of `section` as the document `root`, which is `text`, has
/// them.
fn given_of(section: &Section, text: &str, root: &document::Table) -> Vec<Option<Given>> {
    let find = |setting: &Setting| {
        let mut within = root;
        for name in setting.table.split('.') {
            let entry = within.0.iter().find(|entry| entry.key == name)?;
            let Value::Table(inner) = &entry.item.value else {
                return None;
            };
            within = inner;
        }
        within.0.iter().find(|entry| entry.key == setting.key)
    };
    section
        .settings
        .iter()
        .map(|setting| {
            let entry = find(setting)?;
            Some(match setting.read(&entry.item.value) {
                Some(value) => Given::Valid(value),
                None => Given::Invalid(text.get(entry.item.at.clone()).unwrap_or("").to_owned()),
            })
        })
        .collect()
}

/// A colour written as `#RRGGBB` in either case, as the file writes it: in
/// capitals.
fn color(text: &str) -> Option<String> {
    let digits = text.strip_prefix('#')?;
    let is_color = digits.len() == 6 && digits.bytes().all(|byte| byte.is_ascii_hexdigit());
    is_color.then(|| format!("#{}", digits.to_ascii_uppercase()))
}

/// Whether `keys` are so many, all different, and none of them nothing to
/// look at.
fn is_alphabet(keys: &[char], limits: &RangeInclusive<usize>) -> bool {
    let shows = |key: &char| !key.is_whitespace() && !key.is_control();
    let twice = |(index, key): (usize, &char)| keys[..index].contains(key);
    limits.contains(&keys.len()) && keys.iter().all(shows) && !keys.iter().enumerate().any(twice)
}

/// What a person is told a table is called.
fn title_of(table: &str) -> String {
    if table == "colors" {
        return "Colours".to_owned();
    }
    let mut title = table.replace('_', " ");
    if let Some(first) = title.get_mut(..1) {
        first.make_ascii_uppercase();
    }
    title
}

/// The kind of a value that a key takes, if it is one that a person sets
/// here: not a table, and not the tables of profiles and key bindings.
fn kind_of(takes: &'static Takes) -> Option<Kind> {
    Some(match takes {
        Takes::Text(_) => Kind::Text,
        Takes::Texts(_) => Kind::Texts,
        Takes::Alphabet(limits, _) => Kind::Alphabet(limits.clone()),
        Takes::Number(limits, _) => Kind::Number(limits.clone()),
        Takes::Count(limits, _) => Kind::Count(limits.clone()),
        Takes::Flag(_) => Kind::Flag,
        Takes::Choice(words, _) => Kind::Choice(words),
        Takes::Color(_) | Takes::Tint(_) => Kind::Color,
        Takes::Scheme(_) => Kind::Scheme,
        Takes::Table(_)
        | Takes::Bindings(_)
        | Takes::CountOrText(..)
        | Takes::Pairs(_)
        | Takes::Rows(_)
        | Takes::Steps(_) => return None,
    })
}

/// The sections that `example` has words for, as the layout names the keys.
fn described(example: &str) -> Vec<Section> {
    let lines: Vec<&str> = example.lines().collect();
    let mut sections: Vec<(usize, Section)> = Vec::new();
    for (table, takes) in ROOT {
        let Takes::Table(keys) = takes else {
            continue;
        };
        // The tables of key bindings are the one table here that takes keys
        // of the user's own naming.
        if *table == "keys" {
            continue;
        }
        let mut settings = Vec::new();
        collect(&lines, table, table, keys, &mut settings);
        let at = header_at(&lines, table).unwrap_or(usize::MAX);
        let about = comment_above(&lines, at, &[]);
        sections.push((
            at,
            Section {
                table,
                title: title_of(table),
                about: paragraphs(&about),
                settings,
            },
        ));
    }
    sections.sort_by_key(|(at, section)| (section.table != FIRST, *at));
    sections.into_iter().map(|(_, section)| section).collect()
}

/// Adds to `into` the settings of the table at the path `path`, whose keys
/// are `keys`, and of the tables within it. `section` is the top table.
fn collect(
    lines: &[&str],
    section: &str,
    path: &str,
    keys: &'static [(&'static str, Takes)],
    into: &mut Vec<Setting>,
) {
    let names: Vec<&str> = keys.iter().map(|(name, _)| *name).collect();
    let (start, end) = range_of(lines, path);
    let table_about = comment_above(lines, header_at(lines, path).unwrap_or(usize::MAX), &[]);
    let mut nested = Vec::new();
    for (key, takes) in keys {
        if let Takes::Table(inner) = takes {
            nested.push((format!("{path}.{key}"), *inner));
            continue;
        }
        let Some(kind) = kind_of(takes) else {
            continue;
        };
        let Some(at) = (start..end).find(|&at| key_line(lines[at], key).is_some()) else {
            continue;
        };
        let Some(value) = key_line(lines[at], key).and_then(read_default) else {
            continue;
        };
        let about = comment_above(lines, at, &names);
        let about = if about.is_empty() {
            table_about.clone()
        } else {
            about
        };
        let below = path
            .strip_prefix(section)
            .and_then(|rest| rest.strip_prefix('.'));
        let label = below.map_or_else(|| (*key).to_owned(), |rest| format!("{rest}.{key}"));
        let mut setting = Setting {
            table: path.to_owned(),
            key,
            label,
            kind,
            about: paragraphs(&about),
            default: Literal::Flag(false),
            takes,
        };
        let Some(default) = setting.read(&value) else {
            continue;
        };
        setting.default = default;
        into.push(setting);
    }
    for (path, inner) in nested {
        collect(lines, section, &path, inner, into);
    }
}

/// The line of the header of the table at `path`, `[colors.ansi]`.
fn header_at(lines: &[&str], path: &str) -> Option<usize> {
    let header = format!("[{path}]");
    lines.iter().position(|line| line.trim_end() == header)
}

/// The lines that the keys of the table at `path` can be on: from below its
/// header to the next header, or the first of the commented-out examples of
/// tables in an array, whichever comes first.
fn range_of(lines: &[&str], path: &str) -> (usize, usize) {
    let Some(header) = header_at(lines, path) else {
        return (0, 0);
    };
    let is_end = |line: &&str| line.starts_with('[') || line.starts_with("# [[");
    let length = lines[header + 1..]
        .iter()
        .take_while(|line| !is_end(line))
        .count();
    (header + 1, header + 1 + length)
}

/// The value that a line sets the key `key` to, written as the text that
/// is after the `=`, if the line sets it, whether it is commented out or not.
fn key_line<'a>(line: &'a str, key: &str) -> Option<&'a str> {
    let line = line.strip_prefix("# ").unwrap_or(line);
    line.strip_prefix(key)?.strip_prefix(" = ")
}

/// The value written in `text`, which is what follows the `=` of a line.
fn read_default(text: &str) -> Option<Value> {
    let table = document::parse(&format!("key = {text}")).ok()?;
    table.0.into_iter().next().map(|entry| entry.item.value)
}

/// The comment lines that are directly above the line `at`, as the words of
/// the comment, without the `#` and the space after it, from the first to the
/// last. The lines stop at a blank line, at a header and at the line of a key
/// of `names`, commented out or not.
fn comment_above(lines: &[&str], at: usize, names: &[&str]) -> String {
    let mut above = Vec::new();
    let mut up = at.min(lines.len());
    while up > 0 {
        let line = lines[up - 1];
        let Some(words) = line.strip_prefix('#') else {
            break;
        };
        let words = words.strip_prefix(' ').unwrap_or(words);
        if names.iter().any(|name| key_line(line, name).is_some()) {
            break;
        }
        above.push(words);
        up -= 1;
    }
    above.reverse();
    above.join("\n")
}

/// The paragraphs of a comment, each as one line, with a blank line between
/// them, without the indented ones and the sentence that leads into them.
fn paragraphs(comment: &str) -> String {
    let mut all: Vec<Vec<&str>> = vec![Vec::new()];
    for line in comment.lines() {
        if !line.trim().is_empty() {
            if let Some(last) = all.last_mut() {
                last.push(line.trim_end());
            }
        } else if all.last().is_some_and(|last| !last.is_empty()) {
            all.push(Vec::new());
        }
    }
    all.retain(|paragraph| !paragraph.is_empty());
    let indented = |paragraph: &Vec<&str>| paragraph[0].starts_with("  ");
    let mut kept = Vec::new();
    for (index, paragraph) in all.iter().enumerate() {
        if indented(paragraph) {
            continue;
        }
        let mut text = paragraph.join(" ");
        let leads_in = all.get(index + 1).is_some_and(indented);
        if leads_in && text.ends_with(':') {
            // The last sentence only leads into the list.
            text = match text[..text.len() - 1].rfind(". ") {
                Some(end) => text[..=end].to_owned(),
                None => String::new(),
            };
        }
        if !text.is_empty() {
            kept.push(text);
        }
    }
    kept.join("\n\n")
}

#[cfg(test)]
mod tests;
