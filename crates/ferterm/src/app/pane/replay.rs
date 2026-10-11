//! A recording that is played in a pane: the player and its terminal, the
//! keys that work it, when it next has something to show, and what the pane
//! is called meanwhile.
//!
//! A [`Replay`] never looks at a clock. Whoever owns it says what time it
//! is with everything it asks, and asks when to come back
//! ([`Replay::due`]), so it costs nothing while it is paused or at its end:
//! nothing is due then.
//!
//! # The keys
//!
//! These are the player's own, as the keys of a list are the list's: a
//! player is worked by a handful of keys that everybody knows from other
//! players, and bindings for them would be a table in the config file that
//! says which key is Space.
//!
//! - Space pauses, and plays on. At the end it plays again from the start.
//! - Left and Right, or `h` and `l`, go back and forward by five seconds.
//! - Home and End, or `0` and `$`, go to the start and to the end, and `1`
//!   to `9` to that many tenths of the way.
//! - `+` and `-`, or `]` and `[`, double the speed and halve it, between
//!   an eighth and 64 times the speed it was recorded at. `=` is `+`, for
//!   keyboards that have the two on one key.
//! - `q` closes the pane.
//!
//! Keys held with Ctrl, Alt or Super are none of these.
//!
//! # The size
//!
//! The terminal has the size the recorded one had, which changes where it
//! changed in the recording and is not the pane's to set: a terminal of
//! another size would show what was never on any screen. So the pane shows
//! as much of it as it has cells for, from the top left. When that is not
//! all of it, the title says so, with the size that all of it takes: with
//! smaller text or a larger window there is room for it. A terminal that
//! is smaller than the pane leaves the rest of the pane blank, and what is
//! shown over a pane, a notice or a list, then keeps to the cells of the
//! terminal, as it does over any terminal.
//!
//! # Opening
//!
//! A recording is read through once when it is opened, which takes time in
//! step with its size, a fifth of a second for a hundred megabytes. That is
//! done on a thread of its own. Until it is done the pane is blank, and if
//! the file cannot be played it stays so: the pane says why as news, and
//! is the user's to close. Going back in a recording is replaying it from
//! the start, which the player does a slice at a time, so that is done
//! where everything else is.
//!
//! The blank that is shown meanwhile is a terminal of the pane's own size
//! with nothing in it. What is shown over a pane, the notice that says why
//! a file cannot be played above all, is laid out in the rows and columns
//! of the pane's terminal, and needs them to be there.

use std::fmt::{self, Write as _};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use ferterm_core::{Key, Mods, Size, Terminal};

use super::super::keys::CHORD;
use super::super::recordings;
use super::Wake;
use crate::record::{Player, Recording};

/// How far one press of a key goes back or forward in a recording.
const STEP: Duration = Duration::from_secs(5);

/// The speeds a recording is played at, each twice the one before: one
/// press of a key goes to the next.
const SPEEDS: [f32; 10] = [0.125, 0.25, 0.5, 1.0, 2.0, 4.0, 8.0, 16.0, 32.0, 64.0];

/// The least time between two looks at how far a recording has got for the
/// sake of its title alone. At high speeds the seconds of the recording go
/// by faster than anybody reads them.
const TICK_LEAST: Duration = Duration::from_millis(100);

/// What the title starts with while the recording plays, while it is
/// paused, and at its end. They are characters that the fonts of every
/// platform have.
const PLAYING: &str = "\u{25BA}";
const PAUSED: &str = "\u{258C}\u{258C}";
const ENDED: &str = "\u{25A0}";

/// A recording being played in a pane.
pub struct Replay {
    state: State,
    file: PathBuf,
    /// The name of the file, which is what the pane is called by.
    name: String,
    /// The moment up to which the player has been told of the time that
    /// passed.
    told_at: Instant,
    /// How many cells the pane has to show the terminal in.
    room: Size,
    /// The user has asked for the pane to be closed.
    closed: bool,
    /// What there is to tell the user that has not been asked for yet.
    news: Vec<String>,
}

enum State {
    /// There is no recording to play: its file is being read, or turned
    /// out not to be one that can be played.
    Waiting {
        /// Where the thread that reads the file puts what comes of it.
        /// `None` once that was that it cannot be played: nothing more is
        /// coming.
        opening: Option<Arc<Mutex<Option<Opened>>>>,
        /// What the pane shows meanwhile: a blank terminal of the pane's
        /// size, without a cursor.
        blank: Box<Terminal>,
    },
    /// Boxed, as a player is large.
    Playing(Box<Player>),
}

