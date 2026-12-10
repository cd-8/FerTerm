//! Where the parts of the strip are: how large things are at one display
//! scale, and where a strip of one width has them.
//!
//! Nothing here draws or needs a font. That a button is found where it is
//! drawn comes from the drawing and the pointer both asking [`Places`].

use super::{Button, Part};

/// The sizes of the strip on a display at 100% scale, in pixels. The strip
/// and its tabs are those of the Tabby terminal, whose look this one takes;
/// the window buttons are those of a Windows title bar.
const HEIGHT: f64 = 38.0;
const BUTTON_WIDTH: f64 = 46.0;
const ICON_SIZE: f64 = 10.0;

/// How wide the buttons after the tabs and before the window buttons are, at
/// 100% scale: the one that opens a new tab, the one that lists the
/// profiles, and the one for the settings. Each is as tall as the strip. Its
/// icon is as large as `BAR_ICON`, with as much room on either side of it as
/// the strip has above and below it, and its lines are `BAR_STROKE` thick.
const BAR_BUTTON: f64 = 38.0;
const BAR_ICON: f64 = 14.0;
const BAR_STROKE: f64 = 2.0;

/// The most a tab is wide at 100% scale: what each has while there are few
/// enough of them.
const TAB_WIDTH: f64 = 200.0;

/// How far the contents of a tab are from its left edge, and from its right
/// edge unless a button to close it is there.
const TAB_PADDING: f64 = 10.0;

/// The box of a tab's number, and what is between it and the title.
const NUMBER_WIDTH: f64 = 22.0;
const NUMBER_GAP: f64 = 10.0;

/// The button on a tab that closes it: how large the square is, how far it
/// is from the right edge of the tab and from the top of the strip.
const CLOSE_SIZE: f64 = 26.0;
const CLOSE_RIGHT: f64 = 3.0;
const CLOSE_TOP: f64 = 2.0;

/// The least of the strip that the tabs leave plain, at 100% scale, so that
/// there is always somewhere to take hold of the window.
const GRIP_WIDTH: f64 = 80.0;

/// How thick the line along the top of the active tab is, at 100% scale.
const MARKER: f64 = 2.0;

/// How thick the bar along the top of a tab is that shows progress, and the
/// one along its bottom that shows its colour.
const PROGRESS: f64 = 3.0;
const COLOR_BAR: f64 = 3.0;

/// The bar that shows a tab has had activity: how thick it is and how far
/// above the bottom of the tab, and how far from either side of it.
const ACTIVITY: f64 = 2.0;
const ACTIVITY_ABOVE: f64 = 4.0;
const ACTIVITY_INSET: f64 = 10.0;

/// The sizes of the strip and of what is in it at one display scale, in whole
/// pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Metrics {
    /// How tall the strip is. It is as wide as the window.
    pub height: u32,
    pub(super) button_width: u32,
    /// The side of the square an icon is drawn in, and how thick its lines
    /// are.
    pub(super) icon_size: u32,
    pub(super) stroke: u32,
    /// The same for the buttons after the tabs, and how wide they are.
    pub(super) bar_button: u32,
    pub(super) bar_icon: u32,
    pub(super) bar_stroke: u32,
    /// The most a tab is wide.
    pub(super) tab_width: u32,
    pub(super) tab_padding: u32,
    pub(super) number_width: u32,
    pub(super) number_gap: u32,
    pub(super) close_size: u32,
    pub(super) close_right: u32,
    pub(super) close_top: u32,
    /// The least of the strip that the tabs leave plain.
    pub(super) grip_width: u32,
    /// How thick the line along the top of the active tab is.
    pub(super) marker: u32,
    pub(super) progress: u32,
    pub(super) color_bar: u32,
    pub(super) activity: u32,
    pub(super) activity_above: u32,
    pub(super) activity_inset: u32,
}

