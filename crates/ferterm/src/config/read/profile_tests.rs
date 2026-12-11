//! Tests of reading the profiles and the `[shell]` keys about them.

use super::*;
use crate::config::profile::{Connection, LoginStep, Place};
use crate::config::{Kind, OnExit, Profile, Serial, Shell};

/// The settings of a text that must read without a warning.
fn settings(text: &str) -> Settings {
    let (settings, warnings) = read(text);
    let said: Vec<String> = warnings.iter().map(ToString::to_string).collect();
    assert_eq!(said, [] as [&str; 0], "{text:?}");
    settings
}

/// What a text was warned of.
fn warnings(text: &str) -> Vec<String> {
    read(text).1.iter().map(ToString::to_string).collect()
}

/// The profiles of a text that must read without a warning.
fn profiles(text: &str) -> Vec<Profile> {
    let (settings, warnings) = read(text);
    let said: Vec<String> = warnings.iter().map(ToString::to_string).collect();
    assert_eq!(said, [] as [&str; 0], "{text:?}");
    settings.profiles
}

/// The profiles of a text and what it was warned of.
fn read_profiles(text: &str) -> (Vec<Profile>, Vec<String>) {
    let (settings, warnings) = read(text);
    (
        settings.profiles,
        warnings.iter().map(ToString::to_string).collect(),
    )
}

/// The names of the profiles of `text`.
fn names(text: &str) -> Vec<String> {
    read_profiles(text)
        .0
        .into_iter()
        .map(|profile| profile.name)
        .collect()
}

fn program(name: &str, program: &str) -> Profile {
    Profile {
        name: name.to_owned(),
        program: Some(program.to_owned()),
        ..Profile::default()
    }
}

// --- What is applied ---

#[test]
fn a_profile_that_runs_a_program_is_read_with_every_key_it_has() {
    let text = r##"
[[profiles]]
name = "Ubuntu"
program = 'C:\Windows\System32\wsl.exe'
args = ["-d", "Ubuntu"]
directory = '\\wsl$\Ubuntu\home\me'
env = { TERM = "xterm-256color", EDITOR = "nvim" }
tab_color = "#E95420"
color_scheme = "Solarized Dark"
dynamic_title = false
on_exit = "reconnect"
"##;
    let expected = Profile {
        place: Place(Some(2)),
        name: "Ubuntu".to_owned(),
        group: None,
        kind: Kind::Program,
        program: Some(r"C:\Windows\System32\wsl.exe".to_owned()),
        args: vec!["-d".to_owned(), "Ubuntu".to_owned()],
        directory: Some(r"\\wsl$\Ubuntu\home\me".to_owned()),
        env: vec![
            ("TERM".to_owned(), "xterm-256color".to_owned()),
            ("EDITOR".to_owned(), "nvim".to_owned()),
        ],
        tab_color: Some([0xE9, 0x54, 0x20]),
        color_scheme: Some("Solarized Dark".to_owned()),
        dynamic_title: Some(false),
        on_exit: Some(OnExit::Reconnect),
        login_script: Vec::new(),
        ssh: Connection::default(),
        serial: Serial::default(),
    };
    assert_eq!(profiles(text), [expected]);
}

#[test]
fn a_profile_that_connects_is_read_with_every_key_it_has() {
    let text = r##"
[[profiles]]
name = "Work"
type = "ssh"
host = "build.example.com"
port = 2222
user = "me"
identity_file = '~\.ssh\work'
jump_host = "me@bastion:2200"
local_forwards = ["8080:localhost:80", "5432:db:5432"]
remote_forwards = ["9000:localhost:9000"]
dynamic_forwards = ["1080"]
agent_forwarding = true
x11 = true
keepalive = 30
args = ["-v"]
tab_color = "#0A0B0C"
color_scheme = "Dracula"
directory = "ignored by ssh, kept for the profile"
on_exit = "close"
"##;
    let found = profiles(text);
    let [work] = &found[..] else {
        panic!("{found:?}");
    };
    assert_eq!(work.kind, Kind::Ssh);
    assert_eq!(work.program, None);
    assert_eq!(work.args, ["-v"]);
    assert_eq!(work.on_exit, Some(OnExit::Close));
    assert_eq!(work.tab_color, Some([10, 11, 12]));
    assert_eq!(
        work.ssh,
        Connection {
            host: "build.example.com".to_owned(),
            port: Some(2222),
            user: Some("me".to_owned()),
            identity_file: Some(r"~\.ssh\work".to_owned()),
            jump_host: Some("me@bastion:2200".to_owned()),
            local_forwards: vec!["8080:localhost:80".to_owned(), "5432:db:5432".to_owned()],
            remote_forwards: vec!["9000:localhost:9000".to_owned()],
            dynamic_forwards: vec!["1080".to_owned()],
            agent_forwarding: true,
            x11: true,
            keepalive: Some(30),
        }
    );
}

