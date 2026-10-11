//! One shell and what keeps it going: the terminal it draws on, the PTY it is
//! attached to and the thread that reads what it prints.
//!
//! ```text
//! shell ─► PTY ─► reader thread ─(bounded queue)─► Pane::pump ─► Terminal
//!                       └─ wake(id) ─► the thread that owns the pane
//! ```
//!
//! The reader thread only moves bytes from the PTY into the queue. Everything
//! else, the terminal above all, belongs to the thread that owns the [`Pane`].
//!
//! The queue is bounded on purpose. When the owner falls behind, the reader
//! blocks, the PTY fills up and the shell itself has to wait, so a program
//! that prints without end costs a fixed amount of memory and no more.
//!
//! A pane knows nothing of windows. Whoever spawns it says how its owner is
//! woken, which is all the reader thread ever does besides queueing.
//!
//! # Recording
//!
//! What the terminal is fed, the output and its sizes, can be recorded to a
//! file while it is fed ([`Pane::record`]). The recording is the work of
//! `tap`, which the pane tells of both right where it feeds the terminal.
//! What comes of a recording later, that it is complete or that it stopped
//! by itself, the pane has as news for the user ([`Pane::take_news`]),
//! and its owner is woken for it as for output.
//!
//! # Ending
//!
//! [`Pane::end`] tells the shell to go and returns at once, with an
//! [`Ending`] to wait for it by. The reader thread is what the wait is for:
//! it reads on, dropping what it reads, until the output ends, which is when
//! the processes behind the terminal are gone. A recording that was going
//! is stopped, and the wait is for its file to be complete as well.

mod tap;

use std::fmt::Write as _;
use std::io::{self, Read, Write};
use std::mem;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender, SyncSender, TryRecvError};
use std::thread;
use std::time::{Duration, Instant};

use ferterm_core::{Key, Mods, Size, Terminal};

use self::tap::{Tap, Wake};
use super::recordings::{Bytes, Recordings};
use crate::pty::{Pty, Shell};
use crate::record::Status;

/// What a pane is called until its shell sets a title.
pub const UNTITLED: &str = "FerTerm";

/// What the title of a pane starts with while the pane is being recorded.
pub const RECORDING: &str = "\u{25CF}";

/// The most output one read takes from the PTY, and so the size of the largest
/// chunk in the queue.
const CHUNK_BYTES: usize = 16 * 1024;

/// How many chunks may wait for the owner before the reader thread blocks.
/// With `CHUNK_BYTES` this caps the output held in memory at 256 KiB a pane,
/// about what the owner applies in one of its time slices.
const QUEUED_CHUNKS: usize = 16;

/// Names a pane for as long as the program runs. Whoever spawns panes hands
/// the numbers out and never uses one twice.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct PaneId(pub u32);

/// A shell, the terminal it draws on and the plumbing between them.
///
/// The owner's part is to call [`Pane::pump`] when it is woken, to draw
/// [`Pane::terminal_mut`] when [`Pane::take_changed`] says so, and to
/// [`Pane::end`] it and wait for that before the process exits.
pub struct Pane {
    id: PaneId,
    terminal: Terminal,
    pty: Pty,
    /// The output the reader thread has read, in order. It disconnects when
    /// the reader thread has seen the end of the output.
    output: Receiver<Vec<u8>>,
    /// Carries nothing, and disconnects when the reader thread is over.
    /// Unlike `output` it can outlive the pane, which is what it is for.
    reader_over: Receiver<()>,
    /// Set by the reader thread when it asks for a wake and cleared by `pump`,
    /// so that any number of chunks queued in between cost one wake.
    notified: Arc<AtomicBool>,
    /// Records what the terminal is fed, while a recording is being made.
    tap: Tap,
    /// Wakes the owner for this pane, from whatever thread.
    wake: Wake,
    /// The viewport may be away from the live screen. Never false while it is.
    scrolled_back: bool,
    /// The picture may differ from when `take_changed` was last called.
    changed: bool,
    exited: bool,
}

impl Pane {
    /// Starts `shell` in a terminal of `size` cells that keeps `scrollback`
    /// lines of what scrolls off its top, or none of it with zero.
    ///
    /// `wake` is called from the pane's reader thread whenever [`Pane::pump`]
    /// has something to do: output is waiting, or the shell has exited. It
    /// must not block, and should only pass the id on to the owner's thread.
    /// Output arriving faster than the owner pumps does not multiply the
    /// calls: there is at most one between two pumps, plus a last one when the
    /// shell exits. That last one can come after the pane has been ended,
    /// and then asks for nothing.
    ///
    /// It is called as well, from a thread of the recording, when there is
    /// news of one ([`Pane::take_news`]), which can also be after the pane
    /// has been ended.
    ///
    /// # Errors
    ///
    /// Fails if the shell cannot be started (see [`Pty::spawn`]) or the
    /// reader thread cannot be created. Nothing is left running then.
    pub fn spawn(
        id: PaneId,
        shell: &Shell,
        size: Size,
        scrollback: usize,
        wake: impl Fn(PaneId) + Send + Sync + 'static,
    ) -> io::Result<Pane> {
        let (pty, reader) = Pty::spawn(shell, size)?;
        let terminal = Terminal::with_scrollback(size, scrollback);
        Pane::around(id, pty, reader, terminal, wake)
    }

