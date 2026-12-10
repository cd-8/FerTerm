//! A Telnet connection with the same shape as a PTY, so that a pane can be fed
//! by either.
//!
//! [`Telnet::connect`] opens the connection and returns the two halves of it:
//!
//! - [`Telnet`] stays with the thread that owns the terminal. It writes what is
//!   typed and tells the server the size of the terminal. A write never blocks
//!   and never fails: what the server is slow to take waits in memory, however
//!   much it is. Dropping the `Telnet` ends the connection, without blocking.
//! - [`TelnetReader`] is what the server sends. Reading blocks, so it is meant
//!   to be moved to a thread of its own. A read of zero bytes means the
//!   connection is over, whether the server closed it, it broke or the `Telnet`
//!   was dropped; there is no other signal.
//!
//! ```ignore
//! let (mut telnet, mut reader) = Telnet::connect("example.org", 23, Size::new(80, 24))?;
//! thread::spawn(move || {
//!     let mut buf = [0; 4096];
//!     while let Ok(n @ 1..) = reader.read(&mut buf) {
//!         // hand buf[..n] to the terminal emulator
//!     }
//!     // the connection is over
//! });
//! telnet.write_all(b"hello\r")?;
//! telnet.resize(Size::new(120, 40))?;
//! ```
//!
//! What is read is text for the terminal: the Telnet commands in it have been
//! carried out and taken out. What is written is what was typed: it is made
//! into what Telnet sends. Both follow the rules in [`protocol`]; among them,
//! the Enter key is sent as `CR LF`.
//!
//! The reader answers the server's commands (it agrees to a few options and
//! refuses the rest), and has to send those answers while the owner of the
//! `Telnet` may be writing, so both go through one queue, and only a writer
//! thread ever waits for the socket.
//!
//! Only one thing here is specific to an operating system: ending a read that is
//! waiting for the server, which Windows needs more for than shutting the
//! socket down. It has a file next to `windows.rs`, as the PTY does.

mod protocol;
#[cfg(windows)]
mod windows;

use std::io::{self, Read, Write};
use std::net::{Shutdown, TcpStream, ToSocketAddrs};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use ferterm_core::Size;

use protocol::Protocol;
#[cfg(windows)]
use windows::{interrupt, was_interrupted};

/// Makes the transfers that are waiting on `socket` fail, on whichever thread.
/// Shutting a socket down is enough for that on every platform but Windows,
/// which has its own way.
#[cfg(not(windows))]
fn interrupt(_socket: &TcpStream) {}

/// Whether `err` is what a transfer fails with when it is made to by
/// [`interrupt`].
#[cfg(not(windows))]
fn was_interrupted(_err: &io::Error) -> bool {
    false
}

/// How long [`Telnet::connect`] waits for a connection, in all, whatever
/// number of addresses the name has.
pub const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);

/// The most the reader takes from the socket in one read.
const READ_BYTES: usize = 4096;

/// The controlling half of a Telnet connection: writes what is typed, tells the
/// server the size of the terminal and, when dropped, ends the connection.
///
/// Writing sends bytes to the server as if they had been typed: UTF-8 text and
/// terminal input sequences. A write never blocks, however much is written and
/// whether or not the server is reading. All of the bytes are accepted at once,
/// and they reach the server in the order they were written. Until the server
/// takes them they are held in memory, and nothing limits how much that is
/// except how much is written.
///
/// A write never fails either, so it does not tell what becomes of the bytes.
/// Input that has not been sent when the connection ends is discarded, and so
/// is input written after that. The way to learn that the connection is over is
/// the end of the [`TelnetReader`]. Flushing does nothing: it does not wait for
/// the server.
///
/// Dropping a `Telnet` never blocks, whether or not anyone is reading the
/// reader and however much input is waiting to be sent; that input is
/// discarded. The connection is closed, and the reader reaches its end.
/// Output it had not read by then may be lost.
///
/// A `Telnet` can be moved to another thread.
pub struct Telnet {
    link: Arc<Mutex<Link>>,
    /// The socket, which the reader and the writer thread use as well. It is
    /// here to end the connection by.
    socket: Arc<TcpStream>,
    /// Tells the writer thread to leave the rest of the queue unwritten.
    abandoned: Arc<AtomicBool>,
}

