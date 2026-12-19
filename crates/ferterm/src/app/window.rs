//! The window, and how a frame gets into it.
//!
//! A [`View`] is the one thing that touches the windowing system's window and
//! the surface its pixels are presented through. It keeps the [`Frame`] the
//! same size as the window and sizes everything in it to the display.
//!
//! The picture is in memory once: in the surface's own pixels, which the
//! view lends to the frame for each draw. The frame decides what to paint
//! there. The view only says whether the pixels are still those of the draw
//! before, and puts on the screen what the frame says it painted. It puts
//! all of the picture there when the system has lost some of it, which
//! `exposure` tells, and once more a moment after, which makes up for a
//! present that the system lost without saying so.
//!
//! The window has no title bar or border from the system: the strip the
//! frame draws stands in for them. So the view also carries the mouse to
//! where it is made sense of, in `pointer`, and does to the window what
//! comes back: minimise it, maximise it, move it, resize it. What a click
//! asks for beyond that, it hands on as a [`Request`].
//!
//! The window can be more than a window that is opened and stays where it
//! is, as the settings ask ([`Options`]) and the commands say: it can be
//! docked to an edge of the screen, with the part of the screen it takes
//! worked out in `dock`, above the others, over the whole screen, and let
//! what is behind it show through (`opacity`). It can be put off the screen
//! and brought back, which is what the global hotkey does to it
//! ([`View::toggle_visibility`]). Each time it is brought back it is put
//! against its edge again, on the monitor that the pointer is on
//! (`screen`). Another window is one more of the program's, which has its
//! own view and its own tabs, and a tab can be dragged out of the strip
//! to be one: see [`Request::TearOff`].
//!
//! Where the window was and how big it was, which the program keeps for its
//! next run, is followed as the window moves and is resized, and put back
//! when the window is opened (`place`).

mod dock;
mod embed;
mod exposure;
mod icon;
mod opacity;
mod place;
mod pointer;
mod screen;

pub use self::dock::Side;

use std::num::NonZeroU32;
use std::time::{Duration, Instant};

use ferterm_core::{MouseButton as Pressed, MouseKind, Size, Terminal};
use softbuffer::{Context, SoftBufferError, Surface};
use winit::dpi::{PhysicalPosition, PhysicalSize};
use winit::event::{ElementState, MouseButton, MouseScrollDelta};
use winit::event_loop::{ActiveEventLoop, OwnedDisplayHandle};
use winit::window::{
    CursorIcon, Fullscreen, ResizeDirection, UserAttentionType, Window, WindowAttributes, WindowId,
    WindowLevel,
};

use self::exposure::Exposure;
use self::place::{Shape, Tracker};
use self::pointer::{Action, Pointer};
use super::area::Area;
use super::frame::{Edge, Frame, PaneView, Pixels, Rect, Target};
use super::mouse::{Event, Place, PointerShape};
use super::strip::{Position, TabLook};
use crate::git_panel::Bounds;
use crate::render::{Fonts, Theme};
use crate::state;

/// The least time between two draws: one frame of a 60 Hz display. Output
/// that arrives faster is drawn together.
const FRAME_INTERVAL: Duration = Duration::from_micros(16_667);

/// How long after the system needed all of the picture it is given all of
/// it once more: after the window was shown, uncovered or given another
/// size.
///
/// At those moments the system sets up the surface that the window is
/// shown from. What is presented while that is under way can be lost, when
/// something holds the system up, as another program copying the window's
/// pixels does, and the system does not ask for it again. Presenting all of
/// the picture once the surface is there puts that right. So a draw is due
/// this long after ([`View::redraw_due`]), and until it has been made every
/// present is of all of the picture.
const SETTLE: Duration = Duration::from_millis(500);

/// How many lines of text a notch of the wheel is. It is what a touchpad's
/// pixels are counted in, and what a mouse wheel scrolls by.
const LINES_PER_NOTCH: f64 = 3.0;

/// How far from the strip a tab is dragged to be torn off, in pixels at 100%
/// scale: about the height of the strip. Less than that is a tab moved
/// along it, with a little to spare for a hand that does not keep to it.
const TEAR_DISTANCE: f64 = 30.0;

/// The part of the window's width that the git panel takes until its line is
/// moved.
const GIT_PANEL_SHARE: f32 = 0.45;

/// What the window is asked to be, by the settings: where it is put, whether
/// it is kept above the others, how much of it shows, and which edge its tab
/// bar is along. The default is a window that is none of the first three,
/// with its tab bar along the top.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Options {
    /// The side of the screen that the window is put against, each time it
    /// is shown, and the part of the screen it takes across that side. A
    /// window that is docked is above the others whatever else is asked.
    /// `None` leaves the window where it is, in the size it has.
    pub dock: Option<(Side, f32)>,
    /// The window is above the others from the start.
    pub always_on_top: bool,
    /// How much of the window shows, from 0 to 1. At 1 the window is a
    /// solid one, and as it was before there was such a thing.
    pub opacity: f32,
    /// The edge of the window that the tab bar is along.
    pub tab_position: Position,
}

impl Default for Options {
    fn default() -> Options {
        Options {
            dock: None,
            always_on_top: false,
            opacity: 1.0,
            tab_position: Position::default(),
        }
    }
}

/// What a click in the window asks for that is not the window's own to do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Request {
    /// Close the window, as when the system asks for that.
    Close,
    /// Open a new tab.
    NewTab,
    /// Show the tab at this place among the tabs the view was last told
    /// of, counted from 0 at the left.
    SelectTab(usize),
    /// The mouse did something in the panes, or between them, which is the
    /// session's to make sense of: where, and what, in cells of the grid.
    Mouse(Event),
    /// Close the tab at this place among the tabs the view was last told
    /// of, which may not be the one shown.
    CloseTab(usize),
    /// Ask for a new name for the tab at this place among the tabs the view
    /// was last told of.
    RenameTab(usize),
    /// Show the menu of the tab at this place among the tabs the view was
    /// last told of.
    TabMenu(usize),
    /// Move the tab at the first place among the tabs the view was last
    /// told of to the second: the pointer has dragged it there. The tabs
    /// the view shows are as they were until it is told of the new row.
    MoveTab(usize, usize),
    /// The tab at this place among the tabs the view was last told of was
    /// dragged out of the strip and let go of, at `at` on the screen, in
    /// pixels: it is to leave the window, for another one if there is one
    /// there, or else for one of its own.
    TearOff { tab: usize, at: (i32, i32) },
    /// List the profiles that a tab can be opened with.
    ChooseProfile,
    /// Open the settings.
    OpenSettings,
}

