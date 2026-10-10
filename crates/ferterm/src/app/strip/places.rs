//! Where the parts of the strip are: how large things are at one display
//! scale, and where a strip of one width has them.
//!
//! Nothing here draws or needs a font. That a button is found where it is
//! drawn comes from the drawing and the pointer both asking [`Places`].

use super::{Button, Part};

/// The sizes of the strip on a display at 100% scale, in pixels: those of a
/// Windows title bar and its buttons.
const HEIGHT: f64 = 32.0;
const BUTTON_WIDTH: f64 = 46.0;
const ICON_SIZE: f64 = 10.0;

/// How far the title is from the left edge of the window, and how far it
/// stays from what comes after it, at 100% scale. The label of a tab is as
/// far from the edges of its tab.
const TITLE_INSET: f64 = 8.0;

/// The most a tab is wide at 100% scale: what each has while there are few
/// enough of them.
const TAB_WIDTH: f64 = 160.0;

/// How wide the button that opens a new tab is, at 100% scale. It is as tall
/// as the strip, and so a square.
const PLUS_WIDTH: f64 = 32.0;

/// The least of the strip that the tabs leave plain, at 100% scale, so that
/// there is always somewhere to take hold of the window.
const GRIP_WIDTH: f64 = 80.0;

/// How thick the line along the top of the active tab is, at 100% scale.
const MARKER: f64 = 2.0;

/// The sizes of the strip and of what is in it at one display scale, in whole
/// pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Metrics {
    /// How tall the strip is. It is as wide as the window.
    pub height: u32,
    /// How far the title is from the left edge of the window.
    pub title_inset: u32,
    pub(super) button_width: u32,
    /// The side of the square an icon is drawn in, and how thick its lines
    /// are.
    pub(super) icon_size: u32,
    pub(super) stroke: u32,
    /// The most a tab is wide.
    pub(super) tab_width: u32,
    pub(super) plus_width: u32,
    /// The least of the strip that the tabs leave plain.
    pub(super) grip_width: u32,
    /// How thick the line along the top of the active tab is.
    pub(super) marker: u32,
}

impl Metrics {
    /// The sizes on a display of the given scale, where 1.0 is 100%.
    pub fn new(scale: f64) -> Metrics {
        let pixels = |length: f64| ((length * scale).round() as u32).max(1);
        Metrics {
            height: pixels(HEIGHT),
            title_inset: pixels(TITLE_INSET),
            button_width: pixels(BUTTON_WIDTH),
            icon_size: pixels(ICON_SIZE),
            stroke: pixels(1.0),
            tab_width: pixels(TAB_WIDTH),
            plus_width: pixels(PLUS_WIDTH),
            grip_width: pixels(GRIP_WIDTH),
            marker: pixels(MARKER),
        }
    }

    /// How many pixels across the title has to itself in a strip `width`
    /// pixels wide: what is left between its inset and the same distance
    /// before the button that follows it, which in turn ends before the
    /// window buttons.
    pub(super) fn title_room(&self, width: u32) -> u32 {
        let others = self.window_buttons() + self.plus_width + 2 * self.title_inset;
        width.saturating_sub(others)
    }

    /// How wide the window buttons are together.
    fn window_buttons(&self) -> u32 {
        Button::FROM_RIGHT.len() as u32 * self.button_width
    }
}

/// What a strip shows left of its window buttons.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Contents {
    /// The title, whose text is this many pixels wide.
    Title(u32),
    /// This many tabs.
    Tabs(usize),
}

/// Where everything is in a strip of one width that shows one thing, in
/// pixels from its top-left corner, which is the window's.
///
/// The window buttons are at the right edge whatever the width. In a window
/// too narrow for all three, the left ones are cut off.
///
/// The tabs start at the left edge, each as wide as the next. They are as
/// wide as tabs get while there is room for that, and share what room there
/// is when there is not, however little it comes to. The button that opens a
/// new tab follows the last of them, or the title where the strip shows
/// that. The tabs always leave a stretch of the strip plain, and where there
/// is not even room for that stretch and the button, the button is left out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Places {
    metrics: Metrics,
    width: u32,
    /// How many tabs there are, and how wide each is. None where the strip
    /// shows the title.
    tabs: usize,
    tab_width: u32,
    /// Where the button that opens a new tab starts, if it is shown.
    plus: Option<u32>,
}

