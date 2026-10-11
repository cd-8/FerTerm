//! Reads a recording from a file.
//!
//! The file is not trusted: anyone may have written it, and a recording
//! that was being made when the program or the machine went down ends
//! wherever it happened to. So nothing in a file is a reason to refuse it
//! once its first line says that it is a recording. What can be read of it
//! is played, what cannot is left out, and [`Recording::problem`] says once
//! what was wrong.
//!
//! The file is read as it is played and never held whole: a recording takes
//! the same memory whether it is a kilobyte long or a gigabyte. The price is
//! that it is read through once when it is opened, to find how long it
//! lasts, and that going back means reading from the start again.

use std::fs::File;
use std::io::{self, BufRead, BufReader, Read, Seek, SeekFrom};
use std::mem;
use std::path::Path;
use std::time::Duration;

use ferterm_core::Size;

use super::cast::{self, Header, MAX_LINE_BYTES, Times};

/// How much of a file is played: four times what a recording made here
/// can be, for those that other programs made. Opening reads this much at
/// most, however large the file is, which takes under half a second, and
/// playing it from start to end takes about two.
const MAX_FILE_BYTES: u64 = 256 * 1024 * 1024;

/// How much of the file is in memory at a time, besides the line and the
/// entry being read.
const BUFFER_BYTES: usize = 64 * 1024;

/// One thing a terminal was fed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fed<'a> {
    /// Output: bytes for `Terminal::advance`.
    Output(&'a [u8]),
    /// A new size, for `Terminal::resize`: at least one cell each way.
    Resize(Size),
}

/// An entry of a recording: what the terminal was fed, and how long after
/// the recording started.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Entry<'a> {
    pub time: Duration,
    pub fed: Fed<'a>,
}

/// A recording that is being read: what a terminal was fed, entry by entry
/// in the order it happened.
///
/// A terminal of [`Recording::size`] that is fed every entry up to some
/// time shows what the recorded terminal showed at that time. Keystrokes
/// are never among the entries, also when the file holds some.
///
/// The times of the entries never go backwards, whatever the file says, and
/// where the recording sets a limit on how long nothing happens
/// (asciinema's `idle_time_limit`), longer waits are already cut down to it.
///
/// Reading goes forward only. [`Recording::rewind`] starts over, which is
/// the way to an earlier time. However often it is read, a recording gives
/// the same entries: what is added to the file after it was opened is not
/// played.
pub struct Recording<R = File> {
    lines: Lines<R>,
    header: Header,
    /// Where in the file the entries start.
    start: u64,
    /// What turns the times in the file into times since the start, as it
    /// is after the entries read so far.
    times: Times,
    /// The output of the entry in `next`, if it is one of output.
    data: Vec<u8>,
    next: Next,
    /// The time of the last entry, in microseconds.
    length: u64,
    damage: Damage,
    problem: Option<String>,
}

/// The entry that comes next.
enum Next {
    /// Not read from the file yet.
    Unread,
    /// An entry of output or a resize, and its time in microseconds.
    Entry(u64, cast::Entry),
    /// There is none.
    End,
}

/// What reading the entries has found wrong with the file.
#[derive(Default)]
struct Damage {
    /// How many lines are neither entries nor blank.
    unreadable: u64,
    /// The file ends in the middle of an entry.
    cut_off: bool,
}

impl Recording {
    /// Opens the recording in the file at `path`.
    ///
    /// The whole file is read once, which takes time in step with its
    /// size, and is then left open.
    ///
    /// # Errors
    ///
    /// Fails if the file cannot be read or does not start as a recording
    /// does: with the header of an asciicast of version 2 or 3. The error
    /// is a sentence for the user that names the file. A file that starts
    /// right is played as far as it can be, whatever else is wrong with it:
    /// see [`Recording::problem`].
    pub fn open(path: &Path) -> Result<Recording, String> {
        let unplayable = |reason: String| format!("cannot play {}: {reason}", path.display());
        let file = File::open(path).map_err(|error| unplayable(error.to_string()))?;
        // Anything else may never come to an end, or to a start.
        if !file.metadata().is_ok_and(|kind| kind.is_file()) {
            return Err(unplayable("it is not a file".into()));
        }
        Recording::read(file, MAX_FILE_BYTES).map_err(unplayable)
    }
}

