//! The list that Windows keeps of the font files that are installed.
//!
//! Each file is a value in the registry. Its data is where the file is, and
//! its name is made from what the fonts in the file are called: `Consolas
//! Bold (TrueType)` for `consolab.ttf`, and `MS Gothic & MS UI Gothic & MS
//! PGothic (TrueType)` for the three fonts of `msgothic.ttc`. The fonts
//! installed for everyone are under one key, and those that the user
//! installed for themselves under another.
//!
//! A name in the list is not the family name that a font is asked for by:
//! it has the style in it and a suffix, and whoever installed the font
//! chose how to write it. So nothing is concluded from these names here but
//! which files are worth opening, to read what they say themselves.
//!
//! The functions of the registry are declared in this file. `windows-sys`
//! has them too, behind its feature `Win32_System_Registry`, which this
//! crate does not turn on.

use std::ffi::{OsString, c_void};
use std::os::windows::ffi::OsStringExt;
use std::path::{Path, PathBuf};
use std::ptr;

use windows_sys::Win32::Foundation::{ERROR_MORE_DATA, ERROR_SUCCESS};

/// Where the list is, under the key of the machine and under that of the
/// user.
const FONTS: &str = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\Fonts";

/// How long the name of an entry and the path of its file may be for the
/// entry to be read, in units of UTF-16. Windows allows more, but the names
/// it makes are a hundred or so units long, and a path is seldom let be
/// longer than 260.
const NAME_UNITS: usize = 512;
const FILE_UNITS: usize = 520;

/// The font files that are listed under a name that starts with `family`,
/// when case, spacing and punctuation are disregarded: `Cascadia Mono
/// Regular (TrueType)` starts with "Cascadia Mono", and
/// `MiriamLibre-Regular (TrueType)` with "Miriam Libre". Of a file that is
/// listed under the names of several fonts, any of them may be the one.
///
/// They are the files in which the fonts of the family are most likely to
/// be, and are not known to hold any. A file in the list need not exist.
///
/// `fonts_dir` is the directory that Windows keeps its own fonts in, where
/// a file is that the list has by its name alone.
pub fn files_listed_as(family: &str, fonts_dir: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    let family: String = letters(family).collect();
    // Every name starts with nothing.
    if family.is_empty() {
        return files;
    }
    let starts_with_family = |font: &str| {
        let mut font = letters(font);
        family.chars().all(|letter| font.next() == Some(letter))
    };
    for root in [HKEY_LOCAL_MACHINE, HKEY_CURRENT_USER] {
        // The user's key is not there until they install a font.
        let Some(list) = Key::open(root, FONTS) else {
            continue;
        };
        list.each_text(|name, file| {
            let name = String::from_utf16_lossy(name);
            if name.split(" & ").any(starts_with_family) {
                // A file elsewhere is listed by its whole path, which
                // joining leaves as it is.
                files.push(fonts_dir.join(OsString::from_wide(file)));
            }
        });
    }
    files
}

/// The letters and digits of `name` in lower case: what is left of it when
/// case, spacing and punctuation are disregarded.
fn letters(name: &str) -> impl Iterator<Item = char> {
    let letters = name.chars().filter(|ch| ch.is_alphanumeric());
    letters.flat_map(char::to_lowercase)
}

/// A key of the registry, open for reading its values. Dropping it closes
/// the key.
struct Key(HKEY);

impl Key {
    /// Opens the key at `path` under `root`. `None` if there is no such key
    /// or it may not be read.
    fn open(root: HKEY, path: &str) -> Option<Key> {
        let path: Vec<u16> = path.encode_utf16().chain([0]).collect();
        let mut key = ptr::null_mut();
        // SAFETY: `path` ends in a NUL and lives until the call returns, and
        // `key` is a place for the handle to be written to.
        let status = unsafe { RegOpenKeyExW(root, path.as_ptr(), 0, KEY_QUERY_VALUE, &mut key) };
        (status == ERROR_SUCCESS).then_some(Key(key))
    }

    /// Calls `each` with the name and the data of every value of the key
    /// whose data is a text, both as UTF-16 without a NUL at the end.
    ///
    /// A value whose name or text is longer than `NAME_UNITS` or
    /// `FILE_UNITS` is passed over.
    fn each_text(&self, mut each: impl FnMut(&[u16], &[u16])) {
        let mut name = [0_u16; NAME_UNITS];
        let mut text = [0_u16; FILE_UNITS];
        for index in 0.. {
            let mut name_units = NAME_UNITS as u32;
            let mut text_bytes = size_of_val(&text) as u32;
            let mut kind = 0;
            // SAFETY: the key is open. Each buffer is as long as the length
            // passed with it says, which for the name is in units and for
            // the data in bytes. The lengths and the kind are places to
            // write to, and the argument that is null has to be.
            let status = unsafe {
                RegEnumValueW(
                    self.0,
                    index,
                    name.as_mut_ptr(),
                    &mut name_units,
                    ptr::null(),
                    &mut kind,
                    text.as_mut_ptr().cast(),
                    &mut text_bytes,
                )
            };
            match status {
                ERROR_SUCCESS if kind == REG_SZ => {
                    let name = &name[..(name_units as usize).min(NAME_UNITS)];
                    let text = &text[..(text_bytes as usize / 2).min(FILE_UNITS)];
                    // A text is stored with the NUL that ends it, as a rule.
                    let text = text.split(|&unit| unit == 0).next().unwrap_or_default();
                    each(name, text);
                }
                // Not a text, or too long for the buffers.
                ERROR_SUCCESS | ERROR_MORE_DATA => {}
                // There are no more values, or no more of them can be read.
                _ => break,
            }
        }
    }
}