#[test]
fn what_a_profile_leaves_out_is_not_set() {
    let found = profiles("[[profiles]]\nname = \"a\"\nprogram = \"cmd.exe\"\n");
    assert_eq!(found, [program("a", "cmd.exe")]);
    let found = profiles("[[profiles]]\nname = \"b\"\ntype = \"ssh\"\nhost = \"h\"\n");
    let [ssh] = &found[..] else {
        panic!("{found:?}");
    };
    assert_eq!(
        ssh.ssh,
        Connection {
            host: "h".to_owned(),
            ..Connection::default()
        }
    );
    assert_eq!(
        (
            ssh.on_exit,
            ssh.tab_color,
            &ssh.color_scheme,
            &ssh.directory
        ),
        (None, None, &None, &None)
    );
    assert!(ssh.env.is_empty() && ssh.args.is_empty());
}

#[test]
fn the_profiles_come_in_the_order_of_the_file_whatever_is_between_them() {
    let text = "[[profiles]]\nname = \"one\"\nprogram = \"a\"\n[window]\nrows = 40\n\
                [[profiles]]\nname = \"two\"\nprogram = \"b\"\n[[profiles]]\nname = \"three\"\n\
                program = \"c\"\n";
    let (settings, warnings) = read(text);
    assert_eq!(warnings, []);
    let names: Vec<&str> = settings
        .profiles
        .iter()
        .map(|profile| profile.name.as_str())
        .collect();
    assert_eq!(names, ["one", "two", "three"]);
    assert_eq!(settings.grid.rows, 40);
}

#[test]
fn profiles_can_be_written_as_inline_tables_too() {
    let text = "profiles = [{ name = \"a\", program = \"x\" }, { name = \"b\", program = \"y\", \
                args = [\"1\"] }]\n";
    let found = profiles(text);
    assert_eq!(found.len(), 2);
    assert_eq!(found[1].args, ["1"]);
}

#[test]
fn the_line_a_profile_starts_on_is_where_its_table_begins() {
    let text = "# a profile\n\n[[profiles]]\nname = \"a\"\nprogram = \"x\"\n\n[[profiles]]\n\
                name = \"b\"\nprogram = \"y\"\n";
    let found = profiles(text);
    let lines: Vec<Option<usize>> = found.iter().map(|profile| profile.place.0).collect();
    // The parser gives a table of an array a place that is on its first line.
    assert_eq!(lines, [Some(3), Some(7)]);
}

#[test]
fn the_name_of_a_profile_is_as_written_without_the_blanks_around_it() {
    assert_eq!(
        names("[[profiles]]\nname = \"  My shell \"\nprogram = \"x\"\n"),
        ["My shell"]
    );
}

// --- What is not ---

#[test]
fn a_profile_without_a_name_is_left_out() {
    let (found, warnings) = read_profiles("[[profiles]]\nprogram = \"x\"\n");
    assert!(found.is_empty());
    assert_eq!(
        warnings,
        ["line 1: profiles: a profile has no `name`; it is ignored"]
    );
    let (found, warnings) = read_profiles("[[profiles]]\nname = \"   \"\nprogram = \"x\"\n");
    assert!(found.is_empty());
    assert_eq!(warnings.len(), 1);
}

#[test]
fn a_profile_with_nothing_to_run_is_left_out() {
    let (found, warnings) = read_profiles("[[profiles]]\nname = \"a\"\n");
    assert!(found.is_empty());
    assert_eq!(
        warnings,
        [
            "line 1: profiles: profile \"a\": it has no `program`, and is not `type = \"ssh\"`, \
             `\"telnet\"` or `\"serial\"`; the profile is ignored"
        ]
    );
    // An empty program is none.
    assert!(
        read_profiles("[[profiles]]\nname = \"a\"\nprogram = \"\"\n")
            .0
            .is_empty()
    );
    let (found, warnings) = read_profiles("[[profiles]]\nname = \"a\"\ntype = \"ssh\"\n");
    assert!(found.is_empty());
    assert_eq!(
        warnings,
        [
            "line 1: profiles: profile \"a\": it is `type = \"ssh\"` and has no `host`; the profile \
          is ignored"
        ]
    );
}

