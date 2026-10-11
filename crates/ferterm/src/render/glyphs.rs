//! Glyph bitmaps, and the cell geometry that follows from the font.
//!
//! This is the only file that knows how a glyph is read out of a font file
//! and how its outline becomes a bitmap: `ttf-parser` does the first and
//! `ab_glyph_rasterizer` the second.

use std::collections::HashMap;
use std::fmt;

use ab_glyph_rasterizer::{Point, Rasterizer};
use ttf_parser::{FaceParsingError, GlyphId, OutlineBuilder};

use super::box_drawing::Shape;
use super::fonts::{Font, Fonts};

/// Font sizes outside this range, in pixels per em, are moved to its nearest
/// end. Below it nothing is legible; above it one glyph costs too much memory.
const MIN_FONT_PX: f32 = 4.0;
const MAX_FONT_PX: f32 = 256.0;

/// How many bytes of glyphs the cache holds before it is emptied to start
/// again: their bitmaps, and the record of each glyph outside printable
/// ASCII. The memory taken can be up to about twice this, because of how
/// buffers grow.
///
/// At 16 pixels per em it is room for some twenty-five thousand glyphs of a
/// Latin font, or half as many ideographs, and ordinary use fills a few
/// hundredths of it. A screen with more distinct characters than fit is
/// still drawn right, only slowly, as glyphs are rasterised over and over.
const MAX_CACHED_BYTES: usize = 4 << 20;

/// The most pixels one glyph's bitmap may have. A glyph that needs more is
/// drawn as nothing. Even at the largest font size this is a few times the
/// size of a character two cells wide, so only a damaged font has one.
const MAX_GLYPH_PIXELS: usize = 1 << 18;

/// How far from the pen position, in pixels, a point of an outline can be.
/// No font meant to be read has a point anywhere near as far out, even at
/// the largest font size. The limit is there so that an outline is made of
/// numbers that can be worked with, whatever its file holds.
const REACH: f32 = (1 << 20) as f32;

/// How far, in pixels, the straight lines a curve is drawn as may stray from
/// it. That keeps the error in a pixel's coverage to about a fiftieth, which
/// is too little to see.
const FLATNESS: f32 = 0.02;

/// The most lines one curve is drawn as. A curve has to span thousands of
/// pixels to need more, and without a limit a damaged font could ask for
/// endless work.
const MAX_CURVE_LINES: f32 = 256.0;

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

/// The glyphs drawn so far, kept so that each is rasterised once.
///
/// A character is rasterised the first time it is asked for in a style and
/// then kept. Nothing is dropped until the cache holds `MAX_CACHED_BYTES`,
/// and then everything is, to be rasterised again as it is next asked for. A
/// character the font lacks yields the font's missing-glyph box, or nothing
/// if it has none.
///
/// The lines and blocks that `box_drawing` knows are drawn by it, to the
/// size of their cells, whatever the font has for them.
pub(super) struct GlyphCache {
    faces: Faces,
    px: f32,
    metrics: Metrics,
    /// Distance from the top of a cell down to the line glyphs sit on.
    baseline: i32,
    /// Glyphs of printable ASCII, found by `ascii_slot`. `None` until drawn.
    ascii: Vec<Option<CachedGlyph>>,
    /// Glyphs of every other character drawn so far, each as it is in one
    /// cell or in two, since what is drawn to the size of its cells is not
    /// the same in both.
    others: HashMap<(char, Style, Wide), CachedGlyph>,
    /// The bitmaps of all cached glyphs, one after another.
    coverage: Vec<u8>,
}

/// Whether a glyph is for a character that occupies two cells.
type Wide = bool;

/// A rasterised glyph: where its bitmap is in `GlyphCache::coverage`, and
/// where it goes. The default is a glyph with no ink.
#[derive(Clone, Copy, Default)]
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

