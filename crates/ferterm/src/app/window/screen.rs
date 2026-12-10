//! What the window can have of the screen the pointer is on.
//!
//! A window that is docked is put on the monitor of whoever called it up,
//! which is where the pointer is, and not where the window was last. winit
//! says where the monitors are and not where the pointer is, and not the
//! room that the taskbar leaves on a monitor either, so the system is asked
//! here.

use super::dock::Bounds;

/// The part of the monitor that the pointer is on that windows may take: all
/// of it but what the taskbar and the like take up, in pixels of the
/// desktop. `None` where the system cannot say.
///
/// A pointer that is on no monitor counts as on the nearest one.
#[cfg(windows)]
pub fn usable_area_under_pointer() -> Option<Bounds> {
    use std::ffi::c_void;
    use std::mem;

    use windows_sys::Win32::Foundation::{POINT, RECT};
    use windows_sys::Win32::UI::WindowsAndMessaging::GetCursorPos;
    use windows_sys::core::BOOL;

    /// `MONITORINFO`, as `GetMonitorInfoW` fills it in.
    #[repr(C)]
    struct MonitorInfo {
        size: u32,
        monitor: RECT,
        work: RECT,
        flags: u32,
    }

    /// The nearest monitor, for a point that is on none.
    const MONITOR_DEFAULTTONEAREST: u32 = 2;

    // The two things asked of the monitors, declared here rather than had
    // from `windows-sys`, where they come with all of GDI.
    #[link(name = "user32")]
    unsafe extern "system" {
        fn MonitorFromPoint(point: POINT, flags: u32) -> *mut c_void;
        fn GetMonitorInfoW(monitor: *mut c_void, info: *mut MonitorInfo) -> BOOL;
    }

    let mut pointer = POINT { x: 0, y: 0 };
    let mut info = MonitorInfo {
        size: mem::size_of::<MonitorInfo>() as u32,
        monitor: RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        },
        work: RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        },
        flags: 0,
    };
    // SAFETY: the pointer and the info are for the calls to fill in, the
    // info with its size in it as the call requires, and the monitor is a
    // handle that the system has just given. Nothing is kept.
    let known = unsafe {
        GetCursorPos(&mut pointer) != 0 && {
            let monitor = MonitorFromPoint(pointer, MONITOR_DEFAULTTONEAREST);
            !monitor.is_null() && GetMonitorInfoW(monitor, &mut info) != 0
        }
    };
    known.then(|| bounds_of(&info.work)).flatten()
}

/// The part of the monitor that the pointer is on that windows may take.
///
/// Here the system is not asked: `None`.
#[cfg(not(windows))]
pub fn usable_area_under_pointer() -> Option<Bounds> {
    None
}

/// The rectangle that the system calls `rect`, if it holds anything.
#[cfg(windows)]
fn bounds_of(rect: &windows_sys::Win32::Foundation::RECT) -> Option<Bounds> {
    let width = u32::try_from(rect.right.checked_sub(rect.left)?).ok()?;
    let height = u32::try_from(rect.bottom.checked_sub(rect.top)?).ok()?;
    (width > 0 && height > 0).then_some(Bounds {
        x: rect.left,
        y: rect.top,
        width,
        height,
    })
}

#[cfg(all(test, windows))]
mod tests {
    use windows_sys::Win32::Foundation::RECT;

    use super::*;

    fn rect(left: i32, top: i32, right: i32, bottom: i32) -> RECT {
        RECT {
            left,
            top,
            right,
            bottom,
        }
    }

    #[test]
    fn a_rectangle_of_the_system_is_a_position_and_a_size() {
        assert_eq!(
            bounds_of(&rect(-1920, 0, 0, 1040)),
            Some(Bounds {
                x: -1920,
                y: 0,
                width: 1920,
                height: 1040
            })
        );
    }

    #[test]
    fn a_rectangle_with_nothing_in_it_is_none() {
        assert_eq!(bounds_of(&rect(5, 5, 5, 50)), None);
        assert_eq!(bounds_of(&rect(5, 5, 50, 5)), None);
        assert_eq!(bounds_of(&rect(50, 50, 5, 5)), None);
        assert_eq!(bounds_of(&rect(i32::MIN, 0, i32::MAX, 10)), None);
    }

    /// Only that the system answers with a room that has a size. Where the
    /// pointer is, and what the screens are, is the machine's.
    #[test]
    fn the_system_has_room_for_a_window() {
        if let Some(area) = usable_area_under_pointer() {
            assert!(area.width > 0 && area.height > 0, "{area:?}");
        }
    }
}
