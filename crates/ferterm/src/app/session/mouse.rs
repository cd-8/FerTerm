//! What the mouse does to the panes of a session.
//!
//! The window tells of the mouse in cells of the grid ([`Session::mouse`],
//! [`Session::wheel`]) and asks what the pointer should look like
//! ([`Session::pointer_shape`]). Everything that follows from it is here:
//! which pane it is for, whether it is the program's or FerTerm's, and
//! what FerTerm does with it.
//!
//! # The program's mouse
//!
//! A program that asked to be told of the mouse, as vim, htop, tmux and mc
//! do, is told of what the mouse does in its pane: presses, releases, motion
//! as far as it asked for it, and the wheel. Holding Shift takes the mouse
//! back for FerTerm, as in xterm, so that text can be selected from such a
//! program all the same. A press that went to a program has its drag and
//! its release go there too, whatever is held by then.
//!
//! A press in a pane that the keyboard is not in gives it the keyboard first,
//! as the keys that move the focus do, and is then reported to its program
//! like any other. The wheel turns the pane under the pointer, whichever
//! pane has the keyboard.
//!
//! # What the mouse selects, and what the modes make of it
//!
//! Pressing and dragging marks text, a double click a word, a triple click
//! a line of text, and a press with Shift held moves the end of what is
//! marked. This is its own selection, apart from the selection of visual
//! mode, and it does not change the mode: the keyboard is where it was.
//! Entering visual mode to mark text would take the keyboard from the
//! shell, which is not what somebody who uses the mouse to select wants.
//!
//! It is drawn as the selection of visual mode is, and:
//!
//! - `copy` copies it, in any mode, and `yank` copies it and drops it;
//! - with `copy_on_select` it is copied as the button comes up, and a
//!   selection that the right button copies is dropped;
//! - typing in insert mode drops it, and so do pasting and moving the focus,
//!   entering normal or visual mode, and a press that is no drag;
//! - there is one selection at a time, so a press that marks text drops the
//!   selection of visual mode, and entering visual mode drops this.
//!
//! A selection by lines does not end with a line break, since a paste of it
//! would run the line. Text that has left the lines a terminal keeps is not
//! kept either, and nor is a selection of lines that a switch between the
//! screens has numbered anew.

use std::time::{Duration, Instant};

use ferterm_core::{Key, Mods, MouseButton, MouseEvent, MouseKind, Point, Terminal};

use super::Session;
use crate::app::area::Area;
use crate::app::frame::{HighlightKind, Overlay};
use crate::app::hints::{self, Address};
use crate::app::mouse::{
    Event, Marking, Place, PointerShape, Unit, Wheel, WheelUse, owns, reports_motion, wheel_use,
};
use crate::app::normal::{Scroll, View};
use crate::app::pane::{Pane, PaneId};
use crate::command::ScrollAmount;
use crate::config::{self, RightClick};
use crate::{clipboard, open};

/// How many lines of text a notch of the wheel is.
const LINES_PER_NOTCH: u32 = 3;

/// No more steps than this are made for one turn of the wheel: a part of a
/// second's worth of a fast touchpad.
const MOST_STEPS: u32 = 200;

/// How long the view scrolls on its own between two steps while the pointer
/// is held outside the pane marking text.
const AUTOSCROLL_STEP: Duration = Duration::from_millis(40);

/// The most lines that the view scrolls on its own in one step.
const AUTOSCROLL_MOST: i32 = 5;

