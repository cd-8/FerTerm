//! What records a pane: the recording that is being made of what its
//! terminal is fed, if one is, and the recordings that were stopped and are
//! not complete yet.
//!
//! ```text
//! Terminal::advance ─► Tap::output ─┐
//! Terminal::resize ──► Tap::resize ─┴─► Recorder ─► its own thread ─► file
//! ```
//!
//! A [`Tap`] is told what the terminal was just fed, right after the
//! terminal was, and passes it on while a recording is going. While none
//! is, being told costs a look at whether one is.
//!
//! # Nothing here waits for the disk
//!
//! Noting what the terminal was fed never does: that is the recorder's own
//! promise. Finishing a recording does, for as long as two seconds on a
//! disk that is slow, so a recording that is stopped is finished on a
//! thread started for it, and how it ended is told when that is known.
//!
//! What a tap has to tell, it tells as news ([`Tap::take_news`]): how a
//! recording that was stopped ended, and that one stopped by itself, with
//! the file full or the disk failing. Whoever owns the tap is woken for
//! either, on the thread that owns it, and looks for news then.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::sync::{Arc, Mutex};
use std::thread;

use ferterm_core::{Size, Terminal};

use super::super::recordings::{self, Bytes, Recordings};
use super::Wake;
use crate::record::{Recorder, State, Status};

/// The recordings of one pane: the one being made, if any, and those that
/// are being completed.
#[derive(Default)]
pub struct Tap {
    going: Option<Going>,
    /// The recordings that were stopped and whose end is not known yet.
    stopped: Vec<Stopped>,
}

/// A recording that is being made.
struct Going {
    recorder: Recorder,
    file: PathBuf,
}

/// A recording that was stopped and is being finished on a thread of its
/// own.
struct Stopped {
    /// How the recording ended, from the moment that is known: all of it
    /// is in the file by then, or it never will be.
    outcome: Arc<Mutex<Option<Status>>>,
    /// Carries nothing, and disconnects when the thread that finishes the
    /// recording is over, or at once if there was no thread to be had.
    over: Receiver<()>,
    file: PathBuf,
}

impl Tap {
    /// True while a recording is being made.
    pub fn is_on(&self) -> bool {
        self.going.is_some()
    }

    /// How large the file of the recording being made is so far, or `None`
    /// while none is. The size is behind what has been noted by as much as
    /// the recorder's thread has not written yet, which is little.
    pub fn bytes(&self) -> Option<u64> {
        let going = self.going.as_ref()?;
        Some(going.recorder.status().bytes)
    }

    /// Starts recording what `terminal` is fed from now on, in a new file
    /// among `recordings`, and returns what to tell the user: where the
    /// file is. The recording begins with what the terminal shows.
    ///
    /// `wake` is called when there is news of the recording, and of every
    /// one after it, until the tap is dropped.
    ///
    /// # Errors
    ///
    /// Returns a line for the user if a recording is going already or the
    /// file cannot be made.
    pub fn start(
        &mut self,
        recordings: &Recordings,
        terminal: &Terminal,
        wake: &Wake,
    ) -> Result<Vec<String>, String> {
        if self.is_on() {
            return Err("this pane is being recorded already".to_owned());
        }
        let (file, mut recorder) = recordings.create(|file| {
            let wake = Arc::clone(wake);
            Recorder::start(file, terminal.size(), move || wake())
        })?;
        recorder.output(&screen_of(terminal));
        let told = recordings::told("recording to", &file);
        self.going = Some(Going { recorder, file });
        Ok(told)
    }

    /// Notes output that the terminal has just been fed.
    pub fn output(&mut self, bytes: &[u8]) {
        if let Some(going) = &mut self.going {
            going.recorder.output(bytes);
        }
    }

    /// Notes that the terminal has just been given a new size.
    pub fn resize(&mut self, size: Size) {
        if let Some(going) = &mut self.going {
            going.recorder.resize(size);
        }
    }

