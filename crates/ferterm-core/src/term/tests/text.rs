use super::*;

/// The text from one cell to another, each given as its line and column.
fn text(term: &Terminal, start: (u64, u16), end: (u64, u16)) -> String {
    term.text(Span {
        start: Point::new(start.0, start.1),
        end: Point::new(end.0, end.1),
    })
}

/// The text of every line held.
fn all(term: &Terminal) -> String {
    text(term, (0, 0), (u64::MAX, u16::MAX))
}

#[test]
fn a_span_includes_the_cells_at_both_its_ends() {
    let term = fed(10, 2, "hello");
    assert_eq!(text(&term, (0, 1), (0, 3)), "ell");
    assert_eq!(text(&term, (0, 0), (0, 0)), "h");
    assert_eq!(text(&term, (0, 4), (0, 4)), "o");
}

#[test]
fn lines_are_joined_with_line_breaks() {
    let term = fed(10, 3, "one\r\ntwo\r\nthree");
    assert_eq!(text(&term, (0, 1), (2, 2)), "ne\ntwo\nthr");
    assert_eq!(text(&term, (0, 0), (1, 0)), "one\nt");
}

#[test]
fn a_line_that_wrapped_is_joined_to_the_next_with_nothing() {
    let term = fed(5, 4, "abcdefghijkl\r\nxy");
    assert_eq!(lines(&term), ["abcde", "fghij", "kl", "xy"]);
    assert_eq!(all(&term), "abcdefghijkl\nxy");
    assert_eq!(text(&term, (0, 3), (1, 1)), "defg");
}

#[test]
fn padding_after_the_last_character_of_a_line_is_left_out() {
    let term = fed(10, 3, "ab  cd\r\n\r\n  x");
    assert_eq!(text(&term, (0, 0), (0, 9)), "ab  cd");
    assert_eq!(all(&term), "ab  cd\n\n  x");
    // A span that starts in the padding still ends its line.
    assert_eq!(text(&term, (0, 8), (2, 2)), "\n\n  x");
    // And one that lies wholly in it is empty.
    assert_eq!(text(&term, (0, 6), (0, 9)), "");
    assert_eq!(text(&term, (1, 0), (1, 9)), "");
}

#[test]
fn padding_is_padding_whatever_its_colour() {
    let term = fed(10, 2, "ab\x1b[44m\x1b[K\x1b[4m  \r\ncd");
    assert_eq!(all(&term), "ab\ncd");
}

#[test]
fn blanks_at_the_end_of_a_line_that_wrapped_are_text() {
    let term = fed(5, 2, "ab   cd");
    assert_eq!(lines(&term), ["ab", "cd"]);
    assert_eq!(all(&term), "ab   cd");
}

#[test]
fn a_double_width_character_is_one_character() {
    let term = fed(10, 1, "a世b界");
    assert_eq!(all(&term), "a世b界");
    assert_eq!(text(&term, (0, 1), (0, 3)), "世b");
}

#[test]
fn a_span_on_half_of_a_double_width_character_includes_it_whole() {
    // `世` is in columns 1 and 2, `界` in columns 4 and 5.
    let term = fed(10, 1, "a世b界");
    // Starting on a second half.
    assert_eq!(text(&term, (0, 2), (0, 3)), "世b");
    // Ending on a first half, and on a second half.
    assert_eq!(text(&term, (0, 0), (0, 1)), "a世");
    assert_eq!(text(&term, (0, 0), (0, 2)), "a世");
    assert_eq!(text(&term, (0, 3), (0, 4)), "b界");
    // Either half alone.
    assert_eq!(text(&term, (0, 1), (0, 1)), "世");
    assert_eq!(text(&term, (0, 2), (0, 2)), "世");
    assert_eq!(text(&term, (0, 5), (0, 9)), "界");
}

#[test]
fn double_width_characters_are_read_across_a_wrap() {
    let term = fed(4, 2, "世界你好");
    assert_eq!(lines(&term), ["世界", "你好"]);
    assert_eq!(all(&term), "世界你好");
    assert_eq!(text(&term, (0, 3), (1, 0)), "界你");
}

#[test]
fn text_is_read_from_scrollback_wherever_the_viewport_is() {
    let mut term = fed(10, 2, "one\r\ntwo\r\nthree\r\nfour\r\nfive");
    let everything = "one\ntwo\nthree\nfour\nfive";
    assert_eq!(all(&term), everything);
    assert_eq!(text(&term, (1, 1), (3, 1)), "wo\nthree\nfo");

    term.scroll_viewport(2);
    assert_eq!(all(&term), everything);
    assert_eq!(text(&term, (1, 1), (3, 1)), "wo\nthree\nfo");
}

