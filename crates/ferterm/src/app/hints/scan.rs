//! What a line of text holds that a user is likely to want: addresses on
//! the web, paths of files, and the hashes git prints.
//!
//! The text is what a shell printed, which is anything at all. So a line is
//! gone through once, from its start, by rules that look ahead no further
//! than what they take, and nothing here takes more than time in step with
//! the length of the line. What is found never overlaps: where one thing
//! lies within another, as a hash does in an address, only the outer one is
//! found.
//!
//! # Addresses
//!
//! `http://`, `https://` and `file://`, in either case, and what follows
//! up to a blank or a character that no address has, such as `<`, `"` or a
//! backtick. An address written without those, from `www.` on, is found
//! too if a name with a dot follows: `www.example.com`. Other schemes are
//! left alone, and nothing in them is found either: what a program does
//! with `something://` is not known here, and to open it could do harm.
//!
//! What ends an address in running text is taken off its end: `.`, `,`,
//! `;`, `:`, `!`, `?`, `'` and `*`. A closing bracket belongs to it only if
//! the bracket was opened within it, which keeps the last of
//! `/wiki/Rust_(language)` and leaves out the last of `(see http://x.org)`.
//!
//! # Paths
//!
//! A path is a run of the characters of names (letters and digits of any
//! script and `_ - . + @ ~ % $ #`) and of separators, `/` and `\`, that
//! has a letter in it and is one of these:
//!
//! - from a drive, `C:\` or `C:/`, on;
//! - from `\\` or `//` on, with a second name after the first: a share;
//! - from `/` on, with a second name after the first;
//! - anything else with a separator in it, which covers `~/`, `./`, `../`
//!   and `src/main.rs`.
//!
//! `/tmp` is left out with `/all` and `/k`, which Windows commands take as
//! options, and whatever starts with a single `\` with `\n` and `\t`. A
//! name without a separator is no path, however much `Cargo.toml` looks
//! like a file: too much else looks like that.
//!
//! A blank ends a path. Two things carry one over blanks. Quotes, single,
//! double or backtick, around something that starts as a path starts:
//! `"C:\Program Files\Git"`. And the prompt of cmd and of PowerShell: the
//! first drive or share of a line, when a `>` follows it closely.
//!
//! A full stop after a name is taken off the end. A bracketed part of a
//! name, as in `app/(admin)/page.tsx`, belongs to the path when it opens
//! after a separator and closes again.
//!
//! The place in the file that compilers print after a path goes with it:
//! `:12`, `:12:5`, `(12)` and `(12,5)`. Within quotes, only the first two
//! are read as that.
//!
//! # Hashes
//!
//! Seven to forty of `0`-`9` and `a`-`f` that stand by themselves, with a
//! digit and a letter among them: all digits is a number, and all letters
//! may well be a word. Git prints lower case, and so only that is taken.
//! One that touches `-`, `_` or `#` is part of something else, such as the
//! identifiers that are written in groups, or a colour.

use std::ops::Range;

use super::{Kind, Position};

/// Something found in a line of text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    pub kind: Kind,
    /// The characters it is, counted from the start of the line.
    pub chars: Range<usize>,
    /// How many of those characters, from the first, are what there is to
    /// open: a path without the place in the file that follows it. All of
    /// them for anything else.
    pub target: usize,
    /// The place in the file that follows a path.
    pub position: Option<Position>,
    /// It is an address written without its scheme, which opening it takes.
    pub bare: bool,
}

/// Nothing longer than this many characters is found.
pub const LONGEST: usize = 2048;

/// How far after the first drive or share of a line a `>` is looked for.
const PROMPT: usize = 260;

/// Adds to `found` what `line` holds, in the order it is in. `line` is a
/// line of text without its line break.
pub fn scan(line: &[char], found: &mut Vec<Found>) {
    let mut scanner = Scanner {
        line,
        found,
        prompt_seen: false,
    };
    let mut at = 0;
    while at < line.len() {
        at = scanner.step(at);
    }
}

