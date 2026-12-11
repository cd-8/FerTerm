use ferterm_core::Size;

use super::*;
use crate::app::frame::HighlightKind::{Chosen, Listed};

const NO_MODS: Mods = Mods::empty();

const KINDS: &[&str] = &["Local", "SSH", "Telnet"];

fn is_ssh(fields: &Fields) -> bool {
    fields.word("type") == "SSH"
}

fn is_remote(fields: &Fields) -> bool {
    fields.word("type") != "Local"
}

fn note(fields: &Fields) -> &'static str {
    if is_ssh(fields) {
        "ssh asks for a password itself"
    } else {
        ""
    }
}

/// A form of a choice of what to run, a name, the program that a local one
/// runs, and the host, the port and a switch of the remote ones, which also
/// have a note under them where they are SSH. It is handed over as the
/// words of what it holds, if it has a name.
fn form() -> Filling {
    let fields = vec![
        Field::choice("type", "Type", KINDS, 1),
        Field::text("name", "Name", ""),
        Field::text("program", "Program", "").when(|f| f.word("type") == "Local"),
        Field::text("host", "Host", "").when(is_remote),
        Field::text("port", "Port", "").hint("22").when(is_remote),
        Field::switch("agent", "Agent forwarding", false).when(is_ssh),
    ];
    let submit: Submit = Box::new(|fields| {
        if fields.text("name").is_empty() {
            return Err("the name is empty".to_owned());
        }
        let shown = format!(
            "{} {} {} {} {}",
            fields.word("type"),
            fields.text("name"),
            fields.text("host"),
            fields.text("port"),
            fields.is_on("agent")
        );
        Ok(Outcome::Tell(shown))
    });
    Filling::new("New profile", fields, note, submit)
}

fn terminal(cols: u16, rows: u16) -> Terminal {
    Terminal::new(Size::new(cols, rows))
}

fn press(filling: &mut Filling, key: Key) -> Outcome {
    filling.key(key, NO_MODS)
}

fn chord(filling: &mut Filling, key: char, mods: Mods) -> Outcome {
    filling.key(Key::Char(key), mods)
}

/// Types every character of `text` as a key press.
fn type_keys(filling: &mut Filling, text: &str) {
    for c in text.chars() {
        assert_eq!(press(filling, Key::Char(c)), Outcome::Stay, "`{c}`");
    }
}

fn shown(filling: &mut Filling, cols: u16, rows: u16) -> Overlay {
    let mut overlay = Overlay::default();
    filling.overlay(&terminal(cols, rows), &mut overlay);
    overlay
}

/// What `cells` show, a character to a cell and without the blanks at the
/// end.
fn text_of(cells: &[Cell]) -> String {
    let shown = cells
        .iter()
        .filter(|cell| !cell.attrs.contains(Attrs::WIDE_SPACER));
    let text: String = shown.map(|cell| cell.ch).collect();
    text.trim_end().to_owned()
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

/// The rows of an overlay as text, from the top one down.
fn rows(overlay: &Overlay) -> Vec<String> {
    let mut rows = Vec::new();
    while overlay.patches.on_row(rows.len() as u16).next().is_some() {
        rows.push(text_of(&cells(overlay, rows.len() as u16)));
    }
    rows
}

/// The rows the form shows in a pane of this size.
fn listed(filling: &mut Filling, cols: u16, rows_of_pane: u16) -> Vec<String> {
    rows(&shown(filling, cols, rows_of_pane))
}

/// The row that is highlighted as chosen: there is one at most.
fn chosen(overlay: &Overlay) -> Option<u16> {
    let rows: Vec<u16> = overlay
        .highlights
        .iter()
        .filter(|run| run.kind == Chosen)
        .map(|run| run.row)
        .collect();
    assert!(rows.len() <= 1, "{rows:?}");
    rows.first().copied()
}

/// What `form` has typed in the field with `key`.
fn typed<'a>(filling: &'a Filling, key: &str) -> &'a str {
    filling.fields().text(key)
}