#[test]
fn a_second_profile_of_one_name_is_left_out_whatever_its_case() {
    let text = "[[profiles]]\nname = \"Work\"\nprogram = \"a\"\n[[profiles]]\nname = \"work\"\n\
                program = \"b\"\n[[profiles]]\nname = \"WORK \"\nprogram = \"c\"\n";
    let (found, warnings) = read_profiles(text);
    assert_eq!(found, [program("Work", "a")]);
    assert_eq!(
        warnings,
        [
            "line 4: profiles: profile \"work\": another profile has the name, ignoring case; the \
             profile is ignored",
            "line 7: profiles: profile \"WORK\": another profile has the name, ignoring case; the \
             profile is ignored",
        ]
    );
}

#[test]
fn a_key_for_the_other_kind_of_profile_is_ignored_with_a_warning() {
    let text = "[[profiles]]\nname = \"a\"\nprogram = \"x\"\nhost = \"h\"\nport = 22\n\
                [[profiles]]\nname = \"b\"\ntype = \"ssh\"\nhost = \"h\"\nprogram = \"x\"\n";
    let (found, warnings) = read_profiles(text);
    assert_eq!(found.len(), 2);
    // Nothing of the other kind is kept.
    assert_eq!(found[0].ssh, Connection::default());
    assert_eq!(found[1].program, None);
    assert_eq!(found[1].ssh.host, "h");
    assert_eq!(
        warnings,
        [
            "line 4: profiles.host: only `type = \"ssh\"` or `type = \"telnet\"` has this; it is \
             ignored",
            "line 5: profiles.port: only `type = \"ssh\"`, `type = \"telnet\"` or `type = \
             \"serial\"` has this; it is ignored",
            "line 10: profiles.program: only `type = \"local\"` has this; it is ignored",
        ]
    );
}

#[test]
fn a_profile_that_is_a_telnet_connection_is_read_with_the_keys_it_has() {
    let text = r##"
[[profiles]]
name = "Router"
type = "telnet"
host = "192.168.1.1"
port = 2323
tab_color = "#0A0B0C"
color_scheme = "Dracula"
on_exit = "keep"
"##;
    let expected = Profile {
        place: Place(Some(2)),
        name: "Router".to_owned(),
        kind: Kind::Telnet,
        tab_color: Some([0x0A, 0x0B, 0x0C]),
        color_scheme: Some("Dracula".to_owned()),
        on_exit: Some(OnExit::Keep),
        ssh: Connection {
            host: "192.168.1.1".to_owned(),
            port: Some(2323),
            ..Connection::default()
        },
        ..Profile::default()
    };
    assert_eq!(profiles(text), [expected]);
}

#[test]
fn a_profile_that_is_a_serial_port_is_read_with_the_keys_it_has() {
    let text = r##"
[[profiles]]
name = "Console"
type = "serial"
port = "COM3"
baud = 9600
frame = "7E2"
flow_control = "rtscts"
input_newline = "crlf"
output_newline = "lf_to_crlf"
local_echo = true
hex_output = true
on_exit = "reconnect"

[[profiles]]
name = "Apart"
type = "serial"
port = "COM4"
data_bits = 7
parity = "even"
stop_bits = 1.5
"##;
    let found = profiles(text);
    assert_eq!(
        found[0],
        Profile {
            place: Place(Some(2)),
            name: "Console".to_owned(),
            kind: Kind::Serial,
            on_exit: Some(OnExit::Reconnect),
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
            ..Profile::default()
        }
    );
    // Whole numbers are written as text, to be read as the parts of a frame.
    assert_eq!(found[1].serial.data_bits.as_deref(), Some("7"));
    assert_eq!(found[1].serial.parity.as_deref(), Some("even"));
    assert_eq!(found[1].serial.stop_bits.as_deref(), Some("1.5"));
    // Nothing of a connection or a program is kept.
    assert_eq!(found[1].ssh, Connection::default());
    assert_eq!(found[1].program, None);
}

#[test]
fn a_telnet_profile_without_a_host_and_a_serial_profile_without_a_port_are_left_out() {
    let (found, warnings) = read_profiles(
        "[[profiles]]\nname = \"a\"\ntype = \"telnet\"\n\
         [[profiles]]\nname = \"b\"\ntype = \"serial\"\nbaud = 9600\n",
    );
    assert!(found.is_empty());
    assert_eq!(
        warnings,
        [
            "line 1: profiles: profile \"a\": it is `type = \"telnet\"` and has no `host`; the \
             profile is ignored",
            "line 4: profiles: profile \"b\": it is `type = \"serial\"` and has no `port`; the \
             profile is ignored",
        ]
    );
}

