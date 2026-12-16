use super::*;

/// The tracker's Solar look: its sky and its sun.
const SOLAR: Sun = Sun {
    tint: Rgb(111, 168, 148),
    tint_deep: Rgb(62, 107, 94),
    light: Rgb(255, 136, 42),
    light_soft: Rgb(255, 186, 112),
    light_pale: Rgb(255, 218, 168),
    light_deep: Rgb(210, 88, 36),
    light_ember: Rgb(150, 66, 40),
};
const SOLAR_SKY: Rgb = Rgb(0x0E, 0x17, 0x16);
const SOLAR_PANEL: Rgb = Rgb(0x18, 0x23, 0x20);
const SOLAR_TEXT: Rgb = Rgb(0xF3, 0xE9, 0xDC);

fn solar(width: u32, height: u32, scale: f64) -> Sky {
    Sky::paint(Scene {
        sun: SOLAR,
        background: SOLAR_SKY,
        panel: SOLAR_PANEL,
        width,
        height,
        scale,
    })
}

fn channels(pixel: u32) -> [f64; 3] {
    [pixel >> 16, pixel >> 8, pixel].map(|channel| f64::from(channel & 0xFF))
}

/// The average colour of the pixels of `sky` in the given columns and
/// rows.
fn average(sky: &Sky, columns: std::ops::Range<usize>, rows: std::ops::Range<usize>) -> [f64; 3] {
    let mut sum = [0.0; 3];
    let count = (columns.len() * rows.len()) as f64;
    for row in rows {
        for pixel in sky.row(row, columns.clone()) {
            for (total, value) in sum.iter_mut().zip(channels(*pixel)) {
                *total += value;
            }
        }
    }
    sum.map(|total| total / count)
}