impl Metrics {
    /// The sizes on a display of the given scale, where 1.0 is 100%.
    pub fn new(scale: f64) -> Metrics {
        let pixels = |length: f64| ((length * scale).round() as u32).max(1);
        Metrics {
            height: pixels(HEIGHT),
            button_width: pixels(BUTTON_WIDTH),
            icon_size: pixels(ICON_SIZE),
            stroke: pixels(1.0),
            bar_button: pixels(BAR_BUTTON),
            bar_icon: pixels(BAR_ICON),
            bar_stroke: pixels(BAR_STROKE),
            tab_width: pixels(TAB_WIDTH),
            tab_padding: pixels(TAB_PADDING),
            number_width: pixels(NUMBER_WIDTH),
            number_gap: pixels(NUMBER_GAP),
            close_size: pixels(CLOSE_SIZE),
            close_right: pixels(CLOSE_RIGHT),
            close_top: pixels(CLOSE_TOP),
            grip_width: pixels(GRIP_WIDTH),
            marker: pixels(MARKER),
            progress: pixels(PROGRESS),
            color_bar: pixels(COLOR_BAR),
            activity: pixels(ACTIVITY),
            activity_above: pixels(ACTIVITY_ABOVE),
            activity_inset: pixels(ACTIVITY_INSET),
        }
    }

    /// How wide the window buttons are together.
    fn window_buttons(&self) -> u32 {
        Button::FROM_RIGHT.len() as u32 * self.button_width
    }

    /// How far from the left edge of a tab its contents start, and how far
    /// the title does after that where the tab shows a number: the room the
    /// number's box takes.
    pub(super) fn number_box(&self) -> u32 {
        self.number_width + self.number_gap
    }
}

/// What a strip shows left of its window buttons.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Contents {
    /// How many tabs there are.
    pub tabs: usize,
    /// Whether the tab under the pointer has a button to close it.
    pub close_buttons: bool,
}

/// Where everything is in a strip of one width that shows one thing, in
/// pixels from its top-left corner, which is the window's.
///
/// The window buttons are at the right edge whatever the width. In a window
/// too narrow for all three, the left ones are cut off.
///
/// The button for the settings is right before them, where there is room for
/// it. The tabs start at the left edge, each as wide as the next. They are
/// as wide as tabs get while there is room for that, and share what room
/// there is when there is not, however little it comes to. The buttons that
/// open a new tab and list the profiles follow the last of them. The tabs
/// always leave a stretch of the strip plain, and where there is not even
/// room for that stretch and the two buttons, the buttons are left out.
///
/// A tab that is wide enough has a button at its right end that closes it.
/// It is where the pointer is when it is on that tab, and is not there
/// when the strip is told it has none.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Places {
    metrics: Metrics,
    width: u32,
    tabs: usize,
    tab_width: u32,
    /// Whether the tabs have a button to close them: they are wide enough
    /// for one and the strip shows them.
    close: bool,
    /// Where the button that opens a new tab starts, if it is shown, and
    /// the one that lists the profiles after it.
    new_tab: Option<u32>,
    /// Where the button for the settings starts, if it is shown.
    settings: Option<u32>,
}

impl Places {
    /// The places in a strip `width` pixels wide that shows `contents`.
    pub fn new(metrics: Metrics, width: u32, contents: Contents) -> Places {
        // What is left of the window buttons, and of that what the button
        // for the settings leaves.
        let space = u64::from(width.saturating_sub(metrics.window_buttons()));
        let bar_button = u64::from(metrics.bar_button);
        let settings = (space >= bar_button).then(|| (space - bar_button) as u32);
        let space = space - if settings.is_some() { bar_button } else { 0 };

        let plain = u64::from(metrics.grip_width);
        let room = space.saturating_sub(plain + 2 * bar_button);
        let count = contents.tabs;
        let each = (room / (count as u64).max(1)).min(u64::from(metrics.tab_width));
        let taken = count as u64 * each;
        let fits = taken + 2 * bar_button + plain <= space;
        Places {
            metrics,
            width,
            tabs: count,
            tab_width: each as u32,
            // A button on a tab narrower than two of them would cover
            // little else.
            close: contents.close_buttons && each >= 2 * u64::from(metrics.close_size),
            // No further right than the space, which fits in a `u32`.
            new_tab: fits.then_some(taken as u32),
            settings,
        }
    }

