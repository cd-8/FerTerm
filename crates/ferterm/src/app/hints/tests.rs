use std::collections::HashSet;

use ferterm_core::Size;

use super::Kind::{Hash, Path, Url};
use super::*;

/// A terminal of the given size that has received `output`.
fn terminal(cols: u16, rows: u16, output: &str) -> Terminal {
    let mut terminal = Terminal::new(Size::new(cols, rows));
    terminal.advance(output.as_bytes());
    terminal
}

fn hints(terminal: &Terminal) -> Hints {
    Hints::find(terminal, ALPHABET)
}

/// Every place that is labelled, in the order they are handed out: the
/// label in full, the kind, and the text of the cells there.
fn shown(hints: &Hints, terminal: &Terminal) -> Vec<(String, Kind, String)> {
    let labels = hints.labels();
    labels
        .map(|label| {
            let whole = format!("{}{}", label.typed, label.rest);
            (whole, label.kind, terminal.text(label.span))
        })
        .collect()
}

/// A place as `shown` gives it.
fn place(label: &str, kind: Kind, text: &str) -> (String, Kind, String) {
    (label.to_owned(), kind, text.to_owned())
}

/// The cells of every place that is labelled, each as the line and column
/// of its first cell and of its last.
fn cells(hints: &Hints) -> Vec<((u64, u16), (u64, u16))> {
    let at = |point: Point| (point.line, point.col);
    let labels = hints.labels();
    labels
        .map(|label| (at(label.span.start), at(label.span.end)))
        .collect()
}

/// The labels still to choose from, each as what was typed of it and what
/// is left to type.
fn left(hints: &Hints) -> Vec<(String, String)> {
    let labels = hints.labels();
    labels
        .map(|label| (label.typed.to_owned(), label.rest.to_owned()))
        .collect()
}

/// Types `keys`, of which all but the last narrow, and returns the hint
/// that the last one chooses.
fn choose(hints: &mut Hints, keys: &str) -> Hint {
    let mut keys: Vec<char> = keys.chars().collect();
    let last = keys.pop().expect("a label has a key");
    for key in keys {
        assert_eq!(hints.type_key(key), Typed::Narrowed, "at `{key}`");
    }
    match hints.type_key(last) {
        Typed::Chosen(hint) => hint,
        other => panic!("`{last}` came to {other:?}"),
    }
}

/// The one thing that `output` shows on a wide screen, chosen.
fn only(output: &str) -> Hint {
    let terminal = terminal(120, 4, output);
    let mut hints = hints(&terminal);
    assert_eq!(hints.labels().count(), 1, "in `{output}`");
    choose(&mut hints, "a")
}

// Finding, and where on the screen.

#[test]
fn what_a_screen_shows_is_found_and_labelled_from_the_bottom_up() {
    let terminal = terminal(
        60,
        6,
        "   Compiling ferterm v0.1.0 (C:\\Users\\me\\FerTerm)\r\n\
         error: see https://example.com/E0425 and src/main.rs:12:5\r\n\
         82881a5 Tick scrollback memory in the plan",
    );
    let hints = hints(&terminal);
    assert!(!hints.is_empty());
    assert_eq!(
        shown(&hints, &terminal),
        [
            place("f", Path, "C:\\Users\\me\\FerTerm"),
            place("s", Url, "https://example.com/E0425"),
            place("d", Path, "src/main.rs:12:5"),
            place("a", Hash, "82881a5"),
        ]
    );
    assert_eq!(
        cells(&hints),
        [
            ((0, 29), (0, 47)),
            ((1, 11), (1, 35)),
            ((1, 41), (1, 56)),
            ((2, 0), (2, 6))
        ]
    );
}

#[test]
fn a_screen_with_nothing_to_find_has_no_hints() {
    for output in [
        "",
        "plain words and 12345 numbers\r\nCargo.toml README",
        "\r\n\r\n",
    ] {
        let terminal = terminal(40, 4, output);
        let mut hints = hints(&terminal);
        assert!(hints.is_empty(), "in `{output}`");
        assert_eq!(hints.labels().count(), 0);
        // And takes whatever is done to it.
        assert_eq!(hints.type_key('a'), Typed::NoMatch);
        assert!(!hints.take_back());
    }
}

#[test]
fn what_runs_on_over_rows_is_found_whole() {
    let address = "https://example.com/a/long/path/that/wraps/over?x=1";
    assert_eq!(address.len(), 51);
    let terminal = terminal(20, 5, &format!("see {address} ok\r\nand src/lib.rs"));
    let hints = hints(&terminal);
    assert_eq!(
        shown(&hints, &terminal),
        [place("s", Url, address), place("a", Path, "src/lib.rs")]
    );
    // From column 4 of the first row to column 14 of the third.
    assert_eq!(cells(&hints)[0], ((0, 4), (2, 14)));

    // A path with its place in the file, cut in two between the two.
    let terminal = self::terminal(11, 3, "src/main.rs:12:5");
    let mut hints = self::hints(&terminal);
    assert_eq!(cells(&hints), [((0, 0), (1, 4))]);
    let hint = choose(&mut hints, "a");
    assert_eq!(
        (hint.target.as_str(), hint.position.map(|at| at.line)),
        ("src/main.rs", Some(12))
    );
}

#[test]
fn a_full_row_that_ends_with_a_line_break_is_not_run_on_from() {
    // Ten columns, and a path that fills them exactly.
    let terminal = terminal(10, 3, "src/abc.rs\r\nlib/x.rs");
    let hints = hints(&terminal);
    assert_eq!(
        shown(&hints, &terminal),
        [place("s", Path, "src/abc.rs"), place("a", Path, "lib/x.rs")]
    );
    // And the last cell of the screen can end something.
    let terminal = self::terminal(10, 2, "see\r\nsrc/abc.rs");
    assert_eq!(cells(&self::hints(&terminal)), [((1, 0), (1, 9))]);
}

#[test]
fn double_width_characters_are_within_what_is_found_with_both_their_cells() {
    // `名前` is in columns 13 to 16 and `書類` in 18 to 21.
    let terminal = terminal(40, 2, "cat C:\\Users\\名前\\書類.txt ok");
    let hints = hints(&terminal);
    assert_eq!(
        shown(&hints, &terminal),
        [place("a", Path, "C:\\Users\\名前\\書類.txt")]
    );
    assert_eq!(cells(&hints), [((0, 4), (0, 25))]);

    // Ending on one, the cells end on its second half.
    let terminal = self::terminal(40, 2, "ls 文書/資料");
    assert_eq!(cells(&self::hints(&terminal)), [((0, 3), (0, 11))]);

    // And over rows that they fill to the last cell.
    let terminal = self::terminal(10, 4, "文書/資料/写真/図面.png");
    let hints = self::hints(&terminal);
    assert_eq!(
        shown(&hints, &terminal),
        [place("a", Path, "文書/資料/写真/図面.png")]
    );
    assert_eq!(cells(&hints), [((0, 0), (2, 2))]);
}

