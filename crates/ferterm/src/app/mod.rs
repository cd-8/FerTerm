//! The program as a whole: one window with tabs, each tab divided into
//! panes, and in every pane a shell that runs or a recording that is
//! played.
//!
//! This is the only module that knows all the others. Its parts are divided
//! by what each one knows:
//!
//! - `args`: the command line.
//! - `setup`: what the command line and the config file make of the
//!   program: the settings as the shell, the fonts, the theme and the key
//!   bindings that the other parts are made of, and what was wrong with the
//!   file.
//! - `pane`: a terminal and what feeds it. How a shell's output gets from
//!   its PTY into the terminal, on which thread, how it is recorded on the
//!   way and how the shell is ended; or how a recording is played into the
//!   terminal, and with which keys.
//! - `panes`: the panes that are open: how they are started and ended, and
//!   how the main thread shares its time among what feeds them.
//! - `tabs`: which panes there are, in which tab, the cells each takes in
//!   the window and which one has the focus. It only names panes, and knows
//!   nothing of shells.
//! - `session`: the modes, the key bindings and what every command does to
//!   the tabs, the panes and the keyboard.
//! - `mouse`: what the mouse does in the panes that can be worked out
//!   alone: the text a press and a drag mark, how the wheel turns into
//!   steps, and what a program has asked of the mouse.
//! - `normal`: the cursor of normal mode, its selection and its search,
//!   worked out from one terminal alone.
//! - `hints`: what a terminal shows that a user may want to pick, the
//!   addresses, paths and hashes, and the labels to pick them by.
//! - `palette`: a list for what is typed, of the commands or of whatever
//!   else is chosen from one, and which of its entries is selected.
//! - `recordings`: the folder recordings are kept in, what a new one is
//!   called there and which ones it holds.
//! - `profile_form`: the fields of a profile as a form has them, and the
//!   profile that a filled form comes to; and the reverse, a profile as the
//!   form of it starts from.
//! - `remember`: what the window keeps of its tabs, for the next run and for
//!   the tabs that were closed: what each pane was started with, the
//!   description of the tabs for the file, and when the file is to be
//!   written.
//! - `modal`: hint mode, the command palette and the list of recordings as
//!   the session has them: the keys each takes while it is up, what a pick
//!   does, and what is shown of each over a pane.
//! - `keys`: how winit describes a key press, and the traps in that.
//! - `area`: a rectangle of cells, which is what a pane takes of the window.
//! - `line`: how many cells a line of text takes, and what it is cut down to
//!   where there are fewer.
//! - `strip`: the strip along the top of the window that stands in for a
//!   title bar: what is in it, where, and how it looks.
//! - `frame`: the picture: where the strip, the panes and their cells are in
//!   it, which of its pixels a change touches, and the painting of those,
//!   in pixels it is lent.
//! - `window`: the window, the surface that lends the frame its pixels and
//!   puts on the screen what was painted in them, and what the mouse does
//!   to the window and asks for in it. Also where it is put on the screen
//!   and above what, how much of it shows, and another window.
//!
//! This file is the event loop that connects them, and it decides when things
//! happen. All state belongs to the main thread. It sleeps until an event
//! arrives: nothing polls and no timer runs while nothing is going on,
//! however many panes there are. The one thing it wakes up for by the clock
//! is a recording that is playing, at the moment that recording next has
//! something to show; one that is paused or at its end asks for nothing.
//!
//! At the start two things take tens of milliseconds each and neither
//! needs the other: starting the first shell and opening the window. So
//! the shell is started first of all, on a thread of its own, and the
//! window is opened meanwhile. The window is shown once the shell is known
//! to have started, and with its first picture in it.
//!
//! Only the config file is read before that, since it says which shell to
//! start and how. Whatever else the settings take, the fonts above all, is
//! done while the shell starts. What was wrong with the file is told in
//! that first picture, as a notice, and on stderr.
//!
//! Where the command line asks for a recording to be played, no shell is
//! started at all: the first pane plays the recording, and a shell is
//! started when a pane is opened for one.
//!
//! What a command asks of the window itself, as to keep it above the others
//! or to open another one, the session cannot do: it has no window. It is
//! left as a request, which is taken from it after each event and done here.
//! The global hotkey, if the settings ask for one, is heard by a thread of
//! its own that sleeps until it is pressed and then wakes the event loop,
//! which shows or hides the window.
//!
//! The config file is watched by a thread of its own in the same way. When
//! the file has been saved, the event loop reads it again and applies what
//! is different in it to the window that is open: the colours, the fonts,
//! the key bindings, the window's own settings and the hotkey at once, and
//! the shell and the scrollback to the panes that are opened from then on.
//! What is wrong with the file is told as a notice, as it is at the start,
//! and a file that cannot be used at all leaves everything as it is.
//!
//! ```text
//! key press ─► keys::translate ─► Session::key_press ─► command, or the key to the
//!                                                        focused pane: its shell's
//!                                                        to read, or its player's
//!
//! threads of the panes ─► Wake::Pane ─┐
//!                                     ├─► Session::pump, a slice at a time, ─► redraw, once
//! Session::due, by the clock ─────────┘   the panes in turns                    per frame
//!
//! the thread of the hotkey ─► Wake::Hotkey ─► the window is shown or hidden
//!
//! the thread of the watch ─► Wake::ConfigChanged ─► Setup::reload ─► the window, the
//!                                                   session and the starter are
//!                                                   given what is different
//!
//! Session::take_window_requests ─► the window is kept above others, fills the
//!                                  screen, or another one is started
//!
//! mouse ─► View ─► a button or a tab of the strip, the window moved or resized,
//!                  or a pane given the keyboard; never a shell
//! ```

mod area;
mod args;
mod attention;
mod bell;
mod blink;
mod frame;
mod hints;
mod keys;
mod line;
mod modal;
mod mouse;
mod normal;
mod palette;
mod pane;
mod panes;
mod paste;
mod profile_form;
mod recordings;
mod remember;
mod session;
mod settings_page;
mod setup;
mod strip;
mod tabs;
mod window;

use std::ffi::OsString;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use ferterm_core::Size;
use winit::application::ApplicationHandler;
use winit::event::{ElementState, Ime, KeyEvent, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy};
use winit::keyboard::ModifiersState;
use winit::platform::modifier_supplement::KeyEventExtModifierSupplement;
use winit::window::WindowId;

