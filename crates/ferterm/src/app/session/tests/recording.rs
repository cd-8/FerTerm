//! Tests of recording as a session has it: what starts and stops one from
//! each mode, what the tabs and the notices say of it, and what becomes of
//! a recording when its pane or the session ends.

use std::fs;

use super::super::super::pane::tests::played;
use super::super::super::recordings::Bytes;
use super::super::super::recordings::tests::TempDir;
use super::*;

const RECORD: Command = Command::ToggleRecording;

/// What a title starts with while its pane is being recorded.
const MARK: &str = "\u{25CF}";

/// A session whose recordings go to a folder of its own, which comes with
/// it and is not there until something is recorded.
fn recording_session() -> (Session, Shells, TempDir) {
    recording_session_in(GRID)
}

pub(super) fn recording_session_in(grid: Size) -> (Session, Shells, TempDir) {
    let dir = TempDir::missing("session");
    let (spawn, shells) = spawner();
    let recordings = dir.recordings();
    let session = Session::new(
        grid,
        spawn,
        Keymap::default(),
        FONT_PX,
        ALPHABET,
        recordings,
    );
    (session.unwrap(), shells, dir)
}

/// The two lines that tell of the one recording in `dir`: `what` and its
/// name, and where it is.
fn told(what: &str, dir: &TempDir) -> Vec<String> {
    let names = dir.names();
    assert_eq!(names.len(), 1, "{names:?}");
    vec![
        format!("{what} {}", names[0]),
        format!("in {}", dir.0.display()),
    ]
}

/// Applies output until a notice is up whose first line starts with
/// `start`, and returns the notice.
pub(super) fn wait_for_notice(session: &mut Session, shells: &Shells, start: &str) -> Vec<String> {
    let said = |session: &mut Session| {
        let first = notice(session).into_iter().next();
        first.is_some_and(|line| line.starts_with(start))
    };
    pump_until(session, shells, start, said);
    notice(session)
}

/// The size of the one recording in `dir`, as it is said to the user.
fn size(dir: &TempDir) -> Bytes {
    let name = dir.names().remove(0);
    Bytes(fs::metadata(dir.0.join(name)).unwrap().len())
}

// What starts and stops a recording, from each mode.

#[test]
fn the_chord_of_insert_mode_starts_a_recording_and_stops_it() {
    let (mut session, shells, dir) = recording_session();
    type_line(&mut session, "echo before-1");
    wait_for_line(&mut session, &shells, "before-1");
    // Whatever the shell has called itself by now.
    assert!(!session.title().starts_with(MARK));
    assert!(!dir.0.exists());

    press(&mut session, "ctrl+shift+r");
    assert_eq!(session.mode(), Mode::Insert);
    assert_eq!(notice(&mut session), told("recording to", &dir));
    let marked = format!("{MARK} 1 KB ");
    assert!(session.title().starts_with(&marked), "{}", session.title());

    // What is typed goes to the shell as ever, and takes the notice down.
    type_line(&mut session, "echo recorded-2");
    wait_for_line(&mut session, &shells, "recorded-2");
    assert!(notice(&mut session).is_empty());

    // The mark goes at once, and how it ended is said when that is known.
    press(&mut session, "ctrl+shift+r");
    assert!(!session.title().starts_with(MARK));
    let ended = wait_for_notice(&mut session, &shells, "recorded ");
    assert_eq!(ended, told(&format!("recorded {}:", size(&dir)), &dir));

    // The recording is of what the shell printed while it went.
    type_line(&mut session, "echo after-3");
    wait_for_line(&mut session, &shells, "after-3");
    let (rows, grid) = played(&dir.0.join(dir.names().remove(0)));
    assert_eq!(grid, GRID);
    assert!(rows.iter().any(|row| row == "recorded-2"), "{rows:?}");
    let all = rows.join("\n");
    assert!(
        !all.contains("before-1") && !all.contains("after-3"),
        "{all}"
    );
    close(session);
}

#[test]
fn the_keys_of_normal_mode_start_a_recording_and_stop_it() {
    let (mut session, shells, dir) = recording_session();
    session.execute(TO_NORMAL);
    // One `q` is half of the keys, and does nothing.
    press(&mut session, "q");
    assert!(!dir.0.exists());
    press(&mut session, "q");
    assert_eq!(notice(&mut session), told("recording to", &dir));
    assert_eq!(session.mode(), Mode::Normal);
    assert_eq!(session.title(), format!("{MARK} 1 KB FerTerm [NORMAL]"));

    press(&mut session, "q q");
    assert_eq!(session.title(), "FerTerm [NORMAL]");
    wait_for_notice(&mut session, &shells, "recorded ");
    assert_eq!(session.mode(), Mode::Normal);
    assert_eq!(dir.names().len(), 1);
    close(session);
}

