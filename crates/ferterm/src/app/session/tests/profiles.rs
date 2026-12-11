//! Tests of profiles as a session has them: the list that one is chosen
//! from, what a tab and a split are opened with, and what becomes of a
//! pane whose program has ended.

use std::cell::RefCell;
use std::ffi::OsString;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::thread;

use super::modal::{nothing_is_up, patches};
use super::*;
use crate::app::setup::scheme_theme;
use crate::profiles::{Catalog, OnExit, Profile, Run, Serial, Ssh};
use crate::render::Theme;

/// A profile for `cmd.exe` with these arguments.
fn cmd(name: &str, args: &[&str]) -> Profile {
    let args: Vec<OsString> = args.iter().map(OsString::from).collect();
    Profile {
        name: name.to_owned(),
        ..Profile::program("cmd.exe", args)
    }
}

/// The profiles of a config file, and one shell that the machine has.
fn catalog() -> Catalog {
    let own = vec![
        cmd("Quiet", &["/d", "/k", "echo", "quiet-start"]),
        cmd("Loud", &["/d", "/k", "echo", "loud-start"]),
    ];
    Catalog::new(own, Some(|| vec![cmd("Detected", &[])]), OnExit::Auto)
}

fn session_with_profiles() -> (Session, Shells) {
    let (mut session, shells) = session();
    session.set_profiles(catalog());
    (session, shells)
}

fn started_from(shells: &Shells) -> Vec<String> {
    let launched = shells.launched.borrow();
    launched
        .iter()
        .map(|profile| profile.name.clone())
        .collect()
}

fn tabs(session: &mut Session) -> usize {
    session.tab_titles().len()
}

/// What `ssh` is asked of, as a profile that is made of what is typed.
fn connection(user: &str, host: &str, port: Option<u16>) -> Profile {
    let ssh = Ssh {
        user: Some(user.to_owned()),
        port,
        ..Ssh::to(host)
    };
    Profile::connecting(ssh)
}

// The list.

#[test]
fn the_list_of_profiles_has_those_of_the_file_and_then_the_shells_of_the_machine() {
    let (mut session, _shells) = session_with_profiles();
    for mode in ["", "ctrl+shift+space "] {
        press(&mut session, &format!("{mode}ctrl+shift+t"));
        let rows = patches(&mut session);
        assert_eq!(rows[0], "profile:");
        let names = &rows[1..];
        assert!(names[0].starts_with(" Quiet"), "{names:?}");
        assert!(names[1].starts_with(" Loud"), "{names:?}");
        assert!(names[2].starts_with(" Detected"), "{names:?}");
        // What each runs is said beside it.
        assert!(
            names[0].ends_with("cmd.exe /d /k echo quiet-start"),
            "{names:?}"
        );
        press(&mut session, "esc");
        assert!(nothing_is_up(&mut session));
    }
    close(session);
}

#[test]
fn both_chords_and_the_palette_list_the_profiles_in_every_mode() {
    let (mut session, _shells) = session_with_profiles();
    for keys in [
        "ctrl+shift+e",
        "ctrl+shift+space ctrl+shift+t",
        "ctrl+shift+space v ctrl+shift+e",
        "ctrl+shift+p c h o o s e _ p r o f i enter",
    ] {
        press(&mut session, keys);
        assert_eq!(patches(&mut session)[0], "profile:", "{keys}");
        press(&mut session, "esc");
        // Back in the mode the keys were typed in.
        press(&mut session, "ctrl+shift+space");
        press(&mut session, "i");
    }
    close(session);
}

#[test]
fn enter_opens_a_tab_with_the_profile_that_is_selected_and_shows_it() {
    let (mut session, shells) = session_with_profiles();
    assert_eq!(tabs(&mut session), 1);
    press(&mut session, "ctrl+shift+t l o u d enter");
    assert_eq!(tabs(&mut session), 2);
    assert!(nothing_is_up(&mut session));
    assert_eq!(started_from(&shells), ["Loud"]);
    assert_eq!(session.tabs.active(), Some(1));
    assert_eq!(session.mode(), Mode::Insert);

    // What the tab runs is what the profile says.
    wait_for_line(&mut session, &shells, "loud-start");
    assert_eq!(
        pane(&session).profile().map(|p| p.name.as_str()),
        Some("Loud")
    );
    close(session);
}

