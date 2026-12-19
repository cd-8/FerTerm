use std::collections::HashSet;

use super::*;
use crate::command::{Direction, Mode, Motion, ScrollAmount};
use crate::input::Keymap;

/// More rows than there are commands: a list that is on show whole.
const ALL_ROWS: usize = 200;

/// The entries of the program, with the keys of normal mode.
fn commands() -> Vec<Entry> {
    entries(&Keymap::default().bindings(Mode::Normal))
}

/// A palette of the program's commands with `height` rows on show.
fn palette(height: usize) -> Palette {
    Palette::new(commands(), height)
}

/// The names on the rows on show, from the top.
fn names(palette: &Palette) -> Vec<&str> {
    palette.rows().map(|row| row.name).collect()
}

/// The names that are listed when `typed` is typed, in the order of the
/// list.
fn listed(typed: &str) -> Vec<&'static str> {
    let mut palette = palette(ALL_ROWS);
    palette.type_text(typed);
    let rows = palette.rows();
    rows.map(|row| row.name)
        .map(|name| name.parse::<Command>().unwrap().name())
        .collect()
}

/// The command that the selected entry stands for, in a palette of the
/// program's commands: the one at its place among all of them.
fn chosen(palette: &Palette) -> Option<Command> {
    palette.chosen().map(|place| Command::ALL[place])
}

/// The name of the selected entry, which is checked to be on show and the
/// one that would be run.
fn selected(palette: &Palette) -> Option<&str> {
    let rows: Vec<Row> = palette.rows().filter(|row| row.selected).collect();
    assert!(rows.len() <= 1, "{rows:?}");
    let name = rows.first().map(|row| row.name);
    assert_eq!(name, chosen(palette).map(Command::name));
    name
}

/// An entry of a made-up name, for what does not depend on the commands
/// there are.
fn entry(name: &'static str, description: &'static str) -> Entry {
    Entry {
        name: name.into(),
        description: description.into(),
        keys: Vec::new(),
    }
}

// The entries.

#[test]
fn there_is_an_entry_for_every_command_with_its_name_and_what_it_does() {
    let entries = commands();
    assert_eq!(entries.len(), Command::ALL.len());
    // In the order of the commands, which is how an entry is known to be
    // that of its command.
    for (entry, command) in entries.iter().zip(Command::ALL) {
        assert_eq!(entry.name, command.name());
        assert_eq!(entry.description, command.description());
        assert!(!entry.description.is_empty(), "`{}`", entry.name);
    }
}

#[test]
fn an_entry_has_the_keys_that_run_its_command() {
    let keys_of = |entries: &[Entry], command: Command| -> Vec<String> {
        let entry = entries.iter().find(|entry| entry.name == command.name());
        entry.unwrap().keys.clone()
    };
    let normal = commands();
    assert_eq!(keys_of(&normal, Command::Quit), ["Z Z"]);
    assert_eq!(keys_of(&normal, Command::Move(Motion::Down)), ["j", "down"]);
    assert_eq!(
        keys_of(&normal, Command::ScrollDown(ScrollAmount::Page)),
        ["ctrl+f", "pagedown"]
    );
    assert_eq!(
        keys_of(&normal, Command::Split(Direction::Up)),
        ["ctrl+shift+k", "ctrl+shift+up"]
    );
    assert_eq!(keys_of(&normal, Command::ClosePane), ["ctrl+shift+w"]);
    assert_eq!(keys_of(&normal, Command::NewTab), ["ctrl+t"]);
    assert_eq!(keys_of(&normal, Command::CloseTab), ["ctrl+w"]);
    assert_eq!(
        keys_of(&normal, Command::IncreaseFontSize),
        ["ctrl+=", "ctrl++"]
    );
    // Copying has no key in normal mode, and is listed all the same.
    assert_eq!(keys_of(&normal, Command::Copy), [] as [&str; 0]);

    // Every key listed is one that runs the command of its entry.
    let mut keymap = Keymap::new();
    for (entry, &command) in normal.iter().zip(Command::ALL) {
        for keys in &entry.keys {
            assert_eq!(keymap.bind(Mode::Normal, keys, command), Ok(()));
        }
    }
    assert_eq!(
        keymap.bindings(Mode::Normal).len(),
        Keymap::default().bindings(Mode::Normal).len()
    );
}