    /// The pane of a shell that has been started: `pty` is its controlling
    /// half, `reader` what it prints and `terminal` what that is drawn on,
    /// which has the size the shell was started with. [`Pane::spawn`] says
    /// the rest.
    fn around(
        id: PaneId,
        pty: Pty,
        reader: impl Read + Send + 'static,
        terminal: Terminal,
        wake: impl Fn(PaneId) + Send + Sync + 'static,
    ) -> io::Result<Pane> {
        let (queue, output) = mpsc::sync_channel(QUEUED_CHUNKS);
        let (reading, reader_over): (Sender<()>, _) = mpsc::channel();
        let notified = Arc::new(AtomicBool::new(false));
        let asked = Arc::clone(&notified);
        let wake: Wake = Arc::new(move || wake(id));
        let woken = Arc::clone(&wake);
        thread::Builder::new()
            .name(format!("pane-{}", id.0))
            .spawn(move || {
                forward(reader, queue, || {
                    if !asked.swap(true, Ordering::AcqRel) {
                        woken();
                    }
                });
                // The queue has lost its sending end, which is how the pane
                // learns that the output is over. This wake is not held back:
                // the pane may have looked just before that happened.
                woken();
                // Given up last of all: whoever waits for the shell to be
                // gone is waiting for this.
                drop(reading);
            })?;
        Ok(Pane {
            id,
            terminal,
            pty,
            output,
            reader_over,
            notified,
            tap: Tap::default(),
            wake,
            scrolled_back: false,
            changed: true,
            exited: false,
        })
    }

    pub fn id(&self) -> PaneId {
        self.id
    }

    /// The terminal, for reading what it shows.
    pub fn terminal(&self) -> &Terminal {
        &self.terminal
    }

    /// The terminal, for drawing it: taking its damage needs it mutable.
    /// Scroll and resize through the pane instead, which keeps track of both.
    pub fn terminal_mut(&mut self) -> &mut Terminal {
        &mut self.terminal
    }

    /// Applies queued output to the terminal for about `budget`, and sends the
    /// shell whatever the terminal answers. At least one chunk is applied if
    /// any is queued.
    ///
    /// Returns true if the time ran out before the queue did. The caller
    /// should then pump again soon, without waiting for a wake, but may do
    /// other work first: that is what keeps a flood of output from holding up
    /// everything else.
    pub fn pump(&mut self, budget: Duration) -> bool {
        // Cleared before the queue is looked at, so that a chunk queued from
        // here on asks for a wake of its own.
        self.notified.store(false, Ordering::Release);
        let deadline = Instant::now() + budget;
        loop {
            match self.output.try_recv() {
                Ok(chunk) => {
                    self.terminal.advance(&chunk);
                    self.tap.output(&chunk);
                    self.changed = true;
                    // Taken after every chunk: the terminal keeps few answers
                    // and drops those that do not fit.
                    let replies = self.terminal.take_replies();
                    self.write(&replies);
                }
                Err(TryRecvError::Empty) => return false,
                Err(TryRecvError::Disconnected) => {
                    self.exited = true;
                    return false;
                }
            }
            if Instant::now() >= deadline {
                return true;
            }
        }
    }

    /// True once the shell has exited and all of its output has been applied.
    pub fn has_exited(&self) -> bool {
        self.exited
    }

    /// Whether the picture may have changed since this was last asked: output
    /// was applied, the viewport moved or the grid was resized. A new pane
    /// starts out changed.
    pub fn take_changed(&mut self) -> bool {
        mem::take(&mut self.changed)
    }

    /// Sends a key press to the shell, encoded the way the shell has asked for
    /// keys, and returns the viewport to the live screen. A key that sends
    /// nothing does neither.
    pub fn send_key(&mut self, key: Key, mods: Mods) {
        let bytes = self.terminal.encode_key(key, mods);
        self.send(&bytes);
    }

    /// Sends typed text to the shell as UTF-8 and returns the viewport to the
    /// live screen.
    pub fn send_text(&mut self, text: &str) {
        self.send(text.as_bytes());
    }

    /// Sends `text` to the shell as a paste and returns the viewport to the
    /// live screen. The text is marked as pasted if the shell has asked for
    /// that, and its line breaks are sent as the Enter key sends them
    /// (`Terminal::encode_paste`). Empty text sends nothing.
    ///
    /// However long the text is, this does not wait for the shell to read
    /// it.
    pub fn paste(&mut self, text: &str) {
        // A shell that wants pastes marked would otherwise get the two
        // marks with nothing between them.
        if text.is_empty() {
            return;
        }
        let bytes = self.terminal.encode_paste(text);
        self.send(&bytes);
    }

    /// Moves the viewport through scrollback: positive `lines` towards older
    /// output, negative towards newer. Stops at either end.
    pub fn scroll(&mut self, lines: i32) {
        self.terminal.scroll_viewport(lines);
        self.scrolled_back = true;
        self.changed = true;
    }

    /// Returns the viewport to the live screen.
    pub fn scroll_to_bottom(&mut self) {
        if self.scrolled_back {
            self.terminal.scroll_to_bottom();
            self.scrolled_back = false;
            self.changed = true;
        }
    }

