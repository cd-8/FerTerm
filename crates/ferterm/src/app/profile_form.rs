//! The form of a profile: the fields of a [`config::Profile`], what a filled
//! form comes to, and the profile that the form starts from.
//!
//! A profile that is saved is a `[[profiles]]` table of the config file, and
//! the form is that table as fields to fill in, one to a row, as
//! [`Filling`] shows them. This file knows which fields there are and what
//! they mean, and nothing of how a form is drawn or typed into. It knows as
//! little of the file: that is `config`'s, which is asked what would be wrong
//! with a profile before it is written.
//!
//! # The fields
//!
//! Every profile has a Type, which is Local, SSH, Telnet or Serial and which
//! decides which of the others show, a Name and a Group, and at the end a
//! Tab colour, a Colour scheme and what to do On exit. A colour is empty, or
//! a name of the colours that a tab can be given in the list of them, or
//! `#rrggbb`.
//!
//! - Local: the Program, its Arguments in one line, which is split as a
//!   Windows command line is, on blanks and with double quotes to group, and
//!   the Folder it starts in.
//! - SSH: the Host, Port, User, Identity file and Jump host, the three kinds
//!   of forwards with commas between, whether the agent is forwarded and X11
//!   is, how often to Keepalive, and More ssh arguments in one line.
//! - Telnet: the Host and the Port.
//! - Serial: the Port, as `COM3`, the Baud, the Frame, as `8N1`, the Flow
//!   control, the Newline sent and the Newline shown, and whether it is a
//!   Local echo and Hex output.
//!
//! A number that is left empty is one that is not given, and the connection
//! has its own: the hints say what that is. What a form has no field for, the
//! variables of a profile, its login script and whether its tab shows the title
//! that its program sets, is kept as it was in the profile that the form was
//! opened on, for the kinds that have it.
//!
//! # What Enter comes to
//!
//! The filled form is made into a profile as the file has it. What is wrong is
//! the first of these, and is said in the form, which stays open:
//!
//! 1. A number that is not one, a colour that is not one, a colour scheme there
//!    is none of.
//! 2. What `config::profile_problems` says would be wrong with the profile if it
//!    was read back, and what stops it from being started: a host that `ssh`
//!    cannot be asked for, or a frame that no serial port has.
//! 3. A name that another profile of the file has already, without regard to
//!    case. A profile that is changed may keep its own.
//!
//! Only then does it come to [`Outcome::SaveProfile`].
//!
//! # The profile it starts from
//!
//! A profile that was made of a typed connection, of a shell that was found,
//! of a serial port, or of the program that a pane runs, is a
//! [`profiles::Profile`], and what the form starts from is the table that
//! would make that profile when it is read: [`from_profile`] is the reverse of
//! what the app makes of a table. The two are not the same thing both ways,
//! since the profile has what the file leaves out. A table that says what is
//! the usual says nothing of it: `on_exit` is not written where it is what
//! `[shell]` says, nor a serial port's baud rate where it is 115200.

use std::ffi::OsString;
use std::str::FromStr;

use super::modal::{Field, Fields, Filling, Outcome, Submit};
use super::setup::profile_from;
use super::tabs::TAB_COLORS;
use crate::config::{self, schemes};
use crate::profiles::{self, Run};
use crate::render::Rgb;
use crate::serial::{DEFAULT_BAUD, FlowControl, ReceivedNewline, Settings};

// What each field is called to find it by.
const TYPE: &str = "type";
const NAME: &str = "name";
const GROUP: &str = "group";
const PROGRAM: &str = "program";
const ARGS: &str = "args";
const DIRECTORY: &str = "directory";
const HOST: &str = "host";
const PORT: &str = "port";
const USER: &str = "user";
const IDENTITY: &str = "identity_file";
const JUMP: &str = "jump_host";
const LOCAL_FORWARDS: &str = "local_forwards";
const REMOTE_FORWARDS: &str = "remote_forwards";
const DYNAMIC_FORWARDS: &str = "dynamic_forwards";
const AGENT: &str = "agent_forwarding";
const X11: &str = "x11";
const KEEPALIVE: &str = "keepalive";
const SSH_ARGS: &str = "ssh_args";
const SERIAL_PORT: &str = "serial_port";
const BAUD: &str = "baud";
const FRAME: &str = "frame";
const FLOW: &str = "flow_control";
const NEWLINE_SENT: &str = "input_newline";
const NEWLINE_SHOWN: &str = "output_newline";
const ECHO: &str = "local_echo";
const HEX: &str = "hex_output";
const TAB_COLOR: &str = "tab_color";
const SCHEME: &str = "color_scheme";
const ON_EXIT: &str = "on_exit";

