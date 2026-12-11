//! A list that narrows as a user types, to choose one thing from by its
//! name. The command palette is one: every command there is, each with
//! what it does and the keys that run it, which is how a command is found
//! whose keys are forgotten or were never known. The list of the
//! recordings there are to play is another.
//!
//! Nothing here needs a window or a keymap, or knows what an entry stands
//! for. A [`Palette`] is given its entries as plain values and changes only
//! with what is typed and with the moves of its selection. It says which
//! entry is chosen by that entry's place among those it was given
//! ([`Palette::chosen`]); what choosing it comes to is its owner's
//! business.
//!
//! ```text
//!  > tab                                   what is typed
//!    new_tab       Open a new tab                         ctrl+t
//!  ▸ next_tab      Switch to the next tab                 g t
//!    close_tab     Close the tab and every pane in it     ctrl+w
//!    previous_tab  Switch to the previous tab             g T
//! ```
//!
//! Its parts, by what each one knows:
//!
//! - `rank`: how well what is typed is found in a text, in points, and at
//!   which of its characters.
//!
//! This file is which entries are listed and in what order, which of them
//! is selected, and which are on show in a list of so many rows.
//!
//! # The order of the list
//!
//! With nothing typed, every entry is listed, in the order the entries
//! were given in. Otherwise an entry is listed if what is typed is found in
//! its name or, failing that, in its description, the way `rank` finds
//! things: its characters in their order, case and blanks apart. The
//! entries found by their names come first, and those found only by their
//! descriptions after them. Within each, the better found come first, by
//! the points `rank` gives: a run of characters counts for most, then the
//! start of the name, then the start of a word in it. Of entries found
//! equally well the one with the shorter name comes first, and of those
//! with names of one length, the one that was given first.
//!
//! # Entries made of what is typed
//!
//! A palette can be given a lead: a function of what is typed that may make
//! entries of it, which are then the first of the list, in the order it
//! made them, the first selected, whatever else is listed. A list of
//! profiles has one that offers to connect to a host that was typed, and
//! another to keep it as a profile. The function is told how many entries
//! are listed besides, for what is typed that might be a name as well as an
//! address. The entries are not among those the palette was given: their
//! places, which [`Palette::chosen`] gives, are the number of those and
//! those after it.
//!
//! # The selection
//!
//! One entry of the list is selected, unless the list is empty. Whenever
//! what is typed changes, it is the first of the list again: the best
//! find, which is the one Enter should run when a user has typed enough to
//! see it there. It never stays on an entry further down, which would by
//! then be an entry the user has typed past.
//!
//! The list shows a number of rows at a time, which its owner sets. They
//! scroll by the least that keeps the selected entry among them, and they
//! are not left empty at the bottom while there are entries above.

mod rank;

use std::borrow::Cow;

use super::tabs::TAB_COLORS;
use crate::command::{Command, Direction};
use crate::render::Rgb;

/// How many characters can be typed. No name or description is as long,
/// and a search that looks through all of them for every key typed should
/// not be handed a pasted file.
const LONGEST: usize = 64;

/// One thing in the list: a command, or whatever else is chosen from one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    /// What it is listed and found as.
    pub name: Cow<'static, str>,
    /// What it is or does, in a line. It is found by this too.
    pub description: Cow<'static, str>,
    /// The key sequences that do without the list what choosing the entry
    /// does, each in the notation of bindings. None where no key does.
    pub keys: Vec<String>,
}

/// What makes entries of what is typed, and of how many entries are listed
/// besides, if there are any to make.
pub type Lead = fn(&str, usize) -> Vec<Entry>;

/// The entries of the command palette: one for every command there is, in
/// the order of [`Command::ALL`], so that the entry at a place is of the
/// command at that place there. Each has the keys that run its command
/// according to `bindings`, in the order they are in there. `bindings` is
/// what `Keymap::bindings` gives for a mode, or for several modes one after
/// another: keys that are in it more than once for a command are given
/// once.
pub fn entries(bindings: &[(String, Command)]) -> Vec<Entry> {
    let entry = |&command: &Command| Entry {
        name: command.name().into(),
        description: command.description().into(),
        keys: keys_of(command, bindings),
    };
    Command::ALL.iter().map(entry).collect()
}