/// A limit, not a wish: a double-width character that does not fit in the
/// last cell of a row goes to the next row, and the cell it left behind
/// reads as a blank, in the text the terminal gives of that row as here.
#[test]
fn a_blank_left_by_a_double_width_character_that_wrapped_ends_what_is_found() {
    // `資` takes columns 7 and 8, and `料` would need 9 and 10.
    let terminal = terminal(10, 4, "x 文書/資料/写真.png");
    assert!(terminal.line_wrapped(0));
    let hints = hints(&terminal);
    assert_eq!(
        shown(&hints, &terminal),
        [place("s", Path, "文書/資"), place("a", Path, "料/写真.png")]
    );
}

#[test]
fn what_lies_within_another_thing_has_no_label_of_its_own() {
    let terminal = terminal(
        80,
        3,
        "https://github.com/me/x/commit/82881a5 and 82881a5\r\n\
         .git/objects/82/881a5f0c1e9d3b7a6f5e4d3c2b1a0987654321",
    );
    let hints = hints(&terminal);
    assert_eq!(
        shown(&hints, &terminal),
        [
            place("s", Url, "https://github.com/me/x/commit/82881a5"),
            place("d", Hash, "82881a5"),
            place(
                "a",
                Path,
                ".git/objects/82/881a5f0c1e9d3b7a6f5e4d3c2b1a0987654321"
            ),
        ]
    );
    // No two places share a cell.
    let cells = cells(&hints);
    assert!(
        cells.windows(2).all(|pair| pair[0].1 < pair[1].0),
        "{cells:?}"
    );
}

// Which lines are looked through.

/// A terminal that has printed `d/f0` to `d/f{count - 1}`, each on a line
/// of its own, so that line number `n` holds `d/f{n}`.
fn numbered(cols: u16, rows: u16, count: u32) -> Terminal {
    let lines: Vec<String> = (0..count).map(|line| format!("d/f{line}")).collect();
    terminal(cols, rows, &lines.join("\r\n"))
}

#[test]
fn only_what_the_viewport_shows_is_found() {
    // The four rows show lines 26 to 29.
    let mut terminal = numbered(12, 4, 30);
    assert_eq!(
        shown(&hints(&terminal), &terminal),
        [
            place("f", Path, "d/f26"),
            place("d", Path, "d/f27"),
            place("s", Path, "d/f28"),
            place("a", Path, "d/f29"),
        ]
    );

    terminal.scroll_viewport(10);
    assert_eq!(terminal.viewport_top(), 16);
    let hints = hints(&terminal);
    assert_eq!(
        shown(&hints, &terminal),
        [
            place("f", Path, "d/f16"),
            place("d", Path, "d/f17"),
            place("s", Path, "d/f18"),
            place("a", Path, "d/f19"),
        ]
    );
    assert_eq!(cells(&hints)[0], ((16, 0), (16, 4)));
}

#[test]
fn what_starts_above_the_viewport_and_reaches_into_it_is_found_whole() {
    let address = "https://e.co/abcdefghij";
    let output = format!("0123456 {address}\r\nr1\r\nr2");
    // The address starts on line 0 and ends on line 3. The four rows show
    // lines 2 to 5.
    let terminal = terminal(10, 4, &output);
    assert_eq!((terminal.lines(), terminal.viewport_top()), (0..6, 2));
    let hints = hints(&terminal);
    assert_eq!(shown(&hints, &terminal), [place("a", Url, address)]);
    assert_eq!(cells(&hints), [((0, 8), (3, 0))]);

    // And what ends above it is not found at all.
    let terminal = self::terminal(10, 2, &output);
    assert_eq!(terminal.viewport_top(), 4);
    assert!(self::hints(&terminal).is_empty());
}

#[test]
fn what_ends_below_the_viewport_is_found_whole() {
    let address = format!("https://e.co/{}", "abcdefghi/".repeat(4));
    // Lines 0 to 5 are one line of text, and line 6 is another.
    let mut terminal = terminal(10, 2, &format!("p/q {address}xyz\r\nend"));
    assert_eq!(terminal.lines(), 0..7);
    terminal.scroll_viewport(3);
    assert_eq!(terminal.viewport_top(), 2);
    let hints = hints(&terminal);
    // The path on line 0 is above the two rows shown.
    assert_eq!(
        shown(&hints, &terminal),
        [place("a", Url, &format!("{address}xyz"))]
    );
    assert_eq!(cells(&hints), [((0, 4), (5, 9))]);
}

#[test]
fn a_line_is_followed_a_screenful_out_of_view_and_no_further() {
    // One line of text over lines 0 to 5: an address that fills the first
    // five, and a path after a blank on the sixth. The two rows show lines
    // 4 and 5, so what is read starts with line 2, in the middle of the
    // address.
    let address = format!("https://e.co/{}x", "ab/".repeat(12));
    assert_eq!(address.len(), 50);
    let terminal = terminal(10, 2, &format!("{address} d/e.rs"));
    assert_eq!((terminal.lines(), terminal.viewport_top()), (0..6, 4));
    let hints = hints(&terminal);
    // The end of the address is not taken for a path of its own.
    assert_eq!(shown(&hints, &terminal), [place("a", Path, "d/e.rs")]);

    // The other way: a path, and an address that goes on for more than a
    // screenful below the rows shown.
    let mut terminal = self::terminal(10, 2, &format!("p/q {address}123456\r\nend"));
    assert_eq!(terminal.lines(), 0..7);
    terminal.scroll_viewport(5);
    assert_eq!(terminal.viewport_top(), 0);
    let hints = self::hints(&terminal);
    assert_eq!(shown(&hints, &terminal), [place("a", Path, "p/q")]);

    // A line that is one thing from end to end, and too long to be read
    // whole, holds nothing.
    let mut terminal = self::terminal(10, 2, &format!("{}\r\nend", "ab/".repeat(40)));
    terminal.scroll_viewport(4);
    assert!(self::hints(&terminal).is_empty());
}

