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
    }
}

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
        ];
        for kind in icons {
            draw(&mut canvas, kind, -5, -5, 10, 1, INK);
            draw(&mut canvas, kind, 3, 3, 10, 1, INK);
            draw(&mut canvas, kind, i32::MAX, i32::MIN, 10, 1, INK);
            draw(&mut canvas, kind, 0, 0, 0, 1, INK);
        }
    }
}
