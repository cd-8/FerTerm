use std::path::Path;

use ferterm_core::Terminal;

use super::*;
use crate::app::frame::HighlightKind::{Chosen, Listed};
use crate::app::frame::tests::{
    MARK, Screen, all, background, cell, draw, frame_of, highlight_color, mark_everything,
    repainted_rows, row as row_pixels, rows_rect,
};
use crate::command::{Direction, Mode};
use crate::config::{Scheme, schemes};
use crate::input::Keymap;
use crate::profiles::{Profile, Run, Ssh};
use crate::render::Rgb;

const NO_MODS: Mods = Mods::empty();

/// The widths the two columns have for the built-in bindings of normal
/// mode: those of `toggle_notify_on_activity` and of `ctrl+shift+pagedown`,
/// which `ctrl+shift+tab, g T` is as wide as.
const NAME: usize = 25;
/// The width the column of names has in the menu of a tab, which is that of
/// `Close tabs to the right`.
const MENU_NAME: usize = 23;
const KEYS: usize = 19;

/// The built-in bindings of `mode`.
fn bindings(mode: Mode) -> Vec<(String, Command)> {
    Keymap::default().bindings(mode)
}

/// A blank terminal of `cols` by `rows` cells with the palette open over
/// it, as it is opened from normal mode.
fn open(cols: u16, rows: u16) -> (Choosing, Terminal) {
    let terminal = Terminal::new(Size::new(cols, rows));
    let choosing = Choosing::commands(&bindings(Mode::Normal), &terminal);
    (choosing, terminal)
}

/// What the palette shows over `terminal`, with nothing else shown there.
fn shown(choosing: &mut Choosing, terminal: &Terminal) -> Overlay {
    let mut overlay = Overlay::default();
    choosing.overlay(terminal, &mut overlay);
    overlay
}

/// The cells of row `row` of an overlay, which must be one run from the
/// first column on.
fn cells(overlay: &Overlay, row: u16) -> Vec<Cell> {
    let mut runs = overlay.patches.on_row(row);
    let Some((0, cells)) = runs.next() else {
        panic!("row {row} does not start with a run");
    };
    assert!(runs.next().is_none(), "row {row} has two runs");
    cells.to_vec()
}

/// The rows of an overlay as text, from the top one down, each without the
/// blanks it ends with.
fn rows(overlay: &Overlay) -> Vec<String> {
    let mut rows = Vec::new();
    while overlay.patches.on_row(rows.len() as u16).next().is_some() {
        let cells = cells(overlay, rows.len() as u16);
        let shown = cells
            .iter()
            .filter(|cell| !cell.attrs.contains(Attrs::WIDE_SPACER));
        let text: String = shown.map(|cell| cell.ch).collect();
        rows.push(text.trim_end().to_owned());
    }
    rows
}

/// The rows the palette shows over `terminal`.
fn listed(choosing: &mut Choosing, terminal: &Terminal) -> Vec<String> {
    rows(&shown(choosing, terminal))
}

/// What `rename_tab` does, as the list has it.
const RENAME_TAB: &str = "Give the tab a name, or let its shell name it";

/// A row of the list as it is laid out where there is room for all of it.
fn row(name: &str, keys: &str, description: &str) -> String {
    format!(" {name:<NAME$}  {keys:<KEYS$}  {description}")
}

/// Which row of an overlay is set apart as the chosen one, and how each
/// row is highlighted: every cell of it, as one kind.
fn chosen(overlay: &Overlay, cols: u16) -> Vec<u16> {
    let mut chosen = Vec::new();
    for run in &overlay.highlights {
        assert_eq!(run.cols, 0..=cols - 1, "row {}", run.row);
        match run.kind {
            Chosen => chosen.push(run.row),
            Listed => {}
            other => panic!("row {} is highlighted as {other:?}", run.row),
        }
    }
    chosen
}

/// The names the list shows, from its first row down.
fn names(choosing: &mut Choosing, terminal: &Terminal) -> Vec<String> {
    let rows = listed(choosing, terminal);
    let name = |row: &String| row.split_whitespace().next().unwrap_or("").to_owned();
    rows[1..].iter().map(name).collect()
}

/// Presses the keys that type `text`.
fn type_text(choosing: &mut Choosing, text: &str) {
    for c in text.chars() {
        assert_eq!(choosing.key(Key::Char(c), NO_MODS), Outcome::Stay, "`{c}`");
    }
}

fn press(choosing: &mut Choosing, key: Key) -> Outcome {
    choosing.key(key, NO_MODS)
}

// What is shown.

#[test]
fn the_palette_opens_on_the_first_commands_with_nothing_typed() {
    let (mut choosing, terminal) = open(100, 30);
    let overlay = shown(&mut choosing, &terminal);
    let rows = rows(&overlay);
    assert_eq!(rows.len(), 1 + 10);
    assert_eq!(rows[0], ":");
    assert_eq!(
        rows[1..4],
        [
            row(
                "enter_insert",
                "i, a",
                "Go to insert mode, where keys go to the shell"
            ),
            row(
                "enter_normal",
                "",
                "Go to normal mode to move over text and scrollback"
            ),
            row(
                "enter_visual",
                "v",
                "Start selecting characters at the cursor"
            ),
        ]
    );
    assert_eq!(
        rows[10],
        row(
            "move_word_forward",
            "w",
            "Move the cursor to the start of the next word"
        )
    );
    // Every row is a row of the list from edge to edge, the first of the
    // commands is the chosen one, and the cursor follows what is typed.
    assert_eq!(overlay.highlights.len(), 11);
    assert_eq!(chosen(&overlay, 100), [1]);
    assert_eq!(overlay.cursor, Some((1, 0)));
    for row in 0..11 {
        assert_eq!(cells(&overlay, row).len(), 100, "row {row}");
    }
    assert_eq!((&overlay.prompt, overlay.notice.len()), (&None, 0));
    assert!(choosing.takes_text());
}

/// A window as it opens without a config file is a hundred cells across,
/// and should not cut what a command does short. A longer description or
/// more keys on a command, and this fails.
#[test]
fn every_row_is_shown_whole_in_a_window_of_the_default_width() {
    for mode in [Mode::Insert, Mode::Normal, Mode::Visual] {
        let terminal = Terminal::new(Size::new(100, 30));
        let mut choosing = Choosing::commands(&bindings(mode), &terminal);
        // Down the list, a command at a time, until each has been shown.
        let mut seen = std::collections::HashSet::new();
        for _ in Command::ALL {
            for row in &listed(&mut choosing, &terminal)[1..] {
                assert!(!row.contains('\u{2026}'), "{mode:?}: {row}");
                seen.insert(row.clone());
            }
            press(&mut choosing, Key::Down);
        }
        assert_eq!(seen.len(), Command::ALL.len(), "{mode:?}");
    }
}

#[test]
fn the_columns_are_as_wide_as_the_longest_name_and_the_longest_keys() {
    let (mut choosing, terminal) = open(120, 30);
    assert_eq!(
        (choosing.name_width, choosing.keys_width),
        (NAME as u16, KEYS as u16)
    );
    type_text(&mut choosing, "scroll_half_page_down");
    assert_eq!(
        listed(&mut choosing, &terminal)[1],
        row(
            "scroll_half_page_down",
            "ctrl+d",
            "Scroll half a page towards newer output"
        )
    );
    let (mut choosing, terminal) = open(120, 30);
    type_text(&mut choosing, "scroll_page_down");
    assert_eq!(
        listed(&mut choosing, &terminal)[1],
        row(
            "scroll_page_down",
            "ctrl+f, pagedown",
            "Scroll a page towards newer output"
        )
    );
}

#[test]
fn the_keys_of_a_command_are_those_of_the_mode_the_palette_was_opened_from() {
    let terminal = Terminal::new(Size::new(120, 30));
    let keys_of = |mode: Mode, name: &str| -> String {
        let mut choosing = Choosing::commands(&bindings(mode), &terminal);
        type_text(&mut choosing, name);
        let rows = listed(&mut choosing, &terminal);
        let found = rows[1].strip_prefix(&format!(" {name}")).expect("the name");
        let description = name.parse::<Command>().unwrap().description();
        let keys = found.strip_suffix(description).expect("the description");
        keys.trim().to_owned()
    };
    assert_eq!(keys_of(Mode::Normal, "move_down"), "j, down");
    assert_eq!(keys_of(Mode::Insert, "move_down"), "");
    assert_eq!(keys_of(Mode::Normal, "enter_normal"), "");
    assert_eq!(keys_of(Mode::Insert, "enter_normal"), "ctrl+shift+space");
    assert_eq!(keys_of(Mode::Visual, "enter_normal"), "v, esc");
    assert_eq!(keys_of(Mode::Normal, "command_palette"), "ctrl+shift+p, :");
    assert_eq!(keys_of(Mode::Insert, "hint_copy"), "ctrl+shift+f");
    assert_eq!(keys_of(Mode::Normal, "hint_copy"), "f");

    // With no keys at all there is no column for them.
    let mut choosing = Choosing::commands(&[], &terminal);
    assert_eq!(choosing.keys_width, 0);
    assert_eq!(
        listed(&mut choosing, &terminal)[1],
        format!(
            " {:<NAME$}  {}",
            "enter_insert", "Go to insert mode, where keys go to the shell"
        )
    );
}

