//! Select Graphic Rendition: how the parameters of an SGR sequence change the
//! look of the text printed after it.

use crate::{Attrs, Cell, Color};

/// The colours and attributes given to newly printed cells.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Pen {
    fg: Color,
    bg: Color,
    attrs: Attrs,
}

impl Pen {
    /// A cell showing `ch` as this pen draws it.
    pub fn cell(&self, ch: char) -> Cell {
        Cell {
            ch,
            fg: self.fg,
            bg: self.bg,
            attrs: self.attrs,
        }
    }

    /// The cell that erased areas are filled with: empty, on this pen's
    /// background.
    pub fn blank(&self) -> Cell {
        Cell {
            bg: self.bg,
            ..Cell::default()
        }
    }

    /// Applies the parameters of one SGR sequence, in order. Each item is a
    /// parameter followed by its colon-separated sub-parameters, if it has
    /// any. Parameters that are not understood change nothing.
    pub fn apply<'a>(&mut self, params: impl IntoIterator<Item = &'a [u16]>) {
        let mut params = params.into_iter();
        while let Some(param) = params.next() {
            match *param {
                [0] => *self = Self::default(),
                [1] => self.attrs.insert(Attrs::BOLD),
                [2] => self.attrs.insert(Attrs::DIM),
                [3] => self.attrs.insert(Attrs::ITALIC),
                // 21 asks for a double underline; a single one is the nearest.
                [4] | [21] => self.attrs.insert(Attrs::UNDERLINE),
                // The sub-parameter picks an underline style, zero being none.
                [4, style] => self.attrs.set(Attrs::UNDERLINE, style != 0),
                [7] => self.attrs.insert(Attrs::INVERSE),
                [8] => self.attrs.insert(Attrs::HIDDEN),
                [9] => self.attrs.insert(Attrs::STRIKETHROUGH),
                [22] => self.attrs.remove(Attrs::BOLD | Attrs::DIM),
                [23] => self.attrs.remove(Attrs::ITALIC),
                [24] => self.attrs.remove(Attrs::UNDERLINE),
                [27] => self.attrs.remove(Attrs::INVERSE),
                [28] => self.attrs.remove(Attrs::HIDDEN),
                [29] => self.attrs.remove(Attrs::STRIKETHROUGH),
                [code @ 30..=37] => self.fg = Color::Indexed((code - 30) as u8),
                [38] => set(&mut self.fg, following_colour(&mut params)),
                [38, ref spec @ ..] => set(&mut self.fg, inline_colour(spec)),
                [39] => self.fg = Color::Default,
                [code @ 40..=47] => self.bg = Color::Indexed((code - 40) as u8),
                [48] => set(&mut self.bg, following_colour(&mut params)),
                [48, ref spec @ ..] => set(&mut self.bg, inline_colour(spec)),
                [49] => self.bg = Color::Default,
                // The underline colour is not kept, but the parameters that
                // spell it out must not be taken for attributes.
                [58] => drop(following_colour(&mut params)),
                [code @ 90..=97] => self.fg = Color::Indexed((code - 90 + 8) as u8),
                [code @ 100..=107] => self.bg = Color::Indexed((code - 100 + 8) as u8),
                _ => {}
            }
        }
    }
}

/// Changes `slot` if a colour was understood.
fn set(slot: &mut Color, colour: Option<Color>) {
    if let Some(colour) = colour {
        *slot = colour;
    }
}

/// Reads a colour spelled out in the parameters that follow: `5;index` or
/// `2;red;green;blue`.
fn following_colour<'a>(params: &mut impl Iterator<Item = &'a [u16]>) -> Option<Color> {
    let mut next = || params.next().and_then(|param| param.first().copied());
    match next()? {
        5 => indexed(next()?),
        2 => {
            let (red, green, blue) = (next()?, next()?, next()?);
            rgb(red, green, blue)
        }
        _ => None,
    }
}

/// Reads a colour spelled out in sub-parameters: `5:index`, `2:red:green:blue`
/// or, with a colour-space identifier that is ignored,
/// `2:space:red:green:blue`.
fn inline_colour(spec: &[u16]) -> Option<Color> {
    match *spec {
        [5, index] => indexed(index),
        [2, red, green, blue] | [2, _, red, green, blue, ..] => rgb(red, green, blue),
        _ => None,
    }
}

fn indexed(index: u16) -> Option<Color> {
    u8::try_from(index).ok().map(Color::Indexed)
}

fn rgb(red: u16, green: u16, blue: u16) -> Option<Color> {
    let channel = |value| u8::try_from(value).ok();
    Some(Color::Rgb(channel(red)?, channel(green)?, channel(blue)?))
}
