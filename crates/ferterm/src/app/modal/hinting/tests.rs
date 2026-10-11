use ferterm_core::{Size, Terminal};

use super::*;
use crate::app::frame::HighlightKind::{Hinted, Label, LabelTyped};
use crate::app::frame::tests::{
    MARK, Screen, all, background, cell, draw, frame_of, highlight_color, mark_everything,
    repainted_rows, rows_rect,
};
use crate::app::hints::ALPHABET;
use crate::command::HintAction::{Copy, Open};

const NO_MODS: Mods = Mods::empty();

/// A terminal of the given size that has received `output`.
fn terminal(cols: u16, rows: u16, output: &str) -> Terminal {
    let mut terminal = Terminal::new(Size::new(cols, rows));
    terminal.advance(output.as_bytes());
    terminal
}

/// A screen with a path on its first row, an address and a path on its
/// second and a hash on its third: from the bottom up and along each row,
/// they get the labels `a`, `s`, `d` and `f`.
const BUILD: &str = "   Compiling ferterm v0.1.0 (C:\\Users\\me\\FerTerm)\r\n\
                     error: see https://example.com/E0425 and src/main.rs:12:5\r\n\
                     82881a5 Tick scrollback memory in the plan";

fn build() -> Terminal {
    terminal(60, 6, BUILD)
}

/// A screen of five paths, a row each, that an alphabet of three keys
/// labels `dd`, `ds`, `da`, `s` and `a` from the top row down.
fn five() -> Terminal {
    terminal(20, 6, "x/f0\r\nx/f1\r\nx/f2\r\nx/f3\r\nx/f4")
}

/// Hint mode over `terminal` with the alphabet `asd`.
fn hinting(action: HintAction, terminal: &Terminal) -> Hinting {
    Hinting::start(action, "asd", terminal).expect("something to label")
}

/// What hint mode shows over `terminal`, with nothing else shown there.
fn shown(hinting: &mut Hinting, terminal: &Terminal) -> Overlay {
    let mut overlay = Overlay::default();
    hinting.overlay(terminal, &mut overlay);
    overlay
}

/// The labels of an overlay, in the order of their rows: where the first
/// key of each is, as (column, row), and its keys.
fn labels(overlay: &Overlay) -> Vec<((u16, u16), String)> {
    let mut labels = Vec::new();
    for row in 0..200 {
        for (col, cells) in overlay.patches.on_row(row) {
            let keys = cells
                .iter()
                .filter(|cell| !cell.attrs.contains(Attrs::WIDE_SPACER));
            labels.push(((col, row), keys.map(|cell| cell.ch).collect()));
        }
    }
    labels
}

/// A label as `labels` gives it.
fn label(col: u16, row: u16, keys: &str) -> ((u16, u16), String) {
    ((col, row), keys.to_owned())
}

/// The runs of an overlay that are highlighted as `kind`, in the order
/// they are in: each as its row, its first column and its last.
fn runs(overlay: &Overlay, kind: HighlightKind) -> Vec<(u16, u16, u16)> {
    let of_kind = overlay.highlights.iter().filter(|run| run.kind == kind);
    of_kind
        .map(|run| (run.row, *run.cols.start(), *run.cols.end()))
        .collect()
}

/// Presses the keys that type `keys`, of which all but the last must leave
/// hint mode as it is, and returns what the last one came to.
fn press(hinting: &mut Hinting, keys: &str) -> Outcome {
    let mut keys: Vec<char> = keys.chars().collect();
    let last = keys.pop().expect("a key to press");
    for key in keys {
        assert_eq!(
            hinting.key(Key::Char(key), NO_MODS),
            Outcome::Stay,
            "`{key}`"
        );
    }
    hinting.key(Key::Char(last), NO_MODS)
}

fn clipboard() -> String {
    clipboard::get_text().unwrap()
}

// What is labelled, and where.