#[test]
fn what_is_typed_lists_the_commands_it_is_found_in_and_sets_apart_where() {
    let (mut choosing, terminal) = open(100, 30);
    type_text(&mut choosing, "tab");
    let overlay = shown(&mut choosing, &terminal);
    // Those with it in their names first, the shorter names before the
    // longer, and then those that only do something with it.
    assert_eq!(
        rows(&overlay)[..6],
        [
            ":tab".to_owned(),
            row(
                "tab_menu",
                "",
                "List what can be done to the tab, to choose one"
            ),
            row("new_tab", "ctrl+t", "Open a new tab"),
            row("next_tab", "ctrl+tab, g t", "Switch to the next tab"),
            row("close_tab", "ctrl+w", "Close the tab and every pane in it"),
            row("rename_tab", "g r", RENAME_TAB),
        ]
    );
    assert_eq!(overlay.cursor, Some((4, 0)));
    assert_eq!(chosen(&overlay, 100), [1]);
    // `tab_menu` has it from its first character, in the cells from the
    // second on, and `new_tab` at its fifth.
    let found = |row: u16| -> Vec<usize> {
        let cells = cells(&overlay, row);
        let set_apart = |index: &usize| cells[*index].attrs.contains(FOUND);
        (0..cells.len()).filter(set_apart).collect()
    };
    assert_eq!(found(1), [1, 2, 3]);
    assert_eq!(found(2), [5, 6, 7]);
    assert_eq!(found(5), [8, 9, 10]);
    assert_eq!(found(0), [] as [usize; 0]);

    // Found in what a command does, where its name has none of it.
    let (mut choosing, terminal) = open(100, 30);
    type_text(&mut choosing, "bigger");
    let overlay = shown(&mut choosing, &terminal);
    assert_eq!(
        rows(&overlay)[1..],
        [row(
            "increase_font_size",
            "ctrl+=, ctrl++",
            "Make the text bigger"
        )]
    );
    let description = 1 + NAME + 2 + KEYS + 2;
    let at: Vec<usize> = (description + 14..description + 20).collect();
    let cells = cells(&overlay, 1);
    let set_apart = |index: &usize| cells[*index].attrs.contains(FOUND);
    assert_eq!((0..100).filter(set_apart).collect::<Vec<_>>(), at);
}

#[test]
fn a_description_is_fainter_than_a_name_and_keys() {
    let (mut choosing, terminal) = open(100, 30);
    let overlay = shown(&mut choosing, &terminal);
    let cells = cells(&overlay, 1);
    let description = 1 + NAME + 2 + KEYS + 2;
    for (index, cell) in cells.iter().enumerate() {
        let dim = cell.attrs.contains(Attrs::DIM);
        assert_eq!(dim, index >= description, "cell {index}");
    }
    // What is typed is plain.
    assert!(
        self::cells(&overlay, 0)
            .iter()
            .all(|cell| cell.attrs.is_empty())
    );
}

#[test]
fn a_list_of_nothing_says_so() {
    let (mut choosing, terminal) = open(60, 30);
    type_text(&mut choosing, "zzzz");
    let overlay = shown(&mut choosing, &terminal);
    assert_eq!(
        rows(&overlay),
        [":zzzz", " no command is called that or does that"]
    );
    assert_eq!(chosen(&overlay, 60), [] as [u16; 0]);
    assert!(
        cells(&overlay, 1)[1..]
            .iter()
            .all(|cell| cell.attrs == Attrs::DIM)
    );
    // Enter has nothing to run, and the palette stays to be put right.
    assert_eq!(press(&mut choosing, Key::Enter), Outcome::Stay);
    assert_eq!(press(&mut choosing, Key::Backspace), Outcome::Stay);
    assert_eq!(listed(&mut choosing, &terminal)[0], ":zzz");

    // In a pane of one row there is no row to say it on.
    let (mut choosing, terminal) = open(60, 1);
    type_text(&mut choosing, "zzzz");
    assert_eq!(listed(&mut choosing, &terminal), [":zzzz"]);
}

#[test]
fn what_is_typed_keeps_its_end_and_the_cursor_in_view() {
    let (mut choosing, terminal) = open(10, 4);
    type_text(&mut choosing, "abcdefghijklmnop");
    let overlay = shown(&mut choosing, &terminal);
    assert_eq!(rows(&overlay)[0], "hijklmnop");
    assert_eq!(overlay.cursor, Some((9, 0)));
    // A character of two cells takes two.
    let (mut choosing, terminal) = open(10, 4);
    type_text(&mut choosing, "\u{4e16}a");
    let overlay = shown(&mut choosing, &terminal);
    assert_eq!(rows(&overlay)[0], ":\u{4e16}a");
    assert_eq!(overlay.cursor, Some((4, 0)));
}

#[test]
fn what_the_palette_shows_is_put_over_what_the_mode_beneath_it_shows() {
    let (mut choosing, terminal) = open(40, 6);
    let selection = Highlight {
        row: 2,
        cols: 0..=39,
        kind: HighlightKind::Selection,
    };
    let mut overlay = Overlay {
        cursor: Some((7, 4)),
        highlights: vec![selection.clone()],
        ..Overlay::default()
    };
    choosing.overlay(&terminal, &mut overlay);
    // The cursor is the one in what is typed. The highlight is left, and
    // loses to the row of the list that is on it.
    assert_eq!(overlay.cursor, Some((1, 0)));
    assert_eq!(overlay.highlights[0], selection);
    assert!(
        overlay.highlights[1..]
            .iter()
            .all(|run| run.kind > selection.kind)
    );
    assert_eq!(rows(&overlay).len(), 6);
}

// A narrow pane, and a short one.

#[test]
fn a_row_too_long_for_the_pane_loses_its_description_then_its_keys_then_its_name() {
    // The row of `scroll_page_down`: the name column of 25 cells after a
    // blank, then the keys, which are 19 cells wide for every row, then
    // what it does, which is 34.
    let row_at = |cols: u16| -> String {
        let (mut choosing, terminal) = open(cols, 4);
        type_text(&mut choosing, "scroll_page_down");
        let overlay = shown(&mut choosing, &terminal);
        let cells = cells(&overlay, 1);
        assert_eq!(cells.len(), usize::from(cols), "at {cols} columns");
        rows(&overlay)[1].clone()
    };
    let name = " scroll_page_down";
    let keys = "ctrl+f, pagedown";
    let whole = row(
        "scroll_page_down",
        keys,
        "Scroll a page towards newer output",
    );
    assert_eq!(whole.chars().count(), 83);
    assert_eq!(row_at(120), whole);
    assert_eq!(row_at(83), whole);
    // A cell short: the description ends in an ellipsis.
    let cut = row(
        "scroll_page_down",
        keys,
        "Scroll a page towards newer outp\u{2026}",
    );
    assert_eq!(row_at(82), cut);
    assert_eq!(
        row_at(66),
        row("scroll_page_down", keys, "Scroll a page to\u{2026}")
    );
    // Four cells are the fewest a description is shown in.
    assert_eq!(row_at(53), row("scroll_page_down", keys, "Scr\u{2026}"));
    let without = format!(" {:<NAME$}  {keys}", "scroll_page_down");
    for cols in [52, 50, 47] {
        assert_eq!(row_at(cols), without, "at {cols} columns");
    }
    // Then the keys are cut short, down to four cells, and go.
    assert_eq!(
        row_at(43),
        format!(" {:<NAME$}  ctrl+f, pagedo\u{2026}", "scroll_page_down")
    );
    assert_eq!(
        row_at(32),
        format!(" {:<NAME$}  ctr\u{2026}", "scroll_page_down")
    );
    for cols in [31, 26, 24, 20, 17] {
        assert_eq!(row_at(cols), name, "at {cols} columns");
    }
    // And at last the name is.
    assert_eq!(row_at(16), " scroll_page_do\u{2026}");
    assert_eq!(row_at(10), " scroll_p\u{2026}");
    assert_eq!(row_at(3), " s\u{2026}");
    assert_eq!(row_at(2), " \u{2026}");
    assert_eq!(row_at(1), "");

    // At every width in between, the row is the start of the whole row,
    // give or take the blanks before a column that was left out and an
    // ellipsis where it was cut.
    for cols in 1..=130 {
        let row = row_at(cols);
        let shown = row.trim_end_matches('\u{2026}');
        assert!(whole.starts_with(shown), "at {cols} columns: {row:?}");
        assert!(row.chars().count() <= usize::from(cols), "{row:?}");
    }
}