/// What the mouse is doing in a session: what it has marked, what it has hold
/// of, and the settings.
#[derive(Default)]
pub(super) struct Mouse {
    pub(super) settings: config::Mouse,
    /// The text that the mouse has marked, and the pane it is in. It is
    /// always in the pane that has the keyboard.
    pub(super) marked: Option<(PaneId, Marking)>,
    /// What a button that went down in a pane has hold of until it comes up.
    held: Option<Held>,
    /// The turns of the wheel that have not made a step yet, which are those
    /// of this pane.
    wheel: Wheel,
    wheel_pane: Option<PaneId>,
    /// The cell of the pane that a program was last told the pointer came
    /// to, so that it is told only once for each.
    told: Option<(PaneId, (u16, u16))>,
    /// Whether the window has the keyboard, as it was last told.
    pub(super) active: bool,
    /// Everything that was sent to a pane's shell as a report, for the tests
    /// to look at.
    #[cfg(test)]
    pub(super) sent: Vec<(PaneId, Vec<u8>)>,
}

/// What a mouse button has hold of, from the time it goes down in a pane
/// until it comes up.
enum Held {
    /// The left button is marking text in this pane. `at` is where the pointer
    /// was last, which may be outside the pane, and `tick` when the view next
    /// scrolls on its own, while it is.
    Marking {
        pane: PaneId,
        at: Place,
        tick: Option<Instant>,
    },
    /// A program has the mouse: it was told of the press of each button that
    /// is down, and is told of its release, wherever that is.
    Program { pane: PaneId, down: [bool; 3] },
    /// The left button is moving a line between the panes: the area it
    /// has now.
    Separator { area: Area },
    /// The left button went down with Ctrl held on an address, which opens
    /// when it comes up if the pointer is still on it.
    Link { pane: PaneId, address: Address },
}

/// What a place in the grid is.
enum Spot {
    Pane(PaneId, Area),
    /// A line between panes.
    Line(Area),
    Nowhere,
}

impl Mouse {
    /// Brings what is marked in line with the terminal of `pane`, which may
    /// have lost lines or numbered them anew, and says whether there was
    /// anything marked in it, which has changed or may have. What is marked
    /// is dropped where none of it is left.
    pub(super) fn anchor(&mut self, pane: &Pane) -> bool {
        let Some((id, marking)) = &mut self.marked else {
            return false;
        };
        if *id != pane.id() {
            return false;
        }
        if !marking.anchor(pane.terminal()) {
            self.marked = None;
        }
        true
    }

    /// Adds to `overlay` the highlight of what is marked, if it is in `pane`.
    pub(super) fn highlight(&mut self, pane: &Pane, overlay: &mut Overlay) {
        if !self.anchor(pane) {
            return;
        }
        let terminal = pane.terminal();
        let span = self
            .marked
            .as_ref()
            .and_then(|(_, marking)| marking.span(terminal));
        if let Some(span) = span {
            View::of(terminal).highlight(span, HighlightKind::Selection, &mut overlay.highlights);
        }
    }

    /// When the view next scrolls by itself, if text is being marked with the
    /// pointer held outside its pane.
    pub(super) fn due(&self) -> Option<Instant> {
        match &self.held {
            Some(Held::Marking { tick, .. }) => *tick,
            _ => None,
        }
    }
}

impl Session {
    /// Has the mouse do what `settings` say from now on.
    pub fn set_mouse(&mut self, settings: config::Mouse) {
        self.mouse.settings = settings;
    }

    /// Tells the session whether the window has the keyboard. The pane that
    /// has the focus is told of it if its program asked to be, and so is each
    /// pane that the focus moves from and to while the window has it.
    pub fn set_window_active(&mut self, active: bool) {
        if self.mouse.active == active {
            return;
        }
        self.mouse.active = active;
        if let Some(pane) = self.tabs.focused() {
            self.tell_focus(pane, active);
        }
    }

    /// The focus has moved from the pane `from` to the pane `to`, either of
    /// which may be none: the one that lost it is told, and the one that
    /// got it. Nobody is while the window does not have the keyboard, which
    /// has told them already.
    pub(super) fn report_focus_moved(&mut self, from: Option<PaneId>, to: Option<PaneId>) {
        if !self.mouse.active || from == to {
            return;
        }
        if let Some(from) = from {
            self.tell_focus(from, false);
        }
        if let Some(to) = to {
            self.tell_focus(to, true);
        }
    }