#[test]
fn a_span_keeps_its_text_while_output_arrives() {
    let mut term = fed(5, 2, "abcdefg\r\nxyz");
    let before = text(&term, (0, 2), (2, 1));
    assert_eq!(before, "cdefg\nxy");

    term.advance(b"\r\nmore\r\nand more");
    assert_eq!(text(&term, (0, 2), (2, 1)), before);
}

#[test]
fn a_span_that_runs_backwards_is_read_forwards() {
    let term = fed(10, 3, "one\r\ntwo\r\nthree");
    assert_eq!(text(&term, (2, 2), (0, 1)), "ne\ntwo\nthr");
    assert_eq!(text(&term, (1, 2), (1, 1)), "wo");
}

#[test]
fn a_column_past_the_last_one_stands_for_the_last() {
    let term = fed(4, 2, "abcdefg");
    assert_eq!(text(&term, (0, 2), (0, 500)), "cd");
    assert_eq!(text(&term, (0, u16::MAX), (1, 0)), "de");
    assert_eq!(text(&term, (0, 9), (0, 400)), "d");
}

#[test]
fn a_point_past_the_last_line_stands_for_the_last_cell_held() {
    let term = fed(10, 2, "one\r\ntwo\r\nthree");
    assert_eq!(term.lines(), 0..3);
    assert_eq!(text(&term, (1, 1), (3, 0)), "wo\nthree");
    assert_eq!(text(&term, (1, 1), (u64::MAX, 0)), "wo\nthree");
    // Both ends there: the last cell alone, which is padding.
    assert_eq!(text(&term, (7, 0), (9, 0)), "");
}

#[test]
fn a_point_on_a_line_that_has_left_stands_for_the_first_cell_held() {
    let mut term = Terminal::with_scrollback(Size::new(10, 2), 1);
    term.advance(b"one\r\ntwo\r\nthree\r\nfour");
    assert_eq!(term.lines(), 1..4);
    assert_eq!(text(&term, (0, 2), (2, 1)), "two\nth");
    // Both ends there: the first cell alone.
    assert_eq!(text(&term, (0, 1), (0, 2)), "t");
}

#[test]
fn on_the_alternate_screen_only_its_rows_are_read() {
    let mut term = fed(10, 2, "one\r\ntwo\r\nthree");
    term.advance(b"\x1b[?1049h\x1b[Halt\r\nscreen");
    assert_eq!(term.lines(), 3..5);
    assert_eq!(all(&term), "alt\nscreen");
    assert_eq!(text(&term, (1, 0), (3, 1)), "al");

    term.advance(b"\x1b[?1049l");
    assert_eq!(all(&term), "one\ntwo\nthree");
}

/// The characters from one cell to another with the cells of each, a cell
/// given as its line and column.
type Placed = (char, Option<((u64, u16), (u64, u16))>);

fn char_cells(term: &Terminal, start: (u64, u16), end: (u64, u16)) -> Vec<Placed> {
    let span = Span {
        start: Point::new(start.0, start.1),
        end: Point::new(end.0, end.1),
    };
    let at = |point: Point| (point.line, point.col);
    term.char_cells(span)
        .map(|(ch, cells)| (ch, cells.map(|cells| (at(cells.start), at(cells.end)))))
        .collect()
}

/// A character in one cell.
fn narrow(ch: char, line: u64, col: u16) -> Placed {
    (ch, Some(((line, col), (line, col))))
}

#[test]
fn each_character_comes_with_the_cell_it_is_in() {
    let term = fed(10, 2, "hello");
    assert_eq!(
        char_cells(&term, (0, 1), (0, 3)),
        [narrow('e', 0, 1), narrow('l', 0, 2), narrow('l', 0, 3)]
    );
    assert_eq!(char_cells(&term, (0, 4), (0, 4)), [narrow('o', 0, 4)]);
}