/// The reading half of a Telnet connection: everything the server sends, as the
/// byte stream a terminal emulator parses, with the Telnet commands taken out.
///
/// `read` blocks until there is text, so a reader belongs on a thread of its
/// own; it is `Send` for that purpose. `Ok(0)` is returned once the connection
/// is over, and every later read returns `Ok(0)` as well. A connection that
/// broke is the end of the output, as a connection that was closed is: the
/// reader does not tell them apart. Only an error that is none of those is
/// returned as one.
///
/// A read does not return for what has no text in it, such as the commands that
/// start a connection; it goes on waiting.
pub struct TelnetReader {
    socket: Arc<TcpStream>,
    link: Arc<Mutex<Link>>,
    /// What the last read from the socket was, before it was taken apart.
    raw: Box<[u8; READ_BYTES]>,
    /// The text that came of it, of which `consumed` bytes have been given out.
    text: Vec<u8>,
    consumed: usize,
}

/// What the reader and the writer share: the state of the protocol, and the
/// way to the socket. Held for as long as a message takes to be made and
/// queued, never for I/O, so that two messages are queued in the order their
/// contents were decided in.
struct Link {
    protocol: Protocol,
    /// Feeds the writer thread, and has no bound. Each element is one message.
    queue: Sender<Box<[u8]>>,
}

impl Link {
    /// Queues `message` to be written after everything queued before.
    fn queue(&self, message: Vec<u8>) {
        if !message.is_empty() {
            // Fails once the writer thread has ended because the connection has
            // failed. There is nobody to write to then.
            let _ = self.queue.send(message.into_boxed_slice());
        }
    }
}

fn locked(link: &Mutex<Link>) -> MutexGuard<'_, Link> {
    // Nothing panics while holding this lock, and the value is valid at every
    // point anyway.
    link.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Telnet {
    /// Connects to `host` (a name or an address) on `port`, for a terminal of
    /// the given size.
    ///
    /// This waits for the connection, for up to [`CONNECT_TIMEOUT`] and for
    /// the name to be looked up besides, so it is not to be called on a thread
    /// that must stay responsive.
    ///
    /// # Errors
    ///
    /// Fails if the name cannot be resolved or nobody accepts the connection
    /// in time. The error says which host and port it was.
    pub fn connect(host: &str, port: u16, size: Size) -> io::Result<(Telnet, TelnetReader)> {
        Telnet::connect_within(host, port, size, CONNECT_TIMEOUT)
    }

    fn connect_within(
        host: &str,
        port: u16,
        size: Size,
        timeout: Duration,
    ) -> io::Result<(Telnet, TelnetReader)> {
        let socket = open(host, port, timeout)
            .map_err(|err| io::Error::new(err.kind(), format!("{host}:{port}: {err}")))?;
        // A keystroke is a message of its own, and is not to wait for company.
        let _ = socket.set_nodelay(true);

        let (queue, queued) = mpsc::channel();
        let link = Arc::new(Mutex::new(Link {
            protocol: Protocol::new(size),
            queue,
        }));
        let abandoned = Arc::new(AtomicBool::new(false));
        let socket = Arc::new(socket);
        let writer = Arc::clone(&socket);
        let stop = Arc::clone(&abandoned);
        thread::Builder::new()
            .name("telnet-write".into())
            .spawn(move || write_queued(&writer, queued, &stop))?;

        Ok((
            Telnet {
                link: Arc::clone(&link),
                socket: Arc::clone(&socket),
                abandoned,
            },
            TelnetReader {
                socket,
                link,
                raw: Box::new([0; READ_BYTES]),
                text: Vec::new(),
                consumed: 0,
            },
        ))
    }

    /// Tells the server that the terminal now has `size` cells, if it has
    /// asked to be told. A size of zero columns or rows is treated as one.
    ///
    /// Never fails: the server is told as far as it is going to be, and that
    /// cannot be known from here.
    pub fn resize(&self, size: Size) -> io::Result<()> {
        let mut link = locked(&self.link);
        let mut message = Vec::new();
        link.protocol.resize(size, &mut message);
        link.queue(message);
        Ok(())
    }
}

