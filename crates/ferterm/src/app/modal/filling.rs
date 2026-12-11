//! A form in a pane: a few fields to fill in, one to a row, and what the
//! filled form comes to.
//!
//! ```text
//!  New profile      Enter save · Esc cancel · Tab next field
//!  Type             ‹ SSH ›
//!  Name             Work▏
//!  Host             build.example.com
//!  Port             22
//!  Agent forwarding [x]
//!  ssh asks for a password itself; FerTerm keeps none.
//! ```
//!
//! It is as general as the list of [`Choosing`](super::Choosing) is: what it
//! knows is rows of label and value, which keys change which kind of value,
//! and how a form taller than the pane is cut. What the fields are for it
//! does not know. The caller gives it:
//!
//! - the fields, each with a key by which the caller finds it again, a label
//!   and a value of one of three kinds;
//! - which fields show, as a function of the form as it is: a field of an
//!   SSH connection does not show while the type is Telnet, and shows as soon
//!   as the type is changed to SSH, with what was typed in it still there;
//! - a note that may be put under the fields, for what the user should know
//!   of the fields as they are;
//! - what the filled form comes to, as a function that gives an
//!   [`Outcome`] or the words for what is wrong with it. These are shown in
//!   the form, which stays open with everything as it was typed.
//!
//! # The kinds of value
//!
//! - Text, which is typed at its end. Text that does not come as key presses,
//!   as from an input method, is typed likewise. A text that is empty shows
//!   what the field has instead, if the caller gave one, set apart as dim.
//! - A choice among some fixed words, shown as `‹ SSH ›`.
//! - A switch, shown as `[x]` where it is on and `[ ]` where it is off.
//!
//! # The keys
//!
//! - A character is typed at the end of a text. Backspace takes the last
//!   character back, `ctrl+u` all of the text and `ctrl+w` its last word,
//!   with the blanks before it, as at a shell. There is no cursor to move
//!   through the text: what a form holds is a few words, which is cheaper to
//!   type again than to move about in. The cursor that is drawn is at its end.
//! - On a choice, Right and Space go to the next word and Left to the one
//!   before, round from one end to the other. On a switch, Space turns it on
//!   and off. Any other character does nothing there.
//! - Tab, Down, `ctrl+n` and `ctrl+j` go to the next field that shows, and
//!   Shift+Tab, Up, `ctrl+p` and `ctrl+k` to the one before, round from the
//!   last to the first and back, as the keys of the list do for the
//!   selection.
//! - Enter hands the form over, from any field. If it is not what the caller
//!   will take, the form stays open and says why, until the next key.
//! - Escape leaves, and nothing is handed over.
//! - Any other key or chord does nothing. No binding is looked up.
//!
//! # Where it is, and what it is cut down to
//!
//! The first row of the pane has the title of the form and, after it, the
//! keys. The fields are on the rows below, with the focused one set apart as
//! a whole, as the selected row of a list is, and the cursor at the end of
//! its text. The label column is as wide as the longest label there is,
//! also of the fields that do not show, so that nothing moves sideways when
//! a choice shows other fields. In a narrow pane the labels are cut short,
//! with an ellipsis, to leave room for the values, and what is typed shows
//! its end.
//!
//! A form that has more fields showing than the pane has rows scrolls, by the
//! least that has the focused field among the rows, as a list does. The row
//! under the last field that is on show says what is wrong with the form, if
//! anything is, and otherwise has the note. A pane with no row for it has the
//! words that are wrong in place of the title.

use ferterm_core::{Attrs, Cell, Key, Mods, Size, Terminal};

use super::super::frame::{Highlight, HighlightKind, Overlay};
use super::super::keys::CHORD;
use super::super::line::Line;
use super::choosing::{GAP, INSET, LEAST, put};
use super::{Modal, Outcome};

/// What the title row says of the keys.
const KEYS: &str = "Enter save \u{b7} Esc cancel \u{b7} Tab next field";

/// What stands before and after the word of a choice.
const BEFORE: char = '\u{2039}';
const AFTER: char = '\u{203a}';

/// What a switch shows where it is on and where it is off.
const ON: &str = "[x]";
const OFF: &str = "[ ]";

/// How many characters a text can hold. No path or list of arguments is as
/// long, and the form is not to be handed a pasted file.
const LONGEST: usize = 1024;

