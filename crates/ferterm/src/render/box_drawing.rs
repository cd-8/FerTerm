//! The characters that are drawn by rule and not from a font: the lines of
//! Box Drawing (U+2500 to U+257F) and the Block Elements (U+2580 to U+259F).
//!
//! Programs build frames, tables, bars and pictures out of these, and count
//! on each one meeting its neighbours exactly, to the left and right and
//! above and below. A font cannot promise that. Its glyphs are made for the
//! size of its own line and character, and the grid is that size rounded to
//! whole pixels, so its lines stop short of the cell's edge or run past it
//! by a part of a pixel, at most sizes. With Consolas, an upright line had a
//! gap between every two rows at each of nineteen sizes that were tried, and
//! with Cascadia Mono full blocks had a seam between them at ten. Half of
//! these characters are also missing from many fonts, and one borrowed from
//! another font fits its neighbours not at all.
//!
//! So each is drawn here to the size of the cell it is for, in whole pixels:
//! a line that leaves a cell is as thick and in the same place as the one
//! that enters the next, and two blocks side by side leave no pixel between
//! them and share none. Only the curves of the rounded corners and the
//! diagonals have pixels that are partly covered.

use std::ops::Range;

/// One of the characters drawn here: what there is to draw of it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Shape {
    /// Straight lines from the middle of the cell to its edges.
    Lines(Arms),
    /// A line through the middle of the cell, upright or level, that is cut
    /// into `count` dashes.
    Dashes {
        upright: bool,
        weight: Weight,
        count: usize,
    },
    /// A light line that turns a quarter circle: it runs from the middle of
    /// the right or the left edge to the middle of the lower or upper one.
    Arc { right: bool, down: bool },
    /// The diagonals of the cell, either or both: the one that rises to the
    /// right, and the one that falls.
    Diagonals { rising: bool, falling: bool },
    /// The rectangles of the cell that are filled, each from one line of a
    /// grid of eight by eight to another: left, top, right, bottom.
    Blocks(&'static [[usize; 4]]),
    /// All of the cell, covered by so much of 255.
    Shade(u8),
}

/// How heavy a line is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Weight {
    None,
    Light,
    Heavy,
    /// Two light lines with the width of one between them.
    Double,
}

/// The lines of a character, by the edge of the cell that each runs to from
/// the middle.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Arms {
    up: Weight,
    right: Weight,
    down: Weight,
    left: Weight,
}

impl Shape {
    /// What is drawn here for `ch`. `None` for every character that is left
    /// to the fonts.
    pub fn of(ch: char) -> Option<Shape> {
        let code = ch as usize;
        let shape = match ch {
            '\u{2504}'..='\u{250B}' => dashes(code - 0x2504, 3 + (code - 0x2504) / 4),
            '\u{254C}'..='\u{254F}' => dashes(code - 0x254C, 2),
            '\u{256D}'..='\u{2570}' => {
                let [right, down] =
                    [[true, true], [false, true], [false, false], [true, false]][code - 0x256D];
                Shape::Arc { right, down }
            }
            '\u{2571}'..='\u{2573}' => Shape::Diagonals {
                rising: ch != '\u{2572}',
                falling: ch != '\u{2571}',
            },
            '\u{2500}'..='\u{257F}' => Shape::Lines(LINES[code - 0x2500]),
            '\u{2591}'..='\u{2593}' => Shape::Shade([64, 128, 191][code - 0x2591]),
            '\u{2580}'..='\u{259F}' => Shape::Blocks(BLOCKS[code - 0x2580]),
            _ => return None,
        };
        Some(shape)
    }

    /// Appends the picture of the shape to `coverage`: a cell of `width` by
    /// `height` pixels, row by row, each byte saying how much of its pixel
    /// is covered, from 0 for none of it to 255 for all.
    ///
    /// `stroke` is how many pixels thick a light line is, which is one at
    /// least.
    pub fn draw(self, width: usize, height: usize, stroke: usize, coverage: &mut Vec<u8>) {
        let start = coverage.len();
        coverage.resize(start + width * height, 0);
        let mut cell = Cell {
            width,
            height,
            stroke: stroke.max(1),
            pixels: &mut coverage[start..],
        };
        match self {
            Shape::Lines(arms) => cell.lines(arms),
            Shape::Dashes {
                upright,
                weight,
                count,
            } => cell.dashes(upright, weight, count),
            Shape::Arc { right, down } => cell.arc(right, down),
            Shape::Diagonals { rising, falling } => cell.diagonals(rising, falling),
            Shape::Blocks(blocks) => {
                for &[left, top, right, bottom] in blocks {
                    let across = eighth(width, left)..eighth(width, right);
                    cell.fill(across, eighth(height, top)..eighth(height, bottom), 255);
                }
            }
            Shape::Shade(amount) => cell.fill(0..width, 0..height, amount),
        }
    }
}

