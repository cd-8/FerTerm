//! Hint mode: the things a pane shows that a user is likely to want, each
//! under a short label of keys, and the choosing of one by typing its label.
//!
//! Nothing here needs a window, a shell or a clipboard. A [`Hints`] is made
//! from a terminal as it is at that moment, and from then on changes only
//! with the keys it is given. What a chosen hint is for, copying it or
//! opening it, is its owner's business: a [`Hint`] is the text and what
//! there is to open, taken apart already.
//!
//! ```text
//!   Compiling ferterm v0.1.0 (C:\Users\me\FerTerm)
//!                             ╰d───────────────╯
//! error: see https://example.com/E0425 and src/main.rs:12:5
//!            ╰s──────────────────────╯     ╰f─────────────╯
//! 82881a5 Tick scrollback memory in the plan
//! ╰a────╯
//! ```
//!
//! Its parts, by what each one knows:
//!
//! - `scan`: what an address, a path and a hash look like in a line of
//!   text, and what ends each of them.
//! - `labels`: which keys pick which hint.
//!
//! This file is which lines of the terminal are looked through, where on
//! the screen what was found lies, which of it is wanted most, and the
//! narrowing down as keys are typed.
//!
//! # What is looked through
//!
//! The lines that the viewport shows. A line too long for its row goes on
//! in the next one, and what is found may do so with it: its cells are a
//! `Span`, which can cover several rows. Such a line is read from where it
//! starts to where it ends, also outside the viewport, so that what lies
//! across the top or the bottom edge is found whole. That goes a screenful
//! past either edge and no further, and what would start or end beyond
//! that is left out rather than found in part. So the work is in step with
//! the size of the screen and never with the scrollback.
//!
//! # Only what can be seen
//!
//! What a hint picks is what the user can see on the screen. The text is
//! what a shell printed, and a shell can print characters that do not show:
//! an address the user knows and, in the cells after it, the rest of an
//! address to somewhere else. So a character that does not show is read as
//! the blank it looks like. It is part of nothing that is found, it ends
//! what is before it, and it keeps apart what is on either side of it,
//! exactly as a blank does: also where blanks are carried over, in a path
//! in quotes and in a prompt, which then have blanks there.
//!
//! A character is known not to show when its cell is concealed (`HIDDEN`),
//! or asks for one colour both for the character and for what lies behind
//! it: the same entry of the palette, or the same red, green and blue.
//! Exchanging the two (`INVERSE`) leaves them the same. The default colours
//! are not one colour: the default for text is another than the default
//! behind it.
//!
//! That is as far as a cell tells, and these are taken as shown:
//!
//! - text in a colour that the theme happens to give what lies behind it,
//!   as black is on a black background. Which colours a theme gives is not
//!   known here;
//! - one colour asked for in two ways, as an entry of the palette and as
//!   its red, green and blue, and two colours too near to tell apart;
//! - a character without a shape of its own, or with the shape of another.
//!
//! Whoever draws hint mode makes up for the first two: what a label is on
//! is to be drawn in colours of the theme's choosing, not of the cells', so
//! that what is about to be picked is in front of the user. And what lies
//! across an edge of the viewport is picked whole, the part out of view
//! with it.
//!
//! # The same thing twice
//!
//! What is shown in several places, such as a path that every line of a
//! build's output starts with, is one hint under one label, shown at each
//! of its places. Choosing any of them would give the same, and it keeps
//! the labels few and so short.
//!
//! # Which is wanted most
//!
//! Where there are more hints than keys, some labels are longer than
//! others, and the short ones go to what is nearest the bottom of the
//! screen: that is where the newest output is, the output of the command
//! just run, which is what a user most often turns to hint mode for.
//! Along a row they go from left to right, as it is read. No more than
//! `MOST` places are labelled, and those left out are the ones furthest
//! up.
//!
//! # Nothing is an error
//!
//! A screen with nothing to find gives hints of which there are none
//! ([`Hints::is_empty`]). A key that no label goes on with is not taken,
//! and there is always a key to take back, or else nothing to take.

mod labels;
mod scan;

use std::borrow::Cow;
use std::cmp::Reverse;
use std::collections::HashMap;
use std::ops::Range;

use ferterm_core::{Attrs, Cell, Color, Point, Span, Terminal};

use self::labels::Labels;

/// The keys that labels are made of unless a user has others: the home row,
/// then the row above it, then the row below.
pub const ALPHABET: &str = "asdfghjklqwertyuiopzxcvbnm";

/// No more places than this are labelled at a time: as many as two keys of
/// the built-in alphabet tell apart. A screen with more to find than that
/// is past being read by its labels.
const MOST: usize = 26 * 26;

