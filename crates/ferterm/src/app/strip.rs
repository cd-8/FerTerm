//! The strip of the window, which the program draws in place of a title bar
//! from the system. Along the top of the window it has at the left the
//! window's tabs, then the buttons that open a new tab and list the
//! profiles; at the right the button for the settings and the buttons that
//! minimise, maximise and close the window. It looks like the tab bar of the
//! Tabby terminal.
//!
//! The tab bar can be along another edge of the window ([`Position`]). The
//! window buttons are then in a slim bar along the top that also shows the
//! title of the window, and the tabs are in a bar along the bottom, or in a
//! list down the left or the right side that has the buttons that open a
//! tab and list the profiles, and the one for the settings, at its bottom.
//!
//! This module knows what is in the strip, where it is, and how it looks. It
//! knows nothing of a window or a pointer: [`Strip::part_at`] says what a
//! place on the strip is, and whoever follows the pointer says back with
//! [`Strip::mark`] which button it has hold of.
//!
//! Where everything is in a window of one size is worked out in `places`,
//! what the icons look like in `icons`, and which colours the tabs are
//! drawn in, all of them from the theme, in `colors`.

mod colors;
mod icons;
mod places;

use std::io;

use ferterm_core::{Attrs, Cell, Color};

use self::colors::{Colors, darker};
use self::icons::Icon;
pub use self::places::{Contents, Insets, Metrics, Places, Position, Rect};
use super::line::Line;
use crate::render::{Canvas, Fonts, Renderer, Rgb, Theme};

/// The size of the strip's text at 100% scale, in pixels per em. It is the
/// strip's own, whatever the size of the terminals' text.
const TITLE_PX: f64 = 13.0;

/// How far the pointer brings what lies behind a window button toward the
/// colour of its icon, out of 255: while it is on the button, and while it
/// holds the button down.
const HOVER_AMOUNT: u8 = 24;
const PRESSED_AMOUNT: u8 = 48;

/// How far holding the close button down brings its colour back toward the
/// strip's, out of 255.
const CLOSE_PRESSED_AMOUNT: u8 = 64;

/// The icon on the close button while the pointer is on it.
const ON_CLOSE: Rgb = Rgb(0xFF, 0xFF, 0xFF);

/// How much of its tab the bar is that shows a task of unknown length, in
/// percent.
const INDETERMINATE: u64 = 30;

/// A button of the strip: something on it that a click works.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    Minimize,
    /// Maximises the window, or puts a maximised window back as it was.
    Maximize,
    Close,
    /// Opens a new tab: the plus sign after the tabs.
    NewTab,
    /// Lists the profiles a tab can be opened with: the chevron after the
    /// plus sign.
    Profiles,
    /// Opens the settings: the cog before the window buttons.
    Settings,
    /// A tab, which a click selects: the one at this place among the tabs,
    /// counted from 0 at the left.
    Tab(usize),
    /// The button at the right end of a tab that closes it, which the tab
    /// at this place has while the pointer is on the tab.
    TabClose(usize),
}

impl Button {
    /// The window buttons from the right edge of the strip leftwards, which
    /// is the order they are laid out in.
    const FROM_RIGHT: [Button; 3] = [Button::Close, Button::Maximize, Button::Minimize];
}

/// What a place on the strip is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    Button(Button),
    /// The rest of the strip, where the window is taken hold of to move it.
    Grip,
}

/// How a button looks that the pointer has hold of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Look {
    /// The pointer is on the button.
    Hover,
    /// The pointer is on the button and holds it down.
    Pressed,
}

/// How far along something that a tab is busy with is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Progress {
    /// A part of the whole, in percent: 100 or more is all of it.
    Percent(u8),
    /// There is no telling how far: a bar of a fixed part of the tab, which
    /// does not move.
    Indeterminate,
}

