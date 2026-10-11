//! The file a recording is kept in: an asciicast, the format of asciinema.
//!
//! The file is lines of JSON. The first is the header, an object that gives
//! the size the terminal starts with. Every line after it is an entry: an
//! array of a time in seconds, a letter for the kind of entry, and a string.
//!
//! ```text
//! {"version": 2, "width": 80, "height": 24, "timestamp": 1760000000}
//! [0.250000, "o", "C:\\> dir\r\n\u001b[1mnotes.txt\u001b[m"]
//! [3.100000, "r", "100x30"]
//! [3.400000, "B", "ff"]
//! ```
//!
//! - `o` is output that is text, as a string.
//! - `r` is a resize, to columns `x` rows.
//! - `B` is output that is not text, as hexadecimal digits. The kind is ours.
//!
//! # Why not text alone
//!
//! An asciicast holds output as text, and what a program writes is bytes.
//! asciinema makes text of them by putting U+FFFD where the bytes are not
//! UTF-8. A terminal fed that text does not always end up as the terminal
//! fed the bytes did. Three ways this one differs, each held by a test:
//!
//! - A byte from 0x80 to 0x9F that stands alone is a control code that is
//!   ignored. As text it is a U+FFFD, which is printed.
//! - The byte 0x9C ends a device control string. As text it does not, and
//!   everything up to the next end of string is swallowed with it.
//! - A title is cut off at a number of bytes, and U+FFFD takes three bytes
//!   where the byte it replaces took one, so the title is cut elsewhere.
//!
//! So the bytes that are not UTF-8 are kept as they are, in entries of a
//! kind of their own. The format lets a program add kinds and tells readers
//! to pass over those they do not know, which asciinema's players do. In
//! them a recording made here plays without those bytes, which is all that
//! is lost; here it plays as it was.
//!
//! # What is kept
//!
//! Reading the output entries of a file back in order gives the bytes that
//! were recorded, every one, and each resize falls between the same two
//! bytes as it did. The pieces the bytes arrived in are not kept: the
//! terminal does not go by them. One piece may become several entries, and
//! a character cut in two by the end of a piece is written whole, with the
//! piece that finishes it.
//!
//! Times are kept to the microsecond. Sizes are kept up to 1000 columns and
//! 500 rows; a larger one is read as that.
//!
//! # What is read
//!
//! Version 2, which is what is written, and version 3, which newer
//! asciinema writes. Version 3 counts the time of an entry from the entry
//! before, puts the size in the header under `term`, and allows lines of
//! comment that start with `#`. Version 2 is written because every program
//! that reads asciicasts reads it, and because its times count from the
//! start, so that a line lost to damage does not move the lines after it.
//!
//! Input (`i`), markers (`m`), the exit status (`x`) and kinds not known
//! here are passed over. Their times still count.

use std::io::Write;
use std::str;

use ferterm_core::Size;

use super::json::{self, Scanner};

/// The longest line that is read as one. A longer one is not an entry
/// anybody wrote: asciinema takes what a program prints 128 KiB at a time
/// at most, and no character takes more than six bytes when written.
pub(super) const MAX_LINE_BYTES: usize = 1024 * 1024;

/// The most output that goes into one entry. More than this at a time is
/// spread over several entries of the same time, which keeps every line
/// written well under `MAX_LINE_BYTES`.
const MAX_ENTRY_BYTES: usize = 64 * 1024;

const _: () = assert!(6 * MAX_ENTRY_BYTES + 64 <= MAX_LINE_BYTES);

/// The widest and the tallest grid a recording can ask for: more than a 4K
/// screen shows at the smallest font. A terminal of this size takes about
/// 16 MiB, which is the most that a file can make a player take.
const MAX_SIZE: Size = Size::new(1000, 500);

/// The size of a recording whose header gives none, as asciinema has it.
const DEFAULT_SIZE: Size = Size::new(80, 24);

/// The fewest bytes an entry takes in the file, which is one with nothing
/// in its string and a time below ten seconds.
pub(super) const MIN_ENTRY_BYTES: u64 = 20;

/// Appends the first line of a recording of a terminal that starts out
/// `size` large. `timestamp` is when the recording starts, in seconds since
/// 1970, for whoever lists recordings.
pub(super) fn write_header(out: &mut Vec<u8>, size: Size, timestamp: Option<u64>) {
    let (cols, rows) = (size.cols.max(1), size.rows.max(1));
    // Writing to a vector cannot fail.
    let _ = write!(
        out,
        "{{\"version\": 2, \"width\": {cols}, \"height\": {rows}"
    );
    if let Some(timestamp) = timestamp {
        let _ = write!(out, ", \"timestamp\": {timestamp}");
    }
    out.extend_from_slice(b"}\n");
}

/// Turns what a terminal is fed into the lines of a recording.
///
/// Times are in microseconds since the recording started. An entry is never
/// given an earlier time than the entry before it: one that would be gets
/// the time of that entry.
#[derive(Default)]
pub(super) struct Encoder {
    /// The last bytes of the output so far, when they begin a character and
    /// do not finish it: at most three. They are written with the output
    /// that comes next.
    held: Vec<u8>,
    /// The time of the last entry written.
    latest: u64,
}

