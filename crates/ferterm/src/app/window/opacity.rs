//! A window that shows some of what is behind it.
//!
//! On Windows that is a layered window: the system keeps what the window
//! showed and blends it with what is behind it, as much as it is told to.
//! The window is drawn into as for any other. A window that is not layered
//! costs the system none of that, so a window that is to be as solid as
//! windows are is never made one.
//!
//! The windowing library sets the styles of a window from what it knows of
//! it, again and whole, each time something about the window changes
//! that it keeps account of: whether it is shown, whether it is above the
//! others or maximised, or fills the screen. It knows nothing of this
//! style, which is gone then. So whoever asks for opacity has to ask again
//! after any of those, and [`apply`] is cheap where the window is as it was
//! asked to be.

use winit::window::Window;

/// How much of itself a window shows, from 0, none, to 255, all of it, for
/// an opacity from 0 to 1. One that is beyond those is the nearest of them.
#[cfg(any(windows, test))]
fn alpha(opacity: f32) -> u8 {
    (opacity.clamp(0.0, 1.0) * 255.0).round() as u8
}

/// Has `window` show `opacity` of itself, 1 being all of it and so a window
/// as every other. A window that is asked for 1 or more is not changed at
/// all.
///
/// A window that is as it was asked to be already is left alone, which is
/// all there is to ask of the system then: a style is looked at.
#[cfg(windows)]
pub fn apply(window: &Window, opacity: f32) {
    use windows_sys::Win32::Foundation::HWND;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GWL_EXSTYLE, GetWindowLongPtrW, LWA_ALPHA, SetLayeredWindowAttributes, SetWindowLongPtrW,
        WS_EX_LAYERED,
    };
    use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};

    if opacity >= 1.0 {
        return;
    }
    let handle = window.window_handle().map(|handle| handle.as_raw());
    let Ok(RawWindowHandle::Win32(handle)) = handle else {
        return;
    };
    let hwnd = handle.hwnd.get() as HWND;
    // SAFETY: the handle is that of a window that is alive for as long as
    // `window` is borrowed. The calls only change how the system shows it.
    unsafe {
        let style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        let layered = WS_EX_LAYERED as isize;
        if style & layered != 0 {
            return;
        }
        SetWindowLongPtrW(hwnd, GWL_EXSTYLE, style | layered);
        // No colour is left out: how much shows is all that is asked.
        SetLayeredWindowAttributes(hwnd, 0, alpha(opacity), LWA_ALPHA);
    }
}

/// Has `window` show `opacity` of itself. Here nothing is done: a window
/// is as solid as the system makes it.
#[cfg(not(windows))]
pub fn apply(_window: &Window, _opacity: f32) {}

/// Has `window` show `opacity` of itself from now on, whatever it showed
/// before: for a window that already shows part of itself and is asked to
/// show another part, or all. Where `apply` leaves a window that is
/// layered alone, this sets how much of it shows again.
///
/// A window that is solid and is asked to be solid is not changed at all.
/// One that was layered is left layered and shows all of itself, which
/// looks as a solid window does, and costs the system what a layered one
/// does until it is closed.
#[cfg(windows)]
pub fn change(window: &Window, opacity: f32) {
    use windows_sys::Win32::Foundation::HWND;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GWL_EXSTYLE, GetWindowLongPtrW, LWA_ALPHA, SetLayeredWindowAttributes, SetWindowLongPtrW,
        WS_EX_LAYERED,
    };
    use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};

    let handle = window.window_handle().map(|handle| handle.as_raw());
    let Ok(RawWindowHandle::Win32(handle)) = handle else {
        return;
    };
    let hwnd = handle.hwnd.get() as HWND;
    // SAFETY: the handle is that of a window that is alive for as long as
    // `window` is borrowed. The calls only change how the system shows it.
    unsafe {
        let style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        let layered = WS_EX_LAYERED as isize;
        if style & layered == 0 {
            if opacity >= 1.0 {
                return;
            }
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, style | layered);
        }
        SetLayeredWindowAttributes(hwnd, 0, alpha(opacity), LWA_ALPHA);
    }
}

/// Has `window` show `opacity` of itself from now on. Here nothing is done.
#[cfg(not(windows))]
pub fn change(_window: &Window, _opacity: f32) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_opacity_is_that_much_of_the_most_a_window_can_show() {
        assert_eq!(alpha(1.0), 255);
        assert_eq!(alpha(0.5), 128);
        assert_eq!(alpha(0.1), 26);
        assert_eq!(alpha(0.0), 0);
    }

    #[test]
    fn an_opacity_beyond_the_limits_is_the_nearest_of_them() {
        assert_eq!(alpha(1.5), 255);
        assert_eq!(alpha(-1.0), 0);
        assert_eq!(alpha(f32::NAN), 0);
    }

    #[test]
    fn a_window_that_shows_more_of_itself_never_shows_less() {
        let mut before = 0;
        for tenth in 0..=100 {
            let now = alpha(tenth as f32 / 100.0);
            assert!(now >= before, "{tenth}");
            before = now;
        }
    }
}
