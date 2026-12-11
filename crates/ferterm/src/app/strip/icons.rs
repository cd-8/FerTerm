//! The icons of the strip's buttons, drawn from straight lines of whole
//! pixels so that they are sharp at every scale.

use crate::render::{Canvas, Rgb};

/// What a button of the strip shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    /// A line.
    Minimize,
    /// A square.
    Maximize,
    /// A square in front of another: what the maximise button shows on a
    /// window that is maximised.
    Restore,
    /// A cross.
    Close,
    /// A plus sign: what the button that opens a new tab shows.
    Plus,
    /// A chevron that points down: what the button that lists the profiles
    /// shows.
    Profiles,
    /// A drawing pin standing upright: what a pinned tab shows in place of
    /// the cross that closes it.
    Pin,
    /// A cog: what the button for the settings shows.
    Settings,
}

/// Draws `icon` in `color` in the square of `size` pixels whose top-left
/// corner is at (left, top), with lines `stroke` pixels thick. Nothing
/// outside that square is touched, and nothing inside it but the lines.
pub fn draw(
    canvas: &mut Canvas<'_>,
    icon: Icon,
    left: i32,
    top: i32,
    size: u32,
    stroke: u32,
    color: Rgb,
) {
    if size == 0 {
        return;
    }
    // A line as thick as the icon is wide would be a blot, not a line.
    let stroke = stroke.clamp(1, (size / 4).max(1));
    // A rectangle given by where it starts in the icon's square.
    let mut fill = |x: u32, y: u32, width: u32, height: u32| {
        let x = left.saturating_add_unsigned(x);
        let y = top.saturating_add_unsigned(y);
        canvas.fill(x, y, width, height, color);
    };
    let mut outline = |x: u32, y: u32, side: u32| {
        fill(x, y, side, stroke);
        fill(x, y + side - stroke, side, stroke);
        fill(x, y, stroke, side);
        fill(x + side - stroke, y, stroke, side);
    };
    match icon {
        Icon::Minimize => fill(0, (size - stroke) / 2, size, stroke),
        Icon::Maximize => outline(0, 0, size),
        Icon::Restore => {
            // How far the square behind is up and to the right of the one in
            // front, which is as much smaller than the icon.
            let shift = (size / 5).max(2 * stroke).min(size - stroke);
            let side = size - shift;
            outline(0, shift, side);
            // Of the square behind, what the one in front does not cover:
            // its top and right sides, and the ends of the other two.
            fill(shift, 0, side, stroke);
            fill(size - stroke, 0, stroke, side);
            fill(shift, 0, stroke, shift);
            fill(side, side - stroke, shift, stroke);
        }
        Icon::Close => {
            // A diagonal is a step of one pixel down for every pixel across.
            // Its steps are longer than the other lines are thick, or it
            // would look thinner than they do; and they are an odd number
            // of pixels, so that the cross is the same from every side.
            let reach = stroke - 1;
            for row in 0..size {
                let start = row.saturating_sub(reach);
                let end = (row + reach + 1).min(size);
                fill(start, row, end - start, 1);
                fill(size - end, row, end - start, 1);
            }
        }
        Icon::Plus => {
            // Its two lines cross in their middle, which a square has only
            // if what is left of its side beside a line is an even number of
            // pixels. Where it is not, the sign is a pixel smaller.
            let side = size - (size - stroke) % 2;
            let middle = (side - stroke) / 2;
            fill(middle, 0, stroke, side);
            fill(0, middle, side, stroke);
        }
        Icon::Profiles => {
            // Two diagonals that come together in the middle of the icon's
            // width, half as tall as it is wide and in the middle of its
            // height. They are made as the lines of the cross are.
            let reach = stroke - 1;
            let height = (size / 2).max(1);
            let top = (size - height) / 2;
            for row in 0..height {
                let start = row.saturating_sub(reach);
                let end = (row + reach + 1).min(size);
                fill(start, top + row, end - start, 1);
                fill(size - end, top + row, end - start, 1);
            }
        }
        Icon::Pin => {
            // A drawing pin standing upright: a cap, a body under it, the
            // plate that the body sits on, and the needle below that. The
            // parts are as wide as the stroke, or two pixels more at a time,
            // so that all of them can be centred on the needle.
            let side = size - (size - stroke) % 2;
            let width = |wanted: u32| {
                let wide = wanted.clamp(stroke, side);
                wide - (wide - stroke) % 2
            };
            let centred = |part: u32| (side - part) / 2;
            let plate = (side * 5 / 9).min(side - stroke);
            let cap = ((side + 2) / 5).max(stroke).min(plate);
            let (cap_width, body_width) = (width(side * 5 / 9), width(side / 3));
            fill(centred(cap_width), 0, cap_width, cap);
            fill(centred(body_width), cap, body_width, plate - cap);
            fill(0, plate, side, stroke);
            fill(
                centred(stroke),
                plate + stroke,
                stroke,
                side - plate - stroke,
            );
        }
        Icon::Settings => cog(size, stroke, &mut fill),
    }
}