/// What the record of one glyph outside printable ASCII takes.
const ENTRY_BYTES: usize = size_of::<((char, Style, Wide), CachedGlyph)>();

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
    /// This checks that the files are fonts and measures the regular face,
    /// in microseconds. No glyph is read out of a file before it is drawn.
    pub fn new(fonts: Fonts, font_px: f32) -> Result<GlyphCache, FontError> {
        let px = if font_px.is_nan() {
            MIN_FONT_PX
        } else {
            font_px.clamp(MIN_FONT_PX, MAX_FONT_PX)
        };
        let regular = Face::new(fonts.regular).map_err(|reason| FontError { reason })?;
        let (metrics, baseline) = measure(&regular, px)?;
        // A styled face that is not a usable font is as good as absent.
        let styled = |font: Option<Font>| font.and_then(|font| Face::new(font).ok());
        Ok(GlyphCache {
            faces: Faces {
                regular,
                bold: styled(fonts.bold),
                italic: styled(fonts.italic),
                bold_italic: styled(fonts.bold_italic),
            },
            px,
            metrics,
            baseline,
            ascii: vec![None; ASCII_COUNT * STYLE_COUNT],
            others: HashMap::new(),
            coverage: Vec::new(),
        })
    }

    /// Fails if `new` would fail for `fonts` at any font size there is.
    /// Fonts that pass can be drawn with at every size.
    pub fn check(fonts: &Fonts) -> Result<(), FontError> {
        // A cell is never smaller at a larger font size, so fonts that give
        // a grid at the smallest size give one at all of them.
        GlyphCache::new(fonts.clone(), MIN_FONT_PX).map(drop)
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
                    let cached = self.rasterize(ch, style, cells);
                    self.ascii[slot] = Some(cached);
                    cached
                }
            },
            None => match self.others.get(&(ch, style, cells > 1)) {
                Some(&cached) => cached,
                None => {
                    let cached = self.rasterize(ch, style, cells);
                    self.others.insert((ch, style, cells > 1), cached);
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

    /// Rasterises `ch` for a character that occupies `cells` cells and
    /// appends its bitmap to `coverage`, after emptying the cache if it has
    /// no room left for another glyph.
    fn rasterize(&mut self, ch: char, style: Style, cells: u32) -> CachedGlyph {
        if let Some(shape) = Shape::of(ch) {
            return self.draw(shape, cells);
        }
        let face = self.faces.get(style).parsed();
        let scale = self.px / f32::from(face.units_per_em());
        let glyph = glyph_of(&face, ch);
        let advance = f32::from(face.glyph_hor_advance(glyph).unwrap_or(0)) * scale;
        let outline = Outline::of(&face, glyph, scale);
        let extent = outline.extent();

        self.make_room(extent.width * extent.height);
        let start = self.coverage.len();
        outline.fill(extent, &mut self.coverage);
        CachedGlyph {
            start,
            width: extent.width,
            height: extent.height,
            bearing: extent.left,
            top: self.baseline + extent.top,
            advance: advance.round() as i32,
        }
    }

    /// Draws `shape` to the size of `cells` cells and appends its bitmap to
    /// `coverage`, as `rasterize` does a glyph's. The bitmap is all of
    /// those cells.
    fn draw(&mut self, shape: Shape, cells: u32) -> CachedGlyph {
        let metrics = self.metrics;
        let width = (cells * metrics.cell_width) as usize;
        let height = metrics.cell_height as usize;
        // Only a damaged font has cells so large, and its glyphs are drawn
        // as nothing too.
        if width.saturating_mul(height) > MAX_GLYPH_PIXELS {
            return CachedGlyph::default();
        }
        self.make_room(width * height);
        let start = self.coverage.len();
        shape.draw(width, height, metrics.stroke as usize, &mut self.coverage);
        CachedGlyph {
            start,
            width,
            height,
            bearing: 0,
            top: 0,
            advance: width as i32,
        }
    }

    /// Empties the cache if it has no room left for a glyph of `pixels`
    /// pixels.
    fn make_room(&mut self, pixels: usize) {
        // One glyph is far smaller than the whole cache may be, so an empty
        // cache always has room.
        if self.held() + ENTRY_BYTES + pixels > MAX_CACHED_BYTES {
            self.clear();
        }
    }

    /// How many bytes of glyphs the cache holds, counted as
    /// `MAX_CACHED_BYTES` counts them.
    fn held(&self) -> usize {
        self.coverage.len() + self.others.len() * ENTRY_BYTES
    }

    /// Forgets every glyph and gives back the memory they took.
    fn clear(&mut self) {
        self.ascii.fill(None);
        self.others = HashMap::new();
        self.coverage = Vec::new();
    }
}

/// The faces of a family: the regular one, and whichever of the others the
/// family has as usable fonts.
struct Faces {
    regular: Face,
    bold: Option<Face>,
    italic: Option<Face>,
    bold_italic: Option<Face>,
}

impl Faces {
    /// The face to draw `style` in: its own if the family has one, otherwise
    /// the nearest that it does have.
    fn get(&self, style: Style) -> &Face {
        let Faces {
            regular,
            bold,
            italic,
            bold_italic,
        } = self;
        let styled = match style {
            Style::Regular => None,
            Style::Bold => bold.as_ref(),
            Style::Italic => italic.as_ref(),
            // Best first. Losing the slant changes the look of text less
            // than losing the weight.
            Style::BoldItalic => bold_italic.as_ref().or(bold.as_ref()).or(italic.as_ref()),
        };
        styled.unwrap_or(regular)
    }
}

/// A font file that is known to hold a font.
///
/// Nothing read out of the file is kept beside it. What a glyph needs is
/// looked up in the file when the glyph is first drawn, so a face costs the
/// size of its file however many glyphs it has, and nothing to prepare.
struct Face(Font);

impl Face {
    /// Fails, with the reason, if the file of `font` does not hold a font
    /// where `font` says it does.
    fn new(font: Font) -> Result<Face, &'static str> {
        // The parser takes on trust how many fonts a collection says it
        // holds, and a build with debug assertions stops on a number that
        // is beyond all reason. Where each font is takes four bytes.
        let bytes = font.bytes();
        let fonts = ttf_parser::fonts_in_collection(bytes).unwrap_or(0);
        if fonts as usize > bytes.len() / 4 {
            return Err(reason(FaceParsingError::MalformedFont));
        }
        match ttf_parser::Face::parse(bytes, font.index()) {
            Ok(_) => Ok(Face(font)),
            Err(error) => Err(reason(error)),
        }
    }

    /// The file as a font whose tables can be read.
    ///
    /// This only finds where the tables are, in a fraction of a microsecond.
    /// That is why it is done for every glyph rather than once: the result
    /// borrows the bytes, and keeping the two together would take `unsafe`.
    fn parsed(&self) -> ttf_parser::Face<'_> {
        ttf_parser::Face::parse(self.0.bytes(), self.0.index())
            .expect("these bytes parsed in `Face::new`")
    }
}