/// The dashed line that is `nth` of a run of four in the order they have in
/// Unicode: light and level, heavy and level, light and upright, heavy and
/// upright.
fn dashes(nth: usize, count: usize) -> Shape {
    Shape::Dashes {
        upright: nth % 4 >= 2,
        weight: if nth.is_multiple_of(2) { LIGHT } else { HEAVY },
        count,
    }
}

/// How far along `extent` pixels the line is that has `eighths` eighths of
/// them before it. The lines of two cells side by side are a whole number
/// of cells apart, so what is filled up to a line in one cell and from it in
/// the next has no pixel between and none in common.
fn eighth(extent: usize, eighths: usize) -> usize {
    (extent * eighths + 4) / 8
}

/// The pixels, out of `extent` across the cell, that a line `thickness`
/// pixels thick through the middle of the cell covers. Where the middle
/// falls between two pixels, lines of every thickness lean the same way.
fn middle(extent: usize, thickness: usize) -> Range<usize> {
    let start = extent.saturating_sub(thickness) / 2;
    start..(start + thickness).min(extent)
}

/// A cell being drawn: its pixels, row by row, and the thickness of a light
/// line in it.
struct Cell<'a> {
    width: usize,
    height: usize,
    stroke: usize,
    pixels: &'a mut [u8],
}

