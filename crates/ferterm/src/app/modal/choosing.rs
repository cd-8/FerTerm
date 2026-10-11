//! The command palette in a pane: the keys that work it, and how its list
//! is laid out in the cells the pane has.
//!
//! ```text
//! :tab▏
//!  new_tab                ctrl+w T            Open a new tab
//!  next_tab               g t                 Switch to the next tab
//!  close_tab              ctrl+w C            Close the tab and every pane…
//!  previous_tab           g T                 Switch to the previous tab
//! ```
//!
//! # The keys
//!
//! - A character is typed: the list is then the commands that what is
//!   typed is found in, the best find first and selected. Text that comes
//!   otherwise than as a key press, as from an input method, is typed
//!   likewise.
//! - Backspace takes the last character back, and closes the palette when
//!   there is none to take back, as it closes the prompt of a search.
//! - Up and Down move the selection by an entry, as do `ctrl+p` and
//!   `ctrl+n`, and `ctrl+k` and `ctrl+j`, for hands that stay on the
//!   letters. PageUp and PageDown move it by a page of the list, and Home
//!   and End to its first entry and its last. There is no cursor in what
//!   is typed for those two to move instead.
//! - Enter closes the palette and has the selected command run. With
//!   nothing listed it does nothing, and what is typed can be put right.
//! - Escape closes the palette.
//! - Any other key or chord does nothing. No binding is looked up: what
//!   opened the palette is a key like any other while it is open.
//!
//! # Which keys a row shows
//!
//! Those the command has in the mode the palette was opened from: the keys
//! that would have run it there, which is exactly what Enter does. Keys of
//! another mode would be put beside a command that they do not run where
//! the user is: `v` starts a selection in normal mode, ends it in visual
//! mode and is typed to the shell in insert mode. The price is that most
//! rows have no keys when the palette is opened from insert mode, which
//! binds very little. Opened from normal mode it shows the keys of that
//! mode.
//!
//! # Where it is, and what it is cut down to
//!
//! What is typed is on the top row of the pane, after a `:`, with the
//! cursor. The list is on the rows below it: `MOST_ROWS` of them or as
//! many as the pane has left, with the rest of the list reached by moving
//! the selection. A pane of one row shows what is typed and no list, in
//! which Enter still runs the best find.
//!
//! A row is the command's name, its keys and what it does, in columns that
//! are wide enough for every command, so that nothing moves sideways as
//! the list changes. In a pane too narrow for all of it, the row loses
//! from its end: first the description is cut short, with an ellipsis,
//! then it goes, then the same becomes of the keys, and at last the name
//! is cut short. A column with fewer than `LEAST` cells left for it is
//! left out, since an ellipsis by itself says nothing.
//!
//! The characters that what is typed was found at are set apart, in the
//! name or else in the description, and the selected row is, as a whole.

use ferterm_core::{Attrs, Cell, Key, Mods, Size, Terminal};

use super::super::frame::{Highlight, HighlightKind, Overlay};
use super::super::keys::CHORD;
use super::super::line::Line;
use super::super::palette::{self, Entry, Palette, Row, Step};
use super::{Modal, Outcome};
use crate::command::Command;

/// How many rows of the list are on show at most. Enough to choose among
/// at a glance, and few enough to leave most of a window as it is.
const MOST_ROWS: u16 = 10;

/// What is typed follows this, which is the key that opens the palette in
/// normal mode.
const SIGN: char = ':';

/// How many cells are left blank before a row of the list, and between
/// two of its columns.
const INSET: u16 = 1;
const GAP: u16 = 2;

/// The fewest cells a column is shown in.
const LEAST: u16 = 4;

/// The widest the column of keys gets. A command with more keys than fit
/// shows the first of them.
const KEYS_MOST: u16 = 24;

/// What goes between two key sequences of one command. A sequence has
/// blanks in it, so a blank alone would not part them.
const BETWEEN_KEYS: &str = ", ";

/// What the list says when no command is found for what is typed.
const NOTHING: &str = "no command is called that or does that";

/// What sets apart the characters that what is typed was found at.
const FOUND: Attrs = Attrs::BOLD.union(Attrs::UNDERLINE);

