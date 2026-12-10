//! Which bytes ask for which control function.
//!
//! The `vte` crate recognises the syntax of escape sequences. This module
//! gives each recognised sequence its meaning by calling the matching function
//! of the emulator. Nothing else in the crate knows about `vte`, final bytes
//! or parameter numbering. Sequences that are not listed here do nothing.

use vte::{Params, Parser, Perform};

use super::CursorShape;
use super::charset::Charset;
use super::emulator::{AlternateScreen, Emulator, Extent, Mode};
use super::mouse::MouseMode;
use super::osc;

/// How many bytes of an operating system command the parser keeps. It is
/// built without `std`, so that the text of a command that never ends cannot
/// make a buffer grow without end: it keeps this much and drops the rest.
const OSC_BUFFER: usize = 1024;

/// How many parts the parser keeps of an operating system command, which it
/// splits wherever the text has a `;`. This number is fixed in `vte`, and a
/// test fails if it ever gets smaller.
const OSC_PARTS: usize = 16;

/// Turns the child's output into calls on an emulator, remembering the
/// unfinished sequence, if any, between one piece of output and the next.
pub(super) struct Interpreter {
    parser: Parser<OSC_BUFFER>,
    /// How many more bytes the character at the end of the output so far
    /// needs before it is complete, going by its first byte.
    unfinished: u8,
}

impl Interpreter {
    pub fn new() -> Self {
        Self {
            parser: Parser::new_with_size(),
            unfinished: 0,
        }
    }

    pub fn advance(&mut self, emulator: &mut Emulator, bytes: &[u8]) {
        let mut performer = Performer(emulator);
        let mut rest = bytes;

        // When a piece of output ends inside a UTF-8 character, vte 0.15.0
        // completes the character from the next piece but can then skip the
        // character after it: `é è` cut inside the `é` loses its space. It
        // gets this right when the missing bytes arrive one at a time, so
        // that is how they are handed over.
        while self.unfinished > 0 {
            let Some((first, tail)) = rest.split_first() else {
                return;
            };
            self.parser.advance(&mut performer, &[*first]);
            self.unfinished = bytes_missing_after(self.unfinished, *first);
            rest = tail;
        }

        self.parser.advance(&mut performer, rest);
        // No character is longer than four bytes, so the last three decide
        // whether this piece ends inside one.
        let end = &rest[rest.len().saturating_sub(3)..];
        self.unfinished = end.iter().copied().fold(0, bytes_missing_after);
    }
}

/// How many bytes the last character of a stream still needs once `byte`
/// has been added to it, given how many it needed before. Looks only at what
/// first bytes promise, so it may say that bytes are missing from a sequence
/// that is not valid UTF-8, but never the reverse.
fn bytes_missing_after(missing: u8, byte: u8) -> u8 {
    match byte {
        0x80..=0xBF => missing.saturating_sub(1),
        0xC0..=0xDF => 1,
        0xE0..=0xEF => 2,
        0xF0..=0xFF => 3,
        _ => 0,
    }
}

struct Performer<'a>(&'a mut Emulator);

