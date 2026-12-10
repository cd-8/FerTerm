//! Watching a file on Windows: `FindFirstChangeNotificationW` on its
//! folder, on a thread that does nothing else.
//!
//! The system signals a handle whenever something in the folder is written
//! or made, taken away or renamed, and the thread sleeps in
//! `WaitForMultipleObjects` on that handle and on an event of its own,
//! which is what ends it. Nothing but a change or the end wakes it, but for
//! the time it is waiting out the quiet after a change. No window, no timer
//! and no polling.
//!
//! The system does not say which file changed, so what [`run`] does with
//! each wake-up is to look at the file: that is in the file above.

use std::io;
use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use std::ptr;
use std::thread::{self, JoinHandle};
use std::time::Duration;

use windows_sys::Win32::Foundation::{
    CloseHandle, HANDLE, INVALID_HANDLE_VALUE, WAIT_OBJECT_0, WAIT_TIMEOUT,
};
use windows_sys::Win32::Storage::FileSystem::{
    FILE_NOTIFY_CHANGE_FILE_NAME, FILE_NOTIFY_CHANGE_LAST_WRITE, FILE_NOTIFY_CHANGE_SIZE,
    FindCloseChangeNotification, FindFirstChangeNotificationW, FindNextChangeNotification,
};
use windows_sys::Win32::System::Threading::{
    CreateEventW, INFINITE, SetEvent, WaitForMultipleObjects,
};

use super::{Event, QUIET, Source, look_at, run};

/// What the system is asked to tell of the folder: that a file is made,
/// taken away or renamed, and that one is written or changes its size.
const FILTER: u32 =
    FILE_NOTIFY_CHANGE_FILE_NAME | FILE_NOTIFY_CHANGE_SIZE | FILE_NOTIFY_CHANGE_LAST_WRITE;

/// A handle of the system that the thread of a watcher may be given.
struct Handle(HANDLE);

// SAFETY: a handle is a number that the system looks up, which any thread
// may give it. What is done to the one of an event or of a notification
// here, to wait for it and to signal it, is for any thread to do.
unsafe impl Send for Handle {}

/// What the thread waits on: the notification of the folder and the event
/// that tells it to end. The notification is closed when this is dropped;
/// the event belongs to the [`Watcher`].
struct Notifications {
    change: Handle,
    stop: Handle,
}

impl Source for Notifications {
    fn wait(&mut self, quiet: Option<Duration>) -> Event {
        let handles = [self.change.0, self.stop.0];
        // A limit that is less than a millisecond is a millisecond. One
        // that is as long as the system can count is not a limit.
        let limit = quiet.map_or(INFINITE, |quiet| {
            let millis = quiet.as_millis().max(1);
            u32::try_from(millis).map_or(INFINITE - 1, |millis| millis.min(INFINITE - 1))
        });
        // SAFETY: both handles are open for as long as `self` is: the
        // notification is closed with it, and the event is closed only
        // after the thread that has this has ended.
        let woken = unsafe { WaitForMultipleObjects(2, handles.as_ptr(), 0, limit) };
        match woken {
            WAIT_OBJECT_0 => {
                // SAFETY: the notification is open, as above. Asking for the
                // next change is what has it signal again.
                if unsafe { FindNextChangeNotification(self.change.0) } == 0 {
                    // The folder is gone, or the system fails: there is
                    // nothing left that could be heard.
                    Event::Stop
                } else {
                    Event::Changed
                }
            }
            WAIT_TIMEOUT => Event::Quiet,
            // The event that ends it, and a failure, which there is nothing
            // to do about but end too.
            _ => Event::Stop,
        }
    }
}

impl Drop for Notifications {
    fn drop(&mut self) {
        // SAFETY: the notification is open and nothing else closes it.
        unsafe {
            FindCloseChangeNotification(self.change.0);
        }
    }
}

/// A file that is watched, and the thread that does it. The watching goes
/// on until this is dropped, which ends the thread and waits for it.
pub struct Watcher {
    thread: Option<JoinHandle<()>>,
    /// The event that ends the thread when it is signalled.
    stop: Handle,
}