/// The command palette as it is open over one pane.
pub struct Choosing {
    palette: Palette,
    /// How many cells the columns of names and of keys take: as many as
    /// the longest of either among all the commands.
    name_width: u16,
    keys_width: u16,
    /// Working memory for laying a row out in cells.
    line: Line,
    row: Vec<Cell>,
    text: String,
}

impl Choosing {
    /// Opens the palette over `terminal`, with every command and the keys
    /// it has according to `bindings`, which is what `Keymap::bindings`
    /// gives for the mode the palette is opened from.
    pub fn open(bindings: &[(String, Command)], terminal: &Terminal) -> Choosing {
        let entries = palette::entries(bindings);
        // In characters, which for names and for nearly all keys is cells.
        let name = |entry: &Entry| entry.name.chars().count();
        let keys = |entry: &Entry| {
            let between = BETWEEN_KEYS.len() * entry.keys.len().saturating_sub(1);
            let keys = entry.keys.iter().map(|keys| keys.chars().count());
            keys.sum::<usize>() + between
        };
        let widest =
            |width: Option<usize>| width.map_or(0, |width| width.min(usize::from(u16::MAX)) as u16);
        Choosing {
            name_width: widest(entries.iter().map(name).max()),
            keys_width: widest(entries.iter().map(keys).max()).min(KEYS_MOST),
            palette: Palette::new(entries, rows_for(terminal)),
            line: Line::new(),
            row: Vec::new(),
            text: String::new(),
        }
    }
}

impl Modal for Choosing {
    fn key(&mut self, key: Key, mods: Mods) -> Outcome {
        let step = match key {
            Key::Char(c) if !mods.intersects(CHORD) => {
                self.palette.type_text(c.encode_utf8(&mut [0; 4]));
                return Outcome::Stay;
            }
            Key::Backspace if self.palette.backspace() => return Outcome::Stay,
            Key::Backspace | Key::Escape => return Outcome::Leave,
            Key::Enter => {
                let chosen = self.palette.chosen();
                return chosen.map_or(Outcome::Stay, Outcome::Run);
            }
            Key::Up => Step::Up,
            Key::Down => Step::Down,
            Key::PageUp => Step::PageUp,
            Key::PageDown => Step::PageDown,
            Key::Home => Step::First,
            Key::End => Step::Last,
            Key::Char('p' | 'k') if mods == Mods::CTRL => Step::Up,
            Key::Char('n' | 'j') if mods == Mods::CTRL => Step::Down,
            _ => return Outcome::Stay,
        };
        self.palette.select(step);
        Outcome::Stay
    }

    fn text(&mut self, text: &str) {
        self.palette.type_text(text);
    }

    fn takes_text(&self) -> bool {
        true
    }

    fn terminal_changed(&mut self, terminal: &Terminal) -> Outcome {
        self.palette.set_height(rows_for(terminal));
        Outcome::Stay
    }

    fn overlay(&mut self, terminal: &Terminal, overlay: &mut Overlay) {
        let Size { cols, rows } = terminal.size();
        let Choosing {
            palette,
            line,
            row: cells,
            text,
            ..
        } = self;
        let columns = Columns::of(cols, self.name_width, self.keys_width);
        let mut show = |row: u16, cells: &[Cell], kind| {
            overlay.patches.add(0, row, cells);
            let cols = 0..=cols - 1;
            overlay.highlights.push(Highlight { row, cols, kind });
        };

        // What is typed, with its end and the cursor in view.
        text.clear();
        text.push(SIGN);
        text.push_str(palette.query());
        let (typed, cursor) = line.end(text, cols);
        show(0, typed, HighlightKind::Listed);
        overlay.cursor = Some((cursor, 0));

        let mut below = 1..rows;
        for (entry, row) in palette.rows().zip(below.by_ref()) {
            columns.lay_out(&entry, line, text, cells);
            let kind = if entry.selected {
                HighlightKind::Chosen
            } else {
                HighlightKind::Listed
            };
            show(row, cells, kind);
        }
        // Not one row of the list, in a pane that has a row for it.
        if let Some(row) = below.next().filter(|&row| row == 1) {
            cells.clear();
            cells.resize(usize::from(INSET.min(cols)), Cell::default());
            put(
                cells,
                line,
                NOTHING,
                &[],
                cols - cells.len() as u16,
                Attrs::DIM,
            );
            show(row, cells, HighlightKind::Listed);
        }
    }
}

