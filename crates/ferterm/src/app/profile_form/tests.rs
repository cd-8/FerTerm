use ferterm_core::{Cell, Key, Mods, Size, Terminal};

use super::*;
use crate::app::frame::{HighlightKind, Overlay};
use crate::app::modal::Modal;
use crate::config::{Kind, OnExit};
use crate::profiles::quick_connect;

const NO_MODS: Mods = Mods::empty();

/// The default of `[shell]`'s `on_exit`, for the profiles that say nothing.
const SHELL_EXIT: profiles::OnExit = profiles::OnExit::Auto;

// What a profile of each kind is, with every key that the kind has set.

fn local() -> config::Profile {
    let profile = config::Profile {
        name: "Build shell".to_owned(),
        group: Some("Work".to_owned()),
        kind: Kind::Program,
        program: Some("pwsh.exe".to_owned()),
        args: [
            "-NoLogo",
            "-File",
            "C:\\My Scripts\\build.ps1",
            "say \"hi\"",
        ]
        .map(str::to_owned)
        .to_vec(),
        directory: Some("C:\\work".to_owned()),
        env: vec![("RUST_LOG".to_owned(), "debug".to_owned())],
        tab_color: Some([0x02, 0x75, 0xd8]),
        color_scheme: Some("Campbell".to_owned()),
        dynamic_title: Some(false),
        on_exit: Some(OnExit::Keep),
        ..config::Profile::default()
    };
    with_script(profile, &[("$", "ls\r", false)])
}

fn ssh() -> config::Profile {
    let mut profile = config::Profile {
        name: "Build server".to_owned(),
        group: Some("Work".to_owned()),
        kind: Kind::Ssh,
        args: ["-o", "StrictHostKeyChecking=ask", "-v"]
            .map(str::to_owned)
            .to_vec(),
        directory: Some("C:\\work".to_owned()),
        env: vec![("TERM".to_owned(), "xterm-256color".to_owned())],
        tab_color: Some([0x12, 0xab, 0xef]),
        dynamic_title: Some(false),
        on_exit: Some(OnExit::Reconnect),
        ..config::Profile::default()
    };
    let connection = &mut profile.ssh;
    connection.host = "build.example.com".to_owned();
    connection.port = Some(2222);
    connection.user = Some("me".to_owned());
    connection.identity_file = Some("C:\\Users\\me\\.ssh\\id_ed25519".to_owned());
    connection.jump_host = Some("jump@gate.example.com".to_owned());
    connection.local_forwards = vec!["8080:localhost:80".to_owned(), "5432:db:5432".to_owned()];
    connection.remote_forwards = vec!["9000:localhost:9000".to_owned()];
    connection.dynamic_forwards = vec!["1080".to_owned()];
    connection.agent_forwarding = true;
    connection.x11 = true;
    connection.keepalive = Some(30);
    with_script(
        profile,
        &[("assword", "secret\r", true), ("$", "tmux\r", false)],
    )
}

fn telnet() -> config::Profile {
    let mut profile = config::Profile {
        name: "Switch".to_owned(),
        kind: Kind::Telnet,
        on_exit: Some(OnExit::Close),
        ..config::Profile::default()
    };
    profile.ssh.host = "switch.example.com".to_owned();
    profile.ssh.port = Some(2323);
    profile
}

fn serial() -> config::Profile {
    config::Profile {
        name: "Router console".to_owned(),
        group: Some("Lab".to_owned()),
        kind: Kind::Serial,
        tab_color: Some([0xd9, 0x53, 0x4f]),
        serial: config::Serial {
            port: "COM3".to_owned(),
            baud: Some(9600),
            frame: Some("7E2".to_owned()),
            flow_control: Some("rtscts".to_owned()),
            input_newline: Some("crlf".to_owned()),
            output_newline: Some("lf_to_crlf".to_owned()),
            local_echo: true,
            hex_output: true,
            ..config::Serial::default()
        },
        ..config::Profile::default()
    }
}

/// A profile of each kind that has nothing set that it need not have.
fn bare(kind: Kind) -> config::Profile {
    let mut profile = config::Profile {
        name: "Bare".to_owned(),
        kind,
        ..config::Profile::default()
    };
    match kind {
        Kind::Program => profile.program = Some("cmd.exe".to_owned()),
        Kind::Ssh | Kind::Telnet => profile.ssh.host = "host".to_owned(),
        Kind::Serial => profile.serial.port = "COM1".to_owned(),
    }
    profile
}

/// `profile` with a login script of these steps: what to wait for, what to
/// send, and whether the step may never come.
fn with_script(mut profile: config::Profile, steps: &[(&str, &str, bool)]) -> config::Profile {
    profile
        .login_script
        .resize_with(steps.len(), Default::default);
    for (made, (expect, send, optional)) in profile.login_script.iter_mut().zip(steps) {
        made.expect = (*expect).to_owned();
        made.send = (*send).to_owned();
        made.optional = *optional;
    }
    profile
}

const KINDS: [Kind; 4] = [Kind::Program, Kind::Ssh, Kind::Telnet, Kind::Serial];

// Driving the form as a user does.

fn press(filling: &mut Filling, key: Key) -> Outcome {
    filling.key(key, NO_MODS)
}

