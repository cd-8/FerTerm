//! FerGit as a panel: the program that shows a git repository, run inside
//! one of FerTerm's windows.
//!
//! FerGit is a process of its own for each panel, started for it and ended with
//! it, so that what it costs is only there while the panel is. It is given the
//! native window to put its own in and the repository to show, and then the
//! two talk in lines of text over its standard input and output:
//!
//! ```text
//! to FerGit      bounds <x> <y> <width> <height>    where the panel is, in
//!                                                   pixels of the window
//!                focus                              take the keyboard
//!                hide                               another tab is on show
//!                show                               this one is again
//! from FerGit    ready                              the panel shows something
//!                key <chord>                        a key press that is not
//!                                                   FerGit's, as `ctrl+shift+g`
//! ```
//!
//! FerTerm does nothing to FerGit's window itself, and writes to it from a
//! thread of its own, so that a FerGit that hangs does not hold up the event
//! loop from here. FerGit ends when its input does.

use std::env;
use std::ffi::OsString;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;
use std::time::{Duration, Instant};

/// Names the FerGit to run in place of the one that is found.
const PROGRAM_VARIABLE: &str = "FERTERM_FERGIT";

/// How long FerGit is given to end by itself before it is stopped.
const END_TIMEOUT: Duration = Duration::from_secs(3);

/// A place in the window, in pixels from its top-left corner.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Bounds {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

/// What FerGit has to tell.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum News {
    /// The panel shows something.
    Ready,
    /// A key press that was made in the panel and is not FerGit's.
    Key(String),
    /// FerGit has ended, or is about to.
    Ended,
}

/// A FerGit that is running in a window. Dropping it ends it, which is not
/// waited for.
pub struct GitPanel {
    /// `None` only while it is dropped.
    child: Option<Child>,
    lines: Option<Sender<String>>,
    news: Receiver<News>,
    /// Where it was last told to be.
    bounds: Option<Bounds>,
    /// Whether it is on show, which it is until it is told otherwise.
    shown: bool,
}

impl GitPanel {
    /// Starts FerGit on `repository` in the native window `host`. `wake` is
    /// called, on another thread, whenever there is news to take.
    ///
    /// # Errors
    ///
    /// Returns a message for the user if FerGit cannot be started.
    pub fn start(
        host: isize,
        repository: &Path,
        wake: impl Fn() + Send + 'static,
    ) -> Result<GitPanel, String> {
        let program = program();
        let mut child = Command::new(&program)
            .arg("--panel")
            .arg(host.to_string())
            .arg("--repo")
            .arg(repository)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|error| format!("cannot start {}: {error}", program.to_string_lossy()))?;
        let (lines, to_write) = mpsc::channel::<String>();
        if let Some(mut input) = child.stdin.take() {
            // Ends, and with it FerGit's input, when the panel lets go of
            // its side of the channel.
            thread::spawn(move || {
                for line in to_write {
                    if writeln!(input, "{line}").is_err() {
                        break;
                    }
                }
            });
        }
        let (tell, news) = mpsc::channel();
        if let Some(output) = child.stdout.take() {
            thread::spawn(move || {
                let lines = BufReader::new(output).lines().map_while(Result::ok);
                for news in lines.filter_map(|line| parse(&line)).chain([News::Ended]) {
                    if tell.send(news).is_err() {
                        break;
                    }
                    wake();
                }
            });
        }
        Ok(GitPanel {
            child: Some(child),
            lines: Some(lines),
            news,
            bounds: None,
            shown: true,
        })
    }

    /// Puts the panel at `bounds` of the window. Does nothing if it is there.
    pub fn place(&mut self, bounds: Bounds) {
        if self.bounds.replace(bounds) != Some(bounds) {
            let Bounds {
                x,
                y,
                width,
                height,
            } = bounds;
            self.tell(format!("bounds {x} {y} {width} {height}"));
        }
    }

    /// Puts the panel on show, or out of sight, where it goes on as it is.
    pub fn show(&mut self, shown: bool) {
        if std::mem::replace(&mut self.shown, shown) != shown {
            self.tell(if shown { "show" } else { "hide" }.to_owned());
        }
    }

    /// Gives the panel the keyboard.
    pub fn focus(&self) {
        self.tell("focus".to_owned());
    }

    /// What FerGit has told since the last time, oldest first.
    pub fn take_news(&self) -> Vec<News> {
        self.news.try_iter().collect()
    }

    /// The thread that writes is gone only if FerGit is, which is news.
    fn tell(&self, line: String) {
        if let Some(lines) = &self.lines {
            let _ = lines.send(line);
        }
    }
}

impl Drop for GitPanel {
    fn drop(&mut self) {
        self.lines = None;
        let Some(mut child) = self.child.take() else {
            return;
        };
        // Only this process, which was started here, is ever stopped.
        thread::spawn(move || {
            let deadline = Instant::now() + END_TIMEOUT;
            while let Ok(None) = child.try_wait() {
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    return;
                }
                thread::sleep(Duration::from_millis(50));
            }
        });
    }
}

/// The repository that `directory` is in, as git finds it: the nearest
/// directory from there up that has a `.git`, which is a file in a worktree
/// and in a submodule.
pub fn repository_of(directory: &Path) -> Option<PathBuf> {
    let mut above = directory.ancestors();
    above
        .find(|at| at.join(".git").exists())
        .map(Path::to_owned)
}

/// The FerGit to run: the one that the environment names, the one beside
/// FerTerm, or else whichever is on the path.
fn program() -> OsString {
    if let Some(named) = env::var_os(PROGRAM_VARIABLE).filter(|named| !named.is_empty()) {
        return named;
    }
    let name = format!("fergit{}", env::consts::EXE_SUFFIX);
    let beside = env::current_exe().ok().map(|own| own.with_file_name(&name));
    match beside.filter(|beside| beside.is_file()) {
        Some(beside) => beside.into(),
        None => name.into(),
    }
}

/// What a line of FerGit's says, or `None` for one that is not understood,
/// as a newer FerGit may write.
fn parse(line: &str) -> Option<News> {
    match line.trim_end().split_once(' ') {
        None if line.trim_end() == "ready" => Some(News::Ready),
        Some(("key", chord)) => Some(News::Key(chord.to_owned())),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    #[test]
    fn lines_that_are_not_understood_are_no_news() {
        assert_eq!(parse("ready"), Some(News::Ready));
        assert_eq!(
            parse("key ctrl+shift+g\r"),
            Some(News::Key("ctrl+shift+g".to_owned()))
        );
        for line in ["", "key", "ready now", "theme dark"] {
            assert_eq!(parse(line), None, "{line:?}");
        }
    }

    #[test]
    fn a_repository_is_found_from_any_directory_in_it() {
        let root = env::temp_dir().join(format!("ferterm-git-panel-{}", std::process::id()));
        let (repository, outside) = (root.join("repository"), root.join("outside"));
        let deep = repository.join("a").join("b");
        // A worktree and a submodule, whose `.git` is a file.
        let linked = repository.join("linked");
        for directory in [&deep, &outside, &linked, &repository.join(".git")] {
            fs::create_dir_all(directory).unwrap();
        }
        fs::write(linked.join(".git"), "gitdir: elsewhere").unwrap();

        assert_eq!(repository_of(&deep), Some(repository.clone()));
        assert_eq!(repository_of(&repository), Some(repository.clone()));
        assert_eq!(repository_of(&linked), Some(linked.clone()));
        // The directory of temporary files may itself be in a repository.
        assert_ne!(repository_of(&outside), Some(repository));
        fs::remove_dir_all(&root).unwrap();
    }
}
