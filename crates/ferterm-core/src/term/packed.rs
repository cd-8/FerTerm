//! Lines of cells at rest, kept small.
//!
//! A line that has left the screen no longer changes, and its cells say the
//! same things over and over: those after its text are blank, and those of
//! its text mostly look alike. So a line is kept here as two things. Its
//! text: the character of each cell in turn. And its looks: runs, each
//! telling how many characters in a row have the same colours and
//! attributes. A double-width character is kept once, for both its cells, and
//! the blank cells that end a line are not kept at all.
//!
//! Nothing is lost by it. A line reads back cell for cell as the row it was
//! made from, whatever that row held, and its text is read as `row` reads
//! the text of that row.
//!
//! Every line that scrolls off the screen is packed on its way, while the
//! child's output is being applied. That is why some of what follows is
//! written with more of an eye on what it costs than is usual here.

use std::iter;
use std::mem;
use std::ops::Range;
use std::str;

use super::row::Row;
use crate::{Attrs, Cell, Color};

/// The marks of the two halves of a double-width character.
const PAIR: Attrs = Attrs::WIDE.union(Attrs::WIDE_SPACER);

/// Lines kept one after another, in the order they were added.
#[derive(Default)]
pub(super) struct Lines {
    /// The characters of every line, end to end.
    text: String,
    /// What goes with the text of every line, end to end: nothing for a
    /// line that did not wrap and whose cells are all plain, and otherwise a
    /// byte of flags followed by the line's runs.
    looks: Vec<u8>,
    /// Where each line ends in the two. It starts where the one before it
    /// ends.
    ends: Vec<End>,
    /// No line has more cells before the blank ones that end it than this.
    widest: usize,
}

/// Where a line ends in `Lines::text` and in `Lines::looks`. Four bytes each
/// are plenty for the few hundred lines that a `Lines` is given. One given
/// more than they can count would read as blank the lines past that point.
#[derive(Clone, Copy, Default)]
struct End {
    text: u32,
    looks: u32,
}

/// The flag of a line that wrapped.
const WRAPPED: u8 = 1;

impl Lines {
    /// No lines, with room for as many as `other` has, of the same kind and
    /// then some.
    pub fn with_room_of(other: &Lines) -> Lines {
        let room = |used: usize| used + used / 8;
        Lines {
            text: String::with_capacity(room(other.text.len())),
            looks: Vec::with_capacity(room(other.looks.len())),
            ends: Vec::with_capacity(other.ends.len()),
            widest: 0,
        }
    }

    pub fn len(&self) -> usize {
        self.ends.len()
    }

    pub fn is_empty(&self) -> bool {
        self.ends.is_empty()
    }

    /// Adds `row` as the last line. Returns how many of the row's cells had
    /// to be kept for that: the cells after them are all empty ones.
    pub fn push(&mut self, row: &Row) -> usize {
        let looks_before = self.looks.len();
        self.looks.push(if row.wrapped() { WRAPPED } else { 0 });

        let written = written(row.cells());
        self.widest = self.widest.max(written.len());
        self.text.reserve(written.len() + BATCH);
        let mut batch = Batch::new();
        // The run that the cells taken so far end with.
        let mut run = Run {
            look: PLAIN,
            len: 0,
        };
        let mut cells = written;
        while let Some(first) = cells.first() {
            // Most of what a terminal shows is ASCII, which is taken a
            // batch at a time. The rest is taken with more care.
            let ascii = batch.fill(cells);
            let (look, taken) = if ascii > 0 {
                (Look::of(first), ascii)
            } else {
                batch.empty_into(&mut self.text);
                let (look, mut alike) = Look::of_first(cells);
                if look.wide {
                    let firsts = cells[..alike].iter().step_by(2);
                    self.text.extend(firsts.map(|cell| cell.ch));
                } else {
                    // Not past the next cell that a batch can start with.
                    let batched = cells[1..alike].iter().position(|cell| cell.ch.is_ascii());
                    alike = batched.map_or(alike, |batched| batched + 1);
                    self.text.extend(cells[..alike].iter().map(|cell| cell.ch));
                }
                (look, alike)
            };
            if batch.is_full() {
                batch.empty_into(&mut self.text);
            }
            if look != run.look {
                run.write(&mut self.looks);
                run = Run { look, len: 0 };
            }
            run.len += if look.wide { taken / 2 } else { taken };
            cells = &cells[taken..];
        }
        batch.empty_into(&mut self.text);
        // Characters that no run speaks of are plain, so the last run need
        // not be kept if it is.
        if run.look != PLAIN {
            run.write(&mut self.looks);
        }
        // And a line with nothing to tell but its text keeps only that.
        if self.looks.len() == looks_before + 1 && !row.wrapped() {
            self.looks.truncate(looks_before);
        }
        self.end_line();
        written.len()
    }

    /// Removes the last line.
    pub fn pop(&mut self) {
        self.ends.pop();
        let end = self.ends.last().copied().unwrap_or_default();
        self.text.truncate(end.text as usize);
        self.looks.truncate(end.looks as usize);
    }