#[test]
fn a_shell_that_was_found_is_listed_and_opened_like_the_others() {
    let (mut session, shells) = session_with_profiles();
    press(&mut session, "ctrl+shift+t d e t e c t e d enter");
    assert_eq!(started_from(&shells), ["Detected"]);
    assert_eq!(tabs(&mut session), 2);
    close(session);
}

#[test]
fn a_place_typed_opens_a_tab_that_connects_there() {
    let (mut session, shells) = session_with_profiles();
    press(&mut session, "ctrl+shift+t m e @ b u i l d : 2 2 2 2");
    // The list says what Enter does, first.
    let rows = patches(&mut session);
    assert!(rows[1].starts_with(" Connect to me@build:2222"), "{rows:?}");
    press(&mut session, "enter");
    assert_eq!(tabs(&mut session), 2);
    assert!(nothing_is_up(&mut session));
    // A connection is kept when it ends, whatever the code was.
    let launched = shells.launched.borrow().clone();
    assert_eq!(launched, [connection("me", "build", Some(2222))]);
    assert_eq!(launched[0].on_exit, OnExit::Auto);
    assert!(matches!(launched[0].run, Run::Ssh(_)));
    drop(launched);
    close(session);
}

/// A server of Telnet on a port of this machine that says `said` to the
/// first that connects and keeps the connection until that one ends it.
fn telnet_server(said: &'static str) -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    thread::spawn(move || {
        if let Ok((mut stream, _)) = listener.accept() {
            let _ = stream.write_all(said.as_bytes());
            let _ = stream.read_to_end(&mut Vec::new());
        }
    });
    port
}

/// The digits of `number` as keys, which are typed one at a time.
fn digits(number: u16) -> String {
    let spelled: Vec<String> = number.to_string().chars().map(String::from).collect();
    spelled.join(" ")
}

#[test]
fn a_telnet_address_typed_opens_a_tab_that_connects_there_and_shows_what_the_server_sends() {
    let port = telnet_server("welcome to the server\r\n");
    let (mut session, shells) = session_with_profiles();
    let typed = format!(
        "ctrl+shift+t t e l n e t : / / 1 2 7 . 0 . 0 . 1 : {}",
        digits(port)
    );
    press(&mut session, &typed);
    let rows = patches(&mut session);
    assert!(
        rows[1].starts_with(&format!(" Connect to 127.0.0.1:{port}")),
        "{rows:?}"
    );
    press(&mut session, "enter");
    assert_eq!(tabs(&mut session), 2);
    let launched = shells.launched.borrow().clone();
    let [profile] = &launched[..] else {
        panic!("{launched:?}");
    };
    assert!(
        matches!(&profile.run, Run::Telnet(telnet) if telnet.port == port),
        "{profile:?}"
    );
    assert_eq!(profile.name, format!("127.0.0.1:{port}"));
    // The tab is named after where it goes until the other side says another.
    assert!(
        session
            .tab_titles()
            .iter()
            .any(|title| title == &profile.name)
    );
    pump_until(&mut session, &shells, "what the server sends", |session| {
        says(session, "welcome to the server")
    });
    close(session);
}