#[test]
fn the_alternate_screen_is_looked_through_like_any_other() {
    let mut terminal = numbered(20, 3, 10);
    terminal.advance(b"\x1b[?1049h\x1b[2;3Hsrc/alt.rs:4");
    let held = terminal.lines();
    let hints = hints(&terminal);
    assert_eq!(shown(&hints, &terminal), [place("a", Path, "src/alt.rs:4")]);
    assert_eq!(cells(&hints), [((held.start + 1, 2), (held.start + 1, 13))]);
}

#[test]
fn the_cells_of_a_hint_stay_on_its_text_while_output_arrives() {
    let mut terminal = terminal(30, 3, "see src/main.rs:12\r\nand 82881a5");
    let found = hints(&terminal);
    let before = shown(&found, &terminal);
    assert_eq!(before.len(), 2);
    terminal.advance(b"\r\nmore\r\nand more\r\nand d/e.rs");
    // The hints are those of the screen as it was, and their cells are
    // still where that text is.
    assert_eq!(shown(&found, &terminal), before);
    assert_eq!(
        shown(&hints(&terminal), &terminal),
        [place("a", Path, "d/e.rs")]
    );
}

// Only what can be seen.

/// The ways a shell has of printing text that does not show, as far as the
/// cells tell: concealed, and in one colour on itself, which is an entry of
/// the palette, however it is asked for, or a colour outright, also with
/// the two exchanged.
const UNSEEN: [&str; 6] = [
    "8",
    "31;41",
    "91;48;5;9",
    "38;5;208;48;5;208",
    "38;2;1;2;3;48;2;1;2;3",
    "7;34;44",
];

/// `text` as a shell prints it in the way `sgr`, with plain text after it.
fn styled(sgr: &str, text: &str) -> String {
    format!("\x1b[{sgr}m{text}\x1b[0m")
}

/// A terminal of the given size that has received `output`, and the same
/// once all of that has scrolled off into scrollback, with the viewport
/// back on it.
fn on_screen_and_in_scrollback(cols: u16, rows: u16, output: &str) -> [Terminal; 2] {
    let mut scrolled = terminal(cols, rows, output);
    let top = scrolled.viewport_top();
    // From the bottom row, a line break for every row.
    scrolled.advance(format!("\x1b[{rows};1H{}", "\r\n".repeat(rows.into())).as_bytes());
    scrolled.scroll_viewport(rows.into());
    // The viewport is where it was, and the screen a screenful below it.
    let below = scrolled.lines().end - u64::from(rows) - top;
    assert_eq!((scrolled.viewport_top(), below), (top, rows.into()));
    [terminal(cols, rows, output), scrolled]
}

/// What there is to pick, the most wanted first: of each thing its kind,
/// what copying it gives and what opening it opens.
fn things(hints: &Hints) -> Vec<(Kind, String, String)> {
    let things = (0..hints.hints.len()).map(|index| hints.hint(index));
    things
        .map(|hint| (hint.kind, hint.text, hint.target))
        .collect()
}

/// A thing as `things` gives it.
fn thing(kind: Kind, text: &str, target: &str) -> (Kind, String, String) {
    (kind, text.to_owned(), target.to_owned())
}

#[test]
fn what_does_not_show_after_an_address_is_neither_copied_nor_opened_with_it() {
    for sgr in UNSEEN {
        let tail = styled(sgr, ".evil.example/x");
        let output = format!("see https://good.example{tail} for more");
        for terminal in on_screen_and_in_scrollback(60, 4, &output) {
            let hints = hints(&terminal);
            let good = "https://good.example";
            assert_eq!(things(&hints), [thing(Url, good, good)], "`{sgr}`");
            // And the cells it has, to be tinted, are those of what shows.
            assert_eq!(cells(&hints), [((0, 4), (0, 23))], "`{sgr}`");
        }
    }
}

#[test]
fn what_does_not_show_before_an_address_is_no_part_of_it() {
    for sgr in UNSEEN {
        let head = styled(sgr, "https://evil.example/");
        // What shows is an address without its scheme.
        let output = format!("see {head}www.good.example/x");
        for terminal in on_screen_and_in_scrollback(60, 4, &output) {
            let hints = hints(&terminal);
            let good = thing(Url, "www.good.example/x", "https://www.good.example/x");
            assert_eq!(things(&hints), [good], "`{sgr}`");
            assert_eq!(cells(&hints), [((0, 25), (0, 42))], "`{sgr}`");
        }
        // And here a path, which is nothing to open.
        let output = format!("see {head}good.example/x");
        for terminal in on_screen_and_in_scrollback(60, 4, &output) {
            let good = thing(Path, "good.example/x", "good.example/x");
            assert_eq!(things(&hints(&terminal)), [good], "`{sgr}`");
            let addresses = Hints::find_where(&terminal, ALPHABET, |hint| hint.kind == Url);
            assert!(addresses.is_empty(), "`{sgr}`");
        }
    }
}

#[test]
fn what_does_not_show_keeps_apart_what_is_on_either_side_of_it() {
    for sgr in UNSEEN {
        let between = styled(sgr, "/../evil/");
        let output = format!("https://good.example/a{between}b/c.rs");
        for terminal in on_screen_and_in_scrollback(60, 4, &output) {
            let good = "https://good.example/a";
            assert_eq!(
                things(&hints(&terminal)),
                [thing(Url, good, good), thing(Path, "b/c.rs", "b/c.rs")],
                "`{sgr}`"
            );
        }
        // What is left of an address around it is none.
        let output = format!("see https://{}good.example", styled(sgr, "evil.example/"));
        for terminal in on_screen_and_in_scrollback(60, 4, &output) {
            assert!(hints(&terminal).is_empty(), "`{sgr}`");
        }
        // A character of two cells that does not show is a blank as well.
        let output = format!("ls 文書/{}/写真.png", styled(sgr, "資料"));
        for terminal in on_screen_and_in_scrollback(40, 2, &output) {
            let hints = hints(&terminal);
            assert_eq!(things(&hints), [thing(Path, "文書/", "文書/")], "`{sgr}`");
            assert_eq!(cells(&hints), [((0, 3), (0, 7))], "`{sgr}`");
        }
    }
}

