//! Tests of hint mode and the command palette as a session has them: what
//! puts them up, where the keys go meanwhile, and what is left when they
//! are gone.

use ferterm_core::Attrs;

use super::*;
use crate::command::HintAction;
use crate::open;

const HINT_COPY: Command = Command::Hint(HintAction::Copy);
const HINT_OPEN: Command = Command::Hint(HintAction::Open);

/// A line with an address and a path on it, which hint mode labels `a`
/// and `s`.
const FOUND: &str = "see https://example.com/E0425 and src/main.rs:12:5\r\n";

/// What the window is to show over the focused pane in place of its
/// terminal's cells, row by row: each run as its text, without the blanks
/// it ends with.
pub(super) fn patches(session: &mut Session) -> Vec<String> {
    let overlay = session.overlay();
    let mut texts = Vec::new();
    for row in 0..200 {
        for (_, cells) in overlay.patches.on_row(row) {
            let shown = cells
                .iter()
                .filter(|cell| !cell.attrs.contains(Attrs::WIDE_SPACER));
            let text: String = shown.map(|cell| cell.ch).collect();
            texts.push(text.trim_end().to_owned());
        }
    }
    texts
}

/// The labels of hint mode: with hints up, that is what the patches are.
fn labels(session: &mut Session) -> Vec<String> {
    patches(session)
}

/// The names of the commands that the palette lists, from its first row
/// down, after having checked that the palette is up.
fn listed(session: &mut Session) -> Vec<String> {
    let rows = patches(session);
    assert!(rows[0].starts_with(':'), "no palette: {rows:?}");
    let name = |row: &String| row.split_whitespace().next().unwrap_or("").to_owned();
    rows[1..].iter().map(name).collect()
}

/// What is typed in the palette.
fn query(session: &mut Session) -> String {
    let rows = patches(session);
    rows[0].strip_prefix(':').expect("the palette").to_owned()
}

/// True when neither hint mode nor the palette shows anything.
pub(super) fn nothing_is_up(session: &mut Session) -> bool {
    session.overlay().patches.is_empty()
}

fn opened() -> Vec<String> {
    open::opened()
}

// Hint mode: what puts it up, from each mode.

#[test]
fn the_chord_of_insert_mode_labels_the_pane_and_a_label_copies_its_hint() {
    let (mut session, shells) = session();
    print(&mut session, FOUND);
    assert!(nothing_is_up(&mut session));

    press(&mut session, "ctrl+shift+f");
    assert_eq!(labels(&mut session), ["a", "s"]);
    // The mode is what it was, and what is typed now is keys.
    assert_eq!(session.mode(), Mode::Insert);
    assert_eq!(session.title(), "FerTerm");
    assert!(!session.takes_text());
    assert_eq!(session.overlay().cursor, None);

    // Keys that are no label do nothing, also not in the shell. The key
    // of a label copies what the label is on, and hint mode is over.
    for key in ["e", "c", "h", "o", "space", "x", "enter"] {
        press(&mut session, key);
    }
    assert_eq!(labels(&mut session), ["a", "s"]);
    assert_eq!(clipboard(), "");
    press(&mut session, "s");
    assert_eq!(clipboard(), "src/main.rs:12:5");
    assert!(nothing_is_up(&mut session));
    assert_eq!(*session.overlay(), Overlay::default());
    assert_eq!(session.mode(), Mode::Insert);
    assert!(session.takes_text());
    assert_eq!(opened(), [] as [&str; 0]);

    // The keyboard is the shell's again, and nothing typed meanwhile
    // reached it.
    type_line(&mut session, "echo after-1");
    wait_for_line(&mut session, &shells, "after-1");
    let screen = screen(pane(&session));
    assert!(!screen.contains("echo x"), "{screen}");
    close(session);
}

#[test]
fn the_other_chord_labels_what_can_be_opened_and_a_label_opens_it() {
    let (mut session, _shells) = session();
    print(&mut session, FOUND);
    print(
        &mut session,
        "or www.example.org, file:///C:/x.html and 82881a5\r\n",
    );
    clipboard::set_text("kept").unwrap();

    press(&mut session, "ctrl+shift+o");
    // The two addresses of the web, and neither the path, the file nor
    // the hash.
    assert_eq!(labels(&mut session), ["s", "a"]);
    assert_eq!(session.mode(), Mode::Insert);
    press(&mut session, "d");
    press(&mut session, "f");
    assert_eq!(opened(), [] as [&str; 0]);

    press(&mut session, "a");
    assert_eq!(opened(), ["https://www.example.org"]);
    assert!(nothing_is_up(&mut session));
    assert_eq!(session.mode(), Mode::Insert);
    assert_eq!(clipboard(), "kept");

    press(&mut session, "ctrl+shift+o s");
    assert_eq!(opened(), ["https://example.com/E0425"]);
    // Nothing else was ever handed over.
    assert_eq!(opened(), [] as [&str; 0]);
    close(session);
}

