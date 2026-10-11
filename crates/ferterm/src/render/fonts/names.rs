//! What the fonts in a file are called, read without reading the file.
//!
//! A font file is a set of tables behind a directory that says where each
//! one is. The names are in one table and the style in another: a few
//! kilobytes out of a file that can hold megabytes of outlines. So a file is
//! asked with small reads, one for its directory, one for the names of each
//! font in it, and one more for the style of a font whose name is the one
//! looked for.
//!
//! Nothing a file says about itself is trusted. Every length it declares is
//! held to a limit before anything is read or set aside by it, so a file
//! that is cut short, damaged or not a font at all costs a read or two and
//! is then a file with no fonts in it.

use std::io::{Read, Seek, SeekFrom};

use ttf_parser::name::Name;
use ttf_parser::{RawFace, Tag, name, name_id, os2};

/// How much is read from where a font starts in its file: the directory of
/// its tables, of which there is room for 255. Real fonts have a few dozen.
///
/// A file that holds several fonts starts with a list of where each one is
/// instead, and this is room for a thousand of them.
const DIRECTORY_BYTES: u32 = 4096;

/// The most that is read of a font's names. A table of names cannot say
/// anything beyond its first megabyte, whatever length it claims to have,
/// and most are a few kilobytes long.
const MAX_NAMES_BYTES: u32 = 1 << 20;

/// How much is read of the table that holds a font's style, which is no
/// longer than this in any version of it.
const STYLE_BYTES: u32 = 100;

/// The weight of a font that does not say how heavy it is: regular.
const REGULAR_WEIGHT: u16 = 400;

/// A font of the family that was looked for, as its file describes it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Member {
    /// Which of the fonts in the file it is, counted from zero. Only a
    /// collection has more than the one.
    pub index: u32,
    /// Whether it is the bold font of its family, the italic one, or both.
    /// A slanted font counts as italic whatever it calls itself.
    pub bold: bool,
    pub italic: bool,
    /// How heavy its strokes are, on the scale where regular is 400 and
    /// bold is 700.
    pub weight: u16,
}

/// The fonts in `file` whose family name is `family`, compared without
/// regard to case.
///
/// The family name is the one that a regular font shares with its bold and
/// italic variants, and with no others: Segoe UI Bold is of the family
/// "Segoe UI", while Segoe UI Light is of a family of its own, "Segoe UI
/// Light". A font may give the name in several languages, and any of them
/// will do.
///
/// A file that cannot be read, or that is not a font file, has no such
/// fonts.
pub(super) fn members(file: &mut (impl Read + Seek), family: &str) -> Vec<Member> {
    let mut members = Vec::new();
    let Some(start) = read_at(file, 0, DIRECTORY_BYTES) else {
        return members;
    };
    let Some(count) = ttf_parser::fonts_in_collection(&start) else {
        members.extend(member(file, &start, 0, family));
        return members;
    };
    // After the twelve bytes that say it is a collection and of how many
    // fonts, the file lists where each font's directory starts. Fonts whose
    // place in that list was not read are left out.
    let offsets = start.get(12..).unwrap_or_default().chunks_exact(4);
    for (index, offset) in (0..count).zip(offsets) {
        let offset = u32::from_be_bytes([offset[0], offset[1], offset[2], offset[3]]);
        let directory = read_at(file, offset, DIRECTORY_BYTES).unwrap_or_default();
        // A collection inside a collection is not a font. Nor may the parser
        // be handed one: it takes a collection's count of fonts on trust.
        if ttf_parser::fonts_in_collection(&directory).is_none() {
            members.extend(member(file, &directory, index, family));
        }
    }
    members
}