    /// Line `index`, counted from the first, as a line of `cols` cells: the
    /// cells of the row it was made from, which must not be more than that,
    /// and blank cells after them.
    pub fn get(&self, index: usize, cols: usize) -> Option<Line<'_>> {
        let end = *self.ends.get(index)?;
        let start = match index.checked_sub(1) {
            Some(before) => *self.ends.get(before)?,
            None => End::default(),
        };
        Some(Line {
            text: self.text.get(start.text as usize..end.text as usize)?,
            looks: self.looks.get(start.looks as usize..end.looks as usize)?,
            cols,
        })
    }

    /// Cuts every line off after `cols` cells, as `Row::set_cols` cuts a
    /// row.
    pub fn narrow(&mut self, cols: usize) {
        if self.widest <= cols {
            return;
        }
        let mut narrowed = Lines::with_room_of(self);
        let mut row = Row::default();
        for index in 0..self.len() {
            let Some(line) = self.get(index, cols) else {
                continue;
            };
            let width = line.width();
            if width <= cols {
                // As it is.
                narrowed.widest = narrowed.widest.max(width);
                narrowed.text.push_str(line.text);
                narrowed.looks.extend_from_slice(line.looks);
                narrowed.end_line();
            } else if line.has_whole_pairs() {
                line.cut_into(cols, &mut narrowed);
            } else {
                // How such a line is cut is for `row` to know.
                let whole = Line {
                    cols: width,
                    ..line
                };
                whole.unpack(&mut row);
                row.set_cols(cols);
                narrowed.push(&row);
            }
        }
        narrowed.shrink_to_fit();
        *self = narrowed;
    }

    /// Gives back the memory that is held for lines yet to be added.
    pub fn shrink_to_fit(&mut self) {
        self.text.shrink_to_fit();
        self.looks.shrink_to_fit();
        self.ends.shrink_to_fit();
    }

    /// Makes what was added to `text` and `looks` since the last line ended
    /// the next line.
    fn end_line(&mut self) {
        let end = |len: usize| u32::try_from(len).unwrap_or(u32::MAX);
        self.ends.push(End {
            text: end(self.text.len()),
            looks: end(self.looks.len()),
        });
    }
}

/// True for a cell that has had nothing done to its looks.
fn is_plain(cell: &Cell) -> bool {
    matches!(cell.fg, Color::Default) & matches!(cell.bg, Color::Default) & cell.attrs.is_empty()
}

/// True for two cells that look alike.
fn alike(a: &Cell, b: &Cell) -> bool {
    (a.fg == b.fg) & (a.bg == b.bg) & (a.attrs == b.attrs)
}

/// The cells of a row that have to be kept: all but the blank ones at its
/// end.
fn written(cells: &[Cell]) -> &[Cell] {
    let is_blank = |cell: &Cell| (cell.ch == ' ') & is_plain(cell);
    // Most rows end with many blank cells, and they go several at a time,
    // with no decision to make in between, in a fraction of the time they
    // take one by one.
    let mut len = cells.len();
    while let Some(several) = cells[..len].last_chunk::<16>() {
        let all_blank = several.iter().fold(true, |all, cell| all & is_blank(cell));
        if !all_blank {
            break;
        }
        len -= several.len();
    }
    let last = cells[..len].iter().rposition(|cell| !is_blank(cell));
    &cells[..last.map_or(0, |last| last + 1)]
}

/// How many characters a batch holds.
const BATCH: usize = 64;

/// Characters on their way into the text of a line. ASCII is gathered here
/// and goes on to the text a batch at a time, which is done sooner than
/// character by character. It is never full when it is not being added to.
struct Batch {
    /// Never anything but ASCII: the characters gathered, and after them
    /// whatever was there before.
    bytes: [u8; BATCH],
    /// How many characters are gathered.
    len: usize,
}

impl Batch {
    fn new() -> Self {
        Self {
            bytes: [0; BATCH],
            len: 0,
        }
    }

    /// Gathers the characters of the cells that `cells` starts with, for as
    /// long as they are ASCII in cells that look like the first, and as far
    /// as there is room. Returns how many that is. It is none if the first
    /// cell holds no ASCII or is marked as the first half of a double-width
    /// character: neither is for a batch.
    fn fill(&mut self, cells: &[Cell]) -> usize {
        match cells.first() {
            Some(first) if first.attrs.contains(Attrs::WIDE) => 0,
            // The looks of most cells, in the form that is soonest checked.
            Some(first) if is_plain(first) => self.fill_while(cells, is_plain),
            Some(first) => self.fill_while(cells, |cell| alike(cell, first)),
            None => 0,
        }
    }

    fn fill_while(&mut self, cells: &[Cell], wanted: impl Fn(&Cell) -> bool) -> usize {
        let mut taken = 0;
        for (byte, cell) in self.bytes[self.len..].iter_mut().zip(cells) {
            if !(cell.ch.is_ascii() & wanted(cell)) {
                break;
            }
            *byte = cell.ch as u8;
            taken += 1;
        }
        self.len += taken;
        taken
    }

