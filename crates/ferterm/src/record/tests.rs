//! What the tests of the parts share: things to feed a terminal, and a way
//! to tell whether two terminals ended up the same.

use std::io::{Read, Seek};
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::time::Duration;
use std::{env, fs, process};

use ferterm_core::{Cell, Cursor, Key, Mods, Size, Terminal};

use super::cast;
use super::play::tests::settle;
use super::read::tests::recording_of;
use super::write::tests::{Bench, start};
use super::{Fed, Player, Recording, State};

/// One thing a terminal is fed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Step {
    Output(Vec<u8>),
    Resize(Size),
}

/// A recording file of a terminal that starts out `size` large and is fed
/// `steps`, a tenth of a second apart.
pub(super) fn file_of(size: Size, steps: &[Step]) -> Vec<u8> {
    let mut file = Vec::new();
    cast::write_header(&mut file, size, Some(1_760_000_000));
    file.extend(cast::tests::entries_of(steps));
    file
}

/// What is left of `recording`, entry by entry.
pub(super) fn rest_of<R: Read + Seek>(recording: &mut Recording<R>) -> Vec<Step> {
    let mut steps = Vec::new();
    while let Some(entry) = recording.next_entry() {
        steps.push(match entry.fed {
            Fed::Output(bytes) => Step::Output(bytes.to_vec()),
            Fed::Resize(size) => Step::Resize(size),
        });
    }
    steps
}

/// A file in the temporary folder that is gone when the test is over.
pub(super) struct TempFile(pub PathBuf);

impl TempFile {
    /// A path that no other test and no other run of the tests uses, with
    /// nothing there yet.
    pub fn path(name: &str) -> TempFile {
        let file = format!("ferterm-record-{}-{name}", process::id());
        TempFile(env::temp_dir().join(file))
    }

    pub fn holding(name: &str, contents: &[u8]) -> TempFile {
        let file = TempFile::path(name);
        fs::write(&file.0, contents).unwrap();
        file
    }
}

impl Drop for TempFile {
    fn drop(&mut self) {
        // Some were never made.
        let _ = fs::remove_file(&self.0);
    }
}

/// What is fed with the pieces of output that follow one another put
/// together: what a recording has to keep of it.
pub(super) fn joined(fed: &[Step]) -> Vec<Step> {
    let mut joined: Vec<Step> = Vec::new();
    for item in fed {
        match (joined.last_mut(), item) {
            (_, Step::Output(bytes)) if bytes.is_empty() => {}
            (Some(Step::Output(so_far)), Step::Output(bytes)) => so_far.extend_from_slice(bytes),
            _ => joined.push(item.clone()),
        }
    }
    joined
}

/// `stream` as output in pieces whose lengths `piece` gives.
pub(super) fn in_pieces(stream: &[u8], mut piece: impl FnMut() -> usize) -> Vec<Step> {
    let mut fed = Vec::new();
    let mut rest = stream;
    while !rest.is_empty() {
        let (head, tail) = rest.split_at(piece().clamp(1, rest.len()));
        fed.push(Step::Output(head.to_vec()));
        rest = tail;
    }
    fed
}

/// A source of numbers that gives the same ones for the same seed.
pub(super) struct Lcg(pub u64);

impl Lcg {
    pub fn next(&mut self) -> u32 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 33) as u32
    }

    /// A number in `0..bound`.
    pub fn below(&mut self, bound: u32) -> u32 {
        self.next() % bound
    }

    pub fn pick<T: Copy>(&mut self, items: &[T]) -> T {
        items[self.below(items.len() as u32) as usize]
    }
}

/// How much scrollback the terminals that are compared keep.
pub(super) const HISTORY: usize = 60;

/// Everything about a terminal that can be observed from outside.
#[derive(PartialEq)]
pub(super) struct Snapshot {
    size: Size,
    /// The viewport, a screenful at a time from the live screen back to the
    /// oldest line: each row's cells and whether it is wrapped.
    views: Vec<Vec<(Vec<Cell>, bool)>>,
    cursor: Cursor,
    pub title: String,
    /// What the terminal has to say to the shell.
    pub replies: Vec<u8>,
    /// What an arrow key and a paste send, which shows two of the modes.
    input: Vec<u8>,
}