/// The font whose directory is `directory`, if it is of the family
/// `family`. `index` is its place among the fonts of `file`.
fn member(
    file: &mut (impl Read + Seek),
    directory: &[u8],
    index: u32,
    family: &str,
) -> Option<Member> {
    // A directory longer than what was read of it fails here.
    let tables = RawFace::parse(directory, 0).ok()?.table_records;
    let mut table = |tag: &[u8; 4], most: u32| {
        let tag = Tag::from_bytes(tag);
        let record = tables.into_iter().find(|record| record.tag == tag)?;
        read_at(file, record.offset, record.length.min(most))
    };

    let names = table(b"name", MAX_NAMES_BYTES)?;
    let names = name::Table::parse(&names)?.names;
    // Each name is asked for by its number, so that one whose text lies
    // outside the table does not hide those after it.
    let mut names = (0..names.len()).filter_map(|index| names.get(index));
    if !names.any(|name| name.name_id == name_id::FAMILY && says(&name, family)) {
        return None;
    }

    // A font that does not give its style is taken for a regular one.
    let style = table(b"OS/2", STYLE_BYTES);
    let style = style.as_deref().and_then(os2::Table::parse);
    Some(Member {
        index,
        bold: style.is_some_and(|style| style.is_bold()),
        italic: style.is_some_and(|style| style.style() != os2::Style::Normal),
        weight: style.map_or(REGULAR_WEIGHT, |style| style.weight().to_number()),
    })
}

/// Whether `name`, one of the names a font gives, reads `wanted` when case
/// is disregarded.
///
/// Only names written in Unicode are read, which fonts have had since the
/// 1990s. The names that some also carry in the older encodings of the
/// Macintosh are passed over.
fn says(name: &Name<'_>, wanted: &str) -> bool {
    if !name.is_unicode() {
        return false;
    }
    // Such a name is UTF-16 with the high byte of each unit first.
    let units = name.name.chunks_exact(2);
    let units = units.map(|unit| u16::from_be_bytes([unit[0], unit[1]]));
    let written = char::decode_utf16(units).map(|ch| ch.unwrap_or(char::REPLACEMENT_CHARACTER));
    written
        .flat_map(char::to_lowercase)
        .eq(wanted.chars().flat_map(char::to_lowercase))
}

/// The `len` bytes of `file` that start `offset` bytes into it, or as many
/// of them as the file has. `None` if they cannot be read.
fn read_at(file: &mut (impl Read + Seek), offset: u32, len: u32) -> Option<Vec<u8>> {
    file.seek(SeekFrom::Start(offset.into())).ok()?;
    // Room for all of it at once, so that it is read in one go. Every `len`
    // passed in is one of the limits above or less.
    let mut bytes = Vec::with_capacity(len as usize);
    file.take(len.into()).read_to_end(&mut bytes).ok()?;
    Some(bytes)
}

#[cfg(test)]
pub(super) mod tests {
    use std::fs::{self, File};
    use std::io::{self, Cursor};
    use std::path::Path;

    use super::*;

