//! Windows: the sound that the user has set for the default beep, which is
//! what `MessageBeep` plays for a message box with only an OK button.
//!
//! `sound` has no test: it would sound off on the speakers of whoever runs
//! the tests.

use windows_sys::Win32::System::Diagnostics::Debug::MessageBeep;
use windows_sys::Win32::UI::WindowsAndMessaging::MB_OK;

/// Plays the default beep. The call queues the sound and returns.
pub fn sound() {
    // SAFETY: the call takes a number and no pointer. It says whether the
    // sound was queued, which is nothing to act on.
    unsafe {
        MessageBeep(MB_OK);
    }
}