/// What a field holds.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Value {
    Text(String),
    /// The words there are, and the place of the one that is chosen.
    Choice {
        words: &'static [&'static str],
        at: usize,
    },
    Switch(bool),
}

/// One field of a form.
#[derive(Clone, Debug)]
pub struct Field {
    key: &'static str,
    label: &'static str,
    value: Value,
    /// What a text that is empty shows in its place.
    hint: &'static str,
    /// Whether the field shows, given the form as it is.
    shown: fn(&Fields) -> bool,
}

/// A field of any form shows, unless it is told otherwise.
fn always(_: &Fields) -> bool {
    true
}

impl Field {
    fn new(key: &'static str, label: &'static str, value: Value) -> Field {
        Field {
            key,
            label,
            value,
            hint: "",
            shown: always,
        }
    }

    /// A text that starts as `text`. `key` is what the caller finds the field
    /// by, and `label` is what the user does.
    pub fn text(key: &'static str, label: &'static str, text: &str) -> Field {
        Field::new(key, label, Value::Text(text.to_owned()))
    }

    /// A choice among `words`, which start at the one at place `at`, or at
    /// the first if there is none there.
    pub fn choice(
        key: &'static str,
        label: &'static str,
        words: &'static [&'static str],
        at: usize,
    ) -> Field {
        debug_assert!(!words.is_empty(), "a choice has no words to choose from");
        let at = if at < words.len() { at } else { 0 };
        Field::new(key, label, Value::Choice { words, at })
    }

    /// A switch that starts on or off.
    pub fn switch(key: &'static str, label: &'static str, on: bool) -> Field {
        Field::new(key, label, Value::Switch(on))
    }

    /// The same field, showing `hint` where it is a text that is empty.
    pub fn hint(self, hint: &'static str) -> Field {
        Field { hint, ..self }
    }

    /// The same field, showing only while `shown` says so of the form.
    pub fn when(self, shown: fn(&Fields) -> bool) -> Field {
        Field { shown, ..self }
    }

    fn is_text(&self) -> bool {
        matches!(self.value, Value::Text(_))
    }
}

/// The fields of a form as they are now: what the caller reads to say which
/// fields show, which note there is and what the form comes to.
#[derive(Clone, Debug)]
pub struct Fields(Vec<Field>);

impl Fields {
    /// The field that has `key`.
    fn find(&self, key: &str) -> Option<&Field> {
        self.0.iter().find(|field| field.key == key)
    }

    /// What the text with `key` holds. Empty for a field that is not a text,
    /// and for one that there is none of.
    pub fn text(&self, key: &str) -> &str {
        match self.find(key).map(|field| &field.value) {
            Some(Value::Text(text)) => text,
            _ => "",
        }
    }

    /// The word that the choice with `key` has chosen. Empty for a field that
    /// is not a choice, and for one that there is none of.
    pub fn word(&self, key: &str) -> &'static str {
        match self.find(key).map(|field| &field.value) {
            Some(Value::Choice { words, at }) => words.get(*at).copied().unwrap_or(""),
            _ => "",
        }
    }

    /// Whether the switch with `key` is on. False for a field that is not a
    /// switch, and for one that there is none of.
    pub fn is_on(&self, key: &str) -> bool {
        matches!(
            self.find(key).map(|field| &field.value),
            Some(Value::Switch(true))
        )
    }

    /// Whether the field at `place` shows.
    fn shows(&self, place: usize) -> bool {
        (self.0[place].shown)(self)
    }

    /// The places of the fields that show, in order.
    fn shown(&self) -> Vec<usize> {
        (0..self.0.len())
            .filter(|&place| self.shows(place))
            .collect()
    }
}

/// What the filled form comes to, or the words for what is wrong with it.
pub type Submit = Box<dyn Fn(&Fields) -> Result<Outcome, String>>;

/// A form as it is open over one pane.
pub struct Filling {
    title: String,
    fields: Fields,
    /// What the form has to say under the fields when nothing is wrong, given
    /// the form as it is. Empty for nothing.
    note: fn(&Fields) -> &'static str,
    submit: Submit,
    /// The place of the field that has the focus. It is always the place of
    /// a field that shows.
    focus: usize,
    /// How many of the fields that show are above the first on show.
    top: usize,
    /// What is wrong with the form, as the last Enter found: until the next
    /// key.
    error: Option<String>,
    /// How many cells the label column takes, at most: those of the longest.
    label_width: u16,
    /// Working memory for laying a row out in cells.
    line: Line,
    row: Vec<Cell>,
}

