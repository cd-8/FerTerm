//! One window of the program: a session, the view that shows it, and what
//! the window does between one event and the next.
//!
//! A window has everything of its own that is about its tabs and panes: its
//! session, its view, its modifier keys, the output it has not applied yet,
//! whether it has the keyboard. What more than one window have a say in, or
//! that needs the settings, the global hotkey or another window, it does not
//! do itself: it leaves an [`Ask`] for [`Windows`](super::windows::Windows),
//! which takes them after each event.

use std::path::Path;
use std::time::Instant;

use winit::event::{ElementState, Ime, KeyEvent, WindowEvent};
use winit::event_loop::{ControlFlow, EventLoopProxy};
use winit::keyboard::ModifiersState;
use winit::platform::modifier_supplement::KeyEventExtModifierSupplement;
use winit::window::WindowId;

use super::keys::{self, Input, mods_from};
use super::recordings::Recordings;
use super::session::{Session, WindowRequest};
use super::setup::{Changes, Setup};
use super::tabs::TabId;
use super::window::{Options, Request, View};
use super::{GATHER, SLICE, Starter, Wake, earlier, plain_spawner};
use crate::command::{Command, Direction};
use crate::config::Scheme;
use crate::git_panel::{GitPanel, News};
use crate::input::{KeyPress, Keymap};
use crate::profiles::Catalog;
use crate::render::Fonts;

/// What a window asks of the program that is not the window's own to do,
/// because it is about another window, or the settings, or the program as
/// a whole.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ask {
    /// Open another window, with a new tab.
    NewWindow,
    /// Move the tab at this place into a window of its own, put beside this
    /// one.
    TabToNewWindow(usize),
    /// The tab at this place was dragged out of the strip and let go of at
    /// this place on the screen: into the window whose strip is there, or
    /// else into a window of its own.
    TabDropped { tab: usize, at: (i32, i32) },
    /// Close the window, as when the system asks for that: the program ends
    /// with its last window.
    Close,
    /// Open the config file in the user's editor.
    OpenConfigFile,
}

/// One window.
pub struct Ui {
    pub session: Session,
    pub view: View,
    /// The window that follows what the settings ask of the window as a
    /// whole: docked against an edge, and put off the screen when it loses
    /// the keyboard. The one that the program was started with, and not one
    /// that was made from it.
    primary: bool,
    /// When the window last had the keyboard, counted by the program: a
    /// greater number is later, and 0 is never.
    pub focused_at: u64,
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
    /// The window goes off the screen when it loses the keyboard.
    hide_on_focus_loss: bool,
    /// The colour scheme that the window is drawn in, which is the one the
    /// session asks for as last looked at.
    scheme: &'static Scheme,
    /// What the window has asked for and nobody has taken yet.
    asks: Vec<Ask>,
    /// The git panels that run, each with the tab that has it. They follow
    /// what the session says of its tabs: see [`Ui::follow_git_panels`].
    git_panels: Vec<(TabId, GitPanel)>,
    /// The user works in the git panel, or did when the window was last in
    /// front: the keyboard goes back there when the window has it again,
    /// which the system gives to the window itself.
    in_git_panel: bool,
    /// The tab whose git panel was last put on show, while it is.
    git_panel_on_show: Option<TabId>,
    /// How the git panel wakes the event loop.
    proxy: EventLoopProxy<Wake>,
}

/// What the config file, read again, gives a window, besides the settings
/// that it is asked for itself: what only one has to ask for, because asking
/// again is told again as a notice, or cannot be done twice.
pub struct Reloaded<'a> {
    /// What is different in the file.
    pub changes: &'a Changes,
    pub setup: &'a Setup,
    /// The fonts, if they changed and could be read.
    pub fonts: Option<&'a Fonts>,
    pub keymap: &'a Keymap,
    /// The profiles, if the shell or the list of them changed.
    pub catalog: Option<&'a Catalog>,
    /// What panes that are opened from now on are started with.
    pub starter: &'a Starter,
}

/// The options of a window that is `primary`, or else those without the
/// docking: a window that was made from another is a window like any, and
/// would lie over the one that is docked.
pub fn options_of(asked: Options, primary: bool) -> Options {
    if primary {
        asked
    } else {
        Options {
            dock: None,
            ..asked
        }
    }
}

