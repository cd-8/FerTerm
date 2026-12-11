//! From winit's account of a key press to the core's.
//!
//! winit describes a press several ways at once. [`translate`] reduces them
//! to the one thing the rest of the program works with: a [`Key`] with the
//! [`Mods`] that count for it, or text that no single key stands for.

use ferterm_core::{Key, Mods};
use winit::keyboard::{Key as WinitKey, ModifiersState, NamedKey};

/// What a key press amounts to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Input<'a> {
    /// A key, as the core defines one: a character has Shift applied, and the
    /// modifiers still report Shift. The keymap may have a binding for it;
    /// otherwise it belongs to the shell.
    Key(Key, Mods),
    /// Text that is not one key, such as an accent typed before a letter it
    /// does not combine with. It can be typed but not bound.
    Text(&'a str),
}

/// The modifiers that make a press a chord rather than something typed.
pub const CHORD: Mods = Mods::CTRL.union(Mods::ALT).union(Mods::SUPER);

/// The function keys in order, F1 first.
const FUNCTION_KEYS: [NamedKey; 24] = [
    NamedKey::F1,
    NamedKey::F2,
    NamedKey::F3,
    NamedKey::F4,
    NamedKey::F5,
    NamedKey::F6,
    NamedKey::F7,
    NamedKey::F8,
    NamedKey::F9,
    NamedKey::F10,
    NamedKey::F11,
    NamedKey::F12,
    NamedKey::F13,
    NamedKey::F14,
    NamedKey::F15,
    NamedKey::F16,
    NamedKey::F17,
    NamedKey::F18,
    NamedKey::F19,
    NamedKey::F20,
    NamedKey::F21,
    NamedKey::F22,
    NamedKey::F23,
    NamedKey::F24,
];

/// Says what the press of a key means, or `None` if it means nothing by
/// itself, as with a modifier key or an accent waiting for its letter.
///
/// The arguments are a winit `KeyEvent`'s `logical_key`,
/// `key_without_modifiers()` and `text`, and the modifiers held at the time.
///
/// Two things are put right on the way:
///
/// - Caps Lock is for typing. Under Ctrl, Alt or Super a letter's case
///   follows Shift alone, so Ctrl+C stays Ctrl+C with Caps Lock on instead of
///   becoming Ctrl+Shift+C.
/// - AltGr is not a chord. Windows reports it as Ctrl+Alt; when those two
///   turned the key into another character, they have done their work and
///   are left out of the result, so `@` or `{` is typed, and matched by the
///   keymap, like any other character.
pub fn translate<'a>(
    logical: WinitKey<&'a str>,
    unmodified: WinitKey<&str>,
    text: Option<&'a str>,
    modifiers: ModifiersState,
) -> Option<Input<'a>> {
    // An accent that did not combine with the key after it arrives as both
    // characters at once, whatever that key was.
    if let Some(text) = text.filter(|text| text.chars().nth(1).is_some()) {
        return Some(Input::Text(text));
    }

    let mut mods = mods_from(modifiers);
    let key = match logical {
        // Space after an accent types the accent on its own.
        WinitKey::Named(NamedKey::Space) => {
            let typed = text.and_then(only_char).filter(|c| !c.is_control());
            Key::Char(typed.unwrap_or(' '))
        }
        WinitKey::Named(named) => named_key(named)?,
        WinitKey::Character(characters) => {
            let Some(c) = only_char(characters) else {
                return Some(Input::Text(characters));
            };
            if mods.contains(Mods::CTRL | Mods::ALT) && !same_letter(c, unmodified) {
                mods -= Mods::CTRL | Mods::ALT;
            }
            Key::Char(c)
        }
        // Windows has no character for Ctrl+Alt+key on a layout that gives
        // the combination no meaning. The key by itself is the best account
        // of a chord; of a key pressed alone it is not.
        WinitKey::Unidentified(_) if mods.intersects(CHORD) => match unmodified {
            WinitKey::Character(characters) => Key::Char(only_char(characters)?),
            _ => return None,
        },
        WinitKey::Unidentified(_) | WinitKey::Dead(_) => return None,
    };

    let key = match key {
        Key::Char(c) if mods.intersects(CHORD) => {
            Key::Char(with_case(c, mods.contains(Mods::SHIFT)))
        }
        key => key,
    };
    Some(Input::Key(key, mods))
}

/// The modifier keys that winit says are held, as the core names them.
pub fn mods_from(modifiers: ModifiersState) -> Mods {
    let pairs = [
        (ModifiersState::SHIFT, Mods::SHIFT),
        (ModifiersState::CONTROL, Mods::CTRL),
        (ModifiersState::ALT, Mods::ALT),
        (ModifiersState::SUPER, Mods::SUPER),
    ];
    let held = pairs
        .iter()
        .filter(|(theirs, _)| modifiers.contains(*theirs));
    held.fold(Mods::empty(), |mods, (_, ours)| mods | *ours)
}

