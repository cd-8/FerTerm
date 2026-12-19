//! One pane: a terminal, what feeds it, and what takes the keys that are
//! typed at it.
//!
//! There are three kinds of pane, and whoever owns a [`Pane`] does not tell
//! them apart. It pumps the pane when it is woken for it or when the pane
//! says that something is due, draws its terminal, hands it the keys that
//! no binding takes, and closes it once it has ended.
//!
//! - `live`: a shell runs in the pane, or a Telnet connection or a serial
//!   port is open in it. What the shell prints, or the other end sends,
//!   feeds the terminal, the keys go to the shell or to the other end, and
//!   the pane has ended when the shell has exited or the connection is over.
//!   What feeds the pane is `feed`'s to say, and what a serial profile does
//!   to what goes through its port is `shape`'s. What its terminal is fed
//!   can be recorded, which is the work of `tap`.
//! - `replay`: a recording is played in the pane. The recording feeds the
//!   terminal as time passes, the keys work the player, and the pane has
//!   ended when the user has closed it.
//!
//! - `page`: the settings, which FerTerm itself writes into the terminal as
//!   a program would. The keys and the mouse work the page, and the pane has
//!   ended when the user has closed it. Nothing feeds it and nothing runs in
//!   it while it is not being used.
//!
//! This file is what the three have in common: where the viewport is,
//! whether the picture has changed, and which of the three a pane is.
//!
//! A pane knows nothing of windows. Whoever makes it says how its owner is
//! woken, and the pane does so from other threads, for whatever it has for
//! the owner to look at: output of its shell, the end of that shell, a
//! recording that was opened, news of a recording that was made.

#[cfg(test)]
mod connection_tests;
mod feed;
mod live;
mod page;
#[cfg(test)]
mod profile_tests;
mod replay;
mod shape;
mod tap;
mod whereabouts;

use std::io;
use std::mem;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use ferterm_core::{Key, Mods, Size, Terminal};

use self::feed::Start;
pub use self::live::Ending;
use self::live::{Exit, Live};
use self::page::Page;
use self::replay::Replay;
use super::recordings::Recordings;
use super::settings_page::SettingsPage;
use crate::config::Scheme;
use crate::profiles::{Profile, Run, Then};
use crate::pty::Shell;
use crate::render::Theme;

/// What a pane is called until its shell sets a title.
pub const UNTITLED: &str = "FerTerm";

/// What the title of a pane starts with while the pane is being recorded.
pub const RECORDING: &str = "\u{25CF}";

/// Names a pane for as long as the program runs. Whoever spawns panes hands
/// the numbers out and never uses one twice.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct PaneId(pub u32);

/// Wakes the thread that owns a pane, for that pane: there is something new
/// to look at. It is called from other threads, and does not block.
type Wake = Arc<dyn Fn() + Send + Sync>;

/// A terminal with what feeds it: a shell, or a recording that is played.
///
/// The owner's part is to call [`Pane::pump`] when it is woken and when
/// [`Pane::due`] comes, to draw [`Pane::terminal_mut`] when
/// [`Pane::take_changed`] says so, to close the pane when it
/// [has ended](Pane::has_ended), and to [`Pane::end`] it and wait for that
/// before the process exits.
pub struct Pane {
    id: PaneId,
    kind: Kind,
    /// Wakes the owner for this pane, from whatever thread.
    wake: Wake,
    /// The viewport may be away from the live screen. Never false while it is.
    scrolled_back: bool,
    /// The picture may differ from when `take_changed` was last called.
    changed: bool,
    /// What the pane was started with, and starts again with. `None` for a
    /// pane that was not started from a profile: a recording that is
    /// played, and a shell that was started from nothing but a program.
    /// Such a shell closes the pane when it has exited.
    profile: Option<Profile>,
    /// The colours the pane is drawn in where they are not the window's:
    /// those of the colour scheme that its profile names. `None` where it
    /// names none, or has no profile.
    theme: Option<Theme>,
    /// The directory the pane was started in, where a profile starts it in
    /// one: the one that a pane started from this one starts in.
    directory: Option<PathBuf>,
    /// The program has ended, and the pane stays as it was with a line that
    /// says so, until a key starts the program again.
    kept: bool,
    /// What the end of the program has led to has been seen to. Cleared
    /// when the program is started again.
    settled: bool,
    /// What there is to tell the user besides what a recording has to say.
    news: Vec<String>,
}

/// What feeds the terminal of a pane, and takes its keys.
enum Kind {
    /// Boxed, as it holds its terminal and the other holds a pointer to
    /// its own.
    Live(Box<Live>),
    Replay(Replay),
    /// The settings. Boxed for the same reason: it holds its terminal.
    Page(Box<Page>),
}

impl Pane {
    /// Starts `shell` in a terminal of `size` cells that keeps `scrollback`
    /// lines of what scrolls off its top, or none of it with zero.
    ///
    /// `wake` is called from the pane's reader thread whenever [`Pane::pump`]
    /// has something to do: output is waiting, or the shell has exited. It
    /// must not block, and should only pass the id on to the owner's thread.
    /// Output arriving faster than the owner pumps does not multiply the
    /// calls: there is at most one between two pumps, plus a last one when the
    /// shell exits. That last one can come after the pane has been ended,
    /// and then asks for nothing.
    ///
    /// It is called as well, from a thread of the recording, when there is
    /// news of one ([`Pane::take_news`]), which can also be after the pane
    /// has been ended.
    ///
    /// # Errors
    ///
    /// Fails if the shell cannot be started (see `Pty::spawn`) or the reader
    /// thread cannot be created. Nothing is left running then.
    pub fn spawn(
        id: PaneId,
        shell: &Shell,
        size: Size,
        scrollback: usize,
        wake: impl Fn(PaneId) + Send + Sync + 'static,
    ) -> io::Result<Pane> {
        let wake = waking(id, wake);
        let live = Live::spawn(shell, size, scrollback, thread_name(id), &wake)?;
        Ok(Pane::of(id, Kind::Live(Box::new(live)), wake))
    }

    /// Starts what `profile` says in a terminal of `size` cells that keeps
    /// `scrollback` lines of what scrolls off its top: its program, in its
    /// directory, with its variables; or its Telnet connection or serial
    /// port. `wake` is as [`Pane::spawn`] has it.
    ///
    /// A connection is made on a thread of its own, and the pane is there
    /// before it is: it says that the connection is being made, and what
    /// comes of that, which is either what the other end sends or why there
    /// is none. Nothing that is typed in the meantime is sent. So this does
    /// not wait for the network, or for a port to open.
    ///
    /// The pane remembers the profile, to start it again where it is
    /// ([`Pane::restart`]) and for a pane that is made from this one
    /// ([`Pane::profile_here`]), and does with its end what the profile
    /// says: closes, stays with a line that says so, or starts again.
    ///
    /// # Errors
    ///
    /// Fails if the program cannot be started (see `Pty::spawn`) or the
    /// reader thread cannot be created. Nothing is left running then.
    pub fn launch(
        id: PaneId,
        profile: &Profile,
        size: Size,
        scrollback: usize,
        wake: impl Fn(PaneId) + Send + Sync + 'static,
    ) -> io::Result<Pane> {
        let wake = waking(id, wake);
        let start = Start::of(profile, profile.directory.as_deref());
        let mut live = Live::start(start, size, scrollback, thread_name(id), &wake)?;
        live.set_script(&profile.login_script);
        let mut pane = Pane::of(id, Kind::Live(Box::new(live)), wake);
        pane.directory.clone_from(&profile.directory);
        pane.profile = Some(profile.clone());
        Ok(pane)
    }

    /// A pane that plays the recording in `file`, from its start, in a
    /// terminal that keeps `scrollback` lines. `size` is how many cells the
    /// pane has to show that terminal in, whose own size is the recording's.
    ///
    /// The file is opened on a thread of its own, and the pane is blank
    /// until it has been. `wake` is called when it has, once, from that
    /// thread: it must not block, and should only pass the id on to the
    /// owner's thread. A file that cannot be played leaves the pane blank,
    /// with why as news ([`Pane::take_news`]), so this cannot fail.
    pub fn replay(
        id: PaneId,
        file: &Path,
        size: Size,
        scrollback: usize,
        wake: impl Fn(PaneId) + Send + Sync + 'static,
    ) -> Pane {
        let wake = waking(id, wake);
        let replay = Replay::open(file, size, scrollback, Instant::now(), &wake);
        Pane::of(id, Kind::Replay(replay), wake)
    }

