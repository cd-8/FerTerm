//! The Windows clipboard, through the Win32 clipboard functions.
//!
//! How text gets on and off the clipboard, all of it private to this file:
//!
//! - Text is exchanged in the `CF_UNICODETEXT` format: UTF-16 that ends with a
//!   NUL, in a block of global memory. Windows converts from and to the older
//!   8-bit text formats by itself, so this one format reads the text of any
//!   program and is read by any program.
//! - A block is ours until the clipboard has accepted it, and is freed here if
//!   it never does. After that, Windows frees it. A block the clipboard hands
//!   out stays the clipboard's: it is copied while the clipboard is open and
//!   never freed here.
//! - The clipboard is opened without an owner window, since none is needed to
//!   exchange text that is ready. Two things follow from that:
//!   - `EmptyClipboard` leaves the clipboard without an owner, and Microsoft's
//!     documentation says that `SetClipboardData` then fails. That is so for
//!     content that is only promised, to be made when somebody asks for it:
//!     making it is the owner's part, so the promise is never kept. Content
//!     that is handed over at once, as it is here, is accepted.
//!   - Windows keeps a window out while the clipboard is open elsewhere, and
//!     keeps us out while a window has it open. But callers that name no
//!     window are let in together, even from different programs. The later
//!     one takes the clipboard over, and calls made by the earlier one may
//!     fail from then on. A lock stops that from happening between threads of
//!     this process. Nothing stops another program that works the same way,
//!     should it come in the instant the clipboard is open here.

use std::io;
use std::mem;
use std::ptr;
use std::slice;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::Duration;

use windows_sys::Win32::Foundation::{ERROR_ACCESS_DENIED, GlobalFree, HGLOBAL};
use windows_sys::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, GetClipboardData, IsClipboardFormatAvailable, OpenClipboard,
    SetClipboardData,
};
use windows_sys::Win32::System::Memory::{
    GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock,
};
use windows_sys::Win32::System::Ole::CF_UNICODETEXT;

/// The clipboard format that text is exchanged in.
const TEXT: u32 = CF_UNICODETEXT as u32;

const NUL: u16 = 0;
const CR: u16 = b'\r' as u16;
const LF: u16 = b'\n' as u16;

/// How many times opening the clipboard is tried before it counts as failed.
const OPEN_ATTEMPTS: u32 = 10;

/// The pause after a failed attempt to open the clipboard. Together with
/// `OPEN_ATTEMPTS` it makes the wait for a busy clipboard about 50 ms long.
const OPEN_PAUSE: Duration = Duration::from_millis(5);

/// Puts `text` on the system clipboard, replacing what was there.
///
/// Line breaks are stored the way Windows programs expect them: a `\n` that
/// does not follow a `\r` becomes `\r\n`, while `\r\n` and a `\r` on its own
/// stay as they are. NUL characters are left out, because the text of the
/// clipboard ends at the first one.
///
/// # Errors
///
/// `ResourceBusy` means that another program kept the clipboard open for
/// longer than a moment; nothing has changed then. Any other error means that
/// Windows did not take the text, for lack of memory for example. The
/// clipboard may then be left empty.
pub fn set_text(text: &str) -> io::Result<()> {
    // The block is made first, so that the clipboard is open no longer than it
    // takes to exchange its content.
    let block = Block::holding(&encode(text))?;
    let clipboard = Clipboard::open()?;
    clipboard.empty()?;
    clipboard.set(TEXT, block)?;
    // What a test puts on the real clipboard is kept out of the history that
    // Windows keeps of it for the user.
    #[cfg(test)]
    tests::keep_out_of_history(&clipboard)?;
    Ok(())
}