fn type_keys(filling: &mut Filling, text: &str) {
    for c in text.chars() {
        assert_eq!(press(filling, Key::Char(c)), Outcome::Stay, "`{c}`");
    }
}

/// What the form shows in a pane that is high enough to show it all: the
/// rows as text, and which of them has the focus.
fn shown(filling: &mut Filling) -> (Vec<String>, Option<usize>) {
    let mut overlay = Overlay::default();
    filling.overlay(&Terminal::new(Size::new(100, 60)), &mut overlay);
    let mut rows = Vec::new();
    while let Some((_, cells)) = overlay.patches.on_row(rows.len() as u16).next() {
        let text: String = cells.iter().map(|cell: &Cell| cell.ch).collect();
        rows.push(text.trim_end().to_owned());
    }
    let focused = overlay
        .highlights
        .iter()
        .find(|run| run.kind == HighlightKind::Chosen)
        .map(|run| usize::from(run.row));
    (rows, focused)
}

/// Every row of the form, in one text.
fn said(filling: &mut Filling) -> String {
    shown(filling).0.join("\n")
}

/// Moves the focus to the field that is called `label`.
fn focus(filling: &mut Filling, label: &str) {
    for _ in 0..40 {
        let (rows, focused) = shown(filling);
        let row = focused.map(|row| rows[row].trim_start());
        let at_label = row.is_some_and(|row| {
            row.strip_prefix(label)
                .is_some_and(|rest| rest.is_empty() || rest.starts_with(' '))
        });
        if at_label {
            return;
        }
        press(filling, Key::Tab);
    }
    panic!("no field {label:?} in\n{}", said(filling));
}

/// Types `text` in the field that is called `label`, in the place of what it
/// holds.
fn fill(filling: &mut Filling, label: &str, text: &str) {
    focus(filling, label);
    filling.key(Key::Char('u'), Mods::CTRL);
    type_keys(filling, text);
}

/// Goes through the words of the choice that is called `label`, which has the
/// key `key`, until it is on `word`.
fn choose(filling: &mut Filling, label: &str, key: &str, word: &str) {
    focus(filling, label);
    for _ in 0..8 {
        if filling.fields().word(key) == word {
            return;
        }
        press(filling, Key::Right);
    }
    panic!("no word {word:?} in the choice {label:?}");
}

fn flip(filling: &mut Filling, label: &str) {
    focus(filling, label);
    press(filling, Key::Char(' '));
}

/// The profile that the form comes to, if it comes to one.
fn comes_to(filling: &mut Filling) -> config::Profile {
    match press(filling, Key::Enter) {
        Outcome::SaveProfile { profile, .. } => *profile,
        other => panic!("{other:?}:\n{}", said(filling)),
    }
}

/// What is wrong, as the form says it, when Enter does not come to a profile.
fn refused(filling: &mut Filling) -> String {
    assert_eq!(press(filling, Key::Enter), Outcome::Stay);
    said(filling)
}

fn opened(profile: &config::Profile) -> Filling {
    open(profile, Some(&profile.name), &[])
}

// A profile is the same after the form.

#[test]
fn a_profile_of_every_kind_is_the_same_after_the_form_has_been_pressed_to_save() {
    for profile in [local(), ssh(), telnet(), serial()] {
        assert_eq!(comes_to(&mut opened(&profile)), profile, "{}", profile.name);
    }
}

#[test]
fn a_profile_with_nothing_set_that_the_kind_need_not_have_is_the_same_after_the_form() {
    for kind in KINDS {
        let profile = bare(kind);
        assert_eq!(comes_to(&mut opened(&profile)), profile, "{kind:?}");
    }
}

#[test]
fn the_form_of_a_profile_saves_it_in_the_place_of_the_one_it_was_opened_on() {
    let outcome = press(&mut opened(&ssh()), Key::Enter);
    let Outcome::SaveProfile { replacing, profile } = outcome else {
        panic!("{outcome:?}");
    };
    assert_eq!(replacing.as_deref(), Some("Build server"));
    assert_eq!(*profile, ssh());
    // And a new one replaces none.
    let mut form = open(&new_profile(), None, &[]);
    type_keys(&mut form, "Fresh");
    type_keys_in(&mut form, "Host", "fresh.example.com");
    let outcome = press(&mut form, Key::Enter);
    let Outcome::SaveProfile { replacing, profile } = outcome else {
        panic!("{outcome:?}");
    };
    assert_eq!(replacing, None);
    assert_eq!(profile.name, "Fresh");
}

fn type_keys_in(filling: &mut Filling, label: &str, text: &str) {
    fill(filling, label, text);
}

#[test]
fn a_new_profile_is_an_ssh_connection_and_has_its_name_in_focus() {
    let mut form = open(&new_profile(), None, &[]);
    assert_eq!(form.fields().word("type"), "SSH");
    let (rows, focused) = shown(&mut form);
    assert_eq!(
        rows[0].split_whitespace().take(2).collect::<Vec<_>>(),
        ["New", "profile"]
    );
    assert!(
        rows[focused.unwrap()].trim_start().starts_with("Name"),
        "{rows:?}"
    );
    assert!(form.takes_text());
}