    /// A pane that shows the settings, in `size` cells. It is blank of what
    /// the config file holds until it is given that
    /// ([`Pane::edit_page`]). Nothing is started and nothing wakes the owner
    /// for it: it changes only when a key, a click or what it is given
    /// changes it.
    pub fn page(id: PaneId, size: Size) -> Pane {
        let wake: Wake = Arc::new(|| {});
        Pane::of(id, Kind::Page(Box::new(Page::new(size))), wake)
    }

    /// The colour scheme that the page asks the window to be shown in, if
    /// this is the page and its selection is on a scheme.
    pub fn page_preview(&self) -> Option<&'static Scheme> {
        match &self.kind {
            Kind::Page(page) => page.preview(),
            _ => None,
        }
    }

    /// Whether the pane shows the settings.
    pub fn is_page(&self) -> bool {
        matches!(self.kind, Kind::Page(_))
    }

    /// Does `change` to the page, if this is the pane that shows the
    /// settings, and has it drawn again where that changed what it shows.
    /// `None` for any other pane.
    pub fn edit_page<R>(&mut self, change: impl FnOnce(&mut SettingsPage) -> R) -> Option<R> {
        let Kind::Page(page) = &mut self.kind else {
            return None;
        };
        let (result, drawn) = page.edit(change);
        self.changed |= drawn;
        Some(result)
    }

    /// A pane of the given kind that nobody has looked at yet.
    fn of(id: PaneId, kind: Kind, wake: Wake) -> Pane {
        Pane {
            id,
            kind,
            wake,
            scrolled_back: false,
            changed: true,
            profile: None,
            theme: None,
            directory: None,
            kept: false,
            settled: false,
            news: Vec::new(),
        }
    }

    /// The profile the pane was started from, if it was started from one.
    pub fn profile(&self) -> Option<&Profile> {
        self.profile.as_ref()
    }

    /// The colours the pane is drawn in where they are not the window's:
    /// those of the colour scheme its profile names. `None` is drawn in the
    /// window's.
    pub fn theme(&self) -> Option<&Theme> {
        self.theme.as_ref()
    }

    /// Has the pane drawn in `theme`, the colours of the colour scheme that
    /// its profile names, or in the window's colours with `None`.
    pub fn set_theme(&mut self, theme: Option<Theme>) {
        if theme != self.theme {
            self.theme = theme;
            self.changed = true;
        }
    }

    /// Has the pane follow what `now` says, which is the profile it was
    /// started from as the config file has it now, of how a pane looks: its
    /// colour scheme, which `theme` is the colours of, and whether its title
    /// is the one that the program sets. Whatever else the profile says is
    /// what it was started with, and stays. A pane that was not started from
    /// a profile is left as it is.
    ///
    /// Returns whether anything changed.
    pub fn restyle(&mut self, now: &Profile, theme: Option<Theme>) -> bool {
        let Some(profile) = &mut self.profile else {
            return false;
        };
        let changed =
            profile.color_scheme != now.color_scheme || profile.dynamic_title != now.dynamic_title;
        profile.color_scheme.clone_from(&now.color_scheme);
        profile.dynamic_title = now.dynamic_title;
        self.set_theme(theme);
        changed
    }

    /// Puts another profile where the one the pane was started from is, for
    /// a test of what the pane does when that cannot be started.
    #[cfg(test)]
    pub fn set_profile_for_test(&mut self, profile: Profile) {
        self.profile = Some(profile);
    }

    /// The directory that the program of the pane is in, as far as is
    /// known: the one it said it is in, by OSC 7 or OSC 9;9, if that is a
    /// folder of this machine; otherwise the one the pane was started in, if
    /// the profile it was started from has one.
    ///
    /// What a program says is not trusted: a path that is not a folder is
    /// not a place to start another program in, and a shell in WSL says a
    /// path that is its own and not this machine's.
    pub fn working_directory(&self) -> Option<PathBuf> {
        let said = self.terminal().working_directory();
        let said = said.and_then(local_path).filter(|path| path.is_dir());
        said.or_else(|| self.directory.clone())
    }

    /// The profile the pane was started from, as a pane that is made from
    /// this one is to be started: in the directory this one is in. `None`
    /// for a pane that was not started from a profile.
    pub fn profile_here(&self) -> Option<Profile> {
        let profile = self.profile.as_ref()?;
        Some(Profile {
            directory: self.working_directory(),
            ..profile.clone()
        })
    }

    /// Ends the program of the pane, if it is still there, and starts the
    /// profile it was started from again, in the same pane: the screen and
    /// the scrollback stay, and so does a recording that is being made.
    ///
    /// # Errors
    ///
    /// Returns a message for the user if the pane was not started from a
    /// profile, plays a recording, or the program cannot be started. The
    /// pane is as it was then.
    pub fn restart(&mut self) -> Result<(), String> {
        let (Some(profile), Kind::Live(live)) = (&self.profile, &mut self.kind) else {
            return Err("this pane has no program to start again".to_owned());
        };
        let start = Start::of(profile, self.directory.as_deref());
        live.restart(start, thread_name(self.id), &self.wake)
            .map_err(|error| {
                let program = profile.run.starts();
                format!("cannot start {}: {error}", program.to_string_lossy())
            })?;
        // A login script begins again at its first step.
        live.set_script(&profile.login_script);
        self.kept = false;
        self.settled = false;
        self.changed = true;
        Ok(())
    }

    /// Ends the program of the pane, if it is still there, and starts
    /// `profile` in its place, in the same pane: what the profile runs, in
    /// the directory the pane is in now, or in the profile's own where the
    /// pane's is not known. The screen and the scrollback stay, as for
    /// [`Pane::restart`], and so does a recording that is being made. From
    /// here on this is the profile of the pane, which a split, a duplicate
    /// and a restart start, and its login script begins at its first step.
    ///
    /// The colour of the tab that the profile has is not applied: that is for
    /// a tab that is opened with it.
    ///
    /// # Errors
    ///
    /// Returns a message for the user if the pane plays a recording, or the
    /// program cannot be started. The pane is as it was then, with the
    /// program that it had.
    pub fn switch_to(&mut self, profile: &Profile) -> Result<(), String> {
        let directory = self.working_directory();
        let directory = directory.or_else(|| profile.directory.clone());
        let Kind::Live(live) = &mut self.kind else {
            let what = if self.is_page() {
                "shows the settings"
            } else {
                "plays a recording"
            };
            return Err(format!("this pane {what}, which has no program to change"));
        };
        let start = Start::of(profile, directory.as_deref());
        live.restart(start, thread_name(self.id), &self.wake)
            .map_err(|error| {
                let program = profile.run.starts();
                format!("cannot start {}: {error}", program.to_string_lossy())
            })?;
        live.set_script(&profile.login_script);
        self.profile = Some(profile.clone());
        self.directory = directory;
        self.kept = false;
        self.settled = false;
        self.changed = true;
        Ok(())
    }

    pub fn id(&self) -> PaneId {
        self.id
    }

    /// The terminal, for reading what it shows.
    ///
    /// That of a shell has the size the pane was last given. That of a
    /// recording has the size the recorded terminal had, which can be
    /// larger or smaller than the pane and changes as the recording plays.
    pub fn terminal(&self) -> &Terminal {
        match &self.kind {
            Kind::Live(live) => live.terminal(),
            Kind::Replay(replay) => replay.terminal(),
            Kind::Page(page) => page.terminal(),
        }
    }

    /// The terminal, for drawing it: taking its damage needs it mutable.
    /// Scroll and resize through the pane instead, which keeps track of both.
    pub fn terminal_mut(&mut self) -> &mut Terminal {
        match &mut self.kind {
            Kind::Live(live) => live.terminal_mut(),
            Kind::Replay(replay) => replay.terminal_mut(),
            Kind::Page(page) => page.terminal_mut(),
        }
    }

    /// What a draw takes of the pane: the colours it is drawn in, if they are
    /// not the window's, and the terminal as [`Pane::terminal_mut`] has it.
    pub fn drawn(&mut self) -> (Option<&Theme>, &mut Terminal) {
        let terminal = match &mut self.kind {
            Kind::Live(live) => live.terminal_mut(),
            Kind::Replay(replay) => replay.terminal_mut(),
            Kind::Page(page) => page.terminal_mut(),
        };
        (self.theme.as_ref(), terminal)
    }

    /// Feeds the terminal what there is to feed it by now, for about
    /// `budget`: the output of the shell that is queued, with what the
    /// terminal answers sent back to the shell, or what has come due of
    /// the recording. Some of it is applied if there is any, however small
    /// the budget.
    ///
    /// Returns true if the time ran out before the work did. The caller
    /// should then pump again soon, without waiting for a wake, but may do
    /// other work first: that is what keeps a flood of output from holding up
    /// everything else.
    ///
    /// A recording is fed in pieces of the player's own measure, each about
    /// what a terminal takes in a couple of milliseconds, and one call
    /// feeds one of them whatever the budget: of a recording that has much
    /// to show at once, as it has after going back in it, there is more
    /// after every call until the terminal has caught up.
    pub fn pump(&mut self, budget: Duration) -> bool {
        match &mut self.kind {
            Kind::Live(live) => {
                let (more, fed) = live.pump(budget);
                self.changed |= fed;
                let exit = live.exit().filter(|_| !self.settled);
                if let Some(exit) = exit {
                    self.settle(exit);
                }
                more
            }
            Kind::Replay(replay) => {
                let now = Instant::now();
                self.changed |= replay.advance(now);
                replay.due().is_some_and(|due| due <= now)
            }
            Kind::Page(_) => false,
        }
    }

    /// When the pane is to be pumped next although nobody wakes its owner
    /// for it: a recording that plays has something to show by then. A
    /// moment that has passed means at once. `None` if nothing is going to
    /// happen in the pane by itself, which is so for a shell, whose output
    /// the owner is woken for, and for a recording that is paused or at
    /// its end.
    pub fn due(&self) -> Option<Instant> {
        match &self.kind {
            Kind::Live(_) | Kind::Page(_) => None,
            Kind::Replay(replay) => replay.due(),
        }
    }

    /// True once the pane has nothing more to show: its shell has exited
    /// and all of its output has been applied, and the profile it was
    /// started from does not keep the pane or start the shell again; or the
    /// user has closed the recording it plays.
    pub fn has_ended(&self) -> bool {
        match &self.kind {
            Kind::Live(live) => live.has_exited() && !self.kept,
            Kind::Replay(replay) => replay.is_closed(),
            Kind::Page(page) => page.is_done(),
        }
    }

    /// Whether the picture may have changed since this was last asked: the
    /// terminal was fed something, the viewport moved or the grid was
    /// resized. A new pane starts out changed.
    pub fn take_changed(&mut self) -> bool {
        mem::take(&mut self.changed)
    }

    /// Takes a key press that is the pane's: one that no binding took.
    ///
    /// A shell is sent the key, encoded the way it has asked for keys, and
    /// the viewport returns to the live screen; a key that sends nothing
    /// does neither. A recording that is played takes the key as its
    /// player's: Space to pause, the arrows to go back and forward, `q` to
    /// close the pane, and the others that `replay` lists.
    pub fn send_key(&mut self, key: Key, mods: Mods) {
        match &mut self.kind {
            Kind::Page(_) => {
                self.edit_page(|page| page.key(key, mods));
            }
            Kind::Live(_) if self.kept => {
                // The program has ended: Enter starts it again, and for a
                // connection any key does. The others do nothing.
                let connection = self
                    .profile
                    .as_ref()
                    .is_some_and(|profile| profile.run.is_connection());
                if (connection || key == Key::Enter)
                    && let Err(why) = self.restart()
                {
                    self.news.push(why);
                }
            }
            Kind::Live(live) => {
                let bytes = live.terminal().encode_key(key, mods);
                self.send(&bytes);
            }
            Kind::Replay(replay) => {
                replay.key(key, mods, Instant::now());
                // Most keys leave the terminal to show another moment.
                self.changed = true;
            }
        }
    }

    /// Sends typed text to the shell as UTF-8 and returns the viewport to the
    /// live screen. A recording that is played has no use for text.
    pub fn send_text(&mut self, text: &str) {
        if self.edit_page(|page| page.text(text)).is_some() {
            return;
        }
        self.send(text.as_bytes());
    }

    /// Sends `bytes` to the shell as a report to a program that asked for it:
    /// of what the mouse did, or of the window having the keyboard or not.
    /// Unlike typed text it leaves the viewport where it is, as it is not
    /// typed. Nothing is sent to a recording that is played, nor when the
    /// shell has ended.
    pub fn send_report(&mut self, bytes: &[u8]) {
        if bytes.is_empty() || !self.takes_text() {
            return;
        }
        if let Kind::Live(live) = &mut self.kind {
            live.write(bytes);
        }
    }

    /// Whether what is typed at the pane is text, as it is for a shell, and
    /// not keys, as it is for the player of a recording. An input method
    /// has something to compose only where it is text.
    pub fn takes_text(&self) -> bool {
        matches!(self.kind, Kind::Live(_)) && !self.kept
    }

    /// Sends `text` to the shell as a paste and returns the viewport to the
    /// live screen. The text is marked as pasted if the shell has asked for
    /// that, and its line breaks are sent as the Enter key sends them
    /// (`Terminal::encode_paste`). Empty text sends nothing, and nothing
    /// is pasted into a recording.
    ///
    /// However long the text is, this does not wait for the shell to read
    /// it.
    pub fn paste(&mut self, text: &str) {
        // A shell that wants pastes marked would otherwise get the two
        // marks with nothing between them.
        if text.is_empty() {
            return;
        }
        if self.edit_page(|page| page.text(text)).is_some() {
            return;
        }
        let bytes = self.terminal().encode_paste(text);
        self.send(&bytes);
    }

    /// Moves the viewport through scrollback: positive `lines` towards older
    /// output, negative towards newer. Stops at either end.
    pub fn scroll(&mut self, lines: i32) {
        if self.edit_page(|page| page.scroll(lines)).is_some() {
            return;
        }
        self.terminal_mut().scroll_viewport(lines);
        self.scrolled_back = true;
        self.changed = true;
    }

    /// Returns the viewport to the live screen.
    pub fn scroll_to_bottom(&mut self) {
        if self.scrolled_back {
            self.terminal_mut().scroll_to_bottom();
            self.scrolled_back = false;
            self.changed = true;
        }
    }

    /// Forgets the lines that have scrolled off the screen, which stays as
    /// it is, and returns the viewport to the live screen
    /// (`Terminal::clear_scrollback`).
    pub fn clear_scrollback(&mut self) {
        self.terminal_mut().clear_scrollback();
        self.scrolled_back = false;
        self.changed = true;
    }

    /// Says how many cells the pane has. The terminal and the shell of a
    /// live pane are given that size. A terminal that a recording is played
    /// in keeps the size of the recording, of which the pane then shows
    /// what fits. Does nothing if `size` is what the pane has.
    pub fn resize(&mut self, size: Size) {
        self.changed |= match &mut self.kind {
            Kind::Live(live) => live.resize(size),
            Kind::Replay(replay) => replay.fit(size),
            Kind::Page(page) => page.resize(size),
        };
    }

    /// Adds to `title` what a tab is to call the pane.
    ///
    /// For a shell that is the title it has set, or the name of the profile
    /// it was started from, which is what it is called until it sets one.
    /// The name stands as well for a title that is only the program's own
    /// path, which is what the console reports first, and for every title
    /// where the profile says that its tab keeps its name
    /// (`Profile::dynamic_title`). A profile that has no name, as the
    /// default one has not, is called after its program
    /// (`Profile::shown_name`), and a pane started from no profile is called
    /// [`UNTITLED`].
    /// While the pane is being recorded it follows [`RECORDING`] and the
    /// size of the recording so far, which changes only as the recording
    /// grows: asking again when the pane was pumped is often enough.
    ///
    /// For a recording that is played it is whether it plays, how far it
    /// has got, and the name of its file, as `replay` sets out. It changes
    /// with every key the pane takes and with every pump.
    pub fn title(&self, title: &mut String) {
        match &self.kind {
            Kind::Live(live) => {
                let profile = self.profile.as_ref();
                let named = profile.map(|profile| profile.name.as_str());
                let named = named.filter(|name| !name.is_empty());
                // With no name to show in its place, a title is better than
                // none.
                let shown = |set: &str| {
                    profile.is_none_or(|profile| {
                        (profile.dynamic_title || named.is_none())
                            && !profile.is_titled_by_its_program(set)
                    })
                };
                let fallback = profile.map(Profile::shown_name);
                let fallback = fallback.as_deref().filter(|name| !name.is_empty());
                live.title(title, fallback.unwrap_or(UNTITLED), shown);
            }
            Kind::Replay(replay) => replay.title(title),
            Kind::Page(_) => title.push_str(page::TITLE),
        }
    }

    /// True while what the terminal is fed is being recorded.
    pub fn is_recorded(&self) -> bool {
        match &self.kind {
            Kind::Live(live) => live.is_recorded(),
            Kind::Replay(_) | Kind::Page(_) => false,
        }
    }

    /// Starts recording what the terminal is fed from now on, its output
    /// and its sizes, in a new file among `recordings`, and returns what to
    /// tell the user of it: where the file is. What is typed is never
    /// recorded, only what the shell prints of it.
    ///
    /// The recording goes on until [`Pane::stop_recording`], until the pane
    /// ends, or until it stops by itself, with its file full or failing,
    /// which is news then ([`Pane::take_news`]). It costs the thread that
    /// owns the pane a note of each piece of output and nothing else: the
    /// file is written by a thread of the recording's own.
    ///
    /// # Errors
    ///
    /// Returns a line for the user if the pane is being recorded already,
    /// the file cannot be made, or the pane is one that plays a recording:
    /// there is nothing in it that the recording it plays does not hold.
    pub fn record(&mut self, recordings: &Recordings) -> Result<Vec<String>, String> {
        match &mut self.kind {
            Kind::Live(live) => live.record(recordings, &self.wake),
            Kind::Replay(_) => Err("this pane plays a recording, and is not recorded".to_owned()),
            Kind::Page(_) => Err("this pane shows the settings, and is not recorded".to_owned()),
        }
    }

    /// Stops recording, if the pane is being recorded, without waiting for
    /// the file to be complete. That it is, or why it is not, is news a
    /// moment later, which the owner is woken for.
    pub fn stop_recording(&mut self) {
        if let Kind::Live(live) = &mut self.kind {
            live.stop_recording(&self.wake);
        }
    }

    /// Adds to `news` what the pane has to tell the user since this was
    /// last asked, a few lines for each thing: how a recording of the pane
    /// that was stopped has ended, that one stopped by itself, why the
    /// recording that the pane was to play cannot be played, or what is
    /// wrong with its file.
    ///
    /// Ask whenever the pane was pumped: it is woken for all of it. Asking
    /// costs next to nothing.
    pub fn take_news(&mut self, news: &mut Vec<String>) {
        news.append(&mut self.news);
        match &mut self.kind {
            Kind::Live(live) => live.take_news(news),
            Kind::Replay(replay) => replay.take_news(news),
            Kind::Page(_) => {}
        }
    }

    /// Ends the pane and returns at once, whatever its shell is doing. The
    /// pane is gone with this call and the shell a moment after it, or
    /// several seconds after if it was still starting: the [`Ending`] says
    /// when. A recording that was being made is stopped, and the ending
    /// has what to tell the user of that.
    ///
    /// Wait for the ending before the process exits. A shell that is still
    /// on its way out then would be left running, and a recording that is
    /// not complete would stay so. A pane that plays a recording leaves
    /// nothing to wait for.
    pub fn end(self) -> Ending {
        match self.kind {
            Kind::Live(live) => live.end(),
            Kind::Replay(_) | Kind::Page(_) => Ending::of_nothing(),
        }
    }

    /// Sees to what the end of the program leads to, as the profile the pane
    /// was started from says: nothing, for the pane to be closed; a line
    /// and a pane that stays; or the program started again.
    fn settle(&mut self, exit: Exit) {
        self.settled = true;
        let Some(profile) = &self.profile else {
            return;
        };
        match profile.on_exit.then(&profile.run, exit.code, exit.ran) {
            Then::Close => {}
            Then::Keep => self.keep(exit),
            Then::Restart => {
                if let Err(why) = self.restart() {
                    self.news.push(why);
                    self.keep(exit);
                }
            }
        }
    }

    /// Leaves the pane as it is, with a line under what it shows that says
    /// that the program ended and how to start it again. The pane takes no
    /// keys but that one until then.
    fn keep(&mut self, exit: Exit) {
        let (Some(profile), Kind::Live(live)) = (&self.profile, &mut self.kind) else {
            return;
        };
        let line = ended(&profile.run, exit.code);
        live.reset();
        if live.terminal().cursor().col != 0 {
            live.say(b"\r\n");
        }
        // Grey, and on a line of its own, with the cursor out of the way.
        live.say(format!("\x1b[90m{line}\x1b[0m\r\n\x1b[?25l").as_bytes());
        self.kept = true;
        self.changed = true;
    }

    /// Writes `bytes` to the shell's input, if there is a shell and
    /// anything to write, and returns the viewport to the live screen.
    fn send(&mut self, bytes: &[u8]) {
        if bytes.is_empty() || !self.takes_text() {
            return;
        }
        self.scroll_to_bottom();
        if let Kind::Live(live) = &mut self.kind {
            live.typed(bytes);
        }
    }

    /// The pane of `profile`, a Telnet connection or a serial port, that is
    /// made by `connection` and not by what the profile says: for a test
    /// that has no port, or wants to say when the connection is made.
    #[cfg(test)]
    fn connected_by(
        id: PaneId,
        profile: &Profile,
        connection: feed::Connection,
        size: Size,
        wake: impl Fn(PaneId) + Send + Sync + 'static,
    ) -> io::Result<Pane> {
        let wake = waking(id, wake);
        let start = Start::Connection(connection);
        let live = Live::start(start, size, tests::SCROLLBACK, thread_name(id), &wake)?;
        let mut pane = Pane::of(id, Kind::Live(Box::new(live)), wake);
        pane.profile = Some(profile.clone());
        Ok(pane)
    }

    /// The pane of a shell that has been started: `pty` is its controlling
    /// half, `reader` what it prints and `terminal` what that is drawn on.
    #[cfg(test)]
    fn around(
        id: PaneId,
        pty: crate::pty::Pty,
        reader: impl io::Read + Send + 'static,
        terminal: Terminal,
        wake: impl Fn(PaneId) + Send + Sync + 'static,
    ) -> io::Result<Pane> {
        let wake = waking(id, wake);
        let live = Live::around(pty, reader, terminal, thread_name(id), &wake)?;
        Ok(Pane::of(id, Kind::Live(Box::new(live)), wake))
    }
}

