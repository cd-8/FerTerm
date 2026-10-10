//! Glyph bitmaps, and the cell geometry that follows from the font.
//!
//! This is the only file that knows which rasteriser is in use.

use std::collections::HashMap;
use std::fmt;

use fontdue::{Font, FontSettings};

use super::fonts::Fonts;

/// Font sizes outside this range, in pixels per em, are moved to its nearest
/// end. Below it nothing is legible; above it one glyph costs too much memory.
const MIN_FONT_PX: f32 = 4.0;
const MAX_FONT_PX: f32 = 256.0;

/// Why a renderer could not be created: the bytes of the regular face are not
/// a font it can read, or the font lacks the measurements a grid needs.
#[derive(Debug)]
pub struct FontError {
    reason: &'static str,
}

impl fmt::Display for FontError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "unusable font: {}", self.reason)
    }
}

impl std::error::Error for FontError {}

/// The faces of a font family.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum Style {
    Regular,
    Bold,
    Italic,
    BoldItalic,
}

impl Style {
    pub fn new(bold: bool, italic: bool) -> Style {
        match (bold, italic) {
            (false, false) => Style::Regular,
            (true, false) => Style::Bold,
            (false, true) => Style::Italic,
            (true, true) => Style::BoldItalic,
        }
    }
}

/// The geometry of the cell grid, in whole pixels.
#[derive(Clone, Copy, Debug)]
pub(super) struct Metrics {
    pub cell_width: u32,
    pub cell_height: u32,
    /// Distance from the top of a cell to the top of its underline.
    pub underline_top: u32,
    /// Distance from the top of a cell to the top of its strikethrough line.
    pub strikethrough_top: u32,
    /// Thickness of the underline and the strikethrough line.
    pub stroke: u32,
}

/// One character's bitmap and where it goes.
pub(super) struct Glyph<'a> {
    /// Where the bitmap's top-left corner goes, relative to the top-left
    /// corner of the first cell the character occupies. Either may be
    /// negative, and the bitmap may reach past the character's cells.
    pub left: i32,
    pub top: i32,
    /// The bitmap, row by row with `width` bytes to a row. Each byte is how
    /// much of that pixel the glyph covers: 0 for none, 255 for all of it.
    /// Empty for a character with no ink.
    pub width: usize,
    pub coverage: &'a [u8],
}

/// Every glyph drawn so far, each rasterised once.
///
/// A character is rasterised the first time it is asked for in a style and
/// kept for the life of the cache; nothing is ever evicted. A character the
/// font lacks yields the font's missing-glyph box, or nothing if it has none.
pub(super) struct GlyphCache {
    faces: Faces,
    px: f32,
    metrics: Metrics,
    /// Distance from the top of a cell down to the line glyphs sit on.
    baseline: i32,
    /// Glyphs of printable ASCII, found by `ascii_slot`. `None` until drawn.
    ascii: Vec<Option<CachedGlyph>>,
    /// Glyphs of every other character drawn so far.
    others: HashMap<(char, Style), CachedGlyph>,
    /// The bitmaps of all cached glyphs, one after another.
    coverage: Vec<u8>,
}

/// A rasterised glyph: where its bitmap is in `GlyphCache::coverage`, and
/// where it goes.
#[derive(Clone, Copy)]
struct CachedGlyph {
    /// Index of the bitmap's first byte, and its dimensions in pixels.
    start: usize,
    width: usize,
    height: usize,
    /// Distance from the pen position to the bitmap's left edge.
    bearing: i32,
    /// Distance from the top of the cell to the bitmap's top edge.
    top: i32,
    /// Width the font allots the glyph, which is how wide it expects its
    /// cells to be.
    advance: i32,
}

/// Printable ASCII: the characters whose glyphs are found by index rather
/// than by hashing, because they are most of what a terminal shows.
const ASCII_FIRST: char = ' ';
const ASCII_LAST: char = '~';
const ASCII_COUNT: usize = ASCII_LAST as usize - ASCII_FIRST as usize + 1;
const STYLE_COUNT: usize = Style::BoldItalic as usize + 1;

/// Where a printable ASCII character's glyph is kept in `GlyphCache::ascii`.
fn ascii_slot(ch: char, style: Style) -> Option<usize> {
    let offset = (ch as usize).checked_sub(ASCII_FIRST as usize)?;
    (offset < ASCII_COUNT).then_some(style as usize * ASCII_COUNT + offset)
}

