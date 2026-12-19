//! The program as a whole: windows, each with tabs, each tab divided into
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
//!   and above what, how much of it shows, and where a tab that is dragged
//!   out of its strip is let go of.
//! - `ui`: one window as the program has it: its session and its view, the
//!   events that are for it, and what it asks of the program that is not its
//!   own to do.
//! - `windows`: the windows of the program, all in this one process: which
//!   one an event is for, what they share, opening one, closing one, and
//!   taking a tab out of one to put it in another.
//!
//! This file is the event loop that connects them, and it decides when things
//! happen. All state belongs to the main thread. It sleeps until an event
//! arrives: nothing polls and no timer runs while nothing is going on,
//! however many panes and windows there are. The one thing it wakes up for
//! by the clock is a recording that is playing, at the moment that recording
//! next has something to show; one that is paused or at its end asks for
//! nothing.
//!
//! At the start two things take tens of milliseconds each and neither
//! needs the other: starting the first shell and opening the window. So
//! the shell is started first of all, on a thread of its own, and the
//! window is opened meanwhile. The window is shown once the shell is known
//! to have started, and with its first picture in it. The other windows of
//! the last run are opened after it.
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
//! There is one process for all the windows because a shell cannot be handed
//! from one process to another, and a tab that is dragged out of a window
//! into another, or into one of its own, goes with its shells running. A
//! window has its own tabs and panes, and what is common to all is made
//! once. The panes of the program are numbered by one count, and the thread
//! that reads a shell wakes the event loop for the number of its pane,
//! which goes to whichever window has the pane then.
//!
//! What a command asks of the window itself, as to keep it above the others
//! or to open another one, the session cannot do: it has no window. It is
//! left as a request, which is taken from it after each event and done here.
//! The global hotkey, if the settings ask for one, is heard by a thread of
//! its own that sleeps until it is pressed and then wakes the event loop,
//! which shows or hides the docked window, or else the one that had the
//! keyboard last.
//!
//! The config file is watched by a thread of its own in the same way. When
//! the file has been saved, the event loop reads it again and applies what
//! is different in it to every window that is open: the colours, the fonts,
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
//!                                         of the window that has the pane
//!
//! the thread of the hotkey ─► Wake::Hotkey ─► a window is shown or hidden
//!
//! the thread of the watch ─► Wake::ConfigChanged ─► Setup::reload ─► every window, and
//!                                                   the starter, are given what is
//!                                                   different
//!
//! Session::take_window_requests ─► the window is kept above others, fills the
//!                                  screen; or an ask: another window is opened,
//!                                  or a tab goes to one
//!
//! mouse ─► View ─► a button or a tab of the strip, the window moved or resized,
//!                  or a pane given the keyboard; never a shell. A tab let go of
//!                  far from the strip is an ask: it goes into the window whose
//!                  strip is there, or into a new one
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
mod ui;
mod window;
mod windows;

use std::ffi::OsString;
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use ferterm_core::Size;
use winit::application::ApplicationHandler;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy};
use winit::window::WindowId;

use self::pane::{Pane, PaneId};
use self::panes::{FIRST_PANE, Source, Spawn};
use self::setup::Setup;
use self::windows::Windows;
use crate::hotkey;
use crate::profiles::Profile;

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
    /// From the thread that reads what the git panel of a window says: there
    /// is news of it.
    GitPanel,
}

/// Runs the program until its last window is closed, or its last pane
/// closes, or the user asks to quit. `args` is the command line without the
/// program's name.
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
        proxy: None,
        windows: None,
        failure: None,
    };
    let ran = match EventLoop::<Wake>::with_user_event().build() {
        Ok(event_loop) => {
            let proxy = event_loop.create_proxy();
            app.proxy = Some(proxy.clone());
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
    // closed a moment ago, in every window. With them the recordings that
    // were being made, whose ends would be lost. The windows are hidden by
    // now.
    let mut gone = true;
    if let Some(first) = app.first {
        gone &= first.abandon(CLOSE_TIMEOUT);
    }
    if let Some(windows) = app.windows {
        gone &= windows.close(CLOSE_TIMEOUT);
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
    /// The way to wake the event loop from another thread. `None` until
    /// there is an event loop.
    proxy: Option<EventLoopProxy<Wake>>,
    /// `None` until the event loop has started, and for good if starting
    /// failed.
    windows: Option<Windows>,
    /// Why the program could not start.
    failure: Option<String>,
}

impl ApplicationHandler<Wake> for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.windows.is_some() || self.failure.is_some() {
            return;
        }
        let Some(proxy) = self.proxy.clone() else {
            return;
        };
        match Windows::start(
            event_loop,
            &mut self.setup,
            &mut self.starter,
            &mut self.first,
            proxy,
        ) {
            Ok(windows) => self.windows = Some(windows),
            Err(message) => {
                self.failure = Some(message);
                leave(event_loop);
            }
        }
    }

    fn user_event(&mut self, _event_loop: &ActiveEventLoop, wake: Wake) {
        let Some(windows) = &mut self.windows else {
            return;
        };
        match wake {
            Wake::Pane(pane) => windows.woken(pane),
            Wake::Hotkey => windows.hotkey_pressed(),
            Wake::ConfigChanged => windows.config_changed(&mut self.setup, &mut self.starter),
            Wake::GitPanel => windows.git_panel_news(),
        }
    }

    fn window_event(&mut self, _event_loop: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        if let Some(windows) = &mut self.windows {
            windows.window_event(id, event);
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        if let Some(windows) = &mut self.windows {
            windows.settle(event_loop, &mut self.setup, &mut self.starter);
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
