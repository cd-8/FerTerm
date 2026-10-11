//! Which keys pick which hint.
//!
//! A label is a few keys of an alphabet. No label is the start of another,
//! so the last key of a label always settles it: nothing has to wait for a
//! further key or for a pause.
//!
//! With no more hints than the alphabet has keys, every label is one key,
//! in the order of the alphabet. With more, some keys have to lead on to
//! longer labels instead of being labels themselves. As few of them as will
//! do are given up for that, and they are the last of the alphabet, so the
//! keys that come first in it stay labels by themselves:
//!
//! ```text
//! the keys a s d f, for seven hints:    a   s   d   fa   fs   fd   ff
//!                   for eight:          a   s   da  ds   dd   df   fa   fs
//! ```
//!
//! No label is more than one key longer than another, and the shorter ones
//! go to the hints that come first.

use super::ALPHABET;

/// The labels of a number of hints, the first hint's first.
#[derive(Clone, Debug, Default)]
pub struct Labels {
    /// Every label, end to end.
    keys: String,
    /// Where each label ends in `keys`. It starts where the one before it
    /// ends.
    ends: Vec<u32>,
}

impl Labels {
    /// Labels for `count` hints, of the keys of `alphabet` in the order
    /// they are in: the keys that are easiest to reach go first.
    ///
    /// A key that is in `alphabet` twice counts once, and a blank or a
    /// control character is not a key, since a label has to show. An
    /// alphabet of fewer than two keys could tell no two hints apart, so
    /// [`ALPHABET`] is used in its place.
    pub fn new(alphabet: &str, count: usize) -> Labels {
        let mut keys = keys_of(alphabet);
        if keys.len() < 2 {
            keys = keys_of(ALPHABET);
        }
        let mut labels = Labels::default();
        if count == 0 {
            return labels;
        }

        // The least length at which there are enough labels of one length,
        // and how many there are of the length below it.
        let (mut length, mut shorter) = (1, 1_usize);
        while shorter.saturating_mul(keys.len()) < count {
            shorter = shorter.saturating_mul(keys.len());
            length += 1;
        }
        // Every one of the shorter labels that leads on to longer ones is
        // a label less and as many more as there are keys.
        let leading = if length == 1 {
            // What is shorter than one key is no label.
            1
        } else {
            (count - shorter).div_ceil(keys.len() - 1)
        };
        let short = shorter - leading;
        for index in 0..count.min(short) {
            labels.push(&keys, index, length - 1);
        }
        // The longer ones follow on from the shorter ones in the order of
        // the alphabet, which makes them start with the keys given up.
        for index in 0..count.saturating_sub(short) {
            labels.push(&keys, short * keys.len() + index, length);
        }
        labels
    }

    /// The label of hint `index`, counted from 0. Nothing for a hint past
    /// the last.
    pub fn get(&self, index: usize) -> &str {
        let end = |index: usize| self.ends.get(index).map(|&end| end as usize);
        let start = match index.checked_sub(1) {
            Some(before) => end(before),
            None => Some(0),
        };
        let label = start.zip(end(index));
        label.map_or("", |(start, end)| &self.keys[start..end])
    }

    /// How many hints have a label.
    pub fn len(&self) -> usize {
        self.ends.len()
    }

    /// Adds the label that is number `value` among those of `length` keys,
    /// in the order of the alphabet: `value` written in the keys as digits.
    fn push(&mut self, keys: &[char], mut value: usize, length: usize) {
        let mut place = keys.len().pow(length as u32 - 1);
        for _ in 0..length {
            self.keys.push(keys[value / place % keys.len()]);
            value %= place;
            place = (place / keys.len()).max(1);
        }
        self.ends.push(self.keys.len() as u32);
    }
}

/// The keys of an alphabet, each once, in the order they are first in it.
fn keys_of(alphabet: &str) -> Vec<char> {
    let mut keys = Vec::new();
    for key in alphabet.chars() {
        if !key.is_whitespace() && !key.is_control() && !keys.contains(&key) {
            keys.push(key);
        }
    }
    keys
}

#[cfg(test)]
mod tests {
    use super::super::MOST;
    use super::*;

    fn labels(alphabet: &str, count: usize) -> Vec<String> {
        let labels = Labels::new(alphabet, count);
        assert_eq!(labels.len(), count);
        (0..count)
            .map(|index| labels.get(index).to_owned())
            .collect()
    }

