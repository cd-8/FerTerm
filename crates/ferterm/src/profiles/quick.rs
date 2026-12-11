//! Quick connect: what is typed in the list of profiles, read as a place to
//! connect to.
//!
//! ```text
//! me@example.com          SSH, user and host
//! me@example.com:2222     and a port
//! example.com:2222        a host and a port
//! ssh://me@example.com    as an address, with `ssh://` before it
//! [fe80::1]:22            an IPv6 address, in brackets where there is a port
//! 192.168.1.5             an IPv4 address
//! telnet://example.com    Telnet, on port 23
//! telnet://example.com:2323
//! COM3                    a serial port, at 115200 baud and 8N1
//! COM3:9600               at another speed
//! ```
//!
//! Anything that has a user, a port or the `ssh://` of an address, and an
//! IP address, is a place to connect to for certain, and so is a COM port
//! and a `telnet://` address. A word alone, `build` or `example.com`, is as
//! likely to be what somebody types to find a profile with, which Enter then
//! opens: such a word is a place to connect to only as far as there is
//! nothing else for it to be, which is for the list to tell
//! ([`Quick::bare`]).
//!
//! The connection is SSH unless the text is an address of Telnet or the name
//! of a COM port, which no host is called in practice: a host that is, is
//! asked for with `ssh://`.

use super::Run;
use super::serial::Serial;
use super::ssh::Ssh;
use super::telnet::Telnet;
use crate::serial::{Settings, parse_baud};

/// What `ssh://` starts an address with.
const SCHEME: &str = "ssh://";

/// What `telnet://` starts an address with.
const TELNET_SCHEME: &str = "telnet://";

/// What the name of a serial port starts with, in any case.
const COM: &str = "COM";

/// The most digits that the number of a COM port has.
const COM_DIGITS: usize = 4;

/// A place that a text names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Quick {
    /// The connection to make: an SSH one, a Telnet one or a serial port.
    pub run: Run,
    /// The text is a host and nothing else, which is also what a person
    /// types to look a profile up. Only an SSH connection can be.
    pub bare: bool,
}

/// What `text` says to connect to, if it says anything: `[user@]host[:port]`
/// or an address with `ssh://` before it; an address with `telnet://` before
/// it; or a COM port, `COM3` or `COM3:9600`. Blanks around it do not count.
pub fn parse(text: &str) -> Option<Quick> {
    let text = text.trim();
    if let Some(port) = serial_port(text) {
        return Some(Quick {
            run: Run::Serial(port),
            bare: false,
        });
    }
    if let Some(address) = after_scheme(text, TELNET_SCHEME) {
        return telnet(address.trim_end_matches('/')).map(|telnet| Quick {
            run: Run::Telnet(telnet),
            bare: false,
        });
    }
    ssh(text)
}

/// `text` without `scheme` at its start, which is matched in any case.
fn after_scheme<'a>(text: &'a str, scheme: &str) -> Option<&'a str> {
    let start = text.get(..scheme.len())?;
    start
        .eq_ignore_ascii_case(scheme)
        .then(|| &text[scheme.len()..])
}

/// The serial port that `text` names, `COM3` or `COM3:9600`, if it names
/// one. The name is made upper case, as Windows writes it.
fn serial_port(text: &str) -> Option<Serial> {
    let (name, speed) = match text.split_once(':') {
        Some((name, speed)) => (name, Some(speed)),
        None => (text, None),
    };
    let digits = name.get(COM.len()..)?;
    let is_com = name[..COM.len()].eq_ignore_ascii_case(COM)
        && (1..=COM_DIGITS).contains(&digits.len())
        && digits.bytes().all(|byte| byte.is_ascii_digit())
        && digits.bytes().any(|byte| byte != b'0');
    if !is_com {
        return None;
    }
    let mut serial = Serial::on(format!("{COM}{digits}"));
    if let Some(speed) = speed {
        serial.settings = Settings {
            baud: parse_baud(speed).ok()?,
            ..serial.settings
        };
    }
    Some(serial)
}

