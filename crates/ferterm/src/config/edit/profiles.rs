//! Profiles put into the text of a config file, put in the place of another
//! one, and taken out of it.
//!
//! A profile is a `[[profiles]]` table. The tables are found by what the
//! parser says of where each header, key and value of the file is, and not by
//! looking for the text `[[profiles]]`, so that one in a multi-line string or
//! in a comment, as the example file has many, is never taken for a header.
//! Only the text of the one table changes; everything around it stays, character
//! for character.
//!
//! - [`put_profile`] puts a profile after the others, or in place of the one
//!   that it replaces.
//! - [`take_profile`] takes a profile out.
//! - [`profile_problems`] says what reading a profile back from the file
//!   would warn of, before any text is made.
//!
//! The table of a profile is written whole, and one that is replaced is
//! written again whole: the comments that were in it are not kept, as it is
//! not known which of its keys they were about. The table is the lines from
//! its `[[profiles]]` line to the last line of its keys, with the tables of
//! its own, as `[profiles.env]`, if it has them. The comments and the blank
//! lines that follow it, up to the next table, belong to what follows, and
//! so do those above it.
//!
//! Nothing is given back that has not been read again, with the reader that
//! reads the file when FerTerm starts: it must give the settings the file
//! had, but for the one change to the profiles, and no warning that the
//! file did not have. Where that cannot be made to happen, as for a file that
//! writes its profiles as `profiles = [...]`, the user is told to change the
//! file by hand.

use std::ops::Range;

use super::{Line, quoted};
use crate::config::document::{self, Item, Lines, Table, Value};
use crate::config::profile::{LoginStep, OnExit};
use crate::config::read::{self, on_a_big_stack};
use crate::config::{Kind, Profile, Settings, Warning};

/// A byte order mark, which a file may start with and which is not part of
/// its first line.
const MARK: char = '\u{feff}';

/// What a file that cannot be changed with certainty is told to do.
const BY_HAND: &str = "the file writes its profiles in a way that cannot be changed with \
                       certainty, as profiles = [...] and not as [[profiles]] tables one after \
                       the other: change the file by hand";

/// The text of a config file with `profile` in it, and everything else
/// as it was, character for character.
///
/// - Without `replacing`, the profile is a `[[profiles]]` table added at the
///   end of the file, after a blank line. A file that is empty becomes that
///   table and no more. A profile of the file that has the name of `profile`,
///   ignoring case, is an error.
/// - With `replacing`, the table of the profile of that name, ignoring case,
///   is replaced where it is, and so the profile keeps its place among the
///   others. Its comments go with it. A name that another profile has is an
///   error, and so is there being no profile called `replacing`.
///
/// The line breaks that the file has, `\n` or `\r\n`, are the ones that are
/// written, and a byte order mark stays where it is. The table has the keys
/// that are set, in the order of the example file; see [`table_of`] for which
/// those are. A key that the kind of the profile does not have is written
/// like any other, and the reader warns of it, which stops the profile from
/// being written: whoever makes the profile leaves such keys out.
///
/// # Errors
///
/// Returns a message for the user, which says what to do by hand, if the
/// file is not valid TOML, writes its profiles otherwise than as `[[profiles]]`
/// tables, or has no table for the profile that is replaced; if the name is
/// one that another profile has; if the profile would not be read back as
/// it is, which [`profile_problems`] says why; or if what is written does not
/// check out, as above.
pub fn put_profile(
    text: &str,
    replacing: Option<&str>,
    profile: &Profile,
) -> Result<String, String> {
    on_a_big_stack(|| put(text, replacing, profile)).and_then(|done| done)
}

/// The text of a config file with the table of the profile called `name`,
/// ignoring case, taken out, and the blank line that separated it, so that no
/// two blank lines are left in a row. Everything else is as it was,
/// character for character.
///
/// # Errors
///
/// Returns a message for the user, as [`put_profile`] does, if the file
/// has no such profile, is not valid TOML or writes its profiles otherwise
/// than as `[[profiles]]` tables, or if what is left does not check out.
pub fn take_profile(text: &str, name: &str) -> Result<String, String> {
    on_a_big_stack(|| take(text, name)).and_then(|done| done)
}

