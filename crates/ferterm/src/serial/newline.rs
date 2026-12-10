//! What a serial device takes a new line to be, and the conversions between
//! that and what the terminal does.
//!
//! The terminal's Enter key sends `CR`, and the terminal moves to the next
//! line on `LF` and to the start of the line on `CR`. A device may want
//! another key from Enter, and may end its own lines with a lone `LF` or a
//! lone `CR`, which a terminal then draws as a staircase or as a line written
//! over itself. Each direction has a setting for it, which the app applies with
//! what is here: [`TypedNewline`] for what is sent and [`ReceivedNewline`] for
//! what arrives.

use std::str::FromStr;
use std::{fmt, mem};

use super::settings::InvalidSetting;

const CR: u8 = b'\r';
const LF: u8 = b'\n';

/// What is sent when Enter is pressed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TypedNewline {
    /// `CR` only, which is what most devices expect, and what the terminal
    /// sends.
    #[default]
    Cr,
    /// `LF` only.
    Lf,
    /// `CR` and `LF`.
    CrLf,
}

impl TypedNewline {
    /// What is sent for `typed`: every new line in it, whether it is a `CR`, an
    /// `LF` or a `CR LF`, becomes the one this stands for. The rest is as it was.
    ///
    /// A pasted text may have its new lines of any of the three kinds, and each
    /// ends one line. A `CR LF` in a single piece of typed text is one new
    /// line; a `CR` and an `LF` typed apart are two, since this is not told of
    /// the one before.
    pub fn convert(self, typed: &[u8]) -> Vec<u8> {
        let mut out = Vec::with_capacity(typed.len());
        let mut bytes = typed.iter().copied().peekable();
        while let Some(byte) = bytes.next() {
            match byte {
                CR | LF => {
                    if byte == CR {
                        bytes.next_if_eq(&LF);
                    }
                    out.extend_from_slice(match self {
                        TypedNewline::Cr => &[CR][..],
                        TypedNewline::Lf => &[LF],
                        TypedNewline::CrLf => &[CR, LF],
                    });
                }
                _ => out.push(byte),
            }
        }
        out
    }
}

impl FromStr for TypedNewline {
    type Err = InvalidSetting;

    /// Reads `cr`, `lf` or `crlf`, in any case; `cr+lf` and `cr_lf` too.
    fn from_str(text: &str) -> Result<Self, InvalidSetting> {
        match squashed(text).as_str() {
            "cr" => Ok(TypedNewline::Cr),
            "lf" => Ok(TypedNewline::Lf),
            "crlf" => Ok(TypedNewline::CrLf),
            _ => Err(InvalidSetting(format!(
                "`{}` is not what Enter sends: use cr, lf or crlf",
                text.trim()
            ))),
        }
    }
}

impl fmt::Display for TypedNewline {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            TypedNewline::Cr => "cr",
            TypedNewline::Lf => "lf",
            TypedNewline::CrLf => "crlf",
        })
    }
}

/// What is done to the new lines of what the device sends.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ReceivedNewline {
    /// Nothing: the terminal gets what the device sent.
    #[default]
    Keep,
    /// Each `LF` that does not follow a `CR` becomes `CR LF`. For a device that
    /// ends its lines with `LF` alone.
    LfToCrLf,
    /// Each `CR` that is not followed by an `LF` becomes `CR LF`. For a device
    /// that ends its lines with `CR` alone.
    CrToCrLf,
}

impl ReceivedNewline {
    /// A converter that applies this to a stream of bytes, however it is cut
    /// into reads.
    pub fn converter(self) -> NewlineConverter {
        NewlineConverter {
            mode: self,
            after_cr: false,
        }
    }
}

impl FromStr for ReceivedNewline {
    type Err = InvalidSetting;

    /// Reads `keep`, `lf_to_crlf` or `cr_to_crlf`; also `none` and `as is` for
    /// the first, and `lf` and `cr` for the others.
    fn from_str(text: &str) -> Result<Self, InvalidSetting> {
        match squashed(text).as_str() {
            "keep" | "none" | "asis" => Ok(ReceivedNewline::Keep),
            "lftocrlf" | "lf" => Ok(ReceivedNewline::LfToCrLf),
            "crtocrlf" | "cr" => Ok(ReceivedNewline::CrToCrLf),
            _ => Err(InvalidSetting(format!(
                "`{}` is not a way to treat the new lines that arrive: use keep, lf_to_crlf or cr_to_crlf",
                text.trim()
            ))),
        }
    }
}

