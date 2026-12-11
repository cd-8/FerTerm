//! Tests of the commands that make use of the text of a pane: selecting all
//! of it, saving it to a file, copying the directory the pane is in and
//! forgetting the scrollback, and of the keys that scroll the view from
//! insert mode.

use std::fs;
use std::path::{Path, PathBuf};

use super::super::super::pane::tests::lines_held;
use super::super::super::recordings::tests::TempDir;
use super::modal::nothing_is_up;
use super::*;

/// What the line that asks for a file starts with.
const SIGN: &str = "save output to: ";

/// The text of `scrolled_session`, line by line: `line-0` to `line-99`, each
/// followed by a line break, and the blank row below them left out.
fn all_the_lines() -> String {
    (0..100).map(|line| format!("line-{line}\n")).collect()
}

/// What a file that has `text` written to it holds: with the line breaks of
/// the platform.
fn on_disk(text: &str) -> String {
    if cfg!(windows) {
        text.replace('\n', "\r\n")
    } else {
        text.to_owned()
    }
}

/// The line that asks for something, if one is up.
fn prompt(session: &mut Session) -> Option<String> {
    session.overlay().prompt.clone()
}

/// Answers the line that asks for a file with `path`, in place of what it
/// starts with.
fn answer_with(session: &mut Session, path: &Path) {
    press(session, "ctrl+u");
    session.type_text(&path.to_string_lossy());
    press(session, "enter");
}

/// The file of `dir` called `name`, which is not there yet.
fn file_in(dir: &TempDir, name: &str) -> PathBuf {
    fs::create_dir_all(&dir.0).unwrap();
    dir.0.join(name)
}

/// The folder of `dir`, made.
fn folder_of(dir: &TempDir) -> PathBuf {
    fs::create_dir_all(&dir.0).unwrap();
    dir.0.clone()
}

// Forgetting the scrollback.

#[test]
fn the_scrollback_is_forgotten_and_the_screen_stays() {
    let mut session = scrolled_session();
    assert_eq!(lines_held(pane(&session)), 101);
    // The view is taken back to the live screen as well.
    session.execute(Command::ScrollUp(ScrollAmount::Page));
    assert_eq!(top_row(&session), "line-54");

    session.execute(Command::ClearScrollback);
    assert_eq!(lines_held(pane(&session)), 24);
    assert_eq!(top_row(&session), "line-77");
    assert_eq!(rows(pane(&session))[22], "line-99");
    assert_eq!(session.mode(), Mode::Insert);
    close(session);
}

#[test]
fn the_cursor_of_normal_mode_goes_to_the_oldest_line_left_when_its_line_is_forgotten() {
    let mut session = scrolled_session();
    press(&mut session, "ctrl+shift+space g g");
    assert_eq!(top_row(&session), "line-0");
    press(&mut session, "V j j");
    assert_eq!(session.mode(), Mode::Visual);

    session.execute(Command::ClearScrollback);
    assert_eq!(top_row(&session), "line-77");
    // What was selected went with the lines that left.
    assert_eq!(session.mode(), Mode::Normal);
    assert_eq!(cursor(&mut session), Some((0, 0)));
    close(session);
}

#[test]
fn clearing_a_pane_that_has_no_scrollback_changes_nothing() {
    let (mut session, _shells) = session();
    print(&mut session, "one\r\ntwo");
    session.execute(Command::ClearScrollback);
    assert_eq!(&rows(pane(&session))[..2], ["one", "two"]);
    close(session);
}

// Selecting all.

#[test]
fn select_all_from_insert_mode_selects_every_line_and_copy_takes_them() {
    let mut session = scrolled_session();
    press(&mut session, "ctrl+shift+a");
    assert_eq!(session.mode(), Mode::Visual);
    assert_eq!(session.title(), "FerTerm [VISUAL LINE]");
    // The view is where the end of the selection is, and every line of it
    // that shows is highlighted: `line-77` to `line-99`, on the first 23
    // rows.
    assert_eq!(top_row(&session), "line-77");
    assert_eq!(session.overlay().highlights.len(), 23);

    assert_eq!(clipboard(), "");
    press(&mut session, "ctrl+shift+c");
    assert_eq!(clipboard(), all_the_lines());
    // Copying leaves the selection as it is.
    assert_eq!(session.mode(), Mode::Visual);

    clipboard::set_text("").unwrap();
    press(&mut session, "y");
    assert_eq!(clipboard(), all_the_lines());
    assert_eq!(session.mode(), Mode::Normal);
    close(session);
}