/// What kind of thing a hint is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    /// An address on the web or of a file: `https://example.com/page`.
    Url,
    /// The path of a file or a directory, with the place in the file if
    /// one follows it: `src/main.rs:12:5`.
    Path,
    /// A hash as git prints it, in full or cut short: `82881a5`.
    Hash,
}

/// A place in a file, as compilers print it after the file's path.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Position {
    pub line: u32,
    pub column: Option<u32>,
}

/// A hint that was chosen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hint {
    pub kind: Kind,
    /// All of it, as the screen shows it: what copying it should give. Of
    /// a path in quotes, what is between them.
    pub text: String,
    /// What there is to open. For a path, the path alone, without the
    /// place in the file. For an address, the address with its scheme,
    /// which is `https://` where the screen shows none, as in
    /// `www.example.com`. For a hash, the hash.
    ///
    /// A path is as it is written: nothing has looked whether there is
    /// such a file, or what a relative one is relative to.
    pub target: String,
    /// The place in the file that followed a path. `None` for a path
    /// without one and for the other kinds.
    pub position: Option<Position>,
}

/// What a key typed in hint mode came to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Typed {
    /// Fewer hints are left to choose from: those whose labels go on with
    /// the key.
    Narrowed,
    /// The key was the last of a label. This is its hint.
    Chosen(Hint),
    /// No label goes on with the key. It was not taken, and everything is
    /// as it was.
    NoMatch,
}

/// One place where a hint that can still be chosen is shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Label<'a> {
    /// The cells of the hint there, in the terminal's numbered lines. They
    /// may start above the viewport and end below it.
    pub span: Span,
    pub kind: Kind,
    /// The keys of the label that have been typed.
    pub typed: &'a str,
    /// The keys still to type. None only for the hint that was chosen.
    pub rest: &'a str,
}

/// The hints of one terminal as it was when they were looked for, and the
/// keys typed so far towards the label of one.
///
/// The terminal is not looked at again. Once its content, its size or its
/// viewport has changed, the cells of the hints are those of other text:
/// look again, with [`Hints::find`], and go on in what that gives with
/// [`Hints::resume`].
#[derive(Clone, Debug)]
pub struct Hints {
    /// What there is to choose, the most wanted first.
    hints: Vec<Entry>,
    /// The label of each, in the same order.
    labels: Labels,
    /// Where they are shown, in reading order: the cells, and the index of
    /// the hint that is shown there.
    places: Vec<(Span, usize)>,
    /// The text of every hint, end to end.
    text: String,
    /// The keys typed so far: what some label starts with, or nothing.
    typed: String,
}

/// One thing to choose.
#[derive(Clone, Debug)]
struct Entry {
    kind: Kind,
    /// Where its text is in `Hints::text`.
    text: Range<usize>,
    /// How many bytes of that text, from the first, are what there is to
    /// open.
    target: usize,
    position: Option<Position>,
    /// An address shown without its scheme.
    bare: bool,
}

impl Hints {
    /// Looks through what `terminal` shows and gives every address, path
    /// and hash there a label made of the keys of `alphabet`. `scan`
    /// documents what counts as each of them.
    ///
    /// `alphabet` is the keys in the order they are liked: the first of
    /// them label what is wanted most. [`ALPHABET`] is the one to pass
    /// unless the user has another. A key in it twice counts once, blanks
    /// are not keys, and with fewer than two keys left it stands for
    /// [`ALPHABET`].
    ///
    /// This takes time in step with the size of the screen, whatever is on
    /// it, and is meant for a key press.
    pub fn find(terminal: &Terminal, alphabet: &str) -> Hints {
        Hints::find_where(terminal, alphabet, |_| true)
    }

    /// As [`Hints::find`], with a label only for what `wanted` says yes to:
    /// the things that are of use for what is to be done with the one
    /// chosen. The rest might as well not be on the screen, so the labels
    /// are as few and as short as the wanted things allow.
    pub fn find_where(
        terminal: &Terminal,
        alphabet: &str,
        wanted: impl Fn(&Hint) -> bool,
    ) -> Hints {
        let (mut shown, text) = read(terminal);
        shown.retain(|shown| wanted(&hint_of(&shown.entry, &text)));
        // The nearest to the bottom first. The sort keeps those of one
        // row in the order they were found in, which is left to right.
        shown.sort_by_key(|shown| Reverse(shown.span.start.line));
        shown.truncate(MOST);

        let mut hints: Vec<Entry> = Vec::new();
        let mut places = Vec::with_capacity(shown.len());
        let mut known: HashMap<(Kind, &str), usize> = HashMap::new();
        for Shown { span, entry } in shown {
            let same = (entry.kind, &text[entry.text.clone()]);
            let index = *known.entry(same).or_insert_with(|| {
                hints.push(entry);
                hints.len() - 1
            });
            places.push((span, index));
        }
        places.sort_by_key(|&(span, _)| span.start);
        Hints {
            labels: Labels::new(alphabet, hints.len()),
            hints,
            places,
            text,
            typed: String::new(),
        }
    }