/// What would be wrong with `profile` once it is written to a config file and
/// read back, as the lines the reader warns of, which name the key: a name
/// that is empty, no program, no host or no port for the kind of profile that
/// needs one, a colour scheme that there is none of, a key that its kind
/// does not have, a value that its key does not take. Empty for a profile
/// that is read back as it is.
///
/// This is what the reader finds. What it does not look at is not here:
/// whether a name is one that another profile has, which is for the file to
/// say, and what only the app can tell, such as whether a frame is one that a
/// serial port has or a host one that `ssh` takes.
pub fn profile_problems(profile: &Profile) -> Vec<String> {
    // The table that is read is one that this makes, and is not deep: the
    // reader sees to its stack itself.
    alone(profile).err().unwrap_or_default()
}

/// What [`put_profile`] does, on the stack of the thread it is called on.
fn put(text: &str, replacing: Option<&str>, profile: &Profile) -> Result<String, String> {
    let root = parsed(text, "saved in it")?;
    let found = Tables::of(text, &root)?;
    let written = alone(profile).map_err(|problems| {
        format!(
            "the profile would not be read back as it is, so it is not written: {}",
            problems.join("; ")
        )
    })?;
    let before = read_whole(text)?;
    let at = match replacing {
        Some(name) => Some(index_of(&before.0.profiles, name).ok_or_else(|| no_profile(name))?),
        None => None,
    };
    // The profile that is replaced may have the name; any other may not.
    let name = written.name.to_lowercase();
    let others = before.0.profiles.iter().enumerate();
    if (others.filter(|(index, _)| Some(*index) != at))
        .any(|(_, other)| other.name.to_lowercase() == name)
    {
        let who = if at.is_some() {
            "another profile is"
        } else {
            "a profile is"
        };
        return Err(format!(
            "{who} called {:?} already, and the case of a name does not count: choose another \
             name",
            written.name
        ));
    }

    let line = Line::of(text);
    let table = table_of(profile, line);
    let (candidate, replaced, inserted) = match at {
        None => {
            let (candidate, start) = appended(text, &table, line);
            (candidate, None, start..start + table.len())
        }
        Some(at) => {
            let block = found.block_of(text, &before.0.profiles[at])?;
            // A table at the very end of a file that has no line break at its
            // end is written so too, as the rest of the file stays as it is.
            let table = match text[block.clone()].ends_with('\n') {
                true => table,
                false => table.trim_end_matches(['\r', '\n']).to_owned(),
            };
            let candidate = format!("{}{table}{}", &text[..block.start], &text[block.end..]);
            let inserted = block.start..block.start + table.len();
            (candidate, Some(block), inserted)
        }
    };
    let mut expected = before.0.profiles.clone();
    match at {
        Some(at) => expected[at] = written,
        None => expected.push(written),
    }
    verified(
        text,
        &before,
        &candidate,
        expected,
        replaced,
        Some(inserted),
    )
    .map_err(|why| {
        format!(
            "the profile cannot be put in the file with certainty ({why}): change the file by \
             hand"
        )
    })?;
    Ok(candidate)
}

/// What [`take_profile`] does, on the stack of the thread it is called on.
fn take(text: &str, name: &str) -> Result<String, String> {
    let root = parsed(text, "taken out of it")?;
    let found = Tables::of(text, &root)?;
    let before = read_whole(text)?;
    let at = index_of(&before.0.profiles, name).ok_or_else(|| no_profile(name))?;
    let block = found.block_of(text, &before.0.profiles[at])?;
    let candidate = removed(text, &block);
    let mut expected = before.0.profiles.clone();
    expected.remove(at);
    verified(text, &before, &candidate, expected, Some(block), None).map_err(|why| {
        format!(
            "the profile cannot be taken out of the file with certainty ({why}): change the file \
             by hand"
        )
    })?;
    Ok(candidate)
}

/// The text read as TOML, or why it is not, for the user.
fn parsed(text: &str, to: &str) -> Result<Table, String> {
    document::parse(text).map_err(|error| {
        format!(
            "the file is not valid TOML ({}), so a profile cannot be {to}: put that right first",
            error.message
        )
    })
}

/// The settings and the warnings that `text` gives, as the file is read.
fn read_whole(text: &str) -> Result<(Settings, Vec<Warning>), String> {
    read::read_whole(text).map_err(|warning| warning.message)
}

/// The words for there being no profile of a name.
fn no_profile(name: &str) -> String {
    format!("there is no profile called {name:?} in the file")
}

/// The place among `profiles` of the one called `name`, ignoring case and the
/// blanks around it, as the reader tells names apart.
fn index_of(profiles: &[Profile], name: &str) -> Option<usize> {
    let name = name.trim().to_lowercase();
    profiles
        .iter()
        .position(|profile| profile.name.to_lowercase() == name)
}