/// What a tab shows, besides being a tab: the data the strip is given for
/// each of them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TabLook<'a> {
    /// What the tab is called. One too long for the room it has is cut off,
    /// with an ellipsis for what is missing.
    pub title: &'a str,
    /// Whether the tab shows its number before its title: the place it has
    /// among the tabs, counted from 1.
    pub number: bool,
    /// The colour the user gave the tab.
    pub color: Option<Rgb>,
    /// The tab has printed something since it was last shown. Only a tab
    /// that is not shown shows it.
    pub activity: bool,
    /// How far along something is that the tab is busy with, if it is.
    pub progress: Option<Progress>,
    /// The tab is pinned: where the cross that closes it would be, it shows
    /// a pin, which a click on is a click on the tab.
    pub pinned: bool,
}

impl<'a> TabLook<'a> {
    /// A tab that shows nothing but its number and its title.
    pub fn titled(title: &'a str) -> TabLook<'a> {
        TabLook {
            title,
            number: true,
            color: None,
            activity: false,
            progress: None,
            pinned: false,
        }
    }
}

/// A [`TabLook`] as the strip keeps it.
#[derive(Debug)]
struct Shown {
    title: String,
    number: bool,
    color: Option<Rgb>,
    activity: bool,
    progress: Option<Progress>,
    pinned: bool,
}

impl Shown {
    fn of(look: &TabLook<'_>) -> Shown {
        Shown {
            title: look.title.to_owned(),
            number: look.number,
            color: look.color,
            activity: look.activity,
            progress: look.progress,
            pinned: look.pinned,
        }
    }

    /// Whether it is what `look` says.
    fn is(&self, look: &TabLook<'_>) -> bool {
        self.title == look.title
            && self.number == look.number
            && self.color == look.color
            && self.activity == look.activity
            && self.progress == look.progress
            && self.pinned == look.pinned
    }

    /// Makes it what `look` says, keeping the memory of its title.
    fn update(&mut self, look: &TabLook<'_>) {
        look.title.clone_into(&mut self.title);
        self.number = look.number;
        self.color = look.color;
        self.activity = look.activity;
        self.progress = look.progress;
        self.pinned = look.pinned;
    }
}

/// The strip as it is to be drawn: the size of the window it is in, where its
/// tabs are, the tabs, the state of its buttons, and the font and sizes it is
/// drawn in.
///
/// Setting something to what it already is changes nothing, so the setters
/// can be called whenever the state of things may have changed. Whether a
/// change has to be drawn is what [`Strip::is_stale`] tells.
pub struct Strip {
    metrics: Metrics,
    /// The size of the window, in pixels.
    width: u32,
    height: u32,
    /// The edge of the window that the tab bar is along.
    position: Position,
    /// The title of the window, which the slim bar along the top shows
    /// where there is one.
    window_title: String,
    /// The colours it is drawn in, and the fonts of its text. The colours of
    /// the tabs and their buttons are worked out from the theme as they are
    /// drawn.
    theme: Theme,
    fonts: Fonts,
    /// Draws the numbers and the titles of the tabs: the fonts at the
    /// strip's own size, with the strip's colours as its plain ones.
    text: Renderer,
    /// A number or a title as cells.
    line: Line,
    /// What every tab shows, and which of them is the active one.
    tabs: Vec<Shown>,
    active: usize,
    /// Whether the tab under the pointer has a button to close it.
    close_buttons: bool,
    /// The button the pointer has hold of, if any, and how.
    marked: Option<(Button, Look)>,
    /// The window is maximised, which is what the maximise button shows.
    maximized: bool,
    /// The strip has changed since it was last drawn, or never was.
    stale: bool,
    /// The cells of a number or a title in the colours of its tab. Working
    /// memory of a draw, kept only to be used again.
    cells: Vec<Cell>,
}

impl Strip {
    /// A strip along the top of a window of no size yet, without tabs, for a
    /// display of the given scale, with its text in `fonts` and in the
    /// colours `theme` has for it.
    ///
    /// # Errors
    ///
    /// Fails if the regular face of the fonts cannot be drawn with.
    pub fn new(scale: f64, fonts: Fonts, theme: &Theme) -> io::Result<Strip> {
        Ok(Strip {
            metrics: Metrics::new(scale),
            width: 0,
            height: 0,
            position: Position::default(),
            window_title: String::new(),
            theme: theme.clone(),
            text: text_renderer(scale, &fonts, theme)?,
            fonts,
            line: Line::new(),
            tabs: Vec::new(),
            active: 0,
            close_buttons: true,
            marked: None,
            maximized: false,
            stale: true,
            cells: Vec::new(),
        })
    }

