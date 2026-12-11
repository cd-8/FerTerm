//! What a serial profile does to what goes through its port: the new lines
//! of what is typed, a local echo of it, and the new lines and the hexadecimal
//! dump of what arrives.
//!
//! All of it is plain functions of bytes, and knows nothing of a port, a
//! thread or a pane. The two sides are separate things, since they are done
//! on different threads:
//!
//! - [`Typing`] is for what is typed, and belongs to the thread that owns
//!   the pane. It makes what is sent of what was typed, and what is shown of
//!   it if the device does not send it back.
//! - [`Output`] is for what arrives, and belongs to the thread that reads
//!   the port, so that nothing of it costs the owner's time. [`Shaped`] is a
//!   reader that applies it.
//!
//! A profile that is not a serial port has neither, and what goes through
//! it is left as it is: [`Typing::default`] and [`Output::Plain`] do
//! nothing.

use std::borrow::Cow;
use std::io::{self, Read};
use std::iter::Peekable;

use crate::profiles::{Run, Serial};
use crate::serial::{NewlineConverter, ReceivedNewline, TypedNewline, hex_dump};

const CR: u8 = b'\r';
const LF: u8 = b'\n';
const BS: u8 = 0x08;
const DEL: u8 = 0x7F;
const TAB: u8 = b'\t';
const ESC: u8 = 0x1B;

/// What is done to what is typed, which is for the thread that owns the pane.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Typing {
    /// What every new line that is typed is sent as. `None` sends what was
    /// typed as it was.
    newline: Option<TypedNewline>,
    /// Whether what is typed is also shown.
    echo: bool,
}

impl Typing {
    /// What the profile `run` does to what is typed at its pane.
    pub fn of(run: &Run) -> Typing {
        match run {
            Run::Serial(serial) => Typing::serial(serial),
            _ => Typing::default(),
        }
    }

    /// What `serial` does to what is typed.
    pub fn serial(serial: &Serial) -> Typing {
        Typing {
            newline: serial.input_newline,
            echo: serial.local_echo,
        }
    }

    /// What is sent of `typed`: every new line in it, whichever of `CR`, `LF`
    /// and `CR LF` it was, as the profile says, and the rest as it was.
    pub fn sent<'a>(&self, typed: &'a [u8]) -> Cow<'a, [u8]> {
        match self.newline {
            Some(newline) => Cow::Owned(newline.convert(typed)),
            None => Cow::Borrowed(typed),
        }
    }

    /// What is shown of `typed` in the pane, if it is to be shown at all:
    /// see [`echo`].
    pub fn shown(&self, typed: &[u8]) -> Option<Vec<u8>> {
        self.echo.then(|| echo(typed))
    }
}

/// What to show of `typed`, for a device that does not send it back: the
/// text as it is, so that the terminal does what it does for any text.
///
/// - A new line, of any of the three kinds, is shown as `CR LF`, so that the
///   cursor goes to the start of the next line and not only to the start of
///   this one. What it was sent as is not shown: that is the device's.
/// - Backspace, which the terminal sends as `DEL`, takes back what was shown
///   last, as it does at a prompt.
/// - A tab is a tab.
/// - What is not text is not shown: the escape sequences that the arrow keys
///   and the like send, and the other control characters, none of which has
///   anything to show but what the terminal would do on seeing them.
///
/// Text in any language goes through: bytes above `0x7F` are shown as they are.
pub fn echo(typed: &[u8]) -> Vec<u8> {
    let mut shown = Vec::with_capacity(typed.len());
    let mut bytes = typed.iter().copied().peekable();
    while let Some(byte) = bytes.next() {
        match byte {
            CR | LF => {
                if byte == CR {
                    bytes.next_if_eq(&LF);
                }
                shown.extend_from_slice(b"\r\n");
            }
            BS | DEL => shown.extend_from_slice(&[BS, b' ', BS]),
            TAB => shown.push(TAB),
            ESC => skip_escape(&mut bytes),
            0x00..=0x1F => {}
            _ => shown.push(byte),
        }
    }
    shown
}

/// Takes what follows an `ESC` that makes it an escape sequence out of
/// `bytes`: a control sequence (`[`, parameters, a final byte), a `ESC O` and
/// a key, or a single byte, as the Alt key sends before a character.
fn skip_escape(bytes: &mut Peekable<impl Iterator<Item = u8>>) {
    match bytes.next() {
        Some(b'[') => {
            while bytes.next_if(|byte| (0x20..=0x3F).contains(byte)).is_some() {}
            bytes.next_if(|byte| (0x40..=0x7E).contains(byte));
        }
        Some(b'O') => {
            bytes.next();
        }
        _ => {}
    }
}

