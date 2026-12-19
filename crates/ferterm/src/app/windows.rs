//! The windows of the program, all in one process, and what they share.
//!
//! A shell cannot be passed from one process to another, so that a tab can
//! be torn off one window and be put in another with its shells running,
//! every window is in this process: one event loop, and a [`Ui`] for each
//! window, with its own view, its own tabs and its own panes. What they
//! share is what is asked of the settings once and made for each, what
//! numbers the panes (so that no two panes of the program have one number),
//! the global hotkey, the watch on the config file and the file that the
//! tabs of every window are written down in.
//!
//! - `moving`: opening a window, and taking a tab out of one window to put it
//!   in another, or in one of its own.
//! - `config`: the settings as the windows have them: what is made of the
//!   config file when it was saved, and what the windows ask to be written
//!   in it.
//!
//! # Events
//!
//! An event is for one window, and goes to it. A wake for a pane goes to the
//! window that has the pane now, which is not the window that started it if
//! its tab was moved since: the thread that reads the shell knows nothing of
//! that, and wakes for the pane's number.
//!
//! What a window cannot do alone, it asks for ([`Ask`]), and the asks are
//! taken when the event loop is about to wait. So are what each window has to
//! apply or to draw, and the time to wake up at is the earliest that any of
//! them wants.
//!
//! # Ending
//!
//! A window that is closed ends its shells at once and does not wait for
//! them: the others go on. The program ends with its last window, or when
//! the user asks to quit; the shells that are still going are waited for
//! then, all together, as they are for one window.
//!
//! # The file of the tabs
//!
//! One file describes every window, in the order they were opened in. It is
//! written when something changed in one of them, or when a window came or
//! went, a moment after the first such change and not if it says what it
//! says already, and when the program ends. A window that is closed with the
//! close button while others are open is not remembered; one that is open
//! when the program ends is.

mod config;
mod moving;

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoopProxy};
use winit::window::WindowId;

use self::config::ConfigWatch;
use super::pane::{Ending, PaneId};
use super::panes::{self, FIRST_PANE, PaneIds, Panes, Source};
use super::recordings::Recordings;
use super::remember::{Restored, Roster};
use super::session::Session;
use super::setup::Setup;
use super::ui::{Ask, Ui, options_of, sooner};
use super::window::View;
use super::{FirstShell, Starter, Wake, leave, listen_for_hotkey, plain_spawner, spawner};
use crate::command::Command;
use crate::hotkey;
use crate::profiles::Catalog;
use crate::render::Fonts;
use crate::state;

/// What the settings give to every window, which is asked for once: the
/// fonts are read from the disk, and what is wrong with the key bindings is
/// told whenever they are asked for. A window that is opened later is given
/// copies.
struct Parts {
    fonts: Fonts,
    keymap: crate::input::Keymap,
    catalog: Catalog,
}

/// The windows of the program.
pub struct Windows {
    /// The windows, in the order they were opened in.
    uis: Vec<Ui>,
    /// What numbers the panes of every window.
    ids: PaneIds,
    parts: Parts,
    /// The shells of windows that were closed, which are told to end and are
    /// waited for when the program ends.
    lingering: Vec<Ending>,
    /// The global hotkey, while it is the program's.
    hotkey: Option<hotkey::Listener>,
    watch: ConfigWatch,
    /// The way to wake the event loop from another thread.
    proxy: EventLoopProxy<Wake>,
    /// The file that the tabs are written down in as they change and when
    /// the program ends, if they are.
    session_file: Option<PathBuf>,
    /// When the file is due because a window came or went.
    roster: Roster,
    /// What counts when the windows have the keyboard: the number of times
    /// one has got it.
    clock: u64,
}