// What is shown.

#[test]
fn the_first_row_has_the_title_and_the_keys() {
    let mut filling = form();
    let rows = listed(&mut filling, 80, 12);
    assert_eq!(
        rows[0],
        " New profile  Enter save \u{b7} Esc cancel \u{b7} Tab next field"
    );
}

#[test]
fn a_row_is_the_label_and_the_value_in_columns_as_wide_as_the_widest_label() {
    let mut filling = form();
    let rows = listed(&mut filling, 80, 12);
    // The widest label is that of the switch, which shows only for SSH
    // and sets the width of all.
    assert_eq!(rows[1], " Type              \u{2039} SSH \u{203a}");
    assert_eq!(rows[2], " Name");
    assert_eq!(rows[3], " Host");
    // The hint of a text that is empty.
    assert_eq!(rows[4], " Port              22");
    assert_eq!(rows[5], " Agent forwarding  [ ]");
    assert_eq!(rows[6], " ssh asks for a password itself");
    assert_eq!(rows.len(), 7);
}

#[test]
fn what_is_typed_is_shown_and_the_cursor_is_at_its_end() {
    let mut filling = form();
    press(&mut filling, Key::Tab);
    type_keys(&mut filling, "Work");
    let overlay = shown(&mut filling, 80, 12);
    let rows = rows(&overlay);
    assert_eq!(rows[2], " Name              Work");
    // After the label column of 16, the inset and the gap, and the text.
    assert_eq!(overlay.cursor, Some((1 + 16 + 2 + 4, 2)));
    assert_eq!(chosen(&overlay), Some(2));
}

#[test]
fn the_focused_row_is_set_apart_as_a_whole_and_no_other_is() {
    let mut filling = form();
    for focus in 1..=5 {
        let overlay = shown(&mut filling, 40, 12);
        // The title is the first row, and the fields are below it.
        assert_eq!(chosen(&overlay), Some(focus), "{focus}");
        let all: Vec<_> = overlay
            .highlights
            .iter()
            .filter(|run| run.kind == Chosen)
            .collect();
        assert_eq!(all[0].cols, 0..=39);
        for run in overlay.highlights.iter().filter(|run| run.kind != Chosen) {
            assert_eq!(run.kind, Listed);
            assert_ne!(run.row, focus);
        }
        press(&mut filling, Key::Tab);
    }
}

#[test]
fn the_cursor_is_on_the_start_of_the_value_of_a_choice_and_of_a_switch() {
    let mut filling = form();
    let overlay = shown(&mut filling, 80, 12);
    assert_eq!(overlay.cursor, Some((1 + 16 + 2, 1)));
    for _ in 0..5 {
        press(&mut filling, Key::Tab);
    }
    // Back at the choice, and on to the switch the other way.
    assert_eq!(chosen(&shown(&mut filling, 80, 12)), Some(1));
    press(&mut filling, Key::Tab);
    press(&mut filling, Key::Tab);
    press(&mut filling, Key::Tab);
    press(&mut filling, Key::Tab);
    let overlay = shown(&mut filling, 80, 12);
    assert_eq!(chosen(&overlay), Some(5));
    assert_eq!(overlay.cursor, Some((1 + 16 + 2, 5)));
}

#[test]
fn a_text_that_is_empty_shows_its_hint_dim_and_one_that_is_typed_shows_none() {
    let mut filling = form();
    let overlay = shown(&mut filling, 80, 12);
    let hint = cells(&overlay, 4);
    assert!(hint[19].attrs.contains(Attrs::DIM), "{:?}", hint[19]);
    assert_eq!(hint[19].ch, '2');
    for _ in 0..3 {
        press(&mut filling, Key::Tab);
    }
    type_keys(&mut filling, "2222");
    let overlay = shown(&mut filling, 80, 12);
    assert_eq!(rows(&overlay)[4], " Port              2222");
    assert!(!cells(&overlay, 4)[19].attrs.contains(Attrs::DIM));
}