impl<R: Read + Seek> Recording<R> {
    /// The recording that `source` holds, or why it is not one. No more
    /// than the first `most` bytes of it are played.
    fn read(source: R, most: u64) -> Result<Self, String> {
        let mut lines = Lines::new(source, most);
        let header = match lines.read() {
            Line::Whole | Line::CutOff => cast::read_header(without_mark(&lines.line)),
            Line::TooLong | Line::End => None,
        };
        if let Some(failure) = lines.failure.take() {
            return Err(failure);
        }
        let Some(header) = header else {
            let reason = "its first line is not the header of an asciicast of version 2 or 3";
            return Err(reason.into());
        };
        let mut recording = Recording {
            start: lines.at,
            lines,
            header,
            times: header.times,
            data: Vec::new(),
            next: Next::Unread,
            length: 0,
            damage: Damage::default(),
            problem: None,
        };
        recording.measure(most);
        Ok(recording)
    }

    /// The size of the terminal when the recording starts. Never zero in
    /// either dimension.
    pub fn size(&self) -> Size {
        self.header.size
    }

    /// The time of the last entry: how long the recording lasts.
    pub fn length(&self) -> Duration {
        Duration::from_micros(self.length)
    }

    /// What is wrong with the file, if anything is: lines that could not
    /// be read and are left out, an end in the middle of an entry, more of
    /// it than is played. One sentence for the user, without the name of
    /// the file. What the recording gives is what is left without all
    /// that, and it is the same whether or not anyone asks.
    pub fn problem(&self) -> Option<&str> {
        self.problem.as_deref()
    }

    /// The time of the entry that [`Recording::next_entry`] gives next, or
    /// `None` after the last one.
    pub fn next_time(&mut self) -> Option<Duration> {
        if let Next::Unread = self.next {
            self.next = self.read_next();
        }
        match self.next {
            Next::Entry(time, _) => Some(Duration::from_micros(time)),
            _ => None,
        }
    }

    /// The next entry, or `None` after the last one.
    pub fn next_entry(&mut self) -> Option<Entry<'_>> {
        let time = self.next_time()?;
        let Next::Entry(_, entry) = mem::replace(&mut self.next, Next::Unread) else {
            return None;
        };
        let fed = match entry {
            cast::Entry::Resize(size) => Fed::Resize(size),
            _ => Fed::Output(&self.data),
        };
        Some(Entry { time, fed })
    }

    /// Goes back to before the first entry.
    pub fn rewind(&mut self) {
        self.lines.go_to(self.start);
        self.times = self.header.times;
        self.next = Next::Unread;
        self.damage = Damage::default();
    }

    /// Reads the recording through once. Finds how long it lasts and what
    /// is wrong with it, and settles how much of the file is played, which
    /// is no more than `most` bytes.
    fn measure(&mut self, most: u64) {
        while let Some(time) = self.next_time() {
            self.length = time.as_micros() as u64;
            self.next = Next::Unread;
        }
        let too_large = self.lines.stop_here();
        let mut problems = Vec::new();
        if let Some(failure) = self.lines.failure.take() {
            problems.push(format!("reading it stopped early ({failure})"));
        } else if too_large {
            let mebibytes = most / (1024 * 1024);
            problems.push(format!("only the first {mebibytes} MiB of it are played"));
        } else if self.damage.cut_off {
            // Said only of a file that was read to its end: where reading
            // stopped before that, the entry was cut off by the stop.
            problems.push("it ends in the middle of an entry".into());
        }
        match self.damage.unreadable {
            0 => {}
            1 => problems.push("a line that is not an entry is left out".into()),
            lines => problems.push(format!("{lines} lines that are not entries are left out")),
        }
        if !problems.is_empty() {
            self.problem = Some(problems.join("; "));
        }
        self.rewind();
    }

    /// Reads on in the file to the next entry that is replayed.
    fn read_next(&mut self) -> Next {
        loop {
            let cut_off = match self.lines.read() {
                Line::End => return Next::End,
                Line::TooLong => {
                    self.damage.unreadable += 1;
                    continue;
                }
                Line::Whole => false,
                Line::CutOff => true,
            };
            if cast::is_blank(&self.lines.line) {
                continue;
            }
            match cast::read_entry(&self.lines.line, &mut self.data) {
                Some((written, entry)) => {
                    // The time of an entry that is passed over counts too:
                    // the entries after it may go by it.
                    let time = self.times.next(written);
                    if entry != cast::Entry::Other {
                        return Next::Entry(time, entry);
                    }
                }
                // A line without its end can still be all of an entry. It
                // is one that is not that says the file was cut off.
                None if cut_off => self.damage.cut_off = true,
                None => self.damage.unreadable += 1,
            }
        }
    }
}

