//! The global hotkey on Windows: `RegisterHotKey`, on a thread that does
//! nothing else.
//!
//! A hotkey registered with no window is posted to the message queue of
//! the thread that registered it, as `WM_HOTKEY`. So the thread registers
//! it and then sleeps in `GetMessageW`, which the system wakes for nothing
//! but a message: a hotkey, or the `WM_QUIT` that ends it. No window, no
//! timer and no polling.

use std::io;
use std::mem;
use std::ptr;
use std::sync::mpsc;
use std::thread::{self, JoinHandle};

use ferterm_core::{Key, Mods};
use windows_sys::Win32::System::Threading::GetCurrentThreadId;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, MOD_WIN, RegisterHotKey, UnregisterHotKey,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetMessageW, MSG, PM_NOREMOVE, PeekMessageW, PostThreadMessageW, WM_HOTKEY, WM_QUIT, WM_USER,
};

/// What `RegisterHotKey` is given to tell the program's hotkeys apart. It
/// is the only one, so this is only a number to be given.
const ID: i32 = 1;

/// What `GetLastError` says when a hotkey is another program's already.
const ERROR_HOTKEY_ALREADY_REGISTERED: i32 = 1409;

/// The virtual-key codes the keys of the core are made into, where they
/// are not the character itself. Letters and digits are their capitals and
/// digits, which is how Windows has them.
const VK_BACK: u16 = 0x08;
const VK_TAB: u16 = 0x09;
const VK_RETURN: u16 = 0x0D;
const VK_ESCAPE: u16 = 0x1B;
const VK_SPACE: u16 = 0x20;
const VK_PRIOR: u16 = 0x21;
const VK_NEXT: u16 = 0x22;
const VK_END: u16 = 0x23;
const VK_HOME: u16 = 0x24;
const VK_LEFT: u16 = 0x25;
const VK_UP: u16 = 0x26;
const VK_RIGHT: u16 = 0x27;
const VK_DOWN: u16 = 0x28;
const VK_INSERT: u16 = 0x2D;
const VK_DELETE: u16 = 0x2E;
const VK_F1: u16 = 0x70;
/// The last function key that the system has a code for.
const FUNCTION_KEYS: u8 = 24;

/// The keys of punctuation, which Windows names by place and not by what
/// they type, as they are on a US keyboard: the character, the code of the
/// key, and whether Shift has to be held to type it. A user of another
/// layout has the keys in the same places, with other characters on them.
const PUNCTUATION: [(char, u16, bool); 32] = [
    ('`', 0xC0, false),
    ('~', 0xC0, true),
    ('-', 0xBD, false),
    ('_', 0xBD, true),
    ('=', 0xBB, false),
    ('+', 0xBB, true),
    ('[', 0xDB, false),
    ('{', 0xDB, true),
    (']', 0xDD, false),
    ('}', 0xDD, true),
    ('\\', 0xDC, false),
    ('|', 0xDC, true),
    (';', 0xBA, false),
    (':', 0xBA, true),
    ('\'', 0xDE, false),
    ('"', 0xDE, true),
    (',', 0xBC, false),
    ('<', 0xBC, true),
    ('.', 0xBE, false),
    ('>', 0xBE, true),
    ('/', 0xBF, false),
    ('?', 0xBF, true),
    ('!', b'1' as u16, true),
    ('@', b'2' as u16, true),
    ('#', b'3' as u16, true),
    ('$', b'4' as u16, true),
    ('%', b'5' as u16, true),
    ('^', b'6' as u16, true),
    ('&', b'7' as u16, true),
    ('*', b'8' as u16, true),
    ('(', b'9' as u16, true),
    (')', b'0' as u16, true),
];

/// A key press that the system can hand to the program from anywhere, as it
/// is registered: the modifiers held and the virtual key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hotkey {
    /// `MOD_*` flags: always with `MOD_NOREPEAT`, so that a key held down
    /// is one press.
    modifiers: u32,
    /// The virtual-key code.
    key: u32,
}

