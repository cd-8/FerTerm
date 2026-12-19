//! What the commands for the window ask of it.
//!
//! A session has no window, and the window is no part of what it keeps
//! state for: the tabs, the panes and the keyboard. A command that is about
//! the window, such as keeping it above the others, cannot be done here. It
//! is left to be asked for instead. Whoever shows the session takes what was
//! asked after each event, in [`Session::take_window_requests`], and does it
//! to the window, which is how the font size gets there too, read back from
//! the session after each event.

use std::mem;

use super::Session;

/// Something that a command asks of the window, to be done by whoever has
/// it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WindowRequest {
    /// Keep the window above all others, or let others cover it again.
    ToggleAlwaysOnTop,
    /// Have the window fill the screen it is on, or put it back.
    ToggleFullscreen,
    /// Show the git panel beside the panes, or take it away. Which
    /// repository it is for, [`Session::repository`] says.
    ToggleGitPanel,
    /// Give the git panel the keyboard, if there is one.
    FocusGitPanel,
    /// Move the line between the panes and the git panel, if there is one,
    /// by so many cells: to the right, or to the left for less than 0.
    MoveGitPanelLine(i32),
    /// Open another window of the program, with a session of its own and a
    /// new tab of the usual profile: the window is no more a part of the
    /// session than the window that is asked for is.
    NewWindow,
    /// Move the tab at this place of the row into a window of its own, with
    /// the shells of its panes running ([`Session::take_tab`]). The window
    /// that is asked to has more than that tab: of a window with one tab
    /// that is no request.
    TabToNewWindow(usize),
    /// Open the config file in the user's editor, making it first if there
    /// is none: where the file is, and what an editor is, are not the
    /// session's to know. What `open_config_file` asks for.
    OpenSettings,
    /// Draw the attention of the user to the window without bringing it to
    /// the front: its button in the taskbar flashes until the window has the
    /// keyboard.
    Attention,
}

impl Session {
    /// The requests that commands have made of the window since the last
    /// call, oldest first. Each is returned once, and it is the caller's to
    /// do: the session does not look at whether it was.
    ///
    /// Ask after every event that can have run a command: a key press, a
    /// click on the strip or something chosen from a list. Nothing that is
    /// asked for is lost meanwhile, and nothing is done twice if it is
    /// asked for twice.
    pub fn take_window_requests(&mut self) -> Vec<WindowRequest> {
        mem::take(&mut self.window_requests)
    }

    /// Notes that the window is asked for `request`.
    pub(super) fn ask_window(&mut self, request: WindowRequest) {
        self.window_requests.push(request);
    }
}