/// What is done to what arrives, which is for the thread that reads the port.
#[derive(Clone, Debug, Default)]
pub enum Output {
    /// Nothing: the terminal is fed what arrives.
    #[default]
    Plain,
    /// The bytes are shown as a hexadecimal dump, a line for each sixteen of
    /// them (see [`hex_dump`]).
    Hex,
    /// The new lines are converted, however what arrives is cut into reads.
    Lines(NewlineConverter),
}

impl Output {
    /// What the profile `run` does to what arrives at its pane.
    pub fn of(run: &Run) -> Output {
        match run {
            Run::Serial(serial) => Output::serial(serial),
            _ => Output::Plain,
        }
    }

    /// What `serial` does to what arrives: the dump of the bytes, if it asks
    /// for that, which leaves nothing to convert; otherwise the conversion of
    /// the new lines, if it asks for one.
    pub fn serial(serial: &Serial) -> Output {
        match (serial.hex_output, serial.output_newline) {
            (true, _) => Output::Hex,
            (false, ReceivedNewline::Keep) => Output::Plain,
            (false, converting) => Output::Lines(converting.converter()),
        }
    }

    /// Whether it leaves what arrives as it is.
    pub fn is_plain(&self) -> bool {
        matches!(self, Output::Plain)
    }

    /// Adds to `out` what the terminal is to be fed for `received`.
    pub fn shape(&mut self, received: &[u8], out: &mut Vec<u8>) {
        match self {
            Output::Plain => out.extend_from_slice(received),
            Output::Hex => out.extend_from_slice(hex_dump(received).as_bytes()),
            Output::Lines(converter) => converter.convert(received, out),
        }
    }
}

/// A reader of what arrives with [`Output`] applied to it: reads what
/// `reader` gives, and gives what comes of that.
///
/// What comes of a read can be longer than the read, as the dump of bytes is,
/// and can be empty, so that a read here is as many reads of `reader` as it
/// takes to have something to give. The end of `reader` is the end here.
pub struct Shaped<R> {
    reader: R,
    output: Output,
    /// What the last read of `reader` was, before it was shaped.
    raw: Box<[u8]>,
    /// What came of it, of which `taken` bytes have been given out.
    shaped: Vec<u8>,
    taken: usize,
}

/// The most that is taken from the reader at once.
const READ_BYTES: usize = 4096;

impl<R> Shaped<R> {
    pub fn new(reader: R, output: Output) -> Shaped<R> {
        Shaped {
            reader,
            output,
            raw: vec![0; READ_BYTES].into_boxed_slice(),
            shaped: Vec::new(),
            taken: 0,
        }
    }
}