#[test]
fn the_keys_of_normal_mode_label_what_the_view_shows_and_leave_the_mode_as_it_is() {
    let (mut session, _shells) = session();
    print(&mut session, "old https://old.example/x and a/b.rs\r\n");
    for line in 0..100 {
        print(&mut session, &format!("line-{line}\r\n"));
    }
    print(&mut session, "new https://new.example/y");
    press(&mut session, "ctrl+shift+space");
    assert_eq!(session.title(), "FerTerm [NORMAL]");

    // On the live screen there is the one address.
    press(&mut session, "f");
    assert_eq!(labels(&mut session), ["a"]);
    press(&mut session, "a");
    assert_eq!(clipboard(), "https://new.example/y");
    assert_eq!(session.mode(), Mode::Normal);

    // Scrolled back to the top, there are the two things of the first
    // line. The view and the cursor stay where they are throughout.
    press(&mut session, "g g");
    let (top, at) = (top_row(&session), cursor(&mut session));
    assert_eq!(top, "old https://old.example/x and a/b.rs");
    press(&mut session, "f");
    assert_eq!(labels(&mut session), ["a", "s"]);
    assert_eq!(cursor(&mut session), at);
    assert_eq!(session.title(), "FerTerm [NORMAL]");
    press(&mut session, "s");
    assert_eq!(clipboard(), "a/b.rs");
    assert_eq!((top_row(&session), cursor(&mut session)), (top.clone(), at));
    assert_eq!(session.mode(), Mode::Normal);
    assert!(nothing_is_up(&mut session));

    // `F` is to open: the path has no label, and the address is opened.
    session.key_press(Key::Char('F'), Mods::SHIFT);
    assert_eq!(labels(&mut session), ["a"]);
    press(&mut session, "a");
    assert_eq!(opened(), ["https://old.example/x"]);
    assert_eq!((top_row(&session), cursor(&mut session)), (top, at));
    assert_eq!(session.mode(), Mode::Normal);
    // The keys are bindings again.
    press(&mut session, "j");
    assert_eq!(cursor(&mut session), Some((0, 1)));
    close(session);
}

#[test]
fn hint_mode_over_a_selection_leaves_the_selection() {
    let mut session = session_on_three_lines();
    print(&mut session, "\r\nat src/lib.rs:7");
    press(&mut session, "V k");
    assert_eq!(session.mode(), Mode::Visual);
    let selected = session.overlay().highlights.clone();
    assert_eq!(selected.len(), 2);

    // Nothing binds it there, but the palette runs it from anywhere.
    press(&mut session, "f");
    assert!(nothing_is_up(&mut session));
    session.execute(HINT_COPY);
    assert_eq!(labels(&mut session), ["a"]);
    assert_eq!(session.mode(), Mode::Visual);
    // The selection is shown still, with the hint's own highlights after.
    assert_eq!(session.overlay().highlights[..2], selected);
    press(&mut session, "a");
    assert_eq!(clipboard(), "src/lib.rs:7");
    assert_eq!(session.mode(), Mode::Visual);
    assert_eq!(session.overlay().highlights, selected);
    assert_eq!(session.title(), "FerTerm [VISUAL LINE]");
    // And `y` copies it as it would have before.
    press(&mut session, "y");
    assert_eq!(clipboard(), "three\nfour\n");
    close(session);
}

// Hint mode: the keys while it is up.

