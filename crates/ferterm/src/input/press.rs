//! A single key press, and the text notation for writing presses down.

use std::fmt::{self, Write};
use std::str::FromStr;

use ferterm_core::{Key, Mods};

/// A key pressed together with its modifiers, in the form bindings are matched
/// on: two presses are equal exactly when they trigger the same binding.
///
/// # Notation
///
/// `FromStr` and `Display` share one notation, the one bindings are written in:
/// any of `ctrl+`, `shift+`, `alt+` and `super+`, then a key. The key is a name
/// (`space`, `enter`, `tab`, `esc`, `backspace`, `up`, `down`, `left`, `right`,
/// `home`, `end`, `pageup`, `pagedown`, `insert`, `delete`, `f1` to `f12`) or
/// any other single character, which stands for itself: `g`, `G`, `$`, `+`.
/// Names are lower case.
///
/// # Shift
///
/// A typed character already says whether Shift was held (`g` or `G`, `4` or
/// `$`), so Shift is never kept next to one: the event `Char('G')` with `SHIFT`
/// and the notations `G` and `shift+g` are all the same press. In notation,
/// `shift+` is accepted before a letter and upper-cases it, which is how
/// `ctrl+shift+c` is written. Before any other character it is an error, since
/// what Shift turns `4` or `=` into depends on the keyboard layout; the shifted
/// character has to be written instead. Space and the named keys do not change
/// under Shift, so there it is significant and kept: `shift+tab`,
/// `ctrl+shift+space`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct KeyPress {
    key: Key,
    /// Never contains `SHIFT` when `key` is a character other than space.
    mods: Mods,
}

impl KeyPress {
    /// Makes a press from a key event, as described by the core's `Key`
    /// contract: a `Char` holds the character as typed and `mods` still
    /// reports `SHIFT`.
    pub fn new(key: Key, mods: Mods) -> Self {
        let mods = match key {
            Key::Char(c) if c != ' ' => mods.difference(Mods::SHIFT),
            _ => mods,
        };
        KeyPress { key, mods }
    }

    /// The key that was pressed.
    pub fn key(self) -> Key {
        self.key
    }

    /// The modifiers that distinguish this press from others of the same key.
    /// `SHIFT` is absent for characters other than space, whatever the event
    /// reported: these serve to match bindings, not to encode the key for the
    /// shell.
    pub fn mods(self) -> Mods {
        self.mods
    }
}

/// The modifiers in the order they are written.
const MODIFIERS: [(&str, Mods); 4] = [
    ("ctrl", Mods::CTRL),
    ("shift", Mods::SHIFT),
    ("alt", Mods::ALT),
    ("super", Mods::SUPER),
];

/// The keys that are written as a name rather than as the character they type.
const NAMED_KEYS: [(&str, Key); 27] = [
    ("space", Key::Char(' ')),
    ("enter", Key::Enter),
    ("tab", Key::Tab),
    ("esc", Key::Escape),
    ("backspace", Key::Backspace),
    ("up", Key::Up),
    ("down", Key::Down),
    ("left", Key::Left),
    ("right", Key::Right),
    ("home", Key::Home),
    ("end", Key::End),
    ("pageup", Key::PageUp),
    ("pagedown", Key::PageDown),
    ("insert", Key::Insert),
    ("delete", Key::Delete),
    ("f1", Key::F(1)),
    ("f2", Key::F(2)),
    ("f3", Key::F(3)),
    ("f4", Key::F(4)),
    ("f5", Key::F(5)),
    ("f6", Key::F(6)),
    ("f7", Key::F(7)),
    ("f8", Key::F(8)),
    ("f9", Key::F(9)),
    ("f10", Key::F(10)),
    ("f11", Key::F(11)),
    ("f12", Key::F(12)),
];

/// What Shift turns the character `c` into, when that is the same on every
/// keyboard layout: a letter becomes its upper case. `None` for the rest.
fn shifted(c: char) -> Option<char> {
    if c.is_uppercase() {
        return Some(c);
    }
    let mut upper = c.to_uppercase();
    match (upper.next(), upper.next()) {
        (Some(upper), None) if upper != c => Some(upper),
        _ => None,
    }
}

