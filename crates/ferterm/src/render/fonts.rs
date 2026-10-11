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
//!
//! Where a character comes from that those fonts lack, private to this
//! module as well:
//!
//! - Each platform names a few fonts to borrow from, in the order to try
//!   them (`platform::FALLBACKS`): the ones it ships for symbols, for
//!   emoji and for the scripts its usual fonts leave out. Asking every
//!   installed font instead would find a few characters more, and would
//!   cost what a search of them all costs, on the thread that draws.
//! - None of them is looked for until a character is missing, and then
//!   only as far down the list as it takes to find one that has it. So
//!   fonts that draw everything they are asked for cost nothing more.
//! - Those that are found are not read into memory, where between them
//!   they would take more than all the rest of the program may. Their
//!   files are mapped (`mapped`), which takes next to none.

use std::borrow::Cow;
use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

use super::glyphs::GlyphCache;
use mapped::Mapped;
use names::Member;

mod mapped;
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
/// With them go the installed fonts that a character is borrowed from when
/// these faces lack it. None of those is looked for before a character is
/// missing, and they are never read into memory whole.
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
    pub(super) fallbacks: Fallbacks,
}

/// The installed fonts that a character is borrowed from when the fonts in
/// use lack it, in the order they are tried.
///
/// To begin with this is a list of names: no file has been looked for. A
/// font is found and its file mapped when [`Fallbacks::fonts`] first comes
/// to it, and it is kept from then on, for every clone at once, since
/// clones share what any of them has found. One that is not installed is
/// found out to be so once, and is passed over from then on.
#[derive(Clone)]
pub(super) struct Fallbacks(Arc<[Fallback]>);

/// One font to borrow from.
struct Fallback {
    /// The name of its file in one of the directories that fonts are
    /// installed in, or the whole path of a file elsewhere.
    file: Cow<'static, str>,
    /// The font, once it has been looked for. `None` if it is not there to
    /// be mapped.
    font: OnceLock<Option<Font>>,
}

impl Fallbacks {
    /// The fonts that the platform has for the purpose, none of them looked
    /// for yet.
    fn installed() -> Fallbacks {
        Fallbacks::among(platform::FALLBACKS.iter().copied().map(Cow::Borrowed))
    }

    /// The fonts in `files`, each named as `Fallback::file` is, none of
    /// them looked for yet.
    fn among(files: impl Iterator<Item = Cow<'static, str>>) -> Fallbacks {
        let unread = |file| Fallback {
            file,
            font: OnceLock::new(),
        };
        Fallbacks(files.map(unread).collect())
    }

    /// The fonts that are installed, most preferred first.
    ///
    /// Each is looked for when the iteration first comes to it. A caller
    /// that stops at the first font with what it wants leaves the rest
    /// alone, files that are seldom all needed. What a file holds is not
    /// looked at here, so it may be no font.
    pub fn fonts(&self) -> impl Iterator<Item = &Font> {
        let found = |fallback: &Fallback| {
            let dirs = platform::font_dirs();
            let mapped = |dir: &PathBuf| Font::map(&dir.join(&*fallback.file)).ok();
            dirs.iter().find_map(mapped)
        };
        let fonts = self.0.iter();
        fonts.filter_map(move |fallback| fallback.font.get_or_init(|| found(fallback)).as_ref())
    }
}

/// One face: a font file held for reading, and which of the fonts in the
/// file the face is. A file mostly holds one font, and a collection several.
///
/// Clones share the file.
#[derive(Clone)]
pub(super) struct Font {
    file: Arc<Held>,
    index: u32,
}

/// The bytes of a font file, held in one of two ways.
enum Held {
    /// Read into memory. They are a `Vec`, although they never change,
    /// because that is what reading a file gives: a `[u8]` behind the `Arc`
    /// would have each file copied once more as it is loaded.
    Read(Vec<u8>),
    /// Left in the file, which the system maps (see `mapped`).
    Mapped(Mapped),
}

impl Font {
    /// Reads the file at `path`, for the first of the fonts in it.
    fn read(path: &Path) -> io::Result<Font> {
        Ok(Font {
            file: Arc::new(Held::Read(fs::read(path)?)),
            index: 0,
        })
    }