/// The core's key for a key winit knows by name. `None` for the many keys
/// the core has no use for, the modifier keys among them.
fn named_key(named: NamedKey) -> Option<Key> {
    let key = match named {
        NamedKey::Enter => Key::Enter,
        NamedKey::Tab => Key::Tab,
        NamedKey::Backspace => Key::Backspace,
        NamedKey::Escape => Key::Escape,
        NamedKey::ArrowUp => Key::Up,
        NamedKey::ArrowDown => Key::Down,
        NamedKey::ArrowLeft => Key::Left,
        NamedKey::ArrowRight => Key::Right,
        NamedKey::Home => Key::Home,
        NamedKey::End => Key::End,
        NamedKey::PageUp => Key::PageUp,
        NamedKey::PageDown => Key::PageDown,
        NamedKey::Insert => Key::Insert,
        NamedKey::Delete => Key::Delete,
        other => {
            let index = FUNCTION_KEYS.iter().position(|&key| key == other)?;
            Key::F(index as u8 + 1)
        }
    };
    Some(key)
}

/// The character `text` consists of, if it is exactly one.
fn only_char(text: &str) -> Option<char> {
    only(text.chars())
}

fn only(mut chars: impl Iterator<Item = char>) -> Option<char> {
    match (chars.next(), chars.next()) {
        (Some(c), None) => Some(c),
        _ => None,
    }
}

/// `c` in upper case if `upper` and in lower case if not. Characters that
/// have no such form of their own, digits and punctuation among them, are
/// returned as they are.
fn with_case(c: char, upper: bool) -> char {
    let cased = if upper {
        only(c.to_uppercase())
    } else {
        only(c.to_lowercase())
    };
    cased.unwrap_or(c)
}