/// The program's window, showing the panes of a tab under a strip of its
/// own.
///
/// The setters do nothing when given what the view already has, so they can
/// be called after every event with the current state of things.
pub struct View {
    /// Owns the window, which is reached through `surface.window()`, and
    /// the pixels of the picture, which are lent to the frame to draw in.
    surface: Surface<OwnedDisplayHandle, Window>,
    frame: Frame,
    /// Since when the screen may not show the picture as the surface has
    /// it: when the system last wanted all of the picture, when presenting
    /// failed, or when the window was created. Every present is of all of
    /// the picture until one is made `SETTLE` after this, which a draw is
    /// due for then, and that one makes it `None`.
    unsettled: Option<Instant>,
    /// What a draw painted, as the surface takes it: working memory.
    painted: Vec<softbuffer::Rect>,
    /// The title and the input-method setting as last given to the window.
    title: String,
    ime_allowed: bool,
    /// When the window was last drawn, if it ever was.
    drawn: Option<Instant>,
    /// Where the pointer is, in pixels from the window's top-left corner,
    /// or `None` while it is not over the window.
    pointer_at: Option<PhysicalPosition<f64>>,
    /// What the pointer has hold of in the window.
    pointer: Pointer,
    /// The cell of the grid that the pointer was last in, which is where it
    /// was when it left the window.
    pointer_place: Place,
    /// What the pointer last did in the panes, as told by the request that
    /// said so: the cell and the kind of motion. The same is not told twice.
    last_motion: Option<(Place, MouseKind)>,
    /// The shape that the session has asked for over the panes, which is
    /// the one the pointer has while it is over them.
    pane_cursor: Option<PointerShape>,
    /// The shape the pointer was last given.
    cursor: CursorIcon,
    /// What the window was asked to be when it was opened.
    options: Options,
    /// Whether the user has the window above the others: what the options
    /// ask for, until the command that toggles it is run. A docked window
    /// is above the others besides.
    always_on_top: bool,
    /// The size and place that the window last had of its own, and whether
    /// it fills the screen: what is kept for the next run.
    place: Tracker,
    /// The part of the width that the git panel takes, or took when it was
    /// last there.
    git_panel_share: f32,
}

impl View {
    /// Creates the window, not yet shown, sized to hold `grid` cells of text
    /// at `font_px` pixels per em at 100% scale under its strip. Its text
    /// is drawn in `fonts` and all of it in the colours of `theme`. Call
    /// [`View::show`] once there is something to show in it.
    ///
    /// The window is what `options` ask for. One that is docked is put
    /// against its edge, and has the size of that and not of `grid`.
    ///
    /// The window may come out another size than asked for, on a small
    /// screen for one: [`View::grid_size`] says what fits.
    ///
    /// # Errors
    ///
    /// Fails with a message for the user if the fonts cannot be drawn with,
    /// or the window or its surface cannot be created.
    pub fn open(
        event_loop: &ActiveEventLoop,
        fonts: Fonts,
        font_px: f32,
        theme: Theme,
        grid: Size,
        options: Options,
    ) -> Result<View, String> {
        let on_top = options.always_on_top || options.dock.is_some();
        let window = event_loop
            .create_window(attributes(on_top))
            .map_err(|error| format!("cannot open a window: {error}"))?;
        opacity::apply(&window, options.opacity);
        // Only the window knows which display it is on, and so its scale.
        let scale = window.scale_factor();
        let mut frame = Frame::new(fonts, font_px, theme, scale)
            .map_err(|error| format!("cannot draw with the font: {error}"))?;
        // Before the window is sized for the grid, which the bars are part of.
        frame.set_tab_position(options.tab_position);

        let (width, height) = frame.size_of(grid);
        let docked = options
            .dock
            .and_then(|(side, part)| dock_to(&window, side, part));
        let wanted = docked.unwrap_or(PhysicalSize::new(width, height));
        // Where the size is not applied at once, it arrives as a `Resized`
        // event later.
        let size = window
            .request_inner_size(wanted)
            .unwrap_or_else(|| window.inner_size());
        frame.resize(size.width, size.height);

        let surface = Context::new(event_loop.owned_display_handle())
            .and_then(|context| Surface::new(&context, window))
            .map_err(|error| format!("cannot draw in the window: {error}"))?;
        let mut view = View {
            surface,
            frame,
            unsettled: Some(Instant::now()),
            painted: Vec::new(),
            title: String::new(),
            ime_allowed: false,
            drawn: None,
            pointer_at: None,
            pointer: Pointer::new(),
            pointer_place: Place::new(0, 0),
            last_motion: None,
            pane_cursor: None,
            cursor: CursorIcon::Default,
            options,
            always_on_top: options.always_on_top,
            place: Tracker::default(),
            git_panel_share: GIT_PANEL_SHARE,
        };
        view.track();
        Ok(view)
    }

    /// Opens the window as it was when the program last ran, as `saved`
    /// says: its size, kept to what a monitor can show, its place if some of
    /// it is on a monitor now, and whether it fills the screen. Does
    /// nothing for a docked window, which is where its edge puts it. Call it
    /// before the window is shown, and ask [`View::grid_size`] after.
    pub fn restore_place(&mut self, saved: &state::Window) {
        if self.options.dock.is_some() {
            return;
        }
        let window = self.window();
        let monitors: Vec<dock::Bounds> = window
            .available_monitors()
            .map(|monitor| {
                let (position, size) = (monitor.position(), monitor.size());
                dock::Bounds {
                    x: position.x,
                    y: position.y,
                    width: size.width,
                    height: size.height,
                }
            })
            .collect();
        let (size, position) = place::fit(saved, &monitors);
        // The place first, for the size is then that of the monitor that
        // the window is to be on.
        if let Some((x, y)) = position {
            window.set_outer_position(PhysicalPosition::new(x, y));
        }
        let wanted = PhysicalSize::new(size.0, size.1);
        let granted = window
            .request_inner_size(wanted)
            .unwrap_or_else(|| window.inner_size());
        if saved.maximised {
            window.set_maximized(true);
        }
        self.frame.resize(granted.width, granted.height);
        // What the file said is what the window is, until the system says
        // otherwise.
        self.place.note(Shape::Plain, size, position);
        if saved.maximised {
            self.place.note(Shape::Maximised, size, None);
        }
    }