#[test]
fn select_all_works_from_normal_and_visual_mode_and_replaces_the_selection_there_was() {
    let mut session = scrolled_session();
    press(&mut session, "ctrl+shift+space v h");
    assert_eq!(session.title(), "FerTerm [VISUAL]");
    session.execute(Command::SelectAll);
    assert_eq!(session.title(), "FerTerm [VISUAL LINE]");
    session.execute(Command::Yank);
    assert_eq!(clipboard(), all_the_lines());

    // From normal mode, with the cursor on the first line.
    press(&mut session, "g g ctrl+shift+a y");
    assert_eq!(clipboard(), all_the_lines());
    assert_eq!(session.mode(), Mode::Normal);
    close(session);
}

#[test]
fn select_all_takes_what_is_on_the_screen_without_the_blank_rows_below_it() {
    let (mut session, _shells) = session();
    print(&mut session, "one two\r\n\r\nthree");
    session.execute(Command::SelectAll);
    session.execute(Command::Copy);
    assert_eq!(clipboard(), "one two\n\nthree\n");
    close(session);
}

#[test]
fn the_view_of_a_pane_that_was_scrolled_back_follows_the_end_of_the_selection() {
    let mut session = scrolled_session();
    session.execute(Command::ScrollUp(ScrollAmount::All));
    assert_eq!(top_row(&session), "line-0");
    session.execute(Command::SelectAll);
    // By the least that shows the last line with text, on the bottom row.
    assert_eq!(top_row(&session), "line-76");
    session.execute(Command::Copy);
    assert_eq!(clipboard(), all_the_lines());
    close(session);
}

// Saving the text.

#[test]
fn the_line_that_saves_the_output_starts_with_a_file_in_documents_named_after_the_pane() {
    let (mut session, _shells) = session();
    print(&mut session, "\x1b]0;build: log\x07some text");
    assert_eq!(prompt(&mut session), None);
    session.execute(Command::SaveOutput);
    let asked = prompt(&mut session).expect("no line asks for a file");
    let path = asked.strip_prefix(SIGN).expect(&asked);
    assert!(path.ends_with("Z.txt"), "{path}");
    let (folder, name) = path.rsplit_once(std::path::MAIN_SEPARATOR).unwrap();
    assert!(name.starts_with("ferterm-build-log-"), "{name}");
    // `ferterm-build-log-` and 2026-12-11T14-03-22Z.txt.
    assert_eq!(name.len(), "ferterm-build-log-".len() + 20 + ".txt".len());
    if let Some(documents) = config::documents_dir() {
        assert_eq!(Path::new(folder), documents);
    }
    assert!(session.takes_text());

    // Escape leaves, and nothing is written or said.
    press(&mut session, "esc");
    assert_eq!(prompt(&mut session), None);
    assert!(notice(&mut session).is_empty());
    close(session);
}

#[test]
fn a_pane_without_a_title_is_called_output_in_the_suggested_file() {
    let (mut session, _shells) = session();
    print(&mut session, "some text");
    session.execute(Command::SaveOutput);
    let asked = prompt(&mut session).unwrap();
    assert!(asked.contains("ferterm-output-"), "{asked}");
    close(session);
}

#[test]
fn enter_writes_all_the_text_of_the_pane_to_the_file_typed() {
    let dir = TempDir::missing("save");
    let file = file_in(&dir, "out.txt");
    let mut session = scrolled_session();
    session.execute(Command::SaveOutput);
    answer_with(&mut session, &file);

    // Scrollback and screen, with a line break at the end and none of the
    // blank rows below the last line.
    assert_eq!(
        fs::read_to_string(&file).unwrap(),
        on_disk(&all_the_lines())
    );
    assert_eq!(prompt(&mut session), None);
    assert_eq!(
        notice(&mut session),
        [
            "saved the text to out.txt".to_owned(),
            format!("in {}", dir.0.display())
        ]
    );
    assert_eq!(session.mode(), Mode::Insert);
    close(session);
}

#[test]
fn the_text_is_saved_from_normal_mode_with_the_view_where_it_was() {
    let dir = TempDir::missing("save-normal");
    let file = file_in(&dir, "out.txt");
    let mut session = scrolled_session();
    press(&mut session, "ctrl+shift+space g g");
    session.execute(Command::SaveOutput);
    answer_with(&mut session, &file);
    assert_eq!(
        fs::read_to_string(&file).unwrap(),
        on_disk(&all_the_lines())
    );
    // The mode and the cursor are as they were.
    assert_eq!(session.mode(), Mode::Normal);
    assert_eq!(top_row(&session), "line-0");
    close(session);
}

