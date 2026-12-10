//! The Telnet protocol (RFC 854 and the option negotiation that goes with it),
//! with no I/O: bytes in, bytes out.
//!
//! A [`Protocol`] sits between a socket and a terminal and does three things.
//!
//! - What the server sends goes through [`Protocol::receive`], which splits it
//!   into the text for the terminal and the replies for the server. The
//!   commands that are mixed into the text (every one starts with the byte
//!   `IAC`, 255) never reach the terminal.
//! - What the user types goes through [`Protocol::send`], which turns it into
//!   what the server expects: a literal 255 is doubled, so that it is not
//!   taken for a command, and the Enter key is sent the way Telnet sends a
//!   new line.
//! - The size of the terminal goes through [`Protocol::resize`], which tells
//!   the server when it has asked to be told.
//!
//! # Negotiation
//!
//! The two sides agree on options with `WILL`, `WONT`, `DO` and `DONT`. This
//! side starts none of them and answers each request as it comes, from a
//! fixed list:
//!
//! | Option | The server may | Why |
//! |---|---|---|
//! | Echo | do it | the server echoes what is typed, so the terminal does not |
//! | Suppress go-ahead | do it, and ask us to | character-at-a-time mode, which everything speaks |
//! | Binary transmission | do it, and ask us to | 8-bit clean data, without the new line rules |
//! | Window size (NAWS) | ask us to | so that full-screen programs know the size |
//! | Terminal type | ask us to | so that the server sends sequences we understand |
//!
//! Anything else is refused. Each side of each option is either on or off,
//! which is what RFC 1143 (the "Q method") comes to when this side never makes
//! a request of its own: a request for what is already so is not answered, and
//! so two sides that answer every answer cannot go on forever.
//!
//! # New lines
//!
//! In text mode (binary transmission off) a new line is `CR LF`, and a `CR`
//! that is not followed by `LF` is written `CR NUL`. What the server sends is
//! taken that way: `CR NUL` becomes `CR`, and `CR LF` is passed on as it is.
//! What is sent is the other way round, with one choice made: the Enter key
//! (a `CR` from the terminal) is sent as `CR LF`, not as `CR NUL`, because
//! that is what servers expect of a line typed at them, and a pasted `CR LF`
//! is sent once and not twice. A bare `LF` is sent as it is. In binary mode
//! nothing is converted, either way.

use ferterm_core::Size;

/// The byte that starts every command.
pub(super) const IAC: u8 = 255;

const SE: u8 = 240;
const SB: u8 = 250;
const WILL: u8 = 251;
const WONT: u8 = 252;
const DO: u8 = 253;
const DONT: u8 = 254;

const NUL: u8 = 0;
const LF: u8 = 10;
const CR: u8 = 13;

const BINARY: u8 = 0;
const ECHO: u8 = 1;
const SUPPRESS_GO_AHEAD: u8 = 3;
const TERMINAL_TYPE: u8 = 24;
const WINDOW_SIZE: u8 = 31;

/// The first byte of a terminal type subnegotiation, which says what follows:
/// the server asks for the type (`SEND`), and the client gives it (`IS`).
const TERMINAL_TYPE_IS: u8 = 0;
const TERMINAL_TYPE_SEND: u8 = 1;

/// What this side says its terminal is.
const TERMINAL_NAME: &[u8] = b"xterm-256color";

/// The most bytes of a subnegotiation that are kept. The rest of a longer one
/// is read and dropped, and the subnegotiation is ignored. The only ones that
/// are understood are a few bytes long.
const MAX_SUBNEGOTIATION: usize = 256;

/// Where the parser is in what the server sends. The bytes of a command can
/// arrive in different reads, so this outlives each call.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Parse {
    /// Between commands: bytes are text.
    Text,
    /// After `IAC`.
    Command,
    /// After `WILL`, `WONT`, `DO` or `DONT` (which one is held): the option
    /// is next.
    Option(u8),
    /// After `IAC SB`: the option is next.
    SubOption,
    /// In the data of a subnegotiation.
    SubData,
    /// After an `IAC` in the data of a subnegotiation: `SE` ends it and
    /// another `IAC` is a data byte.
    SubCommand,
}