    /// Stops the recording that is going, if one is, without waiting for
    /// its file to be complete. How it ended is news when that is known,
    /// which `wake` is called for.
    pub fn stop(&mut self, wake: &Wake) {
        if let Some(Going { recorder, file }) = self.going.take() {
            let wake = Some(Arc::clone(wake));
            self.stopped.push(Stopped::of(recorder, file, wake));
        }
    }

    /// Adds to `news` what there is to tell the user since this was last
    /// asked, a few lines for each thing: how a recording that was stopped
    /// has ended, and that the one going has stopped by itself, which is
    /// then no longer going.
    ///
    /// Ask whenever the pane was woken. It costs next to nothing.
    pub fn take_news(&mut self, news: &mut Vec<String>) {
        let by_itself = |going: &mut Going| going.recorder.status().state != State::Recording;
        if let Some(Going { recorder, file }) = self.going.take_if(by_itself) {
            // Its thread is over, so there is nothing to finish, and
            // dropping it waits for nothing.
            news.extend(ended(&recorder.status(), &file));
        }
        self.stopped.retain(|stopped| {
            // In this order: once the thread is over, how the recording
            // ended is there if it ever will be.
            let over = stopped.over.try_recv() == Err(TryRecvError::Disconnected);
            let outcome = stopped.outcome.lock();
            match (outcome.ok().and_then(|mut known| known.take()), over) {
                (Some(status), _) => news.extend(ended(&status, &stopped.file)),
                (None, false) => return true,
                // Nobody finished it. It was completed all the same, as
                // far as anyone can tell.
                (None, true) => news.extend(recordings::told("recording stopped:", &stopped.file)),
            }
            false
        });
    }

    /// Ends the tap with its pane: stops the recording that is going, if
    /// one is, without waiting for anything.
    ///
    /// Returns what to tell the user of that, where the file is, and a
    /// receiver for every recording that is not complete yet. Each carries
    /// nothing and disconnects when its recording is complete: wait for
    /// that before the process exits, or the end of the recording may be
    /// lost.
    pub fn end(mut self) -> (Vec<String>, Vec<Receiver<()>>) {
        let mut told = Vec::new();
        if let Some(Going { recorder, file }) = self.going.take() {
            told = recordings::told("the pane that closed was being recorded:", &file);
            self.stopped.push(Stopped::of(recorder, file, None));
        }
        let over = self.stopped.into_iter().map(|stopped| stopped.over);
        (told, over.collect())
    }
}

impl Stopped {
    /// Finishes the recording of `recorder`, which goes to `file`, on a
    /// thread of its own, and calls `then` on that thread, if there is
    /// anyone to wake, when how it ended is there to be had.
    fn of(recorder: Recorder, file: PathBuf, then: Option<Wake>) -> Stopped {
        let (finishing, over) = mpsc::channel::<()>();
        let outcome = Arc::new(Mutex::new(None));
        let known = Arc::clone(&outcome);
        let finish = move || {
            let status = recorder.finish();
            if let Ok(mut known) = known.lock() {
                *known = Some(status);
            }
            if let Some(wake) = then {
                wake();
            }
            // Given up last of all: whoever waits for the recording to be
            // complete is waiting for this.
            drop(finishing);
        };
        // Without a thread the recorder is dropped here, with all else
        // that `finish` holds. That finishes the recording too, in the
        // background, and nobody is told how it went.
        let _ = thread::Builder::new()
            .name("record-finish".into())
            .spawn(finish);
        Stopped {
            outcome,
            over,
            file,
        }
    }
}

/// What a recording of `terminal` begins with: output that puts on a blank
/// terminal what this one shows, so that a recording started in the middle
/// of a session plays from the screen as it was, and not from a blank one.
///
/// Nothing yet. That output is the core's to give, and until it does, a
/// recording begins with what the terminal is fed next.
fn screen_of(terminal: &Terminal) -> Vec<u8> {
    let _ = terminal;
    Vec::new()
}