/// Why a file is not a font, to follow "unusable font: ".
fn reason(error: FaceParsingError) -> &'static str {
    match error {
        FaceParsingError::UnknownMagic => "it is not a TrueType or OpenType file",
        FaceParsingError::FaceIndexOutOfBounds => "its file does not hold that many fonts",
        FaceParsingError::MalformedFont => "it is cut short or damaged",
        FaceParsingError::NoHeadTable
        | FaceParsingError::NoHheaTable
        | FaceParsingError::NoMaxpTable => "it lacks a table that every font has",
    }
}

/// The glyph `face` draws `ch` with, which for a character it lacks is its
/// missing-glyph box.
fn glyph_of(face: &ttf_parser::Face<'_>, ch: char) -> GlyphId {
    face.glyph_index(ch).unwrap_or(GlyphId(0))
}

/// Which pixels a glyph's bitmap covers: `width` columns from `left`, counted
/// rightwards from the pen position, and `height` rows from `top`, counted
/// downwards from the baseline.
#[derive(Clone, Copy, Default)]
struct Extent {
    left: i32,
    top: i32,
    width: usize,
    height: usize,
}

/// A glyph's outline as the straight lines to fill between, each running
/// from one point of a contour to the next. Coordinates are in pixels, x
/// growing rightwards from the pen position and y downwards from the
/// baseline.
struct Outline {
    lines: Vec<(Point, Point)>,
    /// Pixels per font unit.
    scale: f32,
    /// Where the contour being traced began, and how far it has got.
    start: Point,
    pen: Point,
}