#[test]
fn a_switch_is_ticked_where_it_is_on() {
    let mut filling = form();
    for _ in 0..4 {
        press(&mut filling, Key::Tab);
    }
    press(&mut filling, Key::Char(' '));
    assert_eq!(listed(&mut filling, 80, 12)[5], " Agent forwarding  [x]");
    press(&mut filling, Key::Char(' '));
    assert_eq!(listed(&mut filling, 80, 12)[5], " Agent forwarding  [ ]");
}

#[test]
fn the_title_is_bold_and_the_keys_after_it_are_dim() {
    let mut filling = form();
    let overlay = shown(&mut filling, 80, 12);
    let head = cells(&overlay, 0);
    assert!(head[1].attrs.contains(Attrs::BOLD));
    assert!(!head[1].attrs.contains(Attrs::DIM));
    let at = "New profile".len() + 3;
    assert!(head[at].attrs.contains(Attrs::DIM), "{:?}", head[at]);
    assert!(!head[at].attrs.contains(Attrs::BOLD));
}

// What the keys do.

#[test]
fn characters_are_typed_at_the_end_of_a_text() {
    let mut filling = form();
    press(&mut filling, Key::Tab);
    type_keys(&mut filling, "My Work");
    assert_eq!(typed(&filling, "name"), "My Work");
    // Shift is a part of what is typed.
    assert_eq!(filling.key(Key::Char('!'), Mods::SHIFT), Outcome::Stay);
    assert_eq!(typed(&filling, "name"), "My Work!");
    // So is text that did not come as a key press, but not a control
    // character in it.
    filling.text(" and \u{e9}\u{4e16}\r\n\t\x1b");
    assert_eq!(typed(&filling, "name"), "My Work! and \u{e9}\u{4e16}");
}

#[test]
fn backspace_takes_the_last_character_back_and_does_nothing_for_none() {
    let mut filling = form();
    press(&mut filling, Key::Tab);
    type_keys(&mut filling, "ab");
    press(&mut filling, Key::Backspace);
    assert_eq!(typed(&filling, "name"), "a");
    press(&mut filling, Key::Backspace);
    assert_eq!(press(&mut filling, Key::Backspace), Outcome::Stay);
    assert_eq!(typed(&filling, "name"), "");
    // The form stays open, and a choice is not changed by it.
    press(&mut filling, Key::Up);
    press(&mut filling, Key::Backspace);
    assert_eq!(filling.fields().word("type"), "SSH");
}

#[test]
fn control_u_clears_a_text_and_control_w_takes_its_last_word_back() {
    let mut filling = form();
    press(&mut filling, Key::Tab);
    type_keys(&mut filling, "one two  three");
    assert_eq!(chord(&mut filling, 'w', Mods::CTRL), Outcome::Stay);
    assert_eq!(typed(&filling, "name"), "one two  ");
    chord(&mut filling, 'w', Mods::CTRL);
    assert_eq!(typed(&filling, "name"), "one ");
    chord(&mut filling, 'w', Mods::CTRL);
    assert_eq!(typed(&filling, "name"), "");
    chord(&mut filling, 'w', Mods::CTRL);
    assert_eq!(typed(&filling, "name"), "");
    type_keys(&mut filling, "all of it");
    assert_eq!(chord(&mut filling, 'u', Mods::CTRL), Outcome::Stay);
    assert_eq!(typed(&filling, "name"), "");
    // Nothing of it is typed.
    assert_eq!(typed(&filling, "host"), "");
}

#[test]
fn trailing_blanks_go_with_the_word_that_control_w_takes() {
    let mut filling = form();
    press(&mut filling, Key::Tab);
    type_keys(&mut filling, "a-b   ");
    chord(&mut filling, 'w', Mods::CTRL);
    assert_eq!(typed(&filling, "name"), "");
}

