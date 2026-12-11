//! A question on the bottom row of a pane that is answered with Enter for
//! yes and Escape for no, and what yes comes to.
//!
//! ```text
//! Paste 12 lines? Enter to paste, Esc to cancel▏
//! ```
//!
//! It is the prompt of [`Asking`](super::Asking) with nothing to type: a
//! pane is not to be given something that cannot be taken back without a
//! word from the user, and a word is a key. It is for a paste that would run
//! more than one command at a shell, but what yes comes to is the caller's,
//! and the line is as good for any other question.
//!
//! # The keys
//!
//! - Enter says yes: the modal is gone, and what it was asked to do is done.
//! - Escape says no: the modal is gone, and nothing is done.
//! - Any other key or chord does nothing, and no binding is looked up. It
//!   is not taken for a no: a key that was pressed while the line came up,
//!   as the user went on typing, must not decide what is pasted.

use ferterm_core::{Key, Mods, Terminal};

use super::super::frame::Overlay;
use super::{Modal, Outcome};

/// A question to answer yes or no, as it is open over one pane.
pub struct Confirming {
    /// The line that is shown, which says what is asked and which keys
    /// answer it.
    question: String,
    /// What yes comes to.
    yes: Outcome,
}

impl Confirming {
    /// Opens a line that shows `question` and comes to `yes` when it is
    /// answered with Enter.
    pub fn new(question: &str, yes: Outcome) -> Confirming {
        Confirming {
            question: question.to_owned(),
            yes,
        }
    }

    /// Opens the line that asks whether to paste `text`, of `lines` lines.
    /// Yes pastes it.
    pub fn paste(text: String, lines: usize) -> Confirming {
        let question = format!("Paste {lines} lines? Enter to paste, Esc to cancel");
        Confirming::new(&question, Outcome::Paste(text))
    }
}

impl Modal for Confirming {
    fn key(&mut self, key: Key, mods: Mods) -> Outcome {
        match key {
            // The text that is to be pasted is not to be kept once it has
            // been: what is left behind is nothing.
            Key::Enter if mods.is_empty() => std::mem::replace(&mut self.yes, Outcome::Leave),
            Key::Escape => Outcome::Leave,
            _ => Outcome::Stay,
        }
    }

    /// Text is not an answer. It is left alone, and none is composed.
    fn text(&mut self, _: &str) {}

    fn takes_text(&self) -> bool {
        false
    }

    fn terminal_changed(&mut self, _: &Terminal) -> Outcome {
        Outcome::Stay
    }

    fn overlay(&mut self, _: &Terminal, overlay: &mut Overlay) {
        overlay.prompt = Some(self.question.clone());
    }
}

#[cfg(test)]
mod tests;
