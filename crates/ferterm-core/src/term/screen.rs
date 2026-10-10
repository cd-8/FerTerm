//! Where lines live and which of them are on show.
//!
//! The child draws on one of two pages. Lines that leave the top of the main
//! page pass into scrollback; the alternate page keeps no history. The
//! viewport is what the user sees: normally the page being drawn on, but it
//! can be moved back over scrollback. Damage is recorded per viewport row,
//! because that is what a renderer redraws.
//!
//! The lines within reach are numbered: history, oldest first, and then the
//! rows of the page in use. A line keeps its number until it leaves. Lines
//! leave at the old end, and their numbers are not given out again; only the
//! rows that a page loses at the bottom when it is made shorter leave at the
//! other end. The alternate page has no history, and while it is in use the
//! main page and its history are out of reach. Changing pages therefore makes
//! every line leave, and the lines of the page that comes into use are
//! numbered after them.

use std::mem;
use std::ops::Range;

use super::row::Row;
use super::scrollback::Scrollback;
use crate::Cell;

/// The two pages, scrollback, the viewport over them and the record of which
/// viewport rows changed. All rows, wherever they are, are `cols` cells long.
pub(super) struct Screen {
    cols: usize,
    /// The page being drawn on, top to bottom. Never empty.
    page: Vec<Row>,
    /// The page not in use: the alternate page, or the main page while the
    /// alternate one is in use. Always as long as `page`.
    parked: Vec<Row>,
    on_alt: bool,
    /// The cursor's row on the main page when it was parked. Resizing keeps
    /// this row on the page, as it does for the cursor of a page in use.
    parked_cursor_row: usize,
    history: Scrollback,
    /// The number of the line on the top row of the page in use. Every other
    /// number follows from it: the lines above the page count down from it
    /// and the rows of the page count up. The lines that have left therefore
    /// need no count of their own. Never less than the number of lines above
    /// the page.
    page_top: u64,
    /// How many lines the viewport is moved back into history.
    offset: usize,
    /// One flag per viewport row.
    dirty: Vec<bool>,
    /// What is handed out in place of a line that is not there.
    filler: Row,
}

impl Screen {
    /// Two blank pages and an empty history of at most `scrollback` lines.
    /// Zero dimensions are raised to one.
    pub fn new(cols: usize, rows: usize, scrollback: usize) -> Self {
        let (cols, rows) = (cols.max(1), rows.max(1));
        Self {
            cols,
            page: vec![Row::new(cols); rows],
            parked: vec![Row::new(cols); rows],
            on_alt: false,
            parked_cursor_row: 0,
            history: Scrollback::new(scrollback),
            page_top: 0,
            offset: 0,
            dirty: vec![true; rows],
            filler: Row::new(cols),
        }
    }

    /// A screen like a new one of the same size and scrollback limit, to
    /// start over with. The lines of this screen have then all left, so the
    /// lines of the new one are numbered after them.
    pub fn successor(&self) -> Self {
        Self {
            page_top: self.lines().end,
            ..Self::new(self.cols, self.page.len(), self.history.limit())
        }
    }

    pub fn cols(&self) -> usize {
        self.cols
    }

    pub fn rows(&self) -> usize {
        self.page.len()
    }

    /// True while the child is drawing on the alternate page.
    pub fn on_alt(&self) -> bool {
        self.on_alt
    }

    // Drawing. Rows are counted from the top of the page in use.

    /// A row to edit. A `row` past the bottom means the last row.
    pub fn row_mut(&mut self, row: usize) -> &mut Row {
        let row = row.min(self.page.len() - 1);
        self.mark(row);
        &mut self.page[row]
    }

    /// Scrolls rows `top..=bottom` up by `count`, bringing in blank rows at
    /// the bottom. The rows that leave go into history when they are the top
    /// of the whole main page, and are lost otherwise.
    pub fn scroll_up(&mut self, top: usize, bottom: usize, count: usize, blank: Cell) {
        let rows = self.page.len();
        if self.on_alt || top != 0 || bottom + 1 < rows {
            return self.delete_lines(top, bottom, count, blank);
        }
        let count = count.min(rows);
        let mut view_moved = false;
        self.page_top += count as u64;
        self.page.rotate_left(count);
        for row in &mut self.page[rows - count..] {
            let mut spare = self.history.push(mem::take(row)).unwrap_or_default();
            spare.reset(self.cols, blank);
            *row = spare;
            // A viewport that is looking at history follows the lines it
            // shows, for as long as history has room to keep them.
            if self.offset > 0 && self.offset < self.history.len() {
                self.offset += 1;
            } else {
                view_moved = true;
            }
        }
        if view_moved {
            self.mark_all();
        }
    }