#[test]
fn the_longest_name_is_never_cut_while_there_is_room_for_it() {
    let (mut choosing, terminal) = open(24, 4);
    type_text(&mut choosing, "close_tabs_to_the_right");
    assert_eq!(
        listed(&mut choosing, &terminal)[1],
        " close_tabs_to_the_right"
    );
    let (mut choosing, terminal) = open(23, 4);
    type_text(&mut choosing, "close_tabs_to_the_right");
    assert_eq!(
        listed(&mut choosing, &terminal)[1],
        " close_tabs_to_the_rig\u{2026}"
    );

    let (mut choosing, terminal) = open(22, 4);
    type_text(&mut choosing, "scroll_half_page_down");
    assert_eq!(
        listed(&mut choosing, &terminal)[1],
        " scroll_half_page_down"
    );
    let (mut choosing, terminal) = open(21, 4);
    type_text(&mut choosing, "scroll_half_page_down");
    assert_eq!(
        listed(&mut choosing, &terminal)[1],
        " scroll_half_page_do\u{2026}"
    );
}

#[test]
fn the_list_has_the_rows_below_what_is_typed_up_to_a_number_of_them() {
    for (rows, list) in [
        (1, 0),
        (2, 1),
        (3, 2),
        (10, 9),
        (11, 10),
        (12, 10),
        (60, 10),
    ] {
        let (mut choosing, terminal) = open(60, rows);
        let overlay = shown(&mut choosing, &terminal);
        assert_eq!(self::rows(&overlay).len(), 1 + list, "{rows} rows");
        assert_eq!(overlay.cursor, Some((1, 0)));
        // The selection can be moved to the last command whatever shows
        // of the list, and the row it is on is the last one there is.
        assert_eq!(press(&mut choosing, Key::End), Outcome::Stay);
        let overlay = shown(&mut choosing, &terminal);
        let last: Vec<u16> = (list > 0).then_some(list as u16).into_iter().collect();
        assert_eq!(chosen(&overlay, 60), last, "{rows} rows");
        assert_eq!(
            press(&mut choosing, Key::Enter),
            Outcome::Run(Command::Quit)
        );
    }
}

#[test]
fn the_list_follows_the_size_of_the_pane() {
    let (mut choosing, mut terminal) = open(60, 30);
    for _ in 0..7 {
        press(&mut choosing, Key::Down);
    }
    assert_eq!(chosen(&shown(&mut choosing, &terminal), 60), [8]);

    // Four rows: the selected command is still selected, on the last row.
    terminal.resize(Size::new(32, 4));
    assert_eq!(choosing.terminal_changed(&terminal), Outcome::Stay);
    let overlay = shown(&mut choosing, &terminal);
    assert_eq!(
        rows(&overlay),
        [
            ":",
            " move_left                  h, \u{2026}",
            " move_down                  j, \u{2026}",
            " move_up                    k, \u{2026}"
        ]
    );
    assert_eq!(chosen(&overlay, 32), [3]);
    assert_eq!(
        press(&mut choosing, Key::Enter),
        Outcome::Run(Command::Move(crate::command::Motion::Up))
    );

    // And grown again, it has its ten rows.
    terminal.resize(Size::new(60, 30));
    assert_eq!(choosing.terminal_changed(&terminal), Outcome::Stay);
    assert_eq!(listed(&mut choosing, &terminal).len(), 11);
}

// The keys.

#[test]
fn enter_has_the_selected_command_run() {
    let (mut choosing, _terminal) = open(60, 30);
    assert_eq!(
        press(&mut choosing, Key::Enter),
        Outcome::Run(Command::EnterMode(Mode::Insert))
    );
    type_text(&mut choosing, "splitu");
    assert_eq!(
        press(&mut choosing, Key::Enter),
        Outcome::Run(Command::Split(Direction::Up))
    );
}

#[test]
fn the_selection_moves_by_an_entry_a_page_or_to_an_end_and_the_list_scrolls_with_it() {
    let (mut choosing, terminal) = open(60, 30);
    let selected = |choosing: &mut Choosing| -> String {
        let overlay = shown(choosing, &terminal);
        let [row] = chosen(&overlay, 60)[..] else {
            panic!("not one row is chosen");
        };
        let rows = rows(&overlay);
        rows[usize::from(row)]
            .split_whitespace()
            .next()
            .unwrap()
            .to_owned()
    };
    assert_eq!(selected(&mut choosing), "enter_insert");
    let steps = [
        (Key::Down, NO_MODS, "enter_normal"),
        (Key::Char('n'), Mods::CTRL, "enter_visual"),
        (Key::Char('j'), Mods::CTRL, "enter_visual_line"),
        (Key::Up, NO_MODS, "enter_visual"),
        (Key::Char('p'), Mods::CTRL, "enter_normal"),
        (Key::Char('k'), Mods::CTRL, "enter_insert"),
        // At an end it stays.
        (Key::Up, NO_MODS, "enter_insert"),
        // A page is the rows on show less one.
        (Key::PageDown, NO_MODS, "move_word_forward"),
        (Key::PageDown, NO_MODS, "scroll_half_page_up"),
        (Key::PageUp, NO_MODS, "move_word_forward"),
        (Key::End, NO_MODS, "quit"),
        (Key::Down, NO_MODS, "quit"),
        (Key::Home, NO_MODS, "enter_insert"),
    ];
    for (key, mods, expected) in steps {
        assert_eq!(choosing.key(key, mods), Outcome::Stay);
        assert_eq!(selected(&mut choosing), expected, "after {key:?} {mods:?}");
    }

    // The rows on show are those around the selection.
    press(&mut choosing, Key::End);
    let names = names(&mut choosing, &terminal);
    assert_eq!(names.len(), 10);
    assert_eq!(names[8..], ["open_config_file", "quit"]);
}

#[test]
fn typing_selects_the_best_find_again() {
    let (mut choosing, terminal) = open(60, 30);
    for _ in 0..5 {
        press(&mut choosing, Key::Down);
    }
    type_text(&mut choosing, "q");
    assert_eq!(chosen(&shown(&mut choosing, &terminal), 60), [1]);
    assert_eq!(
        press(&mut choosing, Key::Enter),
        Outcome::Run(Command::Quit)
    );
}

#[test]
fn backspace_takes_a_character_back_and_closes_the_palette_when_there_is_none() {
    let (mut choosing, terminal) = open(60, 30);
    type_text(&mut choosing, "qu");
    assert_eq!(press(&mut choosing, Key::Backspace), Outcome::Stay);
    assert_eq!(listed(&mut choosing, &terminal)[0], ":q");
    assert_eq!(press(&mut choosing, Key::Backspace), Outcome::Stay);
    assert_eq!(listed(&mut choosing, &terminal).len(), 11);
    assert_eq!(press(&mut choosing, Key::Backspace), Outcome::Leave);
}

#[test]
fn escape_closes_the_palette_whatever_is_typed() {
    let (mut choosing, _terminal) = open(60, 30);
    assert_eq!(press(&mut choosing, Key::Escape), Outcome::Leave);
    let (mut choosing, _terminal) = open(60, 30);
    type_text(&mut choosing, "quit");
    assert_eq!(press(&mut choosing, Key::Escape), Outcome::Leave);
}

#[test]
fn every_character_is_typed_also_those_that_are_bound_elsewhere() {
    let (mut choosing, terminal) = open(60, 30);
    type_text(&mut choosing, "i:fF/ZZ gg");
    assert_eq!(choosing.key(Key::Char('G'), Mods::SHIFT), Outcome::Stay);
    assert_eq!(listed(&mut choosing, &terminal)[0], ":i:fF/ZZ ggG");
}

#[test]
fn keys_and_chords_without_a_meaning_here_do_nothing() {
    let (mut choosing, terminal) = open(60, 30);
    type_text(&mut choosing, "tab");
    press(&mut choosing, Key::Down);
    let before = shown(&mut choosing, &terminal);
    let presses = [
        (Key::Tab, NO_MODS),
        (Key::Left, NO_MODS),
        (Key::Right, NO_MODS),
        (Key::Delete, NO_MODS),
        (Key::Insert, NO_MODS),
        (Key::F(5), NO_MODS),
        // What opens the palette, and what is bound in every mode.
        (Key::Char('P'), Mods::CTRL | Mods::SHIFT),
        (Key::Char('='), Mods::CTRL),
        (Key::Char('w'), Mods::CTRL),
        (Key::Char('c'), Mods::CTRL),
        // The letters that move the selection, under other modifiers.
        (Key::Char('N'), Mods::CTRL | Mods::SHIFT),
        (Key::Char('n'), Mods::ALT),
        (Key::Char('j'), Mods::CTRL | Mods::ALT),
        (Key::Char('k'), Mods::SUPER),
    ];
    for (key, mods) in presses {
        assert_eq!(choosing.key(key, mods), Outcome::Stay, "{key:?} {mods:?}");
        assert_eq!(shown(&mut choosing, &terminal), before, "{key:?} {mods:?}");
    }
}

