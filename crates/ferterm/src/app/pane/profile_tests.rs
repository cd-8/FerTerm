//! A pane that was started from a profile: what becomes of it when its
//! program has ended, what starting that program again leaves, and what a
//! tab calls it.

use std::ffi::OsString;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};

use ferterm_core::{Key, Mods, Size};

use super::tests::{SCROLLBACK, close, feed, pump_until, rows, screen, scripted};
use super::{Pane, PaneId};
use crate::profiles::{OnExit, Profile, Run, Serial, Ssh, Telnet};
use crate::render::{Rgb, Theme};

const ID: PaneId = PaneId(5);
const SIZE: Size = Size::new(80, 24);
const NO_MODS: Mods = Mods::empty();

/// The line that a pane that is kept says, for a program that exited with
/// `code`.
fn kept_after(code: u32) -> String {
    format!("[Process exited with code {code}. Press Enter to restart.]")
}

/// A profile for `cmd.exe` with these arguments, that is told to do
/// `on_exit` at its end.
fn cmd(args: &[&str], on_exit: OnExit) -> Profile {
    let args: Vec<OsString> = args.iter().map(OsString::from).collect();
    Profile {
        on_exit,
        ..Profile::program("cmd.exe", args)
    }
}

/// A profile for a program that exits with `code` at once.
fn exiting(code: u32, on_exit: OnExit) -> Profile {
    cmd(&["/d", "/c", "exit", &code.to_string()], on_exit)
}

fn started(profile: &Profile) -> (Pane, Receiver<PaneId>) {
    let (sender, wakes) = mpsc::channel();
    let wake = move |id| {
        // The test may be over by the time the program exits.
        let _ = sender.send(id);
    };
    let pane = Pane::launch(ID, profile, SIZE, SCROLLBACK, wake).unwrap();
    (pane, wakes)
}

/// How many lines the pane holds, on its screen and in its scrollback, that
/// say `line` and nothing else.
fn times(pane: &Pane, line: &str) -> usize {
    let terminal = pane.terminal();
    let said = |number: u64| {
        let cells = terminal.line(number);
        let text: String = cells.iter().map(|cell| cell.ch).collect();
        text.trim_end() == line
    };
    terminal.lines().filter(|&number| said(number)).count()
}

/// Everything the pane holds, its screen and what is above it, as text.
fn held(pane: &Pane) -> String {
    let terminal = pane.terminal();
    let lines = terminal.lines().map(|number| {
        let cells = terminal.line(number);
        cells.iter().map(|cell| cell.ch).collect::<String>()
    });
    lines.collect::<Vec<_>>().join("\n")
}

fn wait_for_line(pane: &mut Pane, wakes: &Receiver<PaneId>, line: &str, times_it_says: usize) {
    let what = format!("{times_it_says} of {line:?}");
    pump_until(pane, wakes, &what, |pane| {
        times(pane, line) >= times_it_says
    });
}

// What a pane that was started from a profile remembers.

#[test]
fn a_pane_remembers_its_profile_and_the_directory_it_was_started_in() {
    let dir = std::env::temp_dir();
    let profile = Profile {
        name: "Temp".to_owned(),
        directory: Some(dir.clone()),
        ..cmd(&["/d", "/k"], OnExit::Close)
    };
    let (pane, _wakes) = started(&profile);
    assert_eq!(pane.profile(), Some(&profile));
    assert_eq!(pane.working_directory(), Some(dir.clone()));
    // What a pane made from this one is started with.
    let here = pane.profile_here().unwrap();
    assert_eq!((here.name.as_str(), here.directory), ("Temp", Some(dir)));
    close(pane);

    // A pane that was not started from a profile has neither.
    let (pane, _wakes) = super::tests::spawn(&super::tests::shell("cmd.exe", &[]));
    assert_eq!(pane.profile(), None);
    assert_eq!(pane.working_directory(), None);
    assert_eq!(pane.profile_here(), None);
    close(pane);
}

#[test]
fn the_program_starts_in_the_directory_of_the_profile() {
    let dir = std::env::temp_dir().canonicalize().unwrap();
    let name = dir.file_name().unwrap().to_string_lossy().into_owned();
    let profile = Profile {
        directory: Some(dir),
        ..cmd(&["/d", "/k", "cd"], OnExit::Close)
    };
    let (mut pane, wakes) = started(&profile);
    pump_until(&mut pane, &wakes, "the directory", |pane| {
        screen(pane).to_lowercase().contains(&name.to_lowercase())
    });
    close(pane);
}