    /// Changes the scale of the display the strip is drawn for, which
    /// changes [`Strip::metrics`]. On an error the strip stays as it was.
    pub fn set_scale(&mut self, scale: f64) -> io::Result<()> {
        // A renderer cannot be resized, so another is made.
        self.text = text_renderer(scale, &self.fonts, &self.theme)?;
        self.metrics = Metrics::new(scale);
        self.stale = true;
        Ok(())
    }

    /// Changes the colours the strip is drawn in, on a display of the given
    /// scale, which is the scale it was last given. On an error the strip
    /// stays as it was.
    pub fn set_theme(&mut self, scale: f64, theme: &Theme) -> io::Result<()> {
        if *theme == self.theme {
            return Ok(());
        }
        self.text = text_renderer(scale, &self.fonts, theme)?;
        self.theme = theme.clone();
        self.stale = true;
        Ok(())
    }

    /// Changes the fonts the strip's text is in, on a display of the given
    /// scale, which is the scale it was last given. On an error the strip
    /// stays as it was.
    pub fn set_fonts(&mut self, scale: f64, fonts: Fonts) -> io::Result<()> {
        self.text = text_renderer(scale, &fonts, &self.theme)?;
        self.fonts = fonts;
        self.stale = true;
        Ok(())
    }

    /// The sizes of the strip at its scale.
    pub fn metrics(&self) -> Metrics {
        self.metrics
    }

    /// Says how large the window is that the strip is in, in pixels. The
    /// strip is as wide as the window; how tall it is, if it is along the
    /// top, is not for the window to say.
    pub fn set_size(&mut self, width: u32, height: u32) {
        if (width, height) != (self.width, self.height) {
            self.width = width;
            self.height = height;
            self.stale = true;
        }
    }

    /// Says which edge of the window the tab bar is along.
    pub fn set_position(&mut self, position: Position) {
        if position != self.position {
            self.position = position;
            self.stale = true;
        }
    }

    /// Which edge of the window the tab bar is along.
    pub fn position(&self) -> Position {
        self.position
    }

    /// Tells the strip the title of the window, which it shows in the slim
    /// bar along the top where it has one. One too long for the room is cut
    /// off, with an ellipsis for what is missing.
    pub fn set_window_title(&mut self, title: &str) {
        if title != self.window_title {
            title.clone_into(&mut self.window_title);
            // Where the title is not shown, nothing changes.
            self.stale |= self.position.has_title_bar();
        }
    }

    /// Tells the strip its tabs: what each shows, from the left, and which
    /// one is the active one, counted from 0. The active one is set apart,
    /// and each title is cut off with an ellipsis where its tab is too
    /// narrow for it.
    ///
    /// Pass all of them every time. The strip keeps what they show and finds
    /// out by itself whether anything it shows is different.
    pub fn set_tabs<'a>(&mut self, looks: impl IntoIterator<Item = TabLook<'a>>, active: usize) {
        let mut changed = active != self.active;
        self.active = active;
        let mut count = 0;
        for look in looks {
            match self.tabs.get_mut(count) {
                Some(shown) if shown.is(&look) => {}
                Some(shown) => {
                    shown.update(&look);
                    changed = true;
                }
                None => {
                    self.tabs.push(Shown::of(&look));
                    changed = true;
                }
            }
            count += 1;
        }
        changed |= count < self.tabs.len();
        self.tabs.truncate(count);
        self.stale |= changed;
    }

    /// Says whether the tab under the pointer has a button to close it.
    /// Where it has none, a click on the tab only selects it.
    pub fn set_close_buttons(&mut self, shown: bool) {
        if shown != self.close_buttons {
            self.close_buttons = shown;
            self.stale = true;
        }
    }