#[test]
fn text_that_is_not_a_key_press_is_typed_without_its_control_characters() {
    let (mut choosing, terminal) = open(60, 30);
    choosing.text("qu");
    choosing.text("i\r\n\x1b[2Jt");
    assert_eq!(listed(&mut choosing, &terminal)[0], ":qui[2Jt");
    for _ in 0..4 {
        press(&mut choosing, Key::Backspace);
    }
    assert_eq!(
        press(&mut choosing, Key::Enter),
        Outcome::Run(Command::Quit)
    );

    // What an input method commits is found by like anything typed.
    let (mut choosing, terminal) = open(60, 30);
    choosing.text("n\u{e9}");
    assert_eq!(
        listed(&mut choosing, &terminal),
        [":n\u{e9}", " no command is called that or does that"]
    );
}

// As pixels.

/// Draws `terminal` with what the palette shows over it.
fn draw_list(frame: &mut Screen, terminal: &mut Terminal, choosing: &mut Choosing) {
    let overlay = shown(choosing, terminal);
    draw(frame, terminal, &overlay);
}

#[test]
fn the_palette_is_drawn_on_its_rows_alone_and_a_key_repaints_what_it_changed() {
    let grid = Size::new(60, 16);
    let Some((mut frame, mut terminal)) = frame_of(grid) else {
        return;
    };
    // Text on every row, and no cursor.
    terminal.advance(b"\x1b[?25l");
    for row in 1..=16 {
        terminal.advance(format!("\x1b[{row};1Hrow {row} of the shell").as_bytes());
    }
    draw(&mut frame, &mut terminal, &Overlay::default());
    let before = frame.pixels.clone();
    let [list, chosen_row] = [Listed, Chosen].map(|kind| highlight_color(&mut frame, kind));

    let mut choosing = Choosing::commands(&bindings(Mode::Normal), &terminal);
    mark_everything(&mut frame);
    draw_list(&mut frame, &mut terminal, &mut choosing);
    assert_eq!(repainted_rows(&frame), (0..11).collect::<Vec<u32>>());
    assert_eq!(frame.painted, [rows_rect(&frame, 0..11)]);
    // The list is on a ground of its own from edge to edge, the blank
    // before each name included, with the selected row set apart, and a
    // cursor after what is typed.
    assert_ne!(list, background());
    assert!(all(&cell(&frame, 59, 0), list));
    for row in 2..11 {
        assert!(all(&cell(&frame, 0, row), list), "row {row}");
    }
    assert!(all(&cell(&frame, 0, 1), chosen_row));
    assert!(cell(&frame, 1, 0).iter().all(|&pixel| pixel != list));

    // Moving the selection repaints the row it leaves and the one it
    // comes to, and no other.
    assert_eq!(press(&mut choosing, Key::Down), Outcome::Stay);
    mark_everything(&mut frame);
    draw_list(&mut frame, &mut terminal, &mut choosing);
    assert_eq!(repainted_rows(&frame), [1, 2]);
    assert_eq!(frame.painted, [rows_rect(&frame, 1..3)]);
    assert!(all(&cell(&frame, 0, 2), chosen_row));

    // A character repaints what is typed and the rows of the list, and
    // leaves the rows below the list alone. Six commands have `focus_`
    // in them: the rows below those six are the shell's again.
    type_text(&mut choosing, "focus_");
    assert_eq!(listed(&mut choosing, &terminal).len(), 1 + 6);
    mark_everything(&mut frame);
    draw_list(&mut frame, &mut terminal, &mut choosing);
    assert_eq!(repainted_rows(&frame), (0..11).collect::<Vec<u32>>());
    let as_before = |row: &u32| row_pixels(&frame, *row) == row_in(&before, &frame, *row);
    assert_eq!(
        (0..11).filter(as_before).collect::<Vec<u32>>(),
        (7..11).collect::<Vec<u32>>()
    );
    // One character more, with the same six commands found: what is
    // typed is painted again, and the rows where another character is
    // set apart, and not one row below the list.
    type_text(&mut choosing, "p");
    assert_eq!(listed(&mut choosing, &terminal).len(), 1 + 6);
    mark_everything(&mut frame);
    draw_list(&mut frame, &mut terminal, &mut choosing);
    let repainted = repainted_rows(&frame);
    assert!(
        repainted.contains(&0) && repainted.iter().all(|&row| row < 7),
        "{repainted:?}"
    );

    // Closed, it leaves the rows it had as they were before it.
    mark_everything(&mut frame);
    draw(&mut frame, &mut terminal, &Overlay::default());
    assert_eq!(repainted_rows(&frame), [0, 1, 2, 3, 4, 5, 6]);
    let as_before = |(now, then): (&u32, &u32)| *now == MARK || now == then;
    assert!(frame.pixels.iter().zip(&before).all(as_before));
}

/// The pixels that `pixels`, an earlier picture of `frame`, has for the
/// cells of one row.
fn row_in(pixels: &[u32], frame: &Screen, row: u32) -> Vec<u32> {
    let rect = rows_rect(frame, row..row + 1);
    let (left, top) = (rect.left as u32, rect.top as u32);
    let mut cells = Vec::new();
    for y in top..top + rect.height {
        let start = (y * frame.width() + left) as usize;
        cells.extend(&pixels[start..start + rect.width as usize]);
    }
    cells
}

#[test]
fn the_palette_is_drawn_in_a_pane_too_small_for_most_of_it() {
    for (cols, rows) in [(1, 1), (2, 1), (3, 2), (8, 2), (24, 3)] {
        let grid = Size::new(cols, rows);
        let Some((mut frame, mut terminal)) = frame_of(grid) else {
            return;
        };
        terminal.advance(b"\x1b[?25l");
        let mut choosing = Choosing::commands(&bindings(Mode::Normal), &terminal);
        type_text(&mut choosing, "s");
        draw_list(&mut frame, &mut terminal, &mut choosing);
        assert_eq!(
            repainted_rows_of(&frame),
            (0..u32::from(rows)).collect::<Vec<u32>>(),
            "{grid:?}"
        );
        // Typing and moving in it goes on working.
        press(&mut choosing, Key::Down);
        type_text(&mut choosing, "plit");
        draw_list(&mut frame, &mut terminal, &mut choosing);
        // Of the four it is found in alike, the one with the shortest name.
        assert_eq!(
            press(&mut choosing, Key::Enter),
            Outcome::Run(Command::Split(Direction::Up))
        );
    }
}

/// Which rows of a frame that was drawn once have something else than the
/// terminal's background on them.
fn repainted_rows_of(frame: &Screen) -> Vec<u32> {
    let rows = 0..u32::from(frame.grid_size().rows);
    let shows = |row: &u32| !all(&row_pixels(frame, *row), background());
    rows.filter(shows).collect()
}

// The list of recordings: the same list with other entries.

/// A recording called `name` in a folder of recordings, with `about` to
/// say of it.
fn recording(name: &str, about: &str) -> Found {
    Found {
        file: Path::new("recordings").join(name),
        name: name.to_owned(),
        about: about.to_owned(),
    }
}

/// What choosing the recording called `name` comes to.
fn plays(name: &str) -> Outcome {
    Outcome::Play(Path::new("recordings").join(name))
}

/// Three recordings, as they are listed: the newest first.
fn recordings() -> Vec<Found> {
    vec![
        recording("2026-10-11T14-03-22Z.cast", "37 KB, 12 s ago"),
        recording("demo.cast", "1.4 MB, 3 h ago"),
        recording("2026-10-09T08-53-20Z.cast", "1 KB, 2 d ago"),
    ]
}

#[test]
fn the_recordings_are_listed_in_the_order_given_each_with_what_is_said_of_it() {
    let terminal = Terminal::new(Size::new(60, 8));
    let mut choosing = Choosing::recordings(recordings(), &terminal);
    let overlay = shown(&mut choosing, &terminal);
    // A column of names as wide as the longest, none of keys, and the
    // rest: nothing here has keys.
    assert_eq!(
        rows(&overlay),
        [
            "play:",
            " 2026-10-11T14-03-22Z.cast  37 KB, 12 s ago",
            " demo.cast                  1.4 MB, 3 h ago",
            " 2026-10-09T08-53-20Z.cast  1 KB, 2 d ago",
        ]
    );
    // The first is the chosen one, and what is typed comes after the
    // word that says what choosing does.
    assert_eq!(chosen(&overlay, 60), [1]);
    assert_eq!(overlay.cursor, Some((6, 0)));
    assert!(choosing.takes_text());
    assert_eq!(
        press(&mut choosing, Key::Enter),
        plays("2026-10-11T14-03-22Z.cast")
    );
}