// The words of the choices, in the order they are gone through. Of those
// that are the file's words, the first is what the file has when it says
// nothing.
const TYPES: &[&str] = &["Local", "SSH", "Telnet", "Serial"];
const EXITS: &[&str] = &["default", "close", "keep", "auto", "reconnect"];
const FLOWS: &[&str] = &["none", "xonxoff", "rtscts"];
const NEWLINES_SENT: &[&str] = &["keep", "cr", "lf", "crlf"];
const NEWLINES_SHOWN: &[&str] = &["keep", "lf_to_crlf", "cr_to_crlf"];

/// The note under the fields of an SSH connection.
const SSH_NOTE: &str = "ssh asks for a password itself; FerTerm keeps none. \
                        Use an identity file or the OpenSSH agent to skip it.";

/// The note under the fields of a Telnet connection.
const TELNET_NOTE: &str = "Telnet sends everything as it is, a password too: use it only on a \
                           network that can be trusted.";

/// What the frame of a serial port is when the file says none.
const USUAL_FRAME: &str = "8N1";

/// The profile that the form of a new profile starts from: one that makes an
/// SSH connection, with nothing in it yet.
pub fn new_profile() -> config::Profile {
    config::Profile {
        kind: config::Kind::Ssh,
        ..config::Profile::default()
    }
}

/// The form of `profile`, over which the user may change anything. With
/// `replacing`, which is the name the profile has in the file, saving it puts
/// it in the place of that profile, and without, it is a new one. `taken` is
/// the name of every profile that the file has, for no new profile to be
/// given one of them.
pub fn open(profile: &config::Profile, replacing: Option<&str>, taken: &[String]) -> Filling {
    let title = match replacing {
        Some(name) => format!("Edit profile {name}"),
        None => "New profile".to_owned(),
    };
    let base = profile.clone();
    let replacing = replacing.map(str::to_owned);
    let taken = taken.to_vec();
    let submit: Submit = Box::new(move |fields| {
        let profile = filled(fields, &base, replacing.as_deref(), &taken)?;
        Ok(Outcome::SaveProfile {
            replacing: replacing.clone(),
            profile: Box::new(profile),
        })
    });
    Filling::new(&title, fields_of(profile), note, submit).focused_on(NAME)
}

/// What the form of an SSH connection or a Telnet connection says under its
/// fields.
fn note(fields: &Fields) -> &'static str {
    if is_ssh(fields) {
        SSH_NOTE
    } else if is_telnet(fields) {
        TELNET_NOTE
    } else {
        ""
    }
}

fn is_local(fields: &Fields) -> bool {
    fields.word(TYPE) == "Local"
}

fn is_ssh(fields: &Fields) -> bool {
    fields.word(TYPE) == "SSH"
}

fn is_telnet(fields: &Fields) -> bool {
    fields.word(TYPE) == "Telnet"
}

fn is_serial(fields: &Fields) -> bool {
    fields.word(TYPE) == "Serial"
}

/// Whether the profile makes a connection to a host, by SSH or by Telnet.
fn is_remote(fields: &Fields) -> bool {
    is_ssh(fields) || is_telnet(fields)
}

