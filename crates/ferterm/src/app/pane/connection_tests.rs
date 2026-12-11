//! Tests of panes whose profile is a Telnet connection or a serial port.
//!
//! A Telnet connection is made for real, to a server of the test on a port of
//! this machine. A serial port is not: opening one is for a person, who
//! knows what is plugged in, and the ports of a machine can be ones that
//! start a connection of their own. A named pipe stands in for it, as it
//! does for the tests of the `serial` module, and the pane is told to make
//! its connection from that.

use std::fs::File;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::Duration;

use ferterm_core::{Key, Mods, Size};

use super::feed::{Connection, Feed, Start};
use super::tests::{SCROLLBACK, TIMEOUT, close, pump_until, rows, screen};
use super::{Pane, PaneId};
use crate::profiles::{OnExit, Profile, Run, Serial, Telnet};
use crate::serial::{self, ReceivedNewline, TypedNewline};
use crate::telnet;

const SIZE: Size = Size::new(80, 24);

/// What a pane without a window is woken by, and the wakes it sends.
fn waker() -> (impl Fn(PaneId) + Send + Sync + 'static, Receiver<PaneId>) {
    let (sender, wakes) = mpsc::channel();
    // The test may be over by the time the thread that makes the connection
    // is.
    let wake = move |id| {
        let _ = sender.send(id);
    };
    (wake, wakes)
}

/// Whether `needle` is somewhere in `haystack`.
fn has(haystack: &[u8], needle: &[u8]) -> bool {
    haystack
        .windows(needle.len())
        .any(|window| window == needle)
}

/// How many rows of the pane's screen have `text` in them.
fn rows_with(pane: &Pane, text: &str) -> usize {
    rows(pane).iter().filter(|row| row.contains(text)).count()
}

// Telnet, against a server of the test.

/// Listens on a port of this machine and has `serve` do what a Telnet server
/// does with each of the first `connections` that are made, in turn, on a
/// thread of its own. Returns the port.
fn serve(connections: usize, mut serve: impl FnMut(usize, TcpStream) + Send + 'static) -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    thread::spawn(move || {
        for number in 0..connections {
            let Ok((stream, _)) = listener.accept() else {
                return;
            };
            serve(number, stream);
        }
    });
    port
}

/// A port of this machine that nothing listens on.
fn unused_port() -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.local_addr().unwrap().port()
}

fn telnet_profile(port: u16, on_exit: OnExit) -> Profile {
    let mut telnet = Telnet::to("127.0.0.1");
    telnet.port = port;
    Profile {
        on_exit,
        ..Profile::connection(Run::Telnet(telnet))
    }
}

/// A pane of `profile`, as the app makes one, and the wakes it sends.
fn launch(profile: &Profile) -> (Pane, Receiver<PaneId>) {
    let (wake, wakes) = waker();
    let pane = Pane::launch(PaneId(7), profile, SIZE, SCROLLBACK, wake).unwrap();
    (pane, wakes)
}

#[test]
fn a_telnet_pane_says_that_it_is_connecting_at_once_and_then_shows_what_the_server_sends() {
    let port = serve(1, |_, mut stream| {
        stream.write_all(b"hello from the server\r\n").unwrap();
    });
    let (mut pane, wakes) = launch(&telnet_profile(port, OnExit::Close));
    // Before the pane has been pumped once: the connection is not up, and
    // the pane is there all the same.
    assert_eq!(
        rows(&pane)[0],
        format!("Connecting to 127.0.0.1:{port}\u{2026}")
    );
    assert!(!pane.has_ended());
    pump_until(&mut pane, &wakes, "what the server sends", |pane| {
        screen(pane).contains("hello from the server")
    });
    let rows = rows(&pane);
    assert_eq!(rows[1], "Connected.");
    assert_eq!(rows[2], "hello from the server");
    // The server has hung up, and the profile says that the pane goes.
    pump_until(&mut pane, &wakes, "the pane to end", Pane::has_ended);
    close(pane);
}

