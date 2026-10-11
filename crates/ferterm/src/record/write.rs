//! Writes a recording to a file while the terminal is being fed.
//!
//! The thread that owns the terminal only says what it feeds it. Turning
//! that into the lines of the file and writing them is the work of a thread
//! of the recorder's own, so that a slow disk never holds up the terminal:
//!
//! ```text
//! Recorder::output ──(queue)──► writer thread ──► file
//! Recorder::resize ──┘               └─ wake(), if it stops by itself
//! ```
//!
//! # What a crash leaves
//!
//! The file only ever grows by whole entries, and each batch of them is
//! handed to the system as soon as it is made. If this program dies, the
//! file ends with the last entry that the writer thread got to, and no more
//! than what was still queued is lost. The system is told to put the file
//! on the disk a second after output was written, and so once a second
//! while output keeps coming. A power cut therefore loses about a second,
//! and may leave part of an entry at the end, which a reader passes over.
//! While the terminal is quiet the thread sleeps and the disk is left alone.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::Path;
use std::sync::atomic::{AtomicU8, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, OnceLock};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use ferterm_core::Size;

use super::cast::{self, Encoder, MIN_ENTRY_BYTES};

/// The largest a recording gets. Hours of ordinary work in a shell do not
/// fill it, and a program that prints without end does in a second. It is
/// what a player goes through from start to end in about half a second,
/// which is what seeking backwards costs at the most.
const MAX_FILE_BYTES: u64 = 64 * 1024 * 1024;

/// How long what was written may wait to be put on the disk.
const SYNC_AFTER: Duration = Duration::from_secs(1);

/// How long `Recorder::finish` waits for the file to be complete.
const FINISH_WAIT: Duration = Duration::from_secs(2);

/// About how much is handed to the file in one go when more than that is
/// waiting. The size of the file is told after each, and each is one more
/// place where a failing disk is noticed.
const WRITE_BYTES: usize = 256 * 1024;

/// The fewest bytes a resize takes in the file.
const MIN_RESIZE_BYTES: u64 = MIN_ENTRY_BYTES + 3;

/// The most output that goes to the writer thread as one note. More at a
/// time is noted in pieces, so that what the writer thread works on at a
/// time is of a size that does not depend on the caller.
const NOTE_BYTES: usize = 64 * 1024;

/// How a recording stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Status {
    pub state: State,
    /// How large the file is so far, in bytes.
    pub bytes: u64,
}

/// Whether a recording is still going, and if not, why not.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum State {
    /// What is noted is recorded.
    Recording,
    /// The recording was finished, and all that was noted is in the file.
    Finished,
    /// The file has grown as large as a recording gets. It holds what was
    /// noted up to there and is a whole recording.
    Full,
    /// The file could not be written, or not in time, for the reason
    /// given, which is worded for the user and mostly the system's own. The
    /// file plays as far as it was written.
    Failed(String),
}

/// A recording that is being made of a terminal: of the output it is fed
/// and of its resizes, in order, each with the time since the recording
/// started.
///
/// A recorder has no way to be told what was typed, so keystrokes are in a
/// recording only where the shell printed them.
///
/// Noting something never blocks and never fails. It is written to the file
/// by a thread of the recorder's own, and until then held in memory, which
/// is never more than the size a recording may have, give or take what
/// keeping track of each piece of output takes.
///
/// A recording stops by itself when the file is full or cannot be written.
/// What is noted after that is dropped, at no cost, and [`Recorder::status`]
/// says what happened.
///
/// Dropping a recorder finishes the recording without waiting for the file
/// to be complete. It is completed in the background, unless the program
/// exits first; the file is a recording that plays either way.
pub struct Recorder {
    /// Feeds the writer thread. Each element is one thing that was noted.
    queue: Sender<Note>,
    /// What the writer thread tells about the file.
    shared: Arc<Shared>,
    /// Carries nothing, and disconnects when the writer thread is over.
    over: Receiver<()>,
    clock: Clock,
    /// How many bytes the file takes at the least once all that has been
    /// queued is in it. Nothing is queued that would take this past
    /// `limit`: that is what bounds the queue.
    noted: u64,
    limit: u64,
    /// Something did not fit, and nothing more is queued.
    full: bool,
    finish_wait: Duration,
}

/// One thing a recorder was told, on its way to the writer thread. The
/// times are in microseconds since the recording started.
enum Note {
    Output(u64, Box<[u8]>),
    Resize(u64, Size),
    /// Something was noted that the file has no room for. Nothing follows.
    Full,
}

/// What a recorder goes by besides what it is told. The tests set these.
struct Setup {
    /// The largest the file gets.
    limit: u64,
    clock: Clock,
    finish_wait: Duration,
}