    /// Says which button the pointer has hold of and how, or `None` for
    /// none of them. That button is drawn set apart. A tab that has it, or
    /// whose button to close it has it, is the one that shows that button.
    pub fn mark(&mut self, button: Option<(Button, Look)>) {
        if button != self.marked {
            self.marked = button;
            self.stale = true;
        }
    }

    /// Says whether the window is maximised. The maximise button then shows
    /// that it would put the window back.
    pub fn set_maximized(&mut self, maximized: bool) {
        if maximized != self.maximized {
            self.maximized = maximized;
            self.stale = true;
        }
    }

    /// True when the strip does not look as it was last drawn: its width,
    /// its tabs, the button marked, the maximised state or the scale has
    /// changed since, or it has not been drawn at all.
    ///
    /// The strip does not know what was done to the pixels it was drawn on.
    /// Whoever owns the pixels draws it again when they are new.
    pub fn is_stale(&self) -> bool {
        self.stale
    }

    /// What the pixel at (x, y) of the strip is, whose top-left corner is
    /// the window's: one of its buttons, a tab among them, or the plain
    /// rest. `None` if that pixel is not on the strip.
    ///
    /// This is true to the strip as it has been set, whether or not that
    /// has been drawn yet.
    pub fn part_at(&self, x: u32, y: u32) -> Option<Part> {
        match self.places().part_at(x, y) {
            // A pinned tab shows its pin where the cross would be: that is a
            // place on the tab, and nothing there closes it.
            Some(Part::Button(Button::TabClose(index)))
                if self.tabs.get(index).is_some_and(|tab| tab.pinned) =>
            {
                Some(Part::Button(Button::Tab(index)))
            }
            part => part,
        }
    }

    /// How far along the tab at `index` the pixel at (x, y) is, as a part
    /// of its length from 0 at its first edge to 1 at its last one: left to
    /// right where the tabs are in a bar, and top to bottom where they are
    /// in a list. `None` for a tab that is not there or has no length. The
    /// pixel may be outside the tab.
    pub fn across_tab(&self, index: usize, x: f64, y: f64) -> Option<f64> {
        self.places().across(index, x, y)
    }

    /// How far the point (x, y), in pixels from the window's top-left
    /// corner, is from the part of the strip that holds the tabs. Nothing
    /// for a point on it. The point may be outside the window.
    pub fn distance_to_tabs(&self, x: f64, y: f64) -> f64 {
        self.places().tab_area().distance_to(x, y)
    }

    /// The place in the row of tabs that a tab put down at (x, y) would be
    /// given, if that is on the strip: 0 for before the first tab and the
    /// number of tabs for after the last. `None` for a point that is not on
    /// the strip, which is where another window is not asked for a tab.
    pub fn slot_at(&self, x: f64, y: f64) -> Option<usize> {
        let places = self.places();
        let on_it = places
            .regions()
            .iter()
            .flatten()
            .any(|region| region.distance_to(x, y) <= 0.0);
        on_it.then(|| places.slot_at(x, y))
    }

    /// How many tabs the strip shows.
    pub fn tab_count(&self) -> usize {
        self.tabs.len()
    }

    /// The parts of the window that the strip paints every pixel of when it
    /// is drawn, and nothing but those: the rest of the window is the
    /// panes'.
    pub fn regions(&self) -> [Option<Rect>; 2] {
        self.places().regions()
    }

    /// Draws the strip on a canvas that has all of the window, with the
    /// window's top-left corner at the canvas's. Every pixel of
    /// [`Strip::regions`] is painted, and none outside them.
    pub fn draw(&mut self, canvas: &mut Canvas<'_>) {
        let places = self.places();
        let colors = Colors::of(&self.theme);
        for region in places.regions().into_iter().flatten() {
            let Rect {
                left,
                top,
                width,
                height,
            } = region;
            canvas.fill(left, top, width, height, colors.bar);
        }
        self.draw_title(canvas, &places);
        for index in 0..self.tabs.len() {
            self.draw_tab(canvas, &places, &colors, index);
        }
        self.draw_bar_buttons(canvas, &places, &colors);
        self.draw_window_buttons(canvas, &places);
        self.stale = false;
    }