impl Cell<'_> {
    /// Covers the pixels in the columns `across` of the rows `down` by
    /// `amount`, where they are not covered by more already. What of them
    /// is outside the cell is passed over.
    fn fill(&mut self, across: Range<usize>, down: Range<usize>, amount: u8) {
        let end = across.end.min(self.width);
        let across = across.start.min(end)..end;
        for row in down.start..down.end.min(self.height) {
            let row = row * self.width;
            for pixel in &mut self.pixels[row..][across.clone()] {
                *pixel = (*pixel).max(amount);
            }
        }
    }

    /// Fills the pixels that are `along` the direction a line runs in and
    /// `across` it: columns and rows for a level line, rows and columns for
    /// an upright one.
    fn bar(&mut self, level: bool, along: Range<usize>, across: Range<usize>) {
        if level {
            self.fill(along, across, 255);
        } else {
            self.fill(across, along, 255);
        }
    }

    /// How many pixels thick a line of `weight` is.
    fn thickness(&self, weight: Weight) -> usize {
        match weight {
            Weight::None => 0,
            Weight::Light => self.stroke,
            Weight::Heavy => 2 * self.stroke,
            Weight::Double => 3 * self.stroke,
        }
    }

    /// Draws the lines of `arms`, each from its edge of the cell to where
    /// the lines meet, which is worked out so that every corner is closed
    /// and square, and so that the two lines of a double one turn or stop
    /// as they do in print.
    fn lines(&mut self, arms: Arms) {
        // Each arm, with whether it is level, whether it runs to the far
        // edge of the cell (right or bottom) or to the near one, the arm
        // straight across from it, and the two it would cross: the one
        // toward the near edge, then the one toward the far edge.
        let Arms {
            up,
            right,
            down,
            left,
        } = arms;
        for (arm, level, far, opposite, sides) in [
            (up, false, false, down, [left, right]),
            (right, true, true, left, [up, down]),
            (down, false, true, up, [left, right]),
            (left, true, false, right, [up, down]),
        ] {
            let (length, breadth) = if level {
                (self.width, self.height)
            } else {
                (self.height, self.width)
            };
            // The arm runs between its edge of the cell and the far side
            // of `reach`, the stretch along it that the lines it meets
            // take up.
            let run = |reach: Range<usize>| {
                if far {
                    reach.start..length
                } else {
                    0..reach.end
                }
            };
            // Where a double line crosses, and the one of its two lines
            // that is nearer to this arm's edge of the cell.
            let double = middle(length, self.thickness(Weight::Double));
            let nearer = if far {
                double.end.saturating_sub(self.stroke)..double.end
            } else {
                double.start..(double.start + self.stroke).min(double.end)
            };
            let halfway = length / 2..length / 2;
            let across = middle(breadth, self.thickness(arm));
            match arm {
                Weight::None => {}
                Weight::Light | Weight::Heavy => {
                    let widest = sides[0].max(sides[1]);
                    let passes = sides == [Weight::Double; 2];
                    let reach = if passes && opposite == Weight::None {
                        // It ends on the double line that it comes up
                        // against, and leaves the gap of that line clear.
                        nearer
                    } else if widest == Weight::None {
                        halfway
                    } else {
                        middle(length, self.thickness(widest))
                    };
                    self.bar(level, run(reach), across);
                }
                Weight::Double => {
                    // Each of the two lines goes by the arm on its own
                    // side first, and by the one on the other side if
                    // there is none on its own.
                    let lines = [
                        (across.start..(across.start + self.stroke).min(across.end)),
                        (across.end.saturating_sub(self.stroke)..across.end),
                    ];
                    for (line, [beside, beyond]) in
                        lines.into_iter().zip([sides, [sides[1], sides[0]]])
                    {
                        let reach = match (beside, beyond) {
                            // The inside of a corner: it turns into the
                            // nearer line of the double one beside it.
                            (Weight::Double, _) => nearer.clone(),
                            // The outside of a corner.
                            (Weight::None, Weight::Double) => double.clone(),
                            (Weight::None, Weight::None) => halfway.clone(),
                            (Weight::None, single) | (single, _) => {
                                middle(length, self.thickness(single))
                            }
                        };
                        self.bar(level, run(reach), line);
                    }
                }
            }
        }
    }

    /// Draws a line of `weight` through the middle of the cell, upright or
    /// level, as `count` dashes with gaps of a third of a dash after each.
    /// The gaps are in the same places in every cell, so the dashes of a
    /// row of cells are evenly spaced.
    fn dashes(&mut self, upright: bool, weight: Weight, count: usize) {
        let (length, breadth) = if upright {
            (self.height, self.width)
        } else {
            (self.width, self.height)
        };
        let across = middle(breadth, self.thickness(weight));
        for dash in 0..count {
            let (start, end) = (dash * length / count, (dash + 1) * length / count);
            let gap = ((end - start) / 3).max(1);
            // A dash too short to have a gap is drawn whole, which makes
            // the line a plain one in a cell of a few pixels.
            let end = if end - start > gap { end - gap } else { end };
            self.bar(!upright, start..end, across.clone());
        }
    }

    /// Draws a light line from the middle of the right edge (`right`) or of
    /// the left one, to the middle of the bottom edge (`down`) or of the
    /// top one, turning through a quarter circle that is as wide as the
    /// cell allows. Its ends are where the ends of straight light lines
    /// are, and as thick.
    fn arc(&mut self, right: bool, down: bool) {
        let half = self.stroke as f32 / 2.0;
        // The middle of the line where it is upright, and where level.
        let upright = middle(self.width, self.stroke).start as f32 + half;
        let level = middle(self.height, self.stroke).start as f32 + half;
        let (toward_x, toward_y) = (
            if right { 1.0 } else { -1.0 },
            if down { 1.0 } else { -1.0 },
        );
        let room_across = if right {
            self.width as f32 - upright
        } else {
            upright
        };
        let room_down = if down {
            self.height as f32 - level
        } else {
            level
        };
        // Half a pixel less than there is room for, so that the pixels at
        // the edges of the cell are those of a straight line exactly.
        let radius = (room_across.min(room_down) - 0.5).max(0.0);
        // The centre of the circle that the line turns around.
        let (centre_x, centre_y) = (upright + toward_x * radius, level + toward_y * radius);
        for row in 0..self.height {
            for column in 0..self.width {
                let (x, y) = (column as f32 + 0.5, row as f32 + 0.5);
                // How far the pixel is past the centre, toward the edges
                // that the line runs to.
                let (past_x, past_y) = ((x - centre_x) * toward_x, (y - centre_y) * toward_y);
                let from_level = (y - level).abs();
                let from_upright = (x - upright).abs();
                let distance = match (past_x >= 0.0, past_y >= 0.0) {
                    // Beside the curve.
                    (false, false) => (past_x.hypot(past_y) - radius).abs(),
                    // Beside one of the straight ends.
                    (true, false) => from_level,
                    (false, true) => from_upright,
                    // Inside the corner, where the ends of the curve are
                    // the nearest of the line.
                    (true, true) => past_x.hypot(from_level).min(past_y.hypot(from_upright)),
                };
                self.cover(column, row, half - distance);
            }
        }
    }

    /// Draws light lines from corner to corner of the cell: the one that
    /// rises to the right, the one that falls, or both.
    fn diagonals(&mut self, rising: bool, falling: bool) {
        let half = self.stroke as f32 / 2.0;
        let (width, height) = (self.width as f32, self.height as f32);
        let length = width.hypot(height);
        for row in 0..self.height {
            for column in 0..self.width {
                let (x, y) = (column as f32 + 0.5, row as f32 + 0.5);
                // How far the pixel is from the line through two corners.
                let from_falling = (height * x - width * y).abs() / length;
                let from_rising = (height * x + width * y - width * height).abs() / length;
                if falling {
                    self.cover(column, row, half - from_falling);
                }
                if rising {
                    self.cover(column, row, half - from_rising);
                }
            }
        }
    }

    /// Covers one pixel by as much as a line has of it whose edge is
    /// `inside` pixels beyond the middle of the pixel: all of it from half
    /// a pixel on, none of it from half a pixel short.
    fn cover(&mut self, column: usize, row: usize, inside: f32) {
        let amount = ((inside + 0.5).clamp(0.0, 1.0) * 255.0).round() as u8;
        let pixel = &mut self.pixels[row * self.width + column];
        *pixel = (*pixel).max(amount);
    }
}