use self::keys::{Input, mods_from};
use self::pane::{Pane, PaneId};
use self::panes::{FIRST_PANE, Source, Spawn};
use self::recordings::Recordings;
use self::session::{ProfileChange, Session, WindowRequest};
use self::setup::Setup;
use self::window::{Request, View};
use crate::command::Command;
use crate::config::Scheme;
use crate::hotkey;
use crate::profiles::Profile;
use crate::state;
use crate::watch;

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
/// told to go at the same time. A recording that is being made is given two
/// seconds for the last of it to be on the disk, in that same time.
const CLOSE_TIMEOUT: Duration = Duration::from_secs(6);

/// Sent to the event loop by one of the threads that have news for it.
#[derive(Clone, Copy, Debug)]
enum Wake {
    /// From one of a pane's threads: that pane has something to look at.
    /// Its shell has printed something or has exited, the recording it is
    /// to play has been read, or there is news of a recording that was made
    /// of it.
    Pane(PaneId),
    /// From the thread of the global hotkey: it was pressed, and the window
    /// is to be shown or hidden.
    Hotkey,
    /// From the thread that watches the config file: it was saved, and is
    /// to be read again.
    ConfigChanged,
}

/// Runs the program until its window is closed or its last pane closes.
/// `args` is the command line without the program's name.
///
/// By the time this returns, every shell and whatever it started are gone,
/// and every recording that was being made is complete, unless they took
/// longer than `CLOSE_TIMEOUT` about it.
///
/// # Errors
///
/// Returns a message for the user if the command line is not understood or
/// the program cannot start: no font, no window, or a shell that cannot be
/// run. Nothing in the config file is such an error, and neither is a
/// recording that cannot be played: the window says that.
pub fn run(args: impl IntoIterator<Item = OsString>) -> Result<(), String> {
    let args = args::parse(args).map_err(|error| error.to_string())?;
    // What another window is started with, if this one was started with it.
    let config = args.config.clone();
    let mut setup = Setup::load(args);
    let starter = Starter {
        profile: setup.profile(),
        scrollback: setup.scrollback(),
        waker: Waker::default(),
    };
    // Before anything but the reading of the settings it is started with,
    // so that it has the whole time the window takes to open to start in.
    // Not where the first pane plays a recording, which has no shell.
    let first = match setup.recording() {
        Some(_) => None,
        None => FirstShell::start(starter.clone(), setup.first_profile(), setup.grid()),
    };
    let mut app = App {
        setup,
        starter,
        first,
        ui: None,
        failure: None,
        launch: Launch {
            config,
            proxy: None,
        },
    };
    let ran = match EventLoop::<Wake>::with_user_event().build() {
        Ok(event_loop) => {
            let proxy = event_loop.create_proxy();
            app.launch.proxy = Some(proxy.clone());
            app.starter.waker.connect(move |pane| {
                // Fails only once the event loop is gone, when nobody is
                // left to wake.
                let _ = proxy.send_event(Wake::Pane(pane));
            });
            let ran = event_loop.run_app(&mut app);
            ran.map_err(|error| format!("the event loop failed: {error}"))
        }
        Err(error) => Err(format!("cannot start the event loop: {error}")),
    };

    // Only the shells are left to wait for, which would go on running if
    // the process exited first: the first one, if it never got a window to
    // show it, and otherwise those of the panes still open and of panes
    // closed a moment ago. With them the recordings that were being made,
    // whose ends would be lost. The window is hidden by now.
    let mut gone = true;
    if let Some(first) = app.first {
        gone &= first.abandon(CLOSE_TIMEOUT);
    }
    if let Some(Ui {
        session,
        view,
        hotkey,
        watcher,
        ..
    }) = app.ui
    {
        // Not to be a hotkey that nothing answers while the shells end, nor
        // a watch that wakes an event loop that is gone.
        drop(hotkey);
        drop(watcher);
        drop(view);
        gone &= session.close(CLOSE_TIMEOUT);
    }
    if !gone {
        eprintln!(
            "ferterm: a shell did not exit in time and may still be running, or a recording \
             was not complete in time and may lack its end"
        );
    }
    match app.failure {
        Some(message) => Err(message),
        None => ran,
    }
}

/// The way from a pane's reader thread to the event loop, which can be had
/// before there is an event loop: the first shell is started that early.
/// All of its copies lead to the same place.
///
/// A wake that comes before the event loop does is not kept. Whoever takes
/// on a pane that was started so early looks at it once without being
/// woken, which is all a wake would have asked for.
#[derive(Clone, Default)]
struct Waker(Arc<Mutex<Option<Wakes>>>);

/// What a wake does once there is an event loop: it is given the pane to
/// wake the loop for.
type Wakes = Box<dyn Fn(PaneId) + Send>;

impl Waker {
    /// From here on, every wake calls `wake`, on the thread that asks for
    /// it. `wake` must not block.
    fn connect(&self, wake: impl Fn(PaneId) + Send + 'static) {
        if let Ok(mut to) = self.0.lock() {
            *to = Some(Box::new(wake));
        }
    }

    /// Says that `pane` has output to apply or that its shell has exited.
    fn wake(&self, pane: PaneId) {
        if let Ok(to) = self.0.lock()
            && let Some(wake) = to.as_ref()
        {
            wake(pane);
        }
    }
}

/// What every pane is started with.
#[derive(Clone)]
struct Starter {
    /// What a pane is started with when nothing else is asked for: what a
    /// new tab opens with.
    profile: Profile,
    /// How many lines of what scrolls off its top a pane's terminal keeps.
    scrollback: usize,
    /// How the threads of a pane wake the event loop.
    waker: Waker,
}

impl Starter {
    /// Starts a new pane with the given id and `size` cells, with what
    /// `source` says feeds its terminal: the profile that new tabs open
    /// with, the profile that is given, or a recording that is played.
    ///
    /// A profile starts in its own directory, or else in the one the
    /// program was started in.
    ///
    /// # Errors
    ///
    /// Returns a message for the user if the program cannot be started.
    /// Nothing is left running then. A pane that plays a recording is
    /// always started: what is wrong with its file is the pane's to tell.
    fn pane(&self, id: PaneId, size: Size, source: Source<'_>) -> Result<Pane, String> {
        let waker = self.waker.clone();
        let wake = move |pane| waker.wake(pane);
        let scrollback = self.scrollback;
        match source {
            Source::Shell => self.launch(id, size, &self.profile, wake),
            Source::Profile(profile) => self.launch(id, size, profile, wake),
            Source::Recording(file) => Ok(Pane::replay(id, file, size, scrollback, wake)),
            Source::Page => Ok(Pane::page(id, size)),
        }
    }