#[test]
fn right_and_space_go_to_the_next_word_of_a_choice_and_left_to_the_one_before() {
    let mut filling = form();
    let word = |filling: &Filling| filling.fields().word("type");
    assert_eq!(word(&filling), "SSH");
    press(&mut filling, Key::Right);
    assert_eq!(word(&filling), "Telnet");
    // Round from the last to the first.
    press(&mut filling, Key::Char(' '));
    assert_eq!(word(&filling), "Local");
    press(&mut filling, Key::Left);
    assert_eq!(word(&filling), "Telnet");
    press(&mut filling, Key::Left);
    assert_eq!(word(&filling), "SSH");
    // Other characters leave it alone.
    type_keys(&mut filling, "x");
    assert_eq!(word(&filling), "SSH");
    assert_eq!(typed(&filling, "name"), "");
}

#[test]
fn space_turns_a_switch_and_the_arrows_leave_it_alone() {
    let mut filling = form();
    for _ in 0..4 {
        press(&mut filling, Key::Tab);
    }
    assert!(!filling.fields().is_on("agent"));
    press(&mut filling, Key::Right);
    press(&mut filling, Key::Left);
    assert!(!filling.fields().is_on("agent"));
    press(&mut filling, Key::Char(' '));
    assert!(filling.fields().is_on("agent"));
    press(&mut filling, Key::Char(' '));
    assert!(!filling.fields().is_on("agent"));
}

#[test]
fn the_keys_for_the_next_field_go_to_it_and_those_for_the_one_before_come_back() {
    let next = [
        (Key::Tab, NO_MODS),
        (Key::Down, NO_MODS),
        (Key::Char('n'), Mods::CTRL),
        (Key::Char('j'), Mods::CTRL),
    ];
    let before = [
        (Key::Tab, Mods::SHIFT),
        (Key::Up, NO_MODS),
        (Key::Char('p'), Mods::CTRL),
        (Key::Char('k'), Mods::CTRL),
    ];
    for ((forward, forward_mods), (back, back_mods)) in next.into_iter().zip(before) {
        let mut filling = form();
        let at = |filling: &mut Filling| chosen(&shown(filling, 80, 12));
        assert_eq!(at(&mut filling), Some(1));
        assert_eq!(filling.key(forward, forward_mods), Outcome::Stay);
        assert_eq!(at(&mut filling), Some(2), "{forward:?}");
        filling.key(forward, forward_mods);
        assert_eq!(at(&mut filling), Some(3));
        assert_eq!(filling.key(back, back_mods), Outcome::Stay);
        assert_eq!(at(&mut filling), Some(2), "{back:?}");
        filling.key(back, back_mods);
        filling.key(back, back_mods);
        // Round from the first to the last, and on from the last to the
        // first.
        assert_eq!(at(&mut filling), Some(5), "{back:?}");
        filling.key(forward, forward_mods);
        assert_eq!(at(&mut filling), Some(1), "{forward:?}");
    }
}

#[test]
fn a_letter_that_moves_between_fields_with_control_is_typed_without_it() {
    let mut filling = form();
    press(&mut filling, Key::Tab);
    type_keys(&mut filling, "njpk");
    assert_eq!(typed(&filling, "name"), "njpk");
    assert_eq!(chosen(&shown(&mut filling, 80, 12)), Some(2));
}

#[test]
fn a_choice_changes_which_fields_show_and_keeps_what_was_typed_in_the_others() {
    let mut filling = form();
    // SSH: the host, the port and the switch show.
    press(&mut filling, Key::Down);
    press(&mut filling, Key::Down);
    type_keys(&mut filling, "build");
    press(&mut filling, Key::Up);
    press(&mut filling, Key::Up);
    press(&mut filling, Key::Left);
    // Local: the program shows, and the remote fields do not.
    let rows = listed(&mut filling, 80, 12);
    assert_eq!(rows[1], " Type              \u{2039} Local \u{203a}");
    assert_eq!(rows[2], " Name");
    assert_eq!(rows[3], " Program");
    assert_eq!(rows.len(), 4);
    // It is the same host when the choice is back.
    press(&mut filling, Key::Right);
    let rows = listed(&mut filling, 80, 12);
    assert_eq!(rows[3], " Host              build");
    assert_eq!(rows.len(), 7);
}