// What becomes of a pane whose program has ended.

#[test]
fn a_pane_set_to_close_is_ended_as_soon_as_its_program_is() {
    let (mut pane, wakes) = started(&exiting(3, OnExit::Close));
    pump_until(&mut pane, &wakes, "the end", Pane::has_ended);
    close(pane);
}

#[test]
fn a_pane_set_to_keep_stays_with_a_line_that_says_the_program_ended_and_how() {
    let (mut pane, wakes) = started(&exiting(3, OnExit::Keep));
    wait_for_line(&mut pane, &wakes, &kept_after(3), 1);
    assert!(!pane.has_ended());
    assert!(!pane.takes_text());
    close(pane);
}

#[test]
fn under_auto_a_program_that_ended_well_closes_its_pane_and_one_that_did_not_keeps_it() {
    let (mut pane, wakes) = started(&exiting(0, OnExit::Auto));
    pump_until(&mut pane, &wakes, "the end", Pane::has_ended);
    close(pane);

    let (mut pane, wakes) = started(&exiting(1, OnExit::Auto));
    wait_for_line(&mut pane, &wakes, &kept_after(1), 1);
    assert!(!pane.has_ended());
    close(pane);
}

#[test]
fn a_line_is_started_on_if_the_program_left_the_cursor_in_the_middle_of_one() {
    // What the program prints is what the test says, and it has ended when
    // that is over: nothing is said of a code, as none is known.
    let kept = "[Process exited. Press Enter to restart.]";
    let (mut pane, script, wakes) = scripted(SIZE);
    pane.profile = Some(cmd(&[], OnExit::Keep));
    feed(&mut pane, &script, &wakes, b"unfinished");
    drop(script);
    wait_for_line(&mut pane, &wakes, kept, 1);
    assert_eq!(&rows(&pane)[..2], ["unfinished", kept]);
    close(pane);

    // Where it left the cursor at the start of a line, no blank one is made.
    let (mut pane, script, wakes) = scripted(SIZE);
    pane.profile = Some(cmd(&[], OnExit::Keep));
    feed(&mut pane, &script, &wakes, b"finished\r\n");
    drop(script);
    wait_for_line(&mut pane, &wakes, kept, 1);
    assert_eq!(&rows(&pane)[..2], ["finished", kept]);
    close(pane);
}

#[test]
fn a_program_that_left_the_other_screen_up_has_the_main_one_back_for_the_line() {
    let kept = "[Process exited. Press Enter to restart.]";
    let (mut pane, script, wakes) = scripted(SIZE);
    pane.profile = Some(cmd(&[], OnExit::Keep));
    feed(
        &mut pane,
        &script,
        &wakes,
        b"main\r\n\x1b[?1049h\x1b[Halternate",
    );
    assert!(pane.terminal().is_alternate_screen());
    drop(script);
    wait_for_line(&mut pane, &wakes, kept, 1);
    assert!(!pane.terminal().is_alternate_screen());
    assert_eq!(&rows(&pane)[..2], ["main", kept]);
    close(pane);
}

// Starting again.

#[test]
fn enter_starts_a_kept_pane_again_and_the_other_keys_do_nothing() {
    let (mut pane, wakes) = started(&exiting(3, OnExit::Keep));
    wait_for_line(&mut pane, &wakes, &kept_after(3), 1);

    for key in [Key::Char('x'), Key::Char(' '), Key::Escape, Key::Tab] {
        pane.send_key(key, NO_MODS);
        pane.send_text("typed");
    }
    pane.paste("pasted");
    assert!(!pane.has_ended());
    assert_eq!(times(&pane, &kept_after(3)), 1);

    // The program ran again, and ended the same way: what the pane showed
    // is above what it shows now.
    pane.send_key(Key::Enter, NO_MODS);
    wait_for_line(&mut pane, &wakes, &kept_after(3), 2);
    assert!(!pane.has_ended());
    close(pane);
}

