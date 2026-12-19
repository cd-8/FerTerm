//! Tests of playing a recording as a session has it: what lists the
//! recordings and what is chosen from the list, the pane that plays and
//! where its keys go in each mode, when the session has something due, and
//! what is told of a file that cannot be played.

use std::fs::File;
use std::path::Path;
use std::thread;
use std::time::SystemTime;

use super::super::super::pane::tests::{FOUR, HEADER};
use super::super::super::recordings::tests::TempDir;
use super::modal::{nothing_is_up, patches};
use super::recording::{recording_session_in, wait_for_notice};
use super::*;

const PLAY: Command = Command::PlayRecording;

/// What the title of a pane that plays starts with: while it plays, while
/// it is paused, and at its end.
const PLAYING: &str = "\u{25BA}";
const PAUSED: &str = "\u{258C}\u{258C}";
const ENDED: &str = "\u{25A0}";

/// A recording of a terminal of 60 by 6 cells that prints, all at its
/// start, thirty numbered lines and then a line with a web address on it.
fn numbered() -> String {
    let lines: String = (0..30).map(|line| format!("line-{line}\\r\\n")).collect();
    let header = "{\"version\": 2, \"width\": 60, \"height\": 6}\n";
    format!("{header}[0, \"o\", \"{lines}see https://example.com/E0425 here\"]\n")
}

/// A session in `grid` whose folder of recordings holds a file for each of
/// `recordings`, a name and what the file holds: the first of them written
/// to last, and each of the others a minute before the one before it.
fn session_with(grid: Size, recordings: &[(&str, &str)]) -> (Session, Shells, TempDir) {
    let (session, shells, dir) = recording_session_in(grid);
    let now = SystemTime::now();
    for (age, (name, text)) in recordings.iter().enumerate() {
        let file = dir.write(name, text);
        let written = now - Duration::from_secs(60 * age as u64);
        let file = File::options().write(true).open(file).unwrap();
        file.set_modified(written).unwrap();
    }
    (session, shells, dir)
}

/// A recording of 20 by 4 cells that holds `entries`.
fn recording(entries: &str) -> String {
    format!("{HEADER}{entries}")
}

/// The names of the recordings that are listed, from the first row of
/// the list down, after having checked that the list is up.
fn listed(session: &mut Session) -> Vec<String> {
    let rows = patches(session);
    assert!(rows[0].starts_with("play:"), "no list: {rows:?}");
    let name = |row: &String| row.split_whitespace().next().unwrap_or("").to_owned();
    rows[1..].iter().map(name).collect()
}

/// Has the session play the recording whose name alone has `name` in it,
/// chosen from the list, and applies output until its file has been read:
/// the pane then plays it, or says why it cannot.
fn play(session: &mut Session, shells: &Shells, name: &str) {
    session.execute(PLAY);
    session.type_text(name);
    assert_eq!(listed(session).len(), 1, "{name} is not one recording");
    press(session, "enter");
    assert!(session.title().starts_with("opening "));
    let read = |session: &mut Session| !session.title().starts_with("opening ");
    pump_until(session, shells, "the recording to be read", read);
}

/// Pauses what the focused pane plays, at its start, whatever time has
/// passed since it was read on a busy machine: what the recording starts
/// with is on its terminal, and its title says `0:00`.
fn pause_at_start(session: &mut Session) {
    press(session, "space home");
    while session.pump(Duration::from_millis(4)) {}
    assert_eq!(session.due(), None);
}

/// Pumps the session whenever it says something is due, sleeping until
/// then as the event loop does, until `done` says so.
fn play_until(session: &mut Session, what: &str, done: impl Fn(&mut Session) -> bool) {
    let deadline = Instant::now() + TIMEOUT;
    while !done(session) {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        let due = session.due();
        let due = due.unwrap_or_else(|| panic!("nothing is due, waiting for {what}"));
        thread::sleep(due.saturating_duration_since(Instant::now()));
        session.pump(Duration::from_millis(4));
    }
}