#[test]
fn while_labels_are_up_no_key_is_a_binding() {
    let (mut session, _shells) = session();
    print(&mut session, FOUND);
    press(&mut session, "ctrl+shift+space f");
    assert_eq!(labels(&mut session), ["a", "s"]);
    let before = session.overlay().clone();

    // What normal mode binds: to insert mode, the cursor, the font size,
    // a split, a tab opened and the tab closed, a search, quitting, the
    // palette, and hint mode itself.
    press(
        &mut session,
        "i v j k g g ctrl+= ctrl+shift+l ctrl+t ctrl+w / n Z Z : ctrl+shift+p f",
    );
    session.key_press(Key::Char('F'), Mods::SHIFT);
    assert_eq!(*session.overlay(), before);
    assert_eq!(session.mode(), Mode::Normal);
    assert_eq!(session.font_px(), FONT_PX);
    assert_eq!(drawn(&mut session)[0], "0".repeat(80));
    assert_eq!(session.panes.next_id(), PaneId(1));
    assert!(!session.is_over());
    assert_eq!((clipboard(), opened()), (String::new(), Vec::new()));
    close(session);
}

#[test]
fn escape_leaves_hint_mode_and_nothing_else() {
    let mut session = session_on_three_lines();
    print(&mut session, "\r\nat src/lib.rs:7");
    press(&mut session, "v h");
    session.execute(HINT_COPY);
    assert_eq!(labels(&mut session), ["a"]);
    // In visual mode Escape is bound to leaving it. Here it leaves hint
    // mode, and the selection stays.
    press(&mut session, "esc");
    assert!(nothing_is_up(&mut session));
    assert_eq!(session.mode(), Mode::Visual);
    assert_eq!(clipboard(), "");
    press(&mut session, "esc");
    assert_eq!(session.mode(), Mode::Normal);
    close(session);
}

#[test]
fn backspace_takes_a_key_back_and_then_leaves_hint_mode() {
    let (mut session, _shells) = session_with_keys("asd");
    print(&mut session, "x/f0\r\nx/f1\r\nx/f2\r\nx/f3\r\nx/f4");
    press(&mut session, "ctrl+shift+f");
    assert_eq!(labels(&mut session), ["dd", "ds", "da", "s", "a"]);
    press(&mut session, "d");
    assert_eq!(labels(&mut session), ["dd", "ds", "da"]);
    press(&mut session, "backspace");
    assert_eq!(labels(&mut session).len(), 5);
    press(&mut session, "d backspace backspace");
    assert!(nothing_is_up(&mut session));
    assert_eq!(clipboard(), "");
    // The next one is the shell's.
    assert!(session.takes_text());
    close(session);
}

/// A session whose labels are made of `keys`.
fn session_with_keys(keys: &str) -> (Session, Shells) {
    let (spawn, shells) = spawner();
    let session = Session::new(GRID, spawn, Keymap::default(), FONT_PX, keys, nowhere());
    (session.unwrap(), shells)
}

#[test]
fn the_labels_are_made_of_the_keys_a_session_is_given() {
    let (mut session, _shells) = session_with_keys("jk");
    print(&mut session, FOUND);
    press(&mut session, "ctrl+shift+f");
    assert_eq!(labels(&mut session), ["j", "k"]);
    press(&mut session, "a s k");
    assert_eq!(clipboard(), "src/main.rs:12:5");
    close(session);
}

#[test]
fn text_that_is_not_a_key_press_goes_nowhere_while_labels_are_up() {
    let (mut session, shells) = session();
    print(&mut session, FOUND);
    press(&mut session, "ctrl+shift+f");
    let before = session.overlay().clone();
    // What an input method commits, and an accent with a letter.
    session.type_text("s");
    session.type_text("echo unseen-3\r");
    session.type_text("\u{b4}a");
    assert_eq!(*session.overlay(), before);
    assert_eq!(clipboard(), "");
    assert!(!session.takes_text());

    press(&mut session, "esc");
    type_line(&mut session, "echo seen-4");
    wait_for_line(&mut session, &shells, "seen-4");
    let screen = screen(pane(&session));
    assert!(!screen.contains("unseen"), "{screen}");
    close(session);
}

#[test]
fn where_there_is_nothing_to_label_the_user_is_told_and_no_key_is_taken() {
    let (mut session, shells) = session();
    print(&mut session, "plain words\r\n");
    press(&mut session, "ctrl+shift+f");
    assert!(nothing_is_up(&mut session));
    assert_eq!(
        notice(&mut session),
        ["Nothing to copy here: no address, path or hash is in view"]
    );
    assert!(session.takes_text());

    // A path is something to copy and nothing to open.
    print(&mut session, "src/main.rs\r\n");
    press(&mut session, "ctrl+shift+o");
    assert!(nothing_is_up(&mut session));
    assert_eq!(
        notice(&mut session),
        ["Nothing to open here: no web address is in view"]
    );
    assert_eq!(opened(), [] as [&str; 0]);

    // The next key takes the notice down and is the shell's, as ever.
    type_line(&mut session, "echo typed-5");
    assert!(notice(&mut session).is_empty());
    wait_for_line(&mut session, &shells, "typed-5");
    close(session);
}

