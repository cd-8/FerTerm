//! The program as a whole: one window with tabs, each tab divided into
//! panes, and a shell running in every pane.
//!
//! This is the only module that knows all the others. Its parts are divided
//! by what each one knows:
//!
//! - `args`: the command line.
//! - `pane`: how a shell's output gets from its PTY into a terminal, on which
//!   thread, and how the shell is ended.
//! - `panes`: the panes that are open: how their shells are started and
//!   ended, and how the main thread shares its time among their output.
//! - `tabs`: which panes there are, in which tab, the cells each takes in
//!   the window and which one has the focus. It only names panes, and knows
//!   nothing of shells.
//! - `session`: the modes, the key bindings and what every command does to
//!   the tabs, the panes and the keyboard.
//! - `normal`: the cursor of normal mode, its selection and its search,
//!   worked out from one terminal alone.
//! - `keys`: how winit describes a key press, and the traps in that.
//! - `area`: a rectangle of cells, which is what a pane takes of the window.
//! - `line`: how many cells a line of text takes, and what it is cut down to
//!   where there are fewer.
//! - `strip`: the strip along the top of the window that stands in for a
//!   title bar: what is in it, where, and how it looks.
//! - `frame`: the pixels, where the strip, the panes and their cells are in
//!   them, and which of them a change touches.
//! - `window`: the window and the surface that puts a frame on the screen,
//!   and what the mouse does to the window.
//!
//! This file is the event loop that connects them, and it decides when things
//! happen. All state belongs to the main thread. It sleeps until an event
//! arrives: nothing polls and no timer runs while nothing is going on,
//! however many panes there are.
//!
//! ```text
//! key press ─► keys::translate ─► Session::key_press ─► command, or bytes to the shell
//!                                                        of the focused pane
//!
//! reader threads ─► Wake(pane) ─► Session::pump, a slice at a time, ─► redraw, once
//!                                 the panes in turns                    per frame
//!
//! mouse ─► View ─► a button or a tab of the strip, or the window moved or resized;
//!                  never a shell
//! ```

mod area;
mod args;
mod frame;
mod keys;
mod line;
mod normal;
mod pane;
mod panes;
mod session;
mod strip;
mod tabs;
mod window;

use std::ffi::OsString;
use std::time::{Duration, Instant};

use ferterm_core::Size;
use winit::application::ApplicationHandler;
use winit::event::{ElementState, Ime, KeyEvent, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy};
use winit::keyboard::ModifiersState;
use winit::platform::modifier_supplement::KeyEventExtModifierSupplement;
use winit::window::WindowId;

use self::keys::Input;
use self::pane::{Pane, PaneId};
use self::panes::Spawn;
use self::session::{DEFAULT_FONT_PX, Session};
use self::window::{Request, View};
use crate::command::Command;
use crate::pty::Shell;

/// The grid a new window is sized for.
const INITIAL_GRID: Size = Size::new(100, 30);

/// How long shell output is applied before other events get their turn.
const SLICE: Duration = Duration::from_millis(4);

/// How long output that has just been applied in full is left to gather
/// before more is applied. A shell printing line after line would otherwise
/// wake the event loop for every one of them, which costs far more than
/// applying the line does.
const GATHER: Duration = Duration::from_millis(2);

/// How long to wait for the shells to be gone before exiting regardless. A
/// shell that was still starting when its terminal closed is given five
/// seconds by the PTY before it is stopped by force, and all of them are
/// told to go at the same time.
const CLOSE_TIMEOUT: Duration = Duration::from_secs(6);

/// Sent to the event loop by a pane's reader thread: that pane has output to
/// apply, or its shell has exited.
#[derive(Clone, Copy, Debug)]
struct Wake(PaneId);

/// Runs the program until its window is closed or its last shell exits.
/// `args` is the command line without the program's name.
///
/// By the time this returns, every shell and whatever it started are gone,
/// unless they took longer than `CLOSE_TIMEOUT` about it.
///
/// # Errors
///
/// Returns a message for the user if the command line is not understood or
/// the program cannot start: no font, no window, or a shell that cannot be
/// run.
pub fn run(args: impl IntoIterator<Item = OsString>) -> Result<(), String> {
    let shell = args::shell(args).map_err(|error| error.to_string())?;
    let event_loop = EventLoop::<Wake>::with_user_event()
        .build()
        .map_err(|error| format!("cannot start the event loop: {error}"))?;
    let mut app = App {
        shell,
        waker: event_loop.create_proxy(),
        ui: None,
        failure: None,
    };
    let ran = event_loop.run_app(&mut app);

    if let Some(Ui { session, view, .. }) = app.ui {
        // The window is hidden by now. Only the shells are left to wait
        // for, which would go on running if the process exited first:
        // those of the panes still open, and those of panes closed a
        // moment ago.
        drop(view);
        if !session.close(CLOSE_TIMEOUT) {
            eprintln!("ferterm: a shell did not exit in time and may still be running");
        }
    }
    match app.failure {
        Some(message) => Err(message),
        None => ran.map_err(|error| format!("the event loop failed: {error}")),
    }
}