#[test]
fn a_recording_is_found_by_typing_and_chosen_with_the_keys_of_the_palette() {
    let terminal = Terminal::new(Size::new(60, 8));
    let mut choosing = Choosing::recordings(recordings(), &terminal);
    assert_eq!(press(&mut choosing, Key::Down), Outcome::Stay);
    assert_eq!(press(&mut choosing, Key::Enter), plays("demo.cast"));
    assert_eq!(press(&mut choosing, Key::End), Outcome::Stay);
    assert_eq!(
        press(&mut choosing, Key::Enter),
        plays("2026-10-09T08-53-20Z.cast")
    );

    // By its name, and by what is said of it where no name has it.
    type_text(&mut choosing, "10-09");
    assert_eq!(
        listed(&mut choosing, &terminal),
        ["play: 10-09", " 2026-10-09T08-53-20Z.cast  1 KB, 2 d ago"]
    );
    assert_eq!(
        press(&mut choosing, Key::Enter),
        plays("2026-10-09T08-53-20Z.cast")
    );
    for _ in 0..5 {
        assert_eq!(press(&mut choosing, Key::Backspace), Outcome::Stay);
    }
    type_text(&mut choosing, "MB");
    assert_eq!(
        listed(&mut choosing, &terminal),
        ["play: MB", " demo.cast                  1.4 MB, 3 h ago"]
    );
    assert_eq!(press(&mut choosing, Key::Enter), plays("demo.cast"));

    // Nothing is called what is typed: Enter has nothing to play.
    type_text(&mut choosing, "zz");
    assert_eq!(
        listed(&mut choosing, &terminal),
        ["play: MBzz", " no recording is called that"]
    );
    assert_eq!(press(&mut choosing, Key::Enter), Outcome::Stay);
    assert_eq!(press(&mut choosing, Key::Escape), Outcome::Leave);
}

#[test]
fn a_name_longer_than_names_are_given_room_for_is_cut_short() {
    let long = format!("{}.cast", "n".repeat(70));
    let found = vec![
        recording(&long, "9 KB, 1 min ago"),
        recording("b.cast", "1 KB, 1 d ago"),
    ];
    let terminal = Terminal::new(Size::new(80, 5));
    let mut choosing = Choosing::recordings(found, &terminal);
    let cut = format!(" {}\u{2026}  9 KB, 1 min ago", "n".repeat(39));
    let short = format!(" {:<40}  1 KB, 1 d ago", "b.cast");
    assert_eq!(listed(&mut choosing, &terminal), ["play:", &cut, &short]);
    // What is cut is the picture of it, and the file is the whole name's.
    assert_eq!(press(&mut choosing, Key::Enter), plays(&long));
}

// The colour schemes.

/// The list of colour schemes over a pane of `cols` by `rows` cells, with
/// `current` in use.
fn open_schemes(current: &Scheme, cols: u16, rows: u16) -> (Choosing, Terminal) {
    let terminal = Terminal::new(Size::new(cols, rows));
    (Choosing::schemes(current, &terminal), terminal)
}

/// The name of the scheme that the list has selected, for the window to be
/// shown in.
fn previewed(choosing: &Choosing) -> &'static str {
    choosing.preview().expect("a scheme is selected").name
}

#[test]
fn the_list_of_schemes_is_every_scheme_in_order_with_what_it_is_beside_it() {
    let (mut choosing, terminal) = open_schemes(schemes::DEFAULT, 60, 40);
    let first = listed(&mut choosing, &terminal);
    assert_eq!(first[0], "scheme:");
    assert_eq!(first.len(), 1 + 10);
    let name = schemes::ALL[0].name;
    assert_eq!(name, "Tabby Default");
    let width = schemes::ALL
        .iter()
        .map(|scheme| scheme.name.len())
        .max()
        .unwrap();
    assert_eq!(first[1], format!(" {name:<width$}  dark, in use"));
    assert_eq!(
        first[2],
        format!(" {:<width$}  light", schemes::ALL[1].name)
    );
    // Each says whether it is dark or light, and that it is in use only
    // where it is.
    let (mut choosing, terminal) = open_schemes(schemes::DEFAULT, 60, 5);
    for scheme in schemes::ALL {
        let overlay = shown(&mut choosing, &terminal);
        let rows = rows(&overlay);
        let selected = chosen(&overlay, 60)[0];
        let row = &rows[usize::from(selected)];
        let kind = if scheme.is_dark() { "dark" } else { "light" };
        let in_use = if std::ptr::eq(scheme, schemes::DEFAULT) {
            ", in use"
        } else {
            ""
        };
        assert!(row.starts_with(&format!(" {}", scheme.name)), "{row}");
        assert!(row.ends_with(&format!("{kind}{in_use}")), "{row}");
        press(&mut choosing, Key::Down);
    }
    assert!(choosing.takes_text());
}

#[test]
fn the_list_of_schemes_opens_on_the_scheme_in_use_and_it_is_the_one_previewed() {
    let nord = schemes::find("Nord").unwrap();
    let (mut choosing, terminal) = open_schemes(nord, 60, 12);
    assert!(std::ptr::eq(choosing.preview().unwrap(), nord));
    let overlay = shown(&mut choosing, &terminal);
    let rows = rows(&overlay);
    // It is on show and the chosen row, and says that it is in use.
    let at = rows.iter().position(|row| row.contains("Nord")).unwrap();
    assert!(rows[at].ends_with("dark, in use"), "{}", rows[at]);
    assert_eq!(chosen(&overlay, 60), [at as u16]);
    assert_eq!(
        rows.iter().filter(|row| row.contains("in use")).count(),
        1,
        "{rows:?}"
    );
}

#[test]
fn moving_the_selection_changes_the_scheme_that_is_previewed() {
    let (mut choosing, _terminal) = open_schemes(schemes::DEFAULT, 60, 12);
    assert_eq!(previewed(&choosing), "Tabby Default");
    let steps = [
        (Key::Down, schemes::ALL[1].name),
        (Key::Down, schemes::ALL[2].name),
        (Key::Up, schemes::ALL[1].name),
        (Key::End, schemes::ALL[schemes::ALL.len() - 1].name),
        (Key::Home, schemes::ALL[0].name),
        (Key::PageDown, schemes::ALL[9].name),
    ];
    for (key, name) in steps {
        assert_eq!(press(&mut choosing, key), Outcome::Stay, "{key:?}");
        assert_eq!(previewed(&choosing), name, "{key:?}");
    }
}

#[test]
fn what_is_typed_narrows_the_schemes_and_the_best_find_is_previewed() {
    let (mut choosing, terminal) = open_schemes(schemes::DEFAULT, 60, 12);
    type_text(&mut choosing, "solarized");
    assert_eq!(previewed(&choosing), "Solarized Dark");
    press(&mut choosing, Key::Down);
    assert_eq!(previewed(&choosing), "Solarized Light");
    let rows = listed(&mut choosing, &terminal);
    assert_eq!(rows.len(), 3, "{rows:?}");
    // Nothing is found: no scheme is previewed, and Enter does nothing.
    type_text(&mut choosing, "zzz");
    assert_eq!(choosing.preview(), None);
    assert_eq!(press(&mut choosing, Key::Enter), Outcome::Stay);
    assert_eq!(
        listed(&mut choosing, &terminal),
        ["scheme: solarizedzzz", " no colour scheme is called that"]
    );
}

#[test]
fn enter_keeps_the_scheme_that_is_selected_and_escape_keeps_nothing() {
    let (mut choosing, _terminal) = open_schemes(schemes::DEFAULT, 60, 12);
    press(&mut choosing, Key::Down);
    press(&mut choosing, Key::Down);
    let third = &schemes::ALL[2];
    assert_eq!(press(&mut choosing, Key::Enter), Outcome::Scheme(third));

    let (mut choosing, _terminal) = open_schemes(schemes::DEFAULT, 60, 12);
    press(&mut choosing, Key::Down);
    assert_eq!(press(&mut choosing, Key::Escape), Outcome::Leave);
    // Backspace on nothing typed closes it too, as it does the palette.
    assert_eq!(press(&mut choosing, Key::Backspace), Outcome::Leave);
}

#[test]
fn the_other_lists_have_no_scheme_to_preview() {
    let (mut palette, _terminal) = open(100, 30);
    assert_eq!(palette.preview(), None);
    type_text(&mut palette, "scheme");
    assert_eq!(palette.preview(), None);
    let terminal = Terminal::new(Size::new(80, 5));
    let recordings = Choosing::recordings(recordings(), &terminal);
    assert_eq!(recordings.preview(), None);
}

#[test]
fn the_command_for_the_schemes_is_in_the_palette_and_is_run_from_it() {
    let (mut choosing, _terminal) = open(100, 30);
    type_text(&mut choosing, "choose_color");
    assert_eq!(
        press(&mut choosing, Key::Enter),
        Outcome::Run(Command::ChooseColorScheme)
    );
}