/// The path of this machine that a directory that a program said it is in
/// is, if it is one.
///
/// What OSC 7 gives of `file:///C:/Users/me` is `/C:/Users/me`, which is
/// `C:/Users/me`; what OSC 9;9 gives is the path as it is written. A path
/// that has no drive, or is not a whole path, as `/home/me` of a shell in
/// WSL, is none that this machine has.
fn local_path(said: &str) -> Option<PathBuf> {
    let bytes = said.as_bytes();
    let drive = matches!(bytes, [b'/', letter, b':', ..] if letter.is_ascii_alphabetic());
    let path = PathBuf::from(if drive { &said[1..] } else { said });
    path.is_absolute().then_some(path)
}

/// What a pane that is kept says: that the program ended, or the connection
/// or the port is closed, with what code where that is known, and what
/// starts it again.
fn ended(run: &Run, code: Option<u32>) -> String {
    let (what, key) = match run {
        Run::Program { .. } => ("Process exited", "Enter to restart"),
        Run::Ssh(_) | Run::Telnet(_) => ("Connection closed", "any key to reconnect"),
        Run::Serial(_) => ("Port closed", "any key to reconnect"),
    };
    match code {
        // Codes that Windows gives are numbers of 32 bits, which are read
        // as such: 0xC000013A is Ctrl+C.
        Some(code) if code > 0xFFFF => format!("[{what} with code {code:#010X}. Press {key}.]"),
        Some(code) => format!("[{what} with code {code}. Press {key}.]"),
        None => format!("[{what}. Press {key}.]"),
    }
}