impl Write for Telnet {
    /// Accepts all of `buf` and returns at once. The result is always
    /// `Ok(buf.len())`.
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let mut message = Vec::with_capacity(buf.len());
        // Queued before the lock is let go, so that what is typed does not
        // pass an answer to a command that was decided on before it.
        let link = locked(&self.link);
        link.protocol.send(buf, &mut message);
        link.queue(message);
        Ok(buf.len())
    }

    /// Does nothing, and always returns `Ok`. In particular it does not wait
    /// for the server to take what was written.
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Drop for Telnet {
    fn drop(&mut self) {
        self.abandoned.store(true, Ordering::Release);
        // Wakes the writer thread, should it be waiting for something to
        // write, so that it sees that.
        let _ = locked(&self.link).queue.send(Box::new([]));
        // Ends the reads and the writes that are waiting on the socket, on
        // whichever thread, and those that are begun later. Neither waits for the
        // server. The order matters: a transfer that starts after the shutdown
        // fails by itself, so the one that is interrupted next is the only
        // other there can be.
        let _ = self.socket.shutdown(Shutdown::Both);
        interrupt(&self.socket);
    }
}

impl Read for TelnetReader {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }
        while self.consumed == self.text.len() {
            self.text.clear();
            self.consumed = 0;
            let read = match (&*self.socket).read(&mut self.raw[..]) {
                Ok(0) => return Ok(0),
                Ok(read) => read,
                Err(err) if err.kind() == io::ErrorKind::Interrupted => continue,
                Err(err) if connection_is_over(&err) => return Ok(0),
                Err(err) => return Err(err),
            };
            let mut replies = Vec::new();
            let mut link = locked(&self.link);
            link.protocol
                .receive(&self.raw[..read], &mut self.text, &mut replies);
            link.queue(replies);
        }
        let len = buf.len().min(self.text.len() - self.consumed);
        buf[..len].copy_from_slice(&self.text[self.consumed..self.consumed + len]);
        self.consumed += len;
        Ok(len)
    }
}

/// Whether `err` says that the connection is gone, which for a reader is the
/// end of the output. That includes a read that was ended on purpose, which
/// is what happens when the `Telnet` is dropped.
fn connection_is_over(err: &io::Error) -> bool {
    use io::ErrorKind::{
        BrokenPipe, ConnectionAborted, ConnectionReset, NotConnected, UnexpectedEof,
    };
    was_interrupted(err)
        || matches!(
            err.kind(),
            BrokenPipe | ConnectionAborted | ConnectionReset | NotConnected | UnexpectedEof
        )
}

/// Connects to the first address of `host` that answers within `timeout`, which
/// is shared out among the addresses so that one that does not answer cannot use
/// it all.
fn open(host: &str, port: u16, timeout: Duration) -> io::Result<TcpStream> {
    let deadline = Instant::now() + timeout;
    let addresses: Vec<_> = (host, port).to_socket_addrs()?.collect();
    let mut failure = None;
    for (index, address) in addresses.iter().enumerate() {
        let left = deadline.saturating_duration_since(Instant::now());
        let attempt = left / u32::try_from(addresses.len() - index).unwrap_or(u32::MAX);
        if attempt.is_zero() {
            break;
        }
        match TcpStream::connect_timeout(address, attempt) {
            Ok(socket) => return Ok(socket),
            Err(err) => failure = Some(err),
        }
    }
    Err(failure.unwrap_or_else(|| {
        let reason = if addresses.is_empty() {
            "the name has no address"
        } else {
            "timed out"
        };
        io::Error::new(io::ErrorKind::TimedOut, reason)
    }))
}