// The profiles.

fn work() -> Profile {
    let ssh = Ssh {
        user: Some("me".to_owned()),
        port: Some(22),
        ..Ssh::to("work.example.com")
    };
    Profile {
        name: "Work".to_owned(),
        ..Profile::connecting(ssh)
    }
}

fn wsl() -> Profile {
    let args = vec!["-d".into(), "Debian".into()];
    Profile {
        name: "WSL: Debian".to_owned(),
        ..Profile::program("wsl.exe", args)
    }
}

fn cmd() -> Profile {
    Profile {
        name: "Command Prompt".to_owned(),
        ..Profile::program("cmd.exe", Vec::new())
    }
}

/// The list of the three profiles above, over a terminal of 80 by 12 cells.
fn profiles() -> (Choosing, Terminal) {
    let terminal = Terminal::new(Size::new(80, 12));
    let choosing = Choosing::profiles(&[work(), wsl(), cmd()], &terminal);
    (choosing, terminal)
}

/// A row of the list of profiles: the name, and what it runs.
fn profile_row(name: &str, runs: &str) -> String {
    format!(" {name:<36}  {runs}")
}

fn connects_to(ssh: Ssh) -> Outcome {
    Outcome::Connect(Run::Ssh(ssh))
}

#[test]
fn the_profiles_are_listed_in_the_order_given_each_with_what_it_runs() {
    let (mut choosing, terminal) = profiles();
    assert!(choosing.takes_text());
    assert_eq!(
        listed(&mut choosing, &terminal),
        [
            "profile:",
            &profile_row("Work", "ssh me@work.example.com:22"),
            &profile_row("WSL: Debian", "wsl.exe -d Debian"),
            &profile_row("Command Prompt", "cmd.exe"),
            &profile_row("New profile", "Fill in a form"),
        ]
    );
    let overlay = shown(&mut choosing, &terminal);
    assert_eq!(chosen(&overlay, 80), [1]);
    assert_eq!(overlay.cursor, Some((9, 0)));
}

#[test]
fn enter_opens_the_profile_that_is_selected() {
    let (mut choosing, _terminal) = profiles();
    assert_eq!(
        press(&mut choosing, Key::Enter),
        Outcome::Launch(Box::new(work()))
    );
    press(&mut choosing, Key::Down);
    press(&mut choosing, Key::Down);
    assert_eq!(
        press(&mut choosing, Key::Enter),
        Outcome::Launch(Box::new(cmd()))
    );
    assert_eq!(press(&mut choosing, Key::Escape), Outcome::Leave);
}

#[test]
fn what_is_typed_narrows_the_profiles_by_name_and_by_what_they_run() {
    let (mut choosing, terminal) = profiles();
    type_text(&mut choosing, "deb");
    assert_eq!(
        listed(&mut choosing, &terminal),
        [
            "profile: deb",
            &profile_row("WSL: Debian", "wsl.exe -d Debian")
        ]
    );
    assert_eq!(
        press(&mut choosing, Key::Enter),
        Outcome::Launch(Box::new(wsl()))
    );
    // By what it runs, where the name has none of it.
    for _ in 0..3 {
        press(&mut choosing, Key::Backspace);
    }
    type_text(&mut choosing, "example");
    assert_eq!(names(&mut choosing, &terminal), ["Work"]);
}

#[test]
fn a_place_to_connect_to_is_listed_first_and_selected_and_enter_connects_there() {
    let (mut choosing, terminal) = profiles();
    type_text(&mut choosing, "me@build:2222");
    let connect = format!(
        " {:<36}  Open a tab that runs ssh",
        "Connect to me@build:2222"
    );
    let save = profile_row("Save me@build:2222 as a profile", "Fill in a form");
    assert_eq!(
        listed(&mut choosing, &terminal),
        ["profile: me@build:2222", &connect, &save]
    );
    let overlay = shown(&mut choosing, &terminal);
    assert_eq!(chosen(&overlay, 80), [1]);
    let ssh = Ssh {
        user: Some("me".to_owned()),
        port: Some(2222),
        ..Ssh::to("build")
    };
    assert_eq!(press(&mut choosing, Key::Enter), connects_to(ssh));

    // Also with the scheme of an address, and where a profile is listed
    // too, which is then below it.
    for _ in 0.."me@build:2222".len() {
        press(&mut choosing, Key::Backspace);
    }
    type_text(&mut choosing, "ssh://me@work");
    let rows = names(&mut choosing, &terminal);
    assert_eq!(rows[0], "Connect");
    let ssh = Ssh {
        user: Some("me".to_owned()),
        ..Ssh::to("work")
    };
    assert_eq!(press(&mut choosing, Key::Enter), connects_to(ssh));
}

#[test]
fn a_profile_that_is_listed_beside_a_place_to_connect_to_is_one_step_down() {
    let (mut choosing, terminal) = profiles();
    // `me@work` finds `Work` too, by its name and what it runs.
    type_text(&mut choosing, "me@work");
    assert_eq!(
        listed(&mut choosing, &terminal)[1..],
        [
            format!(" {:<36}  Open a tab that runs ssh", "Connect to me@work"),
            profile_row("Save me@work as a profile", "Fill in a form"),
            profile_row("Work", "ssh me@work.example.com:22"),
        ]
    );
    // The places to connect to and to save are the first two, and a profile
    // is the one after them.
    press(&mut choosing, Key::Down);
    press(&mut choosing, Key::Down);
    assert_eq!(
        press(&mut choosing, Key::Enter),
        Outcome::Launch(Box::new(work()))
    );
}

#[test]
fn a_host_that_is_a_word_alone_is_offered_only_where_no_profile_is_listed_for_it() {
    let (mut choosing, terminal) = profiles();
    // A word that finds a profile is more likely a name.
    type_text(&mut choosing, "work");
    assert_eq!(names(&mut choosing, &terminal), ["Work"]);
    assert_eq!(
        press(&mut choosing, Key::Enter),
        Outcome::Launch(Box::new(work()))
    );
    for _ in 0..4 {
        press(&mut choosing, Key::Backspace);
    }
    // One that finds none is a host to connect to.
    type_text(&mut choosing, "zebra");
    assert_eq!(names(&mut choosing, &terminal), ["Connect", "Save"]);
    assert_eq!(
        press(&mut choosing, Key::Enter),
        connects_to(Ssh::to("zebra"))
    );
    // An address of the internet is a place to connect to at any rate.
    for _ in 0..5 {
        press(&mut choosing, Key::Backspace);
    }
    type_text(&mut choosing, "10.0.0.1");
    assert_eq!(names(&mut choosing, &terminal)[0], "Connect");
}

/// The list of the three profiles above, to choose what a pane runs.
fn switching() -> (Choosing, Terminal) {
    let terminal = Terminal::new(Size::new(80, 12));
    let choosing = Choosing::switching(&[work(), wsl(), cmd()], &terminal);
    (choosing, terminal)
}

#[test]
fn the_profiles_to_switch_to_are_the_same_list_with_a_sign_of_its_own() {
    let (mut choosing, terminal) = switching();
    assert!(choosing.takes_text());
    assert_eq!(
        listed(&mut choosing, &terminal),
        [
            "switch to:",
            &profile_row("Work", "ssh me@work.example.com:22"),
            &profile_row("WSL: Debian", "wsl.exe -d Debian"),
            &profile_row("Command Prompt", "cmd.exe"),
            &profile_row("New profile", "Fill in a form"),
        ]
    );
    type_text(&mut choosing, "deb");
    assert_eq!(
        listed(&mut choosing, &terminal)[..2],
        [
            "switch to: deb",
            &profile_row("WSL: Debian", "wsl.exe -d Debian")
        ]
    );
}

#[test]
fn enter_switches_to_the_profile_that_is_selected_and_does_not_open_it() {
    let (mut choosing, _terminal) = switching();
    assert_eq!(
        press(&mut choosing, Key::Enter),
        Outcome::Switch(Box::new(work()))
    );
    press(&mut choosing, Key::Down);
    press(&mut choosing, Key::Down);
    assert_eq!(
        press(&mut choosing, Key::Enter),
        Outcome::Switch(Box::new(cmd()))
    );
    assert_eq!(press(&mut choosing, Key::Escape), Outcome::Leave);
}

