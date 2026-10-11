//! Which font the window's text is drawn in, and the reading of its files.
//!
//! A renderer keeps the font files it is given, and there is a new renderer
//! for every size of text. So what is kept and handed on is a [`Typeface`],
//! which says where the files are, and each renderer has them read again.
//! This is the one place that reads them.

use std::io;
use std::path::{Path, PathBuf};

use crate::render::{Fonts, Renderer, Theme};

/// A font to draw text in: one in a file, or the platform's usual monospace
/// family, which is the default.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Typeface {
    /// The file the font is in. `None` for the platform's family.
    file: Option<PathBuf>,
}

impl Typeface {
    /// The font in the TrueType or OpenType file at `path`, which is drawn
    /// in for bold and italic text too.
    ///
    /// # Errors
    ///
    /// Fails if the file cannot be read or does not hold a font that can be
    /// used.
    pub fn from_file(path: &Path) -> io::Result<Typeface> {
        let typeface = Typeface {
            file: Some(path.to_owned()),
        };
        // Whether a file holds a font is found out by a renderer, at any
        // size.
        Renderer::new(typeface.fonts()?, 16.0, Theme::default()).map_err(io::Error::other)?;
        Ok(typeface)
    }

    /// Reads the font files.
    ///
    /// # Errors
    ///
    /// Fails if the file can no longer be read, or none of the platform's
    /// families that this program knows of is installed.
    pub fn fonts(&self) -> io::Result<Fonts> {
        match &self.file {
            Some(path) => Fonts::from_file(path),
            None => Fonts::system_monospace(),
        }
    }
}

#[cfg(test)]
pub(super) mod tests {
    use std::{env, fs, process};

    use super::*;

    /// A font file that this machine has and that is not of the platform's
    /// usual monospace family, or `None` after saying why the calling test
    /// is skipped: a machine without one should not fail the tests.
    pub fn font_file() -> Option<PathBuf> {
        let windows = env::var_os("WINDIR").map_or_else(|| r"C:\Windows".into(), PathBuf::from);
        let files = ["arial.ttf", "times.ttf", "georgia.ttf"];
        let found = files
            .iter()
            .map(|file| windows.join("Fonts").join(file))
            .find(|path| path.is_file());
        if found.is_none() {
            eprintln!("skipped: none of {files:?} is installed");
        }
        found
    }

    /// A file in the temporary folder that holds `contents`, under a name
    /// that no other test and no other run of the tests uses. It is not
    /// removed.
    pub fn temp_file(name: &str, contents: &[u8]) -> PathBuf {
        let path = env::temp_dir().join(format!("ferterm-typeface-{}-{name}", process::id()));
        fs::write(&path, contents).unwrap();
        path
    }

    #[test]
    fn the_default_is_the_platforms_family() {
        let typeface = Typeface::default();
        // Where there is such a family, its files are read like any others.
        match (typeface.fonts(), Fonts::system_monospace()) {
            (Ok(_), Ok(_)) => {}
            (Err(error), Err(_)) => eprintln!("skipped: {error}"),
            _ => panic!("the default is another font than the platform's"),
        }
    }

    #[test]
    fn a_font_file_is_a_typeface_that_a_renderer_can_draw_with() {
        let Some(file) = font_file() else { return };
        let typeface = Typeface::from_file(&file).unwrap();
        assert_ne!(typeface, Typeface::default());
        let fonts = typeface.fonts().unwrap();
        let renderer = Renderer::new(fonts, 20.0, Theme::default()).unwrap();
        let (width, height) = renderer.cell_size();
        assert!(width > 0 && height > width, "{width} by {height}");
        // Its files can be read as often as there are renderers.
        assert!(typeface.fonts().is_ok());
    }

    #[test]
    fn a_file_that_is_not_there_is_no_typeface() {
        let missing = env::temp_dir().join("ferterm-no-such-font.ttf");
        let error = Typeface::from_file(&missing).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::NotFound);
    }

    #[test]
    fn a_file_that_holds_no_font_is_no_typeface() {
        let text = temp_file("text.ttf", b"[font]\nsize = 20\n");
        let empty = temp_file("empty.ttf", b"");
        for file in [text, empty] {
            let refused = Typeface::from_file(&file);
            fs::remove_file(&file).unwrap();
            assert!(refused.is_err(), "{file:?} was taken for a font");
        }
    }
}