/// What wakes the owner of the pane `id`, given what wakes it for any.
fn waking(id: PaneId, wake: impl Fn(PaneId) + Send + Sync + 'static) -> Wake {
    Arc::new(move || wake(id))
}

/// What the thread is called that reads what the shell of a pane prints.
fn thread_name(id: PaneId) -> String {
    format!("pane-{}", id.0)
}

#[cfg(test)]
pub(super) mod tests {
    use super::super::recordings::Bytes;
    use super::super::recordings::tests::TempDir;
    use super::live::QUEUED_CHUNKS;
    pub use super::live::tests::ending;
    use super::live::tests::wait_for_reads;
    pub use super::replay::tests::{FOUR, HEADER};
    #[cfg(windows)]
    pub use super::tap::tests::fail_writes_to;
    pub use super::tap::tests::played;
    use super::*;
    use crate::pty::Pty;
    use crate::record::{Player, Recording};
    use ferterm_core::{Cell, Cursor};
    use std::ffi::OsString;
    use std::io::Read;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::mpsc::{self, Receiver, Sender};
    use std::{env, fs, process, thread};

    /// Longer than any step of a test should take, even on a busy machine.
    pub const TIMEOUT: Duration = Duration::from_secs(30);

    /// How many lines of scrollback the terminals of the tests keep, where
    /// a test is not about that.
    pub const SCROLLBACK: usize = 10_000;