impl GlyphCache {
    /// Prepares to draw `fonts` at `font_px` pixels per em, a size that is
    /// first brought into the supported range.
    ///
    /// Only the regular face is parsed here. The others are parsed when
    /// first needed, since parsing a face takes several milliseconds.
    pub fn new(fonts: Fonts, font_px: f32) -> Result<GlyphCache, FontError> {
        let px = if font_px.is_nan() {
            MIN_FONT_PX
        } else {
            font_px.clamp(MIN_FONT_PX, MAX_FONT_PX)
        };
        let regular = parse(&fonts.regular, px).map_err(|reason| FontError { reason })?;
        let (metrics, baseline) = measure(&regular, px)?;
        Ok(GlyphCache {
            faces: Faces {
                regular,
                bold: Face::new(fonts.bold),
                italic: Face::new(fonts.italic),
                bold_italic: Face::new(fonts.bold_italic),
            },
            px,
            metrics,
            baseline,
            ascii: vec![None; ASCII_COUNT * STYLE_COUNT],
            others: HashMap::new(),
            coverage: Vec::new(),
        })
    }

    pub fn metrics(&self) -> Metrics {
        self.metrics
    }

    /// The glyph for `ch` in `style`, placed for a character that occupies
    /// `cells` cells: 1, or 2 for a wide character.
    ///
    /// The glyph is centred in those cells. For a font that matches the grid
    /// this changes nothing, because its glyphs are as wide as their cells.
    pub fn glyph(&mut self, ch: char, style: Style, cells: u32) -> Glyph<'_> {
        let cached = match ascii_slot(ch, style) {
            Some(slot) => match self.ascii[slot] {
                Some(cached) => cached,
                None => {
                    let cached = self.rasterize(ch, style);
                    self.ascii[slot] = Some(cached);
                    cached
                }
            },
            None => match self.others.get(&(ch, style)) {
                Some(&cached) => cached,
                None => {
                    let cached = self.rasterize(ch, style);
                    self.others.insert((ch, style), cached);
                    cached
                }
            },
        };
        let span = (cells * self.metrics.cell_width) as i32;
        Glyph {
            left: (span - cached.advance) / 2 + cached.bearing,
            top: cached.top,
            width: cached.width,
            coverage: &self.coverage[cached.start..cached.start + cached.width * cached.height],
        }
    }

    /// Rasterises `ch` and appends its bitmap to `coverage`.
    fn rasterize(&mut self, ch: char, style: Style) -> CachedGlyph {
        let (placement, bitmap) = self.faces.get(style, self.px).rasterize(ch, self.px);
        let start = self.coverage.len();
        self.coverage.extend_from_slice(&bitmap);
        CachedGlyph {
            start,
            width: placement.width,
            // Not the height the rasteriser reports, so that the bitmap is
            // certain to hold the rows claimed for it.
            height: bitmap.len().checked_div(placement.width).unwrap_or(0),
            bearing: placement.xmin,
            // `ymin` is how far the bitmap's bottom edge is above the baseline.
            top: self.baseline - placement.ymin - placement.height as i32,
            advance: placement.advance_width.round() as i32,
        }
    }
}

/// The parsed faces of a family.
struct Faces {
    regular: Font,
    bold: Face,
    italic: Face,
    bold_italic: Face,
}

impl Faces {
    /// The face to draw `style` in: its own if the family has a usable one,
    /// otherwise the nearest that it does have.
    fn get(&mut self, style: Style, px: f32) -> &Font {
        let Faces {
            regular,
            bold,
            italic,
            bold_italic,
        } = self;
        // Best first. Losing the slant changes the look of text less than
        // losing the weight.
        let candidates = match style {
            Style::Regular => [None, None, None],
            Style::Bold => [Some(bold), None, None],
            Style::Italic => [Some(italic), None, None],
            Style::BoldItalic => [Some(bold_italic), Some(bold), Some(italic)],
        };
        for face in candidates.into_iter().flatten() {
            if let Some(font) = face.parsed(px) {
                return font;
            }
        }
        regular
    }
}

/// An optional face, parsed only once text needs it.
enum Face {
    Absent,
    Unparsed(Vec<u8>),
    Parsed(Font),
}

impl Face {
    fn new(bytes: Option<Vec<u8>>) -> Face {
        bytes.map_or(Face::Absent, Face::Unparsed)
    }

    /// The font, parsing it if this is its first use. A face whose bytes are
    /// not a usable font is absent from then on.
    fn parsed(&mut self, px: f32) -> Option<&Font> {
        if let Face::Unparsed(bytes) = self {
            *self = parse(bytes, px).map_or(Face::Absent, Face::Parsed);
        }
        match self {
            Face::Parsed(font) => Some(font),
            _ => None,
        }
    }
}