    /// The size and place of the window, and whether it fills the screen,
    /// as they are to be kept for the next run. `None` for a docked window,
    /// which is where its edge puts it, and before anything is known of it.
    pub fn place(&self) -> Option<state::Window> {
        match self.options.dock {
            Some(_) => None,
            None => self.place.window(),
        }
    }

    /// What the system calls the window, which the events that are for it
    /// say.
    pub fn id(&self) -> WindowId {
        self.window().id()
    }

    /// Whether the window is docked against an edge of the screen, as the
    /// settings ask.
    pub fn is_docked(&self) -> bool {
        self.options.dock.is_some()
    }

    /// The size and place for a window that is made from this one and is
    /// put beside it: as big, and a little down and to the right. `None`
    /// until the size of this one is known.
    pub fn place_beside(&self) -> Option<state::Window> {
        let scale = self.window().scale_factor();
        self.place.window().map(|own| place::cascaded(&own, scale))
    }

    /// The size and place for a window that a tab of this one is torn off
    /// to, when the tab is let go of at `pointer` on the screen: as big,
    /// and with the pointer over its strip. `None` until the size of this
    /// one is known.
    pub fn place_for_torn(&self, pointer: (i32, i32)) -> Option<state::Window> {
        let scale = self.window().scale_factor();
        self.place
            .window()
            .map(|own| place::torn_to(&own, pointer, scale))
    }

    /// The place in the row of tabs of this window that a tab let go of at
    /// `at` on the screen would be put in, if that is on the strip of this
    /// window and the window is on the screen: 0 for before the first tab
    /// and the number of tabs for after the last.
    pub fn tab_slot_at(&self, at: (i32, i32)) -> Option<usize> {
        let window = self.window();
        if window.is_visible() == Some(false) || window.is_minimized() == Some(true) {
            return None;
        }
        let origin = window.inner_position().ok()?;
        let x = f64::from(at.0) - f64::from(origin.x);
        let y = f64::from(at.1) - f64::from(origin.y);
        self.frame.tab_slot_at(x, y)
    }

    /// Brings the window to the front, with the keyboard: where it was
    /// minimised, back, and where it was off the screen, on it. Draw right
    /// after, as for [`View::reveal`], which this is not: a window that is
    /// docked is left where it is.
    pub fn raise(&mut self) {
        let window = self.window();
        if window.is_minimized() == Some(true) {
            window.set_minimized(false);
        }
        window.set_visible(true);
        self.keep_opacity();
        self.window().focus_window();
        self.unsettled = Some(Instant::now());
    }

    /// The window has been moved, or resized: takes in what it now is.
    pub fn moved(&mut self) {
        self.track();
    }

    /// Asks the window what it is, for [`View::place`]. A window that is
    /// minimised, or fills all of the screen, is not what it is when put
    /// back.
    fn track(&mut self) {
        let window = self.window();
        let size = window.inner_size();
        let shape = if window.is_minimized() == Some(true) || window.fullscreen().is_some() {
            Shape::Away
        } else if window.is_maximized() {
            Shape::Maximised
        } else {
            Shape::Plain
        };
        let position = window.outer_position().ok().map(|at| (at.x, at.y));
        self.place.note(shape, (size.width, size.height), position);
    }

    /// Puts the window on the screen. Draw right after: until the first
    /// draw the window has nothing of its own to show there.
    pub fn show(&self) {
        self.window().set_visible(true);
        self.keep_opacity();
    }

    /// Takes the window off the screen. It stays there until the view is
    /// dropped or shown again.
    pub fn hide(&self) {
        self.window().set_visible(false);
        self.keep_opacity();
    }

    /// What the global hotkey does to the window: puts it off the screen if
    /// it is on it and in front, which is where the keyboard is, and
    /// otherwise brings it back, whether it was off the screen, minimised or
    /// only behind other windows. Returns true if it was brought back, and
    /// so has to be drawn, as [`View::reveal`] says.
    pub fn toggle_visibility(&mut self) -> bool {
        let window = self.window();
        let visible = window.is_visible() != Some(false);
        let minimised = window.is_minimized() == Some(true);
        if hides(visible, minimised, window.has_focus()) {
            self.hide();
            false
        } else {
            self.reveal();
            true
        }
    }

    /// Brings the window back to the screen, in front, with the keyboard.
    ///
    /// A minimised window is restored, and a docked one is put against its
    /// edge of the monitor that the pointer is on, as big as the settings
    /// say, whatever place and size the user had given it since. A window
    /// that fills the screen is left as it is. Draw right after, and give
    /// the panes the grid that fits: the window may have another size and
    /// the picture was not painted while it was off the screen.
    pub fn reveal(&mut self) {
        let window = self.window();
        if window.is_minimized() == Some(true) {
            window.set_minimized(false);
        }
        if let Some((side, part)) = self.options.dock
            && window.fullscreen().is_none()
        {
            // A maximised window has no place of its own to be put in.
            if window.is_maximized() {
                window.set_maximized(false);
            }
            if let Some(size) = dock_to(window, side, part) {
                // Applied at once where it can be, and told by an event
                // otherwise, which `resized` is then called for.
                let _ = window.request_inner_size(size);
            }
        }
        window.set_visible(true);
        self.keep_opacity();
        // A hotkey has just been pressed, so the program may be given the
        // keyboard. Where that is not so the system has its own say.
        self.window().focus_window();
        // What the screen shows of the window is not what it was when the
        // window went: it has to be given all of the picture.
        self.unsettled = Some(Instant::now());
        self.resized();
    }