/// What to tell the user of a recording to `file` that ended as `status`
/// says.
fn ended(status: &Status, file: &Path) -> Vec<String> {
    let size = Bytes(status.bytes);
    match &status.state {
        // `Recording` is not an end, and nothing asks about it here.
        State::Recording | State::Finished => {
            recordings::told(format_args!("recorded {size}:"), file)
        }
        // The file ends with the last entry that fitted whole, so a little
        // short of the largest that a recording gets.
        State::Full => recordings::told(
            format_args!("recording stopped, the file is full with {size}:"),
            file,
        ),
        State::Failed(why) => {
            let mut lines = vec![format!("recording stopped: {why}")];
            lines.extend(recordings::told("what was recorded until then is in", file));
            lines
        }
    }
}

#[cfg(test)]
pub(super) mod tests {
    use std::sync::mpsc::RecvTimeoutError::Disconnected;
    use std::sync::mpsc::Sender;
    use std::time::Duration;

    use super::super::super::recordings::tests::TempDir;
    use super::super::tests::TIMEOUT;
    use super::*;
    use crate::record::{Player, Recording};

    /// A wake that says so on a channel.
    pub fn wake() -> (Wake, Receiver<()>) {
        let (sender, woken): (Sender<()>, _) = mpsc::channel();
        let wake = move || {
            // The test may be over by the time a recording is.
            let _ = sender.send(());
        };
        (Arc::new(wake), woken)
    }

    /// Waits to be woken and returns the news there is then.
    fn news_after_wake(tap: &mut Tap, woken: &Receiver<()>) -> Vec<String> {
        woken
            .recv_timeout(TIMEOUT)
            .expect("timed out waiting for news of a recording");
        let mut news = Vec::new();
        tap.take_news(&mut news);
        news
    }

    fn no_news(tap: &mut Tap) -> bool {
        let mut news = Vec::new();
        tap.take_news(&mut news);
        news.is_empty()
    }

    /// The rows that a terminal shows after it was fed all of the
    /// recording in `file`, which is checked to have nothing wrong with
    /// it, and the size the terminal has then.
    pub fn played(file: &Path) -> (Vec<String>, Size) {
        let recording = Recording::open(file).unwrap();
        assert_eq!(recording.problem(), None);
        let mut player = Player::new(recording, 100);
        while player.due_in().is_some() {
            player.advance(Duration::from_secs(3600));
        }
        let terminal = player.terminal();
        let text = |row| -> String { terminal.row(row).iter().map(|cell| cell.ch).collect() };
        let rows = (0..terminal.size().rows).map(|row| text(row).trim_end().to_owned());
        (rows.collect(), terminal.size())
    }

    /// Makes every write to `file` fail from now on, until what is
    /// returned is dropped: another handle locks all of the file, which is
    /// as near as a test gets to a disk that fails.
    #[cfg(windows)]
    pub fn fail_writes_to(file: &Path) -> std::fs::File {
        use std::os::windows::io::AsRawHandle;
        use windows_sys::Win32::Storage::FileSystem::{LOCKFILE_EXCLUSIVE_LOCK, LockFileEx};
        use windows_sys::Win32::System::IO::OVERLAPPED;

        let reader = std::fs::File::open(file).unwrap();
        // SAFETY: the handle is that of a file that is open, and the
        // structure is zeroed, which is the offset zero that the lock
        // starts at.
        let locked = unsafe {
            let mut from_the_start: OVERLAPPED = std::mem::zeroed();
            let all = u32::MAX;
            LockFileEx(
                reader.as_raw_handle(),
                LOCKFILE_EXCLUSIVE_LOCK,
                0,
                all,
                all,
                &mut from_the_start,
            )
        };
        assert_ne!(locked, 0, "the file could not be locked");
        reader
    }

    #[test]
    fn a_tap_that_is_off_takes_what_it_is_told_and_has_nothing_to_tell() {
        let (wake, woken) = wake();
        let mut tap = Tap::default();
        assert!(!tap.is_on());
        assert_eq!(tap.bytes(), None);
        tap.output(b"unrecorded");
        tap.resize(Size::new(10, 2));
        tap.stop(&wake);
        assert!(no_news(&mut tap));
        assert!(woken.try_recv().is_err());
        let (told, unfinished) = tap.end();
        assert!(told.is_empty() && unfinished.is_empty());
    }