/// Starts watching `file` and calls `changed` each time it is saved, on a
/// thread of its own. Returns when the system has begun to tell of the
/// folder, so that a save after this is not missed.
///
/// # Errors
///
/// Fails if the folder of the file cannot be watched: it is not there,
/// or is not one that the user may look at, or the system has no more
/// handles or threads to give.
pub fn watch(file: &Path, changed: impl Fn() + Send + 'static) -> io::Result<Watcher> {
    let folder = file
        .parent()
        .filter(|folder| !folder.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let name: Vec<u16> = folder.as_os_str().encode_wide().chain([0]).collect();
    // SAFETY: the name ends in a NUL and lives until the call returns. The
    // folder's own files are watched and none below them.
    let change = unsafe { FindFirstChangeNotificationW(name.as_ptr(), 0, FILTER) };
    if change.is_null() || change == INVALID_HANDLE_VALUE {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: no security attributes and no name. The event is reset by
    // hand, so that once it is signalled it stays so for the thread to see.
    let stop = unsafe { CreateEventW(ptr::null(), 1, 0, ptr::null()) };
    if stop.is_null() {
        let error = io::Error::last_os_error();
        // SAFETY: the notification is open and nothing else has it.
        unsafe { FindCloseChangeNotification(change) };
        return Err(error);
    }
    let mut source = Notifications {
        change: Handle(change),
        stop: Handle(stop),
    };
    // After the system has begun to tell, and before this returns: a save
    // that is made once it has returned is one that is told, and not taken
    // for how the file was.
    let seen = look_at(file);
    let file = file.to_path_buf();
    let started = thread::Builder::new()
        .name("config-watch".into())
        .spawn(move || run(&mut source, &file, seen, QUIET, &changed));
    match started {
        Ok(thread) => Ok(Watcher {
            thread: Some(thread),
            stop: Handle(stop),
        }),
        Err(error) => {
            // The notification went with the source that was not run.
            // SAFETY: the event is open and nothing else has it.
            unsafe { CloseHandle(stop) };
            Err(error)
        }
    }
}

impl Drop for Watcher {
    fn drop(&mut self) {
        // SAFETY: the event is open: only this closes it, below, and only
        // after the thread that waits on it has ended.
        unsafe {
            SetEvent(self.stop.0);
        }
        if let Some(thread) = self.thread.take() {
            // The function it called may have panicked, which is no news
            // by now.
            let _ = thread.join();
        }
        // SAFETY: as above, the thread is gone.
        unsafe {
            CloseHandle(self.stop.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::mpsc;
    use std::time::{Duration, Instant};
    use std::{env, process};

    use super::*;

    /// How long a change is waited for: much longer than the system takes.
    const LONG: Duration = Duration::from_secs(10);

    /// How long it is waited for something that should not come, which is
    /// more than the quiet and a good deal of what the system takes.
    const SHORT: Duration = Duration::from_millis(500);

    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Folder {
            static COUNT: AtomicUsize = AtomicUsize::new(0);
            let number = COUNT.fetch_add(1, Ordering::Relaxed);
            let folder = env::temp_dir().join(format!(
                "ferterm-watching-{}-{number}-{name}",
                process::id()
            ));
            fs::create_dir_all(&folder).unwrap();
            Folder(folder)
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    /// Watches `file`, and has what is told arrive on a channel.
    fn watched(file: &Path) -> (Watcher, mpsc::Receiver<()>) {
        let (sender, told) = mpsc::channel();
        let watcher = watch(file, move || {
            let _ = sender.send(());
        })
        .unwrap();
        (watcher, told)
    }

    #[test]
    fn a_save_of_the_file_is_told_once() {
        let folder = Folder::new("save");
        let file = folder.0.join("config.toml");
        fs::write(&file, "one").unwrap();
        let (watcher, told) = watched(&file);

        // Several writes of one save.
        for text in ["two", "three", "four, which is longer"] {
            fs::write(&file, text).unwrap();
        }
        told.recv_timeout(LONG).expect("the save was not told");
        assert!(told.recv_timeout(SHORT).is_err(), "told twice");

        // A save later is another.
        fs::write(&file, "five, which is longer still").unwrap();
        told.recv_timeout(LONG)
            .expect("the second save was not told");
        drop(watcher);
    }

    #[test]
    fn a_file_that_is_replaced_by_another_or_made_is_told_too() {
        let folder = Folder::new("replace");
        let file = folder.0.join("config.toml");
        let (watcher, told) = watched(&file);

        fs::write(&file, "made").unwrap();
        told.recv_timeout(LONG).expect("the making was not told");

        let new = folder.0.join("config.toml.new");
        fs::write(&new, "put in its place, longer").unwrap();
        fs::rename(&new, &file).unwrap();
        told.recv_timeout(LONG).expect("the replacing was not told");

        fs::remove_file(&file).unwrap();
        told.recv_timeout(LONG).expect("the removing was not told");
        drop(watcher);
    }

    #[test]
    fn what_happens_to_other_files_of_the_folder_is_not_told() {
        let folder = Folder::new("others");
        let file = folder.0.join("config.toml");
        fs::write(&file, "one").unwrap();
        let (watcher, told) = watched(&file);
        let other = folder.0.join("notes.txt");
        fs::write(&other, "something").unwrap();
        fs::write(&other, "something else").unwrap();
        fs::remove_file(&other).unwrap();
        assert!(told.recv_timeout(SHORT).is_err());
        drop(watcher);
    }

    #[test]
    fn a_watching_ends_at_once_and_tells_nothing_after_that() {
        let folder = Folder::new("end");
        let file = folder.0.join("config.toml");
        let (watcher, told) = watched(&file);
        let started = Instant::now();
        drop(watcher);
        assert!(started.elapsed() < Duration::from_secs(2));
        fs::write(&file, "too late").unwrap();
        assert!(told.recv_timeout(SHORT).is_err());
        // The sender went with the thread.
        assert_eq!(told.try_recv(), Err(mpsc::TryRecvError::Disconnected));
    }

    #[test]
    fn a_watching_that_is_ended_while_a_change_waits_is_over_without_waiting_for_it() {
        let folder = Folder::new("end-pending");
        let file = folder.0.join("config.toml");
        let (watcher, _told) = watched(&file);
        fs::write(&file, "a save").unwrap();
        let started = Instant::now();
        drop(watcher);
        assert!(started.elapsed() < Duration::from_secs(2));
    }

    #[test]
    fn a_folder_that_is_not_there_cannot_be_watched() {
        let folder = Folder::new("missing");
        let file = folder.0.join("no-such-folder").join("config.toml");
        let error = watch(&file, || {})
            .err()
            .expect("a folder that is not there");
        assert_eq!(error.kind(), io::ErrorKind::NotFound);
    }

    #[test]
    fn a_file_without_a_folder_in_its_name_is_watched_where_the_program_is() {
        // Only that it can be started and ended: the folder is the current.
        let watcher = watch(Path::new("ferterm-no-such-config-file.toml"), || {}).unwrap();
        drop(watcher);
    }

    #[test]
    fn many_watchers_come_and_go_without_leaving_threads_or_handles() {
        let folder = Folder::new("many");
        let file = folder.0.join("config.toml");
        for _ in 0..200 {
            drop(watch(&file, || {}).unwrap());
        }
    }
}
