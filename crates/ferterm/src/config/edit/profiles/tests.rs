//! Tests of putting profiles into the text of a config file, and taking them
//! out.

use super::*;
use crate::config::profile::{Connection, PROFILE, Serial};
use crate::config::schemes;

/// The example file, which every setting is commented out in.
const EXAMPLE: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../docs/config.example.toml"
));

// --- Profiles to write ---

fn program(name: &str, program: &str) -> Profile {
    Profile {
        name: name.to_owned(),
        program: Some(program.to_owned()),
        ..Profile::default()
    }
}

fn ssh(name: &str, host: &str) -> Profile {
    Profile {
        name: name.to_owned(),
        kind: Kind::Ssh,
        ssh: Connection {
            host: host.to_owned(),
            ..Connection::default()
        },
        ..Profile::default()
    }
}

fn strings(words: &[&str]) -> Vec<String> {
    words.iter().map(|word| (*word).to_owned()).collect()
}

fn step(expect: &str, send: &str, optional: bool) -> LoginStep {
    LoginStep {
        expect: expect.to_owned(),
        send: send.to_owned(),
        optional,
    }
}

/// What every kind of profile has, set.
fn common(name: &str, kind: Kind) -> Profile {
    Profile {
        name: name.to_owned(),
        group: Some("Lab".to_owned()),
        kind,
        tab_color: Some([0xE9, 0x54, 0x20]),
        color_scheme: Some("Solarized Dark".to_owned()),
        dynamic_title: Some(false),
        on_exit: Some(OnExit::Reconnect),
        login_script: vec![
            step("Press any key", "\r", true),
            step("login:", "admin\r", false),
        ],
        ..Profile::default()
    }
}

/// A profile that runs a program, with every key that it has.
fn full_program() -> Profile {
    Profile {
        program: Some(r"C:\Windows\System32\wsl.exe".to_owned()),
        args: strings(&["-d", "Ubuntu"]),
        directory: Some(r"\\wsl$\Ubuntu\home\me".to_owned()),
        env: vec![
            ("TERM".to_owned(), "xterm-256color".to_owned()),
            ("EDITOR".to_owned(), "nvim".to_owned()),
        ],
        ..common("Ubuntu", Kind::Program)
    }
}

/// An SSH connection, with every key that it has.
fn full_ssh() -> Profile {
    Profile {
        args: strings(&["-v"]),
        directory: Some("C:\\Users\\me".to_owned()),
        env: vec![("LANG".to_owned(), "C".to_owned())],
        ssh: Connection {
            host: "build.example.com".to_owned(),
            port: Some(2222),
            user: Some("me".to_owned()),
            identity_file: Some(r"~\.ssh\work".to_owned()),
            jump_host: Some("me@bastion:2200".to_owned()),
            local_forwards: strings(&["8080:localhost:80", "5432:db:5432"]),
            remote_forwards: strings(&["9000:localhost:9000"]),
            dynamic_forwards: strings(&["1080"]),
            agent_forwarding: true,
            x11: true,
            keepalive: Some(30),
        },
        ..common("Work", Kind::Ssh)
    }
}

/// A Telnet connection, with every key that it has.
fn full_telnet() -> Profile {
    Profile {
        ssh: Connection {
            host: "192.168.1.1".to_owned(),
            port: Some(2323),
            ..Connection::default()
        },
        ..common("Router", Kind::Telnet)
    }
}

/// A serial port, with every key that it has but the parts of the frame.
fn full_serial() -> Profile {
    Profile {
        serial: Serial {
            port: "COM3".to_owned(),
            baud: Some(9600),
            frame: Some("7E2".to_owned()),
            flow_control: Some("rtscts".to_owned()),
            input_newline: Some("crlf".to_owned()),
            output_newline: Some("lf_to_crlf".to_owned()),
            local_echo: true,
            hex_output: true,
            ..Serial::default()
        },
        ..common("Console", Kind::Serial)
    }
}

/// A serial port with its frame in parts.
fn apart_serial() -> Profile {
    Profile {
        name: "Apart".to_owned(),
        kind: Kind::Serial,
        serial: Serial {
            port: "COM4".to_owned(),
            data_bits: Some("7".to_owned()),
            parity: Some("even".to_owned()),
            stop_bits: Some("1.5".to_owned()),
            ..Serial::default()
        },
        ..Profile::default()
    }
}

/// A profile with every key that any kind has, set.
fn everything() -> Profile {
    let (program, ssh, serial) = (full_program(), full_ssh(), full_serial());
    Profile {
        program: program.program,
        ssh: ssh.ssh,
        serial: Serial {
            data_bits: Some("7".to_owned()),
            parity: Some("even".to_owned()),
            stop_bits: Some("1.5".to_owned()),
            ..serial.serial
        },
        args: ssh.args,
        directory: ssh.directory,
        env: ssh.env,
        ..common("All", Kind::Ssh)
    }
}

// --- Reading what is written ---

/// The table of `profile` written as a file has it, which must be a file that
/// is read without a warning, and the profiles of it.
fn read_back(profile: &Profile) -> Vec<Profile> {
    let text = table_of(profile, Line("\n"));
    let (settings, warnings) = read::read_whole(&text).unwrap();
    let said: Vec<String> = warnings.iter().map(ToString::to_string).collect();
    assert_eq!(said, [] as [&str; 0], "{text}");
    settings.profiles
}

/// The profiles of `text`, which must be read without a warning.
fn profiles_of(text: &str) -> Vec<Profile> {
    let (settings, warnings) = read::read_whole(text).unwrap();
    let said: Vec<String> = warnings.iter().map(ToString::to_string).collect();
    assert_eq!(said, [] as [&str; 0], "{text:?}");
    settings.profiles
}

fn names_of(text: &str) -> Vec<String> {
    profiles_of(text)
        .into_iter()
        .map(|profile| profile.name)
        .collect()
}

/// The text with `profile` put at its end, which must be possible.
fn added(text: &str, profile: &Profile) -> String {
    put_profile(text, None, profile).unwrap_or_else(|error| panic!("{text:?}: {error}"))
}

/// The text with the profile called `name` replaced by `profile`, which must
/// be possible.
fn replaced(text: &str, name: &str, profile: &Profile) -> String {
    put_profile(text, Some(name), profile).unwrap_or_else(|error| panic!("{text:?}: {error}"))
}

/// The text without the profile called `name`, which must be possible.
fn taken(text: &str, name: &str) -> String {
    take_profile(text, name).unwrap_or_else(|error| panic!("{text:?}: {error}"))
}

/// What `put_profile` says of a text that it cannot put a profile into.
fn refused(text: &str, replacing: Option<&str>, profile: &Profile) -> String {
    match put_profile(text, replacing, profile) {
        Err(error) => error,
        Ok(done) => panic!("{text:?} was changed to {done:?}"),
    }
}

/// The keys of the table of a profile, in the order that it has them.
fn keys_of(text: &str) -> Vec<String> {
    let root = document::parse(text).unwrap();
    let Some(Value::List(rows)) = root.0.first().map(|entry| &entry.item.value) else {
        panic!("{text:?} has no profiles");
    };
    let Value::Table(table) = &rows[0].value else {
        panic!("{text:?}: a profile is not a table");
    };
    table.0.iter().map(|entry| entry.key.clone()).collect()
}

// --- What a table is written as ---

#[test]
fn a_profile_that_runs_a_program_is_written_as_the_keys_that_it_has() {
    assert_eq!(
        table_of(&full_program(), Line("\n")),
        "[[profiles]]\n\
         name = \"Ubuntu\"\n\
         group = \"Lab\"\n\
         program = 'C:\\Windows\\System32\\wsl.exe'\n\
         args = [\"-d\", \"Ubuntu\"]\n\
         directory = '\\\\wsl$\\Ubuntu\\home\\me'\n\
         env = { TERM = \"xterm-256color\", EDITOR = \"nvim\" }\n\
         tab_color = \"#E95420\"\n\
         color_scheme = \"Solarized Dark\"\n\
         dynamic_title = false\n\
         on_exit = \"reconnect\"\n\
         login_script = [\n\
         \x20   { expect = \"Press any key\", send = \"\\r\", optional = true },\n\
         \x20   { expect = \"login:\", send = \"admin\\r\" },\n\
         ]\n"
    );
}

