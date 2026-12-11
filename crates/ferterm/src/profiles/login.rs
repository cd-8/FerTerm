//! Login scripts: what a profile sends, one thing after another, in answer
//! to what its program prints.
//!
//! A script is a list of steps, each saying what to wait for and what to
//! send when it comes: `login:`, then `admin`; `Password:`, then whatever
//! the program wants. It is plain text kept in a plain file, so it is no
//! place for a secret. An SSH connection has keys and an agent for that, and
//! a script is for what a device asks of anybody: a user name, a menu choice,
//! a command that every session starts with.
//!
//! A [`Script`] is a pure value: it is given what the program printed and
//! the time, and says what is to be sent. Nothing here reads from a program
//! or writes to one, and no timer runs. What a pane does with it is for the
//! pane.
//!
//! # What is watched
//!
//! The text that the program prints, and not the screen: the escape
//! sequences that colour it, move the cursor or set the title of the window
//! are taken out first, so that a prompt in colour is found as one that is
//! not. The text is not kept: only as much of its end as a match could still
//! be cut off in the middle of, which is a little less than the longest text
//! waited for. It is found across reads however they come, and a character
//! or an escape sequence that a read ends in the middle of is put together.
//!
//! # What a step does
//!
//! A script waits for the first step's text and sends what that step says,
//! and then waits for the next step's, in what is printed after it. A text
//! that was printed earlier is not waited for again. An empty text is the next
//! thing that is printed, whatever it is.
//!
//! A step that is optional may never come: if the text of a step after it
//! shows up first, that one is taken and the optional one is passed over for
//! good. If the optional step's text shows up first, or at the same place, it
//! is taken as any other step is. So a host key question that only a new host
//! asks can be answered without making a script wait for it on a host that
//! has been seen.
//!
//! # When a script ends
//!
//! After its last step. After 30 seconds in which no step came: that is
//! counted from the start of the program, or from when a connection was
//! made, and from the last step, and it is looked at when the program prints
//! next, not by a timer, so a program that prints nothing costs nothing. And
//! whenever the pane starts its program again, which makes a new script that
//! begins at the first step again.

use std::time::{Duration, Instant};

/// How long a script waits for its program to print what the next step is
/// waiting for, before it gives up on all the steps that are left.
pub const GIVE_UP_AFTER: Duration = Duration::from_secs(30);

/// One thing to wait for and what to send when it has come.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LoginStep {
    /// The text to wait for in what the program prints. Empty is whatever is
    /// printed next.
    pub expect: String,
    /// What is sent, as if it were typed: a new line is `\r`, which is what
    /// Enter sends.
    pub send: String,
    /// Whether the step may never come: it is passed over if the text of a
    /// step after it comes first.
    pub optional: bool,
}

/// A login script that is under way: which of its steps it waits for, and the
/// end of what was printed that no step has used up.
#[derive(Debug)]
pub struct Script {
    steps: Vec<LoginStep>,
    /// The step that is waited for, and the ones after it that it may be
    /// passed over for. All steps are done when this is past the last.
    next: usize,
    /// The end of the text that was printed since the last step came.
    tail: String,
    /// Takes the escape sequences out of what is printed.
    plain: Plain,
    /// When the script began, or last came a step on.
    moved: Instant,
}

impl Script {
    /// A script of `steps` that begins at `now`.
    pub fn new(steps: &[LoginStep], now: Instant) -> Script {
        Script {
            steps: steps.to_vec(),
            next: 0,
            tail: String::new(),
            plain: Plain::default(),
            moved: now,
        }
    }

    /// Whether there is nothing more to wait for: the last step is done, or
    /// the script gave up.
    pub fn is_over(&self) -> bool {
        self.next >= self.steps.len()
    }

    /// Says that the program began only at `now`, which is later than the
    /// script did: a connection that took a while to be made. The time that
    /// it has to give up in is counted from here.
    pub fn began(&mut self, now: Instant) {
        self.moved = now;
    }

