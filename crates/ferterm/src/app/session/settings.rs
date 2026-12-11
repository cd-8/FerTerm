//! What the settings change in a session that is already running: the key
//! bindings, how the panes to come are started, the keys of hint mode, the
//! folder of recordings and the font size.
//!
//! The settings are read again each time the config file is saved, and the
//! session is told what is different, which it takes up without losing
//! anything: the panes that are open, with their shells and what they have
//! on screen, and the mode the keyboard is in, are as they were. The
//! colour scheme has its own file, `scheme`, and the window's own settings
//! are the window's.

use super::Session;
use crate::app::panes::Spawn;
use crate::app::recordings::Recordings;
use crate::config;
use crate::input::Keymap;

impl Session {
    /// Has the keys matched against `keymap` from now on. A key sequence
    /// that was half typed is forgotten, which the next key press starts
    /// again.
    pub fn set_keymap(&mut self, keymap: Keymap) {
        self.keymap = keymap;
        self.refresh_page();
    }

    /// Has `spawn` start every pane that is opened from now on. The shells
    /// of the panes that are open go on running.
    pub fn set_spawn(&mut self, spawn: Spawn) {
        self.panes.set_spawn(spawn);
    }

    /// Has the labels of hint mode made of `alphabet` from now on: the keys
    /// that are used first coming first.
    pub fn set_hint_alphabet(&mut self, alphabet: &str) {
        alphabet.clone_into(&mut self.hint_alphabet);
    }

    /// Has recordings made and listed in the folder of `recordings` from
    /// now on. A recording that is being made goes on in its file.
    pub fn set_recordings(&mut self, recordings: Recordings) {
        self.recordings = recordings;
    }

    /// Sets the font size that the config file asks for: the size that
    /// `reset_font_size` returns to, and the one the window has now, with
    /// whatever the font size commands have made of it forgotten. `font_px`
    /// is in pixels per em on a display at 100% scale, and is kept within
    /// the sizes that text can be set to.
    pub fn set_usual_font_px(&mut self, font_px: f32) {
        let sizes = config::Font::SIZES;
        self.usual_font_px = font_px.clamp(*sizes.start(), *sizes.end());
        self.font_px = self.usual_font_px;
    }
}