/// The keys that run `command` according to `bindings`, in the order they
/// are in there, each once.
fn keys_of(command: Command, bindings: &[(String, Command)]) -> Vec<String> {
    let mut keys: Vec<String> = Vec::new();
    for (bound, _) in bindings.iter().filter(|(_, to)| *to == command) {
        if !keys.contains(bound) {
            keys.push(bound.clone());
        }
    }
    keys
}

/// What the menu of a tab lists, each by the name it is listed as, in the
/// order of the list, and the command that choosing it runs. The commands
/// act on the tab on show, which is the tab whose menu it is.
pub const TAB_MENU: &[(&str, Command)] = &[
    ("Rename tab", Command::RenameTab),
    ("Colour\u{2026}", Command::SetTabColor),
    ("Move left", Command::MoveTabLeft),
    ("Move right", Command::MoveTabRight),
    ("Pin or unpin tab", Command::TogglePinTab),
    ("Duplicate tab", Command::DuplicateTab),
    ("Save as profile", Command::SaveProfile),
    ("Copy current path", Command::CopyCurrentPath),
    ("Notify on activity", Command::ToggleNotifyOnActivity),
    ("Notify when done", Command::ToggleNotifyWhenDone),
    ("Move to new window", Command::MoveTabToNewWindow),
    ("Split right", Command::Split(Direction::Right)),
    ("Split down", Command::Split(Direction::Down)),
    ("Split left", Command::Split(Direction::Left)),
    ("Split up", Command::Split(Direction::Up)),
    ("Close tab", Command::CloseTab),
    ("Close other tabs", Command::CloseOtherTabs),
    ("Close tabs to the right", Command::CloseTabsToTheRight),
    ("Close tabs to the left", Command::CloseTabsToTheLeft),
];

/// The entries of the menu of a tab, in the order of [`TAB_MENU`], so that
/// the entry at a place is of the command at that place there. Each has what
/// its command does as its description, and the keys that run it according
/// to `bindings`, as for [`entries`].
pub fn tab_menu(bindings: &[(String, Command)]) -> Vec<Entry> {
    let entry = |&(name, command): &(&'static str, Command)| Entry {
        name: name.into(),
        description: command.description().into(),
        keys: keys_of(command, bindings),
    };
    TAB_MENU.iter().map(entry).collect()
}

/// The entries of the list of colours for a tab, none first and then each
/// of [`TAB_COLORS`], with the colour each stands for in the order of the
/// entries: `None` for the one that takes the colour away.
pub fn tab_colors() -> Vec<(Entry, Option<Rgb>)> {
    let none = Entry {
        name: "No colour".into(),
        description: "The tab is as the others are".into(),
        keys: Vec::new(),
    };
    let colored = TAB_COLORS.iter().map(|&(name, color)| {
        let Rgb(red, green, blue) = color;
        let entry = Entry {
            name: name.into(),
            description: format!("#{red:02x}{green:02x}{blue:02x}").into(),
            keys: Vec::new(),
        };
        (entry, Some(color))
    });
    std::iter::once((none, None)).chain(colored).collect()
}

/// A move of the selection through the list. None goes round from one end
/// of the list to the other: at an end, the selection stays.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    /// To the entry above.
    Up,
    /// To the entry below.
    Down,
    /// Up by a page: the rows on show less one, so that one entry stays
    /// in view to go on from.
    PageUp,
    /// Down by a page.
    PageDown,
    /// To the first entry of the list.
    First,
    /// To the last.
    Last,
}

/// One row of the list as it is to be drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Row<'a> {
    pub name: &'a str,
    /// Which characters of the name were found for what is typed, counted
    /// in characters from 0, in increasing order: the ones to pick out.
    /// None when nothing is typed or it was found in the description.
    pub name_hits: &'a [usize],
    pub description: &'a str,
    /// The same for the description. None unless what is typed was found
    /// there and not in the name.
    pub description_hits: &'a [usize],
    pub keys: &'a [String],
    /// This is the selected entry.
    pub selected: bool,
}