#[test]
fn the_form_of_a_profile_that_is_changed_says_which_one() {
    let (rows, _) = shown(&mut opened(&ssh()));
    assert!(rows[0].contains("Edit profile Build server"), "{rows:?}");
}

#[test]
fn the_fields_shown_are_those_of_the_type_chosen() {
    let mut form = open(&new_profile(), None, &[]);
    let ssh_rows = said(&mut form);
    for label in [
        "Host",
        "Port",
        "User",
        "Identity file",
        "Jump host",
        "Local forwards",
    ] {
        assert!(ssh_rows.contains(label), "{label}");
    }
    for label in ["Agent forwarding", "X11", "Keepalive", "More ssh arguments"] {
        assert!(ssh_rows.contains(label), "{label}");
    }
    assert!(!ssh_rows.contains("Program"));
    assert!(!ssh_rows.contains("Baud"));

    choose(&mut form, "Type", "type", "Local");
    let rows = said(&mut form);
    for label in ["Program", "Arguments", "Folder"] {
        assert!(rows.contains(label), "{label}");
    }
    assert!(!rows.contains("Host"));

    choose(&mut form, "Type", "type", "Telnet");
    let rows = said(&mut form);
    assert!(rows.contains("Host") && rows.contains("Port"));
    assert!(!rows.contains("User") && !rows.contains("Program"));

    choose(&mut form, "Type", "type", "Serial");
    let rows = said(&mut form);
    for label in [
        "Baud",
        "Frame",
        "Flow control",
        "Newline sent",
        "Newline shown",
        "Local echo",
        "Hex output",
    ] {
        assert!(rows.contains(label), "{label}");
    }
    assert!(!rows.contains("Host"));
}

#[test]
fn the_fields_of_every_kind_end_with_the_colour_of_the_tab_the_scheme_and_what_happens_on_exit() {
    for kind in KINDS {
        let rows = said(&mut opened(&bare(kind)));
        for label in [
            "Type",
            "Name",
            "Group",
            "Tab colour",
            "Colour scheme",
            "On exit",
        ] {
            assert!(rows.contains(label), "{kind:?}: {label}");
        }
    }
}

#[test]
fn an_ssh_connection_says_that_ssh_asks_for_the_password() {
    let rows = said(&mut opened(&ssh()));
    assert!(rows.contains("ssh asks for a password itself"), "{rows}");
    assert!(rows.contains("OpenSSH agent"), "{rows}");
    // Not so under a program.
    assert!(!said(&mut opened(&local())).contains("password"));
}

#[test]
fn the_hints_say_what_a_field_that_is_left_empty_comes_to() {
    let rows = said(&mut opened(&bare(Kind::Ssh)));
    assert!(rows.contains("22 for ssh, 23 for telnet"), "{rows}");
    let rows = said(&mut opened(&bare(Kind::Serial)));
    assert!(rows.contains("115200") && rows.contains("8N1"), "{rows}");
}

// What is kept of the profile the form was opened on.

#[test]
fn what_the_form_has_no_field_for_is_kept_as_it_was() {
    let mut form = opened(&ssh());
    fill(&mut form, "Host", "other.example.com");
    let saved = comes_to(&mut form);
    assert_eq!(saved.ssh.host, "other.example.com");
    assert_eq!(saved.env, ssh().env);
    assert_eq!(saved.login_script, ssh().login_script);
    assert_eq!(saved.dynamic_title, Some(false));
    assert_eq!(saved.directory, ssh().directory);
}

#[test]
fn what_belongs_to_the_other_kinds_is_left_out_when_the_type_is_changed() {
    let mut form = opened(&ssh());
    choose(&mut form, "Type", "type", "Telnet");
    let saved = comes_to(&mut form);
    assert_eq!(saved.kind, Kind::Telnet);
    assert_eq!(saved.ssh.host, "build.example.com");
    assert_eq!(saved.ssh.port, Some(2222));
    assert_eq!(saved.ssh.user, None);
    assert_eq!(saved.ssh.identity_file, None);
    assert_eq!(saved.ssh.local_forwards, Vec::<String>::new());
    assert!(!saved.ssh.agent_forwarding && !saved.ssh.x11);
    assert_eq!(saved.ssh.keepalive, None);
    assert!(saved.args.is_empty());
    assert_eq!(saved.directory, None);
    assert!(saved.env.is_empty());
    assert_eq!(saved.serial, config::Serial::default());
    assert_eq!(saved.program, None);

    let mut form = opened(&serial());
    choose(&mut form, "Type", "type", "Local");
    fill(&mut form, "Program", "cmd.exe");
    let saved = comes_to(&mut form);
    assert_eq!(saved.kind, Kind::Program);
    assert_eq!(saved.serial, config::Serial::default());
    assert_eq!(saved.program.as_deref(), Some("cmd.exe"));
}

#[test]
fn the_arguments_of_a_local_profile_and_of_an_ssh_one_are_two_fields() {
    let mut form = opened(&local());
    fill(&mut form, "Arguments", "-c \"echo hi\" two");
    let saved = comes_to(&mut form);
    assert_eq!(saved.args, ["-c", "echo hi", "two"]);

    let mut form = opened(&ssh());
    fill(
        &mut form,
        "More ssh arguments",
        "-4 -o \"ServerAliveCountMax=3\"",
    );
    let saved = comes_to(&mut form);
    assert_eq!(saved.args, ["-4", "-o", "ServerAliveCountMax=3"]);
}