/// A recording that was opened, in a player, with what is wrong with its
/// file if anything is. Or why it could not be opened, in a sentence for
/// the user.
type Opened = Result<(Box<Player>, Option<String>), String>;

impl Replay {
    /// Starts to open the recording in `file`, to play it from its start
    /// in a pane of `room` cells, with a terminal that keeps `scrollback`
    /// lines. `now` is the present moment, as in all that follows.
    ///
    /// `wake` is called, from another thread, when the file has been read:
    /// [`Replay::advance`] then has the recording to play, or the reason
    /// why there is none. Nothing here can fail.
    pub fn open(file: &Path, room: Size, scrollback: usize, now: Instant, wake: &Wake) -> Replay {
        let result = Arc::new(Mutex::new(None));
        let (opened, path, woken) = (Arc::clone(&result), file.to_owned(), Arc::clone(wake));
        let read = move || {
            let opened_as = Recording::open(&path).map(|recording| {
                let problem = recording.problem().map(str::to_owned);
                (Box::new(Player::new(recording, scrollback)), problem)
            });
            if let Ok(mut opened) = opened.lock() {
                *opened = Some(opened_as);
            }
            woken();
        };
        let reading = thread::Builder::new().name("replay-open".into());
        if reading.spawn(read).is_err() {
            // Nothing is going to read it. That is what comes of it then,
            // and it is found as anything else is: on looking.
            if let Ok(mut opened) = result.lock() {
                *opened = Some(Err("there was no thread to read it on".to_owned()));
            }
            wake();
        }
        let name = file.file_name().unwrap_or(file.as_os_str());
        let mut blank = Terminal::with_scrollback(room, 0);
        // No shell is there to have a cursor.
        blank.advance(b"\x1b[?25l");
        Replay {
            state: State::Waiting {
                opening: Some(result),
                blank: Box::new(blank),
            },
            file: file.to_owned(),
            name: name.to_string_lossy().into_owned(),
            told_at: now,
            room,
            closed: false,
            news: Vec::new(),
        }
    }

    /// The terminal that the recording is played in, at the size the
    /// recorded one had. Until the recording is open, and if it cannot be
    /// played, a blank one of the size of the pane.
    pub fn terminal(&self) -> &Terminal {
        match &self.state {
            State::Playing(player) => player.terminal(),
            State::Waiting { blank, .. } => blank,
        }
    }

    /// The terminal, for drawing it and for moving its viewport.
    pub fn terminal_mut(&mut self) -> &mut Terminal {
        match &mut self.state {
            State::Playing(player) => player.terminal_mut(),
            State::Waiting { blank, .. } => blank,
        }
    }

    /// Brings the replay up to `now`: lets the time since it was last
    /// told the time pass in the recording, unless it is paused, and feeds
    /// the terminal what has come due. While the file is being opened,
    /// this is what looks whether it has been.
    ///
    /// The work of one call is bounded. Where a recording has more to show
    /// at once than that, [`Replay::due`] says to come straight back.
    ///
    /// Returns true if what the pane shows may be something else now.
    pub fn advance(&mut self, now: Instant) -> bool {
        match &mut self.state {
            State::Waiting { opening, .. } => {
                let read = opening
                    .as_ref()
                    .and_then(|opened| opened.lock().ok()?.take());
                let Some(opened) = read else {
                    return false;
                };
                self.opened(opened, now);
                true
            }
            State::Playing(player) => {
                let elapsed = now.saturating_duration_since(self.told_at);
                self.told_at = now;
                player.advance(elapsed)
            }
        }
    }

    /// When [`Replay::advance`] is next to be called without anything else
    /// having happened: the next output of the recording has come due by
    /// then, or the second that its title shows has changed. Now or
    /// earlier means at once. `None` while nothing is going to happen by
    /// itself: the recording is paused, at its end, not open yet or not
    /// playable.
    pub fn due(&self) -> Option<Instant> {
        let State::Playing(player) = &self.state else {
            return None;
        };
        let wait = player.due_in()?;
        if wait.is_zero() {
            return Some(self.told_at);
        }
        // Time is passing in the recording, so its title is too. Up to
        // the next whole second of the recording, at the speed it plays.
        let second = Duration::from_secs(1);
        let within = Duration::from_nanos(player.position().subsec_nanos().into());
        let tick = (second - within).div_f32(player.speed()).max(TICK_LEAST);
        Some(self.told_at + wait.min(tick))
    }