/// Draws a cog in a square of `size` pixels through `fill`, which paints a
/// rectangle given as where it starts in the square and how wide and tall it
/// is: a ring `stroke` pixels thick with eight teeth around it, four along
/// the sides of the square and four along its diagonals.
///
/// Every pixel is either in the cog or not by where its middle is, and the
/// cog is as even on every side as the pixels allow: the same turned a
/// quarter and held up to a mirror.
fn cog(size: u32, stroke: u32, fill: &mut impl FnMut(u32, u32, u32, u32)) {
    let middle = f64::from(size) / 2.0;
    // The ring is a little less than the square is wide, and the teeth
    // reach the edge of the square.
    let ring = middle * COG_RING;
    let hole = (ring - f64::from(stroke)).max(0.0);
    // Half the width of a tooth.
    let tooth = (f64::from(stroke) * COG_TOOTH).max(0.75);
    for row in 0..size {
        let mut start = None;
        for col in 0..=size {
            let inked = col < size && {
                let across = (f64::from(col) + 0.5 - middle).abs();
                let down = (f64::from(row) + 0.5 - middle).abs();
                let reach = across.hypot(down);
                let in_ring = reach <= ring && reach >= hole;
                let in_tooth = reach > ring - 1.0
                    && reach <= middle
                    && (across <= tooth
                        || down <= tooth
                        || (across - down).abs() <= tooth * std::f64::consts::SQRT_2);
                in_ring || in_tooth
            };
            // A run of inked pixels is filled in one go.
            match (inked, start) {
                (true, None) => start = Some(col),
                (false, Some(from)) => {
                    fill(from, row, col - from, 1);
                    start = None;
                }
                _ => {}
            }
        }
    }
}

/// How far out the ring of the cog reaches and how wide its teeth are, as a
/// part of the half of its square and of the stroke.
const COG_RING: f64 = 0.72;
const COG_TOOTH: f64 = 0.75;

#[cfg(test)]
mod tests {
    use super::*;

    /// A colour that nothing draws, so a pixel holding it was not painted.
    const BLANK: u32 = 0x00FE_01FD;
    const INK: Rgb = Rgb(1, 2, 3);

    /// The icon drawn two pixels into a canvas of four more than `size`
    /// each way, a character to a pixel.
    fn picture(icon: Icon, size: u32, stroke: u32) -> Vec<String> {
        let side = size + 4;
        let mut pixels = vec![BLANK; (side * side) as usize];
        let mut canvas = Canvas::new(&mut pixels, side, side);
        draw(&mut canvas, icon, 2, 2, size, stroke, INK);
        let row = |row: &[u32]| -> String {
            let pixel = |&pixel: &u32| if pixel == BLANK { '.' } else { '#' };
            row.iter().map(pixel).collect()
        };
        pixels.chunks(side as usize).map(row).collect()
    }

    /// The same without the two pixels around the icon, which must be blank.
    fn icon(icon: Icon, size: u32, stroke: u32) -> Vec<String> {
        let rows = picture(icon, size, stroke);
        let side = rows.len();
        let blank = ".".repeat(side);
        for row in rows[..2].iter().chain(&rows[side - 2..]) {
            assert_eq!(*row, blank, "{icon:?} at {size} leaves its square");
        }
        let inside = |row: &String| {
            let (left, right) = (&row[..2], &row[side - 2..]);
            assert_eq!((left, right), ("..", ".."), "{icon:?} at {size}");
            row[2..side - 2].to_owned()
        };
        rows[2..side - 2].iter().map(inside).collect()
    }

    #[test]
    fn the_icons_at_their_plain_size() {
        assert_eq!(
            icon(Icon::Minimize, 10, 1),
            [
                "..........",
                "..........",
                "..........",
                "..........",
                "##########",
                "..........",
                "..........",
                "..........",
                "..........",
                "..........",
            ]
        );
        assert_eq!(
            icon(Icon::Maximize, 10, 1),
            [
                "##########",
                "#........#",
                "#........#",
                "#........#",
                "#........#",
                "#........#",
                "#........#",
                "#........#",
                "#........#",
                "##########",
            ]
        );
        assert_eq!(
            icon(Icon::Restore, 10, 1),
            [
                "..########",
                "..#......#",
                "########.#",
                "#......#.#",
                "#......#.#",
                "#......#.#",
                "#......#.#",
                "#......###",
                "#......#..",
                "########..",
            ]
        );
        assert_eq!(
            icon(Icon::Close, 10, 1),
            [
                "#........#",
                ".#......#.",
                "..#....#..",
                "...#..#...",
                "....##....",
                "....##....",
                "...#..#...",
                "..#....#..",
                ".#......#.",
                "#........#",
            ]
        );
    }

