//! The folder recordings are kept in: what a new recording is called there,
//! which recordings it holds to play, and how a recording is told of to the
//! user.
//!
//! Nothing here knows what is in a recording. A new one is started by
//! whoever asks for its file, and one that is listed is opened by whoever
//! plays it.
//!
//! # What a recording is called
//!
//! After the moment it was started:
//!
//! ```text
//! 2026-10-11T14-03-22Z.cast
//! 2026-10-11T14-03-22Z_02.cast    the second one started in that second
//! ```
//!
//! The time is UTC, which the `Z` says. So the names sort by time wherever
//! and whenever they were made: local time would put the recordings of the
//! hour that is gone through twice in autumn among each other. The price is
//! that the name is not what the clock on the wall said. What is shown of a
//! recording to choose it by is how long ago it was made, which is.
//!
//! The date is worked out here from the seconds since 1970. It takes a
//! dozen lines, and the alternative is a crate.
//!
//! No name is given twice, also not to two recordings started at once: a
//! name is taken by making its file, which fails if the file is there.

use std::fmt::{self, Write as _};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// What the name of a recording ends in, as the files of asciinema do, whose
/// format a recording has.
const EXTENSION: &str = "cast";

/// How many recordings can be started within one second.
const MOST_IN_A_SECOND: u32 = 99;

/// The folder recordings are kept in.
pub struct Recordings {
    /// `None` if there is no such folder to be had.
    dir: Option<PathBuf>,
}

/// A recording that is there to play.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    pub file: PathBuf,
    /// The name of the file.
    pub name: String,
    /// How large it is and how long ago it was last written to, in a few
    /// words.
    pub about: String,
}

impl Recordings {
    /// The recordings of the folder `dir`, which need not be there: it is
    /// made when the first recording is. With `None` there is no folder:
    /// nothing can be recorded then, and nothing is listed.
    pub fn new(dir: Option<PathBuf>) -> Recordings {
        Recordings { dir }
    }

    /// Starts a recording in a new file of the folder, named after this
    /// moment, and returns the file's path with what `start` made of it.
    ///
    /// `start` is what starts the recording: it is given the path, and must
    /// fail with `AlreadyExists` if there is a file there, without having
    /// touched it. It is then given another.
    ///
    /// # Errors
    ///
    /// Returns a line for the user if there is no folder and none can be
    /// made, or `start` fails for another reason.
    pub fn create<T>(
        &self,
        start: impl FnMut(&Path) -> io::Result<T>,
    ) -> Result<(PathBuf, T), String> {
        self.create_at(SystemTime::now(), start)
    }

    /// As [`Recordings::create`], for a recording started at `now`.
    fn create_at<T>(
        &self,
        now: SystemTime,
        mut start: impl FnMut(&Path) -> io::Result<T>,
    ) -> Result<(PathBuf, T), String> {
        let dir = self.dir()?;
        let cannot = |what: &Path, error: io::Error| {
            let what = what.display();
            format!("cannot record to {what}: {error}")
        };
        fs::create_dir_all(dir).map_err(|error| cannot(dir, error))?;
        // A clock set to before 1970 is the start of 1970 here.
        let since_1970 = now.duration_since(UNIX_EPOCH).unwrap_or_default();
        for earlier in 0..MOST_IN_A_SECOND {
            let file = dir.join(file_name(since_1970.as_secs(), earlier));
            match start(&file) {
                Ok(started) => return Ok((file, started)),
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
                Err(error) => return Err(cannot(&file, error)),
            }
        }
        Err(format!(
            "cannot record to {}: too many recordings were started this second",
            dir.display()
        ))
    }

    /// The recordings in the folder, the one last written to first: the
    /// files in it whose names end in `.cast`. There is at least one.
    ///
    /// # Errors
    ///
    /// Returns a line for the user that says why there is nothing to choose
    /// from: no folder, one that cannot be read, or no recording in it.
    pub fn list(&self) -> Result<Vec<Found>, String> {
        self.list_at(SystemTime::now())
    }

