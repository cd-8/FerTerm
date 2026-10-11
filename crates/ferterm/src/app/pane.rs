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
//! # Ending
//!
//! [`Pane::end`] tells the shell to go and returns at once, with an
//! [`Ending`] to wait for it by. The reader thread is what the wait is for:
//! it reads on, dropping what it reads, until the output ends, which is when
//! the processes behind the terminal are gone.

use std::io::{self, Read, Write};
use std::mem;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender, SyncSender, TryRecvError};
use std::thread;
use std::time::{Duration, Instant};

use ferterm_core::{Key, Mods, Size, Terminal};

use crate::pty::{Pty, Shell};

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
    /// # Errors
    ///
    /// Fails if the shell cannot be started (see [`Pty::spawn`]) or the
    /// reader thread cannot be created. Nothing is left running then.
    pub fn spawn(
        id: PaneId,
        shell: &Shell,
        size: Size,
        scrollback: usize,
        wake: impl Fn(PaneId) + Send + 'static,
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
        wake: impl Fn(PaneId) + Send + 'static,
    ) -> io::Result<Pane> {
        let (queue, output) = mpsc::sync_channel(QUEUED_CHUNKS);
        let (reading, reader_over): (Sender<()>, _) = mpsc::channel();
        let notified = Arc::new(AtomicBool::new(false));
        let asked = Arc::clone(&notified);
        thread::Builder::new()
            .name(format!("pane-{}", id.0))
            .spawn(move || {
                forward(reader, queue, || {
                    if !asked.swap(true, Ordering::AcqRel) {
                        wake(id);
                    }
                });
                // The queue has lost its sending end, which is how the pane
                // learns that the output is over. This wake is not held back:
                // the pane may have looked just before that happened.
                wake(id);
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
        // Fails only if the shell is on its way out, which `pump` reports.
        let _ = self.pty.resize(size);
        self.changed = true;
    }

    /// Tells the shell to end and returns at once, whatever the shell is
    /// doing. The pane is gone with this call and the shell a moment after
    /// it, or several seconds after if it was still starting: the
    /// [`Ending`] says when.
    ///
    /// Wait for the ending before the process exits. A shell that is still
    /// on its way out then would be left running.
    pub fn end(self) -> Ending {
        let Pane {
            pty, reader_over, ..
        } = self;
        // Ends the session, without blocking. The rest of the pane goes when
        // this returns, the queue of output with it, which tells the reader
        // thread that nobody takes what it reads any more.
        drop(pty);
        Ending { reader_over }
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

/// A shell that has been told to end and may not be gone yet.
pub struct Ending {
    reader_over: Receiver<()>,
}

impl Ending {
    /// Waits until the shell's output has ended, which is when the
    /// processes behind the terminal are gone. Returns false if that takes
    /// longer than `timeout`.
    ///
    /// With no time to wait it only looks: true if they are gone already.
    pub fn wait(&self, timeout: Duration) -> bool {
        let over = self.reader_over.recv_timeout(timeout);
        matches!(over, Err(RecvTimeoutError::Disconnected))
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
    use super::*;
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
    fn waker() -> (impl Fn(PaneId) + Send + 'static, Receiver<PaneId>) {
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
        (Ending { reader_over }, reading)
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
}