/// The Telnet connection that `address`, what follows `telnet://`, names:
/// `host` or `host:port`, with the host of an IPv6 address in brackets
/// where there is a port.
fn telnet(address: &str) -> Option<Telnet> {
    let (host, port, _) = host_and_port(address)?;
    let telnet = Telnet {
        host: host.to_owned(),
        port: port.unwrap_or(Telnet::to("").port),
    };
    telnet.check().ok()?;
    Some(telnet)
}

/// The SSH connection that `text` names: `[user@]host[:port]`, or an
/// address with `ssh://` before it.
fn ssh(text: &str) -> Option<Quick> {
    let (text, is_address) = match after_scheme(text, SCHEME) {
        Some(address) => (address.trim_end_matches('/'), true),
        None => (text, false),
    };
    // The user can have an @ of its own, as an email address has: the host
    // is what follows the last one.
    let (user, place) = match text.rsplit_once('@') {
        Some(("", _)) => return None,
        Some((user, place)) => (Some(user), place),
        None => (None, text),
    };
    let (host, port, ip) = host_and_port(place)?;
    let ssh = Ssh {
        user: user.map(str::to_owned),
        port,
        ..Ssh::to(host)
    };
    ssh.check().ok()?;
    Some(Quick {
        bare: user.is_none() && port.is_none() && !is_address && !ip,
        run: Run::Ssh(ssh),
    })
}

/// The host and the port of `[host]:port`, `host:port`, `host` and an IPv6
/// address with no port, and whether the host is an IP address.
fn host_and_port(place: &str) -> Option<(&str, Option<u16>, bool)> {
    if let Some(inside) = place.strip_prefix('[') {
        let (host, after) = inside.split_once(']')?;
        let port = match after {
            "" => None,
            _ => Some(port_of(after.strip_prefix(':')?)?),
        };
        let v6 = !host.is_empty() && host.chars().all(is_v6);
        return v6.then_some((host, port, true));
    }
    match place.matches(':').count() {
        0 => is_name(place).then_some((place, None, is_v4(place))),
        1 => {
            let (host, port) = place.split_once(':')?;
            is_name(host).then_some((host, Some(port_of(port)?), is_v4(host)))
        }
        // Colons that can only be an IPv6 address's: where there is a port
        // it is in brackets.
        _ => place.chars().all(is_v6).then_some((place, None, true)),
    }
}

/// The port that `text` is, if it is a number that is one.
fn port_of(text: &str) -> Option<u16> {
    let port = text.parse().ok()?;
    (port != 0 && text.bytes().all(|byte| byte.is_ascii_digit())).then_some(port)
}

/// Whether `host` is made of what a host name is: letters, digits, dots,
/// hyphens and underscores, not starting with a hyphen.
fn is_name(host: &str) -> bool {
    let name = |c: char| c.is_alphanumeric() || matches!(c, '.' | '-' | '_');
    !host.is_empty() && !host.starts_with('-') && host.chars().all(name)
}

/// Whether `host` is four numbers with dots between them.
fn is_v4(host: &str) -> bool {
    let numbers: Vec<&str> = host.split('.').collect();
    numbers.len() == 4
        && numbers
            .iter()
            .all(|number| !number.is_empty() && number.bytes().all(|byte| byte.is_ascii_digit()))
}