    /// Tells the program in `pane` that the keyboard went to it or left it,
    /// if it asked to be told.
    fn tell_focus(&mut self, pane: PaneId, focused: bool) {
        let Some(shown) = self.panes.get(pane) else {
            return;
        };
        let bytes = shown.terminal().encode_focus(focused);
        self.report(pane, &bytes);
    }

    /// Takes something that the mouse did in the panes, with the modifier
    /// keys held. `event.kind` is a press, a release or a motion: the wheel
    /// is [`Session::wheel`].
    ///
    /// Where the mouse is a program's, it is told of it. Otherwise a press
    /// of the left button marks text, or moves a line between panes if it is
    /// on one, or opens an address if Ctrl is held on one; the right button
    /// and the middle one copy or paste as the settings say; and motion with
    /// a button down goes on with what the press began. While hint mode or
    /// the palette is up the mouse leaves the panes alone.
    pub fn mouse(&mut self, event: Event, mods: Mods) {
        match event.kind {
            MouseKind::Press(button) => self.mouse_pressed(button, event, mods),
            MouseKind::Release(button) => self.mouse_released(button, event, mods),
            MouseKind::Motion(_) => self.mouse_moved(event.at, mods),
            _ => {}
        }
    }

    fn mouse_pressed(&mut self, button: MouseButton, event: Event, mods: Mods) {
        // A button that is held and was never let go of, where nothing told
        // of it, is let go of now. A program that has the mouse is told of
        // each of the buttons that go down.
        if let Some(Held::Program { pane, down }) = &mut self.mouse.held {
            let pane = *pane;
            down[slot(button)] = true;
            if let Some(area) = self.area_of(pane) {
                self.report_mouse(pane, area, MouseKind::Press(button), event.at, mods);
            }
            return;
        }
        self.mouse.held = None;
        if self.modal.is_some() {
            return;
        }
        match self.spot_at(event.at) {
            Spot::Pane(pane, area) => self.pressed_in_pane(pane, area, button, event, mods),
            Spot::Line(area) if button == MouseButton::Left => {
                self.mouse.held = Some(Held::Separator { area });
            }
            Spot::Line(_) | Spot::Nowhere => {}
        }
    }

    fn pressed_in_pane(
        &mut self,
        id: PaneId,
        area: Area,
        button: MouseButton,
        event: Event,
        mods: Mods,
    ) {
        // The keyboard goes where the button went down, whatever else
        // comes of it.
        self.focus_pane(id);
        if self.panes.get(id).is_some_and(Pane::is_page) {
            if button == MouseButton::Left {
                let (col, row) = cell_in(area, event.at);
                self.click_page(id, col, row, event.clicks);
            }
            return;
        }
        if self.program_has_mouse(id, mods) {
            let mut down = [false; 3];
            down[slot(button)] = true;
            self.mouse.held = Some(Held::Program { pane: id, down });
            self.mouse.told = Some((id, cell_in(area, event.at)));
            self.report_mouse(id, area, MouseKind::Press(button), event.at, mods);
            return;
        }
        match button {
            MouseButton::Left => self.start_marking(id, area, event, mods),
            MouseButton::Middle if self.mouse.settings.middle_click_paste => self.paste(),
            MouseButton::Middle => {}
            MouseButton::Right => self.right_clicked(),
        }
    }

    /// Whether what `mods` are held with is told to the program of the pane
    /// `id`: it has a shell to tell, and it asked for the mouse.
    fn program_has_mouse(&self, id: PaneId, mods: Mods) -> bool {
        self.panes
            .get(id)
            .is_some_and(|pane| pane.takes_text() && owns(pane.terminal().mouse_reporting(), mods))
    }

