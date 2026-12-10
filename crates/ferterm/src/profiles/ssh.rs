//! An SSH connection as a profile has it, and the command line of the
//! `ssh` program that makes it.
//!
//! FerTerm has no SSH client of its own. A connection is the system's
//! OpenSSH, run in a pane as any shell is, so that its keys, its agent, its
//! `known_hosts` and its `ssh_config` are all in use as they are for the
//! user at a prompt. What this file knows is how to ask `ssh` for what a
//! profile says.
//!
//! The command line is made of separate arguments and not of one string,
//! so nothing a profile holds can be taken for the shell's own words. What
//! could still be taken for an option of `ssh`, a host or a user name that
//! starts with a hyphen, is refused by [`Ssh::check`] and kept apart from
//! the options by `--` in any case.

use std::ffi::OsString;
use std::path::PathBuf;

/// A connection that `ssh` makes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Ssh {
    /// The host to connect to: a name or an address. An IPv6 address is
    /// written without brackets.
    pub host: String,
    /// The port, where it is not the one that `ssh` is set up to use for
    /// the host (`-p`).
    pub port: Option<u16>,
    /// The user to log in as, where it is not the one that `ssh` is set up
    /// to use for the host.
    pub user: Option<String>,
    /// A private key to log in with (`-i`).
    pub identity_file: Option<PathBuf>,
    /// The host to go through to get to `host`, as `-J` says it: a host,
    /// or several with commas between them, each as `[user@]host[:port]`.
    pub jump_host: Option<String>,
    /// The ports of this machine to forward, each in the form `-L` takes:
    /// `[bind_address:]port:host:hostport`.
    pub local_forwards: Vec<String>,
    /// The ports of the host to forward back, each as `-R` takes it.
    pub remote_forwards: Vec<String>,
    /// The ports of this machine that are SOCKS proxies through the host,
    /// each as `-D` takes it: `[bind_address:]port`.
    pub dynamic_forwards: Vec<String>,
    /// Whether the host may use the keys of the agent here (`-A`).
    pub agent_forwarding: bool,
    /// Whether the host may open windows on the display here (`-X`).
    pub x11: bool,
    /// How often, in seconds, to ask the host whether it is still there
    /// (`-o ServerAliveInterval=`). `None` leaves that to `ssh`'s own
    /// settings.
    pub keepalive: Option<u32>,
    /// More options for `ssh`, each one argument, put before the host. A
    /// command to run on the host is not one of them: that is a profile
    /// for `ssh` itself, run as a program.
    pub args: Vec<String>,
}

impl Ssh {
    /// A connection to `host`, with nothing else set.
    pub fn to(host: impl Into<String>) -> Ssh {
        Ssh {
            host: host.into(),
            ..Ssh::default()
        }
    }

    /// The arguments to give `ssh` to make this connection, from the
    /// options in the order of the fields to the host last.
    ///
    /// `--` stands before the host, so that however the host or the user
    /// was written it is not an option of `ssh`.
    pub fn command_line(&self) -> Vec<OsString> {
        let mut line: Vec<OsString> = Vec::new();
        let mut option = |flag: &str, value: Option<OsString>| {
            line.push(flag.into());
            line.extend(value);
        };
        if let Some(port) = self.port {
            option("-p", Some(port.to_string().into()));
        }
        if let Some(identity) = &self.identity_file {
            option("-i", Some(identity.clone().into_os_string()));
        }
        if let Some(jump) = &self.jump_host {
            option("-J", Some(jump.into()));
        }
        for forward in &self.local_forwards {
            option("-L", Some(forward.into()));
        }
        for forward in &self.remote_forwards {
            option("-R", Some(forward.into()));
        }
        for forward in &self.dynamic_forwards {
            option("-D", Some(forward.into()));
        }
        if self.agent_forwarding {
            option("-A", None);
        }
        if self.x11 {
            option("-X", None);
        }
        if let Some(seconds) = self.keepalive {
            option("-o", Some(format!("ServerAliveInterval={seconds}").into()));
        }
        line.extend(self.args.iter().map(OsString::from));
        line.push("--".into());
        line.push(self.destination().into());
        line
    }

