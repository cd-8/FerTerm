//! What is kept of a window's tabs, as plain values.
//!
//! These are the program's account of what it had open, in terms that do
//! not depend on any other part of it: a tab is its name and colour and a
//! tree of panes, a pane is the name of what ran in it and the directory it
//! was in. How a tab is made of that again, and what is the running
//! program's to say, is for whoever reads it back.
//!
//! The same description of one tab is what the program keeps of a tab that
//! was closed, for reopening it.

use std::path::PathBuf;

/// Most tabs that a file is read for, which is more than a strip has room
/// for: a file with more has had something other than this program write
/// it.
pub const MAX_TABS: usize = 256;

/// Most windows that a file is read for, which is more than anyone opens at
/// once: a file with more has had something other than this program write
/// it.
pub const MAX_WINDOWS: usize = 32;

/// Most panes that one tab is read with.
pub const MAX_PANES: usize = 128;

/// How deep the splits of one tab are read to be nested, which is fewer than
/// splits can be made in a window: each needs a line and a cell on either
/// side.
pub const MAX_DEPTH: usize = 64;

/// The tabs of a window, and where the window was.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Saved {
    /// In the order they are shown in.
    pub tabs: Vec<Tab>,
    /// The tab that was shown, counted from 0. A tab of `tabs` where there
    /// are any.
    pub active: usize,
    /// Where the window was. `None` where that is not known, or not to be
    /// restored.
    pub window: Option<Window>,
}

/// One tab.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tab {
    /// What the user called it. `None` leaves it to be named after the
    /// title of its shell.
    pub name: Option<String>,
    /// The colour the user gave it: red, green and blue.
    pub color: Option<[u8; 3]>,
    /// Whether the user pinned it.
    pub pinned: bool,
    /// The pane that had the focus, counted from 0 among the panes in the
    /// order [`Node::panes`] gives them. A pane of the tab.
    pub focus: usize,
    /// The pane that had all the cells of the tab, counted as `focus` is.
    /// Only in a tab of more than one pane.
    pub zoom: Option<usize>,
    /// How the panes were arranged.
    pub layout: Node,
}

impl Tab {
    /// A tab of one pane and nothing else asked for.
    pub fn of(pane: Pane) -> Tab {
        Tab {
            name: None,
            color: None,
            pinned: false,
            focus: 0,
            zoom: None,
            layout: Node::Pane(pane),
        }
    }
}

/// A pane, or two parts of a tab with a line between them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Node {
    Pane(Pane),
    Split(Box<Split>),
}

impl Node {
    /// Every pane below this node, a split's first side before its second.
    pub fn panes(&self) -> Vec<&Pane> {
        let mut panes = Vec::new();
        self.list(&mut panes);
        panes
    }

    fn list<'a>(&'a self, panes: &mut Vec<&'a Pane>) {
        match self {
            Node::Pane(pane) => panes.push(pane),
            Node::Split(split) => {
                split.first.list(panes);
                split.second.list(panes);
            }
        }
    }

    /// How many panes there are below this node.
    pub fn count(&self) -> usize {
        match self {
            Node::Pane(_) => 1,
            Node::Split(split) => split.first.count() + split.second.count(),
        }
    }
}

/// A line that divides what is within it in two.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Split {
    /// The way the line runs.
    pub axis: Axis,
    /// How much of the space the first side gets, in 65536ths. The second
    /// side gets the rest. Any number is read: what makes sense of it is
    /// for whoever has the splits.
    pub share: u32,
    /// The side above the line, or on the left of it.
    pub first: Node,
    /// The side below the line, or on the right of it.
    pub second: Node,
}

/// The way the line between the two sides of a split runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Axis {
    /// Down: one side is on the left of the line and the other on its
    /// right.
    Vertical,
    /// Across: one side is above the line and the other below it.
    Horizontal,
}

/// One pane: what ran in it, and where.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pane {
    pub program: Program,
    /// The directory it was in. `None` where it was in none that is known.
    pub directory: Option<PathBuf>,
}

/// What ran in a pane, as far as it can be said again.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Program {
    /// What new tabs open with.
    Default,
    /// The profile of that name, of the config file or of the shells that
    /// the machine has.
    Profile(String),
    /// A connection made on the spot, by what was typed to make it:
    /// `user@host:port`.
    Connect(String),
}

/// Where the window was, in the pixels of the screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Window {
    /// The size of the window without its border, as it was when it was
    /// not maximised.
    pub width: u32,
    pub height: u32,
    /// The window's top left corner, as it was when it was not maximised.
    pub position: Option<(i32, i32)>,
    /// The window filled the screen it was on, apart from the room that
    /// the system keeps.
    pub maximised: bool,
}