/// The fields of the form of `profile`, with what it has in them. Those of
/// every kind of profile are there, and which of them show is up to the type.
///
/// The words that the table says are given by their places among those a
/// choice has; a word that is not one of them is the first, which is what
/// the table has where it says none. Of the arguments, those of the kind of
/// profile it is are in the field of that kind.
fn fields_of(profile: &config::Profile) -> Vec<Field> {
    let connection = &profile.ssh;
    let serial = &profile.serial;
    let text = |text: &Option<String>| text.clone().unwrap_or_default();
    let number = |number: Option<u32>| number.map(|number| number.to_string()).unwrap_or_default();
    let args = join_args(&profile.args);
    let (local_args, ssh_args) = match profile.kind {
        config::Kind::Program => (args, String::new()),
        config::Kind::Ssh => (String::new(), args),
        config::Kind::Telnet | config::Kind::Serial => (String::new(), String::new()),
    };
    let kind = match profile.kind {
        config::Kind::Program => 0,
        config::Kind::Ssh => 1,
        config::Kind::Telnet => 2,
        config::Kind::Serial => 3,
    };
    vec![
        Field::choice(TYPE, "Type", TYPES, kind),
        Field::text(NAME, "Name", &profile.name),
        Field::text(GROUP, "Group", &text(&profile.group)).hint("optional"),
        Field::text(PROGRAM, "Program", &text(&profile.program)).when(is_local),
        Field::text(ARGS, "Arguments", &local_args).when(is_local),
        Field::text(DIRECTORY, "Folder", &text(&profile.directory)).when(is_local),
        Field::text(HOST, "Host", &connection.host).when(is_remote),
        Field::text(PORT, "Port", &number(connection.port.map(u32::from)))
            .hint("22 for ssh, 23 for telnet")
            .when(is_remote),
        Field::text(USER, "User", &text(&connection.user)).when(is_ssh),
        Field::text(IDENTITY, "Identity file", &text(&connection.identity_file)).when(is_ssh),
        Field::text(JUMP, "Jump host", &text(&connection.jump_host)).when(is_ssh),
        Field::text(
            LOCAL_FORWARDS,
            "Local forwards",
            &connection.local_forwards.join(", "),
        )
        .hint("8080:localhost:80, ...")
        .when(is_ssh),
        Field::text(
            REMOTE_FORWARDS,
            "Remote forwards",
            &connection.remote_forwards.join(", "),
        )
        .hint("9000:localhost:9000, ...")
        .when(is_ssh),
        Field::text(
            DYNAMIC_FORWARDS,
            "Dynamic forwards",
            &connection.dynamic_forwards.join(", "),
        )
        .hint("1080, ...")
        .when(is_ssh),
        Field::switch(AGENT, "Agent forwarding", connection.agent_forwarding).when(is_ssh),
        Field::switch(X11, "X11", connection.x11).when(is_ssh),
        Field::text(KEEPALIVE, "Keepalive", &number(connection.keepalive))
            .hint("seconds, from 1 to 3600")
            .when(is_ssh),
        Field::text(SSH_ARGS, "More ssh arguments", &ssh_args).when(is_ssh),
        Field::text(SERIAL_PORT, "Port", &serial.port)
            .hint("COM3")
            .when(is_serial),
        Field::text(BAUD, "Baud", &number(serial.baud))
            .hint("115200")
            .when(is_serial),
        Field::text(FRAME, "Frame", &frame_text(serial))
            .hint(USUAL_FRAME)
            .when(is_serial),
        Field::choice(
            FLOW,
            "Flow control",
            FLOWS,
            place(FLOWS, &serial.flow_control),
        )
        .when(is_serial),
        Field::choice(
            NEWLINE_SENT,
            "Newline sent",
            NEWLINES_SENT,
            place(NEWLINES_SENT, &serial.input_newline),
        )
        .when(is_serial),
        Field::choice(
            NEWLINE_SHOWN,
            "Newline shown",
            NEWLINES_SHOWN,
            place(NEWLINES_SHOWN, &serial.output_newline),
        )
        .when(is_serial),
        Field::switch(ECHO, "Local echo", serial.local_echo).when(is_serial),
        Field::switch(HEX, "Hex output", serial.hex_output).when(is_serial),
        Field::text(TAB_COLOR, "Tab colour", &color_text(profile.tab_color))
            .hint("Blue, Green, Orange, Purple, Red, Yellow or #rrggbb"),
        Field::text(SCHEME, "Colour scheme", &text(&profile.color_scheme))
            .hint("the name of a scheme"),
        Field::choice(ON_EXIT, "On exit", EXITS, exit_place(profile.on_exit)),
    ]
}

/// The place of `word` among `words`, without regard to case: the first
/// where it is none of them, or there is none.
fn place(words: &[&str], word: &Option<String>) -> usize {
    word.as_deref()
        .and_then(|word| {
            let word = word.trim();
            words
                .iter()
                .position(|each| each.eq_ignore_ascii_case(word))
        })
        .unwrap_or(0)
}

