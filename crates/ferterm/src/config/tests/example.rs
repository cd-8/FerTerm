//! Tests that hold `docs/config.example.toml` to the code it documents.

use crate::command::Command;
use crate::config::document::{self, Entry, Table, Value};
use crate::config::layout::tests::every_key;
use crate::config::layout::{self, Takes};
use crate::config::{Settings, read};

/// The file's reference, which users copy from.
const EXAMPLE: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../docs/config.example.toml"
));

/// The example is every setting at its default, so reading it must change
/// nothing. A default changed in the code and not in the example, or the
/// other way round, fails here.
#[test]
fn the_example_file_gives_the_defaults_without_a_warning() {
    let (settings, warnings) = read::read(EXAMPLE);
    let warnings: Vec<String> = warnings.iter().map(ToString::to_string).collect();
    assert_eq!(warnings, [] as [&str; 0]);
    assert_eq!(settings, Settings::default());
}

/// The entry of the example at a path of keys.
fn example_entry<'a>(root: &'a Table, path: &[&str]) -> Option<&'a Entry> {
    let (last, tables) = path.split_last()?;
    let mut table = root;
    for name in tables {
        match &table.0.iter().find(|entry| entry.key == *name)?.item.value {
            Value::Table(inner) => table = inner,
            _ => return None,
        }
    }
    table.0.iter().find(|entry| entry.key == *last)
}

/// A setting added to the code and not to the example fails here.
#[test]
fn the_example_file_sets_every_key() {
    let root = document::parse(EXAMPLE).unwrap();
    for (path, takes) in every_key(layout::ROOT) {
        let entry = example_entry(&root, &path)
            .unwrap_or_else(|| panic!("the example does not set `{}`", path.join(".")));
        let is_table = matches!(entry.item.value, Value::Table(_));
        let takes_table = matches!(takes, Takes::Table(_) | Takes::Bindings(_));
        assert_eq!(is_table, takes_table, "`{}`", path.join("."));
    }
}

/// The comment lines right above line `index`, as one line of text.
fn comment_above(lines: &[&str], index: usize) -> String {
    let mut words = Vec::new();
    for line in lines[..index].iter().rev() {
        let Some(comment) = line.trim_start().strip_prefix('#') else {
            break;
        };
        words.splice(0..0, comment.split_whitespace());
    }
    words.join(" ")
}

/// The comment that follows the value of `entry` on its line. A `#` within
/// the value, as every colour has, starts none.
fn comment_beside<'a>(text: &'a str, entry: &Entry) -> &'a str {
    let after_value = text[entry.item.at.end..].lines().next().unwrap_or("");
    let comment = after_value.split_once('#');
    comment.map_or("", |(_, comment)| comment.trim())
}

/// The two ways the test below finds a comment, tried on a text where it is
/// plain which key has one: a check that cannot fail checks nothing.
#[test]
fn the_comment_of_a_key_is_found_above_it_or_after_its_value() {
    let text = "# About a,\n#   on two lines.\na = \"#1\"\nb = \"#2\"  # Beside b.\n\
                c = \"#3\"\n\n# Apart.\n\nd = 4\n";
    let root = document::parse(text).unwrap();
    let lines: Vec<&str> = text.lines().collect();
    let found: Vec<(String, &str)> = root
        .0
        .iter()
        .map(|entry| {
            let line = document::position(text, entry.key_at).0 - 1;
            (comment_above(&lines, line), comment_beside(text, entry))
        })
        .collect();
    assert_eq!(
        found,
        [
            ("About a, on two lines.".to_owned(), ""),
            (String::new(), "Beside b."),
            (String::new(), ""),
            (String::new(), ""),
        ]
    );
}

/// Every key has a comment that says what it is, and what the key takes is
/// in the words the warnings use: either above the key, or once above its
/// table for all the keys in it. A limit changed in the code and not in
/// the example fails here.
#[test]
fn the_example_file_says_what_every_key_takes() {
    let root = document::parse(EXAMPLE).unwrap();
    let lines: Vec<&str> = EXAMPLE.lines().collect();
    let line_of = |at: usize| document::position(EXAMPLE, at).0 - 1;
    for (path, takes) in every_key(layout::ROOT) {
        let name = path.join(".");
        let entry = example_entry(&root, &path).unwrap();
        let line = line_of(entry.key_at);
        if matches!(takes, Takes::Table(_) | Takes::Bindings(_)) {
            // Its own header, or that of the first table within it.
            let header = lines[line];
            assert!(
                header == format!("[{name}]") || header.starts_with(&format!("[{name}.")),
                "`{name}` is first met in `{header}`, not in a header of its own"
            );
            continue;
        }
        let above = comment_above(&lines, line);
        assert!(
            !above.is_empty() || !comment_beside(EXAMPLE, entry).is_empty(),
            "`{name}` has no comment"
        );

        let table = example_entry(&root, &path[..path.len() - 1]).unwrap();
        let above_table = comment_above(&lines, line_of(table.key_at));
        let expected = takes.expected();
        assert!(
            above.contains(&expected) || above_table.contains(&expected),
            "`{name}` takes {expected}, which the example does not say"
        );
    }
}