    /// True when there is nothing to choose: nothing was found.
    pub fn is_empty(&self) -> bool {
        self.hints.is_empty()
    }

    /// Takes a key typed towards a label and says what it came to.
    ///
    /// Keys are the characters of the alphabet as they are written in it:
    /// `a` and `A` are two keys. After a hint was chosen no key is taken,
    /// until the last one is taken back.
    pub fn type_key(&mut self, key: char) -> Typed {
        let before = self.typed.len();
        self.typed.push(key);
        let mut left = (0..self.hints.len()).filter(|&hint| self.is_left(hint));
        match left.next() {
            // No label is the start of another, so one that has been
            // typed in full is the only one left.
            Some(hint) if self.labels.get(hint) == self.typed => Typed::Chosen(self.hint(hint)),
            Some(_) => Typed::Narrowed,
            None => {
                self.typed.truncate(before);
                Typed::NoMatch
            }
        }
    }

    /// Takes the last key back, which leaves to choose from what there was
    /// before it. Returns false if no key was typed, having done nothing.
    pub fn take_back(&mut self) -> bool {
        self.typed.pop().is_some()
    }

    /// Goes on from where the user was in `before`, the hints of the same
    /// terminal as it was a moment earlier: the keys typed there are typed
    /// here, if they still mean what they meant. Call it on hints that have
    /// just been found, with no key typed yet.
    ///
    /// The keys mean the same when each thing they leave to choose from
    /// here is one they left to choose from there, under the label it had,
    /// and there is such a thing. Where on the screen it is shown may be
    /// different, and what has left the screen since is no longer among
    /// them. Otherwise nothing is typed here. Labels go by where things
    /// are, so one thing more at the bottom of the screen gives every other
    /// thing another label, and keys typed towards what a label was on
    /// would pick out something else now.
    pub fn resume(&mut self, before: &Hints) {
        let typed = before.typed.as_str();
        if typed.is_empty() {
            return;
        }
        let (here, there) = (self.left_after(typed), before.left_after(typed));
        if !here.is_empty() && here.iter().all(|thing| there.contains(thing)) {
            self.typed.clear();
            self.typed.push_str(typed);
        }
    }

    /// What there is to choose from once `keys` are typed: each thing as
    /// its label, its kind and its text.
    fn left_after(&self, keys: &str) -> Vec<(&str, Kind, &str)> {
        let labelled = self.hints.iter().enumerate().map(|(hint, entry)| {
            let text = &self.text[entry.text.clone()];
            (self.labels.get(hint), entry.kind, text)
        });
        labelled
            .filter(|(label, ..)| label.starts_with(keys))
            .collect()
    }

    /// Every place where a hint that can still be chosen is shown, in
    /// reading order: all of them before a key is typed, and then those
    /// whose labels start with the keys typed. This is all that drawing
    /// hint mode has to know.
    pub fn labels(&self) -> impl Iterator<Item = Label<'_>> {
        self.places.iter().filter_map(|&(span, hint)| {
            let (typed, rest) = self.labels.get(hint).split_at_checked(self.typed.len())?;
            (typed == self.typed).then_some(Label {
                span,
                kind: self.hints[hint].kind,
                typed,
                rest,
            })
        })
    }

    /// Whether the label of hint `hint` starts with the keys typed.
    fn is_left(&self, hint: usize) -> bool {
        self.labels.get(hint).starts_with(self.typed.as_str())
    }

    /// Hint `index` as it is handed to whoever chose it.
    fn hint(&self, index: usize) -> Hint {
        hint_of(&self.hints[index], &self.text)
    }
}

/// What `entry` is to whoever is handed it, its text being where the entry
/// says in `text`.
fn hint_of(entry: &Entry, text: &str) -> Hint {
    let text = &text[entry.text.clone()];
    let target = &text[..entry.target];
    Hint {
        kind: entry.kind,
        text: text.to_owned(),
        target: if entry.bare {
            format!("https://{target}")
        } else {
            target.to_owned()
        },
        position: entry.position,
    }
}

/// Something found on the screen: where it is, and what it is.
struct Shown {
    span: Span,
    entry: Entry,
}