impl Snapshot {
    /// The text of row `row` of the live screen, without the blanks at its
    /// end.
    pub fn row(&self, row: usize) -> String {
        let text: String = self.views[0][row].0.iter().map(|cell| cell.ch).collect();
        text.trim_end().to_string()
    }

    /// The rows of the live screen, joined by line breaks.
    pub fn screen(&self) -> String {
        let rows: Vec<String> = (0..self.views[0].len()).map(|row| self.row(row)).collect();
        rows.join("\n")
    }
}

pub(super) fn snapshot(terminal: &mut Terminal) -> Snapshot {
    let size = terminal.size();
    terminal.scroll_to_bottom();
    let cursor = terminal.cursor();
    let mut views = Vec::new();
    for _ in 0..=HISTORY / usize::from(size.rows) + 1 {
        let view = (0..size.rows)
            .map(|row| (terminal.row(row).to_vec(), terminal.row_wrapped(row)))
            .collect();
        views.push(view);
        terminal.scroll_viewport(size.rows.into());
    }
    terminal.scroll_to_bottom();

    let mut input = terminal.encode_key(Key::Up, Mods::empty());
    input.extend(terminal.encode_paste("x"));
    Snapshot {
        size,
        views,
        cursor,
        title: terminal.title().to_string(),
        replies: terminal.take_replies(),
        input,
    }
}

/// Output that brings to light state a snapshot cannot see directly: the
/// pen, the tab stops, the character sets, the scroll region, the saved
/// cursor, the modes that only show when something is printed, and whatever
/// sequence or character the output before it left unfinished.
const PROBE: &[u8] =
    b"\x80\x1b[6nq\tw\x1b[K\n\x1b[6nsome text long enough to reach the edge of it all\x1b[6n\x1b8!\x1b[6n\x1b[99;1H\n\x1b[6n";

/// What a terminal looks like once it has been fed something, and again
/// after output that shows what the first look could not.
#[derive(PartialEq)]
pub(super) struct Outcome {
    pub fed: Snapshot,
    pub probed: Snapshot,
}

/// Feeds `fed` to a new terminal of `size` and returns what became of it.
pub(super) fn outcome_of(size: Size, fed: &[Step]) -> Outcome {
    let mut terminal = Terminal::with_scrollback(size, HISTORY);
    for item in fed {
        match item {
            Step::Output(bytes) => terminal.advance(bytes),
            Step::Resize(size) => terminal.resize(*size),
        }
    }
    outcome(&mut terminal)
}

/// What has become of `terminal`. Feeds it the probe.
pub(super) fn outcome(terminal: &mut Terminal) -> Outcome {
    let fed = snapshot(terminal);
    terminal.advance(PROBE);
    Outcome {
        fed,
        probed: snapshot(terminal),
    }
}