/// The text on the system clipboard; empty when it holds no text.
///
/// A clipboard that is empty, or that holds something else such as a picture
/// or files, holds no text. The text is returned as it is stored: its line
/// breaks are not converted, and what is not valid UTF-16 in it comes back as
/// U+FFFD.
///
/// # Errors
///
/// `ResourceBusy` means that another program kept the clipboard open for
/// longer than a moment. Any other error means that the clipboard announces
/// text and then does not provide it.
pub fn get_text() -> io::Result<String> {
    // The clipboard is closed again at the end of this statement: the text is
    // only copied while it is open, and converted afterwards.
    let block = Clipboard::open()?.text()?;
    Ok(decode(&block))
}

/// Held by the thread that has the clipboard open.
///
/// Windows does not keep the threads of a process apart here: opened without
/// a window, the clipboard opens again for whoever else passes none, and the
/// first to close it closes it for both.
static IN_USE: Mutex<()> = Mutex::new(());

/// The system clipboard, open. Dropping it closes the clipboard.
struct Clipboard {
    /// Released after the clipboard has been closed.
    _in_use: MutexGuard<'static, ()>,
}

impl Clipboard {
    /// Opens the clipboard. If another program has it open, which seldom lasts
    /// longer than it takes to copy something, this waits for a moment.
    fn open() -> io::Result<Self> {
        // The lock guards nothing that a panic could leave half done.
        let in_use = IN_USE.lock().unwrap_or_else(PoisonError::into_inner);
        retrying(|| {
            // SAFETY: a null window is allowed. It opens the clipboard for this
            // thread without making any window its owner.
            match unsafe { OpenClipboard(ptr::null_mut()) } {
                0 => Err(io::Error::last_os_error()),
                _ => Ok(()),
            }
        })
        .map_err(busy_if_denied)?;
        Ok(Self { _in_use: in_use })
    }

    /// Removes everything from the clipboard.
    fn empty(&self) -> io::Result<()> {
        // SAFETY: the call has no arguments, and the clipboard is open.
        if unsafe { EmptyClipboard() } == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }

    /// Makes `block` what the clipboard holds in `format`.
    fn set(&self, format: u32, block: Block) -> io::Result<()> {
        // SAFETY: the clipboard is open, and the handle is a block of movable
        // global memory that is not locked, which is what the call takes.
        if unsafe { SetClipboardData(format, block.0) }.is_null() {
            // Not accepted, so still ours: dropping `block` frees it.
            return Err(io::Error::last_os_error());
        }
        // Accepted. Windows frees the block when the clipboard is emptied.
        mem::forget(block);
        Ok(())
    }

