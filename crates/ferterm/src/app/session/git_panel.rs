//! What the session has to do with the panel that shows a git repository.
//!
//! Each tab has its own, or none. That a tab has one, and for which
//! repository, is the session's to say, as it is what the room of the panes
//! follows from; it goes with the tab into another window. The panel itself
//! is the window's, as it is another program's window inside it: the window
//! starts, shows and ends what the tabs here are said to have. What a key
//! press means that was made in it, the session says too.

use std::env;
use std::path::{Path, PathBuf};

use super::super::tabs::TabId;
use super::{Session, WindowRequest, resize_step};
use crate::command::{Command, Direction, Mode};
use crate::git_panel::repository_of;
use crate::input::KeyPress;

impl Session {
    /// Takes the git panel away from the tab on show, or gives it one, for
    /// the repository that the focused pane is in. A notice says why where
    /// there is none.
    pub(super) fn toggle_git_panel(&mut self) {
        if self.tabs.git_panel().is_some() {
            self.tabs.set_git_panel(None);
        } else {
            match self.repository() {
                Ok(repository) => self.tabs.set_git_panel(Some(repository)),
                Err(why) => return self.notify(vec![why]),
            }
        }
        self.room_changed();
    }

    /// The git panel of the tab on show, if it has one: the tab, and the
    /// repository that the panel is for.
    pub fn git_panel(&self) -> Option<(TabId, &Path)> {
        self.tabs.git_panel()
    }

    /// Whether there is a tab `tab` that has a git panel, on show or not.
    pub fn has_git_panel(&self, tab: TabId) -> bool {
        self.tabs.has_git_panel(tab)
    }

    /// The git panel of the tab `tab` is not there any more, or could not be
    /// started, as `why` tells the user: the tab has none from now on.
    pub fn git_panel_ended(&mut self, tab: TabId, why: String) {
        let was_shown = self.tabs.git_panel().is_some_and(|(shown, _)| shown == tab);
        self.tabs.drop_git_panel(tab);
        if was_shown {
            self.room_changed();
        }
        self.notify(vec![why]);
    }

    /// The repository that the focused pane is in: the one of the directory
    /// its shell says it is in, or else of the one it was started in.
    ///
    /// # Errors
    ///
    /// Returns a message for the user if there is none to show. A pane that
    /// is connected to another machine has none: what is known of its
    /// directories is not about that machine.
    fn repository(&self) -> Result<PathBuf, String> {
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
    /// last pane is the panel, if the tab has one.
    pub(super) fn move_focus(&mut self, direction: Direction) {
        let before = self.tabs.focused();
        self.change(|tabs, _| tabs.move_focus(direction));
        let stayed = self.tabs.focused() == before;
        if direction == Direction::Right && stayed && self.tabs.git_panel().is_some() {
            self.ask_window(WindowRequest::FocusGitPanel);
        }
    }

    /// Moves the line between the panes and the panel in `direction`, if the
    /// tab has a panel, as far as a key moves the line of a pane. The line
    /// runs down, and is not moved up or down.
    pub fn move_git_panel_line(&mut self, direction: Direction) {
        if self.tabs.git_panel().is_none() {
            return;
        }
        let step = i32::from(resize_step(direction));
        match direction {
            Direction::Left => self.ask_window(WindowRequest::MoveGitPanelLine(-step)),
            Direction::Right => self.ask_window(WindowRequest::MoveGitPanelLine(step)),
            Direction::Up | Direction::Down => {}
        }
    }
}