impl Windows {
    /// Opens the first window as `setup` asks for it, with the shell that
    /// `first` has been starting in its first pane, or one that `starter`
    /// starts now if there is none, and shows it. `starter` is what every
    /// pane to come is started with. The other windows of the last run, if
    /// they are to be opened again, are opened after it.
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
    /// the event loop that `proxy` is the way to. One that cannot be, since
    /// another program has it, is a notice like what is wrong with the file.
    ///
    /// # Errors
    ///
    /// Returns a message for the user if there is no font or no window to
    /// be had, or the shell could not be started. No window has been shown
    /// then. A first shell that has started is left in `first` if it was
    /// the font or the window that failed, for the caller to end.
    pub fn start(
        event_loop: &ActiveEventLoop,
        setup: &mut Setup,
        starter: &mut Starter,
        first: &mut Option<FirstShell>,
        proxy: EventLoopProxy<Wake>,
    ) -> Result<Windows, String> {
        let (fonts, font_px) = (setup.fonts()?, setup.font_px());
        let options = setup.window_options();
        let theme = setup.theme();
        let mut view = View::open(event_loop, fonts.clone(), font_px, theme, setup.grid(), options)?;
        // The window is as it was when the program last ran, if the tabs
        // of that run are opened again.
        if let Some(window) = setup.resumed_window() {
            view.restore_place(&window);
        }
        // That of a tab without a git panel, as the first one is.
        let (grid, _) = view.grid_sizes();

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
        let ids = PaneIds::default();
        let panes = Panes::sharing(spawner(starter.clone(), pane), ids.clone());
        let resumed = setup.take_resumed();
        let keymap = setup.keymap();
        let recordings = Recordings::new(setup.recordings_dir());
        let alphabet = setup.hint_alphabet();
        // After the first pane has what it is started with, which is what
        // the tabs of the last run say of it, or else what stands in.
        let mut session = match resumed {
            Some(restored) => Session::restoring(
                panes,
                grid,
                keymap.clone(),
                font_px,
                alphabet,
                recordings,
                restored,
            )?,
            None => Session::starting(panes, grid, keymap.clone(), font_px, alphabet, recordings)?,
        };
        let parts = Parts {
            fonts,
            keymap,
            catalog: setup.catalog(),
        };
        let mut windows = Windows {
            uis: Vec::new(),
            ids,
            parts,
            lingering: Vec::new(),
            hotkey: listen_for_hotkey(setup, &proxy),
            watch: ConfigWatch::new(proxy.clone()),
            proxy,
            session_file: setup.session_file().map(Path::to_path_buf),
            roster: Roster::default(),
            clock: 0,
        };
        windows.equip(&mut session, setup);
        // Whatever the first shell printed before there was an event loop
        // to wake has asked for nothing, so it is looked for unasked. A
        // first pane that plays a recording is woken for its file like any
        // other, and finds nothing yet.
        session.woken(FIRST_PANE);
        let later = setup.take_more_resumed();
        // Asked last, when everything that can add to it has been done. A
        // release build on Windows has no console for stderr to reach, so
        // the window says it too.
        let problems = setup.problems();
        for line in &problems {
            eprintln!("ferterm: {line}");
        }
        session.notify(problems);
        let mut ui = Ui::new(view, session, setup, true, windows.proxy.clone());
        windows.watch.ensure(setup);
        // The first picture is put in the window as it comes on the screen,
        // and not left for the system to ask for: until it is there, the
        // window has nothing of its own to show.
        ui.show();
        windows.uis.push(ui);
        for restored in &later {
            windows.open_restored(event_loop, setup, starter, restored);
        }
        Ok(windows)
    }

    /// Makes `session` as every window's is, from what `setup` says.
    fn equip(&self, session: &mut Session, setup: &Setup) {
        session.set_remembering(self.session_file.is_some());
        session.set_color_scheme(setup.scheme());
        session.set_profiles(self.parts.catalog.clone());
        let (bell, cursor, paste) = setup.signals();
        session.set_signals(bell, cursor, paste);
        session.set_mouse(setup.mouse().clone());
    }

    /// Opens a window that has no tab, in the place and the size that
    /// `place` says if it does, with the text at `font_px`. It is not shown:
    /// whoever gives it tabs does that.
    ///
    /// # Errors
    ///
    /// Returns a message for the user if there is no window to be had.
    fn open_empty(
        &self,
        event_loop: &ActiveEventLoop,
        setup: &Setup,
        starter: &Starter,
        place: Option<&state::Window>,
        font_px: f32,
    ) -> Result<Ui, String> {
        // Not docked: that is for the window that the program was started
        // with, and another one would lie over it.
        let options = options_of(setup.window_options(), false);
        let fonts = self.parts.fonts.clone();
        let mut view = View::open(event_loop, fonts, font_px, setup.theme(), setup.grid(), options)?;
        if let Some(place) = place {
            view.restore_place(place);
        }
        let panes = Panes::sharing(plain_spawner(starter.clone()), self.ids.clone());
        let recordings = Recordings::new(setup.recordings_dir());
        let mut session = Session::empty(
            panes,
            view.grid_sizes().0,
            self.parts.keymap.clone(),
            font_px,
            setup.hint_alphabet(),
            recordings,
        );
        self.equip(&mut session, setup);
        Ok(Ui::new(view, session, setup, false, self.proxy.clone()))
    }