    fn is_full(&self) -> bool {
        self.len == BATCH
    }

    /// Adds the characters gathered to `text` and starts over without any.
    fn empty_into(&mut self, text: &mut String) {
        // All of a batch goes in, and what it holds beyond the characters
        // gathered comes off again: a copy that is always as long is done
        // sooner than one of just the right length.
        let text_len = text.len();
        text.push_str(str::from_utf8(&self.bytes).unwrap_or_default());
        text.truncate(text_len + mem::take(&mut self.len));
    }
}

/// What the cells of a run have in common.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Look {
    fg: Color,
    bg: Color,
    /// Without the mark of either half of a double-width character, when
    /// `wide` tells of them.
    attrs: Attrs,
    /// Each character is double-width and stands for two cells: the one
    /// that holds it and the second half after it.
    wide: bool,
}

/// The look of a cell that has had nothing done to it.
const PLAIN: Look = Look {
    fg: Color::Default,
    bg: Color::Default,
    attrs: Attrs::empty(),
    wide: false,
};

impl Look {
    /// The look of a character that `cell` holds by itself.
    fn of(cell: &Cell) -> Look {
        Look {
            fg: cell.fg,
            bg: cell.bg,
            attrs: cell.attrs,
            wide: false,
        }
    }

    /// The look of the character that `cells` starts with, and how many
    /// cells from there on are found to hold characters of that look and
    /// nothing else: those of the first character at least. `cells` must
    /// not be empty.
    fn of_first(cells: &[Cell]) -> (Look, usize) {
        let Some(first) = cells.first() else {
            return (PLAIN, 0);
        };
        if !first.attrs.contains(Attrs::WIDE) {
            let other = cells.iter().position(|cell| !alike(cell, first));
            return (Look::of(first), other.unwrap_or(cells.len()));
        }

        // Only a cell followed by exactly the second half that belongs to
        // it is kept as one character for two cells. Whatever else a row
        // may hold is kept cell by cell, marks and all.
        let narrow = first.attrs - Attrs::WIDE;
        let second_half = Cell {
            ch: ' ',
            attrs: narrow | Attrs::WIDE_SPACER,
            ..*first
        };
        let whole = |pair: &&[Cell; 2]| alike(&pair[0], first) & (pair[1] == second_half);
        let (pairs, _) = cells.as_chunks();
        match pairs.iter().take_while(whole).count() {
            0 => (Look::of(first), 1),
            pairs => {
                let look = Look {
                    attrs: narrow,
                    wide: true,
                    ..Look::of(first)
                };
                (look, 2 * pairs)
            }
        }
    }
}

/// Characters in a row that look alike.
///
/// It is kept as a byte that tells what follows, a byte for its length less
/// one, and then only what is not plain about it: a colour as its palette
/// index or as red, green and blue, the attributes as two bytes.
struct Run {
    look: Look,
    /// How many characters it has.
    len: usize,
}

impl Run {
    /// The most characters that one run can count. A longer stretch is kept
    /// as several runs.
    const LIMIT: usize = 256;

    /// The most bytes that a run is kept as.
    const BYTES: usize = 10;

    // What the first byte tells: how each colour is kept, in two bits each,
    // whether attributes are, and whether the characters are double-width.
    const INDEXED: u8 = 1;
    const RGB: u8 = 2;
    const BG_SHIFT: u8 = 2;
    const ATTRS: u8 = 1 << 4;
    const WIDE: u8 = 1 << 5;

    /// Adds the run to `looks`: nothing if it is empty, and several runs if
    /// it is longer than one can be.
    fn write(&self, looks: &mut Vec<u8>) {
        if self.len == 0 {
            return;
        }
        let Look {
            fg,
            bg,
            attrs,
            wide,
        } = self.look;
        // Everything a run can have is put down, each thing right after
        // what is kept of the one before, so that what is not kept is
        // written over or left behind.
        let mut bytes = [0; Self::BYTES];
        let mut used = 2;
        let mut tells = u8::from(wide) * Self::WIDE;
        for (colour, shift) in [(fg, 0), (bg, Self::BG_SHIFT)] {
            let (kept_as, kept, value) = match colour {
                Color::Default => (0, 0, [0; 3]),
                Color::Indexed(index) => (Self::INDEXED, 1, [index, 0, 0]),
                Color::Rgb(r, g, b) => (Self::RGB, 3, [r, g, b]),
            };
            tells |= kept_as << shift;
            bytes[used..used + 3].copy_from_slice(&value);
            used += kept;
        }
        bytes[used..used + 2].copy_from_slice(&attrs.bits().to_le_bytes());
        if !attrs.is_empty() {
            tells |= Self::ATTRS;
            used += 2;
        }
        bytes[0] = tells;

        let mut left = self.len;
        while left > 0 {
            let len = left.min(Self::LIMIT);
            left -= len;
            bytes[1] = (len - 1) as u8;
            // All of it goes in and the part that is not kept comes off
            // again, as with a batch of text.
            let looks_len = looks.len();
            looks.extend_from_slice(&bytes);
            looks.truncate(looks_len + used);
        }
    }