#[test]
fn an_address_that_is_not_opened_is_told_and_hint_mode_is_over() {
    let (mut session, _shells) = session();
    print(&mut session, FOUND);
    press(&mut session, "ctrl+shift+o");
    open::fail_next();
    press(&mut session, "a");
    assert!(nothing_is_up(&mut session));
    assert_eq!(
        notice(&mut session),
        ["Cannot open https://example.com/E0425: the system has nothing to open it with"]
    );
    assert_eq!(opened(), [] as [&str; 0]);
    assert_eq!(session.mode(), Mode::Insert);
    close(session);
}

// Hint mode: when what it is over changes.

#[test]
fn output_while_labels_are_up_has_them_found_again() {
    let (mut session, _shells) = session();
    print(&mut session, FOUND);
    press(&mut session, "ctrl+shift+f");
    assert_eq!(labels(&mut session), ["a", "s"]);

    // Something more below: it is the nearest to the bottom now.
    print(&mut session, "  --> src/lib.rs:7\r\n");
    assert_eq!(labels(&mut session), ["s", "d", "a"]);
    press(&mut session, "a");
    assert_eq!(clipboard(), "src/lib.rs:7");

    // A screen that is cleared has nothing left to label: hint mode is
    // over, and the keys are what they were.
    press(&mut session, "ctrl+shift+f");
    assert_eq!(labels(&mut session).len(), 3);
    print(&mut session, "\x1b[2J");
    assert!(nothing_is_up(&mut session));
    assert!(session.takes_text());
    close(session);
}

#[test]
fn what_a_shell_prints_while_labels_are_up_is_labelled_as_it_arrives() {
    let (mut session, shells) = session();
    // The shell is past starting, with its prompt on the screen: that
    // has the path of where it is, which is something to label.
    type_line(&mut session, "echo started-6");
    wait_for_line(&mut session, &shells, "started-6");
    type_line(&mut session, "echo see docs/NEW-6.md");
    press(&mut session, "ctrl+shift+f");
    let before = labels(&mut session).len();
    assert!(before > 0);
    // The echo arrives, and the path in it has a label.
    pump_until(&mut session, &shells, "more labels", |session| {
        labels(session).len() > before
    });
    assert_eq!(session.mode(), Mode::Insert);
    assert!(!session.takes_text());
    close(session);
}

#[test]
fn keys_typed_towards_a_label_survive_output_that_changes_no_label() {
    let (mut session, _shells) = session_with_keys("asd");
    print(&mut session, "x/f0\r\nx/f1\r\nx/f2\r\nx/f3\r\nx/f4\r\n");
    press(&mut session, "ctrl+shift+f d");
    assert_eq!(labels(&mut session), ["dd", "ds", "da"]);
    print(&mut session, "plain words\r\n");
    assert_eq!(labels(&mut session), ["dd", "ds", "da"]);
    press(&mut session, "s");
    assert_eq!(clipboard(), "x/f1");

    // Output that gives the things other labels starts the user over.
    press(&mut session, "ctrl+shift+f d");
    assert_eq!(labels(&mut session), ["dd", "ds", "da"]);
    print(&mut session, "x/f5\r\n");
    assert_eq!(labels(&mut session), ["ds", "da", "sd", "ss", "sa", "a"]);
    press(&mut session, "s d");
    assert_eq!(clipboard(), "x/f2");
    close(session);
}

#[test]
fn a_window_of_another_size_has_the_labels_found_again() {
    let (mut session, _shells) = session();
    print(&mut session, FOUND);
    press(&mut session, "ctrl+shift+f");
    assert_eq!(labels(&mut session), ["a", "s"]);
    // Thirty columns: a terminal cuts its lines to the width it is
    // given, and the path was beyond that. The address is what is left.
    resize(&mut session, Size::new(30, 10));
    assert_eq!(labels(&mut session), ["a"]);
    press(&mut session, "s");
    assert_eq!(clipboard(), "");
    press(&mut session, "a");
    assert_eq!(clipboard(), "https://example.com/E0425");

    // No columns to speak of: nothing is left, and hint mode is over.
    press(&mut session, "ctrl+shift+f");
    assert_eq!(labels(&mut session), ["a"]);
    resize(&mut session, Size::new(3, 10));
    assert!(nothing_is_up(&mut session));
    assert!(session.takes_text());
    close(session);
}

