use std::cell::{Cell, RefCell};
use std::env;
use std::path::PathBuf;
use std::process;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;

use super::*;

/// A moment, and moments that are so much later.
fn at(millis: u64) -> Instant {
    static START: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
    *START.get_or_init(Instant::now) + Duration::from_millis(millis)
}

const TEN: Duration = Duration::from_millis(10);
const HUNDRED: Duration = Duration::from_millis(100);

// What to do next.

#[test]
fn with_nothing_heard_the_thread_sleeps_until_something_is() {
    assert_eq!(next(None, at(0), HUNDRED), Next::Sleep);
    assert_eq!(next(None, at(5_000), HUNDRED), Next::Sleep);
}

#[test]
fn something_just_heard_is_waited_out_for_what_is_left_of_the_quiet() {
    assert_eq!(
        next(Some(at(1_000)), at(1_000), HUNDRED),
        Next::Wait(HUNDRED)
    );
    assert_eq!(
        next(Some(at(1_000)), at(1_030), HUNDRED),
        Next::Wait(Duration::from_millis(70))
    );
    assert_eq!(
        next(Some(at(1_000)), at(1_099), HUNDRED),
        Next::Wait(Duration::from_millis(1))
    );
}

#[test]
fn a_folder_that_has_been_quiet_for_long_enough_is_looked_into() {
    assert_eq!(next(Some(at(1_000)), at(1_100), HUNDRED), Next::Look);
    assert_eq!(next(Some(at(1_000)), at(1_101), HUNDRED), Next::Look);
    assert_eq!(next(Some(at(1_000)), at(60_000), HUNDRED), Next::Look);
    // No time at all to be quiet for is to look at once.
    assert_eq!(next(Some(at(1_000)), at(1_000), Duration::ZERO), Next::Look);
}

#[test]
fn a_clock_that_is_behind_is_no_time_passed() {
    // The last change is later than now, which an instant should never be.
    assert_eq!(
        next(Some(at(2_000)), at(1_000), HUNDRED),
        Next::Wait(HUNDRED)
    );
}

#[test]
fn the_wait_never_grows_as_time_passes_and_the_look_comes_once_it_is_spent() {
    let last = at(500);
    let mut before = HUNDRED;
    for passed in 0..200 {
        match next(Some(last), at(500 + passed), HUNDRED) {
            Next::Wait(left) => {
                assert!(passed < 100, "{passed}");
                assert!(left <= before && !left.is_zero(), "{passed}");
                before = left;
            }
            Next::Look => assert!(passed >= 100, "{passed}"),
            Next::Sleep => panic!("{passed}"),
        }
    }
}

// What is done with what is heard.

/// A folder in the temporary one that is gone when the test is over.
struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Folder {
        static COUNT: AtomicUsize = AtomicUsize::new(0);
        let number = COUNT.fetch_add(1, Ordering::Relaxed);
        let folder =
            env::temp_dir().join(format!("ferterm-watch-{}-{number}-{name}", process::id()));
        fs::create_dir_all(&folder).unwrap();
        Folder(folder)
    }

    fn file(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// A thing that happens in the folder, to be done when the system would be
/// heard from.
type Act<'a> = Box<dyn FnMut() + 'a>;

/// Runs a watching of `file` as the system would drive it: `script` is what
/// the system says, in order, each with what happens in the folder before
/// it is said. A `Quiet` sleeps for as long as it is asked to, as the
/// system does. The watching stops where the script ends. Returns how
/// often `changed` was called, and what each wait was for.
fn driven(
    file: &Path,
    quiet: Duration,
    script: Vec<(Act<'_>, Event)>,
) -> (usize, Vec<Option<Duration>>) {
    let script = RefCell::new(script.into_iter());
    let asked = RefCell::new(Vec::new());
    let calls = Cell::new(0);
    let mut source = |wait: Option<Duration>| {
        asked.borrow_mut().push(wait);
        match script.borrow_mut().next() {
            Some((mut act, event)) => {
                act();
                if event == Event::Quiet {
                    // What the system would have waited for, which is a
                    // time that the file's own times can tell from.
                    thread::sleep(wait.expect("a quiet cannot be waited out without a limit"));
                }
                event
            }
            None => Event::Stop,
        }
    };
    let seen = look_at(file);
    run(&mut source, file, seen, quiet, &|| {
        calls.set(calls.get() + 1)
    });
    (calls.get(), asked.into_inner())
}

fn write<'a>(file: &'a Path, text: &str) -> Act<'a> {
    let text = text.to_owned();
    Box::new(move || fs::write(file, &text).unwrap())
}