impl Perform for Performer<'_> {
    fn print(&mut self, c: char) {
        self.0.print(c);
    }

    fn execute(&mut self, byte: u8) {
        let emulator = &mut *self.0;
        match byte {
            0x07 => emulator.ring_bell(),
            0x08 => emulator.backspace(),
            0x09 => emulator.tab(1),
            // Line feed, vertical tab and form feed all move down a line.
            0x0A..=0x0C => emulator.index(),
            0x0D => emulator.carriage_return(),
            0x0E => emulator.shift_out(),
            0x0F => emulator.shift_in(),
            _ => {}
        }
    }

    fn csi_dispatch(&mut self, params: &Params, intermediates: &[u8], ignore: bool, action: char) {
        if ignore {
            return;
        }
        let emulator = &mut *self.0;
        let args = Args(params);
        match (intermediates, action) {
            ([], '@') => emulator.insert_chars(args.count(0)),
            ([], 'A') => emulator.cursor_up(args.count(0)),
            ([], 'B' | 'e') => emulator.cursor_down(args.count(0)),
            ([], 'C' | 'a') => emulator.cursor_forward(args.count(0)),
            ([], 'D') => emulator.cursor_back(args.count(0)),
            ([], 'E') => {
                emulator.cursor_down(args.count(0));
                emulator.carriage_return();
            }
            ([], 'F') => {
                emulator.cursor_up(args.count(0));
                emulator.carriage_return();
            }
            ([], 'G' | '`') => emulator.set_column(args.count(0) - 1),
            ([], 'H' | 'f') => emulator.goto(args.count(0) - 1, args.count(1) - 1),
            ([], 'I') => emulator.tab(args.count(0)),
            ([], 'J') => match args.number(0) {
                3 => emulator.clear_scrollback(),
                number => {
                    if let Some(extent) = extent(number) {
                        emulator.erase_display(extent);
                    }
                }
            },
            ([], 'K') => {
                if let Some(extent) = extent(args.number(0)) {
                    emulator.erase_line(extent);
                }
            }
            ([], 'L') => emulator.insert_lines(args.count(0)),
            ([], 'M') => emulator.delete_lines(args.count(0)),
            ([], 'P') => emulator.delete_chars(args.count(0)),
            ([], 'S') => emulator.scroll_up(args.count(0)),
            // With more parameters this is a mouse-tracking request, not a scroll.
            ([], 'T') if params.len() == 1 => emulator.scroll_down(args.count(0)),
            ([], 'X') => emulator.erase_chars(args.count(0)),
            ([], 'Z') => emulator.back_tab(args.count(0)),
            ([], 'b') => emulator.repeat(args.count(0)),
            ([], 'c') if args.number(0) == 0 => emulator.report_device_attributes(),
            ([], 'd') => emulator.set_row(args.count(0) - 1),
            ([], 'g') => match args.number(0) {
                0 => emulator.clear_tab_stop(),
                3 => emulator.clear_all_tab_stops(),
                _ => {}
            },
            ([], 'h') => args.set_modes(emulator, ansi_mode, true),
            ([], 'l') => args.set_modes(emulator, ansi_mode, false),
            ([b'?'], 'h') => args.set_modes(emulator, private_mode, true),
            ([b'?'], 'l') => args.set_modes(emulator, private_mode, false),
            ([], 'm') => emulator.select_graphic_rendition(params.iter()),
            ([], 'n') => match args.number(0) {
                5 => emulator.report_status(),
                6 => emulator.report_cursor_position(),
                _ => {}
            },
            ([b' '], 'q') => {
                if let Some((shape, blinking)) = cursor_style(args.number(0)) {
                    emulator.set_cursor_style(shape, blinking);
                }
            }
            ([], 'r') => {
                let bottom = args.number(1).checked_sub(1).map(usize::from);
                emulator.set_scroll_region(args.count(0) - 1, bottom);
            }
            ([], 's') => emulator.save_cursor(),
            ([], 'u') => emulator.restore_cursor(),
            _ => {}
        }
    }

    fn esc_dispatch(&mut self, intermediates: &[u8], ignore: bool, byte: u8) {
        if ignore {
            return;
        }
        let emulator = &mut *self.0;
        match (intermediates, byte) {
            ([], b'7') => emulator.save_cursor(),
            ([], b'8') => emulator.restore_cursor(),
            ([], b'D') => emulator.index(),
            ([], b'E') => emulator.next_line(),
            ([], b'H') => emulator.set_tab_stop(),
            ([], b'M') => emulator.reverse_index(),
            ([], b'c') => emulator.reset(),
            ([b'('], set) => emulator.designate_charset(0, charset(set)),
            ([b')'], set) => emulator.designate_charset(1, charset(set)),
            _ => {}
        }
    }

    fn osc_dispatch(&mut self, params: &[&[u8]], _bell_terminated: bool) {
        // No command is ever answered, since an answer would carry text of
        // the child's choosing back to it.
        let emulator = &mut *self.0;
        match params {
            // Commands 0 and 2 set the title.
            [b"0" | b"2", text @ ..] if !text.is_empty() => {
                // The text was split wherever it contains the parameter separator.
                let text = text.join(&b';');
                emulator.set_title(&String::from_utf8_lossy(&text));
            }
            // Command 7 says where the shell is, as a URL.
            [b"7", url @ ..] if arrived_whole(params) => {
                if let Some(directory) = osc::file_url_path(url) {
                    emulator.set_working_directory(directory);
                }
            }
            // Command 9 is the one that ConEmu made a family of. Sub-command
            // 9 says where the shell is, as a path, and 4 how far its work is.
            [b"9", b"9", path @ ..] if arrived_whole(params) => {
                if let Some(directory) = osc::quoted_path(path) {
                    emulator.set_working_directory(directory);
                }
            }
            [b"9", b"4", report @ ..] => {
                if let Some((state, percent)) = osc::progress(report) {
                    emulator.set_progress(state, percent);
                }
            }
            _ => {}
        }
    }
}

