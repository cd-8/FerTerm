//! Windows: the shell opens the address, as it does one typed in its Run
//! box, in the program that is registered for the address's scheme.

use std::io;
use std::ptr;

use windows_sys::Win32::Foundation::{HINSTANCE, HWND};
use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows_sys::core::PCWSTR;

// The one thing asked of the shell, and so declared here rather than had
// from `windows-sys`, where it comes with all the rest of the shell.
#[link(name = "shell32")]
unsafe extern "system" {
    fn ShellExecuteW(
        window: HWND,
        operation: PCWSTR,
        file: PCWSTR,
        parameters: PCWSTR,
        directory: PCWSTR,
        show: i32,
    ) -> HINSTANCE;
}

/// What `ShellExecuteW` returns more than when it has done what was asked.
const FAILED_UP_TO: isize = 32;

/// What it returns when no program is registered for what it was given.
const NO_ASSOCIATION: isize = 31;

/// Hands `address` to the shell to open. It must be an address of the web
/// without a NUL in it: the shell runs whatever else it is given.
///
/// The call is made on the calling thread and returns once the shell has
/// passed the address on. That can take a noticeable moment the first time,
/// when the shell loads what it needs for it into this process.
pub fn launch(address: &str) -> io::Result<()> {
    let (operation, file) = (wide("open"), wide(address));
    // SAFETY: both strings end in a NUL and live until the call returns.
    // The other pointers may be null: no window to own what the shell
    // shows, no parameters, and the directory the program is in.
    let result = unsafe {
        ShellExecuteW(
            ptr::null_mut(),
            operation.as_ptr(),
            file.as_ptr(),
            ptr::null(),
            ptr::null(),
            SW_SHOWNORMAL,
        )
    };
    // Not a handle to anything, for all its type: a number, which says
    // what went wrong if it is a small one.
    match result as isize {
        NO_ASSOCIATION => Err(io::Error::other(
            "no program is set up to open addresses of the web",
        )),
        code if code <= FAILED_UP_TO => Err(io::Error::other(format!(
            "Windows could not open it (error {code})"
        ))),
        _ => Ok(()),
    }
}

/// `text` as Windows takes it: UTF-16 that ends with a NUL.
fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    // `launch` has no test: it would start the browser of whoever runs the
    // tests.

    #[test]
    fn text_is_handed_over_as_utf_16_that_ends_with_a_nul() {
        assert_eq!(wide(""), [0]);
        assert_eq!(wide("ab"), [0x61, 0x62, 0]);
        // One unit for a character of the first plane, two beyond it.
        assert_eq!(wide("\u{4e16}"), [0x4e16, 0]);
        assert_eq!(wide("\u{1f600}"), [0xd83d, 0xde00, 0]);
    }
}