    #[test]
    fn the_plus_has_four_arms_of_one_length() {
        assert_eq!(
            icon(Icon::Plus, 10, 1),
            [
                "....#.....",
                "....#.....",
                "....#.....",
                "....#.....",
                "#########.",
                "....#.....",
                "....#.....",
                "....#.....",
                "....#.....",
                "..........",
            ]
        );
        // At every size it is the same from every side, in a square that is
        // the icon's or a pixel smaller.
        for (size, stroke) in [(9, 1), (10, 1), (13, 1), (15, 2), (20, 2), (25, 3), (30, 3)] {
            let rows = icon(Icon::Plus, size, stroke);
            let last = size as usize - 1;
            let side = if rows[last].contains('#') {
                last + 1
            } else {
                last
            };
            let sign: Vec<&str> = rows[..side].iter().map(|row| &row[..side]).collect();
            let upside_down: Vec<&str> = sign.iter().rev().copied().collect();
            let mirrored: Vec<String> =
                sign.iter().map(|row| row.chars().rev().collect()).collect();
            assert_eq!(sign, upside_down, "at {size}");
            assert_eq!(sign, mirrored, "at {size}");
            // Its lines are as thick as asked, and reach its edges.
            let across = rows.iter().filter(|row| row.starts_with('#')).count();
            assert_eq!(across, stroke as usize, "at {size}");
            assert!(rows[0].contains('#') && rows[side - 1].contains('#'));
        }
    }

    #[test]
    fn the_profiles_icon_is_a_chevron_that_points_down() {
        assert_eq!(
            icon(Icon::Profiles, 10, 1),
            [
                "..........",
                "..........",
                "#........#",
                ".#......#.",
                "..#....#..",
                "...#..#...",
                "....##....",
                "..........",
                "..........",
                "..........",
            ]
        );
        assert_eq!(
            icon(Icon::Profiles, 14, 2),
            [
                "..............",
                "..............",
                "..............",
                "##..........##",
                "###........###",
                ".###......###.",
                "..###....###..",
                "...###..###...",
                "....######....",
                ".....####.....",
                "..............",
                "..............",
                "..............",
                "..............",
            ]
        );
        // It is the same from the left and the right, at every size.
        for (size, stroke) in [(9, 1), (10, 1), (13, 1), (14, 2), (15, 2), (20, 2), (25, 3)] {
            let rows = icon(Icon::Profiles, size, stroke);
            let mirrored: Vec<String> =
                rows.iter().map(|row| row.chars().rev().collect()).collect();
            assert_eq!(rows, mirrored, "at {size}");
        }
    }

    #[test]
    fn the_pin_is_a_cap_over_a_body_on_a_plate_with_a_needle_below() {
        assert_eq!(
            icon(Icon::Pin, 10, 1),
            [
                "..#####...",
                "..#####...",
                "...###....",
                "...###....",
                "...###....",
                "#########.",
                "....#.....",
                "....#.....",
                "....#.....",
                "..........",
            ]
        );
        assert_eq!(
            icon(Icon::Pin, 14, 2),
            [
                "....######....",
                "....######....",
                "....######....",
                ".....####.....",
                ".....####.....",
                ".....####.....",
                ".....####.....",
                "##############",
                "##############",
                "......##......",
                "......##......",
                "......##......",
                "......##......",
                "......##......",
            ]
        );
        // It is the same from the left and the right, at every size, and
        // is one piece: no row of it is empty between its first and last.
        for (size, stroke) in [
            (5, 1),
            (9, 1),
            (10, 1),
            (13, 1),
            (14, 2),
            (15, 2),
            (20, 2),
            (25, 3),
            (30, 3),
        ] {
            let rows = icon(Icon::Pin, size, stroke);
            let side = size as usize - usize::from(!rows[size as usize - 1].contains('#'));
            let cut = |row: &String| row[..side].to_owned();
            let pin: Vec<String> = rows[..side].iter().map(cut).collect();
            let turned: Vec<String> = pin.iter().map(|row| row.chars().rev().collect()).collect();
            assert_eq!(pin, turned, "at {size}");
            assert!(pin.iter().all(|row| row.contains('#')), "at {size}");
            // The plate reaches both sides, and the needle the bottom.
            assert!(pin.contains(&"#".repeat(side)), "at {size}");
        }
    }

