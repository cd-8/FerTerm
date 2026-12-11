//! What the keys do on the page, and what text typed at it does.
//!
//! The keys are those of [`SettingsPage`]'s documentation. A line that is
//! being typed (the value of a setting, or the search) takes every key
//! that is not a mark of an edit; otherwise the keys move over the sections
//! and the rows, and change what a row holds.

use ferterm_core::{Key, Mods};

use super::Edit;
use super::draw::Layout;
use super::text::{shown, typed};
use super::{Filter, Focus, Request, Row, SettingChange, SettingsPage, Status};
use crate::config::Literal;
use crate::config::described::Kind;

impl SettingsPage {
    /// Takes a key press that no binding took.
    pub fn key(&mut self, key: Key, mods: Mods) {
        self.status = None;
        if self.edit.is_some() {
            self.edit_key(key, mods);
        } else if matches!(self.filter, Filter::Typing(_)) {
            self.search_key(key, mods);
        } else {
            self.browse_key(key, mods);
        }
    }

    /// Takes text that was not typed as a key press, as an input method
    /// commits it: it goes into the line that is being typed, if there is
    /// one.
    pub fn text(&mut self, text: &str) {
        for character in text.chars().filter(|character| !character.is_control()) {
            self.status = None;
            if let Some(edit) = &mut self.edit {
                edit.text.insert(edit.at, character);
                edit.at += 1;
            } else if let Filter::Typing(words) = &mut self.filter {
                words.push(character);
                self.selected = 0;
                self.top = 0;
            }
        }
    }

    fn browse_key(&mut self, key: Key, mods: Mods) {
        let ctrl = mods.contains(Mods::CTRL);
        let shift = mods.contains(Mods::SHIFT);
        if mods.intersects(Mods::ALT | Mods::SUPER) {
            return;
        }
        match key {
            Key::Char('q') if !ctrl => self.done = true,
            Key::Up | Key::Char('k') if !ctrl => self.step(-1),
            Key::Down | Key::Char('j') if !ctrl => self.step(1),
            Key::Char('p') if ctrl => self.step(-1),
            Key::Char('n') if ctrl => self.step(1),
            Key::Char('k') if ctrl => self.section_by(-1),
            Key::Char('j') if ctrl => self.section_by(1),
            Key::Tab if shift => self.tab(-1),
            Key::Tab => self.tab(1),
            Key::PageUp => self.page(false),
            Key::PageDown => self.page(true),
            Key::Home | Key::Char('g') if !ctrl => self.go_to(0),
            Key::End | Key::Char('G') => self.go_to(usize::MAX),
            Key::Left | Key::Char('h') if !ctrl => self.sideways(false),
            Key::Right | Key::Char('l') if !ctrl => self.sideways(true),
            Key::Enter | Key::Char(' ') => self.enter(),
            Key::Delete | Key::Backspace => self.reset_selected(),
            Key::Char('/') => self.begin_search(),
            Key::Escape => self.leave_search(),
            _ => {}
        }
    }

    /// Moves over the rows, or over the sections where the keys are theirs.
    pub(super) fn step(&mut self, by: isize) {
        if self.focus == Focus::Sections && self.filter.words().trim().is_empty() {
            self.section_by(by);
            return;
        }
        let rows = self.view().rows.len();
        self.selected = self
            .selected
            .saturating_add_signed(by)
            .min(rows.saturating_sub(1));
        self.show_selected();
    }

    /// Shows the section `by` places from this one, if there is one.
    pub(super) fn section_by(&mut self, by: isize) {
        let part = self.part.saturating_add_signed(by).min(self.parts() - 1);
        self.set_part(part);
    }

    /// Shows the section `part`, from its first row. A search is left.
    pub(super) fn set_part(&mut self, part: usize) {
        self.part = part.min(self.parts() - 1);
        self.filter = Filter::Off;
        self.edit = None;
        self.selected = 0;
        self.top = 0;
    }

    /// Tab: the keyboard goes from the sections to the rows and back, where
    /// the sections are beside the rows, and from section to section where
    /// they are not.
    fn tab(&mut self, by: isize) {
        let beside = Layout::of(self.size).column > 0;
        if !beside {
            self.section_by(by);
            return;
        }
        let searching = !self.filter.words().trim().is_empty();
        self.focus = match self.focus {
            Focus::Sections => Focus::Rows,
            Focus::Rows if !searching => Focus::Sections,
            Focus::Rows => Focus::Rows,
        };
        self.show_selected();
    }

    /// Left and Right: change what the row holds if it is a choice or a
    /// flag, and otherwise go between the sections and the rows.
    fn sideways(&mut self, right: bool) {
        if self.focus == Focus::Sections {
            if right {
                self.focus = Focus::Rows;
            }
            return;
        }
        if let Some(Row::Setting { section, at }) = self.selected_row() {
            match &self.setting(section, at).kind {
                Kind::Flag => {
                    self.change(section, at, Some(Literal::Flag(right)));
                    return;
                }
                Kind::Choice(words) => {
                    self.cycle(section, at, words, if right { 1 } else { -1 });
                    return;
                }
                _ => {}
            }
        }
        let beside = Layout::of(self.size).column > 0;
        if !right && beside && self.filter.words().trim().is_empty() {
            self.focus = Focus::Sections;
        }
    }