impl Ui {
    /// A window that shows `session` in `view`, as `setup` asks for a window
    /// to be. `primary` says whether it is the one that the program was
    /// started with, and `proxy` is the way to wake the event loop.
    pub fn new(
        mut view: View,
        mut session: Session,
        setup: &Setup,
        primary: bool,
        proxy: EventLoopProxy<Wake>,
    ) -> Ui {
        view.set_title(session.title());
        view.set_close_buttons(setup.tabs().close_button);
        // Before a tab with a git panel can come from another window.
        let (grid, beside_panel) = view.grid_sizes();
        session.resize(grid, beside_panel);
        Ui {
            session,
            view,
            primary,
            focused_at: 0,
            modifiers: ModifiersState::empty(),
            gather_until: None,
            // Until the system says that it is: a window can be opened
            // behind another.
            active: false,
            redraw_wanted: false,
            show_index: setup.tabs().show_index,
            hide_on_focus_loss: primary && setup.hide_on_focus_loss(),
            scheme: setup.scheme(),
            asks: Vec::new(),
            git_panels: Vec::new(),
            in_git_panel: false,
            git_panel_on_show: None,
            proxy,
        }
    }

    /// What the system calls the window.
    pub fn id(&self) -> WindowId {
        self.view.id()
    }

    /// Whether this window is the one that the program was started with.
    pub fn is_primary(&self) -> bool {
        self.primary
    }

    /// What the window has asked for since the last time, oldest first.
    pub fn take_asks(&mut self) -> Vec<Ask> {
        std::mem::take(&mut self.asks)
    }

    /// Notes that the window has had its picture put on the screen for the
    /// first time: the window is shown, with its first picture, and not left
    /// for the system to ask for it.
    pub fn show(&mut self) {
        self.view.show();
        self.draw();
    }

    /// Draws the session in the window as both are now.
    pub fn draw(&mut self) {
        // The tab can have changed since the window last followed it.
        self.view.show_git_panel(self.session.git_panel().is_some());
        let (panes, separators) = self.session.scene(self.active);
        self.view.draw(panes, separators);
        // Whatever had changed is on the screen now.
        self.session.take_changed();
        self.redraw_wanted = false;
    }