    /// Takes a key press as the player's: see the top of this file for
    /// what each key does. A press that is not one of the player's keys
    /// does nothing.
    pub fn key(&mut self, key: Key, mods: Mods, now: Instant) {
        if mods.intersects(CHORD) {
            return;
        }
        if key == Key::Char('q') {
            self.closed = true;
            return;
        }
        let State::Playing(player) = &mut self.state else {
            return;
        };
        // Up to the press, time passed as it was passing.
        player.advance(now.saturating_duration_since(self.told_at));
        self.told_at = now;
        let (position, length) = (player.position(), player.length());
        match key {
            Key::Char(' ') if position >= length => {
                player.seek(Duration::ZERO);
                player.resume();
            }
            Key::Char(' ') if player.is_paused() => player.resume(),
            Key::Char(' ') => player.pause(),
            Key::Left | Key::Char('h') => player.seek(position.saturating_sub(STEP)),
            Key::Right | Key::Char('l') => player.seek(position.saturating_add(STEP)),
            Key::Home | Key::Char('0') => player.seek(Duration::ZERO),
            Key::End | Key::Char('$') => player.seek(length),
            Key::Char(tenths @ '1'..='9') => {
                let tenths = tenths.to_digit(10).unwrap_or(0);
                player.seek(length * tenths / 10);
            }
            // At either end of the speeds there is no next, and the speed
            // stays.
            Key::Char('+' | '=' | ']') => {
                let faster = SPEEDS.iter().find(|&&speed| speed > player.speed());
                if let Some(&speed) = faster {
                    player.set_speed(speed);
                }
            }
            Key::Char('-' | '[') => {
                let slower = SPEEDS.iter().rev().find(|&&speed| speed < player.speed());
                if let Some(&speed) = slower {
                    player.set_speed(speed);
                }
            }
            _ => {}
        }
    }

    /// True once the user has asked for the pane to be closed.
    pub fn is_closed(&self) -> bool {
        self.closed
    }

    /// Says how many cells the pane has to show the terminal in. The
    /// terminal of a recording keeps the size it has; the blank one that
    /// is shown while there is none takes the pane's. Returns true if that
    /// is another number of cells than before.
    pub fn fit(&mut self, room: Size) -> bool {
        let changed = room != self.room;
        self.room = room;
        if let State::Waiting { blank, .. } = &mut self.state {
            blank.resize(room);
        }
        changed
    }

    /// Adds to `title` what a tab is to call the pane: a mark that says
    /// whether the recording plays, is paused or is at its end, how far it
    /// has got of how long it is, the size of its terminal when the pane
    /// does not show all of that, the speed when that is not the speed it
    /// was recorded at, and the name of the file.
    ///
    /// ```text
    /// ► 0:42/3:10 demo.cast
    /// ▌▌ 0:42/3:10 cut 120x40 2x demo.cast
    /// ■ 3:10/3:10 demo.cast
    /// ```
    ///
    /// A tab among several shows the first twenty characters or so of
    /// this. So what cannot be told otherwise comes first, and the speed,
    /// which is the user's own doing, and the name after it.
    pub fn title(&self, title: &mut String) {
        let name = self.name.as_str();
        let player = match &self.state {
            State::Playing(player) => player,
            State::Waiting { opening, .. } => {
                let what = match opening {
                    Some(_) => "opening ",
                    None => "cannot play ",
                };
                return title.extend([what, name]);
            }
        };
        let (position, length) = (player.position(), player.length());
        let mark = if position >= length {
            ENDED
        } else if player.is_paused() {
            PAUSED
        } else {
            PLAYING
        };
        let _ = write!(title, "{mark} {}/{}", Clock(position), Clock(length));
        let Size { cols, rows } = player.terminal().size();
        if cols > self.room.cols || rows > self.room.rows {
            let _ = write!(title, " cut {cols}x{rows}");
        }
        // In whole numbers, which every speed is or is one over.
        let speed = player.speed();
        if speed > 1.0 {
            let _ = write!(title, " {}x", speed.round() as u32);
        } else if speed < 1.0 {
            let _ = write!(title, " 1/{}x", (1.0 / speed).round() as u32);
        }
        title.extend([" ", name]);
    }