impl Default for Setup {
    fn default() -> Self {
        Self {
            limit: MAX_FILE_BYTES,
            clock: Clock::Since(Instant::now()),
            finish_wait: FINISH_WAIT,
        }
    }
}

/// Tells how long a recording has been going.
enum Clock {
    Since(Instant),
    /// A time that a test sets, in microseconds.
    #[cfg(test)]
    Set(Arc<AtomicU64>),
}

impl Clock {
    fn micros(&self) -> u64 {
        match self {
            Clock::Since(start) => start.elapsed().as_micros() as u64,
            #[cfg(test)]
            Clock::Set(micros) => micros.load(Ordering::Relaxed),
        }
    }
}

impl Recorder {
    /// Starts recording a terminal that is `size` large into a new file at
    /// `path`. Nothing the terminal was fed before is in the recording, so
    /// what is on its screen at this moment is not either.
    ///
    /// `wake` is called if the recording stops by itself, once, from
    /// another thread: [`Recorder::status`] has something new to tell then.
    /// It must not block, and should only pass the news on to the thread
    /// that owns the recorder. The call can come after the recorder has
    /// been dropped, if the file fails while it is being completed.
    ///
    /// While the recording is going, other programs can read the file. On
    /// Windows they cannot change, move or remove it.
    ///
    /// # Errors
    ///
    /// Fails if the file cannot be created, and that includes that there
    /// already is a file at `path`: a recording never replaces anything.
    /// Fails also if the writer thread cannot be started. No file is left
    /// behind then.
    pub fn start(
        path: &Path,
        size: Size,
        wake: impl FnOnce() + Send + 'static,
    ) -> io::Result<Recorder> {
        Recorder::start_with(path, size, Setup::default(), wake)
    }

    /// Starts a recording as `start` does, going by `setup`.
    fn start_with(
        path: &Path,
        size: Size,
        setup: Setup,
        wake: impl FnOnce() + Send + 'static,
    ) -> io::Result<Recorder> {
        let since_1970 = SystemTime::now().duration_since(UNIX_EPOCH);
        let mut header = Vec::new();
        cast::write_header(
            &mut header,
            size,
            since_1970.ok().map(|time| time.as_secs()),
        );

        let file = create(path)?;
        let sync = |file: &mut File| file.sync_data();
        let started = Recorder::writing_to(file, sync, &header, setup, wake);
        if started.is_err() {
            // The file is closed by now. If it cannot be removed, it stays,
            // with a header in it at the most.
            let _ = fs::remove_file(path);
        }
        started
    }