impl Outline {
    /// An outline with nothing in it yet, to be traced at `scale` pixels per
    /// font unit.
    fn new(scale: f32) -> Outline {
        let origin = Point { x: 0.0, y: 0.0 };
        Outline {
            // Room for most glyphs, so that the list seldom has to grow.
            lines: Vec::with_capacity(128),
            scale,
            start: origin,
            pen: origin,
        }
    }

    /// The outline of `glyph` at `scale` pixels per font unit. It has no
    /// lines if the glyph has no outline, as that of a space has not.
    fn of(face: &ttf_parser::Face<'_>, glyph: GlyphId, scale: f32) -> Outline {
        let mut outline = Outline::new(scale);
        // What this returns is the parser's account of the glyph's bounds,
        // which nothing here goes by.
        face.outline_glyph(glyph, &mut outline);
        outline.close();
        outline
    }

    /// The point at (x, y) in font units, where y grows upwards.
    ///
    /// It is never further than `REACH` from the pen position either way,
    /// whatever x and y are, so everything worked out from an outline's
    /// points is an ordinary number.
    fn place(&self, x: f32, y: f32) -> Point {
        let within_reach = |pixels: f32| {
            if pixels.is_nan() {
                0.0
            } else {
                pixels.clamp(-REACH, REACH)
            }
        };
        Point {
            x: within_reach(x * self.scale),
            y: within_reach(-y * self.scale),
        }
    }

    /// Continues the contour with a straight line to `to`.
    fn line(&mut self, to: Point) {
        self.lines.push((self.pen, to));
        self.pen = to;
    }

    /// Continues the contour to `to` along a curve, as straight lines that
    /// stay within `FLATNESS` of it.
    ///
    /// `at` gives the point a fraction of the way along the curve, from 0 at
    /// the pen to 1 at `to`. `bend` is the greatest length that the curve's
    /// second derivative reaches.
    fn curve(&mut self, to: Point, bend: f32, at: impl Fn(f32) -> Point) {
        // Lines over equal steps of the fraction stray from the curve by at
        // most `bend / (8 * steps * steps)`.
        let steps = (bend / (8.0 * FLATNESS)).sqrt().ceil().min(MAX_CURVE_LINES) as usize;
        for step in 1..steps {
            self.line(at(step as f32 / steps as f32));
        }
        self.line(to);
    }

    /// The whole pixels the outline lies in, which are none if it has no
    /// lines or would need more than `MAX_GLYPH_PIXELS`.
    ///
    /// Pixel edges are whole numbers of pixels from the pen position and
    /// from the baseline, so the same edge of a stem, and the foot of every
    /// letter, is as sharp in one glyph as in the next.
    fn extent(&self) -> Extent {
        let mut least = Point {
            x: f32::INFINITY,
            y: f32::INFINITY,
        };
        let mut greatest = Point {
            x: f32::NEG_INFINITY,
            y: f32::NEG_INFINITY,
        };
        for point in self.lines.iter().flat_map(|&(from, to)| [from, to]) {
            least = Point {
                x: least.x.min(point.x),
                y: least.y.min(point.y),
            };
            greatest = Point {
                x: greatest.x.max(point.x),
                y: greatest.y.max(point.y),
            };
        }
        let (left, top) = (least.x.floor(), least.y.floor());
        // Neither is above zero if there are no lines.
        let width = (greatest.x.ceil() - left) as usize;
        let height = (greatest.y.ceil() - top) as usize;
        match width.checked_mul(height) {
            Some(1..=MAX_GLYPH_PIXELS) => Extent {
                left: left as i32,
                top: top as i32,
                width,
                height,
            },
            _ => Extent::default(),
        }
    }