    /// Adds to `news` what there is to tell the user since this was last
    /// asked: why the file cannot be played, or what is wrong with a file
    /// that is played as far as it can be.
    pub fn take_news(&mut self, news: &mut Vec<String>) {
        news.append(&mut self.news);
    }

    /// Takes what came of opening the file, at the moment `now`: from here
    /// on the recording plays, or the pane says why not.
    fn opened(&mut self, opened: Opened, now: Instant) {
        match opened {
            Ok((player, problem)) => {
                if let Some(problem) = problem {
                    self.news.push(format!("{}: {problem}", self.name));
                }
                self.state = State::Playing(player);
                self.told_at = now;
            }
            Err(why) => {
                // The reason alone: the path that comes before it is told
                // in a way that fits a line.
                let path = format!("cannot play {}: ", self.file.display());
                let why = why.strip_prefix(&path).unwrap_or(&why);
                let mut lines = recordings::told("cannot play", &self.file);
                let _ = write!(lines[0], ": {why}");
                self.news.append(&mut lines);
                // The blank pane stays, for the notice to be shown over.
                if let State::Waiting { opening, .. } = &mut self.state {
                    *opening = None;
                }
            }
        }
    }
}

/// A time in a recording as its title shows it: minutes and seconds, with
/// hours before them where there are any.
struct Clock(Duration);

impl fmt::Display for Clock {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let seconds = self.0.as_secs();
        let (hours, minutes, seconds) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
        match hours {
            0 => write!(f, "{minutes}:{seconds:02}"),
            _ => write!(f, "{hours}:{minutes:02}:{seconds:02}"),
        }
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::super::super::recordings::tests::TempDir;
    use super::super::tap::tests::wake;
    use super::super::tests::TIMEOUT;
    use super::*;

    const NO_MODS: Mods = Mods::empty();
    const SECOND: Duration = Duration::from_secs(1);
    const MILLI: Duration = Duration::from_millis(1);

    /// The cells the panes of these tests have: more than any recording of
    /// them takes.
    const ROOM: Size = Size::new(80, 24);

    /// The header of a recording of a terminal of 20 by 4 cells.
    pub const HEADER: &str = "{\"version\": 2, \"width\": 20, \"height\": 4}\n";

    /// Four entries: one at the start, two at one moment, one later.
    pub const FOUR: &str = concat!(
        "[0, \"o\", \"one\"]\n",
        "[1.0, \"o\", \" two\"]\n",
        "[1.0, \"o\", \" three\"]\n",
        "[3.5, \"o\", \"\\r\\nfour\"]\n",
    );

    /// A recording of 25 seconds: every second another line, the first at
    /// the start and the last at the end.
    pub fn seconds() -> String {
        let line = |second| format!("[{second}, \"o\", \"at {second}\\r\\n\"]\n");
        (0..=25).map(line).collect()
    }

    /// A replay of the file `name` in `dir`, as it is right after the file
    /// has been read, and the moment that was: nothing has been played
    /// yet.
    fn opened(dir: &TempDir, name: &str, room: Size) -> (Replay, Instant) {
        let (wake, woken) = wake();
        let start = Instant::now();
        let mut replay = Replay::open(&dir.0.join(name), room, 100, start, &wake);
        let mut title = String::new();
        replay.title(&mut title);
        assert_eq!(title, format!("opening {name}"));
        assert_eq!(replay.due(), None);
        woken
            .recv_timeout(TIMEOUT)
            .expect("timed out waiting for a recording to be opened");
        // Some time after it was asked for, which is not time played.
        let start = start + 10 * SECOND;
        assert!(replay.advance(start));
        (replay, start)
    }

    /// A replay of a recording that holds `entries` after its header.
    fn replay_of(entries: &str) -> (Replay, Instant, TempDir) {
        let dir = TempDir::missing("replay");
        dir.write("demo.cast", &format!("{HEADER}{entries}"));
        let (replay, start) = opened(&dir, "demo.cast", ROOM);
        (replay, start, dir)
    }

    /// The rows the replay's terminal shows, top to bottom.
    fn rows(replay: &Replay) -> Vec<String> {
        let terminal = replay.terminal();
        let text = |row| -> String { terminal.row(row).iter().map(|cell| cell.ch).collect() };
        let rows = (0..terminal.size().rows).map(|row| text(row).trim_end().to_owned());
        rows.collect()
    }

    fn title(replay: &Replay) -> String {
        let mut title = String::new();
        replay.title(&mut title);
        title
    }

