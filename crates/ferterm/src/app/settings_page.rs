//! The settings, as a page: every setting of the config file in sections,
//! each with what it does, what it is now and what it is without a setting
//! of the user's, and each changed where it is shown.
//!
//! This is the model of the page and nothing else. It holds what is
//! selected, what is being typed and what is scrolled to; it is given what
//! it shows of the outside, which is the text of the config file, the
//! colour scheme in use, the key bindings and the profiles; it takes keys
//! and clicks; and it draws itself into a terminal as a program would, with
//! colours and bold and dim, so that the window shows it as it does any
//! pane. It reads nothing, writes nothing and runs nothing: what it wants
//! done is a [`Request`], taken by whoever has the page, and what that comes
//! to is told back by giving the page the file again.
//!
//! # What there is on it
//!
//! A column of sections on the left and the rows of the selected section on
//! the right. The sections are the tables of the config file, in the order
//! of the example file with the colours first (what `config::described`
//! knows of each key is all that is shown of it: nothing is written twice),
//! then the key bindings in force, the profiles, and a row to open the file
//! in an editor. Where the pane is too narrow for the column, the sections
//! follow one another with Tab.
//!
//! A row is a setting. It shows its name and its value, and under them the
//! words of the example file for it, of which the selected row shows all.
//! What the file does not set is dimmed, as it is at its default. What the
//! file sets and the key cannot take is red, and the default is used.
//!
//! The colours section is the list of colour schemes as well: each with
//! swatches of its colours, the one in use marked. Moving over one shows the
//! window in it ([`SettingsPage::preview`]), and choosing it keeps it
//! ([`Request::Keep`]). Moving away puts the window back.
//!
//! # Changing a setting
//!
//! By what it takes: a flag is ticked with Space or Enter, a choice is
//! cycled with Left and Right, and a number, a colour or a text is typed on
//! a line, which Enter applies, after what it takes was checked, and Escape
//! leaves as it was. Delete or Backspace takes the setting out of the file,
//! which puts it back to its default. Each change is a [`Request::Set`]. The
//! page does not show it as made until it is given the file again, which
//! the one that carries out the request does at once.
//!
//! # Keys
//!
//! Up and Down (and `k` and `j`, ctrl+p and ctrl+n) move over the rows;
//! Left and Right (and `h` and `l`) change a choice or a flag, and
//! otherwise move between the sections and the rows; Tab and shift+Tab
//! do the same; ctrl+k and ctrl+j move to the section before and after;
//! PageUp, PageDown, Home and End; `/` searches every setting by what it is
//! called and what it says; Escape leaves a line that is typed, or the
//! search; `q` closes the page.
//!
//! The mouse clicks a section, a row, or the value of a flag or a choice
//! to change it, and the wheel scrolls.

mod canvas;
mod clicks;
mod draw;
mod keys;
#[cfg(test)]
mod tests;
mod text;

use ferterm_core::Size;

use crate::command::{Command, Mode};
use crate::config::described::{self, Given, Setting};
use crate::config::{Literal, Scheme, schemes};

/// What the page asks of whoever has it.
#[derive(Clone, Debug, PartialEq)]
pub enum Request {
    /// Put this in the config file, or take it out.
    Set(SettingChange),
    /// Keep this colour scheme: it is in use, and the file says so.
    Keep(&'static Scheme),
    /// Run this command, as if its keys had been pressed.
    Run(Command),
}

/// One key of the config file to be set to a value, or taken out of the file
/// to be what it is without one.
#[derive(Clone, Debug, PartialEq)]
pub struct SettingChange {
    /// The table the key is in, as a dotted path: `font`, or `colors.ansi`.
    pub table: String,
    pub key: String,
    /// What to set it to. `None` takes it out.
    pub to: Option<Literal>,
}

impl SettingChange {
    /// Where the key is in the file, as a dotted path: `font.size`.
    pub fn path(&self) -> String {
        format!("{}.{}", self.table, self.key)
    }
}

/// A profile as the page lists it.
#[derive(Clone, Debug, PartialEq)]
pub struct ProfileLine {
    pub name: String,
    /// What it runs, in a line.
    pub runs: String,
}

/// What the page shows of the outside, and is given.
pub struct Outside {
    /// Where the config file is, for the page to say. `None` if there is no
    /// place for one.
    pub file: Option<String>,
    /// What the file holds. `None` if it is not there, which is as one with
    /// nothing set.
    pub text: Option<String>,
    /// The colour scheme in use.
    pub scheme: &'static Scheme,
    /// The key bindings in force, for each mode.
    pub bindings: Vec<(Mode, Vec<(String, Command)>)>,
    /// The profiles that the file has.
    pub profiles: Vec<ProfileLine>,
}

impl Default for Outside {
    fn default() -> Outside {
        Outside {
            file: None,
            text: None,
            scheme: schemes::DEFAULT,
            bindings: Vec::new(),
            profiles: Vec::new(),
        }
    }
}

/// What the keyboard moves over.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Focus {
    Sections,
    Rows,
}