    pub fn shell(program: &str, args: &[&str]) -> Shell {
        Shell {
            program: program.into(),
            args: args.iter().map(OsString::from).collect(),
            cwd: None,
            env: Vec::new(),
        }
    }

    /// What a pane without a window is woken by, and the wakes it sends.
    fn waker() -> (impl Fn(PaneId) + Send + Sync + 'static, Receiver<PaneId>) {
        let (sender, wakes) = mpsc::channel();
        let wake = move |id| {
            // The test may be over by the time the shell exits.
            let _ = sender.send(id);
        };
        (wake, wakes)
    }

    /// A pane with no window, and the wakes its reader thread sends.
    pub fn spawn(shell: &Shell) -> (Pane, Receiver<PaneId>) {
        let (wake, wakes) = waker();
        let pane = Pane::spawn(PaneId(7), shell, Size::new(80, 24), SCROLLBACK, wake).unwrap();
        (pane, wakes)
    }

    /// How many lines `pane` holds: those of its screen and those that have
    /// scrolled off it and are kept.
    pub fn lines_held(pane: &Pane) -> u64 {
        let lines = pane.terminal().lines();
        lines.end - lines.start
    }

    /// Pumps `pane` on every wake, the way an event loop does, until `done`
    /// says so. Fails the test if that takes longer than `TIMEOUT`, so that a
    /// hang is a failed test and not a stuck run.
    pub fn pump_until(
        pane: &mut Pane,
        wakes: &Receiver<PaneId>,
        what: &str,
        done: impl Fn(&Pane) -> bool,
    ) {
        let deadline = Instant::now() + TIMEOUT;
        while !done(pane) {
            let left = deadline.saturating_duration_since(Instant::now());
            match wakes.recv_timeout(left) {
                Ok(id) => assert_eq!(id, pane.id()),
                Err(_) => panic!(
                    "timed out waiting for {what}; the screen:\n{}",
                    screen(pane)
                ),
            }
            while pane.pump(Duration::from_millis(4)) {}
        }
    }

    /// The rows of the viewport as text, without the blanks at their ends.
    pub fn rows(pane: &Pane) -> Vec<String> {
        let terminal = pane.terminal();
        (0..terminal.size().rows)
            .map(|row| {
                let text: String = terminal.row(row).iter().map(|cell| cell.ch).collect();
                text.trim_end().to_owned()
            })
            .collect()
    }

    pub fn screen(pane: &Pane) -> String {
        rows(pane).join("\n")
    }

    /// Ends `pane` and checks that its shell went away in time.
    pub fn close(pane: Pane) {
        assert!(pane.end().wait(TIMEOUT), "the shell outlived its pane");
    }

    /// What a shell prints, a piece at a time as a test hands it over: a
    /// read waits for the next piece, and the output ends when the test
    /// drops its end.
    struct Scripted(Receiver<Vec<u8>>);