#[test]
fn every_address_path_and_hash_has_its_label_on_its_first_cell_and_is_tinted() {
    let terminal = build();
    let mut hinting = Hinting::start(Copy, ALPHABET, &terminal).unwrap();
    let overlay = shown(&mut hinting, &terminal);
    assert_eq!(
        labels(&overlay),
        [
            label(29, 0, "f"),
            label(11, 1, "s"),
            label(41, 1, "d"),
            label(0, 2, "a")
        ]
    );
    // Every key is still to type, and what a label is on is tinted from
    // its first cell to its last.
    assert_eq!(
        runs(&overlay, Label),
        [(0, 29, 29), (1, 11, 11), (1, 41, 41), (2, 0, 0)]
    );
    assert_eq!(runs(&overlay, LabelTyped), []);
    assert_eq!(
        runs(&overlay, Hinted),
        [(0, 29, 47), (1, 11, 35), (1, 41, 56), (2, 0, 6)]
    );
    assert_eq!(overlay.highlights.len(), 8);
    // Hint mode shows nothing else, and has no cursor of its own.
    assert_eq!((overlay.cursor, overlay.prompt), (None, None));
    assert!(overlay.notice.is_empty());
    assert!(!hinting.takes_text());
}

#[test]
fn what_hint_mode_shows_is_added_to_what_the_mode_beneath_it_shows() {
    let terminal = build();
    let mut hinting = hinting(Copy, &terminal);
    let selection = Highlight {
        row: 1,
        cols: 0..=59,
        kind: HighlightKind::Selection,
    };
    let mut overlay = Overlay {
        cursor: Some((3, 1)),
        highlights: vec![selection.clone()],
        ..Overlay::default()
    };
    hinting.overlay(&terminal, &mut overlay);
    assert_eq!(overlay.cursor, Some((3, 1)));
    assert_eq!(overlay.highlights[0], selection);
    assert_eq!(labels(&overlay).len(), 4);
}

#[test]
fn to_open_only_what_is_opened_has_a_label() {
    let output = "see https://example.com/E0425 or http://localhost:8080/x\r\n\
                  www.example.org file:///C:/Users/me/x.html C:\\Users\\me\\run.exe\r\n\
                  82881a5 src/main.rs:12 ./run.sh ftp://example.com/f";
    let terminal = terminal(70, 5, output);
    let mut copying = Hinting::start(Copy, ALPHABET, &terminal).unwrap();
    assert_eq!(labels(&shown(&mut copying, &terminal)).len(), 8);

    let mut opening = Hinting::start(Open, ALPHABET, &terminal).unwrap();
    let overlay = shown(&mut opening, &terminal);
    assert_eq!(
        labels(&overlay),
        [label(4, 0, "s"), label(33, 0, "d"), label(0, 1, "a")]
    );
    // Nothing else is tinted either.
    assert_eq!(
        runs(&overlay, Hinted),
        [(0, 4, 28), (0, 33, 55), (1, 0, 14)]
    );

    // An address that is too long to be opened can still be copied.
    let long = format!("https://example.com/{}", "\u{4e16}".repeat(700));
    assert!(!open::takes(&long));
    let terminal = self::terminal(80, 30, &long);
    assert!(Hinting::start(Copy, ALPHABET, &terminal).is_ok());
    assert!(Hinting::start(Open, ALPHABET, &terminal).is_err());
}

#[test]
fn where_nothing_can_be_labelled_there_is_no_hint_mode_and_the_user_is_told() {
    let nothing = terminal(40, 4, "plain words and 12345 numbers");
    let said = Hinting::start(Copy, ALPHABET, &nothing).err();
    assert_eq!(
        said,
        Some("Nothing to copy here: no address, path or hash is in view")
    );
    let said = Hinting::start(Open, ALPHABET, &nothing).err();
    assert_eq!(
        said,
        Some("Nothing to open here: no web address is in view")
    );

    // Paths and hashes are something to copy and nothing to open.
    let paths = terminal(40, 4, "src/main.rs:12 at 82881a5 file:///C:/x.txt");
    assert!(Hinting::start(Copy, ALPHABET, &paths).is_ok());
    let said = Hinting::start(Open, ALPHABET, &paths).err();
    assert_eq!(
        said,
        Some("Nothing to open here: no web address is in view")
    );
    assert_eq!(open::opened(), [] as [&str; 0]);
}

#[test]
fn a_label_is_made_of_the_keys_of_the_alphabet_it_is_given() {
    let terminal = five();
    let mut hinting = Hinting::start(Copy, "jk", &terminal).unwrap();
    let keys: Vec<String> = labels(&shown(&mut hinting, &terminal))
        .into_iter()
        .map(|(_, keys)| keys)
        .collect();
    assert_eq!(keys, ["kkk", "kkj", "kj", "jk", "jj"]);
    // An alphabet that is none stands for the built-in one.
    let mut hinting = Hinting::start(Copy, "x", &terminal).unwrap();
    assert_eq!(labels(&shown(&mut hinting, &terminal))[4].1, "a");
}

