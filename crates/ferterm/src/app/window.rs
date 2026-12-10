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

mod exposure;
mod icon;
mod pointer;

use std::num::NonZeroU32;
use std::time::{Duration, Instant};

use ferterm_core::{Size, Terminal};
use softbuffer::{Context, SoftBufferError, Surface};
use winit::dpi::{PhysicalPosition, PhysicalSize};
use winit::event::{ElementState, MouseButton};
use winit::event_loop::{ActiveEventLoop, OwnedDisplayHandle};
use winit::window::{CursorIcon, ResizeDirection, Window, WindowAttributes};

use self::exposure::Exposure;
use self::pointer::{Action, Pointer};
use super::area::Area;
use super::frame::{Edge, Frame, PaneView, Pixels, Rect};
use super::pane::PaneId;
use super::strip::TabLook;
use crate::render::{Fonts, Theme};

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
    /// Give the keyboard to this pane, which is one of those the view last
    /// drew.
    FocusPane(PaneId),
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
    /// The shape the pointer was last given.
    cursor: CursorIcon,
}

impl View {
    /// Creates the window, not yet shown, sized to hold `grid` cells of text
    /// at `font_px` pixels per em at 100% scale under its strip. Its text
    /// is drawn in `fonts` and all of it in the colours of `theme`. Call
    /// [`View::show`] once there is something to show in it.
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
    ) -> Result<View, String> {
        let window = event_loop
            .create_window(attributes())
            .map_err(|error| format!("cannot open a window: {error}"))?;
        // Only the window knows which display it is on, and so its scale.
        let scale = window.scale_factor();
        let mut frame = Frame::new(fonts, font_px, theme, scale)
            .map_err(|error| format!("cannot draw with the font: {error}"))?;

        let (width, height) = frame.size_of(grid);
        // Where the size is not applied at once, it arrives as a `Resized`
        // event later.
        let size = window
            .request_inner_size(PhysicalSize::new(width, height))
            .unwrap_or_else(|| window.inner_size());
        frame.resize(size.width, size.height);

        let surface = Context::new(event_loop.owned_display_handle())
            .and_then(|context| Surface::new(&context, window))
            .map_err(|error| format!("cannot draw in the window: {error}"))?;
        Ok(View {
            surface,
            frame,
            unsettled: Some(Instant::now()),
            painted: Vec::new(),
            title: String::new(),
            ime_allowed: false,
            drawn: None,
            pointer_at: None,
            pointer: Pointer::new(),
            cursor: CursorIcon::Default,
        })
    }

    /// Puts the window on the screen. Draw right after: until the first
    /// draw the window has nothing of its own to show there.
    pub fn show(&self) {
        self.window().set_visible(true);
    }

    /// Takes the window off the screen. It stays there until the view is
    /// dropped or shown again.
    pub fn hide(&self) {
        self.window().set_visible(false);
    }

    /// How many cells of text fit in the window: the grid its panes share.
    pub fn grid_size(&self) -> Size {
        self.frame.grid_size()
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
        let PhysicalSize { width, height } = self.window().inner_size();
        if width > 0 && height > 0 {
            self.frame.resize(width, height);
            // A window is maximised or put back by a change of its size, so
            // this is when to ask which of the two it is.
            self.frame.set_maximized(self.window().is_maximized());
            self.follow_pointer();
        }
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
    /// on a tab, has dragged it past the middle of another.
    #[must_use]
    pub fn pointer_moved(&mut self, position: PhysicalPosition<f64>) -> Option<Request> {
        self.pointer_at = Some(position);
        self.follow_pointer()
    }

    /// Tells the view that the pointer has left the window.
    pub fn pointer_left(&mut self) {
        self.pointer_at = None;
        let _ = self.follow_pointer();
    }

    /// Tells the view that a mouse button went down or came up. The left
    /// one makes a button of the strip do its job, and the rest of the strip
    /// move the window, an edge resize it, and a press in a pane ask for the
    /// keyboard to go there. The middle one closes a tab, and the right one
    /// asks for the menu of a tab. None of it reaches a terminal.
    ///
    /// What the window can do to itself, it does. Returns what is left for
    /// the caller to do, if the click asks for any of that. On a button of
    /// the strip a click counts when the mouse button comes up on what it
    /// went down on, and in a pane as it goes down. The menu of a tab is
    /// asked for as the button goes down.
    #[must_use]
    pub fn mouse_button(&mut self, button: MouseButton, state: ElementState) -> Option<Request> {
        let action = match (button, state) {
            (MouseButton::Left, ElementState::Pressed) => {
                // What is under a pointer that has not moved can have
                // changed with a draw since: the panes are where the last
                // one put them.
                let _ = self.follow_pointer();
                // Two presses make a double click by how far apart they are
                // to the hand, whatever the display's scale.
                let scale = self.window().scale_factor();
                let at = self.pointer_at.unwrap_or_default();
                self.pointer
                    .pressed(Instant::now(), (at.x / scale, at.y / scale))
            }
            (MouseButton::Left, ElementState::Released) => self.pointer.released(),
            (MouseButton::Middle, ElementState::Pressed) => {
                let _ = self.follow_pointer();
                self.pointer.middle_pressed();
                None
            }
            (MouseButton::Middle, ElementState::Released) => self.pointer.middle_released(),
            (MouseButton::Right, ElementState::Pressed) => {
                let _ = self.follow_pointer();
                self.pointer.right_pressed()
            }
            _ => return None,
        };
        self.frame.mark_button(self.pointer.marked());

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
            Some(Action::FocusPane(pane)) => return Some(Request::FocusPane(pane)),
            Some(Action::CloseTab(tab)) => return Some(Request::CloseTab(tab)),
            Some(Action::RenameTab(tab)) => return Some(Request::RenameTab(tab)),
            Some(Action::TabMenu(tab)) => return Some(Request::TabMenu(tab)),
            Some(Action::MoveTab(from, to)) => return Some(Request::MoveTab(from, to)),
            Some(Action::ChooseProfile) => return Some(Request::ChooseProfile),
            Some(Action::OpenSettings) => return Some(Request::OpenSettings),
            None => {}
        }
        None
    }

    /// Sets the window's title: the one the system knows it by, which is
    /// what the taskbar shows. The strip does not show it.
    pub fn set_title(&mut self, title: &str) {
        if title != self.title {
            self.window().set_title(title);
            self.title = title.to_owned();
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
        let target = at.and_then(|at| self.frame.target_at(at.x, at.y));
        self.pointer.moved(target);
        let frame = &self.frame;
        let dragged = at.and_then(|at| {
            let across = |tab| frame.across_tab(tab, at.x);
            self.pointer.drag(across)
        });
        self.frame.mark_button(self.pointer.marked());

        let cursor = match self.pointer.edge() {
            Some(edge) => direction(edge).into(),
            None => CursorIcon::Default,
        };
        if cursor != self.cursor {
            self.window().set_cursor(cursor);
            self.cursor = cursor;
        }
        match dragged {
            Some(Action::MoveTab(from, to)) => Some(Request::MoveTab(from, to)),
            _ => None,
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

/// What the program's window is created with: not shown yet, with the
/// program's icon, and without a title bar or border from the system.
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
fn attributes() -> WindowAttributes {
    let attributes = Window::default_attributes()
        .with_visible(false)
        .with_decorations(false);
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