    #[test]
    fn what_is_noted_between_start_and_stop_is_in_the_file() {
        let dir = TempDir::missing("tap");
        let (wake, woken) = wake();
        let mut tap = Tap::default();
        let mut terminal = Terminal::new(Size::new(20, 3));
        tap.output(b"before ");

        let told = tap.start(&dir.recordings(), &terminal, &wake).unwrap();
        let [name] = &dir.names()[..] else {
            panic!("{:?}", dir.names());
        };
        assert_eq!(
            told,
            [
                format!("recording to {name}"),
                format!("in {}", dir.0.display())
            ]
        );
        assert!(tap.is_on());
        assert!(tap.bytes().is_some_and(|bytes| bytes > 0));

        for (output, size) in [("one\r\n", None), ("two", Some(Size::new(30, 4)))] {
            terminal.advance(output.as_bytes());
            tap.output(output.as_bytes());
            if let Some(size) = size {
                terminal.resize(size);
                tap.resize(size);
            }
        }
        // A second one is not started over the first.
        let refused = tap.start(&dir.recordings(), &terminal, &wake);
        assert_eq!(refused.unwrap_err(), "this pane is being recorded already");
        assert_eq!(dir.names().len(), 1);
        assert!(no_news(&mut tap));

        tap.stop(&wake);
        assert!(!tap.is_on());
        assert_eq!(tap.bytes(), None);
        tap.output(b" after");
        let news = news_after_wake(&mut tap, &woken);
        assert_eq!(
            news,
            [
                format!("recorded 1 KB: {name}"),
                format!("in {}", dir.0.display())
            ]
        );
        assert!(no_news(&mut tap));

        let (rows, size) = played(&dir.0.join(name));
        assert_eq!(rows, ["one", "two", "", ""]);
        assert_eq!(size, Size::new(30, 4));
    }

    #[test]
    fn a_recording_that_cannot_be_started_says_why_and_leaves_the_tap_off() {
        let (wake, _woken) = wake();
        let mut tap = Tap::default();
        let terminal = Terminal::new(Size::new(20, 3));
        let nowhere = Recordings::new(None);
        let why = tap.start(&nowhere, &terminal, &wake).unwrap_err();
        assert!(
            why.starts_with("there is no folder for recordings"),
            "{why}"
        );
        assert!(!tap.is_on());
    }

    #[test]
    fn a_tap_that_ends_while_it_records_leaves_a_whole_recording() {
        let dir = TempDir::missing("tap-end");
        let (wake, _woken) = wake();
        let mut tap = Tap::default();
        let terminal = Terminal::new(Size::new(20, 3));
        tap.start(&dir.recordings(), &terminal, &wake).unwrap();
        tap.output(b"kept to the end");
        let name = dir.names().remove(0);

        let (told, unfinished) = tap.end();
        assert_eq!(
            told,
            [
                format!("the pane that closed was being recorded: {name}"),
                format!("in {}", dir.0.display())
            ]
        );
        // What there is to wait for is over when the recording is whole.
        let [over] = &unfinished[..] else {
            panic!("{} recordings to wait for", unfinished.len());
        };
        assert_eq!(over.recv_timeout(TIMEOUT), Err(Disconnected));
        assert_eq!(played(&dir.0.join(name)).0[0], "kept to the end");
    }

    #[test]
    fn a_recording_that_is_being_finished_is_waited_for_when_the_tap_ends() {
        let dir = TempDir::missing("tap-stopped");
        let (wake, woken) = wake();
        let mut tap = Tap::default();
        let terminal = Terminal::new(Size::new(20, 3));
        tap.start(&dir.recordings(), &terminal, &wake).unwrap();
        tap.stop(&wake);
        // Another is started while that one is finished, and stopped too.
        tap.start(&dir.recordings(), &terminal, &wake).unwrap();
        tap.output(b"second");
        tap.stop(&wake);
        let (told, unfinished) = tap.end();
        // Neither was going when the tap ended.
        assert_eq!(told, [] as [&str; 0]);
        assert_eq!(unfinished.len(), 2);
        for over in &unfinished {
            assert_eq!(over.recv_timeout(TIMEOUT), Err(Disconnected));
        }
        // Each woke its owner for how it ended, which nobody asked about.
        assert_eq!(woken.iter().take(2).count(), 2);
        for name in dir.names() {
            played(&dir.0.join(name));
        }
        assert_eq!(dir.names().len(), 2);
    }