    /// Takes what the program printed, `output`, at `now`, and returns what
    /// is to be sent in answer, in order: nothing, or what one step or more
    /// say. A step that is waited for is done by text that comes after the
    /// one before it, so a single read of output can finish several.
    ///
    /// A script that has been without a step for [`GIVE_UP_AFTER`] gives up
    /// when it is given output, and sends nothing.
    pub fn feed(&mut self, now: Instant, output: &[u8]) -> Vec<String> {
        if self.is_over() {
            return Vec::new();
        }
        if now.saturating_duration_since(self.moved) > GIVE_UP_AFTER {
            self.finish();
            return Vec::new();
        }
        self.plain.text(output, &mut self.tail);
        let mut sends = Vec::new();
        while !self.is_over()
            && let Some((step, end)) = self.find()
        {
            sends.push(self.steps[step].send.clone());
            self.tail.drain(..end);
            self.next = step + 1;
            self.moved = now;
        }
        if self.is_over() {
            self.finish();
        } else {
            self.trim();
        }
        sends
    }

    /// The step that comes next in the tail, and where its text ends there.
    /// That is the waited-for step, or one that follows it through steps
    /// that are optional, whichever has its text first. At a place where
    /// two have it, the earlier of the two.
    fn find(&self) -> Option<(usize, usize)> {
        let mut best: Option<(usize, usize, usize)> = None;
        for (index, step) in self.steps.iter().enumerate().skip(self.next) {
            let found = match step.expect.as_str() {
                "" => (!self.tail.is_empty()).then_some((0, self.tail.len())),
                expect => self
                    .tail
                    .find(expect)
                    .map(|start| (start, start + expect.len())),
            };
            if let Some((start, end)) = found
                && best.is_none_or(|(first, _, _)| start < first)
            {
                best = Some((start, end, index));
            }
            if !step.optional {
                break;
            }
        }
        best.map(|(_, end, step)| (step, end))
    }

    /// Cuts the tail down to as much of its end as the text of a step could
    /// start in, so that what a read ends in the middle of is found whole
    /// after the next, and nothing else is kept.
    fn trim(&mut self) {
        let longest = self.steps[self.next..]
            .iter()
            .map(|step| step.expect.len())
            .max();
        let keep = longest.unwrap_or(0).saturating_sub(1);
        let mut cut = self.tail.len().saturating_sub(keep);
        // A text starts on a character, so what is cut stays whole ones.
        while !self.tail.is_char_boundary(cut) {
            cut += 1;
        }
        self.tail.drain(..cut);
    }

    /// Ends the script, and lets go of what it kept.
    fn finish(&mut self) {
        self.next = self.steps.len();
        self.tail = String::new();
    }
}

/// Turns what a program prints into the text that it shows, as far as a script
/// goes by that: the escape sequences are taken out, and so are the control
/// characters other than the new line, the carriage return and the tab. What
/// ends a read in the middle of either is kept for the next.
#[derive(Debug, Default)]
struct Plain {
    state: State,
    /// Bytes of text that are not decoded yet: the end of a character that
    /// the last read cut short.
    partial: Vec<u8>,
}

/// Where in an escape sequence the bytes have come to.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum State {
    #[default]
    Text,
    /// After the escape character itself.
    Escape,
    /// After the escape character and the bytes that go between it and the
    /// last one, as in the one that picks a character set.
    Intermediates,
    /// In a sequence that starts with a bracket, up to its final byte.
    Csi,
    /// In a string that ends with a bell or with the escape character and a
    /// backslash: a title, a link, a device control string.
    String,
    /// In such a string, right after an escape character.
    StringEscape,
}