    /// Opens a window on the tabs that `restored` describes, which are those
    /// of a window of the last run, and shows it. A window that cannot be had
    /// is told on stderr, and is left out: the others are not lost to it.
    fn open_restored(
        &mut self,
        event_loop: &ActiveEventLoop,
        setup: &Setup,
        starter: &Starter,
        restored: &Restored,
    ) {
        let opened = self.open_empty(
            event_loop,
            setup,
            starter,
            restored.window.as_ref(),
            setup.font_px(),
        );
        let mut ui = match opened {
            Ok(ui) => ui,
            Err(said) => {
                eprintln!("ferterm: cannot open a window again: {said}");
                return;
            }
        };
        ui.session.open_restored(restored);
        if ui.session.is_over() {
            // Nothing that was described could be opened.
            self.lingering.extend(ui.session.end_all());
            return;
        }
        ui.show();
        self.uis.push(ui);
    }

    /// Where the window with this id is in the order they were opened in.
    fn index_of(&self, id: WindowId) -> Option<usize> {
        self.uis.iter().position(|ui| ui.id() == id)
    }

    /// Notes that a window came or went, for the file of the tabs.
    fn touch_roster(&mut self) {
        if self.session_file.is_some() {
            self.roster.touch(Instant::now());
        }
    }

    /// An event for the window `id`.
    pub fn window_event(&mut self, id: WindowId, event: WindowEvent) {
        let Some(at) = self.index_of(id) else {
            return;
        };
        if matches!(event, WindowEvent::Focused(true)) {
            self.clock += 1;
            self.uis[at].focused_at = self.clock;
        }
        self.uis[at].window_event(event);
    }

    /// The pane `pane` has output to apply or has exited: tells the window
    /// that has it now. A pane that no window has, as one that was closed a
    /// moment ago, is none of the windows' business.
    pub fn woken(&mut self, pane: PaneId) {
        let owner = owner_of(self.uis.iter().map(|ui| &ui.session), pane);
        if let Some(at) = owner {
            self.uis[at].session.woken(pane);
        }
    }

    /// The global hotkey was pressed: the window that it is for goes off
    /// the screen if it is in front, and otherwise comes to the front with
    /// the keyboard.
    pub fn hotkey_pressed(&mut self) {
        let windows: Vec<(bool, u64)> = self
            .uis
            .iter()
            .map(|ui| (ui.view.is_docked(), ui.focused_at))
            .collect();
        if let Some(at) = hotkey_target(&windows) {
            self.uis[at].hotkey_pressed();
        }
    }

    /// A git panel has news, and which window's it is, is for each to see.
    pub fn git_panel_news(&mut self) {
        for ui in &mut self.uis {
            ui.take_git_panel_news();
        }
    }

    /// Runs when every event that was waiting has been handled, just before
    /// the event loop would sleep: has each window apply its output and do
    /// what it was asked to, takes what they ask of the program, ends what
    /// is over, writes down the tabs, and says what to wake up for.
    pub fn settle(
        &mut self,
        event_loop: &ActiveEventLoop,
        setup: &mut Setup,
        starter: &mut Starter,
    ) {
        self.follow_profile_changes(setup, starter);
        for ui in &mut self.uis {
            ui.pump();
            ui.do_window_requests();
        }
        self.follow_asks(event_loop, setup, starter);
        if self.finish(event_loop) {
            return;
        }
        self.write_tabs(false);

        // Each window follows its session: its font size, which changes the
        // grid, its title, its tabs and its mode.
        self.follow_settings(setup);
        let mut flow = ControlFlow::Wait;
        for ui in &mut self.uis {
            ui.follow_scheme(setup);
            flow = sooner(flow, ui.follow());
        }
        // The file, if a window came or went.
        if let Some(due) = self.roster.due() {
            flow = sooner(flow, ControlFlow::WaitUntil(due));
        }
        event_loop.set_control_flow(flow);
    }

