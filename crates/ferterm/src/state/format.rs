//! The text of the file, and how it is written and read.
//!
//! One line says one thing, and a tab is a run of lines that starts with
//! `tab`. The first line says what the file is and which version of this
//! format it is in:
//!
//! ```text
//! ferterm-session 1
//! size 1280 800
//! position 100 50
//! maximised
//! active 1
//! tab
//! name "build & test"
//! color #0275d8
//! pinned
//! focus 1
//! zoom 1
//! split vertical 32768
//! pane default dir "C:\\Users\\ada\\project"
//! split horizontal 32768
//! pane profile "PowerShell"
//! pane connect "ada@example.com:2222"
//! tab
//! pane default
//! ```
//!
//! The panes of a tab are its splits and its panes, a split before the two
//! sides it divides and the first side before the second, so that the tree
//! reads off the lines without any of them naming another. `focus` and
//! `zoom` count the panes in that order from 0. What is in the lines
//! before the first `tab` is about the window and the row of tabs.
//!
//! # Several windows
//!
//! A line that says `window` ends the window that is being described and
//! starts the next one, which has lines of its own in the same way: its
//! size and position, which tab was shown, and its tabs. What comes before
//! the first such line is the first window, so a file of one window has
//! none, and is the same file that a program of one window wrote. A file of
//! more than one window says version 2:
//!
//! ```text
//! ferterm-session 2
//! size 1280 800
//! active 0
//! tab
//! pane default
//! window
//! size 900 600
//! position 200 80
//! active 0
//! tab
//! pane profile "PowerShell"
//! ```
//!
//! The windows are in the order they were opened in.
//!
//! # Reading
//!
//! A file is read as far as it is understood, and what is not is left out,
//! so that what was kept is never lost to something that was not:
//!
//! - A line that begins with a word this version does not know is skipped,
//!   which is what lets a file of a later version, with more lines, be read
//!   for what is in it that this version has.
//! - A line of a tab that is damaged, or a tab whose panes do not make a
//!   whole tree, leaves out that tab and no other.
//! - A pane of a kind this version does not know is a pane that runs the
//!   default, in its directory, so that the tab keeps its shape.
//! - A window that comes after as many as a program has open at once is
//!   left out.
//! - A number that is more than the window or the tab has room for is
//!   brought within it.
//! - A file that does not start with the first line, or not with a version
//!   of this format, is not read at all.
//!
//! Reading cannot fail: there are tabs in what is read, or none.

use std::fmt::Write;
use std::path::PathBuf;

use super::saved::{
    Axis, MAX_DEPTH, MAX_PANES, MAX_TABS, MAX_WINDOWS, Node, Pane, Program, Saved, Split, Tab,
    Window,
};
use super::text::{Token, quote, tokens};

/// What the first line starts with.
const MAGIC: &str = "ferterm-session";

/// The version of this format that a file of one window says, which is
/// what the first program that wrote one wrote.
const VERSION: u32 = 1;

/// The version that a file of several windows says.
const VERSION_OF_WINDOWS: u32 = 2;

/// The word of the line that starts the next window.
const WINDOW: &str = "window";

/// The text of the file for `windows`, in the order they are in. No window
/// at all is written as a window of no tab, which is a session too.
pub fn encode(windows: &[Saved]) -> String {
    let mut out = String::new();
    let version = if windows.len() > 1 {
        VERSION_OF_WINDOWS
    } else {
        VERSION
    };
    // Writing to a string cannot fail.
    let _ = writeln!(out, "{MAGIC} {version}");
    let none = [Saved::default()];
    let windows = if windows.is_empty() { &none } else { windows };
    for (place, saved) in windows.iter().enumerate() {
        if place > 0 {
            let _ = writeln!(out, "{WINDOW}");
        }
        encode_window(&mut out, saved);
    }
    out
}

