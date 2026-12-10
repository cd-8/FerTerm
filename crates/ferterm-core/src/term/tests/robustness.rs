//! Properties that must hold for any output at all: the result does not
//! depend on where the stream is cut, and nothing makes the terminal panic or
//! leaves its grid in a state a renderer could not draw.

use std::collections::BTreeMap;

use super::*;
use crate::{Cursor, Key, Mods, MouseButton, MouseEvent, MouseKind, MouseReporting, Progress};

/// A small linear congruential generator: enough to vary the input, and the
/// same on every run.
struct Lcg(u64);

impl Lcg {
    fn next(&mut self) -> u32 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 33) as u32
    }

    /// A number in `0..bound`.
    fn below(&mut self, bound: u32) -> u32 {
        self.next() % bound
    }

    fn pick<T: Copy>(&mut self, items: &[T]) -> T {
        items[self.below(items.len() as u32) as usize]
    }
}

/// Appends something a program might write, or something no program should.
fn random_fragment(rng: &mut Lcg, out: &mut Vec<u8>) {
    match rng.below(100) {
        // Printable ASCII.
        0..=34 => {
            for _ in 0..=rng.below(12) {
                out.push(0x20 + rng.below(0x5f) as u8);
            }
        }
        // Any byte at all.
        35..=44 => {
            for _ in 0..=rng.below(4) {
                out.push(rng.next() as u8);
            }
        }
        // The controls that do something.
        45..=54 => out.push(rng.pick(b"\r\n\n\t\x08\x0b\x0c\x0e\x0f\x07\x18\x1a")),
        // Characters of every width.
        55..=64 => {
            let c = rng.pick(&[
                'é', '世', '界', '\u{301}', '😀', '\u{200b}', '│', '\u{85}', 'ｱ',
            ]);
            out.extend_from_slice(c.encode_utf8(&mut [0; 4]).as_bytes());
        }
        // A control sequence with parameters of every size.
        65..=89 => {
            out.extend_from_slice(b"\x1b[");
            if rng.below(5) == 0 {
                out.push(rng.pick(b"?>=<"));
            }
            for _ in 0..rng.below(5) {
                let number = match rng.below(4) {
                    0 => rng.below(4),
                    1 => rng.below(12),
                    2 => rng.below(300),
                    _ => rng.next(),
                };
                if rng.below(4) != 0 {
                    out.extend_from_slice(number.to_string().as_bytes());
                }
                out.push(if rng.below(6) == 0 { b':' } else { b';' });
            }
            if rng.below(3) != 0 {
                out.extend_from_slice(rng.below(60).to_string().as_bytes());
            }
            if rng.below(8) == 0 {
                out.push(rng.pick(b" !$'*"));
            }
            out.push(0x40 + rng.below(0x3f) as u8);
        }
        // A private mode, set or reset.
        90..=93 => {
            let mode = rng.pick(&[
                1, 4, 6, 7, 9, 25, 47, 1000, 1002, 1003, 1004, 1006, 1007, 1015, 1047, 1049, 2004,
            ]);
            let marker = if rng.below(4) == 0 { "" } else { "?" };
            let action = rng.pick(b"hl") as char;
            out.extend_from_slice(format!("\x1b[{marker}{mode}{action}").as_bytes());
        }
        // An escape sequence.
        94..=96 => {
            out.push(0x1b);
            if rng.below(3) == 0 {
                out.push(rng.pick(b"()#% "));
            }
            out.push(0x30 + rng.below(0x4f) as u8);
        }
        // A string command, sometimes left open.
        _ => {
            out.push(0x1b);
            if rng.below(3) == 0 {
                // What a shell reports, as it is written and as it is not.
                out.extend_from_slice(rng.pick(&[
                    &b"]7;file://pc/caf%C3%A9;x/"[..],
                    b"]7;file:///%zz%FF%0a",
                    b"]7;file:///home/me",
                    b"]7;http://",
                    b"]9;9;\"C:\\a b\"",
                    b"]9;9;",
                    b"]9;4;1;",
                    b"]9;4;2;",
                    b"]9;4;3;",
                    b"]9;4;4;",
                    b"]9;4;0",
                    b"]9;4;",
                ]));
                out.extend_from_slice(rng.below(150).to_string().as_bytes());
            } else {
                out.push(rng.pick(b"]]]P^_X"));
                out.extend_from_slice(rng.below(60).to_string().as_bytes());
                for _ in 0..rng.below(20) {
                    out.push(rng.pick(b";;?abc 0123\xe4\xb8\x96\x9c"));
                }
            }
            match rng.below(4) {
                0 => out.push(0x07),
                1 => out.extend_from_slice(b"\x1b\\"),
                2 => out.push(0x18),
                _ => {}
            }
        }
    }
}

