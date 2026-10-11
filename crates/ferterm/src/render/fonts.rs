//! Where font files come from: a path the caller names, or the platform's
//! font directories.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::{fs, io};

// Nothing asks a file for its names yet.
#[cfg(test)]
mod names;

/// The font files to draw with, read into memory.
///
/// There is always a regular face. The bold, italic and bold-italic faces are
/// optional: text in a style whose face is absent, or turns out not to be a
/// usable font, is drawn in the nearest face that is available, ending at
/// regular.
///
/// A clone shares the files with its original instead of copying them, so
/// one set of fonts can be read once and a clone handed to every renderer
/// that draws with it.
#[derive(Clone)]
pub struct Fonts {
    pub(super) regular: Font,
    pub(super) bold: Option<Font>,
    pub(super) italic: Option<Font>,
    pub(super) bold_italic: Option<Font>,
}

/// One face: a font file read into memory, and which of the fonts in the
/// file the face is. A file mostly holds one font, and a collection several.
///
/// Clones share the bytes. They are a `Vec` behind the `Arc`, although they
/// never change, because that is what reading a file gives: an `Arc<[u8]>`
/// would have each file copied once more as it is loaded.
#[derive(Clone)]
pub(super) struct Font {
    bytes: Arc<Vec<u8>>,
    index: u32,
}

impl Font {
    /// Reads the file at `path`, for the first of the fonts in it.
    fn read(path: &Path) -> io::Result<Font> {
        Ok(Font {
            bytes: Arc::new(fs::read(path)?),
            index: 0,
        })
    }

    /// The whole file.
    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    /// Which of the fonts in the file this is, counted from zero.
    pub fn index(&self) -> u32 {
        self.index
    }
}

impl Fonts {
    /// Reads a TrueType or OpenType file as the regular face, with no bold or
    /// italic faces. Of a collection of fonts, the first is the one read.
    ///
    /// Only reading the file can fail here. Whether it holds a usable font is
    /// found out by `Renderer::new`.
    pub fn from_file(path: &Path) -> io::Result<Fonts> {
        Ok(Fonts {
            regular: Font::read(path)?,
            bold: None,
            italic: None,
            bold_italic: None,
        })
    }

    /// Reads the platform's usual monospace family, with whichever of its
    /// bold and italic faces are installed.
    ///
    /// Fails with `io::ErrorKind::NotFound` if none of the families this
    /// module knows of is installed.
    pub fn system_monospace() -> io::Result<Fonts> {
        let dirs = platform::font_dirs();
        for family in platform::FAMILIES {
            for dir in &dirs {
                let Ok(regular) = Font::read(&dir.join(family.regular)) else {
                    continue;
                };
                let styled = |file: &str| match file {
                    "" => None,
                    file => Font::read(&dir.join(file)).ok(),
                };
                return Ok(Fonts {
                    regular,
                    bold: styled(family.bold),
                    italic: styled(family.italic),
                    bold_italic: styled(family.bold_italic),
                });
            }
        }
        Err(io::Error::new(
            io::ErrorKind::NotFound,
            "no known monospace font is installed",
        ))
    }
}

/// The file names of one font family's faces. A face the family does not ship
/// as a file of its own is an empty string.
struct Family {
    regular: &'static str,
    bold: &'static str,
    italic: &'static str,
    bold_italic: &'static str,
}

const fn family(
    regular: &'static str,
    bold: &'static str,
    italic: &'static str,
    bold_italic: &'static str,
) -> Family {
    Family {
        regular,
        bold,
        italic,
        bold_italic,
    }
}

// Each platform module lists the families to try, most preferred first, and
// the directories a family's files may be in. All of a family's files are
// taken from the first directory that has its regular face.

#[cfg(windows)]
mod platform {
    use super::*;

    pub const FAMILIES: &[Family] = &[
        family(
            "consola.ttf",
            "consolab.ttf",
            "consolai.ttf",
            "consolaz.ttf",
        ),
        // A variable font: one file, whose default instance is the regular weight.
        family("CascadiaMono.ttf", "", "", ""),
        family("cour.ttf", "courbd.ttf", "couri.ttf", "courbi.ttf"),
    ];

    /// Fonts installed for everyone, then those installed for this user only.
    pub fn font_dirs() -> Vec<PathBuf> {
        let windows =
            std::env::var_os("WINDIR").map_or_else(|| r"C:\Windows".into(), PathBuf::from);
        let mut dirs = vec![windows.join("Fonts")];
        if let Some(local_app_data) = std::env::var_os("LOCALAPPDATA") {
            dirs.push(PathBuf::from(local_app_data).join(r"Microsoft\Windows\Fonts"));
        }
        dirs
    }
}

// Not yet run on a real machine: a best-effort list.
#[cfg(target_os = "macos")]
mod platform {
    use super::*;

