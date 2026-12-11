//! What a window remembers about its tabs: for the next time the program
//! runs, and for a tab that is closed and is wanted again.
//!
//! Nothing here starts a shell, reads a file or looks at the clock. These
//! are the plain values and the rules that the session follows, each of
//! which is tested without a window or a shell:
//!
//! - A [`TabNote`] is a tab as the model of tabs describes it, and with it
//!   what each of its panes was started with. It is what a closed tab is
//!   kept as, and what a tab is made of when it is opened again.
//! - [`saved`] and [`Restored::new`] turn the notes of tabs into the
//!   description that the file holds (`state`) and back. What a pane ran is
//!   a [`Profile`] here and a name in the file, which is looked up again in
//!   the profiles there are when the file is read: that is the part that
//!   `Setup` does, by the function that [`Restored::new`] is given.
//! - A [`Remember`] is the state that goes with them while the session
//!   runs: the panes that are held back to be started when their tab is
//!   shown, the tabs that were closed, and when the file is next to be
//!   written.
//!
//! # What is remembered of a pane
//!
//! Where a pane was is the directory it said it was in, as far as it is a
//! folder of this machine, and what ran in it is its profile: by its name
//! when it has one, which is what finds it again in a config file that has
//! changed, and as what was typed when the pane was a connection made on the
//! spot. A pane that was started with no profile of its own, as with what a
//! new tab is opened with, is remembered as that.
//!
//! A pane that plays a recording is not remembered. What is left of its tab
//! is, where it was a part of a tab, and the tab is not at all when it was
//! all of it.
//!
//! # When the file is written
//!
//! Not on every key press. The things that change what is kept of the tabs
//! are few and say so ([`Remember::touch`]): a tab opened, closed, moved,
//! named or coloured, a pane divided, closed or zoomed or its line moved, a
//! shell that has changed directory. The first of them after the file was
//! written starts a delay of [`DELAY`], and the file is written when it is
//! over: a burst of changes is one write, and a program that is idle has
//! nothing due and wakes for nothing. What is written is compared with what
//! was last written, and an identical file is not written again.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use super::pane::PaneId;
use super::panes::FIRST_PANE;
use super::tabs::{Axis, Shape, TabShape};
use crate::profiles::{self, Profile, Run};
use crate::render::Rgb;
use crate::state;

/// How many tabs that were closed are kept to be opened again, the last to
/// be closed being the first to come back.
pub const CLOSED_TABS: usize = 10;

/// How long after the first change the file is written, so that the changes
/// of a few seconds are one write, and a person who is opening and moving
/// tabs does not have a file written for each.
pub const DELAY: Duration = Duration::from_secs(2);

/// What a pane is started with: where a tab that is opened again, or one
/// that has not been shown yet, finds its panes' shells.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Start {
    /// What to run, and in which directory. `None` is what new tabs run,
    /// which is for the pane's starter to say.
    pub profile: Option<Profile>,
    /// What to run in place of `profile` if that cannot be started: the
    /// default profile, in the same directory. `None` where there is
    /// nothing better than `profile` itself, and then the default is
    /// tried as the last resort.
    pub fallback: Option<Profile>,
}

impl Start {
    /// A start of `profile` and nothing to fall back to.
    pub fn of(profile: Option<Profile>) -> Start {
        Start {
            profile,
            fallback: None,
        }
    }
}

/// A tab, and what each of its panes was started with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TabNote {
    pub tab: TabShape,
    /// Every pane of the tab that can be started again. A pane that is not
    /// here plays a recording, and is not remembered.
    pub starts: HashMap<PaneId, Start>,
}

