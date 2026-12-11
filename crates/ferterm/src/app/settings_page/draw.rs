//! How the page looks: where each part of it goes in the cells, and the
//! escape sequences that write what changed into a terminal.
//!
//! ```text
//!  Settings                                         / to search
//!  ───────────────┬─────────────────────────────────────────────
//!  ▎ Colours      │ ▎ scheme        Tabby Default
//!    Font         │   The colour scheme for the whole window ...
//!    Window       │   ● Tabby Default      ██████████████████
//!    ...          │     Dracula            ██████████████████
//!                 │
//!  Enter or Right to choose  Delete to reset  / search  q close
//! ```
//!
//! The colours are those of the window's scheme, asked for by their number
//! (and not as RGB), so that the page follows the scheme while another is
//! previewed: only the swatches of schemes are of colours of their own.

use ferterm_core::{Size, Terminal};

use super::canvas::{Canvas, Shade, Style};
use super::text::{cut, rgb, said, shown, wrap};
use super::{Action, Edit, Filter, Focus, Origin, Row, SettingsPage, Tone, View};
use crate::config::described::Kind;
use crate::config::{Literal, Scheme};

/// The narrowest pane that has a column of sections beside the rows.
const WIDE: u16 = 56;

/// How wide the column of sections is, with the room at its end.
const COLUMN: u16 = 16;

/// The most that the name of a setting takes of a row.
const MOST_NAME: usize = 26;

/// How many cells wide the swatches of a scheme are: sixteen colours and
/// the two of its background and text, each of two cells.
const SWATCH_CELLS: usize = 36;

/// Where each part of the page is, for a pane of some size.
#[derive(Clone, Copy, Debug)]
pub(super) struct Layout {
    pub size: Size,
    /// Whether the first row is the title and the search.
    pub header: bool,
    /// Whether there is a rule under it.
    pub rule: bool,
    /// Whether the last row is for what the page has to say.
    pub footer: bool,
    /// The first row of the body, and how many rows it has.
    pub top: u16,
    pub body: u16,
    /// How wide the column of sections is: none where it does not fit.
    pub column: u16,
    /// Where the rows start, and how wide they are.
    pub left: u16,
    pub width: u16,
}

impl Layout {
    pub fn of(size: Size) -> Layout {
        let Size { cols, rows } = size;
        let header = rows >= 4;
        let rule = rows >= 8;
        let footer = rows >= 6;
        let top = u16::from(header) + u16::from(rule);
        let body = rows.saturating_sub(top + u16::from(footer)).max(1);
        let column = if cols >= WIDE { COLUMN } else { 0 };
        let left = if column > 0 { column + 2 } else { 1 };
        let width = cols.saturating_sub(left + 1).max(1);
        Layout {
            size,
            header,
            rule,
            footer,
            top,
            body,
            column,
            left,
            width,
        }
    }
}

/// A piece of a line, in one style.
pub(super) type Seg = (String, Style);

/// Where a row is in what the right side shows, for a click to find it.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Span {
    /// The first line of the row, and how many it has.
    pub first: usize,
    pub count: usize,
    /// Where its value starts in the line, from the left of the rows.
    pub value_at: u16,
    /// Where the button that resets it is in the first line, if it has one:
    /// from where to where, from the left of the rows.
    pub reset: Option<(u16, u16)>,
}

/// Everything that the right side holds, as lines, and where each row is.
pub(super) struct Content {
    pub lines: Vec<Vec<Seg>>,
    pub spans: Vec<Span>,
}

/// What is built of one row.
struct Built {
    lines: Vec<Vec<Seg>>,
    value_at: u16,
    reset: Option<(u16, u16)>,
}

fn accent() -> Style {
    Style::fg(Shade::Ansi(4))
}

fn bad() -> Style {
    Style::fg(Shade::Ansi(1))
}

fn good() -> Style {
    Style::fg(Shade::Ansi(2))
}

