//! Reads the text of a config file into settings, with a warning for each
//! part of it that could not be used.

use std::ops::RangeInclusive;
use std::thread;

use super::document::{self, Entry, Item, Lines, Table, Value};
use super::layout::{self, Keys, Takes};
use super::profile::{self, Connection, Kind, LoginStep, Place, Profile, Serial};
use super::schemes;
use super::settings::{Binding, Rgb, Settings};
use super::warning::{Warning, key_path, quoted};
use crate::command::{Command, Mode};

/// The stack a text is read on.
///
/// TOML can nest tables far deeper than the 80 levels its parser allows
/// suggest: each of 80 inline tables within one another can sit behind a
/// dotted key of 80 keys, which makes some 6,500 tables. The parser goes
/// down them a stack frame or more at a time, when it drops them if not
/// before, and so does the reading here. Measured, that takes between 1 and
/// 2 MiB, and up to 8 MiB when the parser is built without optimisation.
/// The main thread of a Windows program has 1 MiB, and a text of 13 KB can
/// be that deep.
///
/// A stack is only address space until it is used, so this costs a text
/// of ordinary depth nothing.
const STACK_BYTES: usize = 64 * 1024 * 1024;

/// The settings that `text` holds.
///
/// Every key is taken on its own: one that is unknown, or whose value is
/// not what the key takes, gets a warning and changes nothing, and the rest
/// of the file still applies. Only a text that is not TOML at all applies
/// as a whole or not: it gives the defaults and one warning.
pub(super) fn read(text: &str) -> (Settings, Vec<Warning>) {
    match read_whole(text) {
        Ok(read) => read,
        // A text that is not TOML at all applies as the defaults, with the
        // warning that says so.
        Err(warning) => (Settings::default(), vec![warning]),
    }
}

/// Reads `text` as [`read`] does, but says whether the text could be read
/// as a whole: only a text that is not TOML, or that could not be read for
/// lack of a thread, cannot, and the warning that is the error says why.
/// What a caller that already has settings makes of that is its own to
/// decide, where [`read`] has none to fall back on.
pub(super) fn read_whole(text: &str) -> Result<(Settings, Vec<Warning>), Warning> {
    match on_a_big_stack(|| read_on_this_stack(text)) {
        Ok(read) => read,
        Err(problem) => Err(Warning {
            line: None,
            key: String::new(),
            message: format!("{problem}; the defaults are used"),
        }),
    }
}

/// Does `work` on a thread of its own with the stack that a TOML text of any
/// depth may take, and waits for it. The error says, for the user, why that
/// could not be done.
pub(super) fn on_a_big_stack<R: Send>(work: impl FnOnce() -> R + Send) -> Result<R, String> {
    let outcome = thread::scope(|scope| {
        thread::Builder::new()
            .stack_size(STACK_BYTES)
            .spawn_scoped(scope, work)
            .map(|working| working.join())
    });
    match outcome {
        Ok(Ok(done)) => Ok(done),
        // Only where a panic unwinds. Where it aborts, as in a release
        // build, there is nobody left to tell.
        Ok(Err(_)) => Err("reading the file went wrong inside FerTerm, which is a bug".to_owned()),
        Err(error) => Err(format!(
            "the file could not be read for lack of a thread ({error})"
        )),
    }
}

/// Reads `text` as [`read`] does, on the stack of the calling thread. The
/// error is the warning for a text that is not TOML.
fn read_on_this_stack(text: &str) -> Result<(Settings, Vec<Warning>), Warning> {
    let document = match document::parse(text) {
        Ok(root) => root,
        Err(error) => return Err(not_toml(text, &error)),
    };
    let mut reader = Reader {
        text,
        lines: Lines::of(text),
        path: Vec::new(),
        settings: Settings::default(),
        unbound: Vec::new(),
        warnings: Vec::new(),
    };
    reader.table(layout::ROOT, &document);
    let Reader {
        mut settings,
        unbound: mut keys,
        warnings,
        ..
    } = reader;
    // The removals first, then the bindings, each in the order of the file.
    keys.append(&mut settings.keys);
    settings.keys = keys;
    Ok((settings, warnings))
}