#[test]
fn a_connection_is_written_with_its_type_and_its_port_as_a_number() {
    let text = table_of(&full_ssh(), Line("\n"));
    assert!(text.contains("type = \"ssh\"\n"), "{text}");
    assert!(text.contains("host = \"build.example.com\"\nport = 2222\nuser = \"me\"\n"));
    assert!(text.contains("identity_file = '~\\.ssh\\work'\n"));
    assert!(text.contains("local_forwards = [\"8080:localhost:80\", \"5432:db:5432\"]\n"));
    assert!(text.ends_with("agent_forwarding = true\nx11 = true\nkeepalive = 30\n"));
    assert_eq!(
        table_of(&full_telnet(), Line("\n")).lines().nth(3),
        Some("type = \"telnet\"")
    );
}

#[test]
fn a_serial_port_is_written_with_its_port_as_a_string_and_its_frame_as_it_is() {
    let text = table_of(&full_serial(), Line("\n"));
    assert!(text.contains("type = \"serial\"\n"), "{text}");
    assert!(text.contains("port = \"COM3\"\nbaud = 9600\nframe = \"7E2\"\n"));
    assert!(text.ends_with(
        "flow_control = \"rtscts\"\ninput_newline = \"crlf\"\noutput_newline = \"lf_to_crlf\"\n\
         local_echo = true\nhex_output = true\n"
    ));
    // The parts of a frame are numbers and words as the file has them.
    let apart = table_of(&apart_serial(), Line("\n"));
    assert!(
        apart.ends_with("data_bits = 7\nparity = \"even\"\nstop_bits = 1.5\n"),
        "{apart}"
    );
}

#[test]
fn only_the_keys_that_are_set_are_written() {
    assert_eq!(
        table_of(&program("a", "cmd.exe"), Line("\n")),
        "[[profiles]]\nname = \"a\"\nprogram = \"cmd.exe\"\n"
    );
    assert_eq!(
        table_of(&ssh("b", "h"), Line("\n")),
        "[[profiles]]\nname = \"b\"\ntype = \"ssh\"\nhost = \"h\"\n"
    );
    // A flag that is false is the same as one that is not there, and a
    // `place` is not in any file.
    let flags = Profile {
        place: crate::config::profile::Place(Some(7)),
        ..ssh("b", "h")
    };
    assert_eq!(
        table_of(&flags, Line("\n")),
        table_of(&ssh("b", "h"), Line("\n"))
    );
}

#[test]
fn a_setting_that_is_set_to_false_is_written_and_one_that_is_set_to_true_by_default_too() {
    let profile = Profile {
        dynamic_title: Some(true),
        ..program("a", "x")
    };
    assert!(table_of(&profile, Line("\n")).ends_with("dynamic_title = true\n"));
}

#[test]
fn the_keys_come_in_the_order_the_example_file_shows_them() {
    let text = table_of(&everything(), Line("\n"));
    let names: Vec<&str> = PROFILE.iter().map(|(name, _)| *name).collect();
    assert_eq!(keys_of(&text), names);
}

#[test]
fn the_group_comes_right_after_the_name() {
    let text = table_of(&full_serial(), Line("\n"));
    assert_eq!(&keys_of(&text)[..3], ["name", "group", "type"]);
}

#[test]
fn lines_end_as_asked() {
    let text = table_of(&full_program(), Line("\r\n"));
    assert!(text.ends_with("]\r\n"));
    assert_eq!(text.matches('\n').count(), text.matches("\r\n").count());
}

#[test]
fn a_string_is_in_single_quotes_where_it_has_a_backslash_and_nothing_to_escape() {
    assert_eq!(string(r"C:\Users\me"), r"'C:\Users\me'");
    assert_eq!(string(r"\\wsl$\Ubuntu"), r"'\\wsl$\Ubuntu'");
    assert_eq!(string("plain"), "\"plain\"");
    assert_eq!(string(""), "\"\"");
    assert_eq!(string("say \"hi\""), "\"say \\\"hi\\\"\"");
    assert_eq!(string("é — 日本語 🙂"), "\"é — 日本語 🙂\"");
}

#[test]
fn a_string_with_a_single_quote_a_control_character_or_no_backslash_is_in_double_quotes() {
    // A backslash and a single quote together, which a literal string cannot
    // hold.
    assert_eq!(string(r"it's C:\me"), "\"it's C:\\\\me\"");
    assert_eq!(string("a\\\tb"), "\"a\\\\\\tb\"");
    assert_eq!(string("a\\\nb"), "\"a\\\\\\nb\"");
    assert_eq!(string("a\\\u{7f}b"), "\"a\\\\\\u007Fb\"");
    assert_eq!(string("tab\there"), "\"tab\\there\"");
    assert_eq!(string("new\r\nline"), "\"new\\r\\nline\"");
}

#[test]
fn the_names_of_variables_are_keys_in_quotes_where_they_need_them() {
    let profile = Profile {
        env: vec![
            ("PATH".to_owned(), r"C:\bin".to_owned()),
            ("with space".to_owned(), "a".to_owned()),
            ("Ünï".to_owned(), "b".to_owned()),
            ("ok-name_1".to_owned(), "c".to_owned()),
        ],
        ..program("a", "x")
    };
    let text = table_of(&profile, Line("\n"));
    assert!(
        text.contains(
            "env = { PATH = 'C:\\bin', \"with space\" = \"a\", \"Ünï\" = \"b\", ok-name_1 = \"c\" }\n"
        ),
        "{text}"
    );
    assert_eq!(read_back(&profile), [profile]);
}

#[test]
fn a_colour_is_written_the_way_the_reader_takes_it() {
    for color in [[0, 0, 0], [255, 255, 255], [1, 2, 3], [0xAB, 0xCD, 0xEF]] {
        let profile = Profile {
            tab_color: Some(color),
            ..program("a", "x")
        };
        assert_eq!(read_back(&profile)[0].tab_color, Some(color));
    }
    let profile = Profile {
        tab_color: Some([0xAB, 0xCD, 0xEF]),
        ..program("a", "x")
    };
    assert!(table_of(&profile, Line("\n")).contains("tab_color = \"#ABCDEF\"\n"));
}

#[test]
fn a_login_script_of_a_step_is_one_line_and_of_more_has_a_line_for_each() {
    let one = Profile {
        login_script: vec![step("login:", "me\r", false)],
        ..program("a", "x")
    };
    assert!(
        table_of(&one, Line("\n"))
            .ends_with("login_script = [{ expect = \"login:\", send = \"me\\r\" }]\n")
    );
    let two = Profile {
        login_script: vec![step("", "", true), step("b", "c", false)],
        ..program("a", "x")
    };
    assert!(table_of(&two, Line("\n")).ends_with(
        "login_script = [\n    { expect = \"\", send = \"\", optional = true },\n    \
         { expect = \"b\", send = \"c\" },\n]\n"
    ));
    // What is empty is still said, as the steps need both.
    assert_eq!(read_back(&two), [two]);
    assert_eq!(read_back(&one), [one]);
}

#[test]
fn a_number_that_the_profile_holds_as_text_is_written_as_one_where_it_is_one() {
    for (bits, written) in [
        ("5", "5"),
        ("8", "8"),
        ("0", "0"),
        ("07", "\"07\""),
        ("x", "\"x\""),
    ] {
        let profile = Profile {
            serial: Serial {
                data_bits: Some(bits.to_owned()),
                ..apart_serial().serial
            },
            ..apart_serial()
        };
        let line = format!("data_bits = {written}\n");
        assert!(table_of(&profile, Line("\n")).contains(&line), "{bits}");
    }
    for (bits, written) in [
        ("1", "1"),
        ("1.5", "1.5"),
        ("2", "2"),
        ("1.", "\"1.\""),
        (".5", "\".5\""),
    ] {
        let profile = Profile {
            serial: Serial {
                stop_bits: Some(bits.to_owned()),
                ..apart_serial().serial
            },
            ..apart_serial()
        };
        let line = format!("stop_bits = {written}\n");
        assert!(table_of(&profile, Line("\n")).contains(&line), "{bits}");
    }
}