fn pad(text: &str, width: usize) -> String {
    format!("{:<width$}", cut(text, width))
}

impl SettingsPage {
    /// Writes into `terminal` what is not there yet, and returns whether
    /// there was anything: a row that is as it was is not written again, and
    /// nothing is written when nothing changed.
    pub fn draw(&mut self, terminal: &mut Terminal) -> bool {
        let rows = usize::from(self.size.rows);
        let mut out = String::new();
        if terminal.size() != self.size {
            terminal.resize(self.size);
            self.written.clear();
        }
        if self.written.len() != rows {
            // A line that is as long as the pane is wide must not wrap.
            out.push_str("\x1b[?7l\x1b[2J");
            self.written = vec![String::new(); rows];
            self.cursor_shown = None;
            self.drawn = false;
        }
        let (canvas, cursor) = self.paint();
        for row in 0..self.size.rows {
            let now = canvas.sequences_of(row);
            if now != self.written[usize::from(row)] {
                out.push_str(&format!("\x1b[{};1H\x1b[2K{now}", row + 1));
                self.written[usize::from(row)] = now;
            }
        }
        if cursor != self.cursor_shown || !self.drawn {
            match cursor {
                Some((col, row)) => {
                    out.push_str(&format!("\x1b[{};{}H\x1b[?25h", row + 1, col + 1))
                }
                None => out.push_str("\x1b[?25l"),
            }
            self.cursor_shown = cursor;
        }
        self.drawn = true;
        if out.is_empty() {
            return false;
        }
        terminal.advance(out.as_bytes());
        true
    }

    /// The page as characters in cells, and where the cursor is if a line
    /// is being typed.
    fn paint(&self) -> (Canvas, Option<(u16, u16)>) {
        let layout = Layout::of(self.size);
        let Size { cols, rows } = self.size;
        let mut canvas = Canvas::new(cols, rows);
        let mut cursor = None;
        let content = self.content(&layout);
        if layout.header {
            cursor = self.paint_header(&mut canvas, &layout);
        }
        if layout.rule {
            let rule = "\u{2500}".repeat(usize::from(cols));
            canvas.put(1, 0, &rule, Style::dim());
            if layout.column > 0 {
                canvas.put(1, layout.column, "\u{252c}", Style::dim());
            }
        }
        if layout.column > 0 {
            self.paint_sections(&mut canvas, &layout);
        }
        let top = self.top.min(content.lines.len().saturating_sub(1));
        for line in 0..usize::from(layout.body) {
            let Some(segs) = content.lines.get(top + line) else {
                break;
            };
            let row = layout.top + line as u16;
            let mut col = layout.left;
            for (text, style) in segs {
                col = canvas.put(row, col, text, *style);
            }
        }
        if let Some(edit) = &self.edit
            && let Some(span) = self.selected_span(&content)
            && span.first >= top
            && span.first < top + usize::from(layout.body)
        {
            let row = layout.top + (span.first - top) as u16;
            let col = layout.left + span.value_at + edit.at as u16;
            if col < cols {
                cursor = Some((col, row));
            }
        }
        if layout.footer {
            self.paint_footer(&mut canvas, rows - 1);
        }
        (canvas, cursor)
    }