// What is typed.

#[test]
fn what_is_typed_is_made_into_a_profile_with_the_blanks_round_it_taken_off() {
    let mut form = opened(&bare(Kind::Ssh));
    fill(&mut form, "Name", "  Home lab  ");
    fill(&mut form, "Group", "   ");
    fill(&mut form, "Host", " 10.0.0.5 ");
    fill(&mut form, "User", " root ");
    fill(&mut form, "Port", " 2200 ");
    let saved = comes_to(&mut form);
    assert_eq!(saved.name, "Home lab");
    assert_eq!(saved.group, None);
    assert_eq!(saved.ssh.host, "10.0.0.5");
    assert_eq!(saved.ssh.user.as_deref(), Some("root"));
    assert_eq!(saved.ssh.port, Some(2200));
}

#[test]
fn what_is_emptied_is_a_key_that_is_not_given() {
    let mut form = opened(&ssh());
    for label in [
        "Port",
        "User",
        "Identity file",
        "Jump host",
        "Keepalive",
        "Group",
    ] {
        fill(&mut form, label, "");
    }
    let saved = comes_to(&mut form);
    assert_eq!(saved.ssh.port, None);
    assert_eq!(saved.ssh.user, None);
    assert_eq!(saved.ssh.identity_file, None);
    assert_eq!(saved.ssh.jump_host, None);
    assert_eq!(saved.ssh.keepalive, None);
    assert_eq!(saved.group, None);
}

#[test]
fn forwards_are_written_with_commas_between_and_their_blanks_and_empty_items_are_left_out() {
    let mut form = opened(&ssh());
    assert!(said(&mut form).contains("8080:localhost:80, 5432:db:5432"));
    fill(&mut form, "Local forwards", " 1:a:2 ,, 3:b:4 , ");
    fill(&mut form, "Remote forwards", "");
    fill(&mut form, "Dynamic forwards", "1080,1081");
    let saved = comes_to(&mut form);
    assert_eq!(saved.ssh.local_forwards, ["1:a:2", "3:b:4"]);
    assert!(saved.ssh.remote_forwards.is_empty());
    assert_eq!(saved.ssh.dynamic_forwards, ["1080", "1081"]);
}

#[test]
fn the_switches_of_an_ssh_connection_are_turned_with_space() {
    let mut form = opened(&bare(Kind::Ssh));
    flip(&mut form, "Agent forwarding");
    flip(&mut form, "X11");
    let on = comes_to(&mut form);
    assert!(on.ssh.agent_forwarding && on.ssh.x11);
}

#[test]
fn the_words_of_a_serial_port_are_those_of_the_file_and_the_usual_ones_are_left_out() {
    let mut form = opened(&bare(Kind::Serial));
    fill(&mut form, "Port", "COM12");
    fill(&mut form, "Baud", "57600");
    fill(&mut form, "Frame", "8N2");
    choose(&mut form, "Flow control", "flow_control", "xonxoff");
    choose(&mut form, "Newline sent", "input_newline", "lf");
    choose(&mut form, "Newline shown", "output_newline", "cr_to_crlf");
    flip(&mut form, "Local echo");
    let saved = comes_to(&mut form);
    let serial = saved.serial;
    assert_eq!(serial.port, "COM12");
    assert_eq!(serial.baud, Some(57600));
    assert_eq!(serial.frame.as_deref(), Some("8N2"));
    assert_eq!(serial.flow_control.as_deref(), Some("xonxoff"));
    assert_eq!(serial.input_newline.as_deref(), Some("lf"));
    assert_eq!(serial.output_newline.as_deref(), Some("cr_to_crlf"));
    assert!(serial.local_echo && !serial.hex_output);

    let usual = saved_of(&bare(Kind::Serial));
    assert_eq!(usual.serial.baud, None);
    assert_eq!(usual.serial.frame, None);
    assert_eq!(usual.serial.flow_control, None);
    assert_eq!(usual.serial.input_newline, None);
    assert_eq!(usual.serial.output_newline, None);
}

fn saved_of(profile: &config::Profile) -> config::Profile {
    comes_to(&mut opened(profile))
}

#[test]
fn what_a_profile_does_on_exit_is_one_of_five_words_and_the_first_is_what_the_shell_says() {
    let words = [
        ("default", None),
        ("close", Some(OnExit::Close)),
        ("keep", Some(OnExit::Keep)),
        ("auto", Some(OnExit::Auto)),
        ("reconnect", Some(OnExit::Reconnect)),
    ];
    for (word, exit) in words {
        let mut form = opened(&bare(Kind::Telnet));
        choose(&mut form, "On exit", "on_exit", word);
        assert_eq!(comes_to(&mut form).on_exit, exit, "{word}");
    }
    // The form of one that has it shows it.
    assert_eq!(opened(&serial()).fields().word("on_exit"), "default");
    assert_eq!(opened(&ssh()).fields().word("on_exit"), "reconnect");
}

// What is wrong.

