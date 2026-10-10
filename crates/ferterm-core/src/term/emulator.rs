//! What each control function does to the screen.
//!
//! This is the terminal as a program sees it: a cursor that prints and moves,
//! a region that scrolls, tab stops, character sets and modes. The functions
//! are named for what they do. Which bytes ask for them is the business of
//! `dispatch`.
//!
//! Rows and columns are counted from zero throughout. Arguments that point off
//! the screen are brought back onto it, so no function here can fail.

use std::ops::Range;

use unicode_width::UnicodeWidthChar;

use super::charset::{Charset, Charsets};
use super::screen::Screen;
use super::sgr::Pen;
use super::tabs::TabStops;
use super::{Cursor, CursorShape};
use crate::{Cell, Size};

pub(super) struct Emulator {
    screen: Screen,
    cursor: Position,
    region: Region,
    tabs: TabStops,
    charsets: Charsets,
    pen: Pen,
    modes: Modes,
    shape: CursorShape,
    /// The character printed most recently, which `repeat` prints again.
    last_printed: Option<char>,
}

/// Where the cursor is on the page in use. Always on the page.
#[derive(Clone, Copy, Debug, Default)]
struct Position {
    row: usize,
    col: usize,
    /// Set by printing in the last column. The cursor stays on that column,
    /// and the next character printed goes to the start of the next line
    /// instead. Anything else that places the cursor clears it.
    wrap_pending: bool,
}

/// The rows that scroll: `top..=bottom`.
#[derive(Clone, Copy, Debug)]
struct Region {
    top: usize,
    bottom: usize,
}

impl Region {
    fn contains(&self, row: usize) -> bool {
        (self.top..=self.bottom).contains(&row)
    }
}

struct Modes {
    /// Printing past the last column continues on the next line.
    autowrap: bool,
    /// Row addresses count from the top of the scroll region and the cursor
    /// cannot be addressed out of it.
    origin: bool,
    /// Printing pushes the rest of the line right instead of overwriting it.
    insert: bool,
    cursor_visible: bool,
}

impl Default for Modes {
    fn default() -> Self {
        Self {
            autowrap: true,
            origin: false,
            insert: false,
            cursor_visible: true,
        }
    }
}

impl Emulator {
    /// A blank terminal that keeps at most `scrollback` lines of history.
    pub fn new(size: Size, scrollback: usize) -> Self {
        let screen = Screen::new(size.cols.into(), size.rows.into(), scrollback);
        Self {
            cursor: Position::default(),
            region: Region {
                top: 0,
                bottom: screen.rows() - 1,
            },
            tabs: TabStops::new(screen.cols()),
            charsets: Charsets::default(),
            pen: Pen::default(),
            modes: Modes::default(),
            shape: CursorShape::default(),
            last_printed: None,
            screen,
        }
    }

    pub fn screen(&self) -> &Screen {
        &self.screen
    }

    pub fn screen_mut(&mut self) -> &mut Screen {
        &mut self.screen
    }

    pub fn size(&self) -> Size {
        Size::new(self.screen.cols() as u16, self.screen.rows() as u16)
    }

    /// The cursor as the viewport shows it.
    pub fn cursor(&self) -> Cursor {
        let last = self.screen.rows() - 1;
        let row = self.cursor.row + self.screen.offset();
        Cursor {
            col: self.cursor.col as u16,
            row: row.min(last) as u16,
            visible: self.modes.cursor_visible && row <= last,
            shape: self.shape,
        }
    }

    /// Changes the screen size. The scroll region goes back to the whole
    /// screen.
    pub fn resize(&mut self, size: Size) {
        let (cols, rows) = (usize::from(size.cols).max(1), usize::from(size.rows).max(1));
        if (cols, rows) == (self.screen.cols(), self.screen.rows()) {
            return;
        }
        let shift = self.screen.resize(cols, rows, self.cursor.row);
        if !self.screen.on_alt() {
            self.cursor.row = self.cursor.row.saturating_add_signed(shift);
        }
        self.cursor = Position {
            row: self.cursor.row.min(rows - 1),
            col: self.cursor.col.min(cols - 1),
            wrap_pending: false,
        };
        self.region = Region {
            top: 0,
            bottom: rows - 1,
        };
        self.tabs.resize(cols);
    }
}