    /// The tables of a font, each with the four letters it goes by.
    pub type Tables<'a> = &'a [(&'a [u8; 4], Vec<u8>)];

    /// The numbers of the names that matter here: the family, the style
    /// within it, the full name, and the wider family that fonts of every
    /// weight share.
    const FAMILY: u16 = 1;
    const SUBFAMILY: u16 = 2;
    const FULL_NAME: u16 = 4;
    const WIDER_FAMILY: u16 = 16;

    /// The numbers as a font file holds them: two bytes each, the high one
    /// first.
    fn high_first(numbers: &[u16]) -> Vec<u8> {
        let bytes = numbers.iter().flat_map(|number| number.to_be_bytes());
        bytes.collect()
    }

    /// A table of names that holds each of `names`, the number of a name and
    /// its text, the way fonts for Windows do: in Unicode.
    pub fn names(names: &[(u16, &str)]) -> Vec<u8> {
        let unicode = |text: &str| text.encode_utf16().flat_map(u16::to_be_bytes).collect();
        let names: Vec<(u16, Vec<u8>)> = names
            .iter()
            .map(|&(number, text)| (number, unicode(text)))
            .collect();
        names_as(3, 1, &names)
    }

    /// A table of names that holds each of `names`, the number of a name and
    /// the bytes of its text, as names of `platform` in its `encoding`.
    fn names_as(platform: u16, encoding: u16, names: &[(u16, Vec<u8>)]) -> Vec<u8> {
        let count = names.len() as u16;
        let mut table = high_first(&[0, count, 6 + 12 * count]);
        let mut texts: Vec<u8> = Vec::new();
        for (number, text) in names {
            let (len, start) = (text.len() as u16, texts.len() as u16);
            // The language is the English of the United States.
            table.extend(high_first(&[
                platform, encoding, 0x409, *number, len, start,
            ]));
            texts.extend(text);
        }
        table.extend(texts);
        table
    }

    /// The table that holds a font's style, for a font of this weight that
    /// is bold and italic as said.
    pub fn style(weight: u16, bold: bool, italic: bool) -> Vec<u8> {
        let mut table = vec![0; 78];
        table[4..6].copy_from_slice(&weight.to_be_bytes());
        let flags = u16::from(italic) | u16::from(bold) << 5;
        table[62..64].copy_from_slice(&flags.to_be_bytes());
        table
    }

    /// A font file with these tables and no others: enough to be asked what
    /// it is called, and nothing to draw with.
    pub fn font(tables: Tables<'_>) -> Vec<u8> {
        font_at(0, tables)
    }

    /// A font with these tables as it is `at` bytes into its file.
    fn font_at(at: u32, tables: Tables<'_>) -> Vec<u8> {
        let mut font = 0x0001_0000_u32.to_be_bytes().to_vec();
        font.extend(high_first(&[tables.len() as u16, 0, 0, 0]));
        let mut start = at + 12 + 16 * tables.len() as u32;
        for (tag, table) in tables {
            let len = table.len() as u32;
            // The four bytes after the tag are a checksum that nothing reads.
            font.extend(tag.iter().chain(&[0; 4]));
            font.extend(start.to_be_bytes().iter().chain(&len.to_be_bytes()));
            start += len;
        }
        for (_, table) in tables {
            font.extend(table);
        }
        font
    }

    /// A file that holds each of `fonts`, the first one first.
    pub fn collection(fonts: &[Tables<'_>]) -> Vec<u8> {
        let count = fonts.len() as u32;
        let mut file = b"ttcf\0\x01\0\0".to_vec();
        file.extend(count.to_be_bytes());
        let (mut at, mut bodies) = (12 + 4 * count, Vec::new());
        for tables in fonts {
            let body = font_at(at, tables);
            file.extend(at.to_be_bytes());
            at += body.len() as u32;
            bodies.push(body);
        }
        file.extend(bodies.concat());
        file
    }

    /// A font file that says it is of `family` and is styled as said.
    pub fn styled(family: &str, weight: u16, bold: bool, italic: bool) -> Vec<u8> {
        font(&[
            (b"OS/2", style(weight, bold, italic)),
            (b"name", names(&[(FAMILY, family)])),
        ])
    }

    fn member(index: u32, weight: u16, bold: bool, italic: bool) -> Member {
        Member {
            index,
            bold,
            italic,
            weight,
        }
    }

    /// The fonts of `family` in a file that holds `bytes`.
    fn found(bytes: &[u8], family: &str) -> Vec<Member> {
        members(&mut Cursor::new(bytes), family)
    }

    /// One of the font files that come with Windows, or `None` after saying
    /// that the calling test passes it over.
    fn installed(name: &str) -> Option<File> {
        let path = Path::new(r"C:\Windows\Fonts").join(name);
        let file = File::open(&path);
        if file.is_err() {
            eprintln!("skipped: {} is not installed", path.display());
        }
        file.ok()
    }

    #[test]
    fn a_font_is_found_by_the_name_of_its_family() {
        let file = styled("Fira Mono", 400, false, false);
        assert_eq!(found(&file, "Fira Mono"), [member(0, 400, false, false)]);
        let others = [
            "Fira",
            "Fira Mono Medium",
            "Fira  Mono",
            "FiraMono",
            " Fira Mono",
            "",
        ];
        for other in others {
            assert_eq!(found(&file, other), [], "{other:?}");
        }
    }

    #[test]
    fn case_is_disregarded() {
        let file = styled("Größe Mono", 400, false, false);
        for written in ["Größe Mono", "größe mono", "GRÖßE MONO", "gRÖßE mONO"] {
            assert_eq!(found(&file, written).len(), 1, "{written:?}");
        }
        assert_eq!(found(&file, "Grosse Mono"), []);
    }

    #[test]
    fn no_other_name_of_a_font_is_its_family() {
        let names = names(&[
            (FAMILY, "Fira Mono Medium"),
            (SUBFAMILY, "Regular"),
            (FULL_NAME, "Fira Mono Medium Regular"),
            (WIDER_FAMILY, "Fira Mono"),
        ]);
        let file = font(&[(b"name", names)]);
        assert_eq!(found(&file, "Fira Mono Medium").len(), 1);
        for other in ["Regular", "Fira Mono Medium Regular", "Fira Mono"] {
            assert_eq!(found(&file, other), [], "{other:?}");
        }
    }

    #[test]
    fn the_name_in_any_language_will_do() {
        let names = names(&[
            (FAMILY, "MS Gothic"),
            (SUBFAMILY, "Regular"),
            (FAMILY, "ＭＳ ゴシック"),
        ]);
        let file = font(&[(b"name", names)]);
        assert_eq!(found(&file, "ms gothic").len(), 1);
        assert_eq!(found(&file, "ＭＳ ゴシック").len(), 1);
    }

    #[test]
    fn a_font_says_how_it_is_styled() {
        for (weight, bold, italic) in [
            (400, false, false),
            (700, true, false),
            (400, false, true),
            (600, true, true),
            (250, false, false),
        ] {
            let file = styled("Fira Mono", weight, bold, italic);
            let expected = [member(0, weight, bold, italic)];
            assert_eq!(found(&file, "Fira Mono"), expected);
        }
    }

    #[test]
    fn a_slanted_font_counts_as_italic() {
        // A later version of the table, which has a flag of its own for a
        // font that is slanted without being called italic.
        let mut slanted = style(400, false, false);
        slanted.resize(96, 0);
        slanted[1] = 4;
        slanted[62] = 0x02;
        let file = font(&[
            (b"OS/2", slanted),
            (b"name", names(&[(FAMILY, "Fira Mono")])),
        ]);
        assert_eq!(found(&file, "Fira Mono"), [member(0, 400, false, true)]);
    }

    #[test]
    fn a_font_that_does_not_give_its_style_is_regular() {
        let named = (b"name", names(&[(FAMILY, "Fira Mono")]));
        let regular = [member(0, 400, false, false)];
        let file = font(std::slice::from_ref(&named));
        assert_eq!(found(&file, "Fira Mono"), regular);
        // Nor does it with a table too short to hold a style.
        let short = (b"OS/2", style(700, true, true)[..40].to_vec());
        assert_eq!(found(&font(&[short, named]), "Fira Mono"), regular);
    }

    #[test]
    fn every_font_of_a_collection_is_asked() {
        let of = |family: &str, weight, bold| {
            vec![
                (b"OS/2", style(weight, bold, false)),
                (b"name", names(&[(FAMILY, family)])),
            ]
        };
        let fonts = [
            of("Gothic", 400, false),
            of("Gothic UI", 400, false),
            of("Gothic", 700, true),
        ];
        let file = collection(&[&fonts[0], &fonts[1], &fonts[2]]);
        let gothic = [member(0, 400, false, false), member(2, 700, true, false)];
        assert_eq!(found(&file, "Gothic"), gothic);
        assert_eq!(found(&file, "gothic ui"), [member(1, 400, false, false)]);
        assert_eq!(found(&file, "Mincho"), []);
    }

    #[test]
    fn a_collection_inside_a_collection_is_not_a_font() {
        let tables = [(b"name", names(&[(FAMILY, "Gothic")]))];
        // A collection of one font, and where that font should start,
        // another collection of one font that does start sixteen bytes on.
        let mut file = Vec::new();
        for _ in 0..2 {
            file.extend(b"ttcf\0\x01\0\0\0\0\0\x01\0\0\0\x10");
        }
        file.extend(font_at(32, &tables));
        assert_eq!(found(&file, "Gothic"), []);
        // In a file of its own, the same font is found.
        assert_eq!(found(&font(&tables), "Gothic").len(), 1);
    }

    #[test]
    fn names_in_a_macintosh_encoding_are_not_read() {
        let roman = names_as(1, 0, &[(FAMILY, b"Monaco".to_vec())]);
        assert_eq!(found(&font(&[(b"name", roman)]), "Monaco"), []);
    }

    #[test]
    fn a_name_that_is_not_text_is_read_as_far_as_it_is() {
        // Half of a pair of units that only together are a character, and a
        // name that ends in the middle of a unit.
        let lone = [0xD8, 0x00].to_vec();
        let odd = [0x00, b'A', 0x00].to_vec();
        let names = names_as(3, 1, &[(FAMILY, lone), (FAMILY, odd)]);
        let file = font(&[(b"name", names)]);
        assert_eq!(found(&file, "\u{fffd}").len(), 1);
        assert_eq!(found(&file, "A").len(), 1);
        assert_eq!(found(&file, ""), []);
    }

    #[test]
    fn a_name_that_lies_outside_its_table_does_not_hide_the_others() {
        let mut names = names(&[(FAMILY, "Lost"), (FAMILY, "Fira Mono")]);
        // The first name now starts far beyond the end of the table.
        names[6 + 10..6 + 12].copy_from_slice(&[0xFF, 0xF0]);
        let file = font(&[(b"name", names)]);
        assert_eq!(found(&file, "Fira Mono").len(), 1);
        assert_eq!(found(&file, "Lost"), []);
    }

    #[test]
    fn the_fonts_of_windows_say_what_they_are() {
        for (file, expected) in [
            ("consola.ttf", member(0, 400, false, false)),
            ("consolab.ttf", member(0, 700, true, false)),
            ("consolai.ttf", member(0, 400, false, true)),
            ("consolaz.ttf", member(0, 700, true, true)),
        ] {
            let Some(mut font) = installed(file) else {
                return;
            };
            assert_eq!(members(&mut font, "consolas"), [expected], "{file}");
            assert_eq!(members(&mut font, "Consolas Bold"), [], "{file}");
        }
    }

    #[test]
    fn a_font_that_holds_every_weight_is_its_regular_one() {
        let Some(mut font) = installed("CascadiaMono.ttf") else {
            return;
        };
        let regular = [member(0, 400, false, false)];
        assert_eq!(members(&mut font, "Cascadia Mono"), regular);
        assert_eq!(members(&mut font, "Cascadia Mono Bold"), []);
    }

    #[test]
    fn a_collection_of_windows_says_which_of_its_fonts_is_which() {
        let Some(mut gothic) = installed("msgothic.ttc") else {
            return;
        };
        for (family, index) in [
            ("MS Gothic", 0),
            ("MS UI Gothic", 1),
            ("MS PGothic", 2),
            ("ＭＳ Ｐゴシック", 2),
        ] {
            let expected = [member(index, 400, false, false)];
            assert_eq!(members(&mut gothic, family), expected, "{family}");
        }
        assert_eq!(members(&mut gothic, "MS Mincho"), []);
    }

    #[test]
    fn a_file_cut_short_anywhere_is_harmless() {
        let fonts = [
            vec![
                (b"OS/2", style(400, false, false)),
                (b"name", names(&[(FAMILY, "Gothic")])),
            ],
            vec![
                (b"name", names(&[(FAMILY, "Gothic")])),
                (b"OS/2", style(700, true, false)),
            ],
        ];
        let indexes = |members: Vec<Member>| -> Vec<u32> {
            members.iter().map(|member| member.index).collect()
        };
        for whole in [font(&fonts[0]), collection(&[&fonts[0], &fonts[1]])] {
            let all = indexes(found(&whole, "Gothic"));
            assert!(!all.is_empty());
            for len in 0..whole.len() {
                // What is left of a font may be too little to tell its
                // style by, but never makes another font of it.
                let left = indexes(found(&whole[..len], "Gothic"));
                assert!(left.iter().all(|index| all.contains(index)), "{len}");
            }
        }
    }

    #[test]
    fn an_installed_font_cut_short_anywhere_is_harmless() {
        let Ok(whole) = fs::read(r"C:\Windows\Fonts\consola.ttf") else {
            eprintln!("skipped: Consolas is not installed");
            return;
        };
        // Every length that cuts into the directory, and a spread of the
        // longer ones.
        let lens = (0..DIRECTORY_BYTES as usize + 64).chain((0..whole.len()).step_by(997));
        for len in lens.filter(|&len| len < whole.len()) {
            assert!(found(&whole[..len], "Consolas").len() <= 1, "{len}");
        }
        assert_eq!(found(&whole, "Consolas").len(), 1);
    }

    /// Bytes without meaning, the same on every run.
    fn noise(seed: u64, len: usize) -> Vec<u8> {
        let mut state = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
        let mut next = || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            (state >> 32) as u8
        };
        (0..len).map(|_| next()).collect()
    }

    #[test]
    fn bytes_that_are_not_a_font_are_harmless() {
        assert_eq!(found(b"", "Consolas"), []);
        assert_eq!(found(b"not a font", "Consolas"), []);
        let starts: [&[u8]; 5] = [b"", b"\0\x01\0\0", b"OTTO", b"true", b"ttcf"];
        for seed in 0..300 {
            for start in starts {
                // Some long enough to hold a directory, and some not.
                let len = (seed as usize * 37) % 9000;
                let file = [start, &noise(seed, len)].concat();
                assert_eq!(found(&file, "Consolas"), [], "{seed} {start:?}");
                // With a count of tables, or of fonts, that the file has
                // room for.
                let file = [start, &[0, 0, 0, 3], &noise(seed, len)].concat();
                assert_eq!(found(&file, "Consolas"), [], "{seed} {start:?}");
            }
        }
    }

    #[test]
    fn tables_that_are_noise_are_harmless() {
        for seed in 0..300 {
            let len = (seed as usize * 53) % 3000;
            let file = font(&[(b"name", noise(seed, len))]);
            assert_eq!(found(&file, "Consolas"), [], "{seed}");
            // A font is of its family however little sense its style makes.
            let file = font(&[
                (b"name", names(&[(FAMILY, "Consolas")])),
                (b"OS/2", noise(seed, len)),
            ]);
            assert_eq!(found(&file, "Consolas").len(), 1, "{seed}");
        }
    }

    #[test]
    fn a_file_with_any_byte_changed_is_harmless() {
        let gothic = vec![
            (b"OS/2", style(400, false, false)),
            (
                b"name",
                names(&[(FAMILY, "Gothic"), (SUBFAMILY, "Regular")]),
            ),
        ];
        let whole = collection(&[&gothic, &gothic]);
        for at in 0..whole.len() {
            for byte in [0x00, 0x01, 0x7F, 0x80, 0xFF] {
                let mut changed = whole.clone();
                changed[at] = byte;
                assert!(found(&changed, "Gothic").len() <= 2, "{at} {byte}");
            }
        }
    }

    /// A file that starts with `start` and goes on in zeros for as long as
    /// it is read, and that counts the bytes read of it.
    struct Endless {
        start: Vec<u8>,
        at: u64,
        read: u64,
    }

    impl Endless {
        fn starting(start: &[u8]) -> Endless {
            Endless {
                start: start.to_vec(),
                at: 0,
                read: 0,
            }
        }
    }

    impl Read for Endless {
        fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
            for byte in buffer.iter_mut() {
                let at = usize::try_from(self.at).ok();
                *byte = at.and_then(|at| self.start.get(at)).copied().unwrap_or(0);
                self.at += 1;
            }
            self.read += buffer.len() as u64;
            Ok(buffer.len())
        }
    }

    impl Seek for Endless {
        fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
            let SeekFrom::Start(at) = to else {
                return Err(io::ErrorKind::Unsupported.into());
            };
            self.at = at;
            Ok(at)
        }
    }