/// A subnegotiation as it is being read.
#[derive(Default)]
struct Subnegotiation {
    option: u8,
    data: Vec<u8>,
    /// Set when the data was longer than `MAX_SUBNEGOTIATION`.
    overflowed: bool,
}

impl Subnegotiation {
    fn begin(&mut self, option: u8) {
        self.option = option;
        self.data.clear();
        self.overflowed = false;
    }

    fn push(&mut self, byte: u8) {
        if self.data.len() < MAX_SUBNEGOTIATION {
            self.data.push(byte);
        } else {
            self.overflowed = true;
        }
    }
}

/// The state of a Telnet connection: what has been agreed, what the terminal's
/// size is, and where the parser is in the middle of a command.
pub(super) struct Protocol {
    size: Size,
    /// Which options this side performs, by option number.
    us: [bool; 256],
    /// Which options the server performs.
    him: [bool; 256],
    parse: Parse,
    subnegotiation: Subnegotiation,
    /// Whether the last byte of text was a `CR`, which the byte after it may
    /// be the `NUL` of.
    after_cr: bool,
}

impl Protocol {
    /// The start of a connection to a terminal of `size` cells, with
    /// nothing agreed yet.
    pub fn new(size: Size) -> Self {
        Self {
            size,
            us: [false; 256],
            him: [false; 256],
            parse: Parse::Text,
            subnegotiation: Subnegotiation::default(),
            after_cr: false,
        }
    }

    /// Takes what the server sent. The text for the terminal is added to
    /// `text` and the bytes to send back to `replies`.
    ///
    /// `bytes` may end anywhere, in the middle of a command too: the rest
    /// is taken up by the next call. A command that is not understood is
    /// dropped.
    pub fn receive(&mut self, bytes: &[u8], text: &mut Vec<u8>, replies: &mut Vec<u8>) {
        for &byte in bytes {
            self.step(byte, text, replies);
        }
    }

    fn step(&mut self, byte: u8, text: &mut Vec<u8>, replies: &mut Vec<u8>) {
        match self.parse {
            Parse::Text if byte == IAC => self.parse = Parse::Command,
            Parse::Text => self.text_byte(byte, text),
            Parse::Command => match byte {
                // Two of them are a data byte that is 255.
                IAC => {
                    self.parse = Parse::Text;
                    self.text_byte(IAC, text);
                }
                WILL | WONT | DO | DONT => self.parse = Parse::Option(byte),
                SB => self.parse = Parse::SubOption,
                // The rest is what a terminal has no use for: no-operation,
                // go-ahead, interrupt and the like, and a stray `SE`.
                _ => self.parse = Parse::Text,
            },
            Parse::Option(verb) => {
                self.parse = Parse::Text;
                self.negotiate(verb, byte, replies);
            }
            Parse::SubOption => {
                self.subnegotiation.begin(byte);
                self.parse = Parse::SubData;
            }
            Parse::SubData if byte == IAC => self.parse = Parse::SubCommand,
            Parse::SubData => self.subnegotiation.push(byte),
            Parse::SubCommand => match byte {
                SE => {
                    self.parse = Parse::Text;
                    self.subnegotiate(replies);
                }
                IAC => {
                    self.subnegotiation.push(IAC);
                    self.parse = Parse::SubData;
                }
                // A subnegotiation holds no other command. The server must
                // have meant to end it: it is dropped, and this is the
                // command that follows.
                _ => {
                    self.parse = Parse::Command;
                    self.step(byte, text, replies);
                }
            },
        }
    }

    /// Adds a byte of text, leaving out the `NUL` that goes with a `CR` in
    /// text mode.
    fn text_byte(&mut self, byte: u8, text: &mut Vec<u8>) {
        if self.him[BINARY as usize] {
            self.after_cr = false;
        } else {
            if self.after_cr && byte == NUL {
                self.after_cr = false;
                return;
            }
            self.after_cr = byte == CR;
        }
        text.push(byte);
    }