/// The text of the Frame field for `serial`: the frame it gives, or else the
/// one that the data bits, the parity and the stop bits it gives make
/// together, which a form has no fields of its own for. What is not given is
/// what most devices have, and the usual frame is no text at all.
fn frame_text(serial: &config::Serial) -> String {
    if let Some(frame) = &serial.frame {
        return frame.clone();
    }
    let usual = Settings::new(String::new());
    let mut settings = usual.clone();
    if let Some(bits) = serial
        .data_bits
        .as_deref()
        .and_then(|bits| bits.parse().ok())
    {
        settings.data_bits = bits;
    }
    if let Some(parity) = serial
        .parity
        .as_deref()
        .and_then(|parity| parity.parse().ok())
    {
        settings.parity = parity;
    }
    if let Some(bits) = serial
        .stop_bits
        .as_deref()
        .and_then(|bits| bits.parse().ok())
    {
        settings.stop_bits = bits;
    }
    match settings.frame() == usual.frame() {
        true => String::new(),
        false => settings.frame().to_string(),
    }
}

/// The place of what a profile does on exit among [`EXITS`].
fn exit_place(exit: Option<config::OnExit>) -> usize {
    match exit {
        None => 0,
        Some(config::OnExit::Close) => 1,
        Some(config::OnExit::Keep) => 2,
        Some(config::OnExit::Auto) => 3,
        Some(config::OnExit::Reconnect) => 4,
    }
}

/// What the form has become when Enter is pressed: the profile it makes, and
/// that is one that can be saved.
///
/// # Errors
///
/// What is wrong, as a sentence that says which field it is about. See the
/// top of the file for what is looked at, and in which order.
fn filled(
    fields: &Fields,
    base: &config::Profile,
    replacing: Option<&str>,
    taken: &[String],
) -> Result<config::Profile, String> {
    let profile = made_of(fields, base)?;
    if profile.name.is_empty() {
        return Err("the profile has no name: type one in the Name field".to_owned());
    }
    if let Some(problem) = config::profile_problems(&profile).into_iter().next() {
        return Err(problem);
    }
    // What the file would not warn of can still be what a pane cannot be
    // started with: a host with a blank in it, a frame that is none.
    profile_from(&profile, profiles::OnExit::default())?;
    if is_taken(&profile.name, replacing, taken) {
        return Err(format!(
            "a profile called {} is there already: give another name",
            profile.name
        ));
    }
    Ok(profile)
}

/// Whether another profile than the one that is changed is called `name`,
/// without regard to case: `replacing` is the one that is changed, if one is.
fn is_taken(name: &str, replacing: Option<&str>, taken: &[String]) -> bool {
    let same = |one: &str, other: &str| one.trim().to_lowercase() == other.trim().to_lowercase();
    taken
        .iter()
        .any(|other| same(other, name) && !replacing.is_some_and(|own| same(own, other)))
}