// The list, and what is chosen from it.

#[test]
fn the_key_of_normal_mode_lists_the_recordings_and_the_chosen_one_plays_in_a_new_tab() {
    let four = recording(FOUR);
    let recordings = [
        ("newest.cast", four.as_str()),
        ("older.cast", four.as_str()),
        ("oldest.cast", four.as_str()),
    ];
    let (mut session, shells, _dir) = session_with(GRID, &recordings);
    session.execute(TO_NORMAL);
    press(&mut session, "r");
    // Over the pane, the newest first and selected, each with its size and
    // its age. The mode beneath is what it was, and what is typed is text.
    let rows = patches(&mut session);
    assert_eq!(rows[0], "play:");
    // Written a moment ago: how many seconds depends on the machine.
    assert!(rows[1].starts_with(" newest.cast  1 KB, "), "{rows:?}");
    assert!(rows[1].ends_with(" s ago"), "{rows:?}");
    assert_eq!(rows[2], " older.cast   1 KB, 1 min ago");
    assert_eq!(rows[3], " oldest.cast  1 KB, 2 min ago");
    assert_eq!(rows.len(), 4);
    assert_eq!(session.mode(), Mode::Normal);
    assert!(session.takes_text());

    // Typing narrows the list, and the keys of the palette move in it.
    session.type_text("old");
    assert_eq!(listed(&mut session), ["older.cast", "oldest.cast"]);
    press(&mut session, "down enter");

    // A new tab, on show, with the keyboard in insert mode in its pane.
    assert!(nothing_is_up(&mut session));
    assert_eq!(session.mode(), Mode::Insert);
    assert_eq!(
        tabs(&mut session),
        named(["FerTerm", "opening oldest.cast"], 1)
    );
    let read = |session: &mut Session| !session.title().starts_with("opening ");
    pump_until(&mut session, &shells, "the recording to be read", read);
    assert_eq!(session.title(), format!("{PLAYING} 0:00/0:03 oldest.cast"));
    assert_eq!(rows_of(&session), ["one", "", "", ""]);
    assert!(notice(&mut session).is_empty());

    // The keys are the player's. `q` closes the pane, and with it the tab.
    press(&mut session, "space");
    assert!(session.title().starts_with(PAUSED), "{}", session.title());
    press(&mut session, "end");
    while session.pump(Duration::from_millis(4)) {}
    assert_eq!(rows_of(&session), ["one two three", "four", "", ""]);
    assert_eq!(session.title(), format!("{ENDED} 0:03/0:03 oldest.cast"));
    press(&mut session, "q");
    assert_eq!(tabs(&mut session).0.len(), 1);
    assert!(!session.is_over());
    close(session);
}

/// The rows that the focused pane shows.
fn rows_of(session: &Session) -> Vec<String> {
    rows(pane(session))
}

#[test]
fn the_list_is_left_with_escape_and_says_when_nothing_is_called_what_is_typed() {
    let four = recording(FOUR);
    let (mut session, _shells, _dir) = session_with(GRID, &[("demo.cast", &four)]);
    session.execute(PLAY);
    assert_eq!(listed(&mut session), ["demo.cast"]);
    session.type_text("zz");
    assert_eq!(
        patches(&mut session),
        ["play: zz", " no recording is called that"]
    );
    // Enter has nothing to play, and what is typed can be put right.
    press(&mut session, "enter backspace backspace");
    assert_eq!(listed(&mut session), ["demo.cast"]);
    press(&mut session, "esc");
    assert!(nothing_is_up(&mut session));
    assert_eq!(tabs(&mut session).0.len(), 1);
    assert_eq!(session.mode(), Mode::Insert);
    close(session);
}

