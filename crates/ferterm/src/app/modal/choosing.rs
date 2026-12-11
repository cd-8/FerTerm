//! A list to choose from in a pane, filtered by typing: the keys that work
//! it, and how it is laid out in the cells the pane has.
//!
//! ```text
//! :tab▏
//!  new_tab                ctrl+t              Open a new tab
//!  next_tab               g t                 Switch to the next tab
//!  close_tab              ctrl+w              Close the tab and every pane…
//!  previous_tab           g T                 Switch to the previous tab
//! ```
//!
//! There are four such lists, which differ in what they hold and in what
//! choosing from them comes to, and in nothing else:
//!
//! - the command palette, above: every command, and the chosen one is run;
//! - the recordings there are to play, the newest first, each with its size
//!   and its age, of which the chosen one is played;
//! - the colour schemes, each with whether it is dark or light, of which
//!   the chosen one is kept. The scheme that is selected is also the one
//!   the window is shown in meanwhile ([`Modal::preview`]), which the list
//!   itself does not draw;
//! - the profiles there are to open a tab with, those of the config file
//!   first and then the shells of the machine, each with what it runs, of
//!   which the chosen one is started in a new tab. What is typed that reads
//!   as `[user@]host[:port]` or as an `ssh://` address is a connection as
//!   well: the list then has "Connect to user@host:port" first, selected,
//!   and Enter opens a tab that connects there.
//!
//! What follows is said of the palette, and holds for all.
//!
//! # The keys
//!
//! - A character is typed: the list is then the commands that what is
//!   typed is found in, the best find first and selected. Text that comes
//!   otherwise than as a key press, as from an input method, is typed
//!   likewise.
//! - Backspace takes the last character back, and closes the palette when
//!   there is none to take back, as it closes the prompt of a search.
//! - Up and Down move the selection by an entry, as do `ctrl+p` and
//!   `ctrl+n`, and `ctrl+k` and `ctrl+j`, for hands that stay on the
//!   letters. PageUp and PageDown move it by a page of the list, and Home
//!   and End to its first entry and its last. There is no cursor in what
//!   is typed for those two to move instead.
//! - Enter closes the palette and has the selected command run. With
//!   nothing listed it does nothing, and what is typed can be put right.
//! - Escape closes the palette.
//! - Any other key or chord does nothing. No binding is looked up: what
//!   opened the palette is a key like any other while it is open.
//!
//! # Which keys a row shows
//!
//! Those the command has in the mode the palette was opened from: the keys
//! that would have run it there, which is exactly what Enter does. Keys of
//! another mode would be put beside a command that they do not run where
//! the user is: `v` starts a selection in normal mode, ends it in visual
//! mode and is typed to the shell in insert mode. The price is that most
//! rows have no keys when the palette is opened from insert mode, which
//! binds very little. Opened from normal mode it shows the keys of that
//! mode.
//!
//! # Where it is, and what it is cut down to
//!
//! What is typed is on the top row of the pane, after a `:`, with the
//! cursor. The list is on the rows below it: `MOST_ROWS` of them or as
//! many as the pane has left, with the rest of the list reached by moving
//! the selection. A pane of one row shows what is typed and no list, in
//! which Enter still runs the best find.
//!
//! A row is the command's name, its keys and what it does, in columns that
//! are wide enough for every command, so that nothing moves sideways as
//! the list changes. In a pane too narrow for all of it, the row loses
//! from its end: first the description is cut short, with an ellipsis,
//! then it goes, then the same becomes of the keys, and at last the name
//! is cut short. A column with fewer than `LEAST` cells left for it is
//! left out, since an ellipsis by itself says nothing.
//!
//! The characters that what is typed was found at are set apart, in the
//! name or else in the description, and the selected row is, as a whole.

use ferterm_core::{Attrs, Cell, Key, Mods, Size, Terminal};

