//! Every pane that is open: how they are started and ended, how the thread
//! that owns them shares its time among what there is to feed their
//! terminals, and which of them are on show.
//!
//! Here a pane is a terminal that something feeds: a shell that runs, or a
//! recording that is played. Which tab it is in and whether it has the
//! keyboard is the knowledge of `tabs`, which only names panes; whoever
//! owns both keeps a pane here for every one that is named there.
//!
//! # Output
//!
//! Each pane with a shell has a thread that reads what the shell prints
//! and asks for a wake by the pane's id. [`Panes::woken`] takes those, and
//! [`Panes::pump`] applies the output of the panes that wait, in turns, for
//! as long as it is given. A pane that is not on show takes its turn like
//! any other: its shell is not to block for not being looked at.
//!
//! A pane that plays a recording is not woken for what it shows next. It
//! says when that is due, and [`Panes::due`] is the earliest of those
//! moments: whoever owns the panes sleeps until then, and pumps. From the
//! moment something is due, the pane waits for its turn like one with
//! output, and has the same share of the time.
//!
//! # Ending
//!
//! [`Panes::end`] closes a pane without waiting for its shell to be gone,
//! which can take seconds. The waiting is left for [`Panes::close`], which
//! ends them all before the process exits.
//!
//! # Moving a pane
//!
//! A pane can leave one [`Panes`] and join another with its shell running:
//! [`Panes::take`] and [`Panes::adopt`]. That is how a tab goes from one
//! window to another, each window having panes of its own. The numbers of
//! the panes are the program's and not a window's, so that a pane keeps its
//! number and the threads that wake the program for it need not know where
//! it is: the windows hand them out from one [`PaneIds`].

use std::cell::Cell;
use std::collections::VecDeque;
use std::mem;
use std::rc::Rc;
use std::path::Path;
use std::time::{Duration, Instant};

use ferterm_core::Size;

use super::area::Area;
use super::pane::{Ending, Pane, PaneId};
use crate::profiles::Profile;