/// Parses a font file for drawing at `px` pixels per em.
fn parse(bytes: &[u8], px: f32) -> Result<Font, &'static str> {
    let settings = FontSettings {
        scale: px,
        // Substitutions such as ligatures need the neighbouring characters,
        // which a grid of independent cells never supplies.
        load_substitutions: false,
        ..FontSettings::default()
    };
    Font::from_bytes(bytes, settings)
}

/// Derives the grid's geometry from the regular face, along with the
/// distance from the top of a cell to the baseline.
fn measure(font: &Font, px: f32) -> Result<(Metrics, i32), FontError> {
    let unusable = FontError {
        reason: "it has no usable line height or character width",
    };
    let Some(line) = font.horizontal_line_metrics(px) else {
        return Err(unusable);
    };
    // '0' stands for a typical character. In a monospace font all of them
    // advance by the same amount.
    let cell_width = font.metrics('0', px).advance_width.round();
    let cell_height = line.new_line_size.round();
    // Phrased so that NaN fails as well.
    if !(cell_width >= 1.0 && cell_height >= 1.0) {
        return Err(unusable);
    }

    // The line gap, and whatever rounding added or removed, is shared
    // between the top and the bottom of the cell.
    let glyph_height = line.ascent - line.descent;
    let baseline = ((cell_height - glyph_height) / 2.0 + line.ascent).round();

    let stroke = (px / 16.0).round().max(1.0);
    // Lines must end inside the cell even in a font with odd metrics.
    let lowest_top = (cell_height - stroke).max(0.0);
    // Halfway down the room left for descenders.
    let underline_top = baseline + (-line.descent / 2.0).round().max(1.0);
    // Through the middle of the lower-case letters.
    let x_height = font.metrics('x', px).bounds.height;
    let strikethrough_top = (baseline - (x_height + stroke) / 2.0).round();

    let metrics = Metrics {
        cell_width: cell_width as u32,
        cell_height: cell_height as u32,
        underline_top: underline_top.min(lowest_top) as u32,
        strikethrough_top: strikethrough_top.min(lowest_top) as u32,
        stroke: stroke as u32,
    };
    Ok((metrics, baseline as i32))
}

#[cfg(test)]
mod tests {
    use super::super::fonts::tests::system_fonts;
    use super::*;

    fn system_cache(font_px: f32) -> Option<GlyphCache> {
        let cache = GlyphCache::new(system_fonts()?, font_px);
        Some(cache.expect("the system font is usable"))
    }

    #[test]
    fn the_grid_fits_the_font() {
        let Some(cache) = system_cache(16.0) else {
            return;
        };
        let metrics = cache.metrics();
        // A monospace cell is about half an em wide and a little over one tall.
        assert!((6..=12).contains(&metrics.cell_width), "{metrics:?}");
        assert!((16..=26).contains(&metrics.cell_height), "{metrics:?}");
        assert!(metrics.stroke >= 1);
        assert!(cache.baseline > 0 && cache.baseline < metrics.cell_height as i32);
        // The strikethrough crosses the letters and the underline is beneath them.
        assert!(metrics.strikethrough_top < cache.baseline as u32);
        assert!(metrics.underline_top >= cache.baseline as u32);
        assert!(metrics.underline_top + metrics.stroke <= metrics.cell_height);
    }

    #[test]
    fn the_grid_grows_with_the_font_size() {
        let (Some(small), Some(large)) = (system_cache(12.0), system_cache(24.0)) else {
            return;
        };
        assert!(large.metrics().cell_width > small.metrics().cell_width);
        assert!(large.metrics().cell_height > small.metrics().cell_height);
        assert!(large.metrics().stroke >= small.metrics().stroke);
    }

    #[test]
    fn unreasonable_font_sizes_are_brought_into_range() {
        for font_px in [0.0, -3.0, f32::NAN, f32::NEG_INFINITY] {
            let Some(cache) = system_cache(font_px) else {
                return;
            };
            assert_eq!(cache.px, MIN_FONT_PX);
            assert!(cache.metrics().cell_width >= 1 && cache.metrics().cell_height >= 1);
        }
        let Some(cache) = system_cache(f32::INFINITY) else {
            return;
        };
        assert_eq!(cache.px, MAX_FONT_PX);
    }