use super::super::attention::Watch;
use super::super::frame::{Highlight, HighlightKind, Overlay};
use super::super::keys::CHORD;
use super::super::line::Line;
use super::super::palette::{self, Entry, Lead, Palette, Row, Step};
use super::super::recordings::Found;
use super::{Modal, Outcome};
use crate::command::Command;
use crate::config::{Scheme, schemes};
use crate::profiles::{Profile, Run, quick_connect};

/// How many rows of the list are on show at most. Enough to choose among
/// at a glance, and few enough to leave most of a window as it is.
const MOST_ROWS: u16 = 10;

/// What is typed follows this. For the palette it is the key that opens it
/// in normal mode.
const COMMAND_SIGN: &str = ":";
const RECORDING_SIGN: &str = "play: ";
const SCHEME_SIGN: &str = "scheme: ";
const PROFILE_SIGN: &str = "profile: ";
const SWITCH_SIGN: &str = "switch to: ";
const COLOR_SIGN: &str = "colour: ";
const TAB_SIGN: &str = "tab: ";
const EDIT_SIGN: &str = "edit profile: ";
const DELETE_SIGN: &str = "delete profile: ";

/// What stands before the name of an entry that is a switch, where it is on
/// and where it is off.
const TICKED: &str = "[x]";
const UNTICKED: &str = "[ ]";

/// How many cells are left blank before a row of the list, and between
/// two of its columns.
pub(super) const INSET: u16 = 1;
pub(super) const GAP: u16 = 2;

/// The fewest cells a column is shown in.
pub(super) const LEAST: u16 = 4;

/// The widest the column of names gets, which no command's name is: the
/// name of a file can be any length, and is cut short past this.
const NAME_MOST: u16 = 40;

/// The widest the column of keys gets. A command with more keys than fit
/// shows the first of them, each whole: `ctrl+shift+t, ctrl+shift+e` shows
/// as `ctrl+shift+t`, which is no less to press and is not cut short in
/// the middle of a chord.
const KEYS_MOST: u16 = 24;

/// What goes between two key sequences of one command. A sequence has
/// blanks in it, so a blank alone would not part them.
const BETWEEN_KEYS: &str = ", ";

/// What the list says when nothing is found for what is typed.
const NO_COMMAND: &str = "no command is called that or does that";
const NO_RECORDING: &str = "no recording is called that";
const NO_SCHEME: &str = "no colour scheme is called that";
const NO_PROFILE: &str = "no profile is called that, and it is no place to connect to";
const NO_PROFILE_NAMED: &str = "no profile is called that";
const NO_COLOR: &str = "no colour is called that";
const NO_TAB_THING: &str = "nothing to do to a tab is called that or does that";

/// What is said beside the entry that connects to what was typed, for each
/// kind of connection.
const CONNECTING_SSH: &str = "Open a tab that runs ssh";
const CONNECTING_TELNET: &str = "Open a tab with a Telnet connection";
const CONNECTING_SERIAL: &str = "Open a tab on the serial port";
const SWITCHING_SSH: &str = "Run ssh in this pane";
const SWITCHING_TELNET: &str = "Make a Telnet connection in this pane";
const SWITCHING_SERIAL: &str = "Open the serial port in this pane";

/// What is said beside the entry that keeps what was typed as a profile.
const SAVING: &str = "Fill in a form";

/// The entry at the end of a list of profiles that opens the form of a new
/// one, and what is said beside it.
const NEW_PROFILE: &str = "New profile";
const NEW_PROFILE_ABOUT: &str = "Fill in a form";

/// The fewest cells the names take in a list that has entries to connect and
/// to save: "Save" and a place to connect to, of a usual length, "as a
/// profile".
const CONNECT_NAME: u16 = 36;

/// What sets one list of profiles apart from another: what stands before
/// what is typed, what choosing a profile comes to, and how a place that is
/// typed is offered and chosen. The function that chooses is told which of
/// the entries made of what is typed was chosen, from 0.
struct Ways {
    sign: &'static str,
    pick: fn(Box<Profile>) -> Outcome,
    lead: Lead,
    led: fn(&str, usize) -> Option<Outcome>,
}