    /// Does what the windows asked of the program since the last time.
    fn follow_asks(
        &mut self,
        event_loop: &ActiveEventLoop,
        setup: &mut Setup,
        starter: &mut Starter,
    ) {
        let mut asked = Vec::new();
        for ui in &mut self.uis {
            let id = ui.id();
            asked.extend(ui.take_asks().into_iter().map(|ask| (id, ask)));
        }
        for (id, ask) in asked {
            // The window may be gone, by what was asked before.
            let Some(at) = self.index_of(id) else {
                continue;
            };
            match ask {
                Ask::Close => self.close_asked(at),
                Ask::NewWindow => self.new_window(event_loop, setup, starter, at),
                Ask::TabToNewWindow(tab) => {
                    let place = self.uis[at].view.place_beside();
                    self.tab_to_new_window(event_loop, setup, starter, at, tab, place);
                }
                Ask::TabDropped { tab, at: screen } => {
                    self.tab_dropped(event_loop, setup, starter, at, tab, screen);
                }
                Ask::OpenConfigFile => self.open_config_file(setup, at),
            }
        }
    }

    /// The window `at` was asked to close, as by its close button: it goes
    /// off the screen at once, and the program ends with its last window,
    /// which keeps the tabs it had for the next run.
    fn close_asked(&mut self, at: usize) {
        self.uis[at].view.hide();
        if self.uis.len() == 1 {
            self.uis[at].session.execute(Command::Quit);
        } else {
            self.close_window(at);
        }
    }

    /// Closes the window `at`: it goes off the screen and its shells are
    /// told to end, which is not waited for. It is not among the windows
    /// that the next run opens again.
    fn close_window(&mut self, at: usize) {
        let Ui { session, view, .. } = self.uis.remove(at);
        view.hide();
        drop(view);
        // Those that are gone by now need not be kept.
        self.lingering.retain(|ending| !ending.wait(Duration::ZERO));
        self.lingering.extend(session.end_all());
        self.touch_roster();
    }

    /// Ends what is over: the whole program where the user asked to quit,
    /// and the windows that have no tab left, which are closed. Returns
    /// true if the program is to end, and the event loop is told so.
    fn finish(&mut self, event_loop: &ActiveEventLoop) -> bool {
        let quit = self.uis.iter().any(|ui| ui.session.quit_asked());
        if !quit {
            let mut at = 0;
            while at < self.uis.len() {
                if self.uis[at].session.is_over() {
                    self.close_window(at);
                } else {
                    at += 1;
                }
            }
        }
        if !quit && !self.uis.is_empty() {
            return false;
        }
        // Off the screen at once: ending the shells can take seconds.
        for ui in &self.uis {
            ui.view.hide();
        }
        self.write_tabs(true);
        leave(event_loop);
        true
    }

    /// Writes the tabs of every window down, if they are to be, and it is
    /// time: a moment after the last change, and not if the file already
    /// says what they are. With `last`, as the program ends, whether or not
    /// it is time. The windows are hidden by then, and what they were is
    /// known.
    ///
    /// A file that cannot be written is told on stderr and tried again with
    /// the next change: the tabs are what they are, and a program that
    /// cannot keep a note of them has not failed.
    fn write_tabs(&mut self, last: bool) {
        let Some(file) = &self.session_file else {
            return;
        };
        let windows = self
            .uis
            .iter_mut()
            .map(|ui| (&mut ui.session, ui.view.place()));
        let written = windows_to_write(windows, &mut self.roster, Instant::now(), last);
        let Some(windows) = written else {
            return;
        };
        // A window that has no tab is on its way out, and is not remembered.
        let kept: Vec<state::Saved> = windows
            .iter()
            .filter(|window| !window.tabs.is_empty())
            .cloned()
            .collect();
        match state::save(file, &kept) {
            Ok(()) => {
                for (ui, saved) in self.uis.iter_mut().zip(windows) {
                    ui.session.wrote(saved);
                }
            }
            Err(error) => eprintln!("ferterm: cannot write down the tabs: {error}"),
        }
    }