    /// Starts a recording that begins with `header` in `file`, where `sync`
    /// is what puts the file on the disk.
    fn writing_to<W: Write + Send + 'static>(
        mut file: W,
        sync: fn(&mut W) -> io::Result<()>,
        header: &[u8],
        setup: Setup,
        wake: impl FnOnce() + Send + 'static,
    ) -> io::Result<Recorder> {
        // Written here, so that a file that cannot be written at all is an
        // error for whoever asked for the recording.
        file.write_all(header)?;
        let written = header.len() as u64;
        let shared = Arc::new(Shared {
            state: AtomicU8::new(RECORDING),
            bytes: AtomicU64::new(written),
            failure: OnceLock::new(),
        });
        let writing = Writing {
            file,
            sync,
            encoder: Encoder::default(),
            lines: Vec::new(),
            written,
            limit: setup.limit,
            sync_due: Some(Instant::now() + SYNC_AFTER),
            shared: Arc::clone(&shared),
        };

        let (queue, notes) = mpsc::channel();
        let (running, over) = mpsc::channel::<()>();
        thread::Builder::new()
            .name("record-write".into())
            .spawn(move || {
                let told = Arc::clone(&writing.shared);
                // Closes the file as well.
                let state = writing
                    .write(&notes)
                    .unwrap_or_else(|error| State::Failed(error.to_string()));
                // From here on a note finds nobody to take it.
                drop(notes);
                let by_itself = state != State::Finished;
                told.set(state);
                if by_itself {
                    wake();
                }
                // Given up last of all: whoever waits for the recording to
                // be finished is waiting for this.
                drop(running);
            })?;
        Ok(Recorder {
            queue,
            shared,
            over,
            clock: setup.clock,
            noted: written,
            limit: setup.limit,
            full: false,
            finish_wait: setup.finish_wait,
        })
    }

    /// Notes output that the terminal has been fed, at the moment of the
    /// call. If the file has no room for all of it, what fits is recorded.
    pub fn output(&mut self, bytes: &[u8]) {
        for piece in bytes.chunks(NOTE_BYTES) {
            if !self.reserve(MIN_ENTRY_BYTES + piece.len() as u64) {
                return;
            }
            let note = Note::Output(self.clock.micros(), piece.into());
            // Fails once the writer thread has stopped by itself, which
            // the status tells.
            let _ = self.queue.send(note);
        }
    }

    /// Notes that the terminal has been given a new size, at the moment of
    /// the call.
    pub fn resize(&mut self, size: Size) {
        if self.reserve(MIN_RESIZE_BYTES) {
            let _ = self.queue.send(Note::Resize(self.clock.micros(), size));
        }
    }

    /// How the recording stands. Costs next to nothing, so it can be asked
    /// whenever it is shown.
    ///
    /// The size lags a moment behind what has been noted, and so does a
    /// stop: `wake` is called when that has come about.
    pub fn status(&self) -> Status {
        self.shared.status()
    }

    /// Finishes the recording: waits until all that was noted is in the
    /// file and on the disk, and says how the recording ended.
    ///
    /// The wait is two seconds at most. If the file is not complete by then
    /// the recording counts as failed, though it is still being completed
    /// in the background and plays as far as it has got.
    pub fn finish(self) -> Status {
        let Recorder {
            queue,
            shared,
            over,
            finish_wait,
            ..
        } = self;
        // Tells the writer thread that this is all. It writes what is
        // still queued and ends.
        drop(queue);
        match over.recv_timeout(finish_wait) {
            Err(RecvTimeoutError::Disconnected) => shared.status(),
            _ => Status {
                state: State::Failed("the disk took too long to take the rest of it".into()),
                ..shared.status()
            },
        }
    }

    /// Sets room in the file aside for something that takes at least
    /// `bytes` there. False if it is not recorded: the recording has
    /// stopped, or stops with this because there is no room.
    fn reserve(&mut self, bytes: u64) -> bool {
        if self.full || self.shared.state.load(Ordering::Relaxed) != RECORDING {
            return false;
        }
        if self.noted + bytes > self.limit {
            self.full = true;
            let _ = self.queue.send(Note::Full);
            return false;
        }
        self.noted += bytes;
        true
    }
}

/// Makes the file of a recording, which must not be there yet.
fn create(path: &Path) -> io::Result<File> {
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::FILE_SHARE_READ;
        // Others may read. That nobody else writes to the file, moves it
        // or removes it while it is recorded is one way less for the
        // recording to go wrong without anybody being told. Elsewhere a
        // file can always be removed, and what is written after that is
        // gone with it.
        options.share_mode(FILE_SHARE_READ);
    }
    options.open(path)
}

const RECORDING: u8 = 0;
const FINISHED: u8 = 1;
const FULL: u8 = 2;
const FAILED: u8 = 3;

/// What the writer thread tells the recorder.
struct Shared {
    /// One of `RECORDING`, `FINISHED`, `FULL` and `FAILED`.
    state: AtomicU8,
    /// How large the file is.
    bytes: AtomicU64,
    /// Why writing failed. Set before `state` says that it did.
    failure: OnceLock<String>,
}

impl Shared {
    fn set(&self, state: State) {
        let code = match state {
            State::Recording => RECORDING,
            State::Finished => FINISHED,
            State::Full => FULL,
            State::Failed(reason) => {
                let _ = self.failure.set(reason);
                FAILED
            }
        };
        self.state.store(code, Ordering::Release);
    }

    fn status(&self) -> Status {
        let state = match self.state.load(Ordering::Acquire) {
            RECORDING => State::Recording,
            FINISHED => State::Finished,
            FULL => State::Full,
            _ => State::Failed(self.failure.get().cloned().unwrap_or_default()),
        };
        Status {
            state,
            bytes: self.bytes.load(Ordering::Relaxed),
        }
    }
}

/// The writer thread's side of a recording: the file, and what is on its
/// way into it.
struct Writing<W> {
    file: W,
    /// Puts what was written to the file on the disk.
    sync: fn(&mut W) -> io::Result<()>,
    encoder: Encoder,
    /// The lines that are written next.
    lines: Vec<u8>,
    /// How large the file is.
    written: u64,
    /// How large it may get.
    limit: u64,
    /// When the file has to be put on the disk, if some of it is not there.
    sync_due: Option<Instant>,
    shared: Arc<Shared>,
}