/// What the keys that work on the profile selected come to, for an entry
/// that is a profile.
#[derive(Clone, Debug)]
struct Works {
    /// What `ctrl+e` does: the form of the profile.
    edit: Outcome,
    /// What `shift+Delete` does: asks whether to delete it.
    delete: Outcome,
}

/// What sets apart the characters that what is typed was found at.
const FOUND: Attrs = Attrs::BOLD.union(Attrs::UNDERLINE);

/// A list to choose from as it is open over one pane.
pub struct Choosing {
    palette: Palette,
    /// What choosing each entry comes to, by the entry's place among those
    /// the palette was made of.
    picks: Vec<Outcome>,
    /// What choosing the entries that the palette makes of what is typed
    /// comes to, if it makes any, given what is typed and which of them it
    /// is. They are a connection, and keeping it as a profile.
    led: Option<fn(&str, usize) -> Option<Outcome>>,
    /// What the keys that work on the selected profile come to, by the
    /// place of the entry among those the palette was made of: none for
    /// an entry that is no profile of the list, and no entry at all for
    /// the lists that are not of profiles to open a tab with or to switch
    /// to.
    works: Vec<Option<Works>>,
    /// What stands before what is typed, and what the list says when it
    /// lists nothing.
    sign: &'static str,
    nothing: &'static str,
    /// How many cells the columns of names and of keys take: as many as
    /// the longest of either among all the entries.
    name_width: u16,
    keys_width: u16,
    /// Working memory for laying a row out in cells.
    line: Line,
    row: Vec<Cell>,
    text: String,
}

impl Choosing {
    /// Opens the command palette over `terminal`, with every command and
    /// the keys it has according to `bindings`, which is what
    /// `Keymap::bindings` gives for the mode the palette is opened from.
    /// Choosing a command has it run.
    pub fn commands(bindings: &[(String, Command)], terminal: &Terminal) -> Choosing {
        let entries = palette::entries(bindings);
        // An entry is of the command at its place among all of them.
        let picks = Command::ALL.iter().map(|&command| Outcome::Run(command));
        Choosing::of(COMMAND_SIGN, NO_COMMAND, entries, picks.collect(), terminal)
    }

    /// Opens the list of `recordings` over `terminal`, in the order they
    /// are given in, each by the name of its file, with what there is to
    /// say about it beside that. Choosing one has it played.
    pub fn recordings(recordings: Vec<Found>, terminal: &Terminal) -> Choosing {
        let listed = recordings.into_iter().map(|recording| {
            let entry = Entry {
                name: recording.name.into(),
                description: recording.about.into(),
                keys: Vec::new(),
            };
            (entry, Outcome::Play(recording.file))
        });
        let (entries, picks) = listed.unzip();
        Choosing::of(RECORDING_SIGN, NO_RECORDING, entries, picks, terminal)
    }

    /// Opens the list of the colour schemes there are over `terminal`, in
    /// the order of [`schemes::ALL`], with `current` selected: it is the
    /// one in use, which is said beside it. Choosing one has it kept.
    pub fn schemes(current: &Scheme, terminal: &Terminal) -> Choosing {
        let entry = |scheme: &Scheme| {
            let in_use = std::ptr::eq(scheme, current);
            let description = match (scheme.is_dark(), in_use) {
                (true, false) => "dark",
                (true, true) => "dark, in use",
                (false, false) => "light",
                (false, true) => "light, in use",
            };
            Entry {
                name: scheme.name.into(),
                description: description.into(),
                keys: Vec::new(),
            }
        };
        let entries = schemes::ALL.iter().map(entry).collect();
        let picks = schemes::ALL.iter().map(Outcome::Scheme).collect();
        let mut choosing = Choosing::of(SCHEME_SIGN, NO_SCHEME, entries, picks, terminal);
        let place = schemes::ALL
            .iter()
            .position(|scheme| std::ptr::eq(scheme, current));
        if let Some(place) = place {
            choosing.palette.select_entry(place);
        }
        choosing
    }