#[test]
fn the_keys_of_several_modes_are_listed_once_each() {
    let keymap = Keymap::default();
    let mut bindings = keymap.bindings(Mode::Insert);
    bindings.extend(keymap.bindings(Mode::Normal));
    bindings.extend(keymap.bindings(Mode::Visual));
    let entries = entries(&bindings);
    let keys_of = |command: Command| -> &[String] {
        let entry = entries.iter().find(|entry| entry.name == command.name());
        &entry.unwrap().keys
    };
    // Bound alike in all three, and so there once.
    assert_eq!(keys_of(Command::IncreaseFontSize), ["ctrl+=", "ctrl++"]);
    assert_eq!(keys_of(Command::Move(Motion::Down)), ["j", "down"]);
    // In the order of the modes given.
    assert_eq!(keys_of(Command::Copy), ["ctrl+shift+c"]);
    assert_eq!(
        keys_of(Command::Paste),
        ["ctrl+shift+v", "shift+insert", "p"]
    );
    assert_eq!(
        keys_of(Command::EnterMode(Mode::Normal)),
        ["ctrl+shift+space", "v", "esc"]
    );

    // Without bindings, the entries are all there without keys.
    let bare = super::entries(&[]);
    assert_eq!(bare.len(), Command::ALL.len());
    assert!(bare.iter().all(|entry| entry.keys.is_empty()));
}

// The order of the list.

#[test]
fn with_nothing_typed_every_command_is_listed_in_the_order_given() {
    let all: Vec<&str> = Command::ALL.iter().map(|command| command.name()).collect();
    assert_eq!(listed(""), all);
    assert_eq!(listed("   "), all, "blanks are nothing");

    // And nothing is picked out.
    let palette = palette(ALL_ROWS);
    assert_eq!(palette.query(), "");
    let mut rows = palette.rows();
    assert!(rows.all(|row| row.name_hits.is_empty() && row.description_hits.is_empty()));
    assert_eq!(palette.rows().count(), Command::ALL.len());
}

/// What a user types, and the commands that the list then starts with.
const FOUND_FIRST: &[(&str, &[&str])] = &[
    // A whole name, and the start of names.
    ("quit", &["quit"]),
    ("paste", &["paste"]),
    (
        "split",
        &["split_up", "split_left", "split_down", "split_right"],
    ),
    (
        "search",
        &[
            "search_next",
            "search_forward",
            "search_backward",
            "search_previous",
        ],
    ),
    ("close", &["close_tab", "close_pane"]),
    (
        "e",
        &[
            "explode_tab",
            "enter_insert",
            "enter_normal",
            "enter_visual",
            "edit_profile",
            "equalize_panes",
        ],
    ),
    // A word of names: the one that it starts first, and then the shortest.
    ("tab", &["tab_menu", "new_tab", "next_tab", "close_tab"]),
    (
        "font",
        &[
            "reset_font_size",
            "increase_font_size",
            "decrease_font_size",
        ],
    ),
    (
        "up",
        &[
            "move_up",
            "split_up",
            "focus_pane_up",
            "scroll_line_up",
            "scroll_page_up",
            "resize_pane_up",
            "scroll_half_page_up",
        ],
    ),
    (
        "word",
        &["move_word_end", "move_word_forward", "move_word_backward"],
    ),
    ("visual", &["enter_visual", "enter_visual_line"]),
    (
        "pane",
        &[
            "close_pane",
            "restart_pane",
            "focus_pane_up",
            "resize_pane_up",
            "equalize_panes",
            "focus_pane_left",
            "focus_pane_down",
            "focus_next_pane",
            "focus_pane_right",
        ],
    ),
    // The start of the name before the start of a later word.
    ("next", &["next_tab", "search_next"]),
    ("prev", &["previous_tab", "search_previous"]),
    (
        "s",
        &[
            "split_up",
            "select_all",
            "split_left",
            "split_down",
            "search_next",
        ],
    ),
    // The first letters of words.
    (
        "sd",
        &["split_down", "scroll_line_down", "scroll_page_down"],
    ),
    ("sh", &["scroll_half_page_up", "scroll_half_page_down"]),
    (
        "nt",
        &[
            "new_tab",
            "next_tab",
            "hint_copy",
            "hint_open",
            "enter_insert",
        ],
    ),
    (
        "fs",
        &[
            "reset_font_size",
            "increase_font_size",
            "decrease_font_size",
        ],
    ),
    ("hp", &["scroll_half_page_up", "scroll_half_page_down"]),
    ("ml", &["move_left", "move_line_end", "move_tab_left"]),
    // A run of characters before the same characters apart.
    (
        "ins",
        &["enter_insert", "increase_font_size", "move_line_start"],
    ),
    ("st", &["move_line_start"]),
    // Some of one word and some of the next.
    ("splitr", &["split_right"]),
    ("newt", &["new_tab"]),
    ("scrpd", &["scroll_page_down"]),
];

#[test]
fn what_is_typed_finds_first_what_a_user_would_expect() {
    for &(typed, first) in FOUND_FIRST {
        let listed = listed(typed);
        let starts = &listed[..first.len().min(listed.len())];
        assert_eq!(starts, first, "`{typed}` lists {listed:?}");
    }
}