    /// Removes `count` rows at `top`. The rows down to `bottom` move up and
    /// blank rows fill the space above `bottom`.
    pub fn delete_lines(&mut self, top: usize, bottom: usize, count: usize, blank: Cell) {
        let cols = self.cols;
        let Some(span) = self.span_mut(top, bottom) else {
            return;
        };
        let count = count.min(span.len());
        span.rotate_left(count);
        for row in span.iter_mut().rev().take(count) {
            row.reset(cols, blank);
        }
    }

    /// Opens `count` blank rows at `top`. The rows down to `bottom` move
    /// down and those pushed past `bottom` are lost.
    pub fn insert_lines(&mut self, top: usize, bottom: usize, count: usize, blank: Cell) {
        let cols = self.cols;
        let Some(span) = self.span_mut(top, bottom) else {
            return;
        };
        let count = count.min(span.len());
        span.rotate_right(count);
        for row in span.iter_mut().take(count) {
            row.reset(cols, blank);
        }
    }

    pub fn clear_history(&mut self) {
        self.history.clear();
        self.set_offset(0);
    }

    /// Switches drawing to the alternate page, leaving the main page as it
    /// is. `cursor_row` is where the cursor was on the main page.
    pub fn enter_alt(&mut self, cursor_row: usize) {
        if !self.on_alt {
            self.parked_cursor_row = cursor_row;
            self.swap_pages();
        }
    }

    /// Switches drawing back to the main page.
    pub fn leave_alt(&mut self) {
        if self.on_alt {
            self.swap_pages();
        }
    }

    /// Changes the size of both pages and the width of history. Zero
    /// dimensions are raised to one.
    ///
    /// A page loses rows at the bottom, until that would take the cursor's
    /// row; from then on it loses lines at the top, which the main page
    /// gives to history. A page that grows gains blank rows at the bottom,
    /// but the main page first takes lines back from history at the top.
    /// `cursor_row` is the cursor's row on the page in use.
    ///
    /// Returns how many rows the lines of the main page and of the alternate
    /// page moved down, in that order; negative when they moved up.
    pub fn resize(&mut self, cols: usize, rows: usize, cursor_row: usize) -> [isize; 2] {
        let (cols, rows) = (cols.max(1), rows.max(1));
        let (main, alt, main_cursor_row, alt_cursor_row) = if self.on_alt {
            (
                &mut self.parked,
                &mut self.page,
                self.parked_cursor_row,
                cursor_row,
            )
        } else {
            (&mut self.page, &mut self.parked, cursor_row, 0)
        };

        let main_shift = set_rows(main, rows, cols, main_cursor_row, &mut self.history);
        // A history that keeps nothing, for the page that has none.
        let alt_shift = set_rows(alt, rows, cols, alt_cursor_row, &mut Scrollback::new(0));

        if cols != self.cols {
            for row in main.iter_mut().chain(alt.iter_mut()) {
                row.set_cols(cols);
            }
            self.history.set_cols(cols);
            self.filler.set_cols(cols);
            self.cols = cols;
        }

        // Lines keep their numbers, so the top row of the page in use takes
        // the number of the line that moved onto it.
        let shift = if self.on_alt { alt_shift } else { main_shift };
        self.page_top = self.page_top.saturating_add_signed(-(shift as i64));
        self.parked_cursor_row = main_cursor_row
            .saturating_add_signed(main_shift)
            .min(rows - 1);
        if self.offset > 0 {
            self.offset = self
                .offset
                .saturating_add_signed(-main_shift)
                .min(self.history.len());
        }
        self.dirty = vec![true; rows];
        [main_shift, alt_shift]
    }

    // Reading. Lines are named by their numbers.

    /// The numbers of the lines within reach, oldest first: history and then
    /// the page in use, or the alternate page alone. Never empty.
    pub fn lines(&self) -> Range<u64> {
        self.page_top - self.above_page() as u64..self.page_top + self.page.len() as u64
    }

