//! Plays a recording into a terminal.
//!
//! A [`Player`] never looks at a clock and never waits. Whoever owns it
//! says how much time has gone by and asks how long it may sleep, which is
//! what lets an event loop drive it and stay asleep while nothing is due:
//!
//! ```ignore
//! loop {
//!     if player.advance(time_since_the_last_turn) {
//!         draw(player.terminal_mut());
//!     }
//!     match player.due_in() {
//!         Some(wait) => sleep for `wait`, or until the user does something,
//!         None => sleep until the user does something,
//!     }
//! }
//! ```

use std::fs::File;
use std::io::{Read, Seek};
use std::time::Duration;

use ferterm_core::Terminal;

use super::read::{Fed, Recording};

/// About how many bytes of output one call of `advance` feeds the terminal
/// at the most: what a terminal takes in a few milliseconds.
const SLICE_BYTES: usize = 256 * 1024;

/// What an entry counts for towards `SLICE_BYTES` besides its output, so
/// that a great many entries with next to nothing in them are no more work
/// for one call than a few large ones.
const ENTRY_COST: usize = 64;

/// What a resize counts for towards `SLICE_BYTES`.
const RESIZE_COST: usize = 16 * 1024;

/// What a speed is counted in: millionths of the speed of the recording.
const NORMAL_SPEED: u64 = 1_000_000;

/// The slowest and the fastest a recording is played.
const SPEEDS: (f32, f32) = (0.01, 100.0);

/// A recording being played: a terminal, and the moment of the recording
/// that it shows.
///
/// The terminal starts out blank, at the size the recorded terminal had.
/// [`Player::advance`] moves the moment on and feeds the terminal what
/// happened in between. The terminal is resized as the recorded one was,
/// so its size is the recording's and not the caller's to set.
///
/// The work of one call is bounded. After a seek, and wherever a recording
/// has more output at one moment than a call takes, the terminal lags
/// behind the moment and catches up over the calls that follow.
/// [`Player::due_in`] is zero for as long as it does; what the terminal
/// shows on the way are moments that the recorded terminal went through.
pub struct Player<R = File> {
    recording: Recording<R>,
    terminal: Terminal,
    /// How many lines of scrollback the terminal keeps.
    scrollback: usize,
    /// The moment being played, as a time since the recording started.
    position: Duration,
    /// When the entry happens that the terminal is fed next, or `None`
    /// when it has been fed them all.
    next: Option<Duration>,
    /// When the last entry happened that the terminal was fed.
    fed_up_to: Duration,
    paused: bool,
    /// How fast the time of the recording passes, in millionths of the
    /// time given to `advance`.
    speed: u64,
}

impl<R: Read + Seek> Player<R> {
    /// A player at the start of `recording`, playing at the speed it was
    /// recorded at, with a terminal that keeps `scrollback` lines.
    pub fn new(mut recording: Recording<R>, scrollback: usize) -> Self {
        recording.rewind();
        Self {
            terminal: Terminal::with_scrollback(recording.size(), scrollback),
            next: recording.next_time(),
            recording,
            scrollback,
            position: Duration::ZERO,
            fed_up_to: Duration::ZERO,
            paused: false,
            speed: NORMAL_SPEED,
        }
    }

    /// The terminal, for reading what it shows.
    pub fn terminal(&self) -> &Terminal {
        &self.terminal
    }

    /// The terminal, for drawing it and for moving its viewport: taking
    /// its damage needs it mutable. Feeding or resizing it would make it
    /// show something that was never recorded.
    pub fn terminal_mut(&mut self) -> &mut Terminal {
        &mut self.terminal
    }

    /// Moves playback on by `elapsed` of the caller's time, which is that
    /// much times the speed of the recording's, and feeds the terminal
    /// what has come due. Returns true if the terminal was fed anything.
    ///
    /// While playback is paused no time passes. Nor does any while the
    /// terminal lags behind the moment being played: it is fed what a call
    /// takes, and `elapsed` is not counted unless that brought it level.
    pub fn advance(&mut self, elapsed: Duration) -> bool {
        let mut left = SLICE_BYTES;
        let mut fed = self.feed_what_is_due(&mut left);
        if !self.paused && !self.is_behind() {
            let passed = scaled(elapsed, self.speed, NORMAL_SPEED, false);
            self.position = self.position.saturating_add(passed).min(self.length());
            fed |= self.feed_what_is_due(&mut left);
        }
        fed
    }