/// How many rows of the list a palette over `terminal` has on show: all
/// the rows below the one with what is typed, up to `MOST_ROWS`.
fn rows_for(terminal: &Terminal) -> usize {
    let below = terminal.size().rows.saturating_sub(1);
    usize::from(below.min(MOST_ROWS))
}

/// How many cells each part of a row has, in a pane of one width.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Columns {
    /// All the cells of the row.
    cols: u16,
    /// The blank cells before the name.
    inset: u16,
    name: u16,
    /// Neither the keys nor the description has cells when it is left
    /// out. The blank cells before each are not counted here.
    keys: u16,
    description: u16,
}

impl Columns {
    /// The columns of a row of `cols` cells, where the widest name takes
    /// `name` cells and the widest keys take `keys`: each column in full
    /// as far as there is room, from the name on, and what is after it cut
    /// short or left out as the top of this file says.
    fn of(cols: u16, name: u16, keys: u16) -> Columns {
        let inset = INSET.min(cols);
        let mut left = cols - inset;
        let name = name.min(left);
        left -= name;
        // A column takes the gap before it and then what it is given. It
        // is left out if that would be too little, and then so is what
        // comes after it. One that has nothing to show takes no cells.
        let mut next = |wanted: u16| {
            let room = left.saturating_sub(GAP);
            if wanted == 0 {
                return 0;
            }
            if room < LEAST.min(wanted) {
                left = 0;
                return 0;
            }
            let width = wanted.min(room);
            left = room - width;
            width
        };
        let keys = next(keys);
        // The description has what is left, however long it is.
        let description = next(u16::MAX);
        Columns {
            cols,
            inset,
            name,
            keys,
            description,
        }
    }

    /// Makes `cells` the row for `entry`: as many cells as the row has.
    /// `line` and `text` are working memory.
    fn lay_out(&self, entry: &Row<'_>, line: &mut Line, text: &mut String, cells: &mut Vec<Cell>) {
        cells.clear();
        cells.resize(usize::from(self.inset), Cell::default());
        put(
            cells,
            line,
            entry.name,
            entry.name_hits,
            self.name,
            Attrs::empty(),
        );
        if self.keys > 0 {
            text.clear();
            for (index, keys) in entry.keys.iter().enumerate() {
                if index > 0 {
                    text.push_str(BETWEEN_KEYS);
                }
                text.push_str(keys);
            }
            cells.resize(cells.len() + usize::from(GAP), Cell::default());
            put(cells, line, text, &[], self.keys, Attrs::empty());
        }
        if self.description > 0 {
            cells.resize(cells.len() + usize::from(GAP), Cell::default());
            let hits = entry.description_hits;
            put(
                cells,
                line,
                entry.description,
                hits,
                self.description,
                Attrs::DIM,
            );
        }
        // Blank to the edge, where the columns end before it.
        debug_assert!(cells.len() <= usize::from(self.cols));
        cells.resize(usize::from(self.cols), Cell::default());
    }
}

/// Adds to `cells` a column of `width` cells that shows `text` from its
/// start, cut short with an ellipsis if it is longer and followed by
/// blanks if it is shorter. Every cell has `attrs`, and those of the
/// characters numbered in `hits`, from 0 and in increasing order, are set
/// apart as found.
fn put(
    cells: &mut Vec<Cell>,
    line: &mut Line,
    text: &str,
    hits: &[usize],
    width: u16,
    attrs: Attrs,
) {
    let end = cells.len() + usize::from(width);
    // Which character of the text a cell shows, counted from 0. None
    // before the first cell.
    let mut character = None;
    for cell in line.start(text, width) {
        // The second half of a double-width character goes with the
        // first.
        if !cell.attrs.contains(Attrs::WIDE_SPACER) {
            character = Some(character.map_or(0, |before: usize| before + 1));
        }
        let found = character.is_some_and(|character| hits.binary_search(&character).is_ok());
        let attrs = cell.attrs | attrs | if found { FOUND } else { Attrs::empty() };
        cells.push(Cell { attrs, ..*cell });
    }
    let blank = Cell {
        attrs,
        ..Cell::default()
    };
    cells.resize(end, blank);
}

#[cfg(test)]
mod tests;