    fn selected_span<'a>(&self, content: &'a Content) -> Option<&'a Span> {
        content.spans.get(self.selected)
    }

    /// The title, and the search at its right. Returns where the cursor
    /// is, if the search is being typed.
    fn paint_header(&self, canvas: &mut Canvas, layout: &Layout) -> Option<(u16, u16)> {
        let cols = layout.size.cols;
        let mut col = canvas.put(0, 1, "Settings", Style::bold());
        if layout.column == 0 {
            let title = self.title_of(self.part);
            col = canvas.put(0, col, &format!(" \u{b7} {title}"), Style::PLAIN);
        }
        let room = usize::from(cols.saturating_sub(col + 3));
        let at = col + 2;
        match &self.filter {
            Filter::Off => {
                canvas.put(0, at, &cut("/ to search", room), Style::dim());
                None
            }
            Filter::Typing(text) => {
                let shown = cut(&format!("/ {text}"), room);
                let end = canvas.put(0, at, &shown, Style::bold());
                Some((end.min(cols - 1), 0))
            }
            Filter::Kept(text) => {
                let line = format!("/ {text}   Esc clears");
                canvas.put(0, at, &cut(&line, room), Style::dim());
                None
            }
        }
    }

    fn paint_sections(&self, canvas: &mut Canvas, layout: &Layout) {
        let body = usize::from(layout.body);
        let first = if self.part < body {
            0
        } else {
            self.part + 1 - body
        };
        let searching = !self.filter.words().trim().is_empty();
        for line in 0..body {
            let part = first + line;
            let row = layout.top + line as u16;
            canvas.put(row, layout.column, "\u{2502}", Style::dim());
            if part >= self.parts() {
                continue;
            }
            let title = cut(&self.title_of(part), usize::from(layout.column) - 3);
            if part == self.part && !searching {
                let focused = self.focus == Focus::Sections;
                let marker = if focused { accent() } else { Style::dim() };
                canvas.put(row, 1, "\u{258e}", marker);
                canvas.put(row, 3, &title, Style::bold());
            } else {
                canvas.put(row, 3, &title, Style::PLAIN);
            }
        }
    }

    /// The last row: what the page has to say, or else what the keys are.
    fn paint_footer(&self, canvas: &mut Canvas, row: u16) {
        let width = usize::from(self.size.cols.saturating_sub(2));
        match &self.status {
            Some(status) => {
                let style = if status.bad { bad() } else { good() };
                canvas.put(row, 1, &cut(&status.text, width), style);
            }
            None => {
                canvas.put(row, 1, &cut(&self.hint(), width), Style::dim());
            }
        }
    }

    /// What the keys do now.
    fn hint(&self) -> String {
        if let Some(edit) = &self.edit {
            let takes = match edit.row {
                Row::Setting { section, at } => self.setting(section, at).expected(),
                _ => String::new(),
            };
            return format!("Enter to apply, Esc to leave it: {takes}");
        }
        if let Filter::Typing(_) = self.filter {
            return "Enter to keep the search, Esc to clear it, Up and Down to move".to_owned();
        }
        if self.focus == Focus::Sections {
            return "Enter or Right to open the section  / search  q close".to_owned();
        }
        let hint = match self.selected_row() {
            Some(Row::Setting { section, at }) => match self.setting(section, at).kind {
                Kind::Flag => "Space to change",
                Kind::Choice(_) => "Left and Right to change",
                Kind::Scheme => "Enter to go to the schemes",
                _ => "Enter to type a value",
            },
            Some(Row::Scheme(_)) => "Enter to keep this scheme",
            Some(Row::Action(_)) => "Enter to do it",
            _ => "Up and Down to move",
        };
        let reset = match self.selected_row() {
            Some(Row::Setting { .. }) => "  Delete to reset",
            _ => "",
        };
        format!("{hint}{reset}  / search  q close")
    }

    // --- The rows ---

    /// What the right side holds with the page as it is: the notes, then
    /// every row, the selected one with all that it says.
    pub(super) fn content(&self, layout: &Layout) -> Content {
        let view = self.view();
        let width = usize::from(layout.width);
        let searching = !self.filter.words().trim().is_empty();
        let mut lines: Vec<Vec<Seg>> = Vec::new();
        for (note, tone) in &view.notes {
            let style = if *tone == Tone::Bad {
                bad()
            } else {
                Style::dim()
            };
            for line in wrap(note, width) {
                lines.push(vec![(line, style)]);
            }
        }
        if !view.notes.is_empty() {
            lines.push(Vec::new());
        }
        let name_width = self.name_width(&view, width, searching);
        let mut spans = Vec::new();
        for (index, row) in view.rows.iter().enumerate() {
            let selected = index == self.selected;
            let built = self.build(*row, selected, width, name_width, searching);
            spans.push(Span {
                first: lines.len(),
                count: built.lines.len(),
                value_at: built.value_at,
                reset: built.reset,
            });
            lines.extend(built.lines);
        }
        Content { lines, spans }
    }

    /// How wide the names are in what is shown: as the longest, within what
    /// leaves room for the value.
    fn name_width(&self, view: &View, width: usize, searching: bool) -> usize {
        let longest = view
            .rows
            .iter()
            .map(|row| self.name_of(*row, searching).chars().count())
            .max()
            .unwrap_or(0);
        (longest + 2).min(MOST_NAME).min(width / 2).max(4)
    }

    /// What a row is called in the first column.
    fn name_of(&self, row: Row, searching: bool) -> String {
        match row {
            Row::Setting { section, at } => {
                let setting = self.setting(section, at);
                if searching {
                    setting.path()
                } else {
                    setting.label.clone()
                }
            }
            Row::Scheme(scheme) => scheme.name.to_owned(),
            Row::Binding { mode, at } => self.outside.bindings[mode].1[at].0.clone(),
            Row::Profile(at) => self.outside.profiles[at].name.clone(),
            Row::Action(action) => action.label().to_owned(),
        }
    }

    /// The lines of a row.
    fn build(
        &self,
        row: Row,
        selected: bool,
        width: usize,
        name_width: usize,
        searching: bool,
    ) -> Built {
        let marker = if !selected {
            ("  ".to_owned(), Style::PLAIN)
        } else if self.focus == Focus::Rows {
            ("\u{258e} ".to_owned(), accent())
        } else {
            ("\u{258e} ".to_owned(), Style::dim())
        };
        let name = pad(&self.name_of(row, searching), name_width);
        let name_style = if selected {
            Style::bold()
        } else {
            Style::PLAIN
        };
        let room = width.saturating_sub(2);
        let plain = |lines: Vec<Vec<Seg>>| Built {
            lines,
            value_at: 2 + name_width as u16,
            reset: None,
        };
        match row {
            Row::Setting { section, at } => {
                self.build_setting(row, section, at, selected, width, name_width, &name, marker)
            }
            Row::Scheme(scheme) => {
                let in_use = std::ptr::eq(scheme, self.outside.scheme);
                let mark = if in_use { "\u{25cf} " } else { "  " };
                let words = pad(scheme.name, 24.min(room.saturating_sub(8)));
                let mut line = vec![marker, (mark.to_owned(), accent()), (words, name_style)];
                let used: usize = line.iter().map(|(text, _)| text.chars().count()).sum();
                line.extend(swatches(scheme, width.saturating_sub(used + 1)));
                plain(vec![line])
            }
            Row::Binding { mode, at } => {
                let (kind, bindings) = &self.outside.bindings[mode];
                let command = bindings[at].1;
                let how = format!("{:<8}", super::mode_name(*kind));
                let line = vec![
                    marker,
                    (how, Style::dim()),
                    (name, name_style),
                    (command.name().to_owned(), name_style),
                ];
                let about = vec![
                    ("  ".to_owned(), Style::PLAIN),
                    (cut(command.description(), room), Style::dim()),
                ];
                plain(vec![line, about])
            }
            Row::Profile(at) => {
                let runs = cut(
                    &self.outside.profiles[at].runs,
                    room.saturating_sub(name_width),
                );
                plain(vec![vec![marker, (name, name_style), (runs, Style::dim())]])
            }
            Row::Action(action) => {
                let label = format!("[ {} ]", action.label());
                let line = vec![marker, (cut(&label, room), name_style)];
                let place = match (action, &self.outside.file) {
                    (Action::OpenFile, Some(file)) => file.clone(),
                    (Action::OpenFile, None) => {
                        "This platform has no place for a config file.".to_owned()
                    }
                    (action, _) => action.command().description().to_owned(),
                };
                let about = vec![
                    ("  ".to_owned(), Style::PLAIN),
                    (cut(&place, room), Style::dim()),
                ];
                plain(vec![line, about])
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn build_setting(
        &self,
        row: Row,
        section: usize,
        at: usize,
        selected: bool,
        width: usize,
        name_width: usize,
        name: &str,
        marker: Seg,
    ) -> Built {
        let setting = self.setting(section, at);
        let (value, origin) = self.value_of(section, at);
        let name_style = if selected {
            Style::bold()
        } else {
            Style::PLAIN
        };
        let value_style = match origin {
            Origin::Default => Style::dim(),
            Origin::File => Style::PLAIN,
            Origin::Wrong(_) => Style::dim(),
        };
        let value_at = 2 + name_width;
        let mut line = vec![marker, (name.to_owned(), name_style)];
        let mut used = value_at;
        let editing: Option<&Edit> = self.edit.as_ref().filter(|edit| edit.row == row);
        if let Some(edit) = editing {
            let text: String = edit.text.iter().collect();
            used += text.chars().count();
            line.push((cut(&text, width.saturating_sub(value_at)), Style::bold()));
        } else {
            if setting.kind == Kind::Color
                && let Literal::Text(color) = &value
                && let Some([red, green, blue]) = rgb(color)
            {
                line.push(("  ".to_owned(), Style::on(Shade::Rgb(red, green, blue))));
                line.push((" ".to_owned(), Style::PLAIN));
                used += 3;
            }
            let text = cut(&shown(&setting.kind, &value), width.saturating_sub(used));
            used += text.chars().count();
            line.push((text, value_style));
            if let Origin::Wrong(wrong) = &origin {
                let said = format!("  the file has {wrong}, which this does not take");
                let said = cut(&said, width.saturating_sub(used));
                used += said.chars().count();
                line.push((said, bad()));
            }
        }
        // The button that puts the setting back to what it is without one.
        let mut reset = None;
        let button = "[reset]";
        let set = origin != Origin::Default;
        if selected && set && editing.is_none() && used + 2 + button.len() <= width {
            let at = (width - button.len()) as u16;
            let pad = at as usize - used;
            line.push((" ".repeat(pad), Style::PLAIN));
            line.push((button.to_owned(), Style::dim()));
            reset = Some((at, at + button.len() as u16));
        }
        let mut lines = vec![line];
        let about = wrap(&setting.about, width.saturating_sub(2));
        let dim = |text: &str| {
            vec![
                ("  ".to_owned(), Style::PLAIN),
                (text.to_owned(), Style::dim()),
            ]
        };
        if selected {
            lines.extend(about.iter().map(|text| dim(text)));
            let takes = format!(
                "Takes {}. It is {} without a setting.",
                setting.expected(),
                said(&setting.kind, &setting.default)
            );
            lines.push(Vec::new());
            lines.extend(
                wrap(&takes, width.saturating_sub(2))
                    .iter()
                    .map(|text| dim(text)),
            );
        } else if let Some(first) = about.first() {
            let more = about.len() > 1;
            let text = if more {
                format!("{first} \u{2026}")
            } else {
                first.clone()
            };
            lines.push(dim(&cut(&text, width.saturating_sub(2))));
        }
        Built {
            lines,
            value_at: value_at as u16,
            reset,
        }
    }
}

/// The colours of a scheme as swatches: its sixteen, then its background
/// and its text, each of two cells with a colour of its own behind it. As
/// many as fit in `room` cells.
fn swatches(scheme: &Scheme, room: usize) -> Vec<Seg> {
    let colors = scheme
        .ansi
        .iter()
        .copied()
        .chain([scheme.background, scheme.foreground]);
    let mut segs = Vec::new();
    for ([red, green, blue], taken) in colors.zip((0..).step_by(2)) {
        if taken + 2 > room.min(SWATCH_CELLS) {
            break;
        }
        segs.push(("  ".to_owned(), Style::on(Shade::Rgb(red, green, blue))));
    }
    segs
}
