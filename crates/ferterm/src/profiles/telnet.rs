//! A Telnet connection as a profile has it: where it goes, and nothing else.
//!
//! The connection itself is made by the `telnet` module when a pane is
//! started, on a thread of its own, since looking up a name and waiting for
//! the server can take seconds. Nothing here connects, and nothing here looks
//! a name up: [`Telnet::check`] only says whether what a profile holds could
//! be asked of the network at all.

/// The port that Telnet servers listen on unless they are set up otherwise.
pub const DEFAULT_PORT: u16 = 23;

/// A Telnet connection.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Telnet {
    /// The host to connect to: a name or an address. An IPv6 address is
    /// written without brackets.
    pub host: String,
    pub port: u16,
}

impl Telnet {
    /// A connection to `host` on the port that Telnet has.
    pub fn to(host: impl Into<String>) -> Telnet {
        Telnet {
            host: host.into(),
            port: DEFAULT_PORT,
        }
    }

    /// Where the connection goes, as a person reads it: `host:port`. A host
    /// that is an IPv6 address is in brackets then, as it is in a URL.
    pub fn target(&self) -> String {
        match self.host.contains(':') {
            true => format!("[{}]:{}", self.host, self.port),
            false => format!("{}:{}", self.host, self.port),
        }
    }

    /// Whether the connection can be asked of the network, and if it cannot,
    /// why not, in words that follow "a host" or such, for a person to read.
    ///
    /// # Errors
    ///
    /// Returns what is wrong with the first thing that is: an empty host or
    /// one with a blank, a control character or an `@` in it, one that
    /// starts with a hyphen, which no name does, and the port 0.
    pub fn check(&self) -> Result<(), String> {
        let host = &self.host;
        if host.is_empty() {
            Err("the host is empty".to_owned())
        } else if host.starts_with('-') {
            Err(format!("the host {host:?} starts with a hyphen"))
        } else if host.chars().any(|c| c.is_whitespace() || c.is_control()) {
            Err(format!(
                "the host {host:?} has a blank or a control character in it"
            ))
        } else if host.contains('@') {
            Err(format!("the host {host:?} has an @ in it"))
        } else if self.port == 0 {
            Err("the port is 0".to_owned())
        } else {
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_connection_goes_to_the_port_of_telnet_unless_it_is_given_another() {
        let telnet = Telnet::to("example.org");
        assert_eq!(telnet.port, 23);
        assert_eq!(telnet.target(), "example.org:23");
        let other = Telnet {
            port: 2323,
            ..telnet
        };
        assert_eq!(other.target(), "example.org:2323");
    }

    #[test]
    fn an_ipv6_address_is_in_brackets_where_it_is_shown_with_a_port() {
        assert_eq!(Telnet::to("fe80::1").target(), "[fe80::1]:23");
    }

    #[test]
    fn a_host_and_a_port_that_name_something_pass() {
        for host in ["example.org", "10.0.0.1", "fe80::1%eth0", "build_1"] {
            assert_eq!(Telnet::to(host).check(), Ok(()), "{host:?}");
        }
    }

    #[test]
    fn what_cannot_be_a_host_or_a_port_is_said_why() {
        let check = |host: &str, port| {
            Telnet {
                host: host.to_owned(),
                port,
            }
            .check()
        };
        assert_eq!(check("", 23), Err("the host is empty".to_owned()));
        assert!(check("-v", 23).unwrap_err().contains("hyphen"));
        assert!(check("a b", 23).unwrap_err().contains("blank"));
        assert!(check("a\tb", 23).unwrap_err().contains("control"));
        assert!(check("me@host", 23).unwrap_err().contains('@'));
        assert_eq!(check("host", 0), Err("the port is 0".to_owned()));
    }
}