fn encode_window(out: &mut String, saved: &Saved) {
    if let Some(window) = &saved.window {
        let _ = writeln!(out, "size {} {}", window.width, window.height);
        if let Some((x, y)) = window.position {
            let _ = writeln!(out, "position {x} {y}");
        }
        if window.maximised {
            out.push_str("maximised\n");
        }
    }
    let _ = writeln!(out, "active {}", saved.active);
    for tab in &saved.tabs {
        encode_tab(out, tab);
    }
}

fn encode_tab(out: &mut String, tab: &Tab) {
    out.push_str("tab\n");
    if let Some(name) = &tab.name {
        out.push_str("name ");
        quote(out, name);
        out.push('\n');
    }
    if let Some([red, green, blue]) = tab.color {
        let _ = writeln!(out, "color #{red:02x}{green:02x}{blue:02x}");
    }
    if tab.pinned {
        out.push_str("pinned\n");
    }
    let _ = writeln!(out, "focus {}", tab.focus);
    if let Some(zoom) = tab.zoom {
        let _ = writeln!(out, "zoom {zoom}");
    }
    encode_node(out, &tab.layout);
}

fn encode_node(out: &mut String, node: &Node) {
    match node {
        Node::Pane(pane) => encode_pane(out, pane),
        Node::Split(split) => {
            let axis = match split.axis {
                Axis::Vertical => "vertical",
                Axis::Horizontal => "horizontal",
            };
            let _ = writeln!(out, "split {axis} {}", split.share);
            encode_node(out, &split.first);
            encode_node(out, &split.second);
        }
    }
}

fn encode_pane(out: &mut String, pane: &Pane) {
    out.push_str("pane ");
    match &pane.program {
        Program::Default => out.push_str("default"),
        Program::Profile(name) => {
            out.push_str("profile ");
            quote(out, name);
        }
        Program::Connect(target) => {
            out.push_str("connect ");
            quote(out, target);
        }
    }
    // A directory that is not Unicode cannot be written as text, and is
    // left out: the pane starts where panes start.
    if let Some(directory) = pane.directory.as_ref().and_then(|path| path.to_str()) {
        out.push_str(" dir ");
        quote(out, directory);
    }
    out.push('\n');
}

/// What the text of a file says, a window after another, or `None` if it is
/// not a file of this format: see the module documentation for what is left
/// out. There is a window in what is read: one of no tab where the file has
/// none.
pub fn decode(text: &str) -> Option<Vec<Saved>> {
    // An editor may have put a byte order mark in front.
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut lines = text.lines().filter(|line| !line.trim().is_empty());
    let first = tokens(lines.next()?)?;
    match first.as_slice() {
        [Token::Word(MAGIC), Token::Word(version)] if version.parse::<u32>().is_ok_and(|v| v >= 1) => {}
        _ => return None,
    }

    let mut windows = Vec::new();
    let mut reading = Reading::default();
    for line in lines {
        if line.split_whitespace().next() == Some(WINDOW) {
            windows.push(std::mem::take(&mut reading).finish());
        } else {
            reading.line(line);
        }
    }
    windows.push(reading.finish());
    // A file that has more has had something other than this program write
    // it.
    windows.truncate(MAX_WINDOWS);
    Some(windows)
}

/// What has been read so far.
#[derive(Default)]
struct Reading {
    width: Option<u32>,
    height: Option<u32>,
    position: Option<(i32, i32)>,
    maximised: bool,
    /// Which of the tabs of the file was the one shown, counted over every
    /// `tab` line, whether it was kept or not.
    active: usize,
    /// The tabs that were whole, each with the place it had in the file.
    tabs: Vec<(usize, Tab)>,
    /// How many `tab` lines there have been.
    seen: usize,
    /// The tab that is being read, if one is.
    tab: Option<Building>,
}

/// A tab that has been read as far as its last line.
struct Building {
    /// Its place among the `tab` lines.
    place: usize,
    name: Option<String>,
    color: Option<[u8; 3]>,
    pinned: bool,
    focus: usize,
    zoom: Option<usize>,
    tree: Tree,
    /// A line of it was damaged, or what it says cannot be.
    damaged: bool,
}