#[test]
fn a_file_that_is_there_is_not_written_over_and_another_name_is_asked_for() {
    let dir = TempDir::missing("save-there");
    let there = dir.write("out.txt", "what was there");
    let mut session = scrolled_session();
    session.execute(Command::SaveOutput);
    answer_with(&mut session, &there);

    assert_eq!(fs::read_to_string(&there).unwrap(), "what was there");
    // The line is open again with the path as it was typed, and a notice
    // says why.
    let asked = prompt(&mut session).expect("the line is not asked again");
    assert_eq!(asked, format!("{SIGN}{}", there.display()));
    assert_eq!(
        notice(&mut session),
        ["out.txt is there already: give another name"]
    );

    // Another name is written, and the first file is as it was.
    let other = dir.0.join("other.txt");
    answer_with(&mut session, &other);
    assert_eq!(
        fs::read_to_string(&other).unwrap(),
        on_disk(&all_the_lines())
    );
    assert_eq!(fs::read_to_string(&there).unwrap(), "what was there");
    assert_eq!(prompt(&mut session), None);
    close(session);
}

#[test]
fn a_file_that_cannot_be_made_says_why_and_is_asked_for_again() {
    let dir = TempDir::missing("save-nowhere");
    let nowhere = dir.0.join("no-such-folder").join("out.txt");
    let (mut session, _shells) = session();
    print(&mut session, "text");
    session.execute(Command::SaveOutput);
    answer_with(&mut session, &nowhere);

    assert!(!dir.0.exists(), "a folder was made");
    let asked = prompt(&mut session).expect("the line is not asked again");
    assert_eq!(asked, format!("{SIGN}{}", nowhere.display()));
    let said = notice(&mut session);
    assert_eq!(said.len(), 1);
    assert!(
        said[0].starts_with(&format!("cannot save to {}: ", nowhere.display())),
        "{said:?}"
    );

    // Leaving ends it.
    press(&mut session, "esc");
    assert_eq!(prompt(&mut session), None);
    close(session);
}

#[test]
fn no_file_is_made_for_a_pane_with_nothing_in_it_or_without_a_name() {
    let dir = TempDir::missing("save-nothing");
    let file = file_in(&dir, "out.txt");
    let (mut session, _shells) = session();
    session.execute(Command::SaveOutput);
    answer_with(&mut session, &file);
    assert!(!file.exists());
    assert_eq!(notice(&mut session), ["there is nothing to save"]);
    assert_eq!(prompt(&mut session), None);

    print(&mut session, "text");
    session.execute(Command::SaveOutput);
    press(&mut session, "ctrl+u enter");
    assert_eq!(notice(&mut session), ["no file was named"]);
    assert_eq!(prompt(&mut session).as_deref(), Some(SIGN));
    assert!(!file.exists());
    close(session);
}

#[test]
fn the_text_of_a_pane_is_saved_as_it_is_at_the_answer_not_at_the_question() {
    let dir = TempDir::missing("save-later");
    let file = file_in(&dir, "out.txt");
    let (mut session, _shells) = session();
    print(&mut session, "first");
    session.execute(Command::SaveOutput);
    print(&mut session, "\r\nsecond");
    answer_with(&mut session, &file);
    assert_eq!(
        fs::read_to_string(&file).unwrap(),
        on_disk("first\nsecond\n")
    );
    close(session);
}

#[test]
fn a_command_run_from_the_palette_saves_the_output_too() {
    let (mut session, _shells) = session();
    print(&mut session, "text");
    press(&mut session, "ctrl+shift+p");
    session.type_text("save_output");
    press(&mut session, "enter");
    assert!(nothing_is_up(&mut session));
    assert!(prompt(&mut session).is_some_and(|asked| asked.starts_with(SIGN)));
    close(session);
}

// The directory.

#[test]
fn the_directory_a_shell_says_it_is_in_is_copied() {
    let dir = TempDir::missing("directory");
    let folder = folder_of(&dir);
    let (mut session, _shells) = session();
    print(&mut session, &format!("\x1b]9;9;{}\x07", folder.display()));
    session.execute(Command::CopyCurrentPath);
    assert_eq!(clipboard(), folder.to_string_lossy());
    assert_eq!(
        notice(&mut session),
        [format!("copied {}", folder.display())]
    );
    close(session);
}

#[test]
fn a_pane_that_has_not_said_where_it_is_has_no_directory_to_copy_and_the_user_is_told() {
    let (mut session, _shells) = session();
    clipboard::set_text("kept").unwrap();
    session.execute(Command::CopyCurrentPath);
    assert_eq!(clipboard(), "kept");
    let said = notice(&mut session);
    assert_eq!(said.len(), 2);
    assert!(said[0].contains("not said which directory"), "{said:?}");
    assert!(said[1].contains("OSC 7"), "{said:?}");

    // A path that is not a folder of this machine is no better.
    print(&mut session, "\x1b]7;file://wsl/home/me\x07");
    session.execute(Command::CopyCurrentPath);
    assert_eq!(clipboard(), "kept");
    close(session);
}