struct Scanner<'a> {
    line: &'a [char],
    found: &'a mut Vec<Found>,
    /// A drive or a share has been met on this line, so a later one is not
    /// a prompt's.
    prompt_seen: bool,
}

impl Scanner<'_> {
    /// Looks at what starts at `at`, which nothing found so far reaches,
    /// adds what is found there and returns where to go on from: always
    /// further on.
    fn step(&mut self, at: usize) -> usize {
        let line = self.line;
        let first = line[at];
        if is_quote(first) {
            return match quoted_path(line, at) {
                Some((path, after)) => self.take(path, after),
                None => at + 1,
            };
        }
        if !is_name(first) && !is_separator(first) {
            return at + 1;
        }

        let name_end = at + count(&line[at..], is_name);
        if line[name_end..].starts_with(&[':', '/', '/'])
            && let Some(after) = self.address(at, name_end)
        {
            return after;
        }
        if let Some(after) = self.bare_address(at, name_end) {
            return after;
        }
        self.path_or_hashes(at, name_end)
    }

    /// Adds `found` unless it is too long, and returns `after`.
    fn take(&mut self, found: Found, after: usize) -> usize {
        if found.chars.len() <= LONGEST {
            self.found.push(found);
        }
        after
    }

    /// Deals with the address whose `://` follows the name that runs from
    /// `at` to `name_end`, and returns where to go on from. `None` if what
    /// is before the `://` is not a scheme, so this is no address.
    fn address(&mut self, at: usize, name_end: usize) -> Option<usize> {
        let line = self.line;
        // The scheme is as much of the name as a scheme can be, counted
        // back from the `://`, and starts with a letter.
        let in_scheme = |c: &char| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.');
        let back = line[at..name_end].iter().rev().take_while(|c| in_scheme(c));
        let mut start = name_end - back.count();
        start += count(&line[start..name_end], |c| !c.is_ascii_alphabetic());
        // One letter is a drive: `C://` is a path.
        if name_end - start < 2 {
            return None;
        }

        let from = name_end + 3;
        let (end, stop) = address_end(line, from);
        let scheme = &line[start..name_end];
        let known = ["http", "https", "file"].iter().any(|known| {
            let known = known.chars();
            known.eq(scheme.iter().map(char::to_ascii_lowercase))
        });
        // Whatever the scheme, nothing within the address is looked at.
        if !known {
            return Some(stop);
        }
        if !line[from..end].iter().any(|c| c.is_alphanumeric()) {
            return Some(from);
        }
        let address = Found {
            kind: Kind::Url,
            chars: start..end,
            target: end - start,
            position: None,
            bare: false,
        };
        Some(self.take(address, if end - start > LONGEST { stop } else { end }))
    }

    /// Adds the address without a scheme that the name from `at` to
    /// `name_end` starts, and returns where to go on from. `None` if it
    /// starts none.
    fn bare_address(&mut self, at: usize, name_end: usize) -> Option<usize> {
        let line = self.line;
        let name = &line[at..name_end];
        let prefix = ['w', 'w', 'w', '.'];
        let starts = name.len() > prefix.len()
            && name
                .iter()
                .zip(prefix)
                .all(|(c, p)| c.to_ascii_lowercase() == p);
        if !starts {
            return None;
        }
        // A name of the web has a dot in it, with something on both sides.
        let host = &name[prefix.len()..];
        let host = &host[..host.len() - count_back(host, |c| c == '.')];
        let dotted = host.windows(3).any(|around| {
            around[0].is_alphanumeric() && around[1] == '.' && around[2].is_alphanumeric()
        });
        if !dotted || !host[0].is_alphanumeric() {
            return None;
        }
        let (end, stop) = address_end(line, at);
        let address = Found {
            kind: Kind::Url,
            chars: at..end,
            target: end - at,
            position: None,
            bare: true,
        };
        Some(self.take(address, if end - at > LONGEST { stop } else { end }))
    }

    /// Adds the path that starts at `at`, or else the hashes in the run of
    /// characters there, and returns where to go on from. The name at `at`
    /// ends at `name_end`.
    fn path_or_hashes(&mut self, at: usize, name_end: usize) -> usize {
        let line = self.line;
        let drive = name_end == at + 1 && is_drive(&line[at..]);
        let body = if drive { at + 2 } else { at };
        let run_end = path_end(line, body);
        let share = line[body..].starts_with(&['\\', '\\']);

        // A prompt shows where it is and then `>`, blanks and all.
        if (drive || share) && !std::mem::replace(&mut self.prompt_seen, true) {
            let prompt_end = prompt_end(line, run_end);
            if let Some(end) = prompt_end.filter(|&end| is_path(&line[body..end], drive)) {
                let path = Found {
                    kind: Kind::Path,
                    chars: at..end,
                    target: end - at,
                    position: None,
                    bare: false,
                };
                return self.take(path, end);
            }
        }

        let end = without_full_stops(line, body, run_end);
        if !is_path(&line[body..end], drive) {
            hashes(line, at..run_end, self.found);
            return run_end;
        }
        // The place in the file follows the name directly, so not a name
        // that lost a full stop.
        let place = if end == run_end {
            position(line, end)
        } else {
            None
        };
        let (position, after) = match place {
            Some((position, after)) => (Some(position), after),
            None => (None, end),
        };
        let path = Found {
            kind: Kind::Path,
            chars: at..after,
            target: end - at,
            position,
            bare: false,
        };
        // Of a run too long to be a path, no part is one either.
        self.take(
            path,
            if after - at > LONGEST {
                run_end.max(after)
            } else {
                after
            },
        )
    }
}