#[test]
fn what_starts_above_the_view_has_its_label_on_the_first_cell_of_the_top_row() {
    // An address over three rows of twenty, then lines that scroll its
    // first row out of view.
    let address = "https://example.com/a/long/path/that/wraps/over?x=1";
    let mut terminal = terminal(20, 4, &format!("see {address}\r\n\r\n\r\n"));
    assert_eq!(terminal.viewport_top(), 2);
    terminal.scroll_viewport(1);
    assert_eq!(terminal.viewport_top(), 1);
    let mut hinting = hinting(Copy, &terminal);
    let overlay = shown(&mut hinting, &terminal);
    assert_eq!(labels(&overlay), [label(0, 0, "a")]);
    // The rows of it that are in view are tinted, each as far as it goes.
    assert_eq!(runs(&overlay, Hinted), [(0, 0, 19), (1, 0, 14)]);
    assert_eq!(press(&mut hinting, "a"), Outcome::Leave);
    assert_eq!(clipboard(), address);
}

#[test]
fn what_runs_on_over_rows_is_tinted_on_each_and_labelled_on_the_first() {
    let address = "https://example.com/a/long/path/that/wraps/over?x=1";
    let terminal = terminal(20, 5, &format!("see {address} ok"));
    let mut hinting = hinting(Copy, &terminal);
    let overlay = shown(&mut hinting, &terminal);
    assert_eq!(labels(&overlay), [label(4, 0, "a")]);
    assert_eq!(runs(&overlay, Hinted), [(0, 4, 19), (1, 0, 19), (2, 0, 14)]);
}

#[test]
fn a_label_that_would_run_off_the_right_edge_is_moved_left_until_it_fits() {
    // Five paths, of which the top three have labels of two keys. The one
    // on the top row starts in the last column but one, and the one on
    // the second row in the last.
    let output = "\x1b[1;19Hx/\r\n\x1b[2;18H  x/f1\r\nx/f2\r\nx/f3\r\nx/f4";
    let terminal = terminal(20, 6, output);
    let mut hinting = hinting(Copy, &terminal);
    let overlay = shown(&mut hinting, &terminal);
    let labels = labels(&overlay);
    assert_eq!(labels.len(), 5, "{labels:?}");
    for ((col, _), keys) in &labels {
        assert!(usize::from(*col) + keys.len() <= 20, "{labels:?}");
    }
    assert_eq!(labels[1].0, (18, 1), "moved left by a cell");
    assert_eq!(runs(&overlay, Label)[1], (1, 18, 19));

    // In a pane narrower than a label there is a cell of it, in the one
    // column there is.
    let narrow = self::terminal(1, 12, "a/b\r\nc/d\r\ne/f");
    let mut hinting = Hinting::start(Copy, "jk", &narrow).unwrap();
    let overlay = shown(&mut hinting, &narrow);
    let places: Vec<(u16, u16)> = self::labels(&overlay)
        .into_iter()
        .map(|(place, _)| place)
        .collect();
    assert_eq!(places, [(0, 0), (0, 3), (0, 6)]);
    for row in [0, 3, 6] {
        let cells: Vec<usize> = overlay
            .patches
            .on_row(row)
            .map(|(_, cells)| cells.len())
            .collect();
        assert_eq!(cells, [1], "row {row}");
    }
}

/// The labels hint mode shows over `terminal`.
fn labels_of(hinting: &mut Hinting, terminal: &Terminal) -> Vec<((u16, u16), String)> {
    labels(&shown(hinting, terminal))
}

#[test]
fn keys_that_take_two_cells_are_labels_of_two_cells_a_key() {
    let terminal = five();
    let mut hinting = Hinting::start(Copy, "\u{4e16}\u{754c}", &terminal).unwrap();
    let overlay = shown(&mut hinting, &terminal);
    assert_eq!(labels(&overlay)[4], label(0, 4, "\u{4e16}\u{4e16}"));
    assert_eq!(runs(&overlay, Label)[4], (4, 0, 3));

    assert_eq!(press(&mut hinting, "\u{4e16}"), Outcome::Stay);
    let overlay = shown(&mut hinting, &terminal);
    assert_eq!(runs(&overlay, LabelTyped), [(3, 0, 1), (4, 0, 1)]);
    assert_eq!(runs(&overlay, Label), [(3, 2, 3), (4, 2, 3)]);
}