    /// Where the connection goes, as `ssh` takes it: `user@host`, or just
    /// the host where there is no user.
    pub fn destination(&self) -> String {
        match &self.user {
            Some(user) => format!("{user}@{}", self.host),
            None => self.host.clone(),
        }
    }

    /// Where the connection goes, as a person reads it: the destination
    /// with the port, as `user@host:port`. A host that is an IPv6 address
    /// is in brackets then, as it is in a URL.
    pub fn target(&self) -> String {
        let mut target = String::new();
        if let Some(user) = &self.user {
            target.push_str(user);
            target.push('@');
        }
        match self.port {
            Some(port) if self.host.contains(':') => {
                target.push_str(&format!("[{}]:{port}", self.host));
            }
            Some(port) => target.push_str(&format!("{}:{port}", self.host)),
            None => target.push_str(&self.host),
        }
        target
    }

    /// Whether the connection can be asked of `ssh`, and if it cannot, why
    /// not, as the words that follow "a host" or such: for a person to
    /// read.
    ///
    /// A host and a user that name something are what this is for, and above
    /// all ones that cannot be taken for an option: there is a text box
    /// in this program that anything can be typed in.
    ///
    /// # Errors
    ///
    /// Returns what is wrong with the first thing that is.
    pub fn check(&self) -> Result<(), String> {
        let word = |what: &str, text: &str| {
            if text.is_empty() {
                Err(format!("the {what} is empty"))
            } else if text.starts_with('-') {
                Err(format!("the {what} {text:?} starts with a hyphen"))
            } else if text.chars().any(|c| c.is_whitespace() || c.is_control()) {
                Err(format!(
                    "the {what} {text:?} has a blank or a control character in it"
                ))
            } else {
                Ok(())
            }
        };
        word("host", &self.host)?;
        if self.host.contains('@') {
            return Err(format!("the host {:?} has an @ in it", self.host));
        }
        if let Some(user) = &self.user {
            word("user", user)?;
        }
        if self.port == Some(0) {
            return Err("the port is 0".to_owned());
        }
        if let Some(jump) = &self.jump_host {
            word("jump host", jump)?;
        }
        let forwards = [
            ("local forward", &self.local_forwards),
            ("remote forward", &self.remote_forwards),
            ("dynamic forward", &self.dynamic_forwards),
        ];
        for (what, specs) in forwards {
            for spec in specs {
                word(what, spec)?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(ssh: &Ssh) -> Vec<String> {
        let line = ssh.command_line();
        line.iter()
            .map(|arg| arg.to_str().unwrap().to_owned())
            .collect()
    }

    #[test]
    fn a_host_alone_is_ssh_to_that_host() {
        assert_eq!(line(&Ssh::to("example.com")), ["--", "example.com"]);
    }

    #[test]
    fn a_user_goes_before_the_host() {
        let ssh = Ssh {
            user: Some("me".into()),
            ..Ssh::to("example.com")
        };
        assert_eq!(line(&ssh), ["--", "me@example.com"]);
        assert_eq!(ssh.destination(), "me@example.com");
    }

    #[test]
    fn every_option_is_asked_for_in_the_order_of_the_fields() {
        let ssh = Ssh {
            host: "inner".into(),
            port: Some(2222),
            user: Some("me".into()),
            identity_file: Some(PathBuf::from(r"C:\Users\me\.ssh\id ed25519")),
            jump_host: Some("bastion,me@gate:2200".into()),
            local_forwards: vec!["8080:localhost:80".into(), "5432:db:5432".into()],
            remote_forwards: vec!["9000:localhost:9000".into()],
            dynamic_forwards: vec!["1080".into()],
            agent_forwarding: true,
            x11: true,
            keepalive: Some(30),
            args: vec!["-v".into(), "-o".into(), "StrictHostKeyChecking=no".into()],
        };
        assert_eq!(
            line(&ssh),
            [
                "-p",
                "2222",
                "-i",
                r"C:\Users\me\.ssh\id ed25519",
                "-J",
                "bastion,me@gate:2200",
                "-L",
                "8080:localhost:80",
                "-L",
                "5432:db:5432",
                "-R",
                "9000:localhost:9000",
                "-D",
                "1080",
                "-A",
                "-X",
                "-o",
                "ServerAliveInterval=30",
                "-v",
                "-o",
                "StrictHostKeyChecking=no",
                "--",
                "me@inner",
            ]
        );
    }

    #[test]
    fn what_is_not_set_is_not_asked_for() {
        let ssh = Ssh {
            agent_forwarding: false,
            x11: false,
            keepalive: None,
            ..Ssh::to("h")
        };
        assert_eq!(line(&ssh), ["--", "h"]);
    }

    #[test]
    fn an_argument_with_blanks_or_quotes_stays_one_argument() {
        // Quoting for the system is the PTY's work, which keeps each
        // argument whole: here it is only to stay one.
        let ssh = Ssh {
            identity_file: Some(PathBuf::from("a \"key\"")),
            args: vec!["-o".into(), "ProxyCommand=nc %h %p".into()],
            ..Ssh::to("h")
        };
        let line = ssh.command_line();
        assert_eq!(line[1], "a \"key\"");
        assert_eq!(line[3], "ProxyCommand=nc %h %p");
        assert_eq!(line.len(), 6);
    }

    #[test]
    fn a_connection_is_told_as_user_host_and_port() {
        let ssh = Ssh {
            user: Some("me".into()),
            port: Some(22),
            ..Ssh::to("host")
        };
        assert_eq!(ssh.target(), "me@host:22");
        assert_eq!(Ssh::to("host").target(), "host");
        let v6 = Ssh {
            port: Some(2222),
            ..Ssh::to("fe80::1")
        };
        assert_eq!(v6.target(), "[fe80::1]:2222");
        let v6_without_port = Ssh::to("fe80::1");
        assert_eq!(v6_without_port.target(), "fe80::1");
    }

    #[test]
    fn a_host_or_user_that_could_be_an_option_is_refused() {
        let refused = |ssh: Ssh| ssh.check().unwrap_err();
        assert!(refused(Ssh::to("-oProxyCommand=calc")).contains("starts with a hyphen"));
        let user = Ssh {
            user: Some("-oProxyCommand=calc".into()),
            ..Ssh::to("h")
        };
        assert!(refused(user).contains("user"));
        assert!(refused(Ssh::to("")).contains("host is empty"));
        assert!(refused(Ssh::to("a b")).contains("blank"));
        assert!(refused(Ssh::to("a\tb")).contains("blank"));
        assert!(refused(Ssh::to("a@b")).contains('@'));
        let port = Ssh {
            port: Some(0),
            ..Ssh::to("h")
        };
        assert!(refused(port).contains("port"));
        let jump = Ssh {
            jump_host: Some(String::new()),
            ..Ssh::to("h")
        };
        assert!(refused(jump).contains("jump host"));
        let forward = Ssh {
            local_forwards: vec!["80:h:80".into(), "bad spec".into()],
            ..Ssh::to("h")
        };
        assert!(refused(forward).contains("local forward"));
    }

    #[test]
    fn an_ordinary_connection_is_accepted() {
        let ssh = Ssh {
            user: Some("me.name_1".into()),
            port: Some(22),
            jump_host: Some("me@bastion:2200".into()),
            local_forwards: vec!["127.0.0.1:8080:localhost:80".into()],
            ..Ssh::to("host-1.example.com")
        };
        assert_eq!(ssh.check(), Ok(()));
        assert_eq!(Ssh::to("fe80::1%eth0").check(), Ok(()));
    }
}