// --- Every kind is read back as it was ---

#[test]
fn every_kind_of_profile_is_read_back_as_it_was_written() {
    for profile in [
        program("minimal", "cmd.exe"),
        full_program(),
        ssh("minimal", "h"),
        full_ssh(),
        full_telnet(),
        Profile {
            name: "bare".to_owned(),
            kind: Kind::Telnet,
            ssh: Connection {
                host: "h".to_owned(),
                ..Connection::default()
            },
            ..Profile::default()
        },
        full_serial(),
        apart_serial(),
        Profile {
            serial: Serial {
                port: "COM1".to_owned(),
                ..Serial::default()
            },
            ..Profile {
                name: "bare".to_owned(),
                kind: Kind::Serial,
                ..Profile::default()
            }
        },
    ] {
        assert_eq!(
            read_back(&profile),
            std::slice::from_ref(&profile),
            "{}",
            profile.name
        );
        assert_eq!(
            profile_problems(&profile),
            [] as [&str; 0],
            "{}",
            profile.name
        );
    }
}

#[test]
fn every_key_of_a_profile_is_written_and_read_back_in_the_one_table() {
    // Every key that any kind has is in the table of an SSH profile that is
    // given the others too, and the reader says of the keys that it has not.
    let profile = everything();
    let text = table_of(&profile, Line("\n"));
    assert_eq!(keys_of(&text).len(), PROFILE.len());
    let (read, warnings) = read::read_whole(&text).unwrap();
    // The program and the serial keys are of other kinds, each warned of.
    let warned: Vec<&str> = warnings
        .iter()
        .map(|warning| warning.key.as_str())
        .collect();
    assert!(warned.contains(&"profiles.program"), "{warned:?}");
    assert!(warned.contains(&"profiles.baud"), "{warned:?}");
    assert_eq!(read.profiles.len(), 1);
    assert_eq!(read.profiles[0].program, None);
    assert_eq!(read.profiles[0].serial, Serial::default());
}

#[test]
fn text_with_awkward_characters_is_read_back_as_it_was() {
    let awkward = [
        "He said \"hi\"",
        r"C:\Users\me",
        r"\\server\share",
        "it's",
        r"it's C:\me",
        "line\nbreak",
        "tab\tstop",
        "carriage\rreturn",
        "back\\slash at the end\\",
        "'",
        "\"",
        "\\",
        "'\\",
        "\\'",
        "unicode: é ü 日本語 🙂 — “quotes”",
        "ends with a quote\"",
        "\u{1}control\u{7f}chars",
        "# not a comment",
        "[[profiles]]",
        "a = \"b\"",
        "\"\"\"triple\"\"\"",
        "'''triple'''",
    ];
    for text in awkward {
        let profile = Profile {
            name: format!("n{text}n"),
            group: Some(format!("g{text}g")),
            program: Some(text.to_owned()),
            args: strings(&[text, "second"]),
            directory: Some(text.to_owned()),
            env: vec![("PLAIN".to_owned(), text.to_owned())],
            login_script: vec![step(text, text, false), step("x", text, true)],
            ..Profile::default()
        };
        assert_eq!(
            read_back(&profile),
            std::slice::from_ref(&profile),
            "{text:?}"
        );
        let ssh = Profile {
            kind: Kind::Ssh,
            program: None,
            ssh: Connection {
                host: "h".to_owned(),
                user: Some(text.to_owned()),
                identity_file: Some(text.to_owned()),
                jump_host: Some(text.to_owned()),
                local_forwards: strings(&[text]),
                ..Connection::default()
            },
            ..profile
        };
        assert_eq!(read_back(&ssh), std::slice::from_ref(&ssh), "{text:?}");
    }
}

#[test]
fn a_name_with_a_character_that_a_variable_cannot_have_is_a_problem_and_not_written() {
    let profile = Profile {
        env: vec![("A=B".to_owned(), "x".to_owned())],
        ..program("a", "x")
    };
    let problems = profile_problems(&profile);
    assert_eq!(
        problems,
        ["env: the name of a variable has an = in it; the variable is ignored"]
    );
    let error = refused("", None, &profile);
    assert!(error.contains("has an = in it"), "{error}");
}

// --- Adding ---

#[test]
fn a_profile_added_to_an_empty_file_is_the_whole_of_it() {
    let table = "[[profiles]]\nname = \"a\"\nprogram = \"x\"\n";
    for empty in ["", "\n", "\n\n  \n"] {
        assert_eq!(added(empty, &program("a", "x")), table, "{empty:?}");
    }
    // The line breaks are those of the file, and the mark stays first.
    assert_eq!(
        added("\r\n", &program("a", "x")),
        "[[profiles]]\r\nname = \"a\"\r\nprogram = \"x\"\r\n"
    );
    assert_eq!(
        added("\u{feff}", &program("a", "x")),
        format!("\u{feff}{table}")
    );
    assert_eq!(
        added("\u{feff}\r\n", &program("a", "x")),
        "\u{feff}[[profiles]]\r\nname = \"a\"\r\nprogram = \"x\"\r\n"
    );
}

#[test]
fn a_profile_is_added_after_a_blank_line_at_the_end_of_a_file_of_other_settings() {
    let text = "# mine\n[font]\nsize = 18 # big\n";
    let done = added(text, &program("a", "x"));
    assert_eq!(
        done,
        "# mine\n[font]\nsize = 18 # big\n\n[[profiles]]\nname = \"a\"\nprogram = \"x\"\n"
    );
    assert_eq!(names_of(&done), ["a"]);
    // Whatever the end of the file is like.
    assert_eq!(
        added("[font]\nsize = 18", &program("a", "x")),
        "[font]\nsize = 18\n\n[[profiles]]\nname = \"a\"\nprogram = \"x\"\n"
    );
    assert_eq!(
        added("[font]\nsize = 18\n\n", &program("a", "x")),
        "[font]\nsize = 18\n\n[[profiles]]\nname = \"a\"\nprogram = \"x\"\n"
    );
    assert_eq!(
        added("# only a comment", &program("a", "x")),
        "# only a comment\n\n[[profiles]]\nname = \"a\"\nprogram = \"x\"\n"
    );
    assert_eq!(
        added("[font]\nsize = 18\n   \n", &program("a", "x")),
        "[font]\nsize = 18\n   \n[[profiles]]\nname = \"a\"\nprogram = \"x\"\n"
    );
}

#[test]
fn a_profile_is_added_after_the_ones_that_the_file_has_and_all_of_it_stays() {
    let text = "[[profiles]]\nname = \"one\"\nprogram = \"a\"\n\n# between\n[window]\nrows = 40\n\
                [[profiles]]\nname = \"two\"\nprogram = \"b\"\n# the last word\n";
    let done = added(text, &ssh("three", "h"));
    assert!(done.starts_with(text));
    assert_eq!(
        &done[text.len()..],
        "\n[[profiles]]\nname = \"three\"\ntype = \"ssh\"\nhost = \"h\"\n"
    );
    assert_eq!(names_of(&done), ["one", "two", "three"]);
}

#[test]
fn a_file_with_windows_line_breaks_and_a_mark_is_added_to_with_the_same() {
    let text = "\u{feff}# mine\r\n[font]\r\nsize = 18\r\n";
    let done = added(text, &program("a", "x"));
    assert_eq!(
        done,
        "\u{feff}# mine\r\n[font]\r\nsize = 18\r\n\r\n[[profiles]]\r\nname = \"a\"\r\nprogram = \"x\"\r\n"
    );
    assert_eq!(done.matches('\n').count(), done.matches("\r\n").count());
    assert_eq!(names_of(&done), ["a"]);
    // A table with a script, which has lines of its own.
    let script = Profile {
        login_script: vec![step("a", "b", false), step("c", "d", false)],
        ..program("s", "x")
    };
    let done = added(text, &script);
    assert_eq!(done.matches('\n').count(), done.matches("\r\n").count());
    assert_eq!(profiles_of(&done)[0].login_script.len(), 2);
}