/// The warning for `text` not being TOML.
fn not_toml(text: &str, error: &document::SyntaxError) -> Warning {
    let (line, place) = match error.at {
        Some(at) => {
            let (line, column) = document::position(text, at);
            (Some(line), format!(" at column {column}"))
        }
        None => (None, String::new()),
    };
    Warning {
        line,
        key: String::new(),
        message: format!(
            "not valid TOML{place}: {}; nothing in the file is applied until this is put \
             right",
            error.message
        ),
    }
}

struct Reader<'a> {
    text: &'a str,
    lines: Lines,
    /// The keys from the top of the file down to the one being read.
    path: Vec<&'a str>,
    /// What has been read so far. Of the key bindings, only those that
    /// bind keys are here yet.
    settings: Settings,
    /// The key bindings read so far that unbind keys.
    unbound: Vec<Binding>,
    warnings: Vec<Warning>,
}

impl<'a> Reader<'a> {
    /// Reads the keys of a table, each as `keys` says.
    fn table(&mut self, keys: Keys, table: &'a Table) {
        for entry in &table.0 {
            self.path.push(&entry.key);
            match keys.iter().find(|(name, _)| *name == entry.key) {
                Some((_, takes)) => self.value(takes, entry),
                None => self.unknown(keys, entry),
            }
            self.path.pop();
        }
    }

    /// Reads the value of the key at `self.path`, or warns that it is not
    /// what the key takes.
    fn value(&mut self, takes: &Takes, entry: &'a Entry) {
        let Err(wrong) = self.take(takes, &entry.item) else {
            return;
        };
        let effect = match takes {
            Takes::Table(_) | Takes::Bindings(_) | Takes::Rows(_) | Takes::Steps(_) => {
                "it is ignored"
            }
            _ => "the default is used",
        };
        let message = format!(
            "expected {}, found {}; {effect}",
            takes.expected(),
            self.quote(wrong)
        );
        self.warn(self.place(entry, wrong), message);
    }