    /// The line with the given number; a blank line when it is not within
    /// reach.
    pub fn line(&self, line: u64) -> &Row {
        self.held(line).unwrap_or(&self.filler)
    }

    /// The number of the line on the top row of the viewport.
    pub fn viewport_top(&self) -> u64 {
        self.page_top - self.offset as u64
    }

    // Viewing. Rows are counted from the top of the viewport.

    /// The cells of a viewport row; blank cells for a row past the bottom.
    pub fn visible_row(&self, row: usize) -> &[Cell] {
        self.visible(row).cells()
    }

    /// Whether a viewport row continues on the next one.
    pub fn visible_row_wrapped(&self, row: usize) -> bool {
        self.visible(row).wrapped()
    }

    /// How many lines the viewport is moved back into history. The page in
    /// use starts this many rows below the top of the viewport.
    pub fn offset(&self) -> usize {
        self.offset
    }

    /// Moves the viewport `lines` back into history, or forward when
    /// negative, stopping at either end. History belongs to the main page, so
    /// this does nothing while the alternate page is in use.
    pub fn scroll_viewport(&mut self, lines: i32) {
        if self.on_alt {
            return;
        }
        let offset = self.offset.saturating_add_signed(lines as isize);
        self.set_offset(offset.min(self.history.len()));
    }

    pub fn scroll_to_bottom(&mut self) {
        self.set_offset(0);
    }

    /// Records that a viewport row needs redrawing for a reason other than
    /// its cells changing.
    pub fn mark_visible(&mut self, row: usize) {
        if let Some(flag) = self.dirty.get_mut(row) {
            *flag = true;
        }
    }

    /// The viewport rows that changed since the last call, top to bottom.
    pub fn take_dirty(&mut self) -> Vec<u16> {
        let mut rows = Vec::new();
        for (row, flag) in self.dirty.iter_mut().enumerate() {
            if mem::take(flag) {
                rows.push(row as u16);
            }
        }
        rows
    }

    /// The line on a viewport row; a blank line for a row past the bottom.
    fn visible(&self, row: usize) -> &Row {
        if row < self.page.len() {
            self.line(self.viewport_top() + row as u64)
        } else {
            &self.filler
        }
    }

    /// The line with the given number, if it is within reach.
    fn held(&self, line: u64) -> Option<&Row> {
        if let Some(row) = line.checked_sub(self.page_top) {
            return self.page.get(usize::try_from(row).ok()?);
        }
        // How far above the page the line is, and so where in history.
        let above = usize::try_from(self.page_top - line).ok()?;
        self.history.get(self.above_page().checked_sub(above)?)
    }

    /// How many lines of history lie above the page in use. History belongs
    /// to the main page, so the alternate page has none above it.
    fn above_page(&self) -> usize {
        if self.on_alt { 0 } else { self.history.len() }
    }

    /// Rows `top..=bottom` of the page in use, clipped to the page and marked
    /// as changed. `None` when the span is empty.
    fn span_mut(&mut self, top: usize, bottom: usize) -> Option<&mut [Row]> {
        let bottom = bottom.min(self.page.len() - 1);
        if top > bottom {
            return None;
        }
        for row in top..=bottom {
            self.mark(row);
        }
        Some(&mut self.page[top..=bottom])
    }

    fn swap_pages(&mut self) {
        // Every line now within reach leaves, and the numbers go on after
        // them with the oldest line of the other page.
        let next_line = self.lines().end;
        mem::swap(&mut self.page, &mut self.parked);
        self.on_alt = !self.on_alt;
        self.page_top = next_line + self.above_page() as u64;
        self.offset = 0;
        self.mark_all();
    }

    fn set_offset(&mut self, offset: usize) {
        if offset != self.offset {
            self.offset = offset;
            self.mark_all();
        }
    }

    /// Marks a row of the page in use, if the viewport is showing it.
    fn mark(&mut self, row: usize) {
        self.mark_visible(row + self.offset);
    }

    fn mark_all(&mut self) {
        self.dirty.fill(true);
    }
}