#[test]
fn a_profile_is_added_to_the_example_file_as_the_only_one_and_its_comments_stay() {
    let done = added(EXAMPLE, &ssh("Mine", "example.com"));
    let rest = done.strip_prefix(EXAMPLE).expect("the example is kept");
    assert_eq!(
        rest.trim_start_matches('\n'),
        "[[profiles]]\nname = \"Mine\"\ntype = \"ssh\"\nhost = \"example.com\"\n"
    );
    // One blank line, or none where the example ends with one.
    assert!(rest.len() - rest.trim_start_matches('\n').len() <= 1);
    assert_eq!(
        done.matches("# [[profiles]]").count(),
        EXAMPLE.matches("# [[profiles]]").count()
    );
    let (settings, warnings) = read::read_whole(&done).unwrap();
    assert_eq!(warnings, []);
    assert_eq!(settings.profiles.len(), 1);
    assert_eq!(settings.profiles[0].name, "Mine");
    let plain = Settings {
        profiles: Vec::new(),
        ..settings
    };
    assert_eq!(plain, Settings::default());
    // And it can be taken out again, which gives the example as it was.
    assert_eq!(taken(&done, "Mine"), EXAMPLE);
}

#[test]
fn a_profile_that_the_file_has_by_its_name_is_not_added_whatever_the_case_of_it() {
    let text = "[[profiles]]\nname = \"Work\"\nprogram = \"a\"\n";
    for name in ["Work", "work", "WORK", "  work  "] {
        let error = refused(text, None, &program(name, "b"));
        assert!(error.contains("already"), "{error}");
        assert!(error.contains("a profile is called"), "{error}");
    }
    assert_eq!(
        names_of(&added(text, &program("Works", "b"))),
        ["Work", "Works"]
    );
}

#[test]
fn a_profile_that_would_not_be_read_back_as_it_is_is_not_added() {
    let error = refused("[font]\nsize = 18\n", None, &ssh("a", ""));
    assert!(error.contains("no `host`"), "{error}");
    assert!(error.contains("not written"), "{error}");
    let error = refused("", None, &program("", "x"));
    assert!(error.contains("no `name`"), "{error}");
}

// --- Replacing ---

/// A file with three profiles, the comments of a person and other tables
/// around them.
const THREE: &str = "# Mine.\n[font]\nsize = 18 # big\n\n# the first\n[[profiles]]\nname = \"One\"\n\
                     program = \"a.exe\" # inline\n# inside\n\n# about two\n[[profiles]]\n\
                     name = \"Two\"\nprogram = \"b.exe\"\n\n[[profiles]]\nname = \"Three\"\n\
                     program = \"c.exe\"\n\n[window]\nrows = 40\n";

#[test]
fn the_first_profile_of_three_is_replaced_in_its_place_and_nothing_else_changes() {
    let done = replaced(THREE, "One", &program("One", "new.exe"));
    assert_eq!(
        done,
        THREE.replace(
            "[[profiles]]\nname = \"One\"\nprogram = \"a.exe\" # inline\n",
            "[[profiles]]\nname = \"One\"\nprogram = \"new.exe\"\n"
        )
    );
    assert_eq!(names_of(&done), ["One", "Two", "Three"]);
    assert_eq!(profiles_of(&done)[0].program.as_deref(), Some("new.exe"));
}

#[test]
fn a_middle_profile_is_replaced_in_its_place() {
    let done = replaced(THREE, "Two", &ssh("Two", "example.com"));
    assert_eq!(
        done,
        THREE.replace(
            "[[profiles]]\nname = \"Two\"\nprogram = \"b.exe\"\n",
            "[[profiles]]\nname = \"Two\"\ntype = \"ssh\"\nhost = \"example.com\"\n"
        )
    );
    let found = profiles_of(&done);
    assert_eq!(found.len(), 3);
    assert_eq!(found[1].kind, Kind::Ssh);
    assert_eq!(found[1].ssh.host, "example.com");
}

#[test]
fn the_last_profile_is_replaced_in_its_place() {
    let done = replaced(THREE, "Three", &program("Three", "z.exe"));
    assert_eq!(done, THREE.replace("c.exe", "z.exe"));
    assert_eq!(names_of(&done), ["One", "Two", "Three"]);
}

#[test]
fn a_profile_that_is_renamed_or_changed_to_another_kind_keeps_its_place() {
    let done = replaced(THREE, "Two", &ssh("Zwei", "example.com"));
    assert_eq!(names_of(&done), ["One", "Zwei", "Three"]);
    let done = replaced(THREE, "One", &full_serial());
    let found = profiles_of(&done);
    assert_eq!(
        found
            .iter()
            .map(|profile| profile.name.as_str())
            .collect::<Vec<_>>(),
        ["Console", "Two", "Three"]
    );
    assert_eq!(found[0].kind, Kind::Serial);
    assert!(done.starts_with("# Mine.\n[font]\nsize = 18 # big\n\n# the first\n[[profiles]]\n"));
    assert!(done.ends_with("[window]\nrows = 40\n"));
}

#[test]
fn what_is_in_the_table_that_is_replaced_goes_with_it_and_what_is_around_it_stays() {
    let text = "# above\n\n[[profiles]]\n# about the name\nname = \"a\" # why\nprogram = \"x\"\n\
                env = { A = \"1\" } # more\n# last in the table\n\n# about b\n[[profiles]]\n\
                name = \"b\"\nprogram = \"y\"\n";
    let done = replaced(text, "a", &program("a", "new"));
    assert_eq!(
        done,
        "# above\n\n[[profiles]]\nname = \"a\"\nprogram = \"new\"\n# last in the table\n\n\
         # about b\n[[profiles]]\nname = \"b\"\nprogram = \"y\"\n"
    );
}

#[test]
fn a_profile_is_found_whatever_the_case_of_the_name_it_is_asked_for_by() {
    for name in ["Two", "two", "TWO", " two "] {
        let done = replaced(THREE, name, &program("Two", "q"));
        assert_eq!(names_of(&done), ["One", "Two", "Three"], "{name}");
        assert_eq!(profiles_of(&done)[1].program.as_deref(), Some("q"));
    }
}

#[test]
fn a_profile_may_change_the_case_of_its_own_name_and_may_not_take_another_s() {
    let done = replaced(THREE, "Two", &program("TWO", "b.exe"));
    assert_eq!(names_of(&done), ["One", "TWO", "Three"]);
    for name in ["Three", "three", "ONE"] {
        let error = refused(THREE, Some("Two"), &program(name, "b.exe"));
        assert!(error.contains("another profile is called"), "{error}");
    }
}

#[test]
fn a_profile_that_the_file_does_not_have_cannot_be_replaced() {
    let error = refused(THREE, Some("Four"), &program("Four", "x"));
    assert_eq!(error, "there is no profile called \"Four\" in the file");
    let error = refused("", Some("Four"), &program("Four", "x"));
    assert!(error.contains("no profile called"), "{error}");
    assert!(refused("[font]\nsize = 1\n", Some("a"), &program("a", "x")).contains("no profile"));
}

#[test]
fn a_replaced_table_is_one_with_windows_line_breaks_in_a_file_that_has_them() {
    let text = THREE.replace('\n', "\r\n");
    let done = replaced(&text, "Two", &ssh("Two", "h"));
    assert_eq!(done.matches('\n').count(), done.matches("\r\n").count());
    assert_eq!(names_of(&done), ["One", "Two", "Three"]);
    assert_eq!(
        done,
        text.replace(
            "[[profiles]]\r\nname = \"Two\"\r\nprogram = \"b.exe\"\r\n",
            "[[profiles]]\r\nname = \"Two\"\r\ntype = \"ssh\"\r\nhost = \"h\"\r\n"
        )
    );
    // A mark at the start, and the table that is the first thing after it.
    let marked = "\u{feff}[[profiles]]\r\nname = \"a\"\r\nprogram = \"x\"\r\n";
    assert_eq!(
        replaced(marked, "a", &program("a", "y")),
        "\u{feff}[[profiles]]\r\nname = \"a\"\r\nprogram = \"y\"\r\n"
    );
}