/// What winit drives: nothing but a shell to start until the event loop is
/// up, then the running program.
struct App {
    shell: Shell,
    waker: EventLoopProxy<Wake>,
    /// `None` until the event loop has started, and for good if starting
    /// failed.
    ui: Option<Ui>,
    /// Why the program could not start.
    failure: Option<String>,
}

impl ApplicationHandler<Wake> for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.ui.is_some() || self.failure.is_some() {
            return;
        }
        match Ui::start(event_loop, &self.shell, self.waker.clone()) {
            Ok(ui) => self.ui = Some(ui),
            Err(message) => {
                self.failure = Some(message);
                leave(event_loop);
            }
        }
    }

    fn user_event(&mut self, _event_loop: &ActiveEventLoop, Wake(pane): Wake) {
        if let Some(ui) = &mut self.ui {
            ui.session.woken(pane);
        }
    }

    fn window_event(&mut self, _event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        if let Some(ui) = &mut self.ui {
            ui.window_event(event);
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        if let Some(ui) = &mut self.ui {
            ui.settle(event_loop);
        }
    }
}

/// What starts the shell of every pane: `shell`, with a reader thread that
/// wakes the event loop through `waker`.
///
/// Every shell starts in the directory the program was started in. A split
/// does not start where the shell beside it is: a terminal learns of that
/// directory only from a shell that reports it, and nothing here reads such
/// reports yet.
fn spawner(shell: Shell, waker: EventLoopProxy<Wake>) -> Spawn {
    Box::new(move |id, size| {
        let waker = waker.clone();
        let wake = move |pane| {
            // Fails only once the event loop is gone, when nobody is left to
            // wake.
            let _ = waker.send_event(Wake(pane));
        };
        Pane::spawn(id, &shell, size, wake).map_err(|error| {
            let program = shell.program.to_string_lossy();
            format!("cannot start {program}: {error}")
        })
    })
}

/// Stops the event loop.
///
/// winit on Windows looks at a request to exit only after its next wait for
/// events, which with nothing happening would not end. Asking it not to wait
/// makes it look at once.
fn leave(event_loop: &ActiveEventLoop) {
    event_loop.set_control_flow(ControlFlow::Poll);
    event_loop.exit();
}

/// The running program: a session and the window it is shown in.
struct Ui {
    session: Session,
    view: View,
    /// The modifier keys held, as winit last reported them.
    modifiers: ModifiersState,
    /// When output may next be applied. A pump that leaves none waiting
    /// puts this a moment ahead, so that what follows gathers into one
    /// batch; a pump that runs out of time clears it, to go on without
    /// delay.
    gather_until: Option<Instant>,
    /// The window is the one the user types in. While it is not, no pane is
    /// shown as having the keyboard.
    active: bool,
    /// The window does not show the latest state and no redraw has been
    /// asked for yet.
    redraw_wanted: bool,
}

impl Ui {
    /// Opens the window and starts `shell` in its first pane, as it will be
    /// started in every pane to come. The window comes first, so that
    /// nothing is left running when there is no font or no display.
    fn start(
        event_loop: &ActiveEventLoop,
        shell: &Shell,
        waker: EventLoopProxy<Wake>,
    ) -> Result<Ui, String> {
        let mut view = View::open(event_loop, DEFAULT_FONT_PX, INITIAL_GRID)?;
        let mut session = Session::new(view.grid_size(), spawner(shell.clone(), waker))?;
        view.set_title(session.title());
        view.show();
        Ok(Ui {
            session,
            view,
            modifiers: ModifiersState::empty(),
            gather_until: None,
            // Until the system says that it is: a window can be opened
            // behind another.
            active: false,
            redraw_wanted: true,
        })
    }