#[test]
fn a_command_is_found_by_what_it_does_when_its_name_does_not_say_it() {
    // The command that says `exit` comes first. The one after it has the
    // letters by accident, in `Return the text to its configured size`:
    // what is typed is found wherever its letters are in their order, and
    // a sentence has many letters.
    assert_eq!(listed("exit"), ["quit", "reset_font_size"]);
    assert_eq!(listed("bigger"), ["increase_font_size"]);
    assert_eq!(listed("clipboard"), ["copy", "paste"]);
    assert_eq!(listed("smaller"), ["decrease_font_size"]);
    assert_eq!(listed("oldest"), ["move_top"]);

    // What is picked out is then in the description.
    let mut palette = palette(ALL_ROWS);
    palette.type_text("exit");
    let rows: Vec<Row> = palette.rows().collect();
    assert_eq!(rows[0].name, "quit");
    assert_eq!(rows[0].description, "Close every tab and exit");
    assert_eq!(rows[0].description_hits, [20, 21, 22, 23]);
    assert_eq!(rows[0].name_hits, [] as [usize; 0]);
    assert_eq!(chosen(&palette), Some(Command::Quit));
}

#[test]
fn what_is_found_by_its_name_comes_before_what_is_found_by_what_it_does() {
    // `tab` is a word of twenty-eight names. Its letters are also, in their
    // order, in what eighteen other commands do: as a word in the first nine
    // of them, the one with the shorter name first, and further and further
    // apart in the rest, down to the `t` of `List`, the `a` of `command`
    // and the `b` of `by`.
    assert_eq!(
        listed("tab"),
        [
            "tab_menu",
            "new_tab",
            "next_tab",
            "close_tab",
            "rename_tab",
            "go_to_tab_1",
            "go_to_tab_2",
            "go_to_tab_3",
            "go_to_tab_4",
            "go_to_tab_5",
            "go_to_tab_6",
            "go_to_tab_7",
            "go_to_tab_8",
            "go_to_tab_9",
            "explode_tab",
            "previous_tab",
            "go_to_tab_10",
            "combine_tabs",
            "set_tab_color",
            "move_tab_left",
            "duplicate_tab",
            "move_tab_right",
            "toggle_pin_tab",
            "toggle_last_tab",
            "close_other_tabs",
            "reopen_closed_tab",
            "close_tabs_to_the_left",
            "move_tab_to_new_window",
            "close_tabs_to_the_right",
            "quit",
            "play_recording",
            "equalize_panes",
            "choose_profile",
            "toggle_pane_zoom",
            "toggle_broadcast",
            "toggle_broadcast_all",
            "toggle_notify_when_done",
            "toggle_notify_on_activity",
            "split_up",
            "focus_pane_up",
            "split_down",
            "enter_normal",
            "scroll_to_top",
            "focus_pane_down",
            "toggle_git_panel",
            "select_all",
            "command_palette",
        ]
    );
    // However well the one is found and however badly the other.
    let entries = vec![entry("zzz", "quit now"), entry("q_x_u_x_i_x_t", "")];
    let mut palette = Palette::new(entries, ALL_ROWS);
    palette.type_text("quit");
    assert_eq!(names(&palette), ["q_x_u_x_i_x_t", "zzz"]);
}

#[test]
fn of_entries_found_alike_the_shorter_name_is_first_and_then_the_one_given_first() {
    let given = ["ab_zz", "ab_y", "ab_x", "x_ab", "ab", "ab_w"];
    let entries = given.iter().map(|name| entry(name, "")).collect();
    let mut palette = Palette::new(entries, ALL_ROWS);
    assert_eq!(names(&palette), given);
    palette.type_text("ab");
    // `x_ab` is not found as well: its `ab` starts no name.
    assert_eq!(
        names(&palette),
        ["ab", "ab_y", "ab_x", "ab_w", "ab_zz", "x_ab"]
    );
    // Back to nothing typed, the order given is the order again.
    assert!(palette.backspace() && palette.backspace());
    assert_eq!(names(&palette), given);
}

#[test]
fn case_and_blanks_do_not_count_in_what_is_typed() {
    for typed in ["splitr", "SplitR", "split r", " SPLIT  R "] {
        assert_eq!(listed(typed), ["split_right"], "`{typed}`");
    }
    assert_eq!(listed("Tab"), listed("tab"));
    // Nor case in what is looked through.
    let mut palette = Palette::new(vec![entry("Open_File", "Reads A File")], ALL_ROWS);
    palette.type_text("openf");
    assert_eq!(names(&palette), ["Open_File"]);
}

#[test]
fn what_is_found_nowhere_leaves_the_list_empty() {
    for typed in ["zzz", "quitx", "tabtabtab", "!", "世"] {
        let mut palette = palette(ALL_ROWS);
        palette.type_text(typed);
        assert_eq!(palette.rows().count(), 0, "`{typed}`");
        assert_eq!(palette.chosen(), None);
        assert_eq!(selected(&palette), None);
        assert_eq!(palette.query(), typed);
        // Moving through nothing does nothing.
        for step in [
            Step::Up,
            Step::Down,
            Step::PageDown,
            Step::Last,
            Step::First,
        ] {
            palette.select(step);
            assert_eq!(palette.chosen(), None);
        }
    }
}