const NONE: Weight = Weight::None;
const LIGHT: Weight = Weight::Light;
const HEAVY: Weight = Weight::Heavy;
const DOUBLE: Weight = Weight::Double;

/// The lines of a character that go up, right, down and left.
const fn arms(up: Weight, right: Weight, down: Weight, left: Weight) -> Arms {
    Arms {
        up,
        right,
        down,
        left,
    }
}

/// The lines of each character from U+2500 to U+257F, in that order. Those
/// that are not straight lines to the middle, which `Shape::of` tells apart
/// before it looks here, have none.
#[rustfmt::skip]
const LINES: [Arms; 128] = {
    const N: Weight = NONE;
    const L: Weight = LIGHT;
    const H: Weight = HEAVY;
    const D: Weight = DOUBLE;
    const DASHED: Arms = arms(N, N, N, N);
    const CURVED: Arms = arms(N, N, N, N);
    [
        // U+2500: plain lines, then dashed ones.
        arms(N, L, N, L), arms(N, H, N, H), arms(L, N, L, N), arms(H, N, H, N),
        DASHED, DASHED, DASHED, DASHED, DASHED, DASHED, DASHED, DASHED,
        // U+250C: corners.
        arms(N, L, L, N), arms(N, H, L, N), arms(N, L, H, N), arms(N, H, H, N),
        arms(N, N, L, L), arms(N, N, L, H), arms(N, N, H, L), arms(N, N, H, H),
        arms(L, L, N, N), arms(L, H, N, N), arms(H, L, N, N), arms(H, H, N, N),
        arms(L, N, N, L), arms(L, N, N, H), arms(H, N, N, L), arms(H, N, N, H),
        // U+251C: an upright line with one to the right.
        arms(L, L, L, N), arms(L, H, L, N), arms(H, L, L, N), arms(L, L, H, N),
        arms(H, L, H, N), arms(H, H, L, N), arms(L, H, H, N), arms(H, H, H, N),
        // U+2524: an upright line with one to the left.
        arms(L, N, L, L), arms(L, N, L, H), arms(H, N, L, L), arms(L, N, H, L),
        arms(H, N, H, L), arms(H, N, L, H), arms(L, N, H, H), arms(H, N, H, H),
        // U+252C: a level line with one down.
        arms(N, L, L, L), arms(N, L, L, H), arms(N, H, L, L), arms(N, H, L, H),
        arms(N, L, H, L), arms(N, L, H, H), arms(N, H, H, L), arms(N, H, H, H),
        // U+2534: a level line with one up.
        arms(L, L, N, L), arms(L, L, N, H), arms(L, H, N, L), arms(L, H, N, H),
        arms(H, L, N, L), arms(H, L, N, H), arms(H, H, N, L), arms(H, H, N, H),
        // U+253C: crosses.
        arms(L, L, L, L), arms(L, L, L, H), arms(L, H, L, L), arms(L, H, L, H),
        arms(H, L, L, L), arms(L, L, H, L), arms(H, L, H, L), arms(H, L, L, H),
        arms(H, H, L, L), arms(L, L, H, H), arms(L, H, H, L), arms(H, H, L, H),
        arms(L, H, H, H), arms(H, L, H, H), arms(H, H, H, L), arms(H, H, H, H),
        // U+254C: more dashed lines.
        DASHED, DASHED, DASHED, DASHED,
        // U+2550: double lines, and their corners.
        arms(N, D, N, D), arms(D, N, D, N),
        arms(N, D, L, N), arms(N, L, D, N), arms(N, D, D, N),
        arms(N, N, L, D), arms(N, N, D, L), arms(N, N, D, D),
        arms(L, D, N, N), arms(D, L, N, N), arms(D, D, N, N),
        arms(L, N, N, D), arms(D, N, N, L), arms(D, N, N, D),
        // U+255E: double lines that meet others.
        arms(L, D, L, N), arms(D, L, D, N), arms(D, D, D, N),
        arms(L, N, L, D), arms(D, N, D, L), arms(D, N, D, D),
        arms(N, D, L, D), arms(N, L, D, L), arms(N, D, D, D),
        arms(L, D, N, D), arms(D, L, N, L), arms(D, D, N, D),
        arms(L, D, L, D), arms(D, L, D, L), arms(D, D, D, D),
        // U+256D: rounded corners and diagonals.
        CURVED, CURVED, CURVED, CURVED, CURVED, CURVED, CURVED,
        // U+2574: lines that end in the middle.
        arms(N, N, N, L), arms(L, N, N, N), arms(N, L, N, N), arms(N, N, L, N),
        arms(N, N, N, H), arms(H, N, N, N), arms(N, H, N, N), arms(N, N, H, N),
        arms(N, H, N, L), arms(L, N, H, N), arms(N, L, N, H), arms(H, N, L, N),
    ]
};