    /// Opens the list of `profiles` over `terminal`, in the order they are
    /// given in, each with what it runs beside its name. Choosing one has
    /// a tab opened with it. What is typed that is a place to connect to is
    /// listed first, as a connection to open a tab with.
    pub fn profiles(profiles: &[Profile], terminal: &Terminal) -> Choosing {
        let ways = Ways {
            sign: PROFILE_SIGN,
            pick: Outcome::Launch,
            lead: connecting,
            led: connect,
        };
        Choosing::listing(profiles, ways, terminal)
    }

    /// Opens the same list as [`Choosing::profiles`] over `terminal`, to
    /// choose what the pane it is over runs: choosing a profile, or a place
    /// that is typed, has it run in that pane, in place of what is there.
    pub fn switching(profiles: &[Profile], terminal: &Terminal) -> Choosing {
        let ways = Ways {
            sign: SWITCH_SIGN,
            pick: Outcome::Switch,
            lead: connecting_here,
            led: connect_here,
        };
        Choosing::listing(profiles, ways, terminal)
    }

    /// A list of `profiles` that goes `ways`, with an entry at its end that
    /// opens the form of a new profile. `ctrl+e` edits the profile that is
    /// selected, and `shift+Delete` asks whether to delete it.
    fn listing(profiles: &[Profile], ways: Ways, terminal: &Terminal) -> Choosing {
        let mut entries: Vec<Entry> = profiles.iter().map(profile_entry).collect();
        let mut picks: Vec<Outcome> = profiles
            .iter()
            .map(|profile| (ways.pick)(Box::new(profile.clone())))
            .collect();
        let mut works: Vec<Option<Works>> = profiles
            .iter()
            .map(|profile| {
                Some(Works {
                    edit: Outcome::EditProfile(Box::new(profile.clone())),
                    delete: Outcome::AskDeleteProfile(profile.name.clone()),
                })
            })
            .collect();
        let new = Entry {
            name: NEW_PROFILE.into(),
            description: NEW_PROFILE_ABOUT.into(),
            keys: Vec::new(),
        };
        entries.push(new);
        picks.push(Outcome::NewProfile);
        works.push(None);
        let mut choosing = Choosing::made(
            ways.sign,
            NO_PROFILE,
            entries,
            picks,
            Some(ways.lead),
            terminal,
        );
        choosing.led = Some(ways.led);
        choosing.works = works;
        choosing.name_width = choosing.name_width.max(CONNECT_NAME);
        choosing
    }

    /// Opens the list of `profiles` over `terminal` to choose the one to
    /// change, in the order they are given in. Choosing one has the form of
    /// it opened: the form decides whether that changes a profile of the
    /// config file or makes a new one of a shell that was found.
    pub fn editing(profiles: &[Profile], terminal: &Terminal) -> Choosing {
        let picks = |profile: &Profile| Outcome::EditProfile(Box::new(profile.clone()));
        Choosing::of_profiles(EDIT_SIGN, profiles, picks, terminal)
    }

    /// Opens the list of `profiles` over `terminal` to choose the one to
    /// delete, in the order they are given in. Choosing one has it asked
    /// whether to delete it.
    pub fn deleting(profiles: &[Profile], terminal: &Terminal) -> Choosing {
        let picks = |profile: &Profile| Outcome::AskDeleteProfile(profile.name.clone());
        Choosing::of_profiles(DELETE_SIGN, profiles, picks, terminal)
    }