    /// Feeds the terminal the entries up to the moment being played, or as
    /// many of them as `left` allows, which is counted down by what they
    /// take. Returns true if there were any.
    fn feed_what_is_due(&mut self, left: &mut usize) -> bool {
        let mut fed = false;
        while *left > 0 && self.is_behind() {
            let Some(entry) = self.recording.next_entry() else {
                break;
            };
            self.fed_up_to = entry.time;
            match entry.fed {
                Fed::Output(bytes) => {
                    self.terminal.advance(bytes);
                    // What the terminal answers was for a shell, and there
                    // is none here.
                    let _ = self.terminal.take_replies();
                    *left = left.saturating_sub(ENTRY_COST + bytes.len());
                }
                Fed::Resize(size) => {
                    self.terminal.resize(size);
                    *left = left.saturating_sub(RESIZE_COST);
                }
            }
            fed = true;
            self.next = self.recording.next_time();
        }
        fed
    }

    /// How much of the caller's time may pass before `advance` has
    /// something to feed the terminal. `None` means never: playback is
    /// paused or at its end. Zero means that more is due at once, which
    /// is so also while playback is paused, since a seek is carried out
    /// either way.
    ///
    /// Giving `advance` this much is enough to make something due.
    pub fn due_in(&self) -> Option<Duration> {
        let next = self.next?;
        if next <= self.position {
            return Some(Duration::ZERO);
        }
        if self.paused {
            return None;
        }
        Some(scaled(next - self.position, NORMAL_SPEED, self.speed, true))
    }

    /// Stops time from passing. What the terminal shows stays.
    pub fn pause(&mut self) {
        self.paused = true;
    }

    /// Lets time pass again after a pause.
    pub fn resume(&mut self) {
        self.paused = false;
    }

    pub fn is_paused(&self) -> bool {
        self.paused
    }

    /// Plays the recording `speed` times as fast as it was recorded, from
    /// the moment it is at. A hundredth is as slow as it goes and a
    /// hundred times as fast; anything that is not a speed means one.
    pub fn set_speed(&mut self, speed: f32) {
        let speed = if speed.is_nan() { 1.0 } else { speed };
        let speed = speed.clamp(SPEEDS.0, SPEEDS.1);
        self.speed = (f64::from(speed) * NORMAL_SPEED as f64).round() as u64;
    }

    /// How many times as fast as it was recorded the recording is played.
    pub fn speed(&self) -> f32 {
        (self.speed as f64 / NORMAL_SPEED as f64) as f32
    }

    /// Makes `to` the moment being played, or the end of the recording if
    /// `to` is past it. Playback goes on from there, or stays there if it
    /// is paused.
    ///
    /// The terminal gets there over the calls of `advance` that follow
    /// (see [`Player`]). Going back takes as long as playing the recording
    /// from its start to `to` at full tilt, because that is what is done:
    /// a terminal cannot be made to forget. The terminal is blank again
    /// right after such a seek, with its viewport on the live screen, and
    /// wants drawing whatever `advance` returns.
    pub fn seek(&mut self, to: Duration) {
        let to = to.min(self.length());
        if to < self.fed_up_to {
            self.recording.rewind();
            self.terminal = Terminal::with_scrollback(self.recording.size(), self.scrollback);
            self.next = self.recording.next_time();
            self.fed_up_to = Duration::ZERO;
        }
        self.position = to;
    }

    /// The moment being played, as a time since the recording started.
    /// Never more than [`Player::length`].
    pub fn position(&self) -> Duration {
        self.position
    }

    /// How long the recording lasts.
    pub fn length(&self) -> Duration {
        self.recording.length()
    }

    /// True while the terminal has not been fed all that happened up to
    /// the moment being played.
    fn is_behind(&self) -> bool {
        self.next.is_some_and(|next| next <= self.position)
    }
}