    pub const FAMILIES: &[Family] = &[
        // A collection holding every style. Only its first face, the regular
        // one, is used.
        family("Menlo.ttc", "", "", ""),
        family("Monaco.ttf", "", "", ""),
        family(
            "Courier New.ttf",
            "Courier New Bold.ttf",
            "Courier New Italic.ttf",
            "Courier New Bold Italic.ttf",
        ),
    ];

    pub fn font_dirs() -> Vec<PathBuf> {
        let dirs = [
            "/System/Library/Fonts",
            "/System/Library/Fonts/Supplemental",
            "/Library/Fonts",
        ];
        dirs.into_iter().map(PathBuf::from).collect()
    }
}

// Not yet run on a real machine: a best-effort list.
#[cfg(all(unix, not(target_os = "macos")))]
mod platform {
    use super::*;

    pub const FAMILIES: &[Family] = &[
        family(
            "DejaVuSansMono.ttf",
            "DejaVuSansMono-Bold.ttf",
            "DejaVuSansMono-Oblique.ttf",
            "DejaVuSansMono-BoldOblique.ttf",
        ),
        family(
            "LiberationMono-Regular.ttf",
            "LiberationMono-Bold.ttf",
            "LiberationMono-Italic.ttf",
            "LiberationMono-BoldItalic.ttf",
        ),
    ];

    /// Where Debian, Fedora and Arch respectively put the families above.
    pub fn font_dirs() -> Vec<PathBuf> {
        let dirs = [
            "/usr/share/fonts/truetype/dejavu",
            "/usr/share/fonts/truetype/liberation",
            "/usr/share/fonts/dejavu-sans-mono-fonts",
            "/usr/share/fonts/liberation-mono",
            "/usr/share/fonts/TTF",
            "/usr/share/fonts/liberation",
        ];
        dirs.into_iter().map(PathBuf::from).collect()
    }
}

#[cfg(not(any(windows, unix)))]
mod platform {
    use super::*;

    pub const FAMILIES: &[Family] = &[];

    pub fn font_dirs() -> Vec<PathBuf> {
        Vec::new()
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    impl Font {
        /// A face whose file holds `bytes`, whether or not they are a font.
        pub fn holding(bytes: &[u8]) -> Font {
            Font {
                bytes: Arc::new(bytes.to_vec()),
                index: 0,
            }
        }

        /// The font at `index` in the same file, if the file has that many.
        pub fn numbered(&self, index: u32) -> Font {
            Font {
                bytes: self.bytes.clone(),
                index,
            }
        }
    }

    /// The system font, or `None` after saying why the calling test is
    /// skipped. A machine without a known font should not fail the tests.
    pub fn system_fonts() -> Option<Fonts> {
        match Fonts::system_monospace() {
            Ok(fonts) => Some(fonts),
            Err(error) => {
                eprintln!("skipped: {error}");
                None
            }
        }
    }

    #[test]
    fn the_system_family_has_a_regular_face() {
        let Some(fonts) = system_fonts() else { return };
        assert!(!fonts.regular.bytes().is_empty());
    }

    #[test]
    fn a_file_becomes_the_regular_face_alone() {
        let Some(system) = system_fonts() else { return };
        let path = std::env::temp_dir().join(format!("ferterm-font-{}.ttf", std::process::id()));
        fs::write(&path, system.regular.bytes()).unwrap();
        let fonts = Fonts::from_file(&path);
        fs::remove_file(&path).unwrap();

        let fonts = fonts.unwrap();
        assert_eq!(fonts.regular.bytes(), system.regular.bytes());
        assert!(fonts.bold.is_none() && fonts.italic.is_none() && fonts.bold_italic.is_none());
    }

    #[test]
    fn a_clone_shares_the_files_with_its_original() {
        let Some(fonts) = system_fonts() else { return };
        let clone = fonts.clone();
        let same_bytes = |one: &Font, other: &Font| std::ptr::eq(one.bytes(), other.bytes());
        assert!(same_bytes(&fonts.regular, &clone.regular));
        for (face, cloned) in [
            (&fonts.bold, &clone.bold),
            (&fonts.italic, &clone.italic),
            (&fonts.bold_italic, &clone.bold_italic),
        ] {
            match (face, cloned) {
                (Some(face), Some(cloned)) => assert!(same_bytes(face, cloned)),
                (None, None) => {}
                _ => panic!("a clone has other faces than its original"),
            }
        }
    }

    #[test]
    fn a_missing_file_is_an_error() {
        let missing = std::env::temp_dir().join("ferterm-no-such-font.ttf");
        let Err(error) = Fonts::from_file(&missing) else {
            panic!("read a file that does not exist");
        };
        assert_eq!(error.kind(), io::ErrorKind::NotFound);
    }
}