#[test]
fn labels_are_over_the_pane_with_the_focus_and_do_not_follow_it() {
    let (mut session, _shells) = three_panes();
    print(&mut session, "\r\na/b");
    press(&mut session, "ctrl+shift+f");
    // The panes on show, each with how many labels are over it.
    let labelled = |session: &mut Session| -> Vec<(u32, usize)> {
        let panes = session.scene(true).0;
        let count = |overlay: &Overlay| -> usize {
            let rows = (0..10).map(|row| overlay.patches.on_row(row).count());
            rows.sum()
        };
        panes
            .map(|(view, _)| (view.id.0, count(view.overlay)))
            .collect()
    };
    assert_eq!(labelled(&mut session), [(0, 0), (1, 0), (2, 1)]);

    // A pane that closes elsewhere leaves them, found again in the cells
    // the pane has now.
    session.change(|tabs, _| tabs.close(PaneId(1)));
    assert_eq!(labelled(&mut session), [(0, 0), (2, 1)]);
    assert_eq!(labels(&mut session), ["a"]);

    // What moves the focus without a key takes them down: a click on a
    // tab, a shell that exits.
    session.execute(Command::NewTab);
    print(&mut session, "c/d");
    press(&mut session, "ctrl+shift+f");
    assert_eq!(labels(&mut session), ["a"]);
    session.select_tab(0);
    assert!(nothing_is_up(&mut session));
    assert_eq!(labelled(&mut session), [(0, 0), (2, 0)]);
    press(&mut session, "ctrl+shift+f");
    assert_eq!(labels(&mut session), ["a"]);
    session.change(|tabs, _| tabs.close(PaneId(2)));
    assert!(nothing_is_up(&mut session));
    assert_eq!(focused(&mut session), Some(0));
    assert_eq!(clipboard(), "");
    close(session);
}

#[test]
fn a_click_in_another_pane_takes_down_what_is_up_and_one_in_its_own_pane_does_not() {
    let (mut session, _shells) = three_panes();
    print(&mut session, "\r\na/b");
    clipboard::set_text("kept").unwrap();

    // The labels of hint mode.
    press(&mut session, "ctrl+shift+f");
    assert_eq!(labels(&mut session), ["a"]);
    session.focus_pane(PaneId(2));
    assert_eq!(labels(&mut session), ["a"]);
    session.focus_pane(PaneId(0));
    assert!(nothing_is_up(&mut session));
    assert_eq!(focused(&mut session), Some(0));
    assert_eq!(session.mode(), Mode::Insert);
    assert!(session.takes_text());

    // The palette, with what was typed in it, which is not run.
    press(&mut session, "ctrl+shift+p q u");
    assert_eq!(query(&mut session), "qu");
    session.focus_pane(PaneId(0));
    assert_eq!(query(&mut session), "qu");
    session.focus_pane(PaneId(1));
    assert!(nothing_is_up(&mut session));
    assert_eq!(focused(&mut session), Some(1));
    assert!(!session.is_over());

    // Over normal mode, which stays the mode where the click was.
    press(&mut session, "ctrl+shift+space :");
    assert_eq!(query(&mut session), "");
    session.focus_pane(PaneId(2));
    assert!(nothing_is_up(&mut session));
    assert_eq!(session.mode(), Mode::Normal);
    assert_eq!(session.overlay().cursor, Some((3, 1)));
    // Nothing was picked on the way.
    assert_eq!((clipboard(), opened()), ("kept".to_owned(), Vec::new()));
    close(session);
}

// The palette: what opens it, and what is run from it.