/// `line` without the mark that some programs put at the start of a file
/// to say that it is UTF-8.
fn without_mark(line: &[u8]) -> &[u8] {
    line.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(line)
}

/// How reading a line went.
enum Line {
    /// The line is in `Lines::line`, without its line break.
    Whole,
    /// What there is of the line is in `Lines::line`: reading ended before
    /// the line did.
    CutOff,
    /// The line is longer than `MAX_LINE_BYTES` and has been passed over.
    TooLong,
    /// There is nothing left to read.
    End,
}

/// The lines of a file, read one at a time, with a bound on the length of
/// each and on how far into the file reading goes.
struct Lines<R> {
    source: BufReader<R>,
    /// How many bytes of the file have been read.
    at: u64,
    /// Where reading ends, though the file may go on.
    end: u64,
    /// The line last read.
    line: Vec<u8>,
    /// Why reading ended before `end`, if the file could not be read.
    failure: Option<String>,
}

impl<R: Read + Seek> Lines<R> {
    /// The lines in the first `most` bytes of `source`.
    fn new(source: R, most: u64) -> Self {
        Self {
            source: BufReader::with_capacity(BUFFER_BYTES, source),
            at: 0,
            end: most,
            line: Vec::new(),
            failure: None,
        }
    }

    /// Reads the next line.
    fn read(&mut self) -> Line {
        self.line.clear();
        let mut too_long = false;
        loop {
            let left = usize::try_from(self.end - self.at).unwrap_or(usize::MAX);
            let buffer = if left == 0 {
                // The file is not asked for what is not going to be read.
                &[]
            } else {
                match self.source.fill_buf() {
                    Ok(buffer) => &buffer[..buffer.len().min(left)],
                    Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                    Err(error) => {
                        self.failure = Some(error.to_string());
                        self.end = self.at;
                        &[]
                    }
                }
            };
            if buffer.is_empty() {
                return match (too_long, self.line.is_empty()) {
                    (true, _) => Line::TooLong,
                    (false, true) => Line::End,
                    (false, false) => Line::CutOff,
                };
            }
            let line_break = buffer.iter().position(|&byte| byte == b'\n');
            let piece = &buffer[..line_break.unwrap_or(buffer.len())];
            if too_long || self.line.len() + piece.len() > MAX_LINE_BYTES {
                // Nothing of it is kept: what is passed over takes no
                // memory, however long it is.
                too_long = true;
                self.line.clear();
            } else {
                self.line.extend_from_slice(piece);
            }
            let taken = piece.len() + usize::from(line_break.is_some());
            self.source.consume(taken);
            self.at += taken as u64;
            if line_break.is_some() {
                if too_long {
                    return Line::TooLong;
                }
                // The line break of Windows, which JSON would take for
                // white space but a comment would not.
                if self.line.last() == Some(&b'\r') {
                    self.line.pop();
                }
                return Line::Whole;
            }
        }
    }

    /// Makes where reading has come to the place where it ends from now
    /// on, and says whether the file goes on after it.
    fn stop_here(&mut self) -> bool {
        let stopped_short = self.at >= self.end && self.failure.is_none();
        self.end = self.at;
        stopped_short && self.source.fill_buf().is_ok_and(|more| !more.is_empty())
    }

    /// Continues reading from `offset` bytes into the file.
    fn go_to(&mut self, offset: u64) {
        match self.source.seek(SeekFrom::Start(offset)) {
            Ok(_) => self.at = offset,
            // Nothing can be read from where reading is not.
            Err(_) => self.at = self.end,
        }
    }
}

#[cfg(test)]
pub(super) mod tests {
    use std::io::Cursor;

    use super::super::tests::{Lcg, Step, TempFile, file_of, rest_of, session};
    use super::*;