    fn news(replay: &mut Replay) -> Vec<String> {
        let mut news = Vec::new();
        replay.take_news(&mut news);
        news
    }

    /// Presses the keys of `keys`, written as bindings are, at `now`.
    fn press(replay: &mut Replay, keys: &str, now: Instant) {
        for key in keys.split(' ') {
            let press: crate::input::KeyPress = key.parse().unwrap();
            replay.key(press.key(), press.mods(), now);
        }
    }

    /// Feeds the terminal all that is due at `now`, as an owner does that
    /// comes straight back for as long as it is asked to.
    fn settle(replay: &mut Replay, now: Instant) {
        while replay.due().is_some_and(|due| due <= now) {
            replay.advance(now);
        }
    }

    #[test]
    fn a_recording_plays_as_time_passes_and_stops_at_its_end() {
        let (mut replay, start, _dir) = replay_of(FOUR);
        // Open, and nothing played: what happened at the start is due.
        assert_eq!(replay.terminal().size(), Size::new(20, 4));
        assert_eq!(rows(&replay), ["", "", "", ""]);
        assert_eq!(replay.due(), Some(start));
        assert!(replay.advance(start));
        assert_eq!(rows(&replay)[0], "one");
        assert_eq!(title(&replay), "\u{25BA} 0:00/0:03 demo.cast");
        assert!(news(&mut replay).is_empty());

        // The next is due when it happened, and not before.
        assert_eq!(replay.due(), Some(start + SECOND));
        assert!(!replay.advance(start + 999 * MILLI));
        assert_eq!(replay.due(), Some(start + SECOND));
        assert!(replay.advance(start + SECOND));
        assert_eq!(rows(&replay)[0], "one two three");
        assert_eq!(title(&replay), "\u{25BA} 0:01/0:03 demo.cast");

        assert!(replay.advance(start + 4 * SECOND));
        assert_eq!(rows(&replay), ["one two three", "four", "", ""]);
        assert_eq!(title(&replay), "\u{25A0} 0:03/0:03 demo.cast");
        // At the end nothing is due, however long it is left there.
        assert_eq!(replay.due(), None);
        assert!(!replay.advance(start + 3600 * SECOND));
        assert_eq!(replay.due(), None);
        assert!(!replay.is_closed());
    }

    #[test]
    fn the_title_is_looked_at_again_with_every_second_that_passes() {
        let (mut replay, start, _dir) = replay_of(FOUR);
        replay.advance(start);
        replay.advance(start + SECOND);
        // The next output is two and a half seconds off, and the title
        // changes before that.
        assert_eq!(replay.due(), Some(start + 2 * SECOND));
        assert!(!replay.advance(start + 2 * SECOND));
        assert_eq!(title(&replay), "\u{25BA} 0:02/0:03 demo.cast");
        assert_eq!(replay.due(), Some(start + 3 * SECOND));
        // From the middle of a second, to its end.
        assert!(!replay.advance(start + 2250 * MILLI));
        assert_eq!(replay.due(), Some(start + 3 * SECOND));
        replay.advance(start + 3 * SECOND);
        // And the output when it is nearer than the next second.
        assert_eq!(replay.due(), Some(start + 3500 * MILLI));
    }

    #[test]
    fn nothing_is_due_while_the_recording_is_paused() {
        let (mut replay, start, _dir) = replay_of(FOUR);
        replay.advance(start + 1500 * MILLI);
        press(&mut replay, "space", start + 1500 * MILLI);
        assert_eq!(title(&replay), "\u{258C}\u{258C} 0:01/0:03 demo.cast");
        assert_eq!(replay.due(), None);
        // However long it is left, no time passes in it.
        assert!(!replay.advance(start + 3600 * SECOND));
        assert_eq!(replay.due(), None);
        assert_eq!(rows(&replay), ["one two three", "", "", ""]);

        // It plays on from where it was, with the time that it was paused
        // for not counted.
        let later = start + 7200 * SECOND;
        press(&mut replay, "space", later);
        assert_eq!(title(&replay), "\u{25BA} 0:01/0:03 demo.cast");
        assert_eq!(replay.due(), Some(later + 500 * MILLI));
        assert!(!replay.advance(later + SECOND));
        assert_eq!(rows(&replay)[1], "");
        assert!(replay.advance(later + 2 * SECOND));
        assert_eq!(rows(&replay)[1], "four");
    }