impl Reading {
    fn line(&mut self, line: &str) {
        let Some(words) = tokens(line) else {
            // A line that cannot be read is no line of a tab that can.
            if let Some(tab) = &mut self.tab {
                tab.damaged = true;
            }
            return;
        };
        let Some(Token::Word(word)) = words.first() else {
            return;
        };
        let rest = &words[1..];
        match *word {
            "tab" => self.start_tab(),
            "size" => {
                if let [Some(width), Some(height)] = [0, 1].map(|at| number(rest, at)) {
                    (self.width, self.height) = (Some(width), Some(height));
                }
            }
            "position" => {
                if let [Some(x), Some(y)] = [0, 1].map(|at| number(rest, at)) {
                    self.position = Some((x, y));
                }
            }
            "maximised" => self.maximised = true,
            "active" => {
                if let Some(active) = number(rest, 0) {
                    self.active = active;
                }
            }
            _ => {
                if let Some(tab) = &mut self.tab {
                    tab.line(word, rest);
                }
            }
        }
    }

    fn start_tab(&mut self) {
        self.end_tab();
        self.tab = Some(Building {
            place: self.seen,
            name: None,
            color: None,
            pinned: false,
            focus: 0,
            zoom: None,
            tree: Tree::default(),
            damaged: false,
        });
        self.seen += 1;
    }

    /// Takes the tab that is being read, if there is one and it is whole.
    fn end_tab(&mut self) {
        let Some(building) = self.tab.take() else {
            return;
        };
        if self.tabs.len() >= MAX_TABS {
            return;
        }
        let place = building.place;
        if let Some(tab) = building.finish() {
            self.tabs.push((place, tab));
        }
    }

    fn finish(mut self) -> Saved {
        self.end_tab();
        // The tab that was shown, or the first that was kept after it, or
        // the last: a tab that was left out does not move the choice onto
        // one that was not shown.
        let active = self
            .tabs
            .iter()
            .position(|(place, _)| *place >= self.active)
            .unwrap_or(self.tabs.len().saturating_sub(1));
        let window = match (self.width, self.height) {
            (Some(width), Some(height)) if width > 0 && height > 0 => Some(Window {
                width,
                height,
                position: self.position,
                maximised: self.maximised,
            }),
            _ => None,
        };
        Saved {
            tabs: self.tabs.into_iter().map(|(_, tab)| tab).collect(),
            active,
            window,
        }
    }
}