/// The luminance of a colour, from 0 to 1, as the contrast of text is
/// worked out from.
fn luminance([red, green, blue]: [f64; 3]) -> f64 {
    let light = |value: f64| {
        let value = value / 255.0;
        if value <= 0.04045 {
            value / 12.92
        } else {
            ((value + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * light(red) + 0.7152 * light(green) + 0.0722 * light(blue)
}

fn contrast(one: [f64; 3], other: [f64; 3]) -> f64 {
    let (one, other) = (luminance(one), luminance(other));
    (one.max(other) + 0.05) / (one.min(other) + 0.05)
}

/// A square of a picture: its top-left corner, as column and row, and its
/// average colour at 100% scale and at 200%.
type Square = ((usize, usize), [f64; 3], [f64; 3]);

/// What a browser paints of the tracker's Solar sky, grain and all, in
/// a picture 1600 by 1000 pixels: four squares of 100 pixels, which are
/// in the same place at either scale.
const BROWSER: [Square; 4] = [
    // The dark bottom-left corner.
    ((50, 850), [30.1, 39.3, 38.2], [46.1, 56.3, 55.2]),
    // The sky's own glow, top left.
    ((30, 30), [61.0, 86.4, 79.1], [80.1, 107.8, 99.8]),
    // Halfway to the sun.
    ((780, 480), [72.3, 57.7, 49.5], [92.4, 76.5, 67.5]),
    // In the rays above the sun.
    ((1200, 300), [85.7, 64.7, 53.6], [107.0, 84.1, 72.0]),
];

#[test]
fn the_sky_is_what_a_browser_paints_of_the_trackers_where_it_is_not_dimmed() {
    // Half the size each way, which is the same sky made smaller: the
    // squares are half as large, at half the place.
    for (scale, at_scale) in [(1.0, 0), (2.0, 1)] {
        let sky = solar(800, 500, scale);
        for (index, ((column, row), at_one, at_two)) in BROWSER.into_iter().enumerate() {
            let browser = [at_one, at_two][at_scale];
            let (column, row) = (column / 2, row / 2);
            let ours = average(&sky, column..column + 50, row..row + 50);
            // At 200% the coarser grain lightens the sky's glow and the
            // rays so much that they are brought down a little, as the sun
            // is.
            let dimmed = scale == 2.0 && (index == 1 || index == 3);
            for (ours, browser) in ours.iter().zip(browser) {
                let off = ours - browser;
                let near = if dimmed {
                    (-12.0..=1.0).contains(&off)
                } else {
                    off.abs() <= 3.0
                };
                assert!(
                    near,
                    "at {scale}x, ({column}, {row}): {ours:?} is not {browser:?}"
                );
            }
        }
    }
}

#[test]
fn the_text_can_be_read_anywhere_on_the_sky() {
    // The sun is in the bottom-right corner, at whatever size and scale.
    for (width, height, scale) in [(400, 250, 1.0), (250, 400, 1.0), (400, 250, 2.0)] {
        let sky = solar(width, height, scale);
        let text = channels(
            u32::from(SOLAR_TEXT.0) << 16 | u32::from(SOLAR_TEXT.1) << 8 | u32::from(SOLAR_TEXT.2),
        );
        let mut least = f64::MAX;
        // Squares the size of a letter.
        for top in (0..height as usize - 8).step_by(4) {
            for left in (0..width as usize - 8).step_by(4) {
                let behind = average(&sky, left..left + 8, top..top + 8);
                least = least.min(contrast(text, behind));
            }
        }
        assert!(
            least >= 5.0,
            "{width}x{height} at {scale}x: a contrast of {least}"
        );
    }
}

#[test]
fn the_sun_is_brightest_in_the_bottom_right_corner() {
    let sky = solar(400, 250, 1.0);
    let corner = luminance(average(&sky, 330..360, 225..250));
    for (columns, rows) in [
        (0..30, 0..30),
        (0..30, 220..250),
        (370..400, 0..30),
        (185..215, 110..140),
    ] {
        assert!(luminance(average(&sky, columns, rows)) < corner);
    }
}

#[test]
fn every_pixel_is_painted_and_the_same_scene_paints_the_same_sky() {
    let (one, other) = (solar(64, 40, 1.0), solar(64, 40, 1.0));
    assert_eq!(one.pixels.len(), 64 * 40);
    assert_eq!(one.pixels, other.pixels);
    assert!(one.pixels.iter().all(|&pixel| pixel >> 24 == 0));
    // The coarser grain is another picture.
    assert_ne!(solar(64, 40, 2.0).pixels, one.pixels);
}

#[test]
fn a_picture_of_no_size_has_no_sky() {
    for (width, height) in [(0, 0), (0, 30), (30, 0)] {
        assert!(solar(width, height, 1.0).pixels.is_empty());
    }
}

#[test]
fn the_grain_is_in_every_part_of_the_sky() {
    let sky = solar(200, 125, 1.0);
    for (left, top) in [(0, 0), (100, 60), (180, 110)] {
        let mut seen = std::collections::HashSet::new();
        for row in top..top + 10 {
            seen.extend(sky.row(row, left..left + 10).iter().copied());
        }
        assert!(
            seen.len() > 20,
            "({left}, {top}) has {} colours",
            seen.len()
        );
    }
}

#[test]
fn the_panel_is_its_colour_with_a_little_of_the_sky_and_grain() {
    let sky = solar(200, 125, 1.0);
    let mut panel = vec![0; 100];
    sky.paint_panel(3, 50, &mut panel);
    let colors: std::collections::HashSet<u32> = panel.iter().copied().collect();
    assert!(colors.len() > 5, "no grain");
    let expected = channels(0x18_2320);
    for pixel in panel {
        for (value, panel) in channels(pixel).iter().zip(expected) {
            assert!((value - panel).abs() <= 24.0, "{pixel:06x}");
        }
    }
}

#[test]
fn the_fast_arctangent_is_the_arctangent() {
    for y in -20..=20 {
        for x in -20..=20 {
            let (y, x) = (y as f32 / 7.0, x as f32 / 3.0);
            assert!((atan2(y, x) - y.atan2(x)).abs() < 1e-4, "({x}, {y})");
        }
    }
}

#[test]
fn a_set_of_rays_is_lit_where_its_wedges_are_and_blurred_toward_its_share() {
    let rays = Rays::new(Rgb(255, 255, 255), 1.0, 10.0, 2.0, 8.0);
    let sharp = 0.001;
    // Its wedges start at 10 degrees and come every 8.
    assert!((rays.lit(11.0, sharp) - 1.0).abs() < 1e-3);
    assert!((rays.lit(27.0, sharp) - 1.0).abs() < 1e-3);
    assert!(rays.lit(13.0, sharp) < 1e-3);
    assert!(rays.lit(9.0, sharp) < 1e-3);
    // Halfway in at its edge.
    assert!((rays.lit(10.0, 0.5) - 0.5).abs() < 1e-3);
    // Blurred over many wedges, a quarter of it is lit.
    for angle in [0.0, 11.0, 13.0, 200.0] {
        assert!((rays.lit(angle, 400.0) - 0.25).abs() < 0.01);
        assert_eq!(rays.lit(angle, f32::INFINITY), 0.25);
    }
}

#[test]
fn stops_give_what_lies_between_them() {
    let stops = Stops(&[(0.0, 1.0), (10.0, 3.0), (20.0, 0.0)]);
    assert_eq!(stops.at(-5.0), 1.0);
    assert_eq!(stops.at(0.0), 1.0);
    assert_eq!(stops.at(5.0), 2.0);
    assert_eq!(stops.at(10.0), 3.0);
    assert_eq!(stops.at(15.0), 1.5);
    assert_eq!(stops.at(25.0), 0.0);
}