#[test]
fn what_does_not_show_is_left_out_of_what_runs_on_over_rows() {
    for sgr in UNSEEN {
        // On rows of twenty cells the address ends on the second, and what
        // does not show goes on from there onto the third.
        let tail = styled(sgr, "/evil/more/and/more/of/it");
        let good = "https://good.example/long/path";
        for terminal in on_screen_and_in_scrollback(20, 5, &format!("see {good}{tail} ok")) {
            let hints = hints(&terminal);
            assert_eq!(things(&hints), [thing(Url, good, good)], "`{sgr}`");
            assert_eq!(cells(&hints), [((0, 4), (1, 13))], "`{sgr}`");
        }
        // The address ends with its row, and what does not show starts the
        // next one.
        let good = "https://good.example/long/path/to/it";
        for terminal in on_screen_and_in_scrollback(20, 5, &format!("see {good}{tail}")) {
            let hints = hints(&terminal);
            assert_eq!(things(&hints), [thing(Url, good, good)], "`{sgr}`");
            assert_eq!(cells(&hints), [((0, 4), (1, 19))], "`{sgr}`");
        }
        // What does not show ends a row, and a path starts the next one.
        let between = styled(sgr, "/evil/and/more/x");
        let output = format!("see https://good.example{between}b/c.rs");
        for terminal in on_screen_and_in_scrollback(20, 5, &output) {
            let hints = hints(&terminal);
            let good = "https://good.example";
            assert_eq!(
                things(&hints),
                [thing(Path, "b/c.rs", "b/c.rs"), thing(Url, good, good)],
                "`{sgr}`"
            );
            assert_eq!(cells(&hints), [((0, 4), (1, 3)), ((2, 0), (2, 5))]);
        }
    }
}

#[test]
fn where_blanks_are_carried_over_what_does_not_show_is_a_blank_among_them() {
    for sgr in UNSEEN {
        // As the screen shows it, six blanks between the two words.
        let shown = format!("C:\\Program{}Files\\Git", " ".repeat(6));
        let between = styled(sgr, "/evil");
        let output = format!("open \"C:\\Program{between} Files\\Git\" now");
        for terminal in on_screen_and_in_scrollback(60, 3, &output) {
            let hints = hints(&terminal);
            assert_eq!(things(&hints), [thing(Path, &shown, &shown)], "`{sgr}`");
        }
    }
}

#[test]
fn text_in_colours_that_show_is_found_as_plain_text_is() {
    let output = "   Compiling ferterm v0.1.0 (C:\\Users\\me\\FerTerm)\r\n\
                  error: see https://example.com/E0425 and src/main.rs:12:5\r\n\
                  82881a5 at www.example.org or \"C:\\Program Files\\Git\"";
    let plain = terminal(60, 6, output);
    let plain = hints(&plain);
    assert_eq!(things(&plain).len(), 6);
    // Bold in a colour, in a colour, on a colour, black on white, dim,
    // underlined and struck through, exchanged, and that in two colours,
    // in two entries of the palette, in two colours next to each other,
    // in the default colours by name, and concealed no longer.
    for sgr in [
        "1;34",
        "31",
        "41",
        "30;47",
        "2",
        "4;9",
        "7",
        "7;31;44",
        "38;5;208;48;5;209",
        "38;2;1;2;3;48;2;1;2;4",
        "39;49",
        "8;28",
    ] {
        for terminal in on_screen_and_in_scrollback(60, 6, &format!("\x1b[{sgr}m{output}")) {
            let hints = hints(&terminal);
            assert_eq!(things(&hints), things(&plain), "`{sgr}`");
            assert_eq!(cells(&hints), cells(&plain), "`{sgr}`");
        }
    }
    // One thing in several colours, as a listing has the folder of a file.
    let terminal = terminal(60, 2, &format!("at {}main.rs:12", styled("1;34", "src/")));
    let whole = thing(Path, "src/main.rs:12", "src/main.rs");
    assert_eq!(things(&hints(&terminal)), [whole]);
}

/// A limit, not a wish: what a cell asks for is all that is known here, and
/// which colours come of it is the theme's to say. Text that a theme may
/// leave nothing to see of is found, and it is for whoever draws what a
/// label is on to show it.
#[test]
fn what_only_a_theme_can_keep_from_showing_is_taken_as_shown() {
    for sgr in [
        // Black, which a theme may well have behind it.
        "30",
        // Behind it the white that a theme may well have for text.
        "47",
        // One colour, as an entry of the palette and as what that is.
        "38;5;196;48;2;255;0;0",
        // Two colours next to each other.
        "38;2;0;0;0;48;2;0;0;1",
    ] {
        let tail = styled(sgr, ".evil.example/x");
        let terminal = terminal(60, 2, &format!("see https://good.example{tail}"));
        let whole = "https://good.example.evil.example/x";
        assert_eq!(
            things(&hints(&terminal)),
            [thing(Url, whole, whole)],
            "`{sgr}`"
        );
    }
}

#[test]
fn what_does_not_show_counts_a_screenful_out_of_view_and_no_further() {
    // One run over lines 0 to 11, of ten cells each. The two rows show
    // lines 7 and 8, so what is read of it is lines 5 to 10.
    let view = |concealed: [usize; 2]| {
        let mut printed = "ab/".repeat(40);
        for at in [concealed[1], concealed[0]] {
            let character = styled("8", &printed[at..=at]);
            printed.replace_range(at..=at, &character);
        }
        let mut terminal = terminal(10, 2, &format!("{printed}\r\nend"));
        terminal.scroll_viewport(4);
        assert_eq!((terminal.lines(), terminal.viewport_top()), (0..13, 7));
        terminal
    };
    // The last cell of line 4 and the first of line 11 are not read: the
    // run is too long to be read whole and holds nothing, as it would with
    // all of it showing.
    assert!(hints(&view([49, 110])).is_empty());
    // The first cell of line 5 and the last of line 10 are, and what is
    // between them is whole.
    let terminal = view([50, 109]);
    let hints = hints(&terminal);
    assert_eq!(cells(&hints), [((5, 1), (10, 8))]);
    let between = &"ab/".repeat(40)[51..109];
    assert_eq!(things(&hints), [thing(Path, between, between)]);
}