    /// Takes the first run off `looks`, as it is kept: what its first byte
    /// tells, how many characters it has, and the bytes after these two.
    /// `None` when there is no run, or not a whole one.
    fn take<'a>(looks: &mut &'a [u8]) -> Option<(u8, usize, &'a [u8])> {
        let (&[tells, len], rest) = looks.split_first_chunk()?;
        // How many bytes a colour takes, by how it is kept.
        let kept = |colour: u8| [0, 1, 3, 0][usize::from(colour & 3)];
        let attrs = if tells & Self::ATTRS != 0 { 2 } else { 0 };
        let bytes = kept(tells) + kept(tells >> Self::BG_SHIFT) + attrs;
        let (bytes, rest) = rest.split_at_checked(bytes)?;
        *looks = rest;
        Some((tells, usize::from(len) + 1, bytes))
    }

    /// Takes the first run off `looks`. `None` when there is none, or not a
    /// whole one.
    fn read(looks: &mut &[u8]) -> Option<Run> {
        let (tells, len, mut bytes) = Self::take(looks)?;
        let mut colour = |kept_as: u8| {
            Some(match kept_as & 3 {
                Self::INDEXED => {
                    let (&[index], rest) = bytes.split_first_chunk()?;
                    bytes = rest;
                    Color::Indexed(index)
                }
                Self::RGB => {
                    let (&[r, g, b], rest) = bytes.split_first_chunk()?;
                    bytes = rest;
                    Color::Rgb(r, g, b)
                }
                _ => Color::Default,
            })
        };
        let fg = colour(tells)?;
        let bg = colour(tells >> Self::BG_SHIFT)?;
        let attrs = match bytes.first_chunk() {
            Some(&bits) if tells & Self::ATTRS != 0 => u16::from_le_bytes(bits),
            _ => 0,
        };
        Some(Run {
            look: Look {
                fg,
                bg,
                attrs: Attrs::from_bits_retain(attrs),
                wide: tells & Self::WIDE != 0,
            },
            len,
        })
    }
}

/// How many cells each character of a line stands for, one character after
/// another. This is all that reading the text of a line needs of its looks.
#[derive(Clone)]
struct Widths<'a> {
    /// The runs not yet begun.
    rest: &'a [u8],
    /// How many cells a character of the run being read stands for, and how
    /// many of its characters are still to come.
    cells: usize,
    left: usize,
}

impl<'a> Widths<'a> {
    fn new(runs: &'a [u8]) -> Self {
        Self {
            rest: runs,
            cells: 1,
            left: 0,
        }
    }

    /// How many cells the next character stands for.
    fn next(&mut self) -> usize {
        if self.left == 0 {
            self.begin_run();
        }
        self.left -= 1;
        self.cells
    }

    /// Passes over the next `count` characters. Returns how many cells they
    /// stand for.
    fn skip(&mut self, mut count: usize) -> usize {
        let mut cells = 0;
        while count > 0 {
            if self.left == 0 {
                self.begin_run();
            }
            let passed = count.min(self.left);
            cells += passed * self.cells;
            self.left -= passed;
            count -= passed;
        }
        cells
    }

    /// Goes on to the next run. The characters after the last run are
    /// plain, however many there are.
    fn begin_run(&mut self) {
        (self.cells, self.left) = match Run::take(&mut self.rest) {
            Some((tells, len, _)) if tells & Run::WIDE != 0 => (2, len),
            Some((_, len, _)) => (1, len),
            None => (1, usize::MAX),
        };
    }
}

/// One of the lines of a `Lines`, to be read.
#[derive(Clone, Copy)]
pub(super) struct Line<'a> {
    text: &'a str,
    looks: &'a [u8],
    /// How many cells the line is read as.
    cols: usize,
}

impl<'a> Line<'a> {
    /// What `Row::wrapped` told of the row that the line was made from.
    pub fn wrapped(&self) -> bool {
        self.looks.first().is_some_and(|flags| flags & WRAPPED != 0)
    }

    /// Makes `row` the row that the line was made from, as wide as the line
    /// is read. The memory of `row` is used again.
    pub fn unpack(&self, row: &mut Row) {
        let mut cells = mem::take(row).into_cells();
        cells.clear();
        cells.reserve_exact(self.cols);
        let mut chars = self.text.chars();
        let mut runs = self.runs();
        while !chars.as_str().is_empty() {
            // The characters after the last run are plain, however many
            // there are.
            let (look, len) = match Run::read(&mut runs) {
                Some(run) => (run.look, run.len),
                None => (PLAIN, usize::MAX),
            };
            let Look { fg, bg, attrs, .. } = look;
            let cell = |ch, attrs| Cell { ch, fg, bg, attrs };
            if look.wide {
                for ch in chars.by_ref().take(len) {
                    cells.push(cell(ch, attrs | Attrs::WIDE));
                    cells.push(cell(' ', attrs | Attrs::WIDE_SPACER));
                }
            } else {
                cells.extend(chars.by_ref().take(len).map(|ch| cell(ch, attrs)));
            }
        }
        cells.resize(self.cols, Cell::default());
        *row = Row::from_cells(cells, self.wrapped());
    }