/// Whether the text of an operating system command was kept whole, as far as
/// can be told. The parser drops what does not fit in its buffer, and what
/// follows the last part it keeps, without saying so, and a path with its end
/// cut off is another path. A command that fills the buffer, or that has as
/// many parts as can be kept, may have lost its end, so it is not believed.
fn arrived_whole(params: &[&[u8]]) -> bool {
    params.len() < OSC_PARTS && params.iter().map(|part| part.len()).sum::<usize>() < OSC_BUFFER
}

/// The parameters of a control sequence.
struct Args<'a>(&'a Params);

impl Args<'_> {
    /// Parameter `index` as written; zero when it was left out.
    fn number(&self, index: usize) -> u16 {
        self.0
            .iter()
            .nth(index)
            .and_then(|param| param.first().copied())
            .unwrap_or(0)
    }

    /// Parameter `index` as a count or a position counted from one, where
    /// leaving it out or writing zero both mean one. Never zero.
    fn count(&self, index: usize) -> usize {
        usize::from(self.number(index).max(1))
    }

    /// Turns on or off every mode that the parameters name, `mode` being
    /// what tells which mode a number stands for.
    fn set_modes(&self, emulator: &mut Emulator, mode: fn(u16) -> Option<Mode>, on: bool) {
        for param in self.0 {
            if let Some(mode) = param.first().copied().and_then(mode) {
                emulator.set_mode(mode, on);
            }
        }
    }
}

/// The mode a number names when there is no marker before it.
fn ansi_mode(number: u16) -> Option<Mode> {
    match number {
        4 => Some(Mode::Insert),
        _ => None,
    }
}

/// The mode a number names after the `?` marker.
fn private_mode(number: u16) -> Option<Mode> {
    Some(match number {
        1 => Mode::ApplicationCursorKeys,
        6 => Mode::Origin,
        7 => Mode::AutoWrap,
        25 => Mode::CursorVisible,
        47 => Mode::AlternateScreen(AlternateScreen::Plain),
        1047 => Mode::AlternateScreen(AlternateScreen::ErasedOnExit),
        1049 => Mode::AlternateScreen(AlternateScreen::WithSavedCursor),
        9 => Mode::Mouse(MouseMode::Presses),
        1000 => Mode::Mouse(MouseMode::Clicks),
        1002 => Mode::Mouse(MouseMode::Drags),
        1003 => Mode::Mouse(MouseMode::Motion),
        1004 => Mode::FocusReporting,
        1006 => Mode::Mouse(MouseMode::Sgr),
        1007 => Mode::AlternateScroll,
        1015 => Mode::Mouse(MouseMode::Urxvt),
        2004 => Mode::BracketedPaste,
        _ => return None,
    })
}

/// What the parameter of an erase function asks to be erased.
fn extent(number: u16) -> Option<Extent> {
    match number {
        0 => Some(Extent::ToEnd),
        1 => Some(Extent::ToStart),
        2 => Some(Extent::Whole),
        _ => None,
    }
}

/// The cursor shape a number asks for, and whether the cursor is to blink.
/// A blinking and a steady cursor are the same shape. Zero asks for the
/// default, which is a blinking block.
fn cursor_style(number: u16) -> Option<(CursorShape, bool)> {
    match number {
        0 | 1 => Some((CursorShape::Block, true)),
        2 => Some((CursorShape::Block, false)),
        3 => Some((CursorShape::Underline, true)),
        4 => Some((CursorShape::Underline, false)),
        5 => Some((CursorShape::Bar, true)),
        6 => Some((CursorShape::Bar, false)),
        _ => None,
    }
}

/// The character set named by the final byte of a designation.
fn charset(name: u8) -> Charset {
    match name {
        b'0' => Charset::DecGraphics,
        _ => Charset::Ascii,
    }
}
