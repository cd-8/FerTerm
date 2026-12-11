//! A serial (COM) port with the same shape as a PTY, so that a pane can be fed
//! by either.
//!
//! [`Serial::open`] opens the port and returns the two halves of the session:
//!
//! - [`Serial`] stays with the thread that owns the terminal. It writes what is
//!   typed. A write never blocks and never fails: what the port is slow to
//!   send, as it is at a low speed or while the other end holds the line,
//!   waits in memory, however much it is. Dropping the `Serial` closes the
//!   port, without blocking.
//! - [`SerialReader`] is what the device sends. Reading blocks, so it is meant
//!   to be moved to a thread of its own. A read of zero bytes means that the
//!   `Serial` was dropped. A port that goes away, as a USB adapter does when it
//!   is unplugged, ends the reads with an error. Nothing waits in a loop for
//!   either to happen: an idle port costs no processor time.
//!
//! ```ignore
//! let settings = Settings::new("COM3");
//! let (mut serial, mut reader) = Serial::open(&settings)?;
//! thread::spawn(move || {
//!     let mut buf = [0; 4096];
//!     while let Ok(n @ 1..) = reader.read(&mut buf) {
//!         // hand buf[..n] to the terminal emulator
//!     }
//!     // the port is closed or gone
//! });
//! serial.write_all(b"AT\r")?;
//! ```
//!
//! A port has no size, so [`Serial::resize`] does nothing; it is there so that
//! a pane treats the two alike.
//!
//! Next to the port are the pieces the app needs to show it as a terminal does:
//!
//! - [`Settings`] and what they are made of, with a reader from text for each,
//!   for the config file. [`ports`] lists the ports the machine has.
//! - [`TypedNewline`] and [`ReceivedNewline`] convert the new lines of what is
//!   typed and of what arrives, for devices whose idea of a new line is not the
//!   terminal's.
//! - [`hex_dump`] shows bytes as hexadecimal, for a device that does not send
//!   text.
//!
//! Only the port itself is specific to an operating system: it has a file next
//! to `windows.rs`, as the PTY does. Supporting a new platform means adding a
//! file that defines `Serial`, `SerialReader` and `port_names`.

mod hex;
mod newline;
mod settings;

use std::cmp::Ordering;

#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use windows::Serial;
#[cfg(all(windows, test))]
pub(crate) use windows::tests::pipe;
// Named in the signature of `Serial::open`, and by nothing else of the app,
// which boxes it.
#[cfg(windows)]
#[allow(unused_imports)]
pub use windows::SerialReader;

#[cfg(not(windows))]
compile_error!(
    "ferterm::serial is only implemented for Windows so far; this platform has no serial backend yet"
);

pub use hex::hex_dump;
pub use newline::{NewlineConverter, ReceivedNewline, TypedNewline};
#[allow(unused_imports)]
pub use settings::{
    COMMON_BAUD_RATES, DEFAULT_BAUD, DataBits, FlowControl, Frame, InvalidSetting, Parity,
    Settings, StopBits, parse_baud,
};

/// The names of the serial ports the machine has now, such as `COM3`, in the
/// order a person expects: `COM2` comes before `COM10`. A port that is open is
/// listed too. An adapter that is plugged in appears, and one that is unplugged
/// is gone, so the answer is only as old as the call.
pub fn ports() -> Vec<String> {
    let mut names = windows::port_names();
    names.sort_by(|a, b| natural_order(a, b));
    names.dedup();
    names
}