/// What is filled of each character from U+2580 to U+259F, in that order,
/// as rectangles on a grid of eight by eight. The three shades, which
/// `Shape::of` tells apart before it looks here, have none.
#[rustfmt::skip]
const BLOCKS: [&[[usize; 4]]; 32] = {
    const UPPER_LEFT: [usize; 4] = [0, 0, 4, 4];
    const UPPER_RIGHT: [usize; 4] = [4, 0, 8, 4];
    const LOWER_LEFT: [usize; 4] = [0, 4, 4, 8];
    const LOWER_RIGHT: [usize; 4] = [4, 4, 8, 8];
    [
        // U+2580: the upper half, then what is filled from the bottom up.
        &[[0, 0, 8, 4]],
        &[[0, 7, 8, 8]], &[[0, 6, 8, 8]], &[[0, 5, 8, 8]], &[[0, 4, 8, 8]],
        &[[0, 3, 8, 8]], &[[0, 2, 8, 8]], &[[0, 1, 8, 8]], &[[0, 0, 8, 8]],
        // U+2589: what is filled from the left, and the right half.
        &[[0, 0, 7, 8]], &[[0, 0, 6, 8]], &[[0, 0, 5, 8]], &[[0, 0, 4, 8]],
        &[[0, 0, 3, 8]], &[[0, 0, 2, 8]], &[[0, 0, 1, 8]], &[[4, 0, 8, 8]],
        // U+2591: shades, then an eighth along the top and along the right.
        &[], &[], &[],
        &[[0, 0, 8, 1]], &[[7, 0, 8, 8]],
        // U+2596: quarters.
        &[LOWER_LEFT], &[LOWER_RIGHT], &[UPPER_LEFT],
        &[UPPER_LEFT, LOWER_LEFT, LOWER_RIGHT], &[UPPER_LEFT, LOWER_RIGHT],
        &[UPPER_LEFT, UPPER_RIGHT, LOWER_LEFT], &[UPPER_LEFT, UPPER_RIGHT, LOWER_RIGHT],
        &[UPPER_RIGHT], &[UPPER_RIGHT, LOWER_LEFT],
        &[UPPER_RIGHT, LOWER_LEFT, LOWER_RIGHT],
    ]
};

#[cfg(test)]
mod tests {
    use super::*;

    /// Cells of the sizes that fonts give, and of sizes too small to hold
    /// what is drawn in them, each with the thickness of a light line.
    const CELLS: [(usize, usize, usize); 12] = [
        (9, 19, 1),
        (7, 14, 1),
        (8, 16, 1),
        (10, 21, 1),
        (15, 33, 2),
        (16, 33, 2),
        (22, 47, 3),
        (141, 300, 16),
        (1, 1, 1),
        (2, 3, 1),
        (3, 2, 2),
        (5, 4, 3),
    ];

    /// The picture of `ch` in a cell of `width` by `height` pixels.
    fn drawn(ch: char, (width, height, stroke): (usize, usize, usize)) -> Vec<u8> {
        let shape = Shape::of(ch).unwrap_or_else(|| panic!("{ch:?} is not drawn here"));
        let mut coverage = Vec::new();
        shape.draw(width, height, stroke, &mut coverage);
        assert_eq!(coverage.len(), width * height, "{ch:?}");
        coverage
    }

    /// The pixels of a picture along one edge of its cell: `'u'` for the
    /// top row, `'d'` for the bottom one, `'l'` and `'r'` for the columns
    /// at the left and the right.
    fn edge(picture: &[u8], (width, height, _): (usize, usize, usize), side: char) -> Vec<u8> {
        let column = |x: usize| picture.iter().skip(x).step_by(width).copied().collect();
        match side {
            'u' => picture[..width].to_vec(),
            'd' => picture[(height - 1) * width..].to_vec(),
            'l' => column(0),
            _ => column(width - 1),
        }
    }