    /// Appends to `coverage` how much of each pixel of `extent` the outline
    /// covers, row by row: 0 for none of it, 255 for all.
    fn fill(&self, extent: Extent, coverage: &mut Vec<u8>) {
        let mut rasterizer = Rasterizer::new(extent.width, extent.height);
        let corner = Point {
            x: extent.left as f32,
            y: extent.top as f32,
        };
        for &(from, to) in &self.lines {
            rasterizer.draw_line(from - corner, to - corner);
        }
        coverage.reserve(extent.width * extent.height);
        // Scaled by a little over 255, so that a covered pixel which adding
        // up left a hair short of 1 is still 255. The cast stops at 255.
        rasterizer.for_each_pixel(|_, amount| coverage.push((amount * 255.9) as u8));
    }
}

impl OutlineBuilder for Outline {
    fn move_to(&mut self, x: f32, y: f32) {
        self.close();
        self.start = self.place(x, y);
        self.pen = self.start;
    }

    fn line_to(&mut self, x: f32, y: f32) {
        self.line(self.place(x, y));
    }

    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        let (from, control, to) = (self.pen, self.place(x1, y1), self.place(x, y));
        // The second derivative is the same all along this kind of curve.
        let bend = 2.0 * turn(from, control, to);
        self.curve(to, bend, |t| {
            between(between(from, control, t), between(control, to, t), t)
        });
    }

    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        let (from, first, second) = (self.pen, self.place(x1, y1), self.place(x2, y2));
        let to = self.place(x, y);
        // The second derivative moves steadily from the one of these to the
        // other, so it is longest at an end.
        let bend = 6.0 * turn(from, first, second).max(turn(first, second, to));
        self.curve(to, bend, |t| {
            let (start, middle, end) = (
                between(from, first, t),
                between(first, second, t),
                between(second, to, t),
            );
            between(between(start, middle, t), between(middle, end, t), t)
        });
    }

    /// Ends the contour where it began. This is also done for a contour the
    /// font left open, which would otherwise be filled as streaks running to
    /// the edge of the bitmap.
    fn close(&mut self) {
        if self.pen != self.start {
            self.line(self.start);
        }
    }
}

/// The point a fraction `t` of the way from `from` to `to`.
fn between(from: Point, to: Point, t: f32) -> Point {
    Point {
        x: from.x + (to.x - from.x) * t,
        y: from.y + (to.y - from.y) * t,
    }
}

/// How sharply a path from `a` through `b` to `c` turns at `b`: twice the
/// distance from `b` to the point halfway between the other two.
fn turn(a: Point, b: Point, c: Point) -> f32 {
    let Point { x, y } = a - b - b + c;
    (x * x + y * y).sqrt()
}