    /// Keeps the window above all others, or lets others cover it again.
    /// A docked window is above them in any case, so for it nothing shows.
    pub fn toggle_always_on_top(&mut self) {
        self.always_on_top = !self.always_on_top;
        let on_top = self.always_on_top || self.options.dock.is_some();
        self.window().set_window_level(level(on_top));
        self.keep_opacity();
    }

    /// Has the window fill the screen it is on, without a border, or puts
    /// it back as it was.
    pub fn toggle_fullscreen(&mut self) {
        let window = self.window();
        let fullscreen = match window.fullscreen() {
            Some(_) => None,
            None => Some(Fullscreen::Borderless(None)),
        };
        window.set_fullscreen(fullscreen);
        self.keep_opacity();
    }

    /// Has the button of the window in the taskbar flash until the window has
    /// the keyboard, without bringing the window to the front or taking the
    /// keyboard from the program that has it. Nothing happens if the window
    /// has the keyboard already.
    pub fn request_attention(&self) {
        self.window()
            .request_user_attention(Some(UserAttentionType::Informational));
    }

    /// Makes room for the git panel right of the panes, or gives the panes
    /// its room back: which of [`View::grid_sizes`] they have.
    pub fn show_git_panel(&mut self, shown: bool) {
        if shown != self.frame.panel_line().is_some() {
            self.frame.set_panel(shown.then_some(self.git_panel_share));
            let _ = self.follow_pointer();
        }
    }

    /// Moves the line of the git panel by `cols` cells, to the right for a
    /// number that is greater than 0, as far as there is room.
    /// [`View::grid_sizes`] change with that.
    pub fn move_git_panel_line(&mut self, cols: i32) {
        if let Some(line) = self.frame.panel_line() {
            let by = f64::from(cols) * f64::from(self.frame.cell_size().0);
            self.put_git_panel_line(f64::from(line) + by);
        }
    }

    /// Moves the line of the git panel to `x`, in pixels from the left.
    fn put_git_panel_line(&mut self, x: f64) {
        if let Some(share) = self.frame.move_panel_line(x) {
            self.git_panel_share = share;
        }
    }

    /// Whether the pointer is where it can take hold of the line of the git
    /// panel.
    pub fn is_on_git_panel_line(&self) -> bool {
        self.pointer.over() == Some(Target::PanelLine)
    }

    /// Where in the window the git panel is, if there is one.
    pub fn git_panel_bounds(&self) -> Option<Bounds> {
        let place = self.frame.panel_window()?;
        Some(Bounds {
            x: place.left,
            y: place.top,
            width: place.width,
            height: place.height,
        })
    }

    /// The number of the native window, for a program that puts a window of
    /// its own in it. `None` where that cannot be done.
    pub fn handle(&self) -> Option<isize> {
        embed::handle(self.window())
    }

    /// Takes the keyboard back from a window inside this one, if one of
    /// them has it.
    pub fn take_keyboard(&self) {
        embed::take_keyboard(self.window());
    }

    /// Whether a window inside this one has the keyboard, and the user works
    /// in it.
    pub fn has_lent_keyboard(&self) -> bool {
        embed::has_lent_keyboard(self.window())
    }

    /// Whether the window is the one the user works in, be it in a window
    /// inside it.
    pub fn is_in_front(&self) -> bool {
        embed::is_in_front(self.window())
    }

    /// How many cells of text fit in the window, which is the grid its panes
    /// share: in a tab without a git panel, and beside one.
    pub fn grid_sizes(&self) -> (Size, Size) {
        self.frame.grid_sizes(self.git_panel_share)
    }

    /// Tells the view that the window has changed size.
    ///
    /// The size is asked of the window and not taken from what told of the
    /// change, which can be old news: a window is sized more than once while
    /// it is created, and the reports of that arrive when it has long had
    /// its last size. Following them would draw at sizes the window never
    /// shows, and put the terminal through them.
    ///
    /// A size of nothing, which is what a minimised window has, is ignored:
    /// following it would shrink the terminal to one cell and cut off its
    /// contents for good.
    pub fn resized(&mut self) {
        self.keep_opacity();
        let PhysicalSize { width, height } = self.window().inner_size();
        if width > 0 && height > 0 {
            self.frame.resize(width, height);
            // A window is maximised or put back by a change of its size, so
            // this is when to ask which of the two it is.
            self.frame.set_maximized(self.window().is_maximized());
            self.follow_pointer();
        }
        self.track();
    }

    /// Tells the view the scale of the display the window is now on, which
    /// everything in the window is sized by.
    pub fn set_scale(&mut self, scale: f64) {
        // The frame keeps its old sizes then, which is still a usable window.
        if let Err(error) = self.frame.set_scale(scale) {
            eprintln!("ferterm: cannot follow the scale of the display: {error}");
        }
        self.follow_pointer();
    }

    /// Changes the colours everything in the window is drawn in: the cells,
    /// the strip and the space around them. The window is drawn again in
    /// them, which [`View::is_stale`] says.
    pub fn set_theme(&mut self, theme: Theme) {
        // The frame keeps its old colours then, which is still a usable
        // window.
        if let Err(error) = self.frame.set_theme(theme) {
            eprintln!("ferterm: cannot change the colours: {error}");
        }
    }

    /// Changes the fonts all text in the window is drawn in. The window
    /// keeps its size, so [`View::grid_size`] changes with the size of a
    /// cell.
    pub fn set_fonts(&mut self, fonts: Fonts) {
        // The frame keeps its old fonts then, which is still a usable
        // window.
        if let Err(error) = self.frame.set_fonts(fonts) {
            eprintln!("ferterm: cannot change the fonts: {error}");
        }
    }