/// The profile that the form says, as the file has it. What the form has no
/// field for is what `base` has, the profile that the form was opened on.
///
/// # Errors
///
/// A number that is not one, a colour that is not one, or a colour scheme
/// that there is none of.
fn made_of(fields: &Fields, base: &config::Profile) -> Result<config::Profile, String> {
    let kind = match fields.word(TYPE) {
        "Local" => config::Kind::Program,
        "SSH" => config::Kind::Ssh,
        "Telnet" => config::Kind::Telnet,
        _ => config::Kind::Serial,
    };
    let mut profile = config::Profile {
        name: fields.text(NAME).trim().to_owned(),
        group: given(fields.text(GROUP)),
        kind,
        tab_color: color(fields.text(TAB_COLOR))?,
        color_scheme: scheme(fields.text(SCHEME))?,
        on_exit: exit_of(fields.word(ON_EXIT)),
        // The variables are those of programs, of which an ssh is one.
        env: match kind {
            config::Kind::Program | config::Kind::Ssh => base.env.clone(),
            config::Kind::Telnet | config::Kind::Serial => Vec::new(),
        },
        login_script: base.login_script.clone(),
        dynamic_title: base.dynamic_title,
        ..config::Profile::default()
    };
    match kind {
        config::Kind::Program => {
            profile.program = given(fields.text(PROGRAM));
            profile.args = split_args(fields.text(ARGS));
            profile.directory = given(fields.text(DIRECTORY));
        }
        config::Kind::Ssh => {
            let connection = &mut profile.ssh;
            connection.host = fields.text(HOST).trim().to_owned();
            connection.port = port(fields)?;
            connection.user = given(fields.text(USER));
            connection.identity_file = given(fields.text(IDENTITY));
            connection.jump_host = given(fields.text(JUMP));
            connection.local_forwards = list(fields.text(LOCAL_FORWARDS));
            connection.remote_forwards = list(fields.text(REMOTE_FORWARDS));
            connection.dynamic_forwards = list(fields.text(DYNAMIC_FORWARDS));
            connection.agent_forwarding = fields.is_on(AGENT);
            connection.x11 = fields.is_on(X11);
            connection.keepalive = number(
                fields,
                KEEPALIVE,
                "Keepalive",
                1..=3600,
                "a number of seconds from 1 to 3600",
            )?;
            profile.args = split_args(fields.text(SSH_ARGS));
            // There is no field for it, and a profile that was opened as
            // another kind has none that is meant for this one.
            if base.kind == config::Kind::Ssh {
                profile.directory.clone_from(&base.directory);
            }
        }
        config::Kind::Telnet => {
            profile.ssh.host = fields.text(HOST).trim().to_owned();
            profile.ssh.port = port(fields)?;
        }
        config::Kind::Serial => {
            profile.serial = config::Serial {
                port: fields.text(SERIAL_PORT).trim().to_owned(),
                baud: number(
                    fields,
                    BAUD,
                    "Baud",
                    1..=u32::MAX,
                    "a speed: use bits per second, such as 9600",
                )?,
                frame: given(fields.text(FRAME)),
                flow_control: word_unless(fields.word(FLOW), FLOWS[0]),
                input_newline: word_unless(fields.word(NEWLINE_SENT), NEWLINES_SENT[0]),
                output_newline: word_unless(fields.word(NEWLINE_SHOWN), NEWLINES_SHOWN[0]),
                local_echo: fields.is_on(ECHO),
                hex_output: fields.is_on(HEX),
                ..config::Serial::default()
            };
        }
    }
    Ok(profile)
}

/// `text` without the blanks around it, or `None` where nothing is left.
fn given(text: &str) -> Option<String> {
    let text = text.trim();
    (!text.is_empty()).then(|| text.to_owned())
}

/// `word` as the file says it, unless it is `usual`, which is what the file
/// says by saying nothing.
fn word_unless(word: &str, usual: &str) -> Option<String> {
    (word != usual).then(|| word.to_owned())
}

/// What the file has for what a profile does on exit, given the word of the
/// choice.
fn exit_of(word: &str) -> Option<config::OnExit> {
    match word {
        "close" => Some(config::OnExit::Close),
        "keep" => Some(config::OnExit::Keep),
        "auto" => Some(config::OnExit::Auto),
        "reconnect" => Some(config::OnExit::Reconnect),
        _ => None,
    }
}

/// The port that the text of the Port field says, if it says one.
fn port(fields: &Fields) -> Result<Option<u16>, String> {
    let port = number(
        fields,
        PORT,
        "Port",
        1..=65535,
        "a port: use a number from 1 to 65535",
    )?;
    Ok(port.and_then(|port| u16::try_from(port).ok()))
}

/// The whole number that the text with `key`, which is called `label`, says,
/// if it says one: none where it is empty. `what` is what is not met by a
/// text that is no such number.
fn number(
    fields: &Fields,
    key: &str,
    label: &str,
    allowed: std::ops::RangeInclusive<u32>,
    what: &str,
) -> Result<Option<u32>, String> {
    let typed = fields.text(key).trim();
    if typed.is_empty() {
        return Ok(None);
    }
    match u32::from_str(typed) {
        Ok(number) if allowed.contains(&number) => Ok(Some(number)),
        _ => Err(format!("{label}: {typed:?} is not {what}")),
    }
}

/// The items of a list written with commas between them, without the blanks
/// round each and without the empty ones.
fn list(text: &str) -> Vec<String> {
    text.split(',').filter_map(given).collect()
}