    /// Puts a value where the settings keep it. If it is not what the key
    /// takes, nothing is changed and the error is the part of the value to
    /// point at.
    fn take(&mut self, takes: &Takes, item: &'a Item) -> Result<(), &'a Item> {
        match (takes, &item.value) {
            (Takes::Table(keys), Value::Table(table)) => self.table(keys, table),
            (Takes::Bindings(mode), Value::Table(table)) => self.bindings(*mode, table),
            (Takes::Text(set), Value::Text(text)) => set(&mut self.settings, text.clone()),
            (Takes::Texts(set), Value::List(items)) => set(&mut self.settings, texts(items)?),
            (Takes::Alphabet(limits, set), Value::Text(keys)) if is_alphabet(keys, limits) => {
                set(&mut self.settings, keys.clone());
            }
            (Takes::Number(limits, set), value) => {
                // Not a number is within no limits.
                let within = number(value).filter(|number| limits.contains(number));
                set(&mut self.settings, within.ok_or(item)?);
            }
            (Takes::Count(limits, set), Value::Integer(count)) if limits.contains(count) => {
                set(&mut self.settings, *count);
            }
            (Takes::CountOrText(limits, set, _), Value::Integer(count))
                if limits.contains(count) =>
            {
                set(&mut self.settings, *count);
            }
            (Takes::CountOrText(_, _, set), Value::Text(text)) => {
                set(&mut self.settings, text.clone());
            }
            (Takes::Flag(set), Value::Bool(flag)) => set(&mut self.settings, *flag),
            (Takes::Choice(words, set), Value::Text(word)) => {
                let place = words.iter().position(|choice| choice == word);
                set(&mut self.settings, place.ok_or(item)?);
            }
            (Takes::Color(place), Value::Text(text)) => {
                *place(&mut self.settings.colors) = Some(color(text).ok_or(item)?);
            }
            (Takes::Scheme(set), Value::Text(name)) => match schemes::find(name) {
                Some(scheme) => set(&mut self.settings, scheme),
                None => {
                    let message = self.unknown_scheme(name, item);
                    self.warn(item.at.start, message);
                }
            },
            (Takes::Tint(set), Value::Text(text)) => {
                set(&mut self.settings, color(text).ok_or(item)?);
            }
            (Takes::Pairs(set), Value::Table(table)) => set(&mut self.settings, pairs(table)?),
            (Takes::Rows(keys), Value::List(items)) => self.rows(keys, items),
            (Takes::Steps(keys), Value::List(items)) => self.steps(keys, items, item.at.start),
            _ => return Err(item),
        }
        Ok(())
    }

    /// Reads an array of tables, each as a profile that has the `keys`.
    /// One that is not a table is warned of and left out, as is one that
    /// is no profile.
    fn rows(&mut self, keys: Keys, items: &'a [Item]) {
        for item in items {
            match &item.value {
                Value::Table(table) => self.row(keys, table, item),
                _ => {
                    let found = self.quote(item);
                    let message = format!("expected a table, found {found}; it is ignored");
                    self.warn(item.at.start, message);
                }
            }
        }
    }

    /// Reads an array of tables, each as a step of the login script of the
    /// profile that is being read, with the `keys`. The steps are one script:
    /// a step that was left out would have what follows it sent at the wrong
    /// place, so if anything about any of them is warned of, a step that is
    /// no table, one that has no `expect` or no `send`, or a key that is
    /// unknown or has the wrong value, the whole script is ignored. `at` is
    /// where the array starts.
    fn steps(&mut self, keys: Keys, items: &'a [Item], at: usize) {
        let warned = self.warnings.len();
        for item in items {
            let Value::Table(table) = &item.value else {
                let found = self.quote(item);
                self.warn(item.at.start, format!("expected a table, found {found}"));
                continue;
            };
            self.settings.row().login_script.push(LoginStep::default());
            self.table(keys, table);
            for needed in ["expect", "send"] {
                if !table.0.iter().any(|entry| entry.key == needed) {
                    self.warn(item.at.start, format!("a step has no `{needed}`"));
                }
            }
        }
        if self.warnings.len() > warned {
            self.settings.row().login_script.clear();
            let message = "a step of the script is not valid; the whole script is ignored";
            self.warn(at, message.to_owned());
        }
    }

    /// Reads the table of one profile, and keeps the profile if it is one.
    fn row(&mut self, keys: Keys, table: &'a Table, item: &Item) {
        let line = self.lines.line(item.at.start);
        self.settings.profiles.push(Profile {
            place: Place(Some(line)),
            ..Profile::default()
        });
        self.table(keys, table);
        let Some(profile) = self.settings.profiles.pop() else {
            return;
        };
        if let Some(profile) = self.checked(profile, table, item.at.start) {
            self.settings.profiles.push(profile);
        }
    }

    /// The profile that was read, put right where it is wrong in a way
    /// that leaves it a profile; or `None`, with a warning that says why,
    /// where it is not one. `at` is the start of its table.
    fn checked(&mut self, mut profile: Profile, table: &'a Table, at: usize) -> Option<Profile> {
        profile.name = profile.name.trim().to_owned();
        let name = format!("{:?}", &*quoted(&profile.name));
        let ignored = |problem: &str| format!("profile {name}: {problem}; the profile is ignored");
        if profile.name.is_empty() {
            self.warn(at, "a profile has no `name`; it is ignored".to_owned());
            return None;
        }
        let same = |other: &Profile| other.name.to_lowercase() == profile.name.to_lowercase();
        if self.settings.profiles.iter().any(same) {
            self.warn(at, ignored("another profile has the name, ignoring case"));
            return None;
        }
        self.check_group(&mut profile, table);
        self.check_port(&mut profile, table);
        // The panes of a profile that names a scheme there is none of have
        // the colours of the window, as the ones of a profile that names
        // none do.
        let unknown = profile
            .color_scheme
            .take_if(|name| schemes::find(name).is_none());
        if let Some(scheme) = unknown {
            let found = format!("{:?}", &*quoted(&scheme));
            let instead = "the colours of the window are used";
            let problem = scheme_slip(&scheme, &found, instead);
            self.warn(at, format!("profile {name}: {problem}"));
        }
        match profile.kind {
            Kind::Program if profile.program.is_none() => {
                let problem = "it has no `program`, and is not `type = \"ssh\"`, `\"telnet\"` or \
                               `\"serial\"`";
                self.warn(at, ignored(problem));
                return None;
            }
            Kind::Ssh if profile.ssh.host.is_empty() => {
                self.warn(at, ignored("it is `type = \"ssh\"` and has no `host`"));
                return None;
            }
            Kind::Telnet if profile.ssh.host.is_empty() => {
                self.warn(at, ignored("it is `type = \"telnet\"` and has no `host`"));
                return None;
            }
            Kind::Serial if profile.serial.port.is_empty() => {
                self.warn(at, ignored("it is `type = \"serial\"` and has no `port`"));
                return None;
            }
            _ => {}
        }
        // The keys of the kinds that this one is not, which are of no use.
        for entry in &table.0 {
            let Some(kinds) = profile::kinds_with(&entry.key) else {
                continue;
            };
            if !kinds.contains(&profile.kind) {
                self.path.push(&entry.key);
                let message = format!("only {} has this; it is ignored", profile::only(kinds));
                self.warn(entry.key_at, message);
                self.path.pop();
            }
        }
        match profile.kind {
            Kind::Program => profile.ssh = Connection::default(),
            Kind::Ssh => profile.program = None,
            Kind::Telnet => {
                profile.program = None;
                profile.ssh = Connection {
                    host: profile.ssh.host,
                    port: profile.ssh.port,
                    ..Connection::default()
                };
            }
            Kind::Serial => {
                profile.program = None;
                profile.ssh = Connection::default();
            }
        }
        if profile.kind != Kind::Serial {
            profile.serial = Serial::default();
        }
        if matches!(profile.kind, Kind::Telnet | Kind::Serial) {
            profile.args = Vec::new();
            profile.directory = None;
            profile.env = Vec::new();
        }
        self.keep_usable_variables(&mut profile, table);
        Some(profile)
    }

    /// Leaves the group of `profile` without the blanks around it, as the
    /// name is, and takes it away with a warning if nothing is left of it:
    /// the profile is then in no group, and is kept.
    fn check_group(&mut self, profile: &mut Profile, table: &'a Table) {
        let Some(group) = profile.group.take() else {
            return;
        };
        let group = group.trim();
        if !group.is_empty() {
            profile.group = Some(group.to_owned());
            return;
        }
        if let Some(entry) = table.0.iter().find(|entry| entry.key == "group") {
            self.path.push("group");
            let message = "the group is empty or only blanks; it is ignored".to_owned();
            self.warn(entry.item.at.start, message);
            self.path.pop();
        }
    }

    /// Warns where the `port` of `profile` is of the wrong kind for the
    /// profile: the key takes a number or a string, since it is the port of
    /// a connection or the name of a serial port, and which is wanted is
    /// known only now. What was read of the other kind is dropped.
    fn check_port(&mut self, profile: &mut Profile, table: &'a Table) {
        let Some(entry) = table.0.iter().find(|entry| entry.key == "port") else {
            return;
        };
        let wanted = match profile.kind {
            Kind::Serial => (profile.ssh.port.take().is_some())
                .then_some("expected the name of a serial port as a string, such as \"COM3\""),
            Kind::Ssh | Kind::Telnet => (!profile.serial.port.is_empty()).then(|| {
                profile.serial.port.clear();
                "expected a whole number from 1 to 65535"
            }),
            Kind::Program => None,
        };
        if let Some(wanted) = wanted {
            self.path.push("port");
            let message = format!(
                "{wanted}, found {}; the default is used",
                self.quote(&entry.item)
            );
            self.warn(entry.item.at.start, message);
            self.path.pop();
        }
    }

    /// Drops the variables of `profile` that could not be passed on to a
    /// program, each with a warning.
    fn keep_usable_variables(&mut self, profile: &mut Profile, table: &'a Table) {
        let at = table.0.iter().find(|entry| entry.key == "env");
        let at = at.map_or(0, |entry| entry.key_at);
        let mut kept = Vec::new();
        for (name, value) in std::mem::take(&mut profile.env) {
            match profile::env_problem(&name, &value) {
                None => kept.push((name, value)),
                Some(problem) => {
                    self.path.push("env");
                    self.warn(at, format!("{problem}; the variable is ignored"));
                    self.path.pop();
                }
            }
        }
        profile.env = kept;
    }

    /// Reads the table of bindings of one mode: every key is a key
    /// sequence and its value names a command, or is `unbind`.
    fn bindings(&mut self, mode: Mode, table: &'a Table) {
        for entry in &table.0 {
            self.path.push(&entry.key);
            match self.bound(&entry.item) {
                Ok(command) => {
                    let binding = Binding {
                        mode,
                        keys: entry.key.clone(),
                        command,
                        line: Some(self.lines.line(entry.key_at)),
                    };
                    match command {
                        Some(_) => self.settings.keys.push(binding),
                        None => self.unbound.push(binding),
                    }
                }
                Err(message) => self.warn(self.place(entry, &entry.item), message),
            }
            self.path.pop();
        }
    }

    /// What a binding is set to: a command, or `None` to unbind. The error
    /// is the warning for a value that is neither.
    fn bound(&self, item: &Item) -> Result<Option<Command>, String> {
        let unbind = layout::UNBIND;
        match &item.value {
            Value::Text(name) if name == unbind => Ok(None),
            Value::Text(name) => name.parse().map(Some).map_err(|_| {
                let names = Command::ALL.iter().map(|command| command.name());
                let found = self.quote(item);
                match nearest(name, names.chain([unbind])) {
                    Some(near) => format!(
                        "unknown command {found}, the binding is ignored; did you mean \
                         \"{near}\"?"
                    ),
                    None => format!("unknown command {found}, the binding is ignored"),
                }
            }),
            other => {
                let found = self.quote(item);
                let mut message = format!(
                    "expected the name of a command or \"{unbind}\", found {found}; the \
                     binding is ignored"
                );
                if matches!(other, Value::Table(_)) {
                    // Helix writes a sequence as tables within tables.
                    message.push_str(
                        ". A key sequence is one key in quotes with spaces between the \
                         presses, as in \"g g\"",
                    );
                }
                Err(message)
            }
        }
    }

    /// What a warning says of a colour scheme that there is none of: that
    /// the default is used, and which schemes the name may have been meant
    /// for.
    fn unknown_scheme(&self, name: &str, item: &Item) -> String {
        let found = self.quote(item);
        let instead = format!("\"{}\" is used", schemes::DEFAULT.name);
        scheme_slip(name, &found, &instead)
    }

    /// Warns of a key that the table it is in does not have.
    fn unknown(&mut self, keys: Keys, entry: &Entry) {
        let what = match entry.item.value {
            Value::Table(_) => "table",
            _ => "key",
        };
        let names = keys.iter().map(|(name, _)| *name);
        let hint = match nearest(&entry.key, names.clone()) {
            Some(near) => format!("did you mean `{near}`?"),
            None => known(names),
        };
        self.warn(entry.key_at, format!("unknown {what}, ignored; {hint}"));
    }

    /// Adds a warning about the key at `self.path`, on the line of the byte
    /// at `at`.
    fn warn(&mut self, at: usize, message: String) {
        self.warnings.push(Warning {
            line: Some(self.lines.line(at)),
            key: key_path(&self.path),
            message,
        });
    }

    /// Where a warning about `wrong`, a part of the value of `entry`,
    /// points. A table is written all over the file, so there it is the
    /// key.
    fn place(&self, entry: &Entry, wrong: &Item) -> usize {
        match wrong.value {
            Value::Table(_) => entry.key_at,
            _ => wrong.at.start,
        }
    }

    /// A value as a warning shows it: a table or an array by its kind, and
    /// anything else as the file has it, up to the end of its line and cut
    /// short if it is long.
    fn quote(&self, item: &Item) -> String {
        match item.value {
            Value::Table(_) => "a table".to_owned(),
            Value::List(_) => "an array".to_owned(),
            _ => {
                // The place comes from the parser. Should it ever be one
                // that is not in the text, there is nothing to quote, which
                // is better than a start that fails.
                let written = self.text.get(item.at.clone()).unwrap_or("");
                quoted(written.lines().next().unwrap_or("")).into_owned()
            }
        }
    }
}

/// A value as a number, if it is one.
fn number(value: &Value) -> Option<f32> {
    match *value {
        Value::Integer(whole) => Some(whole as f32),
        Value::Number(number) => Some(number as f32),
        _ => None,
    }
}

/// The names and strings of a table, or the first value that is not a
/// string.
fn pairs(table: &Table) -> Result<Vec<(String, String)>, &Item> {
    table
        .0
        .iter()
        .map(|entry| match &entry.item.value {
            Value::Text(text) => Ok((entry.key.clone(), text.clone())),
            _ => Err(&entry.item),
        })
        .collect()
}

/// The strings of a list, or the first item that is not one.
fn texts(items: &[Item]) -> Result<Vec<String>, &Item> {
    items
        .iter()
        .map(|item| match &item.value {
            Value::Text(text) => Ok(text.clone()),
            _ => Err(item),
        })
        .collect()
}

/// Whether `keys` is keys to type, as many of them as `limits` allow: each
/// character is one that shows, so neither a blank nor a control character,
/// and none is there twice.
fn is_alphabet(keys: &str, limits: &RangeInclusive<usize>) -> bool {
    // The count first: it keeps the comparing below to a few characters,
    // whatever the length of the string.
    let keys: Vec<char> = keys.chars().take(limits.end() + 1).collect();
    let shows = |key: &char| !key.is_whitespace() && !key.is_control();
    let twice = |(index, key): (usize, &char)| keys[..index].contains(key);
    limits.contains(&keys.len()) && keys.iter().all(shows) && !keys.iter().enumerate().any(twice)
}

/// Reads a colour written as `#RRGGBB`, in hexadecimal digits of either
/// case.
fn color(text: &str) -> Option<Rgb> {
    let digits = text.strip_prefix('#')?;
    if digits.len() != 6 || !digits.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    let channel = |index: usize| u8::from_str_radix(&digits[index..index + 2], 16).ok();
    Some([channel(0)?, channel(2)?, channel(4)?])
}

/// The name among `names` that `word` is most likely a slip of, if any is
/// close enough to be one.
fn nearest<'n>(word: &str, names: impl Iterator<Item = &'n str>) -> Option<&'n str> {
    let letters = word.chars().count();
    // With more than a third of the letters wrong it is another word.
    let close = |wrong: usize, name: &str| wrong * 3 <= name.len().max(letters);
    names
        // A name is at least as many letters off as it is longer or
        // shorter. That settles most names without comparing letters, and
        // keeps a word of any length from being compared with them all.
        .filter(|name| close(name.len().abs_diff(letters), name))
        .map(|name| (edits(word, name), name))
        .filter(|(edits, name)| close(*edits, name))
        .min_by_key(|(edits, _)| *edits)
        .map(|(_, name)| name)
}