/// Whether `c` is what the key types by itself, give or take its case.
fn same_letter(c: char, unmodified: WinitKey<&str>) -> bool {
    match unmodified {
        WinitKey::Character(characters) => only_char(characters)
            .is_some_and(|plain| with_case(plain, false) == with_case(c, false)),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::input::KeyPress;
    use winit::keyboard::NativeKey;

    const NONE: ModifiersState = ModifiersState::empty();
    const SHIFT: ModifiersState = ModifiersState::SHIFT;
    const CTRL: ModifiersState = ModifiersState::CONTROL;
    const ALT: ModifiersState = ModifiersState::ALT;
    const UNIDENTIFIED: WinitKey<&str> = WinitKey::Unidentified(NativeKey::Unidentified);

    /// A press of the key that types `plain` by itself and `typed` with the
    /// modifiers and locks in effect, as winit reports one.
    fn character<'a>(typed: &'a str, plain: &str, modifiers: ModifiersState) -> Option<Input<'a>> {
        translate(
            WinitKey::Character(typed),
            WinitKey::Character(plain),
            Some(typed),
            modifiers,
        )
    }

    fn named(key: NamedKey, modifiers: ModifiersState) -> Option<Input<'static>> {
        translate(WinitKey::Named(key), WinitKey::Named(key), None, modifiers)
    }

    fn key(key: Key, mods: Mods) -> Option<Input<'static>> {
        Some(Input::Key(key, mods))
    }

    /// The binding a translated press is matched against.
    fn binding(input: Option<Input<'_>>) -> KeyPress {
        match input {
            Some(Input::Key(key, mods)) => KeyPress::new(key, mods),
            other => panic!("not a key: {other:?}"),
        }
    }

    fn press(notation: &str) -> KeyPress {
        notation.parse().unwrap()
    }

    #[test]
    fn a_character_is_itself() {
        assert_eq!(
            character("a", "a", NONE),
            key(Key::Char('a'), Mods::empty())
        );
        assert_eq!(
            character("7", "7", NONE),
            key(Key::Char('7'), Mods::empty())
        );
        assert_eq!(
            character("é", "é", NONE),
            key(Key::Char('é'), Mods::empty())
        );
    }

    #[test]
    fn shift_is_applied_to_the_character_and_still_reported() {
        assert_eq!(character("A", "a", SHIFT), key(Key::Char('A'), Mods::SHIFT));
        assert_eq!(character("$", "4", SHIFT), key(Key::Char('$'), Mods::SHIFT));
        assert_eq!(binding(character("$", "4", SHIFT)), press("$"));
        assert_eq!(binding(character("G", "g", SHIFT)), press("G"));
    }

    #[test]
    fn ctrl_keeps_the_character_it_was_pressed_with() {
        assert_eq!(character("c", "c", CTRL), key(Key::Char('c'), Mods::CTRL));
        assert_eq!(binding(character("c", "c", CTRL)), press("ctrl+c"));
        assert_eq!(
            character("C", "c", CTRL | SHIFT),
            key(Key::Char('C'), Mods::CTRL | Mods::SHIFT)
        );
        assert_eq!(
            binding(character("C", "c", CTRL | SHIFT)),
            press("ctrl+shift+c")
        );
        // A layout that needs Shift for `=` still reaches a binding on `ctrl+=`.
        assert_eq!(binding(character("=", "0", CTRL | SHIFT)), press("ctrl+="));
        assert_eq!(binding(character("-", "-", CTRL)), press("ctrl+-"));
    }

    #[test]
    fn alt_is_reported_with_the_character() {
        assert_eq!(character("x", "x", ALT), key(Key::Char('x'), Mods::ALT));
        assert_eq!(
            character("X", "x", ALT | SHIFT),
            key(Key::Char('X'), Mods::ALT | Mods::SHIFT)
        );
        // Windows sends a key pressed with Alt as a system key and its
        // character as a system character. winit makes one press of the
        // two, which is the chord a binding is written as.
        assert_eq!(binding(character("h", "h", ALT)), press("alt+h"));
        assert_eq!(
            binding(character("H", "h", ALT | SHIFT)),
            press("alt+shift+h")
        );
    }

    #[test]
    fn caps_lock_changes_what_is_typed() {
        assert_eq!(
            character("C", "c", NONE),
            key(Key::Char('C'), Mods::empty())
        );
        // Shift undoes Caps Lock, as it does everywhere else.
        assert_eq!(character("c", "c", SHIFT), key(Key::Char('c'), Mods::SHIFT));
    }

    #[test]
    fn caps_lock_does_not_change_a_chord() {
        assert_eq!(character("C", "c", CTRL), key(Key::Char('c'), Mods::CTRL));
        assert_eq!(binding(character("C", "c", CTRL)), press("ctrl+c"));
        assert_eq!(character("X", "x", ALT), key(Key::Char('x'), Mods::ALT));
        assert_eq!(binding(character("L", "l", ALT)), press("alt+l"));

        // With Caps Lock on, Shift gives the small letter. The chord is still
        // the one with Shift in it.
        let copy = character("c", "c", CTRL | SHIFT);
        assert_eq!(copy, key(Key::Char('C'), Mods::CTRL | Mods::SHIFT));
        assert_eq!(binding(copy), press("ctrl+shift+c"));
    }

    #[test]
    fn altgr_types_its_character_whichever_way_it_is_reported() {
        // On a German keyboard `@` is AltGr+Q and `{` is AltGr+7. Other
        // layouts put `$` and `/` behind AltGr the same way.
        for (typed, plain) in [("@", "q"), ("{", "7"), ("$", "ů"), ("/", "3")] {
            let c = typed.chars().next().unwrap();
            // winit leaves Ctrl and Alt out when the right Alt key is down...
            assert_eq!(
                character(typed, plain, NONE),
                key(Key::Char(c), Mods::empty())
            );
            // ...but not when AltGr is typed as Ctrl+Alt.
            let reported = character(typed, plain, CTRL | ALT);
            assert_eq!(reported, key(Key::Char(c), Mods::empty()));
            assert_eq!(binding(reported), press(typed));
        }
    }

    #[test]
    fn altgr_with_shift_keeps_only_shift() {
        // Polish: AltGr+Shift+A is `Ą`.
        assert_eq!(
            character("Ą", "a", CTRL | ALT | SHIFT),
            key(Key::Char('Ą'), Mods::SHIFT)
        );
    }

    #[test]
    fn ctrl_alt_is_a_chord_where_it_types_nothing() {
        // What Windows reports where the layout has no use for Ctrl+Alt+A.
        let chord = translate(UNIDENTIFIED, WinitKey::Character("a"), None, CTRL | ALT);
        assert_eq!(chord, key(Key::Char('a'), Mods::CTRL | Mods::ALT));
        let shifted = translate(
            UNIDENTIFIED,
            WinitKey::Character("a"),
            None,
            CTRL | ALT | SHIFT,
        );
        assert_eq!(
            shifted,
            key(Key::Char('A'), Mods::CTRL | Mods::ALT | Mods::SHIFT)
        );

        // What other systems report: the letter itself, which AltGr would
        // have changed.
        assert_eq!(
            character("a", "a", CTRL | ALT),
            key(Key::Char('a'), Mods::CTRL | Mods::ALT)
        );
    }

    #[test]
    fn named_keys_keep_their_modifiers() {
        let keys = [
            (NamedKey::Enter, Key::Enter),
            (NamedKey::Tab, Key::Tab),
            (NamedKey::Backspace, Key::Backspace),
            (NamedKey::Escape, Key::Escape),
            (NamedKey::ArrowUp, Key::Up),
            (NamedKey::ArrowDown, Key::Down),
            (NamedKey::ArrowLeft, Key::Left),
            (NamedKey::ArrowRight, Key::Right),
            (NamedKey::Home, Key::Home),
            (NamedKey::End, Key::End),
            (NamedKey::PageUp, Key::PageUp),
            (NamedKey::PageDown, Key::PageDown),
            (NamedKey::Insert, Key::Insert),
            (NamedKey::Delete, Key::Delete),
        ];
        for (theirs, ours) in keys {
            assert_eq!(named(theirs, NONE), key(ours, Mods::empty()));
            assert_eq!(
                named(theirs, CTRL | SHIFT),
                key(ours, Mods::CTRL | Mods::SHIFT)
            );
        }
        assert_eq!(binding(named(NamedKey::Tab, SHIFT)), press("shift+tab"));
        assert_eq!(
            named(NamedKey::ArrowLeft, ModifiersState::SUPER),
            key(Key::Left, Mods::SUPER)
        );
    }

    #[test]
    fn space_is_a_character() {
        let space = |modifiers| {
            translate(
                WinitKey::Named(NamedKey::Space),
                WinitKey::Named(NamedKey::Space),
                Some(" "),
                modifiers,
            )
        };
        assert_eq!(space(NONE), key(Key::Char(' '), Mods::empty()));
        assert_eq!(binding(space(CTRL | SHIFT)), press("ctrl+shift+space"));
    }

    #[test]
    fn function_keys_are_numbered_from_one() {
        assert_eq!(named(NamedKey::F1, NONE), key(Key::F(1), Mods::empty()));
        assert_eq!(named(NamedKey::F12, NONE), key(Key::F(12), Mods::empty()));
        assert_eq!(named(NamedKey::F24, NONE), key(Key::F(24), Mods::empty()));
        assert_eq!(named(NamedKey::F5, SHIFT), key(Key::F(5), Mods::SHIFT));
        assert_eq!(binding(named(NamedKey::F2, CTRL)), press("ctrl+f2"));
        assert_eq!(named(NamedKey::F25, NONE), None);
    }

    #[test]
    fn keys_that_mean_nothing_alone_are_dropped() {
        for modifier in [
            NamedKey::Shift,
            NamedKey::Control,
            NamedKey::Alt,
            NamedKey::AltGraph,
            NamedKey::Super,
            NamedKey::CapsLock,
            NamedKey::NumLock,
        ] {
            assert_eq!(named(modifier, NONE), None);
            assert_eq!(named(modifier, CTRL | SHIFT), None);
        }
        // An accent waiting for its letter.
        let accent = translate(
            WinitKey::Dead(Some('^')),
            WinitKey::Character("^"),
            None,
            NONE,
        );
        assert_eq!(accent, None);
        // A key the layout has nothing for, such as AltGr+A on a German one.
        assert_eq!(
            translate(UNIDENTIFIED, WinitKey::Character("a"), None, NONE),
            None
        );
        assert_eq!(translate(UNIDENTIFIED, UNIDENTIFIED, None, CTRL), None);
    }

    #[test]
    fn accents_combine_stand_alone_or_arrive_as_text() {
        // `^` then `e`.
        assert_eq!(
            character("ê", "e", NONE),
            key(Key::Char('ê'), Mods::empty())
        );
        // `^` then Space.
        let alone = translate(
            WinitKey::Named(NamedKey::Space),
            WinitKey::Named(NamedKey::Space),
            Some("^"),
            NONE,
        );
        assert_eq!(alone, key(Key::Char('^'), Mods::empty()));
        // `^` then `x`, which do not combine.
        let both = translate(
            WinitKey::Character("x"),
            WinitKey::Character("x"),
            Some("^x"),
            NONE,
        );
        assert_eq!(both, Some(Input::Text("^x")));
        // `^` then Enter.
        let enter = translate(
            WinitKey::Named(NamedKey::Enter),
            WinitKey::Named(NamedKey::Enter),
            Some("^\r"),
            NONE,
        );
        assert_eq!(enter, Some(Input::Text("^\r")));
    }

    #[test]
    fn a_key_that_types_several_characters_is_text() {
        let ligature = translate(
            WinitKey::Character("ch"),
            WinitKey::Character("ch"),
            None,
            NONE,
        );
        assert_eq!(ligature, Some(Input::Text("ch")));
    }
}