fn random_output(rng: &mut Lcg, len: usize) -> Vec<u8> {
    let mut out = Vec::new();
    while out.len() < len {
        random_fragment(rng, &mut out);
    }
    out
}

/// Checks everything a renderer relies on.
fn assert_drawable(term: &Terminal) {
    let size = term.size();
    assert!(size.cols >= 1 && size.rows >= 1);

    // One row more than there is: rows past the bottom read as blank.
    for index in 0..=size.rows {
        let row = term.row(index);
        assert_eq!(row.len(), usize::from(size.cols));
        assert!(!row[0].attrs.contains(Attrs::WIDE_SPACER), "row {index}");
        for (col, cell) in row.iter().enumerate() {
            let followed_by_spacer = row
                .get(col + 1)
                .is_some_and(|next| next.attrs.contains(Attrs::WIDE_SPACER));
            assert_eq!(
                cell.attrs.contains(Attrs::WIDE),
                followed_by_spacer,
                "row {index}, column {col}"
            );
            assert!(!cell.attrs.contains(Attrs::WIDE | Attrs::WIDE_SPACER));
            assert!(!cell.ch.is_control());
        }
    }
    assert_eq!(
        term.row(size.rows),
        vec![Cell::default(); usize::from(size.cols)]
    );

    let cursor = term.cursor();
    assert!(cursor.col < size.cols && cursor.row < size.rows);
    assert!(!term.title().chars().any(char::is_control));
    if let Some(directory) = term.working_directory() {
        assert!(!directory.is_empty() && directory.len() < 1024);
        assert!(!directory.chars().any(char::is_control));
    }
    if let Some(progress) = term.progress() {
        assert!(progress.percent <= 100);
    }
}

/// Something the mouse did, of any kind and anywhere, or off the screen.
fn random_mouse_event(rng: &mut Lcg) -> MouseEvent {
    let button = rng.pick(&[MouseButton::Left, MouseButton::Middle, MouseButton::Right]);
    let kind = match rng.below(8) {
        0 => MouseKind::Press(button),
        1 => MouseKind::Release(button),
        2 => MouseKind::Motion(Some(button)),
        3 => MouseKind::Motion(None),
        4 => MouseKind::WheelUp,
        5 => MouseKind::WheelDown,
        6 => MouseKind::WheelLeft,
        _ => MouseKind::WheelRight,
    };
    let place = |rng: &mut Lcg| rng.pick(&[0, 1, 5, 40, 222, 223, 224, 1000, u16::MAX]);
    MouseEvent {
        kind,
        col: place(rng),
        row: place(rng),
        mods: Mods::from_bits_truncate(rng.next() as u8),
    }
}

/// Checks what the terminal sends for `event`: nothing, unless the child asked
/// to be told of the mouse, and then a short control sequence.
fn assert_mouse_reported_sanely(term: &Terminal, event: MouseEvent) {
    let sent = term.encode_mouse(event);
    if term.mouse_reporting() == MouseReporting::Off {
        assert!(sent.is_empty(), "{event:?}");
    }
    assert!(
        sent.is_empty() || sent.starts_with(b"\x1b[") && sent.len() <= 24,
        "{event:?}: {sent:?}"
    );
}

/// Drives a terminal with random output and random use of the rest of its
/// interface, checking after every step that it can still be drawn.
fn torture(seed: u64, size: Size, scrollback: usize, steps: u32) {
    let mut rng = Lcg(seed);
    let mut term = Terminal::with_scrollback(size, scrollback);
    assert_drawable(&term);

    for _ in 0..steps {
        match rng.below(100) {
            0..=69 => {
                let len = 1 + rng.below(200) as usize;
                term.advance(&random_output(&mut rng, len));
            }
            70..=77 => {
                let (cols, rows) = if rng.below(5) == 0 {
                    (rng.below(120), rng.below(50))
                } else {
                    (rng.below(9), rng.below(7))
                };
                let old = term.size();
                term.resize(Size::new(cols as u16, rows as u16));
                let new = term.size();
                assert_eq!(new, Size::new((cols as u16).max(1), (rows as u16).max(1)));
                if new != old {
                    let damage = term.take_damage();
                    assert!(damage.rows().eq(0..new.rows));
                }
            }
            78..=85 => term.scroll_viewport(rng.below(61) as i32 - 30),
            86..=87 => term.scroll_viewport(rng.pick(&[i32::MIN, i32::MAX])),
            88 => term.scroll_to_bottom(),
            89 => {
                term.clear_scrollback();
                // Nothing is left above the screen.
                assert_eq!(term.lines().start, term.viewport_top());
            }
            90..=94 => {
                let damage = term.take_damage();
                let rows: Vec<u16> = damage.rows().collect();
                assert_eq!(damage.is_empty(), rows.is_empty());
                assert!(rows.windows(2).all(|pair| pair[0] < pair[1]));
                assert!(rows.iter().all(|&row| row < term.size().rows));
                assert!(term.take_damage().is_empty());
            }
            95..=96 => {
                assert!(term.take_replies().len() <= 1024);
                assert!(term.take_replies().is_empty());
            }
            _ => {
                let function_key = Key::F(rng.next() as u8);
                let key = rng.pick(&[
                    Key::Char('a'),
                    Key::Char('世'),
                    Key::Enter,
                    Key::Up,
                    Key::Home,
                    Key::Delete,
                    function_key,
                ]);
                let mods = Mods::from_bits_truncate(rng.next() as u8);
                term.encode_key(key, mods);
                term.encode_paste("pasted\r\ntext \x1b[201~");
                assert_mouse_reported_sanely(&term, random_mouse_event(&mut rng));
                let focus = term.encode_focus(rng.below(2) == 0);
                assert!(focus.is_empty() || focus == b"\x1b[I" || focus == b"\x1b[O");
                term.take_bell();
            }
        }
        assert_drawable(&term);
        assert_rows_are_lines(&term);
    }
}