#[test]
fn a_port_typed_opens_a_tab_that_says_it_is_opening_it_and_that_it_could_not() {
    // No machine has a port with this number, so nothing is opened.
    let (mut session, shells) = session_with_profiles();
    press(&mut session, "ctrl+shift+t c o m 9 9 8 : 9 6 0 0");
    let listed = patches(&mut session);
    assert!(listed[1].starts_with(" Connect to COM998"), "{listed:?}");
    press(&mut session, "enter");
    assert_eq!(tabs(&mut session), 2);
    let launched = shells.launched.borrow().clone();
    let [profile] = &launched[..] else {
        panic!("{launched:?}");
    };
    let Run::Serial(serial) = &profile.run else {
        panic!("{profile:?}");
    };
    assert_eq!((serial.target(), serial.settings.baud), ("COM998", 9600));
    assert_eq!(profile.name, "COM998");
    // A port that is not there ends the pane, which is kept as a
    // connection is, with a line that says why.
    pump_until(
        &mut session,
        &shells,
        "the line that says it is over",
        |session| says(session, "[Port closed. Press any key to reconnect.]"),
    );
    let shown = rows(pane(&session));
    assert!(
        shown
            .iter()
            .any(|row| row.starts_with("Opening COM998 9600 8N1")),
        "{shown:?}"
    );
    assert!(
        shown
            .iter()
            .any(|row| row.starts_with("Cannot open the port: ")),
        "{shown:?}"
    );
    close(session);
}

thread_local! {
    /// The serial ports that the machine has, for the test that is on this
    /// thread.
    static PORTS: RefCell<Vec<&'static str>> = const { RefCell::new(Vec::new()) };
}

/// The profiles of the ports that `PORTS` has, as `profiles::serial_ports`
/// makes them for the real ones.
fn made_up_ports() -> Vec<Profile> {
    let ports = PORTS.with(|ports| ports.borrow().clone());
    let serial = |port: &str| Profile {
        name: format!("Serial {port}"),
        ..Profile::connection(Run::Serial(Serial::on(port)))
    };
    ports.into_iter().map(serial).collect()
}

#[test]
fn the_serial_ports_are_listed_after_the_shells_and_looked_for_each_time_the_list_is_opened() {
    PORTS.with(|ports| *ports.borrow_mut() = vec!["COM7"]);
    let (mut session, shells) = session();
    let own = vec![cmd("Quiet", &[])];
    let catalog = Catalog::new(own, Some(|| vec![cmd("Detected", &[])]), OnExit::Auto)
        .with_ports(made_up_ports);
    session.set_profiles(catalog);
    press(&mut session, "ctrl+shift+t");
    let rows = patches(&mut session);
    // The row that opens the form of a new profile is the last.
    assert_eq!(rows.len(), 5, "{rows:?}");
    assert!(rows[4].starts_with(" New profile"), "{rows:?}");
    assert!(rows[1].starts_with(" Quiet"), "{rows:?}");
    assert!(rows[2].starts_with(" Detected"), "{rows:?}");
    assert!(rows[3].starts_with(" Serial COM7"), "{rows:?}");
    assert!(rows[3].ends_with("serial COM7 115200 8N1"), "{rows:?}");
    press(&mut session, "esc");
    // A port is plugged in.
    PORTS.with(|ports| *ports.borrow_mut() = vec!["COM7", "COM8"]);
    press(&mut session, "ctrl+shift+t");
    let rows = patches(&mut session);
    assert_eq!(rows.len(), 6, "{rows:?}");
    assert!(rows[4].starts_with(" Serial COM8"), "{rows:?}");
    assert!(rows[5].starts_with(" New profile"), "{rows:?}");
    press(&mut session, "esc");
    // And what is typed finds one like any other entry.
    press(&mut session, "ctrl+shift+t s e r i a l space c o m 8");
    let rows = patches(&mut session);
    // The best match first.
    assert!(rows[1].starts_with(" Serial COM8"), "{rows:?}");
    press(&mut session, "esc");
    assert!(shells.launched.borrow().is_empty());
    close(session);
}

#[test]
fn a_connection_made_of_what_is_typed_has_what_a_profile_that_is_not_the_files_has_on_exit() {
    let (mut session, shells) = session();
    let own = Vec::new();
    session.set_profiles(Catalog::new(own, None, OnExit::Reconnect));
    press(&mut session, "ctrl+shift+t b u i l d");
    // Only a host: offered, since no profile is listed for it.
    press(&mut session, "enter");
    let launched = shells.launched.borrow().clone();
    assert_eq!(launched.len(), 1);
    assert_eq!(launched[0].on_exit, OnExit::Reconnect);
    drop(launched);
    close(session);
}