#[test]
fn the_chord_opens_the_palette_in_every_mode_and_enter_runs_the_command_there() {
    let (mut session, _shells) = session_in(SMALL);
    press(&mut session, "ctrl+shift+p");
    // Seven rows: what is typed, and six commands.
    assert_eq!(query(&mut session), "");
    assert_eq!(listed(&mut session).len(), 6);
    assert_eq!(listed(&mut session)[0], "enter_insert");
    assert_eq!(session.mode(), Mode::Insert);
    assert!(session.takes_text());
    assert_eq!(session.overlay().cursor, Some((1, 0)));

    // From insert mode: a split, which puts the keyboard in the new pane.
    press(&mut session, "s p l i t _ r");
    assert_eq!(query(&mut session), "split_r");
    assert_eq!(listed(&mut session), ["split_right"]);
    assert_eq!(drawn(&mut session), ["000000000000000000000"; 7]);
    press(&mut session, "enter");
    assert!(nothing_is_up(&mut session));
    assert_eq!(drawn(&mut session), ["0000000000|1111111111"; 7]);
    assert_eq!(focused(&mut session), Some(1));
    assert_eq!(session.mode(), Mode::Insert);

    // From normal mode, on the same chord: to visual mode by lines.
    press(&mut session, "ctrl+shift+space ctrl+shift+p");
    assert_eq!(session.mode(), Mode::Normal);
    press(&mut session, "v i s u a l _ l enter");
    assert!(nothing_is_up(&mut session));
    assert_eq!(session.title(), "FerTerm [VISUAL LINE]");

    // From visual mode: the keys of normal mode's own command line.
    press(&mut session, ":");
    assert_eq!(query(&mut session), "");
    press(&mut session, "c a n c e l enter");
    assert_eq!(session.mode(), Mode::Normal);
    assert!(nothing_is_up(&mut session));
    close(session);
}

#[test]
fn a_command_run_from_the_palette_does_what_its_keys_do_in_that_mode() {
    // `yank` in visual mode copies the selection and returns to normal
    // mode.
    let mut session = session_on_three_lines();
    press(&mut session, "v h h :");
    assert_eq!(session.mode(), Mode::Visual);
    press(&mut session, "y a n k");
    assert_eq!(listed(&mut session)[0], "yank");
    assert_eq!(clipboard(), "");
    press(&mut session, "enter");
    assert_eq!(clipboard(), "ur");
    assert_eq!(session.mode(), Mode::Normal);
    assert_eq!(cursor(&mut session), Some((2, 2)));

    // In insert mode it does nothing, as its keys would if it had any.
    press(&mut session, "i ctrl+shift+p y a n k enter");
    assert_eq!(clipboard(), "ur");
    assert_eq!(session.mode(), Mode::Insert);
    assert!(nothing_is_up(&mut session));

    // A move of the cursor in normal mode, from where the cursor is.
    press(&mut session, "ctrl+shift+space :");
    let before = cursor(&mut session);
    press(&mut session, "m o v e _ u p enter");
    assert_eq!(before, Some((1, 0)), "the cursor of what is typed");
    assert_eq!(cursor(&mut session), Some((4, 1)));
    close(session);
}

#[test]
fn the_keys_a_row_shows_are_those_of_the_mode_the_palette_was_opened_from() {
    let (mut session, _shells) = session();
    let row_of = |session: &mut Session, name: &str| -> String {
        let rows = patches(session);
        let row = rows.iter().find(|row| row.trim_start().starts_with(name));
        row.unwrap_or_else(|| panic!("{name} is not listed: {rows:?}"))
            .clone()
    };
    press(&mut session, "ctrl+shift+p");
    assert!(row_of(&mut session, "enter_normal").contains(" ctrl+shift+space "));
    assert!(!row_of(&mut session, "enter_insert").contains(" i, a "));
    press(&mut session, "esc ctrl+shift+space :");
    assert!(row_of(&mut session, "enter_insert").contains(" i, a "));
    assert!(!row_of(&mut session, "enter_normal").contains("ctrl+shift+space"));
    press(&mut session, "esc v :");
    assert!(row_of(&mut session, "enter_normal").contains(" v, esc "));
    close(session);
}

// The palette: the keys while it is up.

#[test]
fn while_the_palette_is_up_every_key_is_its_own() {
    let (mut session, shells) = session();
    press(&mut session, "ctrl+shift+space :");
    // Keys that normal mode binds are typed, the one that opened the
    // palette among them, and chords do nothing.
    press(
        &mut session,
        "i v : Z Z ctrl+= ctrl+w ctrl+shift+p ctrl+shift+f",
    );
    assert_eq!(query(&mut session), "iv:ZZ");
    assert_eq!(session.mode(), Mode::Normal);
    assert_eq!(session.font_px(), FONT_PX);
    assert!(!session.is_over());
    // And so is text from an input method.
    session.type_text("n\u{e9}");
    assert_eq!(query(&mut session), "iv:ZZn\u{e9}");
    assert_eq!(listed(&mut session), ["no"]);

    // Escape closes it, and the mode it was opened from is the mode.
    press(&mut session, "esc");
    assert!(nothing_is_up(&mut session));
    assert_eq!(session.mode(), Mode::Normal);
    assert!(!session.takes_text());
    press(&mut session, "i");

    // Nothing of what was typed in it reached the shell.
    press(&mut session, "ctrl+shift+p");
    press(&mut session, "e c h o space u n s e e n - 7 esc");
    type_line(&mut session, "echo seen-8");
    wait_for_line(&mut session, &shells, "seen-8");
    let screen = screen(pane(&session));
    assert!(!screen.contains("unseen"), "{screen}");
    close(session);
}

