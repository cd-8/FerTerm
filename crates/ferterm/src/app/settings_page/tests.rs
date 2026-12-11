//! Tests of the page: how it draws, and what keys and clicks do on it.

use ferterm_core::{Attrs, Color, Key, Mods, Size, Terminal};

use super::draw::Layout;
use super::*;
use crate::config::schemes;

const NONE: Mods = Mods::empty();
const CTRL: Mods = Mods::CTRL;
const SHIFT: Mods = Mods::SHIFT;

/// A page of `cols` by `rows` cells and the terminal it is drawn in.
fn page_of(cols: u16, rows: u16) -> (SettingsPage, Terminal) {
    let size = Size::new(cols, rows);
    let mut terminal = Terminal::with_scrollback(size, 0);
    let mut page = SettingsPage::new(size);
    page.draw(&mut terminal);
    (page, terminal)
}

/// The usual page, wide and tall enough for everything.
fn page() -> (SettingsPage, Terminal) {
    page_of(100, 40)
}

/// The rows of the terminal as text, without the blanks at their ends.
fn screen(terminal: &Terminal) -> Vec<String> {
    (0..terminal.size().rows)
        .map(|row| {
            let text: String = terminal.row(row).iter().map(|cell| cell.ch).collect();
            text.trim_end().to_owned()
        })
        .collect()
}

/// Where `needle` is on the screen: its row and column, the first.
fn find(terminal: &Terminal, needle: &str) -> Option<(u16, u16)> {
    for (row, line) in screen(terminal).iter().enumerate() {
        if let Some(at) = line.find(needle) {
            let col = line[..at].chars().count();
            return Some((row as u16, col as u16));
        }
    }
    None
}

fn has(terminal: &Terminal, needle: &str) -> bool {
    find(terminal, needle).is_some()
}

/// The cell of `terminal` where `needle` starts.
fn cell_of(terminal: &Terminal, needle: &str) -> ferterm_core::Cell {
    let (row, col) = find(terminal, needle).unwrap_or_else(|| panic!("`{needle}` is not shown"));
    terminal.row(row)[usize::from(col)]
}

/// Where the cell is, as a click names it: column and then row.
fn at(terminal: &Terminal, needle: &str) -> (u16, u16) {
    let (row, col) = find(terminal, needle).unwrap_or_else(|| panic!("`{needle}` is not shown"));
    (col, row)
}

/// Presses a key and draws.
fn press(page: &mut SettingsPage, terminal: &mut Terminal, key: Key) {
    page.key(key, NONE);
    page.draw(terminal);
}

fn type_in(page: &mut SettingsPage, text: &str) {
    for character in text.chars() {
        page.key(Key::Char(character), NONE);
    }
}

/// Gives the page a file with `text`.
fn with_file(page: &mut SettingsPage, text: &str) {
    let file = Some("C:\\config\\ferterm.toml".to_owned());
    page.set_file(file, Ok(Some(text.to_owned())));
}

/// Selects the setting at `path`, in the section that has it.
fn select(page: &mut SettingsPage, path: &str) {
    for (part, section) in described::sections().iter().enumerate() {
        if let Some(at) = section
            .settings
            .iter()
            .position(|setting| setting.path() == path)
        {
            page.set_part(part);
            page.focus = Focus::Rows;
            let target = Row::Setting { section: part, at };
            let rows = page.view().rows;
            page.selected = rows.iter().position(|row| *row == target).unwrap();
            page.show_selected();
            return;
        }
    }
    panic!("no setting {path}");
}

/// Moves the selection, in what is found, to the setting at `path`.
fn select_in_search(page: &mut SettingsPage, path: &str) {
    let rows = page.view().rows;
    let found = rows.iter().position(|row| match row {
        Row::Setting { section, at } => page.setting(*section, *at).path() == path,
        _ => false,
    });
    page.selected = found.unwrap();
}

/// What the page has asked for, which is each request once.
fn asked(page: &mut SettingsPage) -> Vec<Request> {
    page.take_requests()
}

fn set(table: &str, key: &str, to: Option<Literal>) -> Request {
    Request::Set(SettingChange {
        table: table.to_owned(),
        key: key.to_owned(),
        to,
    })
}

fn text(word: &str) -> Option<Literal> {
    Some(Literal::Text(word.to_owned()))
}

// --- Drawing ---

#[test]
fn the_page_has_a_title_a_column_of_sections_and_the_rows_of_the_first() {
    let (_, terminal) = page();
    let lines = screen(&terminal);
    assert!(lines[0].starts_with(" Settings"), "{:?}", lines[0]);
    assert!(lines[0].contains("/ to search"));
    assert!(lines[1].starts_with('\u{2500}'));
    // The sections, in the order of the example file with the colours first.
    let column: Vec<&str> = lines[2..19]
        .iter()
        .map(|line| {
            let first = line.split('\u{2502}').next().unwrap();
            first.trim().trim_start_matches('\u{258e}').trim()
        })
        .collect();
    assert_eq!(
        column[..16],
        [
            "Colours",
            "Font",
            "Window",
            "Scrollback",
            "Bell",
            "Cursor",
            "Paste",
            "Shell",
            "Hints",
            "Recordings",
            "Tabs",
            "Mouse",
            "Session",
            "Keys",
            "Profiles",
            ""
        ]
    );
    assert!(has(&terminal, "scheme"));
    assert!(has(&terminal, "Tabby Default"));
    // The sentence about the table, above the keys.
    assert!(lines[2].contains("The colours of the terminal and of the window around it."));
}

#[test]
fn the_last_row_has_the_keys() {
    let (_, terminal) = page();
    let lines = screen(&terminal);
    assert!(lines[39].contains("q close"), "{:?}", lines[39]);
}