/// `time` times `numerator` over `denominator`, to the nanosecond: rounded
/// up if `up`, and down otherwise.
fn scaled(time: Duration, numerator: u64, denominator: u64, up: bool) -> Duration {
    let nanos = time.as_nanos() * u128::from(numerator);
    let denominator = u128::from(denominator);
    let nanos = if up {
        nanos.div_ceil(denominator)
    } else {
        nanos / denominator
    };
    let seconds = u64::try_from(nanos / 1_000_000_000).unwrap_or(u64::MAX);
    Duration::new(seconds, (nanos % 1_000_000_000) as u32)
}

#[cfg(test)]
pub(super) mod tests {
    use std::io::Cursor;

    use ferterm_core::Size;

    use super::super::read::tests::recording_of;
    use super::super::tests::{
        HISTORY, Lcg, Outcome, Step, file_of, outcome, session, snapshot, with_resizes,
    };
    use super::*;

    type InMemory = Player<Cursor<Vec<u8>>>;

    const HEADER: &str = "{\"version\": 2, \"width\": 20, \"height\": 4}\n";

    /// A player of a recording of a terminal of 20 by 4 cells with `lines`
    /// for its entries.
    fn player_of(lines: &str) -> InMemory {
        Player::new(recording_of(format!("{HEADER}{lines}").as_bytes()), HISTORY)
    }

    /// Feeds the terminal all that is due at the moment being played, and
    /// returns how many calls that took.
    pub fn settle<R: Read + Seek>(player: &mut Player<R>) -> usize {
        let mut calls = 0;
        while player.due_in() == Some(Duration::ZERO) {
            assert!(player.advance(Duration::ZERO), "due and not fed");
            calls += 1;
        }
        calls
    }

    /// The rows of the screen, top to bottom.
    fn rows<R: Read + Seek>(player: &mut Player<R>) -> Vec<String> {
        let rows = usize::from(player.terminal().size().rows);
        let shown = snapshot(player.terminal_mut());
        (0..rows).map(|row| shown.row(row)).collect()
    }

    const SECOND: Duration = Duration::from_secs(1);
    const MILLI: Duration = Duration::from_millis(1);

    /// Four entries: one at the start, two at one moment, one later.
    const FOUR: &str = concat!(
        "[0, \"o\", \"one\"]\n",
        "[1.0, \"o\", \" two\"]\n",
        "[1.0, \"o\", \" three\"]\n",
        "[3.5, \"o\", \"\\r\\nfour\"]\n",
    );

    #[test]
    fn a_new_player_is_at_the_start_with_a_blank_terminal() {
        let mut player = player_of(FOUR);
        assert_eq!(player.position(), Duration::ZERO);
        assert_eq!(player.length(), Duration::from_millis(3500));
        assert!(!player.is_paused());
        assert_eq!(player.speed(), 1.0);
        assert_eq!(player.terminal().size(), Size::new(20, 4));
        assert_eq!(rows(&mut player), ["", "", "", ""]);

        // What happened at the start is due at once.
        assert_eq!(player.due_in(), Some(Duration::ZERO));
        assert!(player.advance(Duration::ZERO));
        assert_eq!(rows(&mut player)[0], "one");
        assert_eq!(player.due_in(), Some(SECOND));
    }

    #[test]
    fn advancing_feeds_the_terminal_what_has_come_due_and_no_more() {
        let mut player = player_of(FOUR);
        assert!(player.advance(999 * MILLI));
        assert_eq!(rows(&mut player)[0], "one");
        assert_eq!(player.due_in(), Some(MILLI));
        assert!(!player.advance(MILLI / 2));
        assert_eq!(player.due_in(), Some(MILLI / 2));

        // Everything of one moment comes together.
        assert!(player.advance(MILLI / 2));
        assert_eq!(rows(&mut player)[0], "one two three");
        assert_eq!(player.position(), SECOND);
        assert_eq!(player.due_in(), Some(2500 * MILLI));

        // The end is as far as it goes.
        assert!(player.advance(3600 * SECOND));
        assert_eq!(rows(&mut player), ["one two three", "four", "", ""]);
        assert_eq!(player.position(), player.length());
        assert_eq!(player.due_in(), None);
        assert!(!player.advance(SECOND));
        assert_eq!(player.position(), player.length());
    }