#[test]
fn the_characters_found_are_told_for_picking_out() {
    let hits = |typed: &str| -> Vec<(&'static str, Vec<usize>)> {
        let mut palette = palette(ALL_ROWS);
        palette.type_text(typed);
        let rows = palette.rows();
        rows.map(|row| {
            (
                row.name.parse::<Command>().unwrap().name(),
                row.name_hits.to_vec(),
            )
        })
        .take(2)
        .collect()
    };
    assert_eq!(
        hits("sd"),
        [
            ("split_down", vec![0, 6]),
            ("scroll_line_down", vec![0, 12])
        ]
    );
    // The `t` that starts `tab`, not the one that ends `next`.
    assert_eq!(
        hits("nt"),
        [("new_tab", vec![0, 4]), ("next_tab", vec![0, 5])]
    );
    assert_eq!(
        hits("tab"),
        [("tab_menu", vec![0, 1, 2]), ("new_tab", vec![4, 5, 6])]
    );
    // One for each character typed that is not a blank.
    assert_eq!(hits("s p l d")[0], ("split_down", vec![0, 1, 2, 6]));
}

// Typing.

#[test]
fn what_is_typed_is_kept_as_it_was_typed() {
    let mut palette = palette(5);
    palette.type_text("Split");
    palette.type_text(" ");
    palette.type_text("R");
    assert_eq!(palette.query(), "Split R");
    assert_eq!(names(&palette), ["split_right"]);

    assert!(palette.backspace());
    assert_eq!(palette.query(), "Split ");
    assert_eq!(
        names(&palette),
        ["split_up", "split_left", "split_down", "split_right"]
    );
    for _ in 0.."Split ".len() {
        assert!(palette.backspace());
    }
    assert_eq!(palette.query(), "");
    assert_eq!(names(&palette).len(), 5);
    // With nothing left to take away, nothing is done.
    assert!(!palette.backspace());
    assert_eq!(palette.query(), "");
    assert_eq!(names(&palette)[0], "enter_insert");
}

#[test]
fn control_characters_are_not_typed() {
    let mut palette = palette(5);
    palette.type_text("ta\x1b[2J\r\n\x07b\t");
    assert_eq!(palette.query(), "ta[2Jb");
    palette.type_text("\n");
    assert_eq!(palette.query(), "ta[2Jb");
    // A character of several bytes is typed and taken away whole.
    let mut palette = self::palette(5);
    palette.type_text("é世");
    assert_eq!(palette.query(), "é世");
    assert!(palette.backspace());
    assert_eq!(palette.query(), "é");
}

#[test]
fn no_more_is_typed_than_the_longest_there_is_to_find() {
    let mut palette = palette(5);
    palette.type_text(&"a".repeat(1_000_000));
    assert_eq!(palette.query().len(), LONGEST);
    palette.type_text("b");
    assert_eq!(palette.query().len(), LONGEST);
    assert!(!palette.query().contains('b'));
    // Room is counted in characters, and comes back as they are taken away.
    assert!(palette.backspace());
    palette.type_text("世界");
    assert_eq!(palette.query().chars().count(), LONGEST);
    assert!(palette.query().ends_with("a世"));

    // Nothing is as long as that, in any entry there is.
    let longest = |text: fn(&Entry) -> &str| {
        let lengths = commands()
            .into_iter()
            .map(|entry| text(&entry).chars().count());
        lengths.max().unwrap()
    };
    assert!(longest(|entry| &entry.name) < LONGEST);
    assert!(longest(|entry| &entry.description) < LONGEST);
}

// The selection, and the rows on show.

#[test]
fn the_first_entry_is_selected_to_start_with() {
    let palette = palette(5);
    assert_eq!(selected(&palette), Some("enter_insert"));
    assert_eq!(chosen(&palette), Some(Command::EnterMode(Mode::Insert)));
    assert_eq!(
        names(&palette),
        [
            "enter_insert",
            "enter_normal",
            "enter_visual",
            "enter_visual_line",
            "cancel"
        ]
    );
    let flags: Vec<bool> = palette.rows().map(|row| row.selected).collect();
    assert_eq!(flags, [true, false, false, false, false]);
}

#[test]
fn a_row_has_all_that_is_shown_of_its_entry() {
    let mut palette = palette(5);
    palette.type_text("quit");
    let rows: Vec<Row> = palette.rows().collect();
    assert_eq!(
        rows,
        [Row {
            name: "quit",
            name_hits: &[0, 1, 2, 3],
            description: "Close every tab and exit",
            description_hits: &[],
            keys: &["Z Z".to_owned()],
            selected: true,
        }]
    );
}