    /// A list of `profiles` with nothing made of what is typed, where
    /// choosing one comes to what `pick` says of it.
    fn of_profiles(
        sign: &'static str,
        profiles: &[Profile],
        pick: fn(&Profile) -> Outcome,
        terminal: &Terminal,
    ) -> Choosing {
        let entries = profiles.iter().map(profile_entry).collect();
        let picks = profiles.iter().map(pick).collect();
        Choosing::of(sign, NO_PROFILE_NAMED, entries, picks, terminal)
    }

    /// Opens the list of the colours a tab can have over `terminal`, with
    /// none the first. Choosing one gives the tab on show that colour.
    pub fn tab_colors(terminal: &Terminal) -> Choosing {
        let (entries, colors): (Vec<_>, Vec<_>) = palette::tab_colors().into_iter().unzip();
        let picks = colors.into_iter().map(Outcome::TabColor).collect();
        Choosing::of(COLOR_SIGN, NO_COLOR, entries, picks, terminal)
    }

    /// Opens the menu of the tab on show over `terminal`, with the keys
    /// that `bindings` gives what it lists. Choosing an entry has its command
    /// run. The two entries that turn something on or off for the tab are
    /// listed with a box that is ticked where it is on, as `watch` has it.
    pub fn tab_menu(bindings: &[(String, Command)], watch: Watch, terminal: &Terminal) -> Choosing {
        let mut entries = palette::tab_menu(bindings);
        let switches = palette::TAB_MENU.iter().zip(&mut entries);
        for (&(_, command), entry) in switches {
            let on = match command {
                Command::ToggleNotifyOnActivity => watch.on_activity(),
                Command::ToggleNotifyWhenDone => watch.when_done(),
                _ => continue,
            };
            let tick = if on { TICKED } else { UNTICKED };
            entry.name = format!("{tick} {}", entry.name).into();
        }
        let picks = palette::TAB_MENU
            .iter()
            .map(|&(_, command)| Outcome::Run(command));
        Choosing::of(TAB_SIGN, NO_TAB_THING, entries, picks.collect(), terminal)
    }

    /// A list of `entries` over `terminal`, where choosing the entry at a
    /// place comes to what `picks` has at that place.
    fn of(
        sign: &'static str,
        nothing: &'static str,
        entries: Vec<Entry>,
        picks: Vec<Outcome>,
        terminal: &Terminal,
    ) -> Choosing {
        Choosing::made(sign, nothing, entries, picks, None, terminal)
    }

    /// As [`Choosing::of`], with a lead that makes an entry of what is
    /// typed, if there is one.
    fn made(
        sign: &'static str,
        nothing: &'static str,
        entries: Vec<Entry>,
        picks: Vec<Outcome>,
        lead: Option<Lead>,
        terminal: &Terminal,
    ) -> Choosing {
        debug_assert_eq!(entries.len(), picks.len());
        // In characters, which for names and for nearly all keys is cells.
        let name = |entry: &Entry| entry.name.chars().count();
        let keys = |entry: &Entry| {
            let between = BETWEEN_KEYS.len() * entry.keys.len().saturating_sub(1);
            let keys = entry.keys.iter().map(|keys| keys.chars().count());
            keys.sum::<usize>() + between
        };
        let widest =
            |width: Option<usize>| width.map_or(0, |width| width.min(usize::from(u16::MAX)) as u16);
        let entries: Vec<Entry> = entries.into_iter().map(fit_keys).collect();
        let name_width = widest(entries.iter().map(name).max()).min(NAME_MOST);
        let keys_width = widest(entries.iter().map(keys).max()).min(KEYS_MOST);
        let height = rows_for(terminal);
        Choosing {
            picks,
            led: None,
            works: Vec::new(),
            sign,
            nothing,
            name_width,
            keys_width,
            palette: match lead {
                Some(lead) => Palette::with_lead(entries, height, lead),
                None => Palette::new(entries, height),
            },
            line: Line::new(),
            row: Vec::new(),
            text: String::new(),
        }
    }