impl Building {
    /// Reads the line that starts with `word` and goes on with `rest`.
    fn line(&mut self, word: &str, rest: &[Token<'_>]) {
        match word {
            "name" => self.name = rest.first().and_then(Token::text).map(str::to_owned),
            "color" => self.color = rest.first().and_then(Token::word).and_then(color),
            "pinned" => self.pinned = true,
            "focus" => self.focus = number(rest, 0).unwrap_or(0),
            "zoom" => self.zoom = number(rest, 0),
            "split" => self.split(rest),
            "pane" => self.pane(rest),
            // What a later version has.
            _ => {}
        }
    }

    fn split(&mut self, rest: &[Token<'_>]) {
        let axis = match rest.first().and_then(Token::word) {
            Some("vertical") => Some(Axis::Vertical),
            Some("horizontal") => Some(Axis::Horizontal),
            _ => None,
        };
        let made = match (axis, number(rest, 1)) {
            (Some(axis), Some(share)) => self.tree.split(axis, share),
            _ => false,
        };
        self.damaged |= !made;
    }

    fn pane(&mut self, rest: &[Token<'_>]) {
        let (program, after) = match rest {
            [Token::Word("default"), after @ ..] => (Program::Default, after),
            [Token::Word("profile"), Token::Text(name), after @ ..] => {
                (Program::Profile(name.clone()), after)
            }
            [Token::Word("connect"), Token::Text(target), after @ ..] => {
                (Program::Connect(target.clone()), after)
            }
            // A kind that a later version has, which is known to be one by
            // being a word: the pane is in the tab's shape all the same.
            [Token::Word(kind), after @ ..] if !matches!(*kind, "profile" | "connect") => {
                (Program::Default, after)
            }
            _ => {
                self.damaged = true;
                return;
            }
        };
        // The words after the kind are the pane's own, each a word and its
        // value, in any order. A word that is not known is skipped with its
        // value, if it has one.
        let mut directory = None;
        let mut after = after.iter();
        while let Some(token) = after.next() {
            if token.word() == Some("dir")
                && let Some(Token::Text(path)) = after.next()
            {
                directory = Some(PathBuf::from(path));
            }
        }
        self.damaged |= !self.tree.pane(Pane { program, directory });
    }

    /// The tab, if it is whole.
    fn finish(self) -> Option<Tab> {
        if self.damaged {
            return None;
        }
        let layout = self.tree.finish()?;
        let count = layout.count();
        Some(Tab {
            name: self.name,
            color: self.color,
            pinned: self.pinned,
            focus: if self.focus < count { self.focus } else { 0 },
            // A zoom is of one pane of several.
            zoom: self.zoom.filter(|&zoom| zoom < count && count > 1),
            layout,
        })
    }
}

/// The tree of a tab, built from its lines in the order they are in.
///
/// A split is open from its line until both its sides have been read. The
/// stack holds the splits that are open, the outermost first.
#[derive(Default)]
struct Tree {
    open: Vec<Open>,
    root: Option<Node>,
    panes: usize,
}

/// A split whose sides are being read.
struct Open {
    axis: Axis,
    share: u32,
    /// Its first side, once that has been read whole.
    first: Option<Node>,
}

impl Tree {
    /// Starts a split. False if there is no room in the tree for it, or
    /// the tree was whole already.
    fn split(&mut self, axis: Axis, share: u32) -> bool {
        if self.root.is_some() || self.open.len() >= MAX_DEPTH {
            return false;
        }
        self.open.push(Open {
            axis,
            share,
            first: None,
        });
        true
    }

    /// Adds a pane where the next one goes. False if there is no such
    /// place, or there are too many panes.
    fn pane(&mut self, pane: Pane) -> bool {
        if self.root.is_some() || self.panes >= MAX_PANES {
            return false;
        }
        self.panes += 1;
        let mut node = Node::Pane(pane);
        // A side that is whole goes to the split that is open, which is
        // whole itself when that was its second side.
        loop {
            match self.open.pop() {
                None => {
                    self.root = Some(node);
                    return true;
                }
                Some(Open {
                    axis,
                    share,
                    first: None,
                }) => {
                    self.open.push(Open {
                        axis,
                        share,
                        first: Some(node),
                    });
                    return true;
                }
                Some(Open {
                    axis,
                    share,
                    first: Some(first),
                }) => {
                    node = Node::Split(Box::new(Split {
                        axis,
                        share,
                        first,
                        second: node,
                    }));
                }
            }
        }
    }

    /// The tree, if every split has both its sides and there is one.
    fn finish(self) -> Option<Node> {
        if self.open.is_empty() { self.root } else { None }
    }
}

/// The number that is the word at `at` among `words`.
fn number<T: std::str::FromStr>(words: &[Token<'_>], at: usize) -> Option<T> {
    words.get(at)?.word()?.parse().ok()
}

/// The colour that `word` writes as `#rrggbb`.
fn color(word: &str) -> Option<[u8; 3]> {
    let digits = word.strip_prefix('#')?;
    if digits.len() != 6 || !digits.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    let part = |at: usize| u8::from_str_radix(&digits[at..at + 2], 16).ok();
    Some([part(0)?, part(2)?, part(4)?])
}