    /// Does what an event for this window is, and leaves what is not the
    /// window's to do as asks.
    pub fn window_event(&mut self, event: WindowEvent) {
        match event {
            // Off the screen at once, by whoever takes the ask: ending the
            // shell can take seconds.
            WindowEvent::CloseRequested => self.asks.push(Ask::Close),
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
                // A click outside the git panel takes the keyboard out of it,
                // which the system leaves to the window to do.
                // Its line can be moved from either side.
                if state == ElementState::Pressed && !self.view.is_on_git_panel_line() {
                    self.take_keyboard();
                }
                match self.view.mouse_button(button, state) {
                    // The close button asks for what the system asks for.
                    Some(Request::Close) => self.asks.push(Ask::Close),
                    Some(Request::NewTab) => self.session.execute(Command::NewTab),
                    Some(Request::SelectTab(tab)) => self.session.select_tab(tab),
                    Some(Request::Mouse(event)) => {
                        self.session.mouse(event, mods_from(self.modifiers));
                    }
                    Some(Request::CloseTab(tab)) => self.session.close_tab_at(tab),
                    // A drag moves the tab as the pointer passes the others,
                    // which is `WindowEvent::CursorMoved`'s to see to.
                    Some(Request::MoveTab(from, to)) => self.session.move_tab(from, to),
                    // One that was let go of far from the strip leaves the
                    // window, which is for the program to see to.
                    Some(Request::TearOff { tab, at }) => {
                        self.asks.push(Ask::TabDropped { tab, at });
                    }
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
                // One that lost it to its own git panel is still worked in.
                let in_panel = self.session.git_panel().is_some() && self.view.is_in_front();
                if lost && self.hide_on_focus_loss && !in_panel {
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
    pub fn hotkey_pressed(&mut self) {
        if self.view.toggle_visibility() {
            // What was painted while it was away is not what it shows, and
            // it may have another size.
            self.fit_panes();
            self.draw();
        }
    }

    /// Does what commands asked of the window since the last time that the
    /// window can do alone, and leaves the rest as asks.
    pub fn do_window_requests(&mut self) {
        for request in self.session.take_window_requests() {
            match request {
                WindowRequest::OpenSettings => self.asks.push(Ask::OpenConfigFile),
                WindowRequest::ToggleAlwaysOnTop => self.view.toggle_always_on_top(),
                WindowRequest::ToggleFullscreen => self.view.toggle_fullscreen(),
                WindowRequest::Attention => self.view.request_attention(),
                WindowRequest::FocusGitPanel => {
                    if let Some(panel) = self.git_panel() {
                        panel.focus();
                    }
                }
                WindowRequest::MoveGitPanelLine(cols) => {
                    self.view.move_git_panel_line(cols);
                    self.fit_panes();
                }
                WindowRequest::NewWindow => self.asks.push(Ask::NewWindow),
                WindowRequest::TabToNewWindow(tab) => self.asks.push(Ask::TabToNewWindow(tab)),
            }
        }
    }

    /// The git panel of the tab on show, if it has one that runs.
    fn git_panel(&mut self) -> Option<&mut GitPanel> {
        let (shown, _) = self.session.git_panel()?;
        let mut panels = self.git_panels.iter_mut();
        panels
            .find(|(tab, _)| *tab == shown)
            .map(|(_, panel)| panel)
    }

    /// Brings the git panels in line with the tabs: one whose tab is gone, or
    /// has none any more, is ended, that of the tab on show is started if it
    /// does not run, and no other is to be seen. The panel of a tab that came
    /// from another window is started as any is, once its tab is on show.
    fn follow_git_panels(&mut self) {
        let shown = self.session.git_panel();
        let shown = shown.map(|(tab, repository)| (tab, repository.to_owned()));
        let tab = shown.as_ref().map(|(tab, _)| *tab);
        // Before its panel goes out of sight, and the keyboard with it.
        if self.git_panel_on_show != tab {
            self.git_panel_on_show = tab;
            self.take_keyboard();
        }
        let session = &self.session;
        self.git_panels
            .retain(|(tab, _)| session.has_git_panel(*tab));
        for (other, panel) in &mut self.git_panels {
            if Some(*other) != tab {
                panel.show(false);
            }
        }
        self.view.show_git_panel(tab.is_some());
        if let Some((tab, repository)) = shown
            && self.git_panel().is_none()
        {
            match self.start_git_panel(&repository) {
                Ok(panel) => self.git_panels.push((tab, panel)),
                // The tab has none now, which is all there is to follow.
                Err(why) => {
                    self.session.git_panel_ended(tab, why);
                    self.view.show_git_panel(false);
                }
            }
        }
        if let (Some(bounds), Some(panel)) = (self.view.git_panel_bounds(), self.git_panel()) {
            panel.place(bounds);
            panel.show(true);
        }
    }

    /// Starts a git panel for `repository` in this window.
    ///
    /// # Errors
    ///
    /// Returns a message for the user if that cannot be done.
    fn start_git_panel(&self, repository: &Path) -> Result<GitPanel, String> {
        let proxy = self.proxy.clone();
        let wake = move || {
            // Fails only once the event loop is gone, when nobody is left
            // to wake.
            let _ = proxy.send_event(Wake::GitPanel);
        };
        let host = self.view.handle();
        let host = host.ok_or("the git panel cannot be shown on this system")?;
        GitPanel::start(host, repository, wake)
    }

    /// Takes the keyboard out of the git panel, if it is there.
    fn take_keyboard(&mut self) {
        self.in_git_panel = false;
        self.view.take_keyboard();
    }

    /// Keeps track of whether the user works in the git panel, and gives it
    /// the keyboard back if the window got it by coming to the front again.
    ///
    /// For when every event that was waiting has been handled: a click that
    /// brings the window to the front is told of after that, and says where
    /// the user goes on.
    fn follow_keyboard(&mut self) {
        if self.active && self.in_git_panel {
            // Once. That it has it is seen when it does.
            self.in_git_panel = false;
            if let Some(panel) = self.git_panel() {
                panel.focus();
            }
        } else if !self.active && self.view.has_lent_keyboard() {
            self.in_git_panel = true;
        }
    }

    /// Does what the git panels have told of.
    pub fn take_git_panel_news(&mut self) {
        let news = |(tab, panel): &(TabId, GitPanel)| {
            let tab = *tab;
            panel.take_news().into_iter().map(move |news| (tab, news))
        };
        let all: Vec<_> = self.git_panels.iter().flat_map(news).collect();
        for (tab, news) in all {
            match news {
                News::Ready => {}
                News::Key(chord) => {
                    // A press that was still on its way when another tab was
                    // shown is not for that one.
                    let shown = self.session.git_panel().map(|(shown, _)| shown);
                    if let (true, Ok(press)) = (shown == Some(tab), chord.parse()) {
                        self.git_panel_key(press);
                    }
                }
                News::Ended => {
                    self.git_panels.retain(|(other, _)| *other != tab);
                    let why = "FerGit has ended".to_owned();
                    self.session.git_panel_ended(tab, why);
                }
            }
        }
    }

    /// A key press that was made in the git panel and is not FerGit's: it
    /// runs the command that it is bound to, and is nothing if it is not
    /// bound. To the left of the panel are the panes.
    fn git_panel_key(&mut self, press: KeyPress) {
        match self.session.command_of(press) {
            None => {}
            Some(Command::FocusPane(Direction::Left)) => self.take_keyboard(),
            Some(Command::FocusPane(_)) => {}
            // The only line that the panel has.
            Some(Command::ResizePane(direction)) => self.session.move_git_panel_line(direction),
            Some(command) => {
                // What these do is seen from the panel. Any other is about
                // the panes, or is shown in one to be answered there.
                let stays = matches!(
                    command,
                    Command::ToggleFullscreen
                        | Command::ToggleAlwaysOnTop
                        | Command::IncreaseFontSize
                        | Command::DecreaseFontSize
                        | Command::ResetFontSize
                );
                if !stays {
                    self.take_keyboard();
                }
                self.session.execute(command);
            }
        }
    }

    /// Has the window drawn in the colour scheme that the session asks for:
    /// the one in use, or the one that the list of schemes has selected for
    /// as long as it is up.
    pub fn follow_scheme(&mut self, setup: &Setup) {
        let wanted = self.session.color_scheme();
        if !std::ptr::eq(wanted, self.scheme) {
            self.view.set_theme(setup.theme_for(wanted));
            self.scheme = wanted;
        }
    }

    /// Gives the window what is different in the config file, which was
    /// read again, and no more: the colours, the fonts, the key bindings,
    /// the window's own settings, and the shell and the scrollback for the
    /// panes that are opened from then on.
    pub fn reloaded(&mut self, reload: &Reloaded<'_>) {
        let Reloaded {
            changes,
            setup,
            fonts,
            keymap,
            catalog,
            starter,
        } = reload;
        if changes.colors {
            self.session.set_color_scheme(setup.scheme());
            // The scheme that is shown is the one in use, or the one that
            // the list has selected while it is up: either is drawn with
            // the colours of the file that were set in place of its own.
            let shown = self.session.color_scheme();
            self.view.set_theme(setup.theme_for(shown));
            self.scheme = shown;
        }
        if let Some(fonts) = fonts {
            self.view.set_fonts((*fonts).clone());
        }
        if changes.font_size {
            self.session.set_usual_font_px(setup.font_px());
        }
        if changes.keys {
            self.session.set_keymap((*keymap).clone());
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
            self.view
                .set_options(options_of(setup.window_options(), self.primary));
            self.hide_on_focus_loss = self.primary && setup.hide_on_focus_loss();
            // The tab bar may have moved, and the grid with it.
            self.fit_panes();
        }
        if changes.signals {
            let (bell, cursor, paste) = setup.signals();
            self.session.set_signals(bell, cursor, paste);
        }
        if let Some(catalog) = catalog {
            self.session.set_profiles((*catalog).clone());
        }
        if changes.shell || changes.scrollback {
            self.session.set_spawn(plain_spawner((*starter).clone()));
        }
    }

    /// Gives the panes the grid that fits the window.
    ///
    /// Called right where that grid can have changed, not left for
    /// [`Ui::follow`]: the window can be asked to draw before that runs, and
    /// would then show terminals of the wrong size for a frame.
    pub fn fit_panes(&mut self) {
        let (grid, beside_panel) = self.view.grid_sizes();
        self.session.resize(grid, beside_panel);
        if let (Some(bounds), Some(panel)) = (self.view.git_panel_bounds(), self.git_panel()) {
            panel.place(bounds);
        }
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

    /// Applies shell output, a slice at a time, and what depends on the
    /// time: runs when every event that was waiting has been handled, just
    /// before the event loop would sleep.
    ///
    /// Output is applied here, and not when the wake for it arrives.
    /// However much is queued, and in however many panes, the key presses
    /// that came in meanwhile are handled between two slices, so Ctrl+C is
    /// never stuck behind the flood it is meant to stop.
    pub fn pump(&mut self) {
        // The session is told the time and whether the window has the
        // keyboard before it applies output: what a bell or a notification
        // comes to depends on both.
        self.session.tick(Instant::now(), self.active);
        // Text that is marked by a pointer held outside its pane brings the view
        // along, once it is time to.
        self.session.mouse_tick(Instant::now());
        self.apply_output();
    }

    /// Brings the window in line with the session, and says what to wake up
    /// for: the font size, which changes the grid, the title, the tabs and
    /// the mode.
    pub fn follow(&mut self) -> ControlFlow {
        self.follow_git_panels();
        self.follow_keyboard();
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
        match (self.session.has_output(), self.gather_until) {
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

/// Which of two ways of waiting is the sooner to end: one that does not wait
/// at all, and otherwise the one that ends first. Waiting for an event is
/// the longest.
pub fn sooner(one: ControlFlow, other: ControlFlow) -> ControlFlow {
    match (one, other) {
        (ControlFlow::Poll, _) | (_, ControlFlow::Poll) => ControlFlow::Poll,
        (ControlFlow::WaitUntil(one), ControlFlow::WaitUntil(other)) => {
            ControlFlow::WaitUntil(one.min(other))
        }
        (ControlFlow::WaitUntil(until), ControlFlow::Wait)
        | (ControlFlow::Wait, ControlFlow::WaitUntil(until)) => ControlFlow::WaitUntil(until),
        (ControlFlow::Wait, ControlFlow::Wait) => ControlFlow::Wait,
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::super::window::Side;
    use super::*;

    fn docked() -> Options {
        Options {
            dock: Some((Side::Top, 0.4)),
            always_on_top: true,
            opacity: 0.8,
            ..Options::default()
        }
    }

    #[test]
    fn the_window_that_the_program_started_with_is_docked_as_the_settings_ask() {
        assert_eq!(options_of(docked(), true), docked());
        assert_eq!(options_of(Options::default(), true), Options::default());
    }

    #[test]
    fn a_window_that_was_made_from_another_is_not_docked_and_is_otherwise_as_asked() {
        let options = options_of(docked(), false);
        assert_eq!(options.dock, None);
        assert!(options.always_on_top);
        assert_eq!(options.opacity, 0.8);
        assert_eq!(options_of(Options::default(), false), Options::default());
    }

    #[test]
    fn a_window_that_waits_for_nothing_is_not_waited_for_by_the_others() {
        let soon = Instant::now();
        let later = soon + Duration::from_secs(1);
        let wait = ControlFlow::Wait;
        let at = ControlFlow::WaitUntil;
        assert!(matches!(sooner(wait, wait), ControlFlow::Wait));
        assert!(matches!(sooner(wait, at(soon)), ControlFlow::WaitUntil(t) if t == soon));
        assert!(matches!(sooner(at(soon), wait), ControlFlow::WaitUntil(t) if t == soon));
        assert!(matches!(sooner(at(later), at(soon)), ControlFlow::WaitUntil(t) if t == soon));
        assert!(matches!(sooner(at(soon), at(later)), ControlFlow::WaitUntil(t) if t == soon));
        for other in [wait, at(soon), ControlFlow::Poll] {
            assert!(matches!(sooner(ControlFlow::Poll, other), ControlFlow::Poll));
            assert!(matches!(sooner(other, ControlFlow::Poll), ControlFlow::Poll));
        }
    }
}