    /// Answers `WILL`, `WONT`, `DO` or `DONT` for `option`.
    fn negotiate(&mut self, verb: u8, option: u8, replies: &mut Vec<u8>) {
        let index = usize::from(option);
        match verb {
            WILL if self.him[index] => {}
            WILL if server_may(option) => {
                self.him[index] = true;
                replies.extend([IAC, DO, option]);
            }
            WILL => replies.extend([IAC, DONT, option]),
            WONT if self.him[index] => {
                self.him[index] = false;
                replies.extend([IAC, DONT, option]);
            }
            DO if self.us[index] => {}
            DO if we_may(option) => {
                self.us[index] = true;
                replies.extend([IAC, WILL, option]);
                if option == WINDOW_SIZE {
                    window_size(self.size, replies);
                }
            }
            DO => replies.extend([IAC, WONT, option]),
            DONT if self.us[index] => {
                self.us[index] = false;
                replies.extend([IAC, WONT, option]);
            }
            // `WONT` or `DONT` for what is off already, which asks for nothing.
            _ => {}
        }
    }

    /// Acts on the subnegotiation that has just ended.
    fn subnegotiate(&mut self, replies: &mut Vec<u8>) {
        let Subnegotiation {
            option,
            data,
            overflowed,
        } = &self.subnegotiation;
        if *overflowed {
            return;
        }
        let asked_for_terminal_type = *option == TERMINAL_TYPE
            && self.us[usize::from(TERMINAL_TYPE)]
            && data.first() == Some(&TERMINAL_TYPE_SEND);
        if asked_for_terminal_type {
            replies.extend([IAC, SB, TERMINAL_TYPE, TERMINAL_TYPE_IS]);
            replies.extend_from_slice(TERMINAL_NAME);
            replies.extend([IAC, SE]);
        }
    }

    /// Turns what was typed into what is sent, adding it to `out`.
    ///
    /// A byte that is 255 is doubled. In text mode a `CR`, which is what the
    /// Enter key sends, becomes `CR LF`, and a `CR LF` that is already there
    /// stays one. Nothing else changes.
    pub fn send(&self, typed: &[u8], out: &mut Vec<u8>) {
        let binary = self.us[usize::from(BINARY)];
        let mut bytes = typed.iter().copied().peekable();
        while let Some(byte) = bytes.next() {
            match byte {
                IAC => out.extend([IAC, IAC]),
                CR if !binary => {
                    out.extend([CR, LF]);
                    bytes.next_if_eq(&LF);
                }
                _ => out.push(byte),
            }
        }
    }

    /// Records that the terminal now has `size` cells and, if the server has
    /// asked to be told the size, adds the message that says so to `out`.
    /// Nothing is added if the size is what it was.
    pub fn resize(&mut self, size: Size, out: &mut Vec<u8>) {
        if size == self.size {
            return;
        }
        self.size = size;
        if self.us[usize::from(WINDOW_SIZE)] {
            window_size(size, out);
        }
    }
}

/// Whether the server may perform `option`, which is to say echo, suppress
/// go-ahead, or send binary.
fn server_may(option: u8) -> bool {
    matches!(option, BINARY | ECHO | SUPPRESS_GO_AHEAD)
}

/// Whether this side may perform `option`.
fn we_may(option: u8) -> bool {
    matches!(
        option,
        BINARY | SUPPRESS_GO_AHEAD | TERMINAL_TYPE | WINDOW_SIZE
    )
}