/// What `profile` is as the reader gives it back from a table that holds it
/// and nothing else, or what is wrong with it, as the lines of the warnings.
/// The name has lost the blanks around it then, and a colour scheme that there
/// is none of is gone, with a warning.
fn alone(profile: &Profile) -> Result<Profile, Vec<String>> {
    let mut names: Vec<&str> = profile.env.iter().map(|(name, _)| name.as_str()).collect();
    names.sort_unstable();
    if let Some(pair) = names.windows(2).find(|pair| pair[0] == pair[1]) {
        return Err(vec![format!(
            "env: the variable {:?} is given twice",
            pair[0]
        )]);
    }
    let table = table_of(profile, Line("\n"));
    let (settings, warnings) = read::read_whole(&table).map_err(|warning| {
        vec![format!(
            "the profile cannot be written as TOML: {}",
            warning.message
        )]
    })?;
    if !warnings.is_empty() {
        return Err(warnings.iter().map(said).collect());
    }
    let mut profiles = settings.profiles;
    match (profiles.pop(), profiles.is_empty()) {
        (Some(read), true) => Ok(read),
        _ => Err(vec![
            "the profile is not one when it is read back".to_owned(),
        ]),
    }
}

/// A warning about a table of a single profile, as a line for a person who
/// filled in a form: the key it is about, as the table has it, and what is
/// wrong with it.
fn said(warning: &Warning) -> String {
    let key = warning.key.strip_prefix("profiles").unwrap_or(&warning.key);
    match key.trim_start_matches('.') {
        "" => warning.message.clone(),
        key => format!("{key}: {}", warning.message),
    }
}

/// The `[[profiles]]` tables of a file, and where every table header of the
/// file is.
struct Tables<'a> {
    /// The tables of the profiles, in the order of the file.
    found: &'a [Item],
    /// Where every header of a table of the file starts, in the text, in
    /// whichever order.
    headers: Vec<usize>,
}

impl<'a> Tables<'a> {
    /// The tables of `root`, which is `text` parsed: those of the profiles,
    /// if there are any. The error is for a file that writes its profiles in
    /// a way that is not all of them being `[[profiles]]` tables.
    fn of(text: &str, root: &'a Table) -> Result<Tables<'a>, String> {
        let mut everything = Extent::default();
        for entry in &root.0 {
            everything.note_key(entry.key_at);
            everything.note(text, &entry.item);
        }
        let found: &[Item] = match root.0.iter().find(|entry| entry.key == "profiles") {
            None => &[],
            Some(entry) => match &entry.item.value {
                // An empty array is a `profiles = []`: tables that are
                // written as headers are at least one.
                Value::List(items)
                    if !items.is_empty() && items.iter().all(|item| is_header(text, item)) =>
                {
                    items.as_slice()
                }
                _ => return Err(BY_HAND.to_owned()),
            },
        };
        Ok(Tables {
            found,
            headers: everything.headers,
        })
    }

    /// The bytes of `text` that the table of `profile`, which was read from
    /// it, takes up: from the start of the line its header is on to the end of
    /// the last line of the table. The table is the one that starts on the
    /// line that the profile says it does.
    fn block_of(&self, text: &str, profile: &Profile) -> Result<Range<usize>, String> {
        let lines = Lines::of(text);
        let table = profile
            .place
            .0
            .and_then(|line| {
                self.found
                    .iter()
                    .find(|item| lines.line(item.at.start) == line)
            })
            .ok_or_else(|| BY_HAND.to_owned())?;
        let header = table.at.start;
        let mut start = text[..header].rfind('\n').map_or(0, |at| at + 1);
        if start == 0 && text.starts_with(MARK) {
            start = MARK.len_utf8();
        }
        // The header is the first thing on its line.
        if !text[start..header].trim().is_empty() {
            return Err(BY_HAND.to_owned());
        }
        let mut own = Extent::default();
        own.note(text, table);
        // The next table is the next header that is not one of its own.
        let next = (self.headers.iter().copied())
            .filter(|at| *at > header && !own.headers.contains(at))
            .min()
            .unwrap_or(text.len());
        // A table that has keys beyond the next table is written in pieces.
        if own.last_start >= next {
            return Err(BY_HAND.to_owned());
        }
        // The line that its last value ends on is the last of the table.
        let end = text[own.end..]
            .find('\n')
            .map_or(text.len(), |at| own.end + at + 1);
        Ok(start..end)
    }
}

/// Whether an item of an array of `text` is a table that is written as a
/// header, as `[[profiles]]` is, and not inline, as `{ name = "a" }` is.
fn is_header(text: &str, item: &Item) -> bool {
    matches!(item.value, Value::Table(_))
        && text
            .get(item.at.clone())
            .is_some_and(|written| written.starts_with("[["))
}

/// What a part of the text takes up, as the parser places it: the last byte
/// any key or value of it is at or ends at, and where its table headers
/// start.
#[derive(Default)]
struct Extent {
    /// The start of the last key or value.
    last_start: usize,
    /// The end of the last value.
    end: usize,
    /// The start of each header of a table: `[a]` or `[[a]]`.
    headers: Vec<usize>,
}

impl Extent {
    fn note_key(&mut self, at: usize) {
        self.last_start = self.last_start.max(at);
    }