/// Derives the grid's geometry from the regular face, along with the
/// distance from the top of a cell to the baseline.
fn measure(face: &Face, px: f32) -> Result<(Metrics, i32), FontError> {
    let unusable = FontError {
        reason: "it has no usable line height or character width",
    };
    let face = face.parsed();
    let scale = px / f32::from(face.units_per_em());
    let (ascent, descent) = (
        f32::from(face.ascender()) * scale,
        f32::from(face.descender()) * scale,
    );
    let line_height =
        i32::from(face.ascender()) - i32::from(face.descender()) + i32::from(face.line_gap());
    // '0' stands for a typical character. In a monospace font all of them
    // advance by the same amount.
    let advance = face.glyph_hor_advance(glyph_of(&face, '0')).unwrap_or(0);
    let cell_width = (f32::from(advance) * scale).round();
    let cell_height = (line_height as f32 * scale).round();
    // Phrased so that NaN fails as well.
    if !(cell_width >= 1.0 && cell_height >= 1.0) {
        return Err(unusable);
    }

    // The line gap, and whatever rounding added or removed, is shared
    // between the top and the bottom of the cell.
    let glyph_height = ascent - descent;
    let baseline = ((cell_height - glyph_height) / 2.0 + ascent).round();

    let stroke = (px / 16.0).round().max(1.0);
    // Lines must end inside the cell even in a font with odd metrics.
    let lowest_top = (cell_height - stroke).max(0.0);
    // Halfway down the room left for descenders.
    let underline_top = baseline + (-descent / 2.0).round().max(1.0);
    // Through the middle of the lower-case letters.
    let x_height = face
        .glyph_bounding_box(glyph_of(&face, 'x'))
        .map_or(0.0, |bounds| {
            (f32::from(bounds.y_max) - f32::from(bounds.y_min)) * scale
        });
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
    use super::super::fonts::tests::{blank_font, system_fonts};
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
            regular: Font::holding(b"not a font"),
            bold: None,
            italic: None,
            bold_italic: None,
        };
        assert!(GlyphCache::check(&fonts).is_err());
        let Err(error) = GlyphCache::new(fonts, 16.0) else {
            panic!("parsed nonsense as a font");
        };
        assert!(error.to_string().starts_with("unusable font: "));
    }

    /// Fonts whose regular face has nothing to draw and characters `advance`
    /// thousandths of an em wide, and that have no other face.
    fn blank_fonts(advance: u16) -> Fonts {
        Fonts {
            regular: Font::holding(&blank_font(advance)),
            bold: None,
            italic: None,
            bold_italic: None,
        }
    }

    #[test]
    fn fonts_that_pass_the_check_can_be_drawn_with_at_every_size() {
        let sizes = [MIN_FONT_PX, 4.5, 7.0, 16.0, 100.0, MAX_FONT_PX];
        let mut passed = 0;
        for advance in 0..=600 {
            let fonts = blank_fonts(advance);
            if GlyphCache::check(&fonts).is_ok() {
                passed += 1;
                for font_px in sizes {
                    let cache = GlyphCache::new(fonts.clone(), font_px);
                    assert!(cache.is_ok(), "{advance} at {font_px}");
                }
            }
        }
        // Most of them pass: every one that is a pixel wide at the smallest
        // size, where an em is four pixels.
        assert_eq!(passed, 601 - 125);
        if let Some(system) = system_fonts() {
            assert!(GlyphCache::check(&system).is_ok());
        }
    }

    #[test]
    fn fonts_too_narrow_for_the_smallest_size_fail_the_check() {
        // A tenth of an em is a cell at an everyday size, and none at the
        // smallest.
        assert!(GlyphCache::new(blank_fonts(100), 16.0).is_ok());
        assert!(GlyphCache::new(blank_fonts(100), MIN_FONT_PX).is_err());
        let Err(error) = GlyphCache::check(&blank_fonts(100)) else {
            panic!("fonts that are no use at some sizes passed the check");
        };
        assert!(error.to_string().ends_with("character width"), "{error}");
        assert!(GlyphCache::check(&blank_fonts(0)).is_err());
    }

    #[test]
    fn a_font_further_into_a_collection_is_drawn_as_itself() {
        // The file of MS Gothic holds three fonts. Every Latin letter of the
        // first is half an em wide, and an i of the third is narrower.
        let gothic = std::path::Path::new(r"C:\Windows\Fonts\msgothic.ttc");
        let Ok(fonts) = Fonts::from_file(gothic) else {
            eprintln!("skipped: MS Gothic is not installed");
            return;
        };
        let advance_of_i = |index: u32| {
            let fonts = Fonts {
                regular: fonts.regular.numbered(index),
                ..fonts.clone()
            };
            let mut cache = GlyphCache::new(fonts, 16.0).expect("MS Gothic is usable");
            cache.rasterize('i', Style::Regular, 1).advance
        };
        assert_eq!(advance_of_i(0), 8);
        assert!(advance_of_i(2) < 8, "{}", advance_of_i(2));
    }

    #[test]
    fn a_collection_said_to_hold_more_fonts_than_fit_in_its_file_is_refused() {
        // Four thousand million fonts in twelve bytes, and three in none.
        for file in [
            &b"ttcf\0\x01\0\0\xFF\xFF\xFF\xFF"[..],
            b"ttcf\0\x01\0\0\0\0\0\x03",
        ] {
            let fonts = Fonts {
                regular: Font::holding(file),
                bold: None,
                italic: None,
                bold_italic: None,
            };
            let Err(error) = GlyphCache::new(fonts, 16.0) else {
                panic!("found a font in the header of a collection");
            };
            assert!(
                error.to_string().ends_with("cut short or damaged"),
                "{error}"
            );
        }
    }

    #[test]
    fn a_font_that_its_file_does_not_reach_is_refused() {
        let Some(system) = system_fonts() else { return };
        let fonts = Fonts {
            regular: system.regular.numbered(1000),
            ..system
        };
        let Err(error) = GlyphCache::new(fonts, 16.0) else {
            panic!("found a thousand fonts in one file");
        };
        assert!(error.to_string().ends_with("that many fonts"), "{error}");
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
            italic: Some(Font::holding(b"not a font")),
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

    #[test]
    fn a_full_cache_is_emptied_and_filled_again() {
        // At the largest size, a few hundred glyphs are more than it holds.
        let Some(mut cache) = system_cache(MAX_FONT_PX) else {
            return;
        };
        let first = cache.glyph('A', Style::Regular, 1).coverage.to_vec();
        assert!(!first.is_empty());

        let styles = [
            Style::Regular,
            Style::Bold,
            Style::Italic,
            Style::BoldItalic,
        ];
        let mut times_emptied = 0;
        for ch in ('!'..='~').chain('\u{a1}'..='\u{ff}') {
            for style in styles {
                let held = cache.held();
                let drawn = cache.glyph(ch, style, 1).coverage.to_vec();
                assert!(cache.held() <= MAX_CACHED_BYTES, "{ch:?} {style:?}");
                times_emptied += u32::from(cache.held() < held);
                // The glyph just drawn is there, whatever was dropped for it.
                assert_eq!(cache.glyph(ch, style, 1).coverage, drawn);
            }
        }
        assert!(times_emptied > 0, "the cache was never full");
        // What was dropped is rasterised again when it is next asked for.
        assert_eq!(cache.glyph('A', Style::Regular, 1).coverage, first);
    }

    /// The outline of a rectangle with corners at (left, bottom) and
    /// (right, top) in font units, traced at one pixel per unit.
    fn rectangle(left: f32, bottom: f32, right: f32, top: f32) -> Outline {
        let mut outline = Outline::new(1.0);
        outline.move_to(left, bottom);
        outline.line_to(left, top);
        outline.line_to(right, top);
        outline.line_to(right, bottom);
        outline.close();
        outline
    }

    /// The bitmap of `outline`, with where it goes.
    fn filled(outline: &Outline) -> (Extent, Vec<u8>) {
        let (extent, mut coverage) = (outline.extent(), Vec::new());
        outline.fill(extent, &mut coverage);
        assert_eq!(coverage.len(), extent.width * extent.height);
        (extent, coverage)
    }

    #[test]
    fn an_outline_on_pixel_edges_fills_exactly_its_pixels() {
        // Two pixels right of the pen and one above the baseline, 3 by 2.
        let (extent, coverage) = filled(&rectangle(2.0, 1.0, 5.0, 3.0));
        assert_eq!((extent.left, extent.top), (2, -3));
        assert_eq!((extent.width, extent.height), (3, 2));
        assert_eq!(coverage, [255; 6]);
    }

    #[test]
    fn a_pixel_is_covered_by_as_much_as_the_outline_has_of_it() {
        // Half a pixel in from each edge of a block of 3 by 3 pixels.
        let (extent, coverage) = filled(&rectangle(0.5, -1.5, 2.5, 0.5));
        assert_eq!((extent.left, extent.top), (0, -1));
        assert_eq!((extent.width, extent.height), (3, 3));
        let (corner, edge, middle) = (coverage[0], coverage[1], coverage[4]);
        assert!((63..=64).contains(&corner), "{coverage:?}");
        assert!((127..=128).contains(&edge), "{coverage:?}");
        assert_eq!(middle, 255);
        let rows = [[corner, edge, corner], [edge, middle, edge]];
        assert_eq!(coverage, [rows[0], rows[1], rows[0]].concat());
    }

    #[test]
    fn a_contour_left_open_is_closed() {
        let mut outline = Outline::new(1.0);
        outline.move_to(0.0, 0.0);
        outline.line_to(0.0, 2.0);
        outline.line_to(2.0, 0.0);
        // The next contour begins without the first having been ended.
        outline.move_to(5.0, 5.0);
        assert_eq!(outline.lines.len(), 3);
        let (first, last) = (outline.lines[0], outline.lines[2]);
        assert_eq!(last.1, first.0, "the contour ends away from its start");
    }

    #[test]
    fn an_outline_too_large_to_draw_has_no_pixels() {
        let side = (MAX_GLYPH_PIXELS as f32).sqrt();
        let (extent, coverage) = filled(&rectangle(0.0, 0.0, side, side));
        assert_eq!(coverage.len(), MAX_GLYPH_PIXELS);
        assert_eq!(extent.width * extent.height, MAX_GLYPH_PIXELS);

        let (extent, coverage) = filled(&rectangle(0.0, 0.0, side + 1.0, side));
        assert_eq!((extent.width, extent.height), (0, 0));
        assert!(coverage.is_empty());
        // So large that the number of its pixels cannot even be counted.
        let (extent, _) = filled(&rectangle(-1e30, -1e30, 1e30, 1e30));
        assert_eq!((extent.width, extent.height), (0, 0));
    }

    /// How far `point` is from the nearest of the outline's lines.
    fn distance(outline: &Outline, point: Point) -> f32 {
        let from_line = |&(from, to): &(Point, Point)| {
            let (along, across) = (to - from, point - from);
            let length_squared = along.x * along.x + along.y * along.y;
            let t = ((across.x * along.x + across.y * along.y) / length_squared).clamp(0.0, 1.0);
            let Point { x, y } = point - between(from, to, t);
            (x * x + y * y).sqrt()
        };
        let distances = outline.lines.iter().map(from_line);
        distances.fold(f32::INFINITY, f32::min)
    }

    #[test]
    fn curves_are_followed_closely() {
        // Small and large, since a larger curve needs more lines.
        for scale in [0.5, 4.0, 64.0] {
            let (from, first, second, to) = ((0.0, 0.0), (0.0, 6.0), (5.0, 9.0), (10.0, 2.0));
            let place = |(x, y): (f32, f32)| Point {
                x: x * scale,
                y: -y * scale,
            };
            let (a, b, c, d) = (place(from), place(first), place(second), place(to));

            let mut quadratic = Outline::new(scale);
            quadratic.move_to(from.0, from.1);
            quadratic.quad_to(first.0, first.1, to.0, to.1);
            let mut cubic = Outline::new(scale);
            cubic.move_to(from.0, from.1);
            cubic.curve_to(first.0, first.1, second.0, second.1, to.0, to.1);

            for step in 0..=1000 {
                let t = step as f32 / 1000.0;
                let on_quadratic = between(between(a, b, t), between(b, d, t), t);
                let on_cubic = {
                    let (start, middle) = (between(a, b, t), between(b, c, t));
                    let end = between(c, d, t);
                    between(between(start, middle, t), between(middle, end, t), t)
                };
                // A little is allowed for the arithmetic of this check.
                let allowed = FLATNESS + 1e-3;
                assert!(distance(&quadratic, on_quadratic) <= allowed, "{scale} {t}");
                assert!(distance(&cubic, on_cubic) <= allowed, "{scale} {t}");
            }
            // And not with far more lines than that takes.
            assert!(quadratic.lines.len() <= 2 + (40.0 * scale.sqrt()) as usize);
            assert!(cubic.lines.len() <= 2 + (40.0 * scale.sqrt()) as usize);
        }
    }

    #[test]
    fn a_curve_of_any_size_is_a_limited_number_of_lines() {
        let mut outline = Outline::new(1.0);
        outline.move_to(0.0, 0.0);
        outline.quad_to(1e9, 1e9, 2e9, 0.0);
        outline.curve_to(1e9, -1e9, f32::INFINITY, f32::NAN, 0.0, 0.0);
        assert!(outline.lines.len() <= 2 * MAX_CURVE_LINES as usize);
        // Nothing of it can be drawn, and nothing goes wrong trying.
        let (extent, coverage) = filled(&outline);
        assert_eq!((extent.width, extent.height), (0, 0));
        assert!(coverage.is_empty());
    }
}