/// How many of the characters that `chars` starts with are `wanted`.
fn count(chars: &[char], wanted: impl Fn(char) -> bool) -> usize {
    chars.iter().take_while(|&&c| wanted(c)).count()
}

/// How many of the characters that `chars` ends with are `wanted`.
fn count_back(chars: &[char], wanted: impl Fn(char) -> bool) -> usize {
    chars.iter().rev().take_while(|&&c| wanted(c)).count()
}

/// True for a character that names of files are made of, as far as a path
/// is told from what is around it by them.
fn is_name(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '_' | '-' | '.' | '+' | '@' | '~' | '%' | '$' | '#')
}

fn is_separator(c: char) -> bool {
    matches!(c, '/' | '\\')
}

fn is_quote(c: char) -> bool {
    matches!(c, '"' | '\'' | '`')
}

/// The bracket that closes `open`, if it is one that opens.
fn closing(open: char) -> Option<char> {
    match open {
        '(' => Some(')'),
        '[' => Some(']'),
        '{' => Some('}'),
        _ => None,
    }
}

/// True if `chars` starts with a drive: a letter, a colon and a separator.
fn is_drive(chars: &[char]) -> bool {
    matches!(chars, [letter, ':', separator, ..]
        if letter.is_ascii_alphabetic() && is_separator(*separator))
}

/// Where the address ends whose characters start at `from`, and where
/// what could be taken for part of it does: the first character after it
/// that no address has, or a bracket that closes what it did not open.
fn address_end(line: &[char], from: usize) -> (usize, usize) {
    let in_address = |c: char| match c {
        '-' | '.' | '_' | '~' | ':' | '/' | '?' | '#' | '[' | ']' | '@' | '!' | '$' | '&'
        | '\'' | '(' | ')' | '*' | '+' | ',' | ';' | '=' | '%' => true,
        // Of other scripts the letters, and not what stands between words.
        _ => c.is_alphanumeric(),
    };
    let (mut round, mut square) = (0_usize, 0_usize);
    let mut stop = from;
    while let Some(&c) = line.get(stop).filter(|&&c| in_address(c)) {
        let open = match c {
            ')' => &mut round,
            ']' => &mut square,
            _ => {
                round += usize::from(c == '(');
                square += usize::from(c == '[');
                stop += 1;
                continue;
            }
        };
        if *open == 0 {
            break;
        }
        *open -= 1;
        stop += 1;
    }
    let ends_a_sentence = |c: char| matches!(c, '.' | ',' | ';' | ':' | '!' | '?' | '\'' | '*');
    (stop - count_back(&line[from..stop], ends_a_sentence), stop)
}