/// What feeds the terminal of a new pane.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source<'a> {
    /// The shell that new tabs have: the profile that the settings name,
    /// or the platform's shell.
    Shell,
    /// What this profile runs, started as the profile says.
    Profile(&'a Profile),
    /// The recording in this file, played from its start.
    Recording(&'a Path),
    /// The page of settings, which nothing feeds: FerTerm writes it itself.
    Page,
}

/// Makes a new pane. It is given the id the pane is to have, how many cells
/// the pane has, and what is to feed its terminal, and returns the pane, or
/// a message for the user that says why there is none. One that fails
/// leaves nothing running.
pub type Spawn = Box<dyn FnMut(PaneId, Size, Source<'_>) -> Result<Pane, String>>;

/// The id of the first pane that [`Panes`] starts, for whoever has that
/// pane's shell under way before there are panes to keep it in.
pub const FIRST_PANE: PaneId = PaneId(0);

/// The number of the next pane of the whole program, which every window that
/// has panes counts from: a copy leads to the same number as the original.
/// No pane has had it yet, nor a higher one.
#[derive(Clone, Debug, Default)]
pub struct PaneIds(Rc<Cell<u32>>);

impl PaneIds {
    /// The number that the next pane started gets.
    pub fn next(&self) -> PaneId {
        PaneId(self.0.get())
    }

    /// Sees to it that the numbers given out from now on are not lower than
    /// `next`.
    pub fn reserve(&self, next: u32) {
        self.0.set(self.0.get().max(next));
    }
}

/// The panes that are open, each with what feeds its terminal.
pub struct Panes {
    spawn: Spawn,
    ids: PaneIds,
    /// In the order they were started.
    open: Vec<Open>,
    /// The panes that were woken and have not been pumped since, or had
    /// more to apply than their turn took, the one whose turn is next at
    /// the front. All of them are open and none is here twice.
    waiting: VecDeque<PaneId>,
    /// The shells that were told to end and were not gone when last looked
    /// at.
    ending: Vec<Ending>,
}

/// A pane that is open.
struct Open {
    pane: Pane,
    /// The cells it takes in the window. `None` while it is not on show.
    area: Option<Area>,
}

impl Panes {
    /// No panes yet. `spawn` makes every pane to come, numbered from
    /// [`FIRST_PANE`] up.
    pub fn new(spawn: Spawn) -> Panes {
        Panes::sharing(spawn, PaneIds::default())
    }

    /// No panes yet, with the numbers of the panes to come from `ids`, as
    /// those of every other [`Panes`] with the same `ids` are.
    pub fn sharing(spawn: Spawn, ids: PaneIds) -> Panes {
        Panes {
            spawn,
            ids,
            open: Vec::new(),
            waiting: VecDeque::new(),
            ending: Vec::new(),
        }
    }

    /// Has `spawn` make every pane to come, in place of the one that makes
    /// them now. The panes that are open are as they were, with the shells
    /// they were started with.
    pub fn set_spawn(&mut self, spawn: Spawn) {
        self.spawn = spawn;
    }

    /// The id that [`Panes::start`] gives the next pane, for whoever has to
    /// name that pane before it is there. No pane has had it before.
    pub fn next_id(&self) -> PaneId {
        self.ids.next()
    }

    /// Starts a new pane of `size` cells whose terminal `source` feeds,
    /// and returns the pane's id, which is what [`Panes::next_id`] said.
    /// The pane is not on show until [`Panes::show`] lists it.
    ///
    /// # Errors
    ///
    /// Returns the message of the [`Spawn`] if that cannot make the pane:
    /// its shell cannot be started. Nothing has changed then, the next id
    /// included.
    pub fn start(&mut self, size: Size, source: Source<'_>) -> Result<PaneId, String> {
        self.start_as(self.next_id(), size, source)
    }

    /// As [`Panes::start`], for the pane that has been given the id `id`
    /// and not the next one: a pane that the model of tabs holds already,
    /// and has no shell yet. No pane is open with that id, and none is
    /// to be started with it twice. The ids that are given out from now on
    /// are higher than it.
    ///
    /// # Errors
    ///
    /// As [`Panes::start`], with nothing changed: the ids as well.
    pub fn start_as(
        &mut self,
        id: PaneId,
        size: Size,
        source: Source<'_>,
    ) -> Result<PaneId, String> {
        debug_assert!(self.index(id).is_none(), "{id:?} is open already");
        let pane = (self.spawn)(id, size, source)?;
        debug_assert_eq!(pane.id(), id);
        self.ids.reserve(id.0 + 1);
        self.open.push(Open { pane, area: None });
        Ok(id)
    }

    /// Sees to it that the ids that [`Panes::start`] gives out from now on
    /// are not lower than `next`: for a model of tabs that holds panes that
    /// have been given ids and are not started yet.
    pub fn reserve(&mut self, next: u32) {
        self.ids.reserve(next);
    }

    /// Takes `pane` out with its shell running, for another [`Panes`] to
    /// [adopt](Panes::adopt). It is not ended, and leaves nothing to wait
    /// for at the end of the program. `None` if no such pane is open.
    ///
    /// The pane does not wait for its turn here any more.
    pub fn take(&mut self, pane: PaneId) -> Option<Pane> {
        let index = self.index(pane)?;
        self.waiting.retain(|&waiting| waiting != pane);
        Some(self.open.remove(index).pane)
    }

    /// Takes on a pane that another [`Panes`] has [taken](Panes::take), or
    /// that was started ahead of the window it is for. It is open from now
    /// on, off show, and waits for its turn as a pane that has been woken
    /// does: what its shell printed while nothing looked after it would
    /// otherwise wait for the next thing it prints.
    ///
    /// No pane open here has its number, and the numbers given out from now
    /// on are higher.
    pub fn adopt(&mut self, pane: Pane) {
        let id = pane.id();
        debug_assert!(self.index(id).is_none(), "{id:?} is open already");
        self.ids.reserve(id.0 + 1);
        self.open.push(Open { pane, area: None });
        self.waiting.push_back(id);
    }

    /// Closes `pane` and tells its shell to end, without waiting for the
    /// shell to be gone, nor for a recording of the pane to be complete.
    /// Returns what the user should be told of the end, which is where
    /// that recording is. Does nothing if no such pane is open.
    pub fn end(&mut self, pane: PaneId) -> Vec<String> {
        let Some(index) = self.index(pane) else {
            return Vec::new();
        };
        let open = self.open.remove(index);
        self.waiting.retain(|&waiting| waiting != pane);
        // Kept for `close` to wait for. Those that are gone by now need no
        // waiting for, so the list is of the shells on their way out and
        // not of every shell there ever was.
        self.ending.retain(|ending| !ending.wait(Duration::ZERO));
        let mut ending = open.pane.end();
        let told = mem::take(&mut ending.told);
        self.ending.push(ending);
        told
    }

    /// The pane with this id, or `None` if none is open.
    pub fn get(&self, pane: PaneId) -> Option<&Pane> {
        let index = self.index(pane)?;
        Some(&self.open[index].pane)
    }

    /// As [`Panes::get`], for changing the pane.
    pub fn get_mut(&mut self, pane: PaneId) -> Option<&mut Pane> {
        let index = self.index(pane)?;
        Some(&mut self.open[index].pane)
    }

    /// Notes that `pane` has something to pump, which is what the wake from
    /// one of its threads says. A wake for a pane that is not open came
    /// late, and is ignored.
    pub fn woken(&mut self, pane: PaneId) {
        if self.index(pane).is_some() && !self.waiting.contains(&pane) {
            self.waiting.push_back(pane);
        }
    }

    /// True while a pane has something to pump: it was woken, it had more
    /// to apply than its last turn took, or what it plays has come due.
    pub fn has_output(&self) -> bool {
        // The clock is not looked at unless a recording is playing.
        !self.waiting.is_empty() || self.due().is_some_and(|due| due <= Instant::now())
    }

    /// When [`Panes::pump`] next has something to do that nobody is woken
    /// for: the earliest moment at which a pane that plays a recording has
    /// something to show ([`Pane::due`]). `None` while no pane does, which
    /// is so while no recording is playing.
    ///
    /// This looks at every pane once, which costs next to nothing.
    pub fn due(&self) -> Option<Instant> {
        let due = self.open.iter().filter_map(|open| open.pane.due());
        due.min()
    }

    /// Applies waiting output for about `budget`, and returns true if some
    /// is left. The caller should then pump again soon, without waiting for
    /// a wake, but may do other work first.
    ///
    /// The panes that wait take turns, in the order they began to wait. A
    /// turn is an equal share of `budget`, and a pane that still has output
    /// after its turn goes to the back of the line. So a pane that prints
    /// without end does not hold up the output of another, and as the time
    /// is not overrun by more than a chunk of output, nothing else either.
    /// A pane whose recording has something due begins to wait with this
    /// call, behind those that wait already.
    ///
    /// `pumped` is called with each pane that had a turn, after the turn:
    /// its terminal may show something else now, it may have ended
    /// ([`Pane::has_ended`]), and it may have news ([`Pane::take_news`]).
    pub fn pump(&mut self, budget: Duration, mut pumped: impl FnMut(&mut Pane)) -> bool {
        let now = Instant::now();
        for open in &self.open {
            let id = open.pane.id();
            let is_due = open.pane.due().is_some_and(|due| due <= now);
            if is_due && !self.waiting.contains(&id) {
                self.waiting.push_back(id);
            }
        }
        let deadline = now + budget;
        let turn = budget / self.waiting.len().max(1) as u32;
        while let Some(id) = self.waiting.pop_front() {
            let Some(pane) = self.get_mut(id) else {
                continue;
            };
            let more = pane.pump(turn);
            pumped(pane);
            if more {
                self.waiting.push_back(id);
            }
            if Instant::now() >= deadline {
                break;
            }
        }
        self.has_output()
    }

    /// Puts on show the panes that `places` lists, each in the cells it is
    /// listed with, and gives the terminal and the shell of each the size
    /// of those cells. Every other pane is off show from now on, and keeps
    /// the size it has.
    pub fn show(&mut self, places: &[(PaneId, Area)]) {
        for open in &mut self.open {
            let place = places.iter().find(|(pane, _)| *pane == open.pane.id());
            open.area = place.map(|&(_, area)| area);
            if let Some(area) = open.area {
                open.pane.resize(area.size());
            }
        }
    }

    /// Every pane that is open, on show or not, in the order they were
    /// started.
    pub fn iter_mut(&mut self) -> impl Iterator<Item = &mut Pane> {
        self.open.iter_mut().map(|open| &mut open.pane)
    }

    /// The panes on show, each with the cells it takes. They come in the
    /// same order every time, for as long as no pane is started or ended.
    ///
    /// This looks at every pane once and for nothing else, so it is cheap
    /// enough to go through after every event.
    pub fn shown_mut(&mut self) -> impl Iterator<Item = (&mut Pane, Area)> {
        let open = self.open.iter_mut();
        open.filter_map(|open| Some((&mut open.pane, open.area?)))
    }

    /// The panes that are being recorded, on show or not.
    pub fn recorded(&self) -> impl Iterator<Item = PaneId> {
        let recorded = self.open.iter().filter(|open| open.pane.is_recorded());
        recorded.map(|open| open.pane.id())
    }

    /// Ends every shell and waits until all of them are gone, those that
    /// [`Panes::end`] told to go among them, and until the recordings of
    /// all those panes are complete. Returns false if that took longer than
    /// `timeout`.
    ///
    /// Call this before the process exits. A shell told to end needs a
    /// moment to do so, several seconds if it was still starting, and would
    /// be left running if the process exited first. A recording needs a
    /// moment for the last of it to be on the disk, two seconds at the
    /// most, and they all take that moment at the same time.
    pub fn close(self, timeout: Duration) -> bool {
        wait_for(&self.end_all(), timeout)
    }

    /// Tells every shell to end, as [`Panes::close`] does, without waiting
    /// for any: for whoever has other things to do meanwhile, and waits
    /// with [`wait_for`] before the process exits. All of them are told
    /// before any is waited for, so that they go at the same time and not
    /// one after the other.
    pub fn end_all(self) -> Vec<Ending> {
        let mut ending = self.ending;
        ending.extend(self.open.into_iter().map(|open| open.pane.end()));
        ending
    }

    /// Where the pane with this id is in `open`.
    fn index(&self, pane: PaneId) -> Option<usize> {
        self.open.iter().position(|open| open.pane.id() == pane)
    }
}

/// Waits until every one of `endings` is over, as [`Ending::wait`] says, in
/// `timeout` all together. Returns false if that took longer.
pub fn wait_for(endings: &[Ending], timeout: Duration) -> bool {
    let deadline = Instant::now() + timeout;
    let left = || deadline.saturating_duration_since(Instant::now());
    endings.iter().all(|ending| ending.wait(left()))
}

#[cfg(test)]
pub(super) mod tests {
    use super::super::pane::tests::{FOUR, HEADER, SCROLLBACK, TIMEOUT, ending, rows, shell};
    use super::super::recordings::tests::TempDir;
    use super::*;
    use crate::pty::Shell;
    use ferterm_core::{Key, Mods};
    use std::cell::RefCell;
    use std::rc::Rc;
    use std::sync::mpsc::{self, Receiver};
    use std::thread;

    /// The size the panes of these tests start with.
    const SIZE: Size = Size::new(80, 24);

    /// What the panes of a test are started with.
    pub struct Shells {
        /// The program that the next pane runs: `cmd.exe` until a test
        /// puts another here.
        pub program: Rc<RefCell<Shell>>,
        /// The wakes of every pane that was started.
        pub wakes: Receiver<PaneId>,
        /// The profiles that panes were started from, in the order they
        /// were started.
        pub launched: Rc<RefCell<Vec<Profile>>>,
    }

    impl Shells {
        /// Makes every start from now on fail.
        pub fn fail(&self) {
            *self.program.borrow_mut() = shell("ferterm-no-such-program.exe", &[]);
        }

        /// Waits for a wake and returns the pane it is for.
        pub fn wake(&self) -> PaneId {
            let wake = self.wakes.recv_timeout(TIMEOUT);
            wake.expect("timed out waiting for a shell to print something")
        }
    }

    /// A way to start panes without a window, and what it starts them with.
    pub fn spawner() -> (Spawn, Shells) {
        let (sender, wakes) = mpsc::channel();
        let program = Rc::new(RefCell::new(shell("cmd.exe", &[])));
        let next = Rc::clone(&program);
        let launched = Rc::new(RefCell::new(Vec::new()));
        let started = Rc::clone(&launched);
        let spawn = move |id, size, source: Source<'_>| {
            let sender = sender.clone();
            let wake = move |pane| {
                // The test may be over by the time the shell exits.
                let _ = sender.send(pane);
            };
            match source {
                Source::Shell => {
                    let pane = Pane::spawn(id, &next.borrow(), size, SCROLLBACK, wake);
                    pane.map_err(|error| format!("cannot start a shell: {error}"))
                }
                Source::Profile(profile) => {
                    started.borrow_mut().push(profile.clone());
                    let pane = Pane::launch(id, profile, size, SCROLLBACK, wake);
                    pane.map_err(|error| {
                        let program = profile.run.starts();
                        format!("cannot start {}: {error}", program.to_string_lossy())
                    })
                }
                Source::Recording(file) => Ok(Pane::replay(id, file, size, SCROLLBACK, wake)),
                Source::Page => Ok(Pane::page(id, size)),
            }
        };
        let shells = Shells {
            program,
            wakes,
            launched,
        };
        (Box::new(spawn), shells)
    }

    fn panes() -> (Panes, Shells) {
        let (spawn, shells) = spawner();
        (Panes::new(spawn), shells)
    }

    /// The ids of the panes on show, with the cells of each.
    fn shown(panes: &mut Panes) -> Vec<(PaneId, Area)> {
        let shown = panes.shown_mut();
        shown.map(|(pane, area)| (pane.id(), area)).collect()
    }

    fn size_of(panes: &Panes, pane: PaneId) -> Size {
        panes.get(pane).unwrap().terminal().size()
    }

    fn close(panes: Panes) {
        assert!(panes.close(TIMEOUT), "a shell outlived its pane");
    }

    /// Applies output in slices, as an event loop does: on every wake, and
    /// without waiting for one while some is left, until `done` says so.
    /// Fails the test if that takes longer than `TIMEOUT`.
    fn pump_until(panes: &mut Panes, shells: &Shells, done: impl Fn(&Panes) -> bool) {
        let deadline = Instant::now() + TIMEOUT;
        while !done(panes) {
            assert!(Instant::now() < deadline, "timed out waiting for output");
            if !panes.has_output() {
                panes.woken(shells.wake());
            }
            shells.wakes.try_iter().for_each(|pane| panes.woken(pane));
            panes.pump(Duration::from_millis(4), |_| {});
        }
    }

    #[test]
    fn panes_are_started_with_ids_that_count_up_and_the_size_asked_for() {
        let (mut panes, _shells) = panes();
        assert_eq!(panes.next_id(), PaneId(0));
        assert_eq!(panes.start(SIZE, Source::Shell), Ok(PaneId(0)));
        assert_eq!(panes.next_id(), PaneId(1));
        let smaller = panes.start(Size::new(40, 10), Source::Shell);
        assert_eq!(smaller, Ok(PaneId(1)));

        assert_eq!(panes.get(PaneId(1)).unwrap().id(), PaneId(1));
        assert_eq!(size_of(&panes, PaneId(0)), SIZE);
        assert_eq!(size_of(&panes, PaneId(1)), Size::new(40, 10));
        assert!(panes.get(PaneId(2)).is_none());
        assert!(panes.get_mut(PaneId(2)).is_none());
        // Neither is on show for having been started.
        assert_eq!(shown(&mut panes), []);
        close(panes);
    }

    #[test]
    fn a_shell_that_cannot_be_started_changes_nothing() {
        let (mut panes, shells) = panes();
        shells.fail();
        let error = panes.start(SIZE, Source::Shell).unwrap_err();
        assert!(error.starts_with("cannot start a shell: "), "{error}");
        assert_eq!(panes.next_id(), PaneId(0));
        assert!(panes.get(PaneId(0)).is_none());
        assert!(!panes.has_output());

        // The id is still to be had.
        *shells.program.borrow_mut() = shell("cmd.exe", &[]);
        assert_eq!(panes.start(SIZE, Source::Shell), Ok(PaneId(0)));
        close(panes);
    }

    #[test]
    fn panes_on_show_have_the_size_of_their_cells_and_the_others_keep_theirs() {
        let (mut panes, _shells) = panes();
        let (first, second) = (
            panes.start(SIZE, Source::Shell).unwrap(),
            panes.start(SIZE, Source::Shell).unwrap(),
        );
        let (left, right) = (Area::new(0, 0, 30, 20), Area::new(31, 0, 29, 20));
        panes.show(&[(second, right), (first, left)]);
        // In the order they were started, whatever order they are listed in.
        assert_eq!(shown(&mut panes), [(first, left), (second, right)]);
        assert_eq!(size_of(&panes, first), Size::new(30, 20));
        assert_eq!(size_of(&panes, second), Size::new(29, 20));

        // A pane that is not listed, and ids that no pane has.
        let whole = Area::new(0, 0, 61, 20);
        panes.show(&[(PaneId(9), left), (second, whole)]);
        assert_eq!(shown(&mut panes), [(second, whole)]);
        assert_eq!(size_of(&panes, first), Size::new(30, 20));
        assert_eq!(size_of(&panes, second), Size::new(61, 20));

        panes.show(&[]);
        assert_eq!(shown(&mut panes), []);
        assert_eq!(size_of(&panes, second), Size::new(61, 20));
        close(panes);
    }

    #[test]
    fn a_pane_that_floods_leaves_the_others_their_turn() {
        let (mut panes, shells) = panes();
        // A step of nothing never gets to the end of the count.
        let flood = "for /l %i in (0,0,1) do @echo flood-line";
        *shells.program.borrow_mut() = shell("cmd.exe", &["/c", flood]);
        let flooding = panes.start(SIZE, Source::Shell).unwrap();
        assert_eq!(shells.wake(), flooding);
        // While the second shell starts, the output of the first piles up:
        // it gets no second wake before it is pumped.
        *shells.program.borrow_mut() = shell("cmd.exe", &["/k", "echo marker-5"]);
        let quiet = panes.start(SIZE, Source::Shell).unwrap();
        assert_eq!(shells.wake(), quiet);
        assert!(!panes.has_output());
        panes.woken(flooding);
        panes.woken(quiet);
        panes.woken(flooding);
        assert!(panes.has_output());

        // A budget of nothing is one turn, of one chunk, after which the
        // time is up. The flood has the first turn and not the second.
        let mut turns = Vec::new();
        for _ in 0..2 {
            assert!(panes.pump(Duration::ZERO, |pane| turns.push(pane.id())));
        }
        assert_eq!(turns, [flooding, quiet]);

        // However long the flood goes on, what the other prints is applied,
        // and so is the flood.
        let shows = |pane: PaneId, line: &'static str| {
            move |panes: &Panes| {
                let rows = rows(panes.get(pane).unwrap());
                rows.iter().any(|row| row == line)
            }
        };
        pump_until(&mut panes, &shells, shows(quiet, "marker-5"));
        pump_until(&mut panes, &shells, shows(flooding, "flood-line"));
        assert!(!panes.get(flooding).unwrap().has_ended());
        close(panes);
    }

    #[test]
    fn a_wake_for_a_pane_that_is_not_open_is_ignored() {
        let (mut panes, _shells) = panes();
        panes.woken(PaneId(0));
        assert!(!panes.has_output());
        assert!(!panes.pump(Duration::from_millis(4), |_| panic!("no pane")));

        let pane = panes.start(SIZE, Source::Shell).unwrap();
        panes.woken(pane);
        assert!(panes.has_output());
        // Ended while it waits for its turn.
        panes.end(pane);
        assert!(!panes.has_output());
        panes.woken(pane);
        assert!(!panes.has_output());
        close(panes);
    }

    #[test]
    fn panes_that_share_their_numbers_never_give_one_twice() {
        let ids = PaneIds::default();
        let (one, _shells) = spawner();
        let (other, _others) = spawner();
        let mut one = Panes::sharing(one, ids.clone());
        let mut other = Panes::sharing(other, ids.clone());
        assert_eq!(one.start(SIZE, Source::Shell), Ok(PaneId(0)));
        assert_eq!(other.start(SIZE, Source::Shell), Ok(PaneId(1)));
        assert_eq!(one.start(SIZE, Source::Shell), Ok(PaneId(2)));
        assert_eq!((one.next_id(), other.next_id(), ids.next()), (PaneId(3), PaneId(3), PaneId(3)));

        // Whoever holds numbers for panes that are not started yet says so
        // for all of them.
        other.reserve(10);
        assert_eq!(one.next_id(), PaneId(10));
        assert!(one.get(PaneId(1)).is_none() && other.get(PaneId(1)).is_some());
        close(one);
        close(other);
    }

    #[test]
    fn a_pane_taken_out_runs_on_in_the_panes_that_adopt_it() {
        let ids = PaneIds::default();
        let (spawn, shells) = spawner();
        let (elsewhere, _others) = spawner();
        let mut here = Panes::sharing(spawn, ids.clone());
        let mut there = Panes::sharing(elsewhere, ids);
        *shells.program.borrow_mut() = shell("cmd.exe", &["/k", "echo before-the-move"]);
        let pane = here.start(SIZE, Source::Shell).unwrap();
        let shows = |line: &'static str| {
            move |panes: &Panes| {
                let rows = rows(panes.get(pane).unwrap());
                rows.iter().any(|row| row == line)
            }
        };
        pump_until(&mut here, &shells, shows("before-the-move"));
        here.woken(pane);

        // Out of one, it is nowhere in it and nothing waits for it, and it
        // is not ended: that would be waited for at the end.
        let taken = here.take(pane).expect("the pane is open");
        assert_eq!(taken.id(), pane);
        assert!(here.get(pane).is_none() && !here.has_output());
        assert!(here.take(pane).is_none());
        assert!(here.end(pane).is_empty());
        assert!(here.end_all().is_empty());

        // In the other it is a pane like any other, which has its turn at
        // once, with what it showed and the shell it had.
        there.adopt(taken);
        assert!(there.has_output());
        assert_eq!(shown(&mut there), []);
        assert_eq!(size_of(&there, pane), SIZE);
        there.show(&[(pane, Area::new(0, 0, 40, 10))]);
        assert_eq!(size_of(&there, pane), Size::new(40, 10));
        assert!(shows("before-the-move")(&there));
        there.get_mut(pane).unwrap().send_text("echo after-the-move\r");
        // Its shell wakes the program for it as it did, by the same number.
        pump_until(&mut there, &shells, shows("after-the-move"));
        assert!(shows("before-the-move")(&there));
        assert_eq!(there.next_id(), PaneId(1));
        close(there);
    }

    #[test]
    fn ending_a_pane_closes_it_at_once_and_its_shell_is_waited_for_at_the_end() {
        let (mut panes, _shells) = panes();
        let (first, second) = (
            panes.start(SIZE, Source::Shell).unwrap(),
            panes.start(SIZE, Source::Shell).unwrap(),
        );
        panes.show(&[(first, Area::of(SIZE))]);
        panes.end(first);
        assert!(panes.get(first).is_none());
        assert_eq!(shown(&mut panes), []);
        assert_eq!(panes.ending.len(), 1);
        // A second time, and a pane there never was.
        panes.end(first);
        panes.end(PaneId(7));
        assert_eq!(panes.ending.len(), 1);
        assert!(panes.get(second).is_some());

        // Its id is not given out again.
        assert_eq!(panes.next_id(), PaneId(2));
        close(panes);
    }

    #[test]
    fn closing_waits_for_the_shells_that_were_told_to_end_before() {
        let (gone, reading) = ending();
        drop(reading);
        let (still_going, reading) = ending();
        let (mut panes, _shells) = panes();
        panes.ending.extend([gone, still_going]);
        assert!(!panes.close(Duration::from_millis(50)));

        // With that one gone too, there is nothing to wait for.
        let (still_going, also_reading) = ending();
        let (mut panes, _shells) = self::panes();
        panes.ending.push(still_going);
        drop((reading, also_reading));
        assert!(panes.close(Duration::ZERO));
    }

    #[test]
    fn shells_that_are_gone_are_no_longer_waited_for() {
        let (mut panes, _shells) = panes();
        let (gone, reading) = ending();
        let (still_going, _reading) = ending();
        panes.ending.extend([gone, still_going]);
        drop(reading);

        // Looked at when the next pane ends.
        let pane = panes.start(SIZE, Source::Shell).unwrap();
        panes.end(pane);
        assert_eq!(panes.ending.len(), 2);
        assert!(panes.ending[1].wait(TIMEOUT), "the shell outlived its pane");
        assert!(!panes.ending[0].wait(Duration::ZERO));
    }

    // Panes that play a recording.

    /// Presses `key` in `pane` as often as `times` says.
    fn press(panes: &mut Panes, pane: PaneId, key: Key, times: usize) {
        for _ in 0..times {
            panes.get_mut(pane).unwrap().send_key(key, Mods::empty());
        }
    }

    #[test]
    fn a_pane_that_plays_a_recording_has_its_turn_when_something_is_due() {
        let dir = TempDir::missing("panes-due");
        let file = dir.write("four.cast", &format!("{HEADER}{FOUR}"));
        let (mut panes, shells) = panes();
        assert_eq!(panes.due(), None);
        let playing = panes.start(SIZE, Source::Recording(&file));
        let playing = playing.unwrap();
        // Until its file has been read, which it is woken for, nothing is
        // due and there is nothing to pump.
        assert_eq!(panes.due(), None);
        assert_eq!(shells.wake(), playing);
        assert!(!panes.has_output());
        panes.woken(playing);
        assert!(panes.has_output());
        assert!(!panes.pump(Duration::from_millis(4), |_| {}));
        assert_eq!(rows(panes.get(playing).unwrap())[0], "one");

        // The next output is a second off: nothing waits, nobody has a turn,
        // and there is a moment to come back at.
        let due = panes.due().expect("a recording that plays is due again");
        assert!(due > Instant::now());
        assert!(!panes.has_output());
        assert!(!panes.pump(Duration::from_millis(4), |_| panic!("too early")));

        // That moment comes, sooner at 64 times the speed, and the pane
        // has its turn for it without having been woken.
        press(&mut panes, playing, Key::Char('+'), 6);
        let due = panes.due().unwrap();
        thread::sleep(due.saturating_duration_since(Instant::now()));
        assert!(panes.has_output());
        let mut turns = Vec::new();
        let deadline = Instant::now() + TIMEOUT;
        while rows(panes.get(playing).unwrap())[0] != "one two three" {
            assert!(Instant::now() < deadline, "the recording did not play on");
            thread::sleep(Duration::from_millis(1));
            panes.pump(Duration::from_millis(4), |pane| turns.push(pane.id()));
        }
        assert!(turns.contains(&playing));
        assert!(shells.wakes.try_recv().is_err());

        // Paused, and then at its end, nothing is due, for as long as it
        // is left there.
        press(&mut panes, playing, Key::Char(' '), 1);
        assert_eq!(panes.due(), None);
        assert!(!panes.has_output());
        press(&mut panes, playing, Key::End, 1);
        assert!(panes.has_output());
        while panes.pump(Duration::from_millis(4), |_| {}) {}
        assert_eq!(rows(panes.get(playing).unwrap())[1], "four");
        assert_eq!(panes.due(), None);
        thread::sleep(Duration::from_millis(20));
        assert!(!panes.has_output());
        close(panes);
    }

    #[test]
    fn a_pane_that_plays_and_a_shell_that_prints_take_turns() {
        let dir = TempDir::missing("panes-turns");
        // Far more at one moment than one turn feeds.
        let line = format!("[0, \"o\", \"{}\\r\\n\"]\n", "x".repeat(60_000));
        let entries = format!("{}[0, \"o\", \"played\"]\n", line.repeat(40));
        let file = dir.write("burst.cast", &format!("{HEADER}{entries}"));
        let (mut panes, shells) = panes();
        *shells.program.borrow_mut() = shell("cmd.exe", &["/k", "echo printed-7"]);
        let printing = panes.start(SIZE, Source::Shell).unwrap();
        let playing = panes.start(SIZE, Source::Recording(&file));
        let playing = playing.unwrap();

        // Both are woken, in whatever order: the shell for what it
        // printed, the other for its file.
        let mut woken = vec![shells.wake(), shells.wake()];
        woken.sort_by_key(|pane| pane.0);
        assert_eq!(woken, [printing, playing]);
        panes.woken(playing);
        panes.woken(printing);

        // The one that plays has more than its turn takes, turn after
        // turn, and the shell's output is applied all the same.
        let mut turns = Vec::new();
        let deadline = Instant::now() + TIMEOUT;
        let shows = |panes: &Panes, pane: PaneId, text: &str| {
            let rows = rows(panes.get(pane).unwrap());
            rows.iter().any(|row| row == text)
        };
        while !(shows(&panes, playing, "played") && shows(&panes, printing, "printed-7")) {
            assert!(Instant::now() < deadline, "timed out waiting for both");
            shells.wakes.try_iter().for_each(|pane| panes.woken(pane));
            panes.pump(Duration::ZERO, |pane| turns.push(pane.id()));
        }
        let turns_of = |pane| turns.iter().filter(|&&turn| turn == pane).count();
        assert!(turns_of(playing) >= 5, "{turns:?}");
        assert!(turns_of(printing) >= 1, "{turns:?}");
        // The first two turns went to each in the order they began to wait.
        assert_eq!(turns[..2], [playing, printing]);
        close(panes);
    }

    #[test]
    fn ending_a_pane_that_plays_leaves_nothing_to_wait_for() {
        let dir = TempDir::missing("panes-end");
        let file = dir.write("four.cast", &format!("{HEADER}{FOUR}"));
        let (mut panes, shells) = panes();
        let playing = panes.start(SIZE, Source::Recording(&file));
        let playing = playing.unwrap();
        assert_eq!(shells.wake(), playing);
        panes.woken(playing);
        assert!(panes.end(playing).is_empty());
        assert!(panes.get(playing).is_none());
        // Nothing is due for a pane that is gone, and there is no shell to
        // be gone.
        assert_eq!(panes.due(), None);
        assert!(!panes.has_output());
        assert!(panes.close(Duration::ZERO));
    }

    #[test]
    fn no_pane_is_recorded_until_one_is() {
        let dir = TempDir::missing("panes-recorded");
        let (mut panes, _shells) = panes();
        let (first, second) = (
            panes.start(SIZE, Source::Shell).unwrap(),
            panes.start(SIZE, Source::Shell).unwrap(),
        );
        assert_eq!(panes.recorded().count(), 0);
        let recorded = panes.get_mut(second).unwrap();
        recorded.record(&dir.recordings()).unwrap();
        assert_eq!(panes.recorded().collect::<Vec<_>>(), [second]);

        // The pane that ends says where its recording is, and no other.
        assert!(panes.end(first).is_empty());
        let told = panes.end(second);
        assert_eq!(told.len(), 2, "{told:?}");
        assert!(told[0].starts_with("the pane that closed was being recorded: "));
        assert_eq!(panes.recorded().count(), 0);
        close(panes);
    }
}