impl<R: Read> Read for Shaped<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }
        while self.taken == self.shaped.len() {
            self.shaped.clear();
            self.taken = 0;
            match self.reader.read(&mut self.raw)? {
                0 => return Ok(0),
                read => self.output.shape(&self.raw[..read], &mut self.shaped),
            }
        }
        let len = buf.len().min(self.shaped.len() - self.taken);
        buf[..len].copy_from_slice(&self.shaped[self.taken..self.taken + len]);
        self.taken += len;
        Ok(len)
    }
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use super::*;
    use crate::profiles::{Run, Serial, Telnet};

    fn serial(setup: impl FnOnce(&mut Serial)) -> Serial {
        let mut serial = Serial::on("COM3");
        setup(&mut serial);
        serial
    }

    // What is typed.

    #[test]
    fn what_is_typed_is_sent_as_it_was_where_the_profile_says_nothing_of_new_lines() {
        let typing = Typing::of(&Run::Serial(Serial::on("COM3")));
        assert_eq!(typing, Typing::default());
        let typed = b"AT\r\nOK\n\r\x1b[A\xe4\xb8\x96";
        assert_eq!(&*typing.sent(typed), typed);
        assert!(matches!(typing.sent(typed), Cow::Borrowed(_)));
    }

    #[test]
    fn every_new_line_that_is_typed_is_sent_as_the_profile_says() {
        let typed = b"a\rb\nc\r\nd";
        for (newline, sent) in [
            (TypedNewline::Cr, &b"a\rb\rc\rd"[..]),
            (TypedNewline::Lf, b"a\nb\nc\nd"),
            (TypedNewline::CrLf, b"a\r\nb\r\nc\r\nd"),
        ] {
            let serial = serial(|serial| serial.input_newline = Some(newline));
            let typing = Typing::serial(&serial);
            assert_eq!(&*typing.sent(typed), sent, "{newline}");
        }
    }

    #[test]
    fn only_a_serial_port_has_something_done_to_what_is_typed() {
        let telnet = Run::Telnet(Telnet::to("host"));
        assert_eq!(Typing::of(&telnet), Typing::default());
        let program = Run::Program {
            program: "cmd.exe".into(),
            args: Vec::new(),
        };
        assert_eq!(Typing::of(&program), Typing::default());
        let echoing = Run::Serial(serial(|serial| serial.local_echo = true));
        assert_ne!(Typing::of(&echoing), Typing::default());
    }

    #[test]
    fn what_is_typed_is_shown_only_where_the_profile_has_a_local_echo() {
        let quiet = Typing::serial(&Serial::on("COM3"));
        assert_eq!(quiet.shown(b"abc"), None);
        let echoing = Typing::serial(&serial(|serial| serial.local_echo = true));
        assert_eq!(echoing.shown(b"abc"), Some(b"abc".to_vec()));
        assert_eq!(echoing.shown(b""), Some(Vec::new()));
    }

    #[test]
    fn text_is_echoed_as_it_is_and_in_any_language() {
        assert_eq!(echo(b"AT+CSQ"), b"AT+CSQ");
        assert_eq!(
            echo("na\u{ef}ve \u{4e16}".as_bytes()),
            "na\u{ef}ve \u{4e16}".as_bytes()
        );
        assert_eq!(echo(b"a\tb"), b"a\tb");
        assert_eq!(echo(b""), b"");
    }

    #[test]
    fn a_new_line_of_any_kind_is_echoed_as_one_that_starts_the_next_line() {
        assert_eq!(echo(b"a\rb"), b"a\r\nb");
        assert_eq!(echo(b"a\nb"), b"a\r\nb");
        assert_eq!(echo(b"a\r\nb"), b"a\r\nb");
        // Two typed one after the other are two.
        assert_eq!(echo(b"\r\n\r\n"), b"\r\n\r\n");
        assert_eq!(echo(b"\n\r"), b"\r\n\r\n");
    }

    #[test]
    fn backspace_takes_back_what_was_shown() {
        assert_eq!(echo(b"ab\x7f"), b"ab\x08 \x08");
        assert_eq!(echo(b"ab\x08c"), b"ab\x08 \x08c");
    }

    #[test]
    fn what_is_no_text_is_not_echoed() {
        // The arrow keys and the like, with and without parameters.
        assert_eq!(echo(b"a\x1b[Ab"), b"ab");
        assert_eq!(echo(b"\x1b[1;5C"), b"");
        assert_eq!(echo(b"\x1b[3~x"), b"x");
        assert_eq!(echo(b"\x1bOPx"), b"x");
        // Alt and a character, the marks of a bracketed paste, a lone escape.
        assert_eq!(echo(b"\x1bbx"), b"x");
        assert_eq!(echo(b"\x1b[200~paste\x1b[201~"), b"paste");
        assert_eq!(echo(b"x\x1b"), b"x");
        assert_eq!(echo(b"\x1b["), b"");
        // The other controls, the bell and Ctrl+C among them.
        assert_eq!(echo(b"a\x07b\x03c\x00d"), b"abcd");
    }

    // What arrives.

    fn shaped(output: Output, received: &[&[u8]]) -> Vec<u8> {
        let mut output = output;
        let mut out = Vec::new();
        for piece in received {
            output.shape(piece, &mut out);
        }
        out
    }

    #[test]
    fn what_arrives_is_left_alone_where_the_profile_says_nothing_of_it() {
        let output = Output::serial(&Serial::on("COM3"));
        assert!(output.is_plain());
        assert_eq!(shaped(output, &[b"a\nb\rc\x00"]), b"a\nb\rc\x00");
        assert!(Output::of(&Run::Telnet(Telnet::to("host"))).is_plain());
    }

    #[test]
    fn a_device_that_ends_its_lines_with_lf_has_them_ended_with_cr_lf() {
        let serial = serial(|serial| serial.output_newline = ReceivedNewline::LfToCrLf);
        let output = Output::serial(&serial);
        assert!(!output.is_plain());
        assert_eq!(shaped(output, &[b"a\nb\r\nc"]), b"a\r\nb\r\nc");
    }

    #[test]
    fn a_device_that_ends_its_lines_with_cr_has_them_ended_with_cr_lf() {
        let serial = serial(|serial| serial.output_newline = ReceivedNewline::CrToCrLf);
        assert_eq!(
            shaped(Output::serial(&serial), &[b"a\rb\r\nc"]),
            b"a\r\nb\r\nc"
        );
    }

    #[test]
    fn a_new_line_is_converted_the_same_wherever_the_reads_were_cut() {
        let serial = serial(|serial| serial.output_newline = ReceivedNewline::CrToCrLf);
        let output = Output::serial(&serial);
        // A `CR LF` that is cut between the two is still one new line.
        assert_eq!(
            shaped(output.clone(), &[b"a\r", b"\nb\r", b"c"]),
            b"a\r\nb\r\nc"
        );
        assert_eq!(shaped(output, &[b"a\r\nb\rc"]), b"a\r\nb\r\nc");
    }

    #[test]
    fn a_hex_dump_is_each_read_as_lines_of_hex_and_text() {
        let serial = serial(|serial| serial.hex_output = true);
        let dump = shaped(Output::serial(&serial), &[b"Hi\r\n", b"\x00\xff"]);
        assert_eq!(dump, b"48 69 0D 0A  Hi..\r\n00 FF  ..\r\n");
    }

    #[test]
    fn a_hex_dump_leaves_no_new_lines_to_convert() {
        let serial = serial(|serial| {
            serial.hex_output = true;
            serial.output_newline = ReceivedNewline::LfToCrLf;
        });
        let dump = shaped(Output::serial(&serial), &[b"a\n"]);
        assert_eq!(dump, b"61 0A  a.\r\n");
    }

    // The reader.

    /// What is read from `reader` through `buf_len` bytes at a time.
    fn read_all(mut reader: impl Read, buf_len: usize) -> Vec<u8> {
        let mut got = Vec::new();
        let mut buf = vec![0; buf_len];
        while let Ok(read @ 1..) = reader.read(&mut buf) {
            assert!(read <= buf_len);
            got.extend_from_slice(&buf[..read]);
        }
        got
    }

    #[test]
    fn a_shaped_reader_gives_what_comes_of_what_its_reader_gives_in_pieces_of_any_size() {
        let serial = serial(|serial| serial.output_newline = ReceivedNewline::LfToCrLf);
        let text = b"one\ntwo\nthree\n";
        for buf_len in [1, 2, 5, 100] {
            let reader = Shaped::new(Cursor::new(text.to_vec()), Output::serial(&serial));
            assert_eq!(
                read_all(reader, buf_len),
                b"one\r\ntwo\r\nthree\r\n",
                "{buf_len}"
            );
        }
    }

    #[test]
    fn a_shaped_reader_that_has_nothing_to_give_for_a_read_reads_again() {
        // What only makes the newline before it a no-op gives nothing
        // itself; the reader has to ask on until there is something.
        struct Pieces(Vec<Vec<u8>>);
        impl Read for Pieces {
            fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
                if self.0.is_empty() {
                    return Ok(0);
                }
                let piece = self.0.remove(0);
                buf[..piece.len()].copy_from_slice(&piece);
                Ok(piece.len())
            }
        }
        let serial = serial(|serial| serial.output_newline = ReceivedNewline::CrToCrLf);
        // The `LF` after a `CR` is swallowed, and is a read of its own.
        let reader = Shaped::new(
            Pieces(vec![b"a\r".to_vec(), b"\n".to_vec(), b"b".to_vec()]),
            Output::serial(&serial),
        );
        assert_eq!(read_all(reader, 16), b"a\r\nb");
    }

    #[test]
    fn a_shaped_reader_ends_where_its_reader_does_and_passes_an_error_on() {
        let mut ended = Shaped::new(Cursor::new(Vec::new()), Output::Hex);
        assert_eq!(ended.read(&mut [0; 8]).unwrap(), 0);
        assert_eq!(ended.read(&mut []).unwrap(), 0);

        struct Gone;
        impl Read for Gone {
            fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
                Err(io::Error::new(io::ErrorKind::BrokenPipe, "unplugged"))
            }
        }
        let error = Shaped::new(Gone, Output::Hex)
            .read(&mut [0; 8])
            .unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::BrokenPipe);
    }
}
