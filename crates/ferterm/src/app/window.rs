//! The window, and how a frame gets into it.
//!
//! A [`View`] is the one thing that touches the windowing system's window and
//! the surface its pixels are presented through. It keeps the [`Frame`] the
//! same size as the window, scales the font to the display, and copies the
//! frame to the screen when asked to draw.

use std::num::NonZeroU32;
use std::time::{Duration, Instant};

use ferterm_core::{Size, Terminal};
use softbuffer::{Context, SoftBufferError, Surface};
use winit::dpi::PhysicalSize;
use winit::event_loop::{ActiveEventLoop, OwnedDisplayHandle};
use winit::window::Window;

use super::frame::{Frame, Overlay};

/// The least time between two draws: one frame of a 60 Hz display. Output
/// that arrives faster is drawn together.
const FRAME_INTERVAL: Duration = Duration::from_micros(16_667);

/// The program's window, showing one terminal.
///
/// The setters do nothing when given what the view already has, so they can
/// be called after every event with the current state of things.
pub struct View {
    /// Owns the window: it is reached through `surface.window()`.
    surface: Surface<OwnedDisplayHandle, Window>,
    frame: Frame,
    /// The font size asked for, in pixels per em at 100% scale, and the scale
    /// of the display the window is on. Their product is what the frame
    /// draws at.
    font_px: f32,
    scale: f64,
    /// The title and the input-method setting as last given to the window.
    title: String,
    ime_allowed: bool,
    /// When the window was last drawn, if it ever was.
    drawn: Option<Instant>,
}

impl View {
    /// Creates the window, not yet shown, sized to hold `grid` cells of text
    /// at `font_px` pixels per em at 100% scale. Call [`View::show`] once
    /// there is something to show in it.
    ///
    /// The window may come out another size than asked for, on a small
    /// screen for one: [`View::grid_size`] says what fits.
    ///
    /// # Errors
    ///
    /// Fails with a message for the user if there is no usable font, or the
    /// window or its surface cannot be created.
    pub fn open(event_loop: &ActiveEventLoop, font_px: f32, grid: Size) -> Result<View, String> {
        let attributes = Window::default_attributes().with_visible(false);
        let window = event_loop
            .create_window(attributes)
            .map_err(|error| format!("cannot open a window: {error}"))?;
        // Only the window knows which display it is on, and so its scale.
        let scale = window.scale_factor();
        let mut frame = Frame::new(font_px * scale as f32)
            .map_err(|error| format!("cannot load a font: {error}"))?;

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
            font_px,
            scale,
            title: String::new(),
            ime_allowed: false,
            drawn: None,
        })
    }

    /// Puts the window on the screen.
    pub fn show(&self) {
        self.window().set_visible(true);
    }

    /// Takes the window off the screen. It stays there until the view is
    /// dropped or shown again.
    pub fn hide(&self) {
        self.window().set_visible(false);
    }

    /// How many cells of text fit in the window: the size its terminal
    /// should have.
    pub fn grid_size(&self) -> Size {
        self.frame.grid_size()
    }

    /// Tells the view the window's new size in pixels.
    ///
    /// A size of nothing, which is what a minimised window has, is ignored:
    /// following it would shrink the terminal to one cell and cut off its
    /// contents for good.
    pub fn resized(&mut self, width: u32, height: u32) {
        if width > 0 && height > 0 {
            self.frame.resize(width, height);
        }
    }

    /// Tells the view the scale of the display the window is now on.
    pub fn set_scale(&mut self, scale: f64) {
        if scale != self.scale {
            self.scale = scale;
            self.rebuild_font();
        }
    }

    /// Sets the font size, in pixels per em at 100% scale. The window keeps
    /// its size, so [`View::grid_size`] changes.
    pub fn set_font_px(&mut self, font_px: f32) {
        if font_px != self.font_px {
            self.font_px = font_px;
            self.rebuild_font();
        }
    }

    pub fn set_title(&mut self, title: &str) {
        if title != self.title {
            self.window().set_title(title);
            self.title = title.to_owned();
        }
    }

    /// Says whether an input method may compose text in the window. While
    /// one does, its key presses do not arrive as key presses.
    pub fn set_ime_allowed(&mut self, allowed: bool) {
        if allowed != self.ime_allowed {
            self.window().set_ime_allowed(allowed);
            self.ime_allowed = allowed;
        }
    }

    /// True when the window has to be drawn even if its terminal did not
    /// change: it is new, its size, scale or font changed, or `overlay` is
    /// not the one it was last drawn with.
    ///
    /// Ask with the overlay the next draw will be given. That draw makes the
    /// answer false, so an overlay that changes is drawn once.
    pub fn is_stale(&self, overlay: &Overlay) -> bool {
        self.frame.is_stale(overlay)
    }

    /// `None` if the window may be drawn now. Otherwise the time to wait
    /// for, so that it is not drawn more than once per frame.
    pub fn next_frame(&self) -> Option<Instant> {
        let next = self.drawn? + FRAME_INTERVAL;
        (next > Instant::now()).then_some(next)
    }

    /// Asks the windowing system for a `RedrawRequested` event, which is
    /// when to call [`View::draw`].
    pub fn request_redraw(&self) {
        self.window().request_redraw();
    }

    /// Brings the picture up to date with `terminal`, taking its damage, and
    /// with `overlay` shown over it, and puts it on the screen. Always pass
    /// the same terminal, and all of the overlay: the view works out what
    /// changed in it.
    pub fn draw(&mut self, terminal: &mut Terminal, overlay: &Overlay) {
        self.frame.draw(terminal, overlay);
        self.drawn = Some(Instant::now());
        // Nothing can be done about a failure but to try again next frame.
        if let Err(error) = self.present() {
            eprintln!("ferterm: cannot draw the window: {error}");
        }
    }

    fn window(&self) -> &Window {
        self.surface.window()
    }

    /// Copies the frame to the window.
    fn present(&mut self) -> Result<(), SoftBufferError> {
        let (width, height) = (self.frame.width(), self.frame.height());
        let (Some(width), Some(height)) = (NonZeroU32::new(width), NonZeroU32::new(height)) else {
            return Ok(());
        };
        self.surface.resize(width, height)?;
        let mut buffer = self.surface.buffer_mut()?;
        let pixels = self.frame.pixels();
        if buffer.len() == pixels.len() {
            buffer.copy_from_slice(pixels);
        }
        buffer.present()
    }

    /// Makes the frame draw at the current font size and scale.
    fn rebuild_font(&mut self) {
        let font_px = self.font_px * self.scale as f32;
        // The frame keeps its old font then, which is still a usable window.
        if let Err(error) = self.frame.set_font_px(font_px) {
            eprintln!("ferterm: cannot change the font size: {error}");
        }
    }
}