/// The writer thread's whole job: writes what is queued to the socket, in
/// order, until the queue is abandoned or the connection fails.
///
/// Returning drops `queued`, and whatever is queued after that is dropped too.
fn write_queued(mut socket: &TcpStream, queued: Receiver<Box<[u8]>>, abandoned: &AtomicBool) {
    // The thread waits here while the queue is empty, and is woken to an end
    // if the `Telnet` is dropped meanwhile.
    for message in queued {
        if abandoned.load(Ordering::Acquire) || socket.write_all(&message).is_err() {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use std::net::TcpListener;
    use std::sync::mpsc::RecvTimeoutError;

    use super::protocol::IAC;
    use super::*;

    /// Longer than any step of a test should take, even on a busy machine.
    const TIMEOUT: Duration = Duration::from_secs(30);

    const DO: u8 = 253;
    const WILL: u8 = 251;
    const WONT: u8 = 252;
    const SB: u8 = 250;
    const SE: u8 = 240;
    const NAWS: u8 = 31;

    struct Fixture {
        telnet: Telnet,
        /// What the reader reads, one element for each read, until its end.
        text: Receiver<Vec<u8>>,
        server: TcpStream,
    }

    /// A client connected to a server that this test plays.
    fn connected() -> Fixture {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let (telnet, mut reader) = Telnet::connect("127.0.0.1", port, Size::new(80, 24)).unwrap();
        let (server, _) = listener.accept().unwrap();
        server.set_read_timeout(Some(TIMEOUT)).unwrap();

        let (queue, text) = mpsc::channel();
        thread::spawn(move || {
            let mut buf = [0; 100];
            while let Ok(read @ 1..) = reader.read(&mut buf) {
                if queue.send(buf[..read].to_vec()).is_err() {
                    break;
                }
            }
        });
        Fixture {
            telnet,
            text,
            server,
        }
    }

    impl Fixture {
        /// What the server receives next: exactly `len` bytes.
        fn server_gets(&mut self, len: usize) -> Vec<u8> {
            let mut got = vec![0; len];
            self.server.read_exact(&mut got).unwrap();
            got
        }

        /// The text the terminal is given next, however it is split in reads.
        fn text_of(&self, len: usize) -> Vec<u8> {
            let mut got = Vec::new();
            while got.len() < len {
                got.extend(self.text.recv_timeout(TIMEOUT).expect("text to arrive"));
            }
            got
        }
    }

    /// Waits for the end of the reader's output.
    fn wait_for_the_end(text: &Receiver<Vec<u8>>) {
        loop {
            match text.recv_timeout(TIMEOUT) {
                Ok(_) => {}
                Err(RecvTimeoutError::Disconnected) => return,
                Err(RecvTimeoutError::Timeout) => panic!("the output did not end"),
            }
        }
    }

    #[test]
    fn a_server_that_asks_for_the_window_size_is_given_it_now_and_at_every_resize() {
        let mut fixture = connected();
        fixture.server.write_all(&[IAC, DO, NAWS]).unwrap();
        assert_eq!(
            fixture.server_gets(12),
            [IAC, WILL, NAWS, IAC, SB, NAWS, 0, 80, 0, 24, IAC, SE]
        );

        fixture.telnet.resize(Size::new(255, 30)).unwrap();
        assert_eq!(
            fixture.server_gets(10),
            [IAC, SB, NAWS, 0, 255, 255, 0, 30, IAC, SE]
        );
    }

    #[test]
    fn text_goes_both_ways_with_the_commands_taken_out_and_255_escaped() {
        let mut fixture = connected();
        // Commands alone make no text, so the reader waits for the text that
        // follows them instead of reporting the end.
        fixture.server.write_all(&[IAC, DO, 24]).unwrap();
        assert_eq!(fixture.server_gets(3), [IAC, WILL, 24]);
        fixture.server.write_all(b"login: ").unwrap();
        assert_eq!(fixture.text_of(7), b"login: ");

        fixture
            .server
            .write_all(&[b'a', IAC, IAC, b'b', b'\r', 0])
            .unwrap();
        assert_eq!(fixture.text_of(4), [b'a', 255, b'b', b'\r']);

        fixture.telnet.write_all(b"root\r").unwrap();
        assert_eq!(fixture.server_gets(6), b"root\r\n");
        fixture.telnet.write_all(&[1, 255, 2]).unwrap();
        assert_eq!(fixture.server_gets(4), [1, 255, 255, 2]);
    }

    #[test]
    fn a_request_that_was_agreed_to_is_answered_once() {
        let mut fixture = connected();
        fixture
            .server
            .write_all(&[IAC, DO, NAWS, IAC, DO, NAWS, b'.'])
            .unwrap();
        // The text shows that both requests were read.
        assert_eq!(fixture.text_of(1), b".");
        assert_eq!(
            fixture.server_gets(12),
            [IAC, WILL, NAWS, IAC, SB, NAWS, 0, 80, 0, 24, IAC, SE]
        );
        let short = Duration::from_millis(100);
        fixture.server.set_read_timeout(Some(short)).unwrap();
        let mut more = [0; 1];
        assert!(
            fixture.server.read(&mut more).is_err(),
            "nothing else was said"
        );
    }

    #[test]
    fn what_the_server_asks_for_that_we_do_not_do_is_refused() {
        let mut fixture = connected();
        fixture.server.write_all(&[IAC, DO, 39]).unwrap();
        assert_eq!(fixture.server_gets(3), [IAC, WONT, 39]);
    }

    #[test]
    fn the_server_closing_ends_the_reader() {
        let Fixture { text, server, .. } = connected();
        drop(server);
        wait_for_the_end(&text);
    }

    #[test]
    fn dropping_the_telnet_ends_the_reader_and_the_server_sees_it_close() {
        let Fixture {
            telnet,
            text,
            mut server,
        } = connected();
        drop(telnet);
        assert!(matches!(
            text.recv_timeout(TIMEOUT),
            Err(RecvTimeoutError::Disconnected)
        ));
        let mut buf = [0; 1];
        // The end of the stream, or a connection reset.
        assert!(matches!(server.read(&mut buf), Ok(0) | Err(_)));
    }

    #[test]
    fn dropping_the_telnet_ends_a_read_whether_it_is_waiting_already_or_not_yet() {
        // The server says nothing and keeps the connection open, so the only
        // way the read can end is the drop. It is dropped at the moment the
        // reader thread is about to wait, and later, and in between.
        for pause_micros in [0, 100, 300, 1000, 3000, 10_000, 50_000] {
            for _ in 0..5 {
                let Fixture {
                    telnet,
                    text,
                    server,
                } = connected();
                thread::sleep(Duration::from_micros(pause_micros));
                drop(telnet);
                wait_for_the_end(&text);
                drop(server);
            }
        }
    }

    #[test]
    fn writing_never_blocks_and_dropping_does_not_wait_for_a_server_that_does_not_read() {
        let Fixture {
            mut telnet, text, ..
        } = connected();
        let started = Instant::now();
        // Far more than the sockets hold between them, so that the writer
        // thread ends up waiting for the server.
        let chunk = vec![b'x'; 1024 * 1024];
        for _ in 0..32 {
            telnet.write_all(&chunk).unwrap();
        }
        thread::sleep(Duration::from_millis(200));
        drop(telnet);
        assert!(started.elapsed() < TIMEOUT / 2);
        wait_for_the_end(&text);
    }

    #[test]
    fn the_writer_thread_gives_up_the_socket_when_the_telnet_is_dropped() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let (mut telnet, reader) = Telnet::connect("127.0.0.1", port, Size::new(80, 24)).unwrap();
        let (_server, _) = listener.accept().unwrap();
        let chunk = vec![b'x'; 1024 * 1024];
        for _ in 0..32 {
            telnet.write_all(&chunk).unwrap();
        }
        thread::sleep(Duration::from_millis(200));
        // The `Telnet`, the reader and the writer thread hold the socket.
        assert_eq!(Arc::strong_count(&reader.socket), 3);
        drop(telnet);
        let deadline = Instant::now() + TIMEOUT;
        while Arc::strong_count(&reader.socket) > 1 {
            assert!(
                Instant::now() < deadline,
                "the writer thread is still there"
            );
            thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn a_connection_that_is_refused_is_an_error_that_names_the_server() {
        let port = {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            listener.local_addr().unwrap().port()
        };
        let err = Telnet::connect_within("127.0.0.1", port, Size::new(80, 24), TIMEOUT)
            .err()
            .expect("nobody is listening");
        assert!(
            err.to_string().contains(&format!("127.0.0.1:{port}")),
            "{err}"
        );
    }

    #[test]
    fn a_name_that_cannot_be_looked_up_is_an_error() {
        // Not a name at all, so that no lookup is attempted over the network.
        let err = Telnet::connect("not a host name", 23, Size::new(80, 24)).err();
        assert!(err.is_some());
    }

    #[test]
    fn a_small_buffer_gets_the_text_in_pieces_and_in_order() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let (_telnet, mut reader) = Telnet::connect("127.0.0.1", port, Size::new(80, 24)).unwrap();
        let (mut server, _) = listener.accept().unwrap();
        server.write_all(b"hello, world").unwrap();
        drop(server);

        let mut got = Vec::new();
        let mut buf = [0; 5];
        while let Ok(read @ 1..) = reader.read(&mut buf) {
            assert!(read <= buf.len());
            got.extend_from_slice(&buf[..read]);
        }
        assert_eq!(got, b"hello, world");
    }
}