#[test]
fn a_telnet_pane_that_is_kept_says_that_the_connection_closed_and_any_key_connects_again() {
    let port = serve(2, |number, mut stream| match number {
        0 => stream.write_all(b"first\r\n").unwrap(),
        _ => {
            stream.write_all(b"second\r\n").unwrap();
            // Stays up until the pane lets go of it.
            let _ = stream.read_to_end(&mut Vec::new());
        }
    });
    let (mut pane, wakes) = launch(&telnet_profile(port, OnExit::Auto));
    pump_until(&mut pane, &wakes, "the line that says it is over", |pane| {
        screen(pane).contains("[Connection closed. Press any key to reconnect.]")
    });
    // It stays, and takes no text, but a key.
    assert!(!pane.has_ended());
    assert!(!pane.takes_text());
    pane.send_key(Key::Char('x'), Mods::empty());
    pump_until(&mut pane, &wakes, "the second connection", |pane| {
        screen(pane).contains("second")
    });
    assert!(pane.takes_text());
    assert_eq!(rows_with(&pane, "Connecting to"), 1);
    close(pane);
}

#[test]
fn restarting_a_telnet_pane_connects_again_in_the_same_pane() {
    let port = serve(2, |number, mut stream| {
        let said = format!("connection {number}\r\n");
        stream.write_all(said.as_bytes()).unwrap();
        let _ = stream.read_to_end(&mut Vec::new());
    });
    let (mut pane, wakes) = launch(&telnet_profile(port, OnExit::Auto));
    pump_until(&mut pane, &wakes, "the first connection", |pane| {
        screen(pane).contains("connection 0")
    });
    pane.restart().unwrap();
    assert!(
        rows(&pane)
            .iter()
            .any(|row| *row == format!("Connecting to 127.0.0.1:{port}\u{2026}"))
    );
    pump_until(&mut pane, &wakes, "the second connection", |pane| {
        screen(pane).contains("connection 1")
    });
    close(pane);
}

#[test]
fn a_connection_that_cannot_be_made_says_why_and_ends_a_pane_that_is_to_close() {
    let port = unused_port();
    let (mut pane, wakes) = launch(&telnet_profile(port, OnExit::Close));
    pump_until(&mut pane, &wakes, "the pane to end", Pane::has_ended);
    let screen = screen(&pane);
    assert!(
        screen.contains(&format!("Cannot connect: 127.0.0.1:{port}")),
        "{screen}"
    );
    close(pane);
}

#[test]
fn a_connection_that_cannot_be_made_is_kept_by_a_profile_that_reconnects_and_not_made_again() {
    let port = unused_port();
    let (mut pane, wakes) = launch(&telnet_profile(port, OnExit::Reconnect));
    pump_until(&mut pane, &wakes, "the line that says it is over", |pane| {
        screen(pane).contains("Press any key to reconnect")
    });
    // A connection that is not up for a moment is not tried again without
    // end: it would do nothing but fail, and flood the screen with it.
    assert!(!pane.has_ended());
    assert_eq!(rows_with(&pane, "Connecting to"), 1);
    assert_eq!(rows_with(&pane, "Cannot connect"), 1);
    close(pane);
}

#[test]
fn what_is_typed_before_the_connection_is_up_is_dropped_and_not_sent_when_it_is() {
    let (told, got) = mpsc::channel();
    let port = serve(1, move |_, mut stream| {
        stream.write_all(b"login: ").unwrap();
        let mut received = Vec::new();
        let mut buffer = [0; 64];
        // Until what was typed after the prompt has come: whatever was typed
        // before it would have come first.
        while !has(&received, b"ok") {
            match stream.read(&mut buffer) {
                Ok(read @ 1..) => received.extend_from_slice(&buffer[..read]),
                _ => break,
            }
        }
        let _ = told.send(received);
    });
    // The connection is made when the test lets it be.
    let profile = telnet_profile(port, OnExit::Close);
    let Start::Connection(connection) = Start::of(&profile, None) else {
        panic!("a Telnet connection is a connection");
    };
    let (release, released) = mpsc::channel::<()>();
    let connection = connection.made_by(move |size| {
        released.recv().unwrap();
        let (telnet, reader) = telnet::Telnet::connect("127.0.0.1", port, size)?;
        Ok((Feed::Telnet(telnet), Box::new(reader)))
    });
    let (wake, wakes) = waker();
    let mut pane = Pane::connected_by(PaneId(7), &profile, connection, SIZE, wake).unwrap();
    pane.send_text("secret\r");
    release.send(()).unwrap();
    pump_until(&mut pane, &wakes, "the prompt", |pane| {
        screen(pane).contains("login:")
    });
    pane.send_text("ok\r");
    let received = got.recv_timeout(TIMEOUT).unwrap();
    assert!(has(&received, b"ok"), "{received:?}");
    assert!(!has(&received, b"secret"), "{received:?}");
    close(pane);
}