impl<W: Write> Writing<W> {
    /// The writer thread's whole job: writes what is noted to the file, in
    /// order, until the recording is finished, which is when the recorder
    /// lets go of its end of `notes`, or until the file is full. Returns
    /// how the recording ended, or why the file could not be written.
    fn write(mut self, notes: &Receiver<Note>) -> io::Result<State> {
        loop {
            // With everything on the disk the thread waits here for as
            // long as the terminal is quiet, and is woken to an end if the
            // recorder goes meanwhile.
            let note = match self.sync_due {
                None => notes.recv().ok(),
                Some(due) => {
                    let left = due.saturating_duration_since(Instant::now());
                    if left.is_zero() {
                        self.sync()?;
                        continue;
                    }
                    match notes.recv_timeout(left) {
                        Ok(note) => Some(note),
                        Err(RecvTimeoutError::Timeout) => continue,
                        Err(RecvTimeoutError::Disconnected) => None,
                    }
                }
            };
            let Some(note) = note else {
                return self.end(State::Finished);
            };

            // This one and whatever else is waiting go out together.
            let mut last = self.encode(note);
            while !last && self.lines.len() < WRITE_BYTES {
                match notes.try_recv() {
                    Ok(note) => last = self.encode(note),
                    Err(_) => break,
                }
            }
            if !self.write_lines()? || last {
                return self.end(State::Full);
            }
        }
    }

    /// Adds the lines for `note` to those that are written next. Returns
    /// true if the note says that it is the last.
    fn encode(&mut self, note: Note) -> bool {
        match note {
            Note::Output(time, bytes) => self.encoder.output(time, &bytes, &mut self.lines),
            Note::Resize(time, size) => self.encoder.resize(time, size, &mut self.lines),
            Note::Full => return true,
        }
        false
    }

    /// Writes the lines that are waiting, or as many of them as the file
    /// has room for: then returns false.
    fn write_lines(&mut self) -> io::Result<bool> {
        let room = self.limit.saturating_sub(self.written);
        let fit = match usize::try_from(room) {
            Ok(room) if room < self.lines.len() => {
                // Up to the end of the last line that is within the room.
                let line_break = self.lines[..room].iter().rposition(|&byte| byte == b'\n');
                line_break.map_or(0, |index| index + 1)
            }
            _ => self.lines.len(),
        };
        self.file.write_all(&self.lines[..fit])?;
        self.written += fit as u64;
        self.shared.bytes.store(self.written, Ordering::Relaxed);
        let all = fit == self.lines.len();
        self.lines.clear();
        if fit > 0 && self.sync_due.is_none() {
            self.sync_due = Some(Instant::now() + SYNC_AFTER);
        }
        Ok(all)
    }

    fn sync(&mut self) -> io::Result<()> {
        self.sync_due = None;
        (self.sync)(&mut self.file)
    }

    /// Writes what the recording still ends with, puts the file on the
    /// disk and returns how the recording ended: as `state` has it, or
    /// full after all.
    fn end(mut self, state: State) -> io::Result<State> {
        self.encoder.end(&mut self.lines);
        let all = self.write_lines()?;
        self.sync()?;
        Ok(if all { state } else { State::Full })
    }
}

#[cfg(test)]
pub(super) mod tests {
    use std::sync::atomic::AtomicUsize;

    use super::super::read::Recording;
    use super::super::tests::{Step, TempFile, joined, rest_of};
    use super::*;

    /// Longer than any step of a test should take, even on a busy machine.
    const TIMEOUT: Duration = Duration::from_secs(30);

    const SIZE: Size = Size::new(80, 24);

    /// How long the first line of a recording of a terminal of `SIZE` is.
    fn header_bytes() -> u64 {
        let mut header = Vec::new();
        let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
        cast::write_header(&mut header, SIZE, Some(now.as_secs()));
        header.len() as u64
    }

    /// A recorder under test, and what the test has of it besides.
    pub struct Bench {
        pub recorder: Recorder,
        pub file: TempFile,
        /// The time the recorder goes by, in microseconds.
        pub clock: Arc<AtomicU64>,
        /// Gets something each time the recorder calls `wake`.
        pub wakes: Receiver<()>,
    }

    impl Bench {
        /// Waits for the recording to stop by itself.
        fn stopped(&self) -> Status {
            self.wakes.recv_timeout(TIMEOUT).expect("no wake");
            self.recorder.status()
        }

        /// How often `wake` has been called and not been counted yet.
        fn wakes(&self) -> usize {
            self.wakes.try_iter().count()
        }

        fn file_bytes(&self) -> u64 {
            fs::metadata(&self.file.0).unwrap().len()
        }

        /// What the file, read as a recording, feeds a terminal.
        fn played(&self) -> (Vec<Step>, Option<String>) {
            let mut recording = Recording::open(&self.file.0).unwrap();
            let problem = recording.problem().map(String::from);
            (joined(&rest_of(&mut recording)), problem)
        }
    }