/// What is typed to find a setting.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Filter {
    Off,
    /// Being typed: every key goes to it.
    Typing(String),
    /// Typed and accepted: the rows are those it finds, and the keys are
    /// the rows'.
    Kept(String),
}

impl Filter {
    /// What is searched for, empty where nothing is.
    fn words(&self) -> &str {
        match self {
            Filter::Off => "",
            Filter::Typing(text) | Filter::Kept(text) => text,
        }
    }
}

/// A line that a value is typed on.
#[derive(Clone, Debug, PartialEq)]
struct Edit {
    row: Row,
    text: Vec<char>,
    /// Where in the text the cursor is, in characters.
    at: usize,
}

/// What the page says in its last line, in place of the keys.
#[derive(Clone, Debug, PartialEq)]
struct Status {
    text: String,
    bad: bool,
}

/// What a row of the page is.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Row {
    /// A setting: the section of `described::sections()` and its place in
    /// it.
    Setting { section: usize, at: usize },
    /// A colour scheme of the list.
    Scheme(&'static Scheme),
    /// A key binding: the mode and its place in that mode's list.
    Binding { mode: usize, at: usize },
    /// A profile, by its place in the list.
    Profile(usize),
    /// A row that does something when it is chosen.
    Action(Action),
}

/// What a row that is no setting does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Action {
    /// Open the config file in an editor.
    OpenFile,
    /// The three that the profile form is made for.
    NewProfile,
    EditProfile,
    DeleteProfile,
}

impl Action {
    fn label(self) -> &'static str {
        match self {
            Action::OpenFile => "Open the config file in an editor",
            Action::NewProfile => "Make a new profile",
            Action::EditProfile => "Change a profile",
            Action::DeleteProfile => "Delete a profile",
        }
    }

    fn command(self) -> Command {
        match self {
            Action::OpenFile => Command::OpenConfigFile,
            Action::NewProfile => Command::NewProfile,
            Action::EditProfile => Command::EditProfile,
            Action::DeleteProfile => Command::DeleteProfile,
        }
    }
}

/// How a note is to be read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Tone {
    Plain,
    Bad,
}

/// What the right side shows: lines of notes, and then the rows.
struct View {
    notes: Vec<(String, Tone)>,
    rows: Vec<Row>,
}

/// Where a value comes from.
#[derive(Clone, Debug, PartialEq)]
enum Origin {
    /// Not in the file: the default.
    Default,
    /// Set in the file.
    File,
    /// In the file and not one that the key takes, as the file has it. The
    /// default is what is used.
    Wrong(String),
}

/// The page.
pub struct SettingsPage {
    /// The cells it is drawn in.
    size: Size,
    outside: Outside,
    /// What the file sets, for each setting of each section, or why that
    /// cannot be told.
    given: Result<Vec<Vec<Option<Given>>>, String>,
    /// The section that is shown: a table of the file, then the bindings and
    /// the profiles.
    part: usize,
    focus: Focus,
    /// The selected row of what is shown.
    selected: usize,
    /// The first line of what is shown on the right that the page shows.
    top: usize,
    filter: Filter,
    edit: Option<Edit>,
    status: Option<Status>,
    /// `q` was pressed.
    done: bool,
    requests: Vec<Request>,
    /// What each row of the terminal was last written with, to write only
    /// the rows that are not so.
    written: Vec<String>,
    /// Where the cursor was last put in the terminal, if it is shown, and
    /// whether the cursor has been put anywhere since the terminal was
    /// cleared.
    cursor_shown: Option<(u16, u16)>,
    drawn: bool,
}