    fn window_event(&mut self, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => {
                // Off the screen at once: ending the shell can take seconds.
                self.view.hide();
                self.session.execute(Command::Quit);
            }
            // The mouse is the window's alone: it works the strip and the
            // edges, and the terminal never hears of it.
            WindowEvent::CursorMoved { position, .. } => self.view.pointer_moved(position),
            WindowEvent::CursorLeft { .. } => self.view.pointer_left(),
            WindowEvent::MouseInput { state, button, .. } => {
                match self.view.mouse_button(button, state) {
                    // The close button asks for what the system asks for.
                    Some(Request::Close) => self.window_event(WindowEvent::CloseRequested),
                    Some(Request::NewTab) => self.session.execute(Command::NewTab),
                    Some(Request::SelectTab(tab)) => self.session.select_tab(tab),
                    None => {}
                }
            }
            WindowEvent::Resized(_) => {
                self.view.resized();
                self.fit_panes();
            }
            WindowEvent::ScaleFactorChanged { scale_factor, .. } => {
                self.view.set_scale(scale_factor);
                self.fit_panes();
            }
            WindowEvent::RedrawRequested => {
                let (panes, separators) = self.session.scene(self.active);
                self.view.draw(panes, separators);
                // Whatever had changed is on the screen now.
                self.session.take_changed();
                self.redraw_wanted = false;
            }
            WindowEvent::Focused(active) => self.active = active,
            WindowEvent::ModifiersChanged(modifiers) => self.modifiers = modifiers.state(),
            // A synthetic press is winit's account of a key that was already
            // down when the window got the focus. Nobody typed it here.
            WindowEvent::KeyboardInput {
                event,
                is_synthetic: false,
                ..
            } if event.state == ElementState::Pressed => self.key_pressed(&event),
            WindowEvent::Ime(Ime::Commit(text)) => self.session.type_text(&text),
            _ => {}
        }
    }

    /// Gives the panes the grid that fits the window.
    ///
    /// Called right where that grid can have changed, not left for `settle`:
    /// the window can be asked to draw before `settle` runs, and would then
    /// show terminals of the wrong size for a frame.
    fn fit_panes(&mut self) {
        let grid = self.view.grid_size();
        self.session.resize(grid);
    }

    /// Handles a key going down, repeats included.
    fn key_pressed(&mut self, event: &KeyEvent) {
        let unmodified = event.key_without_modifiers();
        let input = keys::translate(
            event.logical_key.as_ref(),
            unmodified.as_ref(),
            event.text.as_deref(),
            self.modifiers,
        );
        match input {
            Some(Input::Key(key, mods)) => self.session.key_press(key, mods),
            Some(Input::Text(text)) => self.session.type_text(text),
            None => {}
        }
    }

    /// Runs when every event that was waiting has been handled, just before
    /// the event loop would sleep: applies shell output, brings the window in
    /// line with the session, and says what to wake up for.
    ///
    /// Output is applied here, a slice at a time, and not when the wake for
    /// it arrives. However much is queued, and in however many panes, the
    /// key presses that came in meanwhile are handled between two slices,
    /// so Ctrl+C is never stuck behind the flood it is meant to stop.
    fn settle(&mut self, event_loop: &ActiveEventLoop) {
        self.apply_output();
        if self.session.is_over() {
            self.view.hide();
            leave(event_loop);
            return;
        }

        // The window follows the session: its font size, which changes the
        // grid, its title, its tabs and its mode.
        self.view.set_font_px(self.session.font_px());
        self.fit_panes();
        self.view.set_title(self.session.title());
        let active = self.session.active_tab();
        self.view.set_tabs(self.session.tab_titles(), active);
        // An input method composes text. Where key presses are not text but
        // belong to the bindings, it would only swallow them.
        self.view.set_ime_allowed(self.session.takes_text());
        // A pane that the window does not show as it is now, with its
        // place, its overlay and its focus, is as good a reason to draw as
        // a terminal that changed. The session hands out what it has unless
        // something changed, so asking costs next to nothing.
        let changed = self.session.take_changed();
        let (panes, separators) = self.session.scene(self.active);
        let looks = panes.map(|(view, _)| view);
        let stale = self.view.is_stale(looks, separators);
        self.redraw_wanted |= changed || stale;

        // A redraw that has to wait for the next frame is a time to wake up
        // at; one that does not is asked for now.
        let frame = self.redraw_wanted.then(|| self.view.next_frame()).flatten();
        if self.redraw_wanted && frame.is_none() {
            self.view.request_redraw();
            self.redraw_wanted = false;
        }
        let flow = match (self.session.has_output(), self.gather_until) {
            // More output is queued than fitted in the slice: come straight
            // back, once the events that arrived meanwhile are handled.
            (true, None) => ControlFlow::Poll,
            (true, Some(gathered)) => {
                ControlFlow::WaitUntil(frame.map_or(gathered, |frame| frame.min(gathered)))
            }
            // With nothing due, sleep until an event arrives.
            (false, _) => frame.map_or(ControlFlow::Wait, ControlFlow::WaitUntil),
        };
        event_loop.set_control_flow(flow);
    }

    /// Applies a slice of the output that is waiting, unless it arrived so
    /// soon after the last that it is left to gather.
    fn apply_output(&mut self) {
        if !self.session.has_output() {
            return;
        }
        if self
            .gather_until
            .is_some_and(|until| Instant::now() < until)
        {
            return;
        }
        let more = self.session.pump(SLICE);
        self.gather_until = (!more).then(|| Instant::now() + GATHER);
    }
}