#[test]
fn random_output_never_panics_at_any_size() {
    let sizes = [
        (1, 1),
        (1, 5),
        (5, 1),
        (2, 2),
        (3, 2),
        (2, 3),
        (0, 0),
        (7, 3),
        (80, 24),
    ];
    for (index, (cols, rows)) in sizes.into_iter().enumerate() {
        for (seed, scrollback) in [(1, 0), (2, 1), (3, 7), (4, 50), (5, 10_000)] {
            let seed = seed * 1000 + index as u64;
            torture(seed, Size::new(cols, rows), scrollback, 250);
        }
    }
}

#[test]
fn random_bytes_never_panic() {
    for (seed, (cols, rows)) in [(11, (1, 1)), (12, (2, 1)), (13, (80, 24))] {
        let mut rng = Lcg(seed);
        let mut term = term(cols, rows);
        for _ in 0..300 {
            let bytes: Vec<u8> = (0..200).map(|_| rng.next() as u8).collect();
            term.advance(&bytes);
            assert_drawable(&term);
        }
    }
}

#[test]
fn extreme_parameters_are_survived() {
    let hostile: &[&[u8]] = &[
        b"\x1b[99999999999999999999;99999999999999999999H",
        b"\x1b[65535A\x1b[65535B\x1b[65535C\x1b[65535D\x1b[65535E\x1b[65535F\x1b[65535G",
        b"\x1b[65535@\x1b[65535P\x1b[65535X\x1b[65535L\x1b[65535M\x1b[65535S\x1b[65535T",
        b"x\x1b[65535b\x1b[65535I\x1b[65535Z\x1b[65535d\x1b[65535;65535r\x1b[0;0r\x1b[65535;1r",
        b"\x1b[1;2;3;4;5;6;7;8;9;10;11;12;13;14;15;16;17;18;19;20;21;22;23;24;25;26;27;28;29;30;31;32;33;34;35m",
        b"\x1b[38;2;999;999;999m\x1b[38;5;99999m\x1b[38:2:1:2:3:4:5:6:7:8m\x1b[::::::m\x1b[;;;;;;m",
        b"\x1b[!!!!!!!!!!p\x1b[?????h\x1b[ \x1b[ q\x1b[65535 q",
        b"\x1b[?1049h\x1b[?1049h\x1b[?1047l\x1b[?47h\x1b[?1049l\x1b[?1049l\x1b8\x1b8\x1b[u",
        b"\x1b[?6h\x1b[65535;65535H\x1b[6n\x1b[?6l\x1b[2;1r\x1b[?6h\x1b[6n",
        "\x1b[4h世世世世世世世世世世\x1b[4l\x1b[?7l世世世世世世世世世世\x1b[?7h".as_bytes(),
        b"\x1b[3g\t\t\t\t\x1b[Z\x1b[Z\x1bH\x1bH\x1b[g\x1b[g",
        b"\x1b]2;\x1b]2;\x1b]2;title\x07\x1b]\x07\x1b];\x07\x1b];;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;\x07",
        b"\x1bP\x1bP\x1bPq#0;2;0;0;0\x1b\\\x1b^\x1b_\x1bX\x1b\\",
        b"\xff\xfe\xfd\xc0\x80\xe0\x80\x80\xf8\x88\x80\x80\x80\xed\xa0\x80\xf4\x90\x80\x80",
        b"\x1bc\x1bc\x1b[!p\x1b#8\x1b#3\x1b%G\x1b%@\x1b=\x1b>\x1bN\x1bO\x1bZ",
    ];
    for (cols, rows) in [(1, 1), (2, 1), (1, 2), (3, 3), (80, 24)] {
        let mut term = term(cols, rows);
        for _ in 0..3 {
            for sequence in hostile {
                term.advance(sequence);
                assert_drawable(&term);
                term.resize(Size::new(cols + 1, rows));
                term.advance(sequence);
                term.resize(Size::new(cols, rows));
                assert_drawable(&term);
            }
        }
        assert!(term.take_replies().len() <= 1024);
    }
}