    /// A copy of the block that holds the clipboard's text. It is empty if the
    /// clipboard holds no text.
    fn text(&self) -> io::Result<Vec<u16>> {
        // SAFETY: the call takes a number and nothing else.
        if unsafe { IsClipboardFormatAvailable(TEXT) } == 0 {
            return Ok(Vec::new());
        }
        // SAFETY: the clipboard is open.
        let block = unsafe { GetClipboardData(TEXT) };
        if block.is_null() {
            // Whoever put the text there only promised it, to be made when
            // asked for, and has not made it. The call does not report why.
            return Err(io::Error::other(
                "the clipboard announces text but does not provide it",
            ));
        }
        // The block belongs to the clipboard. It stays valid while the
        // clipboard is open, and is not ours to free.
        // SAFETY: `block` is a handle to global memory, as it is for every
        // content in this format.
        let (units, len) = unsafe { (GlobalLock(block), GlobalSize(block) / size_of::<u16>()) };
        if units.is_null() {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: a locked block is readable over its whole size, global memory
        // is aligned for any type, and nothing writes to the block while the
        // clipboard is open. The unlock matches the lock above.
        unsafe {
            let copy = slice::from_raw_parts(units.cast::<u16>(), len).to_vec();
            GlobalUnlock(block);
            Ok(copy)
        }
    }
}

impl Drop for Clipboard {
    fn drop(&mut self) {
        // SAFETY: the call has no arguments. This is the thread that opened the
        // clipboard, since the lock guard in `self` cannot change threads.
        unsafe { CloseClipboard() };
    }
}

/// A block of global memory that still belongs to this process. Dropping it
/// frees the memory.
struct Block(HGLOBAL);

impl Block {
    /// Allocates a block the clipboard can take and copies `units` into it.
    fn holding(units: &[u16]) -> io::Result<Self> {
        // SAFETY: the call takes two numbers. The clipboard requires the memory
        // to be movable.
        let handle = unsafe { GlobalAlloc(GMEM_MOVEABLE, size_of_val(units)) };
        if handle.is_null() {
            return Err(io::Error::last_os_error());
        }
        // From here on the memory is freed when `block` is dropped.
        let block = Self(handle);
        // SAFETY: the handle is a valid block of global memory.
        let memory = unsafe { GlobalLock(block.0) };
        if memory.is_null() {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: the locked block is at least as large as `units`, aligned for
        // any type, and too new to overlap anything. The unlock matches the
        // lock above.
        unsafe {
            ptr::copy_nonoverlapping(units.as_ptr(), memory.cast::<u16>(), units.len());
            GlobalUnlock(block.0);
        }
        Ok(block)
    }
}

impl Drop for Block {
    fn drop(&mut self) {
        // SAFETY: the block is valid, unlocked, owned by `self` and not used
        // again.
        unsafe { GlobalFree(self.0) };
    }
}

/// Says what a failure to open the clipboard means. "Access denied" is what
/// Windows answers while another program has the clipboard open.
fn busy_if_denied(err: io::Error) -> io::Error {
    if err.raw_os_error() != Some(ERROR_ACCESS_DENIED as i32) {
        return err;
    }
    io::Error::new(
        io::ErrorKind::ResourceBusy,
        "another program is keeping the clipboard open",
    )
}

/// Calls `attempt` until it succeeds, at most `OPEN_ATTEMPTS` times and with a
/// pause after each failure. Returns the last failure if none succeeded.
fn retrying(mut attempt: impl FnMut() -> io::Result<()>) -> io::Result<()> {
    for _ in 1..OPEN_ATTEMPTS {
        if attempt().is_ok() {
            return Ok(());
        }
        thread::sleep(OPEN_PAUSE);
    }
    attempt()
}

/// `text` as a block for the clipboard: UTF-16 with a `\r` put before every
/// `\n` that lacks one, with its NULs left out and a single NUL to end it.
fn encode(text: &str) -> Vec<u16> {
    // UTF-16 never takes more units than UTF-8 takes bytes, so only the added
    // `\r`s can make the block outgrow this.
    let mut block = Vec::with_capacity(text.len() + 1);
    for unit in text.encode_utf16() {
        match unit {
            NUL => continue,
            LF if block.last() != Some(&CR) => block.push(CR),
            _ => {}
        }
        block.push(unit);
    }
    block.push(NUL);
    block
}

/// The text in a block from the clipboard: what precedes the first NUL, or the
/// whole block if whoever filled it left the NUL out. Half a surrogate pair,
/// which is not valid UTF-16, becomes U+FFFD.
fn decode(block: &[u16]) -> String {
    let end = block
        .iter()
        .position(|&unit| unit == NUL)
        .unwrap_or(block.len());
    String::from_utf16_lossy(&block[..end])
}

#[cfg(test)]
mod tests {
    use super::*;

    use windows_sys::Win32::System::DataExchange::{
        EnumClipboardFormats, RegisterClipboardFormatW,
    };
    use windows_sys::Win32::System::Ole::{CF_LOCALE, CF_OEMTEXT, CF_TEXT};

    /// The formats in which plain text is on the clipboard: the one it was put
    /// there in, and those Windows derives from that one.
    const PLAIN_TEXT: [u32; 4] = [TEXT, CF_TEXT as u32, CF_OEMTEXT as u32, CF_LOCALE as u32];