#[test]
fn any_key_starts_a_connection_that_ended_again() {
    // Nothing listens on port 1 of this machine, so that `ssh` ends with
    // the code that it has for a connection that could not be made. The
    // machine may not have `ssh` at all, which is no failing of the pane.
    let ssh = Ssh {
        port: Some(1),
        args: vec!["-o".to_owned(), "BatchMode=yes".to_owned()],
        ..Ssh::to("127.0.0.1")
    };
    let profile = Profile::connecting(ssh);
    assert_eq!(profile.on_exit, OnExit::Auto);
    let (sender, wakes) = mpsc::channel();
    let wake = move |id| {
        let _ = sender.send(id);
    };
    let Ok(mut pane) = Pane::launch(ID, &profile, SIZE, SCROLLBACK, wake) else {
        eprintln!("this machine has no ssh to start: nothing to test");
        return;
    };
    // Kept whatever the code was, and it says how to reconnect.
    let closed = |pane: &Pane| held(pane).matches("Press any key to reconnect.]").count();
    pump_until(&mut pane, &wakes, "the connection to fail", |pane| {
        closed(pane) == 1
    });
    assert!(!pane.has_ended());

    // Another try, which fails in the same way, below the first.
    pane.send_key(Key::Char('x'), NO_MODS);
    pump_until(&mut pane, &wakes, "another try", |pane| closed(pane) == 2);
    close(pane);
}

#[test]
fn a_program_that_ends_at_once_is_kept_and_not_started_again_under_reconnect() {
    let (mut pane, wakes) = started(&exiting(3, OnExit::Reconnect));
    wait_for_line(&mut pane, &wakes, &kept_after(3), 1);
    // It was not started again meanwhile: the line would be there twice.
    while pane.pump(std::time::Duration::from_millis(50)) {}
    assert_eq!(times(&pane, &kept_after(3)), 1);
    assert!(!pane.has_ended());
    close(pane);
}

#[test]
fn restarting_keeps_what_the_pane_showed_and_starts_the_program_again() {
    let profile = cmd(&["/d", "/k", "echo", "marker-one"], OnExit::Close);
    let (mut pane, wakes) = started(&profile);
    wait_for_line(&mut pane, &wakes, "marker-one", 1);
    let before = pane.terminal().lines();

    assert_eq!(pane.restart(), Ok(()));
    // The first run's output is still there, above that of the second.
    assert!(times(&pane, "marker-one") >= 1);
    wait_for_line(&mut pane, &wakes, "marker-one", 2);
    assert!(pane.terminal().lines().end > before.end);
    assert!(!pane.has_ended());
    close(pane);
}

#[test]
fn a_pane_that_was_not_started_from_a_profile_has_nothing_to_restart() {
    let (mut pane, _wakes) = super::tests::spawn(&super::tests::shell("cmd.exe", &[]));
    let why = pane.restart().unwrap_err();
    assert!(why.contains("no program"), "{why}");
    close(pane);
}

#[test]
fn a_program_that_cannot_be_started_again_leaves_the_pane_as_it_is() {
    let profile = cmd(&["/d", "/k", "echo", "marker-two"], OnExit::Close);
    let (mut pane, wakes) = started(&profile);
    wait_for_line(&mut pane, &wakes, "marker-two", 1);

    // Only what the pane is started from can change: the pane's own copy.
    pane.profile = Some(Profile {
        run: Run::Program {
            program: "ferterm-no-such-program.exe".into(),
            args: Vec::new(),
        },
        ..profile
    });
    let why = pane.restart().unwrap_err();
    assert!(why.contains("ferterm-no-such-program.exe"), "{why}");
    assert_eq!(times(&pane, "marker-two"), 1);
    assert!(!pane.has_ended());
    close(pane);
}

// Running another profile in place of the program.

#[test]
fn switching_runs_the_other_profile_in_place_and_keeps_what_the_pane_showed() {
    let first = cmd(&["/d", "/k", "echo", "marker-first"], OnExit::Close);
    let (mut pane, wakes) = started(&first);
    wait_for_line(&mut pane, &wakes, "marker-first", 1);
    let before = pane.terminal().lines();

    let second = Profile {
        name: "Second".to_owned(),
        ..cmd(&["/d", "/k", "echo", "marker-second"], OnExit::Keep)
    };
    assert_eq!(pane.switch_to(&second), Ok(()));
    assert_eq!(pane.profile(), Some(&second));
    wait_for_line(&mut pane, &wakes, "marker-second", 1);
    // What the first program printed is still there, above.
    assert_eq!(times(&pane, "marker-first"), 1);
    assert!(pane.terminal().lines().end > before.end);
    assert!(!pane.has_ended());

    // From then on it is a pane of the second: that is what it starts again,
    // and what a pane made from it is started with.
    assert_eq!(pane.restart(), Ok(()));
    wait_for_line(&mut pane, &wakes, "marker-second", 2);
    assert_eq!(times(&pane, "marker-first"), 1);
    assert_eq!(pane.profile_here().unwrap().name, "Second");
    close(pane);
}