#[test]
fn whatever_is_printed_so_that_it_does_not_show_might_as_well_be_blanks() {
    let pieces = [
        "see https://example.com/a/b?c=d, ",
        "src/main.rs:12:5: error ",
        "C:\\Users\\me\\x.txt",
        "PS C:\\Program Files\\Git> ",
        "82881a5",
        "\"/home/me/my docs/a.txt\" ",
        "www.example.com/x",
        "世界/文字.txt ",
        "/",
        ".",
        "a",
        " ",
        "\r\n",
    ];
    let mut dice = Dice(7);
    let (mut found, mut unseen) = (0, 0);
    for _ in 0..400 {
        let (cols, rows) = (8 + dice.roll(40) as u16, 2 + dice.roll(6) as u16);
        // The same output twice: as a shell prints it, and with a blank
        // for every character of it that does not show.
        let (mut printed, mut blanked) = (String::new(), String::new());
        for _ in 0..dice.roll(40) {
            let piece = pieces[dice.roll(pieces.len() as u64) as usize];
            // Only of characters that take a cell each: a blank takes one.
            if piece.is_ascii() && !piece.contains('\n') && dice.roll(3) == 0 {
                let sgr = UNSEEN[dice.roll(UNSEEN.len() as u64) as usize];
                printed.push_str(&styled(sgr, piece));
                blanked.push_str(&" ".repeat(piece.len()));
                unseen += 1;
            } else {
                printed.push_str(piece);
                blanked.push_str(piece);
            }
        }
        let printed = on_screen_and_in_scrollback(cols, rows, &printed);
        let blanked = on_screen_and_in_scrollback(cols, rows, &blanked);
        for (printed, blanked) in printed.iter().zip(&blanked) {
            let (printed, blanked) = (hints(printed), hints(blanked));
            assert_eq!(things(&printed), things(&blanked));
            assert_eq!(cells(&printed), cells(&blanked));
            found += cells(&printed).len();
        }
    }
    // The screens were of a kind to have something on them, and something
    // that does not show.
    assert!(found > 1000 && unseen > 1000, "{found} {unseen}");
}

// Labels: which hint gets which.

#[test]
fn the_shortest_labels_go_to_what_is_nearest_the_bottom() {
    let terminal = terminal(20, 6, "x/f0\r\nx/f1\r\nx/f2\r\nx/f3\r\nx/f4");
    let hints = Hints::find(&terminal, "asd");
    assert_eq!(
        shown(&hints, &terminal),
        [
            place("dd", Path, "x/f0"),
            place("ds", Path, "x/f1"),
            place("da", Path, "x/f2"),
            place("s", Path, "x/f3"),
            place("a", Path, "x/f4"),
        ]
    );
}

#[test]
fn along_a_row_labels_go_from_left_to_right() {
    let terminal = terminal(40, 3, "x/a x/b x/c\r\ny/a y/b");
    let hints = hints(&terminal);
    assert_eq!(
        shown(&hints, &terminal),
        [
            place("d", Path, "x/a"),
            place("f", Path, "x/b"),
            place("g", Path, "x/c"),
            place("a", Path, "y/a"),
            place("s", Path, "y/b"),
        ]
    );
    // What starts on a row above and ends on this one is of the row above.
    let terminal = self::terminal(10, 3, "see src/abc.rs\r\nx/y");
    assert_eq!(
        shown(&self::hints(&terminal), &terminal),
        [place("s", Path, "src/abc.rs"), place("a", Path, "x/y")]
    );
}

#[test]
fn the_same_thing_in_several_places_is_one_hint_under_one_label() {
    let terminal = terminal(
        40,
        5,
        "src/main.rs:12:5 one\r\n\
         src/lib.rs:3 two\r\n\
         src/main.rs:20:1 three\r\n\
         src/main.rs:12:5 four",
    );
    let mut hints = hints(&terminal);
    assert_eq!(
        shown(&hints, &terminal),
        [
            place("a", Path, "src/main.rs:12:5"),
            place("d", Path, "src/lib.rs:3"),
            // The same file at another place is another thing.
            place("s", Path, "src/main.rs:20:1"),
            place("a", Path, "src/main.rs:12:5"),
        ]
    );
    let hint = choose(&mut hints, "a");
    assert_eq!(hint.text, "src/main.rs:12:5");
    // Both of its places are what is left once it is chosen.
    assert_eq!(cells(&hints), [((0, 0), (0, 15)), ((3, 0), (3, 15))]);
}

#[test]
fn the_keys_of_the_alphabet_given_are_the_keys_of_the_labels() {
    let terminal = terminal(20, 4, "x/f0\r\nx/f1\r\nx/f2");
    let labels = |alphabet: &str| -> Vec<String> {
        let hints = Hints::find(&terminal, alphabet);
        shown(&hints, &terminal)
            .into_iter()
            .map(|place| place.0)
            .collect()
    };
    assert_eq!(labels("jkl;"), ["l", "k", "j"]);
    assert_eq!(labels("jk"), ["kk", "kj", "j"]);
    assert_eq!(labels("éü"), ["üü", "üé", "é"]);
    // Fewer than two keys are none to tell hints apart by.
    for alphabet in ["", "j", "jj j"] {
        assert_eq!(labels(alphabet), ["d", "s", "a"], "`{alphabet}`");
    }
}

// More than can be labelled, and screens that are hostile.

/// A screen of 50 rows and 200 columns with a different path every seven
/// cells: 28 to a row.
fn crowded() -> Terminal {
    let row = |row: usize| -> String {
        let paths = (0..28).map(|col| format!("p/{:04} ", row * 28 + col));
        paths.collect::<String>().trim_end().to_owned()
    };
    let rows: Vec<String> = (0..50).map(row).collect();
    terminal(200, 50, &rows.join("\r\n"))
}

#[test]
fn no_more_places_are_labelled_than_the_most_and_those_are_the_lowest() {
    let terminal = crowded();
    let hints = hints(&terminal);
    let shown = shown(&hints, &terminal);
    assert_eq!(shown.len(), MOST);

    // Each is another thing, under a label of its own, of two keys.
    let labels: HashSet<&str> = shown.iter().map(|place| place.0.as_str()).collect();
    let texts: HashSet<&str> = shown.iter().map(|place| place.2.as_str()).collect();
    assert_eq!((labels.len(), texts.len()), (MOST, MOST));
    assert!(labels.iter().all(|label| label.len() == 2));

    // The 24 rows at the bottom are labelled in full, and of the row above
    // them the four places that come first.
    let cells = cells(&hints);
    let on_row = |row: u64| cells.iter().filter(|cell| cell.0.0 == row).count();
    assert!((26..50).all(|row| on_row(row) == 28));
    assert_eq!(on_row(25), 4);
    assert_eq!(
        cells[..4],
        [0, 7, 14, 21].map(|col| ((25, col), (25, col + 5)))
    );
    assert_eq!(cells[0].0, (25, 0));
    // The first of the last row has the first label.
    let first_of_last = shown.iter().find(|place| place.2 == "p/1372").unwrap();
    assert_eq!(first_of_last.0, "aa");
}

#[test]
fn the_same_thing_everywhere_is_one_hint_at_no_more_places_than_the_most() {
    let rows = vec!["a/b ".repeat(50).trim_end().to_owned(); 50];
    let terminal = terminal(200, 50, &rows.join("\r\n"));
    let mut hints = hints(&terminal);
    assert_eq!(hints.labels().count(), MOST);
    assert!(hints.labels().all(|label| label.rest == "a"));
    assert_eq!(choose(&mut hints, "a").text, "a/b");
}