    /// Changes what the window is asked to be besides its size, as far as
    /// it can be changed while it is there: how much of it shows, whether
    /// it is above the others, and which edge its tab bar is along, all at
    /// once. Whether it is docked, and to which side and with how much of
    /// the screen, is looked at the next time the window is brought back by
    /// [`View::reveal`], which is where it is put. The window is not moved
    /// now.
    ///
    /// A new place for the tab bar changes the grid of cells that fits the
    /// window, so the panes are to be given [`View::grid_size`] after this,
    /// as after the window is resized.
    ///
    /// A window that the user has put above the others or let others cover
    /// with `toggle_always_on_top` is left as it is until the setting
    /// itself changes.
    pub fn set_options(&mut self, options: Options) {
        let before = self.options;
        if options == before {
            return;
        }
        self.options = options;
        if options.always_on_top != before.always_on_top {
            self.always_on_top = options.always_on_top;
        }
        let level_changed = options.always_on_top != before.always_on_top
            || options.dock.is_some() != before.dock.is_some();
        if level_changed {
            let on_top = self.always_on_top || options.dock.is_some();
            self.window().set_window_level(level(on_top));
        }
        if options.opacity != before.opacity {
            opacity::change(self.window(), options.opacity);
        }
        if options.tab_position != before.tab_position {
            self.frame.set_tab_position(options.tab_position);
            // What is under the pointer is something else now.
            let _ = self.follow_pointer();
        }
        self.keep_opacity();
    }

    /// Sets the size of the terminal's text, in pixels per em at 100% scale.
    /// The window keeps its size, so [`View::grid_size`] changes.
    pub fn set_font_px(&mut self, font_px: f32) {
        // The frame keeps its old font then, which is still a usable window.
        if let Err(error) = self.frame.set_font_px(font_px) {
            eprintln!("ferterm: cannot change the font size: {error}");
        }
    }

    /// Tells the view that the pointer is at `position`, in pixels from the
    /// window's top-left corner. That may be outside the window, which is
    /// where the pointer is followed to while a button is held down.
    ///
    /// Returns the move of a tab if the pointer, with the left button down
    /// on a tab, has dragged it past the middle of another. Returns the
    /// pointer coming to another cell of the grid if it is in the panes, or
    /// between them, or has a button down that went down there: with the
    /// button that is held, if one is. The pointer moving within a cell is
    /// not told.
    #[must_use]
    pub fn pointer_moved(&mut self, position: PhysicalPosition<f64>) -> Option<Request> {
        self.pointer_at = Some(position);
        if let Some(dragged) = self.follow_pointer() {
            return Some(dragged);
        }
        // Wherever the line takes the pointer, the panes are not told.
        if self.pointer.has_panel_line() {
            return None;
        }
        let at = self.cell_under(position);
        self.pointer_place = at;
        let kind = match self.pointer.held_in_panes() {
            Some(button) => MouseKind::Motion(Some(button)),
            None if self.over_panes() => MouseKind::Motion(None),
            None => {
                self.last_motion = None;
                return None;
            }
        };
        if self.last_motion.replace((at, kind)) == Some((at, kind)) {
            return None;
        }
        Some(Request::Mouse(Event {
            kind,
            at,
            clicks: 1,
        }))
    }

    /// Tells the view that the pointer has left the window.
    ///
    /// Where it carries a tab that was torn off, it is still followed: it
    /// is let go of outside the window, and where is what is asked for.
    pub fn pointer_left(&mut self) {
        if self.pointer.is_torn() {
            return;
        }
        self.pointer_at = None;
        let _ = self.follow_pointer();
    }

    /// Tells the view that a mouse button went down or came up. The left
    /// one makes a button of the strip do its job, and the rest of the strip
    /// move the window, and an edge resize it. The middle one closes a tab,
    /// and the right one asks for the menu of a tab. A button that goes
    /// down in a pane, or between the panes, and its coming up wherever it
    /// does, are for the session to see to.
    ///
    /// What the window can do to itself, it does. Returns what is left for
    /// the caller to do, if the click asks for any of that. On a button of
    /// the strip a click counts when the mouse button comes up on what it
    /// went down on, and in a pane as it goes down. The menu of a tab is
    /// asked for as the button goes down.
    #[must_use]
    pub fn mouse_button(&mut self, button: MouseButton, state: ElementState) -> Option<Request> {
        // Two presses make a double click by how far apart they are to the
        // hand, whatever the display's scale.
        let scale = self.window().scale_factor();
        let at = self.pointer_at.unwrap_or_default();
        let (now, place) = (Instant::now(), (at.x / scale, at.y / scale));
        let action = match (button, state) {
            (MouseButton::Left, ElementState::Pressed) => {
                // What is under a pointer that has not moved can have
                // changed with a draw since: the panes are where the last
                // one put them.
                let _ = self.follow_pointer();
                self.pointer.pressed(now, place)
            }
            (MouseButton::Left, ElementState::Released) => self
                .pointer
                .pane_released(Pressed::Left)
                .or_else(|| self.pointer.released()),
            (MouseButton::Middle, ElementState::Pressed) => {
                let _ = self.follow_pointer();
                let pane = self.pointer.pane_pressed(Pressed::Middle, now, place);
                pane.or_else(|| {
                    self.pointer.middle_pressed();
                    None
                })
            }
            (MouseButton::Middle, ElementState::Released) => self
                .pointer
                .pane_released(Pressed::Middle)
                .or_else(|| self.pointer.middle_released()),
            (MouseButton::Right, ElementState::Pressed) => {
                let _ = self.follow_pointer();
                let pane = self.pointer.pane_pressed(Pressed::Right, now, place);
                pane.or_else(|| self.pointer.right_pressed())
            }
            (MouseButton::Right, ElementState::Released) => {
                self.pointer.pane_released(Pressed::Right)
            }
            _ => return None,
        };
        self.frame.mark_button(self.pointer.marked());
        // Whatever the pointer has hold of has changed, and with it the
        // shape of the pointer.
        self.show_cursor();
        // What it does next in the same cell is news.
        self.last_motion = None;

        let window = self.window();
        match action {
            Some(Action::Minimize) => {
                window.set_minimized(true);
                // The pointer is not over a window that is not there, and
                // nothing may say that it left.
                self.pointer_left();
            }
            Some(Action::ToggleMaximize) => window.set_maximized(!window.is_maximized()),
            // From here the windowing system follows the pointer, until the
            // button comes up. Where it cannot, there is nothing else to do.
            Some(Action::Move) => drop(window.drag_window()),
            Some(Action::Resize(edge)) => drop(window.drag_resize_window(direction(edge))),
            Some(Action::Close) => return Some(Request::Close),
            Some(Action::NewTab) => return Some(Request::NewTab),
            Some(Action::SelectTab(tab)) => return Some(Request::SelectTab(tab)),
            Some(Action::PanePress { button, clicks }) => {
                let kind = MouseKind::Press(button);
                return Some(self.mouse_request(kind, clicks));
            }
            Some(Action::PaneRelease(button)) => {
                return Some(self.mouse_request(MouseKind::Release(button), 1));
            }
            Some(Action::CloseTab(tab)) => return Some(Request::CloseTab(tab)),
            Some(Action::RenameTab(tab)) => return Some(Request::RenameTab(tab)),
            Some(Action::TabMenu(tab)) => return Some(Request::TabMenu(tab)),
            Some(Action::MoveTab(from, to)) => return Some(Request::MoveTab(from, to)),
            Some(Action::TearOff(tab)) => return Some(self.tear_off(tab)),
            Some(Action::ChooseProfile) => return Some(Request::ChooseProfile),
            Some(Action::OpenSettings) => return Some(Request::OpenSettings),
            None => {}
        }
        None
    }