    fn setup(limit: u64) -> (Setup, Arc<AtomicU64>, impl FnOnce() + Send, Receiver<()>) {
        let clock = Arc::new(AtomicU64::new(0));
        let setup = Setup {
            limit,
            clock: Clock::Set(Arc::clone(&clock)),
            finish_wait: TIMEOUT,
        };
        let (woken, wakes) = mpsc::channel();
        let wake = move || {
            let _ = woken.send(());
        };
        (setup, clock, wake, wakes)
    }

    /// Starts a recording into a file of its own that may get `limit`
    /// bytes long.
    pub fn start(name: &str, limit: u64) -> Bench {
        let file = TempFile::path(name);
        let (setup, clock, wake, wakes) = setup(limit);
        let recorder = Recorder::start_with(&file.0, SIZE, setup, wake).unwrap();
        Bench {
            recorder,
            file,
            clock,
            wakes,
        }
    }

    /// A file that can be made to misbehave.
    struct Sink {
        file: File,
        /// How many more bytes it takes before it fails as a full disk
        /// does.
        room: usize,
        /// What every write but the first, which is the header, waits for:
        /// that the other end is dropped.
        gate: Option<Receiver<()>>,
        writes: usize,
        /// How often it has been put on the disk.
        syncs: Arc<AtomicUsize>,
        /// Dropped with the sink, which tells that the writer thread is
        /// over.
        _open: Sender<()>,
    }