// The keys.

#[test]
fn a_key_narrows_the_labels_and_those_left_show_it_as_typed() {
    let terminal = five();
    let mut hinting = hinting(Copy, &terminal);
    let all = [
        label(0, 0, "dd"),
        label(0, 1, "ds"),
        label(0, 2, "da"),
        label(0, 3, "s"),
        label(0, 4, "a"),
    ];
    assert_eq!(labels_of(&mut hinting, &terminal), all);

    assert_eq!(press(&mut hinting, "d"), Outcome::Stay);
    let overlay = shown(&mut hinting, &terminal);
    // The labels that do not go on with it are gone, and so is the tint
    // of what they were on.
    assert_eq!(labels(&overlay), all[..3]);
    assert_eq!(
        runs(&overlay, LabelTyped),
        [(0, 0, 0), (1, 0, 0), (2, 0, 0)]
    );
    assert_eq!(runs(&overlay, Label), [(0, 1, 1), (1, 1, 1), (2, 1, 1)]);
    assert_eq!(runs(&overlay, Hinted), [(0, 0, 3), (1, 0, 3), (2, 0, 3)]);
    assert_eq!(clipboard(), "");
}

#[test]
fn the_last_key_of_a_label_copies_the_text_of_its_hint_and_nothing_else() {
    let terminal = build();
    for (key, text) in [
        ("a", "82881a5"),
        ("s", "https://example.com/E0425"),
        // With the place in the file, as the screen shows it.
        ("d", "src/main.rs:12:5"),
        ("f", "C:\\Users\\me\\FerTerm"),
    ] {
        let mut hinting = Hinting::start(Copy, ALPHABET, &terminal).unwrap();
        clipboard::set_text("before").unwrap();
        assert_eq!(press(&mut hinting, key), Outcome::Leave, "`{key}`");
        assert_eq!(clipboard(), text, "`{key}`");
    }
    // A label of two keys: the first copies nothing.
    let terminal = five();
    let mut hinting = hinting(Copy, &terminal);
    clipboard::set_text("before").unwrap();
    assert_eq!(press(&mut hinting, "d"), Outcome::Stay);
    assert_eq!(clipboard(), "before");
    assert_eq!(press(&mut hinting, "s"), Outcome::Leave);
    assert_eq!(clipboard(), "x/f1");
    // Copying opens nothing.
    assert_eq!(open::opened(), [] as [&str; 0]);
}

#[test]
fn the_last_key_of_a_label_opens_the_address_of_its_hint_and_nothing_else() {
    let output = "see https://example.com/E0425.\r\nor www.example.org/docs, or src/main.rs";
    let terminal = terminal(60, 4, output);
    clipboard::set_text("kept").unwrap();
    for (key, address) in [
        ("s", "https://example.com/E0425"),
        // With the scheme that the screen does not show.
        ("a", "https://www.example.org/docs"),
    ] {
        let mut hinting = hinting(Open, &terminal);
        assert_eq!(press(&mut hinting, key), Outcome::Leave, "`{key}`");
        assert_eq!(open::opened(), [address], "`{key}`");
    }
    // The path has no label, so its key does nothing.
    let mut hinting = hinting(Open, &terminal);
    assert_eq!(press(&mut hinting, "d"), Outcome::Stay);
    assert_eq!(open::opened(), [] as [&str; 0]);
    // Opening copies nothing.
    assert_eq!(clipboard(), "kept");
}

#[test]
fn a_key_that_no_label_goes_on_with_does_nothing() {
    let terminal = five();
    let mut hinting = hinting(Copy, &terminal);
    let before = shown(&mut hinting, &terminal);
    for key in ['x', 'f', ' ', '1', '/', '\u{e9}'] {
        assert_eq!(
            hinting.key(Key::Char(key), NO_MODS),
            Outcome::Stay,
            "`{key}`"
        );
        assert_eq!(shown(&mut hinting, &terminal), before, "`{key}`");
    }
    // Nor after a key that was taken, which stays typed.
    assert_eq!(press(&mut hinting, "d"), Outcome::Stay);
    let narrowed = shown(&mut hinting, &terminal);
    assert_eq!(press(&mut hinting, "x"), Outcome::Stay);
    assert_eq!(shown(&mut hinting, &terminal), narrowed);
    assert_eq!(press(&mut hinting, "a"), Outcome::Leave);
    assert_eq!(clipboard(), "x/f2");
}