#[test]
fn a_double_width_character_comes_once_with_both_its_cells() {
    // `世` is in columns 1 and 2, `界` in columns 4 and 5.
    let term = fed(10, 1, "a世b界");
    let wide = |ch, from, to| (ch, Some(((0, from), (0, to))));
    assert_eq!(
        char_cells(&term, (0, 0), (0, 9)),
        [
            narrow('a', 0, 0),
            wide('世', 1, 2),
            narrow('b', 0, 3),
            wide('界', 4, 5)
        ]
    );
    // Whole, from either of its halves.
    assert_eq!(char_cells(&term, (0, 2), (0, 2)), [wide('世', 1, 2)]);
    assert_eq!(char_cells(&term, (0, 3), (0, 4)).len(), 2);
}

#[test]
fn a_line_break_is_in_no_cell_and_a_wrap_is_no_character() {
    let term = fed(3, 4, "abcd\r\n\r\nx");
    assert_eq!(lines(&term), ["abc", "d", "", "x"]);
    assert_eq!(
        char_cells(&term, (0, 1), (3, 0)),
        [
            narrow('b', 0, 1),
            narrow('c', 0, 2),
            // The line wrapped: what follows is on the next one.
            narrow('d', 1, 0),
            ('\n', None),
            ('\n', None),
            narrow('x', 3, 0)
        ]
    );
}

#[test]
fn the_characters_and_their_cells_give_the_text_and_its_spans() {
    let mut term = fed(6, 3, "ab  世界cd\r\n\r\nThe fox, 世 x\r\nlast");
    term.advance(b"\r\n and more   text");
    let everything = Span {
        start: Point::new(0, 0),
        end: Point::new(u64::MAX, u16::MAX),
    };
    let read: Vec<(char, Option<Span>)> = term.char_cells(everything).collect();
    let chars: String = read.iter().map(|&(ch, _)| ch).collect();
    assert_eq!(chars, term.text(everything));
    assert!(chars.contains('\n') && chars.contains('世'));

    // Any stretch of them is the text of the span from the first cell of
    // its first character to the last cell of its last.
    let placed: Vec<(char, Span)> = read
        .iter()
        .filter_map(|&(ch, cells)| Some((ch, cells?)))
        .collect();
    for from in 0..placed.len() {
        for to in from..placed.len().min(from + 9) {
            let span = Span {
                start: placed[from].1.start,
                end: placed[to].1.end,
            };
            let expected: String = term.char_cells(span).map(|(ch, _)| ch).collect();
            assert_eq!(term.text(span), expected, "{from} to {to}");
            assert!(expected.starts_with(placed[from].0), "{from} to {to}");
            assert!(expected.ends_with(placed[to].0), "{from} to {to}");
        }
    }
}

#[test]
fn characters_are_read_from_scrollback_as_from_the_screen() {
    let mut term = fed(4, 2, "abcdef\r\n世界\r\nxy\r\nz");
    assert_eq!(term.lines(), 0..5);
    let all = |term: &Terminal| char_cells(term, (0, 0), (u64::MAX, u16::MAX));
    let before = all(&term);
    assert_eq!(before[4], narrow('e', 1, 0));
    assert_eq!(before[7], ('世', Some(((2, 0), (2, 1)))));
    term.scroll_viewport(3);
    assert_eq!(all(&term), before);
}

#[test]
fn reading_characters_stops_where_the_span_does_and_stays_within_reach() {
    let mut term = Terminal::with_scrollback(Size::new(10, 2), 1);
    term.advance(b"one\r\ntwo\r\nthree\r\nfour");
    assert_eq!(term.lines(), 1..4);
    // A point on a line that has left stands for the first cell held.
    assert_eq!(
        char_cells(&term, (0, 5), (1, 1)),
        [narrow('t', 1, 0), narrow('w', 1, 1)]
    );
    // And one past the last line for the last cell held, which is padding.
    assert_eq!(
        char_cells(&term, (3, 2), (9, 0)),
        [narrow('u', 3, 2), narrow('r', 3, 3)]
    );
    // Backwards is read forwards.
    assert_eq!(char_cells(&term, (2, 1), (2, 0)).len(), 2);
    // Only as much is read as is asked for.
    let whole = Span {
        start: Point::new(0, 0),
        end: Point::new(u64::MAX, u16::MAX),
    };
    let first: Vec<char> = term.char_cells(whole).map(|(ch, _)| ch).take(2).collect();
    assert_eq!(first, ['t', 'w']);
}

#[test]
fn the_smallest_terminal_has_text_too() {
    let term = fed(1, 1, "a");
    assert_eq!(all(&term), "a");
    let term = fed(1, 3, "abc");
    assert_eq!(all(&term), "abc");
    assert_eq!(text(&term, (1, 0), (2, 0)), "bc");
}