    /// What a key that works on the selected profile comes to, as `pick`
    /// takes it of what the keys come to for that profile. Nothing where
    /// the list is not of profiles, where no entry is selected, or the
    /// selected one is not a profile.
    fn work(&self, pick: fn(&Works) -> &Outcome) -> Outcome {
        let works = self
            .palette
            .chosen()
            .and_then(|place| self.works.get(place))
            .and_then(Option::as_ref);
        works.map_or(Outcome::Stay, |works| pick(works).clone())
    }
}

impl Modal for Choosing {
    fn key(&mut self, key: Key, mods: Mods) -> Outcome {
        let step = match key {
            Key::Char(c) if !mods.intersects(CHORD) => {
                self.palette.type_text(c.encode_utf8(&mut [0; 4]));
                return Outcome::Stay;
            }
            Key::Backspace if self.palette.backspace() => return Outcome::Stay,
            Key::Backspace | Key::Escape => return Outcome::Leave,
            Key::Enter => {
                let chosen = self.palette.chosen();
                let pick = chosen.and_then(|place| match self.picks.get(place) {
                    Some(pick) => Some(pick.clone()),
                    // Past the entries that were given: the ones that were
                    // made of what is typed.
                    None => {
                        let made = place - self.picks.len();
                        self.led.and_then(|led| led(self.palette.query(), made))
                    }
                });
                return pick.unwrap_or(Outcome::Stay);
            }
            Key::Up => Step::Up,
            Key::Down => Step::Down,
            Key::PageUp => Step::PageUp,
            Key::PageDown => Step::PageDown,
            Key::Home => Step::First,
            Key::End => Step::Last,
            Key::Char('p' | 'k') if mods == Mods::CTRL => Step::Up,
            Key::Char('n' | 'j') if mods == Mods::CTRL => Step::Down,
            Key::Char('e') if mods == Mods::CTRL => return self.work(|works| &works.edit),
            Key::Delete if mods == Mods::SHIFT => return self.work(|works| &works.delete),
            _ => return Outcome::Stay,
        };
        self.palette.select(step);
        Outcome::Stay
    }

    fn text(&mut self, text: &str) {
        self.palette.type_text(text);
    }

    fn takes_text(&self) -> bool {
        true
    }

    fn terminal_changed(&mut self, terminal: &Terminal) -> Outcome {
        self.palette.set_height(rows_for(terminal));
        Outcome::Stay
    }

    fn preview(&self) -> Option<&'static Scheme> {
        let chosen = self.palette.chosen()?;
        match self.picks.get(chosen)? {
            Outcome::Scheme(scheme) => Some(scheme),
            _ => None,
        }
    }

    fn overlay(&mut self, terminal: &Terminal, overlay: &mut Overlay) {
        let Size { cols, rows } = terminal.size();
        let Choosing {
            palette,
            line,
            row: cells,
            text,
            sign,
            nothing,
            ..
        } = self;
        let columns = Columns::of(cols, self.name_width, self.keys_width);
        let mut show = |row: u16, cells: &[Cell], kind| {
            overlay.patches.add(0, row, cells);
            let cols = 0..=cols - 1;
            overlay.highlights.push(Highlight { row, cols, kind });
        };

        // What is typed, with its end and the cursor in view.
        text.clear();
        text.push_str(sign);
        text.push_str(palette.query());
        let (typed, cursor) = line.end(text, cols);
        show(0, typed, HighlightKind::Listed);
        overlay.cursor = Some((cursor, 0));

        let mut below = 1..rows;
        for (entry, row) in palette.rows().zip(below.by_ref()) {
            columns.lay_out(&entry, line, text, cells);
            let kind = if entry.selected {
                HighlightKind::Chosen
            } else {
                HighlightKind::Listed
            };
            show(row, cells, kind);
        }
        // Not one row of the list, in a pane that has a row for it.
        if let Some(row) = below.next().filter(|&row| row == 1) {
            cells.clear();
            cells.resize(usize::from(INSET.min(cols)), Cell::default());
            put(
                cells,
                line,
                nothing,
                &[],
                cols - cells.len() as u16,
                Attrs::DIM,
            );
            show(row, cells, HighlightKind::Listed);
        }
    }
}