    impl Read for Scripted {
        fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
            let Ok(piece) = self.0.recv() else {
                return Ok(0);
            };
            buffer[..piece.len()].copy_from_slice(&piece);
            Ok(piece.len())
        }
    }

    /// A pane of `size` cells whose terminal is fed what the test says and
    /// nothing else, so that what a recording of it holds is known to the
    /// byte: a shell is there, as a pane has one, but what it prints goes
    /// nowhere. With it comes what [`feed`] needs.
    pub(super) fn scripted(size: Size) -> (Pane, Sender<Vec<u8>>, Receiver<PaneId>) {
        let (pty, mut printed) = Pty::spawn(&shell("cmd.exe", &[]), size).unwrap();
        // Read to its end, as a reader thread would: a console that nobody
        // reads from blocks in the end.
        thread::spawn(move || io::copy(&mut printed, &mut io::sink()));
        let (script, pieces) = mpsc::channel();
        let (wake, wakes) = waker();
        let terminal = Terminal::with_scrollback(size, SCROLLBACK);
        let pane = Pane::around(PaneId(7), pty, Scripted(pieces), terminal, wake);
        (pane.unwrap(), script, wakes)
    }

    /// Has `pane` take `output` as what its shell printed, and waits until
    /// its terminal has been fed that.
    pub(super) fn feed(
        pane: &mut Pane,
        script: &Sender<Vec<u8>>,
        wakes: &Receiver<PaneId>,
        output: &[u8],
    ) {
        script.send(output.to_vec()).unwrap();
        let woken = wakes.recv_timeout(TIMEOUT);
        assert_eq!(woken, Ok(pane.id()), "no wake for output");
        while pane.pump(Duration::from_millis(4)) {}
    }

    /// Waits for `pane` to be woken, pumps it, and returns the news it has
    /// then.
    fn news_after_wake(pane: &mut Pane, wakes: &Receiver<PaneId>) -> Vec<String> {
        let woken = wakes.recv_timeout(TIMEOUT);
        assert_eq!(woken, Ok(pane.id()), "no wake for news");
        pane.pump(Duration::ZERO);
        news(pane)
    }

    fn news(pane: &mut Pane) -> Vec<String> {
        let mut news = Vec::new();
        pane.take_news(&mut news);
        news
    }

    fn title(pane: &Pane) -> String {
        let mut title = String::new();
        pane.title(&mut title);
        title
    }

    /// Everything a terminal holds that a user can come to see: its size,
    /// its title, its cursor, and every line of its screen and above it,
    /// cell by cell.
    fn held(terminal: &Terminal) -> (Size, String, Cursor, Vec<Vec<Cell>>) {
        let lines = terminal.lines();
        let cells = lines.map(|line| terminal.line(line).into_owned());
        (
            terminal.size(),
            terminal.title().to_owned(),
            terminal.cursor(),
            cells.collect(),
        )
    }

    /// The name of the one file in `dir`.
    fn only_file(dir: &TempDir) -> String {
        let mut names = dir.names();
        assert_eq!(names.len(), 1, "{names:?}");
        names.remove(0)
    }

    #[test]
    fn output_reaches_the_grid_and_the_exit_is_reported() {
        let (mut pane, wakes) = spawn(&shell("cmd.exe", &["/c", "echo hello"]));
        assert!(!pane.has_ended());
        assert!(pane.takes_text());
        assert_eq!(pane.due(), None);
        pump_until(&mut pane, &wakes, "the shell to exit", Pane::has_ended);
        assert!(
            rows(&pane).iter().any(|row| row == "hello"),
            "no row says hello:\n{}",
            screen(&pane)
        );
        assert!(pane.take_changed());
        close(pane);
    }

    #[test]
    fn keys_sent_to_the_shell_come_back_as_output() {
        let (mut pane, wakes) = spawn(&shell("cmd.exe", &[]));
        for c in "echo typed-9".chars() {
            pane.send_key(Key::Char(c), Mods::empty());
        }
        pane.send_key(Key::Enter, Mods::empty());
        pump_until(&mut pane, &wakes, "the echo", |pane| {
            rows(pane).iter().any(|row| row == "typed-9")
        });
        assert!(!pane.has_ended());
        close(pane);
    }

    #[test]
    fn a_paste_reaches_the_shell_with_its_line_breaks_as_enter() {
        let (mut pane, wakes) = spawn(&shell("cmd.exe", &[]));
        // Two lines, ended the two ways a clipboard may end them.
        pane.paste("echo pasted-3\r\necho pasted-4\n");
        pump_until(&mut pane, &wakes, "both echoes", |pane| {
            let rows = rows(pane);
            ["pasted-3", "pasted-4"]
                .iter()
                .all(|line| rows.iter().any(|row| row == line))
        });
        close(pane);
    }

    #[test]
    fn a_paste_returns_a_scrolled_viewport_and_an_empty_one_does_nothing() {
        let (mut pane, _wakes) = spawn(&shell("cmd.exe", &[]));
        for line in 0..60 {
            let line = format!("line-{line}\r\n");
            pane.terminal_mut().advance(line.as_bytes());
        }
        pane.scroll(10);
        let scrolled_back = rows(&pane);
        pane.take_changed();

        pane.paste("");
        assert!(!pane.take_changed());
        assert_eq!(rows(&pane), scrolled_back);

        pane.paste("x");
        assert!(pane.take_changed());
        assert_eq!(rows(&pane)[22], "line-59");
        close(pane);
    }

    #[test]
    fn a_resize_reaches_the_terminal_and_the_shell() {
        let (mut pane, wakes) = spawn(&shell("cmd.exe", &[]));
        pane.take_changed();
        pane.resize(Size::new(80, 24));
        assert!(!pane.take_changed(), "the same size is no change");

        pane.resize(Size::new(97, 31));
        assert!(pane.take_changed());
        assert_eq!(pane.terminal().size(), Size::new(97, 31));
        // `mode con` prints the size of the console the shell is attached to.
        // The words around the numbers depend on the system language.
        pane.send_text("mode con\r");
        pump_until(&mut pane, &wakes, "the console width", |pane| {
            rows(pane).iter().any(|row| row.ends_with(" 97"))
        });
        close(pane);
    }

    #[test]
    fn typing_returns_a_scrolled_viewport_to_the_live_screen() {
        // Enough lines to leave some in scrollback, then a prompt to type at.
        let script = "for /l %i in (1,1,60) do @echo line-%i";
        let (mut pane, wakes) = spawn(&shell("cmd.exe", &["/k", script]));
        pump_until(&mut pane, &wakes, "the last line", |pane| {
            rows(pane).iter().any(|row| row == "line-60")
        });

        pane.take_changed();
        pane.scroll(10);
        assert!(pane.take_changed());
        assert!(
            !rows(&pane).iter().any(|row| row == "line-60"),
            "the viewport did not move:\n{}",
            screen(&pane)
        );

        pane.send_key(Key::Char('x'), Mods::empty());
        assert!(pane.take_changed());
        assert!(rows(&pane).iter().any(|row| row == "line-60"));

        // On the live screen there is nothing to return from.
        pane.send_key(Key::Char('y'), Mods::empty());
        pane.scroll_to_bottom();
        assert!(!pane.take_changed());
        close(pane);
    }

    /// What a shell prints, with a count of the reads that got some of it.
    struct Counted<R> {
        output: R,
        reads: Arc<AtomicUsize>,
    }

    impl<R: Read> Read for Counted<R> {
        fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
            let read = self.output.read(buffer)?;
            if read > 0 {
                self.reads.fetch_add(1, Ordering::SeqCst);
            }
            Ok(read)
        }
    }

    #[test]
    fn output_that_outruns_the_owner_asks_for_one_wake() {
        // Far more than the queue holds, and from a file, so that it is
        // printed in one go: a line at a time is a round trip to the console
        // host each, and on a busy machine thousands of those take longer
        // than a test may.
        const LINES: usize = 20_000;
        let file = format!("ferterm-pane-{}-flood.txt", process::id());
        let numbered = |line| format!("flood-line-number-{line}\r\n");
        let text: String = (1..=LINES).map(numbered).collect();
        fs::write(env::temp_dir().join(&file), text).unwrap();
        let print = Shell {
            cwd: Some(env::temp_dir()),
            ..shell("cmd.exe", &["/c", "type", &file])
        };

        let size = Size::new(80, 24);
        let (pty, output) = Pty::spawn(&print, size).unwrap();
        let reads = Arc::new(AtomicUsize::new(0));
        let counted = Counted {
            output,
            reads: Arc::clone(&reads),
        };
        let (wake, wakes) = waker();
        let terminal = Terminal::with_scrollback(size, SCROLLBACK);
        let mut pane = Pane::around(PaneId(7), pty, counted, terminal, wake).unwrap();

        // A chunk for every place in the queue has been read, and one more:
        // the queue is full, and the reader waits with that one in hand.
        wait_for_reads(&reads, QUEUED_CHUNKS + 1);
        // With no pump in between, the one wake covers them all.
        assert_eq!(wakes.try_iter().count(), 1);

        // A budget of nothing applies one chunk and reports the time as up.
        let mut slices = 0;
        while pane.pump(Duration::ZERO) {
            slices += 1;
        }
        assert!(slices >= QUEUED_CHUNKS, "{slices} chunks of a full queue");
        pump_until(&mut pane, &wakes, "the shell to exit", Pane::has_ended);
        let last = format!("flood-line-number-{LINES}");
        assert!(rows(&pane).contains(&last));
        close(pane);
        fs::remove_file(env::temp_dir().join(file)).unwrap();
    }

    #[test]
    fn a_shell_that_cannot_be_started_is_an_error() {
        let missing = shell("ferterm-no-such-program.exe", &[]);
        let size = Size::new(80, 24);
        assert!(Pane::spawn(PaneId(0), &missing, size, SCROLLBACK, |_| {}).is_err());
    }

    #[test]
    fn the_terminal_keeps_as_much_scrollback_as_the_pane_was_started_with() {
        let size = Size::new(80, 24);
        for scrollback in [0, 7, 500] {
            let program = shell("cmd.exe", &[]);
            let mut pane = Pane::spawn(PaneId(7), &program, size, scrollback, |_| {}).unwrap();
            assert_eq!(pane.terminal().size(), size);
            for line in 0..1000 {
                let line = format!("line-{line}\r\n");
                pane.terminal_mut().advance(line.as_bytes());
            }
            // The screen, and above it what was asked for and no more.
            assert_eq!(lines_held(&pane), 24 + scrollback as u64, "{scrollback}");

            // As far back as the view goes, the top row is the oldest line
            // that is kept. The screen ends in a blank row, under line-999.
            pane.scroll(i32::MAX);
            let oldest = 1000 - 23 - scrollback;
            assert_eq!(rows(&pane)[0], format!("line-{oldest}"), "{scrollback}");
            close(pane);
        }
    }

    #[test]
    fn ending_a_pane_ends_a_shell_that_is_still_running() {
        let (pane, _wakes) = spawn(&shell("cmd.exe", &[]));
        let started = Instant::now();
        let ending = pane.end();
        assert!(ending.wait(TIMEOUT), "the shell outlived its pane");
        // The PTY gives a shell five seconds before it is stopped by force.
        assert!(started.elapsed() < Duration::from_secs(10));
        assert!(ending.wait(Duration::ZERO), "gone for good");
    }

    // Recording.

    /// The recorder is told exactly what the terminal is fed, in the order
    /// it is fed it: a terminal that is fed the recording ends up as the
    /// pane's has, down to the last cell of what scrolled off.
    #[test]
    fn a_recording_played_back_shows_what_the_pane_shows() {
        let dir = TempDir::missing("pane-played");
        let (mut pane, script, wakes) = scripted(Size::new(40, 6));
        // From before the first output, so that the terminal that plays it
        // back starts out as this one does.
        pane.record(&dir.recordings()).unwrap();
        let name = only_file(&dir);

        let scrolling: String = (0..30).map(|line| format!("line-{line}\r\n")).collect();
        let fed: [(&[u8], Option<Size>); 7] = [
            (b"one\r\ntwo \x1b[1;31mred\x1b[m\r\n", None),
            (b"\x1b]0;a title\x07wide \xe4\xb8\x96\xe7\x95\x8c\r\n", None),
            // A sequence in two pieces, and a new size between two others.
            (b"cut \x1b[4", Some(Size::new(50, 4))),
            (b"munder\x1b[m\r\n", None),
            (scrolling.as_bytes(), Some(Size::new(30, 8))),
            // Bytes that are no text, which a recording keeps as they are.
            (b"not text: \xff\xfe\x9c!\r\n", None),
            (b"the end", None),
        ];
        for (output, size) in fed {
            feed(&mut pane, &script, &wakes, output);
            if let Some(size) = size {
                pane.resize(size);
            }
        }
        // The same size again is no resize, and so none in the recording.
        pane.resize(Size::new(30, 8));

        // Stopping tells how it ended when the file is complete.
        pane.stop_recording();
        assert!(!pane.is_recorded());
        let news = news_after_wake(&mut pane, &wakes);
        let file = dir.0.join(&name);
        let size = Bytes(fs::metadata(&file).unwrap().len());
        assert_eq!(
            news,
            [
                format!("recorded {size}: {name}"),
                format!("in {}", dir.0.display())
            ]
        );

        let recording = Recording::open(&file).unwrap();
        assert_eq!(recording.problem(), None);
        assert_eq!(recording.size(), Size::new(40, 6));
        let mut player = Player::new(recording, SCROLLBACK);
        while player.due_in().is_some() {
            player.advance(Duration::from_secs(3600));
        }
        assert_eq!(held(player.terminal()), held(pane.terminal()));
        assert_eq!(pane.terminal().title(), "a title");
        assert_eq!(pane.terminal().size(), Size::new(30, 8));
        assert_eq!(rows(&pane)[7], "the end");

        drop(script);
        close(pane);
    }

    #[test]
    fn the_title_of_a_pane_says_that_it_is_recorded_and_how_much() {
        let dir = TempDir::missing("pane-title");
        let (mut pane, script, wakes) = scripted(Size::new(40, 6));
        let title = |pane: &Pane| {
            let mut title = String::from("kept ");
            pane.title(&mut title);
            title
        };
        assert_eq!(title(&pane), "kept FerTerm");
        feed(&mut pane, &script, &wakes, b"\x1b]0;cmd\x07");
        assert_eq!(title(&pane), "kept cmd");

        pane.record(&dir.recordings()).unwrap();
        assert_eq!(title(&pane), "kept \u{25CF} 1 KB cmd");
        // The size is the file's, which is written by another thread.
        feed(&mut pane, &script, &wakes, &[b'x'; 2000]);
        let deadline = Instant::now() + TIMEOUT;
        while title(&pane) != "kept \u{25CF} 3 KB cmd" {
            assert!(Instant::now() < deadline, "{}", title(&pane));
            thread::sleep(Duration::from_millis(1));
        }

        pane.stop_recording();
        assert_eq!(title(&pane), "kept cmd");
        drop(script);
        close(pane);
    }

    #[test]
    fn a_pane_is_recorded_once_at_a_time_and_says_why_it_cannot_be() {
        let dir = TempDir::missing("pane-once");
        let (mut pane, script, _wakes) = scripted(Size::new(40, 6));
        let nowhere = Recordings::new(None);
        let why = pane.record(&nowhere).unwrap_err();
        assert!(
            why.starts_with("there is no folder for recordings"),
            "{why}"
        );
        assert!(!pane.is_recorded());

        let told = pane.record(&dir.recordings()).unwrap();
        assert_eq!(told[0], format!("recording to {}", only_file(&dir)));
        assert!(pane.is_recorded());
        let again = pane.record(&dir.recordings());
        assert_eq!(again.unwrap_err(), "this pane is being recorded already");
        only_file(&dir);

        // Stopping what is not going does nothing.
        pane.stop_recording();
        pane.stop_recording();
        assert!(!pane.is_recorded());
        drop(script);
        close(pane);
    }

    #[test]
    fn ending_a_pane_that_is_recorded_completes_the_recording() {
        let dir = TempDir::missing("pane-end");
        let (mut pane, script, wakes) = scripted(Size::new(40, 6));
        pane.record(&dir.recordings()).unwrap();
        let name = only_file(&dir);
        feed(&mut pane, &script, &wakes, b"up to the end");

        let ending = pane.end();
        assert_eq!(
            ending.told,
            [
                format!("the pane that closed was being recorded: {name}"),
                format!("in {}", dir.0.display())
            ]
        );
        // The wait is for the shell and for the file.
        drop(script);
        assert!(ending.wait(TIMEOUT), "the pane's end took too long");
        let (rows, size) = played(&dir.0.join(name));
        assert_eq!(
            (rows[0].as_str(), size),
            ("up to the end", Size::new(40, 6))
        );
    }

    // Playing.

    /// A pane that plays the file `name` of `dir`, which holds `entries`
    /// after the header of a recording of 20 by 4 cells, in `size` cells,
    /// and its wakes. The pane has been woken for the file and pumped
    /// once: what the recording starts with is on its terminal.
    fn playing(dir: &TempDir, name: &str, entries: &str, size: Size) -> (Pane, Receiver<PaneId>) {
        let file = dir.write(name, &format!("{HEADER}{entries}"));
        let (wake, wakes) = waker();
        let mut pane = Pane::replay(PaneId(7), &file, size, SCROLLBACK, wake);
        assert_eq!(title(&pane), format!("opening {name}"));
        assert_eq!(pane.due(), None);
        assert_eq!(wakes.recv_timeout(TIMEOUT), Ok(PaneId(7)));
        // The file that was read, and then what the recording starts with.
        assert!(pane.pump(Duration::from_millis(4)));
        while pane.pump(Duration::from_millis(4)) {}
        (pane, wakes)
    }

    /// Pumps `pane` whenever it says something is due, sleeping until
    /// then as an event loop does, until `done` says so.
    fn play_until(pane: &mut Pane, what: &str, done: impl Fn(&Pane) -> bool) {
        let deadline = Instant::now() + TIMEOUT;
        while !done(pane) {
            assert!(Instant::now() < deadline, "timed out waiting for {what}");
            let due = pane
                .due()
                .unwrap_or_else(|| panic!("nothing is due, waiting for {what}"));
            thread::sleep(due.saturating_duration_since(Instant::now()));
            pane.pump(Duration::from_millis(4));
        }
    }

    /// Three lines: one at the start, and two a good while later, so that
    /// a test on a busy machine still finds the recording waiting.
    const LATER: &str = concat!(
        "[0, \"o\", \"first\\r\\n\"]\n",
        "[20.0, \"o\", \"second\\r\\n\"]\n",
        "[20.5, \"o\", \"third\"]\n",
    );

    #[test]
    fn a_pane_plays_a_recording_as_time_passes_and_rests_at_its_end() {
        let dir = TempDir::missing("pane-plays");
        let (mut pane, wakes) = playing(&dir, "later.cast", LATER, Size::new(80, 24));
        // The terminal is the recording's, whatever the pane has room for.
        assert_eq!(pane.terminal().size(), Size::new(20, 4));
        assert_eq!(rows(&pane), ["first", "", "", ""]);
        assert!(pane.take_changed());
        assert!(title(&pane).starts_with("\u{25BA} 0:00/0:20 later.cast"));
        assert!(!pane.takes_text());
        assert!(!pane.has_ended());

        // The rest comes when it is due and not before.
        let due = pane.due().expect("the title is due for a look");
        assert!(due > Instant::now());
        assert!(!pane.pump(Duration::from_millis(4)));
        assert_eq!(rows(&pane)[1], "");
        // At 64 times the speed, so that the test does not take that long.
        for _ in 0..6 {
            pane.send_key(Key::Char('+'), Mods::SHIFT);
        }
        assert!(title(&pane).contains(" 64x "), "{}", title(&pane));
        play_until(&mut pane, "the last line", |pane| rows(pane)[2] == "third");
        assert_eq!(rows(&pane), ["first", "second", "third", ""]);
        assert!(pane.take_changed());

        // At the end nothing is due, and nothing changes for being left.
        assert_eq!(pane.due(), None);
        assert!(title(&pane).starts_with("\u{25A0} "));
        thread::sleep(Duration::from_millis(30));
        assert!(!pane.pump(Duration::from_millis(4)));
        assert!(!pane.take_changed());
        assert_eq!(pane.due(), None);
        // Nobody woke its owner for any of it but for the file.
        assert!(wakes.try_recv().is_err());
        assert!(news(&mut pane).is_empty());
        assert!(pane.end().wait(Duration::ZERO));
    }

    #[test]
    fn the_keys_of_a_pane_that_plays_are_the_players() {
        let dir = TempDir::missing("pane-keys");
        let (mut pane, _wakes) = playing(&dir, "four.cast", FOUR, Size::new(80, 24));
        pane.take_changed();
        // Paused, nothing is due, however long it is left.
        pane.send_key(Key::Char(' '), Mods::empty());
        assert!(pane.take_changed());
        assert!(title(&pane).starts_with("\u{258C}\u{258C} 0:00/0:03"));
        assert_eq!(pane.due(), None);
        thread::sleep(Duration::from_millis(30));
        assert!(!pane.pump(Duration::from_millis(4)));
        assert_eq!(rows(&pane)[0], "one");

        // To the end while paused: due at once, and then no more.
        pane.send_key(Key::End, Mods::empty());
        assert!(pane.due().is_some_and(|due| due <= Instant::now()));
        while pane.pump(Duration::from_millis(4)) {}
        assert_eq!(rows(&pane), ["one two three", "four", "", ""]);
        assert_eq!(pane.due(), None);
        assert!(title(&pane).starts_with("\u{25A0} 0:03/0:03"));

        // Text is not keys, and a paste is nothing to a player.
        pane.take_changed();
        pane.send_text("q0 ");
        pane.paste("q");
        assert!(!pane.take_changed());
        assert!(!pane.has_ended());
        assert!(title(&pane).starts_with("\u{25A0} 0:03/0:03"));

        pane.send_key(Key::Char('q'), Mods::empty());
        assert!(pane.has_ended());
        close(pane);
    }

    #[test]
    fn a_pane_that_plays_keeps_the_size_of_the_recording_and_says_what_is_cut() {
        let dir = TempDir::missing("pane-cut");
        let (mut pane, _wakes) = playing(&dir, "four.cast", FOUR, Size::new(20, 4));
        pane.send_key(Key::Char(' '), Mods::empty());
        assert!(!title(&pane).contains("cut"), "{}", title(&pane));
        pane.take_changed();

        pane.resize(Size::new(12, 3));
        assert!(pane.take_changed());
        assert_eq!(pane.terminal().size(), Size::new(20, 4));
        assert!(title(&pane).contains(" cut 20x4 "), "{}", title(&pane));
        pane.resize(Size::new(12, 3));
        assert!(!pane.take_changed(), "the same room is no change");

        pane.resize(Size::new(200, 60));
        assert_eq!(pane.terminal().size(), Size::new(20, 4));
        assert!(!title(&pane).contains("cut"), "{}", title(&pane));
        close(pane);
    }

    #[test]
    fn the_view_of_a_pane_that_plays_moves_through_what_scrolled_off() {
        let dir = TempDir::missing("pane-scroll");
        let lines: String = (0..30).map(|line| format!("line-{line}\\r\\n")).collect();
        let entries = format!("[0, \"o\", \"{lines}\"]\n");
        let (mut pane, _wakes) = playing(&dir, "long.cast", &entries, Size::new(80, 24));
        assert_eq!(rows(&pane), ["line-27", "line-28", "line-29", ""]);
        assert_eq!(lines_held(&pane), 31);
        pane.take_changed();

        pane.scroll(10);
        assert!(pane.take_changed());
        assert_eq!(rows(&pane)[0], "line-17");
        pane.scroll(i32::MAX);
        assert_eq!(rows(&pane)[0], "line-0");
        pane.scroll_to_bottom();
        assert!(pane.take_changed());
        assert_eq!(rows(&pane)[2], "line-29");
        close(pane);
    }

    #[test]
    fn a_pane_that_plays_is_not_recorded() {
        let dir = TempDir::missing("pane-no-record");
        let (mut pane, _wakes) = playing(&dir, "four.cast", FOUR, Size::new(80, 24));
        let refused = pane.record(&dir.recordings());
        assert_eq!(
            refused.unwrap_err(),
            "this pane plays a recording, and is not recorded"
        );
        assert!(!pane.is_recorded());
        pane.stop_recording();
        // Nothing was made in the folder.
        assert_eq!(dir.names(), ["four.cast"]);
        close(pane);
    }

    /// Far more at one moment than is fed in one go: the pane says that
    /// there is more, and the caller comes back for it.
    #[test]
    fn a_recording_with_much_to_show_at_once_is_fed_a_slice_at_a_time() {
        let dir = TempDir::missing("pane-burst");
        let line = format!("[0, \"o\", \"{}\\r\\n\"]\n", "x".repeat(60_000));
        let entries = format!("{}[0, \"o\", \"done\"]\n", line.repeat(40));
        let file = dir.write("burst.cast", &format!("{HEADER}{entries}"));
        let (wake, wakes) = waker();
        let mut pane = Pane::replay(PaneId(7), &file, Size::new(80, 24), SCROLLBACK, wake);
        assert_eq!(wakes.recv_timeout(TIMEOUT), Ok(PaneId(7)));

        // However long it is given: a slice is the player's to measure.
        let mut slices = 1;
        while pane.pump(Duration::from_secs(60)) {
            // Between two slices, the rest is due at once.
            assert!(pane.due().is_some_and(|due| due <= Instant::now()));
            slices += 1;
        }
        assert!(slices >= 5, "{slices} slices of 2.4 MB");
        assert_eq!(rows(&pane)[3], "done");
        assert_eq!(pane.due(), None);
        close(pane);
    }

    #[test]
    fn a_file_that_cannot_be_played_leaves_a_pane_that_says_why() {
        let dir = TempDir::missing("pane-unplayable");
        let file = dir.write("notes.cast", "not a recording\n");
        let (wake, wakes) = waker();
        let mut pane = Pane::replay(PaneId(7), &file, Size::new(80, 24), SCROLLBACK, wake);
        let said = news_after_wake(&mut pane, &wakes);
        assert_eq!(said.len(), 2, "{said:?}");
        assert!(said[0].starts_with("cannot play notes.cast: "), "{said:?}");
        assert_eq!(title(&pane), "cannot play notes.cast");
        assert_eq!(pane.due(), None);
        assert!(!pane.has_ended());
        pane.send_key(Key::Char('q'), Mods::empty());
        assert!(pane.has_ended());
        close(pane);
    }

    // The pane that shows the settings.

    #[test]
    fn a_pane_of_the_settings_shows_them_in_its_cells_and_is_called_so() {
        let mut pane = Pane::page(PaneId(3), Size::new(80, 24));
        assert!(pane.is_page());
        assert_eq!(title(&pane), "Settings");
        assert!(pane.take_changed());
        assert!(!pane.take_changed());
        assert_eq!(pane.terminal().size(), Size::new(80, 24));
        assert!(screen(&pane).contains("Settings"), "{}", screen(&pane));
        // It is made to fit the cells it is given.
        pane.resize(Size::new(40, 12));
        assert_eq!(pane.terminal().size(), Size::new(40, 12));
        assert!(pane.take_changed());
        // Nothing is waited for: no reader, no timer, no news.
        assert_eq!(pane.due(), None);
        assert!(!pane.pump(Duration::from_millis(1)));
        let mut news = Vec::new();
        pane.take_news(&mut news);
        assert_eq!(news, [] as [String; 0]);
        close(pane);
    }

    #[test]
    fn what_a_pane_of_the_settings_is_not_is_said_where_it_is_asked() {
        let mut pane = Pane::page(PaneId(3), Size::new(80, 24));
        assert!(!pane.takes_text());
        assert!(!pane.is_recorded());
        assert_eq!(pane.working_directory(), None);
        let said = pane.restart().unwrap_err();
        assert!(said.contains("no program"), "{said}");
        let said = pane
            .switch_to(&Profile::program("cmd.exe", Vec::new()))
            .unwrap_err();
        assert!(said.contains("shows the settings"), "{said}");
        let said = pane.record(&Recordings::new(None)).unwrap_err();
        assert!(said.contains("shows the settings"), "{said}");
        assert!(pane.page_preview().is_none());
        close(pane);
    }

    #[test]
    fn keys_text_and_the_wheel_given_to_the_pane_of_the_settings_change_what_it_shows() {
        let mut pane = Pane::page(PaneId(3), Size::new(80, 24));
        pane.take_changed();
        let before = screen(&pane);
        pane.send_key(Key::Char('j'), Mods::empty());
        assert!(pane.take_changed());
        assert_ne!(screen(&pane), before);
        // What is pasted goes to the line that is being typed, and there is
        // none, so it changes nothing.
        pane.take_changed();
        pane.paste("hello");
        pane.scroll(3);
        pane.scroll_to_bottom();
        // The page is not the shell's: nothing was written to a program.
        assert!(!pane.has_ended());
        pane.send_key(Key::Char('q'), Mods::empty());
        assert!(pane.has_ended());
        close(pane);
    }

    #[test]
    fn a_pane_of_the_settings_is_changed_through_its_page_and_only_it() {
        let mut pane = Pane::page(PaneId(3), Size::new(80, 24));
        pane.take_changed();
        let rows = pane.edit_page(|page| page.take_requests().len());
        assert_eq!(rows, Some(0));
        let (mut live, _wakes) = spawn(&shell("cmd.exe", &[]));
        assert!(live.edit_page(|page| page.is_done()).is_none());
        close(live);
        close(pane);
    }
}