    /// A recording read from memory.
    pub type InMemory = Recording<Cursor<Vec<u8>>>;

    pub fn recording_of(file: &[u8]) -> InMemory {
        Recording::read(Cursor::new(file.to_vec()), MAX_FILE_BYTES).unwrap()
    }

    fn refusal_of(file: &[u8]) -> String {
        match Recording::read(Cursor::new(file.to_vec()), MAX_FILE_BYTES) {
            Ok(_) => panic!("played: {}", String::from_utf8_lossy(file)),
            Err(reason) => reason,
        }
    }

    fn output(bytes: &[u8]) -> Step {
        Step::Output(bytes.to_vec())
    }

    const HEADER: &str = "{\"version\": 2, \"width\": 80, \"height\": 24}\n";

    /// A recording with `lines` after its header.
    fn with_lines(lines: &str) -> InMemory {
        recording_of(format!("{HEADER}{lines}").as_bytes())
    }

    /// A small recording with an entry of every kind that is written, and
    /// what it feeds a terminal.
    fn small() -> (Vec<u8>, Vec<Step>) {
        let steps = vec![
            output("PS> echo \"h\u{e9}llo\"\r\n".as_bytes()),
            output(b"\x1b[1mh\xc3\xa9llo\x1b[m\r\n"),
            Step::Resize(Size::new(100, 30)),
            output(b"\xff"),
            output("世界 😀".as_bytes()),
            Step::Resize(Size::new(80, 24)),
            output(b"bye\\\r\n"),
        ];
        (file_of(Size::new(80, 24), &steps), steps)
    }

    #[test]
    fn a_recording_gives_what_the_terminal_was_fed_and_when() {
        let (file, steps) = small();
        let mut recording = recording_of(&file);
        assert_eq!(recording.size(), Size::new(80, 24));
        assert_eq!(recording.length(), Duration::from_millis(600));
        assert_eq!(recording.problem(), None);

        for (index, step) in steps.iter().enumerate() {
            let time = Duration::from_millis(100 * index as u64);
            // Asking when changes nothing, however often.
            assert_eq!(recording.next_time(), Some(time));
            assert_eq!(recording.next_time(), Some(time));
            let entry = recording.next_entry().unwrap();
            assert_eq!(entry.time, time);
            match (entry.fed, step) {
                (Fed::Output(bytes), Step::Output(expected)) => assert_eq!(bytes, expected),
                (Fed::Resize(size), Step::Resize(expected)) => assert_eq!(size, *expected),
                (fed, _) => panic!("{fed:?} for {step:?}"),
            }
        }
        // The end stays the end.
        for _ in 0..3 {
            assert_eq!(recording.next_time(), None);
            assert!(recording.next_entry().is_none());
        }
    }

    #[test]
    fn a_recording_gives_the_same_again_after_a_rewind() {
        let (file, steps) = small();
        let mut recording = recording_of(&file);
        assert_eq!(rest_of(&mut recording), steps);
        recording.rewind();
        assert_eq!(recording.next_time(), Some(Duration::ZERO));
        assert_eq!(rest_of(&mut recording), steps);

        // From the middle too, with an entry already looked at.
        recording.rewind();
        recording.next_entry();
        recording.next_entry();
        recording.next_time();
        recording.rewind();
        assert_eq!(rest_of(&mut recording), steps);
        assert_eq!(recording.length(), Duration::from_millis(600));
    }