#[test]
fn switching_starts_the_other_program_in_the_folder_the_pane_is_in() {
    let first = cmd(&["/d", "/k"], OnExit::Close);
    let (mut pane, wakes) = started(&first);
    let dir = std::env::temp_dir().canonicalize().unwrap();
    let name = dir.file_name().unwrap().to_string_lossy().to_lowercase();
    // The pane says that it is in the folder, where its profile has none.
    pane.directory = Some(dir.clone());
    let second = cmd(&["/d", "/k", "cd"], OnExit::Close);
    assert_eq!(pane.switch_to(&second), Ok(()));
    assert_eq!(pane.working_directory(), Some(dir));
    pump_until(&mut pane, &wakes, "the directory", |pane| {
        screen(pane).to_lowercase().contains(&name)
    });
    close(pane);
}

#[test]
fn a_profile_that_cannot_be_started_leaves_the_pane_with_the_program_it_had() {
    let first = cmd(&["/d", "/k", "echo", "marker-kept"], OnExit::Close);
    let (mut pane, wakes) = started(&first);
    wait_for_line(&mut pane, &wakes, "marker-kept", 1);
    let broken = Profile {
        name: "Broken".to_owned(),
        ..Profile::program("ferterm-no-such-program.exe", Vec::new())
    };
    let why = pane.switch_to(&broken).unwrap_err();
    assert!(why.contains("ferterm-no-such-program.exe"), "{why}");
    assert_eq!(pane.profile(), Some(&first));
    assert_eq!(times(&pane, "marker-kept"), 1);
    assert!(!pane.has_ended());
    close(pane);
}

#[test]
fn a_pane_that_plays_a_recording_has_no_program_to_switch() {
    let file = std::env::temp_dir().join("ferterm-switch-recording.cast");
    std::fs::write(
        &file,
        format!("{}{}", super::tests::HEADER, super::tests::FOUR),
    )
    .unwrap();
    let (sender, _wakes) = mpsc::channel();
    let wake = move |id| {
        let _ = sender.send(id);
    };
    let mut pane = Pane::replay(ID, &file, SIZE, SCROLLBACK, wake);
    let why = pane.switch_to(&cmd(&[], OnExit::Close)).unwrap_err();
    assert!(why.contains("recording"), "{why}");
    close(pane);
    let _ = std::fs::remove_file(&file);
}

#[test]
fn what_a_pane_that_is_kept_says_names_the_code_in_the_way_windows_gives_it() {
    let program = Run::Program {
        program: "cmd.exe".into(),
        args: Vec::new(),
    };
    let ssh = Run::Ssh(Ssh::to("host"));
    assert_eq!(
        super::ended(&program, Some(3)),
        "[Process exited with code 3. Press Enter to restart.]"
    );
    assert_eq!(
        super::ended(&program, Some(0xC000_013A)),
        "[Process exited with code 0xC000013A. Press Enter to restart.]"
    );
    assert_eq!(
        super::ended(&ssh, Some(255)),
        "[Connection closed with code 255. Press any key to reconnect.]"
    );
    assert_eq!(
        super::ended(&program, None),
        "[Process exited. Press Enter to restart.]"
    );
}

#[test]
fn what_a_pane_that_is_kept_says_of_a_connection_or_a_port_that_is_over_is_that_it_is_closed() {
    let telnet = Run::Telnet(Telnet::to("host"));
    let serial = Run::Serial(Serial::on("COM3"));
    assert_eq!(
        super::ended(&telnet, None),
        "[Connection closed. Press any key to reconnect.]"
    );
    assert_eq!(
        super::ended(&serial, None),
        "[Port closed. Press any key to reconnect.]"
    );
}

// The directory.