impl Encoder {
    /// Appends the entries for `bytes` of output at `micros`. All of them
    /// are whole lines, and there may be none: bytes that begin a character
    /// without finishing it wait for the rest of it.
    pub fn output(&mut self, micros: u64, bytes: &[u8], out: &mut Vec<u8>) {
        let time = self.stamp(micros);
        if self.held.is_empty() {
            let unfinished = write_output(time, bytes, out);
            self.held
                .extend_from_slice(&bytes[bytes.len() - unfinished..]);
        } else {
            self.held.extend_from_slice(bytes);
            let unfinished = write_output(time, &self.held, out);
            self.held.drain(..self.held.len() - unfinished);
        }
    }

    /// Appends the entry for a resize to `size` at `micros`.
    ///
    /// Bytes still waiting for the rest of their character are written
    /// first, as they are: the resize came after them.
    pub fn resize(&mut self, micros: u64, size: Size, out: &mut Vec<u8>) {
        let time = self.stamp(micros);
        self.write_held(time, out);
        let (cols, rows) = (size.cols.max(1), size.rows.max(1));
        start_entry(out, time, 'r');
        let _ = write!(out, "{cols}x{rows}");
        end_entry(out);
    }

    /// Appends whatever is still to be written when the recording ends.
    pub fn end(&mut self, out: &mut Vec<u8>) {
        self.write_held(self.latest, out);
    }

    /// The time of an entry noted at `micros`.
    fn stamp(&mut self, micros: u64) -> u64 {
        self.latest = self.latest.max(micros);
        self.latest
    }

    fn write_held(&mut self, time: u64, out: &mut Vec<u8>) {
        let mut entries = Entries::new(time, out);
        entries.bytes(&self.held);
        entries.end();
        self.held.clear();
    }
}

/// Appends the entries for `bytes` of output at `time`, and returns how
/// many bytes at their end are left out because they begin a character
/// without finishing it.
fn write_output(time: u64, bytes: &[u8], out: &mut Vec<u8>) -> usize {
    let mut entries = Entries::new(time, out);
    let mut rest = bytes;
    let unfinished = loop {
        let error = match str::from_utf8(rest) {
            Ok(text) => {
                entries.text(text);
                break 0;
            }
            Err(error) => error,
        };
        let (text, after) = rest.split_at(error.valid_up_to());
        entries.text(str::from_utf8(text).unwrap_or_default());
        match error.error_len() {
            Some(length) => {
                let (wrong, after) = after.split_at(length);
                entries.bytes(wrong);
                rest = after;
            }
            // Nothing wrong so far, only the end came too soon.
            None => break after.len(),
        }
    };
    entries.end();
    unfinished
}

/// Which of the two kinds of output entry is being written.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Text,
    Bytes,
}

/// Writes output as entries of one time: text and other bytes each in
/// entries of their kind, in the order given, no entry holding more than
/// `MAX_ENTRY_BYTES`.
struct Entries<'a> {
    out: &'a mut Vec<u8>,
    time: u64,
    /// The entry that has been started and not ended, and how many more
    /// bytes of output it may take.
    open: Option<(Kind, usize)>,
}

impl<'a> Entries<'a> {
    fn new(time: u64, out: &'a mut Vec<u8>) -> Self {
        Self {
            out,
            time,
            open: None,
        }
    }

    fn text(&mut self, mut text: &str) {
        while !text.is_empty() {
            let room = self.room_in(Kind::Text);
            // As much as fits without cutting a character in two. A new
            // entry has room for any character, so this ends.
            let (fits, later) = text.split_at(text.floor_char_boundary(room));
            if fits.is_empty() {
                self.end();
                continue;
            }
            json::escape(self.out, fits);
            self.open = Some((Kind::Text, room - fits.len()));
            text = later;
        }
    }

    fn bytes(&mut self, mut bytes: &[u8]) {
        while !bytes.is_empty() {
            let room = self.room_in(Kind::Bytes);
            if room == 0 {
                self.end();
                continue;
            }
            let (fits, later) = bytes.split_at(room.min(bytes.len()));
            json::hex(self.out, fits);
            self.open = Some((Kind::Bytes, room - fits.len()));
            bytes = later;
        }
    }

    /// How many more bytes fit in the open entry, after making sure that
    /// one of `kind` is open.
    fn room_in(&mut self, kind: Kind) -> usize {
        match self.open {
            Some((open, room)) if open == kind => room,
            _ => {
                self.end();
                let letter = match kind {
                    Kind::Text => 'o',
                    Kind::Bytes => 'B',
                };
                start_entry(self.out, self.time, letter);
                self.open = Some((kind, MAX_ENTRY_BYTES));
                MAX_ENTRY_BYTES
            }
        }
    }

    /// Ends the open entry, if there is one.
    fn end(&mut self) {
        if self.open.take().is_some() {
            end_entry(self.out);
        }
    }
}

/// Appends an entry of kind `letter` at `time` up to where its string
/// starts.
fn start_entry(out: &mut Vec<u8>, time: u64, letter: char) {
    let (seconds, micros) = (time / 1_000_000, time % 1_000_000);
    let _ = write!(out, "[{seconds}.{micros:06}, \"{letter}\", \"");
}

fn end_entry(out: &mut Vec<u8>) {
    out.extend_from_slice(b"\"]\n");
}