#[test]
fn keys_of_other_kinds_are_ignored_with_a_warning_in_a_telnet_or_a_serial_profile() {
    let text = "[[profiles]]\nname = \"a\"\ntype = \"telnet\"\nhost = \"h\"\nuser = \"me\"\n\
                baud = 9600\ndirectory = \"C:\\\\\"\nargs = [\"x\"]\n\
                [[profiles]]\nname = \"b\"\ntype = \"serial\"\nport = \"COM3\"\nhost = \"h\"\n\
                env = { A = \"b\" }\n";
    let (found, warnings) = read_profiles(text);
    assert_eq!(found.len(), 2);
    // Nothing of what is ignored is kept.
    assert_eq!(found[0].ssh.user, None);
    assert_eq!(found[0].serial, Serial::default());
    assert_eq!(
        (found[0].directory.as_deref(), found[0].args.len()),
        (None, 0)
    );
    assert_eq!(found[1].ssh, Connection::default());
    assert!(found[1].env.is_empty());
    assert_eq!(
        warnings,
        [
            "line 5: profiles.user: only `type = \"ssh\"` has this; it is ignored",
            "line 6: profiles.baud: only `type = \"serial\"` has this; it is ignored",
            "line 7: profiles.directory: only `type = \"local\"` or `type = \"ssh\"` has this; it \
             is ignored",
            "line 8: profiles.args: only `type = \"local\"` or `type = \"ssh\"` has this; it is \
             ignored",
            "line 13: profiles.host: only `type = \"ssh\"` or `type = \"telnet\"` has this; it is \
             ignored",
            "line 14: profiles.env: only `type = \"local\"` or `type = \"ssh\"` has this; it is \
             ignored",
        ]
    );
}

#[test]
fn a_port_of_the_wrong_kind_is_warned_of_and_a_serial_port_is_a_string_and_no_number() {
    let (found, warnings) = read_profiles(
        "[[profiles]]\nname = \"a\"\ntype = \"ssh\"\nhost = \"h\"\nport = \"COM3\"\n\
         [[profiles]]\nname = \"b\"\ntype = \"serial\"\nport = 3\n",
    );
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].ssh.port, None);
    assert_eq!(
        warnings,
        [
            "line 5: profiles.port: expected a whole number from 1 to 65535, found \"COM3\"; the \
             default is used",
            "line 9: profiles.port: expected the name of a serial port as a string, such as \
             \"COM3\", found 3; the default is used",
            "line 6: profiles: profile \"b\": it is `type = \"serial\"` and has no `port`; the \
             profile is ignored",
        ]
    );
}

#[test]
fn a_key_that_a_profile_does_not_have_is_warned_of_with_what_it_may_be() {
    let (found, warnings) = read_profiles(
        "[[profiles]]\nname = \"a\"\nprogram = \"x\"\ndirectry = \"C:\\\\\"\ncolour = 1\n",
    );
    assert_eq!(found.len(), 1);
    assert_eq!(warnings.len(), 2);
    assert!(
        warnings[0].starts_with(
            "line 4: profiles.directry: unknown key, ignored; did you mean `directory`?"
        )
    );
    assert!(warnings[1].starts_with("line 5: profiles.colour: unknown key, ignored;"));
}

#[test]
fn a_value_that_is_not_what_its_key_takes_leaves_the_key_unset_and_keeps_the_profile() {
    let text = r##"
[[profiles]]
name = "a"
type = "ssh"
host = "h"
port = 70000
keepalive = 0
tab_color = "red"
on_exit = "sometimes"
agent_forwarding = "yes"
x11 = 1
local_forwards = "8080:h:80"
args = [1]
env = ["A=b"]
directory = 5
"##;
    let (found, warnings) = read_profiles(text);
    let [only] = &found[..] else {
        panic!("{found:?}");
    };
    // All of it as if the keys had not been there.
    let expected = Profile {
        place: Place(Some(2)),
        name: "a".to_owned(),
        kind: Kind::Ssh,
        ssh: Connection {
            host: "h".to_owned(),
            ..Connection::default()
        },
        ..Profile::default()
    };
    assert_eq!(only, &expected);
    assert_eq!(
        warnings,
        [
            "line 6: profiles.port: expected a whole number from 1 to 65535, or a string, found \
             70000; the default is used",
            "line 7: profiles.keepalive: expected a whole number from 1 to 3600, found 0; the \
             default is used",
            "line 8: profiles.tab_color: expected a colour written as \"#RRGGBB\", found \"red\"; \
             the default is used",
            "line 9: profiles.on_exit: expected one of \"close\", \"keep\", \"auto\" or \
             \"reconnect\", found \"sometimes\"; the default is used",
            "line 10: profiles.agent_forwarding: expected true or false, found \"yes\"; the \
             default is used",
            "line 11: profiles.x11: expected true or false, found 1; the default is used",
            "line 12: profiles.local_forwards: expected an array of strings, found \
             \"8080:h:80\"; the default is used",
            "line 13: profiles.args: expected an array of strings, found 1; the default is used",
            "line 14: profiles.env: expected a table of strings, found an array; the default is \
             used",
            "line 15: profiles.directory: expected a string, found 5; the default is used",
        ]
    );
}