    /// Enter and Space.
    fn enter(&mut self) {
        if self.focus == Focus::Sections {
            self.focus = Focus::Rows;
            return;
        }
        self.activate();
    }

    /// Does what the selected row does when it is chosen: changes a flag or
    /// a choice, begins to type a value, keeps a scheme, runs a command.
    pub(super) fn activate(&mut self) {
        match self.selected_row() {
            Some(Row::Setting { section, at }) => {
                let setting = self.setting(section, at);
                match &setting.kind {
                    Kind::Flag => {
                        let (now, _) = self.value_of(section, at);
                        let now = matches!(now, Literal::Flag(true));
                        self.change(section, at, Some(Literal::Flag(!now)));
                    }
                    Kind::Choice(words) => self.cycle(section, at, words, 1),
                    Kind::Scheme => self.go_to_scheme(),
                    _ => self.begin_edit(section, at),
                }
            }
            Some(Row::Scheme(scheme)) => {
                self.outside.scheme = scheme;
                self.requests.push(Request::Keep(scheme));
                self.say(format!("The colour scheme is {}", scheme.name));
            }
            Some(Row::Action(action)) => self.requests.push(Request::Run(action.command())),
            _ => {}
        }
    }

    /// Moves the selection to the colour scheme that is in use.
    fn go_to_scheme(&mut self) {
        let rows = self.view().rows;
        let in_use = rows.iter().position(
            |row| matches!(row, Row::Scheme(scheme) if std::ptr::eq(*scheme, self.outside.scheme)),
        );
        if let Some(at) = in_use {
            self.selected = at;
            self.show_selected();
        }
    }

    /// Sets the choice to the word `by` places from the one it is.
    fn cycle(&mut self, section: usize, at: usize, words: &[&str], by: isize) {
        let (now, _) = self.value_of(section, at);
        let now = match &now {
            Literal::Text(word) => words.iter().position(|each| each == word).unwrap_or(0),
            _ => 0,
        };
        let count = words.len() as isize;
        let next = (now as isize + by).rem_euclid(count) as usize;
        self.change(section, at, Some(Literal::Text(words[next].to_owned())));
    }

    /// Asks for a setting to be set to `to`, or taken out of the file with
    /// `None`. Nothing is asked where the file has it so already.
    pub(super) fn change(&mut self, section: usize, at: usize, to: Option<Literal>) {
        let setting = self.setting(section, at);
        let (now, origin) = self.value_of(section, at);
        let path = setting.path();
        let said = match &to {
            Some(value) => {
                if now == *value && origin == super::Origin::File {
                    self.say(format!("{path} is {} already", shown(&setting.kind, value)));
                    return;
                }
                format!("{path} is now {}", shown(&setting.kind, value))
            }
            None => {
                if origin == super::Origin::Default {
                    self.say(format!("{path} has its default already"));
                    return;
                }
                let default = shown(&setting.kind, &setting.default);
                format!("{path} is back to its default, {default}")
            }
        };
        self.requests.push(Request::Set(SettingChange {
            table: setting.table.clone(),
            key: setting.key.to_owned(),
            to,
        }));
        self.say(said);
    }

    /// Delete and Backspace: the selected setting is taken out of the file.
    fn reset_selected(&mut self) {
        if self.focus != Focus::Rows {
            return;
        }
        if let Some(Row::Setting { section, at }) = self.selected_row() {
            self.change(section, at, None);
        }
    }

    /// Says something in the last row, until a key is pressed.
    pub(super) fn say(&mut self, text: String) {
        self.status = Some(Status { text, bad: false });
    }

    /// Begins to type the value of a setting, from what it is now.
    fn begin_edit(&mut self, section: usize, at: usize) {
        let (value, _) = self.value_of(section, at);
        let text: Vec<char> = typed(&value).chars().collect();
        self.edit = Some(Edit {
            row: Row::Setting { section, at },
            at: text.len(),
            text,
        });
        self.show_selected();
    }

    fn edit_key(&mut self, key: Key, mods: Mods) {
        let ctrl = mods.contains(Mods::CTRL);
        let Some(edit) = &mut self.edit else {
            return;
        };
        if mods.intersects(Mods::ALT | Mods::SUPER) {
            return;
        }
        match key {
            Key::Escape => self.edit = None,
            Key::Enter => self.apply_edit(),
            Key::Left => edit.at = edit.at.saturating_sub(1),
            Key::Right => edit.at = (edit.at + 1).min(edit.text.len()),
            Key::Home => edit.at = 0,
            Key::End => edit.at = edit.text.len(),
            Key::Char('a') if ctrl => edit.at = 0,
            Key::Char('e') if ctrl => edit.at = edit.text.len(),
            Key::Char('u') if ctrl => {
                edit.text.clear();
                edit.at = 0;
            }
            Key::Backspace if edit.at > 0 => {
                edit.at -= 1;
                edit.text.remove(edit.at);
            }
            Key::Delete if edit.at < edit.text.len() => {
                edit.text.remove(edit.at);
            }
            Key::Char(character) if !ctrl && !character.is_control() => {
                edit.text.insert(edit.at, character);
                edit.at += 1;
            }
            _ => {}
        }
    }