/// A size at which a little output already wraps and scrolls.
fn random_small_size(rng: &mut Lcg) -> Size {
    Size::new(1 + rng.below(12) as u16, 1 + rng.below(6) as u16)
}

#[test]
fn a_number_never_comes_to_mean_another_line() {
    for seed in 0..60 {
        let mut rng = Lcg(seed);
        let size = random_small_size(&mut rng);
        let mut term = Terminal::with_scrollback(size, rng.pick(&[0, 1, 5, 40]));
        // The lines seen in scrollback, where nothing writes to them any
        // more, by number.
        let mut seen: BTreeMap<u64, Vec<Cell>> = BTreeMap::new();
        let mut oldest = 0;

        for step in 0..400 {
            match rng.below(10) {
                0 => {
                    let size = random_small_size(&mut rng);
                    if size.cols != term.size().cols {
                        // A new width cuts or pads every line.
                        seen.clear();
                    }
                    term.resize(size);
                }
                1 => term.scroll_viewport(rng.below(21) as i32 - 10),
                _ => {
                    let len = 1 + rng.below(80) as usize;
                    term.advance(&random_output(&mut rng, len));
                }
            }

            let held = term.lines();
            assert!(held.start >= oldest, "seed {seed}, step {step}");
            oldest = held.start;
            // The rows of the live screen can still change, and so can the
            // lines that a taller screen took back from scrollback.
            let screen_top = held.end - u64::from(term.size().rows);
            seen.retain(|line, _| (held.start..screen_top).contains(line));
            for line in held.start..screen_top {
                let cells = term.line(line);
                let known = seen.entry(line).or_insert_with(|| cells.to_vec());
                assert_eq!(*known, *cells, "line {line}, seed {seed}, step {step}");
            }
        }
    }
}

#[test]
fn a_line_is_the_same_in_scrollback_as_it_was_on_the_screen() {
    let mut scrolled_off = 0;
    for seed in 0..30 {
        let mut rng = Lcg(seed);
        let size = random_small_size(&mut rng);
        let mut term = Terminal::with_scrollback(size, rng.pick(&[1, 5, 40, 1000]));
        // Fed a byte at a time. A byte that makes lines scroll off does
        // nothing else to their cells, unless it is one that first ends a
        // character on the cursor's row.
        for (step, byte) in random_output(&mut rng, 3000).into_iter().enumerate() {
            let before = term.lines();
            let screen_top = before.end - u64::from(size.rows);
            let cursor_line = screen_top + u64::from(term.cursor().row);
            let on_screen: Vec<Vec<Cell>> = (screen_top..before.end)
                .map(|line| term.line(line).into_owned())
                .collect();

            term.advance(&[byte]);

            // The lines that were on the screen and are in scrollback now.
            // Their numbers show it: none is ever used again.
            let after = term.lines();
            let now_above = after.end - u64::from(size.rows);
            for line in screen_top.max(after.start)..now_above.min(before.end) {
                if line != cursor_line {
                    let cells = &on_screen[(line - screen_top) as usize];
                    assert_eq!(*term.line(line), *cells, "seed {seed}, step {step}");
                    scrolled_off += 1;
                }
            }
        }
    }
    // The comparison above compared something.
    assert!(scrolled_off > 1000, "{scrolled_off} lines scrolled off");
}

/// Appends something that prints and never goes back over what is printed:
/// text of both widths in every kind of look, blank stretches, line breaks,
/// tabs, and lines erased to their ends.
///
/// A row that scrolls into view takes on the background colour of the
/// moment, which a row that was there from the start does not have. So a
/// background colour is only used for what is sure not to make the screen
/// scroll: a word that fits in the `room` that the cursor's row has left,
/// and an erasure.
fn random_print(rng: &mut Lcg, room: u16, out: &mut Vec<u8>) {
    let background = rng.pick(&["44", "103", "48;5;17", "48;2;200;100;0"]);
    match rng.below(20) {
        0..=6 => {
            for _ in 0..=rng.below(9) {
                out.push(b'a' + rng.below(26) as u8);
            }
        }
        7 => {
            let (word, width) = rng.pick(&[("on", 2), ("世界", 4), ("a b", 3), (" ", 1)]);
            if width <= room {
                out.extend_from_slice(format!("\x1b[{background}m{word}\x1b[49m").as_bytes());
            }
        }
        8..=9 => out.extend_from_slice(&b"        "[..=rng.below(8) as usize]),
        10..=11 => {
            let c = rng.pick(&['世', '界', 'é', '│', '😀']);
            out.extend_from_slice(c.encode_utf8(&mut [0; 4]).as_bytes());
        }
        12..=15 => {
            let look = rng.pick(&[
                "0",
                "1",
                "2;3",
                "4",
                "7",
                "8;9",
                "22;24",
                "31",
                "92",
                "39",
                "38;5;200",
                "38;2;1;2;3",
            ]);
            out.extend_from_slice(format!("\x1b[{look}m").as_bytes());
        }
        16..=17 => out.extend_from_slice(b"\r\n"),
        18 => out.extend_from_slice(b"\x1b[K"),
        19 if rng.below(2) == 0 => {
            out.extend_from_slice(format!("\x1b[{background}m\x1b[K\x1b[49m").as_bytes());
        }
        _ => out.push(b'\t'),
    }
}