/// The state of an open palette.
#[derive(Clone, Debug)]
pub struct Palette {
    entries: Vec<Entry>,
    /// What makes the entries that lead the list, if any are made, and the
    /// entries it made for what is typed now.
    lead: Option<Lead>,
    led: Vec<Entry>,
    /// What is typed.
    query: String,
    /// The entries that are listed for what is typed, in the order of the
    /// list.
    listed: Vec<Listed>,
    /// The index in `listed` of the selected entry: always that of an
    /// entry while there is one, and 0 while there is none.
    selected: usize,
    /// The index in `listed` of the entry on the first row on show.
    top: usize,
    /// How many rows are on show.
    height: usize,
}

/// An entry as it is listed.
#[derive(Clone, Debug)]
struct Listed {
    /// Its index in `Palette::entries`, or the number of them and the place
    /// among those the lead made after that, for an entry that it made.
    entry: usize,
    /// What is typed was found in its name, and otherwise in its
    /// description.
    in_name: bool,
    /// The characters it was found at.
    hits: Vec<usize>,
}

impl Palette {
    /// A palette of `entries` with nothing typed, the first entry selected
    /// and `height` rows on show. [`entries`] makes the entries for the
    /// commands of the program. Entries of anything else are best given
    /// with the likeliest first: that is the one selected until something
    /// is typed.
    pub fn new(entries: Vec<Entry>, height: usize) -> Palette {
        Palette::made(entries, None, height)
    }

    /// As [`Palette::new`], with a lead that makes the first entries of the
    /// list of what is typed, if it makes any.
    pub fn with_lead(entries: Vec<Entry>, height: usize, lead: Lead) -> Palette {
        Palette::made(entries, Some(lead), height)
    }

    fn made(entries: Vec<Entry>, lead: Option<Lead>, height: usize) -> Palette {
        let mut palette = Palette {
            entries,
            lead,
            led: Vec::new(),
            query: String::new(),
            listed: Vec::new(),
            selected: 0,
            top: 0,
            height,
        };
        palette.list();
        palette
    }

    /// Adds `text` to what is typed, as a search prompt takes it: control
    /// characters are left out. The list is then the one for what is typed
    /// now, with its first entry selected.
    ///
    /// No more than `LONGEST` characters are taken. What is typed past
    /// that is dropped.
    pub fn type_text(&mut self, text: &str) {
        let room = LONGEST.saturating_sub(self.query.chars().count());
        let typed = text.chars().filter(|c| !c.is_control());
        self.query.extend(typed.take(room));
        self.list();
    }

    /// Takes away the last character typed, with the same effect on the
    /// list as typing has. Returns false if nothing was typed, having done
    /// nothing: an owner may take that for leaving the palette, the way a
    /// search prompt is left.
    pub fn backspace(&mut self) -> bool {
        let taken = self.query.pop().is_some();
        if taken {
            self.list();
        }
        taken
    }

    /// Moves the selection, and with it the rows on show if it would
    /// leave them. Does nothing while the list is empty.
    pub fn select(&mut self, step: Step) {
        let last = self.listed.len().saturating_sub(1);
        let page = self.height.saturating_sub(1).max(1);
        let selected = match step {
            Step::Up => self.selected.saturating_sub(1),
            Step::Down => self.selected.saturating_add(1),
            Step::PageUp => self.selected.saturating_sub(page),
            Step::PageDown => self.selected.saturating_add(page),
            Step::First => 0,
            Step::Last => last,
        };
        self.selected = selected.min(last);
        self.follow();
    }

    /// Selects the entry that stands at `place` among those the palette
    /// was made of, if the list has it, and puts it on show. This is for
    /// a list that is opened at the entry that is in use, as the entries
    /// are listed in the order they were given in until something is
    /// typed. Does nothing if the entry is not listed.
    pub fn select_entry(&mut self, place: usize) {
        if let Some(listed) = self.listed.iter().position(|listed| listed.entry == place) {
            self.selected = listed;
            self.follow();
        }
    }