/// The inverse of [`shifted`]: the letter that Shift turns into `c`.
fn unshifted(c: char) -> Option<char> {
    let mut lower = c.to_lowercase();
    match (lower.next(), lower.next()) {
        (Some(lower), None) if lower != c && shifted(lower) == Some(c) => Some(lower),
        _ => None,
    }
}

impl FromStr for KeyPress {
    type Err = KeyParseError;

    /// Parses one press written in the notation described on [`KeyPress`].
    fn from_str(text: &str) -> Result<Self, KeyParseError> {
        if text.is_empty() {
            return Err(KeyParseError::Empty);
        }

        // A modifier is only read as one when something follows its `+`, which
        // leaves `+` usable as a key: `ctrl++`.
        let mut mods = Mods::empty();
        let mut key_text = text;
        while let Some((name, rest)) = key_text.split_once('+') {
            let modifier = MODIFIERS.iter().find(|(modifier, _)| *modifier == name);
            match modifier {
                Some((_, modifier)) if !rest.is_empty() => {
                    mods |= *modifier;
                    key_text = rest;
                }
                _ => break,
            }
        }

        if let Some((_, key)) = NAMED_KEYS.iter().find(|(name, _)| *name == key_text) {
            return Ok(KeyPress::new(*key, mods));
        }
        let mut chars = key_text.chars();
        let c = match (chars.next(), chars.next()) {
            (Some(c), None) if !c.is_whitespace() => c,
            _ => return Err(KeyParseError::UnknownKey(key_text.to_owned())),
        };
        let c = if mods.contains(Mods::SHIFT) {
            shifted(c).ok_or(KeyParseError::ShiftedCharacter(c))?
        } else {
            c
        };
        Ok(KeyPress::new(Key::Char(c), mods))
    }
}

impl fmt::Display for KeyPress {
    /// Writes the press in the notation described on [`KeyPress`]. Parsing the
    /// result gives the press back.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // An upper-case letter under another modifier would read `ctrl+C`,
        // which looks like Ctrl+C. Spell the Shift out: `ctrl+shift+c`.
        let (key, mods) = match self.key {
            Key::Char(c) if !self.mods.is_empty() => match unshifted(c) {
                Some(lower) => (Key::Char(lower), self.mods | Mods::SHIFT),
                None => (self.key, self.mods),
            },
            _ => (self.key, self.mods),
        };

        for (name, modifier) in MODIFIERS {
            if mods.contains(modifier) {
                write!(f, "{name}+")?;
            }
        }
        match (NAMED_KEYS.iter().find(|(_, named)| *named == key), key) {
            (Some((name, _)), _) => f.write_str(name),
            (None, Key::Char(c)) => f.write_char(c),
            (None, Key::F(number)) => write!(f, "f{number}"),
            // A key the notation has no name for yet.
            (None, other) => write!(f, "{other:?}"),
        }
    }
}

/// Parses a key sequence: presses separated by spaces, as in `"g g"` or
/// `"ctrl+w v"`. The result is never empty.
pub(super) fn parse_sequence(text: &str) -> Result<Vec<KeyPress>, KeyParseError> {
    let presses: Vec<KeyPress> = text
        .split_whitespace()
        .map(str::parse)
        .collect::<Result<_, _>>()?;
    if presses.is_empty() {
        return Err(KeyParseError::Empty);
    }
    Ok(presses)
}

/// Writes a key sequence the way [`parse_sequence`] reads it.
pub(super) fn sequence_notation(presses: &[KeyPress]) -> String {
    let mut notation = String::new();
    for (index, press) in presses.iter().enumerate() {
        if index > 0 {
            notation.push(' ');
        }
        // Writing to a `String` cannot fail.
        let _ = write!(notation, "{press}");
    }
    notation
}