fn nothing() -> Act<'static> {
    Box::new(|| {})
}

#[test]
fn a_save_that_is_many_changes_is_one_call_after_the_quiet() {
    let folder = Folder::new("burst");
    let file = folder.file("config.toml");
    fs::write(&file, "one").unwrap();
    let script = vec![
        (write(&file, "two, longer"), Event::Changed),
        (write(&file, "three, still longer"), Event::Changed),
        (nothing(), Event::Changed),
        (nothing(), Event::Quiet),
    ];
    let (calls, asked) = driven(&file, TEN, script);
    assert_eq!(calls, 1);
    // Asleep until the first, and then not for longer than the quiet.
    assert_eq!(asked[0], None);
    for wait in &asked[1..4] {
        let wait = wait.expect("a change is waiting to be looked into");
        assert!(!wait.is_zero() && wait <= TEN, "{wait:?}");
    }
    // After the call there is nothing to wait out: back to sleep, and the
    // script ends there.
    assert_eq!(asked.len(), 5);
    assert_eq!(asked[4], None);
}

#[test]
fn two_saves_with_the_quiet_between_are_two_calls() {
    let folder = Folder::new("two");
    let file = folder.file("config.toml");
    fs::write(&file, "one").unwrap();
    let script = vec![
        (write(&file, "two!"), Event::Changed),
        (nothing(), Event::Quiet),
        (write(&file, "three!!!"), Event::Changed),
        (nothing(), Event::Quiet),
    ];
    assert_eq!(driven(&file, TEN, script).0, 2);
}

#[test]
fn a_change_to_another_file_of_the_folder_is_no_call() {
    let folder = Folder::new("other");
    let file = folder.file("config.toml");
    fs::write(&file, "one").unwrap();
    let other = folder.file("notes.txt");
    let script = vec![
        (write(&other, "something"), Event::Changed),
        (nothing(), Event::Quiet),
        (write(&other, "something else"), Event::Changed),
        (nothing(), Event::Quiet),
    ];
    assert_eq!(driven(&file, TEN, script).0, 0);
}

#[test]
fn a_file_that_is_made_replaced_or_removed_is_a_change_each_time() {
    let folder = Folder::new("life");
    let file = folder.file("config.toml");
    let (made, removed) = (write(&file, "[font]"), || fs::remove_file(&file).unwrap());
    let replaced = || {
        // As an editor does it: another file is put in its place.
        let new = file.with_extension("new");
        fs::write(&new, "[font]\nsize = 20\n").unwrap();
        fs::rename(&new, &file).unwrap();
    };
    let script: Vec<(Act<'_>, Event)> = vec![
        (made, Event::Changed),
        (nothing(), Event::Quiet),
        (Box::new(replaced), Event::Changed),
        (nothing(), Event::Quiet),
        (Box::new(removed), Event::Changed),
        (nothing(), Event::Quiet),
    ];
    assert_eq!(driven(&file, TEN, script).0, 3);
}

#[test]
fn a_file_taken_away_and_put_back_as_it_was_in_one_save_is_no_change() {
    let folder = Folder::new("same");
    let file = folder.file("config.toml");
    fs::write(&file, "unchanged").unwrap();
    let before = fs::metadata(&file).unwrap().modified().unwrap();
    let script: Vec<(Act<'_>, Event)> = vec![
        (
            Box::new(|| {
                // The folder is touched and the file ends up as it was.
                let kept = fs::read(&file).unwrap();
                fs::remove_file(&file).unwrap();
                fs::write(&file, kept).unwrap();
                let handle = fs::File::options().write(true).open(&file).unwrap();
                handle.set_modified(before).unwrap();
            }),
            Event::Changed,
        ),
        (nothing(), Event::Quiet),
    ];
    assert_eq!(driven(&file, TEN, script).0, 0);
}

#[test]
fn what_is_still_waiting_when_the_watching_ends_is_not_looked_into() {
    let folder = Folder::new("stop");
    let file = folder.file("config.toml");
    fs::write(&file, "one").unwrap();
    let script = vec![
        (write(&file, "two, longer"), Event::Changed),
        (nothing(), Event::Stop),
    ];
    assert_eq!(driven(&file, HUNDRED, script).0, 0);
}