#[test]
fn the_selection_moves_by_one_and_stays_at_the_ends() {
    let mut palette = palette(5);
    palette.select(Step::Up);
    assert_eq!(selected(&palette), Some("enter_insert"), "at the first");
    palette.select(Step::Down);
    assert_eq!(selected(&palette), Some("enter_normal"));
    palette.select(Step::Down);
    palette.select(Step::Up);
    assert_eq!(selected(&palette), Some("enter_normal"));

    palette.select(Step::Last);
    assert_eq!(selected(&palette), Some("quit"));
    for step in [Step::Down, Step::PageDown, Step::Last] {
        palette.select(step);
        assert_eq!(selected(&palette), Some("quit"), "at the last");
    }
    palette.select(Step::First);
    assert_eq!(selected(&palette), Some("enter_insert"));
    for step in [Step::Up, Step::PageUp, Step::First] {
        palette.select(step);
        assert_eq!(selected(&palette), Some("enter_insert"));
    }
}

/// The index, among all commands, of the entry on the first row on show
/// and of the selected one, with nothing typed.
fn first_and_selected(palette: &Palette) -> (usize, usize) {
    let at = |name: &str| {
        Command::ALL
            .iter()
            .position(|command| command.name() == name)
    };
    let first = names(palette).first().and_then(|name| at(name));
    let selected = selected(palette).and_then(at);
    (first.unwrap(), selected.unwrap())
}

#[test]
fn the_rows_on_show_scroll_by_the_least_that_keeps_the_selection_among_them() {
    let mut palette = palette(5);
    for _ in 0..4 {
        palette.select(Step::Down);
    }
    // On the last of the five rows: nothing has scrolled.
    assert_eq!(first_and_selected(&palette), (0, 4));
    palette.select(Step::Down);
    assert_eq!(first_and_selected(&palette), (1, 5));
    palette.select(Step::Down);
    assert_eq!(first_and_selected(&palette), (2, 6));

    // Back up, the rows stay until the selection reaches the first.
    for expected in [(2, 5), (2, 4), (2, 3), (2, 2), (1, 1), (0, 0)] {
        palette.select(Step::Up);
        assert_eq!(first_and_selected(&palette), expected);
    }
    assert_eq!(names(&palette).len(), 5);
}

#[test]
fn a_page_is_the_rows_on_show_less_one() {
    let mut palette = palette(5);
    palette.select(Step::PageDown);
    assert_eq!(first_and_selected(&palette), (0, 4));
    // The entry that was selected is the one left in view, at the top.
    palette.select(Step::PageDown);
    assert_eq!(first_and_selected(&palette), (4, 8));
    palette.select(Step::PageUp);
    assert_eq!(first_and_selected(&palette), (4, 4));
    palette.select(Step::PageUp);
    assert_eq!(first_and_selected(&palette), (0, 0));

    // The ends are as far as a page goes.
    let last = Command::ALL.len() - 1;
    palette.select(Step::Last);
    assert_eq!(first_and_selected(&palette), (last - 4, last));
    palette.select(Step::PageUp);
    assert_eq!(first_and_selected(&palette), (last - 4, last - 4));
    palette.select(Step::PageDown);
    assert_eq!(first_and_selected(&palette), (last - 4, last));
    palette.select(Step::First);
    assert_eq!(first_and_selected(&palette), (0, 0));

    // With one row, and with none, a page is still a move.
    for height in [1, 0] {
        let mut palette = self::palette(height);
        palette.select(Step::PageDown);
        assert_eq!(palette.chosen(), Some(1), "{height} rows");
        palette.select(Step::PageUp);
        assert_eq!(palette.chosen(), Some(0), "{height} rows");
    }
}

#[test]
fn another_height_keeps_the_selection_and_shows_it() {
    let last = Command::ALL.len() - 1;
    let mut palette = palette(5);
    palette.select(Step::Last);
    assert_eq!(first_and_selected(&palette), (last - 4, last));

    // More rows are filled from above, as far as there are entries.
    palette.set_height(10);
    assert_eq!(first_and_selected(&palette), (last - 9, last));
    assert_eq!(names(&palette).len(), 10);
    palette.set_height(2);
    assert_eq!(first_and_selected(&palette), (last - 1, last));
    palette.set_height(ALL_ROWS);
    assert_eq!(first_and_selected(&palette), (0, last));
    assert_eq!(names(&palette).len(), Command::ALL.len());

    // Fewer rows scroll to the selection where it would be cut off.
    palette.select(Step::First);
    for _ in 0..7 {
        palette.select(Step::Down);
    }
    palette.set_height(4);
    assert_eq!(first_and_selected(&palette), (4, 7));
    palette.set_height(8);
    assert_eq!(first_and_selected(&palette), (4, 7), "no need to scroll");

    // No rows show nothing, and the selection is what it was.
    palette.set_height(0);
    assert_eq!(palette.rows().count(), 0);
    assert_eq!(palette.chosen(), Some(7));
    palette.select(Step::Down);
    assert_eq!(palette.chosen(), Some(8));
    palette.set_height(3);
    assert_eq!(first_and_selected(&palette), (8, 8));
}