impl Filling {
    /// A form called `title` with these `fields`, which has the first of
    /// them that shows in focus. `note` is what is said under them, where
    /// there is something to say, and `submit` what Enter comes to.
    pub fn new(
        title: &str,
        fields: Vec<Field>,
        note: fn(&Fields) -> &'static str,
        submit: Submit,
    ) -> Filling {
        let width = |field: &Field| field.label.chars().count();
        let widest = fields.iter().map(width).max().unwrap_or(0);
        let mut filling = Filling {
            title: title.to_owned(),
            fields: Fields(fields),
            note,
            submit,
            focus: 0,
            top: 0,
            error: None,
            label_width: u16::try_from(widest).unwrap_or(u16::MAX),
            line: Line::new(),
            row: Vec::new(),
        };
        filling.keep_focus_shown();
        filling
    }

    /// The same form with the focus in the field that has `key`, if there is
    /// one that shows.
    pub fn focused_on(mut self, key: &str) -> Filling {
        let place = self.fields.0.iter().position(|field| field.key == key);
        if let Some(place) = place.filter(|&place| self.fields.shows(place)) {
            self.focus = place;
        }
        self
    }

    /// The same form, saying `why` under its fields until the next key: the
    /// form is opened again after what was handed over turned out not to be
    /// usable.
    pub fn saying(mut self, why: String) -> Filling {
        self.error = Some(why);
        self
    }

    /// The fields, as they are now.
    pub fn fields(&self) -> &Fields {
        &self.fields
    }

    /// Whatever has the focus is a field that shows: moves it on to the next
    /// that does, or the one before, where it does not any more.
    fn keep_focus_shown(&mut self) {
        let shown = self.fields.shown();
        if shown.is_empty() || shown.contains(&self.focus) {
            return;
        }
        self.focus = shown
            .iter()
            .copied()
            .find(|&place| place > self.focus)
            .or_else(|| shown.last().copied())
            .unwrap_or(0);
    }

    /// Moves the focus to the next field that shows, or to the one before,
    /// from the last round to the first and back.
    fn move_focus(&mut self, forward: bool) {
        let shown = self.fields.shown();
        let Some(at) = shown.iter().position(|&place| place == self.focus) else {
            return;
        };
        let to = if forward {
            (at + 1) % shown.len()
        } else {
            (at + shown.len() - 1) % shown.len()
        };
        self.focus = shown[to];
    }

    /// The field that has the focus.
    fn focused(&mut self) -> Option<&mut Field> {
        self.fields.0.get_mut(self.focus)
    }

    /// Adds `text` to the end of the text that has the focus, without the
    /// control characters, which a row cannot show.
    fn type_text(&mut self, text: &str) {
        if let Some(Field {
            value: Value::Text(typed),
            ..
        }) = self.focused()
        {
            let room = LONGEST.saturating_sub(typed.chars().count());
            typed.extend(text.chars().filter(|c| !c.is_control()).take(room));
        }
    }

    /// Takes back what a user would take back with `ctrl+w`: the blanks at the
    /// end of the text and the word before them.
    fn take_word_back(&mut self) {
        if let Some(Field {
            value: Value::Text(typed),
            ..
        }) = self.focused()
        {
            let kept = typed.trim_end().rfind(char::is_whitespace);
            typed.truncate(kept.map_or(0, |at| at + 1));
        }
    }

    /// Changes the field that has the focus as the key `key` does, if it is
    /// a key that changes what that field holds. Returns whether it was.
    fn edit(&mut self, key: Key, mods: Mods) -> bool {
        let Some(field) = self.focused() else {
            return false;
        };
        match (&mut field.value, key, mods) {
            (Value::Text(text), Key::Backspace, _) => {
                text.pop();
            }
            (Value::Text(text), Key::Char('u'), Mods::CTRL) => text.clear(),
            (Value::Choice { words, at }, Key::Right | Key::Char(' '), _) => {
                *at = (*at + 1) % words.len().max(1);
            }
            (Value::Choice { words, at }, Key::Left, _) => {
                let count = words.len().max(1);
                *at = (*at + count - 1) % count;
            }
            (Value::Switch(on), Key::Char(' '), _) => *on = !*on,
            _ => return false,
        }
        true
    }