    #[test]
    fn a_recording_that_nobody_could_finish_is_told_of_all_the_same() {
        let dir = TempDir::missing("tap-unfinished");
        let file = dir.0.join("left.cast");
        // As it is left when there is no thread to finish it on: nothing
        // will ever say how it ended.
        let (finishing, over) = mpsc::channel::<()>();
        let mut tap = Tap::default();
        tap.stopped.push(Stopped {
            outcome: Arc::default(),
            over,
            file,
        });
        assert!(no_news(&mut tap));
        drop(finishing);
        let mut news = Vec::new();
        tap.take_news(&mut news);
        assert_eq!(
            news,
            [
                "recording stopped: left.cast".to_owned(),
                format!("in {}", dir.0.display())
            ]
        );
        assert!(no_news(&mut tap));
    }

    /// The file as large as a recording gets: the recorder stops by itself,
    /// which is found out on being woken, with nothing asked meanwhile.
    #[test]
    fn a_recording_that_fills_its_file_stops_and_says_so() {
        let dir = TempDir::missing("tap-full");
        let (wake, woken) = wake();
        let mut tap = Tap::default();
        let terminal = Terminal::new(Size::new(20, 3));
        tap.start(&dir.recordings(), &terminal, &wake).unwrap();
        let name = dir.names().remove(0);

        // More than fits, in pieces the size of a pane's.
        let piece = vec![b'x'; 16 * 1024];
        for _ in 0..(65 * 1024 * 1024 / piece.len()) {
            tap.output(&piece);
        }
        let news = news_after_wake(&mut tap, &woken);
        // All but the last piece or two of 64 MiB.
        let size = std::fs::metadata(dir.0.join(&name)).unwrap().len();
        assert!(size <= 64 * 1024 * 1024, "{size}");
        assert!(size > 63 * 1024 * 1024, "{size}");
        assert_eq!(
            news,
            [
                format!(
                    "recording stopped, the file is full with {}: {name}",
                    Bytes(size)
                ),
                format!("in {}", dir.0.display())
            ]
        );
        // The recorder is gone.
        assert!(!tap.is_on());
        assert!(no_news(&mut tap));
        tap.output(&piece);
        let (told, unfinished) = tap.end();
        assert!(told.is_empty() && unfinished.is_empty());
    }

    /// A file that cannot be written any more: the recorder stops by
    /// itself, and says what the system said.
    #[cfg(windows)]
    #[test]
    fn a_recording_whose_file_fails_stops_and_says_why() {
        let dir = TempDir::missing("tap-failed");
        let (wake, woken) = wake();
        let mut tap = Tap::default();
        let terminal = Terminal::new(Size::new(20, 3));
        tap.start(&dir.recordings(), &terminal, &wake).unwrap();
        let name = dir.names().remove(0);
        let failing = fail_writes_to(&dir.0.join(&name));

        tap.output(b"never written");
        let news = news_after_wake(&mut tap, &woken);
        let [stopped, what, place] = &news[..] else {
            panic!("{news:?}");
        };
        // The reason is the system's own, in the system's language.
        assert!(stopped.starts_with("recording stopped: "), "{stopped}");
        assert!(stopped.ends_with("(os error 33)"), "{stopped}");
        assert_eq!(*what, format!("what was recorded until then is in {name}"));
        assert_eq!(*place, format!("in {}", dir.0.display()));
        assert!(!tap.is_on());
        assert!(no_news(&mut tap));
        drop(failing);
    }
}
