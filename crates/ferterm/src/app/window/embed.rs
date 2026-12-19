//! What it takes to have another program's window inside this one: the
//! handle to give that program, and taking the keyboard back from it.
//!
//! A window inside another has the keyboard for itself: while it does, this
//! window is in front and does not have the focus, and a click in this one
//! does not bring it back by itself.

use winit::window::Window;

/// The number of the native window, for a program that puts its own window
/// in it. `None` where that cannot be done.
#[cfg(windows)]
pub fn handle(window: &Window) -> Option<isize> {
    use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};

    match window.window_handle().ok()?.as_raw() {
        RawWindowHandle::Win32(handle) => Some(handle.hwnd.get()),
        _ => None,
    }
}

/// Gives `window` the keyboard, if the window that has it is one inside it.
#[cfg(windows)]
pub fn take_keyboard(window: &Window) {
    use windows_sys::Win32::Foundation::HWND;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::SetFocus;

    if is_in_front(window)
        && let Some(handle) = handle(window)
    {
        // SAFETY: the handle is that of a window that is there, made by this
        // thread, which is what the call asks for.
        unsafe { SetFocus(handle as HWND) };
    }
}

/// Whether a window inside `window` has the keyboard, and the user works in
/// it.
#[cfg(windows)]
pub fn has_lent_keyboard(window: &Window) -> bool {
    use windows_sys::Win32::Foundation::HWND;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetFocus;
    use windows_sys::Win32::UI::WindowsAndMessaging::IsChild;

    // SAFETY: the calls have no conditions: a window that is gone, or none at
    // all, is inside no other. A window inside this one shares what has the
    // keyboard with it, so this thread is told of it.
    is_in_front(window)
        && handle(window).is_some_and(|own| unsafe { IsChild(own as HWND, GetFocus()) } != 0)
}

/// Whether the window is the one the user works in, be it in a window
/// inside it.
#[cfg(windows)]
pub fn is_in_front(window: &Window) -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::GetForegroundWindow;

    // SAFETY: the call takes nothing and has no conditions.
    let front = unsafe { GetForegroundWindow() };
    handle(window) == Some(front as isize)
}

#[cfg(not(windows))]
pub fn handle(_window: &Window) -> Option<isize> {
    None
}

#[cfg(not(windows))]
pub fn take_keyboard(_window: &Window) {}

#[cfg(not(windows))]
pub fn has_lent_keyboard(_window: &Window) -> bool {
    false
}

#[cfg(not(windows))]
pub fn is_in_front(window: &Window) -> bool {
    window.has_focus()
}