    /// What the pixel at (x, y) is. `None` if that pixel is not on the
    /// strip.
    pub fn part_at(&self, x: u32, y: u32) -> Option<Part> {
        let metrics = &self.metrics;
        if x >= self.width || y >= metrics.height {
            return None;
        }
        let in_span = |button: Button| {
            self.span(button).is_some_and(|(left, width)| {
                let left = i64::from(left);
                (left..left + i64::from(width)).contains(&i64::from(x))
            })
        };
        let from_right = (self.width - 1 - x) / metrics.button_width;
        let button = if let Some(&window) = Button::FROM_RIGHT.get(from_right as usize) {
            window
        } else if in_span(Button::Settings) {
            Button::Settings
        } else if u64::from(x) < self.tabs as u64 * u64::from(self.tab_width) {
            let tab = (x / self.tab_width) as usize;
            let rows = metrics.close_top..metrics.close_top + metrics.close_size;
            if rows.contains(&y) && in_span(Button::TabClose(tab)) {
                Button::TabClose(tab)
            } else {
                Button::Tab(tab)
            }
        } else if in_span(Button::NewTab) {
            Button::NewTab
        } else if in_span(Button::Profiles) {
            Button::Profiles
        } else {
            return Some(Part::Grip);
        };
        Some(Part::Button(button))
    }

    /// Where `button` is: its left edge and its width. It is as tall as the
    /// strip, but for the button that closes a tab, which is a square at the
    /// top right of its tab. `None` for one the strip does not have: a tab
    /// beyond the last, a button on a tab that has none, or a button that
    /// there is no room for.
    ///
    /// A window button is always there, left of the window in a strip too
    /// narrow for it.
    pub fn span(&self, button: Button) -> Option<(i32, u32)> {
        let place = |left: i64| i32::try_from(left).unwrap_or(i32::MAX);
        let metrics = &self.metrics;
        let tab_left = |index: usize| {
            let left = index as u64 * u64::from(self.tab_width);
            i64::try_from(left).unwrap_or(i64::MAX)
        };
        match button {
            Button::Tab(index) => {
                (index < self.tabs).then_some((place(tab_left(index)), self.tab_width))
            }
            Button::TabClose(index) => {
                let right = tab_left(index).saturating_add(i64::from(self.tab_width));
                let left = right - i64::from(metrics.close_right + metrics.close_size);
                (self.close && index < self.tabs).then_some((place(left), metrics.close_size))
            }
            Button::NewTab => {
                let left = self.new_tab?;
                Some((place(left.into()), metrics.bar_button))
            }
            Button::Profiles => {
                let left = self.new_tab?;
                Some((
                    place(i64::from(left) + i64::from(metrics.bar_button)),
                    metrics.bar_button,
                ))
            }
            Button::Settings => {
                let left = self.settings?;
                Some((place(left.into()), metrics.bar_button))
            }
            window => {
                let from_right = Button::FROM_RIGHT
                    .iter()
                    .position(|&other| other == window)?;
                let width = i64::from(metrics.button_width);
                let left = i64::from(self.width) - (from_right as i64 + 1) * width;
                Some((place(left), metrics.button_width))
            }
        }
    }

    /// Where the title of the tab at `index` ends at the right: the title
    /// is cut off there. That is the padding of the tab before its right
    /// edge, or the left edge of its button to close it, where it has one.
    /// `None` for a tab that is not there.
    pub fn title_end(&self, index: usize) -> Option<i32> {
        let (left, width) = self.span(Button::Tab(index))?;
        let right = i64::from(left) + i64::from(width);
        let end = match self.span(Button::TabClose(index)) {
            Some((close, _)) => i64::from(close),
            None => right - i64::from(self.metrics.tab_padding),
        };
        Some(i32::try_from(end).unwrap_or(i32::MAX))
    }