    /// Tells the view that the wheel turned by `delta`. Returns where the
    /// pointer is, in cells of the grid, and how far the wheel turned in
    /// notches, positive away from the user, which is up: for a wheel that
    /// turns in notches the notches, and for a touchpad its pixels, three
    /// lines of text to a notch. `None` unless the pointer is in a pane or
    /// between them, or the wheel turned sideways only.
    pub fn wheel_turned(&mut self, delta: MouseScrollDelta) -> Option<(Place, f64)> {
        if !self.over_panes() {
            return None;
        }
        let notches = match delta {
            MouseScrollDelta::LineDelta(_, lines) => f64::from(lines),
            MouseScrollDelta::PixelDelta(pixels) => {
                pixels.y / (f64::from(self.frame.cell_size().1) * LINES_PER_NOTCH)
            }
        };
        (notches != 0.0).then(|| {
            (
                self.cell_under(self.pointer_at.unwrap_or_default()),
                notches,
            )
        })
    }

    /// Where the pointer is, in cells of the grid, if what it does is the
    /// session's to say: it is in a pane or between the panes, or has a
    /// button down that went down there, which keeps it from leaving.
    pub fn pane_pointer(&self) -> Option<Place> {
        (self.over_panes() || self.pointer.held_in_panes().is_some()).then_some(self.pointer_place)
    }

    /// Sets the shape that the pointer has while it is over the panes, and
    /// while a button that went down there is held, as the session says it
    /// should be. `None` is the shape that it has anywhere else.
    pub fn set_pane_cursor(&mut self, shape: Option<PointerShape>) {
        if self.pane_cursor != shape {
            self.pane_cursor = shape;
            self.show_cursor();
        }
    }

    /// The pointer is in a pane, or between the panes.
    fn over_panes(&self) -> bool {
        matches!(self.pointer.over(), Some(Target::Pane(_) | Target::Between))
    }

    /// The cell of the grid that `position` is in.
    fn cell_under(&self, position: PhysicalPosition<f64>) -> Place {
        let (col, row) = self.frame.cell_at(position.x, position.y);
        Place::new(col, row)
    }

    /// What the mouse did, at the cell where the pointer is, as a request.
    fn mouse_request(&mut self, kind: MouseKind, clicks: u8) -> Request {
        // Where the pointer last was, if it has left the window.
        if let Some(at) = self.pointer_at {
            self.pointer_place = self.cell_under(at);
        }
        Request::Mouse(Event {
            kind,
            at: self.pointer_place,
            clicks,
        })
    }

    /// Sets the window's title: the one the system knows it by, which is
    /// what the taskbar shows. The strip shows it too where its tab bar is
    /// not along the top, in the slim bar that has the window buttons.
    pub fn set_title(&mut self, title: &str) {
        if title != self.title {
            self.window().set_title(title);
            self.title = title.to_owned();
            self.frame.set_window_title(title);
        }
    }