/// Checks that the lines `short` holds, of those numbered below `printed`,
/// are the lines of the same numbers on `tall`: cell for cell, as text and
/// to a search, and on the rows of a viewport moved over them.
fn assert_same_lines(short: &mut Terminal, tall: &Terminal, printed: u64, rng: &mut Lcg) {
    let held = short.lines();
    assert!(held.start < printed && printed <= held.end, "{held:?}");
    for line in held.start..printed {
        assert_eq!(short.line(line), tall.line(line), "line {line}");
        assert_eq!(
            short.line_wrapped(line),
            tall.line_wrapped(line),
            "line {line}"
        );
    }

    let point = |rng: &mut Lcg| {
        let line = held.start + u64::from(rng.below((printed - held.start) as u32));
        Point::new(line, rng.below(30) as u16)
    };
    let everything = Span {
        start: Point::new(held.start, 0),
        end: Point::new(printed - 1, u16::MAX),
    };
    let text = tall.text(everything);
    assert_eq!(short.text(everything), text);
    let chars: Vec<char> = text.chars().collect();
    for _ in 0..20 {
        let (start, end) = (point(rng), point(rng));
        let span = Span { start, end };
        assert_eq!(short.text(span), tall.text(span), "{span:?}");

        // Something that is there, mostly, from any of these lines on.
        let from = rng.below(chars.len().max(1) as u32) as usize;
        let needle: String = chars.iter().skip(from).take(1 + from % 3).collect();
        let lines = start.line.min(end.line)..start.line.max(end.line) + 1;
        assert_eq!(
            short.find(&needle, lines.clone()),
            tall.find(&needle, lines.clone()),
            "{needle:?} on {lines:?}"
        );
    }

    for _ in 0..5 {
        short.scroll_viewport(rng.below(400) as i32 - 200);
        let top = short.viewport_top();
        for row in 0..short.size().rows {
            let line = top + u64::from(row);
            if line < printed {
                assert_eq!(short.row(row), &*tall.line(line), "line {line}");
                assert_eq!(short.row_wrapped(row), tall.line_wrapped(line));
            }
        }
    }
    short.scroll_to_bottom();
}

#[test]
fn what_scrolled_off_reads_as_it_does_on_a_screen_tall_enough_to_keep_it() {
    // How many rows the tall screen has, and how many of them are printed
    // on before and after its width changes.
    const TALL: u16 = 240;
    let filled = [150, 190, 220];

    for seed in 0..24 {
        let mut rng = Lcg(seed);
        let cols = 2 + rng.below(22) as u16;
        let rows = 1 + rng.below(5) as u16;
        let scrollback = rng.pick(&[3, 40, 300, 10_000]);
        // The same output for both, and nothing ever leaves the tall one.
        let mut tall = Terminal::with_scrollback(Size::new(cols, TALL), 0);
        let mut short = Terminal::with_scrollback(Size::new(cols, rows), scrollback);

        // First at one width, then narrower, so that lines are cut, then
        // wider than at first.
        let widths = [cols, 1 + rng.below(u32::from(cols)) as u16, cols + 4];
        for (width, until) in widths.into_iter().zip(filled) {
            tall.resize(Size::new(width, TALL));
            short.resize(Size::new(width, rows));
            let printed = u64::from(tall.cursor().row) + 1;
            assert_same_lines(&mut short, &tall, printed, &mut rng);

            let mut output = Vec::new();
            while tall.cursor().row < until {
                output.clear();
                let room = width - 1 - tall.cursor().col;
                random_print(&mut rng, room, &mut output);
                tall.advance(&output);
                short.advance(&output);
            }
            assert_eq!(tall.lines(), 0..u64::from(TALL), "seed {seed}");
            let printed = u64::from(tall.cursor().row) + 1;
            assert_same_lines(&mut short, &tall, printed, &mut rng);
        }
    }
}