#[test]
fn the_command_lists_the_recordings_from_every_mode_and_from_the_palette() {
    let four = recording(FOUR);
    let (mut session, _shells, _dir) = session_with(GRID, &[("demo.cast", &four)]);
    // Insert mode has no key for it, and the palette has it like any
    // command.
    press(&mut session, "ctrl+shift+p");
    session.type_text("play");
    press(&mut session, "enter");
    assert_eq!(listed(&mut session), ["demo.cast"]);
    assert_eq!(session.mode(), Mode::Insert);
    press(&mut session, "esc");

    session.execute(Command::EnterMode(Mode::Visual));
    press(&mut session, "r");
    assert!(nothing_is_up(&mut session));
    session.execute(PLAY);
    assert_eq!(listed(&mut session), ["demo.cast"]);
    assert_eq!(session.mode(), Mode::Visual);
    close(session);
}

#[test]
fn with_no_recordings_to_list_a_notice_says_so() {
    // No folder at all, and a folder that is not there yet.
    let (mut session, _shells) = session();
    session.execute(PLAY);
    let said = notice(&mut session);
    assert!(said.len() == 1 && said[0].starts_with("there is no folder for recordings"));
    assert!(nothing_is_up(&mut session));
    close(session);

    let (mut session, _shells, dir) = session_with(GRID, &[]);
    session.execute(TO_NORMAL);
    press(&mut session, "r");
    let none = [format!("there are no recordings in {}", dir.0.display())];
    assert_eq!(notice(&mut session), none);
    assert!(nothing_is_up(&mut session));
    // Nothing was made by looking.
    assert!(!dir.0.exists());
    // Files that are not recordings by their names are not listed.
    dir.write("notes.txt", "x");
    press(&mut session, "r");
    assert_eq!(notice(&mut session), none);
    close(session);
}

// The pane that plays.

#[test]
fn the_session_sleeps_until_what_it_plays_is_due_and_for_good_while_that_is_paused() {
    let four = recording(FOUR);
    let (mut session, shells, _dir) = session_with(GRID, &[("demo.cast", &four)]);
    // Shells are woken for, and nothing of theirs is ever due.
    assert_eq!(session.due(), None);
    play(&mut session, &shells, "demo");

    // Playing: the next thing is a second off, and until then there is
    // nothing to pump.
    let due = session.due().expect("a recording that plays is due again");
    assert!(due > Instant::now());
    assert!(!session.has_output());

    // Paused: nothing is due, however long it is left, and nothing is in
    // another tab either.
    pause_at_start(&mut session);
    assert_eq!(session.due(), None);
    assert!(!session.has_output());
    session.execute(Command::PreviousTab);
    assert_eq!(session.due(), None);
    assert_eq!(
        tabs(&mut session).0[1],
        format!("{PAUSED} 0:00/0:03 demo.cast")
    );

    // It plays on in a tab that is not on show, as a shell prints on, and
    // at its end nothing is due any more.
    session.execute(Command::NextTab);
    press(&mut session, "space + + + + + +");
    session.execute(Command::PreviousTab);
    let ended = |session: &mut Session| session.tab_titles()[1].starts_with(ENDED);
    play_until(&mut session, "the end of the recording", ended);
    assert_eq!(
        session.tab_titles()[1],
        format!("{ENDED} 0:03/0:03 64x demo.cast")
    );
    assert_eq!(session.due(), None);
    assert!(!session.has_output());
    session.execute(Command::NextTab);
    assert_eq!(rows_of(&session), ["one two three", "four", "", ""]);
    close(session);
}