#[test]
fn the_fields_that_do_not_show_are_passed_by_and_the_focus_is_never_on_one() {
    let mut filling = form();
    press(&mut filling, Key::Left);
    // Local: type, name, program.
    let at = |filling: &mut Filling| chosen(&shown(filling, 80, 12));
    press(&mut filling, Key::Tab);
    press(&mut filling, Key::Tab);
    assert_eq!(at(&mut filling), Some(3));
    press(&mut filling, Key::Tab);
    assert_eq!(at(&mut filling), Some(1));
    press(&mut filling, Key::Up);
    assert_eq!(at(&mut filling), Some(3));
}

#[test]
fn a_form_starts_with_the_focus_on_the_first_field_that_shows() {
    let fields = vec![
        Field::text("a", "A", "").when(|_| false),
        Field::text("b", "B", ""),
        Field::text("c", "C", ""),
    ];
    let submit: Submit = Box::new(|_| Ok(Outcome::Leave));
    let mut filling = Filling::new("Form", fields, |_| "", submit);
    assert_eq!(chosen(&shown(&mut filling, 40, 8)), Some(1));
    assert!(filling.takes_text());
}

#[test]
fn a_field_that_hides_itself_while_in_focus_gives_the_focus_to_the_next_that_shows() {
    let fields = vec![
        Field::text("first", "First", ""),
        Field::switch("hide", "Hide", false).when(|fields| !fields.is_on("hide")),
        Field::text("last", "Last", ""),
    ];
    let submit: Submit = Box::new(|_| Ok(Outcome::Leave));
    let mut filling = Filling::new("Form", fields, |_| "", submit);
    press(&mut filling, Key::Tab);
    assert_eq!(chosen(&shown(&mut filling, 40, 8)), Some(2));
    press(&mut filling, Key::Char(' '));
    assert!(filling.fields().is_on("hide"));
    assert_eq!(chosen(&shown(&mut filling, 40, 8)), Some(2));
    assert_eq!(listed(&mut filling, 40, 8).len(), 3);
    // With the one after it gone too, it is the one before.
    let fields = vec![
        Field::text("first", "First", ""),
        Field::switch("hide", "Hide", false).when(|fields| !fields.is_on("hide")),
    ];
    let submit: Submit = Box::new(|_| Ok(Outcome::Leave));
    let mut filling = Filling::new("Form", fields, |_| "", submit);
    press(&mut filling, Key::Tab);
    press(&mut filling, Key::Char(' '));
    assert_eq!(chosen(&shown(&mut filling, 40, 8)), Some(1));
}

#[test]
fn text_is_taken_only_by_a_field_that_is_a_text() {
    let mut filling = form();
    assert!(!filling.takes_text());
    filling.text("typed");
    assert_eq!(filling.fields().word("type"), "SSH");
    press(&mut filling, Key::Tab);
    assert!(filling.takes_text());
    filling.text("typed");
    assert_eq!(typed(&filling, "name"), "typed");
    for _ in 0..3 {
        press(&mut filling, Key::Tab);
    }
    assert!(!filling.takes_text());
}

#[test]
fn what_is_typed_stops_at_as_many_characters_as_a_form_takes() {
    let mut filling = form();
    press(&mut filling, Key::Tab);
    filling.text(&"x".repeat(LONGEST + 50));
    assert_eq!(typed(&filling, "name").chars().count(), LONGEST);
    type_keys(&mut filling, "yz");
    assert_eq!(typed(&filling, "name").chars().count(), LONGEST);
}