/// A session at a shell as a terminal sees it: a title, prompts, colours, a
/// listing, text in several scripts, a line redrawn in place, a program
/// that takes the whole screen, questions to the terminal, and enough lines
/// to scroll. Among the text is everything that has to be written another
/// way in a JSON string.
pub(super) fn session() -> Vec<u8> {
    let mut out = String::new();
    out.push_str("\x1b]0;C:\\Users\\dev \u{2014} pwsh\x07\x1b[?25l\x1b[2J\x1b[m\x1b[H");
    out.push_str("PS C:\\Users\\dev> \x1b[?25h\x1b[93mgit\x1b[m status\r\n");
    out.push_str("On branch \x1b[32mmain\x1b[m\r\nChanges not staged for commit:\r\n");
    out.push_str("\t\x1b[31mmodified:   src/main.rs\x1b[m\r\n\r\n");
    out.push_str("PS C:\\Users\\dev> \x1b[93mls\x1b[m\r\n\r\n");
    out.push_str("    \x1b[1;34mDirectory:\x1b[0m C:\\Users\\dev\r\n\r\n");
    out.push_str("Mode   Length Name\r\n----   ------ ----\r\n");
    out.push_str("d----         \x1b[44;1msrc\x1b[0m\r\n");
    out.push_str(
        "-a---    1024 \"quoted\" & 'single' \\back\\slashes\\ {braces} [1.5, \"o\", \"x\"]\r\n",
    );
    out.push_str("-a---      17 literally \\u001b and \\n and \\\\ and \\\" as text\r\n");
    out.push_str("h\u{e9}llo w\u{f6}rld, \u{4e16}\u{754c}, \u{1f600}\u{1f680}, e\u{301}, \u{2500}\u{2502}\u{250c}\u{2510}\r\n");
    out.push_str("odd ones: [\u{85}] [\u{9b}] [\u{a0}] [\u{2028}] [\u{feff}] [\u{fffd}] [\x7f] [\x00] [\x07]\r\n");
    out.push_str("tabs\there\tand\tthere\r\n");
    for done in (0..=100).step_by(9) {
        let bar = "#".repeat(done / 5);
        out.push_str(&format!("\r[\x1b[32m{bar:<20}\x1b[m] {done:>3}%\x1b[K"));
    }
    out.push_str("\r\n\x1b[5;10Hplaced\x1b[2A\x1b[3Dup\x1b[B\x1b[10Gcolumn\x1b[E\x1b[2Fline\r\n");
    out.push_str("\x1b[2;4r\x1b[4;1Hregion\n\n\nscrolls\x1bM\x1bM\x1bM\x1bMback\x1b[r");
    out.push_str(
        "\x1b[8;1Hinsert\x1b[3G\x1b[2@\x1b[P\x1b[4h+\x1b[4l\x1b[L\x1b[2M\x1b[3X\x1b[1K\x1b[K",
    );
    out.push_str(
        "\x1b7\x1b[?6h\x1b[2;2Horigin\x1b[?6l\x1b8\x1b(0lqqk\x1b(B \x0eso\x0f \x1b)0\x0ex\x0f",
    );
    out.push_str("\x1b[?1049h\x1b[2J\x1b[H\x1b[7m editor \u{2014} notes.txt \x1b[m");
    out.push_str("\x1b[3;1Hline one\x1b[4;1Hline tw\u{f6}\x1b[6n\x1b[?1049l");
    out.push_str(
        "\x1b[5n\x1b[c\x1b[?1h\x1b[?2004h\x1b[5 q\x1bP1$r0m\x1b\\\x1b]2;final title\x1b\\",
    );
    out.push_str("\x1b[38;2;10;20;30;48:2::1:2:3mdirect colour\x1b[m\x1b[H");
    for line in 1..=40 {
        out.push_str(&format!("line {line}: \x1b[38;5;{line}mcolour\x1b[m\r\n"));
    }
    out.push_str("\x1b[44mthe end \u{4e16}");
    out.into_bytes()
}

/// Appends something a program might write.
fn random_fragment(rng: &mut Lcg, out: &mut Vec<u8>) {
    const TEXT: &[&str] = &[
        "é", "ö", "世", "界", "😀", "─", "│", "e\u{301}", "\u{a0}", "\u{85}", "\u{2028}", "\"",
        "\\", "\\n", "\\u001b", "/",
    ];
    match rng.below(100) {
        0..=34 => {
            for _ in 0..1 + rng.below(12) {
                out.push(b' ' + rng.below(95) as u8);
            }
        }
        35..=46 => out.extend_from_slice(rng.pick(TEXT).as_bytes()),
        47..=58 => out.extend_from_slice(rng.pick(&[&b"\r\n"[..], b"\n", b"\r", b"\t", b"\x08"])),
        59..=64 => out.push(rng.below(0x20) as u8),
        // A control sequence: any final byte, with parameters.
        65..=84 => {
            out.extend_from_slice(b"\x1b[");
            if rng.below(6) == 0 {
                out.push(rng.pick(b"?> !"));
            }
            for index in 0..rng.below(4) {
                if index > 0 {
                    out.push(rng.pick(b";;;:"));
                }
                out.extend_from_slice(rng.below(60).to_string().as_bytes());
            }
            if rng.below(8) == 0 {
                out.push(rng.pick(b" $\""));
            }
            out.push(0x40 + rng.below(0x3f) as u8);
        }
        // A screenful of modes that matter.
        85..=88 => {
            let mode = rng.pick(&["?1049", "?47", "?6", "?7", "?25", "?1", "?2004", "4"]);
            let letter = rng.pick(b"hl") as char;
            out.extend_from_slice(format!("\x1b[{mode}{letter}").as_bytes());
        }
        89..=92 => {
            out.extend_from_slice(b"\x1b");
            out.push(rng.pick(b"78DEHMc=>"));
        }
        // A title, ended one way or the other, or not at all.
        93..=96 => {
            out.extend_from_slice(format!("\x1b]{};", rng.pick(&[0, 2, 1, 52])).as_bytes());
            for _ in 0..rng.below(20) {
                random_fragment_of_text(rng, out);
            }
            out.extend_from_slice(rng.pick(&[&b"\x07"[..], b"\x1b\\", b""]));
        }
        // A device control string.
        _ => {
            out.extend_from_slice(b"\x1bP1$q");
            for _ in 0..rng.below(8) {
                random_fragment_of_text(rng, out);
            }
            out.extend_from_slice(rng.pick(&[&b"\x1b\\"[..], b"\x18", b""]));
        }
    }
}