    #[test]
    fn waiting_as_long_as_is_asked_makes_something_due_at_any_speed() {
        let entries: String = (0..50)
            .map(|index| {
                format!(
                    "[{}.{:06}, \"o\", \"x\"]\n",
                    index / 7,
                    index * 7919 % 1_000_000
                )
            })
            .collect();
        for speed in [0.01, 0.3, 1.0, 1.7, 3.0, 24.0, 100.0] {
            let mut player = player_of(&entries);
            player.set_speed(speed);
            let mut waits = 0;
            while let Some(wait) = player.due_in() {
                assert!(player.advance(wait), "nothing after {wait:?} at {speed}");
                waits += 1;
            }
            assert_eq!(player.position(), player.length(), "at {speed}");
            // No wait was for nothing: each brought one entry.
            assert_eq!(waits, 50, "at {speed}");
        }
    }

    #[test]
    fn no_time_passes_while_playback_is_paused() {
        let mut player = player_of(FOUR);
        player.advance(500 * MILLI);
        player.pause();
        assert!(player.is_paused());
        assert_eq!(player.due_in(), None);
        assert!(!player.advance(3600 * SECOND));
        assert_eq!(player.position(), 500 * MILLI);
        assert_eq!(rows(&mut player)[0], "one");

        // And it goes on from where it was.
        player.resume();
        assert!(!player.is_paused());
        assert_eq!(player.due_in(), Some(500 * MILLI));
        assert!(player.advance(500 * MILLI));
        assert_eq!(rows(&mut player)[0], "one two three");
    }

    #[test]
    fn a_seek_is_carried_out_while_playback_is_paused() {
        let mut player = player_of(FOUR);
        player.pause();
        player.seek(2 * SECOND);
        assert_eq!(player.due_in(), Some(Duration::ZERO));
        assert!(player.advance(SECOND));
        assert_eq!(rows(&mut player)[0], "one two three");
        assert_eq!(player.position(), 2 * SECOND);
        assert_eq!(player.due_in(), None);
    }

    #[test]
    fn the_speed_says_how_much_of_the_recording_passes_in_the_time_given() {
        let mut player = player_of(FOUR);
        player.advance(Duration::ZERO);
        player.set_speed(2.0);
        assert_eq!(player.speed(), 2.0);
        assert_eq!(player.due_in(), Some(500 * MILLI));
        assert!(player.advance(500 * MILLI));
        assert_eq!(player.position(), SECOND);

        // From where it is: what has been played is not played again.
        player.set_speed(0.25);
        assert_eq!(player.speed(), 0.25);
        assert_eq!(player.due_in(), Some(10 * SECOND));
        assert!(!player.advance(4 * SECOND));
        assert_eq!(player.position(), 2 * SECOND);
    }

    #[test]
    fn a_speed_that_is_none_is_made_one() {
        let mut player = player_of(FOUR);
        for (asked, given) in [
            (0.0, 0.01),
            (-3.0, 0.01),
            (0.001, 0.01),
            (1e9, 100.0),
            (f32::INFINITY, 100.0),
            (f32::NEG_INFINITY, 0.01),
            (f32::NAN, 1.0),
            (0.0625, 0.0625),
            (1.5, 1.5),
        ] {
            player.set_speed(asked);
            assert_eq!(player.speed(), given, "{asked}");
            // Whatever it is, time can be counted with it.
            let _ = player.due_in();
            player.advance(Duration::MAX);
            player.seek(Duration::ZERO);
        }
    }

    /// A recording of the session, fed in pieces with resizes between,
    /// and the entries it has: when, and what.
    fn session_recording() -> (Vec<u8>, Vec<(Duration, Step)>) {
        let size = Size::new(60, 16);
        let steps = with_resizes(&mut Lcg(4), &session());
        let file = file_of(size, &steps);
        let mut recording = recording_of(&file);
        let mut entries = Vec::new();
        while let Some(entry) = recording.next_entry() {
            let step = match entry.fed {
                Fed::Output(bytes) => Step::Output(bytes.to_vec()),
                Fed::Resize(size) => Step::Resize(size),
            };
            entries.push((entry.time, step));
        }
        (file, entries)
    }