impl TabNote {
    /// The same tab with its panes numbered from `first` up, in the order
    /// that `Shape::panes` lists them. A tab that is opened again gets
    /// panes of its own, as the ids that it had are not for any pane that
    /// is opened since.
    pub fn renumbered(&self, first: u32) -> TabNote {
        let old = self.tab.shape.panes();
        let new = |pane: PaneId| {
            let place = old.iter().position(|&held| held == pane);
            // A pane that is not in the tab is nowhere in it: it keeps the
            // number that it has, which no pane of the tab has.
            place.map_or(pane, |place| PaneId(first + place as u32))
        };
        let starts = self
            .starts
            .iter()
            .map(|(&pane, start)| (new(pane), start.clone()))
            .collect();
        TabNote {
            tab: TabShape {
                shape: renumber(&self.tab.shape, &new),
                focused: new(self.tab.focused),
                zoomed: self.tab.zoomed.map(new),
                ..self.tab.clone()
            },
            starts,
        }
    }

    /// The tab without the panes that cannot be started again, which are
    /// those that have no start: a split that loses one side is its other
    /// side. `None` if no pane is left.
    ///
    /// The focus goes to the first pane left if its own is gone, and a zoom
    /// that is gone, or is of the only pane left, is none.
    pub fn pruned(self) -> Option<TabNote> {
        let shape = prune(&self.tab.shape, &self.starts)?;
        let panes = shape.panes();
        let focused = if panes.contains(&self.tab.focused) {
            self.tab.focused
        } else {
            panes[0]
        };
        let zoomed = self.tab.zoomed.filter(|zoomed| panes.len() > 1 && panes.contains(zoomed));
        Some(TabNote {
            tab: TabShape {
                shape,
                focused,
                zoomed,
                ..self.tab
            },
            starts: self.starts,
        })
    }

    /// The tab as the file holds it, or `None` if there is nothing of it to
    /// hold: no pane of it can be started again, or there are more panes or
    /// splits than the file can be read back with.
    fn saved(&self) -> Option<state::Tab> {
        let panes = self.tab.shape.panes();
        let kept: Vec<PaneId> = panes
            .into_iter()
            .filter(|pane| self.starts.contains_key(pane))
            .collect();
        if kept.is_empty() || kept.len() > state::MAX_PANES {
            return None;
        }
        let layout = self.node(&self.tab.shape, 0)?;
        let place = |wanted: PaneId| kept.iter().position(|&pane| pane == wanted);
        Some(state::Tab {
            name: self.tab.name.clone(),
            color: self.tab.color.map(|Rgb(red, green, blue)| [red, green, blue]),
            pinned: self.tab.pinned,
            focus: place(self.tab.focused).unwrap_or(0),
            // A zoom is of one pane of several.
            zoom: self
                .tab
                .zoomed
                .and_then(place)
                .filter(|_| kept.len() > 1),
            layout,
        })
    }

    /// The part of the tree below `shape` that is remembered, which is that
    /// of the panes that have a start: a split with one side that is
    /// not is the other side. `None` if there is nothing, or if it is
    /// nested deeper than the file is read back.
    fn node(&self, shape: &Shape, depth: usize) -> Option<state::Node> {
        match shape {
            Shape::Pane(pane) => {
                let start = self.starts.get(pane)?;
                Some(state::Node::Pane(saved_pane(start)))
            }
            // The file is read back with so many splits open at a time.
            Shape::Split { .. } if depth >= state::MAX_DEPTH => None,
            Shape::Split {
                axis,
                share,
                first,
                second,
            } => match (self.node(first, depth + 1), self.node(second, depth + 1)) {
                (Some(first), Some(second)) => Some(state::Node::Split(Box::new(state::Split {
                    axis: match axis {
                        Axis::Vertical => state::Axis::Vertical,
                        Axis::Horizontal => state::Axis::Horizontal,
                    },
                    share: *share,
                    first,
                    second,
                }))),
                (one, other) => one.or(other),
            },
        }
    }
}

