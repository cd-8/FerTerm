//! The text that the lines hold, in the order it is read: along a line, and
//! from the end of each line to the start of the next.
//!
//! A line that wrapped and the line after it are one line of text, so there
//! is nothing between them. Any other two lines have a line break between
//! them. Which cells of a line are characters is the business of `row`.

use super::row::Chars;
use super::screen::Screen;
use super::{Point, Span};

/// The text from `span.start` to `span.end`, both included, with `\n` for
/// each line break. A point outside the lines within reach stands for the
/// first or the last cell within reach, whichever is nearer, and a span that
/// runs backwards is read forwards.
pub(super) fn text(screen: &Screen, span: Span) -> String {
    Reader::new(screen, span)
        .map(|token| match token {
            Token::Char(ch) => ch,
            Token::Break => '\n',
        })
        .collect()
}

/// What a reader comes to next.
enum Token {
    Char(char),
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
            if let Some((ch, _)) = self.chars.next() {
                return Some(Token::Char(ch));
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
