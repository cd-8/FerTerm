//! Where font files come from: a path the caller names, a family looked for
//! by its name among the installed fonts, or the platform's usual monospace
//! family.
//!
//! How a family is found by its name, all of it private to this module:
//!
//! - Which family a font is of is what its own file says (`names`). The
//!   name of a file says nothing reliable, and the names that an operating
//!   system lists its fonts under are not family names.
//! - Asking a file means opening it, and that is what a search costs. On
//!   the machine this was written on, with 476 font files, it took 40
//!   microseconds a file, and more than 5 milliseconds for a file that had
//!   not been opened in a while: 20 milliseconds for them all at best, and
//!   2.6 seconds at worst. So each platform says which files are worth
//!   asking (`platform::candidates`). Windows keeps a list to go by, which
//!   takes a millisecond to read and brings a search down to the few files
//!   of the family.
//! - Where there is such a list, a family that is not on it is not looked
//!   for anywhere else. To be told at once that a family is not installed,
//!   every time the program starts with a font that is not there, is worth
//!   more than finding the rare family that is listed under another name.
//! - A family has a font for each of four styles at most. Each font says
//!   itself whether it is the bold or the italic one, and where several
//!   claim one style, the one meant is told by its weight.

use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use super::glyphs::GlyphCache;
use names::Member;

mod names;
#[cfg(windows)]
mod registry;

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

/// Why [`Fonts::find`] did not use the fonts it was asked for.
///
/// A reason does not name what it is about, and reads well after that: "font
/// file C:\Fonts\Mono.ttf: unusable font: it is cut short or damaged", or
/// "font family Fira Code: no font of that family is installed".
#[derive(Debug, Default)]
pub struct UnusedFonts {
    /// Why the file was not used: it could not be read, or what it holds
    /// is not a font that can be drawn with (`InvalidData`). `None` if it
    /// was used, or no file was asked for.
    pub file: Option<io::Error>,
    /// Why the family was not used: none of its fonts is installed
    /// (`NotFound`), or they could not be read or drawn with. `None` if it
    /// was used or no family was asked for, and also if the file was used,
    /// since the family is then not looked for.
    pub family: Option<io::Error>,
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

    /// Reads the installed family called `name`, with whichever of its bold
    /// and italic faces are installed. Case is disregarded in the name.
    ///
    /// The name is the one that a regular face shares with its bold and
    /// italic variants, and with no others: `Cascadia Mono`, or `Segoe UI
    /// Light` for the light weight of Segoe UI, which is a family of its
    /// own. A family that has no regular face is drawn in the nearest that
    /// it does have.
    ///
    /// Fails with `io::ErrorKind::NotFound` if no font of that family is
    /// installed. On Windows that is also said of the rare family whose
    /// fonts are installed under names that do not start with its own.
    pub fn family(name: &str) -> io::Result<Fonts> {
        Fonts::family_among(platform::candidates(name), name)
    }

    /// Finds the fonts to draw with when a font file, a family, both or
    /// neither have been asked for. They are the first of these that can be
    /// used: the file at `file`, as [`Fonts::from_file`] reads it; the
    /// family called `family`, as [`Fonts::family`] reads it; and the
    /// platform's usual monospace family.
    ///
    /// What was asked for and cannot be used does not make this fail. The
    /// next in line is used, and the reason is returned beside the fonts
    /// for the user to be told. Finding no fonts is an error only when
    /// [`Fonts::system_monospace`] fails as well.
    ///
    /// A file or a family is used only if a renderer can draw with it:
    /// `Renderer::new` does not fail, at any font size, for fonts that came
    /// from either. The platform's usual fonts are returned as they are
    /// read, there being nothing to use in their place, and cost what
    /// `system_monospace` does.
    pub fn find(file: Option<&Path>, family: Option<&str>) -> (io::Result<Fonts>, UnusedFonts) {
        let mut unused = UnusedFonts::default();
        if let Some(path) = file {
            match Fonts::from_file(path).and_then(Fonts::usable) {
                Ok(fonts) => return (Ok(fonts), unused),
                Err(reason) => unused.file = Some(reason),
            }
        }
        if let Some(name) = family {
            match Fonts::family(name).and_then(Fonts::usable) {
                Ok(fonts) => return (Ok(fonts), unused),
                Err(reason) => unused.family = Some(reason),
            }
        }
        (Fonts::system_monospace(), unused)
    }