    #[test]
    fn bytes_that_are_not_a_font_are_refused() {
        let fonts = Fonts {
            regular: b"not a font".to_vec(),
            bold: None,
            italic: None,
            bold_italic: None,
        };
        let Err(error) = GlyphCache::new(fonts, 16.0) else {
            panic!("parsed nonsense as a font");
        };
        assert!(error.to_string().starts_with("unusable font: "));
    }

    #[test]
    fn a_letter_sits_on_the_baseline_inside_its_cell() {
        let Some(mut cache) = system_cache(16.0) else {
            return;
        };
        let (metrics, baseline) = (cache.metrics(), cache.baseline);
        let glyph = cache.glyph('H', Style::Regular, 1);
        let height = (glyph.coverage.len() / glyph.width) as i32;
        assert!(glyph.coverage.iter().any(|&amount| amount > 128));
        assert_eq!(glyph.top + height, baseline);
        assert!(glyph.top >= 0);
        assert!(glyph.left >= 0 && glyph.left + glyph.width as i32 <= metrics.cell_width as i32);
    }

    #[test]
    fn a_space_has_no_ink() {
        let Some(mut cache) = system_cache(16.0) else {
            return;
        };
        assert!(cache.glyph(' ', Style::Regular, 1).coverage.is_empty());
    }

    #[test]
    fn a_glyph_is_rasterised_once() {
        let Some(mut cache) = system_cache(16.0) else {
            return;
        };
        for ch in ['a', 'é', '→'] {
            let first = cache.glyph(ch, Style::Regular, 1).coverage.to_vec();
            let stored = cache.coverage.len();
            let again = cache.glyph(ch, Style::Regular, 1).coverage.to_vec();
            assert_eq!(first, again);
            assert_eq!(cache.coverage.len(), stored, "{ch:?} was rasterised again");
        }
    }

    #[test]
    fn a_glyph_in_two_cells_is_centred_across_them() {
        let Some(mut cache) = system_cache(16.0) else {
            return;
        };
        let cell_width = cache.metrics().cell_width as i32;
        let narrow = cache.glyph('W', Style::Regular, 1).left;
        let wide = cache.glyph('W', Style::Regular, 2).left;
        assert_eq!(wide - narrow, cell_width / 2);
    }

    #[test]
    fn a_missing_character_is_harmless() {
        let Some(mut cache) = system_cache(16.0) else {
            return;
        };
        for ch in ['\0', '\u{7f}', '\u{e000}', '\u{10ffff}'] {
            let glyph = cache.glyph(ch, Style::Regular, 1);
            assert_eq!(glyph.coverage.len() % glyph.width.max(1), 0);
        }
    }

    #[test]
    fn styles_use_their_own_face_when_the_family_has_one() {
        let Some(fonts) = system_fonts() else { return };
        if fonts.bold.is_none() {
            eprintln!("skipped: the system family has no bold face");
            return;
        }
        let mut cache = GlyphCache::new(fonts, 16.0).expect("the system font is usable");
        let ink = |cache: &mut GlyphCache, style| -> u32 {
            let glyph = cache.glyph('H', style, 1);
            glyph.coverage.iter().map(|&amount| u32::from(amount)).sum()
        };
        assert!(ink(&mut cache, Style::Bold) > ink(&mut cache, Style::Regular));
    }

    #[test]
    fn styles_without_a_usable_face_fall_back() {
        let Some(system) = system_fonts() else { return };
        let fonts = Fonts {
            regular: system.regular,
            bold: None,
            italic: Some(b"not a font".to_vec()),
            bold_italic: None,
        };
        let mut cache = GlyphCache::new(fonts, 16.0).expect("the system font is usable");
        let regular = cache.glyph('H', Style::Regular, 1).coverage.to_vec();
        for style in [Style::Bold, Style::Italic, Style::BoldItalic] {
            assert_eq!(cache.glyph('H', style, 1).coverage, regular, "{style:?}");
        }
    }

    #[test]
    fn bold_italic_prefers_bold_to_regular() {
        let Some(system) = system_fonts() else { return };
        let Some(bold) = system.bold else {
            eprintln!("skipped: the system family has no bold face");
            return;
        };
        let fonts = Fonts {
            regular: system.regular,
            bold: Some(bold),
            italic: None,
            bold_italic: None,
        };
        let mut cache = GlyphCache::new(fonts, 16.0).expect("the system font is usable");
        let bold = cache.glyph('H', Style::Bold, 1).coverage.to_vec();
        assert_eq!(cache.glyph('H', Style::BoldItalic, 1).coverage, bold);
    }
}