    /// Enter in the line that a value is typed on: checks what is typed
    /// against what the setting takes, and asks for it to be set. What
    /// is not one that the setting takes is told, and the line stays.
    fn apply_edit(&mut self) {
        let Some(edit) = &self.edit else {
            return;
        };
        let Row::Setting { section, at } = edit.row else {
            return;
        };
        let typed: String = edit.text.iter().collect();
        let setting = self.setting(section, at);
        match setting.parse(&typed) {
            Ok(value) => {
                self.edit = None;
                self.change(section, at, Some(value));
            }
            Err(why) => {
                let text = format!("{}: {why}", setting.path());
                self.status = Some(Status { text, bad: true });
            }
        }
    }

    // --- The search ---

    fn begin_search(&mut self) {
        self.filter = Filter::Typing(String::new());
        self.focus = Focus::Rows;
        self.selected = 0;
        self.top = 0;
    }

    /// Escape on the page: a search that was kept is left.
    fn leave_search(&mut self) {
        if self.filter != Filter::Off {
            self.filter = Filter::Off;
            self.selected = 0;
            self.top = 0;
        }
    }

    fn search_key(&mut self, key: Key, mods: Mods) {
        let ctrl = mods.contains(Mods::CTRL);
        let Filter::Typing(words) = &mut self.filter else {
            return;
        };
        if mods.intersects(Mods::ALT | Mods::SUPER) {
            return;
        }
        match key {
            Key::Escape => self.leave_search(),
            Key::Enter => {
                self.filter = if words.trim().is_empty() {
                    Filter::Off
                } else {
                    Filter::Kept(std::mem::take(words))
                };
                self.selected = 0;
                self.top = 0;
            }
            Key::Up => self.step(-1),
            Key::Down => self.step(1),
            Key::Char('p') if ctrl => self.step(-1),
            Key::Char('n') if ctrl => self.step(1),
            Key::Char('u') if ctrl => {
                words.clear();
                self.selected = 0;
                self.top = 0;
            }
            Key::Backspace => {
                words.pop();
                self.selected = 0;
                self.top = 0;
            }
            Key::Char(character) if !ctrl && !character.is_control() => {
                words.push(character);
                self.selected = 0;
                self.top = 0;
            }
            _ => {}
        }
    }

    // --- Moving ---

    /// Moves to the row `at`, or the last if there are not so many.
    fn go_to(&mut self, at: usize) {
        if self.focus == Focus::Sections && self.filter.words().trim().is_empty() {
            let part = if at == 0 { 0 } else { self.parts() - 1 };
            self.set_part(part);
            return;
        }
        let rows = self.view().rows.len();
        self.selected = at.min(rows.saturating_sub(1));
        self.show_selected();
    }

    /// Moves a page of lines down or up, to the row that is there.
    fn page(&mut self, down: bool) {
        let layout = Layout::of(self.size);
        let content = self.content(&layout);
        let Some(here) = content.spans.get(self.selected) else {
            return;
        };
        let body = usize::from(layout.body);
        let at = if down {
            let line = here.first + body;
            content.spans.iter().position(|span| span.first >= line)
        } else {
            let line = here.first.saturating_sub(body);
            content.spans.iter().rposition(|span| span.first <= line)
        };
        let fallback = if down {
            content.spans.len().saturating_sub(1)
        } else {
            0
        };
        self.selected = at.unwrap_or(fallback);
        self.show_selected();
    }

    /// Scrolls the lines, which `lines` is how many of, positive towards the
    /// first. The selection stays where it is.
    pub fn scroll(&mut self, lines: i32) {
        let layout = Layout::of(self.size);
        let content = self.content(&layout);
        let most = content.lines.len().saturating_sub(usize::from(layout.body));
        let top = self.top as i64 - i64::from(lines);
        self.top = top.clamp(0, most as i64) as usize;
    }

    /// Scrolls the lines the least that shows the selected row, as far as
    /// it fits, and the notes above the first row.
    pub(super) fn show_selected(&mut self) {
        let layout = Layout::of(self.size);
        let content = self.content(&layout);
        let Some(span) = content.spans.get(self.selected) else {
            self.top = 0;
            return;
        };
        let body = usize::from(layout.body);
        let end = span.first + span.count;
        if self.selected == 0 && end <= body {
            self.top = 0;
        } else if span.first < self.top {
            self.top = span.first;
        } else if end > self.top + body {
            self.top = (end - body).min(span.first);
        }
    }
}