    /// A press of the left button in the pane `id` that is FerTerm's.
    fn start_marking(&mut self, id: PaneId, area: Area, event: Event, mods: Mods) {
        let Some(pane) = self.panes.get(id) else {
            return;
        };
        let terminal = pane.terminal();
        let point = point_at(terminal, area, event.at);
        // An address that Ctrl is held on is opened when the button comes
        // up, and marks nothing.
        if mods.contains(Mods::CTRL)
            && let Some(address) = hints::address_at(terminal, point)
        {
            self.mouse.held = Some(Held::Link { pane: id, address });
            return;
        }
        let mouse = &mut self.mouse;
        let extended = mods.contains(Mods::SHIFT)
            && mouse
                .marked
                .as_mut()
                .is_some_and(|(marked, marking)| *marked == id && marking.extend(point, terminal));
        if !extended {
            let unit = Unit::of_clicks(event.clicks);
            let marking = Marking::press(point, unit, &mouse.settings.word_separators, terminal);
            mouse.marked = Some((id, marking));
        }
        mouse.held = Some(Held::Marking {
            pane: id,
            at: event.at,
            tick: None,
        });
        // There is one selection at a time.
        if let Some(normal) = &mut self.normal {
            normal.deselect();
        }
        self.overlay_stale = true;
        self.titles_stale = true;
    }

    /// A press of the right button in a pane that is FerTerm's.
    fn right_clicked(&mut self) {
        match self.mouse.settings.right_click {
            RightClick::Off => {}
            RightClick::Paste => self.paste(),
            RightClick::Clipboard => {
                if self.copy_selection() {
                    self.drop_selections();
                } else {
                    self.paste();
                }
            }
        }
    }

    fn mouse_moved(&mut self, at: Place, mods: Mods) {
        let now = Instant::now();
        match &mut self.mouse.held {
            Some(Held::Marking { pane, .. }) => {
                let pane = *pane;
                self.drag_marking(pane, at, now);
            }
            Some(Held::Program { pane, down }) => {
                let (pane, held) = (*pane, first_down(down));
                self.drag_to_program(pane, held, at, mods);
            }
            Some(Held::Separator { area }) => {
                let area = *area;
                let to = self.grid_cell(at);
                let moved = self.drag_separator(area, to);
                self.mouse.held = Some(Held::Separator { area: moved });
            }
            Some(Held::Link { .. }) => {}
            None => self.hover(at, mods),
        }
    }

    /// The pointer came to `at` with the left button down, marking text in
    /// the pane `id`. Text is marked as far as the pointer goes in the pane,
    /// and above or below it as far as its first or last row; the view
    /// scrolls by itself as long as the pointer is held there.
    fn drag_marking(&mut self, id: PaneId, at: Place, now: Instant) {
        let Some(area) = self.area_of(id) else {
            return;
        };
        let beyond = rows_outside(area, at.row);
        let Some(pane) = self.panes.get(id) else {
            return;
        };
        let terminal = pane.terminal();
        let point = point_at(terminal, area, at);
        if let Some((marked, marking)) = &mut self.mouse.marked
            && *marked == id
        {
            marking.drag(point, terminal);
        }
        if let Some(Held::Marking {
            at: held_at, tick, ..
        }) = &mut self.mouse.held
        {
            *held_at = at;
            *tick = if beyond == 0 {
                None
            } else {
                tick.or(Some(now + AUTOSCROLL_STEP))
            };
        }
        self.overlay_stale = true;
    }