#[test]
fn keys_that_are_not_characters_and_chords_do_nothing() {
    let terminal = five();
    let mut hinting = hinting(Copy, &terminal);
    let before = shown(&mut hinting, &terminal);
    let presses = [
        (Key::Enter, NO_MODS),
        (Key::Tab, NO_MODS),
        (Key::Up, NO_MODS),
        (Key::PageDown, NO_MODS),
        (Key::Delete, NO_MODS),
        (Key::F(1), NO_MODS),
        // The keys of labels, under the modifiers that make a chord.
        (Key::Char('a'), Mods::CTRL),
        (Key::Char('s'), Mods::ALT),
        (Key::Char('A'), Mods::CTRL | Mods::SHIFT),
        (Key::Char('d'), Mods::SUPER),
    ];
    for (key, mods) in presses {
        assert_eq!(hinting.key(key, mods), Outcome::Stay, "{key:?} {mods:?}");
        assert_eq!(shown(&mut hinting, &terminal), before, "{key:?} {mods:?}");
    }
    assert_eq!(clipboard(), "");
}

#[test]
fn a_key_in_the_other_case_is_a_key_of_a_label_where_the_one_typed_is_none() {
    // As with Caps Lock on.
    let terminal = five();
    let mut hinting = hinting(Copy, &terminal);
    assert_eq!(hinting.key(Key::Char('D'), Mods::SHIFT), Outcome::Stay);
    assert_eq!(labels_of(&mut hinting, &terminal).len(), 3);
    assert_eq!(hinting.key(Key::Char('S'), Mods::SHIFT), Outcome::Leave);
    assert_eq!(clipboard(), "x/f1");

    // An alphabet of capitals, typed small.
    let mut hinting = Hinting::start(Copy, "ASD", &terminal).unwrap();
    assert_eq!(press(&mut hinting, "a"), Outcome::Leave);
    assert_eq!(clipboard(), "x/f4");

    // Where both cases are keys, each is itself.
    let mut hinting = Hinting::start(Copy, "aA", &terminal).unwrap();
    let keys: Vec<String> = labels_of(&mut hinting, &terminal)
        .into_iter()
        .map(|(_, keys)| keys)
        .collect();
    assert_eq!(keys, ["AAA", "AAa", "Aa", "aA", "aa"]);
    assert_eq!(press(&mut hinting, "aA"), Outcome::Leave);
    assert_eq!(clipboard(), "x/f3");
}

#[test]
fn backspace_takes_a_key_back_and_leaves_when_there_is_none() {
    let terminal = five();
    let mut hinting = hinting(Copy, &terminal);
    let all = shown(&mut hinting, &terminal);
    assert_eq!(press(&mut hinting, "d"), Outcome::Stay);
    assert_eq!(hinting.key(Key::Backspace, NO_MODS), Outcome::Stay);
    assert_eq!(shown(&mut hinting, &terminal), all);
    // The key that was taken back is not typed: another one goes.
    assert_eq!(press(&mut hinting, "s"), Outcome::Leave);
    assert_eq!(clipboard(), "x/f3");

    let mut hinting = self::hinting(Copy, &terminal);
    assert_eq!(hinting.key(Key::Backspace, NO_MODS), Outcome::Leave);
    assert_eq!(clipboard(), "x/f3");
}

#[test]
fn escape_leaves_whatever_was_typed() {
    let terminal = five();
    let mut hinting = hinting(Copy, &terminal);
    assert_eq!(hinting.key(Key::Escape, NO_MODS), Outcome::Leave);
    let mut hinting = self::hinting(Copy, &terminal);
    assert_eq!(press(&mut hinting, "d"), Outcome::Stay);
    assert_eq!(hinting.key(Key::Escape, NO_MODS), Outcome::Leave);
    assert_eq!(clipboard(), "");
    assert_eq!(open::opened(), [] as [&str; 0]);
}