/// What the first line of a recording says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Header {
    /// The size the terminal starts with: at least one cell each way and
    /// at most `MAX_SIZE`.
    pub size: Size,
    /// What turns the times of the entries into times since the start, as
    /// it is before the first entry.
    pub times: Times,
}

/// Reads the first line of a recording, or returns `None` if `line` is not
/// the header of an asciicast of a version that is read.
pub(super) fn read_header(line: &[u8]) -> Option<Header> {
    // Each as the header has it, if it is there and a number.
    let mut version = None;
    let (mut width, mut height) = (None, None);
    let (mut cols, mut rows) = (None, None);
    let mut idle_limit = None;

    let mut scanner = Scanner::new(line);
    scanner.object(|scanner, name| match name {
        b"version" => number_or_other(scanner, &mut version),
        b"width" => number_or_other(scanner, &mut width),
        b"height" => number_or_other(scanner, &mut height),
        b"idle_time_limit" => number_or_other(scanner, &mut idle_limit),
        b"term" => {
            // Read from a copy and then passed whole, whatever it is: it
            // need not be an object.
            let _ = scanner.clone().object(|term, name| match name {
                b"cols" => number_or_other(term, &mut cols),
                b"rows" => number_or_other(term, &mut rows),
                _ => term.skip_value(),
            });
            scanner.skip_value()
        }
        _ => scanner.skip_value(),
    })?;
    if !scanner.at_end() {
        return None;
    }

    let relative = if version == Some(2.0) {
        false
    } else if version == Some(3.0) {
        true
    } else {
        return None;
    };
    let (cols, rows) = if relative {
        (cols, rows)
    } else {
        (width, height)
    };
    Some(Header {
        size: Size::new(
            cells(cols, DEFAULT_SIZE.cols, MAX_SIZE.cols),
            cells(rows, DEFAULT_SIZE.rows, MAX_SIZE.rows),
        ),
        times: Times {
            relative,
            // A limit of nothing would take all time out of the recording.
            idle_limit: idle_limit.map(micros).filter(|&limit| limit > 0),
            written: 0,
            now: 0,
        },
    })
}

/// Takes the value that comes next and, if it is a number, puts it in
/// `number`.
fn number_or_other(scanner: &mut Scanner, number: &mut Option<f64>) -> Option<()> {
    match scanner.number() {
        Some(value) => {
            *number = Some(value);
            Some(())
        }
        None => scanner.skip_value(),
    }
}

/// A number of columns or rows as a header gives it, or `default` if it
/// gives none or gives nothing.
fn cells(given: Option<f64>, default: u16, most: u16) -> u16 {
    match given {
        // The conversion stops at the largest `u16`.
        Some(given) if given >= 1.0 => (given as u16).min(most),
        _ => default,
    }
}

/// What a line after the header holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Entry {
    /// Output. The bytes are in the buffer that was given to `read_entry`.
    Output,
    /// A resize, to at least one cell each way and at most `MAX_SIZE`.
    Resize(Size),
    /// Something that is not replayed: input, a marker, the exit status, or
    /// a kind of entry that this version does not know.
    Other,
}

/// Reads `line` as an entry: what it holds, and its time in microseconds as
/// it is written, which [`Times`] turns into a time since the start.
/// Returns `None` if the line is not an entry.
///
/// `data` is cleared and used for the output the entry holds, if it does.
pub(super) fn read_entry(line: &[u8], data: &mut Vec<u8>) -> Option<(u64, Entry)> {
    let mut scanner = Scanner::new(line);
    if !scanner.take(b'[') {
        return None;
    }
    let time = micros(scanner.number()?);
    if !scanner.take(b',') {
        return None;
    }
    data.clear();
    scanner.string(data)?;
    // The kinds that are known are one letter each.
    let kind = match data.as_slice() {
        &[letter] => letter,
        _ => 0,
    };
    data.clear();
    if !scanner.take(b',') {
        return None;
    }
    let entry = match kind {
        b'o' => {
            scanner.string(data)?;
            Entry::Output
        }
        b'B' => {
            scanner.string(data)?;
            json::unhex(data)?;
            Entry::Output
        }
        b'r' => {
            scanner.string(data)?;
            let size = read_size(data)?;
            data.clear();
            Entry::Resize(size)
        }
        // What comes with a kind that is not known need not be a string.
        _ => {
            scanner.skip_value()?;
            Entry::Other
        }
    };
    (scanner.take(b']') && scanner.at_end()).then_some((time, entry))
}

/// True for a line that holds nothing: an empty one or a comment.
pub(super) fn is_blank(line: &[u8]) -> bool {
    let text = line.trim_ascii_start();
    text.is_empty() || text.starts_with(b"#")
}

/// The size that `text` gives as columns, an `x` and rows.
fn read_size(text: &[u8]) -> Option<Size> {
    let x = text.iter().position(|&byte| byte == b'x')?;
    let cols = read_count(&text[..x])?;
    let rows = read_count(&text[x + 1..])?;
    Some(Size::new(
        cols.clamp(1, MAX_SIZE.cols),
        rows.clamp(1, MAX_SIZE.rows),
    ))
}

/// The number that `digits` write, or the largest there is if it is larger.
fn read_count(digits: &[u8]) -> Option<u16> {
    if digits.is_empty() {
        return None;
    }
    let mut count = 0_u16;
    for &digit in digits {
        let digit = char::from(digit).to_digit(10)? as u16;
        count = count.saturating_mul(10).saturating_add(digit);
    }
    Some(count)
}