    /// What the form says under its fields: what is wrong with it, set apart
    /// as bold, or else the note, as dim.
    fn said(&self) -> Option<(String, Attrs)> {
        if let Some(error) = &self.error {
            return Some((error.clone(), Attrs::BOLD));
        }
        let note = (self.note)(&self.fields);
        (!note.is_empty()).then(|| (note.to_owned(), Attrs::DIM))
    }
}

impl Modal for Filling {
    fn key(&mut self, key: Key, mods: Mods) -> Outcome {
        // What the last Enter found wrong is old as soon as anything is
        // pressed.
        self.error = None;
        match key {
            Key::Escape => return Outcome::Leave,
            Key::Enter => {
                return match (self.submit)(&self.fields) {
                    Ok(outcome) => outcome,
                    Err(why) => {
                        self.error = Some(why);
                        Outcome::Stay
                    }
                };
            }
            Key::Tab if mods == Mods::SHIFT => self.move_focus(false),
            Key::Tab if mods.is_empty() => self.move_focus(true),
            Key::Down if mods.is_empty() => self.move_focus(true),
            Key::Up if mods.is_empty() => self.move_focus(false),
            Key::Char('n' | 'j') if mods == Mods::CTRL => self.move_focus(true),
            Key::Char('p' | 'k') if mods == Mods::CTRL => self.move_focus(false),
            Key::Char('w') if mods == Mods::CTRL => self.take_word_back(),
            Key::Char(c) if !mods.intersects(CHORD) => {
                // A space is typed in a text, and is what goes through the
                // words of a choice and turns a switch.
                if !self.edit(key, mods) {
                    self.type_text(c.encode_utf8(&mut [0; 4]));
                }
            }
            Key::Backspace | Key::Right | Key::Left | Key::Char('u') => {
                self.edit(key, mods);
            }
            _ => {}
        }
        // A choice may have changed what shows.
        self.keep_focus_shown();
        Outcome::Stay
    }

    fn text(&mut self, text: &str) {
        self.type_text(text);
    }

    fn takes_text(&self) -> bool {
        self.fields.0.get(self.focus).is_some_and(Field::is_text)
    }

    fn terminal_changed(&mut self, _: &Terminal) -> Outcome {
        Outcome::Stay
    }

    fn overlay(&mut self, terminal: &Terminal, overlay: &mut Overlay) {
        let Size { cols, rows } = terminal.size();
        if cols == 0 || rows == 0 {
            return;
        }
        let shown = self.fields.shown();
        let said = self.said();
        // The row under the fields is there where the pane has one more than
        // the title and a field.
        let has_said_row = said.is_some() && rows >= 3;
        let room = usize::from(rows - 1 - u16::from(has_said_row));
        let focus = shown.iter().position(|&place| place == self.focus);
        self.top = scrolled(self.top, focus.unwrap_or(0), room, shown.len());

        let columns = Columns::of(cols, self.label_width);
        let Filling {
            title,
            fields,
            focus: focused,
            top,
            line,
            row: cells,
            ..
        } = self;
        let mut show = |row: u16, cells: &[Cell], kind| {
            overlay.patches.add(0, row, cells);
            let cols = 0..=cols - 1;
            overlay.highlights.push(Highlight { row, cols, kind });
        };

        // The title and the keys, or what is wrong where there is no row
        // for it.
        match said.as_ref().filter(|_| !has_said_row) {
            Some((words, attrs)) => columns.say(words, *attrs, line, cells),
            None => columns.head(title, line, cells),
        }
        show(0, cells, HighlightKind::Listed);

        let mut row = 1;
        for &place in shown.iter().skip(*top).take(room) {
            let field = &fields.0[place];
            let at = columns.lay_out(field, place == *focused, line, cells);
            let kind = if place == *focused {
                overlay.cursor = Some((at.min(cols - 1), row));
                HighlightKind::Chosen
            } else {
                HighlightKind::Listed
            };
            show(row, cells, kind);
            row += 1;
        }
        if let (true, Some((words, attrs))) = (has_said_row, &said) {
            columns.say(words, *attrs, line, cells);
            show(row, cells, HighlightKind::Listed);
        }
    }
}