    /// How many tabs the strip shows.
    pub fn tabs(&self) -> usize {
        self.tabs
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WINDOW: [Button; 3] = [Button::Minimize, Button::Maximize, Button::Close];

    /// The places of a strip `width` pixels wide at 100% scale that shows
    /// `count` tabs, with no button to close them.
    fn tabbed(width: u32, count: usize) -> Places {
        let contents = Contents {
            tabs: count,
            close_buttons: false,
        };
        Places::new(Metrics::new(1.0), width, contents)
    }

    /// The same for tabs that have a button to close them.
    fn closable(width: u32, count: usize) -> Places {
        let contents = Contents {
            tabs: count,
            close_buttons: true,
        };
        Places::new(Metrics::new(1.0), width, contents)
    }

    fn button(button: Button) -> Option<Part> {
        Some(Part::Button(button))
    }

    /// What every pixel along the middle of the strip is, as runs: each
    /// part with the pixel it starts at.
    fn parts(places: &Places) -> Vec<(u32, Part)> {
        let mut runs: Vec<(u32, Part)> = Vec::new();
        for x in 0..places.width {
            let part = places.part_at(x, 19).unwrap();
            if runs.last().is_none_or(|&(_, last)| last != part) {
                runs.push((x, part));
            }
        }
        runs
    }

    #[test]
    fn the_strip_has_the_sizes_of_the_tab_bar_at_every_scale() {
        let sizes = |scale: f64| {
            let Metrics {
                height,
                button_width,
                icon_size,
                stroke,
                bar_button,
                bar_icon,
                bar_stroke,
                ..
            } = Metrics::new(scale);
            [
                height,
                button_width,
                icon_size,
                stroke,
                bar_button,
                bar_icon,
                bar_stroke,
            ]
        };
        assert_eq!(sizes(1.0), [38, 46, 10, 1, 38, 14, 2]);
        assert_eq!(sizes(1.25), [48, 58, 13, 1, 48, 18, 3]);
        assert_eq!(sizes(1.5), [57, 69, 15, 2, 57, 21, 3]);
        assert_eq!(sizes(2.0), [76, 92, 20, 2, 76, 28, 4]);
        // And those of its tabs.
        let tabs = |scale: f64| {
            let Metrics {
                tab_width,
                tab_padding,
                number_width,
                number_gap,
                close_size,
                close_right,
                close_top,
                grip_width,
                ..
            } = Metrics::new(scale);
            [
                tab_width,
                tab_padding,
                number_width,
                number_gap,
                close_size,
                close_right,
                close_top,
                grip_width,
            ]
        };
        assert_eq!(tabs(1.0), [200, 10, 22, 10, 26, 3, 2, 80]);
        assert_eq!(tabs(2.0), [400, 20, 44, 20, 52, 6, 4, 160]);
        // And the lines and bars on them.
        let bars = |scale: f64| {
            let Metrics {
                marker,
                progress,
                color_bar,
                activity,
                activity_above,
                activity_inset,
                ..
            } = Metrics::new(scale);
            [
                marker,
                progress,
                color_bar,
                activity,
                activity_above,
                activity_inset,
            ]
        };
        assert_eq!(bars(1.0), [2, 3, 3, 2, 4, 10]);
        assert_eq!(bars(2.0), [4, 6, 6, 4, 8, 20]);
        // No scale leaves a part without a size.
        for scale in [0.0, 0.01, -1.0, f64::NAN] {
            let all = sizes(scale)
                .into_iter()
                .chain(tabs(scale))
                .chain(bars(scale));
            assert!(all.into_iter().all(|size| size >= 1), "at {scale}");
        }
    }

    #[test]
    fn the_window_buttons_are_at_the_right_end_in_the_order_windows_has_them() {
        let places = tabbed(800, 0);
        let at = |x: u32| places.part_at(x, 19);
        // The button for the settings is before them.
        assert_eq!(at(661), button(Button::Settings));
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
        assert_eq!(places.part_at(780, 37), button(Button::Close));
        assert_eq!(places.part_at(780, 38), None);
        assert_eq!(places.part_at(20, 38), None);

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
        let at = |width: u32, x: u32| tabbed(width, 0).part_at(x, 10);
        assert_eq!(at(100, 99), button(Button::Close));
        assert_eq!(at(100, 54), button(Button::Close));
        assert_eq!(at(100, 53), button(Button::Maximize));
        assert_eq!(at(100, 8), button(Button::Maximize));
        assert_eq!(at(100, 7), button(Button::Minimize));
        assert_eq!(at(100, 0), button(Button::Minimize));
        assert_eq!(tabbed(100, 0).span(Button::Minimize), Some((-38, 46)));
        assert_eq!(at(30, 0), button(Button::Close));
        assert_eq!(at(0, 0), None);
        // Tabs have no room there either, and are not found, and nor are the
        // other buttons.
        for count in [2, 9] {
            let places = tabbed(100, count);
            assert_eq!(places.part_at(0, 10), button(Button::Minimize));
            assert_eq!(places.span(Button::Tab(0)), Some((0, 0)));
            assert_eq!(places.span(Button::NewTab), None);
            assert_eq!(places.span(Button::Profiles), None);
            assert_eq!(places.span(Button::Settings), None);
        }
    }

    #[test]
    fn the_button_for_the_settings_is_right_before_the_window_buttons() {
        let places = tabbed(1000, 0);
        assert_eq!(places.span(Button::Settings), Some((824, 38)));
        assert_eq!(places.part_at(823, 19), Some(Part::Grip));
        assert_eq!(places.part_at(824, 19), button(Button::Settings));
        assert_eq!(places.part_at(861, 19), button(Button::Settings));
        assert_eq!(places.part_at(862, 19), button(Button::Minimize));
        assert_eq!(places.part_at(830, 0), button(Button::Settings));
        assert_eq!(places.part_at(830, 37), button(Button::Settings));
        // With room for it and the window buttons and nothing else, it is
        // all there is beside them.
        assert_eq!(tabbed(176, 0).span(Button::Settings), Some((0, 38)));
        assert_eq!(tabbed(175, 0).span(Button::Settings), None);
        assert_eq!(tabbed(0, 0).span(Button::Settings), None);
    }

    #[test]
    fn a_few_tabs_are_as_wide_as_tabs_get_and_the_buttons_follow_them() {
        let places = tabbed(1000, 3);
        let expected = [
            (0, Part::Button(Button::Tab(0))),
            (200, Part::Button(Button::Tab(1))),
            (400, Part::Button(Button::Tab(2))),
            (600, Part::Button(Button::NewTab)),
            (638, Part::Button(Button::Profiles)),
            (676, Part::Grip),
            (824, Part::Button(Button::Settings)),
            (862, Part::Button(Button::Minimize)),
            (908, Part::Button(Button::Maximize)),
            (954, Part::Button(Button::Close)),
        ];
        assert_eq!(parts(&places), expected);
        assert_eq!(places.tabs(), 3);
        // Where each is said to be is where it is found.
        for index in 0..3 {
            let span = (200 * index as i32, 200);
            assert_eq!(places.span(Button::Tab(index)), Some(span));
        }
        assert_eq!(places.span(Button::Tab(3)), None);
        assert_eq!(places.span(Button::NewTab), Some((600, 38)));
        assert_eq!(places.span(Button::Profiles), Some((638, 38)));
        // A tab is as tall as the strip.
        assert_eq!(places.part_at(250, 0), button(Button::Tab(1)));
        assert_eq!(places.part_at(250, 37), button(Button::Tab(1)));
        assert_eq!(places.part_at(250, 38), None);
        // With room for four, there they are; a pixel less and they give
        // way.
        assert_eq!(tabbed(1132, 4).span(Button::NewTab), Some((800, 38)));
        assert_eq!(tabbed(1131, 4).span(Button::Tab(0)), Some((0, 199)));
        assert_eq!(tabbed(1131, 4).span(Button::NewTab), Some((796, 38)));
    }

    #[test]
    fn many_tabs_share_the_room_evenly_and_leave_a_stretch_to_hold() {
        // In a strip of 1000 pixels: 138 for the window buttons, 38 for the
        // settings, 80 that stay plain and 76 for the two buttons, which
        // leaves the tabs 668.
        let cases = [
            (3, 200),
            (4, 167),
            (5, 133),
            (6, 111),
            (20, 33),
            (100, 6),
            (668, 1),
        ];
        for (count, each) in cases {
            let places = tabbed(1000, count);
            let last = Button::Tab(count - 1);
            let end = each * count as u32;
            assert_eq!(places.span(Button::Tab(0)), Some((0, each)), "{count}");
            assert_eq!(places.span(last), Some(((end - each) as i32, each)));
            assert_eq!(places.span(Button::NewTab), Some((end as i32, 38)));
            assert_eq!(places.span(Button::Profiles), Some((end as i32 + 38, 38)));
            assert_eq!(places.part_at(end - 1, 19), button(last), "{count}");
            assert_eq!(places.part_at(end, 19), button(Button::NewTab));
            assert_eq!(places.part_at(end + 38, 19), button(Button::Profiles));
            // What is left plain is never less than its eighty pixels.
            let plain = (end + 76..824).map(|x| places.part_at(x, 19));
            assert!(plain.clone().count() >= 80, "{count} tabs");
            assert!(plain.clone().all(|part| part == Some(Part::Grip)));
        }

        // More tabs than pixels for them have no width, and none is found:
        // what they would have had is plain as well.
        let places = tabbed(1000, 669);
        assert_eq!(places.span(Button::Tab(5)), Some((0, 0)));
        assert_eq!(places.span(Button::NewTab), Some((0, 38)));
        assert_eq!(places.part_at(0, 19), button(Button::NewTab));
        assert_eq!(places.part_at(38, 19), button(Button::Profiles));
        assert_eq!(places.part_at(76, 19), Some(Part::Grip));
        for count in [usize::MAX, usize::MAX / 2, 1 << 40] {
            let places = tabbed(1000, count);
            assert_eq!(places.part_at(0, 19), button(Button::NewTab), "{count}");
            assert_eq!(places.span(Button::Tab(count - 1)), Some((0, 0)));
        }
    }

    #[test]
    fn tabs_in_a_narrow_strip_give_way_to_the_stretch_to_hold() {
        // 332 pixels for the window buttons, the settings, the plain
        // stretch and the two buttons: every pixel more is the tabs'.
        let places = tabbed(342, 2);
        assert_eq!(places.span(Button::Tab(1)), Some((5, 5)));
        assert_eq!(places.span(Button::NewTab), Some((10, 38)));
        let places = tabbed(332, 2);
        assert_eq!(places.span(Button::Tab(1)), Some((0, 0)));
        assert_eq!(places.span(Button::NewTab), Some((0, 38)));
        assert_eq!(places.span(Button::Profiles), Some((38, 38)));
        // Narrower than that, and the buttons go too.
        for width in [331, 300, 176, 138, 50, 1, 0] {
            let places = tabbed(width, 2);
            assert_eq!(places.span(Button::NewTab), None, "at {width}");
            assert_eq!(places.span(Button::Profiles), None, "at {width}");
            let found = (0..width).map(|x| places.part_at(x, 19));
            let strip_only = |part: Option<Part>| {
                matches!(part, Some(Part::Grip | Part::Button(Button::Settings)))
                    || matches!(part, Some(Part::Button(Button::Minimize)))
                    || matches!(part, Some(Part::Button(Button::Maximize | Button::Close)))
            };
            assert!(found.into_iter().all(strip_only), "at {width}");
        }
    }

    #[test]
    fn a_tab_has_its_button_to_close_it_at_its_top_right() {
        let places = closable(1000, 3);
        // 200 wide: three pixels from the right edge, 26 wide, and two
        // pixels from the top of the strip, 26 tall.
        assert_eq!(places.span(Button::TabClose(0)), Some((171, 26)));
        assert_eq!(places.span(Button::TabClose(1)), Some((371, 26)));
        assert_eq!(places.span(Button::TabClose(2)), Some((571, 26)));
        assert_eq!(places.span(Button::TabClose(3)), None);
        let close = |x: u32, y: u32| places.part_at(x, y);
        assert_eq!(close(170, 10), button(Button::Tab(0)));
        assert_eq!(close(171, 10), button(Button::TabClose(0)));
        assert_eq!(close(196, 10), button(Button::TabClose(0)));
        assert_eq!(close(197, 10), button(Button::Tab(0)));
        assert_eq!(close(199, 10), button(Button::Tab(0)));
        assert_eq!(close(200, 10), button(Button::Tab(1)));
        assert_eq!(close(171, 1), button(Button::Tab(0)));
        assert_eq!(close(171, 2), button(Button::TabClose(0)));
        assert_eq!(close(171, 27), button(Button::TabClose(0)));
        assert_eq!(close(171, 28), button(Button::Tab(0)));
        assert_eq!(close(580, 15), button(Button::TabClose(2)));

        // The title ends where the button starts, or its padding before the
        // tab ends where there is none.
        assert_eq!(places.title_end(0), Some(171));
        assert_eq!(places.title_end(2), Some(571));
        assert_eq!(places.title_end(3), None);
        assert_eq!(tabbed(1000, 3).title_end(0), Some(190));
        assert_eq!(tabbed(1000, 3).title_end(2), Some(590));
        assert_eq!(tabbed(1000, 3).span(Button::TabClose(0)), None);
        assert_eq!(tabbed(1000, 3).part_at(180, 10), button(Button::Tab(0)));
    }

    #[test]
    fn a_tab_too_narrow_for_its_button_to_close_it_has_none() {
        // The button is 26 wide, and a tab has to be two of them.
        assert!(closable(1000, 12).span(Button::TabClose(0)).is_some());
        assert_eq!(closable(1000, 12).span(Button::Tab(0)), Some((0, 55)));
        assert_eq!(closable(1000, 13).span(Button::Tab(0)), Some((0, 51)));
        assert_eq!(closable(1000, 13).span(Button::TabClose(0)), None);
        assert_eq!(closable(1000, 13).title_end(0), Some(41));
        assert_eq!(closable(1000, 13).part_at(40, 10), button(Button::Tab(0)));
    }

    #[test]
    fn everything_about_the_tabs_grows_with_the_scale() {
        let contents = Contents {
            tabs: 3,
            close_buttons: true,
        };
        let places = Places::new(Metrics::new(2.0), 2000, contents);
        assert_eq!(places.span(Button::Tab(2)), Some((800, 400)));
        assert_eq!(places.span(Button::NewTab), Some((1200, 76)));
        assert_eq!(places.span(Button::Profiles), Some((1276, 76)));
        assert_eq!(places.span(Button::TabClose(0)), Some((342, 52)));
        assert_eq!(places.part_at(1000, 75), button(Button::Tab(2)));
        assert_eq!(places.part_at(1210, 75), button(Button::NewTab));
        assert_eq!(places.part_at(1352, 75), Some(Part::Grip));
        assert_eq!(places.part_at(1000, 76), None);
        assert_eq!(places.part_at(342, 4), button(Button::TabClose(0)));
        assert_eq!(places.part_at(342, 3), button(Button::Tab(0)));
        assert_eq!(places.part_at(342, 55), button(Button::TabClose(0)));
        assert_eq!(places.part_at(342, 56), button(Button::Tab(0)));
    }

    #[test]
    fn every_pixel_of_a_strip_of_any_width_is_something() {
        let counts = [0, 1, 2, 12, 50];
        for width in [0, 1, 45, 46, 138, 139, 175, 176, 331, 332, 333, 400, 1000] {
            for count in counts {
                for close_buttons in [false, true] {
                    let shown = Contents {
                        tabs: count,
                        close_buttons,
                    };
                    let places = Places::new(Metrics::new(1.0), width, shown);
                    for x in 0..width {
                        for y in [0, 2, 14, 27, 28, 37] {
                            let part = places.part_at(x, y);
                            assert!(part.is_some(), "{x} of {width} with {shown:?}");
                            // And a button that is found is where it is said
                            // to be.
                            if let Some(Part::Button(found)) = part {
                                let (left, wide) = places.span(found).unwrap();
                                let (left, x) = (i64::from(left), i64::from(x));
                                assert!((left..left + i64::from(wide)).contains(&x));
                            }
                        }
                    }
                    assert_eq!(places.part_at(width, 0), None);
                }
            }
        }
    }
}