/// The most schemes a warning suggests for a name that is none's.
const MOST_SUGGESTED: usize = 3;

/// What a warning says of the colour scheme `name`, written as `found`, that
/// there is none of: what is done `instead`, and which schemes the name may
/// have been meant for.
fn scheme_slip(name: &str, found: &str, instead: &str) -> String {
    let near = nearest_schemes(name);
    match near.as_slice() {
        [] => format!("unknown colour scheme {found}; {instead}"),
        [only] => format!("unknown colour scheme {found}; {instead}; did you mean \"{only}\"?"),
        [rest @ .., last] => {
            let rest: Vec<String> = rest.iter().map(|name| format!("\"{name}\"")).collect();
            format!(
                "unknown colour scheme {found}; {instead}; did you mean {} or \"{last}\"?",
                rest.join(", ")
            )
        }
    }
}

/// The names of the colour schemes that `word` may be a slip of or the
/// start of, the nearest first, and at most [`MOST_SUGGESTED`] of them.
/// Case does not count, and neither do the blanks that a name has between
/// its words.
pub(super) fn nearest_schemes(word: &str) -> Vec<&'static str> {
    let simple = |name: &str| {
        name.chars()
            .filter(|letter| !letter.is_whitespace() && *letter != '-' && *letter != '_')
            .flat_map(char::to_lowercase)
            .collect::<String>()
    };
    let word = simple(word);
    let mut found: Vec<(usize, &'static str)> = schemes::ALL
        .iter()
        .filter_map(|scheme| {
            let name = simple(scheme.name);
            let wrong = edits(&word, &name);
            let slip = wrong * 3 <= name.len().max(word.len());
            let start = !word.is_empty() && name.contains(&word);
            // A name that holds the word is nearer than any slip of it.
            match (start, slip) {
                (true, _) => Some((0, scheme.name)),
                (false, true) => Some((wrong + 1, scheme.name)),
                (false, false) => None,
            }
        })
        .collect();
    found.sort_by_key(|(wrong, _)| *wrong);
    found
        .into_iter()
        .take(MOST_SUGGESTED)
        .map(|(_, name)| name)
        .collect()
}