#[test]
fn normal_mode_works_in_a_pane_that_plays_as_in_any_other() {
    let numbered = numbered();
    let (mut session, shells, _dir) = session_with(GRID, &[("lines.cast", &numbered)]);
    play(&mut session, &shells, "lines");
    // All of it is printed at its start, which is its end too.
    let ended = format!("{ENDED} 0:00/0:00 lines.cast");
    assert_eq!(session.title(), ended);
    assert_eq!(rows_of(&session)[5], "see https://example.com/E0425 here");

    // The cursor of normal mode starts on the recorded shell's.
    press(&mut session, "ctrl+shift+space");
    assert_eq!(session.mode(), Mode::Normal);
    assert_eq!(session.title(), format!("{ended} [NORMAL]"));
    assert_eq!(cursor(&mut session), Some((34, 5)));
    // The keys are those of the mode, and none reaches the player: not
    // the one that would close its pane, either.
    press(&mut session, "space q 0 k");
    assert_eq!(session.title(), format!("{ended} [NORMAL]"));
    assert_eq!(cursor(&mut session), Some((0, 4)));
    assert_eq!(session.tab_titles().len(), 2);

    // What scrolled off is moved through, searched and copied.
    press(&mut session, "g g");
    assert_eq!(top_row(&session), "line-0");
    press(&mut session, "/ l i n e - 1 7 enter");
    assert!(rows_of(&session).contains(&"line-17".to_owned()));
    press(&mut session, "V j y");
    assert_eq!(clipboard(), "line-17\nline-18\n");
    assert_eq!(session.mode(), Mode::Normal);
    press(&mut session, "ctrl+b");
    assert!(rows_of(&session).contains(&"line-10".to_owned()));

    // Back in insert mode the view is the player's again, and so are the
    // keys.
    press(&mut session, "i");
    assert_eq!(session.title(), ended);
    assert_eq!(rows_of(&session)[5], "see https://example.com/E0425 here");
    press(&mut session, "q");
    assert_eq!(session.tab_titles().len(), 1);
    close(session);
}

#[test]
fn what_a_pane_that_plays_shows_can_be_picked_by_a_label() {
    let numbered = numbered();
    let (mut session, shells, _dir) = session_with(GRID, &[("lines.cast", &numbered)]);
    play(&mut session, &shells, "lines");
    clipboard::set_text("").unwrap();

    press(&mut session, "ctrl+shift+f");
    assert_eq!(patches(&mut session), ["a"]);
    // While the labels are up the keys are theirs, also the player's own:
    // the one that would close the pane does not.
    press(&mut session, "space q");
    assert_eq!(patches(&mut session), ["a"]);
    assert_eq!(session.tab_titles().len(), 2);
    press(&mut session, "a");
    assert_eq!(clipboard(), "https://example.com/E0425");
    assert!(nothing_is_up(&mut session));
    close(session);
}

#[test]
fn text_is_typed_at_a_shell_and_not_at_a_pane_that_plays() {
    let four = recording(FOUR);
    let (mut session, shells, _dir) = session_with(GRID, &[("demo.cast", &four)]);
    assert!(session.takes_text());
    play(&mut session, &shells, "demo");
    pause_at_start(&mut session);
    // Keys are keys there, so no input method has anything to compose,
    // and text that comes otherwise than as a key press does nothing.
    assert!(!session.takes_text());
    session.type_text("q $");
    assert_eq!(session.title(), format!("{PAUSED} 0:00/0:03 demo.cast"));
    assert_eq!(session.tab_titles().len(), 2);
    // The palette is typed in wherever it is up, and so is a search.
    press(&mut session, "ctrl+shift+p");
    assert!(session.takes_text());
    press(&mut session, "esc ctrl+shift+space");
    assert!(!session.takes_text());
    press(&mut session, "/");
    assert!(session.takes_text());
    press(&mut session, "esc");

    session.execute(Command::PreviousTab);
    session.execute(Command::EnterMode(Mode::Insert));
    assert!(session.takes_text());
    close(session);
}

#[test]
fn a_pane_that_plays_is_not_recorded_and_pastes_nothing() {
    let four = recording(FOUR);
    let (mut session, shells, dir) = session_with(GRID, &[("demo.cast", &four)]);
    play(&mut session, &shells, "demo");
    pause_at_start(&mut session);
    press(&mut session, "ctrl+shift+r");
    assert_eq!(
        notice(&mut session),
        ["this pane plays a recording, and is not recorded"]
    );
    assert_eq!(dir.names(), ["demo.cast"]);
    assert_eq!(session.title(), format!("{PAUSED} 0:00/0:03 demo.cast"));

    clipboard::set_text("q").unwrap();
    session.execute(Command::Paste);
    assert_eq!(session.title(), format!("{PAUSED} 0:00/0:03 demo.cast"));
    assert_eq!(session.tab_titles().len(), 2);
    close(session);
}