/// A time written in seconds, in microseconds. One before the start is the
/// start, and one too far off to count is as far off as can be counted.
fn micros(seconds: f64) -> u64 {
    // The conversion stops at both ends, and makes zero of what is not a
    // number.
    (seconds * 1e6).round() as u64
}

/// Turns the times written in the entries of a recording into times since
/// its start, in microseconds, that never go backwards.
///
/// Give it the time of every entry in the order of the file, also of those
/// that are not replayed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Times {
    /// Whether an entry's time counts from the entry before it (version 3)
    /// or from the start (version 2).
    relative: bool,
    /// The longest that the recording wants nothing to happen. A longer
    /// wait between two entries is cut down to this.
    idle_limit: Option<u64>,
    /// The latest time written so far, when times count from the start.
    written: u64,
    /// The time since the start of the last entry.
    now: u64,
}

impl Times {
    /// The time since the start of the next entry, which is written as
    /// `written`.
    pub fn next(&mut self, written: u64) -> u64 {
        let mut wait = if self.relative {
            written
        } else {
            // A time before the one before it is taken to be the same.
            let wait = written.saturating_sub(self.written);
            self.written = self.written.max(written);
            wait
        };
        if let Some(limit) = self.idle_limit {
            wait = wait.min(limit);
        }
        self.now = self.now.saturating_add(wait);
        self.now
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::super::tests::{Lcg, Step, hostile_output, in_pieces, joined, session};
    use super::*;

    /// The lines of a recording of `fed`, each piece of it a tenth of a
    /// second after the one before, without the header.
    pub fn entries_of(fed: &[Step]) -> Vec<u8> {
        let mut encoder = Encoder::default();
        let mut out = Vec::new();
        for (index, item) in fed.iter().enumerate() {
            let time = index as u64 * 100_000;
            match item {
                Step::Output(bytes) => encoder.output(time, bytes, &mut out),
                Step::Resize(size) => encoder.resize(time, *size, &mut out),
            }
        }
        encoder.end(&mut out);
        out
    }

    /// What the entries in `lines` hold, each with its time, read as a
    /// recording with `header` is.
    fn read_with(header: &str, lines: &[u8]) -> Vec<(u64, Step)> {
        let mut times = read_header(header.as_bytes()).unwrap().times;
        let mut data = Vec::new();
        let mut read = Vec::new();
        for line in lines.split(|&byte| byte == b'\n') {
            if is_blank(line) {
                continue;
            }
            let (written, entry) = read_entry(line, &mut data)
                .unwrap_or_else(|| panic!("not an entry: {}", String::from_utf8_lossy(line)));
            let time = times.next(written);
            match entry {
                Entry::Output => read.push((time, Step::Output(data.clone()))),
                Entry::Resize(size) => read.push((time, Step::Resize(size))),
                Entry::Other => {}
            }
        }
        read
    }

    const V2: &str = r#"{"version": 2, "width": 80, "height": 24}"#;
    const V3: &str = r#"{"version": 3, "term": {"cols": 80, "rows": 24}}"#;

    fn read(lines: &[u8]) -> Vec<(u64, Step)> {
        read_with(V2, lines)
    }

    /// What reading `lines` feeds a terminal, without the times.
    fn fed_by(lines: &[u8]) -> Vec<Step> {
        read(lines).into_iter().map(|(_, fed)| fed).collect()
    }

    fn output(bytes: &[u8]) -> Step {
        Step::Output(bytes.to_vec())
    }

    fn text(lines: &[u8]) -> &str {
        str::from_utf8(lines).unwrap()
    }

    #[test]
    fn a_recording_reads_as_this() {
        let mut out = Vec::new();
        write_header(&mut out, Size::new(80, 24), Some(1_760_000_000));
        let mut encoder = Encoder::default();
        encoder.output(250_000, b"C:\\> dir\r\n\x1b[1mnotes.txt\x1b[m", &mut out);
        encoder.resize(3_100_000, Size::new(100, 30), &mut out);
        encoder.output(3_400_000, b"\xff", &mut out);
        encoder.output(75_000_001, "h\u{e9}llo \"世界\"".as_bytes(), &mut out);
        encoder.end(&mut out);
        assert_eq!(
            text(&out),
            concat!(
                "{\"version\": 2, \"width\": 80, \"height\": 24, \"timestamp\": 1760000000}\n",
                "[0.250000, \"o\", \"C:\\\\> dir\\r\\n\\u001b[1mnotes.txt\\u001b[m\"]\n",
                "[3.100000, \"r\", \"100x30\"]\n",
                "[3.400000, \"B\", \"ff\"]\n",
                "[75.000001, \"o\", \"h\u{e9}llo \\\"世界\\\"\"]\n",
            )
        );
    }

    #[test]
    fn a_header_comes_back_as_it_was_written() {
        for (size, timestamp) in [
            (Size::new(80, 24), Some(1_760_000_000)),
            (Size::new(1, 1), None),
            (Size::new(317, 93), Some(0)),
            (MAX_SIZE, Some(u64::MAX)),
        ] {
            let mut out = Vec::new();
            write_header(&mut out, size, timestamp);
            assert_eq!(out.last(), Some(&b'\n'));
            let header = read_header(&out).unwrap();
            assert_eq!(header.size, size);
        }
        // A terminal is never without cells, so no recording is of one.
        let mut out = Vec::new();
        write_header(&mut out, Size::new(0, 0), None);
        assert_eq!(read_header(&out).unwrap().size, Size::new(1, 1));
    }

    #[test]
    fn the_headers_that_asciinema_writes_are_read() {
        // Of version 2, as its documentation has it.
        let header = read_header(
            br##"{"version": 2, "width": 120, "height": 35, "timestamp": 1504467315, "title": "Demo", "env": {"TERM": "xterm-256color", "SHELL": "/bin/zsh"}, "theme": {"fg": "#d0d0d0", "bg": "#212121", "palette": "#151515:#ac4142"}}"##,
        )
        .unwrap();
        assert_eq!(header.size, Size::new(120, 35));
        assert_eq!(
            (header.times.relative, header.times.idle_limit),
            (false, None)
        );

        // Of version 3, where the size has moved and times count from the
        // entry before.
        let header = read_header(
            br##"{"version": 3, "term": {"cols": 100, "rows": 50, "type": "xterm-256color", "version": "VTE(7802)", "theme": {"fg": "#d0d0d0"}}, "timestamp": 1504467315, "idle_time_limit": 2.5, "command": "/bin/bash", "title": "Demo", "env": {"SHELL": "/bin/bash"}, "tags": ["a", "b"]}"##,
        )
        .unwrap();
        assert_eq!(header.size, Size::new(100, 50));
        assert_eq!(
            (header.times.relative, header.times.idle_limit),
            (true, Some(2_500_000))
        );

        // In any order, and with what is not known passed over.
        let header = read_header(
            br#" { "future": [1, {"a": null}], "height": 10, "width": 20, "version": 2 } "#,
        )
        .unwrap();
        assert_eq!(header.size, Size::new(20, 10));
    }

    #[test]
    fn a_header_with_an_odd_size_gets_one_that_a_terminal_can_have() {
        let size = |header: &str| read_header(header.as_bytes()).unwrap().size;
        // None at all, none that is a number, and none worth the name.
        assert_eq!(size(r#"{"version": 2}"#), DEFAULT_SIZE);
        assert_eq!(size(r#"{"version": 3}"#), DEFAULT_SIZE);
        assert_eq!(size(r#"{"version": 3, "term": 7}"#), DEFAULT_SIZE);
        assert_eq!(
            size(r#"{"version": 3, "term": {"cols": "9", "rows": []}}"#),
            DEFAULT_SIZE
        );
        assert_eq!(
            size(r#"{"version": 2, "width": "80", "height": null}"#),
            DEFAULT_SIZE
        );
        assert_eq!(
            size(r#"{"version": 2, "width": 0, "height": -5}"#),
            DEFAULT_SIZE
        );
        assert_eq!(
            size(r#"{"version": 2, "width": 0.4, "height": 3.9}"#),
            Size::new(DEFAULT_SIZE.cols, 3)
        );
        // More than any terminal has.
        assert_eq!(
            size(r#"{"version": 2, "width": 65535, "height": 65535}"#),
            MAX_SIZE
        );
        assert_eq!(
            size(r#"{"version": 2, "width": 1e300, "height": 1e999}"#),
            MAX_SIZE
        );
        // The size of the other version does not count.
        assert_eq!(
            size(r#"{"version": 2, "width": 9, "height": 9, "term": {"cols": 5, "rows": 5}}"#),
            Size::new(9, 9)
        );
        assert_eq!(
            size(r#"{"version": 3, "width": 9, "height": 9, "term": {"cols": 5, "rows": 5}}"#),
            Size::new(5, 5)
        );
    }

    #[test]
    fn what_is_not_a_header_is_refused() {
        for line in [
            "",
            "   ",
            "[0.5, \"o\", \"x\"]",
            "{}",
            "{\"width\": 80, \"height\": 24}",
            "{\"version\": 1, \"width\": 80, \"height\": 24}",
            "{\"version\": 4, \"term\": {\"cols\": 80, \"rows\": 24}}",
            "{\"version\": \"2\", \"width\": 80, \"height\": 24}",
            "{\"version\": 2.5}",
            "{\"version\": 2, \"width\": 80",
            "{\"version\": 2} {\"version\": 2}",
            "{\"version\": 2}]",
            "PK\x03\x04",
            "\u{feff}{\"version\": 2}",
        ] {
            assert_eq!(read_header(line.as_bytes()), None, "{line}");
        }
    }

    #[test]
    fn output_that_is_text_is_written_as_text_and_comes_back() {
        let said =
            "plain, h\u{e9}llo, 世界, 😀, \"quotes\", back\\slash, \x1b[1m, \r\n\t\x00\x7f\u{85}";
        let lines = entries_of(&[output(said.as_bytes())]);
        assert!(
            text(&lines).starts_with("[0.000000, \"o\", \""),
            "{}",
            text(&lines)
        );
        assert_eq!(lines.iter().filter(|&&byte| byte == b'\n').count(), 1);
        assert_eq!(fed_by(&lines), [output(said.as_bytes())]);
    }

    #[test]
    fn bytes_that_are_not_text_are_written_as_they_are_between_the_text() {
        let lines = entries_of(&[output(b"caf\xe9 au lait\x80\xff!")]);
        assert_eq!(
            text(&lines),
            concat!(
                "[0.000000, \"o\", \"caf\"]\n",
                "[0.000000, \"B\", \"e9\"]\n",
                "[0.000000, \"o\", \" au lait\"]\n",
                "[0.000000, \"B\", \"80ff\"]\n",
                "[0.000000, \"o\", \"!\"]\n",
            )
        );
        assert_eq!(
            joined(&fed_by(&lines)),
            [output(b"caf\xe9 au lait\x80\xff!")]
        );
    }

    #[test]
    fn what_asciinema_plays_of_a_recording_is_text() {
        let mut rng = Lcg(5);
        let stream = hostile_output(&mut rng, 400);
        let lines = entries_of(&in_pieces(&stream, || 1 + rng.below(50) as usize));
        // The whole file is, so a JSON parser reads every line of it.
        let lines = str::from_utf8(&lines).unwrap();
        assert!(!lines.contains(|c: char| c.is_control() && c != '\n'));
        let mut kinds = [0; 2];
        for line in lines.lines() {
            let kind = ["\"o\", \"", "\"B\", \""].iter().position(|kind| {
                let after_time = line.split_once(", ").map(|(_, rest)| rest);
                after_time.is_some_and(|rest| rest.starts_with(kind))
            });
            kinds[kind.unwrap_or_else(|| panic!("{line}"))] += 1;
            assert!(line.starts_with('[') && line.ends_with("\"]"), "{line}");
        }
        // The stream had plenty of both in it.
        assert!(kinds[0] > 100 && kinds[1] > 100, "{kinds:?}");
    }

    #[test]
    fn a_character_cut_in_two_is_written_whole() {
        // An `é`, a `世` and a `😀`, cut at every byte.
        let lines = entries_of(&[
            output(b"a\xc3"),
            output(b"\xa9\xe4"),
            output(b"\xb8"),
            output(b"\x96\xf0"),
            output(b"\x9f"),
            output(b"\x98"),
            output(b"\x80z"),
        ]);
        assert_eq!(
            text(&lines),
            concat!(
                "[0.000000, \"o\", \"a\"]\n",
                "[0.100000, \"o\", \"\u{e9}\"]\n",
                "[0.300000, \"o\", \"世\"]\n",
                "[0.600000, \"o\", \"😀z\"]\n",
            )
        );
    }

    #[test]
    fn a_character_that_is_never_finished_is_written_as_the_bytes_it_was() {
        // Followed by something that does not continue it.
        let lines = entries_of(&[output(b"a\xe4\xb8"), output(b"b")]);
        assert_eq!(
            text(&lines),
            concat!(
                "[0.000000, \"o\", \"a\"]\n",
                "[0.100000, \"B\", \"e4b8\"]\n",
                "[0.100000, \"o\", \"b\"]\n",
            )
        );
        // Followed by nothing at all.
        let lines = entries_of(&[output(b"a\xf0\x9f\x98")]);
        assert_eq!(
            text(&lines),
            concat!(
                "[0.000000, \"o\", \"a\"]\n",
                "[0.000000, \"B\", \"f09f98\"]\n",
            )
        );
    }

    #[test]
    fn a_resize_is_written_after_every_byte_that_came_before_it() {
        let fed = [
            output(b"wide\xe4\xb8"),
            Step::Resize(Size::new(132, 43)),
            output(b"\x96 narrow"),
            Step::Resize(Size::new(0, 0)),
        ];
        let lines = entries_of(&fed);
        assert_eq!(
            text(&lines),
            concat!(
                "[0.000000, \"o\", \"wide\"]\n",
                "[0.100000, \"B\", \"e4b8\"]\n",
                "[0.100000, \"r\", \"132x43\"]\n",
                "[0.200000, \"B\", \"96\"]\n",
                "[0.200000, \"o\", \" narrow\"]\n",
                "[0.300000, \"r\", \"1x1\"]\n",
            )
        );
        let mut expected = fed.to_vec();
        expected[3] = Step::Resize(Size::new(1, 1));
        assert_eq!(joined(&fed_by(&lines)), joined(&expected));
    }

    #[test]
    fn output_of_any_length_is_written_in_lines_that_are_read() {
        // Every byte of it at its longest when written, and characters of
        // every length across the places where it is divided.
        let controls = vec![0x1b; 3 * MAX_ENTRY_BYTES + 5];
        let mixed = "a\u{e9}世😀".repeat(MAX_ENTRY_BYTES / 4);
        let wrong = vec![0xff; 2 * MAX_ENTRY_BYTES + 1];
        for stream in [&controls[..], mixed.as_bytes(), &wrong[..]] {
            let lines = entries_of(&[output(stream)]);
            let mut count = 0;
            for line in lines.split_inclusive(|&byte| byte == b'\n') {
                assert!(line.len() <= MAX_LINE_BYTES, "{}", line.len());
                count += 1;
            }
            assert!(count >= stream.len() / MAX_ENTRY_BYTES, "{count}");
            assert_eq!(joined(&fed_by(&lines)), [output(stream)]);
        }
    }

    #[test]
    fn empty_output_writes_nothing() {
        assert_eq!(entries_of(&[output(b""), output(b"")]), b"");
    }

    #[test]
    fn times_are_written_to_the_microsecond_and_read_back_the_same() {
        let times = [
            0,
            1,
            999_999,
            1_000_000,
            1_000_001,
            59_999_999,
            3_600_000_000,
            // Ten years.
            315_360_000_123_457,
        ];
        let mut encoder = Encoder::default();
        let mut out = Vec::new();
        for time in times {
            encoder.output(time, b"x", &mut out);
        }
        assert!(text(&out).starts_with("[0.000000, \"o\", \"x\"]\n[0.000001, "));
        let read: Vec<u64> = read(&out).into_iter().map(|(time, _)| time).collect();
        assert_eq!(read, times);
    }

    #[test]
    fn no_entry_is_written_with_an_earlier_time_than_the_one_before() {
        let mut encoder = Encoder::default();
        let mut out = Vec::new();
        encoder.output(5_000_000, b"a", &mut out);
        encoder.output(2_000_000, b"b", &mut out);
        encoder.resize(1_000_000, Size::new(9, 9), &mut out);
        encoder.output(5_000_001, b"c", &mut out);
        let read: Vec<u64> = read(&out).into_iter().map(|(time, _)| time).collect();
        assert_eq!(read, [5_000_000, 5_000_000, 5_000_000, 5_000_001]);
    }

    #[test]
    fn the_shortest_entry_is_as_long_as_it_is_said_to_be() {
        let mut out = Vec::new();
        start_entry(&mut out, 0, 'o');
        end_entry(&mut out);
        assert_eq!(out.len() as u64, MIN_ENTRY_BYTES);
        let lines = entries_of(&[output(b"x")]);
        assert_eq!(lines.len() as u64, MIN_ENTRY_BYTES + 1);
    }

    #[test]
    fn the_entries_that_asciinema_writes_are_read() {
        // Version 2, with the white space of each of its writers.
        let lines = concat!(
            "[0.248848, \"o\", \"\\u001b[1;31mHello \\u001b[32mWorld!\\u001b[0m\\n\"]\n",
            "[1.001376,\"o\",\"That was ok\\rThis is better.\"]\r\n",
            "[1.5, \"i\", \"\\r\"]\n",
            "[1.6, \"m\", \"chapter\"]\n",
            "[2,\"r\",\"100x50\"]\n",
            "\n",
            "[2.143733, \"o\", \"Now... \\ud83d\\ude00 and \u{1f600}\"]\n",
        );
        assert_eq!(
            read(lines.as_bytes()),
            [
                (248_848, output(b"\x1b[1;31mHello \x1b[32mWorld!\x1b[0m\n")),
                (1_001_376, output(b"That was ok\rThis is better.")),
                (2_000_000, Step::Resize(Size::new(100, 50))),
                (2_143_733, output("Now... 😀 and 😀".as_bytes())),
            ]
        );
    }

    #[test]
    fn in_version_3_the_time_of_an_entry_counts_from_the_one_before() {
        let lines = concat!(
            "# a comment\n",
            "[0.25, \"o\", \"a\"]\n",
            "[1.0, \"o\", \"b\"]\n",
            "  # another, and then input, whose time counts as well\n",
            "[0.5, \"i\", \"typed\"]\n",
            "[0.125, \"r\", \"90x20\"]\n",
            "[0, \"o\", \"c\"]\n",
            "[3.5, \"x\", \"0\"]\n",
        );
        assert_eq!(
            read_with(V3, lines.as_bytes()),
            [
                (250_000, output(b"a")),
                (1_250_000, output(b"b")),
                (1_875_000, Step::Resize(Size::new(90, 20))),
                (1_875_000, output(b"c")),
            ]
        );
    }

    #[test]
    fn times_that_go_backwards_or_make_no_sense_do_not_go_backwards_when_read() {
        let lines = concat!(
            "[5.0, \"o\", \"a\"]\n",
            "[2.0, \"o\", \"b\"]\n",
            "[-7, \"o\", \"c\"]\n",
            "[5.5, \"o\", \"d\"]\n",
            "[1e999, \"o\", \"e\"]\n",
            "[6.0, \"o\", \"f\"]\n",
        );
        let times = |header| -> Vec<u64> {
            let read = read_with(header, lines.as_bytes());
            read.into_iter().map(|(time, _)| time).collect()
        };
        assert_eq!(
            times(V2),
            [
                5_000_000,
                5_000_000,
                5_000_000,
                5_500_000,
                u64::MAX,
                u64::MAX
            ]
        );
        assert_eq!(
            times(V3),
            [
                5_000_000,
                7_000_000,
                7_000_000,
                12_500_000,
                u64::MAX,
                u64::MAX
            ]
        );
    }

    #[test]
    fn a_wait_longer_than_the_recording_allows_is_cut_down_to_that() {
        let lines = concat!(
            "[1.0, \"o\", \"a\"]\n",
            "[1.5, \"o\", \"b\"]\n",
            "[60.0, \"o\", \"c\"]\n",
            "[61.0, \"m\", \"\"]\n",
            "[64.0, \"o\", \"d\"]\n",
        );
        let times = |header: &str| -> Vec<u64> {
            let read = read_with(header, lines.as_bytes());
            read.into_iter().map(|(time, _)| time).collect()
        };
        let limited = r#"{"version": 2, "width": 80, "height": 24, "idle_time_limit": 2.0}"#;
        assert_eq!(times(limited), [1_000_000, 1_500_000, 3_500_000, 6_500_000]);
        // A limit that is none, or one that would leave no time at all.
        for limit in ["null", "0", "-1", "\"2\""] {
            let header = format!(r#"{{"version": 2, "idle_time_limit": {limit}}}"#);
            assert_eq!(
                times(&header),
                [1_000_000, 1_500_000, 60_000_000, 64_000_000],
                "{limit}"
            );
        }
        // Version 3: each wait by itself.
        let limited = r#"{"version": 3, "idle_time_limit": 2.0}"#;
        assert_eq!(times(limited), [1_000_000, 2_500_000, 4_500_000, 8_500_000]);
    }

    #[test]
    fn entries_of_other_kinds_are_passed_over_whatever_they_hold() {
        let mut data = b"left over".to_vec();
        for line in [
            "[1.0, \"i\", \"rm -rf /\\r\"]",
            "[1.0, \"m\", \"\"]",
            "[1.0, \"x\", \"0\"]",
            "[1.0, \"x\", 0]",
            "[1.0, \"future\", {\"a\": [1, 2]}]",
            "[1.0, \"\", null]",
            "[1.0, \"oo\", \"not output\"]",
            "[1.0, \"O\", \"not output\"]",
            "[1.0, \"b\", \"ff\"]",
            " [ 1.0 , \"m\" , \"spaced\" ] ",
        ] {
            assert_eq!(
                read_entry(line.as_bytes(), &mut data),
                Some((1_000_000, Entry::Other)),
                "{line}"
            );
            assert_eq!(data, b"", "{line}");
        }
    }

    #[test]
    fn a_resize_to_an_odd_size_is_one_to_a_size_a_terminal_can_have() {
        let size = |text: &str| {
            let line = format!("[0, \"r\", \"{text}\"]");
            match read_entry(line.as_bytes(), &mut Vec::new()) {
                Some((_, Entry::Resize(size))) => Some(size),
                Some(other) => panic!("{other:?}"),
                None => None,
            }
        };
        assert_eq!(size("100x50"), Some(Size::new(100, 50)));
        assert_eq!(size("0x0"), Some(Size::new(1, 1)));
        assert_eq!(size("65535x65535"), Some(MAX_SIZE));
        assert_eq!(
            size("99999999999999999999x3"),
            Some(Size::new(MAX_SIZE.cols, 3))
        );
        for text in [
            "", "x", "80", "80x", "x24", "80x24x1", "-1x5", "8 0x24", "80X24", "1e2x5",
        ] {
            assert_eq!(size(text), None, "{text}");
        }
    }

    #[test]
    fn what_is_not_an_entry_is_refused() {
        for line in [
            "",
            "[]",
            "[1.0]",
            "[1.0, \"o\"]",
            "[1.0, \"o\", ]",
            "[1.0, \"o\", \"x\"",
            "[1.0, \"o\", \"x\"] trailing",
            "[1.0, \"o\", \"x\", \"more\"]",
            "[1.0, \"o\", 5]",
            "[1.0, \"o\", null]",
            "[1.0, \"o\", \"bad \\escape\"]",
            "[\"1.0\", \"o\", \"x\"]",
            "[, \"o\", \"x\"]",
            "[1.0, o, \"x\"]",
            "[1.0 \"o\" \"x\"]",
            "[1.0, \"B\", \"f\"]",
            "[1.0, \"B\", \"zz\"]",
            "[1.0, \"B\", 255]",
            "[1.0, \"r\", \"wide\"]",
            "[1.0, \"r\", 80]",
            "{\"version\": 2}",
            "1.0, \"o\", \"x\"",
            "[1.0, \"o\", \"cut off in the mid",
            "\0\0\0\0\0\0\0\0",
        ] {
            assert_eq!(read_entry(line.as_bytes(), &mut Vec::new()), None, "{line}");
        }
    }

    #[test]
    fn no_line_makes_reading_panic() {
        let whole = entries_of(&[
            output(session().as_slice()),
            Step::Resize(Size::new(90, 30)),
            output(b"\xff\xfe"),
        ]);
        let mut rng = Lcg(3);
        let mut data = Vec::new();
        for _ in 0..20_000 {
            // A piece of a real recording with a few bytes of it changed.
            let start = rng.below(whole.len() as u32) as usize;
            let length = (rng.below(120) as usize).min(whole.len() - start);
            let mut line = whole[start..start + length].to_vec();
            for _ in 0..rng.below(4) {
                if !line.is_empty() {
                    let at = rng.below(line.len() as u32) as usize;
                    line[at] = rng.below(256) as u8;
                }
            }
            let _ = read_entry(&line, &mut data);
            let _ = read_header(&line);
            let _ = is_blank(&line);
        }
    }

    #[test]
    fn the_session_comes_back_byte_for_byte_wherever_it_is_cut() {
        let stream = session();
        for cut in 0..=stream.len() {
            let fed = [output(&stream[..cut]), output(&stream[cut..])];
            let lines = entries_of(&fed);
            assert_eq!(joined(&fed_by(&lines)), [output(&stream)], "cut at {cut}");
        }
    }
}