impl Hotkey {
    /// The hotkey for `key` held with `mods`, as the core describes a key
    /// press: a character is the one that was typed, so an upper-case
    /// letter is the key of the letter with Shift. Shift is not in `mods`
    /// for it, but is for the keys that have no characters.
    ///
    /// Punctuation is the key that has the character on a US keyboard, and
    /// for a character that needs Shift there, Shift is held.
    ///
    /// # Errors
    ///
    /// Returns, for the user, why the press cannot be a hotkey: it is of a
    /// key that has no code, or it is a key that is not a function key
    /// and is held with nothing but Shift or nothing at all, which would
    /// take it from every program for the typing of it.
    pub fn new(key: Key, mods: Mods) -> Result<Hotkey, String> {
        let (code, shifted) = virtual_key(key)
            .ok_or_else(|| format!("`{}` is not a key that can be a hotkey", name(key)))?;
        let mods = if shifted { mods | Mods::SHIFT } else { mods };
        let guarded = Mods::CTRL | Mods::ALT | Mods::SUPER;
        if !mods.intersects(guarded) && !matches!(key, Key::F(_)) {
            return Err(format!(
                "`{}` would be taken from every program for the typing of it: \
                 put ctrl+, alt+ or super+ in front of it",
                name(key)
            ));
        }
        let flags = [
            (Mods::SHIFT, MOD_SHIFT),
            (Mods::CTRL, MOD_CONTROL),
            (Mods::ALT, MOD_ALT),
            (Mods::SUPER, MOD_WIN),
        ];
        let modifiers = flags
            .into_iter()
            .filter(|(modifier, _)| mods.contains(*modifier))
            .fold(MOD_NOREPEAT, |all, (_, flag)| all | flag);
        Ok(Hotkey {
            modifiers,
            key: u32::from(code),
        })
    }
}

/// The virtual-key code of `key`, and whether Shift has to be held with it
/// for it to be the character. `None` for a key that has no code.
fn virtual_key(key: Key) -> Option<(u16, bool)> {
    let code = match key {
        Key::Char(' ') => VK_SPACE,
        Key::Char(c @ ('a'..='z' | '0'..='9')) => u16::from(c.to_ascii_uppercase() as u8),
        Key::Char(c @ 'A'..='Z') => return Some((u16::from(c as u8), true)),
        Key::Char(c) => {
            let (_, code, shifted) = *PUNCTUATION.iter().find(|(punct, ..)| *punct == c)?;
            return Some((code, shifted));
        }
        Key::Enter => VK_RETURN,
        Key::Tab => VK_TAB,
        Key::Backspace => VK_BACK,
        Key::Escape => VK_ESCAPE,
        Key::Up => VK_UP,
        Key::Down => VK_DOWN,
        Key::Left => VK_LEFT,
        Key::Right => VK_RIGHT,
        Key::Home => VK_HOME,
        Key::End => VK_END,
        Key::PageUp => VK_PRIOR,
        Key::PageDown => VK_NEXT,
        Key::Insert => VK_INSERT,
        Key::Delete => VK_DELETE,
        Key::F(number @ 1..=FUNCTION_KEYS) => VK_F1 + u16::from(number) - 1,
        Key::F(_) => return None,
    };
    Some((code, false))
}

/// The key as the user writes it, for a message.
fn name(key: Key) -> String {
    match key {
        Key::Char(' ') => "space".to_owned(),
        Key::Char(c) => c.to_string(),
        Key::F(number) => format!("f{number}"),
        other => format!("{other:?}").to_lowercase(),
    }
}

/// A hotkey that is registered, and the thread that hears it. The hotkey
/// is registered until this is dropped, which unregisters it and waits for
/// the thread to end.
pub struct Listener {
    thread: Option<JoinHandle<()>>,
    /// The id the system knows the thread by, to tell it to end.
    thread_id: u32,
}