#[test]
fn escape_leaves_from_any_field_and_hands_nothing_over() {
    for tabs in 0..5 {
        let mut filling = form();
        for _ in 0..tabs {
            press(&mut filling, Key::Tab);
        }
        type_keys(&mut filling, "");
        assert_eq!(press(&mut filling, Key::Escape), Outcome::Leave);
    }
}

#[test]
fn no_other_key_does_anything() {
    let mut filling = form();
    press(&mut filling, Key::Tab);
    type_keys(&mut filling, "abc");
    let others = [
        (Key::Char('c'), Mods::CTRL),
        (Key::Char('a'), Mods::ALT),
        (Key::Char('x'), Mods::SUPER),
        (Key::Home, NO_MODS),
        (Key::End, NO_MODS),
        (Key::PageUp, NO_MODS),
        (Key::PageDown, NO_MODS),
        (Key::Delete, NO_MODS),
        (Key::Insert, NO_MODS),
        (Key::F(1), NO_MODS),
        (Key::Tab, Mods::CTRL),
        (Key::Up, Mods::ALT),
    ];
    for (key, mods) in others {
        assert_eq!(filling.key(key, mods), Outcome::Stay, "{key:?}");
        assert_eq!(typed(&filling, "name"), "abc", "{key:?}");
        assert_eq!(chosen(&shown(&mut filling, 80, 12)), Some(2), "{key:?}");
    }
}

// What Enter does.

#[test]
fn enter_hands_over_what_the_form_comes_to_from_any_field() {
    for tabs in 0..5 {
        let mut filling = form();
        press(&mut filling, Key::Tab);
        type_keys(&mut filling, "Work");
        for _ in 0..tabs {
            press(&mut filling, Key::Tab);
        }
        let handed = press(&mut filling, Key::Enter);
        assert_eq!(handed, Outcome::Tell("SSH Work   false".to_owned()));
    }
}

#[test]
fn what_is_wrong_is_said_under_the_fields_and_the_form_stays_as_it_was() {
    let mut filling = form();
    press(&mut filling, Key::Right);
    press(&mut filling, Key::Down);
    type_keys(&mut filling, "x");
    chord(&mut filling, 'u', Mods::CTRL);
    assert_eq!(press(&mut filling, Key::Enter), Outcome::Stay);
    let rows = listed(&mut filling, 80, 12);
    // Telnet has no note, and what is wrong takes its place under the
    // fields.
    assert_eq!(rows[rows.len() - 1], " the name is empty");
    assert_eq!(rows.len(), 6);
    // Bold, where a note is dim.
    let overlay = shown(&mut filling, 80, 12);
    assert!(cells(&overlay, 5)[1].attrs.contains(Attrs::BOLD));
    assert_eq!(filling.fields().word("type"), "Telnet");
    assert_eq!(chosen(&overlay), Some(2));
}

#[test]
fn what_is_wrong_is_gone_with_the_next_key_and_comes_again_with_enter() {
    let mut filling = form();
    assert_eq!(press(&mut filling, Key::Enter), Outcome::Stay);
    assert_eq!(
        listed(&mut filling, 80, 12).last().unwrap(),
        " the name is empty"
    );
    press(&mut filling, Key::Tab);
    // The note of an SSH connection is there again.
    assert_eq!(
        listed(&mut filling, 80, 12).last().unwrap(),
        " ssh asks for a password itself"
    );
    assert_eq!(press(&mut filling, Key::Enter), Outcome::Stay);
    type_keys(&mut filling, "a");
    assert_eq!(
        press(&mut filling, Key::Enter),
        Outcome::Tell("SSH a   false".to_owned())
    );
}

#[test]
fn a_form_can_be_opened_with_something_to_say_and_with_a_field_in_focus() {
    let mut filling = form()
        .focused_on("host")
        .saying("cannot write the file".to_owned());
    let overlay = shown(&mut filling, 80, 12);
    assert_eq!(chosen(&overlay), Some(3));
    assert_eq!(rows(&overlay).last().unwrap(), " cannot write the file");
    // A field that does not show cannot have the focus.
    let local = form().focused_on("program");
    assert_eq!(chosen(&shown(&mut { local }, 80, 12)), Some(1));
}