/// The text of every line held, put together from the cells a line at a
/// time.
fn text_from_cells(term: &Terminal) -> String {
    let held = term.lines();
    let mut text = String::new();
    for line in held.clone() {
        let cells = term.line(line);
        let row: String = cells
            .iter()
            .filter(|cell| !cell.attrs.contains(Attrs::WIDE_SPACER))
            .map(|cell| cell.ch)
            .collect();
        if term.line_wrapped(line) {
            text.push_str(&row);
        } else {
            text.push_str(row.trim_end_matches(' '));
            if line + 1 < held.end {
                text.push('\n');
            }
        }
    }
    text
}

#[test]
fn the_text_is_what_the_cells_hold_whatever_the_output() {
    for seed in 0..40 {
        let mut rng = Lcg(seed);
        let mut term = Terminal::with_scrollback(random_small_size(&mut rng), 30);

        for step in 0..150 {
            if rng.below(8) == 0 {
                term.resize(random_small_size(&mut rng));
            } else {
                let len = 1 + rng.below(80) as usize;
                term.advance(&random_output(&mut rng, len));
            }

            let everything = term.text(Span {
                start: Point::new(0, 0),
                end: Point::new(u64::MAX, u16::MAX),
            });
            assert_eq!(
                everything,
                text_from_cells(&term),
                "seed {seed}, step {step}"
            );

            // Any span, also one that reaches outside what is held, reads a
            // part of that text, and the same part in either direction.
            let held = term.lines();
            let mut point = || {
                let line = held.start.saturating_sub(2) + u64::from(rng.below(40));
                Point::new(line, rng.below(15) as u16)
            };
            let (start, end) = (point(), point());
            let part = term.text(Span { start, end });
            assert_eq!(
                part,
                term.text(Span {
                    start: end,
                    end: start
                })
            );
            assert!(
                everything.contains(&part),
                "{start:?} to {end:?}, seed {seed}, step {step}"
            );
        }
    }
}

/// A character with its first and its last cell.
type Placed = (char, Point, Point);

/// The text from line `first` on as a search sees it, put together from the
/// cells a line at a time: the characters between one line break and the
/// next, for every such stretch.
fn stretches_from_cells(term: &Terminal, first: u64) -> Vec<Vec<Placed>> {
    let spacer = |cell: &Cell| cell.attrs.contains(Attrs::WIDE_SPACER);
    let mut stretches: Vec<Vec<Placed>> = vec![Vec::new()];
    for line in first..term.lines().end {
        let (cells, wrapped) = (term.line(line), term.line_wrapped(line));
        let len = if wrapped {
            cells.len()
        } else {
            let last = cells
                .iter()
                .rposition(|cell| cell.ch != ' ' || spacer(cell));
            last.map_or(0, |last| last + 1)
        };
        let stretch = stretches.last_mut().unwrap();
        for (col, cell) in cells[..len].iter().enumerate() {
            let at = Point::new(line, col as u16);
            if spacer(cell) {
                stretch.last_mut().unwrap().2 = at;
            } else {
                stretch.push((cell.ch, at, at));
            }
        }
        if !wrapped {
            stretches.push(Vec::new());
        }
    }
    stretches
}

/// Where `needle` is found by trying every place in turn, among the places
/// that start before line `end`.
fn found_by_trying(stretches: &[Vec<Placed>], needle: &str, end: u64) -> Vec<Span> {
    let needle: Vec<char> = needle.chars().collect();
    let ignore_case = !needle.iter().any(|ch| ch.is_uppercase());
    let same = |a: char, b: char| a == b || (ignore_case && a.to_lowercase().eq(b.to_lowercase()));
    let mut found = Vec::new();
    for stretch in stretches {
        let mut at = 0;
        while at + needle.len() <= stretch.len() && stretch[at].1.line < end {
            let here = &stretch[at..at + needle.len()];
            if here
                .iter()
                .zip(&needle)
                .all(|(placed, &ch)| same(placed.0, ch))
            {
                found.push(Span {
                    start: here[0].1,
                    end: here[needle.len() - 1].2,
                });
                at += needle.len();
            } else {
                at += 1;
            }
        }
    }
    found
}