/// Registers `hotkey` and calls `pressed` each time it is pressed, on a
/// thread of its own. Returns when the system has said whether the hotkey
/// is registered.
///
/// # Errors
///
/// Returns, for the user, why it cannot be done: another program has the
/// hotkey, the system refuses it, or no thread can be had.
pub fn listen(hotkey: Hotkey, pressed: impl Fn() + Send + 'static) -> Result<Listener, String> {
    let (registered, answer) = mpsc::channel();
    let thread = thread::Builder::new()
        .name("hotkey".into())
        .spawn(move || hear(hotkey, &registered, pressed))
        .map_err(|error| format!("no thread could be had to hear it: {error}"))?;
    match answer.recv() {
        Ok(Ok(thread_id)) => Ok(Listener {
            thread: Some(thread),
            thread_id,
        }),
        Ok(Err(why)) => {
            // It has ended, or is about to.
            let _ = thread.join();
            Err(why)
        }
        Err(_) => Err("the thread that was to hear it ended at once".to_owned()),
    }
}

/// What the thread of a [`Listener`] runs: registers the hotkey, tells
/// `registered` how that went, and then calls `pressed` for each press
/// until it is told to end.
fn hear(hotkey: Hotkey, registered: &mpsc::Sender<Result<u32, String>>, pressed: impl Fn()) {
    // SAFETY: a message is plain data that the system fills in, which
    // zeroes are as good a start for as any. The calls below only look at
    // this thread's own queue and take a hotkey that nothing else here
    // holds.
    unsafe {
        let mut message: MSG = mem::zeroed();
        // A thread has no queue until it asks for a message, and a message
        // cannot be posted to a thread before that: this makes the queue,
        // and takes nothing out of it.
        PeekMessageW(&mut message, ptr::null_mut(), WM_USER, WM_USER, PM_NOREMOVE);
        if RegisterHotKey(ptr::null_mut(), ID, hotkey.modifiers, hotkey.key) == 0 {
            let _ = registered.send(Err(refusal(&io::Error::last_os_error())));
            return;
        }
        // Whoever listens may have gone: then there is nobody to hear it.
        if registered.send(Ok(GetCurrentThreadId())).is_err() {
            UnregisterHotKey(ptr::null_mut(), ID);
            return;
        }
        // Zero is the `WM_QUIT` that ends it, and below zero a failure,
        // which there is nothing to do about but end too.
        while GetMessageW(&mut message, ptr::null_mut(), 0, 0) > 0 {
            if message.message == WM_HOTKEY && message.wParam == ID as usize {
                pressed();
            }
        }
        UnregisterHotKey(ptr::null_mut(), ID);
    }
}

