//! Whether the windowing system has lost some of what a window showed.
//!
//! A window is asked to redraw for two reasons that look the same from
//! where the request arrives: the program has something new to show, or the
//! system no longer has all of what it was given, as when the window has
//! just come on the screen, has another size or was uncovered. In the first
//! case only what changed has to be put on the screen. In the second all of
//! it has to be, changed or not.

use winit::window::Window;

/// What the system has of the picture that a window was last given.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Exposure {
    /// Not all of it: the system wants pixels of the window that it does
    /// not have.
    Lost,
    /// All of it.
    Kept,
    /// There is no telling, here.
    Unknown,
}

/// Says whether all of `window` has to be put on the screen again whatever
/// has changed in it, because the system does not have what the window last
/// showed.
///
/// Ask while handling a request to redraw and before presenting anything,
/// since presenting is what tells the system that it has what it wanted.
///
/// On Windows the system keeps a region of the window that it wants
/// painted, which a redraw that the program asked for by itself leaves
/// empty, so the answer is whether there is one.
#[cfg(windows)]
pub fn exposure(window: &Window) -> Exposure {
    use std::ptr;

    use windows_sys::Win32::Foundation::{HWND, RECT};
    use windows_sys::core::BOOL;
    use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};

    // The one thing asked of the system's painting, and so declared here
    // rather than had from `windows-sys`, where it comes with all of GDI.
    #[link(name = "user32")]
    unsafe extern "system" {
        fn GetUpdateRect(window: HWND, rect: *mut RECT, erase: BOOL) -> BOOL;
    }

    let handle = window.window_handle().map(|handle| handle.as_raw());
    let Ok(RawWindowHandle::Win32(handle)) = handle else {
        return Exposure::Unknown;
    };
    // SAFETY: the handle is that of a window that is alive for as long as
    // `window` is borrowed. Without a rectangle to fill in, the call only
    // says whether there is a region to paint, and changes nothing.
    let wanted = unsafe { GetUpdateRect(handle.hwnd.get() as HWND, ptr::null_mut(), 0) };
    if wanted != 0 {
        Exposure::Lost
    } else {
        Exposure::Kept
    }
}

/// Says whether all of `window` has to be put on the screen again whatever
/// has changed in it, because the system does not have what the window last
/// showed.
///
/// Here there is no telling a redraw that the system needs from one that
/// the program asked for.
#[cfg(not(windows))]
pub fn exposure(_window: &Window) -> Exposure {
    Exposure::Unknown
}