    /// What `Row::chars` gives for the row that the line was made from, as
    /// wide as the line is read: the characters of its text that have a
    /// cell in `cols`.
    pub fn chars(&self, cols: Range<usize>) -> Chars<'a> {
        // The blank cells that end a row are padding, unless it wrapped:
        // then they are text, those that were not kept as well.
        let wrapped = self.wrapped();
        let text = if wrapped {
            self.text
        } else {
            self.text.trim_end_matches(' ')
        };
        let mut chars = Chars {
            text: text.chars(),
            widths: Widths::new(self.runs()),
            col: 0,
            end: cols.end.min(self.cols),
            blank_after: wrapped,
            passed: 0,
        };
        // A character that ends before the first column asked for has no
        // cell among them.
        loop {
            let mut ahead = chars.clone();
            match ahead.next() {
                Some((_, cells)) if cells.end <= cols.start => chars = ahead,
                _ => return chars,
            }
        }
    }

    /// How many cells the row that the line was made from had before the
    /// blank ones that ended it.
    fn width(&self) -> usize {
        Widths::new(self.runs()).skip(self.text.chars().count())
    }

    /// True unless some cell of the line is marked as half of a double-width
    /// character without being one. A row has no such cell, but a line keeps
    /// whatever cells it is given.
    fn has_whole_pairs(&self) -> bool {
        let mut runs = self.runs();
        iter::from_fn(|| Run::take(&mut runs)).all(|(tells, _, bytes)| {
            // The attributes are the last of what a run keeps. A character
            // that is kept as double-width has no mark left in them.
            let attrs = bytes.last_chunk().filter(|_| tells & Run::ATTRS != 0);
            attrs.is_none_or(|&bits| u16::from_le_bytes(bits) & PAIR.bits() == 0)
        })
    }

    /// Adds to `lines` what the line is once it is cut off after `cols`
    /// cells, as `Row::set_cols` cuts a row. For a line that
    /// `has_whole_pairs` and that has more cells than that.
    ///
    /// Nothing is unpacked for it: the text and the runs that stay are
    /// taken as they are.
    fn cut_into(&self, cols: usize, lines: &mut Lines) {
        let looks_before = lines.looks.len();
        lines.looks.push(self.looks.first().copied().unwrap_or(0));
        // Where the plain characters begin that the line ends with so far,
        // in its text and in its runs: nowhere while it ends with others.
        let mut plain_end = None;

        let mut text = self.text;
        let mut runs = self.runs();
        let mut room = cols;
        while room > 0 && !text.is_empty() {
            // The characters after the last run are plain, however many
            // there are, and have no run to keep.
            let run = Run::take(&mut runs);
            let (tells, len, look) = run.unwrap_or((0, usize::MAX, &[]));
            let each = if tells & Run::WIDE != 0 { 2 } else { 1 };
            // As many characters of the run as fit whole. And if a
            // double-width one lies across the cut, what is left of its
            // first half: a blank cell of its look.
            let whole = len.min(room / each);
            room -= whole * each;
            let half = usize::from(whole < len && room > 0);
            let mut ends = text.char_indices();
            let end = ends.nth(whole).map_or(text.len(), |(end, _)| end);

            let stays = [
                (whole, tells, &text[..end]),
                (half, tells & !Run::WIDE, " "),
            ];
            for (count, tells, chars) in stays {
                let Some(len) = count.checked_sub(1) else {
                    continue;
                };
                let here = (lines.text.len(), lines.looks.len());
                plain_end = match tells {
                    0 => plain_end.or(Some(here)),
                    _ => None,
                };
                lines.text.push_str(chars);
                if run.is_some() {
                    lines.looks.extend_from_slice(&[tells, len as u8]);
                    lines.looks.extend_from_slice(look);
                }
            }
            if whole < len {
                break;
            }
            text = &text[end..];
        }

        if let Some((text_start, looks_start)) = plain_end {
            // Blank cells that end a line are not kept, and nor is a run
            // for the plain characters that it ends with.
            let kept = lines.text[text_start..].trim_end_matches(' ').len();
            lines.text.truncate(text_start + kept);
            lines.looks.truncate(looks_start);
        }
        if lines.looks.len() == looks_before + 1 && !self.wrapped() {
            lines.looks.truncate(looks_before);
        }
        lines.widest = lines.widest.max(cols);
        lines.end_line();
    }

    /// The runs of the line, as they are kept.
    fn runs(&self) -> &'a [u8] {
        self.looks.get(1..).unwrap_or_default()
    }
}