#[test]
fn the_selection_of_the_palette_is_moved_and_run_from_the_keyboard() {
    let (mut session, _shells) = session();
    press(&mut session, "ctrl+shift+p");
    let chosen = |session: &mut Session| -> Vec<u16> {
        let runs = session.overlay().highlights.iter();
        let chosen = runs.filter(|run| run.kind == HighlightKind::Chosen);
        chosen.map(|run| run.row).collect()
    };
    assert_eq!(chosen(&mut session), [1]);
    press(&mut session, "down ctrl+n ctrl+j");
    assert_eq!(chosen(&mut session), [4]);
    press(&mut session, "up ctrl+p");
    assert_eq!(chosen(&mut session), [2]);
    press(&mut session, "ctrl+k pagedown");
    assert_eq!(chosen(&mut session), [10]);
    press(&mut session, "pageup home end");
    assert_eq!(
        listed(&mut session).last().map(String::as_str),
        Some("quit")
    );
    assert!(!session.is_over());
    press(&mut session, "enter");
    assert!(session.is_over());
    close(session);
}

#[test]
fn backspace_in_a_palette_with_nothing_typed_closes_it() {
    let (mut session, _shells) = session();
    press(&mut session, "ctrl+shift+p q u backspace");
    assert_eq!(query(&mut session), "q");
    press(&mut session, "backspace");
    assert_eq!(query(&mut session), "");
    press(&mut session, "backspace");
    assert!(nothing_is_up(&mut session));
    assert_eq!(session.mode(), Mode::Insert);
    close(session);
}

#[test]
fn enter_with_nothing_listed_runs_nothing_and_leaves_the_palette_up() {
    let (mut session, _shells) = session();
    press(&mut session, "ctrl+shift+p z z z z enter");
    assert_eq!(query(&mut session), "zzzz");
    assert_eq!(session.tab_titles().len(), 1);
    assert!(!session.is_over());
    close(session);
}

// One thing at a time.

#[test]
fn the_palette_run_from_the_palette_is_a_new_palette() {
    let (mut session, _shells) = session();
    // (The letters are in the same order in what two of the commands
    // that move a line do, which the name comes before.)
    press(&mut session, "ctrl+shift+p p a l e t t e");
    assert_eq!(listed(&mut session)[0], "command_palette");
    press(&mut session, "enter");
    assert_eq!(query(&mut session), "");
    assert_eq!(listed(&mut session).len(), 10);
    assert_eq!(session.mode(), Mode::Insert);
    press(&mut session, "esc");
    assert!(nothing_is_up(&mut session));
    close(session);
}

#[test]
fn hint_mode_run_from_the_palette_labels_the_pane_and_not_the_list() {
    let (mut session, _shells) = session();
    print(&mut session, FOUND);
    press(&mut session, "ctrl+shift+p h i n t _ c o p y");
    // The names in the list are nothing to label, and neither is what
    // is typed.
    assert_eq!(listed(&mut session), ["hint_copy"]);
    press(&mut session, "enter");
    assert_eq!(labels(&mut session), ["a", "s"]);
    press(&mut session, "a");
    assert_eq!(clipboard(), "https://example.com/E0425");
    assert!(nothing_is_up(&mut session));

    // With nothing to label, what the user is told is all that is up.
    press(&mut session, "ctrl+shift+space g g");
    print(&mut session, "\x1b[2J");
    press(&mut session, ": h i n t _ o p e n enter");
    assert!(nothing_is_up(&mut session));
    assert_eq!(
        notice(&mut session),
        ["Nothing to open here: no web address is in view"]
    );
    close(session);
}