#[test]
fn a_table_at_the_end_of_a_file_with_no_line_break_is_replaced_by_one_with_none() {
    let text = "[font]\nsize = 1\n\n[[profiles]]\nname = \"a\"\nprogram = \"x\"";
    assert_eq!(
        replaced(text, "a", &program("a", "y")),
        "[font]\nsize = 1\n\n[[profiles]]\nname = \"a\"\nprogram = \"y\""
    );
    assert_eq!(taken(text, "a"), "[font]\nsize = 1\n");
}

#[test]
fn a_header_in_a_string_or_a_comment_is_not_the_header_of_a_table() {
    let text = "# [[profiles]]\n# name = \"fake\"\n[shell]\nprogram = \"\"\"\n[[profiles]]\n\
                name = \"fake\"\n\"\"\"\n\n# [[profiles]]\n[[profiles]]\nname = \"real\"\n\
                program = \"x\"\ndescription = \"\"\"\n[[profiles]]\n[window]\n\"\"\"\n\n\
                [window]\nrows = 40\n";
    let (settings, warnings) = read::read_whole(text).unwrap();
    // `description` is not a key of a profile, which is all the warning is.
    assert_eq!(warnings.len(), 1);
    assert_eq!(settings.profiles.len(), 1);
    let done = replaced(text, "real", &program("real", "y"));
    assert_eq!(
        done,
        "# [[profiles]]\n# name = \"fake\"\n[shell]\nprogram = \"\"\"\n[[profiles]]\n\
         name = \"fake\"\n\"\"\"\n\n# [[profiles]]\n[[profiles]]\nname = \"real\"\n\
         program = \"y\"\n\n[window]\nrows = 40\n"
    );
    // The comment above the table stays where it is, and so does the blank
    // line that was below the table.
    assert_eq!(
        taken(text, "real"),
        "# [[profiles]]\n# name = \"fake\"\n[shell]\nprogram = \"\"\"\n[[profiles]]\n\
         name = \"fake\"\n\"\"\"\n\n# [[profiles]]\n\n[window]\nrows = 40\n"
    );
}

#[test]
fn a_profile_with_tables_of_its_own_is_replaced_with_them() {
    let text = "[[profiles]]\nname = \"a\"\nprogram = \"x\"\n\n[profiles.env]\nA = \"1\"\n\n\
                [[profiles.login_script]]\nexpect = \"a\"\nsend = \"b\"\n\n\
                [[profiles]]\nname = \"b\"\nprogram = \"y\"\n";
    assert_eq!(profiles_of(text)[0].login_script.len(), 1);
    let done = replaced(text, "a", &program("a", "z"));
    assert_eq!(
        done,
        "[[profiles]]\nname = \"a\"\nprogram = \"z\"\n\n[[profiles]]\nname = \"b\"\nprogram = \"y\"\n"
    );
    assert_eq!(
        taken(text, "a"),
        "[[profiles]]\nname = \"b\"\nprogram = \"y\"\n"
    );
    assert_eq!(
        taken(text, "b"),
        text.split("\n\n[[profiles]]\nname = \"b\"")
            .next()
            .unwrap()
            .to_owned()
            + "\n"
    );
}

#[test]
fn a_profile_that_is_in_pieces_in_the_file_is_not_changed() {
    let text = "[[profiles]]\nname = \"a\"\nprogram = \"x\"\n[window]\nrows = 40\n[profiles.env]\nA = \"1\"\n";
    for error in [
        refused(text, Some("a"), &program("a", "y")),
        take_profile(text, "a").unwrap_err(),
    ] {
        assert!(error.contains("by hand"), "{error}");
    }
}

#[test]
fn a_profile_that_has_the_name_of_one_that_is_left_out_is_not_changed_to_uncover_it() {
    // The second is left out by the reader, as another has its name. With
    // the first renamed or taken out it would be a profile of its own, which
    // is not what was asked for.
    let text = "[[profiles]]\nname = \"a\"\nprogram = \"x\"\n\n[[profiles]]\nname = \"A\"\n\
                program = \"y\"\n";
    let (settings, warnings) = read::read_whole(text).unwrap();
    assert_eq!((settings.profiles.len(), warnings.len()), (1, 1));
    let error = refused(text, Some("a"), &program("b", "x"));
    assert!(error.contains("by hand"), "{error}");
    let error = take_profile(text, "a").unwrap_err();
    assert!(error.contains("by hand"), "{error}");
    // As it is, the same profile may be changed, as the other is still left out.
    let done = replaced(text, "a", &program("a", "z"));
    assert_eq!(done, text.replacen("\"x\"", "\"z\"", 1));
}

// --- Taking out ---

#[test]
fn the_only_profile_is_taken_out_with_nothing_left_of_it() {
    assert_eq!(
        taken("[[profiles]]\nname = \"a\"\nprogram = \"x\"\n", "a"),
        ""
    );
    assert_eq!(
        taken(
            "# mine\n\n[[profiles]]\nname = \"a\"\nprogram = \"x\"\n",
            "a"
        ),
        "# mine\n"
    );
    assert_eq!(
        taken(
            "[font]\nsize = 1\n\n[[profiles]]\nname = \"a\"\nprogram = \"x\"\n\n",
            "a"
        ),
        "[font]\nsize = 1\n\n"
    );
    assert_eq!(
        taken(
            "\u{feff}[[profiles]]\r\nname = \"a\"\r\nprogram = \"x\"\r\n\r\n[font]\r\nsize = 1\r\n",
            "a"
        ),
        "\u{feff}[font]\r\nsize = 1\r\n"
    );
}

#[test]
fn the_first_profile_is_taken_out_and_the_comments_around_it_stay() {
    let done = taken(THREE, "One");
    assert_eq!(
        done,
        "# Mine.\n[font]\nsize = 18 # big\n\n# the first\n# inside\n\n# about two\n[[profiles]]\n\
         name = \"Two\"\nprogram = \"b.exe\"\n\n[[profiles]]\nname = \"Three\"\n\
         program = \"c.exe\"\n\n[window]\nrows = 40\n"
    );
    assert_eq!(names_of(&done), ["Two", "Three"]);
}

#[test]
fn a_middle_profile_is_taken_out_with_the_blank_line_that_separated_it() {
    let text = "[[profiles]]\nname = \"one\"\nprogram = \"a\"\n\n[[profiles]]\nname = \"two\"\n\
                program = \"b\"\n\n[[profiles]]\nname = \"three\"\nprogram = \"c\"\n";
    assert_eq!(
        taken(text, "two"),
        "[[profiles]]\nname = \"one\"\nprogram = \"a\"\n\n[[profiles]]\nname = \"three\"\n\
         program = \"c\"\n"
    );
    assert_eq!(names_of(&taken(THREE, "Two")), ["One", "Three"]);
    assert_eq!(
        taken(THREE, "Two"),
        "# Mine.\n[font]\nsize = 18 # big\n\n# the first\n[[profiles]]\nname = \"One\"\n\
         program = \"a.exe\" # inline\n# inside\n\n# about two\n\n[[profiles]]\nname = \"Three\"\n\
         program = \"c.exe\"\n\n[window]\nrows = 40\n"
    );
}

#[test]
fn the_last_profile_is_taken_out_and_the_blank_line_before_the_next_table_stays_one() {
    assert_eq!(
        taken(THREE, "Three"),
        "# Mine.\n[font]\nsize = 18 # big\n\n# the first\n[[profiles]]\nname = \"One\"\n\
         program = \"a.exe\" # inline\n# inside\n\n# about two\n[[profiles]]\nname = \"Two\"\n\
         program = \"b.exe\"\n\n[window]\nrows = 40\n"
    );
    let text = "[font]\nsize = 1\n\n[[profiles]]\nname = \"a\"\nprogram = \"x\"\n\n\
                [[profiles]]\nname = \"b\"\nprogram = \"y\"\n";
    assert_eq!(
        taken(text, "b"),
        "[font]\nsize = 1\n\n[[profiles]]\nname = \"a\"\nprogram = \"x\"\n"
    );
}

