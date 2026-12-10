//! A shell that runs in a pane: the terminal it draws on, the PTY it is
//! attached to and the thread that reads what it prints.
//!
//! ```text
//! shell ─► PTY ─► reader thread ─(bounded queue)─► Live::pump ─► Terminal
//!                       └─ wake() ─► the thread that owns the pane
//! ```
//!
//! The reader thread only moves bytes from the PTY into the queue. Everything
//! else, the terminal above all, belongs to the thread that owns the pane.
//!
//! The queue is bounded on purpose. When the owner falls behind, the reader
//! blocks, the PTY fills up and the shell itself has to wait, so a program
//! that prints without end costs a fixed amount of memory and no more.
//!
//! # Recording
//!
//! What the terminal is fed, the output and its sizes, can be recorded to a
//! file while it is fed. The recording is the work of `tap`, which is told
//! of both right where the terminal is fed them, and of nothing else: what
//! is typed never passes there.
//!
//! # Starting again
//!
//! A pane can start its program again, in the same terminal: [`Live::restart`]
//! gives it a new PTY and a new reader thread and leaves everything that the
//! terminal holds, the scrollback and a recording that is going among it.
//! The thread of the old program is read to its end as that of a pane that
//! has been ended is, and is waited for by [`Live::end`].
//!
//! # Ending
//!
//! [`Live::end`] tells the shell to go and returns at once, with an
//! [`Ending`] to wait for it by. The reader thread is what the wait is for:
//! it reads on, dropping what it reads, until the output ends, which is when
//! the processes behind the terminal are gone. A recording that was going
//! is stopped, and the wait is for its file to be complete as well.

use std::fmt::Write as _;
use std::io::{self, Read, Write};
use std::mem;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender, SyncSender, TryRecvError};
use std::thread;
use std::time::{Duration, Instant};

use ferterm_core::{Size, Terminal};

use super::super::recordings::{Bytes, Recordings};
use super::tap::Tap;
use super::{RECORDING, Wake};
use crate::pty::{Pty, Shell};

/// The most output one read takes from the PTY, and so the size of the largest
/// chunk in the queue.
const CHUNK_BYTES: usize = 16 * 1024;

/// How many chunks may wait for the owner before the reader thread blocks.
/// With `CHUNK_BYTES` this caps the output held in memory at 256 KiB a pane,
/// about what the owner applies in one of its time slices.
pub(super) const QUEUED_CHUNKS: usize = 16;

/// A shell, the terminal it draws on and the plumbing between them.
pub struct Live {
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
    exited: bool,
    /// When the program was started, and how long it ran, once it has
    /// exited.
    started: Instant,
    ran: Duration,
    /// The reader threads of the programs that were left behind by
    /// [`Live::restart`], each as `reader_over` is, those that are over
    /// among them dropped as new ones are added.
    gone: Vec<Receiver<()>>,
}

/// How a program ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Exit {
    /// The code it exited with, if that can be told.
    pub code: Option<u32>,
    /// How long it ran, from its start to the end of its output.
    pub ran: Duration,
}

/// What a terminal is brought back to before a program is started in it
/// again, or a line is written that the program has ended: the look of the
/// text, the modes that a program can leave on, the scroll region and the
/// character sets. What the pane shows stays where it is. See
/// [`Live::reset`], which also brings back the main screen.
const RESET: &[u8] = b"\x1b[0m\x1b[?1l\x1b[?6l\x1b[?7h\x1b[?2004l\x1b[4l\x1b[r\x1b(B\x1b[?25h";

impl Live {
    /// Starts `shell` in a terminal of `size` cells that keeps `scrollback`
    /// lines of what scrolls off its top, or none of it with zero. The
    /// thread that reads what the shell prints is called `name`.
    ///
    /// `wake` is called from that thread whenever [`Live::pump`] has
    /// something to do: output is waiting, or the shell has exited. Output
    /// arriving faster than the owner pumps does not multiply the calls:
    /// there is at most one between two pumps, plus a last one when the
    /// shell exits. That last one can come after the shell was told to end.
    ///
    /// # Errors
    ///
    /// Fails if the shell cannot be started (see [`Pty::spawn`]) or the
    /// reader thread cannot be created. Nothing is left running then.
    pub fn spawn(
        shell: &Shell,
        size: Size,
        scrollback: usize,
        name: String,
        wake: &Wake,
    ) -> io::Result<Live> {
        let (pty, reader) = Pty::spawn(shell, size)?;
        let terminal = Terminal::with_scrollback(size, scrollback);
        Live::around(pty, reader, terminal, name, wake)
    }

