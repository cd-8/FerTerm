//! Where a window docked to an edge of the screen is: a console that drops
//! from the top of the screen, or is pulled in from one of its sides.
//!
//! Only the geometry is here, worked out from the room there is. Which
//! monitor that is, and the placing of the window, are the view's.

/// A rectangle of the desktop, in pixels from the desktop's origin. A
/// monitor to the left of or above the main one has a negative `x` or `y`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Bounds {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

/// The edge of a screen that a window is docked to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Top,
    Bottom,
    Left,
    Right,
}

/// Where a window docked to `side` of `area` is, taking `fraction` of the
/// area across the direction of that side: of its height for the top and
/// the bottom, of its width for the left and the right. Along the side it
/// takes all of the area.
///
/// The window is never empty, and never larger than the area: a `fraction`
/// beyond 0 to 1 is taken as the nearest of them, and an area that is
/// itself empty on one axis gives a window that is empty there.
pub fn place(area: Bounds, side: Side, fraction: f32) -> Bounds {
    let Bounds {
        x,
        y,
        width,
        height,
    } = area;
    match side {
        Side::Top => Bounds {
            height: part(height, fraction),
            ..area
        },
        Side::Bottom => {
            let docked = part(height, fraction);
            Bounds {
                y: y + (height - docked) as i32,
                height: docked,
                ..area
            }
        }
        Side::Left => Bounds {
            width: part(width, fraction),
            ..area
        },
        Side::Right => {
            let docked = part(width, fraction);
            Bounds {
                x: x + (width - docked) as i32,
                width: docked,
                ..area
            }
        }
    }
}

/// `fraction` of `length`, rounded to a whole pixel, and at least one.
fn part(length: u32, fraction: f32) -> u32 {
    let fraction = f64::from(fraction.clamp(0.0, 1.0));
    let pixels = (f64::from(length) * fraction).round() as u32;
    pixels.clamp(length.min(1), length)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A monitor of 1920 by 1080 whose top-left corner is where the main
    /// monitor's is.
    const MAIN: Bounds = Bounds {
        x: 0,
        y: 0,
        width: 1920,
        height: 1080,
    };

    fn bounds(x: i32, y: i32, width: u32, height: u32) -> Bounds {
        Bounds {
            x,
            y,
            width,
            height,
        }
    }

    #[test]
    fn a_window_at_the_top_takes_the_width_and_the_fraction_of_the_height() {
        assert_eq!(place(MAIN, Side::Top, 0.5), bounds(0, 0, 1920, 540));
        assert_eq!(place(MAIN, Side::Top, 0.25), bounds(0, 0, 1920, 270));
    }

    #[test]
    fn a_window_at_the_bottom_ends_where_the_area_does() {
        assert_eq!(place(MAIN, Side::Bottom, 0.5), bounds(0, 540, 1920, 540));
        assert_eq!(place(MAIN, Side::Bottom, 0.25), bounds(0, 810, 1920, 270));
    }

    #[test]
    fn a_window_at_a_side_takes_the_height_and_the_fraction_of_the_width() {
        assert_eq!(place(MAIN, Side::Left, 0.5), bounds(0, 0, 960, 1080));
        assert_eq!(place(MAIN, Side::Right, 0.5), bounds(960, 0, 960, 1080));
        assert_eq!(place(MAIN, Side::Right, 0.25), bounds(1440, 0, 480, 1080));
    }

    #[test]
    fn a_whole_fraction_is_the_whole_area_from_every_side() {
        for side in [Side::Top, Side::Bottom, Side::Left, Side::Right] {
            assert_eq!(place(MAIN, side, 1.0), MAIN, "{side:?}");
        }
    }

    /// A monitor that is to the left of and above the main one has
    /// coordinates below zero, and the window follows it.
    #[test]
    fn the_area_may_be_anywhere_on_the_desktop() {
        let other = bounds(-2560, -300, 2560, 1440);
        assert_eq!(place(other, Side::Top, 0.5), bounds(-2560, -300, 2560, 720));
        assert_eq!(
            place(other, Side::Bottom, 0.5),
            bounds(-2560, 420, 2560, 720)
        );
        assert_eq!(
            place(other, Side::Left, 0.5),
            bounds(-2560, -300, 1280, 1440)
        );
        assert_eq!(
            place(other, Side::Right, 0.5),
            bounds(-1280, -300, 1280, 1440)
        );

        // The part of the main monitor that the taskbar leaves.
        let work = bounds(0, 0, 1920, 1040);
        assert_eq!(place(work, Side::Bottom, 0.5), bounds(0, 520, 1920, 520));
    }

    #[test]
    fn a_window_stays_within_its_area_whatever_the_fraction() {
        for side in [Side::Top, Side::Bottom, Side::Left, Side::Right] {
            for fraction in [-1.0, 0.0, 0.1, 0.333, 0.5, 0.999, 1.0, 7.0, f32::NAN] {
                let docked = place(MAIN, side, fraction);
                assert!(
                    docked.width >= 1 && docked.height >= 1,
                    "{side:?} {fraction}"
                );
                assert!(
                    docked.x >= MAIN.x && docked.y >= MAIN.y,
                    "{side:?} {fraction}"
                );
                let right = i64::from(docked.x) + i64::from(docked.width);
                let bottom = i64::from(docked.y) + i64::from(docked.height);
                assert!(right <= 1920 && bottom <= 1080, "{side:?} {fraction}");
            }
        }
        // Beyond the limits is the nearest of them.
        assert_eq!(place(MAIN, Side::Top, 7.0), MAIN);
        assert_eq!(place(MAIN, Side::Top, -1.0).height, 1);
    }

    #[test]
    fn a_fraction_is_rounded_to_a_whole_pixel() {
        let small = bounds(0, 0, 1001, 999);
        assert_eq!(place(small, Side::Top, 0.5).height, 500);
        assert_eq!(place(small, Side::Left, 0.5).width, 501);
        // The bottom edge is the area's whatever the rounding.
        let docked = place(small, Side::Bottom, 0.5);
        assert_eq!(docked.y + docked.height as i32, 999);
    }

    #[test]
    fn an_area_with_nothing_in_it_gives_a_window_with_nothing_in_it() {
        let nothing = bounds(5, 5, 0, 0);
        assert_eq!(place(nothing, Side::Top, 0.5), nothing);
        assert_eq!(place(nothing, Side::Right, 0.5), nothing);
    }
}
