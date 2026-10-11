//! A file held for reading without a copy of it in the program's memory.
//!
//! The system is asked to map the file: its bytes then stand at an address
//! like any others, are fetched from the disk a page at a time as they are
//! first looked at, and stay the system's own, to drop when memory is short
//! and to share with every other program that has the file open.
//!
//! That is what makes it affordable to hold a font of twenty megabytes for
//! the sake of a few of its characters. Measured on the machine this was
//! written on, with the five fonts that Windows borrows characters from, 47
//! megabytes of files between them: read into memory they add 47 megabytes
//! to what the program alone holds, and take 17 milliseconds to read.
//! Mapped they add a tenth of a megabyte and take a third of a millisecond,
//! and drawing 300 of their characters brings in 1.8 megabytes of pages,
//! which are the system's and not the program's.
//!
//! The price is that the bytes are only as lasting as the file. Nobody can
//! change the file while it is held, which `Mapped` sees to, but a disk
//! that goes away takes the bytes with it, and looking at them then ends
//! the program. So this is for files on a disk that stays.
//!
//! Each platform has its own way to map a file, in a module of its own that
//! is chosen at compile time and defines `Mapped`.

pub(super) use platform::Mapped;

#[cfg(windows)]
mod platform {
    use std::ffi::c_void;
    use std::fs::{File, OpenOptions};
    use std::io;
    use std::os::windows::fs::OpenOptionsExt;
    use std::os::windows::io::AsRawHandle;
    use std::path::Path;
    use std::ptr;

    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::Storage::FileSystem::FILE_SHARE_READ;
    use windows_sys::Win32::System::Memory::{
        CreateFileMappingW, FILE_MAP_READ, MEMORY_MAPPED_VIEW_ADDRESS, MapViewOfFile,
        PAGE_READONLY, UnmapViewOfFile,
    };

    /// The bytes of a file, as the system maps them. Dropping it lets go of
    /// the file.
    pub struct Mapped {
        /// Where the bytes are, and how many of them.
        start: *const u8,
        len: usize,
        /// The file, open for as long as its bytes are looked at. It was
        /// opened so that others may read it and nobody may write to it,
        /// which is what keeps the bytes from changing.
        _file: File,
    }

    // SAFETY: the bytes are only ever read, and neither they nor the file
    // belong to the thread that mapped them.
    unsafe impl Send for Mapped {}
    // SAFETY: as above, and nothing is changed through a shared reference.
    unsafe impl Sync for Mapped {}

    impl Mapped {
        /// Maps the file at `path`, all of it. Fails if the file cannot be
        /// opened for reading, is being written to by another program, or
        /// is empty, there being nothing of an empty file to map.
        pub fn open(path: &Path) -> io::Result<Mapped> {
            let file = OpenOptions::new()
                .read(true)
                .share_mode(FILE_SHARE_READ)
                .open(path)?;
            let len = usize::try_from(file.metadata()?.len())
                .map_err(|_| io::Error::from(io::ErrorKind::FileTooLarge))?;
            // SAFETY: the handle is that of a file open for reading. A size
            // of zero asks for all of the file, and the arguments that are
            // null may be.
            let mapping = unsafe {
                CreateFileMappingW(
                    file.as_raw_handle(),
                    ptr::null(),
                    PAGE_READONLY,
                    0,
                    0,
                    ptr::null(),
                )
            };
            if mapping.is_null() {
                return Err(io::Error::last_os_error());
            }
            // SAFETY: `mapping` was just made, for reading. A length of zero
            // asks for a view of all of it.
            let view = unsafe { MapViewOfFile(mapping, FILE_MAP_READ, 0, 0, 0) };
            let failure = io::Error::last_os_error();
            // The view keeps what it shows alive without this handle.
            // SAFETY: the handle came from `CreateFileMappingW` and is
            // closed nowhere else.
            unsafe { CloseHandle(mapping) };
            if view.Value.is_null() {
                return Err(failure);
            }
            Ok(Mapped {
                start: view.Value.cast(),
                len,
                _file: file,
            })
        }

        /// The whole file.
        pub fn bytes(&self) -> &[u8] {
            // SAFETY: the view starts at `start`, is as long as the file
            // was when it was mapped, and stays until this is dropped. The
            // file cannot have got shorter since: one that is mapped cannot
            // be cut short, and `_file` keeps anyone from writing to it.
            unsafe { std::slice::from_raw_parts(self.start, self.len) }
        }
    }

    impl Drop for Mapped {
        fn drop(&mut self) {
            let view = MEMORY_MAPPED_VIEW_ADDRESS {
                Value: self.start as *mut c_void,
            };
            // SAFETY: the view came from `MapViewOfFile`, is unmapped
            // nowhere else, and no reference into it outlives `self`.
            unsafe { UnmapViewOfFile(view) };
        }
    }
}

// No platform but Windows is built yet. Until one is, the file is read on
// the others, which is right and costs its whole size in memory.
#[cfg(not(windows))]
mod platform {
    use std::fs;
    use std::io;
    use std::path::Path;

    /// The bytes of a file, read into memory.
    pub struct Mapped(Vec<u8>);

    impl Mapped {
        /// Reads the file at `path`, all of it.
        pub fn open(path: &Path) -> io::Result<Mapped> {
            fs::read(path).map(Mapped)
        }

        /// The whole file.
        pub fn bytes(&self) -> &[u8] {
            &self.0
        }
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::io;

    use super::*;

    /// The path of a file that is there for one test, named for it.
    fn scratch(test: &str) -> std::path::PathBuf {
        std::env::temp_dir().join(format!("ferterm-mapped-{}-{test}", std::process::id()))
    }

    #[test]
    fn a_mapped_file_reads_as_the_file_does() {
        let path = scratch("reads");
        // More than one page, and not a whole number of them.
        let written: Vec<u8> = (0..70_001_u32).map(|n| (n % 251) as u8).collect();
        fs::write(&path, &written).unwrap();
        let read = Mapped::open(&path).map(|mapped| mapped.bytes().to_vec());
        // Once it is let go of, the file is anyone's to remove.
        fs::remove_file(&path).unwrap();
        assert_eq!(read.unwrap(), written);
    }

    #[test]
    fn a_file_that_is_not_there_is_not_mapped() {
        let Err(error) = Mapped::open(&scratch("absent")) else {
            panic!("mapped a file that does not exist");
        };
        assert_eq!(error.kind(), io::ErrorKind::NotFound);
    }

    #[cfg(windows)]
    #[test]
    fn a_mapped_file_cannot_be_written_to_or_emptied() {
        let path = scratch("held");
        fs::write(&path, b"what a font file holds").unwrap();
        let mapped = Mapped::open(&path).unwrap();
        assert!(fs::write(&path, b"").is_err());
        assert!(fs::OpenOptions::new().append(true).open(&path).is_err());
        // Others may still read it, as another window of this program does.
        assert_eq!(fs::read(&path).unwrap(), mapped.bytes());
        let again = Mapped::open(&path).unwrap();
        assert_eq!(again.bytes(), mapped.bytes());
        drop((mapped, again));
        fs::remove_file(&path).unwrap();
    }

    #[cfg(windows)]
    #[test]
    fn an_empty_file_is_not_mapped() {
        let path = scratch("empty");
        fs::write(&path, b"").unwrap();
        let mapped = Mapped::open(&path);
        fs::remove_file(&path).unwrap();
        assert!(mapped.is_err());
    }
}