/// The characters in part of a line, as `row::Chars` gives those in part of
/// a row.
#[derive(Clone)]
pub(super) struct Chars<'a> {
    /// The characters still to be read of those that were kept.
    text: str::Chars<'a>,
    /// How many cells each of those characters stands for.
    widths: Widths<'a>,
    /// The column of the next character.
    col: usize,
    /// The column that reading stops before.
    end: usize,
    /// Blank cells follow the characters that were kept, up to `end`.
    blank_after: bool,
    /// How many characters were passed over without their widths: `widths`
    /// and `col` are that many characters behind `text`. Finding the column
    /// of a character takes going through the runs before it, which is not
    /// worth doing for a line that a search finds nothing on.
    passed: usize,
}

impl Chars<'_> {
    /// As `row::Chars::skip_until`.
    pub fn skip_until(&mut self, wanted: impl Fn(char) -> bool) {
        let text = self.text.as_str();
        let mut passed = 0;
        let found = text.char_indices().find(|&(_, ch)| {
            let found = wanted(ch);
            passed += usize::from(!found);
            found
        });
        let at = found.map_or(text.len(), |(at, _)| at);
        self.text = text[at..].chars();
        self.passed += passed;
        if found.is_none() && !wanted(' ') {
            // None of the blank cells that may follow is wanted either.
            self.blank_after = false;
        }
    }
}