#[test]
fn a_place_typed_is_run_in_the_pane_and_is_said_to_be() {
    let (mut choosing, terminal) = switching();
    type_text(&mut choosing, "me@build:2222");
    let connect = format!(" {:<36}  Run ssh in this pane", "Connect to me@build:2222");
    let save = profile_row("Save me@build:2222 as a profile", "Fill in a form");
    assert_eq!(
        listed(&mut choosing, &terminal),
        ["switch to: me@build:2222", &connect, &save]
    );
    let ssh = Ssh {
        user: Some("me".to_owned()),
        port: Some(2222),
        ..Ssh::to("build")
    };
    assert_eq!(
        press(&mut choosing, Key::Enter),
        Outcome::SwitchConnect(Run::Ssh(ssh))
    );

    // A Telnet address and a serial port are said as what they are.
    for _ in 0.."me@build:2222".len() {
        press(&mut choosing, Key::Backspace);
    }
    type_text(&mut choosing, "telnet://switch.example.com");
    let row = listed(&mut choosing, &terminal)[1].clone();
    assert!(row.starts_with(" Connect to switch"), "{row}");
    assert!(
        row.ends_with("Make a Telnet connection in this pane"),
        "{row}"
    );
    assert!(matches!(
        press(&mut choosing, Key::Enter),
        Outcome::SwitchConnect(Run::Telnet(_))
    ));
}

#[test]
fn what_is_neither_a_profile_nor_a_place_leaves_enter_with_nothing_to_do() {
    let (mut choosing, terminal) = profiles();
    type_text(&mut choosing, "no such thing");
    assert_eq!(
        listed(&mut choosing, &terminal),
        [
            "profile: no such thing",
            " no profile is called that, and it is no place to connect to"
        ]
    );
    assert_eq!(press(&mut choosing, Key::Enter), Outcome::Stay);
    // A list of no profiles at all lists the new one, and the places.
    let terminal = Terminal::new(Size::new(80, 12));
    let mut choosing = Choosing::profiles(&[], &terminal);
    assert_eq!(
        listed(&mut choosing, &terminal),
        ["profile:", &profile_row("New profile", "Fill in a form")]
    );
    assert_eq!(press(&mut choosing, Key::Enter), Outcome::NewProfile);
    type_text(&mut choosing, "me@host");
    assert_eq!(
        press(&mut choosing, Key::Enter),
        connects_to(Ssh {
            user: Some("me".to_owned()),
            ..Ssh::to("host")
        })
    );
}

#[test]
fn the_keys_of_a_command_that_do_not_fit_the_column_show_the_first_of_them_whole() {
    let keys = vec!["ctrl+shift+t".to_owned(), "ctrl+shift+e".to_owned()];
    let fitted = fit_keys(Entry {
        name: "x".into(),
        description: "y".into(),
        keys: keys.clone(),
    });
    // 12 and 2 and 12 cells: 26, and the column has 24.
    assert_eq!(fitted.keys, ["ctrl+shift+t"]);
    let two = vec!["ctrl+f".to_owned(), "pagedown".to_owned()];
    let fitted = fit_keys(Entry {
        name: "x".into(),
        description: "y".into(),
        keys: two.clone(),
    });
    assert_eq!(fitted.keys, two);
    // A first key that is longer than the column is the first all the same.
    let long = vec!["a".repeat(30), "b".to_owned()];
    let fitted = fit_keys(Entry {
        name: "x".into(),
        description: "y".into(),
        keys: long,
    });
    assert_eq!(fitted.keys, ["a".repeat(30)]);
}

// The colours and the menu of a tab.

#[test]
fn the_list_of_colours_has_none_first_and_each_choice_is_its_colour() {
    let terminal = Terminal::new(Size::new(60, 9));
    let mut choosing = Choosing::tab_colors(&terminal);
    let listed = listed(&mut choosing, &terminal);
    assert_eq!(listed[0], "colour:");
    let names: Vec<&str> = listed[1..]
        .iter()
        .map(|row| row.split_whitespace().next().unwrap())
        .collect();
    assert_eq!(
        names,
        ["No", "Blue", "Green", "Orange", "Purple", "Red", "Yellow"]
    );
    // No keys have a column, as no colour has any.
    assert_eq!(choosing.keys_width, 0);
    assert_eq!(press(&mut choosing, Key::Enter), Outcome::TabColor(None));
    press(&mut choosing, Key::Down);
    let blue = Some(Rgb(0x02, 0x75, 0xd8));
    assert_eq!(press(&mut choosing, Key::Enter), Outcome::TabColor(blue));
    assert_eq!(press(&mut choosing, Key::Escape), Outcome::Leave);

    // Found by name, or by the number that is its description.
    type_text(&mut choosing, "yel");
    let yellow = Some(Rgb(0xff, 0xd5, 0x00));
    assert_eq!(press(&mut choosing, Key::Enter), Outcome::TabColor(yellow));
}

#[test]
fn the_menu_of_a_tab_runs_the_command_of_the_entry_chosen_and_shows_its_keys() {
    let terminal = Terminal::new(Size::new(100, 14));
    let mut choosing = Choosing::tab_menu(&bindings(Mode::Normal), Watch::default(), &terminal);
    let rows = listed(&mut choosing, &terminal);
    assert_eq!(rows[0], "tab:");
    // The name column is as wide as the longest name of the menu.
    assert_eq!(
        rows[1],
        format!(
            " {:<MENU_NAME$}  {:<KEYS$}  {RENAME_TAB}",
            "Rename tab", "g r"
        )
    );
    assert_eq!(rows.len(), 1 + 10);
    assert_eq!(
        press(&mut choosing, Key::Enter),
        Outcome::Run(Command::RenameTab)
    );

    // Each entry is of the command listed with it, down to the last.
    let commands = [
        Command::RenameTab,
        Command::SetTabColor,
        Command::MoveTabLeft,
        Command::MoveTabRight,
        Command::TogglePinTab,
        Command::DuplicateTab,
        Command::SaveProfile,
        Command::CopyCurrentPath,
        Command::ToggleNotifyOnActivity,
        Command::ToggleNotifyWhenDone,
        Command::MoveTabToNewWindow,
        Command::Split(Direction::Right),
        Command::Split(Direction::Down),
        Command::Split(Direction::Left),
        Command::Split(Direction::Up),
        Command::CloseTab,
        Command::CloseOtherTabs,
        Command::CloseTabsToTheRight,
        Command::CloseTabsToTheLeft,
    ];
    for (place, command) in commands.into_iter().enumerate() {
        let mut choosing = Choosing::tab_menu(&bindings(Mode::Normal), Watch::default(), &terminal);
        for _ in 0..place {
            press(&mut choosing, Key::Down);
        }
        assert_eq!(press(&mut choosing, Key::Enter), Outcome::Run(command));
    }

    // Typed text finds an entry, in what it does as well as in its name.
    type_text(&mut choosing, "other");
    assert_eq!(
        press(&mut choosing, Key::Enter),
        Outcome::Run(Command::CloseOtherTabs)
    );
    assert_eq!(press(&mut choosing, Key::Escape), Outcome::Leave);
}

/// The names of the entries that the menu of a tab lists, as they are shown.
fn tab_menu_names(watch: Watch) -> Vec<String> {
    let terminal = Terminal::new(Size::new(100, 30));
    let mut choosing = Choosing::tab_menu(&bindings(Mode::Normal), watch, &terminal);
    let rows = listed(&mut choosing, &terminal);
    rows.iter()
        .skip(1)
        .map(|row| row.split("  ").next().unwrap().trim().to_owned())
        .collect()
}

#[test]
fn the_menu_of_a_tab_shows_which_of_its_notifications_are_on_in_a_box_before_the_name() {
    let mut watch = Watch::default();
    let off = tab_menu_names(watch);
    assert!(
        off.contains(&"[ ] Notify on activity".to_owned()),
        "{off:?}"
    );
    assert!(off.contains(&"[ ] Notify when done".to_owned()));

    watch.toggle_on_activity();
    let activity = tab_menu_names(watch);
    assert!(activity.contains(&"[x] Notify on activity".to_owned()));
    assert!(activity.contains(&"[ ] Notify when done".to_owned()));

    watch.toggle_when_done();
    watch.toggle_on_activity();
    let done = tab_menu_names(watch);
    assert!(done.contains(&"[ ] Notify on activity".to_owned()));
    assert!(done.contains(&"[x] Notify when done".to_owned()));

    // Nothing else of the menu has a box.
    let boxes = done.iter().filter(|name| name.starts_with('[')).count();
    assert_eq!(boxes, 2);
}

#[test]
fn a_notification_is_found_by_its_name_whatever_the_box_says_and_chosen_as_a_command() {
    let terminal = Terminal::new(Size::new(100, 14));
    let mut watch = Watch::default();
    watch.toggle_when_done();
    let mut choosing = Choosing::tab_menu(&bindings(Mode::Normal), watch, &terminal);
    type_text(&mut choosing, "when done");
    assert_eq!(
        press(&mut choosing, Key::Enter),
        Outcome::Run(Command::ToggleNotifyWhenDone)
    );
}

// Keeping profiles.

fn ssh_profile(name: &str, group: Option<&str>) -> Profile {
    Profile {
        name: name.to_owned(),
        group: group.map(str::to_owned),
        ..Profile::connecting(Ssh::to("host.example.com"))
    }
}

fn host_to_save() -> Run {
    Run::Ssh(Ssh {
        user: Some("me".to_owned()),
        port: Some(2222),
        ..Ssh::to("build")
    })
}