#[test]
fn the_selected_row_has_a_mark_and_all_its_words_and_the_others_one_line() {
    let (mut page, mut terminal) = page();
    page.set_part(1);
    page.draw(&mut terminal);
    let lines = screen(&terminal);
    let on = lines
        .iter()
        .position(|line| line.contains("family"))
        .unwrap();
    assert!(lines[on].contains('\u{258e}'), "{:?}", lines[on]);
    // All of what the example says of `family`, wrapped, and what it takes.
    assert!(lines[on + 1].contains("The family to draw text in"));
    assert!(
        lines
            .iter()
            .any(|line| line.contains("usual monospace font."))
    );
    assert!(lines.iter().any(|line| line.contains("Takes a string.")));
    // The next, `file`, has its first line and the rest as an ellipsis.
    let file = lines
        .iter()
        .position(|line| line.contains("file "))
        .unwrap();
    assert!(!lines[file].contains('\u{258e}'));
    assert!(lines[file + 1].contains("A font file to draw text with"));
    assert!(
        lines[file + 1].ends_with('\u{2026}'),
        "{:?}",
        lines[file + 1]
    );
}

#[test]
fn what_the_file_sets_is_plain_and_what_it_does_not_is_dim() {
    let (mut page, mut terminal) = page();
    with_file(&mut page, "[font]\nsize = 16\n");
    select(&mut page, "font.family");
    page.draw(&mut terminal);
    // `size` is set to 16: not dim. `family` is not set: dim.
    let size = cell_of(&terminal, "16");
    assert!(!size.attrs.contains(Attrs::DIM));
    assert!(cell_of(&terminal, "(empty)").attrs.contains(Attrs::DIM));
}

#[test]
fn the_description_is_dim_and_the_selected_name_is_bold() {
    let (mut page, mut terminal) = page();
    select(&mut page, "font.family");
    page.draw(&mut terminal);
    assert!(
        cell_of(&terminal, "The family to draw")
            .attrs
            .contains(Attrs::DIM)
    );
    assert!(cell_of(&terminal, "family").attrs.contains(Attrs::BOLD));
    assert!(!cell_of(&terminal, "file ").attrs.contains(Attrs::BOLD));
}

#[test]
fn a_value_that_the_file_has_and_the_key_does_not_take_is_told_in_red() {
    let (mut page, mut terminal) = page();
    with_file(&mut page, "[font]\nsize = 1000\n");
    select(&mut page, "font.size");
    page.draw(&mut terminal);
    assert!(has(
        &terminal,
        "the file has 1000, which this does not take"
    ));
    let cell = cell_of(&terminal, "the file has 1000");
    assert_eq!(cell.fg, Color::Indexed(1));
    // The value in use is the default.
    assert!(has(&terminal, "14"));
}

#[test]
fn a_colour_is_shown_with_a_swatch_of_its_own() {
    let (mut page, mut terminal) = page();
    with_file(&mut page, "[colors]\ncursor = \"#336699\"\n");
    select(&mut page, "colors.cursor");
    page.draw(&mut terminal);
    let (row, col) = find(&terminal, "#336699").unwrap();
    let swatch = terminal.row(row)[usize::from(col) - 2];
    assert_eq!(swatch.bg, Color::Rgb(0x33, 0x66, 0x99));
}

#[test]
fn the_schemes_are_listed_with_their_colours_and_the_one_in_use_is_marked() {
    let (mut page, mut terminal) = page();
    page.set_scheme(schemes::find("Tabby Default").unwrap());
    select(&mut page, "colors.scheme");
    page.draw(&mut terminal);
    for scheme in &schemes::ALL[..6] {
        assert!(has(&terminal, scheme.name), "{}", scheme.name);
    }
    let (row, col) = find(&terminal, "Tabby Default Light").unwrap();
    // Swatches follow the name, two cells for each colour.
    let swatch = terminal.row(row)[usize::from(col) + 24];
    let light = schemes::find("Tabby Default Light").unwrap();
    let [red, green, blue] = light.ansi[0];
    assert_eq!(swatch.bg, Color::Rgb(red, green, blue));
    // Tabby Default is in use, and has the mark.
    let lines = screen(&terminal);
    let (row, _) = find(&terminal, "\u{25cf} Tabby Default").unwrap();
    assert!(!lines[usize::from(row) + 1].contains('\u{25cf}'));
    assert_eq!(
        lines
            .iter()
            .filter(|line| line.contains('\u{25cf}'))
            .count(),
        1
    );
}

#[test]
fn the_colours_of_the_page_are_the_windows_and_not_its_own() {
    let (mut page, mut terminal) = page();
    page.set_scheme(schemes::find("Nord").unwrap());
    select(&mut page, "colors.scheme");
    page.draw(&mut terminal);
    // Nothing but swatches asks for a colour of its own.
    for row in 0..terminal.size().rows {
        for cell in terminal.row(row) {
            if cell.ch != ' ' {
                assert!(
                    !matches!(cell.fg, Color::Rgb(..)),
                    "`{}` in {:?}",
                    cell.ch,
                    cell.fg
                );
            }
        }
    }
}

#[test]
fn a_page_that_is_drawn_again_with_nothing_changed_writes_nothing() {
    let (mut page, mut terminal) = page();
    assert!(!page.draw(&mut terminal));
    page.key(Key::Down, NONE);
    assert!(page.draw(&mut terminal));
    assert!(!page.draw(&mut terminal));
}

#[test]
fn moving_the_selection_writes_only_the_rows_that_changed() {
    let (mut page, mut terminal) = page();
    select(&mut page, "font.family");
    page.draw(&mut terminal);
    let before = page.written.clone();
    page.key(Key::Down, NONE);
    page.draw(&mut terminal);
    let changed = before
        .iter()
        .zip(&page.written)
        .filter(|(a, b)| a != b)
        .count();
    // `family` shrinks and `file` grows, and the title and the rule are
    // not written again.
    assert!(changed > 0 && changed < 30, "{changed}");
    assert_eq!(before[0], page.written[0]);
    assert_eq!(before[1], page.written[1]);
}