    #[test]
    fn a_file_cut_off_at_any_byte_plays_what_came_before_the_cut() {
        let (file, _) = small();
        let lines: Vec<&[u8]> = file.split_inclusive(|&byte| byte == b'\n').collect();
        let whole_steps = rest_of(&mut recording_of(&file));
        let header = lines[0].len();
        let mut cut_off = 0;
        for cut in 0..=file.len() {
            let piece = &file[..cut];
            // Without all of its first line there is nothing to play.
            if cut < header - 1 {
                assert!(refusal_of(piece).contains("first line"), "cut at {cut}");
                continue;
            }
            let mut recording = recording_of(piece);

            // The entries whose lines are there, to the last byte before
            // the line break.
            let mut end = 0;
            let entries = lines[1..]
                .iter()
                .take_while(|line| {
                    end += line.len();
                    header + end - 1 <= cut
                })
                .count();
            assert_eq!(
                rest_of(&mut recording),
                whole_steps[..entries],
                "cut at {cut}"
            );
            let length = Duration::from_millis(100 * entries.saturating_sub(1) as u64);
            assert_eq!(recording.length(), length, "cut at {cut}");

            // It is said to be cut off when the cut is inside an entry.
            let complete: usize = lines[..=entries].iter().map(|line| line.len()).sum();
            let inside = cut > complete;
            let problem = recording.problem();
            assert_eq!(problem.is_some(), inside, "cut at {cut}: {problem:?}");
            if inside {
                assert_eq!(problem, Some("it ends in the middle of an entry"));
                cut_off += 1;
            }
        }
        assert!(cut_off > 100, "{cut_off}");
    }

    #[test]
    fn what_does_not_start_as_a_recording_is_refused() {
        let long_line = format!(
            "{{\"version\": 2, \"title\": \"{}\"}}\n",
            "x".repeat(MAX_LINE_BYTES)
        );
        for file in [
            &b""[..],
            b"\n",
            b"hello\n",
            b"[0.5, \"o\", \"an entry and no header\"]\n",
            b"\n{\"version\": 2, \"width\": 80, \"height\": 24}\n",
            b"{\"version\": 1, \"width\": 80, \"height\": 24, \"stdout\": [[0.1, \"x\"]]}",
            b"\x28\xb5\x2f\xfd\x04\x58\x45\x00\x00",
            b"\xff\xfe{\x00\"\x00v\x00",
            long_line.as_bytes(),
        ] {
            let reason = refusal_of(file);
            assert_eq!(
                reason,
                "its first line is not the header of an asciicast of version 2 or 3",
                "{}",
                String::from_utf8_lossy(&file[..file.len().min(60)])
            );
        }
    }

    #[test]
    fn a_header_alone_is_a_recording_of_nothing() {
        for file in [
            HEADER,
            HEADER.trim_end(),
            "{\"version\": 3}\n\n\n# nothing\n",
        ] {
            let mut recording = recording_of(file.as_bytes());
            assert_eq!(recording.next_time(), None);
            assert!(recording.next_entry().is_none());
            assert_eq!(recording.length(), Duration::ZERO);
            assert_eq!(recording.problem(), None);
        }
    }

    #[test]
    fn lines_that_are_not_entries_are_left_out_and_told_of_once() {
        let mut recording = with_lines(concat!(
            "[0.1, \"o\", \"a\"]\n",
            "garbage\n",
            "[0.2, \"o\", \"b\"]\n",
            "[0.3, \"o\", \"an entry that is not closed\"\n",
            "{\"version\": 2}\n",
            "\0\0\0\0\n",
            "[0.4, \"o\", \"c\"]\n",
        ));
        assert_eq!(
            rest_of(&mut recording),
            [output(b"a"), output(b"b"), output(b"c")]
        );
        assert_eq!(
            recording.problem(),
            Some("4 lines that are not entries are left out")
        );
        assert_eq!(recording.length(), Duration::from_millis(400));

        let recording = with_lines("[0.1, \"o\", \"a\"]\nnot this\n[0.2, \"o\", \"b\"]\n");
        assert_eq!(
            recording.problem(),
            Some("a line that is not an entry is left out")
        );

        // Both things at once.
        let recording = with_lines("oops\n[0.1, \"o\", \"a\"]\n[0.2, \"o\", \"b");
        assert_eq!(
            recording.problem(),
            Some("it ends in the middle of an entry; a line that is not an entry is left out")
        );
    }

    #[test]
    fn blank_lines_and_comments_are_no_damage() {
        let mut recording = with_lines(concat!(
            "\n",
            "[0.1, \"o\", \"a\"]\n",
            "   \n",
            "# a comment\n",
            "\r\n",
            "[0.2, \"o\", \"b\"]\n",
            "\n",
        ));
        assert_eq!(rest_of(&mut recording), [output(b"a"), output(b"b")]);
        assert_eq!(recording.problem(), None);
    }