impl Plain {
    /// Adds to `text` what `bytes` show.
    fn text(&mut self, bytes: &[u8], text: &mut String) {
        for &byte in bytes {
            self.state = match (self.state, byte) {
                (State::Text, 0x1b) => State::Escape,
                (State::Text, b'\n' | b'\r' | b'\t') => {
                    self.partial.push(byte);
                    State::Text
                }
                (State::Text, 0..=0x1f | 0x7f) => State::Text,
                (State::Text, _) => {
                    self.partial.push(byte);
                    State::Text
                }

                (State::Escape, b'[') => State::Csi,
                (State::Escape, b']' | b'P' | b'X' | b'^' | b'_') => State::String,
                (State::Escape, 0x20..=0x2f) => State::Intermediates,
                (State::Escape, 0x1b) => State::Escape,
                (State::Escape, _) => State::Text,

                (State::Intermediates, 0x20..=0x2f) => State::Intermediates,
                (State::Intermediates, 0x1b) => State::Escape,
                (State::Intermediates, _) => State::Text,

                (State::Csi, 0x40..=0x7e) => State::Text,
                (State::Csi, 0x1b) => State::Escape,
                (State::Csi, _) => State::Csi,

                (State::String, 0x07) => State::Text,
                (State::String, 0x1b) => State::StringEscape,
                (State::String, _) => State::String,

                (State::StringEscape, b'\\') => State::Text,
                (State::StringEscape, 0x1b) => State::StringEscape,
                (State::StringEscape, _) => State::String,
            };
        }
        self.decode(text);
    }