#[test]
fn a_type_that_is_not_one_of_the_four_is_not_taken() {
    let (found, warnings) =
        read_profiles("[[profiles]]\nname = \"a\"\ntype = \"rlogin\"\nprogram = \"x\"\n");
    assert_eq!(found, [program("a", "x")]);
    assert_eq!(
        warnings,
        [
            "line 3: profiles.type: expected one of \"local\", \"ssh\", \"telnet\" or \"serial\", \
             found \"rlogin\"; the default is used"
        ]
    );
    assert_eq!(
        profiles("[[profiles]]\nname = \"a\"\ntype = \"local\"\nprogram = \"x\"\n").len(),
        1
    );
}

#[test]
fn an_env_value_that_is_not_a_string_is_a_mistake_and_leaves_the_table_unset() {
    let (found, warnings) =
        read_profiles("[[profiles]]\nname = \"a\"\nprogram = \"x\"\nenv = { A = \"1\", B = 2 }\n");
    assert!(found[0].env.is_empty());
    assert_eq!(
        warnings,
        ["line 4: profiles.env: expected a table of strings, found 2; the default is used"]
    );
}

#[test]
fn a_variable_that_cannot_be_passed_on_is_dropped_and_the_others_stay() {
    let text = "[[profiles]]\nname = \"a\"\nprogram = \"x\"\n\
                env = { GOOD = \"1\", \"A=B\" = \"2\", \"\" = \"3\", NUL = \"a\\u0000b\", FINE = \"\" }\n";
    let (found, warnings) = read_profiles(text);
    let kept: Vec<&str> = found[0].env.iter().map(|(name, _)| name.as_str()).collect();
    assert_eq!(kept, ["GOOD", "FINE"]);
    assert_eq!(warnings.len(), 3);
    assert!(
        warnings[0].starts_with("line 4: profiles.env: "),
        "{warnings:?}"
    );
    assert!(
        warnings
            .iter()
            .all(|warning| warning.ends_with("the variable is ignored"))
    );
}

#[test]
fn a_row_that_is_not_a_table_is_left_out_and_the_rest_are_read() {
    let (found, warnings) =
        read_profiles("profiles = [\"nonsense\", { name = \"a\", program = \"x\" }, 3]\n");
    assert_eq!(found, [program("a", "x")]);
    assert_eq!(
        warnings,
        [
            "line 1: profiles: expected a table, found \"nonsense\"; it is ignored",
            "line 1: profiles: expected a table, found 3; it is ignored",
        ]
    );
}

#[test]
fn profiles_that_are_not_an_array_are_ignored() {
    let (found, warnings) = read_profiles("profiles = 3\n");
    assert!(found.is_empty());
    assert_eq!(
        warnings,
        ["line 1: profiles: expected an array of tables, found 3; it is ignored"]
    );
    let (found, warnings) = read_profiles("[profiles]\nname = \"a\"\nprogram = \"x\"\n");
    assert!(found.is_empty());
    assert_eq!(
        warnings,
        ["line 1: profiles: expected an array of tables, found a table; it is ignored"]
    );
}

#[test]
fn good_and_bad_profiles_together_keep_the_good_ones_and_name_the_lines_of_the_bad() {
    let text = r##"
[[profiles]]
name = "Good one"
program = "pwsh.exe"

[[profiles]]
program = "no-name.exe"

[[profiles]]
name = "Good two"
type = "ssh"
host = "example.com"
port = "twenty"

[[profiles]]
name = "No host"
type = "ssh"

[[profiles]]
name = "good one"
program = "dup.exe"

[[profiles]]
name = "Good three"
program = "cmd.exe"
tab_color = "#123456"
"##;
    let (found, warnings) = read_profiles(text);
    let names: Vec<&str> = found.iter().map(|profile| profile.name.as_str()).collect();
    assert_eq!(names, ["Good one", "Good two", "Good three"]);
    assert_eq!(found[1].ssh.port, None);
    assert_eq!(found[2].tab_color, Some([0x12, 0x34, 0x56]));
    let lines: Vec<&str> = warnings
        .iter()
        .map(|warning| &warning[..warning.find(':').unwrap()])
        .collect();
    assert_eq!(lines, ["line 6", "line 13", "line 15", "line 19"]);
}