/// Why a piece of text is not key notation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum KeyParseError {
    /// There is no key in the text.
    Empty,
    /// What is left after the modifiers is neither a key name nor a single
    /// character. Holds that part of the text.
    UnknownKey(String),
    /// `shift+` in front of a character whose shifted form depends on the
    /// keyboard layout. Holds the character.
    ShiftedCharacter(char),
}

impl fmt::Display for KeyParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            KeyParseError::Empty => f.write_str("no key given"),
            KeyParseError::UnknownKey(key) => write!(
                f,
                "unknown key `{key}`: expected a key name such as `enter` or a single \
                 character, after any of `ctrl+`, `shift+`, `alt+`, `super+`, all in lower case"
            ),
            KeyParseError::ShiftedCharacter(c) => write!(
                f,
                "`shift+{c}` depends on the keyboard layout: write the character that \
                 Shift produces instead"
            ),
        }
    }
}

impl std::error::Error for KeyParseError {}

#[cfg(test)]
mod tests {
    use super::*;

    fn press(text: &str) -> KeyPress {
        text.parse()
            .unwrap_or_else(|error| panic!("`{text}`: {error}"))
    }

    fn error(text: &str) -> KeyParseError {
        match text.parse::<KeyPress>() {
            Ok(press) => panic!("`{text}` parsed as {press:?}"),
            Err(error) => error,
        }
    }

    const CTRL_SHIFT: Mods = Mods::CTRL.union(Mods::SHIFT);

    #[test]
    fn a_single_character_stands_for_itself() {
        for c in ['g', 'G', '0', '$', '/', '?', '=', '-', '+', 'é', 'ß', '日'] {
            let parsed = press(&c.to_string());
            assert_eq!(parsed.key(), Key::Char(c));
            assert_eq!(parsed.mods(), Mods::empty());
        }
    }

    #[test]
    fn named_keys_parse() {
        let expected = [
            ("space", Key::Char(' ')),
            ("enter", Key::Enter),
            ("tab", Key::Tab),
            ("esc", Key::Escape),
            ("backspace", Key::Backspace),
            ("up", Key::Up),
            ("down", Key::Down),
            ("left", Key::Left),
            ("right", Key::Right),
            ("home", Key::Home),
            ("end", Key::End),
            ("pageup", Key::PageUp),
            ("pagedown", Key::PageDown),
            ("insert", Key::Insert),
            ("delete", Key::Delete),
            ("f1", Key::F(1)),
            ("f9", Key::F(9)),
            ("f10", Key::F(10)),
            ("f12", Key::F(12)),
        ];
        for (name, key) in expected {
            assert_eq!(press(name), KeyPress::new(key, Mods::empty()), "{name}");
        }
    }

    #[test]
    fn modifiers_parse_in_any_order() {
        assert_eq!(press("ctrl+w"), KeyPress::new(Key::Char('w'), Mods::CTRL));
        assert_eq!(press("alt+enter"), KeyPress::new(Key::Enter, Mods::ALT));
        assert_eq!(press("super+f4"), KeyPress::new(Key::F(4), Mods::SUPER));
        assert_eq!(
            press("ctrl+shift+alt+super+up"),
            KeyPress::new(Key::Up, Mods::all())
        );
        assert_eq!(press("alt+ctrl+x"), press("ctrl+alt+x"));
        assert_eq!(press("shift+ctrl+c"), press("ctrl+shift+c"));
        assert_eq!(press("ctrl+ctrl+x"), press("ctrl+x"));
    }

    #[test]
    fn plus_and_minus_are_usable_as_keys() {
        assert_eq!(press("+"), KeyPress::new(Key::Char('+'), Mods::empty()));
        assert_eq!(press("ctrl++"), KeyPress::new(Key::Char('+'), Mods::CTRL));
        assert_eq!(press("ctrl+-"), KeyPress::new(Key::Char('-'), Mods::CTRL));
        assert_eq!(press("ctrl+="), KeyPress::new(Key::Char('='), Mods::CTRL));
        assert_eq!(
            press("ctrl+alt++"),
            KeyPress::new(Key::Char('+'), Mods::CTRL | Mods::ALT)
        );
    }

