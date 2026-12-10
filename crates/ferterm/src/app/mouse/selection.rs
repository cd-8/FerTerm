//! The text that the mouse marks, by characters, by words or by lines.
//!
//! A press starts a [`Marking`], and the pointer moving with the button
//! down makes it longer or shorter. How a press marks is by how many presses
//! there have been in a row: one marks from the cell it is on to the one the
//! pointer comes to, two mark the words, and three the lines of text, which
//! is a row and the rows that its text wrapped over.
//!
//! A word is the longest run of cells of one sort around the cell pressed.
//! There are three sorts: blanks, the separators that the settings give, and
//! everything else. So a double click on a blank marks the blanks that are
//! around it, and one on a bracket marks the brackets that follow each other.
//! A word goes on over a line that wrapped, as the text does.
//!
//! A marking is of the lines that are numbered, as the lines of a terminal
//! are, and so it stays with the text as that scrolls. [`Marking::anchor`]
//! keeps it within the lines that are held.

use ferterm_core::{Attrs, Cell, Point, Span, Terminal};

use super::super::normal::{position, text_line, within_reach};

/// What a marking is made of: a cell at a time, a word at a time, or a line
/// of text at a time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unit {
    Cell,
    Word,
    Line,
}

impl Unit {
    /// What a press marks by, as the number of presses in a row that it is
    /// counted: one, two, three. Any other number is a single press.
    pub fn of_clicks(clicks: u8) -> Unit {
        match clicks {
            2 => Unit::Word,
            3 => Unit::Line,
            _ => Unit::Cell,
        }
    }
}

/// What the mouse has marked, or is marking: from where the press was to
/// where the pointer is, in whole units.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Marking {
    unit: Unit,
    /// The characters that are not part of a word, besides blanks, as the
    /// settings had them when the press was made.
    separators: String,
    /// The unit that the marking started at, which is always in it, wherever
    /// the pointer goes.
    origin: Span,
    /// The cell that the pointer is over, or was last over.
    head: Point,
    /// Whether the pointer has come to another cell than the one it went
    /// down on. A marking by cells that has not marks nothing: it is a
    /// click.
    dragged: bool,
    /// One past the number of the last line that was held when this was
    /// last looked at, which tells whether any of them are still held.
    held_end: u64,
}

impl Marking {
    /// A marking that starts at the cell that `at` is in, by `unit`, where
    /// `separators` are what ends a word besides blanks.
    ///
    /// By cells it marks nothing yet: [`Marking::span`] is `None` until the
    /// pointer has come to another cell.
    pub fn press(at: Point, unit: Unit, separators: &str, terminal: &Terminal) -> Marking {
        let head = cell_of(at, terminal);
        Marking {
            unit,
            separators: separators.to_owned(),
            origin: unit_span(head, unit, separators, terminal),
            head,
            dragged: false,
            held_end: terminal.lines().end,
        }
    }

    /// Brings the pointer to the cell that `to` is in.
    pub fn drag(&mut self, to: Point, terminal: &Terminal) {
        self.head = cell_of(to, terminal);
        self.dragged |= self.head != self.origin.start;
    }

    /// Moves the end of what is marked that is nearer to `to` than the other
    /// is, to the unit at `to`, as a press with Shift held does. A press
    /// before the start moves the start, and any other the end. Returns
    /// false, doing nothing, where nothing is marked to move the end of.
    pub fn extend(&mut self, to: Point, terminal: &Terminal) -> bool {
        let Some(span) = self.span(terminal) else {
            return false;
        };
        let to = cell_of(to, terminal);
        // What is held still is the end that is not moved.
        let kept = if to < span.start {
            span.end
        } else {
            span.start
        };
        self.origin = unit_span(kept, self.unit, &self.separators, terminal);
        self.head = to;
        self.dragged = true;
        true
    }

    /// The cells that are marked, from the first to the last, or `None` while
    /// nothing is: after a press by cells that has not been dragged.
    pub fn span(&self, terminal: &Terminal) -> Option<Span> {
        if self.unit == Unit::Cell && !self.dragged {
            return None;
        }
        let reached = unit_span(self.head, self.unit, &self.separators, terminal);
        Some(hull(self.origin, reached))
    }

    /// The text that is marked, as copying it gives it: the lines of what
    /// is marked end where the text did, and the last does not end with a line
    /// break, also when it is marked by lines. `None` while nothing is
    /// marked.
    pub fn text(&self, terminal: &Terminal) -> Option<String> {
        self.span(terminal).map(|span| terminal.text(span))
    }