#[test]
fn a_page_in_a_narrow_pane_has_no_column_and_says_which_section_it_is_in() {
    let (mut page, mut terminal) = page_of(50, 20);
    let lines = screen(&terminal);
    assert!(
        lines[0].contains("Settings \u{b7} Colours"),
        "{:?}",
        lines[0]
    );
    assert!(lines.iter().all(|line| !line.contains('\u{2502}')));
    page.key(Key::Tab, NONE);
    page.draw(&mut terminal);
    assert!(screen(&terminal)[0].contains("Settings \u{b7} Font"));
    page.key(Key::Tab, SHIFT);
    page.key(Key::Tab, SHIFT);
    assert_eq!(page.part, 0);
}

#[test]
fn a_page_in_a_short_pane_still_shows_the_selected_row() {
    for rows in [1, 2, 3, 5, 6, 8] {
        let (mut page, mut terminal) = page_of(80, rows);
        select(&mut page, "font.size");
        page.draw(&mut terminal);
        let shown = screen(&terminal).join("\n");
        assert!(shown.contains("size"), "{rows} rows:\n{shown}");
        assert!(shown.contains('\u{258e}'), "{rows} rows:\n{shown}");
    }
}

#[test]
fn a_page_in_a_tiny_pane_does_not_fail() {
    let sizes = [
        (1, 1),
        (2, 2),
        (5, 3),
        (10, 4),
        (20, 7),
        (3, 40),
        (56, 1),
        (57, 9),
    ];
    for (cols, rows) in sizes {
        let (mut page, mut terminal) = page_of(cols, rows);
        let keys = [
            Key::Down,
            Key::Tab,
            Key::Enter,
            Key::Right,
            Key::PageDown,
            Key::End,
            Key::Home,
        ];
        for key in keys {
            press(&mut page, &mut terminal, key);
        }
        page.key(Key::Char('/'), NONE);
        type_in(&mut page, "size");
        page.draw(&mut terminal);
        page.click(0, 0, 1);
        page.click(cols - 1, rows - 1, 1);
        page.resize(Size::new(cols + 3, rows + 2));
        page.draw(&mut terminal);
    }
}

#[test]
fn the_page_follows_the_size_of_its_pane() {
    let (mut page, mut terminal) = page_of(100, 20);
    assert!(page.resize(Size::new(60, 12)));
    assert!(!page.resize(Size::new(60, 12)));
    page.draw(&mut terminal);
    assert_eq!(terminal.size(), Size::new(60, 12));
    assert!(screen(&terminal)[0].starts_with(" Settings"));
    assert!(
        screen(&terminal)
            .iter()
            .all(|line| line.chars().count() <= 60)
    );
}

#[test]
fn the_selection_stays_in_view_as_it_moves_down_and_up() {
    let (mut page, mut terminal) = page_of(100, 14);
    page.set_part(0);
    page.focus = Focus::Rows;
    for _ in 0..30 {
        press(&mut page, &mut terminal, Key::Down);
        assert!(has(&terminal, "\u{258e}"), "selected {}", page.selected);
    }
    assert!(page.top > 0);
    for _ in 0..30 {
        press(&mut page, &mut terminal, Key::Up);
        assert!(has(&terminal, "\u{258e}"));
    }
    assert_eq!(page.top, 0);
}

#[test]
fn the_wheel_scrolls_the_lines_and_not_the_selection() {
    let (mut page, mut terminal) = page_of(100, 14);
    page.scroll(-5);
    page.draw(&mut terminal);
    assert_eq!(page.top, 5);
    assert_eq!(page.selected, 0);
    page.scroll(100);
    assert_eq!(page.top, 0);
    page.scroll(-100_000);
    let layout = Layout::of(page.size);
    let lines = page.content(&layout).lines.len();
    assert_eq!(page.top, lines - usize::from(layout.body));
}

#[test]
fn the_page_keeps_the_notes_in_view_for_the_first_row() {
    let (mut page, mut terminal) = page_of(100, 20);
    for _ in 0..8 {
        press(&mut page, &mut terminal, Key::Down);
    }
    press(&mut page, &mut terminal, Key::Home);
    assert_eq!(page.top, 0);
    assert!(has(&terminal, "The colours of the terminal"));
}

// --- What the file sets ---

#[test]
fn what_the_file_sets_is_what_a_setting_is_and_the_rest_is_the_default() {
    let (mut page, _) = page();
    with_file(&mut page, "[font]\nsize = 16\n");
    let value = |page: &SettingsPage, path: &str| {
        let found = described::sections()
            .iter()
            .enumerate()
            .find_map(|(part, section)| {
                let at = section
                    .settings
                    .iter()
                    .position(|setting| setting.path() == path)?;
                Some((part, at))
            });
        let (part, at) = found.unwrap();
        page.value_of(part, at)
    };
    assert_eq!(
        value(&page, "font.size"),
        (Literal::Number(16.0), Origin::File)
    );
    let empty = (Literal::Text(String::new()), Origin::Default);
    assert_eq!(value(&page, "font.family"), empty);
}

#[test]
fn a_file_that_is_not_toml_is_told_on_the_page() {
    let (mut page, mut terminal) = page();
    with_file(&mut page, "[font\nsize = 1");
    page.draw(&mut terminal);
    assert!(has(&terminal, "not valid TOML"));
    assert_eq!(
        cell_of(&terminal, "the file is not valid").fg,
        Color::Indexed(1)
    );
}

#[test]
fn a_file_that_cannot_be_read_is_told_on_the_page() {
    let (mut page, mut terminal) = page();
    page.set_file(
        None,
        Err("cannot read the file: it is not UTF-8".to_owned()),
    );
    page.draw(&mut terminal);
    assert!(has(&terminal, "cannot read the file: it is not UTF-8"));
}

// --- Keys on the rows ---

#[test]
fn a_flag_is_changed_with_space_and_with_enter() {
    let (mut page, _) = page();
    select(&mut page, "window.always_on_top");
    page.key(Key::Char(' '), NONE);
    assert_eq!(
        asked(&mut page),
        [set("window", "always_on_top", Some(Literal::Flag(true)))]
    );
    // The file has it set: the next press unsets it.
    with_file(&mut page, "[window]\nalways_on_top = true\n");
    page.key(Key::Enter, NONE);
    assert_eq!(
        asked(&mut page),
        [set("window", "always_on_top", Some(Literal::Flag(false)))]
    );
}