#[test]
fn a_session_that_was_given_no_profiles_lists_none_and_offers_a_place_to_connect_to() {
    let (mut session, shells) = session();
    press(&mut session, "ctrl+shift+t");
    // Nothing is listed, and the list says so.
    let rows = patches(&mut session);
    assert_eq!((rows[0].as_str(), rows.len()), ("profile:", 2));
    press(&mut session, "u @ h");
    let rows = patches(&mut session);
    assert!(rows[1].starts_with(" Connect to u@h"), "{rows:?}");
    press(&mut session, "esc");
    assert!(shells.launched.borrow().is_empty());
    close(session);
}

#[test]
fn a_profile_that_cannot_be_started_is_a_notice_and_nothing_else_changes() {
    let (mut session, shells) = session();
    let broken = Profile {
        name: "Broken".to_owned(),
        ..Profile::program("ferterm-no-such-program.exe", Vec::new())
    };
    session.set_profiles(Catalog::new(vec![broken], None, OnExit::Auto));
    press(&mut session, "ctrl+shift+t enter");
    assert_eq!(tabs(&mut session), 1);
    assert_eq!(started_from(&shells), ["Broken"]);
    let told = notice(&mut session).join(" ");
    assert!(told.contains("ferterm-no-such-program.exe"), "{told}");
    assert_eq!(focused(&mut session), Some(0));
    assert_eq!(session.mode(), Mode::Insert);
    close(session);
}

// What a new pane is started with.

/// A session with one tab open from the profile `name`, which is the tab
/// shown.
fn opened(name: &str) -> (Session, Shells) {
    let (mut session, shells) = session_with_profiles();
    let own = Profile {
        directory: Some(std::env::temp_dir()),
        ..cmd(name, &["/d", "/k"])
    };
    session.launch(&own);
    (session, shells)
}

#[test]
fn a_tab_that_is_new_has_the_shell_that_new_tabs_have_and_not_the_profile_in_front() {
    let (mut session, shells) = opened("Mine");
    assert_eq!(started_from(&shells), ["Mine"]);
    press(&mut session, "ctrl+t");
    assert_eq!(tabs(&mut session), 3);
    // Started as a shell, with no profile to start.
    assert_eq!(started_from(&shells), ["Mine"]);
    assert!(pane(&session).profile().is_none());
    close(session);
}

#[test]
fn a_split_starts_the_profile_of_the_pane_in_its_directory() {
    let (mut session, shells) = opened("Mine");
    session.execute(Command::Split(Right));
    session.execute(Command::Split(Down));
    let launched = shells.launched.borrow().clone();
    assert_eq!(launched.len(), 3);
    for profile in &launched {
        assert_eq!(profile.name, "Mine");
        assert_eq!(profile.directory, Some(std::env::temp_dir()));
        assert_eq!(profile.run, launched[0].run);
    }
    drop(launched);
    assert_eq!(
        pane(&session).profile().map(|p| p.name.as_str()),
        Some("Mine")
    );
    close(session);
}

#[test]
fn a_split_of_a_pane_that_has_no_profile_starts_the_shell_new_tabs_have() {
    let (mut session, shells) = session_with_profiles();
    session.execute(Command::Split(Right));
    assert!(shells.launched.borrow().is_empty());
    assert!(pane(&session).profile().is_none());
    assert_eq!(
        drawn(&mut session)[0],
        format!("{}|{}", "0".repeat(40), "1".repeat(39))
    );
    close(session);
}

#[test]
fn a_split_that_cannot_be_started_says_why() {
    let (mut session, _shells) = opened("Mine");
    // Only the profile of the pane changes, which is what the split starts.
    pane_mut(&mut session)
        .set_profile_for_test(Profile::program("ferterm-no-such-program.exe", Vec::new()));
    session.execute(Command::Split(Right));
    // There is no new pane, and the one there was has the keyboard.
    assert_eq!(focused(&mut session), Some(1));
    assert_eq!(drawn(&mut session)[0], "1".repeat(80));
    let told = notice(&mut session).join(" ");
    assert!(told.contains("ferterm-no-such-program.exe"), "{told}");
    close(session);
}