    /// Ends the program's shells and waits for them to be gone, those of the
    /// windows that were closed earlier among them, but not longer than
    /// `timeout` in all. Returns false if that took longer.
    ///
    /// Call this before the process exits: a shell that is still on its way
    /// out then is left running. The windows go away first, and with them
    /// the hotkey and the watch on the file, so that nothing answers while
    /// the shells end, or wakes an event loop that is gone.
    pub fn close(self, timeout: Duration) -> bool {
        let Windows {
            uis,
            mut lingering,
            hotkey,
            watch,
            ..
        } = self;
        drop(hotkey);
        drop(watch);
        for ui in uis {
            let Ui { session, view, .. } = ui;
            drop(view);
            lingering.extend(session.end_all());
        }
        panes::wait_for(&lingering, timeout)
    }
}

/// What the file of the tabs is to say, if it is to be written: the tabs of
/// every one of `windows`, a session and where its window is, in the order
/// they were opened in. `None` if the file is as it was, or it is not time.
///
/// It is to be written if a window has something to say that it did not
/// say the last time that it was written, and it is its time, which is a
/// moment after the first change; or if `roster` says that a window came or
/// went and it is its time, because the file says which there are. With
/// `last`, as the program ends, every window is looked at whether or not it
/// is time. The windows that have nothing new are in the file all the same,
/// as they are.
///
/// The roster is told that the file has been looked at only when it was its
/// time to be: a window that went a moment ago still makes the file due
/// when the moment has passed, or when the program ends.
pub fn windows_to_write<'a>(
    windows: impl IntoIterator<Item = (&'a mut Session, Option<state::Window>)>,
    roster: &mut Roster,
    now: Instant,
    last: bool,
) -> Option<Vec<state::Saved>> {
    let mut windows: Vec<_> = windows.into_iter().collect();
    let came_or_went = if last {
        roster.is_changed()
    } else {
        roster.is_due(now)
    };
    if !last && !came_or_went && !windows.iter().any(|(session, _)| session.remember_is_due(now)) {
        return None;
    }
    let mut changed = came_or_went;
    let mut saved = Vec::with_capacity(windows.len());
    for (session, place) in &mut windows {
        let place = *place;
        let new = if last {
            session.take_last_remembered(place)
        } else {
            session.take_remembered(now, || place)
        };
        changed |= new.is_some();
        saved.push(new.unwrap_or_else(|| session.remembered(place)));
    }
    if came_or_went {
        roster.settle();
    }
    changed.then_some(saved)
}

/// Which of the sessions has the pane `pane`: where it is among them, or
/// `None` if none has. A pane is in one session at a time, and which one
/// changes when its tab is moved to another window.
pub fn owner_of<'a>(sessions: impl IntoIterator<Item = &'a Session>, pane: PaneId) -> Option<usize> {
    sessions.into_iter().position(|session| session.owns(pane))
}

/// Which window had the keyboard last, of windows each described as when it
/// last had it: counted by the program, a greater number being later, and 0
/// never. The first of them if none ever had it. `None` if there is none.
pub fn latest_focus(focused: &[u64]) -> Option<usize> {
    let latest = focused.iter().copied().max()?;
    focused.iter().position(|&at| at == latest)
}

/// Which window the global hotkey is for, of windows each described as
/// whether it is docked and when it last had the keyboard: the one that is
/// docked, which the hotkey is for in the first place, and otherwise the one
/// that had the keyboard last, or the first if none ever had. `None` if there
/// is none.
pub fn hotkey_target(windows: &[(bool, u64)]) -> Option<usize> {
    let docked = windows.iter().position(|&(docked, _)| docked);
    docked.or_else(|| {
        let focused: Vec<u64> = windows.iter().map(|&(_, focused)| focused).collect();
        latest_focus(&focused)
    })
}

/// The windows to ask, in order, whether a tab that was let go of is over
/// their strip, of windows each described as when it last had the keyboard,
/// but for the window `source` that the tab came from: the window that had
/// the keyboard last first, as the one that is most likely to be in front.
/// Windows that never had it are last, in the order they were opened in.
pub fn drop_order(focused: &[u64], source: usize) -> Vec<usize> {
    let mut order: Vec<usize> = (0..focused.len()).filter(|&at| at != source).collect();
    // Stable, so windows that tie stay in the order they were opened in.
    order.sort_by_key(|&at| std::cmp::Reverse(focused[at]));
    order
}

#[cfg(test)]
mod tests;