    /// These fonts, if a renderer can draw with them at any font size.
    /// Otherwise an error of the kind `InvalidData` that says why not.
    fn usable(self) -> io::Result<Fonts> {
        match GlyphCache::check(&self) {
            Ok(()) => Ok(self),
            Err(reason) => Err(io::Error::new(io::ErrorKind::InvalidData, reason)),
        }
    }

    /// Reads the family called `name` from those of `files` that hold fonts
    /// of it.
    fn family_among(files: Vec<PathBuf>, name: &str) -> io::Result<Fonts> {
        let mut picked = Picked::default();
        for file in files {
            picked.look_in(&file, name);
        }
        picked.read()?.ok_or_else(|| {
            let reason = "no font of that family is installed";
            io::Error::new(io::ErrorKind::NotFound, reason)
        })
    }
}

/// The fonts picked for a family so far: for each style, the one that fits
/// it best of those found, with the file it is in.
#[derive(Default)]
struct Picked {
    /// The regular, bold, italic and bold-italic fonts, in that order.
    faces: [Option<(PathBuf, Member)>; 4],
}

impl Picked {
    /// Picks from the fonts of `family` in the font file at `path`. A file
    /// that cannot be opened holds none, like one that is not a font file.
    fn look_in(&mut self, path: &Path, family: &str) {
        if !is_font_file(path) {
            return;
        }
        let Ok(mut file) = File::open(path) else {
            return;
        };
        for member in names::members(&mut file, family) {
            self.offer(path, member);
        }
    }

    /// Picks `member`, a font in the file at `path`, for its style, unless a
    /// font found before fits that style better.
    fn offer(&mut self, path: &Path, member: Member) {
        // A family is meant to have one font to a style. Where one has
        // several, the one meant is taken to be the one whose weight is the
        // nearest to what is usual for the style. The first found is kept
        // of two that are as near.
        let usual: u16 = if member.bold { 700 } else { 400 };
        let off = |member: &Member| member.weight.abs_diff(usual);
        let face = &mut self.faces[usize::from(member.bold) + 2 * usize::from(member.italic)];
        if face
            .as_ref()
            .is_none_or(|(_, held)| off(&member) < off(held))
        {
            *face = Some((path.to_owned(), member));
        }
    }

    /// Reads the files of the fonts picked. `None` if none was.
    ///
    /// Only the regular face failing to be read is an error. A styled face
    /// that cannot be read is left out, as one that is not installed is.
    fn read(self) -> io::Result<Option<Fonts>> {
        // A file is read once, however many of the fonts are in it.
        let mut files: Vec<(PathBuf, Font)> = Vec::new();
        let mut read = |(path, member): (PathBuf, Member)| -> io::Result<Font> {
            let file = match files.iter().find(|(read, _)| *read == path) {
                Some((_, file)) => file.clone(),
                None => {
                    let file = Font::read(&path)?;
                    files.push((path, file.clone()));
                    file
                }
            };
            Ok(Font {
                index: member.index,
                ..file
            })
        };
        let [regular, bold, italic, bold_italic] = self.faces.map(|face| face.map(&mut read));
        let [bold, italic, bold_italic] =
            [bold, italic, bold_italic].map(|face| face.and_then(Result::ok));
        let regular = match regular {
            Some(regular) => regular?,
            // Best first. A change of slant changes the look of text less
            // than a change of weight.
            None => match italic.clone().or(bold.clone()).or(bold_italic.clone()) {
                Some(nearest) => nearest,
                None => return Ok(None),
            },
        };
        Ok(Some(Fonts {
            regular,
            bold,
            italic,
            bold_italic,
        }))
    }
}