/// What the file calls the table of the bindings of a mode.
fn mode_name(mode: Mode) -> &'static str {
    match mode {
        Mode::Insert => "insert",
        Mode::Normal => "normal",
        Mode::Visual => "visual",
    }
}

/// How many sections there are that are tables of the file.
fn tables() -> usize {
    described::sections().len()
}

impl SettingsPage {
    /// A page for `size` cells, with nothing set and nothing to list.
    pub fn new(size: Size) -> SettingsPage {
        let mut page = SettingsPage {
            size,
            outside: Outside::default(),
            given: described::given_in(""),
            part: 0,
            focus: Focus::Rows,
            selected: 0,
            top: 0,
            filter: Filter::Off,
            edit: None,
            status: None,
            done: false,
            requests: Vec::new(),
            written: Vec::new(),
            cursor_shown: None,
            drawn: false,
        };
        page.keep_selection_in_range();
        page
    }

    /// Has the page drawn for `size` cells. True if that is another.
    pub fn resize(&mut self, size: Size) -> bool {
        if size == self.size {
            return false;
        }
        self.size = size;
        self.written.clear();
        self.show_selected();
        true
    }

    /// Gives the page the config file: where it is, and what it holds, or
    /// `None` for a file that is not there, or why it cannot be read. What
    /// the page shows of every setting is made of it.
    pub fn set_file(&mut self, file: Option<String>, text: Result<Option<String>, String>) {
        self.outside.file = file;
        self.given = match &text {
            Ok(text) => described::given_in(text.as_deref().unwrap_or("")),
            Err(why) => Err(why.clone()),
        };
        self.outside.text = text.ok().flatten();
        self.keep_selection_in_range();
    }

    /// Tells the page which colour scheme is in use.
    pub fn set_scheme(&mut self, scheme: &'static Scheme) {
        self.outside.scheme = scheme;
    }

    /// Gives the page the key bindings in force.
    pub fn set_bindings(&mut self, bindings: Vec<(Mode, Vec<(String, Command)>)>) {
        self.outside.bindings = bindings;
        self.keep_selection_in_range();
    }

    /// Gives the page the profiles of the file.
    pub fn set_profiles(&mut self, profiles: Vec<ProfileLine>) {
        self.outside.profiles = profiles;
        self.keep_selection_in_range();
    }

    /// Tells the page that a change cannot be made: why, as a message for
    /// the user, shown in its last line.
    pub fn refuse(&mut self, why: &str) {
        self.status = Some(Status {
            text: why.to_owned(),
            bad: true,
        });
    }

