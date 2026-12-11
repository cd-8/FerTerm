//! What a live pane is fed by and writes to: a PTY, a Telnet connection or a
//! serial port, whichever its profile says.
//!
//! Each has the same shape, two halves: one that stays with the thread that
//! owns the pane, which writes what is typed and says how big the terminal
//! is, and a reader, which is moved to a thread of its own. [`Feed`] is the
//! first half, an enum over the three, since which one a pane has is known
//! only when it is started. A trait would be one more thing to read for
//! nothing: all three are known here, and nothing outside this file adds a
//! fourth.
//!
//! # Making one
//!
//! A shell on a PTY is started at once, and the pane is a terminal with a
//! shell behind it before it is first drawn. A connection is not: looking up
//! a name and waiting for a server takes seconds, and opening a port can take
//! as long as the driver does, which for a Bluetooth port is a connection of
//! its own. So a connection is made on the thread that goes on to read it,
//! and the pane is there from the first moment, with a line that says that it
//! is being made:
//!
//! ```text
//! pane ─ Feed::Pending(receiver) ◄──(the feed, once made)── connect thread
//!        output queue ◄─ "Connected." / the error ─ then what it reads ──┘
//! ```
//!
//! The feed is sent to the pane when it is made, and the pane takes it the
//! next time it writes, resizes or is pumped. Until then what is typed is
//! dropped, and not kept to be sent when the connection is up: it was typed
//! for a screen that said "Connecting", and a line typed ahead of a login
//! prompt would reach the server before the prompt did, and could well be a
//! password in the open. A connection that fails says why in the pane, and
//! its output ends: the pane then ends as that of a program does, and what
//! its profile says becomes of it.

use std::io::{self, Read, Write};
use std::path::Path;
use std::sync::mpsc::{Receiver, Sender, SyncSender};

use ferterm_core::Size;

use super::live::forward;
use super::shape::{Output, Shaped, Typing};
use crate::profiles::{self, Invocation, Profile, Run};
use crate::pty::{Pty, Shell};
use crate::{serial, telnet};

/// The half of a pane's session that writes to it and sizes it.
pub enum Feed {
    Pty(Pty),
    Telnet(telnet::Telnet),
    Serial(serial::Serial),
    /// A connection that is being made on a thread of its own, which sends
    /// the feed here once it is. It never does if the connection fails, and
    /// the sending end is gone then.
    Pending(Receiver<Feed>),
}

impl Feed {
    /// Whether the feed is made: a connection that was being made, and is,
    /// takes its place here. A shell is made from the first moment.
    pub fn is_ready(&mut self) -> bool {
        if let Feed::Pending(made) = self {
            match made.try_recv() {
                Ok(feed) => *self = feed,
                Err(_) => return false,
            }
        }
        true
    }

    /// Writes `bytes` as if they were typed, without waiting for whatever is
    /// at the other end to take them: it never blocks, however much is
    /// written. Returns false, with the bytes dropped, if the feed is not
    /// made yet.
    pub fn write(&mut self, bytes: &[u8]) -> bool {
        if !self.is_ready() {
            return false;
        }
        let written = match self {
            Feed::Pty(pty) => pty.write_all(bytes),
            Feed::Telnet(telnet) => telnet.write_all(bytes),
            Feed::Serial(serial) => serial.write_all(bytes),
            Feed::Pending(_) => return false,
        };
        // Cannot fail. What is written to a session that is over is dropped,
        // and the end of its output is how the pane learns that it is.
        let _ = written;
        true
    }

    /// Tells what is at the other end that the terminal has `size` cells, as
    /// far as it is one that wants to be told. A serial port has no size and
    /// a feed that is not made yet is told when it is.
    pub fn resize(&self, size: Size) {
        // Fails only if the session is on its way out, which the end of its
        // output reports.
        let _ = match self {
            Feed::Pty(pty) => pty.resize(size),
            Feed::Telnet(telnet) => telnet.resize(size),
            Feed::Serial(serial) => serial.resize(size),
            Feed::Pending(_) => Ok(()),
        };
    }

    /// The code the program exited with, if there is a program and it has
    /// exited.
    pub fn exit_code(&self) -> Option<u32> {
        match self {
            Feed::Pty(pty) => pty.exit_code(),
            _ => None,
        }
    }
}

/// What a pane is started with: a shell, which is put on a PTY, or a
/// connection.
pub enum Start {
    Shell(Shell),
    Connection(Connection),
}