#[test]
fn a_profile_is_the_same_wherever_in_the_file_it_is() {
    let one = profiles("[[profiles]]\nname = \"a\"\nprogram = \"x\"\n");
    let moved = profiles("\n\n\n[[profiles]]\nname = \"a\"\nprogram = \"x\"\n");
    assert_ne!(one[0].place.0, moved[0].place.0);
    assert_eq!(one, moved);
    let other = Settings {
        profiles: one,
        ..Settings::default()
    };
    let again = Settings {
        profiles: moved,
        ..Settings::default()
    };
    assert_eq!(other, again);
}

// --- The keys of [shell] ---

#[test]
fn the_shell_can_name_a_profile_and_say_what_becomes_of_its_pane() {
    let (settings, warnings) =
        read("[shell]\nprofile = \"Ubuntu\"\ndetect = false\non_exit = \"close\"\n");
    assert_eq!(warnings, []);
    assert_eq!(settings.shell.profile.as_deref(), Some("Ubuntu"));
    assert!(!settings.shell.detect);
    assert_eq!(settings.shell.on_exit, OnExit::Close);
}

#[test]
fn an_empty_profile_is_none_and_the_other_defaults_are_what_the_program_does_without_a_file() {
    let settings = settings("[shell]\nprofile = \"\"\n");
    assert_eq!(settings.shell, Shell::default());
    assert!(settings.shell.detect);
    assert_eq!(settings.shell.on_exit, OnExit::Auto);
}

#[test]
fn the_keys_of_shell_about_profiles_say_what_is_wrong_with_a_value() {
    let said = warnings("[shell]\ndetect = \"yes\"\non_exit = \"never\"\nprofile = 4\n");
    assert_eq!(
        said,
        [
            "line 2: shell.detect: expected true or false, found \"yes\"; the default is used",
            "line 3: shell.on_exit: expected one of \"close\", \"keep\", \"auto\" or \
             \"reconnect\", found \"never\"; the default is used",
            "line 4: shell.profile: expected a string, found 4; the default is used",
        ]
    );
}

#[test]
fn every_way_a_pane_can_end_is_a_word_of_the_file() {
    for (word, expected) in [
        ("close", OnExit::Close),
        ("keep", OnExit::Keep),
        ("auto", OnExit::Auto),
        ("reconnect", OnExit::Reconnect),
    ] {
        let read = settings(&format!("[shell]\non_exit = \"{word}\"\n"));
        assert_eq!(read.shell.on_exit, expected, "{word}");
    }
}

#[test]
fn a_flag_is_true_or_false_and_nothing_else() {
    let read = settings("[shell]\ndetect = true\n");
    assert!(read.shell.detect);
    for bad in ["1", "\"true\"", "[true]", "0", "{}"] {
        let said = warnings(&format!("[shell]\ndetect = {bad}\n"));
        assert_eq!(said.len(), 1, "{bad}");
        assert!(
            said[0].contains("expected true or false"),
            "{bad}: {said:?}"
        );
    }
}

#[test]
fn a_warning_about_a_profile_the_app_cannot_use_names_it_and_its_line() {
    let found = profiles("\n[[profiles]]\nname = \"Work\"\ntype = \"ssh\"\nhost = \"-bad\"\n");
    let warning = Warning::profile(
        &found[0],
        "the host starts with a hyphen; the profile is ignored",
    );
    assert_eq!(
        warning.to_string(),
        "line 2: profiles: profile \"Work\": the host starts with a hyphen; the profile is ignored"
    );
}

// --- Login scripts ---

/// The text of a profile of `program` that has the `script` after it.
fn scripted(script: &str) -> String {
    format!("[[profiles]]\nname = \"Lab\"\nprogram = \"telnet.exe\"\n{script}\n")
}

fn step(expect: &str, send: &str, optional: bool) -> LoginStep {
    LoginStep {
        expect: expect.to_owned(),
        send: send.to_owned(),
        optional,
    }
}