/// Compares two names by their letters, ignoring case, and by the value of
/// each run of digits, so that `COM2` is before `COM10`. Names that this finds
/// equal (`COM3` and `com3`, `COM03` and `COM3`) are put in the order of their
/// bytes, so the order is the same whatever the order they came in.
fn natural_order(a: &str, b: &str) -> Ordering {
    let (mut left, mut right) = (a.chars().peekable(), b.chars().peekable());
    loop {
        match (left.peek().copied(), right.peek().copied()) {
            (None, None) => return a.cmp(b),
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(x), Some(y)) if x.is_ascii_digit() && y.is_ascii_digit() => {
                let (x, y) = (digits(&mut left), digits(&mut right));
                // Without the zeros in front, the longer number is the greater.
                let (x, y) = (x.trim_start_matches('0'), y.trim_start_matches('0'));
                match x.len().cmp(&y.len()).then_with(|| x.cmp(y)) {
                    Ordering::Equal => {}
                    other => return other,
                }
            }
            (Some(x), Some(y)) => {
                match x.to_ascii_uppercase().cmp(&y.to_ascii_uppercase()) {
                    Ordering::Equal => {}
                    other => return other,
                }
                left.next();
                right.next();
            }
        }
    }
}

/// Takes the run of digits at the front of `chars`.
fn digits(chars: &mut std::iter::Peekable<std::str::Chars<'_>>) -> String {
    let mut run = String::new();
    while let Some(digit) = chars.next_if(char::is_ascii_digit) {
        run.push(digit);
    }
    run
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sorted(names: &[&str]) -> Vec<String> {
        let mut names: Vec<String> = names.iter().map(|name| name.to_string()).collect();
        names.sort_by(|a, b| natural_order(a, b));
        names
    }

    #[test]
    fn port_numbers_are_ordered_by_value() {
        assert_eq!(
            sorted(&["COM10", "COM2", "COM1", "COM100", "COM11", "COM9"]),
            ["COM1", "COM2", "COM9", "COM10", "COM11", "COM100"]
        );
    }

    #[test]
    fn port_names_are_ordered_by_their_letters_first() {
        assert_eq!(
            sorted(&["COM3", "CNCA0", "COM12", "USB1", "CNCB10", "CNCB2"]),
            ["CNCA0", "CNCB2", "CNCB10", "COM3", "COM12", "USB1"]
        );
    }

    #[test]
    fn case_does_not_decide_the_order_of_different_names() {
        assert_eq!(
            sorted(&["com10", "COM2", "Com1"]),
            ["Com1", "COM2", "com10"]
        );
    }

    #[test]
    fn a_name_that_is_the_start_of_another_comes_first() {
        assert_eq!(sorted(&["COM3A", "COM3", "COM"]), ["COM", "COM3", "COM3A"]);
    }

    #[test]
    fn numbers_with_zeros_in_front_are_compared_by_value_and_then_by_bytes() {
        assert_eq!(
            sorted(&["COM10", "COM03", "COM3", "COM2"]),
            ["COM2", "COM03", "COM3", "COM10"]
        );
        assert_eq!(
            natural_order("COM003", "COM3"),
            natural_order("COM003", "COM3")
        );
        assert_ne!(natural_order("COM03", "COM3"), Ordering::Equal);
    }

    #[test]
    fn a_number_too_big_for_any_integer_is_still_ordered() {
        let big = "COM99999999999999999999999999";
        let bigger = "COM100000000000000000000000000";
        assert_eq!(sorted(&[bigger, big, "COM1"]), ["COM1", big, bigger]);
    }

    #[test]
    fn the_order_is_the_same_whatever_order_the_names_come_in() {
        let names = ["COM2", "com2", "COM10", "COM1", "COM02", "CNCA0", "COM"];
        let forward = sorted(&names);
        let mut reversed = names;
        reversed.reverse();
        assert_eq!(sorted(&reversed), forward);
    }

    #[test]
    fn the_ports_of_this_machine_are_listed_in_order_without_repeats() {
        let ports = ports();
        assert!(ports.iter().all(|port| !port.is_empty()));
        assert_eq!(
            sorted(&ports.iter().map(String::as_str).collect::<Vec<_>>()),
            ports
        );
        let mut unique = ports.clone();
        unique.dedup();
        assert_eq!(unique, ports);
    }
}