// duplicate_tab

#[test]
fn a_tab_is_duplicated_with_the_profile_and_the_directory_of_the_focused_pane() {
    let (mut session, shells) = opened("Mine");
    session.execute(Command::Split(Right));
    press(&mut session, "ctrl+shift+d");
    assert_eq!(tabs(&mut session), 3);
    assert_eq!(session.tabs.active(), Some(2));
    let launched = shells.launched.borrow().clone();
    assert_eq!(launched.len(), 3);
    assert_eq!(launched[2], launched[0]);
    drop(launched);
    // A tab of one pane, with the profile.
    assert_eq!(drawn(&mut session)[0], "3".repeat(80));
    assert_eq!(
        pane(&session).profile().map(|p| p.name.as_str()),
        Some("Mine")
    );
    close(session);
}

#[test]
fn a_tab_whose_pane_has_no_profile_is_duplicated_as_a_tab_of_the_usual_shell() {
    let (mut session, shells) = session_with_profiles();
    for keys in ["ctrl+shift+d", "ctrl+shift+space ctrl+shift+d"] {
        press(&mut session, keys);
    }
    assert_eq!(tabs(&mut session), 3);
    assert!(shells.launched.borrow().is_empty());
    close(session);
}

#[test]
fn a_tab_is_duplicated_from_every_mode_and_by_the_palette() {
    let (mut session, _shells) = opened("Mine");
    press(&mut session, "ctrl+shift+space ctrl+shift+d");
    assert_eq!(tabs(&mut session), 3);
    press(&mut session, "ctrl+shift+p d u p l i c a t e enter");
    assert_eq!(tabs(&mut session), 4);
    close(session);
}

// restart_pane

#[test]
fn a_pane_is_started_again_in_place_and_keeps_what_it_showed() {
    let (mut session, shells) = session_with_profiles();
    press(&mut session, "ctrl+shift+t q u i e t enter");
    wait_for_line(&mut session, &shells, "quiet-start");
    let tab = session.tabs.active();
    let before = pane(&session).terminal().lines().end;

    session.execute(Command::RestartPane);
    // The same pane, in the same tab, with the same profile.
    assert_eq!(session.tabs.active(), tab);
    assert_eq!(tabs(&mut session), 2);
    assert_eq!(
        pane(&session).profile().map(|p| p.name.as_str()),
        Some("Quiet")
    );
    assert_eq!(session.mode(), Mode::Insert);
    pump_until(&mut session, &shells, "the second run", |session| {
        let terminal = pane(session).terminal();
        let said = terminal.lines().filter(|&line| {
            let cells = terminal.line(line);
            let text: String = cells.iter().map(|cell| cell.ch).collect();
            text.trim_end() == "quiet-start"
        });
        said.count() == 2
    });
    assert!(pane(&session).terminal().lines().end > before);
    // Nothing was started by the session: it is the pane that started its
    // program again.
    assert_eq!(started_from(&shells), ["Quiet"]);
    close(session);
}

#[test]
fn a_pane_without_a_profile_says_it_has_nothing_to_restart() {
    let (mut session, _shells) = session();
    session.execute(Command::RestartPane);
    let told = notice(&mut session).join(" ");
    assert!(told.contains("no program"), "{told}");
    assert_eq!(tabs(&mut session), 1);
    close(session);
}

// What becomes of a pane whose program has ended.

/// A session with one more tab, started from a profile for a program that
/// exits with `code` at once and is told to do `on_exit` then.
fn ending(code: u32, on_exit: OnExit) -> (Session, Shells) {
    let (mut session, shells) = session();
    let profile = Profile {
        on_exit,
        ..cmd("Ends", &["/d", "/c", "exit", &code.to_string()])
    };
    session.launch(&profile);
    assert_eq!(tabs(&mut session), 2);
    (session, shells)
}