impl Places {
    /// The places in a strip `width` pixels wide that shows `contents`.
    pub fn new(metrics: Metrics, width: u32, contents: Contents) -> Places {
        // What is left of the window buttons, and how much of it has to
        // stay plain: none beside the title, which is as good to hold.
        let space = u64::from(width.saturating_sub(metrics.window_buttons()));
        let plus_width = u64::from(metrics.plus_width);
        let (tabs, tab_width, taken, plain) = match contents {
            Contents::Title(text) => {
                let taken = 2 * u64::from(metrics.title_inset) + u64::from(text);
                (0, 0, taken, 0)
            }
            Contents::Tabs(count) => {
                let plain = u64::from(metrics.grip_width);
                let room = space.saturating_sub(plain + plus_width);
                let each = (room / (count as u64).max(1)).min(u64::from(metrics.tab_width));
                (count, each as u32, count as u64 * each, plain)
            }
        };
        let fits = taken + plus_width + plain <= space;
        Places {
            metrics,
            width,
            tabs,
            tab_width,
            // No further right than the space, which fits in a `u32`.
            plus: fits.then_some(taken as u32),
        }
    }

    /// What the pixel at (x, y) is. `None` if that pixel is not on the
    /// strip.
    pub fn part_at(&self, x: u32, y: u32) -> Option<Part> {
        if x >= self.width || y >= self.metrics.height {
            return None;
        }
        let from_right = (self.width - 1 - x) / self.metrics.button_width;
        let button = if let Some(&window) = Button::FROM_RIGHT.get(from_right as usize) {
            window
        } else if u64::from(x) < self.tabs as u64 * u64::from(self.tab_width) {
            Button::Tab((x / self.tab_width) as usize)
        } else if self
            .plus
            .is_some_and(|left| (left..left + self.metrics.plus_width).contains(&x))
        {
            Button::NewTab
        } else {
            return Some(Part::Grip);
        };
        Some(Part::Button(button))
    }

    /// Where `button` is: its left edge and its width. It is as tall as the
    /// strip. `None` for one the strip does not have: a tab beyond the last,
    /// or the button that opens a new tab where there is no room for it.
    ///
    /// A window button is always there, left of the window in a strip too
    /// narrow for it.
    pub fn span(&self, button: Button) -> Option<(i32, u32)> {
        let place = |left: i64| i32::try_from(left).unwrap_or(i32::MAX);
        match button {
            Button::Tab(index) => {
                let left = index as u64 * u64::from(self.tab_width);
                let left = i64::try_from(left).unwrap_or(i64::MAX);
                (index < self.tabs).then_some((place(left), self.tab_width))
            }
            Button::NewTab => {
                let left = self.plus?;
                Some((place(left.into()), self.metrics.plus_width))
            }
            window => {
                let from_right = Button::FROM_RIGHT
                    .iter()
                    .position(|&other| other == window)?;
                let width = i64::from(self.metrics.button_width);
                let left = i64::from(self.width) - (from_right as i64 + 1) * width;
                Some((place(left), self.metrics.button_width))
            }
        }
    }