    /// As [`Recordings::list`], with the ages of the recordings told as of
    /// `now`.
    fn list_at(&self, now: SystemTime) -> Result<Vec<Found>, String> {
        let dir = self.dir()?;
        let none = || format!("there are no recordings in {}", dir.display());
        let entries = match fs::read_dir(dir) {
            Ok(entries) => entries,
            // It is made with the first recording.
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Err(none()),
            Err(error) => {
                let dir = dir.display();
                return Err(format!("cannot list the recordings in {dir}: {error}"));
            }
        };
        // With each, what the list is ordered by. An entry that cannot be
        // looked at is left out, as one that left meanwhile is.
        let mut found = Vec::new();
        for entry in entries.flatten() {
            let file = entry.path();
            let is_cast = |extension| EXTENSION.eq_ignore_ascii_case(extension);
            let named_so = file.extension().and_then(|end| end.to_str());
            if !named_so.is_some_and(is_cast) {
                continue;
            }
            let Some(about) = entry.metadata().ok().filter(fs::Metadata::is_file) else {
                continue;
            };
            let written = about.modified().unwrap_or(UNIX_EPOCH);
            let age = now.duration_since(written).unwrap_or_default();
            let recording = Found {
                name: entry.file_name().to_string_lossy().into_owned(),
                about: format!("{}, {} ago", Bytes(about.len()), Age(age)),
                file,
            };
            found.push((written, recording));
        }
        // Of two written to at the same moment, the one named later. No
        // two are named alike, so no two are in the same place in that
        // order, and the sort need not be one that keeps equals in theirs.
        found.sort_unstable_by(|(written, one), (other_written, other)| {
            let by_time = other_written.cmp(written);
            by_time.then_with(|| other.name.cmp(&one.name))
        });
        if found.is_empty() {
            return Err(none());
        }
        Ok(found.into_iter().map(|(_, recording)| recording).collect())
    }

    /// The folder, or a line for the user that says there is none.
    fn dir(&self) -> Result<&Path, String> {
        let none = "there is no folder for recordings: name one in the config file, as \
                    directory under [recordings]";
        self.dir.as_deref().ok_or_else(|| none.to_owned())
    }
}

/// What is told to the user of the recording in `file`, in two lines: what
/// is said of it, with the name of the file after it, and then the folder
/// the file is in. A path is longer than a line of most windows, and the
/// name is the end of it.
pub fn told(what: impl fmt::Display, file: &Path) -> Vec<String> {
    let name = file.file_name().unwrap_or(file.as_os_str());
    let mut lines = vec![format!("{what} {}", name.to_string_lossy())];
    let dir = file.parent().filter(|dir| !dir.as_os_str().is_empty());
    if let Some(dir) = dir {
        lines.push(format!("in {}", dir.display()));
    }
    lines
}

/// The size of a file as it is said to the user: in whole KB up to a
/// megabyte, of which there is always at least one, and in MB and tenths of
/// one from there. As on the rest of this platform's screens, a KB is 1024
/// bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Bytes(pub u64);

impl fmt::Display for Bytes {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        const KB: u64 = 1024;
        const MB: u64 = KB * KB;
        let Bytes(bytes) = *self;
        if bytes < MB {
            return write!(f, "{} KB", bytes.div_ceil(KB).max(1));
        }
        // In whole numbers: the code that writes fractions is large.
        let tenths = bytes.saturating_mul(10) / MB;
        write!(f, "{}.{} MB", tenths / 10, tenths % 10)
    }
}

/// How long ago something was, as it is said to the user: in the largest
/// of seconds, minutes, hours and days that it is one or more of.
struct Age(Duration);

impl fmt::Display for Age {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let seconds = self.0.as_secs();
        match seconds {
            0..60 => write!(f, "{seconds} s"),
            60..3600 => write!(f, "{} min", seconds / 60),
            3600..86_400 => write!(f, "{} h", seconds / 3600),
            _ => write!(f, "{} d", seconds / 86_400),
        }
    }
}

/// The name of the file of a recording started `seconds` after the start of
/// 1970, when `earlier` other recordings have been started in that second.
fn file_name(seconds: u64, earlier: u32) -> String {
    const DAY: u64 = 24 * 60 * 60;
    let (year, month, day) = date(seconds / DAY);
    let (hour, minute, second) = (seconds % DAY / 3600, seconds % 3600 / 60, seconds % 60);
    let mut name = format!("{year:04}-{month:02}-{day:02}T{hour:02}-{minute:02}-{second:02}Z");
    if earlier > 0 {
        // After the one without a number wherever names are sorted, as `_`
        // comes after the `.` that follows the `Z` there.
        let _ = write!(name, "_{:02}", earlier + 1);
    }
    name.push('.');
    name.push_str(EXTENSION);
    name
}