#[test]
fn a_search_finds_what_trying_every_place_finds() {
    let mut occurrences = 0;
    for seed in 0..40 {
        let mut rng = Lcg(seed);
        let mut term = Terminal::with_scrollback(random_small_size(&mut rng), 30);

        for step in 0..150 {
            if rng.below(8) == 0 {
                term.resize(random_small_size(&mut rng));
            } else {
                let len = 1 + rng.below(80) as usize;
                term.advance(&random_output(&mut rng, len));
            }

            // Mostly a needle that is there, taken from the text itself and
            // now and then across a line break, in its own case or in lower
            // case.
            let everything: Vec<char> = term
                .text(Span {
                    start: Point::new(0, 0),
                    end: Point::new(u64::MAX, u16::MAX),
                })
                .chars()
                .collect();
            let len = 1 + rng.below(4) as usize;
            let needle: String = if everything.is_empty() || rng.below(6) == 0 {
                (0..len)
                    .map(|_| (0x20 + rng.below(0x5f) as u8) as char)
                    .collect()
            } else {
                let start = rng.below(everything.len() as u32) as usize;
                let end = (start + len).min(everything.len());
                everything[start..end].iter().collect()
            };
            let needle = if rng.below(2) == 0 {
                needle.to_lowercase()
            } else {
                needle
            };

            // On any lines, also ones that are not held.
            let held = term.lines();
            let from = held.start.saturating_sub(2) + u64::from(rng.below(40));
            let lines = from..from + u64::from(rng.below(40));

            let found = term.find(&needle, lines.clone());
            let stretches = stretches_from_cells(&term, from.max(held.start));
            assert_eq!(
                found,
                found_by_trying(&stretches, &needle, lines.end),
                "{needle:?} on {lines:?} of {held:?}, seed {seed}, step {step}"
            );
            for &span in &found {
                assert_eq!(term.text(span).to_lowercase(), needle.to_lowercase());
            }
            occurrences += found.len();
            assert_eq!(term.find("", lines), []);
        }
    }
    // The comparison above compared something.
    assert!(occurrences > 1000, "{occurrences} found");
}

/// How much scrollback the terminals compared below keep.
const HISTORY: usize = 60;

/// Everything about a terminal that can be observed from outside.
#[derive(Debug, PartialEq)]
struct Snapshot {
    /// The viewport, a screenful at a time from the live screen back to the
    /// oldest line: each row's cells and whether it is wrapped.
    views: Vec<Vec<(Vec<Cell>, bool)>>,
    cursor: Cursor,
    title: String,
    working_directory: Option<String>,
    progress: Option<Progress>,
    bell: bool,
    replies: Vec<u8>,
    /// What an arrow key and a paste send, which shows two of the modes.
    input: Vec<u8>,
    /// What the mouse and focus send for events of every kind, which shows
    /// the modes that are about them, and what the wheel is to do.
    mouse: Vec<Vec<u8>>,
    alternate_screen: bool,
    alternate_scroll: bool,
}

fn snapshot(term: &mut Terminal) -> Snapshot {
    let rows = term.size().rows;
    term.scroll_to_bottom();
    let cursor = term.cursor();
    let mut views = Vec::new();
    for _ in 0..=HISTORY / usize::from(rows) + 1 {
        let view = (0..rows)
            .map(|row| (term.row(row).to_vec(), term.row_wrapped(row)))
            .collect();
        views.push(view);
        term.scroll_viewport(rows.into());
    }
    term.scroll_to_bottom();

    let mut input = term.encode_key(Key::Up, Mods::empty());
    input.extend(term.encode_paste("x"));
    let mut rng = Lcg(5);
    let mut mouse: Vec<Vec<u8>> = (0..16)
        .map(|_| term.encode_mouse(random_mouse_event(&mut rng)))
        .collect();
    mouse.push(term.encode_focus(true));
    mouse.push(term.encode_focus(false));
    Snapshot {
        views,
        cursor,
        title: term.title().to_string(),
        working_directory: term.working_directory().map(str::to_string),
        progress: term.progress(),
        bell: term.take_bell(),
        replies: term.take_replies(),
        input,
        mouse,
        alternate_screen: term.is_alternate_screen(),
        alternate_scroll: term.alternate_scroll(),
    }
}

/// Output that brings to light state a snapshot cannot see directly: the
/// pen, the tab stops, the character sets, the scroll region, the saved
/// cursor and the modes that only show when something is printed.
const PROBE: &[u8] = b"\x1b[6nq\tw\x1b[K\n\x1b[6nsome text long enough to reach the edge\x1b[6n\x1b8!\x1b[6n\x1b[99;1H\n\x1b[6n";

/// Feeds `stream` to a new terminal in pieces whose lengths `piece` gives,
/// and returns what the terminal looks like afterwards and again after the
/// probe.
fn result_of(stream: &[u8], size: Size, mut piece: impl FnMut() -> usize) -> (Snapshot, Snapshot) {
    let mut term = Terminal::with_scrollback(size, HISTORY);
    let mut rest = stream;
    while !rest.is_empty() {
        let (head, tail) = rest.split_at(piece().clamp(1, rest.len()));
        term.advance(head);
        rest = tail;
    }
    let before = snapshot(&mut term);
    term.advance(PROBE);
    (before, snapshot(&mut term))
}

/// Checks that `stream` gives the same terminal however it is cut up.
fn assert_cut_independent(stream: &[u8], size: Size, seed: u64) {
    let whole = result_of(stream, size, || usize::MAX);
    let byte_by_byte = result_of(stream, size, || 1);
    assert_eq!(whole, byte_by_byte, "byte by byte, seed {seed}");

    let mut rng = Lcg(seed);
    let ragged = result_of(stream, size, || 1 + rng.below(9) as usize);
    assert_eq!(whole, ragged, "in ragged pieces, seed {seed}");
}

