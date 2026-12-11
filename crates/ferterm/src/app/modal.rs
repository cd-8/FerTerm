//! What takes the keyboard away from the key bindings for a while: hint
//! mode, the command palette, the lists of recordings to play, of profiles
//! to open a tab with, of colours for a tab and of what can be done to one,
//! which are the palette with other entries, and the line that asks for the
//! name of a tab, the question that is answered yes or no, and the form of a
//! profile.
//!
//! Each is put up over the pane with the focus by a command, takes every
//! key for itself while it is up, and is gone again after a few presses,
//! with the keyboard in the mode it was in before. None is a
//! [`Mode`](crate::command::Mode). A mode is what bindings are looked up
//! in, and there is nothing to bind here: hint mode's keys are the keys of
//! its labels, which a user chooses as an alphabet and not one by one, and
//! the palette's are what is typed to find a command. A mode for each would
//! be a table in the config file that says which key is Escape.
//!
//! So they are states of the session, as the prompt of a search is. The
//! session holds one [`Modal`] at most. It hands it every key press, tells
//! it when the terminal under it has changed, and does what each of those
//! comes to, which a modal says as an [`Outcome`]. Whatever a modal wants
//! done to the session it asks for that way. In particular a command chosen
//! from the palette is handed back to be run where every command is run,
//! a recording chosen from the list of them is handed back to be played, a
//! profile chosen from its list, or a connection typed in it, is handed back to
//! be started in a tab, a colour scheme chosen from its list is handed back
//! to be kept, and a profile that was filled in is handed back to be written to
//! the config file.
//!
//! Its parts, by what each one knows:
//!
//! - `hinting`: the keys of hint mode, what is done with the hint that is
//!   picked, and where its labels are shown.
//! - `choosing`: the keys of the palette, and how its list is laid out in
//!   the cells of a pane, whatever the list is of.
//! - `asking`: a line of text to answer, and what the answer comes to.
//! - `confirming`: a question that is answered yes with Enter and no with
//!   Escape.
//! - `filling`: a form of fields to fill in, of text, of choices and of
//!   switches, and what the filled form comes to.
//!
//! What there is to pick, and which entries are listed for what is typed,
//! is the knowledge of the models, `hints` and `palette`.

mod asking;
mod choosing;
mod confirming;
mod filling;
mod hinting;

use std::path::PathBuf;

use ferterm_core::{Key, Mods, Terminal};

pub use self::asking::Asking;
pub use self::choosing::Choosing;
pub use self::confirming::Confirming;
pub use self::filling::{Field, Fields, Filling, Submit};
pub use self::hinting::Hinting;
use super::frame::Overlay;
use crate::command::Command;
use crate::config::{self, Scheme};
use crate::profiles::{Profile, Run};
use crate::render::Rgb;

/// Something that has the keyboard to itself, over the pane with the focus.
///
/// Every method that takes the terminal wants that pane's, as it is at the
/// moment.
pub trait Modal {
    /// Takes a key press, as the core defines one: a character has Shift
    /// applied and `mods` still reports Shift. Every press is the modal's
    /// while it is up, also those it has no use for, which do nothing.
    fn key(&mut self, key: Key, mods: Mods) -> Outcome;

    /// Takes text that was not typed as one key press, such as what an
    /// input method commits. It never ends a modal.
    fn text(&mut self, text: &str);

    /// Whether what is typed is text rather than keys, which is when an
    /// input method has something to compose.
    fn takes_text(&self) -> bool;

    /// Brings the modal in line with a terminal whose content, size or
    /// viewport has changed. Call it after every such change and before
    /// [`Modal::overlay`]: what a modal shows is of the terminal as it was
    /// when this was last called.
    fn terminal_changed(&mut self, terminal: &Terminal) -> Outcome;

    /// Adds to `overlay` what the window should show of the modal, over
    /// whatever the mode beneath it has put there.
    fn overlay(&mut self, terminal: &Terminal, overlay: &mut Overlay);

    /// The colour scheme that the whole window is to be shown in while the
    /// modal is up, in place of the one in use: what a list of colour
    /// schemes has selected, which is seen before it is chosen. `None` for
    /// every modal that is not that, and for a list with nothing selected.
    fn preview(&self) -> Option<&'static Scheme> {
        None
    }
}

/// What a key press or a change of the terminal came to for a modal: what
/// its owner is to do next.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// Nothing. The modal stays up.
    Stay,
    /// Take the modal down. It is done, or the user left it.
    Leave,
    /// Take the modal down and tell the user this, in a line: why what was
    /// asked for could not be done.
    Tell(String),
    /// Take the modal down and then run this command, as if its keys had
    /// been pressed where the modal was put up.
    Run(Command),
    /// Take the modal down and then play the recording in this file, in a
    /// pane of its own.
    Play(PathBuf),
    /// Take the modal down and keep this colour scheme: it is the one in
    /// use from now on, and the one the config file is to name.
    Scheme(&'static Scheme),
    /// Take the modal down and then open a tab that runs this profile.
    Launch(Box<Profile>),
    /// Take the modal down and then open a tab that connects here, by SSH,
    /// by Telnet or to a serial port, with the profile that connections made
    /// of what is typed have.
    Connect(Run),
    /// Take the modal down and then run this profile in the focused pane, in
    /// place of the program that is there.
    Switch(Box<Profile>),
    /// Take the modal down and then run the connection that this is, with the
    /// profile that connections made of what is typed have, in the focused
    /// pane, in place of the program that is there.
    SwitchConnect(Run),
    /// Take the modal down and then give the tab on show this name, or the
    /// title of its shell again if the name is empty.
    RenameTab(String),
    /// Take the modal down and then give the tab on show this colour, or
    /// none.
    TabColor(Option<Rgb>),
    /// Take the modal down and then paste this text, as it is, to the pane
    /// with the focus: the user was asked and said yes.
    Paste(String),
    /// Take the modal down and then write the text of the focused pane to
    /// the file at this path, as the user typed it.
    SaveOutput(String),
    /// Take the modal down and then put up the form of a profile that is
    /// new: one that runs ssh.
    NewProfile,
    /// Take the modal down and then put up the form of this profile. If the
    /// config file has a profile of its name, it is that profile that is
    /// changed, and saving replaces it. Otherwise the profile is one that was
    /// found, a shell or a serial port, and the form is of a new profile made
    /// of it.
    EditProfile(Box<Profile>),
    /// Take the modal down and then put up the form of a new profile that
    /// connects as this does, as it was typed in a list of profiles.
    SaveConnection(Run),
    /// Take the modal down and then ask whether to delete the profile of the
    /// config file that has this name.
    AskDeleteProfile(String),
    /// Take the modal down and then have the profile of the config file that
    /// has this name deleted: the user was asked and said yes.
    DeleteProfile(String),
    /// Take the modal down and then have this profile written to the config
    /// file: in place of the profile of that name, which is the one that the
    /// form was opened on, or after the others if there is none.
    SaveProfile {
        replacing: Option<String>,
        profile: Box<config::Profile>,
    },
}