    #[test]
    fn the_time_up_to_a_key_press_passes_before_the_key_does_its_work() {
        let (mut replay, start, _dir) = replay_of(FOUR);
        replay.advance(start);
        // Paused a second and a half in, though nobody looked since the
        // start.
        press(&mut replay, "space", start + 1500 * MILLI);
        assert_eq!(rows(&replay)[0], "one two three");
        assert_eq!(title(&replay), "\u{258C}\u{258C} 0:01/0:03 demo.cast");
    }

    #[test]
    fn the_keys_go_back_and_forward_and_to_the_ends() {
        let (mut replay, start, _dir) = replay_of(&seconds());
        let at = |replay: &Replay| {
            let title = title(replay);
            let time = title.split(' ').nth(1).unwrap();
            time.split('/').next().unwrap().to_owned()
        };
        // Paused, so that time passes by the keys alone.
        press(&mut replay, "space", start);
        for (keys, time, shown) in [
            ("right", "0:05", "at 5"),
            ("l l", "0:15", "at 15"),
            ("left", "0:10", "at 10"),
            ("h", "0:05", "at 5"),
            ("h h", "0:00", "at 0"),
            ("end", "0:25", "at 25"),
            ("right", "0:25", "at 25"),
            ("home", "0:00", "at 0"),
            ("$", "0:25", "at 25"),
            ("0", "0:00", "at 0"),
            ("4", "0:10", "at 10"),
            ("9", "0:22", "at 22"),
            ("1", "0:02", "at 2"),
        ] {
            press(&mut replay, keys, start);
            assert_eq!(at(&replay), time, "after {keys}");
            // The terminal gets there over the calls that follow, with
            // nothing scheduled when it has: the recording is paused.
            settle(&mut replay, start);
            assert_eq!(replay.due(), None, "after {keys}");
            let rows = rows(&replay);
            let last = rows.iter().rev().find(|row| !row.is_empty());
            assert_eq!(last.map(String::as_str), Some(shown), "after {keys}");
        }
        assert!(title(&replay).starts_with("\u{258C}\u{258C} 0:02/0:25"));
    }

    #[test]
    fn going_back_shows_an_earlier_screen_and_plays_on_from_there() {
        let (mut replay, start, _dir) = replay_of(FOUR);
        replay.advance(start + 4 * SECOND);
        assert_eq!(rows(&replay)[1], "four");
        assert_eq!(replay.due(), None);

        // From the end, back to the start: due at once, and then playing.
        let later = start + 10 * SECOND;
        press(&mut replay, "home", later);
        assert_eq!(replay.due(), Some(later));
        assert!(replay.advance(later));
        assert_eq!(rows(&replay), ["one", "", "", ""]);
        assert_eq!(title(&replay), "\u{25BA} 0:00/0:03 demo.cast");
        assert_eq!(replay.due(), Some(later + SECOND));
    }

    #[test]
    fn space_at_the_end_plays_the_recording_again() {
        let (mut replay, start, _dir) = replay_of(FOUR);
        replay.advance(start + 4 * SECOND);
        // Paused there too, which at the end shows no differently.
        press(&mut replay, "space", start + 5 * SECOND);
        assert_eq!(replay.due(), Some(start + 5 * SECOND));
        replay.advance(start + 5 * SECOND);
        assert_eq!(rows(&replay), ["one", "", "", ""]);
        assert_eq!(title(&replay), "\u{25BA} 0:00/0:03 demo.cast");
        replay.advance(start + 6 * SECOND);
        assert_eq!(rows(&replay)[0], "one two three");
    }

