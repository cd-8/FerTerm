//! What the commands that make use of the text of a pane do: select all of
//! it, save it to a file, copy the directory the pane is in, and forget
//! what has scrolled off.
//!
//! None of them is a key of the shell's, and each acts on the pane with the
//! focus. The scroll commands that go all the way, `scroll_to_top` and
//! `scroll_to_bottom`, are no part of this: they are scroll commands like
//! the others, by `ScrollAmount::All`.
//!
//! # Selecting all
//!
//! `select_all` is a selection of lines in normal mode, from the oldest
//! line the pane holds to the newest one with anything on it
//! ([`Normal::select_all`]). From insert mode it enters normal mode for
//! that: the selection is the mode's, and what is done with it, `y` or
//! `copy`, is too. In the mode it comes to, visual mode, `ctrl+shift+c` is
//! `copy` as it is in insert mode, so that the keys that select all and
//! copy it are the same ones from every mode.
//!
//! # Saving the text
//!
//! `save_output` asks for a file in a line over the pane, which starts with
//! one that is made up:
//!
//! ```text
//! save output to: C:\Users\ada\Documents\ferterm-bash-2026-12-11T14-03-22Z.txt
//! ```
//!
//! That is a file in the user's Documents folder, named after what the
//! pane is called and the moment in UTC, so that no two are alike and they
//! sort by time. Enter writes it and Escape leaves. A path that is not
//! complete is taken to be in the Documents folder.
//!
//! What is written is the text of the pane as `Terminal::text` gives it
//! for all the lines it holds: a line that wrapped is one line, the blanks
//! after the end of a line are left out, and so are the blank rows below
//! the last text. The text ends with one line break. Lines end as the
//! platform's do (`\r\n` on Windows), which is what the clipboard does too.
//!
//! A file that is there is never written over. The line is opened again
//! with what was typed in it, and a notice says why, for another name to be
//! given. So it is when the file cannot be made or written for another
//! reason, which the notice says. The text is written on the thread that
//! asked for it: at most as many lines as a pane keeps, which is a few
//! megabytes at its greatest, and the user waits for the answer anyway.
//!
//! # The directory
//!
//! `copy_current_path` puts the directory that the pane says it is in on the
//! clipboard ([`Pane::working_directory`](super::Pane::working_directory)).
//! A pane whose shell has not said where it is, and was started from no
//! profile with a directory, has none to copy, and a notice says so.

use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use ferterm_core::{Point, Span, Terminal};

use super::super::modal::Asking;
use super::super::normal::Normal;
use super::super::recordings::{self, date};
use super::Session;
use crate::clipboard;
use crate::config;

/// What a file of saved text is called when the pane has no title to call it
/// after.
const UNTITLED_OUTPUT: &str = "output";

/// How many characters of the title of a pane go into the name of a file.
const LONGEST_TITLE: usize = 40;

impl Session {
    /// Forgets the scrollback of the focused pane, and returns its view to
    /// the live screen. In normal mode what was on the lines that went is
    /// gone from the cursor and the selection, which stand for the oldest
    /// line left.
    pub(super) fn clear_scrollback(&mut self) {
        if let Some((pane, _)) = self.focus() {
            pane.clear_scrollback();
        }
        self.terminal_changed();
    }

    /// Selects everything the focused pane holds, in normal mode, which is
    /// entered if the keyboard is in insert mode.
    pub(super) fn select_all(&mut self) {
        self.enter_normal(None);
        self.browse(Normal::select_all);
    }

    /// Puts the directory of the focused pane on the clipboard and says in a
    /// notice which it is, or why there is none.
    pub(super) fn copy_current_path(&mut self) {
        let Some((pane, _)) = self.focus() else {
            return;
        };
        let Some(directory) = pane.working_directory() else {
            let told = [
                "this pane has not said which directory it is in",
                "a shell does with OSC 7 or OSC 9;9 in its prompt",
            ];
            self.notify(told.map(str::to_owned).to_vec());
            return;
        };
        let directory = directory.to_string_lossy().into_owned();
        match clipboard::set_text(&directory) {
            Ok(()) => self.notify(vec![format!("copied {directory}")]),
            Err(error) => {
                eprintln!("ferterm: cannot copy to the clipboard: {error}");
                self.notify(vec![format!("cannot copy to the clipboard: {error}")]);
            }
        }
    }

    /// Opens the line that asks for the file to save the text of the
    /// focused pane to, over that pane, with the one that is suggested.
    pub(super) fn ask_output_path(&mut self) {
        let Some((pane, _)) = self.focus() else {
            return;
        };
        let title = pane.terminal().title().to_owned();
        let folder = config::documents_dir().unwrap_or_else(std::env::temp_dir);
        let path = folder.join(file_name(&title, now()));
        self.modal = Some(Box::new(Asking::output_path(&path.to_string_lossy())));
    }