/// The year, the month and the day of the month, the last two from 1, of
/// the day that is `days` days after 1 January 1970.
pub(super) fn date(days: u64) -> (u64, u64, u64) {
    // The calendar repeats every 400 years, which are 146,097 days. The
    // days are counted from 1 March of the year 0, so that the day a leap
    // year adds is the last of its year and the months before it all have
    // the lengths they always have.
    const TO_1970: u64 = 719_468;
    const FOUR_CENTURIES: u64 = 146_097;
    let days = days + TO_1970;
    let (era, day) = (days / FOUR_CENTURIES, days % FOUR_CENTURIES);
    // Less the leap days that have gone by, the days are years of 365.
    let year = (day - day / 1460 + day / 36_524 - day / 146_096) / 365;
    let day = day - (365 * year + year / 4 - year / 100);
    // The months from March on are 31 and 30 days long by turns, with a
    // step in August: 153 days to every five of them.
    let month = (5 * day + 2) / 153;
    let day = day - (153 * month + 2) / 5 + 1;
    // Back to years that start in January.
    let (month, next_year) = if month < 10 {
        (month + 3, 0)
    } else {
        (month - 9, 1)
    };
    (era * 400 + year + next_year, month, day)
}

#[cfg(test)]
pub(super) mod tests {
    use std::fs::File;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::{env, process};

    use super::*;

    /// A folder in the temporary folder that is gone, with all that is in
    /// it, when the test is over.
    pub struct TempDir(pub PathBuf);

    impl TempDir {
        /// A folder that nothing else uses and that is not there yet: not
        /// another call, whatever its `name`, and not another run of the
        /// tests. The name is for whoever finds such a folder left behind.
        pub fn missing(name: &str) -> TempDir {
            static COUNT: AtomicUsize = AtomicUsize::new(0);
            let number = COUNT.fetch_add(1, Ordering::Relaxed);
            let dir = format!("ferterm-recordings-{}-{number}-{name}", process::id());
            TempDir(env::temp_dir().join(dir))
        }

        /// The recordings of this folder.
        pub fn recordings(&self) -> Recordings {
            Recordings::new(Some(self.0.clone()))
        }

        /// Puts a file called `name` that holds `text` in the folder, made
        /// if it is not there, and returns the file's path.
        pub fn write(&self, name: &str, text: &str) -> PathBuf {
            fs::create_dir_all(&self.0).unwrap();
            let file = self.0.join(name);
            fs::write(&file, text).unwrap();
            file
        }

        /// The names of the files in the folder, sorted.
        pub fn names(&self) -> Vec<String> {
            let entries = fs::read_dir(&self.0).unwrap();
            let name = |entry: fs::DirEntry| entry.file_name().to_string_lossy().into_owned();
            let mut names: Vec<String> = entries.map(|entry| name(entry.unwrap())).collect();
            names.sort();
            names
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            // It may never have been made.
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn at(seconds: u64) -> SystemTime {
        UNIX_EPOCH + Duration::from_secs(seconds)
    }

    /// What starts a recording for these tests: makes the file, as a
    /// recorder does, and nothing more.
    fn make(file: &Path) -> io::Result<()> {
        File::create_new(file).map(drop)
    }

    #[test]
    fn a_recording_is_named_after_the_moment_it_was_started_in_utc() {
        for (seconds, name) in [
            (0, "1970-01-01T00-00-00Z.cast"),
            (1_760_000_000, "2025-10-09T08-53-20Z.cast"),
            (1_791_727_402, "2026-10-11T14-03-22Z.cast"),
            // The days around the one a leap year adds, where there is one.
            (68_255_999, "1972-02-29T23-59-59Z.cast"),
            (951_782_400, "2000-02-29T00-00-00Z.cast"),
            (951_868_800, "2000-03-01T00-00-00Z.cast"),
            (1_077_926_400, "2004-02-28T00-00-00Z.cast"),
            (1_078_012_800, "2004-02-29T00-00-00Z.cast"),
            (1_709_251_199, "2024-02-29T23-59-59Z.cast"),
            (1_709_251_200, "2024-03-01T00-00-00Z.cast"),
            (4_107_456_000, "2100-02-28T00-00-00Z.cast"),
            (4_107_542_400, "2100-03-01T00-00-00Z.cast"),
            (253_402_300_799, "9999-12-31T23-59-59Z.cast"),
        ] {
            assert_eq!(file_name(seconds, 0), name);
        }
    }

    /// Every day from 1970 to past 2400, which takes in a year that is a
    /// leap year for being a multiple of 400 and three that are not for
    /// being one of 100: each is the day after the one before.
    #[test]
    fn the_dates_follow_each_other_as_the_days_of_the_calendar_do() {
        let leap = |year: u64| {
            year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400))
        };
        let length = |year: u64, month: u64| match month {
            4 | 6 | 9 | 11 => 30,
            2 if leap(year) => 29,
            2 => 28,
            _ => 31,
        };
        let (mut year, mut month, mut day) = (1970, 1, 1);
        for days in 0..160_000 {
            assert_eq!(date(days), (year, month, day), "day {days}");
            day += 1;
            if day > length(year, month) {
                (month, day) = (month + 1, 1);
            }
            if month > 12 {
                (year, month) = (year + 1, 1);
            }
        }
        assert!(year > 2400, "{year}");
    }