/// `shape` of the panes that have a start.
fn prune(shape: &Shape, starts: &HashMap<PaneId, Start>) -> Option<Shape> {
    match shape {
        Shape::Pane(pane) => starts.contains_key(pane).then_some(Shape::Pane(*pane)),
        Shape::Split {
            axis,
            share,
            first,
            second,
        } => match (prune(first, starts), prune(second, starts)) {
            (Some(first), Some(second)) => Some(Shape::Split {
                axis: *axis,
                share: *share,
                first: Box::new(first),
                second: Box::new(second),
            }),
            (one, other) => one.or(other),
        },
    }
}

/// `shape` with every pane given the number that `new` gives it.
fn renumber(shape: &Shape, new: &impl Fn(PaneId) -> PaneId) -> Shape {
    match shape {
        Shape::Pane(pane) => Shape::Pane(new(*pane)),
        Shape::Split {
            axis,
            share,
            first,
            second,
        } => Shape::Split {
            axis: *axis,
            share: *share,
            first: Box::new(renumber(first, new)),
            second: Box::new(renumber(second, new)),
        },
    }
}

/// What the file holds of a pane that is started with `start`.
fn saved_pane(start: &Start) -> state::Pane {
    let Some(profile) = &start.profile else {
        return state::Pane {
            program: state::Program::Default,
            directory: None,
        };
    };
    let program = program_of(profile);
    // Where a connection is made from is no directory worth going back to,
    // and the one that its pane has is a path on the machine it is made to.
    let directory = match program {
        state::Program::Connect(_) => None,
        _ => profile.directory.clone(),
    };
    state::Pane { program, directory }
}

/// How the file names what `profile` runs: nothing, for what has no name;
/// what was typed to make a connection, when that makes the same one again;
/// and the profile's name otherwise.
fn program_of(profile: &Profile) -> state::Program {
    if profile.name.is_empty() {
        return state::Program::Default;
    }
    if let Some(typed) = typed_for(&profile.run) {
        // The profile that a connection made on the spot is.
        let mut plain = Profile::connection(profile.run.clone());
        plain.on_exit = profile.on_exit;
        plain.directory.clone_from(&profile.directory);
        let again = profiles::quick_connect(&typed).is_some_and(|quick| quick.run == profile.run);
        if plain == *profile && again {
            return state::Program::Connect(typed);
        }
    }
    state::Program::Profile(profile.name.clone())
}

/// What is typed in the list of profiles to make the connection that `run`
/// is: an SSH connection, a Telnet one or a serial port. `None` for a
/// program, which is not a connection.
fn typed_for(run: &Run) -> Option<String> {
    match run {
        Run::Program { .. } => None,
        Run::Ssh(ssh) => Some(ssh.target()),
        Run::Telnet(telnet) => Some(format!("telnet://{}", telnet.target())),
        Run::Serial(serial) => Some(format!("{}:{}", serial.target(), serial.settings.baud)),
    }
}

/// The file's account of tabs described by `notes`, of which the one at
/// `active` was shown, and of the window as `window` says. A tab of which
/// nothing can be remembered is left out of it, and the tab that was shown is
/// then the next one that is in it, or the last.
pub fn saved(notes: &[TabNote], active: usize, window: Option<state::Window>) -> state::Saved {
    let mut tabs = Vec::new();
    let mut shown = None;
    for (index, note) in notes.iter().enumerate() {
        if tabs.len() == state::MAX_TABS {
            break;
        }
        if let Some(tab) = note.saved() {
            if shown.is_none() && index >= active {
                shown = Some(tabs.len());
            }
            tabs.push(tab);
        }
    }
    let active = shown.unwrap_or(tabs.len().saturating_sub(1));
    state::Saved {
        tabs,
        active,
        window,
    }
}

/// The tabs of the last run, numbered and ready to be started in a session.
///
/// Every pane of every tab has an id here, and the id of the pane that the
/// window opens on, the one with the focus in the tab that was shown, is
/// the first ([`FIRST_PANE`](super::panes::FIRST_PANE)), which is the one
/// whose shell can be started before there is a window.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Restored {
    pub tabs: Vec<TabNote>,
    /// The tab that is shown.
    pub active: usize,
    /// Where the window was and how big, if the file says.
    pub window: Option<state::Window>,
}