/// Whether `path` has the name of a file of fonts that are outlines, the
/// only kind that is read here.
fn is_font_file(path: &Path) -> bool {
    let extension = path.extension().and_then(|extension| extension.to_str());
    let known = ["ttf", "otf", "ttc", "otc"];
    extension.is_some_and(|extension| {
        known
            .iter()
            .any(|known| extension.eq_ignore_ascii_case(known))
    })
}

/// Every file in `dirs` and in the directories inside them, however deep.
/// A directory that cannot be read has none.
///
/// On Windows only the tests look for fonts this way.
#[cfg(any(not(windows), test))]
fn files_under(dirs: &[PathBuf]) -> Vec<PathBuf> {
    let mut files = Vec::new();
    let mut unread = dirs.to_vec();
    while let Some(dir) = unread.pop() {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            // A link to a directory is not one, which keeps a link to a
            // directory further up from making this go round forever.
            match entry.file_type() {
                Ok(kind) if kind.is_dir() => unread.push(entry.path()),
                Ok(_) => files.push(entry.path()),
                Err(_) => {}
            }
        }
    }
    files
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
//
// For a family that is asked for by name, each says which of the installed
// font files to ask whether they hold fonts of it.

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
        let mut dirs = vec![shared_dir()];
        if let Some(local_app_data) = std::env::var_os("LOCALAPPDATA") {
            dirs.push(PathBuf::from(local_app_data).join(r"Microsoft\Windows\Fonts"));
        }
        dirs
    }

    /// Where the fonts installed for everyone are.
    fn shared_dir() -> PathBuf {
        let windows =
            std::env::var_os("WINDIR").map_or_else(|| r"C:\Windows".into(), PathBuf::from);
        windows.join("Fonts")
    }

    /// The font files that Windows lists under the name of `family`, which
    /// are a few of the hundreds that are installed. A family that Windows
    /// lists under some other name has none, and is not found.
    pub fn candidates(family: &str) -> Vec<PathBuf> {
        registry::files_listed_as(family, &shared_dir())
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

    /// Every installed font file, whatever the family: those of the system,
    /// those added for everyone, and those of the user. Nothing is gone by
    /// here yet that would tell which few of them to ask.
    pub fn candidates(_family: &str) -> Vec<PathBuf> {
        let mut dirs = vec![
            PathBuf::from("/System/Library/Fonts"),
            PathBuf::from("/Library/Fonts"),
        ];
        if let Some(home) = std::env::var_os("HOME") {
            dirs.push(PathBuf::from(home).join("Library/Fonts"));
        }
        files_under(&dirs)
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

    /// Every installed font file, whatever the family: those that packages
    /// install, those added for everyone, and those of the user. Nothing is
    /// gone by here yet that would tell which few of them to ask.
    pub fn candidates(_family: &str) -> Vec<PathBuf> {
        let mut dirs = vec![
            PathBuf::from("/usr/share/fonts"),
            PathBuf::from("/usr/local/share/fonts"),
        ];
        if let Some(home) = std::env::var_os("HOME") {
            let home = PathBuf::from(home);
            dirs.extend([home.join(".local/share/fonts"), home.join(".fonts")]);
        }
        files_under(&dirs)
    }
}

#[cfg(not(any(windows, unix)))]
mod platform {
    use super::*;

    pub const FAMILIES: &[Family] = &[];

    pub fn font_dirs() -> Vec<PathBuf> {
        Vec::new()
    }

    pub fn candidates(_family: &str) -> Vec<PathBuf> {
        files_under(&font_dirs())
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::names::tests::{Tables, collection, font, names, style, styled};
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

    /// A font file with nothing in it to draw: it has the measurements that
    /// a grid is laid out by, and one glyph without an outline. An em is a
    /// thousand units, a line is as high as that, and a character is
    /// `advance` units wide.
    pub fn blank_font(advance: u16) -> Vec<u8> {
        let (mut head, mut hhea) = (vec![0; 54], vec![0; 36]);
        // The units to an em.
        head[18..20].copy_from_slice(&1000_u16.to_be_bytes());
        // How far a line reaches above its baseline, and how far below.
        hhea[4..6].copy_from_slice(&800_i16.to_be_bytes());
        hhea[6..8].copy_from_slice(&(-200_i16).to_be_bytes());
        // For how many glyphs a width is given, and the width of the one.
        hhea[34..36].copy_from_slice(&1_u16.to_be_bytes());
        let hmtx = [advance.to_be_bytes(), [0, 0]].concat();
        // A version of the table, and the number of glyphs.
        let maxp = vec![0, 0, 0x50, 0, 0, 1];
        font(&[
            (b"head", head),
            (b"hhea", hhea),
            (b"hmtx", hmtx),
            (b"maxp", maxp),
        ])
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

    /// A folder of font files that is there for one test and gone after it.
    struct Folder(PathBuf);

    impl Folder {
        /// An empty folder that no other test and no other run of the tests
        /// uses.
        fn new(test: &str) -> Folder {
            let name = format!("ferterm-fonts-{}-{test}", std::process::id());
            let folder = Folder(std::env::temp_dir().join(name));
            fs::create_dir_all(&folder.0).unwrap();
            folder
        }

        /// Puts a file that holds `bytes` at `name`, which may lead into
        /// folders inside this one.
        fn put(&self, name: &str, bytes: &[u8]) {
            let path = self.0.join(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, bytes).unwrap();
        }

        /// The family called `name`, as far as the files in the folder
        /// hold it.
        fn family(&self, name: &str) -> io::Result<Fonts> {
            Fonts::family_among(files_under(std::slice::from_ref(&self.0)), name)
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    /// The bytes of the file that a face is a font of, if there is the face.
    fn file_of(face: &Option<Font>) -> Option<&[u8]> {
        face.as_ref().map(Font::bytes)
    }

    #[test]
    fn a_family_is_gathered_from_the_files_that_hold_it() {
        let (regular, bold) = (
            styled("Fira Mono", 400, false, false),
            styled("Fira Mono", 700, true, false),
        );
        let (italic, bold_italic) = (
            styled("Fira Mono", 400, false, true),
            styled("Fira Mono", 700, true, true),
        );
        let folder = Folder::new("gathered");
        folder.put("FiraMono-Regular.ttf", &regular);
        folder.put("deep/down/FiraMono-Bold.OTF", &bold);
        folder.put("deep/FiraMono-Italic.ttf", &italic);
        folder.put(
            "FiraSans-Regular.ttf",
            &styled("Fira Sans", 400, true, true),
        );
        // Not a font file by its name, whatever it holds.
        folder.put("FiraMono-BoldItalic.txt", &bold_italic);

        let fonts = folder.family("fira mono").unwrap();
        assert_eq!(fonts.regular.bytes(), regular);
        assert_eq!(file_of(&fonts.bold), Some(&bold[..]));
        assert_eq!(file_of(&fonts.italic), Some(&italic[..]));
        assert_eq!(file_of(&fonts.bold_italic), None);
    }

    #[test]
    fn of_several_fonts_for_a_style_the_one_of_the_usual_weight_is_meant() {
        let folder = Folder::new("weights");
        // A family whose every font shares the one name, and whose plain
        // ones do not say that they are anything but regular.
        for (weight, bold) in [(700, false), (400, false), (300, false)] {
            let file = format!("Rubik-{weight}.ttf");
            folder.put(&file, &styled("Rubik", weight, bold, false));
        }
        for (weight, bold) in [(600, true), (700, true), (900, true)] {
            let file = format!("Rubik-{weight}-bold.ttf");
            folder.put(&file, &styled("Rubik", weight, bold, false));
        }

        let fonts = folder.family("Rubik").unwrap();
        assert_eq!(fonts.regular.bytes(), styled("Rubik", 400, false, false));
        let bold = styled("Rubik", 700, true, false);
        assert_eq!(file_of(&fonts.bold), Some(&bold[..]));
    }

    #[test]
    fn of_two_fonts_as_fit_for_a_style_the_first_found_is_kept() {
        let regular = Member {
            index: 0,
            bold: false,
            italic: false,
            weight: 400,
        };
        let mut picked = Picked::default();
        for (file, weight) in [("light", 300), ("first", 400), ("second", 400)] {
            picked.offer(Path::new(file), Member { weight, ..regular });
        }
        let [Some((file, _)), None, None, None] = picked.faces else {
            panic!("fonts that are not regular were picked for other styles");
        };
        assert_eq!(file, Path::new("first"));
    }

    #[test]
    fn a_family_without_a_regular_face_is_drawn_in_the_nearest_it_has() {
        let italic = styled("Vivaldi", 400, false, true);
        let bold = styled("Vivaldi", 700, true, false);
        let bold_italic = styled("Vivaldi", 700, true, true);

        let folder = Folder::new("nearest");
        folder.put("bold-italic.ttf", &bold_italic);
        let fonts = folder.family("Vivaldi").unwrap();
        assert_eq!(fonts.regular.bytes(), bold_italic);

        folder.put("bold.ttf", &bold);
        let fonts = folder.family("Vivaldi").unwrap();
        assert_eq!(fonts.regular.bytes(), bold);

        folder.put("italic.ttf", &italic);
        let fonts = folder.family("Vivaldi").unwrap();
        assert_eq!(fonts.regular.bytes(), italic);
        // Each is still the face for its own style.
        assert_eq!(file_of(&fonts.italic), Some(&italic[..]));
        assert_eq!(file_of(&fonts.bold), Some(&bold[..]));
        assert_eq!(file_of(&fonts.bold_italic), Some(&bold_italic[..]));
    }

    #[test]
    fn the_fonts_of_one_file_share_it() {
        let of = |family: &str, weight, bold| {
            vec![
                (b"OS/2", style(weight, bold, false)),
                (b"name", names(&[(1, family)])),
            ]
        };
        let fonts = [
            of("Gothic UI", 400, false),
            of("Gothic", 400, false),
            of("Gothic", 700, true),
        ];
        let fonts: Vec<Tables<'_>> = fonts.iter().map(Vec::as_slice).collect();
        let folder = Folder::new("shared");
        folder.put("gothic.ttc", &collection(&fonts));
        folder.put("mincho.ttf", &font(fonts[0]));

        let gothic = folder.family("Gothic").unwrap();
        let bold = gothic.bold.expect("the family has a bold face");
        assert_eq!((gothic.regular.index(), bold.index()), (1, 2));
        assert!(std::ptr::eq(gothic.regular.bytes(), bold.bytes()));
        assert!(gothic.italic.is_none() && gothic.bold_italic.is_none());
    }

    #[test]
    fn a_family_that_no_file_holds_is_not_found() {
        let folder = Folder::new("absent");
        folder.put(
            "FiraMono-Regular.ttf",
            &styled("Fira Mono", 400, false, false),
        );
        folder.put("not-a-font.ttf", b"Fira Code");
        for family in ["Fira Code", "Fira", ""] {
            let Err(error) = folder.family(family) else {
                panic!("found a family called {family:?}");
            };
            assert_eq!(error.kind(), io::ErrorKind::NotFound);
            assert_eq!(error.to_string(), "no font of that family is installed");
        }
        // Nor in a folder that is not there.
        let Err(error) = Fonts::family_among(files_under(&[folder.0.join("no")]), "Fira Mono")
        else {
            panic!("found a family in a folder that does not exist");
        };
        assert_eq!(error.kind(), io::ErrorKind::NotFound);
    }

    /// The installed family called `name`, or `None` after saying that the
    /// calling test is skipped for want of it.
    fn installed(name: &str) -> Option<Fonts> {
        match Fonts::family(name) {
            Ok(fonts) => Some(fonts),
            Err(error) => {
                eprintln!("skipped: {name}: {error}");
                None
            }
        }
    }

    /// Whether `font` says that it is bold, and that it is italic.
    fn styles(font: &Font) -> (bool, bool) {
        let face = ttf_parser::Face::parse(font.bytes(), font.index()).expect("a usable font");
        (face.is_bold(), face.is_italic())
    }

    #[test]
    fn an_installed_family_is_found_by_its_name() {
        let Some(fonts) = installed("Consolas") else {
            return;
        };
        assert_eq!(styles(&fonts.regular), (false, false));
        let styled = [&fonts.bold, &fonts.italic, &fonts.bold_italic].map(|face| {
            let face = face.as_ref().expect("Consolas comes in all four styles");
            styles(face)
        });
        assert_eq!(styled, [(true, false), (false, true), (true, true)]);

        let shouted = Fonts::family("CONSOLAS").unwrap();
        assert_eq!(shouted.regular.bytes(), fonts.regular.bytes());
    }

    #[test]
    fn an_installed_family_inside_a_collection_is_found() {
        let (Some(gothic), Some(proportional)) = (installed("MS Gothic"), installed("MS PGothic"))
        else {
            return;
        };
        assert_eq!(gothic.regular.index(), 0);
        assert_eq!(proportional.regular.index(), 2);
        assert_eq!(gothic.regular.bytes(), proportional.regular.bytes());
    }

    #[test]
    fn a_family_that_is_not_installed_is_not_found() {
        let Err(error) = Fonts::family("No Such Family 6b1f") else {
            panic!("found a family that nobody makes");
        };
        assert_eq!(error.kind(), io::ErrorKind::NotFound);
    }

    /// The kind of the reason for not using something, if there is one.
    fn kind(reason: &Option<io::Error>) -> Option<io::ErrorKind> {
        reason.as_ref().map(io::Error::kind)
    }

    /// Whether two sets of fonts have the same faces out of the same files.
    fn same(one: &Fonts, other: &Fonts) -> bool {
        let faces = |fonts: &Fonts| {
            let Fonts {
                regular,
                bold,
                italic,
                bold_italic,
            } = fonts.clone();
            let faces = [Some(regular), bold, italic, bold_italic];
            faces.map(|face| face.map(|face| (face.bytes().to_vec(), face.index())))
        };
        faces(one) == faces(other)
    }

    #[test]
    fn with_nothing_asked_for_the_usual_fonts_are_found() {
        let (fonts, unused) = Fonts::find(None, None);
        assert_eq!((kind(&unused.file), kind(&unused.family)), (None, None));
        match (fonts, Fonts::system_monospace()) {
            (Ok(fonts), Ok(usual)) => assert!(same(&fonts, &usual)),
            (Err(error), Err(usual)) => assert_eq!(error.kind(), usual.kind()),
            _ => panic!("the usual fonts were found one time and not the other"),
        }
    }

    #[test]
    fn a_file_that_can_be_used_is_used() {
        let folder = Folder::new("used");
        folder.put("mono.ttf", &blank_font(500));
        let file = folder.0.join("mono.ttf");

        // The family is not looked for, whether there is one or not.
        for family in [None, Some("Consolas"), Some("No Such Family 6b1f")] {
            let (fonts, unused) = Fonts::find(Some(&file), family);
            assert!(same(&fonts.unwrap(), &Fonts::from_file(&file).unwrap()));
            assert_eq!((kind(&unused.file), kind(&unused.family)), (None, None));
        }
    }

    #[test]
    fn a_file_that_cannot_be_used_gives_way_to_the_family() {
        let Some(family) = installed("Consolas") else {
            return;
        };
        let folder = Folder::new("gives-way");
        folder.put("words.ttf", b"not a font");
        // A font with characters of no width, which no grid can be made of.
        folder.put("thin.ttf", &blank_font(0));
        for (file, why, said) in [
            ("missing.ttf", io::ErrorKind::NotFound, ""),
            ("words.ttf", io::ErrorKind::InvalidData, "unusable font: "),
            ("thin.ttf", io::ErrorKind::InvalidData, "unusable font: "),
        ] {
            let (fonts, unused) = Fonts::find(Some(&folder.0.join(file)), Some("consolas"));
            assert!(same(&fonts.unwrap(), &family), "{file}");
            assert_eq!(
                (kind(&unused.file), kind(&unused.family)),
                (Some(why), None)
            );
            let reason = unused.file.unwrap().to_string();
            assert!(reason.starts_with(said), "{file}: {reason}");
        }
    }

    #[test]
    fn a_family_that_is_not_installed_gives_way_to_the_usual_fonts() {
        let Some(usual) = system_fonts() else { return };
        let (fonts, unused) = Fonts::find(None, Some("No Such Family 6b1f"));
        assert!(same(&fonts.unwrap(), &usual));
        assert_eq!(kind(&unused.file), None);
        assert_eq!(kind(&unused.family), Some(io::ErrorKind::NotFound));
        let reason = unused.family.unwrap().to_string();
        assert_eq!(reason, "no font of that family is installed");
    }

    #[test]
    fn the_reason_is_given_for_each_of_the_two_that_gave_way() {
        let missing = std::env::temp_dir().join("ferterm-no-such-font.ttf");
        let (fonts, unused) = Fonts::find(Some(&missing), Some("No Such Family 6b1f"));
        let found = (kind(&unused.file), kind(&unused.family));
        let not_found = Some(io::ErrorKind::NotFound);
        assert_eq!(found, (not_found, not_found));
        // What is found is no different for it.
        assert_eq!(fonts.is_ok(), Fonts::system_monospace().is_ok());
    }

    #[test]
    fn fonts_found_by_file_or_by_family_can_be_drawn_with() {
        let folder = Folder::new("drawn");
        folder.put("narrow.ttf", &blank_font(100));
        let narrow = folder.0.join("narrow.ttf");
        // Characters a tenth of an em wide are too narrow for a cell at
        // the smallest size, so the file is not used although a renderer
        // could draw with it at an everyday size.
        assert!(GlyphCache::new(Fonts::from_file(&narrow).unwrap(), 16.0).is_ok());
        let (_, unused) = Fonts::find(Some(&narrow), None);
        assert_eq!(kind(&unused.file), Some(io::ErrorKind::InvalidData));

        for family in ["Consolas", "Cascadia Mono", "MS Gothic", "Courier New"] {
            let (Ok(fonts), unused) = Fonts::find(None, Some(family)) else {
                continue;
            };
            if unused.family.is_some() {
                eprintln!("skipped: {family} is not installed");
                continue;
            }
            for font_px in [0.0, 9.5, 16.0, 1000.0] {
                assert!(GlyphCache::new(fonts.clone(), font_px).is_ok(), "{family}");
            }
        }
    }

    /// The way that the other platforms look for a family, tried on the
    /// fonts of Windows: every font file there is gets asked.
    #[cfg(windows)]
    #[test]
    fn asking_every_font_file_finds_what_the_list_of_windows_does() {
        let Some(listed) = installed("Consolas") else {
            return;
        };
        let files = files_under(&platform::font_dirs());
        let asked = Fonts::family_among(files, "Consolas").unwrap();
        let faces = |fonts: &Fonts| {
            let Fonts {
                regular,
                bold,
                italic,
                bold_italic,
            } = fonts.clone();
            [Some(regular), bold, italic, bold_italic].map(|face| face.map(|face| styles(&face)))
        };
        assert_eq!(asked.regular.bytes(), listed.regular.bytes());
        assert_eq!(faces(&asked), faces(&listed));
    }
}