    /// Every character of the two blocks.
    fn all() -> impl Iterator<Item = char> {
        '\u{2500}'..='\u{259F}'
    }

    /// The cells with room for a double line and a pixel free on either
    /// side of it, as those that fonts give have. In a smaller one a line
    /// may fill the cell from edge to edge, and so touch edges that it does
    /// not run to.
    fn cells_with_room() -> impl Iterator<Item = (usize, usize, usize)> {
        let room = |cell: &(usize, usize, usize)| cell.0.min(cell.1) >= 3 * cell.2 + 2;
        CELLS.into_iter().filter(room)
    }

    #[test]
    fn the_two_blocks_are_drawn_and_nothing_else_is() {
        assert!(all().all(|ch| Shape::of(ch).is_some()));
        for ch in ['\u{24FF}', '\u{25A0}', 'A', ' ', '\u{2800}', '\u{E0B0}'] {
            assert_eq!(Shape::of(ch), None, "{ch:?}");
        }
    }

    #[test]
    fn a_picture_is_as_large_as_its_cell_whatever_the_size() {
        for cell in CELLS {
            for ch in all() {
                let picture = drawn(ch, cell);
                // Every one of them has ink but in a cell of a pixel or two,
                // where a dash or an eighth may come to nothing.
                if cell.0 >= 8 && cell.1 >= 8 {
                    assert!(picture.iter().any(|&amount| amount > 0), "{ch:?} {cell:?}");
                }
            }
        }
    }

    #[test]
    fn a_picture_goes_after_what_is_there_and_leaves_it_alone() {
        let mut coverage = vec![7; 5];
        Shape::of('\u{2588}').unwrap().draw(3, 2, 1, &mut coverage);
        assert_eq!(coverage, [7, 7, 7, 7, 7, 255, 255, 255, 255, 255, 255]);
    }

    /// The arms of the characters that are straight lines to the middle.
    fn lined() -> impl Iterator<Item = (char, Arms)> {
        all().filter_map(|ch| match Shape::of(ch) {
            Some(Shape::Lines(arms)) => Some((ch, arms)),
            _ => None,
        })
    }