/// The place in the list of fields that show of the first one on show, given
/// where it was, where the focus is and how many fields there are and rows
/// to show them in: the least change that has the focused field among the
/// rows, with no row left empty that a field could fill.
fn scrolled(top: usize, focus: usize, room: usize, count: usize) -> usize {
    let latest = count.saturating_sub(room);
    let earliest = (focus + 1).saturating_sub(room);
    top.min(latest).max(earliest).min(focus)
}

/// How many cells each part of a row has, in a pane of one width.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Columns {
    /// All the cells of the row.
    cols: u16,
    /// The blank cells before the label.
    inset: u16,
    label: u16,
    /// The cells of the value. None where there are too few for the label
    /// and a gap to be of use.
    value: u16,
}

impl Columns {
    /// The columns of a row of `cols` cells, where the longest label takes
    /// `label` cells: the label in full unless that leaves the value less
    /// room than the label has.
    fn of(cols: u16, label: u16) -> Columns {
        let inset = INSET.min(cols);
        let room = cols - inset;
        let label = label.min(room.saturating_sub(GAP) / 2);
        let value = room.saturating_sub(label + GAP);
        Columns {
            cols,
            inset,
            label,
            value,
        }
    }

    /// Makes `cells` the row of the title and the keys, as many cells as the
    /// row has.
    fn head(&self, title: &str, line: &mut Line, cells: &mut Vec<Cell>) {
        cells.clear();
        cells.resize(usize::from(self.inset), Cell::default());
        let room = self.cols - self.inset;
        let own = u16::try_from(title.chars().count()).unwrap_or(u16::MAX);
        let own = own.min(room);
        put(cells, line, title, &[], own, Attrs::BOLD);
        // The keys take what is left, if that is something to read.
        let left = room - own;
        if left.saturating_sub(GAP) >= LEAST {
            cells.resize(cells.len() + usize::from(GAP), Cell::default());
            put(cells, line, KEYS, &[], left - GAP, Attrs::DIM);
        }
        cells.resize(usize::from(self.cols), Cell::default());
    }

    /// Makes `cells` a row of `words`, from the inset to the end of the row,
    /// every cell with `attrs`.
    fn say(&self, words: &str, attrs: Attrs, line: &mut Line, cells: &mut Vec<Cell>) {
        cells.clear();
        cells.resize(usize::from(self.inset), Cell::default());
        put(cells, line, words, &[], self.cols - self.inset, attrs);
        cells.resize(usize::from(self.cols), Cell::default());
    }

    /// Makes `cells` the row of `field`: as many cells as the row has.
    /// Returns the column the cursor is in if the field has the focus: after
    /// the last character of a text, and on the first cell of the value of
    /// the others.
    fn lay_out(&self, field: &Field, focused: bool, line: &mut Line, cells: &mut Vec<Cell>) -> u16 {
        cells.clear();
        cells.resize(usize::from(self.inset), Cell::default());
        put(cells, line, field.label, &[], self.label, Attrs::empty());
        let start = cells.len() as u16;
        let mut cursor = start.min(self.cols.saturating_sub(1));
        if self.value > 0 {
            cells.resize(cells.len() + usize::from(GAP), Cell::default());
            let start = cells.len() as u16;
            cursor = start;
            match &field.value {
                Value::Text(text) if text.is_empty() => {
                    put(cells, line, field.hint, &[], self.value, Attrs::DIM);
                }
                Value::Text(text) if focused => {
                    let (typed, at) = line.end(text, self.value);
                    cells.extend_from_slice(typed);
                    cursor = start + at;
                }
                Value::Text(text) => put(cells, line, text, &[], self.value, Attrs::empty()),
                Value::Choice { words, at } => {
                    let word = words.get(*at).copied().unwrap_or("");
                    let shown = format!("{BEFORE} {word} {AFTER}");
                    put(cells, line, &shown, &[], self.value, Attrs::empty());
                }
                Value::Switch(on) => {
                    let shown = if *on { ON } else { OFF };
                    put(cells, line, shown, &[], self.value, Attrs::empty());
                }
            }
        }
        cells.resize(usize::from(self.cols), Cell::default());
        cells.truncate(usize::from(self.cols));
        cursor
    }
}

#[cfg(test)]
mod tests;