    /// How many tabs the strip shows: none where it shows the title.
    pub fn tabs(&self) -> usize {
        self.tabs
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WINDOW: [Button; 3] = [Button::Minimize, Button::Maximize, Button::Close];

    /// The places of a strip `width` pixels wide at 100% scale that shows a
    /// title `title` pixels wide.
    fn titled(width: u32, title: u32) -> Places {
        Places::new(Metrics::new(1.0), width, Contents::Title(title))
    }

    /// The same for a strip that shows `count` tabs.
    fn tabbed(width: u32, count: usize) -> Places {
        Places::new(Metrics::new(1.0), width, Contents::Tabs(count))
    }

    fn button(button: Button) -> Option<Part> {
        Some(Part::Button(button))
    }

    /// What every pixel along the middle of the strip is, as runs: each
    /// part with the pixel it starts at.
    fn parts(places: &Places) -> Vec<(u32, Part)> {
        let mut runs: Vec<(u32, Part)> = Vec::new();
        for x in 0..places.width {
            let part = places.part_at(x, 16).unwrap();
            if runs.last().is_none_or(|&(_, last)| last != part) {
                runs.push((x, part));
            }
        }
        runs
    }

    #[test]
    fn the_strip_has_the_sizes_of_a_title_bar_at_every_scale() {
        let sizes = |scale: f64| {
            let Metrics {
                height,
                button_width,
                icon_size,
                stroke,
                title_inset,
                ..
            } = Metrics::new(scale);
            [height, button_width, icon_size, stroke, title_inset]
        };
        assert_eq!(sizes(1.0), [32, 46, 10, 1, 8]);
        assert_eq!(sizes(1.25), [40, 58, 13, 1, 10]);
        assert_eq!(sizes(1.5), [48, 69, 15, 2, 12]);
        assert_eq!(sizes(2.0), [64, 92, 20, 2, 16]);
        assert_eq!(sizes(3.0), [96, 138, 30, 3, 24]);
        // And those of its tabs.
        let tabs = |scale: f64| {
            let Metrics {
                tab_width,
                plus_width,
                grip_width,
                marker,
                ..
            } = Metrics::new(scale);
            [tab_width, plus_width, grip_width, marker]
        };
        assert_eq!(tabs(1.0), [160, 32, 80, 2]);
        assert_eq!(tabs(1.5), [240, 48, 120, 3]);
        assert_eq!(tabs(2.0), [320, 64, 160, 4]);
        // No scale leaves a part without a size.
        for scale in [0.0, 0.01, -1.0, f64::NAN] {
            let all = sizes(scale).into_iter().chain(tabs(scale));
            assert!(all.into_iter().all(|size| size >= 1), "at {scale}");
        }
    }

    #[test]
    fn the_buttons_are_at_the_right_end_in_the_order_windows_has_them() {
        // A title that takes none of the strip leaves the middle of it plain.
        let places = titled(800, 0);
        let at = |x: u32| places.part_at(x, 16);
        assert_eq!(at(400), Some(Part::Grip));
        assert_eq!(at(661), Some(Part::Grip));
        assert_eq!(at(662), button(Button::Minimize));
        assert_eq!(at(707), button(Button::Minimize));
        assert_eq!(at(708), button(Button::Maximize));
        assert_eq!(at(753), button(Button::Maximize));
        assert_eq!(at(754), button(Button::Close));
        assert_eq!(at(799), button(Button::Close));
        assert_eq!(at(800), None);

        // A button is as tall as the strip, and below the strip is nothing
        // of it.
        assert_eq!(places.part_at(780, 0), button(Button::Close));
        assert_eq!(places.part_at(780, 31), button(Button::Close));
        assert_eq!(places.part_at(780, 32), None);
        assert_eq!(places.part_at(20, 32), None);

        // Where a button is said to be is where it is found.
        for drawn in Button::FROM_RIGHT {
            let (left, width) = places.span(drawn).unwrap();
            assert_eq!(width, 46);
            assert_eq!(places.part_at(left as u32, 5), button(drawn));
            assert_eq!(places.part_at(left as u32 + 45, 5), button(drawn));
        }
        // Tabs change nothing about them.
        for count in [2, 5, 40] {
            let with_tabs = tabbed(800, count);
            for window in WINDOW {
                assert_eq!(with_tabs.span(window), places.span(window));
            }
        }
    }

    #[test]
    fn a_strip_too_narrow_for_its_buttons_cuts_off_the_left_ones() {
        let at = |width: u32, x: u32| titled(width, 0).part_at(x, 10);
        assert_eq!(at(100, 99), button(Button::Close));
        assert_eq!(at(100, 54), button(Button::Close));
        assert_eq!(at(100, 53), button(Button::Maximize));
        assert_eq!(at(100, 8), button(Button::Maximize));
        assert_eq!(at(100, 7), button(Button::Minimize));
        assert_eq!(at(100, 0), button(Button::Minimize));
        assert_eq!(titled(100, 0).span(Button::Minimize), Some((-38, 46)));
        assert_eq!(at(30, 0), button(Button::Close));
        assert_eq!(at(0, 0), None);
        // Tabs have no room there either, and are not found.
        for count in [2, 9] {
            let places = tabbed(100, count);
            assert_eq!(places.part_at(0, 10), button(Button::Minimize));
            assert_eq!(places.span(Button::Tab(0)), Some((0, 0)));
            assert_eq!(places.span(Button::NewTab), None);
        }
    }

    #[test]
    fn the_title_has_the_room_that_the_buttons_leave_it() {
        let metrics = Metrics::new(1.0);
        // Three window buttons, the one for a new tab, and the title's
        // distance from the edge and from that button.
        assert_eq!(metrics.title_room(800), 800 - 3 * 46 - 32 - 2 * 8);
        assert_eq!(metrics.title_room(186), 0);
        assert_eq!(metrics.title_room(100), 0);
        assert_eq!(metrics.title_room(0), 0);
        assert_eq!(Metrics::new(2.0).title_room(1600), 1600 - 3 * 92 - 64 - 32);
    }

    #[test]
    fn the_button_for_a_new_tab_follows_the_title() {
        // Eight pixels, a title of 63, eight more, and the button.
        let places = titled(800, 63);
        assert_eq!(places.span(Button::NewTab), Some((79, 32)));
        let expected = [
            (0, Part::Grip),
            (79, Part::Button(Button::NewTab)),
            (111, Part::Grip),
            (662, Part::Button(Button::Minimize)),
            (708, Part::Button(Button::Maximize)),
            (754, Part::Button(Button::Close)),
        ];
        assert_eq!(parts(&places), expected);
        assert_eq!(places.tabs(), 0);
        assert_eq!(places.span(Button::Tab(0)), None);

        // The longest title there is room for brings it up to the window
        // buttons, and no title leaves it out or pushes it onto them.
        let room = Metrics::new(1.0).title_room(800);
        assert_eq!(titled(800, room).span(Button::NewTab), Some((662 - 32, 32)));
        assert_eq!(titled(800, room + 1).span(Button::NewTab), None);
        assert_eq!(titled(800, u32::MAX).span(Button::NewTab), None);
        // In a strip with room for it and nothing else, it is all there is
        // beside the window buttons. In a narrower one it is left out.
        assert_eq!(titled(186, 0).span(Button::NewTab), Some((16, 32)));
        assert_eq!(titled(185, 0).span(Button::NewTab), None);
        assert_eq!(titled(0, 0).span(Button::NewTab), None);
    }

    #[test]
    fn a_few_tabs_are_as_wide_as_tabs_get_and_the_button_follows_them() {
        let places = tabbed(916, 3);
        let expected = [
            (0, Part::Button(Button::Tab(0))),
            (160, Part::Button(Button::Tab(1))),
            (320, Part::Button(Button::Tab(2))),
            (480, Part::Button(Button::NewTab)),
            (512, Part::Grip),
            (778, Part::Button(Button::Minimize)),
            (824, Part::Button(Button::Maximize)),
            (870, Part::Button(Button::Close)),
        ];
        assert_eq!(parts(&places), expected);
        assert_eq!(places.tabs(), 3);
        // Where each is said to be is where it is found.
        for index in 0..3 {
            let span = (160 * index as i32, 160);
            assert_eq!(places.span(Button::Tab(index)), Some(span));
        }
        assert_eq!(places.span(Button::Tab(3)), None);
        assert_eq!(places.span(Button::NewTab), Some((480, 32)));
        // A tab is as tall as the strip.
        assert_eq!(places.part_at(200, 0), button(Button::Tab(1)));
        assert_eq!(places.part_at(200, 31), button(Button::Tab(1)));
        assert_eq!(places.part_at(200, 32), None);
    }

    #[test]
    fn many_tabs_share_the_room_evenly_and_leave_a_stretch_to_hold() {
        // In a strip of 916 pixels: 138 for the window buttons, 80 that stay
        // plain and 32 for the button, which leaves the tabs 666.
        let cases = [(4, 160), (5, 133), (6, 111), (20, 33), (100, 6), (666, 1)];
        for (count, each) in cases {
            let places = tabbed(916, count);
            let last = Button::Tab(count - 1);
            let end = each * count as u32;
            assert_eq!(places.span(Button::Tab(0)), Some((0, each)), "{count}");
            assert_eq!(places.span(last), Some(((end - each) as i32, each)));
            assert_eq!(places.span(Button::NewTab), Some((end as i32, 32)));
            assert_eq!(places.part_at(end - 1, 16), button(last), "{count}");
            assert_eq!(places.part_at(end, 16), button(Button::NewTab));
            // What is left plain is never less than its eighty pixels.
            let plain = (end + 32..778).map(|x| places.part_at(x, 16));
            assert!(plain.clone().count() >= 80, "{count} tabs");
            assert!(plain.clone().all(|part| part == Some(Part::Grip)));
        }

        // More tabs than pixels for them have no width, and none is found:
        // what they would have had is plain as well.
        let places = tabbed(916, 667);
        assert_eq!(places.span(Button::Tab(5)), Some((0, 0)));
        assert_eq!(places.span(Button::NewTab), Some((0, 32)));
        assert_eq!(places.part_at(0, 16), button(Button::NewTab));
        assert_eq!(places.part_at(32, 16), Some(Part::Grip));
        for count in [usize::MAX, usize::MAX / 2, 1 << 40] {
            let places = tabbed(916, count);
            assert_eq!(places.part_at(0, 16), button(Button::NewTab), "{count}");
            assert_eq!(places.span(Button::Tab(count - 1)), Some((0, 0)));
        }
    }

    #[test]
    fn tabs_in_a_narrow_strip_give_way_to_the_stretch_to_hold() {
        // 250 pixels for the window buttons, the plain stretch and the
        // button: every pixel more is the tabs'.
        let places = tabbed(260, 2);
        assert_eq!(places.span(Button::Tab(1)), Some((5, 5)));
        assert_eq!(places.span(Button::NewTab), Some((10, 32)));
        let places = tabbed(250, 2);
        assert_eq!(places.span(Button::Tab(1)), Some((0, 0)));
        assert_eq!(places.span(Button::NewTab), Some((0, 32)));
        // Narrower than that, and the button goes too.
        for width in [249, 200, 138, 50, 1, 0] {
            let places = tabbed(width, 2);
            assert_eq!(places.span(Button::NewTab), None, "at {width}");
            let found = (0..width).map(|x| places.part_at(x, 16));
            let strip_only = |part: Option<Part>| {
                matches!(part, Some(Part::Grip | Part::Button(Button::Minimize)))
                    || matches!(part, Some(Part::Button(Button::Maximize | Button::Close)))
            };
            assert!(found.into_iter().all(strip_only), "at {width}");
        }
    }

    #[test]
    fn everything_about_the_tabs_grows_with_the_scale() {
        let places = Places::new(Metrics::new(2.0), 1832, Contents::Tabs(3));
        assert_eq!(places.span(Button::Tab(2)), Some((640, 320)));
        assert_eq!(places.span(Button::NewTab), Some((960, 64)));
        assert_eq!(places.part_at(1000, 63), button(Button::NewTab));
        assert_eq!(places.part_at(1024, 63), Some(Part::Grip));
        assert_eq!(places.part_at(1000, 64), None);
    }

    #[test]
    fn every_pixel_of_a_strip_of_any_width_is_something() {
        let contents = [
            Contents::Title(0),
            Contents::Title(300),
            Contents::Tabs(0),
            Contents::Tabs(1),
            Contents::Tabs(2),
            Contents::Tabs(50),
        ];
        for width in [0, 1, 45, 46, 138, 139, 185, 186, 249, 250, 251, 300, 1000] {
            for shown in contents {
                let places = Places::new(Metrics::new(1.0), width, shown);
                for x in 0..width {
                    let part = places.part_at(x, 0);
                    assert!(part.is_some(), "{x} of {width} with {shown:?}");
                    // And a button that is found is where it is said to be.
                    if let Some(Part::Button(found)) = part {
                        let (left, wide) = places.span(found).unwrap();
                        let (left, x) = (i64::from(left), i64::from(x));
                        assert!((left..left + i64::from(wide)).contains(&x));
                    }
                }
                assert_eq!(places.part_at(width, 0), None);
            }
        }
    }
}
