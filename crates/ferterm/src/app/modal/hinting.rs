//! Hint mode in a pane: the keys that pick a hint, what is done with the
//! one picked, and where the labels are shown.
//!
//! # What is labelled
//!
//! To copy: every address, path and hash the pane shows. To open: only what
//! `open` says it takes, which is an address of the web. Paths, addresses
//! of files and hashes get no label then. The screen is what a shell
//! printed, and opening a path would run whatever program that names. So
//! what cannot be opened is not offered, and a label never leads to a
//! refusal.
//!
//! # The keys
//!
//! - A character is a key of a label. It narrows the labels down to those
//!   that go on with it, or picks the hint whose label it ends. Where the
//!   key as it was typed goes on with none, its other case is tried, so
//!   that Caps Lock does not lock a user out of an alphabet of small
//!   letters.
//! - A character that no label goes on with does nothing. It does not
//!   leave hint mode: a slip of a finger should not cost the labels, and
//!   Escape is there to leave by.
//! - Backspace takes the last key back, and leaves hint mode when there is
//!   none to take back.
//! - Escape leaves.
//! - Everything else does nothing: the other keys, chords, and text that
//!   was not typed as a key press. A label is typed key by key.
//!
//! # A pick
//!
//! The text of the hint is copied, or its address is opened, and hint mode
//! is over. Nothing is said when that worked: the labels going away says
//! it. When it did not, because the clipboard was busy or the system has
//! nothing to open an address with, the user is told why.
//!
//! # When the terminal changes
//!
//! The hints are found again, since their cells are those of other text
//! by then. Keys that were typed stay typed while they still pick out the
//! same things (`Hints::resume`), and are dropped otherwise, when the
//! labels are all shown again as they are now. When nothing is left to
//! label, hint mode is over: there would be nothing on the screen to show
//! that it is on.
//!
//! # What is shown
//!
//! Each label is on the first cells of what it labels, or on the first
//! cells of the top row where that starts above the view. One that would
//! run off the right edge is moved left until it fits. The keys typed are
//! fainter than those still to type, and what a label is on is tinted from
//! its first cell to its last, over as many rows as it takes.

use ferterm_core::{Attrs, Cell, Key, Mods, Terminal};

use super::super::frame::{Highlight, HighlightKind, Overlay};
use super::super::hints::{Hint, Hints, Kind, Typed};
use super::super::keys::CHORD;
use super::super::line::Line;
use super::super::normal::View;
use super::{Modal, Outcome};
use crate::clipboard;
use crate::command::HintAction;
use crate::open;

/// Hint mode as it is going on in one pane.
pub struct Hinting {
    /// What is done with the hint that is picked.
    action: HintAction,
    /// The keys that labels are made of, to find the hints again with.
    alphabet: String,
    /// The hints of the terminal as it was when it was last looked at.
    hints: Hints,
    /// Working memory for laying the keys of a label out in cells.
    line: Line,
    keys: String,
}

impl Hinting {
    /// Starts hint mode over `terminal`, to do `action` with the hint that
    /// is picked. The labels are made of the keys of `alphabet`, as
    /// `Hints::find` describes.
    ///
    /// # Errors
    ///
    /// If the terminal shows nothing to label, there is no hint mode to be
    /// in. The error is what to tell the user, in a line.
    pub fn start(
        action: HintAction,
        alphabet: &str,
        terminal: &Terminal,
    ) -> Result<Hinting, &'static str> {
        let hints = find(action, alphabet, terminal);
        if hints.is_empty() {
            return Err(match action {
                HintAction::Copy => "Nothing to copy here: no address, path or hash is in view",
                HintAction::Open => "Nothing to open here: no web address is in view",
            });
        }
        Ok(Hinting {
            action,
            alphabet: alphabet.to_owned(),
            hints,
            line: Line::new(),
            keys: String::new(),
        })
    }

    /// Takes `key` as a key of a label, in the case it was typed in or
    /// else in the other one.
    fn type_key(&mut self, key: char) -> Typed {
        match self.hints.type_key(key) {
            Typed::NoMatch => match other_case(key) {
                Some(other) => self.hints.type_key(other),
                None => Typed::NoMatch,
            },
            typed => typed,
        }
    }

    /// Does with `hint`, which was picked, what hint mode was started for.
    fn act(&self, hint: &Hint) -> Outcome {
        let done = match self.action {
            HintAction::Copy => clipboard::set_text(&hint.text)
                .map_err(|error| format!("Cannot copy to the clipboard: {error}")),
            HintAction::Open => open::url(&hint.target)
                .map_err(|error| format!("Cannot open {}: {error}", hint.target)),
        };
        match done {
            Ok(()) => Outcome::Leave,
            Err(why) => Outcome::Tell(why),
        }
    }
}