/// How many letters have to be added, dropped, replaced or swapped with
/// their neighbour to turn one word into the other.
fn edits(from: &str, to: &str) -> usize {
    let from: Vec<char> = from.chars().collect();
    let to: Vec<char> = to.chars().collect();
    // `rows[i][j]` is the answer for the first `i` letters of `from` and
    // the first `j` letters of `to`. The words are names: a few letters.
    let mut rows = vec![vec![0; to.len() + 1]; from.len() + 1];
    for i in 0..=from.len() {
        for j in 0..=to.len() {
            rows[i][j] = if i == 0 || j == 0 {
                i + j
            } else {
                let (a, b) = (from[i - 1], to[j - 1]);
                let mut fewest = (rows[i - 1][j - 1] + usize::from(a != b))
                    .min(rows[i - 1][j] + 1)
                    .min(rows[i][j - 1] + 1);
                if i > 1 && j > 1 && a == to[j - 2] && b == from[i - 2] {
                    fewest = fewest.min(rows[i - 2][j - 2] + 1);
                }
                fewest
            };
        }
    }
    rows[from.len()][to.len()]
}

/// Says which names a table has: "the known ones here are a, b and c".
fn known<'n>(names: impl Iterator<Item = &'n str>) -> String {
    let names: Vec<&str> = names.collect();
    let Some((last, rest)) = names.split_last() else {
        return "nothing is known here".to_owned();
    };
    if rest.is_empty() {
        return format!("the only one known here is {last}");
    }
    format!("the known ones here are {} and {last}", rest.join(", "))
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod profile_tests;