impl Start {
    /// What `profile` is started as, in `directory`, which only a program
    /// has any use for.
    pub fn of(profile: &Profile, directory: Option<&Path>) -> Start {
        match &profile.run {
            Run::Telnet(telnet) => Start::Connection(Connection::telnet(telnet)),
            Run::Serial(serial) => Start::Connection(Connection::serial(serial)),
            Run::Program { .. } | Run::Ssh(_) => {
                let invocation = profile.run.invocation();
                let Invocation { program, args } =
                    invocation.expect("a program and an SSH connection are run as programs");
                Start::Shell(Shell {
                    program,
                    args,
                    cwd: directory.map(Path::to_path_buf),
                    env: profile.env.clone(),
                })
            }
        }
    }
}

/// What a connection comes to when it is made: the feed, and the reader of
/// what the other end sends.
pub type Link = (Feed, Box<dyn Read + Send>);

/// A Telnet connection or a serial port, to be made on a thread of its own.
pub struct Connection {
    /// What the pane says at once, as the connection is begun.
    pub opening: String,
    /// What the pane says when it is made.
    opened: String,
    /// What a failure is introduced with, `Cannot connect`, before the reason.
    failure: &'static str,
    /// What is done to what is typed, which is the pane's to do.
    pub typing: Typing,
    /// What is done to what arrives, which is for the thread that reads.
    output: Output,
    /// Makes it, for a terminal of a size. Blocks.
    connect: Box<dyn FnOnce(Size) -> io::Result<Link> + Send>,
}

impl Connection {
    /// A connection to the server that `telnet` names.
    fn telnet(telnet: &profiles::Telnet) -> Connection {
        let (host, port) = (telnet.host.clone(), telnet.port);
        Connection {
            opening: format!("Connecting to {}\u{2026}", telnet.target()),
            opened: "Connected.".to_owned(),
            failure: "Cannot connect",
            typing: Typing::default(),
            output: Output::Plain,
            connect: Box::new(move |size| {
                let (telnet, reader) = telnet::Telnet::connect(&host, port, size)?;
                Ok((Feed::Telnet(telnet), Box::new(reader)))
            }),
        }
    }

    /// The serial port that `port` names, opened as it says.
    fn serial(port: &profiles::Serial) -> Connection {
        let settings = port.settings.clone();
        Connection {
            opening: format!("Opening {}\u{2026}", port.line()),
            opened: "Port opened.".to_owned(),
            failure: "Cannot open the port",
            typing: Typing::serial(port),
            output: Output::serial(port),
            connect: Box::new(move |_| {
                let (serial, reader) = serial::Serial::open(&settings)?;
                Ok((Feed::Serial(serial), Box::new(reader)))
            }),
        }
    }

    /// The same, made by `connect` and not by what the profile says. For a
    /// test that has no port, and no server.
    #[cfg(test)]
    pub fn made_by(
        self,
        connect: impl FnOnce(Size) -> io::Result<Link> + Send + 'static,
    ) -> Connection {
        Connection {
            connect: Box::new(connect),
            ..self
        }
    }

    /// The reader thread's whole job: makes the connection, tells the pane
    /// how that went, and reads what the other end sends into `queue` until
    /// it is over. `notify` asks for a wake.
    ///
    /// The feed is sent to `made` before the pane is told that it is, so that
    /// a pane that has read of the connection finds the feed.
    pub fn run(
        self,
        size: Size,
        made: Sender<Feed>,
        queue: SyncSender<Vec<u8>>,
        notify: &dyn Fn(),
    ) {
        let Connection {
            opened,
            failure,
            output,
            connect,
            ..
        } = self;
        let say = |line: String| {
            // The pane may be gone, which leaves nobody to say it to.
            if queue.send(line.into_bytes()).is_ok() {
                notify();
            }
        };
        match connect(size) {
            Ok((feed, reader)) => {
                // Fails if the pane is gone, and the feed with it is
                // dropped, which ends the connection and so the read.
                let _ = made.send(feed);
                say(grey(&opened));
                let reader: Box<dyn Read + Send> = match output.is_plain() {
                    true => reader,
                    false => Box::new(Shaped::new(reader, output)),
                };
                let ended = forward(reader, queue.clone(), notify);
                if let Err(error) = ended {
                    say(red(&format!("Connection lost: {error}")));
                }
            }
            Err(error) => say(red(&format!("{failure}: {error}"))),
        }
    }
}

/// `line` in grey, on a line of its own, for a status line.
pub fn grey(line: &str) -> String {
    format!("\x1b[90m{line}\x1b[0m\r\n")
}

/// `line` in red, on a line of its own, for a failure.
fn red(line: &str) -> String {
    format!("\x1b[31m{line}\x1b[0m\r\n")
}