    #[test]
    fn the_names_sort_by_the_time_they_were_given() {
        // Seconds, minutes, hours, days, months and years apart, and
        // several of one second.
        let moments = [
            (1_791_727_402, 0),
            (1_791_727_402, 1),
            (1_791_727_402, 2),
            (1_791_727_402, 9),
            (1_791_727_402, 10),
            (1_791_727_402, 98),
            (1_791_727_403, 0),
            (1_791_727_460, 0),
            (1_791_731_000, 0),
            (1_791_820_000, 0),
            (1_794_500_000, 0),
            (1_830_000_000, 0),
        ];
        let names: Vec<String> = moments
            .iter()
            .map(|&(seconds, earlier)| file_name(seconds, earlier))
            .collect();
        let mut sorted = names.clone();
        sorted.sort();
        assert_eq!(names, sorted);
        assert_eq!(names[1], "2026-10-11T14-03-22Z_02.cast");
        assert_eq!(names[5], "2026-10-11T14-03-22Z_99.cast");
    }

    #[test]
    fn a_new_recording_makes_the_folder_and_takes_a_name_of_its_own() {
        let dir = TempDir::missing("create");
        let nested = Recordings::new(Some(dir.0.join("not").join("there yet")));
        let now = at(1_791_727_402);
        let (first, ()) = nested.create_at(now, make).unwrap();
        assert_eq!(
            first,
            dir.0
                .join("not")
                .join("there yet")
                .join("2026-10-11T14-03-22Z.cast")
        );
        assert!(first.is_file());

        // In the same second, each with the files of the others in its way.
        let (second, ()) = nested.create_at(now, make).unwrap();
        let (third, ()) = nested.create_at(now, make).unwrap();
        let name = |file: &Path| file.file_name().unwrap().to_str().unwrap().to_owned();
        assert_eq!(name(&second), "2026-10-11T14-03-22Z_02.cast");
        assert_eq!(name(&third), "2026-10-11T14-03-22Z_03.cast");
        let (later, ()) = nested.create_at(at(1_791_727_403), make).unwrap();
        assert_eq!(name(&later), "2026-10-11T14-03-23Z.cast");

        // Nothing was started in a file that was there, and what was
        // started in the one that was not comes back with its path.
        let mut tried = Vec::new();
        let fourth = nested.create_at(now, |file| {
            tried.push(name(file));
            make(file).map(|()| tried.len())
        });
        let (fourth, started) = fourth.unwrap();
        assert_eq!(name(&fourth), "2026-10-11T14-03-22Z_04.cast");
        assert_eq!((started, tried.len()), (4, 4));
    }

    #[test]
    fn a_recording_that_cannot_be_started_is_a_line_for_the_user() {
        let nowhere = Recordings::new(None);
        let mut asked = false;
        let refused = nowhere.create(|_| {
            asked = true;
            Ok(())
        });
        assert!(refused.unwrap_err().starts_with("there is no folder for"));
        assert!(!asked);

        // A file where the folder should be.
        let dir = TempDir::missing("no-folder");
        let file = dir.write("in-the-way", "");
        let blocked = Recordings::new(Some(file.clone()));
        let why = blocked.create(make).unwrap_err();
        let start = format!("cannot record to {}: ", file.display());
        assert!(why.starts_with(&start), "{why}");

        // What starts the recording fails, for another reason than a file
        // in its way: it is not asked again.
        let mut asked = 0;
        let why = dir.recordings().create_at(at(0), |_| {
            asked += 1;
            Err::<(), _>(io::Error::other("the disk is on fire"))
        });
        let file = dir.0.join("1970-01-01T00-00-00Z.cast");
        assert_eq!(
            why.unwrap_err(),
            format!("cannot record to {}: the disk is on fire", file.display())
        );
        assert_eq!(asked, 1);

        // A second in which every name is taken.
        let always = |_: &Path| Err::<(), _>(io::ErrorKind::AlreadyExists.into());
        let why = dir.recordings().create_at(at(0), always).unwrap_err();
        assert!(why.ends_with("too many recordings were started this second"));
        assert_eq!(dir.names(), ["in-the-way"]);
    }