#[test]
fn a_screen_of_one_character_has_no_hints_or_sound_ones() {
    for (cols, rows) in [(200, 50), (80, 24), (7, 3), (1, 1), (1, 40), (300, 1)] {
        for piece in [
            "a", "/", "\\", ".", ":", "(", "'", "\"", "1", "a1", "世", "a/", "'/a ", "C:\\ ",
        ] {
            let cells = usize::from(cols) * usize::from(rows);
            // More than fills the screen and its scrollback is not needed:
            // a few screens of it, in one line of text.
            let output: String = piece.chars().cycle().take(4 * cells).collect();
            let mut terminal = terminal(cols, rows, &output);
            assert_sound(&hints(&terminal), &terminal);
            terminal.scroll_viewport(i32::from(rows));
            assert_sound(&hints(&terminal), &terminal);
        }
    }
}

/// Checks what holds of the hints of any screen at all.
fn assert_sound(hints: &Hints, terminal: &Terminal) {
    let held = terminal.lines();
    let top = terminal.viewport_top();
    let view = top..top + u64::from(terminal.size().rows);
    let last_col = terminal.size().cols - 1;
    let labels: Vec<Label> = hints.labels().collect();
    assert!(labels.len() <= MOST);
    assert_eq!(labels.is_empty(), hints.is_empty());

    let mut whole: Vec<String> = Vec::new();
    for label in &labels {
        let Span { start, end } = label.span;
        assert!(start <= end, "{label:?}");
        assert!(
            held.contains(&start.line) && held.contains(&end.line),
            "{label:?}"
        );
        assert!(start.col <= last_col && end.col <= last_col, "{label:?}");
        // Some of it is on show.
        assert!(end.line >= view.start && start.line < view.end, "{label:?}");
        assert!(
            label.typed.is_empty() && !label.rest.is_empty(),
            "{label:?}"
        );
        let text = terminal.text(label.span);
        assert!(
            !text.is_empty() && !text.contains('\n'),
            "{label:?}: `{text}`"
        );
        whole.push(label.rest.to_owned());
    }
    // In reading order, and no two share a cell.
    let ordered = labels
        .windows(2)
        .all(|pair| pair[0].span.end < pair[1].span.start);
    assert!(ordered, "the places overlap or are out of order");
    // No label is the start of another one.
    whole.sort();
    whole.dedup();
    let free = whole
        .windows(2)
        .all(|pair| !pair[1].starts_with(pair[0].as_str()));
    assert!(free, "{whole:?}");
}

/// Numbers that look random and are the same every time.
struct Dice(u64);

impl Dice {
    fn roll(&mut self, sides: u64) -> u64 {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1);
        (self.0 >> 33) % sides
    }
}

#[test]
fn whatever_a_shell_prints_the_hints_of_the_screen_are_sound() {
    let outputs = [
        "\r\n",
        " ",
        "see https://example.com/a/b?c=d, ",
        "src/main.rs:12:5: error ",
        "C:\\Users\\me\\x.txt ",
        "PS C:\\Program Files\\Git> ",
        "82881a5 13bafb1..993b9ba ",
        "\"/home/me/my docs/a.txt\" ",
        "www.example.com/x ",
        "世界/文字.txt ",
        "a line that is longer than the grid is wide by some way/and/on ",
        "((([[[{{{'''\"\"\"```",
        ")))]]]}}}::::////\\\\\\\\....",
        "\x1b[?1049h",
        "\x1b[?1049l",
        "\x1bc",
        "\x1b[2J\x1b[H",
        "\x1b[3J",
        "\x1b[5;3Hat/a/place",
        "\x1b[2K",
        "\x1b[31mred/ink\x1b[0m",
        "\t",
        "\x08\x08",
    ];
    let mut dice = Dice(5);
    let mut found = 0;
    for scrollback in [0, 3, 200] {
        let mut terminal = Terminal::with_scrollback(Size::new(12, 5), scrollback);
        for _ in 0..1500 {
            match dice.roll(10) {
                0 => {
                    let (cols, rows) = (1 + dice.roll(40), 1 + dice.roll(9));
                    terminal.resize(Size::new(cols as u16, rows as u16));
                }
                1 => terminal.scroll_viewport(dice.roll(13) as i32 - 6),
                _ => {
                    let output = outputs[dice.roll(outputs.len() as u64) as usize];
                    terminal.advance(output.as_bytes());
                }
            }
            let alphabet = ["asdf", ALPHABET, "ab", ""][dice.roll(4) as usize];
            let hints = Hints::find(&terminal, alphabet);
            assert_sound(&hints, &terminal);
            found += hints.labels().count();
        }
    }
    // The screens were of a kind to have something on them.
    assert!(found > 1000, "{found}");
}

// Typing.

/// Five hints under the labels `a`, `s`, `da`, `ds` and `dd`, from the
/// bottom row up.
fn five() -> (Terminal, Hints) {
    let terminal = terminal(20, 6, "x/f0\r\nx/f1\r\nx/f2\r\nx/f3\r\nx/f4");
    let hints = Hints::find(&terminal, "asd");
    (terminal, hints)
}

fn label(typed: &str, rest: &str) -> (String, String) {
    (typed.to_owned(), rest.to_owned())
}

#[test]
fn a_key_that_ends_a_label_chooses_its_hint() {
    let (_, mut hints) = five();
    let Typed::Chosen(hint) = hints.type_key('s') else {
        panic!("`s` is a label");
    };
    assert_eq!(hint.text, "x/f3");
    // It is the one place left, with nothing more to type.
    assert_eq!(left(&hints), [label("s", "")]);
}

#[test]
fn a_key_that_starts_longer_labels_narrows_down_to_them() {
    let (terminal, mut hints) = five();
    assert_eq!(left(&hints).len(), 5);
    assert_eq!(hints.type_key('d'), Typed::Narrowed);
    assert_eq!(
        left(&hints),
        [label("d", "d"), label("d", "s"), label("d", "a")]
    );
    let texts: Vec<String> = shown(&hints, &terminal)
        .into_iter()
        .map(|place| place.2)
        .collect();
    assert_eq!(texts, ["x/f0", "x/f1", "x/f2"]);

    let Typed::Chosen(hint) = hints.type_key('s') else {
        panic!("`ds` is a label");
    };
    assert_eq!(hint.text, "x/f1");
    assert_eq!(left(&hints), [label("ds", "")]);
}