/// The colour that `text` says: none where it is empty, one of the colours a
/// tab has in the list of them by its name, whatever its case, or `#rrggbb`.
fn color(text: &str) -> Result<Option<config::Rgb>, String> {
    let text = text.trim();
    if text.is_empty() {
        return Ok(None);
    }
    let named = TAB_COLORS
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case(text));
    if let Some((_, Rgb(red, green, blue))) = named {
        return Ok(Some([*red, *green, *blue]));
    }
    let digits = text
        .strip_prefix('#')
        .filter(|digits| digits.len() == 6 && digits.bytes().all(|byte| byte.is_ascii_hexdigit()));
    let channel =
        |at: usize| digits.and_then(|digits| u8::from_str_radix(&digits[at..at + 2], 16).ok());
    match (channel(0), channel(2), channel(4)) {
        (Some(red), Some(green), Some(blue)) => Ok(Some([red, green, blue])),
        _ => Err(format!(
            "Tab colour: {text:?} is not a colour: use a name from the list or #rrggbb"
        )),
    }
}

/// What the text of a colour is for `color`: the name of the colour in the
/// list of a tab's colours if it is one of them, and `#rrggbb` otherwise.
fn color_text(color: Option<config::Rgb>) -> String {
    let Some([red, green, blue]) = color else {
        return String::new();
    };
    let named = TAB_COLORS
        .iter()
        .find(|(_, Rgb(r, g, b))| (*r, *g, *b) == (red, green, blue));
    match named {
        Some((name, _)) => (*name).to_owned(),
        None => format!("#{red:02x}{green:02x}{blue:02x}"),
    }
}

/// The colour scheme that `text` names, as its own name is written, if it
/// names one: none where it is empty.
fn scheme(text: &str) -> Result<Option<String>, String> {
    let Some(name) = given(text) else {
        return Ok(None);
    };
    match schemes::find(&name) {
        Some(found) => Ok(Some(found.name.to_owned())),
        None => Err(format!("Colour scheme: no scheme is called {name:?}")),
    }
}

/// The arguments that a line says, as the command line of a Windows program
/// is split into them: on blanks, with double quotes round what has blanks
/// in it, and backslashes that come before a double quote as it says.
pub fn split_args(line: &str) -> Vec<String> {
    let mut args = Vec::new();
    let mut current = String::new();
    // An argument that has been begun, though there is nothing in it: `""`.
    let mut begun = false;
    let mut quoted = false;
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\\' => {
                let mut slashes = 1;
                while chars.next_if_eq(&'\\').is_some() {
                    slashes += 1;
                }
                if chars.peek() == Some(&'"') {
                    // Two of them are one, and the one that is left over
                    // makes the quote a character and not a quote.
                    current.extend(std::iter::repeat_n('\\', slashes / 2));
                    if slashes % 2 == 1 {
                        chars.next();
                        current.push('"');
                    }
                } else {
                    current.extend(std::iter::repeat_n('\\', slashes));
                }
                begun = true;
            }
            '"' => {
                quoted = !quoted;
                begun = true;
            }
            ' ' | '\t' if !quoted => {
                if begun {
                    args.push(std::mem::take(&mut current));
                    begun = false;
                }
            }
            c => {
                current.push(c);
                begun = true;
            }
        }
    }
    if begun {
        args.push(current);
    }
    args
}

/// The line that says `args`, as [`split_args`] reads it: what has a blank or a
/// double quote in it, or is nothing, is put in double quotes, and what has to
/// be is written with a backslash before it.
pub fn join_args(args: &[String]) -> String {
    let quoted = |arg: &String| {
        if !arg.is_empty() && !arg.contains([' ', '\t', '"']) {
            return arg.clone();
        }
        let mut out = String::from('"');
        let mut slashes = 0;
        for c in arg.chars() {
            match c {
                '\\' => slashes += 1,
                '"' => {
                    out.extend(std::iter::repeat_n('\\', slashes * 2 + 1));
                    out.push('"');
                    slashes = 0;
                }
                c => {
                    out.extend(std::iter::repeat_n('\\', slashes));
                    out.push(c);
                    slashes = 0;
                }
            }
        }
        // The ones before the closing quote are not to take it.
        out.extend(std::iter::repeat_n('\\', slashes * 2));
        out.push('"');
        out
    };
    args.iter().map(quoted).collect::<Vec<_>>().join(" ")
}