/// Gives `page` the height `rows`, exchanging lines with `history` as
/// `Screen::resize` describes, `cursor_row` being the row that must stay.
/// Returns how many rows the page's lines moved down; negative when they
/// moved up.
fn set_rows(
    page: &mut Vec<Row>,
    rows: usize,
    cols: usize,
    cursor_row: usize,
    history: &mut Scrollback,
) -> isize {
    let old_rows = page.len();
    if rows < old_rows {
        let surplus = (cursor_row + 1).saturating_sub(rows).min(old_rows - rows);
        for row in page.drain(..surplus) {
            history.push(row);
        }
        page.truncate(rows);
        -(surplus as isize)
    } else {
        let pulled = (rows - old_rows).min(history.len());
        for _ in 0..pulled {
            if let Some(row) = history.pop() {
                page.insert(0, row);
            }
        }
        page.resize_with(rows, || Row::new(cols));
        pulled as isize
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BLANK: Cell = Cell {
        ch: ' ',
        fg: crate::Color::Default,
        bg: crate::Color::Default,
        attrs: crate::Attrs::empty(),
    };

    /// A screen one column wide whose page rows hold the given characters.
    fn filled(rows: &str, scrollback: usize) -> Screen {
        let mut screen = Screen::new(1, rows.len(), scrollback);
        for (row, ch) in rows.chars().enumerate() {
            write(&mut screen, row, ch);
        }
        screen.take_dirty();
        screen
    }

    fn write(screen: &mut Screen, row: usize, ch: char) {
        screen.row_mut(row).put(0, Cell { ch, ..BLANK });
    }

    /// The first character of every viewport row.
    fn view(screen: &Screen) -> String {
        (0..screen.rows())
            .map(|row| screen.visible_row(row)[0].ch)
            .collect()
    }

    #[test]
    fn lines_leaving_the_top_of_the_main_page_enter_history() {
        let mut screen = filled("abc", 10);
        screen.scroll_up(0, 2, 2, BLANK);
        assert_eq!(view(&screen), "c  ");
        screen.scroll_viewport(2);
        assert_eq!(view(&screen), "abc");
        screen.scroll_viewport(100);
        assert_eq!(view(&screen), "abc");
        screen.scroll_viewport(-1);
        assert_eq!(view(&screen), "bc ");
        screen.scroll_to_bottom();
        assert_eq!(view(&screen), "c  ");
    }

    #[test]
    fn a_partial_region_keeps_no_history() {
        let mut screen = filled("abc", 10);
        screen.scroll_up(1, 2, 1, BLANK);
        screen.scroll_up(0, 1, 1, BLANK);
        assert_eq!(view(&screen), "c  ");
        screen.scroll_viewport(5);
        assert_eq!(view(&screen), "c  ");
    }

    #[test]
    fn deleted_lines_never_enter_history() {
        let mut screen = filled("abc", 10);
        screen.delete_lines(0, 2, 1, BLANK);
        assert_eq!(view(&screen), "bc ");
        screen.scroll_viewport(5);
        assert_eq!(view(&screen), "bc ");
    }

    #[test]
    fn inserted_lines_push_the_rest_down() {
        let mut screen = filled("abcd", 10);
        screen.insert_lines(1, 2, 1, BLANK);
        assert_eq!(view(&screen), "a bd");
        screen.insert_lines(0, 3, 9, BLANK);
        assert_eq!(view(&screen), "    ");
    }

    #[test]
    fn the_alternate_page_keeps_no_history_and_cannot_be_scrolled_back() {
        let mut screen = filled("abc", 10);
        screen.scroll_up(0, 2, 1, BLANK);
        screen.enter_alt(0);
        assert!(screen.on_alt());
        assert_eq!(view(&screen), "   ");
        write(&mut screen, 0, 'x');
        screen.scroll_up(0, 2, 1, BLANK);
        screen.scroll_viewport(5);
        assert_eq!(view(&screen), "   ");
        screen.leave_alt();
        assert_eq!(view(&screen), "bc ");
        screen.scroll_viewport(5);
        assert_eq!(view(&screen), "abc");
    }

    #[test]
    fn a_scrolled_back_viewport_stays_on_the_same_lines() {
        let mut screen = filled("abc", 10);
        screen.scroll_up(0, 2, 1, BLANK);
        screen.scroll_viewport(1);
        screen.take_dirty();
        screen.scroll_up(0, 2, 2, BLANK);
        assert_eq!(view(&screen), "abc");
        assert!(screen.take_dirty().is_empty());
        assert_eq!(screen.offset(), 3);
    }

    #[test]
    fn a_scrolled_back_viewport_moves_once_history_is_full() {
        let mut screen = filled("abc", 2);
        screen.scroll_up(0, 2, 2, BLANK);
        screen.scroll_viewport(2);
        screen.take_dirty();
        assert_eq!(view(&screen), "abc");
        screen.scroll_up(0, 2, 1, BLANK);
        assert_eq!(view(&screen), "bc ");
        assert_eq!(screen.take_dirty(), [0, 1, 2]);
    }

    #[test]
    fn edits_damage_only_the_rows_on_show() {
        let mut screen = filled("abc", 10);
        write(&mut screen, 1, 'x');
        assert_eq!(screen.take_dirty(), [1]);
        assert!(screen.take_dirty().is_empty());

        screen.scroll_up(0, 2, 1, BLANK);
        assert_eq!(screen.take_dirty(), [0, 1, 2]);
        screen.scroll_viewport(1);
        assert_eq!(screen.take_dirty(), [0, 1, 2]);
        // The page now starts on viewport row 1, so its last row is hidden.
        write(&mut screen, 0, 'y');
        write(&mut screen, 2, 'z');
        assert_eq!(screen.take_dirty(), [1]);
        screen.insert_lines(0, 2, 1, BLANK);
        assert_eq!(screen.take_dirty(), [1, 2]);
    }

    #[test]
    fn shrinking_gives_top_lines_to_history_only_to_keep_the_cursor() {
        let mut screen = filled("abcd", 10);
        // Cursor on `b`: the two rows below it are dropped instead.
        assert_eq!(screen.resize(1, 2, 1), [0, 0]);
        assert_eq!(view(&screen), "ab");

        // Cursor on `d`: the top two rows go to history to keep it on the page.
        let mut screen = filled("abcd", 10);
        assert_eq!(screen.resize(1, 2, 3), [-2, 0]);
        assert_eq!(view(&screen), "cd");
        screen.scroll_viewport(2);
        assert_eq!(view(&screen), "ab");
    }

    #[test]
    fn growing_takes_lines_back_from_history_before_adding_blank_rows() {
        let mut screen = filled("abc", 10);
        screen.scroll_up(0, 2, 1, BLANK);
        assert_eq!(view(&screen), "bc ");
        assert_eq!(screen.resize(1, 6, 1), [1, 0]);
        assert_eq!(view(&screen), "abc   ");
        assert_eq!(screen.take_dirty(), [0, 1, 2, 3, 4, 5]);
    }

    #[test]
    fn the_parked_main_page_is_resized_around_its_own_cursor() {
        let mut screen = filled("abcd", 10);
        screen.enter_alt(3);
        assert_eq!(screen.resize(1, 2, 0), [-2, 0]);
        screen.leave_alt();
        assert_eq!(view(&screen), "cd");
        screen.scroll_viewport(2);
        assert_eq!(view(&screen), "ab");
    }

    #[test]
    fn the_alternate_page_keeps_its_cursor_row_but_gives_nothing_to_history() {
        let mut screen = filled("abcd", 10);
        screen.enter_alt(0);
        for (row, ch) in "wxyz".chars().enumerate() {
            write(&mut screen, row, ch);
        }
        assert_eq!(screen.resize(1, 2, 3), [0, -2]);
        assert_eq!(view(&screen), "yz");
        assert_eq!(screen.resize(1, 4, 1), [0, 0]);
        assert_eq!(view(&screen), "yz  ");
        screen.leave_alt();
        assert_eq!(view(&screen), "ab  ");
        screen.scroll_viewport(5);
        assert_eq!(view(&screen), "ab  ");
    }

    #[test]
    fn changing_width_reaches_history_too() {
        let mut screen = filled("abc", 10);
        screen.scroll_up(0, 2, 3, BLANK);
        screen.resize(4, 3, 0);
        screen.scroll_viewport(3);
        assert_eq!(view(&screen), "abc");
        for row in 0..5 {
            assert_eq!(screen.visible_row(row).len(), 4);
        }
    }

    #[test]
    fn zero_dimensions_are_raised_to_one() {
        let mut screen = Screen::new(0, 0, 10);
        assert_eq!((screen.cols(), screen.rows()), (1, 1));
        screen.resize(0, 0, 0);
        assert_eq!((screen.cols(), screen.rows()), (1, 1));
        assert_eq!(screen.visible_row(0).len(), 1);
    }
}