    #[test]
    fn modifiers_distinguish_presses() {
        assert_ne!(press("w"), press("ctrl+w"));
        assert_ne!(press("ctrl+w"), press("alt+w"));
        assert_ne!(press("g"), press("G"));
    }

    #[test]
    fn shift_before_a_letter_upper_cases_it() {
        assert_eq!(press("shift+g"), press("G"));
        assert_eq!(press("shift+G"), press("G"));
        assert_eq!(press("shift+é"), press("É"));
        assert_eq!(
            press("ctrl+shift+c"),
            KeyPress::new(Key::Char('C'), Mods::CTRL)
        );
        assert_eq!(press("ctrl+shift+c"), press("ctrl+C"));
        assert_ne!(press("ctrl+shift+c"), press("ctrl+c"));
    }

    #[test]
    fn shift_before_another_character_is_an_error() {
        assert_eq!(error("shift+1"), KeyParseError::ShiftedCharacter('1'));
        assert_eq!(error("shift+$"), KeyParseError::ShiftedCharacter('$'));
        assert_eq!(error("ctrl+shift+="), KeyParseError::ShiftedCharacter('='));
        assert_eq!(error("shift++"), KeyParseError::ShiftedCharacter('+'));
        // No single upper-case character, and no case at all.
        assert_eq!(error("shift+ß"), KeyParseError::ShiftedCharacter('ß'));
        assert_eq!(error("shift+日"), KeyParseError::ShiftedCharacter('日'));

        let message = error("ctrl+shift+=").to_string();
        assert!(message.contains("shift+="), "{message}");
        assert!(
            message.contains("write the character that Shift produces"),
            "{message}"
        );
    }

    #[test]
    fn shift_is_kept_for_space_and_named_keys() {
        assert_eq!(press("shift+tab"), KeyPress::new(Key::Tab, Mods::SHIFT));
        assert_ne!(press("shift+tab"), press("tab"));
        assert_eq!(
            press("ctrl+shift+space"),
            KeyPress::new(Key::Char(' '), CTRL_SHIFT)
        );
        assert_ne!(press("ctrl+shift+space"), press("ctrl+space"));
        assert_eq!(press("shift+f5").mods(), Mods::SHIFT);
    }

    #[test]
    fn text_that_is_not_a_key_is_an_error() {
        assert_eq!(error(""), KeyParseError::Empty);
        for text in [
            "foo", "ctrl", "f13", "f0", "F1", "Esc", "g g", " ", " g", "ab",
        ] {
            assert_eq!(
                error(text),
                KeyParseError::UnknownKey(text.to_owned()),
                "{text}"
            );
        }
        // The part after the modifiers is what gets reported.
        assert_eq!(
            error("ctrl+foo"),
            KeyParseError::UnknownKey("foo".to_owned())
        );
        assert_eq!(
            error("ctrl+shift"),
            KeyParseError::UnknownKey("shift".to_owned())
        );
        assert_eq!(
            error("ctrl+"),
            KeyParseError::UnknownKey("ctrl+".to_owned())
        );
        assert_eq!(
            error("ctrl+a+b"),
            KeyParseError::UnknownKey("a+b".to_owned())
        );
        // Names are lower case.
        assert_eq!(
            error("Ctrl+c"),
            KeyParseError::UnknownKey("Ctrl+c".to_owned())
        );

        let message = error("ctrl+foo").to_string();
        assert!(message.contains("`foo`"), "{message}");
    }