fn random_fragment_of_text(rng: &mut Lcg, out: &mut Vec<u8>) {
    match rng.below(4) {
        0 => out.extend_from_slice(rng.pick(&["é", "世", "😀", "Ü", ";"]).as_bytes()),
        _ => out.push(b' ' + rng.below(95) as u8),
    }
}

/// Output made of `fragments` things a program might write, in no order
/// that a program would write them in. All of it is UTF-8.
pub(super) fn random_output(rng: &mut Lcg, fragments: usize) -> Vec<u8> {
    let mut out = Vec::new();
    for _ in 0..fragments {
        random_fragment(rng, &mut out);
    }
    out
}

/// Appends something no program should write: bytes that are not UTF-8, in
/// the places where a terminal treats them each in its own way.
fn hostile_fragment(rng: &mut Lcg, out: &mut Vec<u8>) {
    /// Bytes that are no character, each wrong in another way.
    const WRONG: &[&[u8]] = &[
        // A byte that only ever continues a character, by itself.
        b"\x80",
        b"\x85",
        b"\x9b",
        b"\x9c",
        b"\x9f",
        b"\xa0",
        b"\xbf",
        // Bytes that no character has.
        b"\xc0",
        b"\xc1",
        b"\xf5",
        b"\xff",
        b"\xfe",
        // The start of a character and no more of it.
        b"\xc3",
        b"\xe2",
        b"\xe2\x82",
        b"\xf0",
        b"\xf0\x9f",
        b"\xf0\x9f\x98",
        // Longer than it may be, a surrogate, and past the last character.
        b"\xc0\xaf",
        b"\xe0\x80\xaf",
        b"\xed\xa0\x80",
        b"\xf4\x90\x80\x80",
        // A second byte that its first does not take.
        b"\xe0\x9f",
        b"\xf0\x8f",
    ];
    match rng.below(100) {
        0..=29 => out.extend_from_slice(rng.pick(WRONG)),
        30..=44 => {
            for _ in 0..1 + rng.below(6) {
                out.push(rng.below(256) as u8);
            }
        }
        45..=54 => {
            for _ in 0..1 + rng.below(4) {
                out.push(0x80 + rng.below(0x80) as u8);
            }
        }
        // Inside a control sequence.
        55..=64 => {
            out.extend_from_slice(b"\x1b[3");
            out.extend_from_slice(rng.pick(WRONG));
            out.extend_from_slice(rng.pick(&[&b"1m"[..], b"C", b";5H", b""]));
        }
        // Inside a title, short and longer than a title is kept.
        65..=76 => {
            out.extend_from_slice(b"\x1b]2;");
            let length = rng.pick(&[3, 10, 700, 1100]);
            for _ in 0..length {
                match rng.below(10) {
                    0 => out.extend_from_slice(rng.pick(WRONG)),
                    1 => out.extend_from_slice("世".as_bytes()),
                    _ => out.push(b'a' + rng.below(26) as u8),
                }
            }
            out.extend_from_slice(rng.pick(&[&b"\x07"[..], b"\x1b\\", b"\x9c", b""]));
        }
        // Inside a device control string, which one of them ends.
        77..=86 => {
            out.extend_from_slice(b"\x1bPq");
            for _ in 0..rng.below(6) {
                match rng.below(3) {
                    0 => out.extend_from_slice(rng.pick(WRONG)),
                    _ => out.push(b'a' + rng.below(26) as u8),
                }
            }
            out.extend_from_slice(rng.pick(&[&b"\x1b\\"[..], b"swallowed?", b""]));
        }
        // After the escape character and after a character's first byte.
        87..=92 => {
            out.extend_from_slice(rng.pick(&[&b"\x1b"[..], b"\xe2\x1b[", b"\xf0\x9f\x1b"]));
            out.extend_from_slice(rng.pick(WRONG));
        }
        _ => random_fragment(rng, out),
    }
}