    /// A shell that has been started: `pty` is its controlling half,
    /// `reader` what it prints and `terminal` what that is drawn on, which
    /// has the size the shell was started with. [`Live::spawn`] says the
    /// rest.
    pub fn around(
        pty: Pty,
        reader: impl Read + Send + 'static,
        terminal: Terminal,
        name: String,
        wake: &Wake,
    ) -> io::Result<Live> {
        let Reading {
            output,
            over: reader_over,
            notified,
        } = read_in_thread(reader, name, wake)?;
        Ok(Live {
            terminal,
            pty,
            output,
            reader_over,
            notified,
            tap: Tap::default(),
            exited: false,
            started: Instant::now(),
            ran: Duration::ZERO,
            gone: Vec::new(),
        })
    }

    /// Ends the program, if it is still there, and starts `shell` in its
    /// place, in the terminal that the pane has: its scrollback and the
    /// recording that is being made of it stay as they are. The terminal is
    /// brought back to a state a program can start in ([`RESET`]), and what
    /// the screen shows is moved up into the scrollback, as a program that
    /// printed lines to the end of it would have moved it: the console
    /// that the new program is started in clears the screen it is given,
    /// and would otherwise write over what the old program left.
    ///
    /// # Errors
    ///
    /// Fails if the program cannot be started, or the reader thread cannot
    /// be created. The program that was there is left as it was.
    pub fn restart(&mut self, shell: &Shell, name: String, wake: &Wake) -> io::Result<()> {
        let (pty, reader) = Pty::spawn(shell, self.terminal.size())?;
        // If this fails, `pty` goes with the return, and the program with it.
        let reading = read_in_thread(reader, name, wake)?;
        self.reset();
        self.scroll_screen_away();
        // The old program is told to go by dropping its half. Its thread
        // reads on to the end of its output and drops what it reads, as that
        // of a pane that was ended does, and is waited for by `end`.
        drop(mem::replace(&mut self.pty, pty));
        self.gone
            .retain(|over| !matches!(over.try_recv(), Err(TryRecvError::Disconnected)));
        self.gone
            .push(mem::replace(&mut self.reader_over, reading.over));
        self.output = reading.output;
        self.notified = reading.notified;
        self.exited = false;
        self.started = Instant::now();
        self.ran = Duration::ZERO;
        Ok(())
    }

    /// Brings the terminal back to a state that a program can start in, or
    /// that a line can be written in: the main screen is shown, if the
    /// program left the other one up, and what [`RESET`] says. The cursor
    /// is where it was, in the main screen: leaving a screen that is not up
    /// would take it to where it was saved, and setting the scroll region
    /// and the origin mode take it home.
    pub fn reset(&mut self) {
        if self.terminal.is_alternate_screen() {
            self.say(b"\x1b[?1049l");
        }
        let cursor = self.terminal.cursor();
        self.say(RESET);
        let back = format!("\x1b[{};{}H", cursor.row + 1, cursor.col + 1);
        self.say(back.as_bytes());
    }

    /// Moves what the screen shows, down to its last row that has text or
    /// the cursor, up into the scrollback, by printing the lines that
    /// would. The screen is left blank, and a screen that was blank is left
    /// as it was.
    fn scroll_screen_away(&mut self) {
        let rows = self.terminal.size().rows;
        // The screen is the last `rows` lines held, wherever the viewport is.
        let top = self.terminal.lines().end.saturating_sub(u64::from(rows));
        let text = |row: u16| {
            let line = self.terminal.line(top + u64::from(row));
            line.iter().any(|cell| cell.ch != ' ')
        };
        let last_text = (0..rows).rev().find(|&row| text(row));
        let cursor = self.terminal.cursor().row;
        let used = last_text.map_or(0, |row| row + 1).max(cursor + 1);
        // A cursor alone, on a screen that is blank, has nothing to move.
        if last_text.is_none() && self.terminal.cursor().col == 0 {
            return;
        }
        let mut moving = format!("\x1b[{rows};1H").into_bytes();
        moving.resize(moving.len() + usize::from(used), b'\n');
        self.say(&moving);
    }

    /// Feeds the terminal `bytes` as if the program had printed them, and
    /// records them as it records what is printed.
    pub fn say(&mut self, bytes: &[u8]) {
        self.terminal.advance(bytes);
        self.tap.output(bytes);
    }

    /// How the program ended, once it has.
    pub fn exit(&self) -> Option<Exit> {
        self.exited.then(|| Exit {
            code: self.pty.exit_code(),
            ran: self.ran,
        })
    }

    pub fn terminal(&self) -> &Terminal {
        &self.terminal
    }

