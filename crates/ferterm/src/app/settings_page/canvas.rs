//! A grid of styled characters that a page is painted on, and the escape
//! sequences that put a row of it into a terminal.
//!
//! The page is written into a terminal as a program would write it, with
//! colours and bold and dim, so that the renderer, the frame and the
//! selection treat it like any other output. A canvas is how a row is worked
//! out: where each character goes is a matter of columns here, and what
//! makes the escape sequences of it is done once, per row, at the end.

use std::fmt::Write;

/// A colour, as the terminal is asked for it. The colours of the window's
/// scheme are asked for by their number, so that a page follows the scheme
/// the window is in, previews of it included.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Shade {
    /// The scheme's text where it is a foreground and its background where
    /// it is not.
    #[default]
    Plain,
    /// One of the sixteen colours of the scheme.
    Ansi(u8),
    /// A colour of its own: a swatch of a scheme that is not the window's.
    Rgb(u8, u8, u8),
}

/// How a cell is drawn.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Style {
    pub fg: Shade,
    pub bg: Shade,
    pub bold: bool,
    pub dim: bool,
    pub inverse: bool,
}

impl Style {
    pub const PLAIN: Style = Style {
        fg: Shade::Plain,
        bg: Shade::Plain,
        bold: false,
        dim: false,
        inverse: false,
    };

    pub fn bold() -> Style {
        Style {
            bold: true,
            ..Style::PLAIN
        }
    }

    pub fn dim() -> Style {
        Style {
            dim: true,
            ..Style::PLAIN
        }
    }

    pub fn fg(shade: Shade) -> Style {
        Style {
            fg: shade,
            ..Style::PLAIN
        }
    }

    pub fn on(shade: Shade) -> Style {
        Style {
            bg: shade,
            ..Style::PLAIN
        }
    }

    pub fn inverse() -> Style {
        Style {
            inverse: true,
            ..Style::PLAIN
        }
    }

    /// The same, in bold.
    pub fn and_bold(self) -> Style {
        Style { bold: true, ..self }
    }

    /// The escape sequence that sets this style from none.
    fn sequence(self, into: &mut String) {
        into.push_str("\x1b[0");
        if self.bold {
            into.push_str(";1");
        }
        if self.dim {
            into.push_str(";2");
        }
        if self.inverse {
            into.push_str(";7");
        }
        for (shade, base) in [(self.fg, 38), (self.bg, 48)] {
            match shade {
                Shade::Plain => {}
                Shade::Ansi(number) => {
                    let _ = write!(into, ";{base};5;{number}");
                }
                Shade::Rgb(red, green, blue) => {
                    let _ = write!(into, ";{base};2;{red};{green};{blue}");
                }
            }
        }
        into.push('m');
    }
}

/// The rows and columns of a page, as characters with their styles.
pub(super) struct Canvas {
    cols: u16,
    rows: u16,
    cells: Vec<(char, Style)>,
}

impl Canvas {
    /// A canvas of blanks.
    pub fn new(cols: u16, rows: u16) -> Canvas {
        let cells = vec![(' ', Style::PLAIN); usize::from(cols) * usize::from(rows)];
        Canvas { cols, rows, cells }
    }

    /// Writes `text` from the cell (`col`, `row`), a character to a cell, and
    /// returns the column after it. What does not fit is left off, and so is
    /// anything below the last row. A control character is a blank.
    pub fn put(&mut self, row: u16, col: u16, text: &str, style: Style) -> u16 {
        let mut at = col;
        if row >= self.rows {
            return at;
        }
        for character in text.chars() {
            if at >= self.cols {
                break;
            }
            let shown = if character.is_control() {
                ' '
            } else {
                character
            };
            let place = usize::from(row) * usize::from(self.cols) + usize::from(at);
            self.cells[place] = (shown, style);
            at += 1;
        }
        at
    }

    /// Paints `count` blank cells from the cell (`col`, `row`).
    pub fn fill(&mut self, row: u16, col: u16, count: u16, style: Style) {
        let blanks = " ".repeat(usize::from(count));
        self.put(row, col, &blanks, style);
    }

    /// The character at a cell, for the tests.
    #[cfg(test)]
    pub fn char_at(&self, row: u16, col: u16) -> char {
        self.cells[usize::from(row) * usize::from(self.cols) + usize::from(col)].0
    }

    /// The escape sequences that write row `row` into a terminal that is as
    /// the end of a row leaves it: the characters, with the style of each,
    /// and nothing for the blanks at the end of the row, which the terminal
    /// has already when the row has been cleared. Ends with the style reset.
    pub fn sequences_of(&self, row: u16) -> String {
        let start = usize::from(row) * usize::from(self.cols);
        let cells = &self.cells[start..start + usize::from(self.cols)];
        let used = cells
            .iter()
            .rposition(|&(character, style)| {
                character != ' ' || style.bg != Shade::Plain || style.inverse
            })
            .map_or(0, |last| last + 1);
        let mut sequences = String::new();
        let mut current = Style::PLAIN;
        for &(character, style) in &cells[..used] {
            if style != current {
                style.sequence(&mut sequences);
                current = style;
            }
            sequences.push(character);
        }
        if current != Style::PLAIN {
            sequences.push_str("\x1b[0m");
        }
        sequences
    }
}