#[test]
fn a_path_that_a_program_says_is_a_path_of_this_machine_or_it_is_none() {
    use super::local_path;
    use std::path::PathBuf;
    // OSC 7 has the path of a URL, with a slash before the drive.
    assert_eq!(
        local_path("/C:/Users/me"),
        Some(PathBuf::from("C:/Users/me"))
    );
    assert_eq!(local_path("/c:/"), Some(PathBuf::from("c:/")));
    // OSC 9;9 has it as it is.
    assert_eq!(
        local_path(r"C:\Users\me"),
        Some(PathBuf::from(r"C:\Users\me"))
    );
    assert_eq!(
        local_path(r"\\server\share\dir"),
        Some(PathBuf::from(r"\\server\share\dir"))
    );
    // A shell in WSL, a path that is not whole, and nothing.
    for said in ["/home/me", "/", "relative/dir", "C:", "C:dir", ""] {
        assert_eq!(local_path(said), None, "{said:?}");
    }
}

#[test]
fn a_pane_is_where_its_program_says_it_is_if_that_is_a_folder_and_else_where_it_started() {
    let kept = "[Process exited. Press Enter to restart.]";
    let started_in = std::env::temp_dir();
    let profile = Profile {
        directory: Some(started_in.clone()),
        ..cmd(&[], OnExit::Keep)
    };
    let (mut pane, script, wakes) = scripted(SIZE);
    pane.profile = Some(profile);
    pane.directory = Some(started_in.clone());
    assert_eq!(pane.working_directory(), Some(started_in.clone()));

    // By OSC 7, which the shells of Unix and PowerShell prompts write.
    feed(
        &mut pane,
        &script,
        &wakes,
        b"\x1b]7;file://pc/C:/Windows\x07",
    );
    assert_eq!(pane.working_directory(), Some(PathBuf::from("C:/Windows")));
    // By OSC 9;9, in the quotes that some prompts put it in.
    feed(
        &mut pane,
        &script,
        &wakes,
        b"\x1b]9;9;\"C:\\Windows\\System32\"\x07",
    );
    assert_eq!(
        pane.working_directory(),
        Some(PathBuf::from(r"C:\Windows\System32"))
    );
    // And what a pane made from this one is started in.
    let here = pane.profile_here().unwrap();
    assert_eq!(here.directory, Some(PathBuf::from(r"C:\Windows\System32")));

    // A folder that is not there, and a path of another system, are not
    // places to start a program in.
    feed(
        &mut pane,
        &script,
        &wakes,
        b"\x1b]7;file://pc/C:/ferterm-no-such-folder\x07",
    );
    assert_eq!(pane.working_directory(), Some(started_in.clone()));
    feed(&mut pane, &script, &wakes, b"\x1b]7;file://pc/home/me\x07");
    assert_eq!(pane.working_directory(), Some(started_in));
    drop(script);
    wait_for_line(&mut pane, &wakes, kept, 1);
    close(pane);
}

// What a tab calls a pane that was started from a profile.

/// What a tab calls `pane` now.
fn called(pane: &Pane) -> String {
    let mut title = String::new();
    pane.title(&mut title);
    title
}

/// A profile that runs `program` and is called `name`.
fn named(name: &str, program: &str) -> Profile {
    Profile {
        name: name.to_owned(),
        ..Profile::program(program, Vec::new())
    }
}

/// The path that a console reports for `powershell.exe` before it sets a
/// title of its own.
const POWERSHELL_PATH: &str = r"C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe";

/// Has `pane` be told by its program that it is called `title`.
fn set_title(
    pane: &mut Pane,
    script: &mpsc::Sender<Vec<u8>>,
    wakes: &Receiver<PaneId>,
    title: &str,
) {
    feed(
        pane,
        script,
        wakes,
        format!("\x1b]0;{title}\x07").as_bytes(),
    );
}

#[test]
fn a_pane_is_called_after_its_profile_while_its_title_is_the_path_of_its_program() {
    let (mut pane, script, wakes) = scripted(SIZE);
    pane.set_profile_for_test(named("Windows PowerShell", "powershell.exe"));
    assert_eq!(called(&pane), "Windows PowerShell");

    // What the console says first is no name for a tab.
    set_title(&mut pane, &script, &wakes, POWERSHELL_PATH);
    assert_eq!(called(&pane), "Windows PowerShell");
    set_title(&mut pane, &script, &wakes, "powershell.exe");
    assert_eq!(called(&pane), "Windows PowerShell");

    // What the program sets is a name, from then on.
    set_title(&mut pane, &script, &wakes, "build: cargo test");
    assert_eq!(called(&pane), "build: cargo test");
    // And the profile's name is back with the path.
    set_title(&mut pane, &script, &wakes, POWERSHELL_PATH);
    assert_eq!(called(&pane), "Windows PowerShell");
    drop(script);
    close(pane);
}

