//! What a click does on the page.

use super::draw::Layout;
use super::{Filter, Focus, Row, SettingsPage};
use crate::config::described::Kind;

impl SettingsPage {
    /// Takes a press of the left button on the cell (`col`, `row`) of the
    /// page, which is the `clicks`th of a series of presses close in time
    /// and place.
    ///
    /// A click on a section shows it. A click on a row selects it, and does
    /// what choosing it does if it is a flag or a choice that the click is
    /// on the value of, a colour scheme, or a row that does something; a
    /// second click on a row that takes a value begins to type it. A click
    /// on the button that puts a setting back to its default does that.
    pub fn click(&mut self, col: u16, row: u16, clicks: u8) {
        self.status = None;
        let layout = Layout::of(self.size);
        let content = self.content(&layout);
        // A line that is typed is left by a click anywhere else.
        if self.edit.is_some() {
            self.edit = None;
        }
        if let Filter::Typing(words) = &self.filter {
            self.filter = if words.trim().is_empty() {
                Filter::Off
            } else {
                Filter::Kept(words.clone())
            };
        }
        let in_body = row >= layout.top && row < layout.top + layout.body;
        if !in_body {
            return;
        }
        let line = usize::from(row - layout.top);
        if layout.column > 0 && col < layout.column {
            let body = usize::from(layout.body);
            let first = if self.part < body {
                0
            } else {
                self.part + 1 - body
            };
            if first + line < self.parts() {
                self.set_part(first + line);
                self.focus = Focus::Sections;
            }
            return;
        }
        if col < layout.left {
            return;
        }
        let line = self.top.min(content.lines.len().saturating_sub(1)) + line;
        let Some(index) = content
            .spans
            .iter()
            .position(|span| line >= span.first && line < span.first + span.count)
        else {
            return;
        };
        let span = &content.spans[index];
        let (x, first_line) = (col - layout.left, line == span.first);
        let was_selected = index == self.selected;
        self.selected = index;
        self.focus = Focus::Rows;
        let on_reset = span.reset.is_some_and(|(from, to)| x >= from && x < to);
        let on_value = first_line && x >= span.value_at;
        let Some(clicked) = self.selected_row() else {
            return;
        };
        match clicked {
            Row::Setting { section, at } if on_reset => self.change(section, at, None),
            Row::Setting { section, at } => match &self.setting(section, at).kind {
                Kind::Flag | Kind::Choice(_) if on_value => self.activate(),
                Kind::Flag | Kind::Choice(_) | Kind::Scheme => {}
                _ if was_selected || clicks >= 2 => self.activate(),
                _ => {}
            },
            Row::Scheme(_) | Row::Action(_) => self.activate(),
            Row::Binding { .. } | Row::Profile(_) => {}
        }
        self.show_selected();
    }
}