#[test]
fn a_flag_is_set_by_left_and_right() {
    let (mut page, _) = page();
    select(&mut page, "bell.flash_taskbar");
    // It is on by default: Left turns it off. Right, where it is on, is
    // the same as the default and has not been written, so it is written.
    page.key(Key::Left, NONE);
    assert_eq!(
        asked(&mut page),
        [set("bell", "flash_taskbar", Some(Literal::Flag(false)))]
    );
    with_file(&mut page, "[bell]\nflash_taskbar = false\n");
    page.key(Key::Right, NONE);
    assert_eq!(
        asked(&mut page),
        [set("bell", "flash_taskbar", Some(Literal::Flag(true)))]
    );
}

#[test]
fn a_choice_goes_through_its_words_with_right_and_left_and_around() {
    let (mut page, _) = page();
    select(&mut page, "bell.mode");
    page.key(Key::Right, NONE);
    assert_eq!(asked(&mut page), [set("bell", "mode", text("visual"))]);
    with_file(&mut page, "[bell]\nmode = \"audible\"\n");
    page.key(Key::Right, NONE);
    assert_eq!(asked(&mut page), [set("bell", "mode", text("off"))]);
    page.key(Key::Left, NONE);
    assert_eq!(asked(&mut page), [set("bell", "mode", text("visual"))]);
    with_file(&mut page, "[bell]\nmode = \"off\"\n");
    page.key(Key::Char('h'), NONE);
    assert_eq!(asked(&mut page), [set("bell", "mode", text("audible"))]);
    page.key(Key::Enter, NONE);
    assert_eq!(asked(&mut page), [set("bell", "mode", text("visual"))]);
}

#[test]
fn a_number_is_typed_on_a_line_that_enter_applies() {
    let (mut page, mut terminal) = page();
    select(&mut page, "font.size");
    press(&mut page, &mut terminal, Key::Enter);
    assert!(page.edit.is_some());
    // The line starts with the value as it is, and has the cursor.
    assert!(has(&terminal, "14"));
    assert!(
        screen(&terminal)[39].contains("Enter to apply, Esc to leave it: a number from 6 to 72")
    );
    assert!(page.cursor_shown.is_some());
    for _ in 0..2 {
        page.key(Key::Backspace, NONE);
    }
    type_in(&mut page, "16.5");
    page.draw(&mut terminal);
    assert!(has(&terminal, "16.5"));
    page.key(Key::Enter, NONE);
    assert_eq!(
        asked(&mut page),
        [set("font", "size", Some(Literal::Number(16.5)))]
    );
    assert!(page.edit.is_none());
    page.draw(&mut terminal);
    assert_eq!(page.cursor_shown, None);
}

#[test]
fn a_value_is_checked_before_it_is_asked_for() {
    let (mut page, mut terminal) = page();
    select(&mut page, "font.size");
    page.key(Key::Enter, NONE);
    page.key(Key::Char('u'), CTRL);
    type_in(&mut page, "500");
    page.key(Key::Enter, NONE);
    page.draw(&mut terminal);
    // Nothing is asked for, the line stays, and the page says what is taken.
    assert_eq!(asked(&mut page), []);
    assert!(page.edit.is_some());
    assert!(has(&terminal, "font.size: expected a number from 6 to 72"));
    assert_eq!(
        cell_of(&terminal, "font.size: expected").fg,
        Color::Indexed(1)
    );
    // What is typed next takes the words down, and a value that is taken
    // is asked for.
    page.key(Key::Backspace, NONE);
    page.key(Key::Backspace, NONE);
    page.key(Key::Enter, NONE);
    assert_eq!(
        asked(&mut page),
        [set("font", "size", Some(Literal::Number(5.0)))]
            .into_iter()
            .take(0)
            .collect::<Vec<_>>()
    );
    page.key(Key::Char('0'), NONE);
    page.key(Key::Enter, NONE);
    assert_eq!(
        asked(&mut page),
        [set("font", "size", Some(Literal::Number(50.0)))]
    );
}

#[test]
fn escape_leaves_a_line_as_it_was() {
    let (mut page, mut terminal) = page();
    select(&mut page, "font.size");
    page.key(Key::Enter, NONE);
    type_in(&mut page, "99");
    press(&mut page, &mut terminal, Key::Escape);
    assert!(page.edit.is_none());
    assert_eq!(asked(&mut page), []);
    assert!(has(&terminal, "14"));
    assert!(!has(&terminal, "1499"));
}

#[test]
fn a_whole_number_is_typed_the_same_way() {
    let (mut page, _) = page();
    select(&mut page, "window.columns");
    page.key(Key::Enter, NONE);
    page.key(Key::Char('u'), CTRL);
    type_in(&mut page, "120");
    page.key(Key::Enter, NONE);
    assert_eq!(
        asked(&mut page),
        [set("window", "columns", Some(Literal::Integer(120)))]
    );
    page.key(Key::Enter, NONE);
    page.key(Key::Char('u'), CTRL);
    type_in(&mut page, "12.5");
    page.key(Key::Enter, NONE);
    assert_eq!(asked(&mut page), []);
    assert!(page.status.as_ref().is_some_and(|status| status.bad));
}

#[test]
fn a_colour_is_typed_as_hex_and_written_in_capitals() {
    let (mut page, _) = page();
    select(&mut page, "colors.cursor");
    page.key(Key::Enter, NONE);
    page.key(Key::Char('u'), CTRL);
    type_in(&mut page, "#aabbcc");
    page.key(Key::Enter, NONE);
    assert_eq!(asked(&mut page), [set("colors", "cursor", text("#AABBCC"))]);
    page.key(Key::Enter, NONE);
    page.key(Key::Char('u'), CTRL);
    type_in(&mut page, "blue");
    page.key(Key::Enter, NONE);
    assert_eq!(asked(&mut page), []);
    assert!(
        page.status
            .as_ref()
            .unwrap()
            .text
            .contains("colors.cursor: expected")
    );
}