    #[test]
    fn what_a_power_cut_leaves_at_the_end_of_a_file_is_passed_over() {
        // A file can come back longer than what was written to it, with
        // nothing in the part that never reached the disk.
        let (mut file, steps) = small();
        file.extend([0; 4096]);
        let mut recording = recording_of(&file);
        assert_eq!(rest_of(&mut recording), steps);
        assert_eq!(
            recording.problem(),
            Some("it ends in the middle of an entry")
        );

        // Or with the last entry half there and the rest of it blank.
        let (mut file, steps) = small();
        file.truncate(file.len() - 9);
        file.extend([0; 512]);
        let mut recording = recording_of(&file);
        assert_eq!(rest_of(&mut recording), steps[..steps.len() - 1]);
        assert_eq!(
            recording.problem(),
            Some("it ends in the middle of an entry")
        );
    }

    #[test]
    fn keystrokes_and_other_kinds_of_entry_are_never_given() {
        let mut recording = with_lines(concat!(
            "[0.1, \"i\", \"secret\\r\"]\n",
            "[0.2, \"o\", \"Password: \"]\n",
            "[0.3, \"i\", \"hunter2\\r\"]\n",
            "[0.4, \"m\", \"a marker\"]\n",
            "[0.5, \"zz\", {\"of\": \"the future\"}]\n",
            "[0.6, \"o\", \"ok\"]\n",
            "[9.0, \"x\", \"0\"]\n",
        ));
        assert_eq!(
            rest_of(&mut recording),
            [output(b"Password: "), output(b"ok")]
        );
        assert_eq!(recording.problem(), None);
        // The recording is over with the last thing the terminal was fed.
        assert_eq!(recording.length(), Duration::from_millis(600));
    }

    #[test]
    fn times_count_as_the_version_of_the_file_has_them() {
        let entries =
            "[1.5, \"o\", \"a\"]\n[2.5, \"i\", \"x\"]\n[1.0, \"o\", \"b\"]\n[4.0, \"o\", \"c\"]\n";
        let times = |header: &str| {
            let mut recording = recording_of(format!("{header}\n{entries}").as_bytes());
            let mut times = Vec::new();
            while let Some(entry) = recording.next_entry() {
                times.push(entry.time.as_millis());
            }
            assert_eq!(recording.length().as_millis(), *times.last().unwrap());
            times
        };
        // From the start, and never backwards.
        assert_eq!(times("{\"version\": 2}"), [1500, 2500, 4000]);
        // From the entry before, counting those that are not given.
        assert_eq!(times("{\"version\": 3}"), [1500, 5000, 9000]);
        // With long waits cut down.
        assert_eq!(
            times("{\"version\": 3, \"idle_time_limit\": 2}"),
            [1500, 4500, 6500]
        );
    }

    #[test]
    fn a_size_no_terminal_has_is_made_one_that_a_terminal_can_have() {
        let file = "{\"version\": 2, \"width\": 65535, \"height\": 0}\n[0, \"r\", \"0x65535\"]\n";
        let mut recording = recording_of(file.as_bytes());
        let size = recording.size();
        assert!(
            (1..=2000).contains(&size.cols) && size.rows == 24,
            "{size:?}"
        );
        let Some(Entry {
            fed: Fed::Resize(size),
            ..
        }) = recording.next_entry()
        else {
            panic!("no resize");
        };
        assert!(
            size.cols == 1 && (1..=1000).contains(&size.rows),
            "{size:?}"
        );
    }

    #[test]
    fn what_windows_tools_do_to_a_text_file_does_not_matter() {
        let (file, steps) = small();
        let mut marked = b"\xEF\xBB\xBF".to_vec();
        marked.extend(
            String::from_utf8(file)
                .unwrap()
                .replace('\n', "\r\n")
                .bytes(),
        );
        let mut recording = recording_of(&marked);
        assert_eq!(rest_of(&mut recording), steps);
        assert_eq!(recording.problem(), None);
        recording.rewind();
        assert_eq!(rest_of(&mut recording), steps);
    }