#[test]
fn a_login_script_is_read_as_its_steps_in_the_order_written() {
    let text = scripted(
        r#"login_script = [
    { expect = "Press any key", send = "\r", optional = true },
    { expect = "login:", send = "admin\r" },
    { expect = "", send = "ls\r", optional = false },
]"#,
    );
    let found = profiles(&text);
    assert_eq!(
        found[0].login_script,
        [
            step("Press any key", "\r", true),
            step("login:", "admin\r", false),
            step("", "ls\r", false),
        ]
    );
}

#[test]
fn a_login_script_can_be_written_as_tables_of_its_own_as_well() {
    let text = scripted(
        "[[profiles.login_script]]\nexpect = \"login:\"\nsend = \"me\\r\"\n\n\
         [[profiles.login_script]]\nexpect = \"Password:\"\nsend = \"\\r\"\n",
    );
    // The tables of a script are those of the last profile.
    let found = profiles(&text);
    assert_eq!(
        found[0].login_script,
        [
            step("login:", "me\r", false),
            step("Password:", "\r", false)
        ]
    );
}

#[test]
fn a_profile_without_a_login_script_has_none_and_an_empty_one_is_none_too() {
    assert!(
        profiles(&scripted(""))
            .pop()
            .unwrap()
            .login_script
            .is_empty()
    );
    let found = profiles(&scripted("login_script = []"));
    assert!(found[0].login_script.is_empty());
}

#[test]
fn a_step_without_expect_or_send_ignores_the_whole_script_and_says_which_is_missing() {
    for (step, missing) in [
        ("{ send = \"x\\r\" }", "expect"),
        ("{ expect = \"x\" }", "send"),
        ("{ optional = true }", "expect"),
    ] {
        let text = scripted(&format!(
            "login_script = [{{ expect = \"a\", send = \"b\\r\" }}, {step}]"
        ));
        let (found, said) = read_profiles(&text);
        // The profile is kept: it is the script that is not.
        assert_eq!(found.len(), 1, "{step}");
        assert!(found[0].login_script.is_empty(), "{step}");
        let said = said.join("\n");
        assert!(
            said.contains(&format!("a step has no `{missing}`")),
            "{said}"
        );
        assert!(said.contains("the whole script is ignored"), "{said}");
    }
}

#[test]
fn a_step_with_a_key_that_it_has_not_or_a_value_of_the_wrong_kind_ignores_the_whole_script() {
    for step in [
        "{ expect = \"a\", send = \"b\", wait = 5 }",
        "{ expect = 1, send = \"b\" }",
        "{ expect = \"a\", send = [\"b\"] }",
        "{ expect = \"a\", send = \"b\", optional = \"yes\" }",
        "\"login:\"",
    ] {
        let text = scripted(&format!("login_script = [{step}]"));
        let (found, said) = read_profiles(&text);
        assert_eq!(found.len(), 1, "{step}");
        assert!(found[0].login_script.is_empty(), "{step}");
        let said = said.join("\n");
        assert!(
            said.contains("the whole script is ignored"),
            "{step}: {said}"
        );
    }
}

#[test]
fn a_login_script_that_is_no_array_is_ignored_with_a_warning_and_the_profile_stays() {
    for bad in [
        "\"login:\"",
        "5",
        "{ expect = \"a\", send = \"b\" }",
        "true",
    ] {
        let text = scripted(&format!("login_script = {bad}"));
        let (found, said) = read_profiles(&text);
        assert_eq!(found.len(), 1, "{bad}");
        assert!(found[0].login_script.is_empty(), "{bad}");
        assert_eq!(said.len(), 1, "{bad}: {said:?}");
        assert!(
            said[0].contains("login_script") && said[0].contains("an array of tables"),
            "{bad}: {said:?}"
        );
    }
}

#[test]
fn a_script_that_is_ignored_leaves_the_scripts_of_the_other_profiles_alone() {
    let text = "[[profiles]]\nname = \"a\"\nprogram = \"x\"\n\
                login_script = [{ expect = \"1\", send = \"2\" }]\n\n\
                [[profiles]]\nname = \"b\"\nprogram = \"y\"\n\
                login_script = [{ expect = \"3\" }]\n\n\
                [[profiles]]\nname = \"c\"\nprogram = \"z\"\n\
                login_script = [{ expect = \"5\", send = \"6\", optional = true }]\n";
    let (found, said) = read_profiles(text);
    let scripts: Vec<usize> = found.iter().map(|p| p.login_script.len()).collect();
    assert_eq!(scripts, [1, 0, 1]);
    assert!(
        said.iter()
            .any(|said| said.contains("a step has no `send`"))
    );
}