impl Drop for Key {
    fn drop(&mut self) {
        // SAFETY: the handle came from `RegOpenKeyExW` and is closed nowhere
        // else.
        unsafe { RegCloseKey(self.0) };
    }
}

// What follows is named and typed as `windows-sys` has it, so that its own
// declarations can take the place of these.

/// A handle to a key of the registry.
#[allow(clippy::upper_case_acronyms)]
type HKEY = *mut c_void;

/// The keys that everything about the machine, and about the user, is
/// under. They are always open.
const HKEY_LOCAL_MACHINE: HKEY = -2147483646i32 as _;
const HKEY_CURRENT_USER: HKEY = -2147483647i32 as _;

/// The right to read the values of a key.
const KEY_QUERY_VALUE: u32 = 1;

/// The kind of a value that is a text.
const REG_SZ: u32 = 1;

#[link(name = "advapi32")]
unsafe extern "system" {
    fn RegOpenKeyExW(
        hkey: HKEY,
        lpsubkey: *const u16,
        uloptions: u32,
        samdesired: u32,
        phkresult: *mut HKEY,
    ) -> u32;

    fn RegEnumValueW(
        hkey: HKEY,
        dwindex: u32,
        lpvaluename: *mut u16,
        lpcchvaluename: *mut u32,
        lpreserved: *const u32,
        lptype: *mut u32,
        lpdata: *mut u8,
        lpcbdata: *mut u32,
    ) -> u32;

    fn RegCloseKey(hkey: HKEY) -> u32;
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The directory that the tests say Windows keeps its fonts in.
    const FONTS_DIR: &str = r"C:\Windows\Fonts";

    fn listed_as(family: &str) -> Vec<PathBuf> {
        files_listed_as(family, Path::new(FONTS_DIR))
    }

    #[test]
    fn only_letters_and_digits_count_in_a_name() {
        for (name, left) in [
            ("Cascadia Mono", "cascadiamono"),
            ("MiriamLibre-Regular", "miriamlibreregular"),
            ("MingLiU_HKSCS-ExtB", "mingliuhkscsextb"),
            ("ＭＳ ゴシック", "ｍｓゴシック"),
            (" - (&) ", ""),
        ] {
            assert_eq!(letters(name).collect::<String>(), left);
        }
    }

    #[test]
    fn the_files_of_an_installed_family_are_listed() {
        let files = listed_as("consolas");
        if files.is_empty() {
            eprintln!("skipped: Consolas is not installed");
            return;
        }
        let regular = Path::new(FONTS_DIR).join("consola.ttf");
        assert!(
            files.iter().any(|file| {
                let (file, regular) = (file.as_os_str(), regular.as_os_str());
                file.eq_ignore_ascii_case(regular)
            }),
            "{files:?}"
        );
        // A handful of files, and not every font file there is.
        assert!(files.len() <= 16, "{files:?}");
        for file in files {
            assert!(file.is_absolute(), "{file:?}");
        }
    }

    #[test]
    fn a_file_is_listed_under_each_of_the_fonts_in_it() {
        let named = |family: &str| -> Vec<PathBuf> {
            let files = listed_as(family);
            let gothic = |file: &PathBuf| {
                let name = file.file_name().unwrap_or_default();
                name.eq_ignore_ascii_case("msgothic.ttc")
            };
            files.into_iter().filter(gothic).collect()
        };
        if named("MS Gothic").is_empty() {
            eprintln!("skipped: MS Gothic is not installed");
            return;
        }
        // The file is listed as "MS Gothic & MS UI Gothic & MS PGothic".
        assert_eq!(named("MS UI Gothic").len(), 1);
        assert_eq!(named("ms pgothic").len(), 1);
        assert_eq!(named("Gothic"), [] as [PathBuf; 0]);
    }

    #[test]
    fn no_file_is_listed_under_a_name_that_no_font_has() {
        for family in ["No Such Family 6b1f", "", " - ", "(TrueType)"] {
            assert_eq!(listed_as(family), [] as [PathBuf; 0], "{family:?}");
        }
    }

    #[test]
    fn a_key_that_is_not_there_does_not_open() {
        let absent = format!(r"{FONTS}\No Such Key 6b1f");
        assert!(Key::open(HKEY_LOCAL_MACHINE, &absent).is_none());
        assert!(Key::open(HKEY_CURRENT_USER, &absent).is_none());
    }

    #[test]
    fn every_entry_of_the_list_is_a_name_and_a_file() {
        let Some(list) = Key::open(HKEY_LOCAL_MACHINE, FONTS) else {
            eprintln!("skipped: this Windows has no list of fonts");
            return;
        };
        let mut entries = 0;
        list.each_text(|name, file| {
            entries += 1;
            assert!(!name.is_empty() && !name.contains(&0), "{name:?}");
            assert!(!file.contains(&0), "{file:?}");
        });
        assert!(entries > 0);
    }
}