    /// Gives the terminal and the shell a new grid size. Does nothing if that
    /// is the size they have.
    pub fn resize(&mut self, size: Size) {
        if size == self.terminal.size() {
            return;
        }
        self.terminal.resize(size);
        self.tap.resize(size);
        // Fails only if the shell is on its way out, which `pump` reports.
        let _ = self.pty.resize(size);
        self.changed = true;
    }

    /// Adds to `title` what a tab is to call the pane: the title that its
    /// shell has set, or the program's name. While the pane is being
    /// recorded that follows [`RECORDING`] and the size of the recording so
    /// far.
    ///
    /// The size changes only as the recording grows, which is with output:
    /// asking again when the pane was pumped is often enough.
    pub fn title(&self, title: &mut String) {
        if let Some(bytes) = self.tap.bytes() {
            let _ = write!(title, "{RECORDING} {} ", Bytes(bytes));
        }
        let set = self.terminal.title();
        title.push_str(if set.is_empty() { UNTITLED } else { set });
    }

    /// True while what the terminal is fed is being recorded.
    pub fn is_recorded(&self) -> bool {
        self.tap.is_on()
    }

    /// Starts recording what the terminal is fed from now on, its output
    /// and its sizes, in a new file among `recordings`, and returns what to
    /// tell the user of it: where the file is. What is typed is never
    /// recorded, only what the shell prints of it.
    ///
    /// The recording goes on until [`Pane::stop_recording`], until the pane
    /// ends, or until it stops by itself, with its file full or failing,
    /// which is news then ([`Pane::take_news`]). It costs the thread that
    /// owns the pane a note of each piece of output and nothing else: the
    /// file is written by a thread of the recording's own.
    ///
    /// # Errors
    ///
    /// Returns a line for the user if the pane is being recorded already or
    /// the file cannot be made.
    pub fn record(&mut self, recordings: &Recordings) -> Result<Vec<String>, String> {
        self.tap.start(recordings, &self.terminal, &self.wake)
    }

    /// Stops recording, if the pane is being recorded, without waiting for
    /// the file to be complete. That it is, or why it is not, is news a
    /// moment later, which the owner is woken for.
    pub fn stop_recording(&mut self) {
        self.tap.stop(&self.wake);
    }

    /// Adds to `news` what the pane has to tell the user since this was
    /// last asked, a few lines for each thing: how a recording that was
    /// stopped has ended, or that the pane's recording stopped by itself.
    ///
    /// Ask whenever the pane was pumped: it is woken for all of it. Asking
    /// costs next to nothing.
    pub fn take_news(&mut self, news: &mut Vec<String>) {
        self.tap.take_news(news);
    }

    /// Tells the shell to end and returns at once, whatever the shell is
    /// doing. The pane is gone with this call and the shell a moment after
    /// it, or several seconds after if it was still starting: the
    /// [`Ending`] says when. A recording that was going is stopped, and the
    /// ending has what to tell the user of that.
    ///
    /// Wait for the ending before the process exits. A shell that is still
    /// on its way out then would be left running, and a recording that is
    /// not complete would stay so.
    pub fn end(self) -> Ending {
        let Pane {
            pty,
            reader_over,
            tap,
            ..
        } = self;
        // Ends the session, without blocking. The rest of the pane goes when
        // this returns, the queue of output with it, which tells the reader
        // thread that nobody takes what it reads any more.
        drop(pty);
        let (told, recordings) = tap.end();
        Ending {
            reader_over,
            recordings,
            told,
        }
    }

    fn send(&mut self, bytes: &[u8]) {
        if bytes.is_empty() {
            return;
        }
        self.scroll_to_bottom();
        self.write(bytes);
    }

    /// Writes to the shell's input.
    ///
    /// This never blocks, however much is written and whether or not the
    /// shell is reading its input: the PTY keeps the bytes in memory until
    /// the shell takes them. A paste may be written whole.
    fn write(&mut self, bytes: &[u8]) {
        // Cannot fail. Input for a shell that has exited is dropped, and
        // `pump` reports the exit.
        let _ = self.pty.write_all(bytes);
    }
}

/// A pane that has been ended: a shell that was told to go and may not be
/// gone yet, and the recordings of the pane that may not be complete yet.
pub struct Ending {
    /// Disconnects when the reader thread is over.
    reader_over: Receiver<()>,
    /// One for each recording that was not complete when the pane ended.
    /// It gets how the recording ended, or disconnects, when it is.
    recordings: Vec<Receiver<Status>>,
    /// What the user should be told of the end: where the recording is
    /// that was going when the pane ended. Nothing if none was.
    pub told: Vec<String>,
}

impl Ending {
    /// Waits until the shell's output has ended, which is when the
    /// processes behind the terminal are gone, and until the pane's
    /// recordings are complete. Returns false if that takes longer than
    /// `timeout`.
    ///
    /// With no time to wait it only looks: true if all of that is so
    /// already.
    pub fn wait(&self, timeout: Duration) -> bool {
        let deadline = Instant::now() + timeout;
        let left = || deadline.saturating_duration_since(Instant::now());
        let shell = self.reader_over.recv_timeout(left());
        let complete = |recording: &Receiver<Status>| {
            // However it ended, and whether or not that was said.
            !matches!(
                recording.recv_timeout(left()),
                Err(RecvTimeoutError::Timeout)
            )
        };
        matches!(shell, Err(RecvTimeoutError::Disconnected)) && self.recordings.iter().all(complete)
    }
}