#[test]
fn the_menu_of_a_tab_copies_the_directory_of_its_pane() {
    let dir = TempDir::missing("directory-menu");
    let folder = folder_of(&dir);
    let (mut session, _shells) = session();
    print(&mut session, &format!("\x1b]9;9;{}\x07", folder.display()));
    session.execute(Command::TabMenu);
    session.type_text("current path");
    press(&mut session, "enter");
    assert_eq!(clipboard(), folder.to_string_lossy());
    assert!(nothing_is_up(&mut session));
    close(session);
}

// Scrolling from insert mode.

#[test]
fn the_keys_that_scroll_move_the_view_in_insert_mode_and_typing_brings_it_back() {
    let mut session = scrolled_session();
    press(&mut session, "shift+pageup");
    assert_eq!(top_row(&session), "line-54");
    press(&mut session, "shift+pagedown");
    assert_eq!(top_row(&session), "line-77");

    // By a line it is a command with no key of its own in insert mode.
    session.execute(Command::ScrollUp(ScrollAmount::Line));
    session.execute(Command::ScrollUp(ScrollAmount::Line));
    assert_eq!(top_row(&session), "line-75");
    session.execute(Command::ScrollDown(ScrollAmount::Line));
    assert_eq!(top_row(&session), "line-76");

    press(&mut session, "ctrl+shift+home");
    assert_eq!(top_row(&session), "line-0");
    // Not a mode of the cursor: nothing is selected and nothing is drawn.
    assert_eq!(session.mode(), Mode::Insert);
    assert_eq!(*session.overlay(), Overlay::default());
    press(&mut session, "ctrl+shift+end");
    assert_eq!(top_row(&session), "line-77");

    // A key that is typed takes the view to the live screen, as text does.
    press(&mut session, "ctrl+shift+home");
    session.key_press(Key::Char('x'), NO_MODS);
    assert_eq!(top_row(&session), "line-77");
    press(&mut session, "ctrl+shift+home");
    session.type_text("y");
    assert_eq!(top_row(&session), "line-77");
    close(session);
}

#[test]
fn scrolling_to_either_end_in_normal_mode_takes_the_cursor_along() {
    let mut session = scrolled_session();
    press(&mut session, "ctrl+shift+space k k");
    assert_eq!(cursor(&mut session), Some((0, 21)));

    session.execute(Command::ScrollUp(ScrollAmount::All));
    assert_eq!(top_row(&session), "line-0");
    assert_eq!(cursor(&mut session), Some((0, 0)));
    session.execute(Command::ScrollDown(ScrollAmount::All));
    assert_eq!(top_row(&session), "line-77");
    // The last row of the live screen: where the shell's cursor is.
    assert_eq!(cursor(&mut session), Some((0, 23)));
    assert_eq!(session.mode(), Mode::Normal);

    // With a selection, it stretches as far as the cursor goes.
    press(&mut session, "v");
    session.execute(Command::ScrollUp(ScrollAmount::All));
    press(&mut session, "y");
    let copied = clipboard();
    assert!(copied.starts_with("line-0\nline-1\n"), "{copied}");
    assert!(copied.ends_with("line-98\nline-99\n"), "{copied}");
    close(session);
}

#[test]
fn scrolling_to_either_end_is_a_command_that_stops_at_the_ends() {
    let mut session = scrolled_session();
    session.execute(Command::ScrollDown(ScrollAmount::All));
    assert_eq!(top_row(&session), "line-77");
    session.execute(Command::ScrollUp(ScrollAmount::All));
    session.execute(Command::ScrollUp(ScrollAmount::All));
    assert_eq!(top_row(&session), "line-0");
    session.execute(Command::ScrollDown(ScrollAmount::All));
    assert_eq!(top_row(&session), "line-77");
    close(session);
}

// Other keys.

#[test]
fn the_plus_with_control_makes_the_text_bigger_in_every_mode() {
    let (mut session, _shells) = session();
    session.key_press(Key::Char('+'), Mods::CTRL | Mods::SHIFT);
    assert_eq!(session.font_px(), FONT_PX + 1.0);
    press(&mut session, "ctrl+shift+space");
    session.key_press(Key::Char('+'), Mods::CTRL | Mods::SHIFT);
    assert_eq!(session.font_px(), FONT_PX + 2.0);
    press(&mut session, "ctrl+=");
    assert_eq!(session.font_px(), FONT_PX + 3.0);
    close(session);
}