#[test]
fn whenever_what_is_typed_changes_the_best_find_is_selected() {
    let mut palette = palette(5);
    for _ in 0..9 {
        palette.select(Step::Down);
    }
    assert_eq!(selected(&palette), Some("move_word_forward"));

    palette.type_text("tab");
    assert_eq!(selected(&palette), Some("tab_menu"));
    assert_eq!(chosen(&palette), Some(Command::TabMenu));
    assert_eq!(
        names(&palette)[..4],
        ["tab_menu", "new_tab", "next_tab", "close_tab"]
    );

    // Not the entry that was selected, though it is still listed.
    palette.select(Step::Down);
    palette.select(Step::Down);
    assert_eq!(selected(&palette), Some("next_tab"));
    palette.type_text("q");
    assert!(listed("tabq").is_empty(), "nothing is found by that");
    assert_eq!(selected(&palette), None);
    assert!(palette.backspace());
    assert_eq!(selected(&palette), Some("tab_menu"));
    palette.select(Step::Down);
    assert!(palette.backspace());
    assert_eq!(palette.query(), "ta");
    assert_eq!(selected(&palette), names(&palette).first().copied());

    // And the rows on show start from the top of the list again.
    let mut palette = self::palette(3);
    palette.select(Step::Last);
    palette.type_text("s");
    assert_eq!(names(&palette), ["split_up", "select_all", "split_left"]);
    assert_eq!(selected(&palette), Some("split_up"));
}

#[test]
fn a_list_shorter_than_the_rows_on_show_is_shown_whole() {
    let mut palette = palette(10);
    palette.type_text("split");
    let four = ["split_up", "split_left", "split_down", "split_right"];
    assert_eq!(names(&palette), four);
    palette.select(Step::PageDown);
    assert_eq!(selected(&palette), Some("split_right"));
    palette.select(Step::Down);
    assert_eq!(selected(&palette), Some("split_right"));
    palette.select(Step::PageUp);
    assert_eq!(selected(&palette), Some("split_up"));
    assert_eq!(names(&palette).len(), 4);
}

/// Numbers that look random and are the same every time.
struct Dice(u64);

impl Dice {
    fn roll(&mut self, sides: u64) -> u64 {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1);
        (self.0 >> 33) % sides
    }
}

/// Checks what holds of a palette after anything at all.
fn assert_sound(palette: &Palette) {
    let listed = palette.listed.len();
    let rows: Vec<Row> = palette.rows().collect();
    // As many rows as fit, all of them filled while there are entries for
    // them, and the selected entry among them.
    assert_eq!(rows.len(), palette.height.min(listed), "{palette:?}");
    assert!(palette.query.chars().count() <= LONGEST);
    if listed == 0 {
        assert_eq!(palette.chosen(), None);
        return;
    }
    assert!(palette.selected < listed);
    let chosen = palette.listed[palette.selected].entry;
    assert!(chosen < palette.entries.len());
    assert_eq!(palette.chosen(), Some(chosen));
    if palette.height > 0 {
        assert_eq!(rows.iter().filter(|row| row.selected).count(), 1);
    }

    // No entry is listed twice.
    let entries: HashSet<usize> = palette.listed.iter().map(|listed| listed.entry).collect();
    assert_eq!(entries.len(), listed);

    // What is picked out is there to pick out, and is what was typed.
    let typed = rank::query(&palette.query);
    for row in &rows {
        let (text, hits) = match (row.name_hits, row.description_hits) {
            ([], hits) => (row.description, hits),
            (hits, []) => (row.name, hits),
            _ => panic!("found in both: {row:?}"),
        };
        assert_eq!(hits.len(), typed.len(), "{row:?}");
        assert!(hits.is_sorted_by(|a, b| a < b), "{row:?}");
        let chars: Vec<char> = text.chars().collect();
        let found = hits.iter().map(|&hit| chars[hit].to_lowercase().next());
        assert!(found.eq(typed.iter().map(|&c| Some(c))), "{row:?}");
    }
}