fn kept_line(code: u32) -> String {
    format!("[Process exited with code {code}. Press Enter to restart.]")
}

fn says(session: &Session, line: &str) -> bool {
    rows(pane(session)).iter().any(|row| row == line)
}

#[test]
fn a_pane_whose_profile_says_close_closes_with_its_program() {
    let (mut session, shells) = ending(3, OnExit::Close);
    pump_until(&mut session, &shells, "the tab to close", |session| {
        session.tab_titles().len() == 1
    });
    assert_eq!(focused(&mut session), Some(0));
    close(session);
}

#[test]
fn a_pane_whose_profile_says_keep_stays_with_a_line_and_enter_starts_it_again() {
    let (mut session, shells) = ending(3, OnExit::Keep);
    let line = kept_line(3);
    pump_until(&mut session, &shells, "the line", |session| {
        says(session, &line)
    });
    assert_eq!(tabs(&mut session), 2);
    assert!(!session.is_over());

    // Any other key does nothing, as in a pane that replays.
    for keys in ["x", "space", "esc", "a"] {
        press(&mut session, keys);
    }
    assert!(says(&session, &line));
    assert_eq!(tabs(&mut session), 2);

    // Enter starts it, and it ends in the same way: the line is above the
    // new one.
    press(&mut session, "enter");
    pump_until(
        &mut session,
        &shells,
        "the program to run again",
        |session| {
            let terminal = pane(session).terminal();
            let lines = terminal.lines();
            let held = lines.filter(|&number| {
                let cells = terminal.line(number);
                let text: String = cells.iter().map(|cell| cell.ch).collect();
                text.trim_end() == line
            });
            held.count() == 2
        },
    );
    assert_eq!(tabs(&mut session), 2);
    close(session);
}

#[test]
fn under_auto_a_program_that_ended_well_closes_the_pane_and_one_that_did_not_keeps_it() {
    let (mut session, shells) = ending(0, OnExit::Auto);
    pump_until(&mut session, &shells, "the tab to close", |session| {
        session.tab_titles().len() == 1
    });
    close(session);

    let (mut session, shells) = ending(5, OnExit::Auto);
    let line = kept_line(5);
    pump_until(&mut session, &shells, "the line", |session| {
        says(session, &line)
    });
    assert_eq!(tabs(&mut session), 2);
    close(session);
}

#[test]
fn a_program_that_ends_at_once_is_kept_under_reconnect_and_not_started_in_a_loop() {
    let (mut session, shells) = ending(1, OnExit::Reconnect);
    let line = kept_line(1);
    pump_until(&mut session, &shells, "the line", |session| {
        says(session, &line)
    });
    // It stays at one: the program did not run for long enough to be
    // started again by itself.
    while session.pump(Duration::from_millis(50)) {}
    assert_eq!(
        rows(pane(&session))
            .iter()
            .filter(|row| **row == line)
            .count(),
        1
    );
    close(session);
}

#[test]
fn a_connection_that_ended_is_kept_and_reconnected_by_any_key() {
    // Nothing listens on port 1: `ssh` ends at once with the code it has
    // for that. A machine without `ssh` has nothing to test.
    let (mut session, shells) = session();
    let ssh = Ssh {
        port: Some(1),
        args: vec!["-o".to_owned(), "BatchMode=yes".to_owned()],
        ..Ssh::to("127.0.0.1")
    };
    session.launch(&Profile::connecting(ssh));
    if tabs(&mut session) == 1 {
        eprintln!("this machine has no ssh to start: nothing to test");
        close(session);
        return;
    }
    let reconnect = |session: &Session| -> usize {
        let terminal = pane(session).terminal();
        let said = terminal.lines().filter(|&number| {
            let cells = terminal.line(number);
            let text: String = cells.iter().map(|cell| cell.ch).collect();
            text.contains("Press any key to reconnect.]")
        });
        said.count()
    };
    pump_until(&mut session, &shells, "the connection to fail", |session| {
        reconnect(session) == 1
    });
    assert_eq!(tabs(&mut session), 2);
    press(&mut session, "x");
    pump_until(&mut session, &shells, "another try", |session| {
        reconnect(session) == 2
    });
    close(session);
}