/// The reader thread's whole job: moves the shell's output from the PTY into
/// the queue until the output ends, calling `notify` after each chunk.
///
/// Once the pane has gone, and its end of the queue with it, the output is
/// read on to its end and dropped. The thread is then over when the shell is
/// gone and not before, which is what an [`Ending`] goes by.
///
/// Returning drops `queue`, which tells a pane that is still there that the
/// output is over.
fn forward(mut reader: impl Read, queue: SyncSender<Vec<u8>>, notify: impl Fn()) {
    let mut buffer = vec![0; CHUNK_BYTES];
    let mut queue = Some(queue);
    while let Ok(read @ 1..) = reader.read(&mut buffer) {
        let Some(open) = &queue else {
            continue;
        };
        // Blocks while the queue is full: this is where a flood of output is
        // made to wait for the main thread.
        if open.send(buffer[..read].to_vec()).is_ok() {
            notify();
        } else {
            queue = None;
        }
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::super::recordings::tests::TempDir;
    #[cfg(windows)]
    pub use super::tap::tests::fail_writes_to;
    pub use super::tap::tests::played;
    use super::*;
    use crate::record::{Player, Recording};
    use ferterm_core::{Cell, Cursor};
    use std::ffi::OsString;
    use std::sync::atomic::AtomicUsize;
    use std::{env, fs, process};

    /// Longer than any step of a test should take, even on a busy machine.
    pub const TIMEOUT: Duration = Duration::from_secs(30);

    /// How many lines of scrollback the terminals of the tests keep, where
    /// a test is not about that.
    pub const SCROLLBACK: usize = 10_000;

    pub fn shell(program: &str, args: &[&str]) -> Shell {
        Shell {
            program: program.into(),
            args: args.iter().map(OsString::from).collect(),
            cwd: None,
        }
    }

    /// What a pane without a window is woken by, and the wakes it sends.
    fn waker() -> (impl Fn(PaneId) + Send + Sync + 'static, Receiver<PaneId>) {
        let (sender, wakes) = mpsc::channel();
        let wake = move |id| {
            // The test may be over by the time the shell exits.
            let _ = sender.send(id);
        };
        (wake, wakes)
    }

    /// A pane with no window, and the wakes its reader thread sends.
    pub fn spawn(shell: &Shell) -> (Pane, Receiver<PaneId>) {
        let (wake, wakes) = waker();
        let pane = Pane::spawn(PaneId(7), shell, Size::new(80, 24), SCROLLBACK, wake).unwrap();
        (pane, wakes)
    }

    /// How many lines `pane` holds: those of its screen and those that have
    /// scrolled off it and are kept.
    pub fn lines_held(pane: &Pane) -> u64 {
        let lines = pane.terminal().lines();
        lines.end - lines.start
    }

    /// Pumps `pane` on every wake, the way an event loop does, until `done`
    /// says so. Fails the test if that takes longer than `TIMEOUT`, so that a
    /// hang is a failed test and not a stuck run.
    pub fn pump_until(
        pane: &mut Pane,
        wakes: &Receiver<PaneId>,
        what: &str,
        done: impl Fn(&Pane) -> bool,
    ) {
        let deadline = Instant::now() + TIMEOUT;
        while !done(pane) {
            let left = deadline.saturating_duration_since(Instant::now());
            match wakes.recv_timeout(left) {
                Ok(id) => assert_eq!(id, pane.id()),
                Err(_) => panic!(
                    "timed out waiting for {what}; the screen:\n{}",
                    screen(pane)
                ),
            }
            while pane.pump(Duration::from_millis(4)) {}
        }
    }

    /// The rows of the viewport as text, without the blanks at their ends.
    pub fn rows(pane: &Pane) -> Vec<String> {
        let terminal = pane.terminal();
        (0..terminal.size().rows)
            .map(|row| {
                let text: String = terminal.row(row).iter().map(|cell| cell.ch).collect();
                text.trim_end().to_owned()
            })
            .collect()
    }

    pub fn screen(pane: &Pane) -> String {
        rows(pane).join("\n")
    }

    /// Ends `pane` and checks that its shell went away in time.
    pub fn close(pane: Pane) {
        assert!(pane.end().wait(TIMEOUT), "the shell outlived its pane");
    }

    /// An ending that is not over until what comes with it is dropped.
    pub fn ending() -> (Ending, Sender<()>) {
        let (reading, reader_over) = mpsc::channel();
        let ending = Ending {
            reader_over,
            recordings: Vec::new(),
            told: Vec::new(),
        };
        (ending, reading)
    }

    /// What a shell prints, a piece at a time as a test hands it over: a
    /// read waits for the next piece, and the output ends when the test
    /// drops its end.
    struct Scripted(Receiver<Vec<u8>>);

    impl Read for Scripted {
        fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
            let Ok(piece) = self.0.recv() else {
                return Ok(0);
            };
            buffer[..piece.len()].copy_from_slice(&piece);
            Ok(piece.len())
        }
    }

    /// A pane of `size` cells whose terminal is fed what the test says and
    /// nothing else, so that what a recording of it holds is known to the
    /// byte: a shell is there, as a pane has one, but what it prints goes
    /// nowhere. With it comes what [`feed`] needs.
    fn scripted(size: Size) -> (Pane, Sender<Vec<u8>>, Receiver<PaneId>) {
        let (pty, mut printed) = Pty::spawn(&shell("cmd.exe", &[]), size).unwrap();
        // Read to its end, as a reader thread would: a console that nobody
        // reads from blocks in the end.
        thread::spawn(move || io::copy(&mut printed, &mut io::sink()));
        let (script, pieces) = mpsc::channel();
        let (wake, wakes) = waker();
        let terminal = Terminal::with_scrollback(size, SCROLLBACK);
        let pane = Pane::around(PaneId(7), pty, Scripted(pieces), terminal, wake);
        (pane.unwrap(), script, wakes)
    }

    /// Has `pane` take `output` as what its shell printed, and waits until
    /// its terminal has been fed that.
    fn feed(pane: &mut Pane, script: &Sender<Vec<u8>>, wakes: &Receiver<PaneId>, output: &[u8]) {
        script.send(output.to_vec()).unwrap();
        let woken = wakes.recv_timeout(TIMEOUT);
        assert_eq!(woken, Ok(pane.id()), "no wake for output");
        while pane.pump(Duration::from_millis(4)) {}
    }

    /// Waits for `pane` to be woken and returns the news it has then.
    fn news_after_wake(pane: &mut Pane, wakes: &Receiver<PaneId>) -> Vec<String> {
        let woken = wakes.recv_timeout(TIMEOUT);
        assert_eq!(woken, Ok(pane.id()), "no wake for news");
        pane.pump(Duration::ZERO);
        let mut news = Vec::new();
        pane.take_news(&mut news);
        news
    }

    /// Everything a terminal holds that a user can come to see: its size,
    /// its title, its cursor, and every line of its screen and above it,
    /// cell by cell.
    fn held(terminal: &Terminal) -> (Size, String, Cursor, Vec<Vec<Cell>>) {
        let lines = terminal.lines();
        let cells = lines.map(|line| terminal.line(line).into_owned());
        (
            terminal.size(),
            terminal.title().to_owned(),
            terminal.cursor(),
            cells.collect(),
        )
    }

    /// The name of the one file in `dir`.
    fn only_file(dir: &TempDir) -> String {
        let mut names = dir.names();
        assert_eq!(names.len(), 1, "{names:?}");
        names.remove(0)
    }

    #[test]
    fn output_reaches_the_grid_and_the_exit_is_reported() {
        let (mut pane, wakes) = spawn(&shell("cmd.exe", &["/c", "echo hello"]));
        assert!(!pane.has_exited());
        pump_until(&mut pane, &wakes, "the shell to exit", Pane::has_exited);
        assert!(
            rows(&pane).iter().any(|row| row == "hello"),
            "no row says hello:\n{}",
            screen(&pane)
        );
        assert!(pane.take_changed());
        close(pane);
    }

    #[test]
    fn keys_sent_to_the_shell_come_back_as_output() {
        let (mut pane, wakes) = spawn(&shell("cmd.exe", &[]));
        for c in "echo typed-9".chars() {
            pane.send_key(Key::Char(c), Mods::empty());
        }
        pane.send_key(Key::Enter, Mods::empty());
        pump_until(&mut pane, &wakes, "the echo", |pane| {
            rows(pane).iter().any(|row| row == "typed-9")
        });
        assert!(!pane.has_exited());
        close(pane);
    }

    #[test]
    fn a_paste_reaches_the_shell_with_its_line_breaks_as_enter() {
        let (mut pane, wakes) = spawn(&shell("cmd.exe", &[]));
        // Two lines, ended the two ways a clipboard may end them.
        pane.paste("echo pasted-3\r\necho pasted-4\n");
        pump_until(&mut pane, &wakes, "both echoes", |pane| {
            let rows = rows(pane);
            ["pasted-3", "pasted-4"]
                .iter()
                .all(|line| rows.iter().any(|row| row == line))
        });
        close(pane);
    }

    #[test]
    fn a_paste_returns_a_scrolled_viewport_and_an_empty_one_does_nothing() {
        let (mut pane, _wakes) = spawn(&shell("cmd.exe", &[]));
        for line in 0..60 {
            pane.terminal.advance(format!("line-{line}\r\n").as_bytes());
        }
        pane.scroll(10);
        let scrolled_back = rows(&pane);
        pane.take_changed();

        pane.paste("");
        assert!(!pane.take_changed());
        assert_eq!(rows(&pane), scrolled_back);

        pane.paste("x");
        assert!(pane.take_changed());
        assert_eq!(rows(&pane)[22], "line-59");
        close(pane);
    }

    #[test]
    fn a_resize_reaches_the_terminal_and_the_shell() {
        let (mut pane, wakes) = spawn(&shell("cmd.exe", &[]));
        pane.take_changed();
        pane.resize(Size::new(80, 24));
        assert!(!pane.take_changed(), "the same size is no change");

        pane.resize(Size::new(97, 31));
        assert!(pane.take_changed());
        assert_eq!(pane.terminal().size(), Size::new(97, 31));
        // `mode con` prints the size of the console the shell is attached to.
        // The words around the numbers depend on the system language.
        pane.send_text("mode con\r");
        pump_until(&mut pane, &wakes, "the console width", |pane| {
            rows(pane).iter().any(|row| row.ends_with(" 97"))
        });
        close(pane);
    }

    #[test]
    fn typing_returns_a_scrolled_viewport_to_the_live_screen() {
        // Enough lines to leave some in scrollback, then a prompt to type at.
        let script = "for /l %i in (1,1,60) do @echo line-%i";
        let (mut pane, wakes) = spawn(&shell("cmd.exe", &["/k", script]));
        pump_until(&mut pane, &wakes, "the last line", |pane| {
            rows(pane).iter().any(|row| row == "line-60")
        });

        pane.take_changed();
        pane.scroll(10);
        assert!(pane.take_changed());
        assert!(
            !rows(&pane).iter().any(|row| row == "line-60"),
            "the viewport did not move:\n{}",
            screen(&pane)
        );

        pane.send_key(Key::Char('x'), Mods::empty());
        assert!(pane.take_changed());
        assert!(rows(&pane).iter().any(|row| row == "line-60"));

        // On the live screen there is nothing to return from.
        pane.send_key(Key::Char('y'), Mods::empty());
        pane.scroll_to_bottom();
        assert!(!pane.take_changed());
        close(pane);
    }

    /// What a shell prints, with a count of the reads that got some of it.
    struct Counted<R> {
        output: R,
        reads: Arc<AtomicUsize>,
    }

    impl<R: Read> Read for Counted<R> {
        fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
            let read = self.output.read(buffer)?;
            if read > 0 {
                self.reads.fetch_add(1, Ordering::SeqCst);
            }
            Ok(read)
        }
    }

    /// Waits until `reads` has counted to `count` or further.
    fn wait_for_reads(reads: &AtomicUsize, count: usize) {
        let deadline = Instant::now() + TIMEOUT;
        while reads.load(Ordering::SeqCst) < count {
            assert!(Instant::now() < deadline, "the reader stopped short");
            thread::sleep(Duration::from_millis(1));
        }
    }

    #[test]
    fn output_that_outruns_the_owner_asks_for_one_wake() {
        // Far more than the queue holds, and from a file, so that it is
        // printed in one go: a line at a time is a round trip to the console
        // host each, and on a busy machine thousands of those take longer
        // than a test may.
        const LINES: usize = 20_000;
        let file = format!("ferterm-pane-{}-flood.txt", process::id());
        let numbered = |line| format!("flood-line-number-{line}\r\n");
        let text: String = (1..=LINES).map(numbered).collect();
        fs::write(env::temp_dir().join(&file), text).unwrap();
        let print = Shell {
            cwd: Some(env::temp_dir()),
            ..shell("cmd.exe", &["/c", "type", &file])
        };

        let size = Size::new(80, 24);
        let (pty, output) = Pty::spawn(&print, size).unwrap();
        let reads = Arc::new(AtomicUsize::new(0));
        let counted = Counted {
            output,
            reads: Arc::clone(&reads),
        };
        let (wake, wakes) = waker();
        let terminal = Terminal::with_scrollback(size, SCROLLBACK);
        let mut pane = Pane::around(PaneId(7), pty, counted, terminal, wake).unwrap();

        // A chunk for every place in the queue has been read, and one more:
        // the queue is full, and the reader waits with that one in hand.
        wait_for_reads(&reads, QUEUED_CHUNKS + 1);
        // With no pump in between, the one wake covers them all.
        assert_eq!(wakes.try_iter().count(), 1);

        // A budget of nothing applies one chunk and reports the time as up.
        let mut slices = 0;
        while pane.pump(Duration::ZERO) {
            slices += 1;
        }
        assert!(slices >= QUEUED_CHUNKS, "{slices} chunks of a full queue");
        pump_until(&mut pane, &wakes, "the shell to exit", Pane::has_exited);
        let last = format!("flood-line-number-{LINES}");
        assert!(rows(&pane).contains(&last));
        close(pane);
        fs::remove_file(env::temp_dir().join(file)).unwrap();
    }

    /// Output that goes on until it is told to end, counting how often it is
    /// read.
    #[derive(Clone, Default)]
    struct Flood {
        reads: Arc<AtomicUsize>,
        over: Arc<AtomicBool>,
    }

    impl Read for Flood {
        fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
            if self.over.load(Ordering::SeqCst) {
                return Ok(0);
            }
            self.reads.fetch_add(1, Ordering::SeqCst);
            buffer.fill(b'x');
            Ok(buffer.len())
        }
    }

    impl Flood {
        /// Waits for the output to have been read `count` times or more.
        fn wait_for_reads(&self, count: usize) {
            wait_for_reads(&self.reads, count);
        }

        /// Waits for the output to have been read `expected` times, then
        /// checks that it stays there.
        fn assert_reads_settle_at(&self, expected: usize) {
            self.wait_for_reads(expected);
            thread::sleep(Duration::from_millis(100));
            assert_eq!(self.reads.load(Ordering::SeqCst), expected);
        }
    }

    #[test]
    fn the_reader_waits_while_the_queue_is_full() {
        let flood = Flood::default();
        let (queue, output) = mpsc::sync_channel(QUEUED_CHUNKS);
        let read = flood.clone();
        let reader = thread::spawn(move || forward(read, queue, || {}));

        // A full queue, and one more chunk in the reader's hands.
        flood.assert_reads_settle_at(QUEUED_CHUNKS + 1);
        for _ in 0..5 {
            assert_eq!(output.recv_timeout(TIMEOUT).unwrap().len(), CHUNK_BYTES);
        }
        flood.assert_reads_settle_at(QUEUED_CHUNKS + 6);

        // The output ends, and the queue with it once it has been emptied.
        flood.over.store(true, Ordering::SeqCst);
        assert_eq!(output.iter().count(), QUEUED_CHUNKS + 1);
        reader.join().unwrap();
    }

    #[test]
    fn the_reader_reads_to_the_end_of_the_output_after_its_pane_has_gone() {
        let flood = Flood::default();
        let (queue, output) = mpsc::sync_channel(QUEUED_CHUNKS);
        let read = flood.clone();
        let reader = thread::spawn(move || forward(read, queue, || {}));
        flood.wait_for_reads(QUEUED_CHUNKS + 1);

        // The reader is waiting for room in the queue. Without a pane it has
        // nothing to wait for: it goes on reading, and drops what it reads.
        drop(output);
        flood.wait_for_reads(10 * QUEUED_CHUNKS);
        assert!(!reader.is_finished());

        // And it is over when the output is.
        flood.over.store(true, Ordering::SeqCst);
        reader.join().unwrap();
    }

    #[test]
    fn an_ending_is_over_when_the_reader_thread_is() {
        let (ending, reading) = ending();
        assert!(!ending.wait(Duration::ZERO));
        assert!(!ending.wait(Duration::from_millis(20)));

        let reader = thread::spawn(move || drop(reading));
        assert!(ending.wait(TIMEOUT));
        // It stays over, and looking is enough to see it.
        assert!(ending.wait(Duration::ZERO));
        reader.join().unwrap();
    }

    #[test]
    fn a_shell_that_cannot_be_started_is_an_error() {
        let missing = shell("ferterm-no-such-program.exe", &[]);
        let size = Size::new(80, 24);
        assert!(Pane::spawn(PaneId(0), &missing, size, SCROLLBACK, |_| {}).is_err());
    }

    #[test]
    fn the_terminal_keeps_as_much_scrollback_as_the_pane_was_started_with() {
        let size = Size::new(80, 24);
        for scrollback in [0, 7, 500] {
            let program = shell("cmd.exe", &[]);
            let mut pane = Pane::spawn(PaneId(7), &program, size, scrollback, |_| {}).unwrap();
            assert_eq!(pane.terminal().size(), size);
            for line in 0..1000 {
                pane.terminal.advance(format!("line-{line}\r\n").as_bytes());
            }
            // The screen, and above it what was asked for and no more.
            assert_eq!(lines_held(&pane), 24 + scrollback as u64, "{scrollback}");

            // As far back as the view goes, the top row is the oldest line
            // that is kept. The screen ends in a blank row, under line-999.
            pane.scroll(i32::MAX);
            let oldest = 1000 - 23 - scrollback;
            assert_eq!(rows(&pane)[0], format!("line-{oldest}"), "{scrollback}");
            close(pane);
        }
    }

    #[test]
    fn ending_a_pane_ends_a_shell_that_is_still_running() {
        let (pane, _wakes) = spawn(&shell("cmd.exe", &[]));
        let started = Instant::now();
        let ending = pane.end();
        assert!(ending.wait(TIMEOUT), "the shell outlived its pane");
        // The PTY gives a shell five seconds before it is stopped by force.
        assert!(started.elapsed() < Duration::from_secs(10));
        assert!(ending.wait(Duration::ZERO), "gone for good");
    }

    // Recording.

    /// The recorder is told exactly what the terminal is fed, in the order
    /// it is fed it: a terminal that is fed the recording ends up as the
    /// pane's has, down to the last cell of what scrolled off.
    #[test]
    fn a_recording_played_back_shows_what_the_pane_shows() {
        let dir = TempDir::missing("pane-played");
        let (mut pane, script, wakes) = scripted(Size::new(40, 6));
        // From before the first output, so that the terminal that plays it
        // back starts out as this one does.
        pane.record(&dir.recordings()).unwrap();
        let name = only_file(&dir);

        let scrolling: String = (0..30).map(|line| format!("line-{line}\r\n")).collect();
        let fed: [(&[u8], Option<Size>); 7] = [
            (b"one\r\ntwo \x1b[1;31mred\x1b[m\r\n", None),
            (b"\x1b]0;a title\x07wide \xe4\xb8\x96\xe7\x95\x8c\r\n", None),
            // A sequence in two pieces, and a new size between two others.
            (b"cut \x1b[4", Some(Size::new(50, 4))),
            (b"munder\x1b[m\r\n", None),
            (scrolling.as_bytes(), Some(Size::new(30, 8))),
            // Bytes that are no text, which a recording keeps as they are.
            (b"not text: \xff\xfe\x9c!\r\n", None),
            (b"the end", None),
        ];
        for (output, size) in fed {
            feed(&mut pane, &script, &wakes, output);
            if let Some(size) = size {
                pane.resize(size);
            }
        }
        // The same size again is no resize, and so none in the recording.
        pane.resize(Size::new(30, 8));

        // Stopping tells how it ended when the file is complete.
        pane.stop_recording();
        assert!(!pane.is_recorded());
        let news = news_after_wake(&mut pane, &wakes);
        let file = dir.0.join(&name);
        let size = Bytes(fs::metadata(&file).unwrap().len());
        assert_eq!(
            news,
            [
                format!("recorded {size}: {name}"),
                format!("in {}", dir.0.display())
            ]
        );

        let recording = Recording::open(&file).unwrap();
        assert_eq!(recording.problem(), None);
        assert_eq!(recording.size(), Size::new(40, 6));
        let mut player = Player::new(recording, SCROLLBACK);
        while player.due_in().is_some() {
            player.advance(Duration::from_secs(3600));
        }
        assert_eq!(held(player.terminal()), held(pane.terminal()));
        assert_eq!(pane.terminal().title(), "a title");
        assert_eq!(pane.terminal().size(), Size::new(30, 8));
        assert_eq!(rows(&pane)[7], "the end");

        drop(script);
        close(pane);
    }

    #[test]
    fn the_title_of_a_pane_says_that_it_is_recorded_and_how_much() {
        let dir = TempDir::missing("pane-title");
        let (mut pane, script, wakes) = scripted(Size::new(40, 6));
        let title = |pane: &Pane| {
            let mut title = String::from("kept ");
            pane.title(&mut title);
            title
        };
        assert_eq!(title(&pane), "kept FerTerm");
        feed(&mut pane, &script, &wakes, b"\x1b]0;cmd\x07");
        assert_eq!(title(&pane), "kept cmd");

        pane.record(&dir.recordings()).unwrap();
        assert_eq!(title(&pane), "kept \u{25CF} 1 KB cmd");
        // The size is the file's, which is written by another thread.
        feed(&mut pane, &script, &wakes, &[b'x'; 2000]);
        let deadline = Instant::now() + TIMEOUT;
        while title(&pane) != "kept \u{25CF} 3 KB cmd" {
            assert!(Instant::now() < deadline, "{}", title(&pane));
            thread::sleep(Duration::from_millis(1));
        }

        pane.stop_recording();
        assert_eq!(title(&pane), "kept cmd");
        drop(script);
        close(pane);
    }

    #[test]
    fn a_pane_is_recorded_once_at_a_time_and_says_why_it_cannot_be() {
        let dir = TempDir::missing("pane-once");
        let (mut pane, script, _wakes) = scripted(Size::new(40, 6));
        let nowhere = Recordings::new(None);
        let why = pane.record(&nowhere).unwrap_err();
        assert!(
            why.starts_with("there is no folder for recordings"),
            "{why}"
        );
        assert!(!pane.is_recorded());

        let told = pane.record(&dir.recordings()).unwrap();
        assert_eq!(told[0], format!("recording to {}", only_file(&dir)));
        assert!(pane.is_recorded());
        let again = pane.record(&dir.recordings());
        assert_eq!(again.unwrap_err(), "this pane is being recorded already");
        only_file(&dir);

        // Stopping what is not going does nothing.
        pane.stop_recording();
        pane.stop_recording();
        assert!(!pane.is_recorded());
        drop(script);
        close(pane);
    }

    #[test]
    fn ending_a_pane_that_is_recorded_completes_the_recording() {
        let dir = TempDir::missing("pane-end");
        let (mut pane, script, wakes) = scripted(Size::new(40, 6));
        pane.record(&dir.recordings()).unwrap();
        let name = only_file(&dir);
        feed(&mut pane, &script, &wakes, b"up to the end");

        let ending = pane.end();
        assert_eq!(
            ending.told,
            [
                format!("the pane that closed was being recorded: {name}"),
                format!("in {}", dir.0.display())
            ]
        );
        // The wait is for the shell and for the file.
        drop(script);
        assert!(ending.wait(TIMEOUT), "the pane's end took too long");
        let (rows, size) = played(&dir.0.join(name));
        assert_eq!(
            (rows[0].as_str(), size),
            ("up to the end", Size::new(40, 6))
        );
    }

    #[test]
    fn an_ending_is_not_over_while_a_recording_is_not_complete() {
        let (reading, reader_over) = mpsc::channel::<()>();
        let (told, outcome) = mpsc::channel();
        let ending = Ending {
            reader_over,
            recordings: vec![outcome],
            told: Vec::new(),
        };
        drop(reading);
        assert!(!ending.wait(Duration::from_millis(20)));

        // Complete when it is said how it ended, and when nobody is left
        // to say it.
        let status = Status {
            state: crate::record::State::Finished,
            bytes: 9,
        };
        told.send(status).unwrap();
        assert!(ending.wait(Duration::ZERO));
        drop(told);
        assert!(ending.wait(Duration::ZERO));
    }
}
