//! What the session has to do with the panel that shows a git repository.
//!
//! The panel is the window's, as it is another program's window inside it.
//! The session says which repository it is for, which follows from the pane
//! with the keyboard, and what a key press means that was made in it.

use std::env;
use std::path::PathBuf;

use super::{Session, WindowRequest, resize_step};
use crate::command::{Command, Direction, Mode};
use crate::git_panel::repository_of;
use crate::input::KeyPress;

impl Session {
    /// The repository that the focused pane is in: the one of the directory
    /// its shell says it is in, or else of the one it was started in.
    ///
    /// # Errors
    ///
    /// Returns a message for the user if there is none to show. A pane that
    /// is connected to another machine has none: what is known of its
    /// directories is not about that machine.
    pub fn repository(&self) -> Result<PathBuf, String> {
        let pane = self.tabs.focused().and_then(|pane| self.panes.get(pane));
        let pane = pane.ok_or("there is no pane to show the repository of")?;
        if pane
            .profile()
            .is_some_and(|profile| profile.run.is_connection())
        {
            return Err("the git panel shows repositories of this machine only".to_owned());
        }
        let directory = pane.working_directory().or_else(|| env::current_dir().ok());
        let directory = directory.ok_or("the directory of this pane is not known")?;
        repository_of(&directory)
            .ok_or_else(|| format!("{} is not in a git repository", directory.display()))
    }

    /// The command that `press` runs in insert mode, where the panel has the
    /// keyboard and what is typed is for no pane. The session is as it was:
    /// a press that begins a longer binding begins nothing.
    pub fn command_of(&self, press: KeyPress) -> Option<Command> {
        let keys = press.to_string();
        let bound = self.keymap.bindings(Mode::Insert).into_iter();
        bound
            .into_iter()
            .find(|(own, _)| *own == keys)
            .map(|(_, command)| command)
    }

    /// Moves the keyboard to the pane in `direction`. To the right of the
    /// last pane is the panel, if the window has one.
    pub(super) fn move_focus(&mut self, direction: Direction) {
        let before = self.tabs.focused();
        self.change(|tabs, _| tabs.move_focus(direction));
        if direction == Direction::Right && self.tabs.focused() == before {
            self.ask_window(WindowRequest::FocusGitPanel);
        }
    }

    /// Moves the line between the panes and the panel in `direction`, if the
    /// window has a panel, as far as a key moves the line of a pane. The
    /// line runs down, and is not moved up or down.
    pub fn move_git_panel_line(&mut self, direction: Direction) {
        let step = i32::from(resize_step(direction));
        match direction {
            Direction::Left => self.ask_window(WindowRequest::MoveGitPanelLine(-step)),
            Direction::Right => self.ask_window(WindowRequest::MoveGitPanelLine(step)),
            Direction::Up | Direction::Down => {}
        }
    }
}