#[test]
fn a_profile_is_taken_out_whatever_the_case_of_the_name() {
    for name in ["One", "one", "ONE", " one"] {
        assert_eq!(names_of(&taken(THREE, name)), ["Two", "Three"], "{name}");
    }
}

#[test]
fn a_profile_that_the_file_does_not_have_cannot_be_taken_out() {
    for text in [THREE, "", "[font]\nsize = 1\n"] {
        let error = take_profile(text, "Four").unwrap_err();
        assert_eq!(error, "there is no profile called \"Four\" in the file");
    }
}

#[test]
fn no_two_blank_lines_are_left_where_a_profile_was_taken_out() {
    // Whichever of the profiles goes, of files with a blank line between
    // each table.
    let text = "[font]\nsize = 1\n\n[[profiles]]\nname = \"a\"\nprogram = \"x\"\n\n\
                [[profiles]]\nname = \"b\"\nprogram = \"y\"\n\n[[profiles]]\nname = \"c\"\n\
                program = \"z\"\n\n[window]\nrows = 40\n";
    for name in ["a", "b", "c"] {
        let done = taken(text, name);
        assert!(!done.contains("\n\n\n"), "{name}: {done:?}");
        assert!(done.starts_with("[font]\nsize = 1\n\n"), "{name}");
        assert!(done.ends_with("\n\n[window]\nrows = 40\n"), "{name}");
    }
}

#[test]
fn putting_a_profile_in_and_taking_it_out_gives_the_file_back() {
    let texts = [
        "",
        "# a comment\n",
        "[font]\nsize = 18\n",
        "\u{feff}[font]\r\nsize = 18\r\n",
        "[[profiles]]\nname = \"one\"\nprogram = \"a\"\n",
        THREE,
        EXAMPLE,
    ];
    for text in texts {
        let done = added(text, &ssh("New one", "h"));
        assert_eq!(taken(&done, "New one"), text, "{text:?}");
    }
}

// --- Files that cannot be changed with certainty ---

#[test]
fn profiles_written_otherwise_than_as_tables_are_not_changed_and_the_user_is_told() {
    for text in [
        "profiles = [{ name = \"a\", program = \"x\" }]\n",
        "profiles = [\n  { name = \"a\", program = \"x\" },\n]\n[font]\nsize = 1\n",
        "profiles = []\n",
        "profiles = 3\n",
        "[profiles]\nname = \"a\"\nprogram = \"x\"\n",
        "profiles.name = \"a\"\n",
    ] {
        let errors = [
            refused(text, None, &program("b", "y")),
            refused(text, Some("a"), &program("b", "y")),
            take_profile(text, "a").unwrap_err(),
        ];
        for error in errors {
            assert!(error.contains("by hand"), "{text:?}: {error}");
            assert!(error.contains("[[profiles]]"), "{text:?}: {error}");
        }
    }
}

#[test]
fn a_file_that_is_not_toml_is_not_changed_and_the_user_is_told() {
    for text in [
        "[font\nsize = 1\n",
        "a = \nb = 2\n",
        "[[profiles]\nname = \"a\"\n",
    ] {
        let errors = [
            refused(text, None, &program("b", "y")),
            refused(text, Some("a"), &program("b", "y")),
            take_profile(text, "a").unwrap_err(),
        ];
        for error in errors {
            assert!(error.contains("not valid TOML"), "{text:?}: {error}");
            assert!(error.contains("put that right first"), "{text:?}: {error}");
        }
    }
}

#[test]
fn a_file_that_the_reader_warns_of_for_other_reasons_is_changed_all_the_same() {
    let text =
        "[font]\nsize = \"big\"\nunknown = 1\n\n[[profiles]]\nname = \"a\"\nprogram = \"x\"\n";
    let done = added(text, &program("b", "y"));
    assert!(done.starts_with(text));
    let done = replaced(text, "a", &program("a", "z"));
    assert_eq!(done, text.replace("\"x\"", "\"z\""));
    assert_eq!(taken(text, "a"), "[font]\nsize = \"big\"\nunknown = 1\n");
}

// --- What a profile would be warned of ---

#[test]
fn a_good_profile_has_no_problems() {
    for profile in [
        program("a", "x"),
        ssh("b", "h"),
        full_program(),
        full_ssh(),
        full_telnet(),
        full_serial(),
        apart_serial(),
    ] {
        assert_eq!(
            profile_problems(&profile),
            [] as [&str; 0],
            "{}",
            profile.name
        );
    }
}

#[test]
fn a_profile_with_no_name_or_a_blank_one_has_a_problem() {
    for name in ["", " ", "\t\n"] {
        let problems = profile_problems(&program(name, "x"));
        assert_eq!(
            problems,
            ["a profile has no `name`; it is ignored"],
            "{name:?}"
        );
    }
}

#[test]
fn a_profile_with_nothing_to_run_has_a_problem_for_each_kind() {
    let cases = [
        (program("a", ""), "no `program`"),
        (
            Profile {
                program: None,
                ..program("a", "x")
            },
            "no `program`",
        ),
        (ssh("a", ""), "`type = \"ssh\"` and has no `host`"),
        (
            Profile {
                kind: Kind::Telnet,
                ..ssh("a", "")
            },
            "`type = \"telnet\"` and has no `host`",
        ),
        (
            Profile {
                name: "a".to_owned(),
                kind: Kind::Serial,
                ..Profile::default()
            },
            "`type = \"serial\"` and has no `port`",
        ),
    ];
    for (profile, said) in cases {
        let problems = profile_problems(&profile);
        assert_eq!(problems.len(), 1, "{problems:?}");
        assert!(problems[0].contains(said), "{problems:?}");
        assert!(problems[0].contains("profile \"a\""), "{problems:?}");
    }
}

#[test]
fn a_colour_scheme_that_there_is_none_of_has_a_problem_that_says_which_it_may_be() {
    let profile = Profile {
        color_scheme: Some("Dracul".to_owned()),
        ..program("a", "x")
    };
    let problems = profile_problems(&profile);
    assert_eq!(problems.len(), 1, "{problems:?}");
    assert!(
        problems[0].contains("unknown colour scheme \"Dracul\""),
        "{problems:?}"
    );
    assert!(
        problems[0].contains("did you mean \"Dracula\"?"),
        "{problems:?}"
    );
    // Every scheme there is, in whichever case, is not a problem.
    for scheme in schemes::ALL {
        for name in [scheme.name.to_owned(), scheme.name.to_uppercase()] {
            let profile = Profile {
                color_scheme: Some(name),
                ..program("a", "x")
            };
            assert_eq!(
                profile_problems(&profile),
                [] as [&str; 0],
                "{}",
                scheme.name
            );
        }
    }
}

#[test]
fn a_key_that_the_kind_of_the_profile_has_not_is_a_problem_that_names_the_key() {
    let local_with_a_host = Profile {
        ssh: Connection {
            host: "h".to_owned(),
            ..Connection::default()
        },
        ..program("a", "x")
    };
    let problems = profile_problems(&local_with_a_host);
    assert_eq!(problems.len(), 1, "{problems:?}");
    assert!(problems[0].starts_with("host: only "), "{problems:?}");
    assert!(problems[0].contains("`type = \"ssh\"`"), "{problems:?}");

    let ssh_with_a_program = Profile {
        program: Some("x".to_owned()),
        ..ssh("a", "h")
    };
    let problems = profile_problems(&ssh_with_a_program);
    assert_eq!(problems.len(), 1, "{problems:?}");
    assert!(problems[0].starts_with("program: only "), "{problems:?}");

    let telnet_with_a_user = Profile {
        kind: Kind::Telnet,
        ssh: Connection {
            host: "h".to_owned(),
            user: Some("me".to_owned()),
            ..Connection::default()
        },
        ..Profile::default()
    };
    let telnet_with_a_user = Profile {
        name: "a".to_owned(),
        ..telnet_with_a_user
    };
    let problems = profile_problems(&telnet_with_a_user);
    assert!(problems[0].starts_with("user: only "), "{problems:?}");

    let ssh_with_a_baud = Profile {
        serial: Serial {
            baud: Some(9600),
            ..Serial::default()
        },
        ..ssh("a", "h")
    };
    assert!(profile_problems(&ssh_with_a_baud)[0].starts_with("baud: only "));
}