#[test]
fn a_number_that_is_not_one_is_said_in_the_form_which_stays_as_it_was() {
    let cases = [
        ("Port", "ssh", "abc"),
        ("Port", "ssh", "0"),
        ("Port", "ssh", "65536"),
        ("Port", "ssh", "-1"),
        ("Port", "ssh", "22.5"),
        ("Keepalive", "ssh", "0"),
        ("Keepalive", "ssh", "3601"),
        ("Keepalive", "ssh", "often"),
        ("Port", "telnet", "telnet"),
        ("Baud", "serial", "fast"),
        ("Baud", "serial", "0"),
        ("Baud", "serial", "4294967296"),
    ];
    for (label, kind, text) in cases {
        let profile = match kind {
            "ssh" => bare(Kind::Ssh),
            "telnet" => bare(Kind::Telnet),
            _ => bare(Kind::Serial),
        };
        let mut form = opened(&profile);
        fill(&mut form, label, text);
        let rows = refused(&mut form);
        assert!(
            rows.contains(&format!("{label}: {text:?} is not")),
            "{label} {text}: {rows}"
        );
        // It stays, and what was typed is still there.
        assert!(rows.contains(text), "{label} {text}: {rows}");
        assert!(form.takes_text(), "{label} {text}");
        // And once the number is right, Enter goes through.
        fill(&mut form, label, "");
        assert_eq!(comes_to(&mut form).name, "Bare");
    }
}

#[test]
fn the_numbers_at_the_edge_of_what_is_allowed_are_taken() {
    let mut form = opened(&bare(Kind::Ssh));
    fill(&mut form, "Port", "65535");
    fill(&mut form, "Keepalive", "3600");
    let saved = comes_to(&mut form);
    assert_eq!(
        (saved.ssh.port, saved.ssh.keepalive),
        (Some(65535), Some(3600))
    );
    let mut form = opened(&bare(Kind::Ssh));
    fill(&mut form, "Port", "1");
    fill(&mut form, "Keepalive", "1");
    let saved = comes_to(&mut form);
    assert_eq!((saved.ssh.port, saved.ssh.keepalive), (Some(1), Some(1)));
    let mut form = opened(&bare(Kind::Serial));
    fill(&mut form, "Baud", "4294967295");
    assert_eq!(comes_to(&mut form).serial.baud, Some(u32::MAX));
}

#[test]
fn a_number_in_a_field_that_is_not_shown_is_not_looked_at() {
    // A port that was typed for ssh, and then the type is changed to serial.
    let mut form = opened(&bare(Kind::Ssh));
    fill(&mut form, "Port", "nonsense");
    choose(&mut form, "Type", "type", "Serial");
    fill(&mut form, "Port", "COM4");
    let saved = comes_to(&mut form);
    assert_eq!(saved.serial.port, "COM4");
}

#[test]
fn a_colour_is_a_name_of_a_tab_colour_or_hex_and_anything_else_is_said_in_the_form() {
    for (text, expected) in [
        ("Blue", [0x02, 0x75, 0xd8]),
        ("red", [0xd9, 0x53, 0x4f]),
        ("  YELLOW ", [0xff, 0xd5, 0x00]),
        ("#00ff80", [0x00, 0xff, 0x80]),
        ("#ABCDEF", [0xab, 0xcd, 0xef]),
    ] {
        let mut form = opened(&bare(Kind::Telnet));
        fill(&mut form, "Tab colour", text);
        assert_eq!(comes_to(&mut form).tab_color, Some(expected), "{text}");
    }
    for text in [
        "pink",
        "#12345",
        "#1234567",
        "123456",
        "#gg0000",
        "#ff00ff00",
    ] {
        let mut form = opened(&bare(Kind::Telnet));
        fill(&mut form, "Tab colour", text);
        let rows = refused(&mut form);
        assert!(rows.contains("Tab colour"), "{text}: {rows}");
        assert!(rows.contains("#rrggbb"), "{text}: {rows}");
    }
}

#[test]
fn a_colour_is_shown_by_its_name_where_it_has_one_and_in_hex_where_it_has_none() {
    let mut named = bare(Kind::Telnet);
    named.tab_color = Some([0x61, 0x3d, 0x7c]);
    assert!(said(&mut opened(&named)).contains("Purple"));
    named.tab_color = Some([0x01, 0x0a, 0xff]);
    assert!(said(&mut opened(&named)).contains("#010aff"));
    // And whichever way it is shown, it comes back the same.
    assert_eq!(
        comes_to(&mut opened(&named)).tab_color,
        Some([0x01, 0x0a, 0xff])
    );
}

#[test]
fn a_colour_scheme_is_found_by_its_name_whatever_its_case_and_one_there_is_none_of_is_refused() {
    let mut form = opened(&bare(Kind::Telnet));
    fill(&mut form, "Colour scheme", "campbell");
    assert_eq!(
        comes_to(&mut form).color_scheme.as_deref(),
        Some("Campbell")
    );

    let mut form = opened(&bare(Kind::Telnet));
    fill(&mut form, "Colour scheme", "Solarflare");
    let rows = refused(&mut form);
    assert!(
        rows.contains("Colour scheme: no scheme is called \"Solarflare\""),
        "{rows}"
    );

    fill(&mut form, "Colour scheme", "");
    assert_eq!(comes_to(&mut form).color_scheme, None);
}