/// Whether `c` is one that an IPv6 address has, with the name of the
/// interface that a link-local one can end in.
fn is_v6(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, ':' | '.' | '%' | '-' | '_')
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The SSH connection that `quick` is.
    fn ssh_of(quick: &Quick) -> &Ssh {
        match &quick.run {
            Run::Ssh(ssh) => ssh,
            other => panic!("{other:?} is no SSH connection"),
        }
    }

    /// What `text` is to connect to, as `user@host:port`, and whether it
    /// is a host and nothing else.
    fn told(text: &str) -> Option<(String, bool)> {
        parse(text).map(|quick| (quick.run.target(), quick.bare))
    }

    fn certain(target: &str) -> Option<(String, bool)> {
        Some((target.to_owned(), false))
    }

    #[test]
    fn a_user_and_a_host_connect() {
        assert_eq!(told("me@example.com"), certain("me@example.com"));
        let quick = parse("me@example.com").unwrap();
        assert_eq!(ssh_of(&quick).user.as_deref(), Some("me"));
        assert_eq!(ssh_of(&quick).host, "example.com");
        assert_eq!(ssh_of(&quick).port, None);
    }

    #[test]
    fn a_port_follows_the_host() {
        assert_eq!(told("me@host:2222"), certain("me@host:2222"));
        assert_eq!(told("host:22"), certain("host:22"));
        let quick = parse("host:2222").unwrap();
        assert_eq!(
            (ssh_of(&quick).host.as_str(), ssh_of(&quick).port),
            ("host", Some(2222))
        );
        assert_eq!(told("host:65535"), certain("host:65535"));
        for bad in [
            "host:0",
            "host:65536",
            "host:",
            "host:2x",
            "host:-1",
            "host:+22",
            ":22",
        ] {
            assert_eq!(told(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn an_address_connects_with_or_without_a_user_and_a_port() {
        assert_eq!(told("ssh://me@host:2222"), certain("me@host:2222"));
        assert_eq!(told("SSH://host"), certain("host"));
        assert_eq!(told("ssh://host/"), certain("host"));
        assert_eq!(told("ssh://"), None);
        assert_eq!(told("ssh://@host"), None);
    }

    #[test]
    fn blanks_around_what_is_typed_do_not_count_and_blanks_inside_it_do() {
        assert_eq!(told("  me@host  "), certain("me@host"));
        assert_eq!(told("me@ho st"), None);
        assert_eq!(told("me @host"), None);
        assert_eq!(told("ssh me@host"), None);
        assert_eq!(told(""), None);
        assert_eq!(told("   "), None);
    }

    #[test]
    fn a_word_alone_is_a_host_that_may_be_a_search() {
        assert_eq!(told("build"), Some(("build".to_owned(), true)));
        assert_eq!(told("example.com"), Some(("example.com".to_owned(), true)));
        assert_eq!(told("pwsh.exe"), Some(("pwsh.exe".to_owned(), true)));
    }

    #[test]
    fn an_ip_address_is_a_place_to_connect_to() {
        assert_eq!(told("192.168.1.5"), certain("192.168.1.5"));
        assert_eq!(told("10.0.0.1:22"), certain("10.0.0.1:22"));
        assert_eq!(told("[fe80::1]:22"), certain("[fe80::1]:22"));
        assert_eq!(told("[::1]"), certain("::1"));
        assert_eq!(told("fe80::1"), certain("fe80::1"));
        assert_eq!(
            told("me@[fe80::1%eth0]:2200"),
            certain("me@[fe80::1%eth0]:2200")
        );
        assert_eq!(ssh_of(&parse("[fe80::1]:22").unwrap()).host, "fe80::1");
        for bad in [
            "[fe80::1",
            "[fe80::1]x",
            "[fe80::1]:",
            "[]",
            "[fe80::1]:0",
            "fe80::g!",
        ] {
            assert_eq!(told(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn the_last_at_sign_divides_the_user_from_the_host() {
        let quick = parse("me@corp.example@host").unwrap();
        assert_eq!(ssh_of(&quick).user.as_deref(), Some("me@corp.example"));
        assert_eq!(ssh_of(&quick).host, "host");
        assert_eq!(told("@host"), None);
        assert_eq!(told("me@"), None);
    }

    #[test]
    fn nothing_that_could_be_an_option_of_ssh_is_a_place() {
        for bad in [
            "-oProxyCommand=calc",
            "-v",
            "-p",
            "me@-oProxyCommand=calc",
            "-me@host",
            "ssh://-oProxyCommand=calc",
        ] {
            assert_eq!(told(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn text_that_is_no_place_is_none() {
        for text in [
            "a/b",
            "a;b",
            "a,b",
            "a=b",
            "$HOME",
            "C:\\Windows",
            "a b",
            "?",
            "\"host\"",
        ] {
            assert_eq!(told(text), None, "{text:?}");
        }
    }

    #[test]
    fn a_connection_made_of_text_is_one_that_can_be_asked_of_ssh() {
        for text in [
            "me@host",
            "host:22",
            "ssh://me@h:1",
            "[::1]:2",
            "10.0.0.1",
            "w",
        ] {
            let quick = parse(text).unwrap();
            assert_eq!(ssh_of(&quick).check(), Ok(()), "{text:?}");
        }
    }

    // Telnet.

    #[test]
    fn an_address_of_telnet_names_a_host_and_a_port_that_is_23_unless_it_is_written() {
        let telnet = |text: &str| match parse(text)?.run {
            Run::Telnet(telnet) => Some((telnet.host, telnet.port)),
            _ => None,
        };
        let of = |host: &str, port| Some((host.to_owned(), port));
        assert_eq!(telnet("telnet://example.com"), of("example.com", 23));
        assert_eq!(telnet("telnet://example.com:2323"), of("example.com", 2323));
        assert_eq!(telnet("TELNET://10.0.0.1/"), of("10.0.0.1", 23));
        assert_eq!(telnet("  telnet://[fe80::1]:99 "), of("fe80::1", 99));
        assert_eq!(telnet("telnet://fe80::1"), of("fe80::1", 23));
        assert_eq!(told("telnet://example.com"), certain("example.com:23"));
    }

    #[test]
    fn what_is_no_address_of_telnet_is_none() {
        for bad in [
            "telnet://",
            "telnet:///",
            "telnet://me@host",
            "telnet://host:0",
            "telnet://host:65536",
            "telnet://host:",
            "telnet://-x",
            "telnet://a b",
            "telnet://a/b",
            // Not an address: a host called telnet, and a user.
            "telnet:host",
            "telnet@host",
        ] {
            match parse(bad) {
                None => {}
                Some(quick) => assert!(
                    matches!(quick.run, Run::Ssh(_)),
                    "{bad:?} is {:?}",
                    quick.run
                ),
            }
        }
        assert_eq!(told("telnet://"), None);
        assert_eq!(told("telnet://me@host"), None);
        assert_eq!(told("telnet://host:0"), None);
    }

    // Serial ports.

    fn serial_of(text: &str) -> Option<Serial> {
        match parse(text)?.run {
            Run::Serial(serial) => Some(serial),
            _ => None,
        }
    }

    #[test]
    fn the_name_of_a_com_port_is_a_serial_port_at_the_usual_settings() {
        let port = serial_of("COM3").unwrap();
        assert_eq!(port, Serial::on("COM3"));
        assert_eq!(told("COM3"), certain("COM3"));
        // In any case and with blanks around, and as Windows writes it.
        assert_eq!(serial_of(" com12 ").unwrap().target(), "COM12");
        assert_eq!(serial_of("Com256").unwrap().target(), "COM256");
    }

    #[test]
    fn a_speed_after_a_colon_is_the_baud_rate() {
        let port = serial_of("COM3:9600").unwrap();
        assert_eq!(port.settings.baud, 9600);
        assert_eq!(port.settings.port, "COM3");
        assert_eq!(port.settings.frame().to_string(), "8N1");
        assert_eq!(serial_of("com7:921600").unwrap().settings.baud, 921_600);
        assert_eq!(told("COM3:9600"), certain("COM3"));
    }

    #[test]
    fn a_com_port_that_is_none_is_what_it_is_otherwise() {
        // No number, a number of zero, one that is too long, and a speed that
        // is none. The last is a host and a port, which it cannot be.
        for text in [
            "COM",
            "COM0",
            "COM00",
            "COM12345",
            "COM3:",
            "COM3:0",
            "COM3:fast",
        ] {
            assert_eq!(serial_of(text), None, "{text:?}");
        }
        assert_eq!(told("COM3:fast"), None);
        // A word that only starts like one is a host.
        for text in ["COM3a", "COMX", "com-3", "COM3.example.com"] {
            assert_eq!(serial_of(text), None, "{text:?}");
        }
        assert_eq!(told("COM3a"), Some(("COM3a".to_owned(), true)));
        assert_eq!(told("comx"), Some(("comx".to_owned(), true)));
    }

    #[test]
    fn a_name_of_a_port_in_a_place_of_ssh_is_asked_for_as_an_address() {
        assert_eq!(told("ssh://com3"), certain("com3"));
        assert_eq!(told("me@com3"), certain("me@com3"));
    }
}