#[test]
fn whatever_is_typed_and_wherever_the_selection_goes_the_palette_is_sound() {
    let typed = [
        "s", "p", "l", "i", "t", "a", "b", "e", "n", "o", "c", "u", "r", "m", "v", "_", " ", "T",
        "tab", "sc", "the", "x", "q",
    ];
    let steps = [
        Step::Up,
        Step::Down,
        Step::PageUp,
        Step::PageDown,
        Step::First,
        Step::Last,
    ];
    let mut dice = Dice(3);
    let mut palette = palette(6);
    let mut emptied = 0;
    for _ in 0..6000 {
        match dice.roll(12) {
            0..=2 => palette.type_text(typed[dice.roll(typed.len() as u64) as usize]),
            3..=4 => {
                palette.backspace();
            }
            5 => palette.set_height(dice.roll(13) as usize),
            6 => while palette.backspace() {},
            _ => palette.select(steps[dice.roll(6) as usize]),
        }
        assert_sound(&palette);
        emptied += usize::from(palette.listed.is_empty());
    }
    // Lists with entries were gone through, and the empty one too.
    assert!(emptied > 0 && emptied < 6000, "{emptied}");
}

#[test]
fn an_entry_can_be_selected_by_its_place_and_is_then_on_show() {
    let mut palette = Palette::new(
        ["a", "b", "c", "d", "e", "f"]
            .map(|name| entry(name, "some entry"))
            .to_vec(),
        3,
    );
    assert_eq!(palette.chosen(), Some(0));
    palette.select_entry(4);
    assert_eq!(palette.chosen(), Some(4));
    assert_eq!(names(&palette), ["c", "d", "e"]);
    // The selection goes on from there.
    palette.select(Step::Down);
    assert_eq!(palette.chosen(), Some(5));
    palette.select_entry(0);
    assert_eq!(names(&palette), ["a", "b", "c"]);
    assert_eq!(palette.chosen(), Some(0));
}

#[test]
fn an_entry_that_is_not_there_or_not_listed_leaves_the_selection_where_it_is() {
    let entries = ["alpha", "beta", "gamma"]
        .map(|name| entry(name, "x"))
        .to_vec();
    let mut palette = Palette::new(entries, 3);
    palette.select_entry(1);
    palette.select_entry(7);
    assert_eq!(palette.chosen(), Some(1));
    // `beta` is not found for what is typed.
    palette.type_text("gam");
    assert_eq!(palette.chosen(), Some(2));
    palette.select_entry(1);
    assert_eq!(palette.chosen(), Some(2));
}

// The entries of a tab.

#[test]
fn the_colours_of_a_tab_are_none_and_then_each_of_the_colours_it_can_have() {
    let colors = tab_colors();
    let (first, none) = &colors[0];
    assert_eq!((first.name.as_ref(), *none), ("No colour", None));
    assert_eq!(colors.len(), 1 + TAB_COLORS.len());
    for ((entry, color), (name, own)) in colors[1..].iter().zip(TAB_COLORS) {
        assert_eq!((entry.name.as_ref(), *color), (name, Some(own)));
        assert!(entry.keys.is_empty());
    }
    // A colour is told by what to write for it in a file.
    let described: Vec<&str> = colors[1..]
        .iter()
        .map(|(entry, _)| entry.description.as_ref())
        .collect();
    assert_eq!(
        described,
        [
            "#0275d8", "#5cb85c", "#f0ad4e", "#613d7c", "#d9534f", "#ffd500"
        ]
    );
}

#[test]
fn the_menu_of_a_tab_is_the_commands_of_its_table_with_the_keys_they_have() {
    let bindings = Keymap::default().bindings(Mode::Normal);
    let menu = tab_menu(&bindings);
    assert_eq!(menu.len(), TAB_MENU.len());
    for (entry, &(name, command)) in menu.iter().zip(TAB_MENU) {
        assert_eq!(entry.name.as_ref(), name);
        assert_eq!(entry.description.as_ref(), command.description());
        assert_eq!(entry.keys, keys_of(command, &bindings), "{name}");
    }
    assert_eq!(menu[0].keys, ["g r"]);
    assert_eq!(menu[2].keys, ["ctrl+shift+pageup"]);
    // None of the keys of normal mode, in the menu of insert mode.
    let insert = tab_menu(&Keymap::default().bindings(Mode::Insert));
    assert!(insert[0].keys.is_empty());
    assert_eq!(insert[2].keys, ["ctrl+shift+pageup"]);
}

#[test]
fn the_menu_of_a_tab_has_every_command_that_can_be_done_to_a_tab_once() {
    let commands: Vec<Command> = TAB_MENU.iter().map(|&(_, command)| command).collect();
    let unique: HashSet<_> = commands.iter().map(|command| command.name()).collect();
    assert_eq!(unique.len(), commands.len());
    for command in &commands {
        assert!(Command::ALL.contains(command), "{}", command.name());
    }
    // A tab is duplicated from its menu too.
    assert!(commands.contains(&Command::DuplicateTab));
}

// A lead.