#[test]
fn a_note_is_shown_only_while_it_has_something_to_say() {
    let mut filling = form();
    assert_eq!(listed(&mut filling, 80, 12).len(), 7);
    press(&mut filling, Key::Right);
    assert_eq!(listed(&mut filling, 80, 12).len(), 5);
}

// Where it is, and what it is cut down to.

#[test]
fn in_a_narrow_pane_the_labels_are_cut_short_and_the_end_of_a_text_shows() {
    let mut filling = form();
    for _ in 0..2 {
        press(&mut filling, Key::Tab);
    }
    type_keys(&mut filling, "build.example.com");
    let overlay = shown(&mut filling, 24, 12);
    let lines = rows(&overlay);
    // 24 cells: the inset, a label of 10, a gap and 11 for the value.
    assert_eq!(lines[1], " Type        \u{2039} SSH \u{203a}");
    assert_eq!(lines[5], " Agent for\u{2026}  [ ]");
    assert_eq!(lines[3], " Host        xample.com");
    // The cursor is after the last character, in the last cell.
    assert_eq!(overlay.cursor, Some((23, 3)));
    // Nothing is wider than the pane.
    for row in 0..lines.len() as u16 {
        assert_eq!(cells(&overlay, row).len(), 24, "row {row}");
    }
    // The title has what room it needs and the keys are cut short after it.
    assert_eq!(lines[0], " New profile  Enter sav\u{2026}");
}

#[test]
fn the_keys_are_cut_short_where_the_title_leaves_little_room_for_them() {
    let mut filling = form();
    assert_eq!(
        listed(&mut filling, 26, 12)[0],
        " New profile  Enter save \u{2026}"
    );
    assert_eq!(
        listed(&mut filling, 20, 12)[0],
        " New profile  Enter\u{2026}"
    );
    assert_eq!(listed(&mut filling, 17, 12)[0], " New profile");
    assert_eq!(listed(&mut filling, 8, 12)[0], " New pr\u{2026}");
}

#[test]
fn no_pane_is_too_small_to_draw_in() {
    // A terminal has a cell at least, whatever size it is asked for.
    for cols in 0..8 {
        for pane_rows in 0..6 {
            let mut filling = form().saying("what is wrong".to_owned());
            press(&mut filling, Key::Tab);
            type_keys(&mut filling, "name");
            let size = terminal(cols, pane_rows).size();
            let overlay = shown(&mut filling, cols, pane_rows);
            // What is drawn fits.
            for run in &overlay.highlights {
                assert!(run.row < size.rows, "{cols}x{pane_rows}: {run:?}");
                assert!(*run.cols.end() < size.cols, "{cols}x{pane_rows}: {run:?}");
            }
            for row in 0..size.rows {
                for (col, cells) in overlay.patches.on_row(row) {
                    assert!(usize::from(col) + cells.len() <= usize::from(size.cols));
                }
            }
            if let Some((col, row)) = overlay.cursor {
                assert!(col < size.cols && row < size.rows, "{cols}x{pane_rows}");
            }
        }
    }
}