    /// Starts what `profile` says in a new pane, which is drawn in the colour
    /// scheme that the profile names.
    fn launch(
        &self,
        id: PaneId,
        size: Size,
        profile: &Profile,
        wake: impl Fn(PaneId) + Send + Sync + 'static,
    ) -> Result<Pane, String> {
        let started = Pane::launch(id, profile, size, self.scrollback, wake);
        let mut pane = started.map_err(|error| {
            let program = profile.run.starts();
            format!("cannot start {}: {error}", program.to_string_lossy())
        })?;
        // Drawn in the colour scheme that the profile names, if it does.
        pane.set_theme(setup::profile_theme(profile));
        Ok(pane)
    }
}

/// The shell of the first pane, starting on a thread of its own since
/// before there was a window.
///
/// A shell takes about as long to start as a window takes to open, and
/// neither needs the other for it, so the two are done side by side. The
/// shell is started for the grid a new window is sized for, and is given
/// the grid of the window there turns out to be when its pane is put to
/// use.
struct FirstShell(JoinHandle<Result<Pane, String>>);

impl FirstShell {
    /// Has `starter` start `profile` in the pane that [`FIRST_PANE`] names,
    /// in a terminal of `grid` cells. `None` if there is no thread to be
    /// had for it: the shell is then to be started when the window is
    /// there, like any other.
    fn start(starter: Starter, profile: Profile, grid: Size) -> Option<FirstShell> {
        let start = move || starter.pane(FIRST_PANE, grid, Source::Profile(&profile));
        let thread = thread::Builder::new().name("first-shell".into());
        thread.spawn(start).ok().map(FirstShell)
    }

    /// Waits for the shell to have started and returns its pane.
    ///
    /// # Errors
    ///
    /// Returns a message for the user if the shell could not be started.
    /// Nothing is left running then.
    fn take(self) -> Result<Pane, String> {
        let started = self.0.join();
        started.map_err(|_| "cannot start the shell".to_owned())?
    }

    /// Ends the shell, for when there is to be no pane for it after all,
    /// and waits until it is gone. Returns false if that took longer than
    /// `timeout`.
    fn abandon(self, timeout: Duration) -> bool {
        match self.0.join() {
            Ok(Ok(pane)) => pane.end().wait(timeout),
            // It never ran.
            _ => true,
        }
    }
}

/// What winit drives: nothing but a shell to start until the event loop is
/// up, then the running program.
struct App {
    /// What the command line and the config file ask the program to be.
    setup: Setup,
    starter: Starter,
    /// The first shell, until a session takes it on.
    first: Option<FirstShell>,
    /// `None` until the event loop has started, and for good if starting
    /// failed.
    ui: Option<Ui>,
    /// Why the program could not start.
    failure: Option<String>,
    launch: Launch,
}

/// How the program was started, and the way to its event loop, which the
/// running program needs besides its settings.
struct Launch {
    /// The config file named on the command line, which another window is
    /// started with too.
    config: Option<PathBuf>,
    /// The way to wake the event loop from another thread. `None` until
    /// there is an event loop.
    proxy: Option<EventLoopProxy<Wake>>,
}

impl ApplicationHandler<Wake> for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.ui.is_some() || self.failure.is_some() {
            return;
        }
        match Ui::start(
            event_loop,
            &mut self.setup,
            &mut self.starter,
            &mut self.first,
            &self.launch,
        ) {
            Ok(ui) => self.ui = Some(ui),
            Err(message) => {
                self.failure = Some(message);
                leave(event_loop);
            }
        }
    }

    fn user_event(&mut self, _event_loop: &ActiveEventLoop, wake: Wake) {
        let Some(ui) = &mut self.ui else {
            return;
        };
        match wake {
            Wake::Pane(pane) => ui.session.woken(pane),
            Wake::Hotkey => ui.hotkey_pressed(),
            Wake::ConfigChanged => ui.config_changed(&mut self.setup, &mut self.starter),
        }
    }

    fn window_event(&mut self, _event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        if let Some(ui) = &mut self.ui {
            ui.window_event(event);
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        if let Some(ui) = &mut self.ui {
            ui.follow_profile_changes(&mut self.setup, &mut self.starter);
            ui.settle(event_loop, &mut self.setup);
        }
    }
}

/// What makes every pane: `starter`. The first pane to be asked for is
/// `first`, which has been started already, brought to the size that is
/// asked for.
fn spawner(starter: Starter, first: Pane) -> Spawn {
    let mut first = Some(first);
    Box::new(move |id, size, source| match first.take() {
        Some(mut pane) => {
            debug_assert_eq!(id, pane.id());
            pane.resize(size);
            Ok(pane)
        }
        None => starter.pane(id, size, source),
    })
}

/// What starts every pane that is opened from now on, as `spawner` does for
/// the panes that are opened from the start on, but for the first one that
/// has been taken by then.
fn plain_spawner(starter: Starter) -> Spawn {
    Box::new(move |id, size, source| starter.pane(id, size, source))
}

/// Registers the global hotkey that the settings of `setup` ask for, if they
/// ask for one, and has it wake the event loop that `proxy` is the way to.
/// A key that cannot be a hotkey, or that another program has taken, is told
/// to `setup`, so that the user hears of it, and there is no hotkey.
fn listen_for_hotkey(setup: &mut Setup, proxy: &EventLoopProxy<Wake>) -> Option<hotkey::Listener> {
    let key = setup.global_hotkey()?;
    let proxy = proxy.clone();
    let pressed = move || {
        // Fails only once the event loop is gone, when nobody is left to
        // wake.
        let _ = proxy.send_event(Wake::Hotkey);
    };
    match hotkey::listen(key, pressed) {
        Ok(listener) => Some(listener),
        Err(why) => {
            setup.hotkey_refused(&why);
            None
        }
    }
}

/// Writes `saved`, which `session` has just given, to `file`. A file that
/// cannot be written is told on stderr and tried again with the next change:
/// the tabs are what they are, and a program that cannot keep a note of them
/// has not failed.
fn write_session(file: &Path, session: &mut Session, saved: state::Saved) {
    match state::save(file, std::slice::from_ref(&saved)) {
        Ok(()) => session.wrote(saved),
        Err(error) => eprintln!("ferterm: cannot write down the tabs: {error}"),
    }
}

/// The earlier of two moments of which either may not be: none if neither
/// is.
fn earlier(one: Option<Instant>, other: Option<Instant>) -> Option<Instant> {
    match (one, other) {
        (Some(one), Some(other)) => Some(one.min(other)),
        (one, other) => one.or(other),
    }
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
    /// Whether the tabs show their numbers, as the settings say.
    show_index: bool,
    /// The global hotkey, while it is the program's.
    hotkey: Option<hotkey::Listener>,
    /// The window goes off the screen when it loses the keyboard.
    hide_on_focus_loss: bool,
    /// The config file that this program was started with, which another
    /// window is started with too.
    config: Option<PathBuf>,
    /// The colour scheme that the window is drawn in, which is the one the
    /// session asks for as last looked at.
    scheme: &'static Scheme,
    /// The way to wake the event loop from another thread, for what is
    /// started later.
    proxy: Option<EventLoopProxy<Wake>>,
    /// The watch on the config file, while there is one: there is not
    /// where the file's folder is not there yet.
    watcher: Option<watch::Watcher>,
    /// The file that the tabs are written down in as they change and when
    /// the program ends, if they are.
    session_file: Option<PathBuf>,
}