    /// Writes the text of the focused pane to the file that `typed` names,
    /// and says in a notice where it went. Where that cannot be done, the
    /// line that asks for the file is open again, with what was typed, and
    /// a notice says why.
    pub(super) fn save_output(&mut self, typed: &str) {
        let Some(path) = resolve(typed, config::documents_dir().as_deref()) else {
            self.ask_again(typed, "no file was named".to_owned());
            return;
        };
        let Some((pane, _)) = self.focus() else {
            return;
        };
        let text = text_of(pane.terminal());
        if text.is_empty() {
            self.notify(vec!["there is nothing to save".to_owned()]);
            return;
        }
        match write_new(&path, &with_platform_breaks(text)) {
            Ok(()) => self.notify(recordings::told("saved the text to", &path)),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
                let name = path.file_name().unwrap_or(path.as_os_str());
                let said = format!("{} is there already: give another name", name.display());
                self.ask_again(typed, said);
            }
            Err(error) => {
                let said = format!("cannot save to {}: {error}", path.display());
                self.ask_again(typed, said);
            }
        }
    }

    /// Opens the line that asks for a file again, over the focused pane,
    /// starting with `typed`, and has a notice say `why`.
    fn ask_again(&mut self, typed: &str, why: String) {
        self.modal = Some(Box::new(Asking::output_path(typed)));
        self.notify(vec![why]);
    }
}

/// The seconds from the start of 1970 to now, which a clock set to before
/// that is.
fn now() -> u64 {
    let since_1970 = SystemTime::now().duration_since(UNIX_EPOCH);
    since_1970.unwrap_or_default().as_secs()
}

/// The path that `typed` names, as the user typed it into the line that
/// asks for a file: without the quotes that Windows puts round a path that
/// it copies, and within `documents` unless it is a whole path. `None` if
/// nothing is named.
fn resolve(typed: &str, documents: Option<&Path>) -> Option<PathBuf> {
    let typed = typed.trim().trim_matches('"').trim();
    if typed.is_empty() {
        return None;
    }
    Some(match documents {
        Some(folder) => folder.join(typed),
        None => PathBuf::from(typed),
    })
}

/// The name of the file that saved text is suggested to go to, for a pane
/// called `title` when it is `seconds` after the start of 1970: its title,
/// as far as a file name can have it, and the moment in UTC.
fn file_name(title: &str, seconds: u64) -> String {
    format!("ferterm-{}-{}.txt", name_part(title), stamp(seconds))
}

/// What of the title of a pane is in the name of a file: letters, digits and
/// underscores, with a hyphen for each run of whatever else there is, which
/// is what no file name can have all of. At most [`LONGEST_TITLE`]
/// characters, and `output` where nothing is left.
fn name_part(title: &str) -> String {
    let mut name = String::new();
    for c in title.chars() {
        if c.is_alphanumeric() || c == '_' {
            name.push(c);
        } else if !name.ends_with('-') {
            name.push('-');
        }
    }
    let kept: String = name.chars().take(LONGEST_TITLE).collect();
    let kept = kept.trim_matches('-');
    if kept.is_empty() {
        UNTITLED_OUTPUT.to_owned()
    } else {
        kept.to_owned()
    }
}

/// The moment `seconds` after the start of 1970 as the names of recordings
/// have it: UTC, to the second, with nothing in it that a file name cannot
/// have.
fn stamp(seconds: u64) -> String {
    const DAY: u64 = 24 * 60 * 60;
    let (year, month, day) = date(seconds / DAY);
    let (hour, minute, second) = (seconds % DAY / 3600, seconds % 3600 / 60, seconds % 60);
    format!("{year:04}-{month:02}-{day:02}T{hour:02}-{minute:02}-{second:02}Z")
}

/// All the text `terminal` holds, scrollback and screen, ending with a line
/// break unless there is none: the text of the lines from the oldest to the
/// last one that has anything on it. Empty when nothing was ever shown.
fn text_of(terminal: &Terminal) -> String {
    let held = terminal.lines();
    let span = Span {
        start: Point::new(held.start, 0),
        end: Point::new(held.end - 1, terminal.size().cols - 1),
    };
    let mut text = terminal.text(span);
    // The rows below the last of the text are the screen's blank, not
    // anything that was shown.
    text.truncate(text.trim_end().len());
    if !text.is_empty() {
        text.push('\n');
    }
    text
}

/// `text`, whose lines end in `\n`, with the line breaks of the platform's
/// files: `\r\n` on Windows.
fn with_platform_breaks(text: String) -> String {
    if cfg!(windows) {
        text.replace('\n', "\r\n")
    } else {
        text
    }
}