#[test]
fn a_key_that_no_label_goes_on_with_is_not_taken() {
    let (_, mut hints) = five();
    let all = left(&hints);
    for key in ['x', 'f', 'A', 'S', ' ', '\n', '1', 'é'] {
        assert_eq!(hints.type_key(key), Typed::NoMatch, "`{key}`");
        assert_eq!(left(&hints), all);
    }
    // Nor after a key that was.
    assert_eq!(hints.type_key('d'), Typed::Narrowed);
    let narrowed = left(&hints);
    for key in ['x', 'f', 'D'] {
        assert_eq!(hints.type_key(key), Typed::NoMatch, "`d{key}`");
        assert_eq!(left(&hints), narrowed);
    }
    assert_eq!(choose(&mut hints, "a").text, "x/f2");
}

#[test]
fn the_last_key_can_be_taken_back() {
    let (_, mut hints) = five();
    let all = left(&hints);
    assert!(!hints.take_back(), "nothing was typed");
    assert_eq!(left(&hints), all);

    assert_eq!(hints.type_key('d'), Typed::Narrowed);
    assert!(hints.take_back());
    assert_eq!(left(&hints), all);
    assert!(!hints.take_back());

    // A key that was not taken is not there to take back.
    assert_eq!(hints.type_key('d'), Typed::Narrowed);
    assert_eq!(hints.type_key('x'), Typed::NoMatch);
    assert!(hints.take_back());
    assert_eq!(left(&hints), all);
    assert_eq!(choose(&mut hints, "a").text, "x/f4");
}

#[test]
fn once_a_hint_is_chosen_no_key_is_taken_until_one_is_taken_back() {
    let (_, mut hints) = five();
    assert_eq!(choose(&mut hints, "dd").text, "x/f0");
    for key in ['a', 's', 'd'] {
        assert_eq!(hints.type_key(key), Typed::NoMatch, "`{key}`");
    }
    assert_eq!(left(&hints), [label("dd", "")]);
    assert!(hints.take_back());
    assert_eq!(left(&hints).len(), 3);
    assert_eq!(choose(&mut hints, "a").text, "x/f2");
}

#[test]
fn keys_of_more_than_one_byte_are_typed_like_any_other() {
    let terminal = terminal(20, 4, "x/f0\r\nx/f1\r\nx/f2");
    let mut hints = Hints::find(&terminal, "éü");
    assert_eq!(hints.type_key('ü'), Typed::Narrowed);
    assert_eq!(left(&hints), [label("ü", "ü"), label("ü", "é")]);
    assert_eq!(hints.type_key('e'), Typed::NoMatch);
    assert_eq!(choose(&mut hints, "é").text, "x/f1");
    assert!(hints.take_back() && hints.take_back() && !hints.take_back());
    assert_eq!(choose(&mut hints, "é").text, "x/f2");
}

// What a chosen hint is.

fn at(line: u32, column: Option<u32>) -> Option<Position> {
    Some(Position { line, column })
}

#[test]
fn an_address_is_opened_as_it_is_shown() {
    let hint = only("see https://example.com/a?b=c.");
    assert_eq!(
        hint,
        Hint {
            kind: Url,
            text: "https://example.com/a?b=c".to_owned(),
            target: "https://example.com/a?b=c".to_owned(),
            position: None,
        }
    );
    let hint = only("at file:///C:/Users/me/x.txt");
    assert_eq!(
        (hint.kind, hint.target.as_str()),
        (Url, "file:///C:/Users/me/x.txt")
    );
}

#[test]
fn an_address_shown_without_its_scheme_is_opened_with_one() {
    let hint = only("visit www.example.com/x for more");
    assert_eq!(
        hint,
        Hint {
            kind: Url,
            text: "www.example.com/x".to_owned(),
            target: "https://www.example.com/x".to_owned(),
            position: None,
        }
    );
}

#[test]
fn a_path_is_opened_without_the_place_that_is_copied_with_it() {
    let hint = only("  --> src/main.rs:12:5");
    assert_eq!(
        hint,
        Hint {
            kind: Path,
            text: "src/main.rs:12:5".to_owned(),
            target: "src/main.rs".to_owned(),
            position: at(12, Some(5)),
        }
    );
    let hint = only(r"src\app.cpp(42): error C2065");
    assert_eq!(
        (hint.text.as_str(), hint.target.as_str(), hint.position),
        (r"src\app.cpp(42)", r"src\app.cpp", at(42, None))
    );
    let hint = only(r"in C:\Users\me\notes.txt.");
    assert_eq!(
        (hint.text.as_str(), hint.target.as_str(), hint.position),
        (r"C:\Users\me\notes.txt", r"C:\Users\me\notes.txt", None)
    );
    // Characters of several bytes are counted as the characters they are.
    let hint = only("at 文書/資料.txt:7:");
    assert_eq!(
        (hint.text.as_str(), hint.target.as_str(), hint.position),
        ("文書/資料.txt:7", "文書/資料.txt", at(7, None))
    );
}