#[test]
fn the_colours_of_the_sixteen_are_set_in_their_own_table() {
    let (mut page, _) = page();
    select(&mut page, "colors.ansi.red");
    page.key(Key::Enter, NONE);
    page.key(Key::Char('u'), CTRL);
    type_in(&mut page, "#FF0000");
    page.key(Key::Enter, NONE);
    assert_eq!(
        asked(&mut page),
        [set("colors.ansi", "red", text("#FF0000"))]
    );
}

#[test]
fn a_text_and_a_list_are_typed_the_same_way() {
    let (mut page, _) = page();
    select(&mut page, "font.family");
    page.key(Key::Enter, NONE);
    type_in(&mut page, "Cascadia Mono");
    page.key(Key::Enter, NONE);
    assert_eq!(
        asked(&mut page),
        [set("font", "family", text("Cascadia Mono"))]
    );
    select(&mut page, "shell.args");
    page.key(Key::Enter, NONE);
    type_in(&mut page, "-NoLogo, -NoProfile");
    page.key(Key::Enter, NONE);
    let args = Literal::Texts(vec!["-NoLogo".to_owned(), "-NoProfile".to_owned()]);
    assert_eq!(asked(&mut page), [set("shell", "args", Some(args))]);
}

#[test]
fn the_line_is_edited_with_the_cursor_keys() {
    let (mut page, _) = page();
    select(&mut page, "font.family");
    page.key(Key::Enter, NONE);
    type_in(&mut page, "abcd");
    page.key(Key::Left, NONE);
    page.key(Key::Left, NONE);
    page.key(Key::Char('X'), SHIFT);
    page.key(Key::Delete, NONE);
    page.key(Key::Home, NONE);
    page.key(Key::Char('>'), NONE);
    page.key(Key::End, NONE);
    page.key(Key::Char('<'), NONE);
    page.key(Key::Enter, NONE);
    assert_eq!(asked(&mut page), [set("font", "family", text(">abXd<"))]);
}

#[test]
fn text_that_an_input_method_commits_goes_into_the_line() {
    let (mut page, _) = page();
    select(&mut page, "font.family");
    page.text("ignored");
    page.key(Key::Enter, NONE);
    page.text("Fira\u{a0}Code\n");
    page.key(Key::Enter, NONE);
    let Some(Request::Set(change)) = asked(&mut page).pop() else {
        panic!("no request");
    };
    assert_eq!(change.to, text("Fira\u{a0}Code"));
}

#[test]
fn a_setting_that_the_file_has_is_taken_out_with_delete_or_backspace() {
    let (mut page, _) = page();
    with_file(&mut page, "[font]\nsize = 16\n");
    select(&mut page, "font.size");
    page.key(Key::Delete, NONE);
    assert_eq!(asked(&mut page), [set("font", "size", None)]);
    page.key(Key::Backspace, NONE);
    assert_eq!(asked(&mut page), [set("font", "size", None)]);
}

#[test]
fn a_setting_that_is_at_its_default_is_not_taken_out_again() {
    let (mut page, mut terminal) = page();
    select(&mut page, "font.size");
    press(&mut page, &mut terminal, Key::Delete);
    assert_eq!(asked(&mut page), []);
    assert!(has(&terminal, "font.size has its default already"));
}

#[test]
fn a_setting_that_is_as_asked_already_is_not_written() {
    let (mut page, mut terminal) = page();
    with_file(&mut page, "[window]\nalways_on_top = true\n");
    select(&mut page, "window.always_on_top");
    press(&mut page, &mut terminal, Key::Right);
    assert_eq!(asked(&mut page), []);
    assert!(has(&terminal, "window.always_on_top is [x] on already"));
}

#[test]
fn a_change_is_told_in_the_last_row_until_the_next_key() {
    let (mut page, mut terminal) = page();
    select(&mut page, "bell.mode");
    press(&mut page, &mut terminal, Key::Right);
    assert!(screen(&terminal)[39].contains("bell.mode is now \u{2039} visual \u{203a}"));
    press(&mut page, &mut terminal, Key::Down);
    assert!(screen(&terminal)[39].contains("q close"));
}

#[test]
fn a_change_that_is_refused_is_told_in_red() {
    let (mut page, mut terminal) = page();
    page.refuse("cannot write the file: it is read-only");
    page.draw(&mut terminal);
    assert!(has(&terminal, "cannot write the file: it is read-only"));
    assert_eq!(cell_of(&terminal, "cannot write").fg, Color::Indexed(1));
}

#[test]
fn the_button_that_resets_is_there_for_a_setting_that_is_set() {
    let (mut page, mut terminal) = page();
    select(&mut page, "font.size");
    page.draw(&mut terminal);
    assert!(!has(&terminal, "[reset]"));
    with_file(&mut page, "[font]\nsize = 16\n");
    page.draw(&mut terminal);
    assert!(has(&terminal, "[reset]"));
}

// --- The schemes ---

#[test]
fn moving_over_a_scheme_previews_it_and_moving_off_puts_it_back() {
    let (mut page, _) = page();
    page.set_scheme(schemes::find("Dracula").unwrap());
    select(&mut page, "colors.scheme");
    assert_eq!(page.preview(), None);
    page.key(Key::Down, NONE);
    assert_eq!(
        page.preview().map(|scheme| scheme.name),
        Some("Tabby Default")
    );
    page.key(Key::Down, NONE);
    assert_eq!(
        page.preview().map(|scheme| scheme.name),
        Some("Tabby Default Light")
    );
    page.key(Key::Up, NONE);
    page.key(Key::Up, NONE);
    assert_eq!(page.preview(), None);
    // And a section away.
    page.key(Key::Down, NONE);
    assert!(page.preview().is_some());
    page.key(Key::Char('j'), CTRL);
    assert_eq!(page.preview(), None);
}