#[test]
fn text_that_is_not_a_key_press_is_not_a_key_of_a_label() {
    let terminal = five();
    let mut hinting = hinting(Copy, &terminal);
    let before = shown(&mut hinting, &terminal);
    for text in ["a", "d", "ds", "x/f1", "\u{e9}"] {
        hinting.text(text);
        assert_eq!(shown(&mut hinting, &terminal), before, "{text:?}");
    }
    assert_eq!(clipboard(), "");
}

#[test]
fn an_address_that_the_system_does_not_take_is_told_and_hint_mode_is_over() {
    let terminal = terminal(40, 3, "see https://example.com/x");
    let mut hinting = hinting(Open, &terminal);
    open::fail_next();
    let told = "Cannot open https://example.com/x: the system has nothing to open it with";
    assert_eq!(press(&mut hinting, "a"), Outcome::Tell(told.to_owned()));
    assert_eq!(open::opened(), [] as [&str; 0]);
}

// When the terminal changes.

#[test]
fn the_labels_follow_what_the_terminal_shows() {
    let mut terminal = build();
    let mut hinting = Hinting::start(Copy, ALPHABET, &terminal).unwrap();
    // A new line with something in it, on the row below: it is the
    // nearest to the bottom now, and has the first key.
    terminal.advance(b"\r\n   --> src/lib.rs:7");
    assert_eq!(hinting.terminal_changed(&terminal), Outcome::Stay);
    assert_eq!(
        labels_of(&mut hinting, &terminal),
        [
            label(29, 0, "g"),
            label(11, 1, "d"),
            label(41, 1, "f"),
            label(0, 2, "s"),
            label(7, 3, "a")
        ]
    );
    assert_eq!(press(&mut hinting, "a"), Outcome::Leave);
    assert_eq!(clipboard(), "src/lib.rs:7");
}

#[test]
fn the_labels_are_those_of_another_size_and_of_another_view() {
    let mut terminal = five();
    let mut hinting = hinting(Copy, &terminal);
    // Three rows: the last three paths, which have a key each.
    terminal.resize(Size::new(20, 3));
    assert_eq!(hinting.terminal_changed(&terminal), Outcome::Stay);
    let last_three = [label(0, 0, "d"), label(0, 1, "s"), label(0, 2, "a")];
    assert_eq!(labels_of(&mut hinting, &terminal), last_three);

    // The view two lines back: the first three.
    terminal.scroll_viewport(2);
    assert_eq!(hinting.terminal_changed(&terminal), Outcome::Stay);
    assert_eq!(labels_of(&mut hinting, &terminal), last_three);
    assert_eq!(press(&mut hinting, "d"), Outcome::Leave);
    assert_eq!(clipboard(), "x/f0");
}

#[test]
fn keys_typed_stay_typed_while_they_pick_out_the_same() {
    let mut terminal = five();
    let mut hinting = hinting(Copy, &terminal);
    assert_eq!(press(&mut hinting, "d"), Outcome::Stay);
    let narrowed = shown(&mut hinting, &terminal);
    assert_eq!(labels(&narrowed).len(), 3);

    // Output with nothing in it, on the row that was blank.
    terminal.advance(b"\r\nplain words");
    assert_eq!(hinting.terminal_changed(&terminal), Outcome::Stay);
    assert_eq!(shown(&mut hinting, &terminal), narrowed);
    // One line more: the top row has left, and with it one of the three.
    terminal.advance(b"\r\nmore");
    assert_eq!(hinting.terminal_changed(&terminal), Outcome::Stay);
    assert_eq!(
        labels_of(&mut hinting, &terminal),
        [label(0, 0, "ds"), label(0, 1, "da")]
    );
    assert_eq!(press(&mut hinting, "s"), Outcome::Leave);
    assert_eq!(clipboard(), "x/f1");
}

#[test]
fn keys_typed_are_dropped_when_the_labels_are_those_of_other_things() {
    let mut terminal = five();
    let mut hinting = hinting(Copy, &terminal);
    assert_eq!(press(&mut hinting, "d"), Outcome::Stay);
    // Something more at the bottom: every label moves on by one.
    terminal.advance(b"\r\nx/f5");
    assert_eq!(hinting.terminal_changed(&terminal), Outcome::Stay);
    let overlay = shown(&mut hinting, &terminal);
    assert_eq!(labels(&overlay).len(), 6);
    assert_eq!(runs(&overlay, LabelTyped), []);
    // The key typed before counts for nothing: `s` is now the start of
    // labels, and what `da` was on is under `sd`.
    assert_eq!(press(&mut hinting, "s"), Outcome::Stay);
    assert_eq!(press(&mut hinting, "d"), Outcome::Leave);
    assert_eq!(clipboard(), "x/f2");
}