    /// Takes in `item` and everything within it.
    fn note(&mut self, text: &str, item: &Item) {
        self.last_start = self.last_start.max(item.at.start);
        self.end = self.end.max(item.at.end);
        match &item.value {
            // A table that is written as a header has the header as the
            // place it is at; one that is inline starts with a brace, and one
            // that is made by dotted keys is at its key.
            Value::Table(table) => {
                if text
                    .get(item.at.clone())
                    .is_some_and(|written| written.starts_with('['))
                {
                    self.headers.push(item.at.start);
                }
                for entry in &table.0 {
                    self.note_key(entry.key_at);
                    self.note(text, &entry.item);
                }
            }
            Value::List(items) => {
                for item in items {
                    self.note(text, item);
                }
            }
            _ => {}
        }
    }
}

/// `text` with `table` added at its end, after a blank line, and where in the
/// result the table starts. A text of nothing but blanks, and a byte order
/// mark if it has one, is made the table.
fn appended(text: &str, table: &str, line: Line) -> (String, usize) {
    let mark = if text.starts_with(MARK) {
        "\u{feff}"
    } else {
        ""
    };
    if text[mark.len()..].trim().is_empty() {
        return (format!("{mark}{table}"), mark.len());
    }
    let mut candidate = text.to_owned();
    if !candidate.ends_with('\n') {
        candidate.push_str(line.0);
    }
    if !ends_with_blank_line(&candidate) {
        candidate.push_str(line.0);
    }
    let start = candidate.len();
    candidate.push_str(table);
    (candidate, start)
}

/// `text` without the bytes of `block`, and with the blank line that
/// separated the table from what was around it, so that the lines that were
/// above and below it are not left with two blank ones between them.
fn removed(text: &str, block: &Range<usize>) -> String {
    let (mut before, mut after) = (&text[..block.start], &text[block.end..]);
    if after.is_empty() {
        // The last of the file: the blank line above it has nothing to
        // separate now.
        if ends_with_blank_line(before) {
            let body = before.strip_suffix('\n').unwrap_or(before);
            before = &before[..body.rfind('\n').map_or(0, |at| at + 1)];
        }
    } else if let Some(length) = first_line_if_blank(after) {
        // Either above or below is blank, not both, and not one at the very
        // start of the file.
        if before.trim_start_matches(MARK).is_empty() || ends_with_blank_line(before) {
            after = &after[length..];
        }
    }
    format!("{before}{after}")
}

/// Whether the last line of `text`, which ends with a line break, has nothing
/// on it but blanks.
fn ends_with_blank_line(text: &str) -> bool {
    let Some(body) = text.strip_suffix('\n') else {
        return false;
    };
    body.rsplit('\n')
        .next()
        .is_some_and(|last| last.trim().is_empty())
}

/// The length of the first line of `text`, with its line break, if it has
/// nothing on it but blanks.
fn first_line_if_blank(text: &str) -> Option<usize> {
    let end = text.find('\n')?;
    text[..end].trim().is_empty().then_some(end + 1)
}

/// Whether `candidate`, the text of the file that was changed, reads as the
/// file did but for the change to its profiles, which now are `expected`,
/// and without a warning that the file did not give. The error says what is
/// not so, as a phrase.
///
/// The warnings are the same ones before and after, but for those that are
/// about the table that was replaced or taken out, which are gone, and those
/// about the one that was put in, of which there are none. The line they are
/// on does not count, as the lines of everything after the change move.
///
/// `replaced` is the bytes of `text` that were taken out, and `put` the bytes
/// of `candidate` that were put in place of them.
fn verified(
    text: &str,
    before: &(Settings, Vec<Warning>),
    candidate: &str,
    expected: Vec<Profile>,
    replaced: Option<Range<usize>>,
    put: Option<Range<usize>>,
) -> Result<(), String> {
    let (after, warnings) = read::read_whole(candidate).map_err(|warning| {
        format!(
            "what would be written is not valid TOML: {}",
            warning.message
        )
    })?;
    let wanted = Settings {
        profiles: expected,
        ..before.0.clone()
    };
    if after != wanted {
        return Err("the file would be read differently in more than its profiles".to_owned());
    }
    let lines_of = |text: &str, bytes: Option<Range<usize>>| {
        bytes.map(|bytes| {
            let lines = Lines::of(text);
            (lines.line(bytes.start), lines.line(bytes.end.max(1) - 1))
        })
    };
    let (old, new) = (lines_of(text, replaced), lines_of(candidate, put));
    let inside = |lines: Option<(usize, usize)>, warning: &Warning| match (lines, warning.line) {
        (Some((first, last)), Some(line)) => (first..=last).contains(&line),
        _ => false,
    };
    if let Some(warning) = warnings.iter().find(|warning| inside(new, warning)) {
        return Err(format!("it would be warned of: {warning}"));
    }
    let outside = |warnings: &[Warning], lines: Option<(usize, usize)>| {
        let mut said: Vec<(String, String)> = (warnings.iter())
            .filter(|warning| !inside(lines, warning))
            .map(|warning| (warning.key.clone(), warning.message.clone()))
            .collect();
        said.sort_unstable();
        said
    };
    if outside(&before.1, old) != outside(&warnings, new) {
        return Err("the file would be warned of what it is not now".to_owned());
    }
    Ok(())
}

/// The table of `profile` as the file has it, the way [`put_profile`] writes
/// it, with `line` at the end of each line.
///
/// The keys are in the order the example file shows them, and those that
/// are set are written: a `None`, an empty list, a `false` that is the
/// default, and a `place`, which no file holds, are not. The `type` is left
/// out for a profile that runs a program. The `port` is a number for a
/// connection, and the name of the port as a string for a serial profile.
/// Every key that is set is written, whether its kind has the key or not,
/// so that what the reader says of it is said.
pub(super) fn table_of(profile: &Profile, line: Line) -> String {
    let mut table = Written {
        text: "[[profiles]]".to_owned(),
        line,
    };
    table.text.push_str(line.0);
    table.pair("name", &string(&profile.name));
    table.optional("group", profile.group.as_deref());
    if profile.kind != Kind::Program {
        table.pair("type", &string(profile.kind.word()));
    }
    table.optional("program", profile.program.as_deref());
    table.strings("args", &profile.args);
    table.optional("directory", profile.directory.as_deref());
    if !profile.env.is_empty() {
        let variables: Vec<String> = (profile.env.iter())
            .map(|(name, value)| format!("{} = {}", key(name), string(value)))
            .collect();
        table.pair("env", &format!("{{ {} }}", variables.join(", ")));
    }
    if let Some([red, green, blue]) = profile.tab_color {
        table.pair("tab_color", &format!("\"#{red:02X}{green:02X}{blue:02X}\""));
    }
    table.optional("color_scheme", profile.color_scheme.as_deref());
    if let Some(on) = profile.dynamic_title {
        table.pair("dynamic_title", &on.to_string());
    }
    let word = profile
        .on_exit
        .and_then(|exit| OnExit::ALL.iter().position(|each| *each == exit))
        .map(|index| OnExit::WORDS[index]);
    if let Some(word) = word {
        table.pair("on_exit", &string(word));
    }
    table.steps(&profile.login_script);

    let ssh = &profile.ssh;
    if !ssh.host.is_empty() {
        table.pair("host", &string(&ssh.host));
    }
    // A number for a connection, and the name for a serial port.
    let name = &profile.serial.port;
    match (profile.kind, ssh.port) {
        (Kind::Serial, _) if !name.is_empty() => table.pair("port", &string(name)),
        (_, Some(port)) => table.pair("port", &port.to_string()),
        _ if !name.is_empty() => table.pair("port", &string(name)),
        _ => {}
    }
    table.optional("user", ssh.user.as_deref());
    table.optional("identity_file", ssh.identity_file.as_deref());
    table.optional("jump_host", ssh.jump_host.as_deref());
    table.strings("local_forwards", &ssh.local_forwards);
    table.strings("remote_forwards", &ssh.remote_forwards);
    table.strings("dynamic_forwards", &ssh.dynamic_forwards);
    table.flag("agent_forwarding", ssh.agent_forwarding);
    table.flag("x11", ssh.x11);
    if let Some(seconds) = ssh.keepalive {
        table.pair("keepalive", &seconds.to_string());
    }

    let serial = &profile.serial;
    if let Some(baud) = serial.baud {
        table.pair("baud", &baud.to_string());
    }
    table.optional("frame", serial.frame.as_deref());
    // Numbers, which these keys take, where what is held is one.
    if let Some(bits) = &serial.data_bits {
        table.pair("data_bits", &number(bits, is_whole));
    }
    table.optional("parity", serial.parity.as_deref());
    if let Some(bits) = &serial.stop_bits {
        table.pair("stop_bits", &number(bits, is_decimal));
    }
    table.optional("flow_control", serial.flow_control.as_deref());
    table.optional("input_newline", serial.input_newline.as_deref());
    table.optional("output_newline", serial.output_newline.as_deref());
    table.flag("local_echo", serial.local_echo);
    table.flag("hex_output", serial.hex_output);
    table.text
}

/// A table that is being written.
struct Written {
    text: String,
    line: Line,
}

impl Written {
    /// A line `key = value`, the value as it is to be written.
    fn pair(&mut self, key: &str, value: &str) {
        self.text
            .push_str(&format!("{key} = {value}{}", self.line.0));
    }