/// Adds the subnegotiation that gives the server the window size: `IAC SB NAWS`,
/// the width and the height as two bytes each (high byte first) and `IAC SE`.
/// A byte that is 255 is doubled, as in any subnegotiation. A size of zero is
/// sent as one, since zero means that the size is not known.
fn window_size(size: Size, out: &mut Vec<u8>) {
    out.extend([IAC, SB, WINDOW_SIZE]);
    let [width, height] = [size.cols, size.rows].map(|cells| cells.max(1).to_be_bytes());
    for byte in width.into_iter().chain(height) {
        out.push(byte);
        if byte == IAC {
            out.push(IAC);
        }
    }
    out.extend([IAC, SE]);
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIZE: Size = Size::new(80, 24);

    fn protocol() -> Protocol {
        Protocol::new(SIZE)
    }

    /// What `receive` gives for `bytes`: the text and the replies.
    fn receive(protocol: &mut Protocol, bytes: &[u8]) -> (Vec<u8>, Vec<u8>) {
        let (mut text, mut replies) = (Vec::new(), Vec::new());
        protocol.receive(bytes, &mut text, &mut replies);
        (text, replies)
    }

    fn sent(protocol: &Protocol, typed: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        protocol.send(typed, &mut out);
        out
    }

    fn resized(protocol: &mut Protocol, size: Size) -> Vec<u8> {
        let mut out = Vec::new();
        protocol.resize(size, &mut out);
        out
    }

    /// The reply to one request, from a protocol where nothing was agreed.
    fn reply_to(request: [u8; 3]) -> Vec<u8> {
        receive(&mut protocol(), &request).1
    }

    #[test]
    fn plain_text_passes_through() {
        let (text, replies) = receive(&mut protocol(), b"login: ");
        assert_eq!(text, b"login: ");
        assert!(replies.is_empty());
    }

    #[test]
    fn a_doubled_iac_is_one_byte_of_text() {
        let (text, replies) = receive(&mut protocol(), &[b'a', IAC, IAC, b'b']);
        assert_eq!(text, [b'a', 255, b'b']);
        assert!(replies.is_empty());
    }

    #[test]
    fn commands_with_no_use_for_a_terminal_are_dropped() {
        // NOP, DM, BRK, IP, AO, AYT, EC, EL, GA, a stray SE and an unknown one.
        for command in [241, 242, 243, 244, 245, 246, 247, 248, 249, 240, 100] {
            let (text, replies) = receive(&mut protocol(), &[b'a', IAC, command, b'b']);
            assert_eq!(text, b"ab", "command {command}");
            assert!(replies.is_empty(), "command {command}");
        }
    }

    #[test]
    fn the_server_may_echo_and_suppress_go_ahead() {
        assert_eq!(reply_to([IAC, WILL, ECHO]), [IAC, DO, ECHO]);
        assert_eq!(
            reply_to([IAC, WILL, SUPPRESS_GO_AHEAD]),
            [IAC, DO, SUPPRESS_GO_AHEAD]
        );
    }

    #[test]
    fn the_server_may_send_binary_and_ask_us_to() {
        assert_eq!(reply_to([IAC, WILL, BINARY]), [IAC, DO, BINARY]);
        assert_eq!(reply_to([IAC, DO, BINARY]), [IAC, WILL, BINARY]);
    }

    #[test]
    fn asked_to_suppress_go_ahead_we_agree() {
        assert_eq!(
            reply_to([IAC, DO, SUPPRESS_GO_AHEAD]),
            [IAC, WILL, SUPPRESS_GO_AHEAD]
        );
    }

    #[test]
    fn asked_for_the_window_size_we_agree_and_give_it_at_once() {
        let (text, replies) = receive(&mut protocol(), &[IAC, DO, WINDOW_SIZE]);
        assert!(text.is_empty());
        assert_eq!(
            replies,
            [
                &[IAC, WILL, WINDOW_SIZE][..],
                &[IAC, SB, WINDOW_SIZE, 0, 80, 0, 24, IAC, SE],
            ]
            .concat()
        );
    }

    #[test]
    fn asked_for_the_terminal_type_we_agree() {
        assert_eq!(
            reply_to([IAC, DO, TERMINAL_TYPE]),
            [IAC, WILL, TERMINAL_TYPE]
        );
    }

    #[test]
    fn the_terminal_type_is_given_when_the_server_asks_for_it() {
        let mut protocol = protocol();
        receive(&mut protocol, &[IAC, DO, TERMINAL_TYPE]);
        let (text, replies) = receive(
            &mut protocol,
            &[IAC, SB, TERMINAL_TYPE, TERMINAL_TYPE_SEND, IAC, SE],
        );
        assert!(text.is_empty());
        let mut expected = vec![IAC, SB, TERMINAL_TYPE, TERMINAL_TYPE_IS];
        expected.extend_from_slice(b"xterm-256color");
        expected.extend([IAC, SE]);
        assert_eq!(replies, expected);
    }

    #[test]
    fn the_terminal_type_is_not_given_before_we_agreed_to() {
        let (_, replies) = receive(
            &mut protocol(),
            &[IAC, SB, TERMINAL_TYPE, TERMINAL_TYPE_SEND, IAC, SE],
        );
        assert!(replies.is_empty());
    }

    #[test]
    fn the_terminal_type_is_given_every_time_it_is_asked_for() {
        let mut protocol = protocol();
        receive(&mut protocol, &[IAC, DO, TERMINAL_TYPE]);
        let ask = [IAC, SB, TERMINAL_TYPE, TERMINAL_TYPE_SEND, IAC, SE];
        let first = receive(&mut protocol, &ask).1;
        let second = receive(&mut protocol, &ask).1;
        assert!(!first.is_empty());
        assert_eq!(first, second);
    }

    #[test]
    fn what_we_do_not_know_is_refused() {
        // Status, timing mark, terminal speed, X display location, linemode,
        // environment: and 255 itself as an option number.
        for option in [5, 6, 32, 35, 34, 39, 255] {
            assert_eq!(
                reply_to([IAC, WILL, option]),
                [IAC, DONT, option],
                "WILL {option}"
            );
            assert_eq!(
                reply_to([IAC, DO, option]),
                [IAC, WONT, option],
                "DO {option}"
            );
        }
    }

    #[test]
    fn we_do_not_ask_the_server_for_the_window_size_or_the_terminal_type() {
        assert_eq!(reply_to([IAC, WILL, WINDOW_SIZE]), [IAC, DONT, WINDOW_SIZE]);
        assert_eq!(
            reply_to([IAC, WILL, TERMINAL_TYPE]),
            [IAC, DONT, TERMINAL_TYPE]
        );
    }

    #[test]
    fn we_do_not_echo_for_the_server() {
        assert_eq!(reply_to([IAC, DO, ECHO]), [IAC, WONT, ECHO]);
    }

    #[test]
    fn a_request_for_what_is_so_already_is_not_answered_again() {
        for request in [
            [IAC, WILL, ECHO],
            [IAC, WILL, SUPPRESS_GO_AHEAD],
            [IAC, WILL, BINARY],
            [IAC, DO, BINARY],
            [IAC, DO, SUPPRESS_GO_AHEAD],
            [IAC, DO, WINDOW_SIZE],
            [IAC, DO, TERMINAL_TYPE],
        ] {
            let mut protocol = protocol();
            assert!(!receive(&mut protocol, &request).1.is_empty());
            assert!(receive(&mut protocol, &request).1.is_empty(), "{request:?}");
        }
    }

    #[test]
    fn a_refusal_that_is_answered_by_a_refusal_ends_there() {
        let mut protocol = protocol();
        assert_eq!(
            receive(&mut protocol, &[IAC, WILL, 5]).1,
            [IAC, DONT, 5],
            "the server offers, we decline"
        );
        // What a server says to a refusal, by the book, and what some say
        // that echo it.
        assert!(receive(&mut protocol, &[IAC, WONT, 5]).1.is_empty());
        assert!(receive(&mut protocol, &[IAC, DONT, 5]).1.is_empty());
        assert_eq!(receive(&mut protocol, &[IAC, DO, 5]).1, [IAC, WONT, 5]);
        assert!(receive(&mut protocol, &[IAC, DONT, 5]).1.is_empty());
        assert!(receive(&mut protocol, &[IAC, WONT, 5]).1.is_empty());
    }

    #[test]
    fn two_protocols_that_answer_everything_come_to_rest() {
        // Each side's replies are fed to the other, until nobody has anything
        // to say. This one is the client; the other is a mirror of it, which
        // asks for what the client may be asked, then answers like it.
        let (mut client, mut server) = (protocol(), protocol());
        let mut to_client = vec![
            IAC,
            WILL,
            ECHO,
            IAC,
            WILL,
            SUPPRESS_GO_AHEAD,
            IAC,
            DO,
            SUPPRESS_GO_AHEAD,
            IAC,
            DO,
            WINDOW_SIZE,
            IAC,
            DO,
            TERMINAL_TYPE,
            IAC,
            DO,
            BINARY,
            IAC,
            WILL,
            BINARY,
            IAC,
            DO,
            39,
        ];
        let mut rounds = 0;
        while !to_client.is_empty() {
            rounds += 1;
            assert!(rounds < 10, "the two sides do not stop");
            let (_, to_server) = receive(&mut client, &to_client);
            to_client = receive(&mut server, &to_server).1;
        }
    }

    #[test]
    fn a_server_that_withdraws_what_it_offered_is_agreed_with() {
        let mut protocol = protocol();
        receive(&mut protocol, &[IAC, WILL, ECHO]);
        assert_eq!(
            receive(&mut protocol, &[IAC, WONT, ECHO]).1,
            [IAC, DONT, ECHO]
        );
        // And may offer it again.
        assert_eq!(
            receive(&mut protocol, &[IAC, WILL, ECHO]).1,
            [IAC, DO, ECHO]
        );
    }

    #[test]
    fn a_server_that_takes_back_a_request_is_agreed_with() {
        let mut protocol = protocol();
        receive(&mut protocol, &[IAC, DO, TERMINAL_TYPE]);
        assert_eq!(
            receive(&mut protocol, &[IAC, DONT, TERMINAL_TYPE]).1,
            [IAC, WONT, TERMINAL_TYPE]
        );
        // The type is no longer given, since we are not doing it.
        let ask = [IAC, SB, TERMINAL_TYPE, TERMINAL_TYPE_SEND, IAC, SE];
        assert!(receive(&mut protocol, &ask).1.is_empty());
    }

    #[test]
    fn a_command_split_between_reads_is_read_whole() {
        let bytes = [
            b'a',
            IAC,
            DO,
            WINDOW_SIZE,
            b'b',
            IAC,
            SB,
            TERMINAL_TYPE,
            TERMINAL_TYPE_SEND,
            IAC,
            SE,
            b'c',
            IAC,
            IAC,
            b'd',
        ];
        let whole = receive(&mut protocol(), &bytes);
        assert_eq!(whole.0, [b'a', b'b', b'c', 255, b'd']);
        for split in 0..=bytes.len() {
            let mut protocol = protocol();
            let (mut text, mut replies) = receive(&mut protocol, &bytes[..split]);
            let (more_text, more_replies) = receive(&mut protocol, &bytes[split..]);
            text.extend(more_text);
            replies.extend(more_replies);
            assert_eq!((text, replies), whole, "split at {split}");
        }
    }

    #[test]
    fn a_command_split_into_single_bytes_is_read_whole() {
        let bytes = [b'x', IAC, WILL, ECHO, IAC, IAC, IAC, DO, WINDOW_SIZE, b'y'];
        let whole = receive(&mut protocol(), &bytes);
        let mut protocol = protocol();
        let (mut text, mut replies) = (Vec::new(), Vec::new());
        for byte in bytes {
            let (more_text, more_replies) = receive(&mut protocol, &[byte]);
            text.extend(more_text);
            replies.extend(more_replies);
        }
        assert_eq!((text, replies), whole);
    }

    #[test]
    fn a_subnegotiation_is_never_shown_as_text() {
        let (text, _) = receive(
            &mut protocol(),
            &[b'a', IAC, SB, 39, 0, b'h', b'i', IAC, IAC, IAC, SE, b'b'],
        );
        assert_eq!(text, b"ab");
    }

    #[test]
    fn a_doubled_iac_in_a_subnegotiation_does_not_end_it() {
        // If the doubled byte ended it, `SE` would be read as a command and
        // `b` as text.
        let (text, _) = receive(
            &mut protocol(),
            &[IAC, SB, 39, IAC, IAC, SE, b'b', IAC, SE, b'c'],
        );
        assert_eq!(text, b"c");
    }

    #[test]
    fn a_subnegotiation_longer_than_the_cap_is_dropped_and_what_follows_is_read() {
        let mut bytes = vec![IAC, SB, TERMINAL_TYPE, TERMINAL_TYPE_SEND];
        bytes.extend(std::iter::repeat_n(7, 100_000));
        bytes.extend([IAC, SE, b'o', b'k']);
        let mut protocol = protocol();
        receive(&mut protocol, &[IAC, DO, TERMINAL_TYPE]);
        let (text, replies) = receive(&mut protocol, &bytes);
        assert_eq!(text, b"ok");
        assert!(replies.is_empty(), "an oversized request is not answered");
        assert!(protocol.subnegotiation.data.len() <= MAX_SUBNEGOTIATION);
    }

    #[test]
    fn a_subnegotiation_of_the_longest_kept_size_is_still_read() {
        let mut bytes = vec![IAC, SB, TERMINAL_TYPE, TERMINAL_TYPE_SEND];
        bytes.extend(std::iter::repeat_n(7, MAX_SUBNEGOTIATION - 1));
        bytes.extend([IAC, SE]);
        let mut protocol = protocol();
        receive(&mut protocol, &[IAC, DO, TERMINAL_TYPE]);
        assert!(!receive(&mut protocol, &bytes).1.is_empty());
    }

    #[test]
    fn a_subnegotiation_cut_short_by_another_command_is_dropped_and_the_command_is_obeyed() {
        let mut protocol = protocol();
        let (text, replies) = receive(
            &mut protocol,
            &[
                IAC, SB, 39, b'x', IAC, WILL, ECHO, b'a', IAC, SB, 39, IAC, IAC, 5, IAC, SE,
            ],
        );
        assert_eq!(text, b"a");
        assert_eq!(replies, [IAC, DO, ECHO]);
    }

    #[test]
    fn a_subnegotiation_that_never_ends_costs_a_bounded_amount() {
        let mut protocol = protocol();
        receive(&mut protocol, &[IAC, SB, 39]);
        for _ in 0..1000 {
            receive(&mut protocol, &[1; 1000]);
        }
        assert!(protocol.subnegotiation.data.len() <= MAX_SUBNEGOTIATION);
    }

    #[test]
    fn cr_nul_is_a_cr_in_text() {
        let (text, _) = receive(&mut protocol(), b"a\r\0b\r\nc\rd");
        assert_eq!(text, b"a\rb\r\nc\rd");
    }

    #[test]
    fn cr_nul_is_a_cr_when_split_between_reads_and_around_a_command() {
        let mut protocol = protocol();
        let mut text = receive(&mut protocol, b"a\r").0;
        text.extend(receive(&mut protocol, b"\0b").0);
        assert_eq!(text, b"a\rb");

        let mut protocol = self::protocol();
        let (text, _) = receive(&mut protocol, &[b'a', CR, IAC, 241, NUL, b'b']);
        assert_eq!(text, b"a\rb");
    }

    #[test]
    fn a_nul_that_does_not_follow_a_cr_is_kept() {
        let (text, _) = receive(&mut protocol(), b"a\0\r\0\0");
        assert_eq!(text, b"a\0\r\0");
    }

    #[test]
    fn in_binary_mode_the_server_text_is_not_converted() {
        let mut protocol = protocol();
        receive(&mut protocol, &[IAC, WILL, BINARY]);
        let (text, _) = receive(&mut protocol, b"a\r\0b");
        assert_eq!(text, b"a\r\0b");
    }

    #[test]
    fn leaving_binary_mode_brings_the_conversion_back() {
        let mut protocol = protocol();
        receive(&mut protocol, &[IAC, WILL, BINARY]);
        receive(&mut protocol, &[IAC, WONT, BINARY]);
        let (text, _) = receive(&mut protocol, b"a\r\0b");
        assert_eq!(text, b"a\rb");
    }

    #[test]
    fn typed_text_is_sent_as_it_is() {
        assert_eq!(sent(&protocol(), b"ls -l"), b"ls -l");
        assert_eq!(sent(&protocol(), b""), b"");
        assert_eq!(
            sent(&protocol(), "caf\u{e9}".as_bytes()),
            "caf\u{e9}".as_bytes()
        );
    }

    #[test]
    fn a_byte_of_255_is_sent_doubled() {
        assert_eq!(sent(&protocol(), &[1, 255, 2]), [1, 255, 255, 2]);
        assert_eq!(sent(&protocol(), &[255, 255]), [255, 255, 255, 255]);
    }

    #[test]
    fn the_enter_key_is_sent_as_cr_lf() {
        assert_eq!(sent(&protocol(), b"\r"), b"\r\n");
        assert_eq!(sent(&protocol(), b"ls\r"), b"ls\r\n");
        assert_eq!(sent(&protocol(), b"a\rb\r"), b"a\r\nb\r\n");
    }

    #[test]
    fn a_cr_lf_that_is_typed_or_pasted_is_sent_once() {
        assert_eq!(sent(&protocol(), b"a\r\nb"), b"a\r\nb");
        assert_eq!(sent(&protocol(), b"\r\n\r\n"), b"\r\n\r\n");
    }

    #[test]
    fn a_lone_lf_is_sent_as_it_is() {
        assert_eq!(sent(&protocol(), b"a\nb"), b"a\nb");
        assert_eq!(sent(&protocol(), b"\n\r"), b"\n\r\n");
    }

    #[test]
    fn in_binary_mode_the_typed_text_is_not_converted_but_255_is_still_doubled() {
        let mut protocol = protocol();
        receive(&mut protocol, &[IAC, DO, BINARY]);
        assert_eq!(sent(&protocol, b"a\rb\r\nc\n"), b"a\rb\r\nc\n");
        assert_eq!(sent(&protocol, &[255, CR]), [255, 255, CR]);
    }

    #[test]
    fn the_server_being_binary_does_not_change_what_is_sent() {
        let mut protocol = protocol();
        receive(&mut protocol, &[IAC, WILL, BINARY]);
        assert_eq!(sent(&protocol, b"\r"), b"\r\n");
    }

    #[test]
    fn the_window_size_is_not_sent_unless_asked_for() {
        assert!(resized(&mut protocol(), Size::new(100, 30)).is_empty());
    }

    #[test]
    fn the_window_size_is_sent_on_every_resize_once_asked_for() {
        let mut protocol = protocol();
        receive(&mut protocol, &[IAC, DO, WINDOW_SIZE]);
        assert_eq!(
            resized(&mut protocol, Size::new(100, 30)),
            [IAC, SB, WINDOW_SIZE, 0, 100, 0, 30, IAC, SE]
        );
        assert_eq!(
            resized(&mut protocol, Size::new(120, 40)),
            [IAC, SB, WINDOW_SIZE, 0, 120, 0, 40, IAC, SE]
        );
    }

    #[test]
    fn a_resize_to_the_same_size_says_nothing() {
        let mut protocol = protocol();
        receive(&mut protocol, &[IAC, DO, WINDOW_SIZE]);
        assert!(resized(&mut protocol, SIZE).is_empty());
    }

    #[test]
    fn the_size_that_is_given_when_asked_for_is_the_latest() {
        let mut protocol = protocol();
        resized(&mut protocol, Size::new(132, 50));
        let (_, replies) = receive(&mut protocol, &[IAC, DO, WINDOW_SIZE]);
        assert_eq!(
            &replies[3..],
            [IAC, SB, WINDOW_SIZE, 0, 132, 0, 50, IAC, SE]
        );
    }

    #[test]
    fn the_window_size_stops_being_sent_when_the_server_says_so() {
        let mut protocol = protocol();
        receive(&mut protocol, &[IAC, DO, WINDOW_SIZE]);
        receive(&mut protocol, &[IAC, DONT, WINDOW_SIZE]);
        assert!(resized(&mut protocol, Size::new(100, 30)).is_empty());
    }

    #[test]
    fn a_size_with_a_byte_of_255_has_it_doubled() {
        // 255 columns, and 255 + 256 rows.
        let mut protocol = protocol();
        receive(&mut protocol, &[IAC, DO, WINDOW_SIZE]);
        assert_eq!(
            resized(&mut protocol, Size::new(255, 511)),
            [IAC, SB, WINDOW_SIZE, 0, 255, 255, 1, 255, 255, IAC, SE]
        );
    }

    #[test]
    fn a_size_of_zero_is_sent_as_one() {
        let mut protocol = protocol();
        receive(&mut protocol, &[IAC, DO, WINDOW_SIZE]);
        assert_eq!(
            resized(&mut protocol, Size::new(0, 0)),
            [IAC, SB, WINDOW_SIZE, 0, 1, 0, 1, IAC, SE]
        );
    }

    #[test]
    fn the_largest_size_is_sent() {
        let mut protocol = protocol();
        receive(&mut protocol, &[IAC, DO, WINDOW_SIZE]);
        assert_eq!(
            resized(&mut protocol, Size::new(u16::MAX, u16::MAX)),
            [
                IAC,
                SB,
                WINDOW_SIZE,
                255,
                255,
                255,
                255,
                255,
                255,
                255,
                255,
                IAC,
                SE
            ]
        );
    }
}