/// `entry` with as many of its keys as fit in the column of keys, from the
/// first on, and the first in any case.
fn fit_keys(mut entry: Entry) -> Entry {
    let mut width = 0;
    let mut fit = 0;
    for (index, keys) in entry.keys.iter().enumerate() {
        let between = if index > 0 { BETWEEN_KEYS.len() } else { 0 };
        width += between + keys.chars().count();
        if index > 0 && width > usize::from(KEYS_MOST) {
            break;
        }
        fit = index + 1;
    }
    entry.keys.truncate(fit);
    entry
}

/// The entry of `profile` as a list of profiles has it: its name, with its
/// group before it, and what it runs.
fn profile_entry(profile: &Profile) -> Entry {
    Entry {
        name: profile.listed_as().into(),
        description: profile.describe().into(),
        keys: Vec::new(),
    }
}

/// The entries that offer to connect to what is typed, and to keep it as a
/// profile, if that is a place to connect to: by SSH, by Telnet or by a
/// serial port. A host that is no more than a word is one only where nothing
/// is listed for it: it is as likely to be the start of a profile's name.
fn connecting(typed: &str, listed: usize) -> Vec<Entry> {
    connection_entries(
        typed,
        listed,
        [CONNECTING_SSH, CONNECTING_TELNET, CONNECTING_SERIAL],
    )
}

/// What [`connecting`] makes of what is typed, for a list that chooses what a
/// pane runs: the entry says what it does to the pane, and not to a tab.
fn connecting_here(typed: &str, listed: usize) -> Vec<Entry> {
    let said = [SWITCHING_SSH, SWITCHING_TELNET, SWITCHING_SERIAL];
    connection_entries(typed, listed, said)
}

/// The entries of what is typed, if it is a place to connect to: the one that
/// connects, with what is said beside it for an SSH connection, a Telnet
/// connection and a serial port, in this order, and the one that keeps it as
/// a profile.
fn connection_entries(typed: &str, listed: usize, said: [&'static str; 3]) -> Vec<Entry> {
    let Some(quick) = quick_connect(typed) else {
        return Vec::new();
    };
    if quick.bare && listed > 0 {
        return Vec::new();
    }
    let description = match quick.run {
        Run::Ssh(_) => said[0],
        Run::Telnet(_) => said[1],
        Run::Serial(_) => said[2],
        Run::Program { .. } => return Vec::new(),
    };
    let target = quick.run.target();
    vec![
        Entry {
            name: format!("Connect to {target}").into(),
            description: description.into(),
            keys: Vec::new(),
        },
        Entry {
            name: format!("Save {target} as a profile").into(),
            description: SAVING.into(),
            keys: Vec::new(),
        },
    ]
}

/// What choosing the entries of [`connecting`] comes to: the first has a
/// tab opened that connects, and the second has the form of a profile of it.
fn connect(typed: &str, which: usize) -> Option<Outcome> {
    let run = quick_connect(typed)?.run;
    Some(match which {
        0 => Outcome::Connect(run),
        _ => Outcome::SaveConnection(run),
    })
}

/// What choosing the entries of [`connecting_here`] comes to: the first
/// switches the pane, and the second is as that of [`connect`].
fn connect_here(typed: &str, which: usize) -> Option<Outcome> {
    let run = quick_connect(typed)?.run;
    Some(match which {
        0 => Outcome::SwitchConnect(run),
        _ => Outcome::SaveConnection(run),
    })
}

/// How many rows of the list a palette over `terminal` has on show: all
/// the rows below the one with what is typed, up to `MOST_ROWS`.
fn rows_for(terminal: &Terminal) -> usize {
    let below = terminal.size().rows.saturating_sub(1);
    usize::from(below.min(MOST_ROWS))
}

/// How many cells each part of a row has, in a pane of one width.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Columns {
    /// All the cells of the row.
    cols: u16,
    /// The blank cells before the name.
    inset: u16,
    name: u16,
    /// Neither the keys nor the description has cells when it is left
    /// out. The blank cells before each are not counted here.
    keys: u16,
    description: u16,
}