    /// Scrolls the view by itself once it is time to, while text is marked
    /// and the pointer is held above or below its pane, and marks what comes
    /// into view. Does nothing otherwise. Ask when with [`Session::due`].
    pub fn mouse_tick(&mut self, now: Instant) {
        let Some(Held::Marking {
            pane,
            at,
            tick: Some(due),
        }) = &self.mouse.held
        else {
            return;
        };
        if now < *due {
            return;
        }
        let (id, at) = (*pane, *at);
        // A pane that is gone, or a pointer that is back in it, as a window
        // that changed size can make it, leaves nothing to scroll for. What
        // is due must not stay so, or the event loop would wake for it again
        // and again.
        let beyond = self
            .area_of(id)
            .map_or(0, |area| rows_outside(area, at.row));
        if beyond == 0 {
            if let Some(Held::Marking { tick, .. }) = &mut self.mouse.held {
                *tick = None;
            }
            return;
        }
        // The pointer is past the first row, and the text that is there
        // comes into view: older text above, newer text below.
        let speed = (1 + (beyond.abs() - 1) / 2).min(AUTOSCROLL_MOST);
        self.scroll_pane(id, if beyond < 0 { speed } else { -speed });
        self.drag_marking(id, at, now);
        if let Some(Held::Marking { tick, .. }) = &mut self.mouse.held {
            *tick = Some(now + AUTOSCROLL_STEP);
        }
    }

    /// The pointer came to `at` with the button that a program was told of
    /// held down in the pane `id`.
    fn drag_to_program(&mut self, id: PaneId, held: Option<MouseButton>, at: Place, mods: Mods) {
        let Some(area) = self.area_of(id) else {
            return;
        };
        let cell = cell_in(area, at);
        if self.mouse.told == Some((id, cell)) {
            return;
        }
        self.mouse.told = Some((id, cell));
        let Some(pane) = self.panes.get(id) else {
            return;
        };
        if reports_motion(pane.terminal().mouse_reporting(), held) {
            self.report_mouse(id, area, MouseKind::Motion(held), at, mods);
        }
    }

    /// The pointer came to `at` with no button down: a program in the pane
    /// there that asked for all motion is told, once for each cell.
    fn hover(&mut self, at: Place, mods: Mods) {
        let Spot::Pane(id, area) = self.spot_at(at) else {
            self.mouse.told = None;
            return;
        };
        let wanted = self.program_has_mouse(id, mods)
            && self
                .panes
                .get(id)
                .is_some_and(|pane| reports_motion(pane.terminal().mouse_reporting(), None));
        let cell = cell_in(area, at);
        if wanted && self.mouse.told != Some((id, cell)) {
            self.mouse.told = Some((id, cell));
            self.report_mouse(id, area, MouseKind::Motion(None), at, mods);
        }
    }

    fn mouse_released(&mut self, button: MouseButton, event: Event, mods: Mods) {
        match self.mouse.held.take() {
            Some(Held::Program { pane, mut down }) => {
                if down[slot(button)] {
                    down[slot(button)] = false;
                    if let Some(area) = self.area_of(pane) {
                        let kind = MouseKind::Release(button);
                        self.report_mouse(pane, area, kind, event.at, mods);
                    }
                }
                if down.contains(&true) {
                    self.mouse.held = Some(Held::Program { pane, down });
                }
            }
            Some(Held::Marking { pane, .. }) if button == MouseButton::Left => {
                self.finish_marking(pane);
            }
            Some(Held::Link { pane, address }) if button == MouseButton::Left => {
                self.open_link(pane, &address, event.at);
            }
            Some(Held::Separator { .. }) if button == MouseButton::Left => {}
            // Another button than the one that went down.
            held => self.mouse.held = held,
        }
    }

    /// The left button came up after marking text in the pane `id`. What was
    /// no more than a click marks nothing, and is dropped, together with
    /// what was marked before it. What is marked is copied if the settings
    /// ask for that.
    fn finish_marking(&mut self, id: PaneId) {
        let Some(pane) = self.panes.get(id) else {
            return;
        };
        let nothing = self
            .mouse
            .marked
            .as_ref()
            .is_none_or(|(_, marking)| marking.span(pane.terminal()).is_none());
        if nothing {
            self.drop_marked();
            self.titles_stale = true;
        } else if self.mouse.settings.copy_on_select {
            self.copy_marked();
        }
    }