    /// Moves the bytes of text that make whole characters to `text`. A
    /// byte that is no character is a replacement character, and the end of
    /// one that may be completed by the next read is kept.
    fn decode(&mut self, text: &mut String) {
        loop {
            let error = match std::str::from_utf8(&self.partial) {
                Ok(valid) => {
                    text.push_str(valid);
                    self.partial.clear();
                    return;
                }
                Err(error) => error,
            };
            let valid = error.valid_up_to();
            text.push_str(&String::from_utf8_lossy(&self.partial[..valid]));
            match error.error_len() {
                None => {
                    self.partial.drain(..valid);
                    return;
                }
                Some(bad) => {
                    text.push(char::REPLACEMENT_CHARACTER);
                    self.partial.drain(..valid + bad);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn step(expect: &str, send: &str) -> LoginStep {
        LoginStep {
            expect: expect.to_owned(),
            send: send.to_owned(),
            optional: false,
        }
    }

    fn optional(expect: &str, send: &str) -> LoginStep {
        LoginStep {
            optional: true,
            ..step(expect, send)
        }
    }

    /// A script of `steps` that began at `start`.
    fn begun(steps: &[LoginStep]) -> (Script, Instant) {
        let start = Instant::now();
        (Script::new(steps, start), start)
    }

    /// What the script sends for each read, at the time it began.
    fn sends(script: &mut Script, at: Instant, reads: &[&[u8]]) -> Vec<Vec<String>> {
        reads.iter().map(|read| script.feed(at, read)).collect()
    }

    fn said(sends: &[&str]) -> Vec<String> {
        sends.iter().map(|send| (*send).to_owned()).collect()
    }

    #[test]
    fn a_step_is_sent_when_its_text_comes_and_not_before() {
        let (mut script, at) = begun(&[step("login:", "admin\r")]);
        assert_eq!(script.feed(at, b"Welcome to the switch\r\n"), said(&[]));
        assert_eq!(script.feed(at, b"login: "), said(&["admin\r"]));
        assert!(script.is_over());
    }

    #[test]
    fn text_that_is_cut_by_the_end_of_a_read_is_found_across_reads() {
        let (mut script, at) = begun(&[step("login:", "admin\r")]);
        let all = sends(&mut script, at, &[b"Welcome\r\nlo", b"g", b"in", b": "]);
        assert_eq!(all, [said(&[]), said(&[]), said(&[]), said(&["admin\r"])]);
    }

    #[test]
    fn what_is_kept_between_reads_is_only_the_end_a_match_could_start_in() {
        let (mut script, at) = begun(&[step("login:", "x"), step("Password:", "y")]);
        for _ in 0..1000 {
            assert!(script.feed(at, &[b'a'; 1000]).is_empty());
            // One less than the longest text that is waited for.
            assert!(script.tail.len() < "Password:".len());
        }
        // And what is there is the end of what was printed.
        assert_eq!(script.tail, "aaaaaaaa");
        assert_eq!(script.feed(at, b"login:"), said(&["x"]));
        assert_eq!(script.feed(at, b"Pass"), said(&[]));
        assert_eq!(script.feed(at, b"word:"), said(&["y"]));
    }

    #[test]
    fn the_end_that_is_kept_never_cuts_a_character_in_two() {
        let (mut script, at) = begun(&[step("\u{e9}\u{e9}z", "x")]);
        assert!(
            script
                .feed(at, "\u{e9}\u{e9}\u{e9}\u{e9}".as_bytes())
                .is_empty()
        );
        assert!(script.tail.len() < "\u{e9}\u{e9}z".len());
        assert_eq!(script.feed(at, b"z"), said(&["x"]));
    }

    #[test]
    fn a_character_that_a_read_ends_in_the_middle_of_is_put_together() {
        let (mut script, at) = begun(&[step("caf\u{e9}:", "x")]);
        let all = sends(&mut script, at, &[b"caf\xc3", b"\xa9", b":"]);
        assert_eq!(all, [said(&[]), said(&[]), said(&["x"])]);
    }

    #[test]
    fn bytes_that_are_no_text_do_not_stop_the_text_after_them() {
        let (mut script, at) = begun(&[step("ok", "x")]);
        assert_eq!(script.feed(at, b"\xff\xfe junk \x80 ok"), said(&["x"]));
    }

    #[test]
    fn colours_and_movements_are_taken_out_of_what_is_waited_for() {
        let (mut script, at) = begun(&[step("login: ", "admin\r")]);
        let colourful = b"\x1b[1;32mlog\x1b[0m\x1b[Kin:\x1b[m ";
        assert_eq!(script.feed(at, colourful), said(&["admin\r"]));
    }

    #[test]
    fn an_escape_sequence_that_a_read_ends_in_is_taken_out_whole() {
        let (mut script, at) = begun(&[step("login:", "admin\r")]);
        let all = sends(
            &mut script,
            at,
            &[b"\x1b", b"[1;3", b"2mlogin", b"\x1b[0", b"m:"],
        );
        let sent: Vec<_> = all.into_iter().flatten().collect();
        assert_eq!(sent, said(&["admin\r"]));
        // None of its bytes is text.
        let (mut script, at) = begun(&[step("[0m", "x")]);
        assert!(script.feed(at, b"a\x1b[0m").is_empty());
        assert!(script.feed(at, b"\x1b[0").is_empty());
        assert!(script.feed(at, b"m b").is_empty());
    }

    #[test]
    fn strings_for_the_window_are_not_text() {
        let (mut script, at) = begun(&[step("login:", "admin\r")]);
        // A title that says the very thing, ended by a bell and by ESC \.
        assert!(script.feed(at, b"\x1b]0;login: nothing\x07").is_empty());
        assert!(script.feed(at, b"\x1b]8;;http://login:\x1b\\").is_empty());
        assert!(script.feed(at, b"\x1bPlogin:\x1b\\").is_empty());
        // A string that a read ends in the middle of.
        assert!(script.feed(at, b"\x1b]2;login").is_empty());
        assert!(script.feed(at, b": a\x07").is_empty());
        assert_eq!(script.tail, "");
        assert_eq!(script.feed(at, b"login:"), said(&["admin\r"]));
    }

    #[test]
    fn a_character_set_and_a_lone_escape_are_taken_out_too() {
        let (mut script, at) = begun(&[step("ab", "x")]);
        assert_eq!(script.feed(at, b"a\x1b(Bb"), said(&["x"]));
        let (mut script, at) = begun(&[step("ab", "x")]);
        assert_eq!(script.feed(at, b"a\x1b7\x1b=b"), said(&["x"]));
    }

    #[test]
    fn control_characters_other_than_the_new_line_are_not_text() {
        let (mut script, at) = begun(&[step("a b\r\nc", "x")]);
        assert!(script.feed(at, b"a\x07 \x08b").is_empty());
        assert_eq!(script.feed(at, b"\r\nc"), said(&["x"]));
    }

    #[test]
    fn each_step_waits_for_text_that_comes_after_the_step_before_it() {
        let (mut script, at) = begun(&[step("login:", "admin\r"), step("Password:", "pw\r")]);
        // The second step's text, first: nothing to do for it yet.
        assert!(script.feed(at, b"Password: ").is_empty());
        assert_eq!(script.feed(at, b"login: "), said(&["admin\r"]));
        // And the text of the first, again, is not waited for any more.
        assert!(script.feed(at, b"login: ").is_empty());
        assert_eq!(script.feed(at, b"Password: "), said(&["pw\r"]));
        assert!(script.is_over());
    }

    #[test]
    fn a_read_that_has_the_text_of_several_steps_finishes_them_in_order() {
        let steps = [step("one", "1"), step("two", "2"), step("three", "3")];
        let (mut script, at) = begun(&steps);
        assert_eq!(script.feed(at, b"one two"), said(&["1", "2"]));
        assert_eq!(script.feed(at, b" three"), said(&["3"]));
        // The text of a step is used up by it.
        let (mut script, at) = begun(&[step("$ ", "a"), step("$ ", "b")]);
        assert_eq!(script.feed(at, b"$ "), said(&["a"]));
        assert_eq!(script.feed(at, b"$ "), said(&["b"]));
    }

    #[test]
    fn an_optional_step_is_passed_over_if_the_text_of_a_step_after_it_comes_first() {
        let steps = [
            optional("continue connecting?", "yes\r"),
            step("Password:", "pw\r"),
        ];
        let (mut script, at) = begun(&steps);
        assert_eq!(script.feed(at, b"Password: "), said(&["pw\r"]));
        assert!(script.is_over());
        // It is passed over for good: its text, later, is nothing.
        assert!(script.feed(at, b"continue connecting?").is_empty());
    }

    #[test]
    fn an_optional_step_is_done_when_its_text_comes_first() {
        let steps = [
            optional("continue connecting?", "yes\r"),
            step("Password:", "pw\r"),
        ];
        let (mut script, at) = begun(&steps);
        let all = sends(
            &mut script,
            at,
            &[
                b"Are you sure you want to continue connecting? ",
                b"Password: ",
            ],
        );
        assert_eq!(all, [said(&["yes\r"]), said(&["pw\r"])]);
        // Both in one read.
        let (mut script, at) = begun(&steps);
        assert_eq!(
            script.feed(at, b"continue connecting? Password:"),
            said(&["yes\r", "pw\r"])
        );
    }

    #[test]
    fn a_run_of_optional_steps_is_passed_over_by_the_step_after_them() {
        let steps = [
            optional("a", "A"),
            optional("b", "B"),
            step("c", "C"),
            step("d", "D"),
        ];
        let (mut script, at) = begun(&steps);
        assert_eq!(script.feed(at, b"c"), said(&["C"]));
        assert_eq!(script.feed(at, b"d"), said(&["D"]));
        // Or the second of them is, for the third.
        let (mut script, at) = begun(&steps);
        assert_eq!(script.feed(at, b"a c"), said(&["A", "C"]));
        let (mut script, at) = begun(&steps);
        assert_eq!(script.feed(at, b"b c"), said(&["B", "C"]));
    }

    #[test]
    fn a_step_that_is_not_optional_is_waited_for_whatever_comes_first_after_it() {
        let steps = [step("a", "A"), optional("b", "B")];
        let (mut script, at) = begun(&steps);
        // Nothing comes before the first, and an optional last one is taken.
        assert_eq!(script.feed(at, b"b b a"), said(&["A"]));
        assert_eq!(script.feed(at, b"b"), said(&["B"]));
        assert!(script.is_over());
    }

    #[test]
    fn the_same_text_for_an_optional_step_and_the_next_goes_to_the_optional_one() {
        let steps = [optional("$", "A"), step("$", "B")];
        let (mut script, at) = begun(&steps);
        assert_eq!(script.feed(at, b"$"), said(&["A"]));
        assert_eq!(script.feed(at, b"$"), said(&["B"]));
    }

    #[test]
    fn an_empty_text_is_the_first_thing_that_is_printed() {
        let steps = [step("", "first\r"), step("", "second\r"), step("go", "x")];
        let (mut script, at) = begun(&steps);
        assert!(script.feed(at, b"").is_empty());
        // Nothing that is shown is nothing.
        assert!(script.feed(at, b"\x1b[2J").is_empty());
        assert_eq!(script.feed(at, b"hello"), said(&["first\r"]));
        assert_eq!(script.feed(at, b"."), said(&["second\r"]));
        assert_eq!(script.feed(at, b"go"), said(&["x"]));
    }

    #[test]
    fn a_script_without_steps_is_over_and_sends_nothing() {
        let (mut script, at) = begun(&[]);
        assert!(script.is_over());
        assert!(script.feed(at, b"login:").is_empty());
    }

    #[test]
    fn a_script_stops_after_its_last_step() {
        let (mut script, at) = begun(&[step("a", "A")]);
        assert_eq!(script.feed(at, b"a"), said(&["A"]));
        assert!(script.is_over());
        assert!(script.feed(at, b"a").is_empty());
        assert!(script.tail.is_empty());
    }

    #[test]
    fn a_script_gives_up_after_30_seconds_without_a_step() {
        let steps = [step("login:", "admin\r"), step("Password:", "pw\r")];
        let (mut script, start) = begun(&steps);
        let just_in_time = start + GIVE_UP_AFTER;
        assert_eq!(script.feed(just_in_time, b"login:"), said(&["admin\r"]));

        // It is the time since the last step that counts, and not since the
        // start of the program.
        let later = just_in_time + Duration::from_secs(29);
        assert_eq!(script.feed(later, b"Password:"), said(&["pw\r"]));

        let (mut script, start) = begun(&steps);
        let too_late = start + GIVE_UP_AFTER + Duration::from_millis(1);
        assert!(script.feed(too_late, b"login:").is_empty());
        assert!(script.is_over());
        assert!(script.feed(too_late, b"Password:").is_empty());
    }

    #[test]
    fn output_that_matches_nothing_is_no_progress() {
        let (mut script, start) = begun(&[step("login:", "admin\r")]);
        let mut at = start;
        for _ in 0..4 {
            at += Duration::from_secs(8);
            assert!(script.feed(at, b"banner banner banner").is_empty());
        }
        assert!(script.is_over());
        assert!(script.feed(at, b"login:").is_empty());
    }

    #[test]
    fn a_script_that_began_when_the_connection_was_made_counts_from_then() {
        let (mut script, start) = begun(&[step("login:", "admin\r")]);
        let connected = start + Duration::from_secs(100);
        script.began(connected);
        let at = connected + Duration::from_secs(20);
        assert_eq!(script.feed(at, b"login:"), said(&["admin\r"]));
    }

    #[test]
    fn a_new_script_begins_again_at_the_first_step() {
        let steps = [step("login:", "admin\r"), step("$ ", "ls\r")];
        let (mut script, at) = begun(&steps);
        assert_eq!(script.feed(at, b"login: $ "), said(&["admin\r", "ls\r"]));
        assert!(script.is_over());
        let mut again = Script::new(&steps, at);
        assert_eq!(again.feed(at, b"login: "), said(&["admin\r"]));
    }
}
