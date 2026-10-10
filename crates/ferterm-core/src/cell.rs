//! The contents of one grid cell.

use bitflags::bitflags;

/// A colour as the shell asked for it. Resolving it to RGB is the renderer's
/// job, because only the renderer knows the theme.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Color {
    /// The theme's default foreground or background, depending on which field
    /// of the cell holds it.
    #[default]
    Default,
    /// An entry in the 256-colour palette: 0..=7 normal, 8..=15 bright,
    /// 16..=231 the 6x6x6 colour cube, 232..=255 the grey ramp.
    Indexed(u8),
    /// A direct 24-bit colour: red, green, blue.
    Rgb(u8, u8, u8),
}

bitflags! {
    /// Per-cell drawing attributes and layout markers.
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
    pub struct Attrs: u16 {
        const BOLD = 1 << 0;
        const DIM = 1 << 1;
        const ITALIC = 1 << 2;
        const UNDERLINE = 1 << 3;
        /// Foreground and background are swapped when drawn.
        const INVERSE = 1 << 4;
        /// The character is not drawn; the background still is.
        const HIDDEN = 1 << 5;
        const STRIKETHROUGH = 1 << 6;
        /// First half of a double-width character. `ch` holds the character
        /// and its glyph spans this cell and the next.
        const WIDE = 1 << 7;
        /// Second half of a double-width character. Always directly right of a
        /// `WIDE` cell, and draws no glyph of its own.
        const WIDE_SPACER = 1 << 8;
    }
}

/// One cell of the grid.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cell {
    /// The character shown; a space when the cell is empty.
    pub ch: char,
    pub fg: Color,
    pub bg: Color,
    pub attrs: Attrs,
}

impl Default for Cell {
    fn default() -> Self {
        Self {
            ch: ' ',
            fg: Color::Default,
            bg: Color::Default,
            attrs: Attrs::empty(),
        }
    }
}