/// Output of `fragments` pieces, most of them not UTF-8 and the rest what
/// [`random_output`] is made of.
pub(super) fn hostile_output(rng: &mut Lcg, fragments: usize) -> Vec<u8> {
    let mut out = Vec::new();
    for _ in 0..fragments {
        match rng.below(3) {
            0 => random_fragment(rng, &mut out),
            _ => hostile_fragment(rng, &mut out),
        }
    }
    out
}

/// `stream` as output in pieces of uneven lengths, with a resize here and
/// there between two of them.
pub(super) fn with_resizes(rng: &mut Lcg, stream: &[u8]) -> Vec<Step> {
    let mut fed = Vec::new();
    for piece in in_pieces(stream, || 1 + rng.below(40) as usize) {
        fed.push(piece);
        if rng.below(12) == 0 {
            let size = Size::new(1 + rng.below(50) as u16, 1 + rng.below(20) as u16);
            fed.push(Step::Resize(size));
        }
    }
    fed
}

// The tests below are of the claim the whole module rests on: a terminal
// fed what a recording gives back ends up as the terminal that was
// recorded. They go from what was fed to the text of a file and back, the
// way a recorder and a reader do, without a file or a thread in between.

/// Checks that claim for a terminal of `size` fed `steps`.
fn assert_replays_as_recorded(size: Size, steps: &[Step], what: &str) {
    let mut recording = recording_of(&file_of(size, steps));
    assert_eq!(recording.problem(), None, "{what}");
    assert_eq!(recording.size(), size, "{what}");
    let replayed = rest_of(&mut recording);

    // Byte for byte, with every resize between the bytes it came between.
    assert!(
        joined(&replayed) == joined(steps),
        "{what}: what is read back is not what was recorded"
    );
    // And so the terminals are the same, in all that shows and in what
    // only shows later.
    let (recorded, replayed) = (outcome_of(size, steps), outcome_of(size, &replayed));
    assert!(
        recorded.fed == replayed.fed,
        "{what}: the screens differ:\n{}\n----\n{}",
        recorded.fed.screen(),
        replayed.fed.screen()
    );
    assert!(
        recorded.probed == replayed.probed,
        "{what}: the terminals differ in what does not show at once"
    );
}

/// Checks the claim for `stream` cut in two at every byte.
fn assert_replays_wherever_it_is_cut(size: Size, stream: &[u8], what: &str) {
    for cut in 0..=stream.len() {
        let (head, tail) = stream.split_at(cut);
        let steps = [Step::Output(head.to_vec()), Step::Output(tail.to_vec())];
        assert_replays_as_recorded(size, &steps, &format!("{what}, cut at {cut}"));
    }
}

#[test]
fn a_session_replays_as_it_was_recorded_wherever_it_is_cut() {
    let stream = session();
    let size = Size::new(60, 16);
    assert_replays_wherever_it_is_cut(size, &stream, "the session");

    // The session did what it was written to do, so that compared
    // something.
    let outcome = outcome_of(size, &[Step::Output(stream)]);
    assert_eq!(outcome.fed.title, "final title");
    assert_eq!(outcome.fed.replies, b"\x1b[4;9R\x1b[0n\x1b[?6c");
    assert_eq!(outcome.fed.row(15), "the end 世");
    assert_eq!(outcome.fed.row(14), "line 40: colour");
}

#[test]
fn a_session_replays_as_it_was_recorded_in_pieces_of_any_size_with_resizes() {
    let stream = session();
    for seed in 0..40 {
        let mut rng = Lcg(seed);
        let steps = with_resizes(&mut rng, &stream);
        assert_replays_as_recorded(Size::new(60, 16), &steps, &format!("seed {seed}"));
    }
    // Byte by byte, where every character and every sequence is cut
    // everywhere at once.
    let steps = in_pieces(&stream, || 1);
    assert_replays_as_recorded(Size::new(60, 16), &steps, "byte by byte");
}

#[test]
fn random_output_replays_as_it_was_recorded() {
    for seed in 0..60 {
        let mut rng = Lcg(seed);
        let stream = random_output(&mut rng, 1500);
        let size = Size::new(1 + rng.below(40) as u16, 1 + rng.below(14) as u16);
        let steps = with_resizes(&mut rng, &stream);
        assert_replays_as_recorded(size, &steps, &format!("seed {seed}"));
        let whole = [Step::Output(stream)];
        assert_replays_as_recorded(size, &whole, &format!("seed {seed}, whole"));
    }
}

