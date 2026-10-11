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

impl Cell {
    /// True when the cell itself keeps its character from showing: it is
    /// `HIDDEN`, or it asks for one colour both for the character and for
    /// what lies behind it, the same entry of the palette or the same red,
    /// green and blue. `INVERSE` exchanges the two and leaves them one.
    /// `Color::Default` in both fields is not one colour: it is the theme's
    /// foreground in the one and its background in the other.
    ///
    /// False does not mean that the character can be seen. Two colours that
    /// differ here may come out alike, as an entry of the palette and the
    /// default behind it do in a theme that has them the same, and that is
    /// for whoever knows the theme to say.
    pub fn conceals(&self) -> bool {
        let on_itself = self.fg == self.bg && self.fg != Color::Default;
        self.attrs.contains(Attrs::HIDDEN) || on_itself
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cell_conceals_a_character_that_is_hidden_or_in_one_colour_on_itself() {
        let cell = |fg, bg, attrs| Cell {
            ch: 'x',
            fg,
            bg,
            attrs,
        };
        let plain = Attrs::empty();
        let (red, direct) = (Color::Indexed(1), Color::Rgb(1, 2, 3));
        assert!(cell(Color::Default, Color::Default, Attrs::HIDDEN).conceals());
        assert!(cell(red, Color::Indexed(9), Attrs::HIDDEN).conceals());
        assert!(cell(red, red, plain).conceals());
        assert!(cell(direct, direct, plain).conceals());
        assert!(cell(red, red, Attrs::INVERSE | Attrs::BOLD).conceals());

        // The defaults are two colours, also when they are exchanged, and
        // so are any two that differ here, whatever a theme makes of them.
        assert!(!Cell::default().conceals());
        assert!(!cell(Color::Default, Color::Default, Attrs::INVERSE).conceals());
        assert!(!cell(red, Color::Default, plain).conceals());
        assert!(!cell(Color::Default, red, plain).conceals());
        assert!(!cell(red, Color::Indexed(9), Attrs::DIM).conceals());
        assert!(!cell(Color::Indexed(196), Color::Rgb(255, 0, 0), plain).conceals());
        assert!(!cell(direct, Color::Rgb(1, 2, 4), plain).conceals());
    }
}