#[test]
fn enter_on_a_scheme_keeps_it() {
    let (mut page, mut terminal) = page();
    select(&mut page, "colors.scheme");
    for _ in 0..3 {
        page.key(Key::Down, NONE);
    }
    let wanted = page.preview().unwrap();
    press(&mut page, &mut terminal, Key::Enter);
    assert_eq!(asked(&mut page), [Request::Keep(wanted)]);
    assert!(std::ptr::eq(page.outside.scheme, wanted));
    assert!(has(
        &terminal,
        &format!("The colour scheme is {}", wanted.name)
    ));
}

#[test]
fn enter_on_the_scheme_setting_goes_to_the_scheme_in_use() {
    let (mut page, _) = page();
    page.set_scheme(schemes::find("Nord").unwrap());
    select(&mut page, "colors.scheme");
    page.key(Key::Enter, NONE);
    assert_eq!(page.preview().map(|scheme| scheme.name), Some("Nord"));
    assert_eq!(asked(&mut page), []);
}

#[test]
fn a_scheme_is_found_by_the_search() {
    let (mut page, mut terminal) = page();
    page.key(Key::Char('/'), NONE);
    type_in(&mut page, "dracula");
    page.draw(&mut terminal);
    assert_eq!(page.preview().map(|scheme| scheme.name), Some("Dracula"));
}

// --- Moving over the page ---

#[test]
fn the_keys_for_moving_are_those_of_the_arrows_vi_and_emacs() {
    let (mut page, _) = page();
    select(&mut page, "window.columns");
    let at = page.selected;
    page.key(Key::Down, NONE);
    page.key(Key::Char('j'), NONE);
    page.key(Key::Char('n'), CTRL);
    assert_eq!(page.selected, at + 3);
    page.key(Key::Up, NONE);
    page.key(Key::Char('k'), NONE);
    page.key(Key::Char('p'), CTRL);
    assert_eq!(page.selected, at);
    page.key(Key::Home, NONE);
    assert_eq!(page.selected, 0);
    page.key(Key::End, NONE);
    assert_eq!(page.selected, page.view().rows.len() - 1);
    page.key(Key::Char('g'), NONE);
    assert_eq!(page.selected, 0);
    page.key(Key::Char('G'), SHIFT);
    assert_eq!(page.selected, page.view().rows.len() - 1);
}

#[test]
fn page_down_moves_about_a_page_of_lines() {
    let (mut page, mut terminal) = page_of(100, 20);
    page.focus = Focus::Rows;
    let before = page.selected;
    press(&mut page, &mut terminal, Key::PageDown);
    assert!(page.selected > before + 3, "{}", page.selected);
    let there = page.selected;
    press(&mut page, &mut terminal, Key::PageUp);
    assert!(page.selected < there);
    for _ in 0..30 {
        page.key(Key::PageDown, NONE);
    }
    assert_eq!(page.selected, page.view().rows.len() - 1);
}

#[test]
fn tab_goes_between_the_sections_and_the_rows_and_ctrl_j_and_k_between_sections() {
    let (mut page, mut terminal) = page();
    assert_eq!(page.focus, Focus::Rows);
    press(&mut page, &mut terminal, Key::Tab);
    assert_eq!(page.focus, Focus::Sections);
    // In the column the arrows move the section.
    page.key(Key::Down, NONE);
    assert_eq!(page.part, 1);
    page.draw(&mut terminal);
    assert!(has(&terminal, "family"));
    page.key(Key::Char('j'), NONE);
    assert_eq!(page.part, 2);
    page.key(Key::Enter, NONE);
    assert_eq!(page.focus, Focus::Rows);
    page.key(Key::Tab, SHIFT);
    assert_eq!(page.focus, Focus::Sections);
    page.key(Key::Right, NONE);
    assert_eq!(page.focus, Focus::Rows);
    page.key(Key::Char('k'), CTRL);
    assert_eq!(page.part, 1);
    page.key(Key::Char('j'), CTRL);
    page.key(Key::Char('j'), CTRL);
    assert_eq!(page.part, 3);
    assert_eq!(page.focus, Focus::Rows);
    // The last section is the one of the profiles, and there are no more.
    for _ in 0..30 {
        page.key(Key::Char('j'), CTRL);
    }
    assert_eq!(page.part, page.parts() - 1);
}

#[test]
fn left_goes_back_to_the_sections_from_a_row_that_has_no_choice() {
    let (mut page, _) = page();
    select(&mut page, "font.size");
    page.key(Key::Left, NONE);
    assert_eq!(page.focus, Focus::Sections);
    assert_eq!(asked(&mut page), []);
}

#[test]
fn q_closes_the_page() {
    let (mut page, _) = page();
    assert!(!page.is_done());
    page.key(Key::Char('q'), NONE);
    assert!(page.is_done());
}

#[test]
fn keys_that_the_page_does_not_know_do_nothing() {
    let (mut page, mut terminal) = page();
    let before = screen(&terminal);
    for (key, mods) in [
        (Key::Char('x'), NONE),
        (Key::F(5), NONE),
        (Key::Char('a'), Mods::ALT),
        (Key::Char('t'), Mods::SUPER),
        (Key::Insert, NONE),
    ] {
        page.key(key, mods);
    }
    page.draw(&mut terminal);
    assert_eq!(screen(&terminal), before);
    assert_eq!(asked(&mut page), []);
    assert!(!page.is_done());
}

// --- The search ---

#[test]
fn the_search_finds_settings_in_every_section_by_name_and_by_words() {
    let (mut page, mut terminal) = page();
    page.key(Key::Char('/'), NONE);
    type_in(&mut page, "opacity");
    page.draw(&mut terminal);
    assert!(screen(&terminal)[0].contains("/ opacity"));
    assert!(has(&terminal, "window.opacity"));
    // A word in what it says, in another section.
    page.key(Key::Char('u'), CTRL);
    type_in(&mut page, "taskbar flash");
    page.draw(&mut terminal);
    assert!(has(&terminal, "bell.flash_taskbar"));
    assert!(!has(&terminal, "window.opacity"));
}

#[test]
fn a_search_with_nothing_found_says_so() {
    let (mut page, mut terminal) = page();
    page.key(Key::Char('/'), NONE);
    type_in(&mut page, "zzzzzz");
    page.draw(&mut terminal);
    assert!(has(&terminal, "Nothing is found for \"zzzzzz\"."));
}