#[test]
fn a_kept_pane_takes_no_text_and_tells_the_window_so() {
    let (mut session, shells) = ending(3, OnExit::Keep);
    let line = kept_line(3);
    pump_until(&mut session, &shells, "the line", |session| {
        says(session, &line)
    });
    assert!(!session.takes_text());
    session.type_text("typed");
    assert!(says(&session, &line));
    // In normal mode it is a pane like another to look over.
    press(&mut session, "ctrl+shift+space");
    press(&mut session, "k");
    assert_eq!(session.mode(), Mode::Normal);
    close(session);
}

#[test]
fn what_the_pane_has_to_say_about_a_start_that_failed_is_shown_as_a_notice() {
    let (mut session, shells) = ending(3, OnExit::Keep);
    let line = kept_line(3);
    pump_until(&mut session, &shells, "the line", |session| {
        says(session, &line)
    });
    // The program cannot be started again: its pane says so, and stays.
    pane_mut(&mut session)
        .set_profile_for_test(Profile::program("ferterm-no-such-program.exe", Vec::new()));
    press(&mut session, "enter");
    let told = notice(&mut session).join(" ");
    assert!(told.contains("ferterm-no-such-program.exe"), "{told}");
    assert!(says(&session, &line));
    assert_eq!(tabs(&mut session), 2);
    close(session);
}

// What a change to the profiles of the file does to the panes that are open.

/// The profiles of `catalog()`, but that "Loud" says it is drawn in
/// `scheme` and whether its tab shows the title that the program sets.
fn catalog_with(scheme: Option<&str>, dynamic_title: bool) -> Catalog {
    let loud = Profile {
        color_scheme: scheme.map(str::to_owned),
        dynamic_title,
        ..cmd("Loud", &["/d", "/k", "echo", "loud-start"])
    };
    let own = vec![cmd("Quiet", &["/d", "/k", "echo", "quiet-start"]), loud];
    Catalog::new(own, None, OnExit::Auto)
}

/// What each open pane is drawn in, by the name of its profile: those of the
/// file's profiles, and the first pane, which was started from none.
fn themes(session: &mut Session) -> Vec<(String, Option<Theme>)> {
    let named = |pane: &mut Pane| {
        let name = pane.profile().map(|profile| profile.name.clone());
        (name.unwrap_or_default(), pane.theme().cloned())
    };
    session.panes.iter_mut().map(named).collect()
}

fn dracula() -> Theme {
    scheme_theme(schemes::find("Dracula").unwrap())
}

#[test]
fn a_pane_that_a_profile_with_a_scheme_started_is_drawn_in_it_while_the_others_are_not() {
    let (mut session, shells) = session_with_profiles();
    press(&mut session, "ctrl+shift+t l o u d enter");
    press(&mut session, "ctrl+shift+t q u i e t enter");
    assert_eq!(started_from(&shells), ["Loud", "Quiet"]);

    session.set_profiles(catalog_with(Some("Dracula"), true));
    // The windows' scheme is the window's, whatever the panes have.
    session.set_color_scheme(schemes::find("Nord").unwrap());
    let found = themes(&mut session);
    assert_eq!(
        found,
        [
            (String::new(), None),
            ("Loud".to_owned(), Some(dracula())),
            ("Quiet".to_owned(), None)
        ]
    );

    // What a draw is given of each pane of the tab in front, which is the one
    // that "Quiet" was opened in.
    let (panes, _) = session.scene(true);
    let shown: Vec<Option<Theme>> = panes.map(|(view, _)| view.theme.cloned()).collect();
    assert_eq!(shown, [None]);
    session.execute(Command::PreviousTab);
    let (panes, _) = session.scene(true);
    let shown: Vec<Option<Theme>> = panes.map(|(view, _)| view.theme.cloned()).collect();
    assert_eq!(shown, [Some(dracula())]);
    close(session);
}