    /// Sets how many rows of the list are on show, for when the window has
    /// another size. The selected entry stays selected and on show.
    pub fn set_height(&mut self, height: usize) {
        self.height = height;
        self.follow();
    }

    /// What is typed, as it was typed.
    pub fn query(&self) -> &str {
        &self.query
    }

    /// The rows on show, from the top: as many as the height that was
    /// set, or fewer if the list is shorter. With [`Palette::query`], this
    /// is all that drawing the palette has to know.
    pub fn rows(&self) -> impl Iterator<Item = Row<'_>> {
        let on_show = self.listed.iter().enumerate().skip(self.top);
        on_show.take(self.height).filter_map(|(index, listed)| {
            let entry = self.entry(listed.entry)?;
            let (name_hits, description_hits): (&[usize], &[usize]) = if listed.in_name {
                (&listed.hits, &[])
            } else {
                (&[], &listed.hits)
            };
            Some(Row {
                name: &entry.name,
                name_hits,
                description: &entry.description,
                description_hits,
                keys: &entry.keys,
                selected: index == self.selected,
            })
        })
    }

    /// Which entry is selected: its place among the entries the palette
    /// was made of, counted from 0. It is the one to act on when the user
    /// confirms. `None` if the list is empty, when there is nothing to
    /// confirm.
    pub fn chosen(&self) -> Option<usize> {
        let listed = self.listed.get(self.selected)?;
        Some(listed.entry)
    }

    /// Makes the list the one for what is typed, in the order the top of
    /// this file sets out, and selects its first entry.
    fn list(&mut self) {
        let query = rank::query(&self.query);
        // With each entry, what it is ordered by: where it was found, how
        // well, and the length of its name.
        let mut found = Vec::new();
        for (index, entry) in self.entries.iter().enumerate() {
            let in_name = rank::find(&query, &entry.name);
            let (in_name, at) = match in_name {
                Some(at) => (true, at),
                None => match rank::find(&query, &entry.description) {
                    Some(at) => (false, at),
                    None => continue,
                },
            };
            let order = (!in_name, u32::MAX - at.score, entry.name.chars().count());
            let listed = Listed {
                entry: index,
                in_name,
                hits: at.hits,
            };
            found.push((order, listed));
        }
        // With nothing typed all of that is the same for every entry but
        // the length of its name, which is then not to count either. The
        // sort leaves entries that are ordered alike as they were given.
        if !query.is_empty() {
            found.sort_by_key(|&(order, _)| order);
        }
        self.listed = found.into_iter().map(|(_, listed)| listed).collect();
        self.led = self
            .lead
            .map(|lead| lead(&self.query, self.listed.len()))
            .unwrap_or_default();
        let led = (0..self.led.len()).map(|place| Listed {
            entry: self.entries.len() + place,
            in_name: false,
            hits: Vec::new(),
        });
        self.listed.splice(0..0, led);
        self.selected = 0;
        self.top = 0;
    }

    /// The entry at a place among those listed: one of those the palette
    /// was given, or one that the lead made.
    fn entry(&self, place: usize) -> Option<&Entry> {
        // Only the lead's entries are listed past the end of the others.
        match place.checked_sub(self.entries.len()) {
            Some(made) => self.led.get(made),
            None => self.entries.get(place),
        }
    }

    /// Scrolls the rows on show by the least that has the selected entry
    /// among them and no row empty that an entry could fill.
    fn follow(&mut self) {
        // The entry on the first row is no later in the list than leaves
        // every row filled, and no earlier than has the selected entry on
        // the last row.
        let latest = self.listed.len().saturating_sub(self.height);
        let earliest = (self.selected + 1).saturating_sub(self.height);
        // Nor is it later than the selected entry, which is all that holds
        // when no row is on show.
        self.top = self.top.min(latest).max(earliest).min(self.selected);
    }
}

#[cfg(test)]
mod tests;