#[test]
fn a_profile_must_have_a_name() {
    let mut form = opened(&bare(Kind::Telnet));
    fill(&mut form, "Name", "   ");
    let rows = refused(&mut form);
    assert!(rows.contains("name"), "{rows}");
}

#[test]
fn what_a_pane_could_not_be_started_with_is_refused_in_the_form() {
    // A host with a blank in it is what `ssh` cannot be asked for.
    let mut form = opened(&bare(Kind::Ssh));
    fill(&mut form, "Host", "two words");
    assert!(refused(&mut form).contains("host"));
    fill(&mut form, "Host", "-oProxyCommand=x");
    assert!(refused(&mut form).contains("host"));
    // A telnet host the same.
    let mut form = opened(&bare(Kind::Telnet));
    fill(&mut form, "Host", "a b");
    assert!(refused(&mut form).contains("host"));
    // A frame that is none.
    let mut form = opened(&bare(Kind::Serial));
    fill(&mut form, "Frame", "9Q9");
    assert!(refused(&mut form).contains("frame"));
}

#[test]
fn a_name_that_another_profile_has_is_refused_without_regard_to_case_and_blanks() {
    let taken = ["Work".to_owned(), "build".to_owned()];
    for name in ["Work", "work", "WORK", "  Work ", "BUILD"] {
        let mut form = open(&bare(Kind::Telnet), None, &taken);
        fill(&mut form, "Name", name);
        let rows = refused(&mut form);
        assert!(rows.contains("is there already"), "{name}: {rows}");
        assert!(rows.contains(name.trim()), "{name}: {rows}");
    }
    let mut form = open(&bare(Kind::Telnet), None, &taken);
    fill(&mut form, "Name", "Worker");
    assert_eq!(comes_to(&mut form).name, "Worker");
}

#[test]
fn a_profile_that_is_changed_may_keep_its_own_name_in_whatever_case_and_not_another_ones() {
    let taken = ["Work".to_owned(), "build".to_owned()];
    let mut profile = bare(Kind::Telnet);
    profile.name = "Work".to_owned();
    for name in ["Work", "work", "WORK "] {
        let mut form = open(&profile, Some("Work"), &taken);
        fill(&mut form, "Name", name);
        assert_eq!(comes_to(&mut form).name, name.trim(), "{name}");
    }
    let mut form = open(&profile, Some("Work"), &taken);
    fill(&mut form, "Name", "Build");
    assert!(refused(&mut form).contains("is there already"));
}

#[test]
fn what_is_wrong_goes_with_the_next_key_and_a_form_that_is_right_goes_through() {
    let mut form = opened(&bare(Kind::Ssh));
    fill(&mut form, "Port", "x");
    assert!(refused(&mut form).contains("Port:"));
    press(&mut form, Key::Backspace);
    assert!(!said(&mut form).contains("Port: \"\""));
    assert_eq!(comes_to(&mut form).name, "Bare");
}

// Arguments.

#[test]
fn a_line_is_split_into_arguments_on_blanks_with_double_quotes_to_group() {
    let cases: [(&str, &[&str]); 12] = [
        ("", &[]),
        ("   ", &[]),
        ("a", &["a"]),
        ("a b  c", &["a", "b", "c"]),
        ("\ta\tb ", &["a", "b"]),
        ("\"a b\" c", &["a b", "c"]),
        ("a\"b c\"d", &["ab cd"]),
        ("\"\"", &[""]),
        ("a \"\" b", &["a", "", "b"]),
        ("\"unclosed quote", &["unclosed quote"]),
        ("-File C:\\Scripts\\x.ps1", &["-File", "C:\\Scripts\\x.ps1"]),
        ("-o Key=\"two words\"", &["-o", "Key=two words"]),
    ];
    for (line, expected) in cases {
        assert_eq!(split_args(line), expected, "{line:?}");
    }
}

#[test]
fn backslashes_before_a_double_quote_are_as_a_windows_command_line_has_them() {
    let cases: [(&str, &[&str]); 7] = [
        // Backslashes that no quote follows are what they are.
        ("a\\b \\\\c", &["a\\b", "\\\\c"]),
        // A backslash before a quote makes the quote a letter.
        ("a\\\"b", &["a\"b"]),
        ("\"a \\\"b\\\" c\"", &["a \"b\" c"]),
        // Two of them are one, and the quote is a quote.
        ("\"a\\\\\" b", &["a\\", "b"]),
        ("\"C:\\dir\\\\\"", &["C:\\dir\\"]),
        // Three are one, and a letter quote.
        ("a\\\\\\\"b", &["a\\\"b"]),
        ("\\\\\\\\\"x y\"", &["\\\\x y"]),
    ];
    for (line, expected) in cases {
        assert_eq!(split_args(line), expected, "{line:?}");
    }
}