    /// Where everything is in the strip as it has been set.
    fn places(&self) -> Places {
        let contents = Contents {
            tabs: self.tabs.len(),
            close_buttons: self.close_buttons,
        };
        let size = (self.width, self.height);
        Places::in_window(self.position, self.metrics, size, contents)
    }

    /// The look of `button` if it is the one the pointer has hold of.
    fn look_of(&self, button: Button) -> Option<Look> {
        let (marked, look) = self.marked?;
        (marked == button).then_some(look)
    }

    /// Whether the pointer is on the tab at `index` or on its button to
    /// close it.
    fn has_pointer(&self, index: usize) -> bool {
        let on = |button| matches!(self.marked, Some((marked, _)) if marked == button);
        on(Button::Tab(index)) || on(Button::TabClose(index))
    }

    /// How far down a bar of `height` pixels its text starts, which is in
    /// the middle of it. `None` for text taller than the bar, which would
    /// be painted below it.
    fn text_top(&self, height: u32) -> Option<i32> {
        let (_, cell_height) = self.text.cell_size();
        let space = height.checked_sub(cell_height)?;
        Some((space / 2) as i32)
    }

    /// Draws the title of the window in the slim bar along the top, if the
    /// strip has one and there is room for any of the title.
    fn draw_title(&mut self, canvas: &mut Canvas<'_>, places: &Places) {
        let Some(room) = places.title() else {
            return;
        };
        let Some(top) = self.text_top(room.height) else {
            return;
        };
        let (cell_width, _) = self.text.cell_size();
        let cols = (room.width / cell_width).min(u16::MAX.into()) as u16;
        if cols == 0 {
            return;
        }
        let (fg, bg) = (color(self.theme.strip_text), color(self.theme.strip));
        let cells = self.line.start(&self.window_title, cols);
        self.cells.clear();
        self.cells
            .extend(cells.iter().map(|cell| Cell { fg, bg, ..*cell }));
        let top = room.top.saturating_add(top);
        self.text.draw_cells(canvas, room.left, top, &self.cells);
    }

