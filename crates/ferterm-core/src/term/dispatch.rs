//! Which bytes ask for which control function.
//!
//! The `vte` crate recognises the syntax of escape sequences. This module
//! gives each recognised sequence its meaning by calling the matching function
//! of the emulator. Nothing else in the crate knows about `vte`, final bytes
//! or parameter numbering. Sequences that are not listed here do nothing.

use vte::{Params, Parser, Perform};

use super::charset::Charset;
use super::emulator::{Emulator, Extent};

/// Turns the child's output into calls on an emulator, remembering the
/// unfinished sequence, if any, between one piece of output and the next.
pub(super) struct Interpreter {
    parser: Parser,
}

impl Interpreter {
    pub fn new() -> Self {
        Self {
            parser: Parser::new(),
        }
    }

    pub fn advance(&mut self, emulator: &mut Emulator, bytes: &[u8]) {
        self.parser.advance(&mut Performer(emulator), bytes);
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
            ([], 'd') => emulator.set_row(args.count(0) - 1),
            ([], 'g') => match args.number(0) {
                0 => emulator.clear_tab_stop(),
                3 => emulator.clear_all_tab_stops(),
                _ => {}
            },
            ([], 'm') => emulator.select_graphic_rendition(params.iter()),
            ([], 'r') => {
                let bottom = args.number(1).checked_sub(1).map(usize::from);
                emulator.set_scroll_region(args.count(0) - 1, bottom);
            }
            _ => {}
        }
    }

    fn esc_dispatch(&mut self, intermediates: &[u8], ignore: bool, byte: u8) {
        if ignore {
            return;
        }
        let emulator = &mut *self.0;
        match (intermediates, byte) {
            ([], b'D') => emulator.index(),
            ([], b'E') => emulator.next_line(),
            ([], b'H') => emulator.set_tab_stop(),
            ([], b'M') => emulator.reverse_index(),
            ([b'('], set) => emulator.designate_charset(0, charset(set)),
            ([b')'], set) => emulator.designate_charset(1, charset(set)),
            _ => {}
        }
    }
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

/// The character set named by the final byte of a designation.
fn charset(name: u8) -> Charset {
    match name {
        b'0' => Charset::DecGraphics,
        _ => Charset::Ascii,
    }
}