/// Printing.
impl Emulator {
    /// Prints a character at the cursor. Control characters and characters
    /// that take no column of their own are dropped.
    pub fn print(&mut self, c: char) {
        let c = self.charsets.map(c);
        let width = match c {
            ' '..='~' => 1,
            _ => match c.width() {
                Some(width @ 1..) => width,
                _ => return,
            },
        };
        self.last_printed = Some(c);
        self.put(c, width);
    }

    /// Prints the most recently printed character `count` more times.
    pub fn repeat(&mut self, count: usize) {
        let Some(c) = self.last_printed else {
            return;
        };
        // More repeats than there are cells would only redraw the same screen.
        let count = count.min(self.screen.cols() * self.screen.rows());
        let width = c.width().unwrap_or(1);
        for _ in 0..count {
            self.put(c, width);
        }
    }

    /// Writes a printable character `width` columns wide and advances the
    /// cursor.
    fn put(&mut self, c: char, width: usize) {
        let cols = self.screen.cols();
        if width > cols {
            return;
        }
        if self.cursor.wrap_pending {
            self.wrap();
        }
        // The cursor is always on the page, so only a double-width character
        // can fail to fit in what is left of the row.
        if self.cursor.col + width > cols {
            if !self.modes.autowrap {
                return;
            }
            self.wrap();
        }

        let Position { row, col, .. } = self.cursor;
        let cell = self.pen.cell(c);
        let blank = self.blank();
        let insert = self.modes.insert;
        let line = self.screen.row_mut(row);
        if insert {
            line.insert_cells(col, width, blank);
        }
        if width == 1 {
            line.put(col, cell);
        } else {
            line.put_wide(col, cell);
        }

        if col + width < cols {
            self.cursor.col = col + width;
        } else {
            self.cursor.col = cols - 1;
            self.cursor.wrap_pending = self.modes.autowrap;
        }
    }

    /// Continues the line being printed on the next row.
    fn wrap(&mut self) {
        self.screen.row_mut(self.cursor.row).set_wrapped(true);
        self.cursor.col = 0;
        self.index();
    }

    /// Changes the colours and attributes of what is printed from now on,
    /// as the parameters of an SGR sequence say. Each item is a parameter
    /// followed by its sub-parameters.
    pub fn select_graphic_rendition<'a>(&mut self, params: impl IntoIterator<Item = &'a [u16]>) {
        self.pen.apply(params);
    }

    /// The cell that erased and newly exposed areas are filled with.
    fn blank(&self) -> Cell {
        self.pen.blank()
    }
}

/// Moving the cursor.
impl Emulator {
    /// Moves down a line, scrolling the region when the cursor is on its
    /// last row.
    pub fn index(&mut self) {
        self.cursor.wrap_pending = false;
        if self.cursor.row == self.region.bottom {
            self.scroll_up(1);
        } else if self.cursor.row + 1 < self.screen.rows() {
            self.cursor.row += 1;
        }
    }

    /// Moves up a line, scrolling the region when the cursor is on its first
    /// row.
    pub fn reverse_index(&mut self) {
        self.cursor.wrap_pending = false;
        if self.cursor.row == self.region.top {
            self.scroll_down(1);
        } else if self.cursor.row > 0 {
            self.cursor.row -= 1;
        }
    }

    /// Moves to the start of the next line, scrolling like `index`.
    pub fn next_line(&mut self) {
        self.carriage_return();
        self.index();
    }

    pub fn carriage_return(&mut self) {
        self.place(self.cursor.row, 0);
    }

    pub fn backspace(&mut self) {
        self.cursor_back(1);
    }