#[test]
fn what_is_found_is_moved_through_and_a_setting_changed_from_it() {
    let (mut page, mut terminal) = page();
    page.key(Key::Char('/'), NONE);
    type_in(&mut page, "bell");
    page.key(Key::Enter, NONE);
    page.draw(&mut terminal);
    assert!(screen(&terminal)[0].contains("Esc clears"));
    // Keys are the rows' again, and the search stays.
    assert!(page.view().rows.len() >= 3);
    press(&mut page, &mut terminal, Key::Down);
    assert_eq!(page.selected, 1);
    select_in_search(&mut page, "bell.mode");
    page.key(Key::Right, NONE);
    assert_eq!(asked(&mut page), [set("bell", "mode", text("visual"))]);
}

#[test]
fn escape_clears_the_search_and_enter_in_an_empty_one_leaves_it() {
    let (mut page, mut terminal) = page();
    page.key(Key::Char('/'), NONE);
    type_in(&mut page, "bell");
    page.key(Key::Enter, NONE);
    press(&mut page, &mut terminal, Key::Escape);
    assert_eq!(page.filter, Filter::Off);
    assert!(screen(&terminal)[0].contains("/ to search"));
    page.key(Key::Char('/'), NONE);
    page.key(Key::Enter, NONE);
    assert_eq!(page.filter, Filter::Off);
    page.key(Key::Char('/'), NONE);
    type_in(&mut page, "x");
    page.key(Key::Escape, NONE);
    assert_eq!(page.filter, Filter::Off);
}

#[test]
fn what_is_typed_in_the_search_is_not_taken_for_keys() {
    let (mut page, _) = page();
    page.key(Key::Char('/'), NONE);
    // `q` and `j` and `/` are letters here.
    type_in(&mut page, "q/j");
    assert_eq!(page.filter, Filter::Typing("q/j".to_owned()));
    assert!(!page.is_done());
    page.key(Key::Backspace, NONE);
    page.text("\u{e9}");
    assert_eq!(page.filter, Filter::Typing("q/\u{e9}".to_owned()));
}

#[test]
fn the_search_finds_bindings_and_profiles() {
    let (mut page, mut terminal) = page();
    page.set_bindings(vec![(
        Mode::Insert,
        vec![("ctrl+t".to_owned(), Command::NewTab)],
    )]);
    page.set_profiles(vec![ProfileLine {
        name: "Build box".to_owned(),
        runs: "ssh me@build:22".to_owned(),
    }]);
    page.key(Key::Char('/'), NONE);
    type_in(&mut page, "new_tab");
    page.draw(&mut terminal);
    assert!(has(&terminal, "ctrl+t"));
    page.key(Key::Char('u'), CTRL);
    type_in(&mut page, "build");
    page.draw(&mut terminal);
    assert!(has(&terminal, "ssh me@build:22"));
}

// --- The keys and the profiles ---

#[test]
fn the_keys_section_lists_the_bindings_in_force_by_mode() {
    let (mut page, mut terminal) = page();
    page.set_bindings(vec![
        (Mode::Insert, vec![("ctrl+t".to_owned(), Command::NewTab)]),
        (Mode::Normal, vec![("j".to_owned(), Command::Quit)]),
    ]);
    page.set_part(page.parts() - 2);
    page.draw(&mut terminal);
    assert!(has(&terminal, "[keys.insert]"));
    assert!(has(&terminal, "Open the config file in an editor"));
    let (row, _) = find(&terminal, "ctrl+t").unwrap();
    let lines = screen(&terminal);
    let line = &lines[usize::from(row)];
    assert!(
        line.contains("insert") && line.contains("new_tab"),
        "{line:?}"
    );
    assert!(lines[usize::from(row) + 1].contains(Command::NewTab.description()));
    assert!(has(&terminal, "normal"));
}

#[test]
fn the_profiles_section_lists_the_profiles_of_the_file() {
    let (mut page, mut terminal) = page();
    page.set_profiles(vec![
        ProfileLine {
            name: "Work".to_owned(),
            runs: "ssh me@host:22".to_owned(),
        },
        ProfileLine {
            name: "Local".to_owned(),
            runs: "pwsh.exe".to_owned(),
        },
    ]);
    page.set_part(page.parts() - 1);
    page.draw(&mut terminal);
    assert!(has(&terminal, "Work"));
    assert!(has(&terminal, "ssh me@host:22"));
    assert!(has(&terminal, "Local"));
    assert!(has(&terminal, "[[profiles]]"));
}

#[test]
fn the_profiles_section_has_a_row_for_each_thing_the_form_does() {
    let (mut page, mut terminal) = page();
    page.set_part(page.parts() - 1);
    page.draw(&mut terminal);
    for label in ["Make a new profile", "Change a profile", "Delete a profile"] {
        assert!(has(&terminal, label), "{label}");
    }
    let mut commands = Vec::new();
    for _ in 0..4 {
        page.key(Key::Enter, NONE);
        commands.extend(asked(&mut page));
        page.key(Key::Down, NONE);
    }
    assert_eq!(
        commands,
        [
            Request::Run(Command::NewProfile),
            Request::Run(Command::EditProfile),
            Request::Run(Command::DeleteProfile),
            Request::Run(Command::OpenConfigFile),
        ]
    );
}

#[test]
fn the_row_that_opens_the_file_runs_the_command_for_it() {
    let (mut page, mut terminal) = page();
    page.set_file(Some("C:\\config\\ferterm.toml".to_owned()), Ok(None));
    page.set_part(page.parts() - 2);
    page.draw(&mut terminal);
    assert!(has(&terminal, "C:\\config\\ferterm.toml"));
    page.key(Key::Enter, NONE);
    assert_eq!(asked(&mut page), [Request::Run(Command::OpenConfigFile)]);
}