/// The terminal of the pane has the size of the recording, whatever the
/// pane has room for: the pane shows what fits of it, from its top left,
/// and its title says when that is not all.
#[test]
fn a_recording_of_another_size_than_the_pane_is_shown_as_far_as_it_fits() {
    let four = recording(FOUR);
    let (mut session, shells, _dir) = session_with(GRID, &[("demo.cast", &four)]);
    play(&mut session, &shells, "demo");
    pause_at_start(&mut session);
    let shown = |session: &mut Session| -> Vec<(Size, Size)> {
        let (panes, _) = session.scene(true);
        panes
            .map(|(view, terminal)| (view.area.size(), terminal.size()))
            .collect()
    };
    // Smaller than the pane: the rest of the pane is left blank.
    assert_eq!(shown(&mut session), [(GRID, Size::new(20, 4))]);
    assert_eq!(session.title(), format!("{PAUSED} 0:00/0:03 demo.cast"));

    // Larger than the pane, one way or both.
    resize(&mut session, Size::new(30, 3));
    assert_eq!(shown(&mut session), [(Size::new(30, 3), Size::new(20, 4))]);
    let cut = format!("{PAUSED} 0:00/0:03 cut 20x4 demo.cast");
    assert_eq!(session.title(), cut);
    resize(&mut session, Size::new(12, 2));
    assert_eq!(session.title(), cut);

    // A split takes room from it as a smaller window does: of 39 columns,
    // 19 are left to it.
    resize(&mut session, Size::new(39, 10));
    assert_eq!(session.title(), format!("{PAUSED} 0:00/0:03 demo.cast"));
    session.execute(Command::Split(Right));
    press(&mut session, "alt+h");
    assert_eq!(session.title(), cut);
    assert_eq!(
        shown(&mut session)[0],
        (Size::new(19, 10), Size::new(20, 4))
    );
    close(session);
}

// What is told of a file.

#[test]
fn a_file_that_cannot_be_played_leaves_a_pane_that_says_why_in_a_notice() {
    let (mut session, shells, dir) = session_with(GRID, &[("notes.cast", "just notes\n")]);
    play(&mut session, &shells, "notes");
    assert_eq!(
        notice(&mut session),
        [
            "cannot play notes.cast: its first line is not the header of an asciicast of version \
             2 or 3"
                .to_owned(),
            format!("in {}", dir.0.display())
        ]
    );
    let (titles, active) = tabs(&mut session);
    assert_eq!((titles.len(), active), (2, 1));
    assert_eq!(titles[1], "cannot play notes.cast");
    // The pane is blank from edge to edge: the notice is shown over the
    // rows of its terminal, which has to have the pane's.
    let (mut panes, _) = session.scene(true);
    let (view, terminal) = panes.next().expect("the pane that plays");
    assert_eq!((view.area.size(), terminal.size()), (GRID, GRID));
    assert_eq!(view.overlay.notice.len(), 2);
    drop(panes);
    // Nothing is due, and the pane is the user's to close.
    assert_eq!(session.due(), None);
    press(&mut session, "space");
    assert!(notice(&mut session).is_empty());
    assert_eq!(session.tab_titles().len(), 2);
    press(&mut session, "q");
    assert_eq!(session.tab_titles().len(), 1);
    assert_eq!(session.active_tab(), 0);
    close(session);
}