    /// The left button came up after a press on `address` with Ctrl held:
    /// opens it, if the pointer is still on it.
    fn open_link(&mut self, id: PaneId, address: &Address, at: Place) {
        let Some(area) = self.area_of(id) else {
            return;
        };
        let Some(pane) = self.panes.get(id) else {
            return;
        };
        let terminal = pane.terminal();
        let now = hints::address_at(terminal, point_at(terminal, area, at));
        if now.as_ref() != Some(address) {
            return;
        }
        if let Err(error) = open::url(&address.target) {
            let said = format!("Cannot open {}: {error}", address.target);
            eprintln!("ferterm: {said}");
            self.notify(vec![said]);
        }
    }

    /// Puts the text that the mouse marked on the clipboard. Returns `None`
    /// where nothing is marked, or no text is, and otherwise whether it is on
    /// the clipboard now: it is not if that cannot be written, which is
    /// noted on stderr.
    pub(super) fn copy_marked(&mut self) -> Option<bool> {
        let (id, marking) = self.mouse.marked.as_mut()?;
        let terminal = self.panes.get(*id)?.terminal();
        if !marking.anchor(terminal) {
            return None;
        }
        let text = marking.text(terminal).filter(|text| !text.is_empty())?;
        match clipboard::set_text(&text) {
            Ok(()) => Some(true),
            Err(error) => {
                eprintln!("ferterm: cannot copy to the clipboard: {error}");
                Some(false)
            }
        }
    }

    /// Drops what the mouse marked, and what it is marking.
    pub(super) fn drop_marked(&mut self) {
        if self.mouse.marked.take().is_some() {
            self.overlay_stale = true;
        }
        if matches!(self.mouse.held, Some(Held::Marking { .. })) {
            self.mouse.held = None;
        }
    }

    /// Drops every selection, what the mouse marked and that of visual mode,
    /// as yanking it does.
    fn drop_selections(&mut self) {
        self.browse(|normal, _| normal.deselect());
        self.drop_marked();
        self.titles_stale = true;
    }

    /// Takes a turn of the wheel of `notches`, positive away from the user,
    /// which is up, with the pointer at `at`. The pane under the pointer is
    /// the one it turns, whether it has the keyboard or not.
    ///
    /// For a program that asked for the mouse it is a report, one for each
    /// notch. For a program on the alternate screen that did not, it is
    /// the arrow keys, up or down, three to a notch, as the program asks
    /// for them to be written. For anything else it scrolls the scrollback,
    /// three lines to a notch, or a page with Shift held. Part of a notch
    /// counts when the rest of it follows: what a touchpad gives.
    pub fn wheel(&mut self, at: Place, notches: f64, mods: Mods) {
        if self.modal.is_some() {
            return;
        }
        let Spot::Pane(id, area) = self.spot_at(at) else {
            return;
        };
        if self.mouse.wheel_pane != Some(id) {
            self.mouse.wheel.reset();
            self.mouse.wheel_pane = Some(id);
        }
        let Some(pane) = self.panes.get(id) else {
            return;
        };
        let terminal = pane.terminal();
        let rows = terminal.size().rows;
        let use_of = if pane.takes_text() {
            let (alternate, scrolling) =
                (terminal.is_alternate_screen(), terminal.alternate_scroll());
            wheel_use(terminal.mouse_reporting(), mods, alternate, scrolling)
        } else {
            WheelUse::Scrollback
        };
        match use_of {
            WheelUse::Report => {
                let steps = self.mouse.wheel.turn(notches, 1);
                let kind = if steps > 0 {
                    MouseKind::WheelUp
                } else {
                    MouseKind::WheelDown
                };
                for _ in 0..steps.unsigned_abs().min(MOST_STEPS) {
                    self.report_mouse(id, area, kind, at, mods);
                }
            }
            WheelUse::Arrows => {
                let steps = self.mouse.wheel.turn(notches, LINES_PER_NOTCH);
                let key = if steps > 0 { Key::Up } else { Key::Down };
                let arrow = terminal.encode_key(key, Mods::empty());
                let bytes = arrow.repeat(steps.unsigned_abs().min(MOST_STEPS) as usize);
                self.report(id, &bytes);
            }
            WheelUse::Scrollback => {
                let per_notch = if mods.contains(Mods::SHIFT) {
                    Scroll::Up.lines(ScrollAmount::Page, rows).unsigned_abs()
                } else {
                    LINES_PER_NOTCH
                };
                let lines = self.mouse.wheel.turn(notches, per_notch);
                if lines != 0 {
                    self.scroll_pane(id, lines);
                }
            }
        }
    }