impl Ui {
    /// Opens the window as `setup` asks for it, with the shell that `first`
    /// has been starting in its first pane, or one that `starter` starts
    /// now if there is none, and shows it. `starter` is what every pane to
    /// come is started with.
    ///
    /// The window is shown only once its shell is known to have started,
    /// and with its first picture. Whatever `setup` has to say about the
    /// config file is in that picture as a notice, and on stderr.
    ///
    /// If the shell is one that only the config file asked for and it
    /// cannot be started, the platform's shell is started in its place and
    /// put in `starter`, for the panes to come.
    ///
    /// Where `setup` has a recording to play, the first pane plays it and
    /// no shell is started here. The window does not wait for the file: it
    /// opens on a blank pane, which the recording comes to as soon as it
    /// has been read, or a notice that says why it cannot be played.
    ///
    /// Where `setup` has a global hotkey, it is registered here, to wake
    /// the event loop of `launch`. One that cannot be, since another
    /// program has it, is a notice like what is wrong with the file.
    ///
    /// # Errors
    ///
    /// Returns a message for the user if there is no font or no window to
    /// be had, or the shell could not be started. No window has been shown
    /// then. A first shell that has started is left in `first` if it was
    /// the font or the window that failed, for the caller to end.
    fn start(
        event_loop: &ActiveEventLoop,
        setup: &mut Setup,
        starter: &mut Starter,
        first: &mut Option<FirstShell>,
        launch: &Launch,
    ) -> Result<Ui, String> {
        let (fonts, font_px) = (setup.fonts()?, setup.font_px());
        let options = setup.window_options();
        let theme = setup.theme();
        let mut view = View::open(event_loop, fonts, font_px, theme, setup.grid(), options)?;
        // The window is as it was when the program last ran, if the tabs
        // of that run are opened again.
        if let Some(window) = setup.resumed_window() {
            view.restore_place(&window);
        }
        let grid = view.grid_size();

        let started = match (setup.recording(), first.take()) {
            (Some(file), _) => starter.pane(FIRST_PANE, grid, Source::Recording(file)),
            (None, Some(first)) => first.take(),
            (None, None) => {
                let profile = setup.first_profile();
                starter.pane(FIRST_PANE, grid, Source::Profile(&profile))
            }
        };
        let pane = match started {
            Ok(pane) => pane,
            // A mistake in the config file or on the command line does not
            // keep the program from starting. This one is found out late,
            // so what stands in is started here, with the window waiting
            // for it, and so is what stands in for that if it comes to it.
            Err(mut why) => loop {
                let profile = setup.start_failed(why)?;
                match starter.pane(FIRST_PANE, grid, Source::Profile(&profile)) {
                    Ok(pane) => {
                        starter.profile = setup.profile();
                        break pane;
                    }
                    Err(next) => why = next,
                }
            },
        };
        let spawn = spawner(starter.clone(), pane);
        let resumed = setup.take_resumed();
        let keymap = setup.keymap();
        let recordings = Recordings::new(setup.recordings_dir());
        let alphabet = setup.hint_alphabet();
        // After the first pane has what it is started with, which is what
        // the tabs of the last run say of it, or else what stands in.
        let mut session = match resumed {
            Some(restored) => {
                Session::restore(grid, spawn, keymap, font_px, alphabet, recordings, restored)?
            }
            None => Session::new(grid, spawn, keymap, font_px, alphabet, recordings)?,
        };
        let session_file = setup.session_file().map(Path::to_path_buf);
        session.set_remembering(session_file.is_some());
        session.set_color_scheme(setup.scheme());
        session.set_profiles(setup.catalog());
        let (bell, cursor, paste) = setup.signals();
        session.set_signals(bell, cursor, paste);
        session.set_mouse(setup.mouse().clone());
        let hotkey = launch
            .proxy
            .as_ref()
            .and_then(|proxy| listen_for_hotkey(setup, proxy));
        // Whatever the first shell printed before there was an event loop
        // to wake has asked for nothing, so it is looked for unasked. A
        // first pane that plays a recording is woken for its file like any
        // other, and finds nothing yet.
        session.woken(FIRST_PANE);
        // Asked last, when everything that can add to it has been done. A
        // release build on Windows has no console for stderr to reach, so
        // the window says it too.
        let problems = setup.problems();
        for line in &problems {
            eprintln!("ferterm: {line}");
        }
        session.notify(problems);
        view.set_title(session.title());
        view.set_close_buttons(setup.tabs().close_button);
        let mut ui = Ui {
            session,
            view,
            modifiers: ModifiersState::empty(),
            gather_until: None,
            // Until the system says that it is: a window can be opened
            // behind another.
            active: false,
            redraw_wanted: false,
            show_index: setup.tabs().show_index,
            hotkey,
            hide_on_focus_loss: setup.hide_on_focus_loss(),
            config: launch.config.clone(),
            scheme: setup.scheme(),
            proxy: launch.proxy.clone(),
            watcher: None,
            session_file,
        };
        ui.watch_config(setup);
        // The first picture is put in the window as it comes on the screen,
        // and not left for the system to ask for: until it is there, the
        // window has nothing of its own to show.
        ui.view.show();
        ui.draw();
        Ok(ui)
    }

    /// Draws the session in the window as both are now.
    fn draw(&mut self) {
        let (panes, separators) = self.session.scene(self.active);
        self.view.draw(panes, separators);
        // Whatever had changed is on the screen now.
        self.session.take_changed();
        self.redraw_wanted = false;
    }