    /// The formats by which a program tells Windows not to keep what it puts
    /// on the clipboard in the clipboard history, and not to send it to the
    /// user's other devices. The first takes any content, the others a 32-bit
    /// zero.
    const NOT_FOR_THE_HISTORY: [&str; 3] = [
        "ExcludeClipboardContentFromMonitorProcessing",
        "CanIncludeInClipboardHistory",
        "CanUploadToCloudClipboard",
    ];

    /// The numbers under which Windows knows `NOT_FOR_THE_HISTORY`.
    fn history_marks() -> [u32; 3] {
        NOT_FOR_THE_HISTORY.map(|name| {
            let name: Vec<u16> = name.encode_utf16().chain([NUL]).collect();
            // SAFETY: `name` ends with a NUL and lives until the call returns.
            unsafe { RegisterClipboardFormatW(name.as_ptr()) }
        })
    }

    /// Marks what the clipboard holds as not for the history. `set_text` calls
    /// this in test builds; only the test against the real clipboard gets that
    /// far.
    pub(super) fn keep_out_of_history(clipboard: &Clipboard) -> io::Result<()> {
        for mark in history_marks() {
            clipboard.set(mark, Block::holding(&[0, 0])?)?;
        }
        Ok(())
    }

    impl Clipboard {
        /// The formats of what the clipboard holds, derived ones included.
        fn formats(&self) -> Vec<u32> {
            let mut formats = Vec::new();
            loop {
                let previous = formats.last().copied().unwrap_or(0);
                // SAFETY: the call takes a number, and the clipboard is open.
                match unsafe { EnumClipboardFormats(previous) } {
                    0 => return formats,
                    next => formats.push(next),
                }
            }
        }
    }

    /// The part of a block that is its text.
    fn text_of(block: &[u16]) -> &[u16] {
        block.split(|&unit| unit == NUL).next().unwrap_or_default()
    }

    /// What the real clipboard held when a test began. Dropping it puts that
    /// back, also when the test is failing.
    struct PutBack {
        /// The block of the text, or `None` if the clipboard was empty.
        text: Option<Vec<u16>>,
    }

    impl PutBack {
        /// Remembers what the clipboard holds. Returns `None` if that is more
        /// than plain text, because only plain text can be put back from here.
        fn remembering() -> Option<Self> {
            let clipboard = Clipboard::open().expect("the clipboard cannot be opened");
            // An earlier run of the test leaves the marks next to the text.
            let marks = history_marks();
            let is_plain = |format: &u32| PLAIN_TEXT.contains(format) || marks.contains(format);
            if !clipboard.formats().iter().all(is_plain) {
                return None;
            }
            let text = clipboard.text().expect("the clipboard cannot be read");
            Some(Self {
                text: (!text.is_empty()).then_some(text),
            })
        }

        /// Puts the block back as it was, which `set_text` would not: it
        /// rewrites line breaks.
        fn put_back(&self) -> io::Result<()> {
            let block = self.text.as_deref().map(Block::holding).transpose()?;
            let clipboard = Clipboard::open()?;
            clipboard.empty()?;
            if let Some(block) = block {
                clipboard.set(TEXT, block)?;
                // The history has this text already, from when it was copied.
                // Failing to say so is no reason to report the text as lost.
                let _ = keep_out_of_history(&clipboard);
            }
            Ok(())
        }
    }

    impl Drop for PutBack {
        fn drop(&mut self) {
            // Tried for far longer than the code under test tries: this is the
            // one step that must not be given up.
            let mut put_back = self.put_back();
            for _ in 0..100 {
                if put_back.is_ok() {
                    break;
                }
                put_back = self.put_back();
            }
            let before = text_of(self.text.as_deref().unwrap_or_default());
            let is_back = put_back
                .and_then(|()| Clipboard::open()?.text())
                .map(|now| text_of(&now) == before);
            // Neither message shows the content, which is the user's.
            match is_back {
                Ok(true) => println!("the clipboard holds again what it held before the test"),
                failed => {
                    eprintln!("WHAT THE CLIPBOARD HELD BEFORE THE TEST IS NOT BACK: {failed:?}");
                    if !thread::panicking() {
                        panic!("the clipboard could not be put back");
                    }
                }
            }
        }
    }