/// Where the run of names and separators ends that starts at `from`, with
/// the bracketed parts that belong to it.
fn path_end(line: &[char], from: usize) -> usize {
    // A bracket that opened and has yet to close: where, and what closes
    // it. One at a time is all a name is allowed.
    let mut open: Option<(usize, char)> = None;
    let mut separated = false;
    let mut at = from;
    while let Some(&c) = line.get(at) {
        if is_separator(c) {
            separated = true;
        } else if open.is_some_and(|(_, close)| close == c) {
            open = None;
        } else if let (Some(close), true, None) = (closing(c), separated, open) {
            // A number in brackets is the place in the file.
            if position(line, at).is_some() {
                break;
            }
            open = Some((at, close));
        } else if !is_name(c) {
            break;
        }
        at += 1;
    }
    // One that never closed was not part of a name.
    open.map_or(at, |(opened, _)| opened)
}

/// Where the path from `from` to `end` ends once the full stops are off
/// that follow its last name. A name of nothing but full stops keeps
/// them: `..` is one.
fn without_full_stops(line: &[char], from: usize, end: usize) -> usize {
    let without = end - count_back(&line[from..end], |c| c == '.');
    let named = without > from && !is_separator(line[without - 1]);
    if named { without } else { end }
}

/// Whether `path` has the shape of a path, as the top of this file sets
/// out. `drive` says that a drive stood before it, which is then left out
/// of `path`.
fn is_path(path: &[char], drive: bool) -> bool {
    let leading = count(path, is_separator);
    if drive {
        return leading > 0;
    }
    let inner = path[leading..].iter().filter(|&&c| is_separator(c)).count();
    let rooted = match path {
        [] => false,
        ['/', '/', ..] | ['\\', '\\', ..] => leading == 2,
        ['/', ..] => leading == 1,
        // What the escapes in a text start with.
        ['\\', ..] => false,
        _ => true,
    };
    rooted && inner > 0 && path.iter().any(|c| c.is_alphabetic())
}

/// Where the path of a prompt ends that got as far as `run_end` before a
/// blank: at the `>` after it, if there is one before anything that no
/// name of a Windows file has, and close enough. A `>` after a blank or
/// after `-` or `=` is not a prompt's: it sends output somewhere, or is the
/// head of an arrow.
fn prompt_end(line: &[char], run_end: usize) -> Option<usize> {
    if line.get(run_end) != Some(&' ') {
        return None;
    }
    let ahead = &line[run_end..line.len().min(run_end + PROMPT)];
    let in_name =
        |c: char| !c.is_control() && !matches!(c, '<' | '>' | ':' | '"' | '|' | '?' | '*');
    let end = run_end + count(ahead, in_name);
    let last = line[end - 1];
    let closes = last.is_alphanumeric() || is_separator(last) || last == ')';
    (line.get(end) == Some(&'>') && closes).then_some(end)
}

/// The place in a file that is written at `at`, and where it ends: `:12`,
/// `:12:5`, `(12)` or `(12,5)`.
fn position(line: &[char], at: usize) -> Option<(Position, usize)> {
    let (between, close) = match line.get(at)? {
        ':' => (':', None),
        '(' => (',', Some(')')),
        _ => return None,
    };
    let (line_number, mut end) = number(line, at + 1)?;
    let mut column = None;
    if line.get(end) == Some(&between)
        && let Some((second, after)) = number(line, end + 1)
    {
        column = Some(second);
        end = after;
    }
    if let Some(close) = close {
        if line.get(end) != Some(&close) {
            return None;
        }
        end += 1;
    }
    let position = Position {
        line: line_number,
        column,
    };
    Some((position, end))
}