    /// The lines that are marked are not held any more, or it is time to
    /// say that they are: brings the marking within the lines that the
    /// terminal holds now, and returns whether any of it is left to be
    /// kept. After lines have left it reaches from the first cell held, as
    /// text does, and once all of them have left, or the terminal has
    /// numbered its lines anew, as it does on switching between the screens,
    /// it is not.
    pub fn anchor(&mut self, terminal: &Terminal) -> bool {
        let held = terminal.lines();
        let none_left = held.start >= self.held_end;
        self.held_end = held.end;
        let first = self.origin.start.min(self.head);
        let last = self.origin.end.max(self.head);
        if none_left || last.line < held.start || first.line >= held.end {
            return false;
        }
        self.origin = Span {
            start: cell_of(self.origin.start, terminal),
            end: cell_of(self.origin.end, terminal),
        };
        self.head = cell_of(self.head, terminal);
        true
    }
}

/// The cell that stands for `point` among the lines `terminal` holds: the
/// cell itself, or the first half of the double-width character that has it.
fn cell_of(point: Point, terminal: &Terminal) -> Point {
    position(within_reach(point, terminal), terminal)
}

/// The smallest span that holds both `one` and `other`.
fn hull(one: Span, other: Span) -> Span {
    Span {
        start: one.start.min(other.start),
        end: one.end.max(other.end),
    }
}

/// The cells of the unit that has the cell `at`.
fn unit_span(at: Point, unit: Unit, separators: &str, terminal: &Terminal) -> Span {
    match unit {
        Unit::Cell => Span { start: at, end: at },
        Unit::Word => word_span(at, separators, terminal),
        Unit::Line => {
            let rows = text_line(at.line, terminal);
            Span {
                start: Point::new(*rows.start(), 0),
                end: Point::new(*rows.end(), terminal.size().cols.saturating_sub(1)),
            }
        }
    }
}

/// What a cell is to a double click.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Class {
    /// Nothing to see: a blank, or a cell that nothing has been put in.
    Blank,
    /// A character that the settings say ends a word.
    Separator,
    /// Anything else.
    Word,
}

fn class_of(cell: &Cell, separators: &str) -> Class {
    if cell.ch.is_whitespace() || cell.ch == '\0' {
        Class::Blank
    } else if separators.contains(cell.ch) {
        Class::Separator
    } else {
        Class::Word
    }
}

/// The cells of the word that the cell `at` is in, as a span.
fn word_span(at: Point, separators: &str, terminal: &Terminal) -> Span {
    // The word goes on over the rows that the text wrapped over, so the
    // cells are those of all of them, in the order of reading.
    let mut places = Vec::new();
    let mut classes = Vec::new();
    for line in text_line(at.line, terminal) {
        for (col, cell) in terminal.line(line).iter().enumerate() {
            // The second half of a double-width character is part of it.
            let class = match classes.last() {
                Some(&before) if cell.attrs.contains(Attrs::WIDE_SPACER) => before,
                _ => class_of(cell, separators),
            };
            places.push(Point::new(line, col as u16));
            classes.push(class);
        }
    }
    let Some(index) = places.iter().position(|&place| place == at) else {
        return Span { start: at, end: at };
    };
    let run = run_around(&classes, index);
    Span {
        start: places[*run.start()],
        end: places[*run.end()],
    }
}

/// The longest run of cells of one class that has the cell at `index`, as
/// the places of its first and last cell among `classes`.
fn run_around(classes: &[Class], index: usize) -> std::ops::RangeInclusive<usize> {
    let class = classes[index];
    let mut first = index;
    while first > 0 && classes[first - 1] == class {
        first -= 1;
    }
    let mut last = index;
    while last + 1 < classes.len() && classes[last + 1] == class {
        last += 1;
    }
    first..=last
}

#[cfg(test)]
mod tests {
    use ferterm_core::Size;

    use super::*;

    /// What a double click does not take into a word, as the settings have
    /// it unless they say otherwise.
    const SEPARATORS: &str = " ()[]{}'\"";

    /// A terminal of the given size that has received `output`.
    fn terminal(cols: u16, rows: u16, output: &str) -> Terminal {
        let mut terminal = Terminal::new(Size::new(cols, rows));
        terminal.advance(output.as_bytes());
        terminal
    }