#[test]
fn a_file_that_was_cut_off_plays_as_far_as_it_goes_with_a_notice() {
    let whole = recording(FOUR);
    let cut_off = &whole[..whole.len() - 9];
    let (mut session, shells, _dir) = session_with(GRID, &[("cut.cast", cut_off)]);
    play(&mut session, &shells, "cut");
    let said = wait_for_notice(&mut session, &shells, "cut.cast: ");
    assert_eq!(said, ["cut.cast: it ends in the middle of an entry"]);
    press(&mut session, "end");
    while session.pump(Duration::from_millis(4)) {}
    assert_eq!(rows_of(&session), ["one two three", "", "", ""]);
    assert_eq!(session.title(), format!("{ENDED} 0:01/0:01 cut.cast"));
    close(session);
}

#[test]
fn a_tab_that_plays_closes_like_any_other_and_leaves_nothing_behind() {
    let four = recording(FOUR);
    let (mut session, shells, _dir) = session_with(GRID, &[("demo.cast", &four)]);
    play(&mut session, &shells, "demo");
    // Still playing when its tab is closed, by the command for that.
    session.execute(Command::CloseTab);
    assert_eq!(tabs(&mut session).0.len(), 1);
    assert_eq!(session.due(), None);
    assert!(!session.has_output());

    // And when the session ends with one open.
    play(&mut session, &shells, "demo");
    session.execute(Command::Quit);
    close(session);
}

// A session that starts with a recording, as `--play` has it.

/// A session whose first pane plays `file` in place of running a shell,
/// as it is once that file has been read. The panes opened after have a
/// shell.
fn session_playing(file: &Path) -> (Session, Shells) {
    let (mut spawn, shells) = spawner();
    let mut first = Some(file.to_owned());
    let spawn: Spawn = Box::new(move |id, size, source| match first.take() {
        Some(file) => spawn(id, size, Source::Recording(&file)),
        None => spawn(id, size, source),
    });
    let session = Session::new(GRID, spawn, Keymap::default(), FONT_PX, ALPHABET, nowhere());
    let mut session = session.unwrap();
    assert!(session.title().starts_with("opening "));
    let read = |session: &mut Session| !session.title().starts_with("opening ");
    pump_until(&mut session, &shells, "the recording to be read", read);
    (session, shells)
}

#[test]
fn a_session_can_start_with_a_pane_that_plays_and_ends_when_that_is_closed() {
    let dir = TempDir::missing("session-first");
    let file = dir.write("demo.cast", &recording(FOUR));
    let (mut session, shells) = session_playing(&file);
    assert_eq!(session.mode(), Mode::Insert);
    assert!(!session.takes_text());
    assert!(session.title().starts_with(PLAYING));
    assert_eq!(rows_of(&session), ["one", "", "", ""]);
    assert!(notice(&mut session).is_empty());

    // A tab opened beside it has a shell, like any tab.
    pause_at_start(&mut session);
    session.execute(Command::NewTab);
    assert!(session.takes_text());
    type_line(&mut session, "echo shell-8");
    wait_for_line(&mut session, &shells, "shell-8");
    session.execute(Command::CloseTab);
    assert_eq!(session.title(), format!("{PAUSED} 0:00/0:03 demo.cast"));

    // Its one pane closed, there is nothing left to show.
    assert!(!session.is_over());
    press(&mut session, "q");
    assert!(session.is_over());
    close(session);
}

#[test]
fn a_session_that_starts_with_a_file_it_cannot_play_stays_to_say_why() {
    let dir = TempDir::missing("session-first-not");
    let file = dir.write("notes.txt", "just notes\n");
    let (mut session, _shells) = session_playing(&file);
    let said = notice(&mut session);
    assert_eq!(said.len(), 2, "{said:?}");
    assert!(said[0].starts_with("cannot play notes.txt: its first line"));
    assert_eq!(session.title(), "cannot play notes.txt");
    assert!(!session.is_over());
    assert_eq!(session.due(), None);

    // Of the player's keys, none but `q` closes it.
    press(&mut session, "space enter");
    assert!(!session.is_over());
    press(&mut session, "q");
    assert!(session.is_over());
    close(session);
}