/// Why the system did not register a hotkey, for the user.
fn refusal(error: &io::Error) -> String {
    if error.raw_os_error() == Some(ERROR_HOTKEY_ALREADY_REGISTERED) {
        "another program has taken it".to_owned()
    } else {
        format!("the system refuses it: {error}")
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        // SAFETY: only a message, to a thread whose queue was made before
        // its id was handed out. Should the thread be gone already, the
        // call fails, and so does nothing.
        unsafe {
            PostThreadMessageW(self.thread_id, WM_QUIT, 0, 0);
        }
        if let Some(thread) = self.thread.take() {
            // The function it called may have panicked, which is no news
            // by now.
            let _ = thread.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;
    use std::time::Duration;

    use super::*;

    const CTRL_SHIFT: Mods = Mods::CTRL.union(Mods::SHIFT);

    /// What `Hotkey::new` makes of a press: the flags without the one that
    /// stops repeats, which every hotkey has, and the code.
    fn made(key: Key, mods: Mods) -> (u32, u32) {
        let hotkey = Hotkey::new(key, mods).unwrap_or_else(|why| panic!("{key:?}: {why}"));
        assert_eq!(hotkey.modifiers & MOD_NOREPEAT, MOD_NOREPEAT);
        (hotkey.modifiers & !MOD_NOREPEAT, hotkey.key)
    }

    fn refused(key: Key, mods: Mods) -> String {
        match Hotkey::new(key, mods) {
            Ok(hotkey) => panic!("{key:?} with {mods:?} was made into {hotkey:?}"),
            Err(why) => why,
        }
    }

    #[test]
    fn the_keys_that_are_given_as_examples_are_hotkeys() {
        // ctrl+`, super+f12 and ctrl+alt+t.
        assert_eq!(made(Key::Char('`'), Mods::CTRL), (MOD_CONTROL, 0xC0));
        assert_eq!(made(Key::F(12), Mods::SUPER), (MOD_WIN, 0x7B));
        assert_eq!(
            made(Key::Char('t'), Mods::CTRL | Mods::ALT),
            (MOD_CONTROL | MOD_ALT, u32::from(b'T'))
        );
    }

    #[test]
    fn every_modifier_is_its_own_flag() {
        let all = Mods::all();
        let flags = MOD_SHIFT | MOD_CONTROL | MOD_ALT | MOD_WIN;
        assert_eq!(made(Key::Up, all), (flags, 0x26));
        for (mods, flag) in [
            (Mods::CTRL, MOD_CONTROL),
            (Mods::ALT, MOD_ALT),
            (Mods::SUPER, MOD_WIN),
        ] {
            assert_eq!(made(Key::Enter, mods), (flag, 0x0D), "{mods:?}");
        }
        assert_eq!(
            made(Key::Tab, Mods::SHIFT | Mods::CTRL),
            (MOD_SHIFT | MOD_CONTROL, 0x09)
        );
    }

    #[test]
    fn a_capital_is_the_key_of_the_letter_held_with_shift() {
        // ctrl+shift+n as the keys of bindings make it: a capital, with
        // Shift taken out of the modifiers.
        assert_eq!(
            made(Key::Char('N'), Mods::CTRL),
            (MOD_CONTROL | MOD_SHIFT, u32::from(b'N'))
        );
        // As a key event describes it, with Shift in them as well.
        assert_eq!(
            made(Key::Char('N'), CTRL_SHIFT),
            made(Key::Char('N'), Mods::CTRL)
        );
        assert_eq!(made(Key::Char('n'), CTRL_SHIFT).0, MOD_CONTROL | MOD_SHIFT);
        assert_eq!(made(Key::Char('n'), Mods::CTRL).0, MOD_CONTROL);
    }

    #[test]
    fn letters_and_digits_are_the_codes_they_have_in_windows() {
        for (c, code) in ('a'..='z').zip(0x41..=0x5A) {
            assert_eq!(made(Key::Char(c), Mods::ALT).1, code, "{c}");
        }
        for (c, code) in ('0'..='9').zip(0x30..=0x39) {
            assert_eq!(made(Key::Char(c), Mods::ALT).1, code, "{c}");
        }
        assert_eq!(made(Key::Char(' '), Mods::CTRL), (MOD_CONTROL, 0x20));
    }

    #[test]
    fn punctuation_is_the_key_that_has_it_on_a_us_keyboard() {
        assert_eq!(made(Key::Char('-'), Mods::CTRL), (MOD_CONTROL, 0xBD));
        assert_eq!(made(Key::Char('\\'), Mods::ALT), (MOD_ALT, 0xDC));
        assert_eq!(made(Key::Char('/'), Mods::SUPER), (MOD_WIN, 0xBF));
        // The character typed with Shift is the key held with Shift.
        assert_eq!(
            made(Key::Char('+'), Mods::CTRL),
            (MOD_CONTROL | MOD_SHIFT, 0xBB)
        );
        assert_eq!(
            made(Key::Char('?'), Mods::CTRL),
            (MOD_CONTROL | MOD_SHIFT, 0xBF)
        );
        assert_eq!(
            made(Key::Char('$'), Mods::ALT),
            (MOD_ALT | MOD_SHIFT, u32::from(b'4'))
        );
        // Each place has the character and its shifted one, and no two
        // characters are on the same key with the same Shift.
        let mut seen = std::collections::HashSet::new();
        for (c, code, shifted) in PUNCTUATION {
            assert!(seen.insert((code, shifted)), "`{c}`");
            assert!(c.is_ascii_punctuation(), "`{c}`");
        }
    }

    #[test]
    fn the_named_keys_have_codes_of_their_own() {
        let keys = [
            (Key::Enter, 0x0D),
            (Key::Tab, 0x09),
            (Key::Backspace, 0x08),
            (Key::Escape, 0x1B),
            (Key::Up, 0x26),
            (Key::Down, 0x28),
            (Key::Left, 0x25),
            (Key::Right, 0x27),
            (Key::Home, 0x24),
            (Key::End, 0x23),
            (Key::PageUp, 0x21),
            (Key::PageDown, 0x22),
            (Key::Insert, 0x2D),
            (Key::Delete, 0x2E),
        ];
        let mut seen = std::collections::HashSet::new();
        for (key, code) in keys {
            assert_eq!(made(key, Mods::CTRL), (MOD_CONTROL, code), "{key:?}");
            assert!(seen.insert(code), "{key:?}");
        }
    }

    #[test]
    fn function_keys_are_hotkeys_by_themselves_up_to_f24() {
        assert_eq!(made(Key::F(1), Mods::empty()), (0, 0x70));
        assert_eq!(made(Key::F(12), Mods::empty()), (0, 0x7B));
        assert_eq!(made(Key::F(24), Mods::empty()), (0, 0x87));
        assert_eq!(made(Key::F(5), Mods::SHIFT), (MOD_SHIFT, 0x74));
        for number in [0, 25, 255] {
            let why = refused(Key::F(number), Mods::CTRL);
            assert!(why.contains(&format!("`f{number}`")), "{why}");
        }
    }

    #[test]
    fn a_key_that_would_be_taken_from_every_program_is_refused() {
        for key in [
            Key::Char('g'),
            Key::Char('G'),
            Key::Enter,
            Key::Tab,
            Key::Char(' '),
        ] {
            for mods in [Mods::empty(), Mods::SHIFT] {
                let why = refused(key, mods);
                assert!(why.contains("from every program"), "{key:?} {why}");
                assert!(why.contains("ctrl+, alt+ or super+"), "{why}");
            }
        }
        // `shift+g` is the capital alone. And any of the three is enough.
        let why = refused(Key::Char('G'), Mods::empty());
        assert!(why.contains("`G`"), "{why}");
        for mods in [Mods::CTRL, Mods::ALT, Mods::SUPER] {
            assert!(Hotkey::new(Key::Char('g'), mods).is_ok(), "{mods:?}");
        }
    }

    #[test]
    fn a_character_that_is_on_no_key_of_the_table_is_refused() {
        for c in ['é', '日', '\u{7f}', '\n', '€'] {
            let why = refused(Key::Char(c), Mods::CTRL);
            assert!(why.contains("is not a key that can be a hotkey"), "{why}");
        }
        assert_eq!(name(Key::Char(' ')), "space");
        assert_eq!(name(Key::PageDown), "pagedown");
    }

    #[test]
    fn the_registered_hotkey_is_heard_until_the_listener_is_dropped() {
        // A chord that nobody has: every modifier, and the last function
        // key there is. It is registered for the moments of this test, and
        // never pressed: the press is posted to the thread by hand.
        let hotkey = Hotkey::new(Key::F(24), Mods::all()).unwrap();
        let (sender, heard) = mpsc::channel();
        let listener = listen(hotkey, move || {
            let _ = sender.send(());
        })
        .unwrap();
        assert!(heard.try_recv().is_err());

        // SAFETY: a message to the thread of the listener, which is alive.
        let post = |message: u32, id: usize| unsafe {
            PostThreadMessageW(listener.thread_id, message, id, 0)
        };
        // Another hotkey's message is not ours, and ours is.
        assert_ne!(post(WM_HOTKEY, 99), 0);
        assert_ne!(post(WM_HOTKEY, ID as usize), 0);
        assert_eq!(heard.recv_timeout(Duration::from_secs(5)), Ok(()));
        assert_ne!(post(WM_HOTKEY, ID as usize), 0);
        assert_eq!(heard.recv_timeout(Duration::from_secs(5)), Ok(()));
        assert!(heard.try_recv().is_err());

        // A chord that is taken says so, and the first one keeps it.
        let why = listen(hotkey, || {}).err().unwrap();
        assert_eq!(why, "another program has taken it");

        // Dropping lets go of it: the thread has ended and the chord is free
        // for the next one.
        drop(listener);
        assert!(heard.recv_timeout(Duration::from_secs(5)).is_err());
        let again = listen(hotkey, || {}).unwrap();
        drop(again);
    }
}