    #[test]
    fn a_line_leaves_its_cell_where_the_next_one_enters_it() {
        for cell in cells_with_room() {
            // What a line of each weight looks like where it crosses the
            // edge of a cell, going by the plain lines.
            let level = |ch| edge(&drawn(ch, cell), cell, 'r');
            let upright = |ch| edge(&drawn(ch, cell), cell, 'd');
            let blank = |length: usize| vec![0; length];
            let crossing = |weight: Weight, is_level: bool| match (weight, is_level) {
                (Weight::None, true) => blank(cell.1),
                (Weight::None, false) => blank(cell.0),
                (Weight::Light, true) => level('\u{2500}'),
                (Weight::Light, false) => upright('\u{2502}'),
                (Weight::Heavy, true) => level('\u{2501}'),
                (Weight::Heavy, false) => upright('\u{2503}'),
                (Weight::Double, true) => level('\u{2550}'),
                (Weight::Double, false) => upright('\u{2551}'),
            };
            for (ch, arms) in lined() {
                let picture = drawn(ch, cell);
                for (side, weight, is_level) in [
                    ('u', arms.up, false),
                    ('r', arms.right, true),
                    ('d', arms.down, false),
                    ('l', arms.left, true),
                ] {
                    assert_eq!(
                        edge(&picture, cell, side),
                        crossing(weight, is_level),
                        "{ch:?} at its edge {side:?} in {cell:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn a_plain_line_is_the_same_all_along() {
        for cell in CELLS {
            let (width, height, _) = cell;
            for ch in ['\u{2500}', '\u{2501}', '\u{2550}'] {
                let picture = drawn(ch, cell);
                let first: Vec<u8> = picture.iter().step_by(width).copied().collect();
                for x in 0..width {
                    let column: Vec<u8> = picture.iter().skip(x).step_by(width).copied().collect();
                    assert_eq!(column, first, "{ch:?} in {cell:?}");
                }
            }
            for ch in ['\u{2502}', '\u{2503}', '\u{2551}'] {
                let picture = drawn(ch, cell);
                for y in 0..height {
                    assert_eq!(picture[y * width..][..width], picture[..width], "{ch:?}");
                }
            }
        }
    }

    #[test]
    fn lines_are_as_thick_as_their_weight_says() {
        let cell = (15, 33, 2);
        let thick = |ch| {
            let across = edge(&drawn(ch, cell), cell, 'u');
            across.iter().filter(|&&amount| amount == 255).count()
        };
        assert_eq!(thick('\u{2502}'), 2);
        assert_eq!(thick('\u{2503}'), 4);
        // Two light lines, with room for one between them.
        assert_eq!(thick('\u{2551}'), 4);
        let double = edge(&drawn('\u{2551}', cell), cell, 'u');
        let inked: Vec<usize> = (0..15).filter(|&x| double[x] == 255).collect();
        assert_eq!(inked, [4, 5, 8, 9]);
    }

    #[test]
    fn a_rounded_corner_ends_as_a_straight_light_line_does() {
        for cell in cells_with_room() {
            let level = edge(&drawn('\u{2500}', cell), cell, 'r');
            let upright = edge(&drawn('\u{2502}', cell), cell, 'd');
            for (ch, sides) in [
                ('\u{256D}', ['r', 'd']),
                ('\u{256E}', ['l', 'd']),
                ('\u{256F}', ['l', 'u']),
                ('\u{2570}', ['r', 'u']),
            ] {
                let picture = drawn(ch, cell);
                for side in ['u', 'r', 'd', 'l'] {
                    let expected = match side {
                        side if !sides.contains(&side) => vec![0; edge(&picture, cell, side).len()],
                        'l' | 'r' => level.clone(),
                        _ => upright.clone(),
                    };
                    assert_eq!(
                        edge(&picture, cell, side),
                        expected,
                        "{ch:?} at its edge {side:?} in {cell:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn a_rounded_corner_is_one_unbroken_line() {
        // Followed from the right edge, the line has ink in every column
        // until it has turned downwards, and in every row from there on.
        let cell = (9, 19, 1);
        let picture = drawn('\u{256D}', cell);
        let inked = |x: usize, y: usize| picture[y * 9 + x] >= 64;
        for x in 4..9 {
            assert!((0..19).any(|y| inked(x, y)), "column {x} is blank");
        }
        for y in 9..19 {
            assert!((0..9).any(|x| inked(x, y)), "row {y} is blank");
        }
        // And none where the line does not go: above it and to its left.
        assert!((0..9).all(|x| (0..8).all(|y| !inked(x, y))));
        assert!((0..19).all(|y| (0..3).all(|x| !inked(x, y))));
    }

    #[test]
    fn the_inside_of_a_double_corner_is_left_open() {
        // In a cell of 15 by 33 the two lines are at columns 4 to 5 and 8
        // to 9, and at rows 13 to 14 and 17 to 18.
        let cell = (15, 33, 2);
        let picture = drawn('\u{2554}', cell);
        let at = |x: usize, y: usize| picture[y * 15 + x];
        // The outer line turns at the far corner, the inner one inside it.
        assert_eq!((at(4, 13), at(14, 13), at(4, 32)), (255, 255, 255));
        assert_eq!((at(8, 17), at(14, 17), at(8, 32)), (255, 255, 255));
        // Between them the gap turns the corner too.
        assert_eq!((at(6, 15), at(14, 15), at(6, 32)), (0, 0, 0));
        // Nothing is drawn beyond the corner.
        assert_eq!((at(3, 13), at(4, 12), at(0, 0)), (0, 0, 0));
    }

    #[test]
    fn a_single_line_stops_at_a_double_one_or_passes_through_it() {
        let cell = (15, 33, 2);
        let at = |ch, x: usize, y: usize| drawn(ch, cell)[y * 15 + x];
        // Hanging from a double line, it leaves the gap of that line open.
        assert_eq!((at('\u{2564}', 7, 15), at('\u{2564}', 7, 17)), (0, 255));
        // Crossing one, it shows in the gap.
        assert_eq!(at('\u{256A}', 7, 15), 255);
        // And a double line that hangs from a single one is closed by it.
        assert_eq!((at('\u{2565}', 6, 15), at('\u{2565}', 6, 17)), (255, 0));
    }

    #[test]
    fn a_dashed_line_has_its_dashes_and_its_gaps() {
        let cell = (16, 33, 2);
        for (ch, count) in [('\u{254C}', 2), ('\u{2504}', 3), ('\u{2508}', 4)] {
            let picture = drawn(ch, cell);
            let row = &picture[16 * 16..][..16];
            let dashes = row.chunk_by(|a, b| a == b).filter(|run| run[0] == 255);
            assert_eq!(dashes.count(), count, "{ch:?}: {row:?}");
            // The last pixel is a gap, so the next cell's first dash is
            // apart from this one's last.
            assert_eq!((row[0], row[15]), (255, 0), "{ch:?}");
        }
        let upright = drawn('\u{2506}', cell);
        let column: Vec<u8> = upright.iter().skip(7).step_by(16).copied().collect();
        let dashes = column.chunk_by(|a, b| a == b).filter(|run| run[0] == 255);
        assert_eq!(dashes.count(), 3);
    }

    #[test]
    fn diagonals_run_from_corner_to_corner() {
        let cell = (9, 19, 1);
        let rising = drawn('\u{2571}', cell);
        let falling = drawn('\u{2572}', cell);
        let cross = drawn('\u{2573}', cell);
        let at = |picture: &[u8], x: usize, y: usize| picture[y * 9 + x];
        assert!(at(&rising, 8, 0) > 0 && at(&rising, 0, 18) > 0);
        assert_eq!((at(&rising, 0, 0), at(&rising, 8, 18)), (0, 0));
        assert!(at(&falling, 0, 0) > 0 && at(&falling, 8, 18) > 0);
        assert_eq!((at(&falling, 8, 0), at(&falling, 0, 18)), (0, 0));
        // The cross is the one laid over the other.
        let both: Vec<u8> = rising
            .iter()
            .zip(&falling)
            .map(|(a, b)| *a.max(b))
            .collect();
        assert_eq!(cross, both);
    }

    /// The pictures of `parts` laid over each other in one cell.
    fn together(parts: &[char], cell: (usize, usize, usize)) -> Vec<u32> {
        let mut sum = vec![0_u32; cell.0 * cell.1];
        for &part in parts {
            for (total, amount) in sum.iter_mut().zip(drawn(part, cell)) {
                *total += u32::from(amount);
            }
        }
        sum
    }

    #[test]
    fn blocks_fill_their_part_of_the_cell_and_no_more() {
        for cell in CELLS {
            let full = together(&['\u{2588}'], cell);
            assert!(full.iter().all(|&amount| amount == 255), "{cell:?}");
            // Parts that make up the whole cover every pixel once.
            for parts in [
                &['\u{2580}', '\u{2584}'][..],
                &['\u{258C}', '\u{2590}'],
                &['\u{2596}', '\u{2597}', '\u{2598}', '\u{259D}'],
                &['\u{2599}', '\u{259D}'],
                &['\u{259A}', '\u{259E}'],
                &['\u{259B}', '\u{2597}'],
                &['\u{259C}', '\u{2596}'],
                &['\u{259F}', '\u{2598}'],
            ] {
                assert_eq!(together(parts, cell), full, "{parts:?} in {cell:?}");
            }
        }
    }

    #[test]
    fn eighths_grow_by_steps_from_nothing_to_the_whole_cell() {
        let ink = |ch, cell| {
            drawn(ch, cell)
                .iter()
                .filter(|&&amount| amount == 255)
                .count()
        };
        for cell in [(9, 19, 1), (8, 16, 1), (15, 33, 2)] {
            let from_below: Vec<usize> =
                ('\u{2581}'..='\u{2588}').map(|ch| ink(ch, cell)).collect();
            assert!(from_below.is_sorted_by(|a, b| a < b), "{from_below:?}");
            let from_left: Vec<usize> = ('\u{2589}'..='\u{258F}').map(|ch| ink(ch, cell)).collect();
            assert!(from_left.is_sorted_by(|a, b| a > b), "{from_left:?}");
            // An eighth of a cell 16 pixels high is two rows of it.
            if cell.1 == 16 {
                assert_eq!(from_below, [16, 32, 48, 64, 80, 96, 112, 128]);
            }
            // The eighths along the top and the right are where the ones
            // along the bottom and the left are not.
            let top = drawn('\u{2594}', cell);
            let right = drawn('\u{2595}', cell);
            assert!(top[..cell.0].iter().all(|&amount| amount == 255));
            assert!(
                right
                    .iter()
                    .skip(cell.0 - 1)
                    .step_by(cell.0)
                    .all(|&amount| amount == 255)
            );
        }
    }

    #[test]
    fn shades_cover_every_pixel_alike_and_each_more_than_the_last() {
        let cell = (9, 19, 1);
        let shades: Vec<Vec<u8>> = ('\u{2591}'..='\u{2593}')
            .map(|ch| drawn(ch, cell))
            .collect();
        for shade in &shades {
            assert!(shade.iter().all(|&amount| amount == shade[0]));
        }
        assert!(0 < shades[0][0] && shades[0][0] < shades[1][0]);
        assert!(shades[1][0] < shades[2][0] && shades[2][0] < 255);
    }
}