/// Everything found in what `terminal` shows, in reading order, and the
/// text that the entries are given as parts of.
fn read(terminal: &Terminal) -> (Vec<Shown>, String) {
    let held = terminal.lines();
    let rows = u64::from(terminal.size().rows);
    let top = terminal.viewport_top();
    let view = top..top.saturating_add(rows).min(held.end);
    // How far a line of text is followed out of view: a screenful.
    let reach =
        top.saturating_sub(rows).max(held.start)..view.end.saturating_add(rows).min(held.end);

    let (mut shown, mut text) = (Vec::new(), String::new());
    let (mut line, mut found) = (Line::default(), Vec::new());
    // The line of text that the top row is part of may start above it.
    let mut first = view.start;
    while first > reach.start && terminal.line_wrapped(first - 1) {
        first -= 1;
    }
    while first < view.end {
        let mut last = first;
        while last + 1 < reach.end && terminal.line_wrapped(last) {
            last += 1;
        }
        // Where the line goes on past what is read of it, there is no
        // telling where something that touches that end stops.
        let cut_start = first > held.start && terminal.line_wrapped(first - 1);
        let cut_end = last + 1 < held.end && terminal.line_wrapped(last);
        line.read(terminal, first, last);
        let whole = line.whole(cut_start, cut_end);

        found.clear();
        scan::scan(&line.chars, &mut found);
        for found in &found {
            let chars = found.chars.clone();
            let cells = &line.cells[chars.clone()];
            let (Some(start), Some(end)) = (cells.first(), cells.last()) else {
                continue;
            };
            let span = Span {
                start: start.start,
                end: end.end,
            };
            let in_view = span.end.line >= view.start && span.start.line < view.end;
            if !in_view || chars.start < whole.start || chars.end > whole.end {
                continue;
            }
            let bytes = |chars: &[char]| chars.iter().map(|c| c.len_utf8()).sum::<usize>();
            let from = text.len();
            text.extend(&line.chars[chars.clone()]);
            let entry = Entry {
                kind: found.kind,
                text: from..text.len(),
                target: bytes(&line.chars[chars.start..][..found.target]),
                position: found.position,
                bare: found.bare,
            };
            shown.push(Shown { span, entry });
        }
        first = last + 1;
    }
    (shown, text)
}

/// A line of text, or a part of one, as the screen shows it: its
/// characters, with a blank for each that does not show, and the cells
/// that each of them is in.
#[derive(Default)]
struct Line {
    chars: Vec<char>,
    /// As many as `chars`.
    cells: Vec<Span>,
}

impl Line {
    /// Makes this the text of the lines numbered `first` to `last`, of
    /// which all but the last wrapped. The memory it holds is used again.
    fn read(&mut self, terminal: &Terminal, first: u64, last: u64) {
        self.chars.clear();
        self.cells.clear();
        for line in first..=last {
            let all = Span {
                start: Point::new(line, 0),
                end: Point::new(line, u16::MAX),
            };
            let row = looks(terminal, line);
            let row: &[Cell] = &row;
            for (ch, cells) in terminal.char_cells(all) {
                // Only a line break is in no cell, and there is none within
                // a line.
                let Some(cells) = cells else { continue };
                // A character of two cells looks as the first of them does,
                // and one whose cell is not there to look at does not show.
                let shown = row.get(usize::from(cells.start.col)).is_some_and(shows);
                self.chars.push(if shown { ch } else { ' ' });
                self.cells.push(cells);
            }
        }
    }

    /// The characters among which anything found is sure to be whole,
    /// given whether the text goes on before what was read of it and
    /// after: those from the first blank on, and up to the last.
    fn whole(&self, cut_start: bool, cut_end: bool) -> Range<usize> {
        let blank = |c: &char| c.is_whitespace();
        let (mut start, mut end) = (0, self.chars.len());
        if cut_start {
            start = self.chars.iter().position(blank).unwrap_or(end);
        }
        if cut_end {
            end = self.chars.iter().rposition(blank).unwrap_or(0);
        }
        start..end
    }
}

/// The cells of the line numbered `line`, which tell what shows there.
///
/// A line in view is asked for as the row of the viewport that it is on,
/// whose cells the terminal lends wherever the viewport is. Any other is
/// asked for by its number, which for a line in scrollback gives cells made
/// for the call: that is a line which text in view runs on from or into. So
/// the cells of a line are asked for once, and never once a character.
fn looks(terminal: &Terminal, line: u64) -> Cow<'_, [Cell]> {
    let row = line.checked_sub(terminal.viewport_top());
    match row.and_then(|row| u16::try_from(row).ok()) {
        Some(row) if row < terminal.size().rows => Cow::Borrowed(terminal.row(row)),
        _ => terminal.line(line),
    }
}

/// Whether the character in `cell` shows, as far as the cell tells: not if
/// it is concealed, and not in a colour that is asked for behind it as
/// well. `Default` is no such colour: it is one for text and another behind
/// it.
fn shows(cell: &Cell) -> bool {
    let on_itself = cell.fg == cell.bg && cell.fg != Color::Default;
    !cell.attrs.contains(Attrs::HIDDEN) && !on_itself
}

#[cfg(test)]
mod tests;
