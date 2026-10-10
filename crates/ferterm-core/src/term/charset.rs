//! Character sets: how the bytes a program prints map to characters.
//!
//! Programs draw boxes by switching to the DEC special graphics set, in which
//! lowercase letters stand for line-drawing characters, and switching back.

/// A character set that can be designated into a slot.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Charset {
    #[default]
    Ascii,
    /// DEC special graphics: line-drawing characters in place of `_` to `~`.
    DecGraphics,
}

/// The two designated sets, G0 and G1, and which of them is in use.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Charsets {
    slots: [Charset; 2],
    /// Index of the slot in use: 0 after shift in, 1 after shift out.
    active: usize,
}

impl Charsets {
    /// Puts `charset` in slot G0 (`slot` 0) or G1 (any other `slot`).
    pub fn designate(&mut self, slot: usize, charset: Charset) {
        self.slots[slot.min(1)] = charset;
    }

    /// Brings G1 into use.
    pub fn shift_out(&mut self) {
        self.active = 1;
    }

    /// Brings G0 back into use.
    pub fn shift_in(&mut self) {
        self.active = 0;
    }

    /// The character to show for `c` under the set in use.
    #[inline]
    pub fn map(&self, c: char) -> char {
        match self.slots[self.active] {
            Charset::Ascii => c,
            Charset::DecGraphics => dec_graphics(c),
        }
    }
}

fn dec_graphics(c: char) -> char {
    match c {
        '_' => ' ',
        '`' => '◆',
        'a' => '▒',
        'b' => '␉',
        'c' => '␌',
        'd' => '␍',
        'e' => '␊',
        'f' => '°',
        'g' => '±',
        'h' => '␤',
        'i' => '␋',
        'j' => '┘',
        'k' => '┐',
        'l' => '┌',
        'm' => '└',
        'n' => '┼',
        'o' => '⎺',
        'p' => '⎻',
        'q' => '─',
        'r' => '⎼',
        's' => '⎽',
        't' => '├',
        'u' => '┤',
        'v' => '┴',
        'w' => '┬',
        'x' => '│',
        'y' => '≤',
        'z' => '≥',
        '{' => 'π',
        '|' => '≠',
        '}' => '£',
        '~' => '·',
        _ => c,
    }
}