    impl Write for Sink {
        fn write(&mut self, buffer: &[u8]) -> io::Result<usize> {
            self.writes += 1;
            if let (Some(gate), 2..) = (&self.gate, self.writes) {
                let _ = gate.recv();
            }
            if self.room == 0 {
                return Err(io::Error::new(
                    io::ErrorKind::StorageFull,
                    "the disk is full",
                ));
            }
            let written = self.file.write(&buffer[..buffer.len().min(self.room)])?;
            self.room -= written;
            Ok(written)
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    /// A recorder that writes to a sink, and what a test needs to make the
    /// sink misbehave and to see what became of it.
    struct Rigged {
        bench: Bench,
        /// Dropping this lets the writes go ahead.
        gate: Sender<()>,
        syncs: Arc<AtomicUsize>,
        /// Disconnects when the writer thread is over.
        closed: Receiver<()>,
    }

    /// Starts a recording into a sink whose writes wait if it is `gated`
    /// and which takes `room` bytes after the header.
    fn start_rigged(name: &str, limit: u64, gated: bool, room: usize, wait: Duration) -> Rigged {
        let file = TempFile::path(name);
        let (mut setup, clock, wake, wakes) = setup(limit);
        setup.finish_wait = wait;
        let mut header = Vec::new();
        cast::write_header(&mut header, SIZE, None);
        let (gate, at_gate) = mpsc::channel();
        let (open, closed) = mpsc::channel();
        let syncs = Arc::new(AtomicUsize::new(0));
        let sink = Sink {
            file: File::create(&file.0).unwrap(),
            room: header.len() + room,
            gate: gated.then_some(at_gate),
            writes: 0,
            syncs: Arc::clone(&syncs),
            _open: open,
        };
        let sync = |sink: &mut Sink| {
            sink.syncs.fetch_add(1, Ordering::SeqCst);
            sink.file.sync_data()
        };
        let recorder = Recorder::writing_to(sink, sync, &header, setup, wake).unwrap();
        Rigged {
            bench: Bench {
                recorder,
                file,
                clock,
                wakes,
            },
            gate,
            syncs,
            closed,
        }
    }

    impl Rigged {
        /// Waits for the writer thread to be over.
        fn wait_until_closed(&self) {
            let over = self.closed.recv_timeout(TIMEOUT);
            assert_eq!(over, Err(RecvTimeoutError::Disconnected));
        }
    }

    fn output(bytes: &[u8]) -> Step {
        Step::Output(bytes.to_vec())
    }

    #[test]
    fn what_is_noted_is_in_the_file_once_the_recording_is_finished() {
        let mut bench = start("write-noted.cast", u64::MAX);
        let started = bench.recorder.status();
        assert_eq!(started.state, State::Recording);
        assert_eq!(started.bytes, header_bytes());

        bench.recorder.output(b"hello\r\n");
        bench.clock.store(1_500_000, Ordering::Relaxed);
        bench.recorder.output("w\u{f6}rld".as_bytes());
        bench.recorder.output(b"");
        bench.clock.store(2_000_000, Ordering::Relaxed);
        bench.recorder.resize(Size::new(100, 30));
        bench.clock.store(2_000_001, Ordering::Relaxed);
        bench.recorder.output(b"\xff");

        let Bench {
            recorder,
            file,
            wakes,
            ..
        } = bench;
        let finished = recorder.finish();
        assert_eq!(finished.state, State::Finished);
        assert_eq!(finished.bytes, fs::metadata(&file.0).unwrap().len());
        // Nobody is woken for what they did themselves.
        assert_eq!(wakes.try_iter().count(), 0);

        let mut recording = Recording::open(&file.0).unwrap();
        assert_eq!(recording.size(), SIZE);
        assert_eq!(recording.problem(), None);
        let mut times = Vec::new();
        while let Some(time) = recording.next_time() {
            times.push(time.as_micros());
            recording.next_entry();
        }
        assert_eq!(times, [0, 1_500_000, 2_000_000, 2_000_001]);
        recording.rewind();
        assert_eq!(
            rest_of(&mut recording),
            [
                output(b"hello\r\n"),
                output("w\u{f6}rld".as_bytes()),
                Step::Resize(Size::new(100, 30)),
                output(b"\xff"),
            ]
        );
    }

    #[test]
    fn a_recording_starts_at_no_time_and_its_times_go_forward() {
        let file = TempFile::path("write-clock.cast");
        let mut recorder = Recorder::start(&file.0, SIZE, || {}).unwrap();
        for _ in 0..100 {
            recorder.output(b"x");
        }
        assert_eq!(recorder.finish().state, State::Finished);
        let mut recording = Recording::open(&file.0).unwrap();
        let mut last = Duration::ZERO;
        let mut entries = 0;
        while let Some(entry) = recording.next_entry() {
            assert!(entry.time >= last && entry.time < TIMEOUT);
            last = entry.time;
            entries += 1;
        }
        assert_eq!(entries, 100);
    }

    #[test]
    fn a_recording_never_replaces_a_file() {
        let file = TempFile::holding("write-taken.cast", b"something else");
        let refused = Recorder::start(&file.0, SIZE, || {}).err().unwrap();
        assert_eq!(refused.kind(), io::ErrorKind::AlreadyExists);
        assert_eq!(fs::read(&file.0).unwrap(), b"something else");
    }

    #[test]
    fn a_recording_into_a_folder_that_is_not_there_does_not_start() {
        let folder = TempFile::path("write-no-such-folder");
        let refused = Recorder::start(&folder.0.join("a.cast"), SIZE, || {});
        assert_eq!(refused.err().unwrap().kind(), io::ErrorKind::NotFound);
        assert!(!folder.0.exists());
    }

    #[cfg(windows)]
    #[test]
    fn the_file_can_be_read_but_not_changed_or_removed_while_it_is_recorded() {
        let mut bench = start("write-shared.cast", u64::MAX);
        bench.recorder.output(b"so far");
        assert!(fs::read(&bench.file.0).is_ok());
        assert!(Recording::open(&bench.file.0).is_ok());
        assert!(fs::remove_file(&bench.file.0).is_err());
        assert!(OpenOptions::new().append(true).open(&bench.file.0).is_err());
        assert!(fs::rename(&bench.file.0, bench.file.0.with_extension("moved")).is_err());

        let Bench { recorder, file, .. } = bench;
        assert_eq!(recorder.finish().state, State::Finished);
        assert!(fs::remove_file(&file.0).is_ok());
    }

    #[test]
    fn a_recording_stops_when_what_is_noted_no_longer_fits() {
        // Room for three entries of ten bytes of output, to the byte.
        let limit = header_bytes() + 3 * (MIN_ENTRY_BYTES + 10);
        let mut bench = start("write-full.cast", limit);
        for _ in 0..3 {
            bench.recorder.output(b"0123456789");
        }
        assert_eq!(bench.recorder.status().state, State::Recording);
        assert_eq!(bench.wakes(), 0);

        // One byte more is too much.
        bench.recorder.output(b"x");
        let stopped = bench.stopped();
        assert_eq!(stopped.state, State::Full);
        assert_eq!(stopped.bytes, limit);
        assert_eq!(bench.file_bytes(), limit);
        let three = output(b"012345678901234567890123456789");
        assert_eq!(bench.played(), (vec![three.clone()], None));

        // What is noted from here on goes nowhere, and nobody is woken
        // again.
        bench.recorder.output(b"more");
        bench.recorder.resize(Size::new(9, 9));
        let Bench {
            recorder,
            file,
            wakes,
            ..
        } = bench;
        let finished = recorder.finish();
        assert_eq!((finished.state, finished.bytes), (State::Full, limit));
        assert_eq!(wakes.try_iter().count(), 0);
        let mut recording = Recording::open(&file.0).unwrap();
        assert_eq!(joined(&rest_of(&mut recording)), [three]);
    }

    #[test]
    fn a_recording_that_just_fits_is_finished_and_not_full() {
        let limit = header_bytes() + 3 * (MIN_ENTRY_BYTES + 10);
        let mut bench = start("write-fits.cast", limit);
        for _ in 0..3 {
            bench.recorder.output(b"0123456789");
        }
        let Bench { recorder, file, .. } = bench;
        let finished = recorder.finish();
        assert_eq!((finished.state, finished.bytes), (State::Finished, limit));
        assert_eq!(fs::metadata(&file.0).unwrap().len(), limit);
    }

    #[test]
    fn a_recording_stops_before_the_entry_that_would_make_the_file_too_large() {
        // Thirty bytes that take six times that when written: less than
        // the room by the count of the recorder, more by that of the file.
        let limit = header_bytes() + 100;
        let mut bench = start("write-full-escapes.cast", limit);
        bench.recorder.output(&[0x1b; 30]);
        let stopped = bench.stopped();
        assert_eq!(stopped.state, State::Full);
        assert_eq!(stopped.bytes, header_bytes());
        assert_eq!(bench.file_bytes(), header_bytes());
        assert_eq!(bench.played(), (vec![], None));
    }

    #[test]
    fn a_recording_that_fills_up_in_the_middle_of_some_output_ends_with_an_entry() {
        // Three entries, of which two fit.
        let limit = header_bytes() + 50;
        let mut bench = start("write-full-middle.cast", limit);
        bench.recorder.output(b"hello\xffworld");
        let stopped = bench.stopped();
        assert_eq!(stopped.state, State::Full);
        assert_eq!(stopped.bytes, header_bytes() + 25 + 22);
        assert_eq!(bench.played(), (vec![output(b"hello\xff")], None));
    }

    #[test]
    fn output_of_any_size_is_recorded_as_far_as_the_file_has_room() {
        // A mebibyte at once, where three notes' worth of it fit.
        let limit = header_bytes() + 200 * 1024;
        let mut bench = start("write-large.cast", limit);
        bench.recorder.output(&vec![b'a'; 1024 * 1024]);
        let stopped = bench.stopped();
        assert_eq!(stopped.state, State::Full);
        let (played, problem) = bench.played();
        assert_eq!(played, [output(&vec![b'a'; 3 * NOTE_BYTES])]);
        assert_eq!(problem, None);

        // And all of it where it all fits, at the one moment it was noted.
        let Bench {
            mut recorder,
            file,
            clock,
            ..
        } = start("write-large-fits.cast", u64::MAX);
        clock.store(7_000_000, Ordering::Relaxed);
        recorder.output(&vec![b'a'; 1024 * 1024]);
        assert_eq!(recorder.finish().state, State::Finished);
        let mut recording = Recording::open(&file.0).unwrap();
        assert_eq!(recording.next_time(), Some(Duration::from_secs(7)));
        assert_eq!(recording.length(), Duration::from_secs(7));
        let all = output(&vec![b'a'; 1024 * 1024]);
        assert_eq!(joined(&rest_of(&mut recording)), [all]);
    }

    #[test]
    fn a_resize_that_does_not_fit_stops_the_recording_too() {
        let limit = header_bytes() + MIN_RESIZE_BYTES + 5;
        let mut bench = start("write-full-resize.cast", limit);
        bench.recorder.resize(Size::new(1, 1));
        bench.recorder.resize(Size::new(2, 2));
        let stopped = bench.stopped();
        assert_eq!(stopped.state, State::Full);
        assert_eq!(bench.played(), (vec![Step::Resize(Size::new(1, 1))], None));
    }

    #[test]
    fn a_file_that_cannot_be_written_stops_the_recording_and_says_why() {
        // Room on the disk for one entry and a third of the next.
        let mut rigged = start_rigged("write-failed.cast", u64::MAX, false, 40, TIMEOUT);
        for _ in 0..3 {
            rigged.bench.recorder.output(b"0123456789");
        }
        let stopped = rigged.bench.stopped();
        assert_eq!(stopped.state, State::Failed("the disk is full".into()));
        rigged.wait_until_closed();

        // The terminal goes on as if nothing had happened.
        rigged.bench.recorder.output(b"more");
        rigged.bench.recorder.resize(Size::new(9, 9));
        assert_eq!(rigged.bench.recorder.status(), stopped);
        assert_eq!(rigged.bench.wakes(), 0);

        // What got to the disk plays, up to where it stops.
        let (played, problem) = rigged.bench.played();
        assert_eq!(played, [output(b"0123456789")]);
        assert_eq!(
            problem.as_deref(),
            Some("it ends in the middle of an entry")
        );
        assert_eq!(rigged.bench.recorder.finish(), stopped);
    }

    #[test]
    fn finishing_waits_for_all_that_is_queued_to_be_on_the_disk() {
        let mut rigged = start_rigged("write-queued.cast", u64::MAX, true, usize::MAX / 2, TIMEOUT);
        let header = rigged.bench.recorder.status().bytes;
        // None of this waits for the file, which takes nothing yet.
        for index in 0..5_000_u64 {
            rigged.bench.clock.store(index, Ordering::Relaxed);
            rigged.bench.recorder.output(&[b'a'; 100]);
        }
        assert_eq!(rigged.bench.recorder.status().bytes, header);

        drop(rigged.gate);
        let finished = rigged.bench.recorder.finish();
        assert_eq!(finished.state, State::Finished);
        assert_eq!(finished.bytes, header + 5_000 * (MIN_ENTRY_BYTES + 100));
        assert_eq!(
            fs::metadata(&rigged.bench.file.0).unwrap().len(),
            finished.bytes
        );
        assert!(rigged.syncs.load(Ordering::SeqCst) >= 1);
        let mut recording = Recording::open(&rigged.bench.file.0).unwrap();
        assert_eq!(rest_of(&mut recording).len(), 5_000);
        assert_eq!(recording.length(), Duration::from_micros(4_999));
    }

    #[test]
    fn finishing_gives_up_on_a_file_that_takes_too_long() {
        let wait = Duration::from_millis(20);
        let mut rigged = start_rigged("write-stuck.cast", u64::MAX, true, usize::MAX / 2, wait);
        rigged.bench.recorder.output(b"stuck");
        let finished = rigged.bench.recorder.finish();
        assert_eq!(
            finished.state,
            State::Failed("the disk took too long to take the rest of it".into())
        );

        // The file is completed all the same once it can be.
        drop(rigged.gate);
        let over = rigged.closed.recv_timeout(TIMEOUT);
        assert_eq!(over, Err(RecvTimeoutError::Disconnected));
        let mut recording = Recording::open(&rigged.bench.file.0).unwrap();
        assert_eq!(rest_of(&mut recording), [output(b"stuck")]);
    }

    #[test]
    fn a_recorder_that_is_dropped_finishes_the_file_in_the_background() {
        let mut rigged = start_rigged(
            "write-dropped.cast",
            u64::MAX,
            true,
            usize::MAX / 2,
            TIMEOUT,
        );
        for _ in 0..100 {
            rigged.bench.recorder.output(b"line\r\n");
        }
        // Half a character, which is written when the recording ends.
        rigged.bench.recorder.output(b"\xe4\xb8");
        let Rigged {
            bench,
            gate,
            syncs,
            closed,
        } = rigged;
        let Bench { recorder, file, .. } = bench;
        drop(recorder);
        drop(gate);
        assert_eq!(
            closed.recv_timeout(TIMEOUT),
            Err(RecvTimeoutError::Disconnected)
        );
        assert!(syncs.load(Ordering::SeqCst) >= 1);
        let mut recording = Recording::open(&file.0).unwrap();
        let mut all = b"line\r\n".repeat(100);
        all.extend(b"\xe4\xb8");
        assert_eq!(joined(&rest_of(&mut recording)), [output(&all)]);
        assert_eq!(recording.problem(), None);
    }

    #[test]
    fn no_more_is_queued_than_a_recording_may_hold() {
        // A file that takes nothing while a thousand pieces of output and
        // as many resizes are noted, of which some seventy each fit.
        let limit = rigged_header_bytes() + 10_000;
        let mut rigged = start_rigged("write-bound.cast", limit, true, usize::MAX / 2, TIMEOUT);
        for _ in 0..1_000 {
            rigged.bench.recorder.output(&[b'a'; 100]);
            rigged.bench.recorder.resize(Size::new(90, 30));
        }
        assert!(rigged.bench.recorder.full);
        assert!(rigged.bench.recorder.noted <= limit);

        drop(rigged.gate);
        let stopped = rigged.bench.stopped();
        assert_eq!(stopped.state, State::Full);
        assert!(stopped.bytes <= limit && stopped.bytes > limit - 200);
        let (played, problem) = rigged.bench.played();
        assert_eq!(problem, None);
        let outputs = played.iter().filter(|step| matches!(step, Step::Output(_)));
        assert_eq!(outputs.count(), 69);
    }

    /// How long the first line that `start_rigged` writes is.
    fn rigged_header_bytes() -> u64 {
        let mut header = Vec::new();
        cast::write_header(&mut header, SIZE, None);
        header.len() as u64
    }
}