    /// Draws the tab at `index`: what lies behind it, the line along the
    /// edge of the active one, the bars of its progress, colour and
    /// activity, its number and title, and its pin if it is pinned, or its
    /// button to close it where the pointer is. A tab with no room is not
    /// drawn.
    ///
    /// The line of the active tab is along its top where the tabs are in a
    /// bar, and along the edge that is toward the terminal where they are
    /// in a list. The bar of the colour of a tab is along its bottom in a
    /// bar and along the outer edge in a list.
    fn draw_tab(
        &mut self,
        canvas: &mut Canvas<'_>,
        places: &Places,
        colors: &Colors,
        index: usize,
    ) {
        let Some(tab) = places
            .rect(Button::Tab(index))
            .filter(|tab| tab.width > 0 && tab.height > 0)
        else {
            return;
        };
        let Rect {
            left,
            top: above,
            width,
            height,
        } = tab;
        let metrics = self.metrics;
        let active = index == self.active;
        let position = places.position();
        let shown = &self.tabs[index];
        let (behind, ink) = if active {
            (colors.tinted(shown.color), colors.text)
        } else {
            (colors.bar, colors.dimmed_text)
        };
        // Where a bar of `thick` pixels is that lies `up` pixels above the
        // bottom edge of the tab.
        let bar_top =
            |thick: u32, up: u32| above.saturating_add_unsigned(height.saturating_sub(thick + up));
        // Where a bar of `thick` pixels is that is along the right edge of
        // the tab.
        let right_edge = |thick: u32| left.saturating_add_unsigned(width.saturating_sub(thick));

        if active {
            canvas.fill(left, above, width, height, behind);
            match position {
                Position::Top | Position::Bottom => {
                    canvas.fill(left, above, width, metrics.marker, colors.indicator);
                }
                Position::Left => {
                    let edge = right_edge(metrics.marker);
                    canvas.fill(edge, above, metrics.marker, height, colors.indicator);
                }
                Position::Right => {
                    canvas.fill(left, above, metrics.marker, height, colors.indicator);
                }
            }
        }
        if let Some(progress) = shown.progress {
            let part = match progress {
                Progress::Percent(percent) => u64::from(percent.min(100)),
                Progress::Indeterminate => INDETERMINATE,
            };
            let reach = (u64::from(width) * part / 100) as u32;
            canvas.fill(left, above, reach, metrics.progress, colors.progress);
        }
        if let Some(color) = shown.color {
            let thick = metrics.color_bar;
            match position {
                Position::Top | Position::Bottom => {
                    canvas.fill(left, bar_top(thick, 0), width, thick, color);
                }
                Position::Left => canvas.fill(left, above, thick, height, color),
                Position::Right => canvas.fill(right_edge(thick), above, thick, height, color),
            }
        }
        // The tab that is shown has been looked at.
        if shown.activity && !active {
            let inset = metrics.activity_inset;
            let top = bar_top(metrics.activity, metrics.activity_above);
            let across = width.saturating_sub(2 * inset);
            let from = left.saturating_add_unsigned(inset);
            canvas.fill(from, top, across, metrics.activity, colors.activity);
        }

        if let Some(down) = self.text_top(height) {
            let top = above.saturating_add(down);
            // The title is cut off where its tab ends, or where its button
            // to close it starts.
            let end = places.title_end(index).unwrap_or(left);
            let (cell_width, _) = self.text.cell_size();
            let mut start = left.saturating_add_unsigned(metrics.tab_padding);
            let mut draw = |text: &str, from: i32, room: i32, ink: Rgb, bold: bool| {
                let cols = (room.max(0) as u32 / cell_width).min(u16::MAX.into()) as u16;
                if cols == 0 {
                    return;
                }
                let attrs = if bold { Attrs::BOLD } else { Attrs::empty() };
                let (fg, bg) = (color(ink), color(behind));
                let cells = self.line.start(text, cols);
                self.cells.clear();
                self.cells.extend(cells.iter().map(|cell| Cell {
                    fg,
                    bg,
                    attrs: cell.attrs | attrs,
                    ..*cell
                }));
                self.text.draw_cells(canvas, from, top, &self.cells);
            };
            if shown.number {
                let number = (index + 1).to_string();
                let room = metrics.number_width as i32;
                let dim = colors.number(behind, ink);
                // A tab too narrow for it has no title either.
                if start.saturating_add(room) <= end {
                    draw(&number, start, room, dim, true);
                }
                start = start.saturating_add_unsigned(metrics.number_box());
            }
            draw(&shown.title, start, end.saturating_sub(start), ink, false);
        }

        if shown.pinned {
            self.draw_pin(canvas, places, index, ink);
        } else if self.has_pointer(index) {
            self.draw_close(canvas, places, index, (behind, ink));
        }
    }

    /// Draws the pin of the tab at `index`, which is pinned, where the button
    /// that closes the tab would be, in `ink`, the colour of its title.
    fn draw_pin(&self, canvas: &mut Canvas<'_>, places: &Places, index: usize, ink: Rgb) {
        let Some(button) = places.rect(Button::TabClose(index)) else {
            return;
        };
        let metrics = self.metrics;
        let (x, y) = centred(button, metrics.icon_size);
        let size = metrics.icon_size;
        icons::draw(canvas, Icon::Pin, x, y, size, metrics.stroke, ink);
    }

    /// Draws the button that closes the tab at `index`, if the tab has one.
    /// The tab has `behind` behind it and `ink` for its title, which is the
    /// colour of the cross.
    fn draw_close(
        &self,
        canvas: &mut Canvas<'_>,
        places: &Places,
        index: usize,
        (behind, ink): (Rgb, Rgb),
    ) {
        let Some(button) = places.rect(Button::TabClose(index)) else {
            return;
        };
        let metrics = self.metrics;
        let look = self.look_of(Button::TabClose(index));
        if look.is_some() {
            // Darker than what lies behind it, which is the tab.
            let Rect {
                left,
                top,
                width,
                height,
            } = button;
            canvas.fill(left, top, width, height, darker(behind, look));
        }
        let (x, y) = centred(button, metrics.icon_size);
        icons::draw(
            canvas,
            Icon::Close,
            x,
            y,
            metrics.icon_size,
            metrics.stroke,
            ink,
        );
    }