    /// Moves up, stopping at the top of the scroll region unless the cursor
    /// is already above it.
    pub fn cursor_up(&mut self, count: usize) {
        let Position { row, col, .. } = self.cursor;
        let limit = if row >= self.region.top {
            self.region.top
        } else {
            0
        };
        self.place(row.saturating_sub(count).max(limit), col);
    }

    /// Moves down, stopping at the bottom of the scroll region unless the
    /// cursor is already below it.
    pub fn cursor_down(&mut self, count: usize) {
        let Position { row, col, .. } = self.cursor;
        let limit = if row <= self.region.bottom {
            self.region.bottom
        } else {
            usize::MAX
        };
        self.place(row.saturating_add(count).min(limit), col);
    }

    pub fn cursor_forward(&mut self, count: usize) {
        self.place(self.cursor.row, self.cursor.col.saturating_add(count));
    }

    pub fn cursor_back(&mut self, count: usize) {
        self.place(self.cursor.row, self.cursor.col.saturating_sub(count));
    }

    /// Moves to `col` on the current row.
    pub fn set_column(&mut self, col: usize) {
        self.place(self.cursor.row, col);
    }

    /// Moves to an addressed row, keeping the column. See `goto`.
    pub fn set_row(&mut self, row: usize) {
        self.goto(row, self.cursor.col);
    }

    /// Moves to an addressed position. In origin mode `row` counts from the
    /// top of the scroll region and the cursor stays inside the region.
    pub fn goto(&mut self, row: usize, col: usize) {
        let row = if self.modes.origin {
            self.region
                .top
                .saturating_add(row)
                .min(self.region.bottom)
        } else {
            row
        };
        self.place(row, col);
    }

    /// Moves forward to the `count`th next tab stop.
    pub fn tab(&mut self, count: usize) {
        for _ in 0..count {
            let next = self.tabs.next(self.cursor.col);
            if next == self.cursor.col {
                break;
            }
            self.cursor.col = next;
        }
    }

    /// Moves back to the `count`th previous tab stop.
    pub fn back_tab(&mut self, count: usize) {
        let mut col = self.cursor.col;
        for _ in 0..count {
            if col == 0 {
                break;
            }
            col = self.tabs.previous(col);
        }
        self.place(self.cursor.row, col);
    }

    /// Puts a tab stop at the cursor's column.
    pub fn set_tab_stop(&mut self) {
        self.tabs.set(self.cursor.col);
    }

    /// Removes the tab stop at the cursor's column.
    pub fn clear_tab_stop(&mut self) {
        self.tabs.clear(self.cursor.col);
    }

    pub fn clear_all_tab_stops(&mut self) {
        self.tabs.clear_all();
    }

    /// Puts the cursor at the nearest position on the page.
    fn place(&mut self, row: usize, col: usize) {
        self.cursor = Position {
            row: row.min(self.screen.rows() - 1),
            col: col.min(self.screen.cols() - 1),
            wrap_pending: false,
        };
    }
}

/// Scrolling.
impl Emulator {
    /// Makes rows `top..=bottom` the scroll region and sends the cursor home.
    /// Without `bottom` the region reaches the last row. A region of fewer
    /// than two rows is refused.
    pub fn set_scroll_region(&mut self, top: usize, bottom: Option<usize>) {
        let last = self.screen.rows() - 1;
        let bottom = bottom.map_or(last, |bottom| bottom.min(last));
        if top < bottom {
            self.region = Region { top, bottom };
            self.goto(0, 0);
        }
    }

    /// Scrolls the region up by `count` lines. Lines leaving a region that
    /// covers the whole main page go into scrollback.
    pub fn scroll_up(&mut self, count: usize) {
        let blank = self.blank();
        self.screen
            .scroll_up(self.region.top, self.region.bottom, count, blank);
    }

    /// Scrolls the region down by `count` lines.
    pub fn scroll_down(&mut self, count: usize) {
        let blank = self.blank();
        self.screen
            .insert_lines(self.region.top, self.region.bottom, count, blank);
    }
}

