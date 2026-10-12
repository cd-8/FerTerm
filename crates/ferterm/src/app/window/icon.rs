//! The program's icon on its window.
//!
//! The window has no title bar to show an icon in, but the system shows a
//! window's icon wherever it lists the window: on its button in the
//! taskbar, among the windows that Alt+Tab goes through, and in the
//! window's own menu.
//!
//! On Windows the icon is a resource of the executable, which the build
//! puts there (see `build.rs`), and the system makes of it what a window
//! needs. Nothing is decoded here, and the program holds no picture of its
//! own besides. Elsewhere a window is not given an icon yet.

use winit::window::WindowAttributes;

/// The number the icon has among the executable's resources:
/// `resources/make.ps1` writes it there under this number.
#[cfg(windows)]
const RESOURCE: u16 = 1;

/// Has the window that is created with `attributes` show the program's
/// icon.
///
/// A window has two icons, a small one and a large one, and the system
/// shows whichever is nearer the size it needs. The icon in the executable
/// is a picture for each of several sizes, drawn for that size, so each of
/// the two is asked for at the size the system uses it at: scaled from the
/// other one, the small one would be a blur.
///
/// An executable that was built without its resources has no icon to give,
/// and its window is left with the one the system gives a window that has
/// none.
#[cfg(windows)]
pub fn with_icon(attributes: WindowAttributes) -> WindowAttributes {
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_CXSMICON, SM_CYSMICON};
    use winit::dpi::PhysicalSize;
    use winit::platform::windows::WindowAttributesExtWindows;

    // SAFETY: each call asks the system for a number and changes nothing.
    let (width, height) = unsafe { (GetSystemMetrics(SM_CXSMICON), GetSystemMetrics(SM_CYSMICON)) };
    // Nothing by nothing, which is the answer of a system that cannot say,
    // gets the large icon in the small one's place.
    let small = PhysicalSize::new(width.unsigned_abs(), height.unsigned_abs());
    attributes
        .with_window_icon(icon(Some(small)))
        .with_taskbar_icon(icon(None))
}

/// Has the window that is created with `attributes` show the program's
/// icon.
///
/// Here a window is not given one yet, and shows what the system gives a
/// window that has none.
#[cfg(not(windows))]
pub fn with_icon(attributes: WindowAttributes) -> WindowAttributes {
    attributes
}

/// The icon out of the executable at `size` pixels, or at the size of the
/// system's large icons for `None`. `None` if the executable has no icon.
#[cfg(windows)]
fn icon(size: Option<winit::dpi::PhysicalSize<u32>>) -> Option<winit::window::Icon> {
    use winit::platform::windows::IconExtWindows;

    winit::window::Icon::from_resource(RESOURCE, size).ok()
}

// Where the build links the resources: see `build.rs`.
#[cfg(all(test, windows, target_env = "msvc"))]
mod tests {
    use super::*;

    // The tests are a program that is linked as `ferterm.exe` is, so they
    // have its resources.
    #[test]
    fn the_executable_has_the_icon_under_the_number_it_is_asked_for_by() {
        assert!(icon(None).is_some());
        assert!(with_icon(WindowAttributes::default()).window_icon.is_some());
    }
}