#[test]
fn a_command_from_elsewhere_takes_down_what_is_up() {
    let (mut session, _shells) = session();
    print(&mut session, FOUND);
    // What a click on the strip's button for a new tab asks for.
    press(&mut session, "ctrl+shift+p q u");
    session.execute(Command::NewTab);
    assert!(nothing_is_up(&mut session));
    assert_eq!(session.active_tab(), 1);
    session.select_tab(0);
    press(&mut session, "ctrl+shift+f");
    assert_eq!(labels(&mut session), ["a", "s"]);
    session.execute(Command::IncreaseFontSize);
    assert!(nothing_is_up(&mut session));
    assert_eq!(session.font_px(), FONT_PX + 1.0);

    // The palette over hint mode, and the other way round, by commands:
    // the one takes the place of the other.
    session.execute(HINT_COPY);
    session.execute(Command::Palette);
    assert_eq!(listed(&mut session).len(), 10);
    session.execute(HINT_OPEN);
    assert_eq!(labels(&mut session), ["a"]);
    session.execute(HINT_COPY);
    assert_eq!(labels(&mut session), ["a", "s"]);
    assert_eq!((clipboard(), opened()), (String::new(), Vec::new()));
    close(session);
}

#[test]
fn the_palette_is_over_the_pane_with_the_focus_and_closes_when_that_is_left() {
    let (mut session, _shells) = three_panes();
    press(&mut session, "ctrl+shift+p");
    // Three rows of ten cells: what is typed and two commands, with as
    // much of their names as there is room for.
    assert_eq!(
        listed(&mut session),
        ["enter_in\u{2026}", "enter_no\u{2026}"]
    );
    let over = |session: &mut Session| -> Vec<(u32, bool)> {
        let panes = session.scene(true).0;
        panes
            .map(|(view, _)| (view.id.0, !view.overlay.patches.is_empty()))
            .collect()
    };
    assert_eq!(over(&mut session), [(0, false), (1, false), (2, true)]);

    // The pane above closes: the palette has its rows as well.
    session.change(|tabs, _| tabs.close(PaneId(1)));
    assert_eq!(over(&mut session), [(0, false), (2, true)]);
    assert_eq!(listed(&mut session).len(), 6);
    // A tab is clicked: it is gone, and not there on the way back.
    session.execute(Command::NewTab);
    session.select_tab(0);
    assert_eq!(over(&mut session), [(0, false), (2, false)]);
    close(session);
}

#[test]
fn the_list_has_the_rows_of_the_window_it_is_in() {
    let (mut session, _shells) = session();
    press(&mut session, "ctrl+shift+p");
    assert_eq!(listed(&mut session).len(), 10);
    resize(&mut session, Size::new(40, 4));
    assert_eq!(listed(&mut session).len(), 3);
    resize(&mut session, Size::new(40, 1));
    assert_eq!(patches(&mut session), [":"]);
    press(&mut session, "q u i t");
    assert_eq!(patches(&mut session), [":quit"]);
    resize(&mut session, GRID);
    assert_eq!(listed(&mut session), ["quit"]);
    close(session);
}

#[test]
fn a_notice_is_shown_with_what_is_up_and_the_next_key_is_still_its_own() {
    let (mut session, _shells) = session();
    print(&mut session, FOUND);
    press(&mut session, "ctrl+shift+p");
    session.notify(lines(["something to say"]));
    assert_eq!(notice(&mut session), ["something to say"]);
    assert_eq!(listed(&mut session).len(), 10);
    press(&mut session, "q");
    assert!(notice(&mut session).is_empty());
    assert_eq!(query(&mut session), "q");

    press(&mut session, "esc ctrl+shift+f");
    session.notify(lines(["something else"]));
    assert_eq!(labels(&mut session), ["a", "s"]);
    press(&mut session, "s");
    assert!(notice(&mut session).is_empty());
    assert_eq!(clipboard(), "src/main.rs:12:5");
    close(session);
}

#[test]
fn the_overlay_is_worked_out_again_only_when_a_key_or_the_terminal_changed_it() {
    let (mut session, _shells) = session();
    print(&mut session, FOUND);
    press(&mut session, "ctrl+shift+f");
    let before = session.overlay().clone();
    // The terminal changes behind the session's back: nothing has told
    // it, so it hands out what it has.
    pane_mut(&mut session).terminal_mut().advance(b"\x1b[2J");
    assert_eq!(*session.overlay(), before);
    // A key that changes nothing still has it looked at again: the
    // labels are those the hints had, which the session was never told
    // are stale.
    press(&mut session, "x");
    assert_eq!(*session.overlay(), before);
    session.terminal_changed();
    assert!(nothing_is_up(&mut session));
    close(session);
}