/// A session that uses a bit of everything.
const SESSION: &str = concat!(
    "\x1b]0;sample \u{2014} session\x07",
    "plain text, then a line break\r\n",
    "\x1b[1;31mbold red\x1b[0m \x1b[38;5;200mpalette\x1b[m ",
    "\x1b[38;2;10;20;30;48:2::1:2:3mdirect\x1b[m\r\n",
    "wide: 世界 and narrow: héllo ✓ and combining e\u{301}\r\n",
    "tabs\there\tand\tthere\r\n",
    "\x1b[5;10Hplaced\x1b[2A\x1b[3Dup\x1b[B\x1b[10Gcolumn\x1b[E\x1b[2Fline\r\n",
    "0123456789012345678901234567890123456789 wraps around the edge\r\n",
    "\x1b[2;4r\x1b[4;1Hregion\n\n\nscrolls\x1bM\x1bM\x1bM\x1bMback\x1b[r",
    "\x1b[8;1Hinsert\x1b[3G\x1b[2@\x1b[P\x1b[4h+\x1b[4l\x1b[L\x1b[2M\x1b[3X\x1b[1K\x1b[K",
    "\x1b7\x1b[?6h\x1b[2;2Horigin\x1b[?6l\x1b8",
    "\x1b(0lqqk\x1b(B \x0eso\x0f \x1b)0\x0ex\x0f",
    "\x1b[?1049h\x1b[2J\x1b[Halternate screen\x1b[6n\x1b[?1049l",
    "\x1b[5n\x1b[c\x1b[?25l\x1b[?25h\x1b[?1h\x1b[?2004h\x1b[5 q",
    "\x1b]7;file://pc/home/me%20x/caf%C3%A9\x07\x1b]9;4;2;40\x1b\\\x07",
    "\x1b[?1002h\x1b[?1006h\x1b[?1004h\x1b[?1007l",
    "\x1bP1$r0m\x1b\\\x1b]2;final title\x1b\\\x1b[3g\x1bH",
    "a\x1b[5b\x1b[2S\x1b[T\x1b[J\x1b[1J\x1b[H",
    "line 1\r\nline 2\r\nline 3\r\nline 4\r\nline 5\r\nline 6\r\nline 7\r\nline 8\r\n",
    "line 9\r\nline 10\r\nline 11\r\nline 12\r\n\x1b[44mthe end 世",
);

#[test]
fn a_session_gives_the_same_result_however_it_is_cut() {
    let size = Size::new(40, 10);
    assert_cut_independent(SESSION.as_bytes(), size, 7);

    // The session did what it was written to do, so the comparison above
    // compared something.
    let (after, _) = result_of(SESSION.as_bytes(), size, || 1);
    assert_eq!(after.title, "final title");
    assert_eq!(after.replies, b"\x1b[1;17R\x1b[0n\x1b[?6c");
    assert_eq!(after.input, b"\x1bOA\x1b[200~x\x1b[201~");
    assert_eq!(after.cursor.shape, crate::CursorShape::Bar);
    assert!(after.cursor.blinking);
    assert_eq!(after.working_directory.as_deref(), Some("/home/me x/café"));
    assert_eq!(
        after
            .progress
            .map(|progress| (progress.state, progress.percent)),
        Some((crate::ProgressState::Error, 40))
    );
    assert!(after.bell);
    assert!(!after.alternate_screen);
    assert!(!after.alternate_scroll);
    // The mouse is told of with the SGR form and the focus is reported.
    assert!(after.mouse.iter().any(|sent| sent.starts_with(b"\x1b[<")));
    assert_eq!(after.mouse[16], b"\x1b[I");
    assert_eq!(after.mouse[17], b"\x1b[O");
    let text = |view: &[(Vec<Cell>, bool)], row: usize| -> String {
        let cells = view[row].0.iter();
        let text: String = cells
            .filter(|cell| !cell.attrs.contains(Attrs::WIDE_SPACER))
            .map(|cell| cell.ch)
            .collect();
        text.trim_end().to_string()
    };
    assert_eq!(text(&after.views[0], 9), "the end 世");
    assert_eq!(text(&after.views[0], 8), "line 12");
    // Five lines have scrolled off, so one screenful back ends on row 4 of
    // the live screen with the newest of them just above the middle.
    assert_eq!(text(&after.views[1], 9), "line 8");
    assert_eq!(text(&after.views[1], 4), "line 3");
}

#[test]
fn random_output_gives_the_same_result_however_it_is_cut() {
    for seed in 0..40 {
        let mut rng = Lcg(seed);
        let stream = random_output(&mut rng, 3000);
        let size = Size::new(1 + rng.below(30) as u16, 1 + rng.below(12) as u16);
        assert_cut_independent(&stream, size, seed);
    }
}