/// Makes an entry of what is typed where that has an `@` in it, and of a
/// word that is on its own where no entry is listed for it.
fn lead(typed: &str, listed: usize) -> Vec<Entry> {
    let alone = typed == "alone";
    if typed.contains('@') || (alone && listed == 0) {
        let name = format!("Connect to {typed}");
        return vec![Entry {
            name: name.into(),
            description: "Open a tab".into(),
            keys: Vec::new(),
        }];
    }
    Vec::new()
}

/// Makes two entries of what is typed where that has an `@` in it.
fn leads(typed: &str, _: usize) -> Vec<Entry> {
    if !typed.contains('@') {
        return Vec::new();
    }
    let made = |name: String, description: &'static str| Entry {
        name: name.into(),
        description: description.into(),
        keys: Vec::new(),
    };
    vec![
        made(format!("Connect to {typed}"), "Open a tab"),
        made(format!("Save {typed} as a profile"), "Fill in a form"),
    ]
}

fn hosts() -> Palette {
    let entries = vec![
        entry("work", "ssh me@work"),
        entry("home", "ssh me@home"),
        entry("alone-profile", "bash"),
    ];
    Palette::with_lead(entries, ALL_ROWS, lead)
}

#[test]
fn an_entry_made_of_what_is_typed_is_listed_first_and_selected() {
    let mut palette = hosts();
    // Nothing typed makes none.
    assert_eq!(names(&palette), ["work", "home", "alone-profile"]);
    assert_eq!(palette.chosen(), Some(0));

    palette.type_text("me@w");
    assert_eq!(names(&palette), ["Connect to me@w", "work"]);
    // Its place is past the entries that were given.
    assert_eq!(palette.chosen(), Some(3));
    let rows: Vec<Row> = palette.rows().collect();
    assert!(rows[0].selected && !rows[1].selected);
    assert_eq!(rows[0].description, "Open a tab");
    assert_eq!(rows[0].name_hits, [] as [usize; 0]);

    // The others are the entries given, at their places.
    palette.select(Step::Down);
    assert_eq!(palette.chosen(), Some(0));
    palette.select(Step::Up);
    assert_eq!(palette.chosen(), Some(3));
    palette.select(Step::Last);
    assert_eq!(palette.chosen(), Some(0));
}

#[test]
fn the_lead_is_told_how_many_entries_are_listed_for_what_is_typed() {
    let mut palette = hosts();
    palette.type_text("alone");
    // `alone-profile` is listed for it: no entry is made.
    assert_eq!(names(&palette), ["alone-profile"]);
    // Past it, nothing is listed.
    palette.type_text("x");
    assert!(names(&palette).is_empty());
    assert_eq!(palette.chosen(), None);

    let mut palette = Palette::with_lead(vec![entry("work", "")], ALL_ROWS, lead);
    palette.type_text("alone");
    assert_eq!(names(&palette), ["Connect to alone"]);
    assert_eq!(palette.chosen(), Some(1));
}

#[test]
fn the_entry_that_is_made_goes_with_what_is_typed() {
    let mut palette = hosts();
    palette.type_text("a@b");
    assert_eq!(names(&palette), ["Connect to a@b"]);
    assert!(palette.backspace());
    assert!(palette.backspace());
    assert!(palette.backspace());
    assert_eq!(names(&palette), ["work", "home", "alone-profile"]);
    assert_eq!(palette.chosen(), Some(0));
    // It is scrolled to like any other.
    let mut palette = Palette::with_lead(vec![entry("a@x", ""), entry("a@y", "")], 1, lead);
    palette.type_text("a@");
    assert_eq!(names(&palette), ["Connect to a@"]);
    palette.select(Step::Last);
    assert_eq!(names(&palette), ["a@y"]);
    assert_eq!(palette.chosen(), Some(1));
}

#[test]
fn several_entries_made_of_what_is_typed_are_listed_first_in_the_order_they_were_made() {
    let entries = vec![entry("work", "ssh me@work"), entry("home", "ssh me@home")];
    let mut palette = Palette::with_lead(entries, ALL_ROWS, leads);
    palette.type_text("me@w");
    assert_eq!(
        names(&palette),
        ["Connect to me@w", "Save me@w as a profile", "work"]
    );
    // The first is selected, and the places are those past the entries given.
    assert_eq!(palette.chosen(), Some(2));
    palette.select(Step::Down);
    assert_eq!(palette.chosen(), Some(3));
    palette.select(Step::Down);
    assert_eq!(palette.chosen(), Some(0));
    let rows: Vec<Row> = palette.rows().collect();
    assert_eq!(rows[1].description, "Fill in a form");
    // Where nothing is typed that makes them, there are none.
    palette.type_text("x");
    palette.backspace();
    palette.backspace();
    palette.backspace();
    palette.backspace();
    palette.backspace();
    assert_eq!(names(&palette), ["work", "home"]);
    assert_eq!(palette.chosen(), Some(0));
}