impl fmt::Display for ReceivedNewline {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            ReceivedNewline::Keep => "keep",
            ReceivedNewline::LfToCrLf => "lf_to_crlf",
            ReceivedNewline::CrToCrLf => "cr_to_crlf",
        })
    }
}

/// The text in lower case with the spaces and the signs that people put between
/// words taken out.
fn squashed(text: &str) -> String {
    text.chars()
        .filter(|c| !matches!(c, '+' | '-' | '_' | ' '))
        .collect::<String>()
        .to_ascii_lowercase()
}

/// Applies a [`ReceivedNewline`] to what arrives. It remembers whether the last
/// byte was a `CR`, so the result does not depend on where a read happened to
/// end: converting a stream in one piece or in many gives the same bytes.
#[derive(Clone, Debug)]
pub struct NewlineConverter {
    mode: ReceivedNewline,
    /// Whether the last byte seen was a `CR`.
    after_cr: bool,
}

impl NewlineConverter {
    /// Adds what `received` becomes to `out`.
    pub fn convert(&mut self, received: &[u8], out: &mut Vec<u8>) {
        if self.mode == ReceivedNewline::Keep {
            out.extend_from_slice(received);
            return;
        }
        for &byte in received {
            let after_cr = mem::replace(&mut self.after_cr, byte == CR);
            match (self.mode, byte) {
                (ReceivedNewline::LfToCrLf, LF) if !after_cr => out.extend([CR, LF]),
                // The `LF` of this pair was sent in place of the `CR`.
                (ReceivedNewline::CrToCrLf, LF) if after_cr => {}
                (ReceivedNewline::CrToCrLf, CR) => out.extend([CR, LF]),
                _ => out.push(byte),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL_TYPED: [TypedNewline; 3] = [TypedNewline::Cr, TypedNewline::Lf, TypedNewline::CrLf];
    const ALL_RECEIVED: [ReceivedNewline; 3] = [
        ReceivedNewline::Keep,
        ReceivedNewline::LfToCrLf,
        ReceivedNewline::CrToCrLf,
    ];

    fn received(mode: ReceivedNewline, bytes: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        mode.converter().convert(bytes, &mut out);
        out
    }

    #[test]
    fn enter_is_sent_as_the_chosen_new_line() {
        assert_eq!(TypedNewline::Cr.convert(b"\r"), b"\r");
        assert_eq!(TypedNewline::Lf.convert(b"\r"), b"\n");
        assert_eq!(TypedNewline::CrLf.convert(b"\r"), b"\r\n");
    }

    #[test]
    fn every_kind_of_new_line_in_typed_text_becomes_the_chosen_one() {
        for newline in ["\r", "\n", "\r\n"] {
            let typed = format!("a{newline}b{newline}{newline}c");
            assert_eq!(TypedNewline::Cr.convert(typed.as_bytes()), b"a\rb\r\rc");
            assert_eq!(TypedNewline::Lf.convert(typed.as_bytes()), b"a\nb\n\nc");
            assert_eq!(
                TypedNewline::CrLf.convert(typed.as_bytes()),
                b"a\r\nb\r\n\r\nc"
            );
        }
    }

    #[test]
    fn a_cr_followed_by_an_lf_is_one_new_line_but_an_lf_followed_by_a_cr_is_two() {
        assert_eq!(TypedNewline::Lf.convert(b"\r\n"), b"\n");
        assert_eq!(TypedNewline::Lf.convert(b"\n\r"), b"\n\n");
        assert_eq!(TypedNewline::Lf.convert(b"\r\r\n"), b"\n\n");
    }

    #[test]
    fn typed_text_without_a_new_line_is_unchanged() {
        for newline in ALL_TYPED {
            assert_eq!(newline.convert(b""), b"");
            assert_eq!(newline.convert(b"AT+CSQ"), b"AT+CSQ");
            let binary: Vec<u8> = (0..=255).filter(|&b| b != CR && b != LF).collect();
            assert_eq!(newline.convert(&binary), binary);
        }
    }

    #[test]
    fn what_arrives_is_kept_when_asked() {
        let bytes: Vec<u8> = (0..=255).collect();
        assert_eq!(received(ReceivedNewline::Keep, &bytes), bytes);
    }

    #[test]
    fn an_lf_that_arrives_alone_becomes_cr_lf() {
        let mode = ReceivedNewline::LfToCrLf;
        assert_eq!(received(mode, b"a\nb\n\nc"), b"a\r\nb\r\n\r\nc");
        assert_eq!(received(mode, b"a\r\nb"), b"a\r\nb");
        assert_eq!(received(mode, b"a\rb"), b"a\rb");
        assert_eq!(received(mode, b"\r\n\n\r\n"), b"\r\n\r\n\r\n");
    }

    #[test]
    fn a_cr_that_arrives_alone_becomes_cr_lf() {
        let mode = ReceivedNewline::CrToCrLf;
        assert_eq!(received(mode, b"a\rb\r\rc"), b"a\r\nb\r\n\r\nc");
        assert_eq!(received(mode, b"a\r\nb"), b"a\r\nb");
        assert_eq!(received(mode, b"a\nb"), b"a\nb");
        assert_eq!(received(mode, b"\r\r\n"), b"\r\n\r\n");
    }

    #[test]
    fn the_result_does_not_depend_on_where_the_reads_end() {
        let stream = b"one\r\ntwo\nthree\rfour\r\r\nfive\n\r\nsix\r";
        for mode in ALL_RECEIVED {
            let whole = received(mode, stream);
            for split in 0..=stream.len() {
                let mut converter = mode.converter();
                let mut out = Vec::new();
                converter.convert(&stream[..split], &mut out);
                converter.convert(&stream[split..], &mut out);
                assert_eq!(out, whole, "{mode} split at {split}");
            }
            let mut converter = mode.converter();
            let mut out = Vec::new();
            for byte in stream {
                converter.convert(&[*byte], &mut out);
            }
            assert_eq!(out, whole, "{mode} byte by byte");
        }
    }

    #[test]
    fn bytes_that_are_no_new_line_pass_through_when_received() {
        let others: Vec<u8> = (0..=255).filter(|&b| b != CR && b != LF).collect();
        for mode in ALL_RECEIVED {
            assert_eq!(received(mode, &others), others);
        }
    }

    #[test]
    fn what_is_typed_and_what_arrives_read_back_what_they_wrote() {
        for newline in ALL_TYPED {
            assert_eq!(newline.to_string().parse(), Ok(newline));
        }
        for newline in ALL_RECEIVED {
            assert_eq!(newline.to_string().parse(), Ok(newline));
        }
    }

    #[test]
    fn the_names_of_new_lines_are_read_in_other_spellings() {
        assert_eq!("CR".parse(), Ok(TypedNewline::Cr));
        assert_eq!(" LF ".parse(), Ok(TypedNewline::Lf));
        assert_eq!("cr+lf".parse(), Ok(TypedNewline::CrLf));
        assert_eq!("CR_LF".parse(), Ok(TypedNewline::CrLf));
        assert_eq!("as is".parse(), Ok(ReceivedNewline::Keep));
        assert_eq!("none".parse(), Ok(ReceivedNewline::Keep));
        assert_eq!("lf".parse(), Ok(ReceivedNewline::LfToCrLf));
        assert_eq!("LF to CRLF".parse(), Ok(ReceivedNewline::LfToCrLf));
        assert_eq!("cr".parse(), Ok(ReceivedNewline::CrToCrLf));
        for text in ["", "enter", "lfcr", "crlf2"] {
            assert!(text.parse::<TypedNewline>().is_err(), "{text:?}");
        }
        for text in ["", "crlf", "all"] {
            assert!(text.parse::<ReceivedNewline>().is_err(), "{text:?}");
        }
    }

    #[test]
    fn what_the_terminal_does_by_itself_is_the_default() {
        assert_eq!(TypedNewline::default(), TypedNewline::Cr);
        assert_eq!(ReceivedNewline::default(), ReceivedNewline::Keep);
    }
}