    pub fn terminal_mut(&mut self) -> &mut Terminal {
        &mut self.terminal
    }

    /// Applies queued output to the terminal for about `budget`, and sends the
    /// shell whatever the terminal answers. At least one chunk is applied if
    /// any is queued.
    ///
    /// Returns whether the time ran out before the queue did, and then
    /// whether the terminal was fed anything.
    pub fn pump(&mut self, budget: Duration) -> (bool, bool) {
        // Cleared before the queue is looked at, so that a chunk queued from
        // here on asks for a wake of its own.
        self.notified.store(false, Ordering::Release);
        let deadline = Instant::now() + budget;
        let mut fed = false;
        loop {
            match self.output.try_recv() {
                Ok(chunk) => {
                    self.terminal.advance(&chunk);
                    self.tap.output(&chunk);
                    fed = true;
                    // Taken after every chunk: the terminal keeps few answers
                    // and drops those that do not fit.
                    let replies = self.terminal.take_replies();
                    self.write(&replies);
                }
                Err(TryRecvError::Empty) => return (false, fed),
                Err(TryRecvError::Disconnected) => {
                    if !self.exited {
                        self.exited = true;
                        self.ran = self.started.elapsed();
                    }
                    return (false, fed);
                }
            }
            if Instant::now() >= deadline {
                return (true, fed);
            }
        }
    }

    /// True once the shell has exited and all of its output has been applied.
    pub fn has_exited(&self) -> bool {
        self.exited
    }

    /// Gives the terminal and the shell a new grid size, and says whether
    /// that is another than they had.
    pub fn resize(&mut self, size: Size) -> bool {
        if size == self.terminal.size() {
            return false;
        }
        self.terminal.resize(size);
        self.tap.resize(size);
        // Fails only if the shell is on its way out, which `pump` reports.
        let _ = self.pty.resize(size);
        true
    }

    /// Writes to the shell's input.
    ///
    /// This never blocks, however much is written and whether or not the
    /// shell is reading its input: the PTY keeps the bytes in memory until
    /// the shell takes them. A paste may be written whole.
    pub fn write(&mut self, bytes: &[u8]) {
        // Cannot fail. Input for a shell that has exited is dropped, and
        // `pump` reports the exit.
        let _ = self.pty.write_all(bytes);
    }

    /// Adds to `title` what a tab is to call the pane: the title that the
    /// shell has set, or `unset` where it has set none. While a recording
    /// is being made, that follows the mark of one and the size of its file
    /// so far.
    pub fn title(&self, title: &mut String, unset: &str) {
        if let Some(bytes) = self.tap.bytes() {
            let _ = write!(title, "{RECORDING} {} ", Bytes(bytes));
        }
        let set = self.terminal.title();
        title.push_str(if set.is_empty() { unset } else { set });
    }

    /// True while what the terminal is fed is being recorded.
    pub fn is_recorded(&self) -> bool {
        self.tap.is_on()
    }

    /// Starts recording what the terminal is fed from now on, in a new file
    /// among `recordings`: see `Pane::record`. `wake` is called when there
    /// is news of the recording.
    pub fn record(&mut self, recordings: &Recordings, wake: &Wake) -> Result<Vec<String>, String> {
        self.tap.start(recordings, &self.terminal, wake)
    }

    /// Stops recording, if a recording is being made, without waiting for
    /// its file to be complete. `wake` is called when it is.
    pub fn stop_recording(&mut self, wake: &Wake) {
        self.tap.stop(wake);
    }

    /// Adds to `news` what there is to tell the user of the recordings
    /// since this was last asked.
    pub fn take_news(&mut self, news: &mut Vec<String>) {
        self.tap.take_news(news);
    }

    /// Tells the shell to end and returns at once, whatever the shell is
    /// doing, and stops a recording that is going.
    pub fn end(self) -> Ending {
        let Live {
            pty,
            reader_over,
            tap,
            gone,
            ..
        } = self;
        // Ends the session, without blocking. The rest goes when this
        // returns, the queue of output with it, which tells the reader
        // thread that nobody takes what it reads any more.
        drop(pty);
        let (told, mut over) = tap.end();
        over.extend(gone);
        over.push(reader_over);
        Ending { over, told }
    }
}

/// A pane that has been ended: a shell that was told to go and may not be
/// gone yet, and the recordings of the pane that may not be complete yet.
pub struct Ending {
    /// Each carries nothing, and disconnects when one of the threads is
    /// over that the pane leaves behind: the one that reads what its shell
    /// prints, which is over when the shell is gone, and one for each
    /// recording that was not complete when the pane ended, which is over
    /// when the recording is.
    over: Vec<Receiver<()>>,
    /// What the user should be told of the end: where the recording is
    /// that was going when the pane ended. Nothing if none was.
    pub told: Vec<String>,
}