/// The commands the example lists: the words of the indented comment lines
/// under "The commands:".
fn example_commands() -> Vec<&'static str> {
    let listed = EXAMPLE
        .lines()
        .skip_while(|line| *line != "# The commands:")
        .skip(2)
        .map_while(|line| line.strip_prefix("#   "));
    listed.flat_map(str::split_whitespace).collect()
}

/// A command added, renamed or removed and not in the example fails here.
#[test]
fn the_example_file_lists_every_command() {
    let names: Vec<&str> = Command::ALL.iter().map(|command| command.name()).collect();
    assert_eq!(example_commands(), names);
}

/// The bindings the example shows commented out, under each table of
/// bindings, are ones that work.
#[test]
fn the_bindings_the_example_shows_are_read_without_a_warning() {
    // `# "keys" = "command"` at the start of a line, and no other comment.
    let binding = |line: &'static str| {
        let shown = line.strip_prefix("# ")?;
        (shown.starts_with('"') && shown.contains("\" = \"")).then_some(shown)
    };
    let uncommented: Vec<&str> = EXAMPLE
        .lines()
        .map(|line| binding(line).unwrap_or(line))
        .collect();
    let (settings, warnings) = read::read(&uncommented.join("\n"));
    assert_eq!(warnings, []);
    let shown: Vec<(&str, Option<&str>)> = settings
        .keys
        .iter()
        .map(|binding| (binding.keys.as_str(), binding.command.map(Command::name)))
        .collect();
    assert_eq!(
        shown,
        [
            ("alt+h", None),
            ("ctrl+w", None),
            ("Z Z", None),
            ("ctrl+shift+t", Some("new_tab")),
            ("ctrl+x c", Some("close_pane")),
            ("ctrl+j", Some("scroll_line_down")),
        ]
    );
}

/// The keys that a `[[profiles]]` table has, by name.
fn profile_keys() -> Vec<(&'static str, &'static Takes)> {
    crate::config::profile::PROFILE
        .iter()
        .map(|(name, takes)| (*name, takes))
        .collect()
}

/// Whether `line` shows a key of a profile as a comment: `# name = value`.
fn shown_key(line: &str) -> Option<&str> {
    let shown = line.strip_prefix("# ")?;
    let (key, _) = shown.split_once(" = ")?;
    profile_keys()
        .iter()
        .any(|(name, _)| *name == key)
        .then_some(key)
}

/// The comment right above `lines[index]`, as one line of text, up to the
/// line of the key before it or a line that is not a comment.
fn comment_of_shown_key(lines: &[&str], index: usize) -> String {
    let mut words = Vec::new();
    for line in lines[..index].iter().rev() {
        let comment = line.trim_start().strip_prefix('#');
        let Some(comment) =
            comment.filter(|_| shown_key(line).is_none() && *line != "# [[profiles]]")
        else {
            break;
        };
        words.splice(0..0, comment.split_whitespace());
    }
    words.join(" ")
}

/// A key added to a profile and not to the example, or a limit changed in
/// the code and not there, fails here.
#[test]
fn the_example_file_says_what_every_key_of_a_profile_takes() {
    let lines: Vec<&str> = EXAMPLE.lines().collect();
    for (name, takes) in profile_keys() {
        let index = lines
            .iter()
            .position(|line| shown_key(line) == Some(name))
            .unwrap_or_else(|| panic!("the example does not show the profile key `{name}`"));
        let comment = comment_of_shown_key(&lines, index);
        let expected = takes.expected();
        assert!(!comment.is_empty(), "`{name}` has no comment");
        assert!(
            comment.contains(&expected),
            "`{name}` takes {expected}, which its comment does not say: {comment}"
        );
    }
}

/// The profiles that the example shows are valid ones, and between them
/// they use every key.
#[test]
fn the_profiles_the_example_shows_are_read_without_a_warning() {
    let uncommented: Vec<&str> = EXAMPLE
        .lines()
        .map(|line| match line {
            "# [[profiles]]" => &line[2..],
            _ if shown_key(line).is_some() => &line[2..],
            _ => line,
        })
        .collect();
    let text = uncommented.join("\n");
    let (settings, warnings) = read::read(&text);
    let said: Vec<String> = warnings.iter().map(ToString::to_string).collect();
    assert_eq!(said, [] as [&str; 0]);
    let names: Vec<&str> = settings
        .profiles
        .iter()
        .map(|profile| profile.name.as_str())
        .collect();
    assert_eq!(names, ["WSL Ubuntu", "Work"]);

    // Every key is set in one of them: it is a table of the document with
    // that key.
    let root = document::parse(&text).unwrap();
    let rows = match &example_entry(&root, &["profiles"]).unwrap().item.value {
        Value::List(rows) => rows,
        other => panic!("`profiles` is {other:?}"),
    };
    for (name, _) in profile_keys() {
        let is_set = rows.iter().any(|row| match &row.value {
            Value::Table(table) => table.0.iter().any(|entry| entry.key == name),
            _ => false,
        });
        assert!(is_set, "no profile in the example sets `{name}`");
    }
}