    /// What a terminal is like that was fed the `entries` up to `time`,
    /// with nobody listening to what it answers.
    fn fed_up_to(entries: &[(Duration, Step)], time: Duration) -> Outcome {
        let mut terminal = Terminal::with_scrollback(Size::new(60, 16), HISTORY);
        for (_, step) in entries.iter().take_while(|(at, _)| *at <= time) {
            match step {
                Step::Output(bytes) => terminal.advance(bytes),
                Step::Resize(size) => terminal.resize(*size),
            }
            terminal.take_replies();
        }
        outcome(&mut terminal)
    }

    #[test]
    fn however_a_moment_is_reached_the_terminal_is_the_same() {
        let (file, entries) = session_recording();
        let new_player = || Player::new(recording_of(&file), HISTORY);
        let length = new_player().length();
        assert!(entries.len() > 100 && length > 10 * SECOND);

        for step in 0..=40 {
            // Between entries, and now and then right on one.
            let time = length * step / 40 + 50 * MILLI * (step % 3);
            let expected = fed_up_to(&entries, time);
            let check = |player: &mut InMemory, how: &str| {
                settle(player);
                assert_eq!(player.position(), time.min(length), "{how}");
                assert!(
                    outcome(player.terminal_mut()) == expected,
                    "{how} to {time:?}"
                );
            };

            // Played straight through, in one go and in small steps.
            let mut player = new_player();
            player.advance(time);
            check(&mut player, "played");
            let mut player = new_player();
            let small = 7 * MILLI;
            let mut played = Duration::ZERO;
            while played < time {
                let step = small.min(time - played);
                player.advance(step);
                played += step;
            }
            check(&mut player, "played in small steps");

            // Sought from the start, from the end and from all over.
            let mut player = new_player();
            player.seek(time);
            check(&mut player, "sought forwards");
            let mut player = new_player();
            player.advance(length);
            settle(&mut player);
            player.seek(time);
            check(&mut player, "sought backwards");
            let mut player = new_player();
            for to in [
                time / 2,
                length,
                time / 3,
                time + SECOND,
                Duration::ZERO,
                time,
            ] {
                player.seek(to);
                // Sometimes before the terminal has caught up.
                if step % 2 == 0 {
                    settle(&mut player);
                }
            }
            check(&mut player, "sought back and forth");
        }
    }

    #[test]
    fn playback_goes_on_from_where_it_was_sought_to() {
        let mut player = player_of(FOUR);
        player.advance(3600 * SECOND);
        assert_eq!(player.due_in(), None);

        player.seek(900 * MILLI);
        assert_eq!(player.position(), 900 * MILLI);
        assert_eq!(settle(&mut player), 1);
        assert_eq!(rows(&mut player), ["one", "", "", ""]);
        assert_eq!(player.due_in(), Some(100 * MILLI));
        assert!(player.advance(100 * MILLI));
        assert_eq!(rows(&mut player)[0], "one two three");

        // Past the end is the end.
        player.seek(Duration::MAX);
        assert_eq!(player.position(), player.length());
        settle(&mut player);
        assert_eq!(rows(&mut player), ["one two three", "four", "", ""]);
        assert_eq!(player.due_in(), None);
    }

    #[test]
    fn the_terminal_is_only_started_over_when_going_back_past_what_it_was_fed() {
        let lines: String = (0..30)
            .map(|line| format!("[{}.0, \"o\", \"line {line}\\r\\n\"]\n", line / 10))
            .collect();
        let mut player = player_of(&lines);
        player.advance(1500 * MILLI);
        settle(&mut player);
        // The viewport is the caller's, and stays where the caller put it
        // for as long as the terminal is the same one.
        player.terminal_mut().scroll_viewport(5);
        let scrolled_to = player.terminal().viewport_top();
        let is_scrolled = |player: &InMemory| {
            let terminal = player.terminal();
            terminal.viewport_top() + u64::from(terminal.size().rows) < terminal.lines().end
        };
        assert!(is_scrolled(&player));

        // Forwards, and back to a moment after the last thing it was fed.
        for to in [1900 * MILLI, 1200 * MILLI, SECOND, 2500 * MILLI] {
            player.seek(to);
            settle(&mut player);
            assert_eq!(player.terminal().viewport_top(), scrolled_to, "{to:?}");
        }
        // Back before that.
        player.seek(1999 * MILLI);
        settle(&mut player);
        assert!(!is_scrolled(&player));
        assert_eq!(rows(&mut player)[2], "line 19");
    }