impl Ending {
    /// The end of a pane that leaves nothing to wait for.
    pub(super) fn of_nothing() -> Ending {
        Ending {
            over: Vec::new(),
            told: Vec::new(),
        }
    }

    /// Waits until the shell's output has ended, which is when the
    /// processes behind the terminal are gone, and until the pane's
    /// recordings are complete. Returns false if that takes longer than
    /// `timeout`.
    ///
    /// With no time to wait it only looks: true if all of that is so
    /// already.
    pub fn wait(&self, timeout: Duration) -> bool {
        let deadline = Instant::now() + timeout;
        let is_over = |thread: &Receiver<()>| {
            let left = deadline.saturating_duration_since(Instant::now());
            matches!(
                thread.recv_timeout(left),
                Err(RecvTimeoutError::Disconnected)
            )
        };
        self.over.iter().all(is_over)
    }
}

/// What a reader thread leaves for the pane that started it.
struct Reading {
    /// What it read, in chunks.
    output: Receiver<Vec<u8>>,
    /// Disconnects when the thread is over.
    over: Receiver<()>,
    /// Set when it asks for a wake, cleared by the pane when it looks.
    notified: Arc<AtomicBool>,
}

/// Starts the thread that moves what `reader` gives to the queue of the
/// pane, and asks `wake` for a wake as the pane needs one: see
/// [`Live::around`].
fn read_in_thread(
    reader: impl Read + Send + 'static,
    name: String,
    wake: &Wake,
) -> io::Result<Reading> {
    let (queue, output) = mpsc::sync_channel(QUEUED_CHUNKS);
    let (reading, over): (Sender<()>, _) = mpsc::channel();
    let notified = Arc::new(AtomicBool::new(false));
    let asked = Arc::clone(&notified);
    let wake = Arc::clone(wake);
    thread::Builder::new().name(name).spawn(move || {
        forward(reader, queue, || {
            if !asked.swap(true, Ordering::AcqRel) {
                wake();
            }
        });
        // The queue has lost its sending end, which is how the pane
        // learns that the output is over. This wake is not held back:
        // the pane may have looked just before that happened.
        wake();
        // Given up last of all: whoever waits for the shell to be
        // gone is waiting for this.
        drop(reading);
    })?;
    Ok(Reading {
        output,
        over,
        notified,
    })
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
    use std::sync::atomic::AtomicUsize;

    use super::super::tests::TIMEOUT;
    use super::*;

    /// An ending that is not over until what comes with it is dropped.
    pub fn ending() -> (Ending, Sender<()>) {
        let (reading, reader_over) = mpsc::channel();
        let ending = Ending {
            over: vec![reader_over],
            told: Vec::new(),
        };
        (ending, reading)
    }

    /// Waits until `reads` has counted to `count` or further.
    pub fn wait_for_reads(reads: &AtomicUsize, count: usize) {
        let deadline = Instant::now() + TIMEOUT;
        while reads.load(Ordering::SeqCst) < count {
            assert!(Instant::now() < deadline, "the reader stopped short");
            thread::sleep(Duration::from_millis(1));
        }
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
    fn an_ending_is_not_over_while_a_recording_is_not_complete() {
        let (finishing, recording_over) = mpsc::channel();
        let (also_finishing, other_over) = mpsc::channel();
        let (mut ending, reading) = ending();
        ending.over.extend([recording_over, other_over]);
        // The shell gone and one recording complete is not all of it.
        drop((reading, finishing));
        assert!(!ending.wait(Duration::ZERO));
        assert!(!ending.wait(Duration::from_millis(20)));
        drop(also_finishing);
        assert!(ending.wait(Duration::ZERO));
    }

    /// The time to wait is for all of it together, not for each thing.
    #[test]
    fn an_ending_waits_no_longer_than_it_is_given_however_much_it_waits_for() {
        let (mut ending, _reading) = ending();
        let mut held = Vec::new();
        for _ in 0..20 {
            let (finishing, over) = mpsc::channel();
            ending.over.push(over);
            held.push(finishing);
        }
        let started = Instant::now();
        assert!(!ending.wait(Duration::from_millis(50)));
        assert!(started.elapsed() < Duration::from_millis(500));
    }

    #[test]
    fn the_end_of_a_pane_without_a_shell_is_over_at_once() {
        let ending = Ending::of_nothing();
        assert!(ending.wait(Duration::ZERO));
        assert!(ending.told.is_empty());
    }
}