#[test]
fn a_scheme_that_the_file_changes_is_taken_by_the_open_panes_of_the_profile() {
    let (mut session, shells) = session_with_profiles();
    press(&mut session, "ctrl+shift+t l o u d enter");
    assert_eq!(started_from(&shells), ["Loud"]);
    assert_eq!(themes(&mut session)[1], ("Loud".to_owned(), None));
    session.take_changed();

    session.set_profiles(catalog_with(Some("Dracula"), true));
    assert_eq!(themes(&mut session)[1].1, Some(dracula()));
    // A pane made from this one is started with the scheme it has now.
    assert_eq!(
        pane(&session)
            .profile_here()
            .unwrap()
            .color_scheme
            .as_deref(),
        Some("Dracula")
    );
    // The picture of the pane is due again.
    assert!(session.take_changed());

    // Another one is the other, and none is the window's.
    let nord = scheme_theme(schemes::find("Nord").unwrap());
    session.set_profiles(catalog_with(Some("nord"), true));
    assert_eq!(themes(&mut session)[1].1, Some(nord));
    session.set_profiles(catalog_with(None, true));
    assert_eq!(themes(&mut session)[1].1, None);
    assert_eq!(pane(&session).profile().unwrap().color_scheme, None);
    close(session);
}

#[test]
fn a_pane_whose_profile_the_file_has_no_more_is_left_as_it_is() {
    let (mut session, shells) = session_with_profiles();
    press(&mut session, "ctrl+shift+t l o u d enter");
    session.set_profiles(catalog_with(Some("Dracula"), true));
    assert_eq!(themes(&mut session)[1].1, Some(dracula()));

    // The file has other profiles now, or none that is called "Loud".
    let own = vec![cmd("Quiet", &["/d", "/k", "echo", "quiet-start"])];
    session.set_profiles(Catalog::new(own, None, OnExit::Auto));
    assert_eq!(themes(&mut session)[1].1, Some(dracula()));
    // And the first pane, which no profile started, never has one.
    assert_eq!(themes(&mut session)[0], (String::new(), None));
    assert_eq!(started_from(&shells), ["Loud"]);
    close(session);
}

#[test]
fn whether_the_title_of_the_program_shows_follows_the_file_for_the_open_panes_too() {
    let (mut session, shells) = session_with_profiles();
    press(&mut session, "ctrl+shift+t l o u d enter");
    wait_for_line(&mut session, &shells, "loud-start");
    // The program sets a title, which is the tab's.
    print(&mut session, "\x1b]0;building\x07");
    assert_eq!(session.tab_titles()[1], "building");

    session.set_profiles(catalog_with(None, false));
    assert_eq!(session.tab_titles()[1], "Loud");
    session.set_profiles(catalog_with(None, true));
    assert_eq!(session.tab_titles()[1], "building");
    close(session);
}

#[test]
fn a_name_given_to_a_tab_stands_over_the_profile_and_over_the_title_the_program_sets() {
    let (mut session, _shells) = session_with_profiles();
    press(&mut session, "ctrl+shift+t l o u d enter");
    // Before it is named: the profile, and then what the program sets.
    assert_eq!(session.tab_titles()[1], "Loud");
    print(&mut session, "\x1b]0;C:\\Windows\\System32\\cmd.exe\x07");
    assert_eq!(session.tab_titles()[1], "Loud");
    print(&mut session, "\x1b]0;building\x07");
    assert_eq!(session.tab_titles()[1], "building");

    session.execute(Command::RenameTab);
    press(&mut session, "ctrl+u m i n e enter");
    assert_eq!(session.tab_titles()[1], "mine");
    print(&mut session, "\x1b]0;and on\x07");
    assert_eq!(session.tab_titles()[1], "mine");
    session.set_profiles(catalog_with(None, false));
    assert_eq!(session.tab_titles()[1], "mine");

    // An empty name gives the tab back to the profile, which here keeps
    // its name whatever the program sets.
    session.execute(Command::RenameTab);
    press(&mut session, "ctrl+u enter");
    assert_eq!(session.tab_titles()[1], "Loud");
    close(session);
}