#[test]
fn a_pane_that_ends_before_its_connection_is_made_does_not_wait_for_it() {
    let profile = telnet_profile(1, OnExit::Close);
    let Start::Connection(connection) = Start::of(&profile, None) else {
        panic!("a Telnet connection is a connection");
    };
    // A name that is never looked up, as far as the pane can tell.
    let (release, released) = mpsc::channel::<()>();
    let connection = connection.made_by(move |_| {
        let _ = released.recv();
        Err(std::io::Error::other("given up"))
    });
    let (wake, _wakes) = waker();
    let pane = Pane::connected_by(PaneId(7), &profile, connection, SIZE, wake).unwrap();
    assert!(pane.end().wait(Duration::from_secs(5)));
    drop(release);
}

// A serial port, as the end of a named pipe.

/// A pane of `serial`, made from the pipe's end that a port would be, and the
/// other end, which is the device.
fn serial_pane(serial: Serial) -> (Pane, Receiver<PaneId>, File) {
    let (port, reader, device) = serial::pipe();
    let profile = Profile {
        on_exit: OnExit::Auto,
        ..Profile::connection(Run::Serial(serial))
    };
    let Start::Connection(connection) = Start::of(&profile, None) else {
        panic!("a serial port is a connection");
    };
    let connection: Connection =
        connection.made_by(move |_| Ok((Feed::Serial(port), Box::new(reader))));
    let (wake, wakes) = waker();
    let pane = Pane::connected_by(PaneId(7), &profile, connection, SIZE, wake).unwrap();
    (pane, wakes, device)
}

/// A serial profile of the port that a test makes up, with one setting
/// changed.
fn port(change: impl FnOnce(&mut Serial)) -> Serial {
    let mut serial = Serial::on("COM3");
    change(&mut serial);
    serial
}

/// Waits until the pane has said that the port is open.
fn until_open(pane: &mut Pane, wakes: &Receiver<PaneId>) {
    pump_until(pane, wakes, "the port to be open", |pane| {
        screen(pane).contains("Port opened.")
    });
}

/// What the device is sent: `len` bytes of it, which it is waited for.
fn read_device(device: &File, len: usize) -> Vec<u8> {
    let mut device = device.try_clone().unwrap();
    let (sender, received) = mpsc::channel();
    thread::spawn(move || {
        let mut got = vec![0; len];
        let _ = sender.send(device.read_exact(&mut got).map(|()| got));
    });
    received
        .recv_timeout(TIMEOUT)
        .expect("the device was sent nothing")
        .unwrap()
}

#[test]
fn a_serial_pane_says_what_it_opens_at_once_and_then_that_it_has() {
    let (mut pane, wakes, _device) = serial_pane(Serial::on("COM3"));
    assert_eq!(rows(&pane)[0], "Opening COM3 115200 8N1\u{2026}");
    until_open(&mut pane, &wakes);
    assert_eq!(rows(&pane)[1], "Port opened.");
    close(pane);
}

#[test]
fn what_the_device_sends_is_shown_as_it_is_where_the_profile_says_nothing_of_it() {
    let (mut pane, wakes, mut device) = serial_pane(Serial::on("COM3"));
    until_open(&mut pane, &wakes);
    device.write_all(b"one\r\ntwo\r\n").unwrap();
    pump_until(&mut pane, &wakes, "what the device sends", |pane| {
        screen(pane).contains("two")
    });
    let rows = rows(&pane);
    assert_eq!((rows[2].as_str(), rows[3].as_str()), ("one", "two"));
    close(pane);
}