    fn window_event(&mut self, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => {
                // Off the screen at once: ending the shell can take seconds.
                self.view.hide();
                self.session.execute(Command::Quit);
            }
            // The mouse works the strip and the edges, and what it does in
            // the panes is the session's to see to: a program that asked for
            // it hears of it, and the rest of it is FerTerm's.
            WindowEvent::CursorMoved { position, .. } => match self.view.pointer_moved(position) {
                Some(Request::MoveTab(from, to)) => self.session.move_tab(from, to),
                Some(Request::Mouse(event)) => {
                    self.session.mouse(event, mods_from(self.modifiers));
                }
                _ => {}
            },
            WindowEvent::MouseWheel { delta, .. } => {
                if let Some((at, notches)) = self.view.wheel_turned(delta) {
                    self.session.wheel(at, notches, mods_from(self.modifiers));
                }
            }
            WindowEvent::CursorLeft { .. } => self.view.pointer_left(),
            WindowEvent::MouseInput { state, button, .. } => {
                match self.view.mouse_button(button, state) {
                    // The close button asks for what the system asks for.
                    Some(Request::Close) => self.window_event(WindowEvent::CloseRequested),
                    Some(Request::NewTab) => self.session.execute(Command::NewTab),
                    Some(Request::SelectTab(tab)) => self.session.select_tab(tab),
                    Some(Request::Mouse(event)) => {
                        self.session.mouse(event, mods_from(self.modifiers));
                    }
                    Some(Request::CloseTab(tab)) => self.session.close_tab_at(tab),
                    // A drag moves the tab as the pointer passes the others,
                    // which is `WindowEvent::CursorMoved`'s to see to.
                    Some(Request::MoveTab(from, to)) => self.session.move_tab(from, to),
                    // Opened by the windows, once there are several.
                    Some(Request::TearOff { .. }) => {}
                    Some(Request::ChooseProfile) => self.session.execute(Command::ChooseProfile),
                    // The cog is what `ctrl+,` is.
                    Some(Request::OpenSettings) => self.session.execute(Command::OpenSettings),
                    // The tab is shown first: what is asked of it is what the
                    // commands ask of the tab on show.
                    Some(Request::RenameTab(tab)) => {
                        self.session.select_tab(tab);
                        self.session.execute(Command::RenameTab);
                    }
                    Some(Request::TabMenu(tab)) => {
                        self.session.select_tab(tab);
                        self.session.execute(Command::TabMenu);
                    }
                    None => {}
                }
            }
            WindowEvent::Resized(_) => {
                self.view.resized();
                self.fit_panes();
            }
            // Where the window is, is kept for the next run, and what the
            // tabs do not change.
            WindowEvent::Moved(_) => self.view.moved(),
            WindowEvent::ScaleFactorChanged { scale_factor, .. } => {
                self.view.set_scale(scale_factor);
                self.fit_panes();
            }
            WindowEvent::RedrawRequested => self.draw(),
            WindowEvent::Focused(active) => {
                let lost = self.active && !active;
                self.active = active;
                // The programs that asked to be told whether the window has
                // the keyboard are told.
                self.session.set_window_active(active);
                // Only a window that had the keyboard loses it: one that was
                // opened behind another never had it to lose.
                if lost && self.hide_on_focus_loss {
                    self.view.hide();
                }
            }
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

    /// The global hotkey was pressed: the window goes off the screen if it
    /// is in front, and otherwise comes to the front with the keyboard.
    fn hotkey_pressed(&mut self) {
        if self.view.toggle_visibility() {
            // What was painted while it was away is not what it shows, and
            // it may have another size.
            self.fit_panes();
            self.draw();
        }
    }

    /// Does what commands asked of the window since the last time.
    fn do_window_requests(&mut self, setup: &Setup) {
        for request in self.session.take_window_requests() {
            match request {
                WindowRequest::OpenSettings => match setup.open_file() {
                    // The file and its folder are there now, if they were
                    // not.
                    Ok(()) => self.watch_config(setup),
                    Err(said) => self.session.notify(vec![said]),
                },
                WindowRequest::ToggleAlwaysOnTop => self.view.toggle_always_on_top(),
                WindowRequest::ToggleFullscreen => self.view.toggle_fullscreen(),
                WindowRequest::Attention => self.view.request_attention(),
                // Opened by the windows, once there are several.
                WindowRequest::TabToNewWindow(_) => {}
                WindowRequest::NewWindow => {
                    let started = window::relaunch::start(self.config.as_deref());
                    if let Err(error) = started {
                        let said = format!("cannot open another window: {error}");
                        self.session.notify(vec![said]);
                    }
                }
            }
        }
    }

    /// Has the window drawn in the colour scheme that the session asks for:
    /// the one in use, or the one that the list of schemes has selected for
    /// as long as it is up. A scheme that the user has chosen from the list
    /// is made the settings' own, and is written to the config file.
    fn follow_color_scheme(&mut self, setup: &mut Setup) {
        if let Some(kept) = self.session.take_kept_scheme() {
            match setup.keep_scheme(kept) {
                Ok(()) => self.watch_config(setup),
                Err(said) => self.session.notify(vec![said]),
            }
        }
        let wanted = self.session.color_scheme();
        if !std::ptr::eq(wanted, self.scheme) {
            self.view.set_theme(setup.theme_for(wanted));
            self.scheme = wanted;
        }
    }

    /// Writes what the page of settings asked to put in the config file, and
    /// gives the page the file as it is now. A setting that cannot be written
    /// is told on the page.
    ///
    /// The file is read again for what it sets as it is when it is saved:
    /// where it was written and nothing is watching it yet, that is asked
    /// for here, as the watch is what would ask.
    fn follow_settings(&mut self, setup: &mut Setup) {
        let mut written = false;
        for change in self.session.take_setting_changes() {
            match setup.write_setting(&change) {
                Ok(()) => written = true,
                Err(said) => self.session.setting_refused(&said),
            }
        }
        if written {
            let watching = self.watcher.is_some();
            self.watch_config(setup);
            if !watching && let Some(proxy) = &self.proxy {
                // Fails only once the event loop is gone.
                let _ = proxy.send_event(Wake::ConfigChanged);
            }
            self.session.settings_file_changed();
        }
        if self.session.take_settings_wanted() {
            let (file, text) = setup.settings_file();
            self.session.set_settings_file(file, text);
        }
    }

    /// Has `setup` write what the user asked of the profiles of the config
    /// file since the last time, in the order they asked, and then has the
    /// file read again at once, so that the lists have what was written
    /// without waiting for the watcher to say that the file was saved.
    ///
    /// Told in a notice: that a profile was saved or deleted, and what the
    /// file says that is wrong, if anything is. A profile that cannot be
    /// written is not lost: a notice says why, and the form is open again as
    /// it was filled in.
    fn follow_profile_changes(&mut self, setup: &mut Setup, starter: &mut Starter) {
        for change in self.session.take_profile_changes() {
            let (written, done) = match &change {
                ProfileChange::Save { replacing, profile } => (
                    setup.save_profile(replacing.as_deref(), profile),
                    format!("Saved the profile {}", profile.name),
                ),
                ProfileChange::Delete(name) => (
                    setup.delete_profile(name),
                    format!("Deleted the profile {name}"),
                ),
            };
            match (written, change) {
                (Ok(()), _) => {
                    self.watch_config(setup);
                    self.config_changed(setup, starter);
                    let mut lines = vec![done];
                    lines.extend(setup.problems());
                    self.session.notify(lines);
                }
                (Err(why), ProfileChange::Save { replacing, profile }) => {
                    self.session
                        .reopen_profile_form(replacing.as_deref(), &profile, why);
                }
                (Err(why), ProfileChange::Delete(_)) => self.session.notify(vec![why]),
            }
        }
    }

    /// Has the config file watched, if it is not yet, so that it is read
    /// again each time it is saved. A file whose folder is not there cannot
    /// be: this is asked again where the folder may have been made. Where
    /// there is no file, or no event loop to wake, there is nothing to
    /// watch.
    fn watch_config(&mut self, setup: &Setup) {
        if self.watcher.is_some() {
            return;
        }
        let (Some(file), Some(proxy)) = (setup.file(), self.proxy.clone()) else {
            return;
        };
        let wake = move || {
            // Fails only once the event loop is gone, when nobody is left
            // to wake.
            let _ = proxy.send_event(Wake::ConfigChanged);
        };
        match watch::watch(file, wake) {
            Ok(watcher) => self.watcher = Some(watcher),
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => eprintln!("ferterm: cannot watch the config file for changes: {error}"),
        }
    }

    /// The config file was saved: reads it again and gives the window, the
    /// session and `starter` what is different in it, and no more. What is
    /// wrong with the file is told in a notice, as at the start.
    fn config_changed(&mut self, setup: &mut Setup, starter: &mut Starter) {
        self.session.settings_file_changed();
        let changes = setup.reload();
        let mut told = Vec::new();
        if changes.colors {
            self.session.set_color_scheme(setup.scheme());
            // The scheme that is shown is the one in use, or the one that
            // the list has selected while it is up: either is drawn with
            // the colours of the file that were set in place of its own.
            let shown = self.session.color_scheme();
            self.view.set_theme(setup.theme_for(shown));
            self.scheme = shown;
        }
        if changes.fonts {
            match setup.fonts() {
                Ok(fonts) => self.view.set_fonts(fonts),
                Err(said) => told.push(said),
            }
        }
        if changes.font_size {
            self.session.set_usual_font_px(setup.font_px());
        }
        // Asked for whether or not they changed: what is wrong with the
        // bindings is told at each save.
        let keymap = setup.keymap();
        if changes.keys {
            self.session.set_keymap(keymap);
        }
        if changes.hint_alphabet {
            self.session.set_hint_alphabet(setup.hint_alphabet());
        }
        if changes.recordings {
            let recordings = Recordings::new(setup.recordings_dir());
            self.session.set_recordings(recordings);
        }
        if changes.mouse {
            self.session.set_mouse(setup.mouse().clone());
        }
        if changes.window {
            self.view.set_options(setup.window_options());
            self.hide_on_focus_loss = setup.hide_on_focus_loss();
            // The tab bar may have moved, and the grid with it.
            self.fit_panes();
        }
        if changes.hotkey {
            // The old one goes first, since the new one may be the same key
            // with another modifier or the same key held by this listener.
            self.hotkey = None;
            let proxy = self.proxy.as_ref();
            self.hotkey = proxy.and_then(|proxy| listen_for_hotkey(setup, proxy));
        }
        if changes.signals {
            let (bell, cursor, paste) = setup.signals();
            self.session.set_signals(bell, cursor, paste);
        }
        if changes.shell || changes.scrollback {
            if changes.shell {
                // The profile first, which is worked out from the catalog
                // that the session is then given.
                starter.profile = setup.profile();
                self.session.set_profiles(setup.catalog());
            }
            if changes.scrollback {
                starter.scrollback = setup.scrollback();
            }
            self.session.set_spawn(plain_spawner(starter.clone()));
        }
        let mut problems = setup.problems();
        problems.append(&mut told);
        for line in &problems {
            eprintln!("ferterm: {line}");
        }
        if !problems.is_empty() {
            self.session.notify(problems);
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
    fn settle(&mut self, event_loop: &ActiveEventLoop, setup: &mut Setup) {
        // The session is told the time and whether the window has the
        // keyboard before it applies output: what a bell or a notification
        // comes to depends on both.
        self.session.tick(Instant::now(), self.active);
        // Text that is marked by a pointer held outside its pane brings the view
        // along, once it is time to.
        self.session.mouse_tick(Instant::now());
        self.apply_output();
        if self.session.is_over() {
            self.view.hide();
            self.write_last_tabs();
            leave(event_loop);
            return;
        }
        self.write_tabs();

        // The window follows the session: its font size, which changes the
        // grid, its title, its tabs and its mode.
        self.do_window_requests(setup);
        self.follow_color_scheme(setup);
        self.follow_settings(setup);
        self.view.set_font_px(self.session.font_px());
        self.fit_panes();
        self.view.set_title(self.session.title());
        let active = self.session.active_tab();
        self.view
            .set_tabs(self.session.tab_looks(self.show_index), active);
        // An input method composes text. Where key presses are not text but
        // belong to the bindings, it would only swallow them.
        self.view.set_ime_allowed(self.session.takes_text());
        // The pointer has the shape that goes with what it is over in the panes,
        // which the keys held, a program that asked for the mouse and a pane that
        // moved under it can change.
        let mods = mods_from(self.modifiers);
        let over = self.view.pane_pointer();
        let shape = over.map(|at| self.session.pointer_shape(at, mods));
        self.view.set_pane_cursor(shape);
        // A pane that the window does not show as it is now, with its
        // place, its overlay and its focus, is as good a reason to draw as
        // a terminal that changed. The session hands out what it has unless
        // something changed, so asking costs next to nothing.
        let changed = self.session.take_changed();
        let (panes, separators) = self.session.scene(self.active);
        let looks = panes.map(|(view, _)| view);
        let stale = self.view.is_stale(looks, separators);
        // The window can have a draw of its own due, with nothing changed:
        // by now, or at a time to wake up at.
        let due = self.view.redraw_due();
        let overdue = due.is_some_and(|due| due <= Instant::now());
        let later = due.filter(|_| !overdue);
        self.redraw_wanted |= changed || stale || overdue;

        // A redraw that has to wait for the next frame is a time to wake up
        // at; one that does not is asked for now.
        let frame = self.redraw_wanted.then(|| self.view.next_frame()).flatten();
        if self.redraw_wanted && frame.is_none() {
            self.view.request_redraw();
            self.redraw_wanted = false;
        }
        // What to wake up and draw for: that frame, or the window's draw.
        let draw = earlier(frame, later);
        let flow = match (self.session.has_output(), self.gather_until) {
            // More output is queued than fitted in the slice: come straight
            // back, once the events that arrived meanwhile are handled.
            (true, None) => ControlFlow::Poll,
            (true, Some(gathered)) => {
                ControlFlow::WaitUntil(draw.map_or(gathered, |draw| draw.min(gathered)))
            }
            // A recording that is played has its next output due at a
            // moment that it knows. With nothing due, of that or of the
            // window, sleep until an event arrives.
            (false, _) => {
                let due = earlier(draw, self.session.due());
                due.map_or(ControlFlow::Wait, ControlFlow::WaitUntil)
            }
        };
        event_loop.set_control_flow(flow);
    }

    /// Writes the tabs down, if they are to be, and it is time: a moment
    /// after the last change, and not if the file already says what they
    /// are.
    fn write_tabs(&mut self) {
        let Some(file) = &self.session_file else {
            return;
        };
        let view = &self.view;
        let due = self.session.take_remembered(Instant::now(), || view.place());
        if let Some(saved) = due {
            write_session(file, &mut self.session, saved);
        }
    }

    /// Writes the tabs down as the program ends, whether or not it is
    /// time. The window is hidden by now, and what it was is known.
    fn write_last_tabs(&mut self) {
        let Some(file) = &self.session_file else {
            return;
        };
        if let Some(saved) = self.session.take_last_remembered(self.view.place()) {
            write_session(file, &mut self.session, saved);
        }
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

#[cfg(test)]
mod tests {
    use std::sync::mpsc;

    use super::pane::tests::{
        FOUR, HEADER, SCROLLBACK, TIMEOUT, close, lines_held, pump_until, rows, shell,
    };
    use super::recordings::tests::TempDir;
    use super::*;
    use crate::profiles;
    use crate::pty::Shell;

    /// The grid the first shells of these tests are started for.
    const GRID: Size = Size::new(100, 30);

    /// True once a row of `pane` is `text` and nothing else.
    fn shows(pane: &Pane, text: &str) -> bool {
        rows(pane).iter().any(|row| row == text)
    }

    /// What starts `shell` in every pane, and how those panes wake whoever
    /// owns them.
    fn starter(shell: Shell) -> (Starter, Waker) {
        let waker = Waker::default();
        let starter = Starter {
            profile: setup::profile_of(shell, profiles::OnExit::Auto),
            scrollback: SCROLLBACK,
            waker: waker.clone(),
        };
        (starter, waker)
    }

    /// The first shell of `starter`, started for a window of `grid` cells.
    fn first_of(starter: &Starter, grid: Size) -> Option<FirstShell> {
        FirstShell::start(starter.clone(), starter.profile.clone(), grid)
    }

    #[test]
    fn a_wake_goes_nowhere_until_there_is_somewhere_for_it_to_go() {
        let waker = Waker::default();
        let copy = waker.clone();
        copy.wake(PaneId(3));

        let (sender, wakes) = mpsc::channel();
        waker.connect(move |pane| sender.send(pane).unwrap());
        // The one from before is not kept, and a copy leads where the
        // original does.
        assert!(wakes.try_recv().is_err());
        copy.wake(PaneId(4));
        waker.wake(PaneId(5));
        let woken: Vec<PaneId> = wakes.try_iter().collect();
        assert_eq!(woken, [PaneId(4), PaneId(5)]);
    }

    #[test]
    fn the_first_shell_is_under_way_before_anything_can_be_woken_for_it() {
        let (starter, waker) = starter(shell("cmd.exe", &["/d", "/k", "echo early"]));
        let first = first_of(&starter, GRID).unwrap();
        let mut pane = first.take().unwrap();
        assert_eq!(pane.id(), FIRST_PANE);
        assert_eq!(pane.terminal().size(), GRID);

        // What it prints while nothing can be woken for it is found by
        // looking unasked.
        let deadline = Instant::now() + TIMEOUT;
        while !shows(&pane, "early") {
            assert!(Instant::now() < deadline, "timed out waiting for output");
            thread::sleep(Duration::from_millis(5));
            pane.pump(SLICE);
        }

        // From the moment there is something to wake, it is woken.
        let (sender, wakes) = mpsc::channel();
        waker.connect(move |pane| {
            // The test may be over by the time the shell exits.
            let _ = sender.send(pane);
        });
        pane.send_text("echo later\r");
        pump_until(&mut pane, &wakes, "the answer", |pane| shows(pane, "later"));
        close(pane);
    }

    #[test]
    fn a_pane_is_drawn_in_the_scheme_that_the_profile_it_is_started_from_names() {
        let (mut starter, _) = starter(shell("cmd.exe", &["/d", "/k", "echo themed"]));
        let dracula = setup::scheme_theme(crate::config::schemes::find("Dracula").unwrap());
        let named = |scheme: &str| Profile {
            color_scheme: Some(scheme.to_owned()),
            ..starter.profile.clone()
        };

        // However the name is written.
        for scheme in ["Dracula", "dracula"] {
            let profile = named(scheme);
            let pane = starter.pane(PaneId(7), GRID, Source::Profile(&profile));
            let pane = pane.unwrap();
            assert_eq!(pane.theme(), Some(&dracula), "{scheme}");
            close(pane);
        }
        // A profile that names none, and one that names a scheme there is
        // none of, are drawn in the colours of the window.
        for profile in [starter.profile.clone(), named("Dracul")] {
            let pane = starter.pane(PaneId(8), GRID, Source::Profile(&profile));
            let pane = pane.unwrap();
            assert_eq!(pane.theme(), None);
            close(pane);
        }
        // The profile that new tabs open with has a scheme like the others.
        starter.profile = named("Dracula");
        let pane = starter.pane(PaneId(9), GRID, Source::Shell).unwrap();
        assert_eq!(pane.theme(), Some(&dracula));
        close(pane);
    }

    #[test]
    fn a_first_shell_that_cannot_be_started_says_why_and_leaves_nothing() {
        let (missing, _) = starter(shell("no-such-program-for-ferterm.exe", &[]));
        let first = first_of(&missing, GRID).unwrap();
        let why = first.take().err().unwrap();
        assert!(why.contains("no-such-program-for-ferterm.exe"), "{why}");

        let first = first_of(&missing, GRID).unwrap();
        assert!(first.abandon(TIMEOUT));
    }

    #[test]
    fn a_first_shell_that_gets_no_pane_is_ended() {
        let (starter, _) = starter(shell("cmd.exe", &[]));
        let first = first_of(&starter, GRID).unwrap();
        assert!(first.abandon(TIMEOUT), "the shell outlived the start");
    }

    #[test]
    fn every_pane_is_started_with_the_scrollback_of_its_starter() {
        let (mut starter, _) = starter(shell("cmd.exe", &[]));
        starter.scrollback = 3;
        let size = Size::new(40, 4);
        let first = first_of(&starter, size).unwrap();
        let mut spawn = spawner(starter, first.take().unwrap());
        for id in [FIRST_PANE, PaneId(1)] {
            let mut pane = spawn(id, size, Source::Shell).unwrap();
            pane.terminal_mut().advance(&b"line\r\n".repeat(50));
            assert_eq!(lines_held(&pane), 4 + 3, "{id:?}");
            close(pane);
        }
    }

    #[test]
    fn a_plain_spawner_starts_each_pane_as_its_starter_does_now() {
        let (mut starter, _) = starter(shell("cmd.exe", &[]));
        starter.scrollback = 3;
        let size = Size::new(40, 4);
        let mut spawn = plain_spawner(starter.clone());
        let mut pane = spawn(PaneId(5), size, Source::Shell).unwrap();
        assert_eq!(pane.id(), PaneId(5));
        pane.terminal_mut().advance(&b"line\r\n".repeat(50));
        assert_eq!(lines_held(&pane), 4 + 3);
        close(pane);

        // Another starter is another spawner, which has what that has.
        starter.scrollback = 6;
        let mut spawn = plain_spawner(starter.clone());
        let mut pane = spawn(PaneId(6), size, Source::Shell).unwrap();
        pane.terminal_mut().advance(&b"line\r\n".repeat(50));
        assert_eq!(lines_held(&pane), 4 + 6);
        close(pane);

        // And a shell that cannot be started is told, for the user.
        starter.profile = setup::profile_of(
            shell("ferterm-no-such-program.exe", &[]),
            profiles::OnExit::Auto,
        );
        let mut spawn = plain_spawner(starter);
        let said = spawn(PaneId(7), size, Source::Shell).err().unwrap();
        assert!(
            said.starts_with("cannot start ferterm-no-such-program.exe"),
            "{said}"
        );
    }

    #[test]
    fn the_first_pane_gets_the_shell_started_ahead_and_the_next_one_its_own() {
        let (starter, _) = starter(shell("cmd.exe", &[]));
        let first = first_of(&starter, GRID).unwrap();
        let mut spawn = spawner(starter, first.take().unwrap());

        // Started for one grid, it is given the size that is asked for.
        let (size, other_size) = (Size::new(50, 5), Size::new(40, 4));
        assert_ne!(size, GRID);
        let pane = spawn(FIRST_PANE, size, Source::Shell).unwrap();
        let other = spawn(PaneId(1), other_size, Source::Shell).unwrap();
        assert_eq!((pane.id(), pane.terminal().size()), (FIRST_PANE, size));
        assert_eq!(other.id(), PaneId(1));
        assert_eq!(other.terminal().size(), other_size);
        close(pane);
        close(other);
    }

    // Panes that play a recording, which is what `--play` starts with.

    /// A way to hear the wakes of the panes that `waker` is for.
    fn wakes_of(waker: &Waker) -> mpsc::Receiver<PaneId> {
        let (sender, wakes) = mpsc::channel();
        waker.connect(move |pane| {
            // The test may be over by the time a pane has something.
            let _ = sender.send(pane);
        });
        wakes
    }

    #[test]
    fn a_pane_that_plays_is_started_without_a_shell_and_wakes_for_its_file() {
        let dir = TempDir::missing("app-plays");
        let file = dir.write("demo.cast", &format!("{HEADER}{FOUR}"));
        // A shell that cannot be started, to show that none is.
        let (starter, waker) = starter(shell("no-such-program-for-ferterm.exe", &[]));
        let wakes = wakes_of(&waker);
        let playing = starter.pane(PaneId(4), GRID, Source::Recording(&file));
        let mut pane = playing.unwrap();
        assert_eq!(pane.id(), PaneId(4));
        assert_eq!(wakes.recv_timeout(TIMEOUT), Ok(PaneId(4)));
        while pane.pump(SLICE) {}
        // The terminal is the recording's, with the scrollback of the
        // starter, in a pane of the size asked for.
        assert!(shows(&pane, "one"));
        assert_eq!(pane.terminal().size(), Size::new(20, 4));
        pane.terminal_mut()
            .advance(&b"line\r\n".repeat(SCROLLBACK + 50));
        assert_eq!(lines_held(&pane), 4 + SCROLLBACK as u64);
        close(pane);
        assert!(starter.pane(PaneId(5), GRID, Source::Shell).is_err());

        // A file that is not there makes a pane all the same, which says
        // what is wrong when it is looked at.
        let missing = dir.0.join("gone.cast");
        let unplayable = starter.pane(PaneId(6), GRID, Source::Recording(&missing));
        let mut pane = unplayable.unwrap();
        assert_eq!(wakes.recv_timeout(TIMEOUT), Ok(PaneId(6)));
        pane.pump(SLICE);
        let mut news = Vec::new();
        pane.take_news(&mut news);
        assert!(news[0].starts_with("cannot play gone.cast: "), "{news:?}");
        assert!(!pane.has_ended());
        close(pane);
    }

    #[test]
    fn the_first_pane_can_be_one_that_plays_and_the_next_one_has_a_shell() {
        let dir = TempDir::missing("app-first");
        let file = dir.write("demo.cast", &format!("{HEADER}{FOUR}"));
        let (starter, waker) = starter(shell("cmd.exe", &[]));
        let wakes = wakes_of(&waker);
        let first = starter.pane(FIRST_PANE, GRID, Source::Recording(&file));
        let mut spawn = spawner(starter, first.unwrap());

        // Whatever is asked for first, it is the pane that was made ahead.
        let (size, other_size) = (Size::new(12, 3), Size::new(40, 4));
        let mut pane = spawn(FIRST_PANE, size, Source::Shell).unwrap();
        assert_eq!(wakes.recv_timeout(TIMEOUT), Ok(FIRST_PANE));
        while pane.pump(SLICE) {}
        assert!(shows(&pane, "one"));
        // It was told the room it has, which is less than its recording
        // takes: its title says so.
        let mut title = String::new();
        pane.title(&mut title);
        assert!(title.contains(" cut 20x4 demo.cast"), "{title}");

        let other = spawn(PaneId(1), other_size, Source::Shell).unwrap();
        assert_eq!(other.terminal().size(), other_size);
        assert!(other.takes_text() && !pane.takes_text());
        close(pane);
        close(other);
    }
}