#[test]
fn a_port_of_the_wrong_kind_is_a_problem() {
    let serial_with_a_number = Profile {
        name: "a".to_owned(),
        kind: Kind::Serial,
        ssh: Connection {
            port: Some(22),
            ..Connection::default()
        },
        ..Profile::default()
    };
    let problems = profile_problems(&serial_with_a_number);
    assert!(
        problems
            .iter()
            .any(|problem| problem.starts_with("port: expected the name of a serial port")),
        "{problems:?}"
    );
    let ssh_with_a_name = Profile {
        serial: Serial {
            port: "COM3".to_owned(),
            ..Serial::default()
        },
        ..ssh("a", "h")
    };
    let problems = profile_problems(&ssh_with_a_name);
    assert!(
        problems
            .iter()
            .any(|problem| problem.starts_with("port: expected a whole number")),
        "{problems:?}"
    );
}

#[test]
fn a_group_that_is_blank_a_variable_that_is_not_one_and_a_number_not_taken_are_problems() {
    let blank = Profile {
        group: Some("  ".to_owned()),
        ..program("a", "x")
    };
    let problems = profile_problems(&blank);
    assert_eq!(problems.len(), 1);
    assert!(problems[0].starts_with("group: "), "{problems:?}");

    let twice = Profile {
        env: vec![
            ("A".to_owned(), "1".to_owned()),
            ("A".to_owned(), "2".to_owned()),
        ],
        ..program("a", "x")
    };
    assert_eq!(
        profile_problems(&twice),
        ["env: the variable \"A\" is given twice"]
    );

    let bits = Profile {
        serial: Serial {
            data_bits: Some("9".to_owned()),
            ..apart_serial().serial
        },
        ..apart_serial()
    };
    let problems = profile_problems(&bits);
    assert!(
        problems[0].starts_with("data_bits: expected a whole number from 5 to 8"),
        "{problems:?}"
    );

    let port = Profile {
        ssh: Connection {
            port: Some(0),
            ..ssh("a", "h").ssh
        },
        ..ssh("a", "h")
    };
    // The reader takes a port from 1 to 65535.
    assert!(
        profile_problems(&port)[0].starts_with("port: expected a whole number from 1 to 65535")
    );
    let keepalive = Profile {
        ssh: Connection {
            keepalive: Some(0),
            ..ssh("a", "h").ssh
        },
        ..ssh("a", "h")
    };
    assert!(profile_problems(&keepalive)[0].starts_with("keepalive: "));
}

#[test]
fn every_problem_of_a_profile_is_told_and_not_only_the_first() {
    let profile = Profile {
        color_scheme: Some("nothing".to_owned()),
        group: Some(" ".to_owned()),
        ssh: Connection {
            host: "h".to_owned(),
            ..Connection::default()
        },
        ..program("a", "x")
    };
    assert_eq!(profile_problems(&profile).len(), 3);
}

#[test]
fn what_only_the_app_can_tell_is_not_a_problem_here() {
    // Words of a frame, a host that ssh would not take: these are for the
    // app, which knows what a serial port has and what ssh is asked for.
    let serial = Profile {
        serial: Serial {
            frame: Some("not a frame".to_owned()),
            parity: Some("sometimes".to_owned()),
            flow_control: Some("by hand".to_owned()),
            input_newline: Some("whatever".to_owned()),
            ..full_serial().serial
        },
        ..full_serial()
    };
    assert_eq!(profile_problems(&serial), [] as [&str; 0]);
    assert_eq!(
        profile_problems(&ssh("a", "-oProxyCommand=x")),
        [] as [&str; 0]
    );
}

// --- Tables as the file writes them ---

#[test]
fn profiles_with_other_tables_between_them_are_changed_where_they_are() {
    let text = "[[profiles]]\nname = \"a\"\nprogram = \"x\"\n[window]\nrows = 40\n\
                [[profiles]]\nname = \"b\"\nprogram = \"y\"\n[font]\nsize = 9\n";
    assert_eq!(
        replaced(text, "a", &program("a", "z")),
        text.replacen("\"x\"", "\"z\"", 1)
    );
    assert_eq!(
        replaced(text, "b", &program("b", "z")),
        text.replacen("\"y\"", "\"z\"", 1)
    );
    assert_eq!(
        taken(text, "a"),
        "[window]\nrows = 40\n[[profiles]]\nname = \"b\"\nprogram = \"y\"\n[font]\nsize = 9\n"
    );
    assert_eq!(
        taken(text, "b"),
        "[[profiles]]\nname = \"a\"\nprogram = \"x\"\n[window]\nrows = 40\n[font]\nsize = 9\n"
    );
}

#[test]
fn a_header_with_quotes_blanks_a_comment_and_an_indent_is_found_all_the_same() {
    let text =
        "  [[ \"profiles\" ]]  # mine\n  name = \"a\"\n  program = \"x\"\n\n[window]\nrows = 40\n";
    assert_eq!(names_of(text), ["a"]);
    assert_eq!(
        replaced(text, "a", &program("a", "y")),
        "[[profiles]]\nname = \"a\"\nprogram = \"y\"\n\n[window]\nrows = 40\n"
    );
    assert_eq!(taken(text, "a"), "[window]\nrows = 40\n");
}

#[test]
fn what_follows_the_last_table_of_a_file_stays_when_it_is_replaced_or_taken_out() {
    let text = "[[profiles]]\nname = \"a\"\nprogram = \"x\"\n\n# the end\n";
    assert_eq!(
        replaced(text, "a", &program("a", "y")),
        "[[profiles]]\nname = \"a\"\nprogram = \"y\"\n\n# the end\n"
    );
    assert_eq!(taken(text, "a"), "# the end\n");
}

#[test]
fn a_file_that_ends_with_a_blank_line_loses_it_when_its_last_table_is_taken_out() {
    // The blank line that separated the table from what was above it goes
    // with it, and the file ends with the line that was above.
    let done = added("[font]\nsize = 18\n\n", &program("a", "x"));
    assert_eq!(taken(&done, "a"), "[font]\nsize = 18\n");
}

#[test]
fn a_table_in_one_piece_with_a_script_of_tables_is_read_whole() {
    let text = "[[profiles]]\nname = \"a\"\nprogram = \"x\"\n[[profiles.login_script]]\n\
                expect = \"1\"\nsend = \"2\"\n[[profiles.login_script]]\nexpect = \"3\"\nsend = \"4\"\n";
    assert_eq!(profiles_of(text)[0].login_script.len(), 2);
    assert_eq!(
        replaced(text, "a", &program("a", "y")),
        "[[profiles]]\nname = \"a\"\nprogram = \"y\"\n"
    );
    assert_eq!(taken(text, "a"), "");
}

// --- What a change has to check out as ---

/// The settings and the warnings of `text`, as they are read.
fn read_of(text: &str) -> (Settings, Vec<Warning>) {
    read::read_whole(text).unwrap()
}

#[test]
fn a_change_that_is_to_anything_but_the_profiles_does_not_check_out() {
    let text = "[font]\nsize = 18\n\n[[profiles]]\nname = \"a\"\nprogram = \"x\"\n";
    let before = read_of(text);
    let mut expected = before.0.profiles.clone();
    expected[0].program = Some("y".to_owned());
    let at = text.find("[[profiles]]").unwrap();
    let block = at..text.len();
    // As it should be.
    let good = text.replace("\"x\"", "\"y\"");
    let put = Some(block.clone());
    assert_eq!(
        verified(
            text,
            &before,
            &good,
            expected.clone(),
            put.clone(),
            put.clone()
        ),
        Ok(())
    );
    // The font changes too.
    let font = good.replace("18", "20");
    let error = verified(
        text,
        &before,
        &font,
        expected.clone(),
        put.clone(),
        put.clone(),
    );
    assert!(error.unwrap_err().contains("read differently"));
    // The profile is not what it is wanted to be.
    let other = good.replace("\"y\"", "\"z\"");
    let error = verified(
        text,
        &before,
        &other,
        expected.clone(),
        put.clone(),
        put.clone(),
    );
    assert!(error.unwrap_err().contains("read differently"));
    // It is not even TOML.
    let broken = good.replace("\"y\"", "y");
    let error = verified(text, &before, &broken, expected, put.clone(), put);
    assert!(error.unwrap_err().contains("not valid TOML"));
}

