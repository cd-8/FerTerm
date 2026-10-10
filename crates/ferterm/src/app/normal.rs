//! Normal mode and visual mode: a cursor that goes anywhere in what the
//! terminal holds, a selection that stretches to it, and a search.
//!
//! Its parts, by what each one knows:
//!
//! - `motion`: where each motion leads, and with that what a position, a
//!   line of text and a word are.
//! - `search`: the next occurrence from the cursor, and those in view.
//! - `view`: which lines are on show, and so where on the screen a point is.

mod motion;
mod search;
mod view;

/// What the tests of this module and of its parts start from.
#[cfg(test)]
mod testing {
    use ferterm_core::{Size, Terminal};

    /// A terminal of the given size that has received `output`.
    pub fn terminal(cols: u16, rows: u16, output: &str) -> Terminal {
        let mut terminal = Terminal::new(Size::new(cols, rows));
        terminal.advance(output.as_bytes());
        terminal
    }

    /// A terminal that has printed `line-0` to `line-{count - 1}`, each on
    /// a line of its own, so that line number `n` holds `line-n`. The
    /// shell's cursor is after the last of them.
    pub fn numbered(cols: u16, rows: u16, count: u32) -> Terminal {
        let lines: Vec<String> = (0..count).map(|line| format!("line-{line}")).collect();
        terminal(cols, rows, &lines.join("\r\n"))
    }
}