#[test]
fn arguments_are_written_in_a_line_and_come_back_the_same_whatever_is_in_them() {
    let lists: [&[&str]; 9] = [
        &[],
        &["plain", "words"],
        &["has space", "and\ttab"],
        &["", "empty"],
        &["a\"quote", "\"", "\"\""],
        &["C:\\Program Files\\app\\"],
        &["ends with backslashes \\\\", "\\\\"],
        &["back\\slash", "\\\"mixed\\\\\" \" ", "x"],
        &["--flag=\"a b\"", "é ü", "日本 語"],
    ];
    for list in lists {
        let args: Vec<String> = list.iter().map(|arg| (*arg).to_owned()).collect();
        let line = join_args(&args);
        assert_eq!(split_args(&line), args, "{line}");
    }
}

#[test]
fn arguments_that_need_no_quotes_are_written_without() {
    let args = ["-NoLogo", "-File", "C:\\a\\b.ps1"].map(str::to_owned);
    assert_eq!(join_args(&args), "-NoLogo -File C:\\a\\b.ps1");
    assert_eq!(
        join_args(&["a b".to_owned(), String::new()]),
        "\"a b\" \"\""
    );
}

// A profile of the program is the profile of the file, and back.

fn made(profile: &config::Profile) -> profiles::Profile {
    profile_from(profile, SHELL_EXIT).expect("a profile that can be started")
}

#[test]
fn a_profile_of_every_kind_is_the_same_after_the_program_has_made_a_profile_of_it_and_back() {
    for profile in [local(), ssh(), telnet(), serial()] {
        let back = from_profile(&made(&profile), SHELL_EXIT);
        assert_eq!(back, profile, "{}", profile.name);
    }
    for kind in KINDS {
        let profile = bare(kind);
        assert_eq!(
            from_profile(&made(&profile), SHELL_EXIT),
            profile,
            "{kind:?}"
        );
    }
}

#[test]
fn a_profile_that_is_made_into_a_profile_of_the_file_is_the_same_after_it_has_been_made_again() {
    let typed = [
        "me@build.example.com:2222",
        "ssh://root@10.0.0.1",
        "telnet://switch:2323",
        "telnet://switch",
        "COM3",
        "COM12:9600",
    ];
    for text in typed {
        let quick = quick_connect(text).expect(text);
        let profile = profiles::Profile::connection(quick.run);
        let wanted = from_profile(&profile, SHELL_EXIT);
        assert_eq!(made(&wanted), profile, "{text}");
        // The form of it comes to the same.
        assert_eq!(comes_to(&mut opened(&wanted)), wanted, "{text}");
    }
}

#[test]
fn a_profile_that_runs_a_program_with_its_arguments_has_them_in_the_form_as_a_line() {
    let program = profiles::Profile::running(Run::Program {
        program: "wsl.exe".into(),
        args: vec!["-d".into(), "Ubuntu 22".into()],
    });
    let wanted = from_profile(&program, SHELL_EXIT);
    assert_eq!(wanted.program.as_deref(), Some("wsl.exe"));
    assert_eq!(wanted.args, ["-d", "Ubuntu 22"]);
    let rows = said(&mut open(&wanted, None, &[]));
    assert!(rows.contains("-d \"Ubuntu 22\""), "{rows}");
}

#[test]
fn what_is_the_usual_is_left_out_of_the_table_of_a_profile() {
    let mut profile = profiles::Profile::connection(Run::Serial(profiles::Serial::on("COM5")));
    profile.on_exit = SHELL_EXIT;
    let wanted = from_profile(&profile, SHELL_EXIT);
    assert_eq!(wanted.on_exit, None);
    assert_eq!(wanted.dynamic_title, None);
    assert_eq!(
        wanted.serial,
        config::Serial {
            port: "COM5".to_owned(),
            ..config::Serial::default()
        }
    );

    // What is not the usual is there.
    profile.on_exit = profiles::OnExit::Keep;
    profile.dynamic_title = false;
    let wanted = from_profile(&profile, SHELL_EXIT);
    assert_eq!(wanted.on_exit, Some(OnExit::Keep));
    assert_eq!(wanted.dynamic_title, Some(false));
    // And what the usual is depends on what `[shell]` says.
    assert_eq!(from_profile(&profile, profiles::OnExit::Keep).on_exit, None);
}

#[test]
fn a_telnet_profile_has_a_port_where_it_is_not_the_usual_one() {
    let mut profile = profiles::Profile::connection(Run::Telnet(profiles::Telnet::to("sw")));
    assert_eq!(from_profile(&profile, SHELL_EXIT).ssh.port, None);
    let Run::Telnet(telnet) = &mut profile.run else {
        unreachable!()
    };
    telnet.port = 2323;
    assert_eq!(from_profile(&profile, SHELL_EXIT).ssh.port, Some(2323));
}

#[test]
fn the_folder_and_the_variables_are_only_those_of_a_program_and_of_an_ssh_connection() {
    for run in [
        Run::Telnet(profiles::Telnet::to("sw")),
        Run::Serial(profiles::Serial::on("COM1")),
    ] {
        let mut profile = profiles::Profile::connection(run);
        profile.directory = Some("C:\\x".into());
        profile.env = vec![("A".into(), "b".into())];
        let wanted = from_profile(&profile, SHELL_EXIT);
        assert_eq!(wanted.directory, None);
        assert!(wanted.env.is_empty());
    }
}

