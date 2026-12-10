//! Quick connect: what is typed in the list of profiles, read as a place to
//! connect to.
//!
//! ```text
//! me@example.com          user and host
//! me@example.com:2222     and a port
//! example.com:2222        a host and a port
//! ssh://me@example.com    as an address, with `ssh://` before it
//! [fe80::1]:22            an IPv6 address, in brackets where there is a port
//! 192.168.1.5             an IPv4 address
//! ```
//!
//! Anything that has a user, a port or the `ssh://` of an address, and an
//! IP address, is a place to connect to for certain. A word alone, `build`
//! or `example.com`, is as likely to be what somebody types to find a profile
//! with, which Enter then opens: such a word is a place to connect to only
//! as far as there is nothing else for it to be, which is for the list to
//! tell ([`Quick::bare`]).

use super::ssh::Ssh;

/// What `ssh://` starts an address with.
const SCHEME: &str = "ssh://";

/// A place that a text names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Quick {
    /// The connection to make.
    pub ssh: Ssh,
    /// The text is a host and nothing else, which is also what a person
    /// types to look a profile up.
    pub bare: bool,
}

/// What `text` says to connect to, if it says anything: `[user@]host[:port]`
/// or an address with `ssh://` before it. Blanks around it do not count.
pub fn parse(text: &str) -> Option<Quick> {
    let text = text.trim();
    let (text, is_address) = match text.get(..SCHEME.len()) {
        Some(start) if start.eq_ignore_ascii_case(SCHEME) => {
            (text[SCHEME.len()..].trim_end_matches('/'), true)
        }
        _ => (text, false),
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
        ssh,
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

    /// What `text` is to connect to, as `user@host:port`, and whether it
    /// is a host and nothing else.
    fn told(text: &str) -> Option<(String, bool)> {
        parse(text).map(|quick| (quick.ssh.target(), quick.bare))
    }

    fn certain(target: &str) -> Option<(String, bool)> {
        Some((target.to_owned(), false))
    }

    #[test]
    fn a_user_and_a_host_connect() {
        assert_eq!(told("me@example.com"), certain("me@example.com"));
        let quick = parse("me@example.com").unwrap();
        assert_eq!(quick.ssh.user.as_deref(), Some("me"));
        assert_eq!(quick.ssh.host, "example.com");
        assert_eq!(quick.ssh.port, None);
    }

    #[test]
    fn a_port_follows_the_host() {
        assert_eq!(told("me@host:2222"), certain("me@host:2222"));
        assert_eq!(told("host:22"), certain("host:22"));
        let quick = parse("host:2222").unwrap();
        assert_eq!(
            (quick.ssh.host.as_str(), quick.ssh.port),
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
        assert_eq!(parse("[fe80::1]:22").unwrap().ssh.host, "fe80::1");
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
        assert_eq!(quick.ssh.user.as_deref(), Some("me@corp.example"));
        assert_eq!(quick.ssh.host, "host");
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
            assert_eq!(quick.ssh.check(), Ok(()), "{text:?}");
        }
    }
}