#[test]
fn a_profile_that_keeps_its_name_keeps_it_whatever_the_program_sets() {
    let (mut pane, script, wakes) = scripted(SIZE);
    let profile = Profile {
        dynamic_title: false,
        ..named("Ubuntu", "wsl.exe")
    };
    pane.set_profile_for_test(profile);
    for title in [
        "C:\\Windows\\System32\\wsl.exe",
        "me@host: ~",
        "vim notes.txt",
    ] {
        set_title(&mut pane, &script, &wakes, title);
        assert_eq!(called(&pane), "Ubuntu", "{title}");
    }
    drop(script);
    close(pane);
}

#[test]
fn a_connection_is_called_after_its_profile_until_the_host_sets_a_title() {
    let (mut pane, script, wakes) = scripted(SIZE);
    let ssh = Profile {
        name: "Work".to_owned(),
        ..Profile::connecting(Ssh::to("build.example.com"))
    };
    pane.set_profile_for_test(ssh);
    set_title(
        &mut pane,
        &script,
        &wakes,
        r"C:\Windows\System32\OpenSSH\ssh.exe",
    );
    assert_eq!(called(&pane), "Work");
    set_title(&mut pane, &script, &wakes, "me@build: ~/src");
    assert_eq!(called(&pane), "me@build: ~/src");

    // A connection that is typed in is called user@host, and the same goes.
    let typed = Profile::connecting(Ssh {
        user: Some("me".into()),
        ..Ssh::to("host")
    });
    assert_eq!(typed.name, "me@host");
    pane.set_profile_for_test(typed);
    set_title(&mut pane, &script, &wakes, "ssh.exe");
    assert_eq!(called(&pane), "me@host");
    drop(script);
    close(pane);
}

#[test]
fn a_profile_with_no_name_is_called_after_its_program() {
    let (mut pane, script, wakes) = scripted(SIZE);
    pane.set_profile_for_test(named("", "powershell.exe"));
    // The path is no name, and the pane is called what the program is known
    // by until it sets a title of its own.
    set_title(&mut pane, &script, &wakes, POWERSHELL_PATH);
    assert_eq!(called(&pane), "Windows PowerShell");
    set_title(&mut pane, &script, &wakes, "in the middle of something");
    assert_eq!(called(&pane), "in the middle of something");

    // Without a name to keep, a profile that keeps its name keeps nothing.
    let profile = Profile {
        dynamic_title: false,
        ..named("", "powershell.exe")
    };
    pane.set_profile_for_test(profile);
    assert_eq!(called(&pane), "in the middle of something");
    drop(script);
    close(pane);
}

#[test]
fn a_pane_that_was_not_started_from_a_profile_is_called_what_its_program_sets() {
    let (mut pane, script, wakes) = scripted(SIZE);
    assert_eq!(called(&pane), "FerTerm");
    set_title(&mut pane, &script, &wakes, POWERSHELL_PATH);
    assert_eq!(called(&pane), POWERSHELL_PATH);
    drop(script);
    close(pane);
}

// What a pane follows of its profile once the file says something else.

#[test]
fn a_pane_follows_the_scheme_and_the_title_its_profile_has_in_the_file_now() {
    let (mut pane, script, _wakes) = scripted(SIZE);
    pane.set_profile_for_test(named("Work", "cmd.exe"));
    assert_eq!(pane.theme(), None);
    pane.take_changed();

    let colours = Theme {
        foreground: Rgb(1, 2, 3),
        ..Theme::default()
    };
    let now = Profile {
        color_scheme: Some("Dracula".to_owned()),
        dynamic_title: false,
        // Not what a pane follows: what it was started with stays.
        directory: Some(PathBuf::from("elsewhere")),
        ..named("Work", "cmd.exe")
    };
    assert!(pane.restyle(&now, Some(colours.clone())));
    assert_eq!(pane.theme(), Some(&colours));
    let kept = pane.profile().unwrap();
    assert_eq!(kept.color_scheme.as_deref(), Some("Dracula"));
    assert!(!kept.dynamic_title);
    assert_eq!(kept.directory, None);
    // The picture of it is due again, and a pane made from this one has
    // the scheme.
    assert!(pane.take_changed());
    assert_eq!(
        pane.profile_here().unwrap().color_scheme.as_deref(),
        Some("Dracula")
    );

    // The same again is no change.
    assert!(!pane.restyle(&now, Some(colours)));
    assert!(!pane.take_changed());
    drop(script);
    close(pane);
}