impl Columns {
    /// The columns of a row of `cols` cells, where the widest name takes
    /// `name` cells and the widest keys take `keys`: each column in full
    /// as far as there is room, from the name on, and what is after it cut
    /// short or left out as the top of this file says.
    fn of(cols: u16, name: u16, keys: u16) -> Columns {
        let inset = INSET.min(cols);
        let mut left = cols - inset;
        let name = name.min(left);
        left -= name;
        // A column takes the gap before it and then what it is given. It
        // is left out if that would be too little, and then so is what
        // comes after it. One that has nothing to show takes no cells.
        let mut next = |wanted: u16| {
            let room = left.saturating_sub(GAP);
            if wanted == 0 {
                return 0;
            }
            if room < LEAST.min(wanted) {
                left = 0;
                return 0;
            }
            let width = wanted.min(room);
            left = room - width;
            width
        };
        let keys = next(keys);
        // The description has what is left, however long it is.
        let description = next(u16::MAX);
        Columns {
            cols,
            inset,
            name,
            keys,
            description,
        }
    }

    /// Makes `cells` the row for `entry`: as many cells as the row has.
    /// `line` and `text` are working memory.
    fn lay_out(&self, entry: &Row<'_>, line: &mut Line, text: &mut String, cells: &mut Vec<Cell>) {
        cells.clear();
        cells.resize(usize::from(self.inset), Cell::default());
        put(
            cells,
            line,
            entry.name,
            entry.name_hits,
            self.name,
            Attrs::empty(),
        );
        if self.keys > 0 {
            text.clear();
            for (index, keys) in entry.keys.iter().enumerate() {
                if index > 0 {
                    text.push_str(BETWEEN_KEYS);
                }
                text.push_str(keys);
            }
            cells.resize(cells.len() + usize::from(GAP), Cell::default());
            put(cells, line, text, &[], self.keys, Attrs::empty());
        }
        if self.description > 0 {
            cells.resize(cells.len() + usize::from(GAP), Cell::default());
            let hits = entry.description_hits;
            put(
                cells,
                line,
                entry.description,
                hits,
                self.description,
                Attrs::DIM,
            );
        }
        // Blank to the edge, where the columns end before it.
        debug_assert!(cells.len() <= usize::from(self.cols));
        cells.resize(usize::from(self.cols), Cell::default());
    }
}

/// Adds to `cells` a column of `width` cells that shows `text` from its
/// start, cut short with an ellipsis if it is longer and followed by
/// blanks if it is shorter. Every cell has `attrs`, and those of the
/// characters numbered in `hits`, from 0 and in increasing order, are set
/// apart as found.
pub(super) fn put(
    cells: &mut Vec<Cell>,
    line: &mut Line,
    text: &str,
    hits: &[usize],
    width: u16,
    attrs: Attrs,
) {
    let end = cells.len() + usize::from(width);
    // Which character of the text a cell shows, counted from 0. None
    // before the first cell.
    let mut character = None;
    for cell in line.start(text, width) {
        // The second half of a double-width character goes with the
        // first.
        if !cell.attrs.contains(Attrs::WIDE_SPACER) {
            character = Some(character.map_or(0, |before: usize| before + 1));
        }
        let found = character.is_some_and(|character| hits.binary_search(&character).is_ok());
        let attrs = cell.attrs | attrs | if found { FOUND } else { Attrs::empty() };
        cells.push(Cell { attrs, ..*cell });
    }
    let blank = Cell {
        attrs,
        ..Cell::default()
    };
    cells.resize(end, blank);
}

#[cfg(test)]
mod tests;