#[test]
fn a_form_taller_than_the_pane_scrolls_so_that_the_focused_field_is_shown() {
    let mut filling = form();
    // A pane of five rows: the title, three fields, and the row for the note.
    let first = listed(&mut filling, 80, 5);
    assert_eq!(first.len(), 5);
    assert!(first[1].starts_with(" Type"));
    assert!(first[3].starts_with(" Host"));
    assert_eq!(first[4], " ssh asks for a password itself");

    // Down to the fourth field: one field is scrolled off at the top.
    for _ in 0..3 {
        press(&mut filling, Key::Down);
    }
    let overlay = shown(&mut filling, 80, 5);
    let lines = rows(&overlay);
    assert!(lines[1].starts_with(" Name"), "{lines:?}");
    assert!(lines[3].starts_with(" Port"), "{lines:?}");
    assert_eq!(chosen(&overlay), Some(3));
    assert_eq!(lines.len(), 5);

    // And the fifth, which is the last.
    press(&mut filling, Key::Down);
    let overlay = shown(&mut filling, 80, 5);
    let lines = rows(&overlay);
    assert!(lines[1].starts_with(" Host"), "{lines:?}");
    assert!(lines[3].starts_with(" Agent"), "{lines:?}");
    assert_eq!(chosen(&overlay), Some(3));

    // Round to the first: the form is back at the top.
    press(&mut filling, Key::Down);
    let overlay = shown(&mut filling, 80, 5);
    assert!(rows(&overlay)[1].starts_with(" Type"));
    assert_eq!(chosen(&overlay), Some(1));
}

#[test]
fn the_focused_field_is_shown_in_every_pane_the_form_is_open_in() {
    for pane_rows in 2..=10 {
        let mut filling = form();
        for step in 0..12 {
            let overlay = shown(&mut filling, 60, pane_rows);
            let chosen = chosen(&overlay);
            assert!(chosen.is_some(), "{pane_rows} rows, after {step} moves");
            assert!(chosen.unwrap() < pane_rows);
            // The cursor is on the same row.
            assert_eq!(overlay.cursor.map(|(_, row)| row), chosen);
            press(&mut filling, Key::Tab);
        }
    }
}

#[test]
fn a_form_that_fits_does_not_scroll_and_one_that_grows_does_not_leave_blank_rows() {
    let mut filling = form();
    // Scrolled down in a short pane, and then given more room.
    for _ in 0..4 {
        press(&mut filling, Key::Down);
    }
    shown(&mut filling, 80, 4);
    let rows = listed(&mut filling, 80, 12);
    assert!(rows[1].starts_with(" Type"), "{rows:?}");
    assert_eq!(rows.len(), 7);
}

#[test]
fn where_the_pane_has_no_room_for_the_row_under_the_fields_what_is_wrong_takes_the_title_row() {
    let mut filling = form();
    press(&mut filling, Key::Enter);
    let rows = listed(&mut filling, 80, 2);
    assert_eq!(
        rows,
        [
            " the name is empty",
            " Type              \u{2039} SSH \u{203a}"
        ]
    );
    // With a row more it is under the field.
    let rows = listed(&mut filling, 80, 3);
    assert!(rows[0].starts_with(" New profile"));
    assert_eq!(rows[2], " the name is empty");
}

#[test]
fn a_pane_of_one_row_has_the_title_and_no_field_and_enter_still_hands_over() {
    let mut filling = form();
    press(&mut filling, Key::Tab);
    type_keys(&mut filling, "Work");
    let overlay = shown(&mut filling, 40, 1);
    assert_eq!(rows(&overlay).len(), 1);
    assert_eq!(overlay.cursor, None);
    assert_eq!(
        press(&mut filling, Key::Enter),
        Outcome::Tell("SSH Work   false".to_owned())
    );
}

#[test]
fn double_width_characters_in_a_text_take_two_cells_and_the_cursor_follows_them() {
    let mut filling = form();
    press(&mut filling, Key::Tab);
    type_keys(&mut filling, "\u{4e16}\u{754c}");
    let overlay = shown(&mut filling, 80, 12);
    assert_eq!(overlay.cursor, Some((1 + 16 + 2 + 4, 2)));
    assert_eq!(rows(&overlay)[2], " Name              \u{4e16}\u{754c}");
}

#[test]
fn a_change_of_the_terminal_changes_nothing() {
    let mut filling = form();
    assert_eq!(filling.terminal_changed(&terminal(30, 8)), Outcome::Stay);
    assert_eq!(chosen(&shown(&mut filling, 80, 12)), Some(1));
}