    fn at(line: u64, col: u16) -> Point {
        Point::new(line, col)
    }

    fn span(start: (u64, u16), end: (u64, u16)) -> Span {
        Span {
            start: at(start.0, start.1),
            end: at(end.0, end.1),
        }
    }

    /// The span that a double click on `point` marks.
    fn word(terminal: &Terminal, point: (u64, u16), separators: &str) -> Span {
        let marking = Marking::press(at(point.0, point.1), Unit::Word, separators, terminal);
        marking.span(terminal).unwrap()
    }

    #[test]
    fn a_number_of_presses_in_a_row_marks_by_a_unit() {
        assert_eq!(Unit::of_clicks(1), Unit::Cell);
        assert_eq!(Unit::of_clicks(2), Unit::Word);
        assert_eq!(Unit::of_clicks(3), Unit::Line);
        // Whatever the count that the window gives, nothing is lost.
        assert_eq!(Unit::of_clicks(0), Unit::Cell);
        assert_eq!(Unit::of_clicks(9), Unit::Cell);
    }

    #[test]
    fn a_double_click_marks_the_word_under_it() {
        let terminal = terminal(20, 3, "hello world");
        for col in 0..=4 {
            assert_eq!(word(&terminal, (0, col), SEPARATORS), span((0, 0), (0, 4)));
        }
        for col in 6..=10 {
            assert_eq!(word(&terminal, (0, col), SEPARATORS), span((0, 6), (0, 10)));
        }
    }

    #[test]
    fn a_double_click_on_blanks_marks_the_blanks_around_it() {
        let terminal = terminal(20, 3, "hello   world");
        assert_eq!(word(&terminal, (0, 6), SEPARATORS), span((0, 5), (0, 7)));
        // The cells after the text are blank all the way to the end of the
        // row.
        assert_eq!(word(&terminal, (0, 15), SEPARATORS), span((0, 13), (0, 19)));
    }

    #[test]
    fn what_the_settings_call_a_separator_ends_a_word() {
        let terminal = terminal(30, 3, "call(arg1, 'two')");
        assert_eq!(word(&terminal, (0, 2), SEPARATORS), span((0, 0), (0, 3)));
        // A comma is part of a word that is not told otherwise, as a dot or
        // a slash is.
        assert_eq!(word(&terminal, (0, 6), SEPARATORS), span((0, 5), (0, 9)));
        assert_eq!(word(&terminal, (0, 9), SEPARATORS), span((0, 5), (0, 9)));
        assert_eq!(word(&terminal, (0, 13), SEPARATORS), span((0, 12), (0, 14)));
        // Separators that follow each other are a run, like blanks.
        assert_eq!(word(&terminal, (0, 15), SEPARATORS), span((0, 15), (0, 16)));
        // Another list of them marks other words.
        assert_eq!(word(&terminal, (0, 6), ",()"), span((0, 5), (0, 8)));
    }

    #[test]
    fn a_path_is_one_word_until_the_slash_is_a_separator() {
        let terminal = terminal(30, 3, "cd src/app/mouse.rs now");
        assert_eq!(word(&terminal, (0, 9), SEPARATORS), span((0, 3), (0, 18)));
        assert_eq!(word(&terminal, (0, 9), " /"), span((0, 7), (0, 9)));
        assert_eq!(word(&terminal, (0, 12), " /"), span((0, 11), (0, 18)));
        // With none, only blanks end a word.
        assert_eq!(word(&terminal, (0, 8), ""), span((0, 3), (0, 18)));
        assert_eq!(word(&terminal, (0, 1), ""), span((0, 0), (0, 1)));
    }

    #[test]
    fn a_word_goes_on_over_a_line_that_wrapped() {
        // Sixteen characters on rows of ten.
        let terminal = terminal(10, 4, "abcdefghijklmnop qr");
        assert_eq!(word(&terminal, (0, 3), SEPARATORS), span((0, 0), (1, 5)));
        assert_eq!(word(&terminal, (1, 2), SEPARATORS), span((0, 0), (1, 5)));
        assert_eq!(word(&terminal, (1, 7), SEPARATORS), span((1, 7), (1, 8)));
    }