    #[test]
    fn a_count_of_tables_beyond_all_reason_is_not_gone_by() {
        let mut file = Endless::starting(b"\0\x01\0\0\xFF\xFF");
        assert_eq!(members(&mut file, "Gothic"), []);
        assert_eq!(file.read, u64::from(DIRECTORY_BYTES));
    }

    #[test]
    fn a_table_is_read_no_further_than_it_can_matter() {
        let tables = [
            (b"name", names(&[(FAMILY, "Gothic")])),
            (b"OS/2", style(700, true, false)),
        ];
        let mut whole = font(&tables);
        // Each table now claims to be as long as a table can be said to be.
        for table in 0..tables.len() {
            let len = 12 + 16 * table + 12;
            whole[len..len + 4].copy_from_slice(&[0xFF; 4]);
        }
        let mut file = Endless::starting(&whole);
        assert_eq!(members(&mut file, "Gothic"), [member(0, 700, true, false)]);
        let most = DIRECTORY_BYTES + MAX_NAMES_BYTES + STYLE_BYTES;
        assert_eq!(file.read, u64::from(most));
    }

    #[test]
    fn a_count_of_fonts_beyond_all_reason_is_not_gone_by() {
        // Four thousand million fonts, every one of them said to start where
        // the file does.
        let mut file = Endless::starting(b"ttcf\0\x01\0\0\xFF\xFF\xFF\xFF");
        assert_eq!(members(&mut file, "Gothic"), []);
        // The list of them is read as far as the first read went, and for
        // each font on it one more read finds that there is no font.
        let listed = u64::from(DIRECTORY_BYTES - 12) / 4;
        assert_eq!(file.read, (1 + listed) * u64::from(DIRECTORY_BYTES));
    }
}