    /// Maps the file at `path`, for the first of the fonts in it. The font
    /// then takes next to no memory until it is drawn with and little
    /// after, however large its file, and until it is dropped no program
    /// can change the file.
    ///
    /// This is for a file on a disk that stays, as the fonts that come with
    /// the system are. Should the disk go away, drawing with the font ends
    /// the program, which is why a file that the user names is read.
    fn map(path: &Path) -> io::Result<Font> {
        Ok(Font {
            file: Arc::new(Held::Mapped(Mapped::open(path)?)),
            index: 0,
        })
    }

    /// The whole file.
    pub fn bytes(&self) -> &[u8] {
        match &*self.file {
            Held::Read(bytes) => bytes,
            Held::Mapped(mapped) => mapped.bytes(),
        }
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
            fallbacks: Fallbacks::installed(),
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
                    fallbacks: Fallbacks::installed(),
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
            fallbacks: Fallbacks::installed(),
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
//
// Each also lists the files of the fonts to borrow characters from, most
// preferred first, which are looked for in the same directories. The first
// font of a file is the one borrowed from.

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

    /// Fonts that every Windows since 10 comes with. Between them they have
    /// all that any installed font has of the blocks of symbols a terminal
    /// meets (arrows, mathematics, technical signs, shapes, dingbats and
    /// Braille), of emoji, and of Chinese, Japanese and Korean, on the
    /// machine this was written on.
    pub const FALLBACKS: &[&str] = &[
        // Segoe UI Symbol: symbols, drawn to go with text, and emoji in one
        // colour. Ahead of the emoji font, whose signs are pictures and
        // come out small in one cell.
        "seguisym.ttf",
        // Segoe UI: the letters of scripts that a monospace font leaves out.
        "segoeui.ttf",
        // Segoe UI Emoji: the newer emoji, by their outlines.
        "seguiemj.ttf",
        // Microsoft YaHei: Chinese characters, and the Japanese syllabaries.
        "msyh.ttc",
        // Malgun Gothic: Korean.
        "malgun.ttf",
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

    /// Symbols, then a font with a little of everything. The emoji font of
    /// this platform is left out: it has pictures and no outlines, and
    /// would be drawn as nothing.
    pub const FALLBACKS: &[&str] = &["Apple Symbols.ttf", "Arial Unicode.ttf"];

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

    /// The proportional sibling of the usual family, which has many more
    /// symbols. It is found where a distribution keeps it beside that
    /// family, as Debian and Arch do. Fonts for emoji and for the scripts
    /// of East Asia are in places that differ too much to list here.
    pub const FALLBACKS: &[&str] = &["DejaVuSans.ttf"];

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

    pub const FALLBACKS: &[&str] = &[];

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
                file: Arc::new(Held::Read(bytes.to_vec())),
                index: 0,
            }
        }