#[test]
fn hint_mode_is_over_when_nothing_is_left_to_label() {
    let mut terminal = five();
    let mut hinting = hinting(Copy, &terminal);
    terminal.advance(b"\x1b[2J");
    assert_eq!(hinting.terminal_changed(&terminal), Outcome::Leave);
    assert_eq!(labels_of(&mut hinting, &terminal), []);

    // To open, when what is left is nothing that is opened.
    let mut terminal = self::terminal(40, 3, "see https://example.com/x");
    let mut hinting = self::hinting(Open, &terminal);
    terminal.advance(b"\r\x1b[Ksee src/main.rs");
    assert_eq!(hinting.terminal_changed(&terminal), Outcome::Leave);
}

// As pixels.

/// Draws `terminal` with what hint mode shows over it.
fn draw_hints(frame: &mut Screen, terminal: &mut Terminal, hinting: &mut Hinting) {
    let overlay = shown(hinting, terminal);
    draw(frame, terminal, &overlay);
}

#[test]
fn the_labels_are_drawn_on_their_rows_alone_and_gone_when_hint_mode_is() {
    let grid = Size::new(20, 8);
    let Some((mut frame, mut terminal)) = frame_of(grid) else {
        return;
    };
    // Five paths with a blank row among them, then two rows without any.
    terminal.advance(b"\x1b[?25lx/f0\r\nx/f1\r\n\r\nx/f2\r\nx/f3\r\nx/f4\r\nplain");
    draw(&mut frame, &mut terminal, &Overlay::default());
    let before = frame.pixels.clone();
    let [label, tint] = [Label, Hinted].map(|kind| highlight_color(&mut frame, kind));

    let mut hinting = hinting(Copy, &terminal);
    mark_everything(&mut frame);
    draw_hints(&mut frame, &mut terminal, &mut hinting);
    assert_eq!(repainted_rows(&frame), [0, 1, 3, 4, 5]);
    assert_eq!(
        frame.painted,
        [rows_rect(&frame, 0..2), rows_rect(&frame, 3..6)]
    );
    // Two keys on the top row and one on the bottom one, each in the
    // colour of labels with its key on it, and the rest of the path in
    // the tint.
    for (col, row) in [(0, 0), (1, 0), (0, 5)] {
        let key = cell(&frame, col, row);
        assert!(key.contains(&label) && !all(&key, label), "({col}, {row})");
    }
    for (col, row) in [(2, 0), (3, 0), (1, 5), (3, 5)] {
        let letter = cell(&frame, col, row);
        assert!(
            letter.contains(&tint) && !all(&letter, tint),
            "({col}, {row})"
        );
    }
    assert!(all(&cell(&frame, 4, 0), background()));

    // A key: the two labels it rules out go, and the three it leaves
    // show it as typed. No other row is touched.
    assert_eq!(press(&mut hinting, "d"), Outcome::Stay);
    mark_everything(&mut frame);
    draw_hints(&mut frame, &mut terminal, &mut hinting);
    assert_eq!(repainted_rows(&frame), [0, 1, 3, 4, 5]);
    for row in [4, 5] {
        assert!(!cell(&frame, 0, row).contains(&label), "row {row}");
        assert!(!cell(&frame, 3, row).contains(&tint), "row {row}");
    }
    assert!(cell(&frame, 1, 0).contains(&label));

    // The same again paints nothing at all.
    mark_everything(&mut frame);
    draw_hints(&mut frame, &mut terminal, &mut hinting);
    assert!(all(&frame.pixels, MARK));

    // Hint mode over: the rows that had a label are painted again, and
    // are as they were before it.
    draw(&mut frame, &mut terminal, &Overlay::default());
    assert_eq!(repainted_rows(&frame), [0, 1, 3]);
    let as_before = |(now, then): (&u32, &u32)| *now == MARK || now == then;
    assert!(frame.pixels.iter().zip(&before).all(as_before));
}