    /// The colour scheme that the window is to be shown in while the page is
    /// in front of it: the one that the selection is on, if it is on one.
    pub fn preview(&self) -> Option<&'static Scheme> {
        match self.selected_row()? {
            Row::Scheme(scheme) => Some(scheme),
            _ => None,
        }
    }

    /// What the page has asked for since the last call, oldest first. Each
    /// is returned once.
    pub fn take_requests(&mut self) -> Vec<Request> {
        std::mem::take(&mut self.requests)
    }

    /// Whether the user asked to close the page.
    pub fn is_done(&self) -> bool {
        self.done
    }

    fn keep_selection_in_range(&mut self) {
        let rows = self.view().rows.len();
        self.selected = self.selected.min(rows.saturating_sub(1));
    }

    // --- What there is ---

    /// How many sections there are on the left: the tables, the bindings,
    /// the profiles.
    fn parts(&self) -> usize {
        tables() + 2
    }

    /// What section `part` is called.
    fn title_of(&self, part: usize) -> String {
        let sections = described::sections();
        match part {
            part if part < sections.len() => sections[part].title.clone(),
            part if part == sections.len() => "Keys".to_owned(),
            _ => "Profiles".to_owned(),
        }
    }

    /// The rows that are shown, with the notes above them: those of the
    /// search while there is one, and those of the section otherwise.
    fn view(&self) -> View {
        let words = self.filter.words().trim();
        if !words.is_empty() {
            return self.found(words);
        }
        let sections = described::sections();
        let mut view = View {
            notes: Vec::new(),
            rows: Vec::new(),
        };
        self.note_file_problem(&mut view);
        if self.part < sections.len() {
            let section = &sections[self.part];
            if !section.about.is_empty() {
                view.notes
                    .push((text::first_sentence(&section.about), Tone::Plain));
            }
            for (at, setting) in section.settings.iter().enumerate() {
                view.rows.push(Row::Setting {
                    section: self.part,
                    at,
                });
                if setting.path() == "colors.scheme" {
                    view.rows.extend(schemes::ALL.iter().map(Row::Scheme));
                }
            }
        } else if self.part == sections.len() {
            let file = "To change a binding, write it under [keys.insert], [keys.normal] or \
                        [keys.visual] in the config file."
                .to_owned();
            view.notes.push((file, Tone::Plain));
            view.rows.push(Row::Action(Action::OpenFile));
            for (mode, (_, bindings)) in self.outside.bindings.iter().enumerate() {
                view.rows
                    .extend((0..bindings.len()).map(|at| Row::Binding { mode, at }));
            }
        } else {
            let file = "A profile is a [[profiles]] table of the config file, which says what \
                        a tab runs: a program, or a connection. A form makes, changes and \
                        deletes them there."
                .to_owned();
            view.notes.push((file, Tone::Plain));
            let actions = [
                Action::NewProfile,
                Action::EditProfile,
                Action::DeleteProfile,
                Action::OpenFile,
            ];
            view.rows.extend(actions.map(Row::Action));
            view.rows
                .extend((0..self.outside.profiles.len()).map(Row::Profile));
        }
        view
    }

    /// What is found for `words`: every setting, binding, profile and scheme
    /// that has all of them, in its name, what it says or what it is.
    fn found(&self, words: &str) -> View {
        let words: Vec<String> = words.split_whitespace().map(str::to_lowercase).collect();
        let has_all = |haystack: String| {
            let haystack = haystack.to_lowercase();
            words.iter().all(|word| haystack.contains(word.as_str()))
        };
        let mut view = View {
            notes: Vec::new(),
            rows: Vec::new(),
        };
        self.note_file_problem(&mut view);
        for (section, found) in described::sections().iter().enumerate() {
            for (at, setting) in found.settings.iter().enumerate() {
                let haystack = format!("{} {} {}", setting.path(), found.title, setting.about);
                if has_all(haystack) {
                    view.rows.push(Row::Setting { section, at });
                }
            }
        }
        view.rows.extend(
            schemes::ALL
                .iter()
                .filter(|scheme| has_all(format!("scheme {}", scheme.name)))
                .map(Row::Scheme),
        );
        for (mode, (kind, bindings)) in self.outside.bindings.iter().enumerate() {
            for (at, (keys, command)) in bindings.iter().enumerate() {
                let (name, about) = (command.name(), command.description());
                let haystack = format!("{} {keys} {name} {about} key binding", mode_name(*kind));
                if has_all(haystack) {
                    view.rows.push(Row::Binding { mode, at });
                }
            }
        }
        for (at, profile) in self.outside.profiles.iter().enumerate() {
            if has_all(format!("profile {} {}", profile.name, profile.runs)) {
                view.rows.push(Row::Profile(at));
            }
        }
        if view.rows.is_empty() {
            let none = format!("Nothing is found for \"{}\".", self.filter.words().trim());
            view.notes.push((none, Tone::Plain));
        }
        view
    }

    /// Adds the note that says why the file cannot be told of, if it cannot.
    fn note_file_problem(&self, view: &mut View) {
        if let Err(why) = &self.given {
            view.notes.push((why.clone(), Tone::Bad));
        }
    }

    /// The selected row, if there is one.
    fn selected_row(&self) -> Option<Row> {
        self.view().rows.get(self.selected).copied()
    }

    /// The setting a row is, and where it is.
    fn setting(&self, section: usize, at: usize) -> &'static Setting {
        &described::sections()[section].settings[at]
    }

    /// What a setting is now, and where that comes from.
    fn value_of(&self, section: usize, at: usize) -> (Literal, Origin) {
        let setting = self.setting(section, at);
        let given = self
            .given
            .as_ref()
            .ok()
            .and_then(|all| all.get(section)?.get(at)?.as_ref());
        match given {
            Some(Given::Valid(value)) => (value.clone(), Origin::File),
            Some(Given::Invalid(text)) => (setting.default.clone(), Origin::Wrong(text.clone())),
            None => (setting.default.clone(), Origin::Default),
        }
    }
}