#[test]
fn a_device_that_ends_its_lines_with_lf_has_them_shown_as_lines() {
    let serial = port(|serial| serial.output_newline = ReceivedNewline::LfToCrLf);
    let (mut pane, wakes, mut device) = serial_pane(serial);
    until_open(&mut pane, &wakes);
    device.write_all(b"one\ntwo\n").unwrap();
    pump_until(&mut pane, &wakes, "what the device sends", |pane| {
        screen(pane).contains("two")
    });
    let rows = rows(&pane);
    assert_eq!((rows[2].as_str(), rows[3].as_str()), ("one", "two"));
    close(pane);
}

#[test]
fn a_device_that_sends_bytes_has_them_shown_as_a_hexadecimal_dump() {
    let serial = port(|serial| serial.hex_output = true);
    let (mut pane, wakes, mut device) = serial_pane(serial);
    until_open(&mut pane, &wakes);
    device.write_all(b"Hi\r\n").unwrap();
    pump_until(&mut pane, &wakes, "the dump", |pane| {
        screen(pane).contains("Hi..")
    });
    assert_eq!(rows(&pane)[2], "48 69 0D 0A  Hi..");
    close(pane);
}

#[test]
fn what_is_typed_at_a_serial_pane_goes_to_the_device_with_the_new_lines_the_profile_says() {
    let serial = port(|serial| serial.input_newline = Some(TypedNewline::CrLf));
    let (mut pane, wakes, device) = serial_pane(serial);
    until_open(&mut pane, &wakes);
    pane.send_text("AT\r");
    assert_eq!(read_device(&device, 4), b"AT\r\n");
    // The Enter key sends a `CR`, which is a new line as well.
    pane.send_key(Key::Enter, Mods::empty());
    assert_eq!(read_device(&device, 2), b"\r\n");
    close(pane);
}

#[test]
fn what_is_typed_is_not_shown_unless_the_profile_has_a_local_echo() {
    let (mut pane, wakes, device) = serial_pane(Serial::on("COM3"));
    until_open(&mut pane, &wakes);
    pane.send_text("hi");
    assert_eq!(read_device(&device, 2), b"hi");
    pane.pump(Duration::from_millis(4));
    assert!(!screen(&pane).contains("hi"), "{}", screen(&pane));
    close(pane);
}

#[test]
fn with_a_local_echo_what_is_typed_is_shown_as_well_as_sent() {
    let serial = port(|serial| serial.local_echo = true);
    let (mut pane, wakes, device) = serial_pane(serial);
    until_open(&mut pane, &wakes);
    pane.send_text("hi\r");
    assert_eq!(read_device(&device, 3), b"hi\r");
    let rows = rows(&pane);
    assert_eq!(rows[2], "hi");
    // The new line was echoed as one, and the cursor is on the next row.
    assert_eq!(pane.terminal().cursor().row, 3);
    assert_eq!(pane.terminal().cursor().col, 0);
    close(pane);
}

#[test]
fn a_serial_pane_whose_device_goes_is_kept_and_says_that_the_port_is_closed() {
    let (mut pane, wakes, device) = serial_pane(Serial::on("COM3"));
    until_open(&mut pane, &wakes);
    drop(device);
    pump_until(&mut pane, &wakes, "the line that says it is over", |pane| {
        screen(pane).contains("[Port closed. Press any key to reconnect.]")
    });
    assert!(!pane.has_ended());
    close(pane);
}

#[test]
fn resizing_a_serial_pane_changes_its_terminal_and_nothing_else() {
    let (mut pane, wakes, _device) = serial_pane(Serial::on("COM3"));
    until_open(&mut pane, &wakes);
    pane.resize(Size::new(100, 30));
    assert_eq!(pane.terminal().size(), Size::new(100, 30));
    close(pane);
}

#[test]
fn a_port_that_does_not_exist_says_why_and_ends_a_pane_that_is_to_close() {
    // No such port is in any machine: nothing is opened.
    let serial = Serial::on("COM998");
    let profile = Profile {
        on_exit: OnExit::Close,
        ..Profile::connection(Run::Serial(serial))
    };
    let (mut pane, wakes) = launch(&profile);
    assert_eq!(rows(&pane)[0], "Opening COM998 115200 8N1\u{2026}");
    pump_until(&mut pane, &wakes, "the pane to end", Pane::has_ended);
    let screen = screen(&pane);
    assert!(screen.contains("Cannot open the port: "), "{screen}");
    assert!(screen.contains("COM998"), "{screen}");
    close(pane);
}