    #[test]
    fn a_word_of_double_width_characters_includes_the_second_halves() {
        let terminal = terminal(20, 3, "ab \u{65e5}\u{672c}\u{8a9e} cd");
        let wide = span((0, 3), (0, 8));
        assert_eq!(word(&terminal, (0, 3), SEPARATORS), wide);
        // The second half of a character is pressed as the character is.
        assert_eq!(word(&terminal, (0, 4), SEPARATORS), wide);
        assert_eq!(word(&terminal, (0, 7), SEPARATORS), wide);
        assert_eq!(word(&terminal, (0, 10), SEPARATORS), span((0, 10), (0, 11)));
    }

    #[test]
    fn a_triple_click_marks_the_line_of_text_with_the_rows_it_wrapped_over() {
        let terminal = terminal(10, 5, "abcdefghijklmnop\r\nnext");
        let marking = Marking::press(at(1, 2), Unit::Line, SEPARATORS, &terminal);
        assert_eq!(marking.span(&terminal), Some(span((0, 0), (1, 9))));
        assert_eq!(marking.text(&terminal).as_deref(), Some("abcdefghijklmnop"));
        let marking = Marking::press(at(2, 1), Unit::Line, SEPARATORS, &terminal);
        assert_eq!(marking.span(&terminal), Some(span((2, 0), (2, 9))));
        // No line break after it, which a paste would run.
        assert_eq!(marking.text(&terminal).as_deref(), Some("next"));
    }

    #[test]
    fn a_press_marks_nothing_until_the_pointer_comes_to_another_cell() {
        let terminal = terminal(20, 3, "hello world");
        let mut marking = Marking::press(at(0, 2), Unit::Cell, SEPARATORS, &terminal);
        assert_eq!(marking.span(&terminal), None);
        assert_eq!(marking.text(&terminal), None);
        marking.drag(at(0, 2), &terminal);
        assert_eq!(marking.span(&terminal), None);
        marking.drag(at(0, 3), &terminal);
        assert_eq!(marking.span(&terminal), Some(span((0, 2), (0, 3))));
        // Back on the cell it was pressed on, it marks that cell, as it was
        // dragged.
        marking.drag(at(0, 2), &terminal);
        assert_eq!(marking.span(&terminal), Some(span((0, 2), (0, 2))));
        assert_eq!(marking.text(&terminal).as_deref(), Some("l"));
    }

    #[test]
    fn dragging_marks_from_the_cell_pressed_to_the_cell_under_the_pointer() {
        let terminal = terminal(20, 4, "hello world\r\nsecond line");
        let mut marking = Marking::press(at(0, 4), Unit::Cell, SEPARATORS, &terminal);
        marking.drag(at(0, 8), &terminal);
        assert_eq!(marking.text(&terminal).as_deref(), Some("o wor"));
        // Before the cell it was pressed on, the span starts there.
        marking.drag(at(0, 1), &terminal);
        assert_eq!(marking.span(&terminal), Some(span((0, 1), (0, 4))));
        // Down to another line, across the end of the one before.
        marking.drag(at(1, 5), &terminal);
        assert_eq!(marking.span(&terminal), Some(span((0, 4), (1, 5))));
        assert_eq!(marking.text(&terminal).as_deref(), Some("o world\nsecond"));
        // And up past the cell it was pressed on to the line above, if
        // there were one: the first line is the first line.
        marking.drag(at(0, 0), &terminal);
        assert_eq!(marking.span(&terminal), Some(span((0, 0), (0, 4))));
    }

    #[test]
    fn dragging_after_a_double_click_marks_whole_words() {
        let terminal = terminal(30, 4, "one two three four");
        let mut marking = Marking::press(at(0, 5), Unit::Word, SEPARATORS, &terminal);
        assert_eq!(marking.text(&terminal).as_deref(), Some("two"));
        marking.drag(at(0, 12), &terminal);
        assert_eq!(marking.text(&terminal).as_deref(), Some("two three"));
        marking.drag(at(0, 0), &terminal);
        assert_eq!(marking.text(&terminal).as_deref(), Some("one two"));
        // Back within the word it started with.
        marking.drag(at(0, 6), &terminal);
        assert_eq!(marking.text(&terminal).as_deref(), Some("two"));
    }

    #[test]
    fn dragging_after_a_triple_click_marks_whole_lines() {
        let terminal = terminal(20, 5, "one\r\ntwo\r\nthree\r\nfour");
        let mut marking = Marking::press(at(1, 1), Unit::Line, SEPARATORS, &terminal);
        assert_eq!(marking.text(&terminal).as_deref(), Some("two"));
        marking.drag(at(3, 0), &terminal);
        assert_eq!(marking.text(&terminal).as_deref(), Some("two\nthree\nfour"));
        marking.drag(at(0, 2), &terminal);
        assert_eq!(marking.text(&terminal).as_deref(), Some("one\ntwo"));
    }