#[test]
fn a_binding_is_not_run_by_choosing_it() {
    let (mut page, _) = page();
    page.set_bindings(vec![(
        Mode::Insert,
        vec![("ctrl+q".to_owned(), Command::Quit)],
    )]);
    page.set_part(page.parts() - 2);
    page.key(Key::Down, NONE);
    page.key(Key::Enter, NONE);
    assert_eq!(asked(&mut page), []);
}

// --- Clicks ---

#[test]
fn a_click_on_a_section_shows_it() {
    let (mut page, mut terminal) = page();
    let (col, row) = at(&terminal, "Window");
    page.click(col, row, 1);
    page.draw(&mut terminal);
    assert_eq!(page.part, 2);
    assert_eq!(page.focus, Focus::Sections);
    assert!(has(&terminal, "columns"));
}

#[test]
fn a_click_on_a_row_selects_it() {
    let (mut page, mut terminal) = page();
    page.set_part(1);
    page.draw(&mut terminal);
    let (col, row) = at(&terminal, "size");
    page.click(col, row, 1);
    page.draw(&mut terminal);
    assert_eq!(page.focus, Focus::Rows);
    let Some(Row::Setting { section, at }) = page.selected_row() else {
        panic!("no setting selected");
    };
    assert_eq!(page.setting(section, at).path(), "font.size");
    assert_eq!(asked(&mut page), []);
    assert!(page.edit.is_none());
}

#[test]
fn a_second_click_on_a_value_that_is_typed_begins_the_line() {
    let (mut page, mut terminal) = page();
    select(&mut page, "font.family");
    page.draw(&mut terminal);
    let (col, row) = at(&terminal, "(empty)");
    page.click(col, row, 1);
    assert!(page.edit.is_some());
    page.draw(&mut terminal);
    // Anywhere else leaves it as it was.
    page.click(0, 38, 1);
    assert!(page.edit.is_none());
    assert_eq!(asked(&mut page), []);
}

#[test]
fn a_click_on_the_value_of_a_flag_changes_it_and_one_on_its_name_only_selects() {
    let (mut page, mut terminal) = page();
    page.set_part(2);
    page.draw(&mut terminal);
    let (col, row) = at(&terminal, "always_on_top");
    page.click(col, row, 1);
    assert_eq!(asked(&mut page), []);
    page.draw(&mut terminal);
    // The value, which is in the same row as the name.
    let (_, row) = at(&terminal, "always_on_top");
    let line = &screen(&terminal)[usize::from(row)];
    let col = line.find("[ ] off").unwrap() as u16;
    page.click(col, row, 1);
    assert_eq!(
        asked(&mut page),
        [set("window", "always_on_top", Some(Literal::Flag(true)))]
    );
}

#[test]
fn a_click_on_the_value_of_a_choice_changes_it() {
    let (mut page, mut terminal) = page();
    page.set_part(4);
    page.draw(&mut terminal);
    let (col, row) = at(&terminal, "\u{2039} off \u{203a}");
    page.click(col + 2, row, 1);
    assert_eq!(asked(&mut page), [set("bell", "mode", text("visual"))]);
}

#[test]
fn a_click_on_a_scheme_keeps_it() {
    let (mut page, mut terminal) = page();
    select(&mut page, "colors.scheme");
    page.draw(&mut terminal);
    let (col, row) = at(&terminal, "Campbell");
    page.click(col, row, 1);
    let kept = schemes::find("Campbell").unwrap();
    assert_eq!(asked(&mut page), [Request::Keep(kept)]);
}

#[test]
fn a_click_on_the_reset_button_takes_the_setting_out() {
    let (mut page, mut terminal) = page();
    with_file(&mut page, "[font]\nsize = 16\n");
    select(&mut page, "font.size");
    page.draw(&mut terminal);
    let (col, row) = at(&terminal, "[reset]");
    page.click(col + 1, row, 1);
    assert_eq!(asked(&mut page), [set("font", "size", None)]);
}

#[test]
fn a_click_on_the_row_that_opens_the_file_runs_the_command() {
    let (mut page, mut terminal) = page();
    page.set_part(page.parts() - 2);
    page.draw(&mut terminal);
    let (col, row) = at(&terminal, "Open the config file in an editor");
    page.click(col, row, 1);
    assert_eq!(asked(&mut page), [Request::Run(Command::OpenConfigFile)]);
}

#[test]
fn a_click_on_a_note_or_the_title_does_nothing() {
    let (mut page, mut terminal) = page();
    let before = (page.part, page.selected);
    page.click(30, 0, 1);
    page.click(30, 1, 1);
    page.click(30, 2, 1);
    page.click(99, 39, 1);
    page.draw(&mut terminal);
    assert_eq!((page.part, page.selected), before);
    assert_eq!(asked(&mut page), []);
}

#[test]
fn a_click_ends_the_search_that_is_typed_and_keeps_what_it_found() {
    let (mut page, mut terminal) = page();
    page.key(Key::Char('/'), NONE);
    type_in(&mut page, "opacity");
    page.draw(&mut terminal);
    let (col, row) = at(&terminal, "window.opacity");
    page.click(col, row, 1);
    assert_eq!(page.filter, Filter::Kept("opacity".to_owned()));
}

// --- What the page is given ---

#[test]
fn the_selection_is_kept_in_range_when_what_is_listed_shrinks() {
    let (mut page, _) = page();
    let bindings = (0..5).map(|n| (format!("f{n}"), Command::NewTab)).collect();
    page.set_bindings(vec![(Mode::Insert, bindings)]);
    page.set_part(page.parts() - 2);
    page.key(Key::End, NONE);
    assert_eq!(page.selected, 5);
    page.set_bindings(Vec::new());
    assert_eq!(page.selected, 0);
}

#[test]
fn requests_are_given_once_and_in_order() {
    let (mut page, _) = page();
    select(&mut page, "bell.flash_taskbar");
    page.key(Key::Left, NONE);
    select(&mut page, "bell.mode");
    page.key(Key::Right, NONE);
    let both = asked(&mut page);
    assert_eq!(both.len(), 2);
    assert!(matches!(&both[0], Request::Set(change) if change.key == "flash_taskbar"));
    assert_eq!(asked(&mut page), []);
}