#[test]
fn output_that_is_not_text_replays_as_it_was_recorded() {
    for seed in 0..40 {
        let mut rng = Lcg(seed);
        let stream = hostile_output(&mut rng, 300);
        let size = Size::new(1 + rng.below(40) as u16, 1 + rng.below(14) as u16);
        let steps = with_resizes(&mut rng, &stream);
        assert_replays_as_recorded(size, &steps, &format!("seed {seed}"));
        let whole = [Step::Output(stream.clone())];
        assert_replays_as_recorded(size, &whole, &format!("seed {seed}, whole"));
        let bytes = in_pieces(&stream, || 1);
        assert_replays_as_recorded(size, &bytes, &format!("seed {seed}, byte by byte"));
    }
}

#[test]
fn output_that_is_not_text_replays_as_it_was_recorded_wherever_it_is_cut() {
    for seed in 100..104 {
        let mut rng = Lcg(seed);
        let mut stream = hostile_output(&mut rng, 400);
        // As much as can be cut at every byte in the time a test may take,
        // from where the stream is in the middle of things.
        stream.drain(..stream.len() - 1200);
        let size = Size::new(30, 8);
        assert_replays_wherever_it_is_cut(size, &stream, &format!("seed {seed}"));
    }
}

#[test]
fn bytes_of_no_meaning_replay_as_they_were_recorded() {
    for seed in 0..40 {
        let mut rng = Lcg(seed);
        let stream: Vec<u8> = (0..4000).map(|_| rng.below(256) as u8).collect();
        let steps = with_resizes(&mut rng, &stream);
        assert_replays_as_recorded(Size::new(20, 6), &steps, &format!("seed {seed}"));
    }
    // Every byte there is, before and after every other.
    let pairs: Vec<u8> = (0..=255_u8)
        .flat_map(|first| (0..=255).flat_map(move |second| [first, second]))
        .collect();
    let mut rng = Lcg(1);
    let steps = in_pieces(&pairs, || 1 + rng.below(7) as usize);
    assert_replays_as_recorded(Size::new(20, 6), &steps, "every pair of bytes");
}

/// `bytes` made text the way asciinema makes text of output: with U+FFFD
/// for whatever is not UTF-8.
fn made_text(bytes: &[u8]) -> Step {
    Step::Output(String::from_utf8_lossy(bytes).into_owned().into_bytes())
}

#[test]
fn text_alone_would_not_replay_as_recorded() {
    let size = Size::new(40, 4);
    // What the terminal shows fed `stream`, and what it shows fed the text
    // made of it, if that is something else.
    let differs = |stream: &[u8]| {
        let recorded = outcome_of(size, &[Step::Output(stream.to_vec())]);
        let text = outcome_of(size, &[made_text(stream)]);
        // With the bytes kept, the same stream does replay.
        assert_replays_wherever_it_is_cut(size, stream, &String::from_utf8_lossy(stream));
        (recorded.fed != text.fed).then_some((recorded.fed, text.fed))
    };

    // A control code of one byte, which is ignored, becomes a character.
    let (recorded, text) = differs(b"it\x92s").unwrap();
    assert_eq!(recorded.row(0), "its");
    assert_eq!(text.row(0), "it\u{fffd}s");

    // The byte that ends a device control string no longer ends it.
    let (recorded, text) = differs(b"\x1bPq\x9cshown").unwrap();
    assert_eq!(recorded.row(0), "shown");
    assert_eq!(text.row(0), "");

    // A title is cut off at a number of bytes, which are now other bytes.
    let mut title = b"\x1b]2;".to_vec();
    title.extend([0xff; 500]);
    title.extend([b'a'; 700]);
    title.push(0x07);
    let (recorded, text) = differs(&title).unwrap();
    assert!(recorded.title.ends_with('a') && !text.title.contains('a'));

    // Bytes that are not text but are printed all the same do not differ:
    // it is not every stream that text gets wrong.
    assert!(differs(b"caf\xe9 \xff\xfe \xe2\x82 ok").is_none());

    // Among streams of all sorts of such bytes it is most.
    let wrong = (0..60).filter(|&seed| {
        let stream = hostile_output(&mut Lcg(seed), 600);
        let recorded = outcome_of(size, &[Step::Output(stream.clone())]);
        recorded != outcome_of(size, &[made_text(&stream)])
    });
    assert!(wrong.count() > 30);
}

