//! A line of text to answer, on the bottom row of a pane: what is asked
//! for, the keys that type the answer, and what the answer comes to.
//!
//! ```text
//! rename tab: build▏
//! ```
//!
//! It is the prompt of a search with a question put to it: the text is
//! there already when the line opens, for the answer to be a change of it,
//! and what the answer is for is the question that was put. That is the
//! only thing here that is particular to the tab that is renamed. The
//! caller says what an answer comes to as a function, and the line is as
//! good for any other question with a line of text for its answer.
//!
//! # The keys
//!
//! - A character is typed at the end of the text, as is text that comes
//!   otherwise than as a key press, such as what an input method commits.
//!   Control characters are left out of it.
//! - Backspace takes the last character back. It does nothing when there
//!   is none: an empty text is an answer too, and leaving is Escape's.
//! - `ctrl+u` takes all of the text back, as it does at a shell.
//! - Enter gives the answer, as it is, which may be empty.
//! - Escape leaves, and nothing is answered.
//! - Any other key or chord does nothing. No binding is looked up.
//!
//! There is no cursor to move through the text: it is a line of a few
//! words, which is cheaper to type again than to move about in. The cursor
//! that is drawn is at its end.

use ferterm_core::{Key, Mods, Terminal};

use super::super::frame::Overlay;
use super::super::keys::CHORD;
use super::{Modal, Outcome};

/// What the line says before the text, when a tab is renamed.
const RENAME_TAB_SIGN: &str = "rename tab: ";

/// What the line says before the text, when the text of a pane is saved.
const SAVE_OUTPUT_SIGN: &str = "save output to: ";

/// A line to answer, as it is open over one pane.
pub struct Asking {
    /// What stands before the text, and says what is asked for.
    sign: &'static str,
    text: String,
    /// What the answer comes to, given the text of it.
    answer: fn(String) -> Outcome,
}

impl Asking {
    /// Opens a line that starts with `text`, after `sign`, and whose answer
    /// comes to what `answer` makes of it.
    pub fn new(sign: &'static str, text: &str, answer: fn(String) -> Outcome) -> Asking {
        let mut asking = Asking {
            sign,
            text: String::new(),
            answer,
        };
        asking.type_text(text);
        asking
    }

    /// Opens the line that asks for a new name for a tab, which starts with
    /// the name it has. Its answer renames the tab that is shown.
    pub fn tab_name(name: &str) -> Asking {
        Asking::new(RENAME_TAB_SIGN, name, Outcome::RenameTab)
    }

    /// Opens the line that asks for the file to save the text of a pane
    /// to, which starts with `path`. Its answer is the path as typed.
    pub fn output_path(path: &str) -> Asking {
        Asking::new(SAVE_OUTPUT_SIGN, path, Outcome::SaveOutput)
    }

    /// What is typed so far.
    pub fn typed(&self) -> &str {
        &self.text
    }

    /// Adds `text` to the end of what is typed, without the control
    /// characters in it, which a line cannot show.
    fn type_text(&mut self, text: &str) {
        self.text.extend(text.chars().filter(|c| !c.is_control()));
    }
}

impl Modal for Asking {
    fn key(&mut self, key: Key, mods: Mods) -> Outcome {
        match key {
            Key::Char(c) if !mods.intersects(CHORD) => self.type_text(c.encode_utf8(&mut [0; 4])),
            Key::Char('u') if mods == Mods::CTRL => self.text.clear(),
            Key::Backspace => {
                self.text.pop();
            }
            Key::Enter => return (self.answer)(std::mem::take(&mut self.text)),
            Key::Escape => return Outcome::Leave,
            _ => {}
        }
        Outcome::Stay
    }

    fn text(&mut self, text: &str) {
        self.type_text(text);
    }

    fn takes_text(&self) -> bool {
        true
    }

    fn terminal_changed(&mut self, _: &Terminal) -> Outcome {
        Outcome::Stay
    }

    fn overlay(&mut self, _: &Terminal, overlay: &mut Overlay) {
        overlay.prompt = Some(format!("{}{}", self.sign, self.text));
    }
}

#[cfg(test)]
mod tests;