    #[test]
    fn the_recordings_are_listed_newest_first_with_their_size_and_age() {
        let dir = TempDir::missing("list");
        let now = at(1_791_727_402);
        let ago = |seconds: u64| now - Duration::from_secs(seconds);
        for (name, bytes, written) in [
            ("old.cast", 10, ago(3 * 86_400 + 5)),
            ("new.cast", 5000, ago(12)),
            ("b-same.cast", 1024, ago(3 * 3600)),
            ("a-same.cast", 1025, ago(3 * 3600)),
            ("LOUD.CAST", 3 * 1024 * 1024 + 600 * 1024, ago(125)),
            // Not recordings by their names, and so not listed.
            ("notes.txt", 10, ago(1)),
            ("cast", 10, ago(1)),
            ("old.cast.bak", 10, ago(1)),
        ] {
            let file = dir.write(name, "");
            let file = File::options().write(true).open(file).unwrap();
            file.set_len(bytes).unwrap();
            file.set_modified(written).unwrap();
        }
        // A folder is not a recording, whatever it is called.
        fs::create_dir(dir.0.join("folder.cast")).unwrap();

        let listed = dir.recordings().list_at(now).unwrap();
        let shown: Vec<(&str, &str)> = listed
            .iter()
            .map(|found| (found.name.as_str(), found.about.as_str()))
            .collect();
        assert_eq!(
            shown,
            [
                ("new.cast", "5 KB, 12 s ago"),
                ("LOUD.CAST", "3.5 MB, 2 min ago"),
                ("b-same.cast", "1 KB, 3 h ago"),
                ("a-same.cast", "2 KB, 3 h ago"),
                ("old.cast", "1 KB, 3 d ago"),
            ]
        );
        for found in &listed {
            assert_eq!(found.file, dir.0.join(&found.name));
        }
        // One written to after the list was asked for, by a clock that
        // went back: it is no time old.
        let listed = dir.recordings().list_at(ago(60)).unwrap();
        assert_eq!(listed[0].about, "5 KB, 0 s ago");
    }

    #[test]
    fn a_folder_with_nothing_to_play_is_a_line_for_the_user() {
        assert!(Recordings::new(None).list().is_err());

        let dir = TempDir::missing("empty");
        let none = format!("there are no recordings in {}", dir.0.display());
        // Not there yet, there with nothing in it, and with other files.
        assert_eq!(dir.recordings().list(), Err(none.clone()));
        fs::create_dir_all(&dir.0).unwrap();
        assert_eq!(dir.recordings().list(), Err(none.clone()));
        let file = dir.write("notes.txt", "x");
        assert_eq!(dir.recordings().list(), Err(none));

        // A file where the folder should be.
        let why = Recordings::new(Some(file.clone())).list().unwrap_err();
        let start = format!("cannot list the recordings in {}: ", file.display());
        assert!(why.starts_with(&start), "{why}");
    }

    #[test]
    fn a_size_is_said_in_whole_kb_and_then_in_tenths_of_mb() {
        for (bytes, said) in [
            (0, "1 KB"),
            (1, "1 KB"),
            (1024, "1 KB"),
            (1025, "2 KB"),
            (37 * 1024, "37 KB"),
            (1024 * 1024 - 1, "1024 KB"),
            (1024 * 1024, "1.0 MB"),
            (1024 * 1024 + 104_857, "1.0 MB"),
            (1024 * 1024 + 104_858, "1.1 MB"),
            (64 * 1024 * 1024, "64.0 MB"),
            (256 * 1024 * 1024 + 999_999, "256.9 MB"),
        ] {
            assert_eq!(Bytes(bytes).to_string(), said, "{bytes}");
        }
    }

    #[test]
    fn an_age_is_said_in_the_largest_unit_there_is_one_of() {
        for (seconds, said) in [
            (0, "0 s"),
            (59, "59 s"),
            (60, "1 min"),
            (3599, "59 min"),
            (3600, "1 h"),
            (86_399, "23 h"),
            (86_400, "1 d"),
            (400 * 86_400, "400 d"),
        ] {
            let age = Age(Duration::from_secs(seconds));
            assert_eq!(age.to_string(), said, "{seconds}");
        }
    }

    #[test]
    fn a_recording_is_told_of_by_its_name_and_then_its_folder() {
        let file = Path::new("recordings").join("2026-10-11T14-03-22Z.cast");
        assert_eq!(
            told("recording to", &file),
            ["recording to 2026-10-11T14-03-22Z.cast", "in recordings"]
        );
        // A file that is named without a folder.
        assert_eq!(
            told("cannot play", Path::new("demo.cast")),
            ["cannot play demo.cast"]
        );
        assert_eq!(
            told(format_args!("recorded {}:", Bytes(2048)), &file)[0],
            "recorded 2 KB: 2026-10-11T14-03-22Z.cast"
        );
    }
}