    /// Draws the buttons after the tabs, and the one for the settings: each
    /// a little darker than the strip while the pointer is on it, with its
    /// icon in the middle.
    fn draw_bar_buttons(&self, canvas: &mut Canvas<'_>, places: &Places, colors: &Colors) {
        let metrics = self.metrics;
        let buttons = [
            (Button::NewTab, Icon::Plus),
            (Button::Profiles, Icon::Profiles),
            (Button::Settings, Icon::Settings),
        ];
        for (button, icon) in buttons {
            // Left out where there is no room.
            let Some(rect) = places.rect(button) else {
                continue;
            };
            let behind = darker(colors.bar, self.look_of(button));
            if behind != colors.bar {
                canvas.fill(rect.left, rect.top, rect.width, rect.height, behind);
            }
            let (x, y) = centred(rect, metrics.bar_icon);
            let (size, stroke) = (metrics.bar_icon, metrics.bar_stroke);
            icons::draw(canvas, icon, x, y, size, stroke, colors.icon);
        }
    }

    /// Draws the buttons that minimise, maximise and close the window.
    fn draw_window_buttons(&self, canvas: &mut Canvas<'_>, places: &Places) {
        let metrics = self.metrics;
        let maximize = if self.maximized {
            Icon::Restore
        } else {
            Icon::Maximize
        };
        let buttons = [
            (Button::Minimize, Icon::Minimize),
            (Button::Maximize, maximize),
            (Button::Close, Icon::Close),
        ];
        for (button, icon) in buttons {
            let Some(rect) = places.rect(button) else {
                continue;
            };
            let (behind, ink) = self.window_button_colors(button);
            if behind != self.theme.strip {
                canvas.fill(rect.left, rect.top, rect.width, rect.height, behind);
            }
            let (x, y) = centred(rect, metrics.icon_size);
            icons::draw(canvas, icon, x, y, metrics.icon_size, metrics.stroke, ink);
        }
    }

    /// The colours of the window button `button` as the pointer has hold of
    /// it or not: what lies behind it, and its icon.
    fn window_button_colors(&self, button: Button) -> (Rgb, Rgb) {
        let theme = &self.theme;
        let (ground, ink) = (theme.strip, theme.strip_text);
        match (button, self.look_of(button)) {
            (_, None) => (ground, ink),
            (Button::Close, Some(Look::Hover)) => (theme.close_hover, ON_CLOSE),
            (Button::Close, Some(Look::Pressed)) => {
                let behind = theme.close_hover.mix(ground, CLOSE_PRESSED_AMOUNT);
                (behind, ON_CLOSE)
            }
            (_, Some(Look::Hover)) => (ground.mix(ink, HOVER_AMOUNT), ink),
            (_, Some(Look::Pressed)) => (ground.mix(ink, PRESSED_AMOUNT), ink),
        }
    }
}

/// Where the top-left corner is of a square of `side` pixels in the middle
/// of `rect`, on whole pixels.
fn centred(rect: Rect, side: u32) -> (i32, i32) {
    let inset = |length: u32| (length.saturating_sub(side) / 2) as i32;
    (
        rect.left.saturating_add(inset(rect.width)),
        rect.top.saturating_add(inset(rect.height)),
    )
}

/// `rgb` as the colour of a cell.
fn color(Rgb(red, green, blue): Rgb) -> Color {
    Color::Rgb(red, green, blue)
}

/// A renderer for the strip's text on a display of the given scale: in
/// `fonts`, whose files it shares, with the strip's colours of `theme` as
/// its plain ones, so that plain cells come out as the title should.
fn text_renderer(scale: f64, fonts: &Fonts, theme: &Theme) -> io::Result<Renderer> {
    let theme = Theme {
        foreground: theme.strip_text,
        background: theme.strip,
        ..theme.clone()
    };
    let font_px = (TITLE_PX * scale) as f32;
    Renderer::new(fonts.clone(), font_px, theme).map_err(io::Error::other)
}

#[cfg(test)]
pub(super) mod tests;