impl Iterator for Chars<'_> {
    type Item = (char, Range<usize>);

    fn next(&mut self) -> Option<Self::Item> {
        let ch = self.text.next();
        if ch.is_none() && !self.blank_after {
            return None;
        }
        self.col += self.widths.skip(mem::take(&mut self.passed));
        if self.col >= self.end {
            return None;
        }
        let width = match ch {
            Some(_) => self.widths.next(),
            None => 1,
        };
        let cols = self.col..self.col + width;
        self.col = cols.end;
        Some((ch.unwrap_or(' '), cols))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A small linear congruential generator: enough to vary the rows, and
    /// the same on every run.
    struct Lcg(u64);

    impl Lcg {
        fn next(&mut self) -> u32 {
            self.0 = self
                .0
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            (self.0 >> 33) as u32
        }

        /// A number in `0..bound`.
        fn below(&mut self, bound: usize) -> usize {
            self.next() as usize % bound
        }

        fn pick<T: Copy>(&mut self, items: &[T]) -> T {
            items[self.below(items.len())]
        }

        fn colour(&mut self) -> Color {
            match self.below(4) {
                0 => Color::Indexed(self.next() as u8),
                1 => Color::Rgb(self.next() as u8, self.next() as u8, self.next() as u8),
                _ => Color::Default,
            }
        }

        /// A cell of any look that holds `ch` by itself.
        fn cell(&mut self, ch: char) -> Cell {
            let attrs = match self.below(3) {
                0 => Attrs::from_bits_truncate(self.next() as u16) - PAIR,
                _ => Attrs::empty(),
            };
            let (fg, bg) = (self.colour(), self.colour());
            Cell { ch, fg, bg, attrs }
        }

        /// A row as the terminal makes them: stretches of characters of
        /// one look, of both widths and of ASCII and not, between blank
        /// cells of all kinds, and edited afterwards.
        fn row(&mut self, cols: usize) -> Row {
            let mut row = Row::new(cols);
            let mut pen = self.cell(' ');
            let mut col = 0;
            while col < cols {
                if self.below(6) == 0 {
                    pen = self.cell(' ');
                }
                let ch = self.pick(&[' ', ' ', 'a', 'b', 'z', '0', '~', 'é', '│', '世', '😀']);
                if matches!(ch, '世' | '😀') {
                    row.put_wide(col, Cell { ch, ..pen });
                    col += 2;
                } else {
                    row.put(col, Cell { ch, ..pen });
                    col += 1;
                }
            }
            for _ in 0..self.below(4) {
                let (at, count, blank) = (self.below(cols), self.below(cols), self.cell(' '));
                match self.below(4) {
                    0 => row.erase(at..at + count, Cell::default()),
                    1 => row.erase(at..cols, blank),
                    2 => row.insert_cells(at, count, blank),
                    _ => row.delete_cells(at, count, Cell::default()),
                }
            }
            row.set_wrapped(self.below(3) == 0);
            row
        }

        /// A row of cells that hold anything at all, halves of double-width
        /// characters without their other halves included.
        fn row_of_anything(&mut self, cols: usize) -> Row {
            let cells = (0..cols).map(|_| {
                let ch = self.pick(&[' ', 'a', 'é', '世', '\0', '\u{10ffff}']);
                let marks = self.pick(&[Attrs::empty(), Attrs::WIDE, Attrs::WIDE_SPACER, PAIR]);
                let cell = self.cell(ch);
                Cell {
                    attrs: cell.attrs | marks,
                    ..cell
                }
            });
            Row::from_cells(cells.collect(), self.below(2) == 0)
        }
    }

    /// A row of `cols` cells that starts with `text` in plain cells.
    fn plain(text: &str, cols: usize) -> Row {
        let mut row = Row::new(cols);
        let mut col = 0;
        for ch in text.chars() {
            let cell = Cell {
                ch,
                ..Cell::default()
            };
            if ch.is_ascii() {
                row.put(col, cell);
                col += 1;
            } else {
                row.put_wide(col, cell);
                col += 2;
            }
        }
        row
    }

    fn packed(rows: &[Row]) -> Lines {
        let mut lines = Lines::default();
        for row in rows {
            lines.push(row);
        }
        lines
    }

    fn unpacked(lines: &Lines, index: usize, cols: usize) -> Row {
        let mut row = Row::default();
        lines.get(index, cols).unwrap().unpack(&mut row);
        row
    }

    fn assert_same(row: &Row, other: &Row, what: &str) {
        assert_eq!(row.cells(), other.cells(), "{what}");
        assert_eq!(row.wrapped(), other.wrapped(), "{what}");
    }

    /// How many bytes the lines take as text and as looks.
    fn sizes(lines: &Lines) -> (usize, usize) {
        (lines.text.len(), lines.looks.len())
    }

    #[test]
    fn a_line_reads_back_as_the_row_it_was_made_from() {
        let mut rng = Lcg(1);
        for round in 0..400 {
            let cols = 1 + rng.below(if round % 8 == 0 { 700 } else { 90 });
            let rows = [rng.row(cols), rng.row(cols), rng.row(cols)];
            let lines = packed(&rows);
            assert_eq!(lines.len(), 3);
            for (index, row) in rows.iter().enumerate() {
                let what = format!("round {round}, line {index}");
                assert_same(&unpacked(&lines, index, cols), row, &what);
            }
        }
    }

    #[test]
    fn whatever_a_row_holds_reads_back_cell_for_cell() {
        let mut rng = Lcg(2);
        for round in 0..400 {
            let cols = 1 + rng.below(70);
            let rows = [rng.row_of_anything(cols), rng.row_of_anything(cols)];
            let lines = packed(&rows);
            for (index, row) in rows.iter().enumerate() {
                let what = format!("round {round}, line {index}");
                assert_same(&unpacked(&lines, index, cols), row, &what);
            }
        }
    }

    #[test]
    fn unpacking_uses_the_memory_of_the_row_it_is_given() {
        let lines = packed(&[plain("abc", 8), plain("", 8)]);
        let mut row = plain("something else", 40);
        lines.get(0, 8).unwrap().unpack(&mut row);
        assert_same(&row, &plain("abc", 8), "the first line");
        lines.get(1, 8).unwrap().unpack(&mut row);
        assert_same(&row, &Row::new(8), "the second line");
    }

    #[test]
    fn a_line_is_read_as_wide_as_it_is_asked_for() {
        let mut rng = Lcg(3);
        for round in 0..200 {
            let cols = 1 + rng.below(60);
            let row = rng.row(cols);
            let lines = packed(std::slice::from_ref(&row));
            let wider = cols + rng.below(40);
            let mut widened = row.clone();
            widened.set_cols(wider);
            let what = format!("{wider} columns, round {round}");
            assert_same(&unpacked(&lines, 0, wider), &widened, &what);
        }
    }

    #[test]
    fn only_what_is_not_blank_and_not_plain_takes_room() {
        // Text takes a byte for each ASCII character and nothing for the
        // blank cells after it.
        let mut lines = packed(&[plain("hello", 80)]);
        assert_eq!(sizes(&lines), (5, 0));
        lines.push(&Row::new(500));
        lines.push(&plain("a  b", 9));
        assert_eq!(sizes(&lines), (9, 0));

        // A line that wrapped has that to tell, and no more.
        let mut wrapped = plain("abcd", 4);
        wrapped.set_wrapped(true);
        assert_eq!(sizes(&packed(&[wrapped])), (4, 1));

        // A double-width character is kept once, as the bytes it is.
        assert_eq!(sizes(&packed(&[plain("世界", 10)])), (6, 3));

        // Two characters in red, of a palette, and two plain ones: the
        // plain ones at the end need no run.
        let mut coloured = plain("abcd", 10);
        for col in 0..2 {
            let ch = coloured.cells()[col].ch;
            let fg = Color::Indexed(1);
            coloured.put(
                col,
                Cell {
                    ch,
                    fg,
                    ..Cell::default()
                },
            );
        }
        assert_eq!(sizes(&packed(&[coloured])), (4, 1 + 3));

        // Blank cells that are not plain are kept: they show.
        let mut erased = Row::new(10);
        let bg = Color::Rgb(1, 2, 3);
        erased.erase(
            0..10,
            Cell {
                bg,
                ..Cell::default()
            },
        );
        assert_eq!(sizes(&packed(&[erased])), (10, 1 + 5));
    }

    #[test]
    fn a_stretch_longer_than_a_run_can_count_is_kept_whole() {
        let bold = Cell {
            ch: 'x',
            attrs: Attrs::BOLD,
            ..Cell::default()
        };
        for cols in [255, 256, 257, 512, 600] {
            let mut row = Row::new(cols);
            row.erase(0..cols, bold);
            let lines = packed(std::slice::from_ref(&row));
            assert_same(&unpacked(&lines, 0, cols), &row, &format!("{cols} columns"));
            assert_eq!(lines.get(0, cols).unwrap().width(), cols);
        }
    }

    #[test]
    fn lines_are_removed_from_the_end() {
        let rows = [plain("one", 5), plain("世", 5), plain("three", 5)];
        let mut lines = packed(&rows);
        lines.pop();
        assert_eq!(lines.len(), 2);
        assert!(lines.get(2, 5).is_none());
        assert_same(&unpacked(&lines, 1, 5), &rows[1], "the line before");

        lines.push(&rows[0]);
        assert_same(&unpacked(&lines, 2, 5), &rows[0], "the line added after");
        for _ in 0..5 {
            lines.pop();
        }
        assert!(lines.is_empty());
        assert_eq!(sizes(&lines), (0, 0));
    }

    /// The characters in `cols` of a row or of a line.
    fn all<T: Iterator<Item = (char, Range<usize>)>>(chars: T) -> Vec<(char, Range<usize>)> {
        chars.collect()
    }

    #[test]
    fn the_text_of_a_line_is_the_text_of_its_row() {
        let mut rng = Lcg(4);
        for round in 0..600 {
            let cols = 1 + rng.below(40);
            let row = rng.row(cols);
            let lines = packed(std::slice::from_ref(&row));
            let line = lines.get(0, cols).unwrap();
            assert_eq!(line.wrapped(), row.wrapped());
            assert_eq!(
                all(line.chars(0..usize::MAX)),
                all(row.chars(0..usize::MAX)),
                "round {round}"
            );
            let start = rng.below(cols + 3);
            let within = start..start + rng.below(cols + 3);
            assert_eq!(
                all(line.chars(within.clone())),
                all(row.chars(within.clone())),
                "{within:?}, round {round}"
            );

            // Read wider, it is the text of the row made wider.
            let wider = cols + rng.below(9);
            let mut widened = row.clone();
            widened.set_cols(wider);
            assert_eq!(
                all(lines.get(0, wider).unwrap().chars(within.clone())),
                all(widened.chars(within.clone())),
                "{within:?} of {wider} columns, round {round}"
            );
        }
    }

    #[test]
    fn skipping_in_a_line_is_skipping_in_its_row() {
        let mut rng = Lcg(5);
        for round in 0..600 {
            let cols = 1 + rng.below(40);
            let row = rng.row(cols);
            let lines = packed(std::slice::from_ref(&row));
            let start = rng.below(cols);
            let within = start..start + 1 + rng.below(cols + 3);
            let mut in_line = lines.get(0, cols).unwrap().chars(within.clone());
            let mut in_row = row.chars(within.clone());
            loop {
                let wanted = [rng.pick(&[' ', 'a', '世']), rng.pick(&['#', 'é', '😀'])];
                if rng.below(3) > 0 {
                    in_line.skip_until(|ch| wanted.contains(&ch));
                    in_row.skip_until(|ch| wanted.contains(&ch));
                }
                let next = in_row.next();
                assert_eq!(in_line.next(), next, "{within:?}, round {round}");
                if next.is_none() {
                    break;
                }
            }
        }
    }

    #[test]
    fn narrowing_cuts_lines_as_rows_are_cut() {
        let mut rng = Lcg(6);
        for round in 0..600 {
            let cols = 2 + rng.below(if round % 8 == 0 { 600 } else { 40 });
            // Rows as the terminal makes them, and now and then rows with
            // halves of double-width characters where a row has none.
            let mut rows: Vec<Row> = (0..1 + rng.below(6))
                .map(|_| match round % 5 {
                    0 => rng.row_of_anything(cols),
                    _ => rng.row(cols),
                })
                .collect();
            let mut lines = packed(&rows);
            let narrow = 1 + rng.below(cols);
            lines.narrow(narrow);
            assert_eq!(lines.len(), rows.len());
            for (index, row) in rows.iter_mut().enumerate() {
                let what = format!("line {index} at {narrow} of {cols} columns, round {round}");
                row.set_cols(narrow);
                assert_same(&unpacked(&lines, index, narrow), row, &what);
                // What was cut off does not come back.
                row.set_cols(cols);
                assert_same(&unpacked(&lines, index, cols), row, &what);
            }
        }
    }

    #[test]
    fn narrowing_through_a_double_width_character_leaves_a_blank() {
        let mut lines = packed(&[plain("ab世界", 6)]);
        lines.narrow(3);
        assert_same(&unpacked(&lines, 0, 3), &plain("ab", 3), "cut in two");
        // Nothing is left of the character, so nothing is kept of it.
        assert_eq!(sizes(&lines), (2, 0));
        lines.narrow(5);
        assert_eq!(sizes(&lines), (2, 0));
    }
}
