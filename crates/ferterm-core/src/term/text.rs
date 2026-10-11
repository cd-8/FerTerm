//! The text that the lines hold, in the order it is read: along a line, and
//! from the end of each line to the start of the next. Reading it out and
//! searching it both go through the one reader here.
//!
//! A line that wrapped and the line after it are one line of text, so there
//! is nothing between them. Any other two lines have a line break between
//! them. Which cells of a line are characters is the business of `row`, and
//! `line` reads the lines that are not kept as rows in the same way.

use std::ops::Range;

use super::line::Chars;
use super::screen::Screen;
use super::{Point, Span};

/// The text from `span.start` to `span.end`, both included, with `\n` for
/// each line break. A point outside the lines within reach stands for the
/// first or the last cell within reach, whichever is nearer, and a span that
/// runs backwards is read forwards.
pub(super) fn text(screen: &Screen, span: Span) -> String {
    Reader::new(screen, span)
        .map(|token| match token {
            Token::Char(ch, _) => ch,
            Token::Break => '\n',
        })
        .collect()
}

/// The characters of the text that `text` gives for `span`, in the same
/// order, each with the cells it takes up: none for the `\n` of a line
/// break.
pub(super) fn char_cells(
    screen: &Screen,
    span: Span,
) -> impl Iterator<Item = (char, Option<Span>)> + '_ {
    Reader::new(screen, span).map(|token| match token {
        Token::Char(ch, cells) => (ch, Some(cells)),
        Token::Break => ('\n', None),
    })
}

/// Every occurrence of `needle` in the text that starts on one of `lines`,
/// in reading order, as the cells from the first cell of its first character
/// to the last cell of its last. Nothing for an empty needle.
///
/// An occurrence may run on into the lines that follow, as far as the text
/// does without a line break. Case counts only when the needle has an
/// upper-case letter. No two occurrences share a cell: the search goes on
/// after each one.
pub(super) fn find(screen: &Screen, needle: &str, lines: Range<u64>) -> Vec<Span> {
    let ignore_case = !needle.chars().any(char::is_uppercase);
    let needle: Vec<Forms> = needle
        .chars()
        .map(|ch| Forms::of(ch, ignore_case))
        .collect();
    let within = screen.lines();
    let lines = lines.start.max(within.start)..lines.end.min(within.end);
    let (Some((&first, rest)), false) = (needle.split_first(), lines.is_empty()) else {
        return Vec::new();
    };

    // What starts on one of `lines` may end on a later one, so the reading
    // goes to the end of everything.
    let mut reader = Reader::new(
        screen,
        Span {
            start: Point::new(lines.start, 0),
            end: Point::new(within.end - 1, u16::MAX),
        },
    );
    let mut found = Vec::new();
    loop {
        // Only a character that the needle can start with needs a closer
        // look. This is where a search spends its time.
        reader.chars.skip_until(|ch| first.has(ch));
        let start = match reader.next() {
            Some(Token::Char(ch, cells)) if cells.start.line < lines.end => {
                if !first.has(ch) {
                    continue;
                }
                cells
            }
            Some(Token::Break) if reader.line < lines.end => continue,
            _ => return found,
        };
        // The rest of the needle has to follow without a line break.
        let mut ahead = reader.clone();
        let mut end = start.end;
        let follows = rest.iter().all(|wanted| match ahead.next() {
            Some(Token::Char(ch, cells)) if wanted.has(ch) => {
                end = cells.end;
                true
            }
            _ => false,
        });
        if follows {
            found.push(Span {
                start: start.start,
                end,
            });
            reader = ahead;
        }
    }
}

/// A character of the needle in every form that counts as that character:
/// itself and, when case is ignored, its lower-case and upper-case forms.
#[derive(Clone, Copy)]
struct Forms([char; 3]);

impl Forms {
    fn of(ch: char, ignore_case: bool) -> Self {
        if !ignore_case {
            return Self([ch; 3]);
        }
        // A form of several characters cannot be in one cell, so it is left
        // out.
        fn one(mut form: impl Iterator<Item = char>, otherwise: char) -> char {
            match (form.next(), form.next()) {
                (Some(form), None) => form,
                _ => otherwise,
            }
        }
        Self([ch, one(ch.to_lowercase(), ch), one(ch.to_uppercase(), ch)])
    }

    fn has(self, ch: char) -> bool {
        self.0.contains(&ch)
    }
}

/// What a reader comes to next.
enum Token {
    /// A character and the cells it takes up.
    Char(char, Span),
    /// The break after a line that did not wrap.
    Break,
}

/// Reads the text of a span from its start to its end.
#[derive(Clone)]
struct Reader<'a> {
    screen: &'a Screen,
    /// The number of the line being read.
    line: u64,
    /// What is left to read of that line.
    chars: Chars<'a>,
    /// The last cell to read.
    end: Point,
}

impl<'a> Reader<'a> {
    /// A reader of `span`, brought within reach as `text` describes.
    fn new(screen: &'a Screen, span: Span) -> Self {
        let (a, b) = (
            within_reach(screen, span.start),
            within_reach(screen, span.end),
        );
        let (start, end) = (a.min(b), a.max(b));
        Self {
            screen,
            line: start.line,
            chars: chars(screen, start, end),
            end,
        }
    }
}

/// The characters from `start` to the end of its line, or to `end` if that
/// comes first.
fn chars(screen: &Screen, start: Point, end: Point) -> Chars<'_> {
    let last = if start.line == end.line {
        end.col
    } else {
        u16::MAX
    };
    let cols = usize::from(start.col)..usize::from(last) + 1;
    screen.line(start.line).chars(cols)
}

impl Iterator for Reader<'_> {
    type Item = Token;

    fn next(&mut self) -> Option<Token> {
        loop {
            if let Some((ch, cols)) = self.chars.next() {
                let cell = |col| Point::new(self.line, col as u16);
                let cells = Span {
                    start: cell(cols.start),
                    end: cell(cols.end - 1),
                };
                return Some(Token::Char(ch, cells));
            }
            if self.line == self.end.line {
                return None;
            }
            let wrapped = self.screen.line(self.line).wrapped();
            self.line += 1;
            self.chars = chars(self.screen, Point::new(self.line, 0), self.end);
            if !wrapped {
                return Some(Token::Break);
            }
        }
    }
}

/// The cell that `point` stands for: the first cell within reach when its
/// line has left, the last one when its line is yet to come, and otherwise
/// the cell on its line that is nearest to its column.
fn within_reach(screen: &Screen, point: Point) -> Point {
    let lines = screen.lines();
    let last_col = (screen.cols() - 1) as u16;
    if point.line < lines.start {
        Point::new(lines.start, 0)
    } else if point.line >= lines.end {
        Point::new(lines.end - 1, last_col)
    } else {
        Point::new(point.line, point.col.min(last_col))
    }
}