#[test]
fn text_that_is_valid_replays_as_recorded_as_text_alone() {
    // What asciinema plays of a recording is the text entries. For output
    // that is UTF-8 those are all there is, however it is cut up, so its
    // players are fed the very bytes that were recorded.
    for seed in 0..20 {
        let mut rng = Lcg(seed);
        let stream = random_output(&mut rng, 800);
        let steps = in_pieces(&stream, || 1 + rng.below(40) as usize);
        let file = String::from_utf8(file_of(Size::new(80, 24), &steps)).unwrap();
        assert!(!file.contains(", \"B\", "), "seed {seed}");
        assert!(file.contains(", \"o\", "), "seed {seed}");
    }
    // But for a character that a resize came in the middle of: its halves
    // are kept on their sides of the resize, as the bytes they are.
    let steps = [
        Step::Output(b"\xe4\xb8".to_vec()),
        Step::Resize(Size::new(9, 9)),
        Step::Output(b"\x96".to_vec()),
    ];
    let file = String::from_utf8(file_of(Size::new(80, 24), &steps)).unwrap();
    assert!(file.contains(", \"B\", \"e4b8\"") && !file.contains(", \"o\", "));
    assert_replays_as_recorded(Size::new(80, 24), &steps, "a character around a resize");
}

/// Records a terminal that is fed `steps` the way a pane would, plays the
/// file back, and checks that the player's terminal ends up as the
/// recorded one. This goes all the way: through the recorder's thread, a
/// file, the reader and the player.
fn assert_plays_back_as_recorded(name: &str, steps: &[Step]) {
    let Bench {
        mut recorder,
        file,
        clock,
        ..
    } = start(name, u64::MAX);
    let mut recorded = Terminal::with_scrollback(Size::new(80, 24), HISTORY);
    for step in steps {
        // The terminal first, then the note of it.
        match step {
            Step::Output(bytes) => {
                recorded.advance(bytes);
                recorder.output(bytes);
            }
            Step::Resize(size) => {
                recorded.resize(*size);
                recorder.resize(*size);
            }
        }
        // To the shell, which the player's terminal does not have.
        recorded.take_replies();
        clock.fetch_add(10_000, Ordering::Relaxed);
    }
    assert_eq!(recorder.finish().state, State::Finished, "{name}");

    let recording = Recording::open(&file.0).unwrap();
    assert_eq!(recording.problem(), None, "{name}");
    let mut player = Player::new(recording, HISTORY);
    let length = Duration::from_micros(10_000 * (steps.len() as u64 - 1));
    assert_eq!(player.length(), length, "{name}");

    // Halfway, to the end, and back to the end from the start.
    player.advance(length / 2);
    settle(&mut player);
    player.advance(length);
    settle(&mut player);
    let played = snapshot(player.terminal_mut());
    assert!(played == snapshot(&mut recorded), "{name}: played through");
    player.seek(Duration::ZERO);
    settle(&mut player);
    player.seek(length);
    settle(&mut player);
    assert!(
        outcome(player.terminal_mut()) == outcome(&mut recorded),
        "{name}: sought to the end"
    );
}

#[test]
fn a_terminal_recorded_to_a_file_and_played_from_it_ends_up_the_same() {
    let mut rng = Lcg(9);
    assert_plays_back_as_recorded("whole-session.cast", &with_resizes(&mut rng, &session()));
    let stream = random_output(&mut rng, 3000);
    assert_plays_back_as_recorded("whole-random.cast", &with_resizes(&mut rng, &stream));
    let stream = hostile_output(&mut rng, 600);
    assert_plays_back_as_recorded("whole-hostile.cast", &with_resizes(&mut rng, &stream));
    let stream: Vec<u8> = (0..20_000).map(|_| rng.below(256) as u8).collect();
    assert_plays_back_as_recorded("whole-bytes.cast", &with_resizes(&mut rng, &stream));
    // As a pane hands output over: sixteen kibibytes at a time.
    let stream = session().repeat(40);
    let steps = in_pieces(&stream, || 16 * 1024);
    assert_plays_back_as_recorded("whole-chunks.cast", &steps);
}