impl Restored {
    /// The tabs that `saved` holds, each pane of which has what `resolve`
    /// makes of what the file says it ran. `None` if there are no tabs, as
    /// when the program was left by closing the last of them.
    pub fn new(
        saved: &state::Saved,
        mut resolve: impl FnMut(&state::Pane) -> Start,
    ) -> Option<Restored> {
        if saved.tabs.is_empty() {
            return None;
        }
        let active = saved.active.min(saved.tabs.len() - 1);
        // The tab that is shown is numbered first, and in it the pane with
        // the focus, so that the window has a first pane to open on.
        let order = std::iter::once(active).chain((0..saved.tabs.len()).filter(|&at| at != active));
        let mut numbers = vec![Vec::new(); saved.tabs.len()];
        let mut next = 0;
        for at in order {
            let tab = &saved.tabs[at];
            let focus = (at == active).then(|| focus_of(tab));
            numbers[at] = number_panes(tab.layout.count(), focus, &mut next);
        }
        let tabs = saved.tabs.iter().zip(&numbers).map(|(tab, numbers)| {
            let panes = tab.layout.panes();
            let starts = panes.into_iter().zip(numbers);
            let starts = starts.map(|(pane, &number)| (PaneId(number), resolve(pane)));
            let zoomed = tab.zoom.and_then(|zoom| numbers.get(zoom));
            TabNote {
                tab: TabShape {
                    shape: shape_of(&tab.layout, numbers, &mut 0),
                    focused: PaneId(numbers[focus_of(tab)]),
                    zoomed: zoomed.map(|&number| PaneId(number)),
                    name: tab.name.clone(),
                    color: tab.color.map(|[red, green, blue]| Rgb(red, green, blue)),
                    pinned: tab.pinned,
                },
                starts: starts.collect(),
            }
        });
        Some(Restored {
            tabs: tabs.collect(),
            active,
            window: saved.window,
        })
    }

    /// What starts the first pane, the one that the window opens on.
    pub fn first(&self) -> Option<&Start> {
        let shown = self.tabs.get(self.active)?;
        shown.starts.get(&FIRST_PANE)
    }

    /// Every pane of the tabs but the one that is shown, with what starts
    /// it: those that are not started until their tab is.
    pub fn hidden(&self) -> impl Iterator<Item = (PaneId, &Start)> {
        let others = self.tabs.iter().enumerate();
        let others = others.filter(|&(at, _)| at != self.active);
        others.flat_map(|(_, tab)| tab.starts.iter().map(|(&pane, start)| (pane, start)))
    }

    /// Every pane of the tab that is shown, with what starts it.
    pub fn shown(&self) -> impl Iterator<Item = (PaneId, &Start)> {
        let shown = self.tabs.get(self.active).into_iter();
        shown.flat_map(|tab| tab.starts.iter().map(|(&pane, start)| (pane, start)))
    }

    /// How many panes there are in all. They are numbered from 0 up, so
    /// that this is also one more than the number of the last.
    pub fn pane_count(&self) -> u32 {
        let count = self.tabs.iter().map(|tab| tab.starts.len());
        count.sum::<usize>() as u32
    }

    /// The same tabs with their panes numbered from `first` up, tab after
    /// tab, as a tab that is opened again is ([`TabNote::renumbered`]): for
    /// a window that is opened when others have panes with the numbers
    /// that these have, which are no more than 0 up.
    pub fn renumbered(&self, first: u32) -> Restored {
        let mut next = first;
        let mut tabs = Vec::with_capacity(self.tabs.len());
        for note in &self.tabs {
            let count = note.tab.shape.panes().len() as u32;
            tabs.push(note.renumbered(next));
            next += count;
        }
        Restored {
            tabs,
            active: self.active,
            window: self.window,
        }
    }