    /// Scrolls the view of the pane `id` by `lines`, positive towards older
    /// output. In normal mode the cursor goes along, as it does for the
    /// commands that scroll.
    fn scroll_pane(&mut self, id: PaneId, lines: i32) {
        let focused = self.tabs.focused() == Some(id);
        let Some(pane) = self.panes.get_mut(id) else {
            return;
        };
        match &mut self.normal {
            Some(normal) if focused => {
                let direction = if lines > 0 { Scroll::Up } else { Scroll::Down };
                for _ in 0..lines.unsigned_abs().min(MOST_STEPS) {
                    let moved = normal.scroll(direction, ScrollAmount::Line, pane.terminal());
                    if moved == 0 {
                        break;
                    }
                    pane.scroll(moved);
                }
            }
            _ => pane.scroll(lines),
        }
        // What is marked, and the cursor, are somewhere else on the screen.
        self.overlay_stale = true;
    }

    /// The shape that the pointer should have over the panes at `at`, with
    /// the modifier keys held.
    ///
    /// Text is I-beam; a program's own is the plain arrow; an address that
    /// Ctrl is held on is a hand; a line between panes is the arrow that
    /// says which way it moves. While a button has hold of something, the
    /// shape stays with that.
    pub fn pointer_shape(&mut self, at: Place, mods: Mods) -> PointerShape {
        match &self.mouse.held {
            Some(Held::Separator { area }) => return resize_of(*area),
            Some(Held::Marking { .. }) => return PointerShape::Text,
            Some(Held::Link { .. }) => return PointerShape::Link,
            Some(Held::Program { .. }) => return PointerShape::Arrow,
            None => {}
        }
        if self.modal.is_some() {
            return PointerShape::Arrow;
        }
        match self.spot_at(at) {
            Spot::Line(area) => resize_of(area),
            Spot::Nowhere => PointerShape::Arrow,
            Spot::Pane(id, area) => {
                let page = self.panes.get(id).is_some_and(Pane::is_page);
                if page || self.program_has_mouse(id, mods) {
                    return PointerShape::Arrow;
                }
                let over_address = mods.contains(Mods::CTRL)
                    && self.panes.get(id).is_some_and(|pane| {
                        let terminal = pane.terminal();
                        hints::address_at(terminal, point_at(terminal, area, at)).is_some()
                    });
                if over_address {
                    PointerShape::Link
                } else {
                    PointerShape::Text
                }
            }
        }
    }

    /// When the session next has something to do for the mouse unasked:
    /// scroll the view while text is marked by a pointer that is held
    /// outside the pane. Asked as [`Session::due`] is.
    pub(super) fn mouse_due(&self) -> Option<Instant> {
        self.mouse.due()
    }

    /// What `at` is in the grid: the cell of a pane, a line between panes,
    /// or nothing. A place that is not on the grid is where the nearest cell
    /// of it is, so that a pane reaches to the edge of the window.
    fn spot_at(&mut self, at: Place) -> Spot {
        let (col, row) = self.grid_cell(at);
        for (pane, area) in self.panes.shown_mut() {
            if holds(area, col, row) {
                return Spot::Pane(pane.id(), area);
            }
        }
        match self.separators.iter().find(|line| holds(**line, col, row)) {
            Some(&line) => Spot::Line(line),
            None => Spot::Nowhere,
        }
    }