    /// A string key, if it is set.
    fn optional(&mut self, key: &str, value: Option<&str>) {
        if let Some(value) = value {
            self.pair(key, &string(value));
        }
    }

    /// A key that is an array of strings, if there are any.
    fn strings(&mut self, key: &str, values: &[String]) {
        if !values.is_empty() {
            let values: Vec<String> = values.iter().map(|value| string(value)).collect();
            self.pair(key, &format!("[{}]", values.join(", ")));
        }
    }

    /// A key that is true, if it is: false is what it is without it.
    fn flag(&mut self, key: &str, on: bool) {
        if on {
            self.pair(key, "true");
        }
    }

    /// The login script as an array of inline tables: on one line for a
    /// step, and a line for each if there are more.
    fn steps(&mut self, steps: &[LoginStep]) {
        let step = |step: &LoginStep| {
            let optional = if step.optional {
                ", optional = true"
            } else {
                ""
            };
            format!(
                "{{ expect = {}, send = {}{optional} }}",
                string(&step.expect),
                string(&step.send)
            )
        };
        match steps {
            [] => {}
            [only] => self.pair("login_script", &format!("[{}]", step(only))),
            many => {
                let ending = self.line.0;
                let mut array = format!("[{ending}");
                for each in many {
                    array.push_str(&format!("    {},{ending}", step(each)));
                }
                array.push(']');
                self.pair("login_script", &array);
            }
        }
    }
}

/// `text` as a TOML string: in single quotes, which take what is between
/// them as it is, where it has a backslash, as a path does, and nothing that
/// a literal string cannot hold, and in double quotes, with what needs it
/// escaped, otherwise.
fn string(text: &str) -> String {
    let literal =
        text.contains('\\') && !text.contains('\'') && !text.chars().any(char::is_control);
    if literal {
        format!("'{text}'")
    } else {
        quoted(text)
    }
}

/// `name` as the key of a table: bare where TOML takes it so, in quotes where
/// it does not.
fn key(name: &str) -> String {
    let bare = !name.is_empty()
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-');
    if bare { name.to_owned() } else { quoted(name) }
}

/// `text` as it is written where a key takes a number: as the number, if it
/// is one of the kind that `is_number` says, and as a string if it is not, for
/// the reader to say that it is not what the key takes.
fn number(text: &str, is_number: fn(&str) -> bool) -> String {
    if is_number(text) {
        text.to_owned()
    } else {
        string(text)
    }
}

/// Whether `text` is a whole number as TOML writes one: digits, and no zero
/// in front of them.
fn is_whole(text: &str) -> bool {
    !text.is_empty()
        && text.len() <= 18
        && text.bytes().all(|byte| byte.is_ascii_digit())
        && (text == "0" || !text.starts_with('0'))
}

/// Whether `text` is a number as TOML writes one: a whole one, or one with a
/// fraction.
fn is_decimal(text: &str) -> bool {
    match text.split_once('.') {
        None => is_whole(text),
        Some((whole, fraction)) => {
            is_whole(whole)
                && !fraction.is_empty()
                && fraction.bytes().all(|byte| byte.is_ascii_digit())
        }
    }
}

#[cfg(test)]
mod tests;