    #[test]
    fn the_keys_double_the_speed_and_halve_it_within_limits() {
        let (mut replay, start, _dir) = replay_of(&seconds());
        replay.advance(start);
        let speed = |replay: &Replay| {
            let title = title(replay);
            let words: Vec<&str> = title.split(' ').collect();
            assert_eq!(words.len(), if words[2] == "demo.cast" { 3 } else { 4 });
            words[2].to_owned()
        };
        assert_eq!(speed(&replay), "demo.cast");
        for (key, shown) in [
            ("+", "2x"),
            ("]", "4x"),
            ("=", "8x"),
            ("+", "16x"),
            ("+", "32x"),
            ("+", "64x"),
            ("+", "64x"),
            ("-", "32x"),
            ("[ [ [ [", "2x"),
            ("-", "demo.cast"),
            ("-", "1/2x"),
            ("[", "1/4x"),
            ("-", "1/8x"),
            ("-", "1/8x"),
            ("+", "1/4x"),
        ] {
            press(&mut replay, key, start);
            assert_eq!(speed(&replay), shown, "after {key}");
        }

        // At a quarter of the speed, a second of the recording takes four.
        assert_eq!(replay.due(), Some(start + 4 * SECOND));
        assert!(!replay.advance(start + 3 * SECOND));
        assert!(replay.advance(start + 4 * SECOND));
        assert_eq!(rows(&replay)[1], "at 1");
        // And at four times the speed a quarter of one.
        let now = start + 4 * SECOND;
        press(&mut replay, "+ + + +", now);
        assert_eq!(speed(&replay), "4x");
        assert_eq!(replay.due(), Some(now + 250 * MILLI));
        assert!(replay.advance(now + 250 * MILLI));
        assert_eq!(rows(&replay)[2], "at 2");
    }

    /// At the highest speed the seconds of the recording pass faster than
    /// a title is worth changing.
    #[test]
    fn the_title_is_not_looked_at_more_often_than_is_worth_it() {
        let dir = TempDir::missing("replay-tick");
        let entries = "[0, \"o\", \"start\"]\n[600, \"o\", \"end\"]\n";
        dir.write("long.cast", &format!("{HEADER}{entries}"));
        let (mut replay, start) = opened(&dir, "long.cast", ROOM);
        replay.advance(start);
        press(&mut replay, "+ + + + + +", start);
        assert_eq!(title(&replay), "\u{25BA} 0:00/10:00 64x long.cast");
        assert_eq!(replay.due(), Some(start + TICK_LEAST));
        replay.advance(start + SECOND);
        assert_eq!(title(&replay), "\u{25BA} 1:04/10:00 64x long.cast");
    }

    #[test]
    fn q_closes_the_pane_and_other_keys_do_nothing() {
        let (mut replay, start, _dir) = replay_of(FOUR);
        replay.advance(start);
        let before = title(&replay);
        // Chords are none of the player's keys, and nor is most else.
        for keys in [
            "ctrl+h",
            "alt+l",
            "ctrl+space",
            "ctrl+q",
            "alt+q",
            "x",
            "enter",
            "esc",
            "Q",
            "up",
            "down",
            "tab",
            "f1",
            "L",
            "H",
        ] {
            press(&mut replay, keys, start);
            assert_eq!(title(&replay), before, "after {keys}");
            assert!(!replay.is_closed(), "after {keys}");
        }
        press(&mut replay, "q", start);
        assert!(replay.is_closed());
    }

    #[test]
    fn a_time_of_an_hour_or_more_shows_its_hours() {
        for (seconds, shown) in [
            (0, "0:00"),
            (59, "0:59"),
            (60, "1:00"),
            (3599, "59:59"),
            (3600, "1:00:00"),
            (86_399, "23:59:59"),
            (360_000, "100:00:00"),
        ] {
            assert_eq!(Clock(Duration::from_secs(seconds)).to_string(), shown);
        }
        assert_eq!(Clock(Duration::from_millis(1999)).to_string(), "0:01");
    }

    #[test]
    fn a_pane_too_small_for_the_recording_says_so_in_its_title() {
        let dir = TempDir::missing("replay-cut");
        let entries = "[0, \"o\", \"x\"]\n[1, \"r\", \"10x2\"]\n[2, \"r\", \"30x9\"]\n";
        dir.write("sizes.cast", &format!("{HEADER}{entries}"));
        // As large as the recording starts out: all of it fits.
        let (mut replay, start) = opened(&dir, "sizes.cast", Size::new(20, 4));
        replay.advance(start);
        assert_eq!(title(&replay), "\u{25BA} 0:00/0:02 sizes.cast");

        // One column or one row short is enough.
        assert!(replay.fit(Size::new(19, 4)));
        assert_eq!(title(&replay), "\u{25BA} 0:00/0:02 cut 20x4 sizes.cast");
        assert!(replay.fit(Size::new(20, 3)));
        assert_eq!(title(&replay), "\u{25BA} 0:00/0:02 cut 20x4 sizes.cast");
        assert!(!replay.fit(Size::new(20, 3)));
        // The terminal has the size of the recording, whatever the pane's.
        assert_eq!(replay.terminal().size(), Size::new(20, 4));

        // The recording changes its size, and with it what fits.
        replay.advance(start + SECOND);
        assert_eq!(replay.terminal().size(), Size::new(10, 2));
        assert_eq!(title(&replay), "\u{25BA} 0:01/0:02 sizes.cast");
        replay.advance(start + 2 * SECOND);
        assert_eq!(replay.terminal().size(), Size::new(30, 9));
        assert_eq!(title(&replay), "\u{25A0} 0:02/0:02 cut 30x9 sizes.cast");
        press(&mut replay, "space + +", start + 2 * SECOND);
        assert_eq!(title(&replay), "\u{25BA} 0:00/0:02 cut 20x4 4x sizes.cast");
        replay.fit(Size::new(80, 24));
        assert_eq!(title(&replay), "\u{25BA} 0:00/0:02 4x sizes.cast");
    }