    /// Tells the strip its tabs: what each shows, from the left, and which
    /// one is the active one, counted from 0. A click on one comes back from
    /// [`View::mouse_button`] as a request to select it.
    ///
    /// Pass all of them after every event that may have changed one. The
    /// view compares them with those it has, and repaints the strip only if
    /// something it shows is different.
    pub fn set_tabs<'a>(&mut self, looks: impl IntoIterator<Item = TabLook<'a>>, active: usize) {
        self.frame.set_tabs(looks, active);
        // The tabs may have moved under a pointer that has not.
        let _ = self.follow_pointer();
    }

    /// Says whether the tab under the pointer has a button to close it.
    pub fn set_close_buttons(&mut self, shown: bool) {
        self.frame.set_close_buttons(shown);
        let _ = self.follow_pointer();
    }

    /// Says whether an input method may compose text in the window. While
    /// one does, its key presses do not arrive as key presses.
    pub fn set_ime_allowed(&mut self, allowed: bool) {
        if allowed != self.ime_allowed {
            self.window().set_ime_allowed(allowed);
            self.ime_allowed = allowed;
        }
    }

    /// True when the window has to be drawn even if no terminal changed: it
    /// is new, its size, scale or font changed, its strip looks different,
    /// or `panes` and `separators` are not what it was last drawn with, each
    /// pane with the area, the overlay and the focus it had then.
    ///
    /// Ask with what the next draw will be given, the panes in the same
    /// order. That draw makes the answer false, so a change is drawn once.
    /// Asking costs a comparison of each pane with what was drawn, and
    /// builds nothing.
    pub fn is_stale<'a>(
        &self,
        panes: impl IntoIterator<Item = PaneView<'a>>,
        separators: &[Area],
    ) -> bool {
        self.frame.is_stale(panes, separators)
    }

    /// `None` if the window may be drawn now. Otherwise the time to wait
    /// for, so that it is not drawn more than once per frame.
    pub fn next_frame(&self) -> Option<Instant> {
        let next = self.drawn? + FRAME_INTERVAL;
        (next > Instant::now()).then_some(next)
    }

    /// When the window is to be drawn although nothing in it has changed,
    /// or `None` if no such draw is due.
    ///
    /// One is due a moment after the system last needed all of the
    /// picture. That draw gives it all of the picture once more, which
    /// makes up for a present that the system lost without saying so.
    pub fn redraw_due(&self) -> Option<Instant> {
        self.unsettled.map(|since| since + SETTLE)
    }

    /// Asks the windowing system for a `RedrawRequested` event, which is
    /// when to call [`View::draw`].
    pub fn request_redraw(&self) {
        self.window().request_redraw();
    }

    /// Brings the picture up to date with the strip, with `panes`, those of
    /// the tab that is shown, each with its terminal, whose damage is taken,
    /// and with the `separators` between them, and puts it on the screen.
    ///
    /// A separator is an area one cell thick that no pane has, where a line
    /// is drawn. Pass all of every pane's look each time, and always the
    /// same terminal for the same id: the view works out what changed, and
    /// repaints that and nothing else. A pane that is left out is no longer
    /// shown.
    pub fn draw<'a>(
        &mut self,
        panes: impl IntoIterator<Item = (PaneView<'a>, &'a mut Terminal)>,
        separators: &[Area],
    ) {
        let now = Instant::now();
        self.drawn = Some(now);
        self.keep_opacity();
        // Nothing can be done about a failure but to try again with the
        // next draw, which then has all of the picture to put on the screen.
        if let Err(error) = self.paint(now, panes, separators) {
            self.unsettled = Some(now);
            eprintln!("ferterm: cannot draw the window: {error}");
        }
    }

    fn window(&self) -> &Window {
        self.surface.window()
    }

    /// Has the window show as much of itself as it was asked to. The
    /// windowing library undoes that whenever it changes a window's styles,
    /// which it does for some of what is asked of it, among them to show or
    /// hide the window, so this is asked again after each. It does nothing
    /// at all for a window that is solid.
    fn keep_opacity(&self) {
        if self.options.opacity < 1.0 {
            opacity::apply(self.window(), self.options.opacity);
        }
    }

    /// What [`View::draw`] does, when it can: has the frame paint in the
    /// surface's pixels and presents what it painted, or all of the
    /// picture while the screen may not show it. `now` is the time of the
    /// draw.
    fn paint<'a>(
        &mut self,
        now: Instant,
        panes: impl IntoIterator<Item = (PaneView<'a>, &'a mut Terminal)>,
        separators: &[Area],
    ) -> Result<(), SoftBufferError> {
        let size = (self.frame.width(), self.frame.height());
        let (Some(width), Some(height)) = (NonZeroU32::new(size.0), NonZeroU32::new(size.1)) else {
            // A picture of no size has no pixels to lend. The frame is
            // still told of the draw, so that it does not go on asking
            // for one.
            let none = Pixels {
                memory: &mut [],
                current: false,
            };
            self.frame.draw(none, panes, separators);
            return Ok(());
        };
        // Asked before anything is presented, which is when the system
        // forgets what it wanted.
        let exposure = exposure::exposure(self.window());
        self.surface.resize(width, height)?;
        let mut buffer = self.surface.buffer_mut()?;
        // The surface counts how many presents ago these pixels were the
        // ones on the screen, and says 0 of pixels that never were. Only
        // after exactly one do they hold the picture of the draw before.
        let current = buffer.age() == 1;
        let pixels = Pixels {
            memory: &mut buffer,
            current,
        };
        let painted = self.frame.draw(pixels, panes, separators);

        // What the system has lost it has to be given again, and from now
        // the screen cannot be taken to show the picture.
        if exposure == Exposure::Lost {
            self.unsettled = Some(now);
        }
        // All of the picture is presented while the screen may not show
        // it, when the pixels were not those of the draw before, which
        // had all of them painted, and where there is no telling what the
        // system still has.
        let all = self.unsettled.is_some() || !current || exposure == Exposure::Unknown;
        if all {
            buffer.present()?;
            // Given whole to a surface that has had time to settle, the
            // picture is there.
            let settled = |since| now.duration_since(since) >= SETTLE;
            if self.unsettled.is_some_and(settled) {
                self.unsettled = None;
            }
        } else if !painted.is_empty() {
            self.painted.clear();
            self.painted.extend(painted.iter().filter_map(to_surface));
            buffer.present_with_damage(&self.painted)?;
        }
        Ok(())
    }

    /// Works out what the pointer is over where it is now, and shows it: in
    /// the button of the strip that is set apart, and in the shape of the
    /// pointer over an edge.
    ///
    /// Due when the pointer has moved, and also when the window has changed
    /// under a pointer that has not. Returns the move of a tab that the
    /// pointer has dragged, if it has.
    fn follow_pointer(&mut self) -> Option<Request> {
        let at = self.pointer_at;
        if let Some(at) = at.filter(|_| self.pointer.has_panel_line()) {
            self.put_git_panel_line(at.x);
        }
        let target = at.and_then(|at| self.frame.target_at(at.x, at.y));
        self.pointer.moved(target);
        let frame = &self.frame;
        // A tab that is dragged far out of the strip is torn off, and is
        // not moved along it any more. Where there is no other tab to be
        // torn off from, it is the window that is moved.
        let limit = TEAR_DISTANCE * self.window().scale_factor();
        let carried = at.and_then(|at| {
            let distance = frame.distance_to_tabs(at.x, at.y);
            self.pointer.dragged_off(distance, limit, frame.tab_count())
        });
        let dragged = at.and_then(|at| {
            let across = |tab| frame.across_tab(tab, at.x, at.y);
            self.pointer.drag(across)
        });
        if carried == Some(Action::Move) {
            // From here the windowing system follows the pointer, until the
            // button comes up.
            drop(self.window().drag_window());
        }
        self.frame.mark_button(self.pointer.marked());

        self.show_cursor();
        match dragged {
            Some(Action::MoveTab(from, to)) => Some(Request::MoveTab(from, to)),
            _ => None,
        }
    }

    /// The request that a tab that was let go of out of the strip comes to:
    /// where the pointer is on the screen, if that can be told. If it
    /// cannot, the tab is only shown, as for a click.
    fn tear_off(&self, tab: usize) -> Request {
        let window = self.window();
        let (Some(at), Ok(origin)) = (self.pointer_at, window.inner_position()) else {
            return Request::SelectTab(tab);
        };
        Request::TearOff {
            tab,
            at: (origin.x + at.x.round() as i32, origin.y + at.y.round() as i32),
        }
    }

    /// Gives the pointer the shape that goes with where it is: the one of
    /// the edge it is over, else the one the session has asked for if it is
    /// in the panes, and otherwise the plain arrow.
    fn show_cursor(&mut self) {
        let in_panes = self.over_panes() || self.pointer.held_in_panes().is_some();
        let cursor = match (self.pointer.edge(), self.pane_cursor) {
            // A tab that is carried out of the window is held.
            _ if self.pointer.is_torn() => CursorIcon::Grabbing,
            _ if self.pointer.has_panel_line() || self.is_on_git_panel_line() => {
                CursorIcon::ColResize
            }
            (Some(edge), _) => direction(edge).into(),
            (None, Some(shape)) if in_panes => icon(shape),
            (None, _) => CursorIcon::Default,
        };
        if cursor != self.cursor {
            self.window().set_cursor(cursor);
            self.cursor = cursor;
        }
    }
}