    #[test]
    fn a_press_with_shift_moves_the_end_that_the_pointer_comes_to() {
        let terminal = terminal(30, 3, "one two three four five");
        let mut marking = Marking::press(at(0, 4), Unit::Cell, SEPARATORS, &terminal);
        // Nothing is marked to be extended.
        assert!(!marking.extend(at(0, 10), &terminal));
        marking.drag(at(0, 6), &terminal);
        assert_eq!(marking.text(&terminal).as_deref(), Some("two"));

        // After the end: the end moves.
        assert!(marking.extend(at(0, 12), &terminal));
        assert_eq!(marking.text(&terminal).as_deref(), Some("two three"));
        // Before the start: the start moves, and the end stays.
        assert!(marking.extend(at(0, 1), &terminal));
        assert_eq!(marking.span(&terminal), Some(span((0, 1), (0, 12))));
        // Within it: the end moves in, which is the start staying.
        assert!(marking.extend(at(0, 5), &terminal));
        assert_eq!(marking.span(&terminal), Some(span((0, 1), (0, 5))));
    }

    #[test]
    fn a_press_with_shift_after_a_double_click_moves_by_words() {
        let terminal = terminal(30, 3, "one two three four five");
        let mut marking = Marking::press(at(0, 5), Unit::Word, SEPARATORS, &terminal);
        assert!(marking.extend(at(0, 15), &terminal));
        assert_eq!(marking.text(&terminal).as_deref(), Some("two three four"));
        assert!(marking.extend(at(0, 1), &terminal));
        assert_eq!(
            marking.text(&terminal).as_deref(),
            Some("one two three four")
        );
    }

    #[test]
    fn a_marking_stays_with_its_text_as_the_terminal_scrolls() {
        let mut terminal = terminal(10, 3, "a\r\nb\r\nc");
        let mut marking = Marking::press(at(1, 0), Unit::Line, SEPARATORS, &terminal);
        assert_eq!(marking.text(&terminal).as_deref(), Some("b"));
        // Two lines more push the first off the screen, into the lines
        // held, which are numbered as they were.
        terminal.advance(b"\r\nd\r\ne");
        assert!(marking.anchor(&terminal));
        assert_eq!(marking.span(&terminal), Some(span((1, 0), (1, 9))));
        assert_eq!(marking.text(&terminal).as_deref(), Some("b"));
    }

    #[test]
    fn a_marking_of_lines_that_are_gone_is_not_kept() {
        let mut terminal = terminal(10, 3, "a\r\nb\r\nc");
        let mut marking = Marking::press(at(1, 0), Unit::Cell, SEPARATORS, &terminal);
        marking.drag(at(2, 0), &terminal);
        // The alternate screen numbers its lines after all of those before.
        terminal.advance(b"\x1b[?1049h");
        assert!(!marking.anchor(&terminal));
        // And so does the main screen coming back.
        terminal.advance(b"\x1b[?1049l");
        let mut marking = Marking::press(at(1, 0), Unit::Cell, SEPARATORS, &terminal);
        marking.drag(at(2, 0), &terminal);
        assert!(marking.anchor(&terminal));
    }

    #[test]
    fn a_marking_of_lines_that_have_left_the_front_starts_from_the_first_line_held() {
        let mut terminal = Terminal::with_scrollback(Size::new(10, 2), 3);
        terminal.advance(b"0\r\n1\r\n2\r\n3\r\n4");
        let mut marking = Marking::press(at(2, 0), Unit::Cell, SEPARATORS, &terminal);
        marking.drag(at(4, 0), &terminal);
        assert_eq!(marking.text(&terminal).as_deref(), Some("2\n3\n4"));
        // Two lines leave the front of the three that are kept.
        terminal.advance(b"\r\n5\r\n6\r\n7");
        let held = terminal.lines();
        assert!(held.start > 2, "{held:?}");
        assert!(marking.anchor(&terminal));
        let span = marking.span(&terminal).unwrap();
        assert_eq!(span.start, at(held.start, 0));
        assert_eq!(span.end, at(4, 0));
        // Once all of it has gone, there is none of it.
        terminal.advance(b"\r\n8\r\n9\r\n10\r\n11\r\n12\r\n13");
        assert!(!marking.anchor(&terminal));
    }
}