    #[test]
    fn the_terminal_is_resized_as_the_recorded_one_was() {
        let mut player = player_of(concat!(
            "[0.5, \"o\", \"0123456789012345678901234\"]\n",
            "[1.0, \"r\", \"30x2\"]\n",
            "[1.5, \"o\", \"\\r\\nwider\"]\n",
            "[2.0, \"r\", \"5x3\"]\n",
        ));
        player.advance(500 * MILLI);
        assert_eq!(player.terminal().size(), Size::new(20, 4));
        assert_eq!(rows(&mut player), ["01234567890123456789", "01234", "", ""]);
        player.advance(500 * MILLI);
        assert_eq!(player.terminal().size(), Size::new(30, 2));
        player.advance(SECOND);
        assert_eq!(player.terminal().size(), Size::new(5, 3));
        assert_eq!(player.position(), player.length());

        // And is its first size again when playback starts over.
        player.seek(Duration::ZERO);
        assert_eq!(player.terminal().size(), Size::new(20, 4));
    }

    #[test]
    fn what_the_terminal_answers_goes_nowhere() {
        let mut player = player_of("[0, \"o\", \"\\u001b[6n\\u001b[5n\\u001b[c\"]\n");
        assert!(player.advance(Duration::ZERO));
        assert_eq!(player.terminal_mut().take_replies(), b"");
    }

    #[test]
    fn one_call_does_a_bounded_amount_of_work() {
        // Far more at one moment than a call takes, in large entries.
        let chunk = "x".repeat(16 * 1024);
        let mut lines: String = (0..40)
            .map(|_| format!("[0, \"o\", \"{chunk}\"]\n"))
            .collect();
        lines.push_str("[5.0, \"o\", \"end\"]\n");
        let mut player = player_of(&lines);
        // Time stands still while the terminal catches up.
        assert!(player.advance(4 * SECOND));
        assert_eq!(player.position(), Duration::ZERO);
        assert_eq!(player.due_in(), Some(Duration::ZERO));
        assert_eq!(settle(&mut player), 2);
        assert_eq!(player.due_in(), Some(5 * SECOND));
        assert!(!player.advance(4 * SECOND));
        assert_eq!(player.position(), 4 * SECOND);

        // In a great many small ones.
        let lines = "[0, \"o\", \"y\"]\n".repeat(20_000);
        let mut player = player_of(&lines);
        assert_eq!(settle(&mut player), 5);
        assert_eq!(rows(&mut player)[3], "y".repeat(20));

        // In resizes.
        let lines = "[0, \"r\", \"7x7\"]\n".repeat(100);
        let mut player = player_of(&lines);
        assert_eq!(settle(&mut player), 7);
    }

    #[test]
    fn a_recording_of_nothing_is_at_its_end_from_the_start() {
        let mut player = player_of("");
        assert_eq!(player.length(), Duration::ZERO);
        assert_eq!(player.due_in(), None);
        assert!(!player.advance(SECOND));
        player.seek(SECOND);
        assert_eq!(player.position(), Duration::ZERO);
        assert_eq!(player.due_in(), None);
        assert_eq!(rows(&mut player), ["", "", "", ""]);
    }

    #[test]
    fn a_recording_that_was_read_from_is_played_from_its_start() {
        let mut recording = recording_of(format!("{HEADER}{FOUR}").as_bytes());
        recording.next_entry();
        recording.next_entry();
        let mut player = Player::new(recording, HISTORY);
        player.advance(Duration::ZERO);
        assert_eq!(rows(&mut player)[0], "one");
    }
}