/// Makes the file at `path`, which must not be there, and writes `text` to
/// it. A file that was made and could not be written is taken away again.
///
/// # Errors
///
/// `AlreadyExists` if there is a file or a folder at `path`, which is then
/// as it was; any other error that making or writing the file comes to.
fn write_new(path: &Path, text: &str) -> io::Result<()> {
    let mut file = OpenOptions::new().write(true).create_new(true).open(path)?;
    let written = file.write_all(text.as_bytes());
    if written.is_err() {
        drop(file);
        let _ = fs::remove_file(path);
    }
    written
}

#[cfg(test)]
mod tests {
    use ferterm_core::Size;

    use super::*;

    fn terminal(output: &str) -> Terminal {
        let mut terminal = Terminal::new(Size::new(10, 4));
        terminal.advance(output.as_bytes());
        terminal
    }

    #[test]
    fn the_name_of_a_file_is_the_title_and_the_moment_in_utc() {
        // 2026-12-11T14:03:22Z.
        let seconds = 1_796_997_802;
        assert_eq!(stamp(seconds), "2026-12-11T14-03-22Z");
        assert_eq!(
            file_name("bash", seconds),
            "ferterm-bash-2026-12-11T14-03-22Z.txt"
        );
        assert_eq!(stamp(0), "1970-01-01T00-00-00Z");
        // The leap day.
        assert_eq!(stamp(1_709_164_800), "2024-02-29T00-00-00Z");
    }

    #[test]
    fn the_title_of_a_pane_is_made_fit_for_a_file_name() {
        for (title, part) in [
            ("bash", "bash"),
            ("Windows PowerShell", "Windows-PowerShell"),
            (r"C:\WINDOWS\system32\cmd.exe", "C-WINDOWS-system32-cmd-exe"),
            ("ssh://ada@host:22", "ssh-ada-host-22"),
            ("a<b>c|d?e*f\"g", "a-b-c-d-e-f-g"),
            ("  spaced   out  ", "spaced-out"),
            ("snake_case", "snake_case"),
            ("日本語 ターミナル", "日本語-ターミナル"),
            ("\u{1b}[31mred", "31mred"),
            ("", "output"),
            ("...", "output"),
            (" - ", "output"),
        ] {
            assert_eq!(name_part(title), part, "{title:?}");
        }
        let long = "x".repeat(100);
        assert_eq!(name_part(&long).len(), LONGEST_TITLE);
        // Cut where a hyphen would be last, it is not left there.
        let cut = format!("{} tail", "y".repeat(LONGEST_TITLE - 1));
        assert_eq!(name_part(&cut), "y".repeat(LONGEST_TITLE - 1));
    }

    #[test]
    fn a_name_typed_is_a_file_in_the_documents_folder_unless_it_is_a_whole_path() {
        let documents = Path::new(r"C:\Users\ada\Documents");
        assert_eq!(
            resolve("notes.txt", Some(documents)),
            Some(documents.join("notes.txt"))
        );
        assert_eq!(
            resolve(r"  sub\notes.txt ", Some(documents)),
            Some(documents.join(r"sub\notes.txt"))
        );
        // As Windows copies a path.
        assert_eq!(
            resolve(r#""D:\logs\run 1.txt""#, Some(documents)),
            Some(PathBuf::from(r"D:\logs\run 1.txt"))
        );
        assert_eq!(resolve("x.txt", None), Some(PathBuf::from("x.txt")));
        for nothing in ["", "  ", "\"\"", " \" \" "] {
            assert_eq!(resolve(nothing, Some(documents)), None, "{nothing:?}");
        }
    }

    #[test]
    fn the_text_is_all_the_lines_without_the_blank_rows_below_them() {
        // Two lines of a four-row screen.
        let two = terminal("one\r\ntwo");
        assert_eq!(text_of(&two), "one\ntwo\n");
        // Scrollback too, with a blank line in the middle of the text.
        let long = terminal("a\r\n\r\nb\r\nc\r\nd\r\ne");
        assert_eq!(text_of(&long), "a\n\nb\nc\nd\ne\n");
        // A line that wrapped is one line, and what follows its end is not
        // there.
        let wrapped = terminal("0123456789abc   ");
        assert_eq!(text_of(&wrapped), "0123456789abc\n");
        assert_eq!(text_of(&terminal("")), "");
        assert_eq!(text_of(&terminal("\r\n   \r\n")), "");
    }

    #[test]
    fn lines_end_as_the_platforms_files_do() {
        let text = "one\ntwo\n".to_owned();
        let broken = with_platform_breaks(text);
        if cfg!(windows) {
            assert_eq!(broken, "one\r\ntwo\r\n");
        } else {
            assert_eq!(broken, "one\ntwo\n");
        }
    }
}