#[test]
fn the_command_records_from_visual_mode_and_from_the_palette() {
    let (mut session, shells, dir) = recording_session();
    // No keys of visual mode run it, and the command does what it does
    // anywhere: the selection stays.
    session.execute(Command::EnterMode(Mode::Visual));
    press(&mut session, "q q");
    assert!(!dir.0.exists());
    session.execute(RECORD);
    assert_eq!(notice(&mut session), told("recording to", &dir));
    assert_eq!(session.mode(), Mode::Visual);

    // Found in the list of commands by what it does, and run from there.
    press(&mut session, "ctrl+shift+p");
    session.type_text("toggle");
    press(&mut session, "enter");
    assert_eq!(session.mode(), Mode::Visual);
    assert_eq!(session.title(), "FerTerm [VISUAL]");
    wait_for_notice(&mut session, &shells, "recorded ");
    close(session);
}

#[test]
fn without_a_folder_for_recordings_the_command_says_so_and_records_nothing() {
    let (mut session, _shells) = session();
    press(&mut session, "ctrl+shift+r");
    let said = notice(&mut session);
    assert_eq!(said.len(), 1, "{said:?}");
    assert!(said[0].starts_with("there is no folder for recordings"));
    assert_eq!(session.title(), "FerTerm");
    // Again is to try again, and not to stop.
    press(&mut session, "ctrl+shift+r");
    assert_eq!(notice(&mut session), said);
    close(session);
}

#[test]
fn a_folder_that_cannot_be_made_is_said_in_a_notice() {
    let dir = TempDir::missing("session-blocked");
    let file = dir.write("in-the-way", "");
    let (spawn, _shells) = spawner();
    let blocked = Recordings::new(Some(file.clone()));
    let session = Session::new(GRID, spawn, Keymap::default(), FONT_PX, ALPHABET, blocked);
    let mut session = session.unwrap();
    session.execute(RECORD);
    let said = notice(&mut session);
    let start = format!("cannot record to {}: ", file.display());
    assert!(said.len() == 1 && said[0].starts_with(&start), "{said:?}");
    assert_eq!(session.title(), "FerTerm");
    close(session);
}

// What the tabs show.

#[test]
fn a_tab_says_that_a_pane_of_it_is_recorded_wherever_its_focus_is() {
    // Nothing the shells print is applied here, so no shell has called
    // itself anything.
    let (mut session, _shells, dir) = recording_session_in(SMALL);
    session.execute(Command::Split(Vertical));
    // Pane 1, the one on the right, is recorded.
    session.execute(RECORD);
    assert_eq!(
        tabs(&mut session),
        named([&format!("{MARK} 1 KB FerTerm")], 0)
    );

    // The focus on the pane beside it: the mark stays and the size goes,
    // which is that of a pane.
    session.execute(TO_NORMAL);
    session.execute(Command::FocusPane(Left));
    let marked = format!("{MARK} FerTerm");
    assert_eq!(
        tabs(&mut session),
        named([&format!("{marked} [NORMAL]")], 0)
    );
    // The command is for the pane with the focus: a second recording.
    session.execute(RECORD);
    assert_eq!(dir.names().len(), 2);
    let both = format!("{MARK} 1 KB FerTerm");
    assert_eq!(tabs(&mut session), named([&format!("{both} [NORMAL]")], 0));
    session.execute(RECORD);
    assert_eq!(
        tabs(&mut session),
        named([&format!("{marked} [NORMAL]")], 0)
    );

    // From another tab it shows too.
    session.execute(Command::NewTab);
    assert_eq!(tabs(&mut session), named([&marked, "FerTerm"], 1));
    session.execute(Command::PreviousTab);
    session.execute(Command::FocusPane(Right));
    session.execute(RECORD);
    assert_eq!(tabs(&mut session), named(["FerTerm", "FerTerm"], 0));
    close(session);
}