/// Character sets.
impl Emulator {
    /// Puts `charset` in slot G0 (`slot` 0) or G1 (`slot` 1).
    pub fn designate_charset(&mut self, slot: usize, charset: Charset) {
        self.charsets.designate(slot, charset);
    }

    /// Prints with the G1 character set from now on.
    pub fn shift_out(&mut self) {
        self.charsets.shift_out();
    }

    /// Prints with the G0 character set from now on.
    pub fn shift_in(&mut self) {
        self.charsets.shift_in();
    }
}

/// How much of a line or of the screen an erase covers.
#[derive(Clone, Copy, Debug)]
pub(super) enum Extent {
    /// From the cursor to the end.
    ToEnd,
    /// From the start up to and including the cursor.
    ToStart,
    Whole,
}

/// Erasing, inserting and deleting. Cells and rows that become empty take the
/// blank cell; nothing here moves the cursor off its row.
impl Emulator {
    pub fn erase_display(&mut self, extent: Extent) {
        let (row, rows, cols) = (self.cursor.row, self.screen.rows(), self.screen.cols());
        let other_rows = match extent {
            Extent::ToEnd => row + 1..rows,
            Extent::ToStart => 0..row,
            Extent::Whole => 0..rows,
        };
        for row in other_rows {
            self.erase(row, 0..cols);
        }
        self.erase_line(extent);
    }

    pub fn erase_line(&mut self, extent: Extent) {
        let Position { row, col, .. } = self.cursor;
        let cols = match extent {
            Extent::ToEnd => col..self.screen.cols(),
            Extent::ToStart => 0..col + 1,
            Extent::Whole => 0..self.screen.cols(),
        };
        self.erase(row, cols);
    }

    /// Erases `count` cells starting at the cursor.
    pub fn erase_chars(&mut self, count: usize) {
        let Position { row, col, .. } = self.cursor;
        self.erase(row, col..col.saturating_add(count));
    }

    /// Opens `count` blank cells at the cursor, pushing the rest of the line
    /// right.
    pub fn insert_chars(&mut self, count: usize) {
        let (Position { row, col, .. }, blank) = (self.cursor, self.blank());
        self.cursor.wrap_pending = false;
        self.screen.row_mut(row).insert_cells(col, count, blank);
    }

    /// Removes `count` cells at the cursor, pulling the rest of the line left.
    pub fn delete_chars(&mut self, count: usize) {
        let (Position { row, col, .. }, blank) = (self.cursor, self.blank());
        self.cursor.wrap_pending = false;
        self.screen.row_mut(row).delete_cells(col, count, blank);
    }

    /// Opens `count` blank lines at the cursor's row, pushing the lines below
    /// toward the bottom of the scroll region, and returns the cursor to the
    /// first column. Does nothing when the cursor is outside the region.
    pub fn insert_lines(&mut self, count: usize) {
        if self.region.contains(self.cursor.row) {
            let blank = self.blank();
            self.screen
                .insert_lines(self.cursor.row, self.region.bottom, count, blank);
            self.carriage_return();
        }
    }

    /// Removes `count` lines at the cursor's row, pulling up the lines below
    /// as far as the bottom of the scroll region, and returns the cursor to
    /// the first column. Does nothing when the cursor is outside the region.
    pub fn delete_lines(&mut self, count: usize) {
        if self.region.contains(self.cursor.row) {
            let blank = self.blank();
            self.screen
                .delete_lines(self.cursor.row, self.region.bottom, count, blank);
            self.carriage_return();
        }
    }

    /// Forgets the lines that have scrolled off the screen.
    pub fn clear_scrollback(&mut self) {
        self.screen.clear_history();
    }

    fn erase(&mut self, row: usize, cols: Range<usize>) {
        let blank = self.blank();
        self.cursor.wrap_pending = false;
        self.screen.row_mut(row).erase(cols, blank);
    }
}