    /// Sets `text` and checks that `expected` is what can then be got. A
    /// failure shows no content, since what was got might be the user's.
    fn set_and_get(text: &str, expected: &str) {
        set_text(text).expect("the text cannot be set");
        let got = get_text().expect("the text cannot be got");
        assert!(
            got == expected,
            "{} bytes were set and {} expected back, but {} others came",
            text.len(),
            expected.len(),
            got.len()
        );
    }

    /// The variable that has to be set for the test below to do anything.
    /// Being asked for with `--ignored` is not enough: that also happens to
    /// whoever runs every ignored test at once.
    const ALLOWED_BY: &str = "FERTERM_TEST_REAL_CLIPBOARD";

    /// The one test that uses the real clipboard, which belongs to whoever is
    /// working at this machine. It does nothing unless `ALLOWED_BY` is set and
    /// the clipboard is empty or holds plain text, and it puts that back when
    /// it ends.
    #[test]
    #[ignore = "replaces the text on the real clipboard for a moment; set FERTERM_TEST_REAL_CLIPBOARD and run it by name"]
    fn text_set_on_the_real_clipboard_is_the_text_got_from_it() {
        if std::env::var_os(ALLOWED_BY).is_none() {
            println!("nothing was done: {ALLOWED_BY} is not set");
            return;
        }
        let Some(_put_back) = PutBack::remembering() else {
            println!(
                "nothing was done: the clipboard holds more than plain text, which could not be put back"
            );
            return;
        };

        let long = "a line of the long text, with a character from outside the BMP: 😀\r\n";
        let long = long.repeat(1_000_000 / long.len() + 1);
        for text in [
            "",
            "one line",
            "three lines,\r\nthe second of them empty:\r\n\r\nand a last one",
            "outside the BMP: 😀 𝄞 🦀, inside it: é ü 中 文",
            &long,
        ] {
            set_and_get(text, text);
        }

        // What other programs find there is what they expect.
        set_and_get(
            "lines\nfrom a\nterminal\n",
            "lines\r\nfrom a\r\nterminal\r\n",
        );
        set_and_get("cut\0short", "cutshort");
    }

    /// `text` in UTF-16 as the standard library encodes it, without a NUL.
    fn utf16(text: &str) -> Vec<u16> {
        text.encode_utf16().collect()
    }

    /// The block for `text`, checked to end with its NUL and returned without.
    fn encoded(text: &str) -> Vec<u16> {
        let mut block = encode(text);
        assert_eq!(block.pop(), Some(NUL), "the block does not end with a NUL");
        block
    }

    #[test]
    fn text_is_encoded_as_utf16_ending_with_a_nul() {
        assert_eq!(encode("hi"), [0x68, 0x69, 0]);
        assert_eq!(encode(""), [0]);
        assert_eq!(encoded("é ü 中 文"), utf16("é ü 中 文"));
    }

    #[test]
    fn characters_outside_the_bmp_are_encoded_as_surrogate_pairs() {
        // U+1F600 and U+1D11E
        assert_eq!(
            encode("a😀𝄞b"),
            [0x61, 0xD83D, 0xDE00, 0xD834, 0xDD1E, 0x62, 0]
        );
    }

    #[test]
    fn a_line_feed_without_a_carriage_return_is_given_one() {
        assert_eq!(encoded("one\ntwo\n"), utf16("one\r\ntwo\r\n"));
        assert_eq!(encoded("\n"), utf16("\r\n"));
        assert_eq!(encoded("\n\n"), utf16("\r\n\r\n"));
    }

    #[test]
    fn other_line_breaks_are_left_alone() {
        assert_eq!(encoded("one\r\ntwo\r\n"), utf16("one\r\ntwo\r\n"));
        assert_eq!(encoded("one\rtwo\r"), utf16("one\rtwo\r"));
        assert_eq!(encoded("\r\r\n"), utf16("\r\r\n"));
        assert_eq!(encoded("mixed\r\nbreaks\n"), utf16("mixed\r\nbreaks\r\n"));
    }