#[test]
fn a_change_that_brings_a_warning_the_file_did_not_have_does_not_check_out() {
    let text = "[font]\nsize = 18\n\n[[profiles]]\nname = \"a\"\nprogram = \"x\"\n";
    let before = read_of(text);
    let expected = before.0.profiles.clone();
    let block = Some(text.find("[[profiles]]").unwrap()..text.len());
    // A key that nothing has, in the font: it changes no setting.
    let outside = text.replace("size = 18", "size = 18\nsiez = 1");
    let error = verified(
        text,
        &before,
        &outside,
        expected.clone(),
        block.clone(),
        block.clone(),
    );
    assert!(error.unwrap_err().contains("warned of"));
    // The same, in the table that was put in.
    let inside = format!("{text}colour = 1\n");
    let block = Some(text.find("[[profiles]]").unwrap()..inside.len());
    let error = verified(text, &before, &inside, expected, None, block);
    let error = error.unwrap_err();
    assert!(error.contains("it would be warned of"), "{error}");
    assert!(error.contains("profiles.colour"), "{error}");
}

#[test]
fn warnings_that_the_file_had_and_still_has_are_the_same_wherever_their_lines_have_moved_to() {
    let text = "[font]\nsiez = 1\n\n[[profiles]]\nname = \"a\"\nprogram = \"x\"\nflavour = 2\n\n\
                [window]\nrowz = 4\n";
    let before = read_of(text);
    assert_eq!(before.1.len(), 3);
    // The table with a warning of its own is replaced by one with none, and
    // what is below it moves up.
    let done = replaced(text, "a", &program("a", "y"));
    assert_eq!(
        done,
        "[font]\nsiez = 1\n\n[[profiles]]\nname = \"a\"\nprogram = \"y\"\n\n[window]\nrowz = 4\n"
    );
    assert_eq!(read_of(&done).1.len(), 2);
    assert_eq!(taken(text, "a"), "[font]\nsiez = 1\n\n[window]\nrowz = 4\n");
}

// --- Whatever the file is like ---

/// A small deterministic source of numbers, for layouts that are made up.
struct Dice(u64);

impl Dice {
    fn roll(&mut self, sides: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % sides as u64) as usize
    }
}

/// A file made of pieces, each a whole number of lines: those of the profiles,
/// which are the `[[profiles]]` tables, and the rest.
struct Layout {
    /// Each piece and, for a profile, the number of it.
    pieces: Vec<(Option<usize>, String)>,
    profiles: usize,
}

impl Layout {
    fn made_by(dice: &mut Dice) -> Layout {
        let mut pieces: Vec<(Option<usize>, String)> = Vec::new();
        let mut tables = vec![
            "[window]\nrows = 40\n",
            "[font]\nsize = 18\n",
            "[tabs]\nshow_index = true\n",
        ];
        let mut profiles = 0;
        if dice.roll(3) == 0 {
            pieces.push((None, "scrollback = 1000\n".to_owned()));
        }
        for _ in 0..1 + dice.roll(9) {
            match dice.roll(8) {
                0 => pieces.push((None, "\n".to_owned())),
                1 => pieces.push((None, "# a comment\n".to_owned())),
                2 => pieces.push((None, "# [[profiles]]\n# name = \"fake\"\n".to_owned())),
                3 if !tables.is_empty() => {
                    let table = tables.remove(dice.roll(tables.len()));
                    pieces.push((None, table.to_owned()));
                }
                _ => {
                    let name = format!("p{profiles}");
                    let mut piece = format!("[[profiles]]\nname = \"{name}\"\nprogram = \"x\"\n");
                    match dice.roll(6) {
                        0 => piece.push_str("env = { A = \"1\" } # inline\n"),
                        1 => piece.push_str("# mid\nenv.B = \"2\"\n"),
                        2 => piece.push_str("note = \"\"\"\n[[profiles]]\n[window]\n\"\"\"\n"),
                        3 => piece.push_str("\n[profiles.env]\nC = \"3\"\n"),
                        4 => piece
                            .push_str("[[profiles.login_script]]\nexpect = \"a\"\nsend = \"b\"\n"),
                        _ => {}
                    }
                    pieces.push((Some(profiles), piece));
                    profiles += 1;
                }
            }
        }
        Layout { pieces, profiles }
    }

    fn text(&self) -> String {
        self.pieces
            .iter()
            .map(|(_, piece)| piece.as_str())
            .collect()
    }
}

#[test]
fn whatever_the_layout_of_the_file_a_profile_is_found_and_changed_where_it_is() {
    let mut dice = Dice(0x2545_F491_4F6C_DD1D);
    for _ in 0..120 {
        let layout = Layout::made_by(&mut dice);
        let text = layout.text();
        let names = |text: &str| -> Vec<String> {
            let (settings, _) = read::read_whole(text).unwrap();
            settings
                .profiles
                .into_iter()
                .map(|profile| profile.name)
                .collect()
        };
        let all: Vec<String> = (0..layout.profiles)
            .map(|index| format!("p{index}"))
            .collect();
        assert_eq!(names(&text), all, "{text:?}");

        // Added: after all of it, or as all of it where it is only blanks.
        let done = added(&text, &ssh("new", "h"));
        let table = table_of(&ssh("new", "h"), Line("\n"));
        let before = if text.trim().is_empty() {
            String::new()
        } else if text.ends_with("\n\n") {
            text.clone()
        } else {
            format!("{text}\n")
        };
        assert_eq!(done, format!("{before}{table}"), "{text:?}");

        for index in 0..layout.profiles {
            let name = format!("p{index}");
            // Replaced: in the place of its own piece, and no other.
            let replacement = ssh(&format!("r{index}"), "h");
            let expected: String = layout
                .pieces
                .iter()
                .map(|(profile, piece)| match profile {
                    Some(at) if *at == index => table_of(&replacement, Line("\n")),
                    _ => piece.clone(),
                })
                .collect();
            let done = put_profile(&text, Some(&name), &replacement)
                .unwrap_or_else(|error| panic!("{text:?}: {error}"));
            // A piece of the profile may have had lines of its own that are
            // not keys: the blank line before a table of its own.
            let mut wanted = all.clone();
            wanted[index] = format!("r{index}");
            assert_eq!(names(&done), wanted, "{text:?}");
            let without_blanks = |text: &str| text.replace("\n\n", "\n");
            assert_eq!(without_blanks(&done), without_blanks(&expected), "{text:?}");

            // Taken out: every other piece stays, in order, and its own is gone.
            let done =
                take_profile(&text, &name).unwrap_or_else(|error| panic!("{text:?}: {error}"));
            let mut wanted = all.clone();
            wanted.remove(index);
            assert_eq!(names(&done), wanted, "{text:?}");
            assert!(!done.contains(&format!("name = \"{name}\"")), "{text:?}");
            let mut rest = done.as_str();
            for (profile, piece) in &layout.pieces {
                // A blank line may go with the table, to leave no two in a row.
                if *profile == Some(index) || piece.trim().is_empty() {
                    continue;
                }
                let Some(at) = rest.find(piece.as_str()) else {
                    panic!("{piece:?} is gone from {done:?}, taken from {text:?}");
                };
                rest = &rest[at + piece.len()..];
            }
            // No more blank lines in a row than the file had.
            assert!(
                done.matches("\n\n\n").count() <= text.matches("\n\n\n").count(),
                "{done:?}"
            );
        }
    }
}