    /// The cell of the grid that is `at`, or the nearest.
    fn grid_cell(&self, at: Place) -> (u16, u16) {
        let along = |value: i32, cells: u16| {
            let last = i32::from(cells.saturating_sub(1));
            value.clamp(0, last) as u16
        };
        let grid = self.shared_grid();
        (along(at.col, grid.cols), along(at.row, grid.rows))
    }

    /// The cells that the pane `id` takes, if it is on show.
    fn area_of(&mut self, id: PaneId) -> Option<Area> {
        let mut shown = self.panes.shown_mut();
        shown
            .find(|(pane, _)| pane.id() == id)
            .map(|(_, area)| area)
    }

    /// Tells the program in the pane `id`, whose cells are `area`, what the
    /// mouse did, if it asked to be told of that. A pointer outside the pane
    /// is at the nearest cell of it.
    fn report_mouse(&mut self, id: PaneId, area: Area, kind: MouseKind, at: Place, mods: Mods) {
        let Some(pane) = self.panes.get(id) else {
            return;
        };
        let (col, row) = cell_in(area, at);
        let bytes = pane.terminal().encode_mouse(MouseEvent {
            kind,
            col,
            row,
            mods,
        });
        self.report(id, &bytes);
    }

    /// Sends `bytes`, which tell of the mouse or of the focus, to the shell
    /// of the pane `id`.
    fn report(&mut self, id: PaneId, bytes: &[u8]) {
        if bytes.is_empty() {
            return;
        }
        #[cfg(test)]
        self.mouse.sent.push((id, bytes.to_vec()));
        if let Some(pane) = self.panes.get_mut(id) {
            pane.send_report(bytes);
        }
    }
}

/// Whether the cell at (`col`, `row`) is one of `area`.
fn holds(area: Area, col: u16, row: u16) -> bool {
    let within = |at: u16, first: u16, count: u16| at >= first && at - first < count;
    within(col, area.col, area.cols) && within(row, area.row, area.rows)
}

/// The cell of `area` that `at` is in, as (column, row) of the pane, which
/// is the nearest cell of it where the place is outside.
fn cell_in(area: Area, at: Place) -> (u16, u16) {
    let along = |value: i32, first: u16, count: u16| {
        let last = i32::from(count.saturating_sub(1));
        (value - i32::from(first)).clamp(0, last) as u16
    };
    (
        along(at.col, area.col, area.cols),
        along(at.row, area.row, area.rows),
    )
}

/// The point of the terminal that is shown in the cell of the pane `area`
/// that `at` is in, or is nearest to.
fn point_at(terminal: &Terminal, area: Area, at: Place) -> Point {
    let (col, row) = cell_in(area, at);
    View::of(terminal).point(col, row)
}

/// How many rows `row` is above the first row of `area`, as a negative
/// number, or below its last, as a positive one. Zero within it.
fn rows_outside(area: Area, row: i32) -> i32 {
    let (first, after) = (
        i32::from(area.row),
        i32::from(area.row) + i32::from(area.rows),
    );
    if row < first {
        row - first
    } else if row >= after {
        row - after + 1
    } else {
        0
    }
}

/// How the pointer looks over the line `area`, which a drag moves across the
/// panes it is between.
fn resize_of(area: Area) -> PointerShape {
    if area.cols == 1 {
        PointerShape::ResizeAcross
    } else {
        PointerShape::ResizeDown
    }
}

/// Where a button is in the lists of those that are down: left, middle,
/// right.
fn slot(button: MouseButton) -> usize {
    match button {
        MouseButton::Left => 0,
        MouseButton::Middle => 1,
        MouseButton::Right => 2,
    }
}

/// The button of those that are `down` that is first in the list.
fn first_down(down: &[bool; 3]) -> Option<MouseButton> {
    [MouseButton::Left, MouseButton::Middle, MouseButton::Right]
        .into_iter()
        .find(|&button| down[slot(button)])
}