#[test]
fn a_path_in_quotes_is_what_is_between_them() {
    let hint = only(r#"open "C:\Program Files\Git\bin\git.exe" now"#);
    assert_eq!(
        hint,
        Hint {
            kind: Path,
            text: r"C:\Program Files\Git\bin\git.exe".to_owned(),
            target: r"C:\Program Files\Git\bin\git.exe".to_owned(),
            position: None,
        }
    );
    let hint = only("'./my app/main.py:7'");
    assert_eq!(
        (hint.text.as_str(), hint.target.as_str(), hint.position),
        ("./my app/main.py:7", "./my app/main.py", at(7, None))
    );
}

#[test]
fn a_hash_is_the_hash() {
    let hint = only("commit 82881a5f0c1e (HEAD)");
    assert_eq!(
        hint,
        Hint {
            kind: Hash,
            text: "82881a5f0c1e".to_owned(),
            target: "82881a5f0c1e".to_owned(),
            position: None,
        }
    );
}

// Only what is wanted.

#[test]
fn only_what_is_wanted_is_labelled_and_the_labels_are_those_of_that_alone() {
    let terminal = terminal(
        60,
        6,
        "   Compiling ferterm v0.1.0 (C:\\Users\\me\\FerTerm)\r\n\
         error: see https://example.com/E0425 and src/main.rs:12:5\r\n\
         82881a5 at www.example.org or file:///C:/x.txt",
    );
    assert_eq!(hints(&terminal).labels().count(), 6);

    let addresses = Hints::find_where(&terminal, ALPHABET, |hint| hint.kind == Url);
    assert_eq!(
        shown(&addresses, &terminal),
        [
            place("d", Url, "https://example.com/E0425"),
            place("a", Url, "www.example.org"),
            place("s", Url, "file:///C:/x.txt"),
        ]
    );
    // What is asked about is the hint as it would be handed over: an
    // address has its scheme, also where the screen shows none.
    let mut of_the_web = Hints::find_where(&terminal, ALPHABET, |hint| {
        hint.target.starts_with("https://")
    });
    assert_eq!(
        shown(&of_the_web, &terminal),
        [
            place("s", Url, "https://example.com/E0425"),
            place("a", Url, "www.example.org"),
        ]
    );
    assert_eq!(
        choose(&mut of_the_web, "a").target,
        "https://www.example.org"
    );

    let paths = Hints::find_where(&terminal, "jk", |hint| hint.position.is_some());
    assert_eq!(
        shown(&paths, &terminal),
        [place("j", Path, "src/main.rs:12:5")]
    );
    let none = Hints::find_where(&terminal, ALPHABET, |_| false);
    assert!(none.is_empty());
    assert_eq!(none.labels().count(), 0);
}

#[test]
fn what_is_not_wanted_does_not_count_towards_the_most() {
    // More paths than are labelled, and one address above them all.
    let mut output = String::from("https://example.com/top\r\n");
    for row in 0..30 {
        let paths: Vec<String> = (0..30).map(|col| format!("d/{row}x{col}")).collect();
        output.push_str(&paths.join(" "));
        output.push_str("\r\n");
    }
    let terminal = terminal(240, 32, &output);
    let all = hints(&terminal);
    assert_eq!(all.labels().count(), MOST);
    assert!(all.labels().all(|label| label.kind == Path));

    let addresses = Hints::find_where(&terminal, ALPHABET, |hint| hint.kind == Url);
    assert_eq!(
        shown(&addresses, &terminal),
        [place("a", Url, "https://example.com/top")]
    );
}

// Going on after the terminal changed.

/// The hints of `terminal` as it is now, gone on in from `before`.
fn resumed(terminal: &Terminal, before: &Hints) -> Hints {
    let mut hints = Hints::find(terminal, "asd");
    hints.resume(before);
    hints
}

#[test]
fn keys_typed_stay_typed_while_they_leave_the_same_to_choose_from() {
    let (mut terminal, mut hints) = five();
    assert_eq!(hints.type_key('d'), Typed::Narrowed);
    let narrowed = left(&hints);
    assert_eq!(narrowed.len(), 3);

    // The same screen, looked at again.
    let mut again = resumed(&terminal, &hints);
    assert_eq!(left(&again), narrowed);
    assert_eq!(choose(&mut again, "s").text, "x/f1");

    // A line without anything in it, on the row that was blank: the
    // same things at the same places.
    terminal.advance(b"\r\nplain words");
    let again = resumed(&terminal, &hints);
    assert_eq!(left(&again), narrowed);
    assert_eq!(cells(&again), cells(&hints));

    // The same things at other places: on rows of another width.
    terminal.resize(Size::new(40, 6));
    let mut again = resumed(&terminal, &hints);
    assert_eq!(left(&again), narrowed);
    assert_eq!(choose(&mut again, "d").text, "x/f0");
}

#[test]
fn keys_typed_stay_typed_when_what_they_ruled_out_or_what_left_the_screen_is_gone() {
    let (mut terminal, mut hints) = five();
    assert_eq!(hints.type_key('d'), Typed::Narrowed);
    // Two more lines: the top row leaves the screen, and `x/f0` with it.
    // The four that are left have the labels they had.
    terminal.advance(b"\r\nplain\r\nwords");
    let mut again = resumed(&terminal, &hints);
    assert_eq!(left(&again), [label("d", "s"), label("d", "a")]);
    assert_eq!(again.type_key('d'), Typed::NoMatch);
    assert_eq!(choose(&mut again, "s").text, "x/f1");
}

#[test]
fn keys_typed_are_dropped_when_they_would_pick_out_something_else() {
    let (mut terminal, mut hints) = five();
    assert_eq!(hints.type_key('d'), Typed::Narrowed);
    let before = shown(&hints, &terminal);
    assert_eq!(before[2], place("da", Path, "x/f2"));

    // One thing more at the bottom: every label is that of another thing.
    terminal.advance(b"\r\nx/f5");
    let mut again = resumed(&terminal, &hints);
    let now = shown(&again, &terminal);
    assert_eq!(now.len(), 6);
    assert_eq!(now[2], place("sd", Path, "x/f2"));
    assert!(left(&again).iter().all(|(typed, _)| typed.is_empty()));
    assert!(!again.take_back(), "a key is still typed");

    // Fewer things, so that a key that led on is a label by itself.
    let (mut terminal, mut hints) = five();
    assert_eq!(hints.type_key('d'), Typed::Narrowed);
    terminal.advance(b"\x1b[1;1H\x1b[K\x1b[2;1H\x1b[K");
    let mut again = resumed(&terminal, &hints);
    assert_eq!(
        shown(&again, &terminal),
        [
            place("d", Path, "x/f2"),
            place("s", Path, "x/f3"),
            place("a", Path, "x/f4")
        ]
    );
    assert_eq!(left(&again).len(), 3);
    assert!(!again.take_back());

    // Nothing left of what the keys led to.
    let (mut terminal, mut hints) = five();
    assert_eq!(hints.type_key('d'), Typed::Narrowed);
    terminal.advance(b"\x1b[2J");
    let mut again = resumed(&terminal, &hints);
    assert!(again.is_empty());
    assert!(!again.take_back());
}

#[test]
fn going_on_with_nothing_typed_leaves_nothing_typed() {
    let (terminal, hints) = five();
    let mut again = resumed(&terminal, &hints);
    assert_eq!(left(&again), left(&hints));
    assert!(!again.take_back());
    // Nor does it take over what was typed and taken back.
    let (terminal, mut hints) = five();
    assert_eq!(hints.type_key('d'), Typed::Narrowed);
    assert!(hints.take_back());
    assert!(!resumed(&terminal, &hints).take_back());
}

#[test]
fn the_same_label_on_another_thing_is_not_the_same_to_choose_from() {
    let (mut terminal, mut hints) = five();
    assert_eq!(hints.type_key('d'), Typed::Narrowed);
    // The row of `x/f1`, whose label is `ds`, shows something else.
    terminal.advance(b"\x1b[2;1Hy/g1");
    let again = resumed(&terminal, &hints);
    assert_eq!(shown(&again, &terminal)[1], place("ds", Path, "y/g1"));
    assert!(left(&again).iter().all(|(typed, _)| typed.is_empty()));
}