    #[test]
    fn nuls_are_left_out() {
        assert_eq!(encoded("a\0b\0"), utf16("ab"));
        assert_eq!(encode("\0"), [0]);
        // What is left decides about the line break, not what was there.
        assert_eq!(encoded("\r\0\n"), utf16("\r\n"));
        assert_eq!(encoded("\0\n"), utf16("\r\n"));
    }

    #[test]
    fn the_text_of_a_block_ends_at_the_first_nul() {
        let mut block = utf16("text");
        block.extend([0, 0x67, 0x68, 0]);
        assert_eq!(decode(&block), "text");
        assert_eq!(decode(&[0]), "");
        assert_eq!(decode(&[0, 0x61]), "");
    }

    #[test]
    fn a_block_without_a_nul_is_text_to_its_end() {
        assert_eq!(decode(&utf16("no end")), "no end");
        assert_eq!(decode(&[]), "");
    }

    #[test]
    fn surrogate_pairs_are_decoded() {
        assert_eq!(decode(&[0x61, 0xD83D, 0xDE00, 0xD834, 0xDD1E, 0]), "a😀𝄞");
    }

    #[test]
    fn half_a_surrogate_pair_is_replaced() {
        // A high half alone, a low half alone, and the two the wrong way round.
        assert_eq!(decode(&[0x61, 0xD83D, 0x62, 0]), "a\u{FFFD}b");
        assert_eq!(decode(&[0xDE00, 0x62, 0]), "\u{FFFD}b");
        assert_eq!(decode(&[0xDE00, 0xD83D, 0]), "\u{FFFD}\u{FFFD}");
        assert_eq!(decode(&[0x61, 0xD83D]), "a\u{FFFD}");
    }

    #[test]
    fn decoding_keeps_every_kind_of_line_break() {
        assert_eq!(decode(&utf16("a\r\nb\nc\rd\0")), "a\r\nb\nc\rd");
    }

    #[test]
    fn text_with_windows_line_breaks_survives_both_conversions() {
        for text in ["", "one line", "two\r\nlines\r\n", "é 中 😀 𝄞 🦀"] {
            assert_eq!(decode(&encode(text)), text);
        }
    }

    #[test]
    fn a_clipboard_that_is_open_elsewhere_is_reported_as_busy() {
        let denied = io::Error::from_raw_os_error(ERROR_ACCESS_DENIED as i32);
        assert_eq!(busy_if_denied(denied).kind(), io::ErrorKind::ResourceBusy);
    }

    #[test]
    fn other_failures_to_open_are_reported_as_they_are() {
        // The number of "not enough memory", which is no sign of being busy.
        let other = busy_if_denied(io::Error::from_raw_os_error(8));
        assert_eq!(other.raw_os_error(), Some(8));
    }

    #[test]
    fn a_failure_that_passes_is_not_reported() {
        // Up to the case where only the last attempt succeeds.
        for failures in 0..OPEN_ATTEMPTS {
            let mut attempts = 0;
            let result = retrying(|| {
                attempts += 1;
                if attempts <= failures {
                    return Err(io::Error::other("busy"));
                }
                Ok(())
            });
            assert!(result.is_ok(), "reported after {failures} failures");
            assert_eq!(attempts, failures + 1);
        }
    }

    #[test]
    fn a_failure_that_lasts_is_reported_once_every_attempt_was_made() {
        let mut attempts = 0;
        let result = retrying(|| {
            attempts += 1;
            Err(io::Error::other(format!("failure {attempts}")))
        });
        assert_eq!(attempts, OPEN_ATTEMPTS);
        assert_eq!(
            result.unwrap_err().to_string(),
            format!("failure {OPEN_ATTEMPTS}")
        );
    }
}
