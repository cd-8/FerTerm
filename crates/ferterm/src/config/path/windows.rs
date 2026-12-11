//! Windows: the folder the system says is the user's Documents folder.

use std::ffi::{OsString, c_void};
use std::os::windows::ffi::OsStringExt;
use std::path::PathBuf;
use std::{ptr, slice};

use windows_sys::Win32::Foundation::HANDLE;
use windows_sys::core::{GUID, HRESULT, PWSTR};

/// The name that the system's list of known folders gives the user's
/// Documents folder, `FOLDERID_Documents`.
const FOLDERID_DOCUMENTS: GUID = GUID::from_u128(0xfdd39ad0_238f_46af_adb4_6c85480369c7);

// The two things asked of the system, and so declared here rather than had
// from `windows-sys`, where each comes with a large part of the shell or of
// COM. Both libraries are in the process already.
#[link(name = "shell32")]
unsafe extern "system" {
    fn SHGetKnownFolderPath(
        folder: *const GUID,
        flags: u32,
        token: HANDLE,
        path: *mut PWSTR,
    ) -> HRESULT;
}

#[link(name = "ole32")]
unsafe extern "system" {
    fn CoTaskMemFree(memory: *const c_void);
}

/// The path of the user's Documents folder as the system has it, or `None`
/// where it says none. The folder is not looked at: it may not be there.
pub fn documents() -> Option<PathBuf> {
    let mut path: PWSTR = ptr::null_mut();
    // SAFETY: `FOLDERID_DOCUMENTS` is a GUID that lives through the call, the
    // flags ask for nothing special, and a null token is the user that this
    // process runs as. `path` is a place for the pointer to be put in.
    let result =
        unsafe { SHGetKnownFolderPath(&FOLDERID_DOCUMENTS, 0, ptr::null_mut(), &mut path) };
    let found = if result >= 0 && !path.is_null() {
        // SAFETY: the call succeeded, which makes `path` a string of UTF-16
        // units that ends in a NUL, and it stays valid until it is freed
        // below. The length found is that of the units before the NUL.
        let units = unsafe {
            let mut length = 0;
            while *path.add(length) != 0 {
                length += 1;
            }
            slice::from_raw_parts(path, length)
        };
        Some(PathBuf::from(OsString::from_wide(units)))
    } else {
        None
    };
    // SAFETY: the memory is the caller's to free whether or not the call
    // succeeded, with this function, which accepts null, and it is not used
    // after it.
    unsafe { CoTaskMemFree(path as *const c_void) };
    found.filter(|path| !path.as_os_str().is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_system_says_where_the_documents_folder_is() {
        let documents = documents().expect("the system has a Documents folder");
        assert!(documents.is_absolute(), "{documents:?}");
    }
}