    /// The number that is one more than that of the last pane, which is
    /// where the numbers of panes that are started from now on begin.
    pub fn next_number(&self) -> u32 {
        let panes = self.tabs.iter().flat_map(|note| note.tab.shape.panes());
        panes.map(|pane| pane.0 + 1).max().unwrap_or(0)
    }
}

/// The place of the pane with the focus among the panes of `tab`.
fn focus_of(tab: &state::Tab) -> usize {
    tab.focus.min(tab.layout.count() - 1)
}

/// The numbers of the `count` panes of a tab, in the order the panes are
/// listed in, counted up from `next`, which is left at the next number to
/// give. The pane at `focus`, if there is one, is given the first number.
fn number_panes(count: usize, focus: Option<usize>, next: &mut u32) -> Vec<u32> {
    let mut numbers = vec![0; count];
    let mut give = |number: &mut u32| {
        *number = *next;
        *next += 1;
    };
    if let Some(focus) = focus {
        give(&mut numbers[focus]);
    }
    for (place, number) in numbers.iter_mut().enumerate() {
        if Some(place) != focus {
            give(number);
        }
    }
    numbers
}

/// The tree of `node` with its panes numbered from `numbers`, each in the
/// order that they are listed in. `at` counts the panes that have been taken
/// so far.
fn shape_of(node: &state::Node, numbers: &[u32], at: &mut usize) -> Shape {
    match node {
        state::Node::Pane(_) => {
            let pane = PaneId(numbers[*at]);
            *at += 1;
            Shape::Pane(pane)
        }
        state::Node::Split(split) => {
            let first = shape_of(&split.first, numbers, at);
            let second = shape_of(&split.second, numbers, at);
            Shape::Split {
                axis: match split.axis {
                    state::Axis::Vertical => Axis::Vertical,
                    state::Axis::Horizontal => Axis::Horizontal,
                },
                share: split.share,
                first: Box::new(first),
                second: Box::new(second),
            }
        }
    }
}

/// What a session keeps for the sake of the file and of the tabs that were
/// closed.
#[derive(Debug, Default)]
pub struct Remember {
    /// The panes that the model of tabs has and no shell has been started
    /// for yet, each with what starts it: those of tabs that have not been
    /// shown since the program started.
    held: HashMap<PaneId, Start>,
    /// The tabs that were closed, the last to be closed last, each with the
    /// place it had in the row.
    closed: Vec<(usize, TabNote)>,
    /// Whether the tabs are written down at all.
    writing: bool,
    /// When the first change since the last write was made. `None` while
    /// there is nothing to write.
    changed: Option<Instant>,
    /// What was last written, so that the same is not written again.
    written: Option<state::Saved>,
    /// What each pane's shell last said its directory was, as it said it, to
    /// see the change cheaply: the text is not looked into.
    said: HashMap<PaneId, String>,
}

impl Remember {
    /// Whether the tabs are written down from here on. Off, nothing is ever
    /// due. The tabs that are closed are kept either way.
    pub fn set_writing(&mut self, on: bool) {
        self.writing = on;
        if !on {
            self.changed = None;
        }
    }

    /// Whether the tabs are written down.
    pub fn is_writing(&self) -> bool {
        self.writing
    }

    /// Holds the pane `pane` back until its tab is shown, to be started
    /// with `start`.
    pub fn hold(&mut self, pane: PaneId, start: Start) {
        self.held.insert(pane, start);
    }

    /// What the pane is to be started with, if it is held back.
    pub fn held(&self, pane: PaneId) -> Option<&Start> {
        self.held.get(&pane)
    }

    /// Whether any pane is held back.
    pub fn is_holding(&self) -> bool {
        !self.held.is_empty()
    }

    /// Lets go of the pane `pane`, which is to be started now, and returns
    /// what it is started with.
    pub fn release(&mut self, pane: PaneId) -> Option<Start> {
        self.held.remove(&pane)
    }