#[test]
fn the_size_in_the_title_grows_with_what_is_recorded() {
    let (mut session, shells, _dir) = recording_session();
    session.execute(RECORD);
    assert!(session.title().starts_with(&format!("{MARK} 1 KB ")));
    // Enough for the size to be another, in a shell that echoes it.
    let long = "x".repeat(60);
    for _ in 0..20 {
        type_line(&mut session, &format!("echo {long}"));
    }
    // The size is the file's, which a thread of the recording writes.
    let grown = |session: &mut Session| {
        let title = session.title();
        title.starts_with(MARK) && !title.starts_with(&format!("{MARK} 1 KB "))
    };
    pump_until(&mut session, &shells, "a larger recording", grown);
    close(session);
}

// What becomes of a recording when its pane or the session ends.

#[test]
fn closing_a_pane_that_is_recorded_says_where_its_recording_is() {
    let (mut session, shells, dir) = recording_session_in(SMALL);
    session.execute(Command::Split(Vertical));
    session.execute(RECORD);
    type_line(&mut session, "echo kept-4");
    wait_for_line(&mut session, &shells, "kept-4");

    session.execute(Command::ClosePane);
    assert_eq!(
        notice(&mut session),
        told("the pane that closed was being recorded:", &dir)
    );
    assert!(!session.title().starts_with(MARK));
    // Nothing was waited for. By the time the session is closed, the
    // recording is whole.
    let file = dir.0.join(dir.names().remove(0));
    close(session);
    let (rows, _) = played(&file);
    assert!(rows.iter().any(|row| row == "kept-4"), "{rows:?}");
}

#[test]
fn a_shell_that_exits_while_it_is_recorded_leaves_a_whole_recording() {
    let (mut session, shells, dir) = recording_session_in(SMALL);
    session.execute(Command::Split(Vertical));
    session.execute(RECORD);
    type_line(&mut session, "exit");
    let closed = |session: &mut Session| !is_open(session, 1);
    pump_until(&mut session, &shells, "the shell to exit", closed);
    assert_eq!(
        notice(&mut session),
        told("the pane that closed was being recorded:", &dir)
    );
    let file = dir.0.join(dir.names().remove(0));
    close(session);
    played(&file);
}

#[test]
fn a_session_that_ends_completes_the_recordings_of_all_its_panes() {
    let (mut session, shells, dir) = recording_session();
    session.execute(RECORD);
    type_line(&mut session, "echo first-5");
    wait_for_line(&mut session, &shells, "first-5");
    session.execute(Command::NewTab);
    session.execute(RECORD);
    type_line(&mut session, "echo second-6");
    wait_for_line(&mut session, &shells, "second-6");
    // One that was stopped a moment ago, and may not be complete yet.
    session.execute(Command::Split(Vertical));
    session.execute(RECORD);
    session.execute(RECORD);

    session.execute(Command::Quit);
    assert!(session.is_over());
    close(session);

    let names = dir.names();
    assert_eq!(names.len(), 3);
    let shown = |name: &String| played(&dir.0.join(name)).0.join("\n");
    assert!(shown(&names[0]).contains("first-5"));
    assert!(shown(&names[1]).contains("second-6"));
    shown(&names[2]);
}

/// A file that cannot be written to any more: the recording stops by
/// itself, which the session finds out by being woken, and tells.
#[cfg(windows)]
#[test]
fn a_recording_that_stops_by_itself_is_told_in_a_notice_and_no_longer_shown() {
    use super::super::super::pane::tests::fail_writes_to;

    let (mut session, shells, dir) = recording_session();
    type_line(&mut session, "echo started-0");
    wait_for_line(&mut session, &shells, "started-0");
    session.execute(RECORD);
    assert!(session.title().starts_with(MARK));
    let name = dir.names().remove(0);
    let failing = fail_writes_to(&dir.0.join(&name));

    type_line(&mut session, "echo unwritten-7");
    let said = wait_for_notice(&mut session, &shells, "recording stopped: ");
    assert_eq!(said.len(), 3, "{said:?}");
    assert_eq!(
        said[1],
        format!("what was recorded until then is in {name}")
    );
    assert_eq!(said[2], format!("in {}", dir.0.display()));
    assert!(!session.title().starts_with(MARK));
    // The shell is as it was, and the command starts another recording.
    wait_for_line(&mut session, &shells, "unwritten-7");
    drop(failing);
    session.execute(RECORD);
    assert_eq!(dir.names().len(), 2);
    assert!(session.title().starts_with(MARK));
    close(session);
}