/// The number written at `at` in digits, and where it ends. `None` if no
/// digit is there, or more of them than a place in a file has.
fn number(line: &[char], at: usize) -> Option<(u32, usize)> {
    let digits = count(&line[at.min(line.len())..], |c| c.is_ascii_digit());
    if !(1..=9).contains(&digits) {
        return None;
    }
    let value = line[at..at + digits].iter().fold(0, |value, digit| {
        value * 10 + digit.to_digit(10).unwrap_or(0)
    });
    Some((value, at + digits))
}

/// The path in the quotes that open at `at`, and where to go on from after
/// the quote that closes them. `None` unless what is quoted is a path from
/// its first character to its last.
fn quoted_path(line: &[char], at: usize) -> Option<(Found, usize)> {
    let quote = line[at];
    let from = at + 1;
    let quoted = &line[from..];
    let drive = is_drive(quoted);
    // Only what starts as a path starts is taken blanks and all: most of
    // what is in quotes is said, not named.
    let starts = matches!(
        quoted,
        ['/' | '\\', ..] | ['~' | '.', '/' | '\\', ..] | ['.', '.', '/' | '\\', ..]
    );
    if !drive && !starts {
        return None;
    }
    let in_path = |c: char| !c.is_control() && !matches!(c, '<' | '>' | '"' | '|' | '?' | '*');
    // No further than a path can reach, however far off the quote closes.
    let within = &quoted[..quoted.len().min(LONGEST + 1)];
    let length = count(within, |c| c != quote && in_path(c));
    let end = from + length;
    if line.get(end) != Some(&quote) || length > LONGEST {
        return None;
    }
    if quoted[0].is_whitespace() || quoted[length - 1].is_whitespace() {
        return None;
    }

    // A colon after the drive's starts the place in the file, and nothing
    // follows that.
    let body = if drive { from + 2 } else { from };
    let name_end = body + count(&line[body..end], |c| c != ':');
    let position = match position(line, name_end) {
        Some((position, after)) if after == end => Some(position),
        _ if name_end == end => None,
        _ => return None,
    };
    if !is_path(&line[body..name_end], drive) {
        return None;
    }
    let path = Found {
        kind: Kind::Path,
        chars: from..end,
        target: name_end - from,
        position,
        bare: false,
    };
    Some((path, end + 1))
}

/// Adds to `found` the hashes among the characters `run` of `line`.
fn hashes(line: &[char], run: Range<usize>, found: &mut Vec<Found>) {
    // What a hash touches when it is part of something else: one of these,
    // or more letters and digits, where the run starts right after
    // something that was found.
    let joins = |at: Option<usize>| {
        let c = at.and_then(|at| line.get(at));
        c.is_some_and(|&c| matches!(c, '-' | '_' | '#') || c.is_alphanumeric())
    };
    let mut at = run.start;
    while at < run.end {
        let word = count(&line[at..run.end], char::is_alphanumeric);
        if word == 0 {
            at += 1;
            continue;
        }
        let chars = at..at + word;
        let digits = &line[chars.clone()];
        let hex = digits.iter().all(|c| matches!(c, '0'..='9' | 'a'..='f'));
        let mixed =
            digits.iter().any(char::is_ascii_digit) && digits.iter().any(char::is_ascii_alphabetic);
        let alone = !joins(at.checked_sub(1)) && !joins(Some(chars.end));
        if (7..=40).contains(&word) && hex && mixed && alone {
            found.push(Found {
                kind: Kind::Hash,
                target: word,
                chars: chars.clone(),
                position: None,
                bare: false,
            });
        }
        at = chars.end;
    }
}

#[cfg(test)]
mod tests;