    #[test]
    fn a_file_that_is_not_a_recording_leaves_a_blank_pane_that_says_why() {
        let dir = TempDir::missing("replay-not");
        dir.write("notes.cast", "these are notes\n");
        let (mut replay, start) = opened(&dir, "notes.cast", ROOM);
        assert_eq!(
            news(&mut replay),
            [
                "cannot play notes.cast: its first line is not the header of an asciicast of \
                 version 2 or 3"
                    .to_owned(),
                format!("in {}", dir.0.display())
            ]
        );
        assert!(news(&mut replay).is_empty());
        assert_eq!(title(&replay), "cannot play notes.cast");
        // A blank terminal as large as the pane, and as large as the pane
        // comes to be: what says why is shown over its rows.
        assert_eq!(replay.terminal().size(), ROOM);
        assert_eq!(rows(&replay), vec![""; 24]);
        assert!(!replay.terminal().cursor().visible);
        assert!(replay.fit(Size::new(30, 7)));
        assert_eq!(replay.terminal().size(), Size::new(30, 7));
        // Nothing is ever due, and the keys do nothing but close it.
        assert_eq!(replay.due(), None);
        assert!(!replay.advance(start + SECOND));
        press(&mut replay, "space right + 5 end", start);
        assert_eq!(title(&replay), "cannot play notes.cast");
        assert!(!replay.is_closed());
        press(&mut replay, "q", start);
        assert!(replay.is_closed());
    }

    #[test]
    fn a_file_that_is_not_there_says_what_the_system_said() {
        let dir = TempDir::missing("replay-missing");
        let (mut replay, _) = opened(&dir, "gone.cast", ROOM);
        let said = news(&mut replay);
        assert_eq!(said.len(), 2, "{said:?}");
        assert!(said[0].starts_with("cannot play gone.cast: "), "{said:?}");
        assert!(said[0].contains("os error"), "{said:?}");
        assert_eq!(said[1], format!("in {}", dir.0.display()));
        assert_eq!(title(&replay), "cannot play gone.cast");
    }

    #[test]
    fn a_file_that_was_cut_off_plays_as_far_as_it_goes_and_says_so() {
        let dir = TempDir::missing("replay-cut-off");
        let whole = format!("{HEADER}{FOUR}");
        dir.write("cut.cast", &whole[..whole.len() - 9]);
        let (mut replay, start) = opened(&dir, "cut.cast", ROOM);
        assert_eq!(
            news(&mut replay),
            ["cut.cast: it ends in the middle of an entry"]
        );
        replay.advance(start + 60 * SECOND);
        assert_eq!(rows(&replay), ["one two three", "", "", ""]);
        assert_eq!(title(&replay), "\u{25A0} 0:01/0:01 cut.cast");
        assert!(news(&mut replay).is_empty());
    }

    #[test]
    fn a_key_pressed_while_the_file_is_read_does_nothing_but_close() {
        let dir = TempDir::missing("replay-early");
        dir.write("demo.cast", &format!("{HEADER}{FOUR}"));
        let (wake, _woken) = wake();
        let now = Instant::now();
        let mut replay = Replay::open(&dir.0.join("demo.cast"), ROOM, 100, now, &wake);
        // Blank meanwhile, at the size of the pane, which it follows.
        assert_eq!(replay.terminal().size(), ROOM);
        assert!(replay.fit(Size::new(50, 9)));
        assert_eq!(replay.terminal().size(), Size::new(50, 9));
        press(&mut replay, "space end +", now);
        assert!(!replay.is_closed());
        press(&mut replay, "q", now);
        assert!(replay.is_closed());
    }
}