#[test]
fn the_second_entry_of_a_place_to_connect_to_has_the_form_of_a_profile_made_of_it() {
    let (mut choosing, _terminal) = profiles();
    type_text(&mut choosing, "me@build:2222");
    press(&mut choosing, Key::Down);
    assert_eq!(
        press(&mut choosing, Key::Enter),
        Outcome::SaveConnection(host_to_save())
    );
    // The same where the list is of what a pane is to run.
    let (mut choosing, _terminal) = switching();
    type_text(&mut choosing, "me@build:2222");
    press(&mut choosing, Key::Down);
    assert_eq!(
        press(&mut choosing, Key::Enter),
        Outcome::SaveConnection(host_to_save())
    );
    // Telnet and serial places are kept too.
    let (mut choosing, _terminal) = profiles();
    type_text(&mut choosing, "COM3");
    press(&mut choosing, Key::Down);
    assert!(matches!(
        press(&mut choosing, Key::Enter),
        Outcome::SaveConnection(Run::Serial(_))
    ));
}

#[test]
fn no_entry_to_save_is_made_where_none_to_connect_is() {
    let (mut choosing, terminal) = profiles();
    type_text(&mut choosing, "no such thing");
    let rows = listed(&mut choosing, &terminal);
    assert!(rows.iter().all(|row| !row.contains("Save")), "{rows:?}");
}

#[test]
fn the_last_entry_of_the_profiles_opens_the_form_of_a_new_one_and_is_found_by_typing() {
    let (mut choosing, terminal) = profiles();
    press(&mut choosing, Key::End);
    assert_eq!(press(&mut choosing, Key::Enter), Outcome::NewProfile);
    // It is filtered like the rest.
    for text in ["new prof", "np"] {
        let (mut choosing, terminal) = profiles();
        type_text(&mut choosing, text);
        assert_eq!(names(&mut choosing, &terminal)[0], "New", "{text}");
        assert_eq!(press(&mut choosing, Key::Enter), Outcome::NewProfile);
    }
    type_text(&mut choosing, "deb");
    assert_eq!(names(&mut choosing, &terminal), ["WSL:"]);
    // A list to switch with has it too.
    let (mut choosing, _terminal) = switching();
    press(&mut choosing, Key::End);
    assert_eq!(press(&mut choosing, Key::Enter), Outcome::NewProfile);
}

#[test]
fn ctrl_e_has_the_selected_profile_edited_and_shift_delete_has_it_asked_whether_to_delete() {
    let (mut choosing, _terminal) = profiles();
    assert_eq!(
        choosing.key(Key::Char('e'), Mods::CTRL),
        Outcome::EditProfile(Box::new(work()))
    );
    assert_eq!(
        choosing.key(Key::Delete, Mods::SHIFT),
        Outcome::AskDeleteProfile("Work".to_owned())
    );
    press(&mut choosing, Key::Down);
    assert_eq!(
        choosing.key(Key::Char('e'), Mods::CTRL),
        Outcome::EditProfile(Box::new(wsl()))
    );
    assert_eq!(
        choosing.key(Key::Delete, Mods::SHIFT),
        Outcome::AskDeleteProfile("WSL: Debian".to_owned())
    );
    // Of what the list shows after typing, the selected one.
    type_text(&mut choosing, "prompt");
    assert_eq!(
        choosing.key(Key::Char('e'), Mods::CTRL),
        Outcome::EditProfile(Box::new(cmd()))
    );
    // The same in the list to switch with.
    let (mut choosing, _terminal) = switching();
    assert_eq!(
        choosing.key(Key::Char('e'), Mods::CTRL),
        Outcome::EditProfile(Box::new(work()))
    );
}

#[test]
fn the_keys_that_work_on_a_profile_do_nothing_where_none_is_selected() {
    let (mut choosing, _terminal) = profiles();
    // The entry for a new profile, and the entries made of what is typed.
    press(&mut choosing, Key::End);
    assert_eq!(choosing.key(Key::Char('e'), Mods::CTRL), Outcome::Stay);
    assert_eq!(choosing.key(Key::Delete, Mods::SHIFT), Outcome::Stay);
    let (mut choosing, _terminal) = profiles();
    type_text(&mut choosing, "me@build");
    assert_eq!(choosing.key(Key::Char('e'), Mods::CTRL), Outcome::Stay);
    assert_eq!(choosing.key(Key::Delete, Mods::SHIFT), Outcome::Stay);
    // Nothing listed.
    type_text(&mut choosing, " no such thing");
    assert_eq!(choosing.key(Key::Char('e'), Mods::CTRL), Outcome::Stay);
    // Delete without shift, and the letter without control, are other keys.
    let (mut choosing, _terminal) = profiles();
    assert_eq!(press(&mut choosing, Key::Delete), Outcome::Stay);
    assert_eq!(choosing.key(Key::Delete, Mods::CTRL), Outcome::Stay);
    type_text(&mut choosing, "e");
    assert_eq!(choosing.key(Key::Char('e'), Mods::ALT), Outcome::Stay);
}

#[test]
fn the_other_lists_have_no_keys_to_edit_or_delete() {
    let terminal = Terminal::new(Size::new(80, 12));
    let mut choosing = Choosing::recordings(Vec::new(), &terminal);
    assert_eq!(choosing.key(Key::Char('e'), Mods::CTRL), Outcome::Stay);
    assert_eq!(choosing.key(Key::Delete, Mods::SHIFT), Outcome::Stay);
    let (mut choosing, _terminal) = open(100, 30);
    assert_eq!(choosing.key(Key::Char('e'), Mods::CTRL), Outcome::Stay);
    assert_eq!(choosing.key(Key::Delete, Mods::SHIFT), Outcome::Stay);
}

#[test]
fn the_profiles_of_a_group_are_listed_with_the_group_before_the_name_and_found_by_it() {
    let terminal = Terminal::new(Size::new(80, 12));
    let profiles = [
        ssh_profile("build", Some("Work")),
        ssh_profile("test", Some("Work")),
        ssh_profile("home", None),
    ];
    let mut choosing = Choosing::profiles(&profiles, &terminal);
    assert_eq!(
        names(&mut choosing, &terminal),
        ["Work", "Work", "home", "New"]
    );
    let rows = listed(&mut choosing, &terminal);
    assert!(rows[1].starts_with(" Work \u{203a} build"), "{rows:?}");
    assert!(rows[2].starts_with(" Work \u{203a} test"), "{rows:?}");
    // The group is a part of what is typed. Of two that are found alike the
    // shorter name comes first, as in any list.
    type_text(&mut choosing, "work");
    let rows = listed(&mut choosing, &terminal);
    assert!(rows[1].starts_with(" Work \u{203a} test"), "{rows:?}");
    assert!(rows[2].starts_with(" Work \u{203a} build"), "{rows:?}");
    assert_eq!(rows.len(), 3);
    // Choosing one is of the profile itself.
    assert_eq!(
        press(&mut choosing, Key::Enter),
        Outcome::Launch(Box::new(ssh_profile("test", Some("Work"))))
    );
}

#[test]
fn the_list_to_edit_has_the_profiles_alone_and_choosing_one_has_its_form_opened() {
    let terminal = Terminal::new(Size::new(80, 12));
    let mut choosing = Choosing::editing(&[work(), wsl(), cmd()], &terminal);
    assert_eq!(
        listed(&mut choosing, &terminal),
        [
            "edit profile:",
            &format!(" {:<14}  ssh me@work.example.com:22", "Work"),
            &format!(" {:<14}  wsl.exe -d Debian", "WSL: Debian"),
            &format!(" {:<14}  cmd.exe", "Command Prompt"),
        ]
    );
    // What is typed that is a place makes no entry to connect to.
    type_text(&mut choosing, "me@build");
    let rows = listed(&mut choosing, &terminal);
    assert_eq!(rows[1], " no profile is called that");
    press(&mut choosing, Key::Backspace);
    for _ in 0.."me@build".len() {
        press(&mut choosing, Key::Backspace);
    }
    type_text(&mut choosing, "wsl");
    assert_eq!(
        press(&mut choosing, Key::Enter),
        Outcome::EditProfile(Box::new(wsl()))
    );
}

#[test]
fn the_list_to_delete_has_the_profiles_alone_and_choosing_one_asks_whether_to_delete_it() {
    let terminal = Terminal::new(Size::new(80, 12));
    let mut choosing = Choosing::deleting(&[work(), wsl()], &terminal);
    assert_eq!(names(&mut choosing, &terminal), ["Work", "WSL:"]);
    assert!(listed(&mut choosing, &terminal)[0].starts_with("delete profile:"));
    press(&mut choosing, Key::Down);
    assert_eq!(
        press(&mut choosing, Key::Enter),
        Outcome::AskDeleteProfile("WSL: Debian".to_owned())
    );
}