    /// Notes that the pane is gone: nothing is held for it, and its
    /// directory is not looked at any more.
    pub fn forget(&mut self, pane: PaneId) {
        self.held.remove(&pane);
        self.said.remove(&pane);
    }

    /// Keeps the tab `note`, which was the `index`th of the row when it was
    /// closed, to be opened again. Only the last [`CLOSED_TABS`] are kept.
    pub fn bury(&mut self, index: usize, note: TabNote) {
        if self.closed.len() == CLOSED_TABS {
            self.closed.remove(0);
        }
        self.closed.push((index, note));
    }

    /// Takes the tab that was closed last, with the place it had.
    pub fn raise(&mut self) -> Option<(usize, TabNote)> {
        self.closed.pop()
    }

    /// How many closed tabs there are to open again.
    pub fn buried(&self) -> usize {
        self.closed.len()
    }

    /// Notes that something that the file holds has changed, at `now`. The
    /// first change since the file was written starts the wait for it to be
    /// written again, which later ones do not lengthen.
    pub fn touch(&mut self, now: Instant) {
        if self.writing && self.changed.is_none() {
            self.changed = Some(now);
        }
    }

    /// Notes what the shell of `pane` said its directory is, which is
    /// nothing if it has not said, and touches the file if that is not
    /// what it said last.
    pub fn saw_directory(&mut self, pane: PaneId, said: Option<&str>, now: Instant) {
        if !self.writing {
            return;
        }
        if self.said.get(&pane).map(String::as_str) == said {
            return;
        }
        match said {
            Some(directory) => {
                self.said.insert(pane, directory.to_owned());
            }
            None => {
                self.said.remove(&pane);
            }
        }
        self.touch(now);
    }

    /// When the file is next to be written, if there is something to write.
    pub fn due(&self) -> Option<Instant> {
        self.changed.map(|changed| changed + DELAY)
    }

    /// Whether the file is to be written at `now`.
    pub fn is_due(&self, now: Instant) -> bool {
        self.due().is_some_and(|due| due <= now)
    }

    /// Ends the wait: whatever changed is about to be looked at, whether or
    /// not it is written. Returns whether `saved` is other than what was
    /// last written.
    pub fn settle(&mut self, saved: &state::Saved) -> bool {
        self.changed = None;
        self.written.as_ref() != Some(saved)
    }

    /// Notes that `saved` has been written.
    pub fn wrote(&mut self, saved: state::Saved) {
        self.written = Some(saved);
    }
}

/// When the file is to be written because the windows that there are have
/// changed, and not what is in one of them: a window opened, or closed. The
/// file holds every window, so one that came or went is a change to it that
/// no window's own tabs say.
///
/// It waits as [`Remember`] does, for [`DELAY`] from the first change, so
/// that a window opened a moment after another does not have the file
/// written twice.
#[derive(Debug, Default)]
pub struct Roster {
    /// When the first change since the last write was made. `None` while
    /// there is nothing to write for.
    changed: Option<Instant>,
}

impl Roster {
    /// Notes that a window has come or gone, at `now`.
    pub fn touch(&mut self, now: Instant) {
        self.changed.get_or_insert(now);
    }

    /// When the file is next to be written for this, if there is a reason.
    pub fn due(&self) -> Option<Instant> {
        self.changed.map(|changed| changed + DELAY)
    }

    /// Whether the file is to be written at `now` for this.
    pub fn is_due(&self, now: Instant) -> bool {
        self.due().is_some_and(|due| due <= now)
    }

    /// Whether there is a reason, due or not.
    pub fn is_changed(&self) -> bool {
        self.changed.is_some()
    }

    /// Ends the wait: the file is about to be looked at, whether or not it
    /// is written.
    pub fn settle(&mut self) {
        self.changed = None;
    }
}

#[cfg(test)]
mod tests;