    #[test]
    fn a_line_of_any_length_is_passed_over_without_being_held() {
        // An entry as long as a line may be, one a byte longer, and one
        // many times that, which has no end.
        let longest = MAX_LINE_BYTES - "[0.1, \"o\", \"\"]".len();
        let mut file = HEADER.as_bytes().to_vec();
        file.extend(format!("[0.1, \"o\", \"{}\"]\n", "a".repeat(longest)).bytes());
        file.extend(format!("[0.2, \"o\", \"{}\"]\n", "b".repeat(longest + 1)).bytes());
        file.extend(b"[0.3, \"o\", \"c\"]\n");
        file.extend(format!("[0.4, \"o\", \"{}", "d".repeat(8 * MAX_LINE_BYTES)).bytes());

        let mut recording = recording_of(&file);
        assert_eq!(
            recording.problem(),
            Some("2 lines that are not entries are left out")
        );
        let steps = rest_of(&mut recording);
        assert_eq!(steps.len(), 2);
        assert_eq!(steps[0], output("a".repeat(longest).as_bytes()));
        assert_eq!(steps[1], output(b"c"));
        assert_eq!(recording.length(), Duration::from_millis(300));
        // What it holds of the file is a line and an entry at most, as
        // far as a vector can be told how much room to take.
        assert!(recording.lines.line.capacity() <= 2 * MAX_LINE_BYTES);
        assert!(recording.data.capacity() <= 2 * MAX_LINE_BYTES);
    }

    #[test]
    fn no_more_of_a_file_is_read_than_is_played() {
        let (file, steps) = small();
        let lines: Vec<&[u8]> = file.split_inclusive(|&byte| byte == b'\n').collect();
        let first_three: usize = lines[..4].iter().map(|line| line.len()).sum();
        let read = |most: usize| Recording::read(Cursor::new(file.clone()), most as u64).unwrap();

        // To the end of an entry, and into the one after it.
        for most in [first_three, first_three + 5] {
            let mut recording = read(most);
            assert_eq!(rest_of(&mut recording), steps[..3], "{most}");
            assert_eq!(
                recording.problem(),
                Some("only the first 0 MiB of it are played"),
                "{most}"
            );
            assert_eq!(recording.length(), Duration::from_millis(200));
            recording.rewind();
            assert_eq!(rest_of(&mut recording), steps[..3], "{most}");
        }
        // All of it and no more is no trouble.
        let mut recording = read(file.len());
        assert_eq!(rest_of(&mut recording), steps);
        assert_eq!(recording.problem(), None);
    }

    #[test]
    fn what_is_added_to_a_file_after_it_was_opened_is_not_played() {
        let (file, steps) = small();
        let mut recording = recording_of(&file);
        let added = b"[5.0, \"o\", \"added later\"]\n";
        recording.lines.source.get_mut().get_mut().extend(added);
        assert_eq!(rest_of(&mut recording), steps);
        recording.rewind();
        assert_eq!(rest_of(&mut recording), steps);
        assert_eq!(recording.length(), Duration::from_millis(600));
    }

    #[test]
    fn a_file_that_shrinks_while_it_is_played_just_ends() {
        let (file, steps) = small();
        let mut recording = recording_of(&file);
        assert_eq!(rest_of(&mut recording).len(), steps.len());
        let shorter = file.len() - 40;
        recording.lines.source.get_mut().get_mut().truncate(shorter);
        recording.rewind();
        let played = rest_of(&mut recording);
        assert!((1..steps.len()).contains(&played.len()), "{played:?}");
        assert_eq!(played, steps[..played.len()]);
        recording.lines.source.get_mut().get_mut().clear();
        recording.rewind();
        assert_eq!(rest_of(&mut recording), []);
    }

    /// A file that can be read up to some byte and fails from there on.
    struct Failing {
        file: Cursor<Vec<u8>>,
        good: u64,
    }