    #[test]
    fn events_drop_shift_for_characters() {
        // What the app builds from key events, against what a binding says.
        assert_eq!(KeyPress::new(Key::Char('G'), Mods::SHIFT), press("G"));
        assert_eq!(KeyPress::new(Key::Char('$'), Mods::SHIFT), press("$"));
        assert_eq!(KeyPress::new(Key::Char('?'), Mods::SHIFT), press("?"));
        assert_eq!(
            KeyPress::new(Key::Char('C'), CTRL_SHIFT),
            press("ctrl+shift+c")
        );
        assert_eq!(KeyPress::new(Key::Char('+'), CTRL_SHIFT), press("ctrl++"));

        let event = KeyPress::new(Key::Char('G'), Mods::SHIFT);
        assert_eq!(event.key(), Key::Char('G'));
        assert_eq!(event.mods(), Mods::empty());

        assert_ne!(KeyPress::new(Key::Char('g'), Mods::empty()), press("G"));
        assert_ne!(
            KeyPress::new(Key::Char('c'), Mods::CTRL),
            press("ctrl+shift+c")
        );
    }

    #[test]
    fn events_keep_shift_for_space_and_named_keys() {
        assert_eq!(
            KeyPress::new(Key::Char(' '), CTRL_SHIFT),
            press("ctrl+shift+space")
        );
        assert_ne!(
            KeyPress::new(Key::Char(' '), Mods::CTRL),
            press("ctrl+shift+space")
        );
        assert_eq!(KeyPress::new(Key::Tab, Mods::SHIFT), press("shift+tab"));
        assert_ne!(KeyPress::new(Key::Tab, Mods::SHIFT), press("tab"));
        assert_eq!(KeyPress::new(Key::Tab, Mods::SHIFT).mods(), Mods::SHIFT);
    }

    #[test]
    fn display_is_the_notation() {
        let canonical = [
            "g",
            "G",
            "$",
            "+",
            "space",
            "esc",
            "f12",
            "ctrl+w",
            "ctrl+=",
            "ctrl++",
            "ctrl+shift+c",
            "shift+alt+é",
            "shift+tab",
            "ctrl+shift+space",
            "ctrl+shift+alt+super+pagedown",
        ];
        for notation in canonical {
            assert_eq!(press(notation).to_string(), notation);
        }
        assert_eq!(press("shift+g").to_string(), "G");
        assert_eq!(press("ctrl+C").to_string(), "ctrl+shift+c");
        assert_eq!(press("super+alt+x").to_string(), "alt+super+x");
    }

    #[test]
    fn display_round_trips_for_every_named_key_and_modifier_set() {
        let keys = NAMED_KEYS
            .iter()
            .map(|(_, key)| *key)
            .chain("aZ5%+ ßİ".chars().map(Key::Char));
        for key in keys {
            for bits in 0..=Mods::all().bits() {
                let original = KeyPress::new(key, Mods::from_bits_truncate(bits));
                assert_eq!(press(&original.to_string()), original, "{original}");
            }
        }
    }

    #[test]
    fn sequences_are_presses_separated_by_spaces() {
        assert_eq!(parse_sequence("G"), Ok(vec![press("G")]));
        assert_eq!(parse_sequence("g g"), Ok(vec![press("g"), press("g")]));
        assert_eq!(
            parse_sequence("ctrl+w v"),
            Ok(vec![press("ctrl+w"), press("v")])
        );
        assert_eq!(
            parse_sequence("ctrl+shift+space"),
            Ok(vec![press("ctrl+shift+space")])
        );
        assert_eq!(
            parse_sequence("  g   space "),
            Ok(vec![press("g"), press("space")])
        );
    }

    #[test]
    fn sequence_errors() {
        assert_eq!(parse_sequence(""), Err(KeyParseError::Empty));
        assert_eq!(parse_sequence("   "), Err(KeyParseError::Empty));
        assert_eq!(
            parse_sequence("g shift+1"),
            Err(KeyParseError::ShiftedCharacter('1'))
        );
        assert_eq!(
            parse_sequence("ctrl+w nope"),
            Err(KeyParseError::UnknownKey("nope".to_owned()))
        );
    }

    #[test]
    fn sequence_notation_round_trips() {
        for notation in ["G", "g g", "ctrl+w v", "ctrl+shift+c space shift+tab"] {
            let presses = parse_sequence(notation).unwrap();
            assert_eq!(sequence_notation(&presses), notation);
        }
        assert_eq!(sequence_notation(&[]), "");
    }
}