        /// The font at `index` in the same file, if the file has that many.
        pub fn numbered(&self, index: u32) -> Font {
            Font {
                file: self.file.clone(),
                index,
            }
        }
    }

    impl Fonts {
        /// `regular` as the only face, with no font to borrow from.
        pub(in crate::render) fn only(regular: Font) -> Fonts {
            Fonts {
                regular,
                bold: None,
                italic: None,
                bold_italic: None,
                fallbacks: Fallbacks::holding(&[]),
            }
        }
    }

    impl Fallbacks {
        /// These fonts, as if each had been looked for and found.
        pub fn holding(fonts: &[Font]) -> Fallbacks {
            let found = |font: &Font| Fallback {
                file: Cow::Borrowed(""),
                font: OnceLock::from(Some(font.clone())),
            };
            Fallbacks(fonts.iter().map(found).collect())
        }

        /// The fonts in the files at `paths`, none of them looked for yet.
        pub fn at(paths: &[PathBuf]) -> Fallbacks {
            let named = |path: &PathBuf| Cow::Owned(path.to_str().unwrap().to_owned());
            Fallbacks::among(paths.iter().map(named))
        }

        /// For each font in the list, whether it has been looked for, and
        /// if it has, whether it was there.
        pub fn looked_for(&self) -> Vec<Option<bool>> {
            let fallbacks = self.0.iter();
            fallbacks
                .map(|fallback| fallback.font.get().map(Option::is_some))
                .collect()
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

    /// The sides of a rectangle that a font made by `font_drawing` draws:
    /// left, bottom, right and top, in units of which a thousand are an em,
    /// counted rightwards from the pen position and upwards from the
    /// baseline.
    pub type Sides = [i16; 4];

    /// What a font made by `font_drawing` draws for a character it lacks.
    pub const MISSING: Sides = [50, 0, 450, 700];

    /// A font file that draws a rectangle for each of `glyphs`: a character,
    /// the width it is allotted, and the sides of its rectangle. A character
    /// that is not among them is `advance` units wide and drawn as
    /// `MISSING`. The font measures as that of `blank_font` does: an em is a
    /// thousand units, and a line reaches 800 above its baseline and 200
    /// below.
    pub fn font_drawing(advance: u16, glyphs: &[(char, u16, Sides)]) -> Vec<u8> {
        let mut glyphs = glyphs.to_vec();
        glyphs.sort_by_key(|&(ch, ..)| ch);
        // The glyph for what is lacking comes first, as it does in any font.
        let drawn = [(advance, MISSING)].into_iter();
        let drawn: Vec<(u16, Sides)> = drawn
            .chain(glyphs.iter().map(|&(_, advance, sides)| (advance, sides)))
            .collect();
        let count = drawn.len() as u16;

        let (mut head, mut hhea) = (vec![0; 54], vec![0; 36]);
        head[18..20].copy_from_slice(&1000_u16.to_be_bytes());
        // Where each glyph is in the file is given in four bytes.
        head[50..52].copy_from_slice(&1_i16.to_be_bytes());
        hhea[4..6].copy_from_slice(&800_i16.to_be_bytes());
        hhea[6..8].copy_from_slice(&(-200_i16).to_be_bytes());
        hhea[34..36].copy_from_slice(&count.to_be_bytes());
        let maxp = [&[0, 0, 0x50, 0][..], &count.to_be_bytes()].concat();

        let (mut hmtx, mut loca, mut glyf) = (Vec::new(), Vec::new(), Vec::new());
        for (advance, [left, bottom, right, top]) in drawn {
            hmtx.extend(advance.to_be_bytes());
            hmtx.extend(left.to_be_bytes());
            loca.extend((glyf.len() as u32).to_be_bytes());
            // One contour, the box around it, and the number of its last
            // point. No instructions.
            let header = [1, left, bottom, right, top, 3, 0];
            glyf.extend(header.iter().flat_map(|field| field.to_be_bytes()));
            // Four points on the outline, each given by how far it is from
            // the one before: across for all four, then upwards.
            glyf.extend([1_u8; 4]);
            let steps = [
                left,
                0,
                right - left,
                0,
                bottom,
                top - bottom,
                0,
                bottom - top,
            ];
            glyf.extend(steps.iter().flat_map(|step| step.to_be_bytes()));
            // A glyph starts at a multiple of four bytes.
            glyf.extend([0; 2]);
        }
        loca.extend((glyf.len() as u32).to_be_bytes());

        // One table of characters, for all of Unicode, in which each
        // character is a range of its own.
        let ranges = glyphs.len() as u32;
        let mut cmap: Vec<u8> = [0_u16, 1, 3, 10]
            .iter()
            .flat_map(|n| n.to_be_bytes())
            .collect();
        let fields = [12, 12 << 16, 16 + 12 * ranges, 0, ranges];
        cmap.extend(fields.iter().flat_map(|field| field.to_be_bytes()));
        for (glyph, &(ch, ..)) in (1_u32..).zip(&glyphs) {
            let range = [ch as u32, ch as u32, glyph];
            cmap.extend(range.iter().flat_map(|field| field.to_be_bytes()));
        }

        font(&[
            (b"cmap", cmap),
            (b"glyf", glyf),
            (b"head", head),
            (b"hhea", hhea),
            (b"hmtx", hmtx),
            (b"loca", loca),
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
    fn a_font_to_borrow_from_is_not_looked_for_until_it_is_come_to() {
        let folder = Folder::new("come-to");
        folder.put("first.ttf", b"first");
        folder.put("third.ttf", b"third");
        let paths = ["first.ttf", "second.ttf", "third.ttf"].map(|name| folder.0.join(name));
        let fallbacks = Fallbacks::at(&paths);
        assert_eq!(fallbacks.looked_for(), [None; 3]);

        // Whoever takes the first leaves the others alone.
        let first = fallbacks.fonts().next().expect("the first is there");
        assert_eq!(first.bytes(), b"first");
        assert_eq!(fallbacks.looked_for(), [Some(true), None, None]);

        // One that is not there is passed over.
        let all: Vec<&[u8]> = fallbacks.fonts().map(Font::bytes).collect();
        assert_eq!(all, [&b"first"[..], b"third"]);
        assert_eq!(
            fallbacks.looked_for(),
            [Some(true), Some(false), Some(true)]
        );
    }

    #[test]
    fn a_font_to_borrow_from_is_looked_for_once() {
        let folder = Folder::new("once");
        folder.put("there.ttf", b"as it was");
        let paths = ["there.ttf", "late.ttf"].map(|name| folder.0.join(name));
        let fallbacks = Fallbacks::at(&paths);
        let clone = fallbacks.clone();
        assert_eq!(fallbacks.fonts().count(), 1);

        // A font that comes to be there afterwards is not seen, by the list
        // or by a clone of it, which has found what its original has in
        // the same memory.
        folder.put("late.ttf", b"late");
        for fallbacks in [&fallbacks, &clone] {
            let found: Vec<&[u8]> = fallbacks.fonts().map(Font::bytes).collect();
            assert_eq!(found, [b"as it was"]);
        }
        let (mut original, mut cloned) = (fallbacks.fonts(), clone.fonts());
        let (original, cloned) = (original.next().unwrap(), cloned.next().unwrap());
        assert!(std::ptr::eq(original.bytes(), cloned.bytes()));
    }

    #[test]
    fn a_font_that_is_borrowed_from_takes_no_memory_for_its_file() {
        let folder = Folder::new("mapped");
        folder.put("lender.ttf", &blank_font(500));
        let fallbacks = Fallbacks::at(&[folder.0.join("lender.ttf")]);
        let font = fallbacks.fonts().next().expect("the font is there");
        assert_eq!(font.bytes(), blank_font(500));
        assert!(matches!(*font.file, Held::Mapped(_)));
        // The faces of the family itself are read, as they always were.
        let family = Fonts::from_file(&folder.0.join("lender.ttf")).unwrap();
        assert!(matches!(*family.regular.file, Held::Read(_)));
    }

    #[test]
    fn fonts_are_found_with_none_of_their_fallbacks_looked_for() {
        let folder = Folder::new("unread");
        folder.put("mono.ttf", &blank_font(500));
        let fonts = [
            Fonts::from_file(&folder.0.join("mono.ttf")).ok(),
            Fonts::system_monospace().ok(),
            Fonts::family("Consolas").ok(),
        ];
        for fonts in fonts.into_iter().flatten() {
            let looked_for = fonts.fallbacks.looked_for();
            assert_eq!(looked_for.len(), platform::FALLBACKS.len());
            assert!(looked_for.iter().all(Option::is_none), "{looked_for:?}");
            // Nor does making sure that they can be drawn with look.
            let fonts = fonts.usable().expect("fonts that can be drawn with");
            assert!(fonts.fallbacks.looked_for().iter().all(Option::is_none));
        }
    }

    #[test]
    fn the_fallbacks_of_the_platform_that_are_installed_hold_fonts() {
        let fallbacks = Fallbacks::installed();
        let found = fallbacks.fonts().count();
        if found == 0 {
            eprintln!("skipped: none of the platform's fallback fonts is installed");
            return;
        }
        for font in fallbacks.fonts() {
            assert!(ttf_parser::Face::parse(font.bytes(), font.index()).is_ok());
        }
        let there = fallbacks.looked_for();
        assert_eq!(
            there.iter().filter(|&&font| font == Some(true)).count(),
            found
        );
        assert_eq!(there.len(), platform::FALLBACKS.len());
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
                ..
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
                ..
            } = fonts.clone();
            [Some(regular), bold, italic, bold_italic].map(|face| face.map(|face| styles(&face)))
        };
        assert_eq!(asked.regular.bytes(), listed.regular.bytes());
        assert_eq!(faces(&asked), faces(&listed));
    }
}