    impl Read for Failing {
        fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
            let left = self.good.saturating_sub(self.file.position());
            if left == 0 {
                return Err(io::Error::other("the disk is gone"));
            }
            let most = buffer.len().min(left as usize);
            self.file.read(&mut buffer[..most])
        }
    }

    impl Seek for Failing {
        fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
            self.file.seek(to)
        }
    }

    #[test]
    fn a_file_that_stops_being_readable_plays_as_far_as_it_was_read() {
        let (file, steps) = small();
        let lines: Vec<&[u8]> = file.split_inclusive(|&byte| byte == b'\n').collect();
        let good = (lines[0].len() + lines[1].len() + lines[2].len() + 4) as u64;
        let failing = Failing {
            file: Cursor::new(file.clone()),
            good,
        };
        let mut recording = Recording::read(failing, MAX_FILE_BYTES).unwrap();
        assert_eq!(
            recording.problem(),
            Some("reading it stopped early (the disk is gone)")
        );
        assert_eq!(rest_of(&mut recording), steps[..2]);

        // When not even the first line can be read, there is no recording.
        let failing = Failing {
            file: Cursor::new(file),
            good: 10,
        };
        let refusal = Recording::read(failing, MAX_FILE_BYTES).err();
        assert_eq!(refusal.as_deref(), Some("the disk is gone"));
    }

    /// A file where rewinding fails.
    struct NoWayBack(Cursor<Vec<u8>>);

    impl Read for NoWayBack {
        fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
            self.0.read(buffer)
        }
    }

    impl Seek for NoWayBack {
        fn seek(&mut self, _: SeekFrom) -> io::Result<u64> {
            Err(io::Error::other("no way back"))
        }
    }

    #[test]
    fn a_file_that_cannot_be_read_again_gives_nothing_more() {
        let (file, _) = small();
        let mut recording = Recording::read(NoWayBack(Cursor::new(file)), MAX_FILE_BYTES).unwrap();
        assert_eq!(recording.length(), Duration::from_millis(600));
        assert_eq!(rest_of(&mut recording), []);
        recording.rewind();
        assert_eq!(recording.next_time(), None);
    }

    #[test]
    fn no_file_makes_reading_panic_or_go_on_without_end() {
        let mut whole = file_of(Size::new(80, 24), &[output(&session())]);
        whole.extend(small().0);
        let mut rng = Lcg(21);
        let mut played = 0;
        for _ in 0..600 {
            // A recording with some of its bytes changed, some taken out
            // and its end cut off.
            let mut file = whole.clone();
            for _ in 0..rng.below(6) {
                let at = rng.below(file.len() as u32) as usize;
                match rng.below(3) {
                    0 => file[at] = rng.below(256) as u8,
                    1 => file[at] = rng.pick(b"\n\"\\[]{},:"),
                    _ => drop(file.drain(at..(at + rng.below(40) as usize).min(file.len()))),
                }
            }
            if rng.below(3) == 0 {
                file.truncate(rng.below(file.len() as u32) as usize);
            }
            let Ok(mut recording) = Recording::read(Cursor::new(file.clone()), MAX_FILE_BYTES)
            else {
                continue;
            };
            played += 1;
            // No more entries than lines, each no later than the last.
            let lines = file.iter().filter(|&&byte| byte == b'\n').count() + 1;
            let mut entries = 0;
            while let Some(entry) = recording.next_entry() {
                assert!(entry.time <= recording.length());
                entries += 1;
            }
            assert!(entries <= lines);
        }
        assert!(played > 400, "{played}");
    }

    #[test]
    fn a_recording_is_opened_from_a_file() {
        let (contents, steps) = small();
        let file = TempFile::holding("read-small.cast", &contents);
        let mut recording = Recording::open(&file.0).unwrap();
        assert_eq!(recording.size(), Size::new(80, 24));
        assert_eq!(rest_of(&mut recording), steps);
        recording.rewind();
        assert_eq!(rest_of(&mut recording), steps);
    }

    #[test]
    fn a_file_that_cannot_be_played_is_refused_in_words_that_name_it() {
        let refusal = |file: &TempFile| match Recording::open(&file.0) {
            Ok(_) => panic!("played {}", file.0.display()),
            Err(refusal) => refusal,
        };
        let missing = TempFile::path("read-missing.cast");
        let said = refusal(&missing);
        let start = format!("cannot play {}: ", missing.0.display());
        assert!(
            said.starts_with(&start) && said.len() > start.len(),
            "{said}"
        );

        let other = TempFile::holding("read-other.cast", b"[package]\nname = \"ferterm\"\n");
        assert_eq!(
            refusal(&other),
            format!(
                "cannot play {}: its first line is not the header of an asciicast of version 2 or 3",
                other.0.display()
            )
        );

        // A folder is no file, whichever way the system says so.
        let said = Recording::open(&std::env::temp_dir()).err().unwrap();
        assert!(said.starts_with("cannot play "), "{said}");
    }
}