// --- The colour scheme of a profile ---

#[test]
fn a_profile_names_a_scheme_in_whichever_case_and_is_not_warned_of_it() {
    let text = "[[profiles]]\nname = \"P\"\nprogram = \"p.exe\"\ncolor_scheme = \"dRaCuLa\"\n";
    let found = profiles(text);
    // As written: it is looked for again where the pane is made.
    assert_eq!(found[0].color_scheme.as_deref(), Some("dRaCuLa"));
}

#[test]
fn a_profile_that_names_a_scheme_there_is_none_of_is_warned_of_and_has_none() {
    let text = "\n[[profiles]]\nname = \"P\"\nprogram = \"p.exe\"\ncolor_scheme = \"Dracul\"\n";
    let (found, said) = read_profiles(text);
    // Kept, as it can be used with the colours of the window.
    assert_eq!(names(text), ["P"]);
    assert_eq!(found[0].color_scheme, None);
    let [said] = &said[..] else {
        panic!("{said:?}");
    };
    assert_eq!(
        said,
        "line 2: profiles: profile \"P\": unknown colour scheme \"Dracul\"; the colours of the \
         window are used; did you mean \"Dracula\"?"
    );
}

#[test]
fn a_scheme_there_is_none_of_is_warned_of_for_each_profile_and_leaves_the_others_alone() {
    let text = format!(
        "{}\n[[profiles]]\nname = \"Odd\"\nprogram = \"o.exe\"\ncolor_scheme = \"zzzzzzzzzzzz\"\n{}",
        "[[profiles]]\nname = \"Good\"\nprogram = \"g.exe\"\ncolor_scheme = \"Nord\"",
        "[[profiles]]\nname = \"Plain\"\nprogram = \"p.exe\"\n"
    );
    let (found, said) = read_profiles(&text);
    assert_eq!(said.len(), 1, "{said:?}");
    assert!(said[0].contains("profile \"Odd\""), "{said:?}");
    assert!(
        said[0].ends_with("the colours of the window are used"),
        "{said:?}"
    );
    let schemes: Vec<Option<&str>> = found.iter().map(|p| p.color_scheme.as_deref()).collect();
    assert_eq!(schemes, [Some("Nord"), None, None]);
}

// --- The group of a profile ---

#[test]
fn a_profile_has_the_group_it_names_for_every_kind_of_profile() {
    let text = "[[profiles]]\nname = \"a\"\ngroup = \"Work\"\nprogram = \"x\"\n\
                [[profiles]]\nname = \"b\"\ngroup = \"Work\"\ntype = \"ssh\"\nhost = \"h\"\n\
                [[profiles]]\nname = \"c\"\ngroup = \"Lab\"\ntype = \"telnet\"\nhost = \"h\"\n\
                [[profiles]]\nname = \"d\"\ngroup = \"Lab\"\ntype = \"serial\"\nport = \"COM3\"\n\
                [[profiles]]\nname = \"e\"\nprogram = \"y\"\n";
    let groups: Vec<Option<String>> = profiles(text).into_iter().map(|p| p.group).collect();
    let some = |name: &str| Some(name.to_owned());
    assert_eq!(
        groups,
        [some("Work"), some("Work"), some("Lab"), some("Lab"), None]
    );
}

#[test]
fn the_blanks_around_the_group_of_a_profile_are_not_part_of_it() {
    let found = profiles("[[profiles]]\nname = \"a\"\ngroup = \"  Work \\t\"\nprogram = \"x\"\n");
    assert_eq!(found[0].group.as_deref(), Some("Work"));
}

#[test]
fn a_group_that_is_empty_or_only_blanks_is_warned_of_and_left_out_and_the_profile_stays() {
    for group in ["", "   ", "\\t \\n"] {
        let text = format!("[[profiles]]\nname = \"a\"\ngroup = \"{group}\"\nprogram = \"x\"\n");
        let (found, warnings) = read_profiles(&text);
        assert_eq!(found, [program("a", "x")], "{group:?}");
        assert_eq!(
            warnings,
            ["line 3: profiles.group: the group is empty or only blanks; it is ignored"],
            "{group:?}"
        );
    }
}

#[test]
fn a_group_that_is_not_a_string_is_warned_of_and_left_out() {
    let (found, warnings) =
        read_profiles("[[profiles]]\nname = \"a\"\ngroup = 5\nprogram = \"x\"\n");
    assert_eq!(found, [program("a", "x")]);
    assert_eq!(
        warnings,
        ["line 3: profiles.group: expected a string, found 5; the default is used"]
    );
}