/// The table that makes `profile`, as the file has it, for the form to start
/// from: the reverse of what the app makes of a table. `shell_exit` is what
/// becomes of a pane whose profile says nothing of it, which is what `[shell]`
/// says: a profile that does as that says is one that says nothing.
pub fn from_profile(profile: &profiles::Profile, shell_exit: profiles::OnExit) -> config::Profile {
    let lossy = |text: &OsString| text.to_string_lossy().into_owned();
    let kind = match &profile.run {
        Run::Program { .. } => config::Kind::Program,
        Run::Ssh(_) => config::Kind::Ssh,
        Run::Telnet(_) => config::Kind::Telnet,
        Run::Serial(_) => config::Kind::Serial,
    };
    // The folder and the variables are of programs, and of those that run
    // one.
    let runs_a_program = matches!(kind, config::Kind::Program | config::Kind::Ssh);
    let mut table = config::Profile {
        name: profile.name.clone(),
        group: profile.group.clone(),
        kind,
        directory: profile
            .directory
            .as_ref()
            .filter(|_| runs_a_program)
            .map(|directory| directory.to_string_lossy().into_owned()),
        env: match runs_a_program {
            true => profile
                .env
                .iter()
                .map(|(name, value)| (lossy(name), lossy(value)))
                .collect(),
            false => Vec::new(),
        },
        tab_color: profile.tab_color,
        color_scheme: profile.color_scheme.clone(),
        // A title that is shown is what a profile does unless it says not.
        dynamic_title: (!profile.dynamic_title).then_some(false),
        on_exit: (profile.on_exit != shell_exit).then(|| config_exit(profile.on_exit)),
        ..config::Profile::default()
    };
    match &profile.run {
        Run::Program { program, args } => {
            table.program = Some(lossy(program));
            table.args = args.iter().map(lossy).collect();
        }
        Run::Ssh(ssh) => {
            let connection = &mut table.ssh;
            connection.host.clone_from(&ssh.host);
            connection.port = ssh.port;
            connection.user.clone_from(&ssh.user);
            connection.identity_file = ssh
                .identity_file
                .as_ref()
                .map(|path| path.to_string_lossy().into_owned());
            connection.jump_host.clone_from(&ssh.jump_host);
            connection.local_forwards.clone_from(&ssh.local_forwards);
            connection.remote_forwards.clone_from(&ssh.remote_forwards);
            connection
                .dynamic_forwards
                .clone_from(&ssh.dynamic_forwards);
            connection.agent_forwarding = ssh.agent_forwarding;
            connection.x11 = ssh.x11;
            connection.keepalive = ssh.keepalive;
            table.args.clone_from(&ssh.args);
        }
        Run::Telnet(telnet) => {
            let usual = profiles::Telnet::to(String::new()).port;
            table.ssh.host.clone_from(&telnet.host);
            table.ssh.port = (telnet.port != usual).then_some(telnet.port);
        }
        Run::Serial(serial) => table.serial = serial_table(serial),
    }
    // The steps are the same, as plain text, in both.
    table
        .login_script
        .resize_with(profile.login_script.len(), Default::default);
    for (made, step) in table.login_script.iter_mut().zip(&profile.login_script) {
        made.expect.clone_from(&step.expect);
        made.send.clone_from(&step.send);
        made.optional = step.optional;
    }
    table
}

/// What the file has for a serial port: what is the usual is left out.
fn serial_table(serial: &profiles::Serial) -> config::Serial {
    let usual = Settings::new(String::new());
    let settings = &serial.settings;
    config::Serial {
        port: settings.port.clone(),
        baud: (settings.baud != DEFAULT_BAUD).then_some(settings.baud),
        frame: (settings.frame() != usual.frame()).then(|| settings.frame().to_string()),
        flow_control: (settings.flow_control != FlowControl::None)
            .then(|| settings.flow_control.to_string()),
        input_newline: serial.input_newline.map(|newline| newline.to_string()),
        output_newline: (serial.output_newline != ReceivedNewline::Keep)
            .then(|| serial.output_newline.to_string()),
        local_echo: serial.local_echo,
        hex_output: serial.hex_output,
        ..config::Serial::default()
    }
}

/// What the file says for what a profile does on exit.
fn config_exit(exit: profiles::OnExit) -> config::OnExit {
    match exit {
        profiles::OnExit::Close => config::OnExit::Close,
        profiles::OnExit::Keep => config::OnExit::Keep,
        profiles::OnExit::Auto => config::OnExit::Auto,
        profiles::OnExit::Reconnect => config::OnExit::Reconnect,
    }
}

#[cfg(test)]
mod tests;