#[test]
fn the_group_of_a_profile_goes_both_ways() {
    let mut profile = made(&telnet());
    profile.group = Some("Lab".to_owned());
    assert_eq!(
        from_profile(&profile, SHELL_EXIT).group.as_deref(),
        Some("Lab")
    );
    let mut wanted = telnet();
    wanted.group = Some("Lab".to_owned());
    assert_eq!(made(&wanted).group.as_deref(), Some("Lab"));
}

// What the file says of the profile.

#[test]
fn what_the_reader_would_warn_of_is_said_in_the_form_which_stays_open() {
    // A program that is not given.
    let mut form = opened(&bare(Kind::Program));
    fill(&mut form, "Program", "");
    let rows = refused(&mut form);
    assert!(rows.contains("program"), "{rows}");
    // A host that is not given.
    let mut form = opened(&bare(Kind::Ssh));
    fill(&mut form, "Host", "");
    assert!(refused(&mut form).contains("host"));
    let mut form = opened(&bare(Kind::Telnet));
    fill(&mut form, "Host", "  ");
    assert!(refused(&mut form).contains("host"));
    // A port that is not given.
    let mut form = opened(&bare(Kind::Serial));
    fill(&mut form, "Port", "");
    assert!(refused(&mut form).contains("port"));
    // The first of what is wrong is what is said, and putting it right lets
    // the form go through.
    fill(&mut form, "Port", "COM2");
    assert_eq!(comes_to(&mut form).serial.port, "COM2");
}

#[test]
fn what_is_wrong_is_said_with_the_form_as_it_was_typed_and_not_as_the_profile_it_was_opened_on() {
    let mut form = opened(&ssh());
    fill(&mut form, "Host", "");
    fill(&mut form, "User", "somebody");
    assert!(refused(&mut form).contains("host"));
    fill(&mut form, "Host", "back.example.com");
    let saved = comes_to(&mut form);
    assert_eq!(saved.ssh.host, "back.example.com");
    assert_eq!(saved.ssh.user.as_deref(), Some("somebody"));
}

#[test]
fn a_profile_that_the_form_makes_of_any_type_from_any_other_is_one_the_file_can_have_written() {
    use crate::config::edit::put_profile;

    let sources = [local(), ssh(), telnet(), serial()];
    for source in sources {
        for target in ["Local", "SSH", "Telnet", "Serial"] {
            let mut form = opened(&source);
            choose(&mut form, "Type", "type", target);
            // What the kind needs and the old kind did not have.
            match target {
                "Local" => fill(&mut form, "Program", "cmd.exe"),
                "SSH" | "Telnet" => fill(&mut form, "Host", "host.example.com"),
                _ => fill(&mut form, "Port", "COM9"),
            }
            let made = comes_to(&mut form);
            // The reader would warn of no key of it, which is what a key of
            // another kind is left in it for: the file is not written then.
            let written = put_profile("", None, &made)
                .unwrap_or_else(|said| panic!("{} to {target}: {said}", source.name));
            assert!(written.contains("[[profiles]]"), "{written}");
            assert!(config::profile_problems(&made).is_empty(), "{target}");
        }
    }
}

#[test]
fn the_keys_of_a_kind_that_the_type_was_changed_from_are_not_left_in_the_profile() {
    let mut form = opened(&ssh());
    choose(&mut form, "Type", "type", "Local");
    fill(&mut form, "Program", "cmd.exe");
    let made = comes_to(&mut form);
    assert_eq!(made.ssh, config::Profile::default().ssh);
    assert_eq!(made.serial, config::Serial::default());
    assert_eq!(made.args, Vec::<String>::new());

    let mut form = opened(&local());
    choose(&mut form, "Type", "type", "SSH");
    fill(&mut form, "Host", "h");
    let made = comes_to(&mut form);
    assert_eq!(made.program, None);
    assert!(made.args.is_empty());

    let mut form = opened(&ssh());
    choose(&mut form, "Type", "type", "Serial");
    fill(&mut form, "Port", "COM1");
    let made = comes_to(&mut form);
    assert_eq!(made.ssh, config::Profile::default().ssh);
    assert!(made.args.is_empty());
    assert_eq!(made.directory, None);
    assert!(made.env.is_empty());
}

#[test]
fn a_frame_that_a_table_gives_in_its_parts_is_the_frame_of_the_form() {
    let mut profile = bare(Kind::Serial);
    profile.serial.data_bits = Some("7".to_owned());
    profile.serial.parity = Some("E".to_owned());
    profile.serial.stop_bits = Some("2".to_owned());
    let mut form = opened(&profile);
    assert!(said(&mut form).contains("7E2"));
    let made = comes_to(&mut form);
    assert_eq!(made.serial.frame.as_deref(), Some("7E2"));
    assert_eq!(made.serial.data_bits, None);
    assert_eq!(made.serial.parity, None);
    assert_eq!(made.serial.stop_bits, None);
    // Only some of the parts given, and the others as most devices have them.
    let mut profile = bare(Kind::Serial);
    profile.serial.parity = Some("O".to_owned());
    assert_eq!(
        comes_to(&mut opened(&profile)).serial.frame.as_deref(),
        Some("8O1")
    );
    // The usual one is no text.
    let mut profile = bare(Kind::Serial);
    profile.serial.data_bits = Some("8".to_owned());
    assert_eq!(comes_to(&mut opened(&profile)).serial.frame, None);
}