    #[test]
    fn the_cog_is_a_ring_with_eight_teeth() {
        assert_eq!(
            icon(Icon::Settings, 10, 1),
            [
                "....##....",
                ".##.##.##.",
                ".###..###.",
                "..#....#..",
                "##......##",
                "##......##",
                "..#....#..",
                ".###..###.",
                ".##.##.##.",
                "....##....",
            ]
        );
        assert_eq!(
            icon(Icon::Settings, 14, 2),
            [
                ".....####.....",
                "...#.####.#...",
                "..##########..",
                ".############.",
                "..###....###..",
                "####......####",
                "####......####",
                "####......####",
                "####......####",
                "..###....###..",
                ".############.",
                "..##########..",
                "...#.####.#...",
                ".....####.....",
            ]
        );
        // It is the same from every side, and has a hole in the middle.
        for (size, stroke) in [
            (10, 1),
            (13, 1),
            (14, 2),
            (15, 2),
            (20, 2),
            (21, 3),
            (28, 4),
        ] {
            let rows = icon(Icon::Settings, size, stroke);
            let upside_down: Vec<String> = rows.iter().rev().cloned().collect();
            let mirrored: Vec<String> =
                rows.iter().map(|row| row.chars().rev().collect()).collect();
            assert_eq!(rows, upside_down, "at {size}");
            assert_eq!(rows, mirrored, "at {size}");
            let middle = size as usize / 2;
            assert_eq!(&rows[middle][middle..=middle], ".", "at {size}");
        }
    }

    #[test]
    fn lines_thicken_with_the_stroke() {
        assert_eq!(
            icon(Icon::Maximize, 8, 2),
            [
                "########", "########", "##....##", "##....##", "##....##", "##....##", "########",
                "########",
            ]
        );
        let cross = icon(Icon::Close, 20, 2);
        assert_eq!(cross[0], "##................##");
        assert_eq!(cross[1], "###..............###");
        assert_eq!(cross[9], "........####........");
        assert_eq!(cross[10], "........####........");
        let line = icon(Icon::Minimize, 20, 2);
        let inked: Vec<usize> = (0..20).filter(|&row| line[row].contains('#')).collect();
        assert_eq!(inked, [9, 10]);
    }

    #[test]
    fn every_icon_keeps_to_its_square_at_every_size() {
        let icons = [
            Icon::Minimize,
            Icon::Maximize,
            Icon::Restore,
            Icon::Close,
            Icon::Plus,
            Icon::Profiles,
            Icon::Pin,
            Icon::Settings,
        ];
        for size in 1..=40 {
            for stroke in [0, 1, 2, 3, 5, 40, u32::MAX] {
                for kind in icons {
                    let rows = icon(kind, size, stroke);
                    let inked = rows.iter().any(|row| row.contains('#'));
                    assert!(inked, "{kind:?} at {size} is blank");
                }
            }
        }
    }

    #[test]
    fn the_cross_and_the_square_look_the_same_from_every_side() {
        for (size, stroke) in [(10, 1), (13, 1), (15, 2), (20, 2), (25, 3)] {
            for kind in [Icon::Close, Icon::Maximize] {
                let rows = icon(kind, size, stroke);
                let upside_down: Vec<String> = rows.iter().rev().cloned().collect();
                let mirrored: Vec<String> =
                    rows.iter().map(|row| row.chars().rev().collect()).collect();
                assert_eq!(rows, upside_down, "{kind:?} at {size}");
                assert_eq!(rows, mirrored, "{kind:?} at {size}");
            }
        }
    }

    #[test]
    fn an_icon_partly_off_the_canvas_is_cut_off_there() {
        let mut pixels = vec![BLANK; 36];
        let mut canvas = Canvas::new(&mut pixels, 6, 6);
        let icons = [
            Icon::Minimize,
            Icon::Maximize,
            Icon::Restore,
            Icon::Close,
            Icon::Plus,
            Icon::Profiles,
            Icon::Pin,
            Icon::Settings,
        ];
        for kind in icons {
            draw(&mut canvas, kind, -5, -5, 10, 1, INK);
            draw(&mut canvas, kind, 3, 3, 10, 1, INK);
            draw(&mut canvas, kind, i32::MAX, i32::MIN, 10, 1, INK);
            draw(&mut canvas, kind, 0, 0, 0, 1, INK);
        }
    }
}