#[test]
fn a_pane_that_no_profile_started_follows_none() {
    let (mut pane, script, _wakes) = scripted(SIZE);
    let now = Profile {
        color_scheme: Some("Dracula".to_owned()),
        ..named("Work", "cmd.exe")
    };
    assert!(!pane.restyle(&now, Some(Theme::default())));
    assert_eq!(pane.theme(), None);
    assert!(pane.profile().is_none());
    drop(script);
    close(pane);
}

// A shell that says where it is, because it was started so.

/// The Git Bash of this machine, if it has one where it is put by default.
fn git_bash() -> Option<PathBuf> {
    let program = PathBuf::from(r"C:\Program Files\Git\bin\bash.exe");
    program.is_file().then_some(program)
}

/// A new folder with a space and a letter in its name that is not ASCII, for
/// a shell to go to.
fn folder_to_go_to(of: &str) -> PathBuf {
    let name = format!("ferterm {of} \u{e9} {}", std::process::id());
    let folder = std::env::temp_dir().join(name);
    std::fs::create_dir_all(&folder).unwrap();
    folder.canonicalize().unwrap()
}

/// Types `line` in the pane and Enter after it.
fn type_line(pane: &mut Pane, line: &str) {
    pane.send_text(line);
    pane.send_key(Key::Enter, NO_MODS);
}

/// Starts `profile`, has it go to a folder by what `go` makes of its path,
/// and checks that the pane knows.
fn check_it_says_where_it_is(of: &str, profile: &Profile, go: impl Fn(&str) -> String) {
    let start = std::env::temp_dir();
    let profile = Profile {
        directory: Some(start.clone()),
        ..profile.clone()
    };
    let folder = folder_to_go_to(of);
    let path = folder.to_string_lossy().replace(r"\\?\", "");
    let is_in = |pane: &Pane, folder: &std::path::Path| {
        let at = pane.working_directory().and_then(|at| at.canonicalize().ok());
        at.as_deref() == Some(folder)
    };
    let (mut pane, wakes) = started(&profile);
    let said = |pane: &Pane| pane.terminal().working_directory().is_some();
    pump_until(&mut pane, &wakes, "the first prompt", said);
    assert!(is_in(&pane, &start.canonicalize().unwrap()));
    type_line(&mut pane, &go(&path));
    pump_until(&mut pane, &wakes, "the folder", |pane| is_in(pane, &folder));
    // Nothing of it is to be seen.
    let shown = held(&pane);
    assert!(!shown.contains("9;9") && !shown.contains("PROMPT_COMMAND"), "{shown}");
    drop(pane);
    let _ = std::fs::remove_dir(&folder);
}

#[test]
fn powershell_says_where_it_is() {
    let args = ["-NoLogo", "-NoProfile"].map(OsString::from).to_vec();
    let profile = Profile::program("powershell.exe", args);
    check_it_says_where_it_is("powershell", &profile, |path| {
        format!("Set-Location '{path}'")
    });
}

#[test]
fn git_bash_says_where_it_is() {
    let Some(program) = git_bash() else {
        return;
    };
    let args = ["--login", "-i"].map(OsString::from).to_vec();
    let profile = Profile::program(program, args);
    check_it_says_where_it_is("bash", &profile, |path| format!("cd '{path}'"));
}

#[test]
fn a_prompt_of_the_users_own_is_kept_and_sees_how_the_last_command_went() {
    let args = ["-NoLogo", "-NoProfile"].map(OsString::from).to_vec();
    let (mut pane, wakes) = started(&Profile::program("powershell.exe", args));
    let said = |pane: &Pane| pane.terminal().working_directory().is_some();
    pump_until(&mut pane, &wakes, "the first prompt", said);
    // As a profile would have defined it: the one that FerTerm puts around it
    // is made again, by the same command, which is in the command line.
    type_line(
        &mut pane,
        "function prompt { 'own-' + $? + '> ' }; $c = [Environment]::GetCommandLineArgs(); iex $c[-1]",
    );
    wait_for_line(&mut pane, &wakes, "own-True>", 1);
    type_line(&mut pane, "cmd /c exit 7");
    wait_for_line(&mut pane, &wakes, "own-False>", 1);
    type_line(&mut pane, "'code ' + $LASTEXITCODE");
    wait_for_line(&mut pane, &wakes, "code 7", 1);
}