    /// Checks all that is promised of the labels for `count` hints.
    fn assert_sound(alphabet: &str, count: usize) {
        let labels = labels(alphabet, count);
        let what = format!("{count} labels of `{alphabet}`");
        // The keys in use, which other tests hold to be these.
        let mut keys = keys_of(alphabet);
        if keys.len() < 2 {
            keys = keys_of(ALPHABET);
        }
        let length = |label: &String| label.chars().count();

        for (index, label) in labels.iter().enumerate() {
            assert!(!label.is_empty(), "label {index} of {what}");
            assert!(label.chars().all(|key| keys.contains(&key)), "{label}");
            // None is the start of another, and so none is another.
            for other in &labels[index + 1..] {
                assert!(!other.starts_with(label.as_str()), "{label}, {other}");
                assert!(!label.starts_with(other.as_str()), "{label}, {other}");
            }
        }
        // The shorter ones come first, and none is much longer.
        assert!(labels.is_sorted_by_key(length), "{what}");
        let (shortest, longest) = (labels.first().map(length), labels.last().map(length));
        assert!(longest <= shortest.map(|shortest| shortest + 1), "{what}");

        // No fewer keys would do: one more of the shorter labels would
        // leave too few longer ones for the rest.
        let Some(longest) = longest else {
            return;
        };
        let short = labels
            .iter()
            .filter(|label| length(label) < longest)
            .count();
        if longest > 1 {
            let all_short = keys.len().pow(longest as u32 - 1);
            let room = (all_short - short - 1) * keys.len();
            assert!(room < count - short - 1, "{what} could be shorter");
        }
    }

    #[test]
    fn as_many_hints_as_keys_have_a_key_each_in_the_order_of_the_alphabet() {
        assert_eq!(labels("asdf", 1), ["a"]);
        assert_eq!(labels("asdf", 3), ["a", "s", "d"]);
        assert_eq!(labels("asdf", 4), ["a", "s", "d", "f"]);
        let all: Vec<String> = ALPHABET.chars().map(String::from).collect();
        assert_eq!(labels(ALPHABET, 26), all);
        assert_eq!(labels("asdf", 0), [] as [&str; 0]);
    }

    #[test]
    fn more_hints_than_keys_give_up_the_last_keys_to_longer_labels() {
        assert_eq!(labels("asdf", 5), ["a", "s", "d", "fa", "fs"]);
        assert_eq!(labels("asdf", 7), ["a", "s", "d", "fa", "fs", "fd", "ff"]);
        assert_eq!(
            labels("asdf", 8),
            ["a", "s", "da", "ds", "dd", "df", "fa", "fs"]
        );
        // One more than the alphabet costs one key, and no more.
        let labels = labels(ALPHABET, 27);
        assert_eq!(
            labels[..25],
            ALPHABET.chars().map(String::from).collect::<Vec<_>>()[..25]
        );
        assert_eq!(labels[25..], ["ma", "ms"]);
    }

    #[test]
    fn when_every_key_leads_on_the_labels_are_all_of_one_length() {
        let two = labels("asdf", 16);
        assert_eq!(two[..5], ["aa", "as", "ad", "af", "sa"]);
        assert_eq!(two[15], "ff");
        // And past that, the last of them leads on again.
        let three = labels("asdf", 17);
        assert_eq!(three[..2], ["aa", "as"]);
        assert_eq!(three[14..], ["fd", "ffa", "ffs"]);
    }

    #[test]
    fn labels_are_sound_for_every_number_of_hints_there_can_be() {
        for count in 0..=MOST + 30 {
            assert_sound(ALPHABET, count);
        }
        // Few keys make long labels, and they are sound all the same.
        for alphabet in ["ab", "asd", "asdfghjkl"] {
            for count in (0..=120).chain([MOST - 1, MOST, MOST + 1]) {
                assert_sound(alphabet, count);
            }
        }
        assert_eq!(labels("ab", MOST).last().unwrap().chars().count(), 10);
        assert_eq!(labels(ALPHABET, MOST).last().unwrap(), "mm");
    }

    #[test]
    fn a_key_given_twice_counts_once_and_what_does_not_show_is_no_key() {
        assert_eq!(labels("aabbcab", 3), ["a", "b", "c"]);
        assert_eq!(labels("a s\td\n\u{7}f", 4), ["a", "s", "d", "f"]);
        assert_eq!(labels("aAä", 3), ["a", "A", "ä"]);
        // Keys of more than one byte make labels as any others do.
        assert_eq!(labels("éü", 3), ["é", "üé", "üü"]);
        assert_sound("éüñ世", 40);
    }

    #[test]
    fn an_alphabet_that_could_tell_no_two_hints_apart_gives_way_to_the_built_in_one() {
        for alphabet in ["", "a", "aaa", " \t", "x "] {
            assert_eq!(labels(alphabet, 3), ["a", "s", "d"], "`{alphabet}`");
            assert_sound(alphabet, 40);
        }
    }

    #[test]
    fn a_hint_past_the_last_has_no_label() {
        let labels = Labels::new("asdf", 5);
        assert_eq!(labels.get(4), "fs");
        assert_eq!(labels.get(5), "");
        assert_eq!(labels.get(usize::MAX), "");
        assert_eq!(Labels::new("asdf", 0).get(0), "");
    }

    #[test]
    fn the_built_in_alphabet_is_the_home_row_first() {
        assert!(ALPHABET.starts_with("asdfghjkl"));
        assert_eq!(keys_of(ALPHABET).len(), 26);
        assert!(ALPHABET.chars().all(|key| key.is_ascii_lowercase()));
    }
}