impl Modal for Hinting {
    fn key(&mut self, key: Key, mods: Mods) -> Outcome {
        match key {
            Key::Char(c) if !mods.intersects(CHORD) => match self.type_key(c) {
                Typed::Chosen(hint) => self.act(&hint),
                Typed::Narrowed | Typed::NoMatch => Outcome::Stay,
            },
            Key::Backspace if !self.hints.take_back() => Outcome::Leave,
            Key::Escape => Outcome::Leave,
            _ => Outcome::Stay,
        }
    }

    fn text(&mut self, _text: &str) {}

    fn takes_text(&self) -> bool {
        false
    }

    fn terminal_changed(&mut self, terminal: &Terminal) -> Outcome {
        let mut hints = find(self.action, &self.alphabet, terminal);
        hints.resume(&self.hints);
        self.hints = hints;
        if self.hints.is_empty() {
            Outcome::Leave
        } else {
            Outcome::Stay
        }
    }

    fn overlay(&mut self, terminal: &Terminal, overlay: &mut Overlay) {
        let Hinting {
            hints, line, keys, ..
        } = self;
        let view = View::of(terminal);
        let cols = terminal.size().cols;
        for label in hints.labels() {
            view.highlight(label.span, HighlightKind::Hinted, &mut overlay.highlights);
            let start = label.span.start;
            let (col, row) = match view.cell(start) {
                Some(cell) => cell,
                // It reaches into the view from above, and so from the
                // first cell of the top row on.
                None if start.line < view.lines().start => (0, 0),
                None => continue,
            };

            // The keys of the label as cells: no more than the pane is
            // wide, and none for keys that do not show.
            keys.clear();
            keys.extend([label.typed, label.rest]);
            let cells = line.start(keys, cols);
            let (width, typed) = (cells.len() as u16, cells_of(cells, label.typed) as u16);
            if width == 0 {
                continue;
            }
            let col = col.min(cols - width);
            overlay.patches.add(col, row, cells);
            let mut look = |cols, kind| overlay.highlights.push(Highlight { row, cols, kind });
            if typed > 0 {
                look(col..=col + typed - 1, HighlightKind::LabelTyped);
            }
            if typed < width {
                look(col + typed..=col + width - 1, HighlightKind::Label);
            }
        }
    }
}

/// How many of `cells`, from the first, show the characters of `text`,
/// which is what the cells start with: a character takes a cell, or two
/// with its second half.
fn cells_of(cells: &[Cell], text: &str) -> usize {
    let mut left = text.chars().count();
    let is_first_half = |cell: &Cell| !cell.attrs.contains(Attrs::WIDE_SPACER);
    let after = cells.iter().position(|cell| {
        // The cell that starts the character after the last of the text.
        let starts = is_first_half(cell);
        if starts && left == 0 {
            return true;
        }
        left -= usize::from(starts);
        false
    });
    after.unwrap_or(cells.len())
}

/// The hints of `terminal` that `action` can be done with, under labels of
/// the keys of `alphabet`.
fn find(action: HintAction, alphabet: &str, terminal: &Terminal) -> Hints {
    match action {
        HintAction::Copy => Hints::find(terminal, alphabet),
        HintAction::Open => Hints::find_where(terminal, alphabet, |hint| {
            hint.kind == Kind::Url && open::takes(&hint.target)
        }),
    }
}

/// `key` in its other case, if it has one that is a single character.
fn other_case(key: char) -> Option<char> {
    fn only(mut chars: impl Iterator<Item = char>) -> Option<char> {
        match (chars.next(), chars.next()) {
            (Some(only), None) => Some(only),
            _ => None,
        }
    }
    let other = if key.is_lowercase() {
        only(key.to_uppercase())
    } else {
        only(key.to_lowercase())
    };
    other.filter(|&other| other != key)
}

#[cfg(test)]
mod tests;