/// A rectangle of the picture as the surface takes one to present, or
/// `None` for one that is empty or not within the picture, which the frame
/// reports none of.
fn to_surface(rect: &Rect) -> Option<softbuffer::Rect> {
    Some(softbuffer::Rect {
        x: u32::try_from(rect.left).ok()?,
        y: u32::try_from(rect.top).ok()?,
        width: NonZeroU32::new(rect.width)?,
        height: NonZeroU32::new(rect.height)?,
    })
}

/// Whether the hotkey takes the window off the screen: it does when the
/// window is on the screen, not minimised, and has the keyboard. In any other
/// state it brings the window back.
fn hides(visible: bool, minimised: bool, focused: bool) -> bool {
    visible && !minimised && focused
}

/// The level a window is at: above all others, or among them.
fn level(on_top: bool) -> WindowLevel {
    if on_top {
        WindowLevel::AlwaysOnTop
    } else {
        WindowLevel::Normal
    }
}

/// Puts `window` against `side` of the screen the pointer is on, as far as
/// its position goes, and returns the size to give it so that it takes
/// `part` of the screen across that side and all of the screen along it.
/// `None`, and the window untouched, if no screen can be found.
///
/// The screen is the room that the monitor has for windows: not what the
/// taskbar takes. Where the system cannot say that or where the pointer is,
/// it is the monitor the window is on.
fn dock_to(window: &Window, side: Side, part: f32) -> Option<PhysicalSize<u32>> {
    let area = screen::usable_area_under_pointer().or_else(|| {
        let monitor = window.current_monitor()?;
        let (position, size) = (monitor.position(), monitor.size());
        Some(dock::Bounds {
            x: position.x,
            y: position.y,
            width: size.width,
            height: size.height,
        })
    })?;
    let docked = dock::place(area, side, part);
    window.set_outer_position(PhysicalPosition::new(docked.x, docked.y));
    Some(PhysicalSize::new(docked.width, docked.height))
}

/// What the program's window is created with: not shown yet, with the
/// program's icon, and without a title bar or border from the system. It
/// is above the other windows if `on_top` says so.
///
/// On Windows such a window is still one to the system in every other way:
/// it keeps its entry in the taskbar, Alt+F4, the snapping keys and its
/// maximised size. What it loses with the border is its shadow and, on
/// Windows 11, its rounded corners. Asking for the corners brings both
/// back, and a hairline border with them.
///
/// There, too, a window is made ready to have files dropped on it unless
/// told otherwise, which takes longer than all the rest of creating it.
/// Nothing here takes a dropped file, so it is told otherwise.
fn attributes(on_top: bool) -> WindowAttributes {
    let attributes = Window::default_attributes()
        .with_visible(false)
        .with_decorations(false)
        .with_window_level(level(on_top));
    #[cfg(windows)]
    let attributes = {
        use winit::platform::windows::{CornerPreference, WindowAttributesExtWindows};
        attributes
            .with_corner_preference(CornerPreference::Round)
            .with_drag_and_drop(false)
    };
    icon::with_icon(attributes)
}

/// Which way the windowing system resizes a window taken by `edge`.
fn direction(edge: Edge) -> ResizeDirection {
    match edge {
        Edge::Top => ResizeDirection::North,
        Edge::Bottom => ResizeDirection::South,
        Edge::Left => ResizeDirection::West,
        Edge::Right => ResizeDirection::East,
        Edge::TopLeft => ResizeDirection::NorthWest,
        Edge::TopRight => ResizeDirection::NorthEast,
        Edge::BottomLeft => ResizeDirection::SouthWest,
        Edge::BottomRight => ResizeDirection::SouthEast,
    }
}

/// The shape of the pointer that the session asks for.
fn icon(shape: PointerShape) -> CursorIcon {
    match shape {
        PointerShape::Arrow => CursorIcon::Default,
        PointerShape::Text => CursorIcon::Text,
        PointerShape::Link => CursorIcon::Pointer,
        PointerShape::ResizeAcross => CursorIcon::ColResize,
        PointerShape::ResizeDown => CursorIcon::RowResize,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_window_in_front_is_hidden_and_any_other_is_brought_back() {
        // On the screen, not minimised and with the keyboard: in front.
        assert!(hides(true, false, true));
        // Behind other windows, which is on the screen without the keyboard.
        assert!(!hides(true, false, false));
        // Minimised, off the screen, or both.
        assert!(!hides(true, true, true));
        assert!(!hides(true, true, false));
        assert!(!hides(false, false, false));
        assert!(!hides(false, false, true));
        assert!(!hides(false, true, true));
    }

    #[test]
    fn the_default_window_is_a_solid_one_that_is_not_docked() {
        let options = Options::default();
        assert_eq!(options.dock, None);
        assert!(!options.always_on_top);
        assert_eq!(options.opacity, 1.0);
    }

    #[test]
    fn a_window_is_above_the_others_when_it_is_asked_to_be() {
        assert_eq!(level(true), WindowLevel::AlwaysOnTop);
        assert_eq!(level(false), WindowLevel::Normal);
    }
}
