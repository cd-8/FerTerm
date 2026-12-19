//! The picture of the window, kept from one frame to the next: the strip
//! along its top, and wherever else its tab bar is, and the panes beside
//! it.
//!
//! A [`Frame`] knows what the picture shows and paints it, but has no pixels
//! of its own: it is lent them for the length of a draw, as [`Pixels`], by
//! whatever puts the picture on the screen. So the picture is in memory
//! once. The lender says whether the pixels still hold what the frame's last
//! draw left in them. If they do, bringing the picture up to date means
//! repainting only what changed: the strip when it looks different, and of
//! each pane the rows its terminal reports and those where the pane does not
//! look as it was drawn before. If they do not, all of it is painted. Either
//! way the draw says which pixels it painted, and those are the ones to put
//! on the screen. Nothing here knows about a window.
//!
//! Where the strip ends, where the cells are and where the lines between
//! panes run is the knowledge of `layout`, which everything that paints or
//! tells a place apart asks. What the pixels show of one pane, and so what a
//! change to it repaints, is that of `shown`, and which pixels a draw
//! painted is noted in `painted`.

mod layout;
mod marks;
mod painted;
mod patches;
mod restyle;
mod shown;

use std::io;
use std::mem;
use std::ops::RangeInclusive;

use ferterm_core::{CursorShape, Size, Terminal};

use self::layout::Layout;
pub use self::layout::{Edge, Rect, Target};
use self::painted::Painted;
pub use self::patches::Patches;
use self::shown::{Painter, Scratch, Shown};
use super::area::Area;
use super::pane::PaneId;
use super::strip::{Button, Look, Position, Strip, TabLook};
pub use crate::render::HighlightKind;
use crate::render::{Canvas, Fonts, Renderer, Scene, Sky, Theme};

/// One pane as the picture should show it, apart from what is in its
/// terminal.
///
/// A draw takes the panes of one tab, each with its terminal. Asking whether
/// a draw is due takes the same panes without. Their areas must not overlap.
#[derive(Clone, Copy, Debug)]
pub struct PaneView<'a> {
    /// Names the pane from one draw to the next: what the picture shows of
    /// it is remembered by this, so no two panes of a draw have the same.
    pub id: PaneId,
    /// The cells the pane takes, within the grid of the picture. The
    /// terminal is shown from the top-left cell of the area: one larger than
    /// the area is cut off at its right and its bottom, and one smaller
    /// leaves the rest of the area blank.
    pub area: Area,
    /// What is shown over the terminal. Its positions are cells of this
    /// pane, from the pane's own top-left cell, and its prompt and its
    /// notice take the pane's bottom rows.
    pub overlay: &'a Overlay,
    /// The keyboard is in this pane. Its cursor is drawn as the shell asks
    /// and that of any other pane as an outline, and the lines between the
    /// panes are in the theme's accent where they run along this one.
    pub focused: bool,
    /// What is typed goes to this pane along with the others that have this
    /// set: it is set apart as the focused pane is, by the lines between the
    /// panes where they run along it, and by a line in the space around
    /// the grid along the sides where it reaches the edge of the grid. Its
    /// cursor is that of a pane the keyboard is not in, unless `focused`.
    pub broadcast: bool,
    /// This pane has all the cells of its tab, the others being out of
    /// sight: a line is drawn round the grid in the theme's accent, as it is
    /// along the sides of a pane that `broadcast` sets apart, which here
    /// is all four.
    pub zoomed: bool,
    /// The colours the pane is drawn in where they are not the window's: its
    /// cells, the blank space of its area and the cursor and the highlights
    /// over them. The strip, the lines between the panes and the space round
    /// the grid stay in the colours of the window. `None` draws the pane in
    /// those.
    pub theme: Option<&'a Theme>,
    /// How the cursor of the pane's shell is drawn besides what the shell
    /// asks for. Only the pane that the keyboard is in has it set: the
    /// cursor of every other pane is an outline.
    pub cursor: CursorLook,
    /// The pane flashes: the background of all of its cells is moved
    /// toward the colour of the text, as the pane's bell is told.
    pub flash: bool,
}

/// How the cursor of a shell is drawn in the pane that the keyboard is in,
/// where that is not as its terminal says. The default is as the terminal
/// says.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CursorLook {
    /// The shape to draw in place of the one the terminal has, if any.
    pub shape: Option<CursorShape>,
    /// The cursor is not drawn at all, as it is in the dark half of a
    /// blink.
    pub hidden: bool,
}

/// What is shown over a terminal's own picture. Positions are viewport
/// cells: column and row, both from 0 at the top left. They need not be
/// cells that are shown: whatever lies outside the pane is left out.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Overlay {
    /// Where a block cursor is drawn, as (column, row), over whatever is
    /// there and over all of a double-width character. The shell's cursor is
    /// then not drawn, wherever it is. `None` draws the shell's cursor as
    /// usual.
    pub cursor: Option<(u16, u16)>,
    /// Runs of cells drawn highlighted, in any order. Where runs overlap,
    /// the strongest kind is the one shown, in the order `HighlightKind`
    /// lists them: a row of a list before a label, a label before what it
    /// is on, and that before `CurrentMatch`, `Match` and `Selection`.
    pub highlights: Vec<Highlight>,
    /// Cells shown in place of the terminal's own, wherever on its rows:
    /// the keys of a label, the rows of a list. They are cells like the
    /// terminal's to everything else here. A highlight on one sets it
    /// apart, which is how a patch comes to look like a label or like part
    /// of a list, and the cursor is drawn over it.
    pub patches: Patches,
    /// A line of text shown on the bottom row in place of the terminal's:
    /// the search prompt. It is in the theme's plain colours, without a
    /// highlight or a patch, and a cursor follows its last character, which
    /// is the only cursor drawn for as long as there is a prompt. Text too
    /// long for the row loses its start, and control characters in it are
    /// left out.
    pub prompt: Option<String>,
    /// Lines of text shown on the bottom rows in place of the terminal's,
    /// one to a row: a notice to the user. The last line is on the bottom
    /// row, or on the row above the prompt when there is one, and of more
    /// lines than the pane has rows for, the first ones are left out.
    ///
    /// The rows of a notice are drawn in the theme's plain colours the
    /// other way round, from edge to edge of the pane, and show nothing
    /// else: no highlight, no patch and no cursor. A line too long for its
    /// row is cut off, with an ellipsis for what is missing, and control
    /// characters in it are left out.
    pub notice: Vec<String>,
}

/// A run of cells on one row that is drawn highlighted: every cell keeps its
/// character and takes the colours the theme has for `kind`.
///
/// A double-width character is highlighted whole, also by a run that has only
/// one of its two cells.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Highlight {
    pub row: u16,
    /// The first column and the last.
    pub cols: RangeInclusive<u16>,
    pub kind: HighlightKind,
}

/// The memory a draw paints the picture in, lent to the frame for that draw
/// and no longer.
pub struct Pixels<'a> {
    /// One pixel of `0x00RRGGBB` for each of the picture, in rows from the
    /// top: [`Frame::width`] times [`Frame::height`] of them. Of a picture
    /// that does not fit, the rows that do are painted.
    pub memory: &'a mut [u32],
    /// The memory holds what the last draw of the same frame left in it,
    /// and nothing has written to it since. Then a draw paints only what
    /// has changed.
    ///
    /// Say false when in doubt: memory that is new, or was used for
    /// something else in between, or holds a picture older than the last.
    /// The draw then paints every pixel, which is always right.
    pub current: bool,
}

/// What a window shows, the strip and the panes of a tab, and the fonts
/// they are drawn in: everything of the picture but its pixels, which are
/// lent to each draw.
///
/// The strip is along the top, and its tab bar is there too, or along the
/// bottom, or down the left or the right side: see [`Position`]. The grid of
/// cells is between the parts of the strip, with a little space around it
/// that is the theme's background, as is whatever is left over at the right
/// and at the bottom where no further cell fits. The panes share the grid:
/// each has an area of it.
///
/// A theme with a sun has a sky painted for its background, and its strip
/// is a panel over that sky: the sky is painted when the frame is first
/// drawn at a size, a scale and in a theme, and kept for the draws after.
///
/// The setters do nothing when given what the frame already has.
pub struct Frame {
    /// Draws the terminals' text, and holds the theme.
    renderer: Renderer,
    /// The fonts of that text, for a renderer of another size.
    fonts: Fonts,
    strip: Strip,
    /// Where the strip and the cells are in a picture of this size.
    layout: Layout,
    /// The font size asked for, in pixels per em at 100% scale, and the
    /// scale of the display. Their product is what the terminals' text is
    /// drawn at.
    font_px: f32,
    scale: f64,
    /// The window is maximised, and so has no edges to resize it by.
    maximized: bool,
    /// The part of the width that the side panel takes, if there is one.
    panel: Option<f32>,
    /// The size of the picture, in pixels.
    width: u32,
    height: u32,
    /// Nothing that was painted can be kept, whatever the pixels of the
    /// next draw hold: there has been no draw yet, or the picture has had
    /// another size, scale or font since. That draw paints everything.
    stale: bool,
    /// What the pixels show of each pane that was in the last draw, in the
    /// order that draw was given them. A pane that is not in a draw is
    /// forgotten by it.
    panes: Vec<Shown>,
    /// The separators whose lines the pixels show, and the area of the pane
    /// along which those lines are drawn set apart: the one the keyboard
    /// was in.
    separators: Vec<Area>,
    focus: Option<Area>,
    /// The areas of the panes that the pixels show set apart as `broadcast`
    /// or `zoomed` do, and, as working memory, the same for the draw that is
    /// being made.
    flagged: Vec<Area>,
    flagging: Vec<Area>,
    /// Working memory of a draw.
    scratch: Scratch,
    /// Which pixels the last draw painted.
    painted: Painted,
    /// The sky of the theme, for a theme that has a sun, painted for the
    /// picture as it was last drawn. It is painted again when the picture
    /// has another size, scale or theme.
    sky: Option<Sky>,
}

impl Frame {
    /// A frame for a picture of no size yet, on a display of the given
    /// scale, where 1.0 is 100%. All of its text is drawn in `fonts` and
    /// everything in the colours of `theme`. Its terminals are drawn at
    /// `font_px` pixels per em at 100% scale, and so at more on a display
    /// of a larger scale. Give it a size with [`Frame::resize`].
    ///
    /// The fonts are read no more: every renderer the frame makes, for the
    /// terminals and for the strip at whatever size, shares their files.
    ///
    /// # Errors
    ///
    /// Fails if the regular face of the fonts cannot be drawn with.
    pub fn new(fonts: Fonts, font_px: f32, theme: Theme, scale: f64) -> io::Result<Frame> {
        let strip = Strip::new(scale, fonts.clone(), &theme)?;
        let renderer = renderer(&fonts, font_px, scale, theme)?;
        let layout = Layout::new(0, 0, scale, strip.metrics(), renderer.cell_size());
        Ok(Frame {
            renderer,
            fonts,
            strip,
            layout,
            font_px,
            scale,
            maximized: false,
            panel: None,
            width: 0,
            height: 0,
            stale: true,
            panes: Vec::new(),
            separators: Vec::new(),
            focus: None,
            flagged: Vec::new(),
            flagging: Vec::new(),
            scratch: Scratch::new(),
            painted: Painted::new(),
            sky: None,
        })
    }

    /// Changes the size of the terminals' text, in pixels per em at 100%
    /// scale, which changes the size of a cell and so [`Frame::grid_size`].
    /// The strip stays as it is. On an error the frame keeps drawing as
    /// before.
    pub fn set_font_px(&mut self, font_px: f32) -> io::Result<()> {
        if font_px == self.font_px {
            return Ok(());
        }
        // A renderer cannot be resized, so another is made.
        self.renderer = self.renderer_at(font_px, self.scale)?;
        self.font_px = font_px;
        self.lay_out();
        Ok(())
    }

    /// Changes the scale of the display the picture is for. Everything in
    /// it changes size with that, the strip and the space around the cells
    /// included, and so does [`Frame::grid_size`]. On an error the frame
    /// keeps drawing as before.
    pub fn set_scale(&mut self, scale: f64) -> io::Result<()> {
        if scale == self.scale {
            return Ok(());
        }
        // Both follow the scale or neither does.
        let renderer = self.renderer_at(self.font_px, scale)?;
        self.strip.set_scale(scale)?;
        self.renderer = renderer;
        self.scale = scale;
        self.lay_out();
        Ok(())
    }

    /// Changes the size of the picture, in pixels. Either may be zero. The
    /// next draw is to be lent pixels for a picture of this size, and
    /// paints all of them.
    pub fn resize(&mut self, width: u32, height: u32) {
        if (width, height) == (self.width, self.height) {
            return;
        }
        self.width = width;
        self.height = height;
        self.lay_out();
    }

    /// Tells the strip its tabs: what each shows, from the left, and which
    /// one is the active one, counted from 0.
    ///
    /// Pass all of them every time: the strip finds out by itself whether
    /// anything it shows is different, and is painted again only then.
    pub fn set_tabs<'a>(&mut self, looks: impl IntoIterator<Item = TabLook<'a>>, active: usize) {
        self.strip.set_tabs(looks, active);
    }

    /// Says whether the tab under the pointer has a button to close it.
    pub fn set_close_buttons(&mut self, shown: bool) {
        self.strip.set_close_buttons(shown);
    }

    /// Says which edge of the window the tab bar is along. The grid of
    /// cells changes with that, and so does [`Frame::grid_size`]. The next
    /// draw paints all of the picture.
    pub fn set_tab_position(&mut self, position: Position) {
        if position != self.strip.position() {
            self.strip.set_position(position);
            self.lay_out();
        }
    }

    /// Gives a side panel `share` of the width, right of the grid, or takes
    /// it away. [`Frame::grid_size`] changes with that. The frame paints the
    /// panel blank: what it shows is another window's, put at
    /// [`Frame::panel_window`].
    pub fn set_panel(&mut self, share: Option<f32>) {
        if share != self.panel {
            self.panel = share;
            self.lay_out();
        }
    }

    /// Moves the line of the side panel to `x`, in pixels from the left of
    /// the window, or as near to it as there is room for, and returns the
    /// share of the width that the panel has then. `None` without a panel.
    pub fn move_panel_line(&mut self, x: f64) -> Option<f32> {
        self.panel?;
        self.set_panel(Some(self.layout.panel_share_at(x)));
        // Not more than it was given: a line that is moved back from where
        // it stopped moves at once.
        let (line, _) = self.layout.panel();
        self.panel = Some(self.layout.panel_share_at(f64::from(line.left)));
        self.panel
    }

    /// How far from the left of the window the line of the side panel is, in
    /// pixels, if there is one.
    pub fn panel_line(&self) -> Option<i32> {
        self.panel.map(|_| self.layout.panel().0.left)
    }

    /// Where the window goes that the side panel shows, if there is one.
    pub fn panel_window(&self) -> Option<Rect> {
        self.panel.map(|_| self.layout.panel_window(self.maximized))
    }

    /// Tells the strip the title of the window, which it shows in the slim
    /// bar along the top where the tab bar is not along the top.
    pub fn set_window_title(&mut self, title: &str) {
        self.strip.set_window_title(title);
    }

    /// How far along the tab at `index` the pixel at (x, y) is, as a part
    /// of its length from 0 at its first edge to 1 at its last one: left to
    /// right where the tabs are in a bar, top to bottom where they are in a
    /// list. `None` for a tab that is not there or has no length. The pixel
    /// may be outside the tab.
    pub fn across_tab(&self, index: usize, x: f64, y: f64) -> Option<f64> {
        self.strip.across_tab(index, x, y)
    }

    /// How far the point (x, y) of the picture is from the part of the
    /// strip that holds the tabs: nothing for a point on it. The point may
    /// be outside the picture.
    pub fn distance_to_tabs(&self, x: f64, y: f64) -> f64 {
        self.strip.distance_to_tabs(x, y)
    }

    /// The place in the row of tabs that a tab put down at (x, y) would be
    /// given, if that point is on the strip: see [`Strip::slot_at`].
    pub fn tab_slot_at(&self, x: f64, y: f64) -> Option<usize> {
        self.strip.slot_at(x, y)
    }

    /// How many tabs the strip shows.
    pub fn tab_count(&self) -> usize {
        self.strip.tab_count()
    }

    /// Says which button of the strip the pointer has hold of and how, or
    /// `None` for none of them. That button is drawn set apart.
    pub fn mark_button(&mut self, button: Option<(Button, Look)>) {
        self.strip.mark(button);
    }

    /// Says whether the window is maximised. Its maximise button then shows
    /// that it would put the window back, and [`Frame::target_at`] finds no
    /// edges to resize the window by.
    pub fn set_maximized(&mut self, maximized: bool) {
        self.maximized = maximized;
        self.strip.set_maximized(maximized);
    }

    /// True when a draw of `panes` and `separators` is due whether or not a
    /// terminal changed: the frame is new, its size, scale or font changed
    /// since it was drawn, the strip looks different, the separators are not
    /// those last drawn, or the panes are not, each with the area, the
    /// overlay and the focus it had then.
    ///
    /// This is cheap enough to ask after every event: it compares what it is
    /// given with what was drawn and stops at the first difference. Give it
    /// the panes in the order the draws get them, which saves it looking
    /// for each.
    pub fn is_stale<'a>(
        &self,
        panes: impl IntoIterator<Item = PaneView<'a>>,
        separators: &[Area],
    ) -> bool {
        if self.stale || self.strip.is_stale() || separators != self.separators {
            return true;
        }
        let mut count = 0;
        for view in panes {
            let in_place = self.panes.get(count).filter(|shown| shown.id() == view.id);
            let anywhere = || self.panes.iter().find(|shown| shown.id() == view.id);
            let shown = in_place.or_else(anywhere);
            if shown.is_none_or(|shown| shown.is_stale(&view)) {
                return true;
            }
            count += 1;
        }
        // Fewer than were drawn means that one of those is gone.
        count != self.panes.len()
    }

    /// How many whole cells fit in the picture below the strip, with the
    /// space around them: the size of the area the panes share. At least one
    /// cell each way, even when not one fits.
    pub fn grid_size(&self) -> Size {
        self.layout.grid_size()
    }

    /// What [`Frame::grid_size`] is without a side panel, and with one that
    /// has `share` of the width, whichever there is now.
    pub fn grid_sizes(&self, share: f32) -> (Size, Size) {
        let without = self.layout.without_panel();
        (without.grid_size(), without.with_panel(share).grid_size())
    }

    /// The width and height in pixels of the smallest picture that holds
    /// `grid` cells along with the strip and the space around the cells.
    pub fn size_of(&self, grid: Size) -> (u32, u32) {
        self.layout.size_for(grid)
    }

    /// What the place at (x, y) of the picture is for: an edge of the
    /// window, a part of the strip, a pane, or what is between the panes.
    /// `None` for a place outside the picture.
    ///
    /// The strip is asked as it has been set, with its title or its tabs,
    /// whether or not that has been drawn yet. The panes are those of the
    /// last draw, where it put them: what is pointed at is the picture.
    pub fn target_at(&self, x: f64, y: f64) -> Option<Target> {
        let strip = |x, y| self.strip.part_at(x, y);
        let panes = self.panes.iter().map(|shown| (shown.id(), shown.area()));
        self.layout.target_at(x, y, self.maximized, strip, panes)
    }

    /// The cell of the grid that the pixel at (x, y) of the picture is in,
    /// as (column, row), which is a cell below 0 or past the last for a
    /// pixel that is beyond the grid: see [`Layout::cell_at`].
    pub fn cell_at(&self, x: f64, y: f64) -> (i32, i32) {
        self.layout.cell_at(x, y)
    }

    /// The width and height in pixels of one cell.
    pub fn cell_size(&self) -> (u32, u32) {
        self.layout.cell_size()
    }

    /// Brings the picture in `pixels` up to date with the strip as it has
    /// been set, with `panes`, those of the tab that is shown, each with its
    /// terminal, whose damage is taken, and with the `separators` between
    /// them.
    ///
    /// Returns the pixels it painted, as rectangles within the picture,
    /// none of them empty. No pixel outside them was touched, so they are
    /// all that is left to put on the screen, and there are none when
    /// nothing has changed. A few pixels that were not painted may be
    /// among them, where that keeps the rectangles few.
    ///
    /// Only what changed is repainted, as long as the pixels are still
    /// those of the draw before ([`Pixels::current`]). The strip is, when
    /// its title, its marked button or the maximised state is not what was
    /// drawn before, and then nothing below it is for that. Of a pane, the
    /// rows are that its terminal reports and those where its overlay or
    /// its focus differ from the draw before: a notice that comes or goes
    /// repaints the rows it takes and no others. The frame remembers what it
    /// drew of each pane by the pane's id, so pass all of every pane's look
    /// every time, never what changed in it, and always the same terminal
    /// for the same id: the damage of one says nothing about what the
    /// picture shows of another.
    ///
    /// A pane that was not in the draw before, or had another area in it, is
    /// painted whole, and so is one whose terminal has another size. What a
    /// pane that is gone or has moved leaves uncovered becomes background.
    /// If the picture is new, has been resized or has a new scale or font,
    /// or the pixels are not those of the draw before, all of it is
    /// painted.
    ///
    /// Each pane is painted in its own area and nowhere else, and only as
    /// far as that area is on the grid: see [`PaneView::area`].
    ///
    /// A separator is an area one cell thick that no pane has. A thin line
    /// is drawn through the middle of it, down it if it is one column wide
    /// and along it otherwise, and lines that meet are joined. The parts of
    /// the lines that run along the pane with the keyboard are drawn in the
    /// theme's accent, and along the panes that are `broadcast` or `zoomed`
    /// too, where they also get a line in the space around the grid along
    /// each side that reaches its edge. The lines are painted again when the
    /// separators are not those of the draw before, the keyboard is in a
    /// pane somewhere else, or the panes set apart are not those of the
    /// draw before, and not otherwise.
    pub fn draw<'a>(
        &mut self,
        pixels: Pixels<'_>,
        panes: impl IntoIterator<Item = (PaneView<'a>, &'a mut Terminal)>,
        separators: &[Area],
    ) -> &[Rect] {
        let Pixels { memory, current } = pixels;
        let (width, height) = (self.width, self.height);
        // Nothing can be kept of pixels that are not the picture as it was
        // last painted, any more than of a picture that has to change all
        // over.
        let all = self.stale || !current;
        self.painted.start(width, height);
        if self.stale {
            self.paint_sky();
        }
        let sky = self.sky.as_ref();

        if all || self.strip.is_stale() {
            // The strip paints its own parts of the picture and no other,
            // which is all that it notes as painted.
            let mut canvas = Canvas::with_sky(memory, width, height, sky);
            self.strip.draw(&mut canvas);
            for region in self.strip.regions().into_iter().flatten() {
                self.painted.add(region);
            }
        }

        let theme = self.renderer.theme();
        let (background, plain, accent) = (theme.background, theme.separator, theme.accent);
        let layout = self.layout;
        let mut canvas = Canvas::with_sky(memory, width, height, sky);
        let mut painter = Painter {
            renderer: &mut self.renderer,
            canvas: &mut canvas,
            layout: &layout,
            scratch: &mut self.scratch,
            painted: &mut self.painted,
        };
        if all {
            painter.fill(layout.body(), background);
            if self.panel.is_some() {
                let (line, inside) = layout.panel();
                painter.fill(inside, background);
                painter.fill(line, plain);
            }
            // Nothing of any pane or line is in the pixels now.
            self.panes.clear();
            self.separators.clear();
            self.focus = None;
            self.flagged.clear();
        }
        // Lines that are no longer wanted go first of all. A pane that takes
        // their place is painted after, and nothing else would rid the
        // space around the grid of them.
        let lines_moved = separators != self.separators;
        if lines_moved {
            for &old in &self.separators {
                painter.fill(layout.line(old, &self.separators), background);
            }
        }

        // The panes this draw has come to are the first `count` of the list,
        // in its order. What is behind them is left from the draw before.
        let (mut count, mut rearranged, mut focus) = (0, lines_moved, None);
        self.flagging.clear();
        for (view, terminal) in panes {
            let mut left = count..self.panes.len();
            match left.find(|&index| self.panes[index].id() == view.id) {
                Some(index) => self.panes.swap(count, index),
                None => {
                    self.panes.push(Shown::new(view.id));
                    let last = self.panes.len() - 1;
                    self.panes.swap(count, last);
                }
            }
            rearranged |= self.panes[count].draw(&view, terminal, &mut painter);
            if view.focused {
                focus = Some(view.area);
            }
            if view.broadcast || view.zoomed {
                self.flagging.push(view.area);
            }
            count += 1;
        }
        // A pane that was not in this draw is no longer shown, and what the
        // pixels had of it is not worth remembering.
        rearranged |= count < self.panes.len();
        self.panes.truncate(count);

        // Where a pane was and neither a pane nor a separator is now, its
        // picture is still there. Not where everything was just painted.
        if rearranged && !all {
            let areas = self.panes.iter().map(Shown::area);
            let areas = areas.chain(separators.iter().copied());
            layout.gaps(areas, |gap| painter.fill(gap, background));
        }
        if lines_moved {
            // The cells of a separator may have been a pane's until now.
            for &separator in separators {
                let cells = layout.cells(layout.on_grid(separator));
                painter.fill(cells, background);
            }
            self.separators.clear();
            self.separators.extend_from_slice(separators);
        }
        if lines_moved || focus != self.focus || self.flagging != self.flagged {
            // The lines round the grid of a draw before go first, which
            // leaves the space around the grid as it was. Then all of every
            // line, and over that the parts along the panes that are set
            // apart: those of a draw before are painted over.
            for &old in &self.flagged {
                layout.rim(old, |part| painter.fill(part, background));
            }
            for &separator in separators {
                painter.fill(layout.line(separator, separators), plain);
            }
            let set_apart = focus.into_iter().chain(self.flagging.iter().copied());
            for pane in set_apart {
                let along = |&separator| layout.line_along(separator, separators, pane);
                for part in separators.iter().filter_map(along) {
                    painter.fill(part, accent);
                }
            }
            for &pane in &self.flagging {
                layout.rim(pane, |part| painter.fill(part, accent));
            }
            self.focus = focus;
            mem::swap(&mut self.flagged, &mut self.flagging);
        }
        self.stale = false;
        self.painted.rects()
    }

    /// Paints the sky of the theme for the picture as it is, if the theme
    /// has one and it is not the one painted already, and lets go of the
    /// one there is if the theme has none.
    fn paint_sky(&mut self) {
        let theme = self.renderer.theme();
        let Some(sun) = theme.sun else {
            self.sky = None;
            return;
        };
        let scene = Scene {
            sun,
            background: theme.background,
            panel: theme.strip,
            width: self.width,
            height: self.height,
            scale: self.scale,
        };
        if self.sky.as_ref().is_none_or(|sky| *sky.scene() != scene) {
            // The one there is goes first, so that the two are never held
            // at once.
            self.sky = None;
            self.sky = Some(Sky::paint(scene));
        }
    }

    /// Works out again where everything is, which is due when the size of
    /// the picture, the scale or the size of a cell has changed. Nothing
    /// that was painted can be kept then.
    fn lay_out(&mut self) {
        self.strip.set_size(self.width, self.height);
        let (strip, cell) = (self.strip.metrics(), self.renderer.cell_size());
        let layout = Layout::new(self.width, self.height, self.scale, strip, cell);
        let layout = layout.along(self.strip.position());
        self.layout = match self.panel {
            Some(share) => layout.with_panel(share),
            None => layout,
        };
        self.stale = true;
    }

    /// How many pixels wide the picture is.
    pub fn width(&self) -> u32 {
        self.width
    }

    /// How many pixels tall the picture is.
    pub fn height(&self) -> u32 {
        self.height
    }

    /// A renderer like the frame's own, for another size of text or
    /// another scale.
    fn renderer_at(&self, font_px: f32, scale: f64) -> io::Result<Renderer> {
        let theme = self.renderer.theme().clone();
        renderer(&self.fonts, font_px, scale, theme)
    }
}

/// A renderer for the terminals' text: in `fonts`, whose files it shares,
/// and the colours of `theme`, at `font_px` pixels per em on a display at
/// 100% scale and as much more as `scale` says.
fn renderer(fonts: &Fonts, font_px: f32, scale: f64, theme: Theme) -> io::Result<Renderer> {
    let font_px = font_px * scale as f32;
    Renderer::new(fonts.clone(), font_px, theme).map_err(io::Error::other)
}

/// The tests of the frame, and what the tests of whatever makes an overlay
/// start from to see it drawn: the items that are `pub`.
#[cfg(test)]
pub(super) mod tests {
    use super::super::strip::Part;
    use super::super::strip::tests::{font_file, usual_fonts};
    use super::layout::Edge;
    use super::*;
    use crate::render::HighlightKind::{
        CurrentMatch, Hinted, Label, LabelTyped, Listed, Match, Selection,
    };
    use crate::render::Rgb;
    use ferterm_core::Cell;
    use std::ops::{Deref, DerefMut, Range};

    mod positions;
    mod restyle;
    mod scenes;
    mod sky;

    /// A colour that nothing draws, so a pixel holding it was not repainted.
    pub const MARK: u32 = 0x00FE_01FD;

    /// Another colour that nothing draws: what memory holds that has lost
    /// the picture.
    const LOST: u32 = 0x00FD_02FE;

    /// A frame with the memory it draws in, as a window has the two: the
    /// same memory for every draw, until the picture has another size.
    ///
    /// The tests use it as they would the frame, which it stands in for
    /// wherever one is asked for. Because the memory stays, a test can mark
    /// every pixel and then see which of them a draw painted. And every
    /// draw is held to what all of them owe whoever shows the picture,
    /// which [`Screen::draw`] lists.
    pub struct Screen {
        frame: Frame,
        /// The picture as the draws so far have left it.
        pub pixels: Vec<u32>,
        /// What the next draw is told of the pixels: that they are those of
        /// the draw before, unless [`Screen::lose`] has taken those away.
        current: bool,
        /// What the last draw said it painted.
        pub painted: Vec<Rect>,
    }

    impl Deref for Screen {
        type Target = Frame;

        fn deref(&self) -> &Frame {
            &self.frame
        }
    }

    impl DerefMut for Screen {
        fn deref_mut(&mut self) -> &mut Frame {
            &mut self.frame
        }
    }

    impl Screen {
        /// Gives the picture another size and other memory with it, as a
        /// window does. The frame is still told that its pixels are
        /// current, so that it is the size alone that makes it paint
        /// everything.
        fn resize(&mut self, width: u32, height: u32) {
            if (width, height) != (self.frame.width(), self.frame.height()) {
                self.frame.resize(width, height);
                self.pixels = vec![0; (width * height) as usize];
            }
        }

        /// Puts something else than the picture in the memory and has the
        /// next draw told so, as a window does whose surface hands out
        /// other memory than it did before.
        fn lose(&mut self) {
            self.pixels.fill(LOST);
            self.current = false;
        }

        /// Draws as [`Frame::draw`] does, in the screen's memory, and fails
        /// unless the frame gave a true account of the draw: every pixel
        /// that looks different after it is in a rectangle the frame said
        /// it painted, every such rectangle has pixels and lies within the
        /// picture, and no pixel is left of memory that had lost the
        /// picture.
        fn draw<'a>(
            &mut self,
            panes: impl IntoIterator<Item = (PaneView<'a>, &'a mut Terminal)>,
            separators: &[Area],
        ) {
            let before = self.pixels.clone();
            let pixels = Pixels {
                memory: &mut self.pixels,
                current: self.current,
            };
            let painted = self.frame.draw(pixels, panes, separators).to_vec();

            let (width, height) = (self.frame.width(), self.frame.height());
            let mut said = vec![false; self.pixels.len()];
            for rect in &painted {
                assert!(rect.width > 0 && rect.height > 0, "{rect:?} is empty");
                assert!(rect.left >= 0 && rect.top >= 0, "{rect:?} starts outside");
                let (left, top) = (rect.left as u32, rect.top as u32);
                let (right, bottom) = (left + rect.width, top + rect.height);
                assert!(right <= width && bottom <= height, "{rect:?} ends outside");
                for y in top..bottom {
                    let row = (y * width) as usize;
                    said[row + left as usize..row + right as usize].fill(true);
                }
            }
            let changed = |at: &usize| self.pixels[*at] != before[*at];
            if let Some(at) = (0..said.len()).filter(changed).find(|&at| !said[at]) {
                let (x, y) = (at as u32 % width, at as u32 / width);
                panic!("the pixel at ({x}, {y}) changed and is not said to be painted");
            }
            if !self.current {
                assert!(none(&self.pixels, LOST), "pixels of no picture are left");
            }
            self.painted = painted;
            self.current = true;
        }
    }

    /// A frame in the platform's usual fonts and the default theme, at the
    /// default font size for a display at 100% scale, with memory to draw
    /// in, or `None` after saying why the calling test is skipped: a machine
    /// without a known font should not fail the tests.
    fn frame() -> Option<Screen> {
        Some(frame_in(usual_fonts()?, Theme::default()))
    }

    /// As `frame`, in other fonts or another theme.
    fn frame_in(fonts: Fonts, theme: Theme) -> Screen {
        screen(Frame::new(fonts, 16.0, theme, 1.0).unwrap())
    }

    /// `frame` with memory to draw in.
    fn screen(frame: Frame) -> Screen {
        Screen {
            frame,
            pixels: Vec::new(),
            current: true,
            painted: Vec::new(),
        }
    }

    /// A frame of `grid` cells and a few pixels more each way, as a window
    /// usually is, with a blank terminal that fits it.
    pub fn frame_of(grid: Size) -> Option<(Screen, Terminal)> {
        let mut frame = frame()?;
        let (width, height) = frame.size_of(grid);
        frame.resize(width + 5, height + 3);
        assert_eq!(frame.grid_size(), grid);
        Some((frame, Terminal::new(grid)))
    }

    /// The pane of a frame that shows one: it fills the grid and has the
    /// keyboard.
    fn alone<'a>(frame: &Screen, overlay: &'a Overlay) -> PaneView<'a> {
        PaneView {
            id: PaneId(0),
            area: Area::of(frame.grid_size()),
            overlay,
            focused: true,
            broadcast: false,
            zoomed: false,
            theme: None,
            cursor: CursorLook::default(),
            flash: false,
        }
    }

    /// Draws `terminal` as the only pane of `frame`, with `overlay` over it.
    pub fn draw(frame: &mut Screen, terminal: &mut Terminal, overlay: &Overlay) {
        let view = alone(frame, overlay);
        frame.draw([(view, terminal)], &[]);
    }

    /// Whether a draw of that one pane with `overlay` is due.
    fn is_stale(frame: &Screen, overlay: &Overlay) -> bool {
        frame.is_stale([alone(frame, overlay)], &[])
    }

    fn pixel(Rgb(red, green, blue): Rgb) -> u32 {
        u32::from(red) << 16 | u32::from(green) << 8 | u32::from(blue)
    }

    pub fn background() -> u32 {
        pixel(Theme::default().background)
    }

    /// The pixels in the given columns and rows of pixels.
    fn area(frame: &Screen, columns: Range<u32>, rows: Range<u32>) -> Vec<u32> {
        let mut pixels = Vec::new();
        for y in rows {
            let start = (y * frame.width) as usize;
            pixels.extend(
                &frame.pixels[start + columns.start as usize..start + columns.end as usize],
            );
        }
        assert!(!pixels.is_empty(), "an empty area proves nothing");
        pixels
    }

    /// The columns of pixels that the grid columns `cols` take.
    fn across(frame: &Screen, cols: Range<u32>) -> Range<u32> {
        let left = |col: u32| frame.layout.col_left(col as u16) as u32;
        left(cols.start)..left(cols.end)
    }

    /// The rows of pixels that the grid rows `rows` take.
    fn down(frame: &Screen, rows: Range<u32>) -> Range<u32> {
        let top = |row: u32| frame.layout.row_top(row as u16) as u32;
        top(rows.start)..top(rows.end)
    }

    /// The pixels of the cells of one grid row.
    pub fn row(frame: &Screen, row: u32) -> Vec<u32> {
        let cols = u32::from(frame.grid_size().cols);
        area(frame, across(frame, 0..cols), down(frame, row..row + 1))
    }

    /// The pixels of one cell.
    pub fn cell(frame: &Screen, col: u32, row: u32) -> Vec<u32> {
        area(
            frame,
            across(frame, col..col + 1),
            down(frame, row..row + 1),
        )
    }

    /// The pixels of the strip.
    fn strip(frame: &Screen) -> Vec<u32> {
        area(frame, 0..frame.width, 0..frame.layout.strip_height())
    }

    /// The pixels below the strip: the grid and the space around it.
    fn below_strip(frame: &Screen) -> Vec<u32> {
        area(
            frame,
            0..frame.width,
            frame.layout.strip_height()..frame.height,
        )
    }

    /// The pixels below the strip that the grid does not cover: the space
    /// above it, left of it, right of it and below it.
    fn margins(frame: &Screen) -> Vec<u32> {
        let grid = frame.grid_size();
        let (cols, rows) = (u32::from(grid.cols), u32::from(grid.rows));
        let (grid_across, grid_down) = (across(frame, 0..cols), down(frame, 0..rows));
        let below_strip = frame.layout.strip_height()..frame.height;
        let mut pixels = area(frame, 0..frame.width, below_strip.start..grid_down.start);
        pixels.extend(area(frame, 0..grid_across.start, below_strip.clone()));
        pixels.extend(area(frame, grid_across.end..frame.width, below_strip));
        pixels.extend(area(frame, 0..frame.width, grid_down.end..frame.height));
        pixels
    }

    pub fn mark_everything(frame: &mut Screen) {
        frame.pixels.fill(MARK);
    }

    /// Which of the grid's rows have been painted since everything was
    /// marked. Fails if a row was painted in part, or the strip or the
    /// margins at all.
    pub fn repainted_rows(frame: &Screen) -> Vec<u32> {
        assert!(all(&strip(frame), MARK), "the strip was painted");
        assert!(all(&margins(frame), MARK), "the margins were painted");
        let rows = 0..u32::from(frame.grid_size().rows);
        let is_repainted = |&index: &u32| {
            let pixels = row(frame, index);
            assert!(
                all(&pixels, MARK) || none(&pixels, MARK),
                "row {index} was painted in part"
            );
            none(&pixels, MARK)
        };
        rows.filter(is_repainted).collect()
    }

    fn cursor_color() -> u32 {
        pixel(Theme::default().cursor)
    }

    /// An overlay that is a cursor and nothing else.
    fn cursor_at(col: u16, row: u16) -> Overlay {
        Overlay {
            cursor: Some((col, row)),
            ..Overlay::default()
        }
    }

    fn run(row: u16, cols: RangeInclusive<u16>, kind: HighlightKind) -> Highlight {
        Highlight { row, cols, kind }
    }

    /// An overlay that is highlights and nothing else.
    fn highlights<const N: usize>(runs: [Highlight; N]) -> Overlay {
        Overlay {
            highlights: runs.into(),
            ..Overlay::default()
        }
    }

    /// An overlay that is a prompt and nothing else.
    fn prompt(text: &str) -> Overlay {
        Overlay {
            prompt: Some(text.to_owned()),
            ..Overlay::default()
        }
    }

    /// The pixels of a new frame of `grid` cells that shows `overlay` over
    /// what `output` leaves in a terminal. `None` where there is no font.
    pub fn picture(grid: Size, output: &str, overlay: &Overlay) -> Option<Vec<u32>> {
        let (mut frame, mut terminal) = frame_of(grid)?;
        terminal.advance(output.as_bytes());
        draw(&mut frame, &mut terminal, overlay);
        Some(frame.pixels)
    }

    /// The colour of a blank cell highlighted as `kind`, by the renderer's
    /// own account.
    pub fn highlight_color(frame: &mut Screen, kind: HighlightKind) -> u32 {
        let (width, height) = frame.renderer.cell_size();
        let mut pixels = vec![MARK; (width * height) as usize];
        let mut canvas = Canvas::new(&mut pixels, width, height);
        let blank = [Cell::default()];
        frame
            .renderer
            .draw_highlighted(&mut canvas, 0, 0, &blank, kind);
        assert!(all(&pixels, pixels[0]) && pixels[0] != MARK);
        pixels[0]
    }

    pub fn all(pixels: &[u32], expected: u32) -> bool {
        pixels.iter().all(|&pixel| pixel == expected)
    }

    fn none(pixels: &[u32], unexpected: u32) -> bool {
        !pixels.contains(&unexpected)
    }

    #[test]
    fn text_shows_on_its_rows_and_the_rest_is_background() {
        let Some((mut frame, mut terminal)) = frame_of(Size::new(20, 4)) else {
            return;
        };
        // Text on the first and third rows, and no cursor.
        terminal.advance(b"hello\r\n\r\nworld\x1b[?25l");
        draw(&mut frame, &mut terminal, &Overlay::default());

        let background = background();
        assert!(!all(&row(&frame, 0), background), "the first row is blank");
        assert!(all(&row(&frame, 1), background));
        assert!(!all(&row(&frame, 2), background), "the third row is blank");
        assert!(all(&row(&frame, 3), background));
        assert!(all(&margins(&frame), background));
    }

    #[test]
    fn the_cursor_is_drawn_where_the_terminal_has_it() {
        let Some((mut frame, mut terminal)) = frame_of(Size::new(20, 4)) else {
            return;
        };
        terminal.advance(b"\r\nab");
        draw(&mut frame, &mut terminal, &Overlay::default());

        // A block on the blank cell after the text: third column, second row.
        assert!(all(&cell(&frame, 2, 1), cursor_color()));

        terminal.advance(b"\x1b[?25l");
        draw(&mut frame, &mut terminal, &Overlay::default());
        assert!(all(&cell(&frame, 2, 1), background()));
    }

    #[test]
    fn only_rows_that_changed_are_repainted() {
        let Some((mut frame, mut terminal)) = frame_of(Size::new(20, 4)) else {
            return;
        };
        draw(&mut frame, &mut terminal, &Overlay::default());
        mark_everything(&mut frame);

        // The cursor leaves the first row for the third, where `x` appears.
        terminal.advance(b"\x1b[3;1Hx");
        draw(&mut frame, &mut terminal, &Overlay::default());
        assert!(none(&row(&frame, 0), MARK));
        assert!(all(&row(&frame, 1), MARK));
        assert!(none(&row(&frame, 2), MARK));
        assert!(all(&row(&frame, 3), MARK));
        assert!(all(&margins(&frame), MARK));

        // With the cursor out of the picture and nothing changed, nothing is
        // painted at all.
        terminal.advance(b"\x1b[?25l");
        draw(&mut frame, &mut terminal, &Overlay::default());
        mark_everything(&mut frame);
        draw(&mut frame, &mut terminal, &Overlay::default());
        assert!(all(&frame.pixels, MARK));
    }

    #[test]
    fn a_cursor_that_stays_where_it_is_is_not_drawn_again() {
        let Some((mut frame, mut terminal)) = frame_of(Size::new(20, 4)) else {
            return;
        };
        terminal.advance(b"ab");
        draw(&mut frame, &mut terminal, &Overlay::default());
        mark_everything(&mut frame);
        draw(&mut frame, &mut terminal, &Overlay::default());
        assert!(all(&frame.pixels, MARK));
    }

    #[test]
    fn a_new_size_repaints_everything() {
        let Some((mut frame, mut terminal)) = frame_of(Size::new(20, 4)) else {
            return;
        };
        // Without a cursor, a draw that finds no change paints nothing.
        terminal.advance(b"\x1b[?25l");
        draw(&mut frame, &mut terminal, &Overlay::default());

        // The size it already has is no change.
        mark_everything(&mut frame);
        frame.resize(frame.width, frame.height);
        draw(&mut frame, &mut terminal, &Overlay::default());
        assert!(all(&frame.pixels, MARK));

        let (width, height) = frame.size_of(Size::new(30, 6));
        frame.resize(width + 7, height + 4);
        mark_everything(&mut frame);
        draw(&mut frame, &mut terminal, &Overlay::default());
        assert!(none(&frame.pixels, MARK));
        assert!(all(&margins(&frame), background()));
    }

    #[test]
    fn a_new_font_size_repaints_everything_and_changes_the_grid() {
        let Some((mut frame, mut terminal)) = frame_of(Size::new(20, 4)) else {
            return;
        };
        draw(&mut frame, &mut terminal, &Overlay::default());
        mark_everything(&mut frame);

        frame.set_font_px(32.0).unwrap();
        let grid = frame.grid_size();
        assert!(grid.cols < 20 && grid.rows < 4, "{grid:?}");
        draw(&mut frame, &mut terminal, &Overlay::default());
        assert!(none(&frame.pixels, MARK));
    }

    #[test]
    fn everything_is_in_the_colours_of_the_theme_whatever_the_size_of_the_text() {
        let theme = Theme {
            foreground: Rgb(0x10, 0x20, 0x30),
            background: Rgb(0xF0, 0xE0, 0xD0),
            cursor: Rgb(0xAA, 0x00, 0x55),
            strip: Rgb(0x30, 0x60, 0x90),
            ..Theme::default()
        };
        let Some(fonts) = usual_fonts() else { return };
        let mut frame = frame_in(fonts, theme.clone());
        let (width, height) = frame.size_of(Size::new(40, 12));
        frame.resize(width + 5, height + 3);
        // Two inverse blanks, which are all foreground, and on the next row
        // the cursor after two letters.
        let mut terminal = Terminal::new(frame.grid_size());
        terminal.advance(b"\x1b[7m  \x1b[0m\r\nab");

        let mut check = |frame: &mut Screen, what: &str| {
            draw(frame, &mut terminal, &Overlay::default());
            let grid = frame.grid_size();
            assert!(grid.cols > 2 && grid.rows > 1, "{what}: {grid:?}");
            assert!(all(&margins(frame), pixel(theme.background)), "{what}");
            assert!(all(&cell(frame, 1, 0), pixel(theme.foreground)), "{what}");
            assert!(all(&cell(frame, 2, 1), pixel(theme.cursor)), "{what}");
            assert!(all(&cell(frame, 3, 1), pixel(theme.background)), "{what}");
            let edge = area(frame, 0..1, 0..frame.layout.strip_height());
            assert!(all(&edge, pixel(theme.strip)), "{what}");
        };
        check(&mut frame, "as it was made");
        // Another size of text and another scale are drawn by another
        // renderer, which has the same colours.
        frame.set_font_px(20.0).unwrap();
        check(&mut frame, "at another size of text");
        frame.set_scale(2.0).unwrap();
        check(&mut frame, "at another scale");
    }

    #[test]
    fn the_text_is_in_the_fonts_of_the_frame_whatever_its_size() {
        let (Some(file), Some(mut usual)) = (font_file(), frame()) else {
            return;
        };
        let fonts = Fonts::from_file(&file).unwrap();
        let mut frame = frame_in(fonts.clone(), Theme::default());
        // What a frame shows of a title and of a line in a terminal.
        let drawn = |frame: &mut Screen| {
            frame.resize(600, 300);
            frame.set_tabs(looks(["Sphinx"]), 0);
            let mut terminal = Terminal::new(frame.grid_size());
            terminal.advance(b"\x1b[?25lSphinx of black quartz");
            draw(frame, &mut terminal, &Overlay::default());
            (strip(frame), below_strip(frame))
        };
        // The letters of another font look different, in the strip too.
        let ((title, text), (usual_title, usual_text)) = (drawn(&mut frame), drawn(&mut usual));
        assert!(title != usual_title, "the title is in the usual font");
        assert!(text != usual_text, "the terminal is in the usual font");

        // Another size of text and another scale are drawn by another
        // renderer, in the same fonts: the frame is as one made that way.
        for frame in [&mut frame, &mut usual] {
            frame.set_font_px(24.0).unwrap();
            frame.set_scale(1.5).unwrap();
        }
        let mut made = screen(Frame::new(fonts, 24.0, Theme::default(), 1.5).unwrap());
        assert!(drawn(&mut frame) == drawn(&mut made));
        assert!(drawn(&mut frame).1 != drawn(&mut usual).1);
    }

    #[test]
    fn the_grid_is_the_whole_cells_that_fit() {
        let Some(mut frame) = frame() else { return };
        let (width, height) = frame.size_of(Size::new(100, 30));
        frame.resize(width, height);
        assert_eq!(frame.grid_size(), Size::new(100, 30));
        frame.resize(width - 1, height - 1);
        assert_eq!(frame.grid_size(), Size::new(99, 29));
    }

    #[test]
    fn a_frame_too_small_for_a_cell_can_still_be_drawn() {
        let Some(mut frame) = frame() else { return };
        for (width, height) in [(0, 0), (3, 2), (0, 9), (5, 0)] {
            frame.resize(width, height);
            assert_eq!(frame.grid_size(), Size::new(1, 1));
            let mut terminal = Terminal::new(frame.grid_size());
            terminal.advance(b"x");
            mark_everything(&mut frame);
            draw(&mut frame, &mut terminal, &Overlay::default());
            // What little there is of the picture is all painted.
            assert_eq!(frame.pixels.len(), (width * height) as usize);
            assert!(none(&frame.pixels, MARK));
        }
    }

    #[test]
    fn a_terminal_larger_than_the_grid_stays_out_of_the_margins() {
        // What a window shows when it is drawn after it shrank and before
        // its terminal did.
        let Some((mut frame, _)) = frame_of(Size::new(20, 4)) else {
            return;
        };
        let mut terminal = Terminal::new(Size::new(60, 12));
        let full_row = "#".repeat(60);
        for row in 1..=12 {
            terminal.advance(format!("\x1b[{row};1H{full_row}").as_bytes());
        }
        // An inverse cell would show in the margin even where a glyph has no
        // ink, and so would the cursor, which sits in the last column.
        terminal.advance(b"\x1b[5;1H\x1b[7m     \x1b[0m\x1b[12;60H");
        draw(&mut frame, &mut terminal, &Overlay::default());
        assert!(!all(&row(&frame, 3), background()), "the last row is blank");
        assert!(all(&margins(&frame), background()));

        // The same when only the changed rows are repainted.
        for row in 1..=12 {
            terminal.advance(format!("\x1b[{row};1H\x1b[7m{full_row}\x1b[0m").as_bytes());
        }
        draw(&mut frame, &mut terminal, &Overlay::default());
        assert!(all(&margins(&frame), background()));
    }

    #[test]
    fn the_cursor_covers_a_double_width_character_whole() {
        let Some((mut frame, mut terminal)) = frame_of(Size::new(20, 4)) else {
            return;
        };
        // A double-width character, with an underline cursor moved back onto
        // its second half.
        terminal.advance("\u{4e16}\x1b[4 q\x1b[1;2H".as_bytes());
        draw(&mut frame, &mut terminal, &Overlay::default());
        // The last line of pixels of the first row, under both its cells.
        let bottom = down(&frame, 0..1).end;
        let under_both_cells = area(&frame, across(&frame, 0..2), bottom - 1..bottom);
        assert!(all(&under_both_cells, cursor_color()));
    }

    #[test]
    fn the_overlay_cursor_is_drawn_and_the_shell_cursor_is_not() {
        let Some((mut frame, mut terminal)) = frame_of(Size::new(20, 4)) else {
            return;
        };
        // The shell's cursor is on the blank cell after the text.
        terminal.advance(b"\r\nab");
        draw(&mut frame, &mut terminal, &cursor_at(5, 2));
        assert!(all(&cell(&frame, 5, 2), cursor_color()));
        assert!(all(&cell(&frame, 2, 1), background()));

        // Nor does it matter that the shell has no cursor to show.
        terminal.advance(b"\x1b[?25l");
        draw(&mut frame, &mut terminal, &cursor_at(7, 3));
        assert!(all(&cell(&frame, 7, 3), cursor_color()));
        assert!(all(&cell(&frame, 5, 2), background()));
    }

    #[test]
    fn a_cursor_that_moves_repaints_the_row_it_leaves_and_the_one_it_enters() {
        let Some((mut frame, mut terminal)) = frame_of(Size::new(20, 5)) else {
            return;
        };
        draw(&mut frame, &mut terminal, &cursor_at(1, 1));

        mark_everything(&mut frame);
        draw(&mut frame, &mut terminal, &cursor_at(4, 3));
        assert_eq!(repainted_rows(&frame), [1, 3]);
        assert!(all(&cell(&frame, 4, 3), cursor_color()));
        assert!(all(&row(&frame, 1), background()));

        // Along a row, that row alone.
        mark_everything(&mut frame);
        draw(&mut frame, &mut terminal, &cursor_at(5, 3));
        assert_eq!(repainted_rows(&frame), [3]);

        // The shell's cursor moves unseen meanwhile. The terminal reports
        // the rows it left and entered, and no cursor appears on them.
        mark_everything(&mut frame);
        terminal.advance(b"\x1b[5;1H");
        draw(&mut frame, &mut terminal, &cursor_at(5, 3));
        assert_eq!(repainted_rows(&frame), [0, 4]);
        assert!(all(&row(&frame, 0), background()));
        assert!(all(&row(&frame, 4), background()));
    }

    #[test]
    fn the_same_overlay_again_paints_nothing() {
        let Some((mut frame, mut terminal)) = frame_of(Size::new(20, 4)) else {
            return;
        };
        terminal.advance(b"text");
        let without_prompt = Overlay {
            prompt: None,
            ..full_overlay()
        };
        for overlay in [cursor_at(2, 0), without_prompt, full_overlay()] {
            draw(&mut frame, &mut terminal, &overlay);
            mark_everything(&mut frame);
            draw(&mut frame, &mut terminal, &overlay);
            draw(&mut frame, &mut terminal, &overlay.clone());
            assert!(all(&frame.pixels, MARK), "{overlay:?}");
        }
    }

    #[test]
    fn the_shell_cursor_returns_when_the_overlay_has_none() {
        let Some((mut frame, mut terminal)) = frame_of(Size::new(20, 4)) else {
            return;
        };
        // The shell's cursor is on the first row, where it stays.
        draw(&mut frame, &mut terminal, &Overlay::default());
        mark_everything(&mut frame);
        draw(&mut frame, &mut terminal, &cursor_at(3, 2));
        assert_eq!(repainted_rows(&frame), [0, 2]);
        assert!(all(&row(&frame, 0), background()));

        mark_everything(&mut frame);
        draw(&mut frame, &mut terminal, &Overlay::default());
        assert_eq!(repainted_rows(&frame), [0, 2]);
        assert!(all(&cell(&frame, 0, 0), cursor_color()));
        assert!(all(&row(&frame, 2), background()));
    }

    #[test]
    fn an_overlay_cursor_where_the_shell_cursor_is_changes_nothing() {
        let Some((mut frame, mut terminal)) = frame_of(Size::new(20, 4)) else {
            return;
        };
        terminal.advance(b"\r\nab");
        draw(&mut frame, &mut terminal, &Overlay::default());
        mark_everything(&mut frame);
        draw(&mut frame, &mut terminal, &cursor_at(2, 1));
        assert!(all(&frame.pixels, MARK));
    }

    #[test]
    fn the_overlay_cursor_covers_a_double_width_character_whole() {
        let Some((mut frame, mut terminal)) = frame_of(Size::new(20, 4)) else {
            return;
        };
        // The shell's block cursor on a double-width character, to compare.
        terminal.advance("a\u{4e16}b\x1b[1;2H".as_bytes());
        draw(&mut frame, &mut terminal, &Overlay::default());
        let expected = frame.pixels.clone();

        // The same picture with the shell's cursor hidden and the overlay's
        // on either half of the character.
        terminal.advance(b"\x1b[?25l");
        for col in [1, 2] {
            draw(&mut frame, &mut terminal, &cursor_at(col, 0));
            assert!(frame.pixels == expected, "column {col}");
        }
        // The block is there, and two cells wide: it reaches the corners.
        let (columns, rows) = (across(&frame, 1..3), down(&frame, 0..1));
        for x in [columns.start, columns.end - 1] {
            for y in [rows.start, rows.end - 1] {
                assert_eq!(area(&frame, x..x + 1, y..y + 1), [cursor_color()]);
            }
        }
    }

    #[test]
    fn an_overlay_cursor_outside_the_grid_is_not_drawn() {
        let Some((mut frame, mut terminal)) = frame_of(Size::new(20, 4)) else {
            return;
        };
        draw(&mut frame, &mut terminal, &Overlay::default());
        // Just outside the grid, and as far outside it as positions go.
        for (col, row) in [(20, 0), (0, 4), (20, 4), (u16::MAX, 2), (2, u16::MAX)] {
            draw(&mut frame, &mut terminal, &cursor_at(col, row));
            // Not even the shell's cursor is left.
            assert!(all(&below_strip(&frame), background()), "({col}, {row})");
        }

        // A cursor that was on the grid before the frame shrank.
        draw(&mut frame, &mut terminal, &cursor_at(19, 3));
        let (width, height) = frame.size_of(Size::new(10, 2));
        frame.resize(width + 5, height + 3);
        draw(&mut frame, &mut terminal, &cursor_at(19, 3));
        assert!(all(&below_strip(&frame), background()));
    }

    #[test]
    fn highlighted_cells_take_the_colours_of_their_kind_and_keep_their_characters() {
        let Some((mut frame, mut terminal)) = frame_of(Size::new(20, 4)) else {
            return;
        };
        let [selection, found, current] =
            [Selection, Match, CurrentMatch].map(|kind| highlight_color(&mut frame, kind));
        let colors = [background(), selection, found, current];
        for (index, color) in colors.iter().enumerate() {
            assert!(!colors[index + 1..].contains(color), "two look the same");
        }

        // An `M` in the third column of the second row, and no cursor.
        terminal.advance(b"\x1b[?25l\r\n  M");
        let overlay = highlights([
            run(0, 3..=5, Selection),
            run(1, 1..=3, Match),
            run(3, 19..=19, CurrentMatch),
        ]);
        draw(&mut frame, &mut terminal, &overlay);
        for col in 0..20 {
            let expected = if (3..=5).contains(&col) {
                selection
            } else {
                background()
            };
            assert!(all(&cell(&frame, col, 0), expected), "column {col}");
        }
        assert!(all(&cell(&frame, 0, 1), background()));
        assert!(all(&cell(&frame, 1, 1), found));
        assert!(all(&cell(&frame, 3, 1), found));
        assert!(all(&cell(&frame, 4, 1), background()));
        assert!(all(&row(&frame, 2), background()));
        assert!(all(&cell(&frame, 18, 3), background()));
        assert!(all(&cell(&frame, 19, 3), current));
        assert!(all(&margins(&frame), background()));

        // The letter is still there, drawn on the highlight.
        let letter = cell(&frame, 2, 1);
        assert!(letter.contains(&found), "the letter is not highlighted");
        assert!(!all(&letter, found), "the letter is gone");
    }

    #[test]
    fn the_strongest_highlight_shows_where_runs_overlap() {
        let Some((mut frame, mut terminal)) = frame_of(Size::new(20, 4)) else {
            return;
        };
        let [selection, found, current] =
            [Selection, Match, CurrentMatch].map(|kind| highlight_color(&mut frame, kind));
        terminal.advance(b"\x1b[?25l");
        let runs = [
            run(1, 0..=9, Selection),
            run(1, 2..=5, Match),
            run(1, 4..=4, CurrentMatch),
        ];
        // Whichever comes first in the list.
        for order in [[0, 1, 2], [2, 1, 0], [1, 2, 0]] {
            let runs = order.map(|index| runs[index].clone());
            draw(&mut frame, &mut terminal, &highlights(runs));
            let expected = [
                (0, selection),
                (1, selection),
                (2, found),
                (3, found),
                (4, current),
                (5, found),
                (6, selection),
                (9, selection),
                (10, background()),
            ];
            for (col, color) in expected {
                assert!(all(&cell(&frame, col, 1), color), "{order:?}, column {col}");
            }
        }
    }

    #[test]
    fn only_rows_whose_highlights_changed_are_repainted() {
        let Some((mut frame, mut terminal)) = frame_of(Size::new(20, 6)) else {
            return;
        };
        terminal.advance(b"\x1b[?25l");
        let before = highlights([
            run(1, 2..=8, Selection),
            run(3, 0..=4, Match),
            run(4, 5..=6, Match),
        ]);
        draw(&mut frame, &mut terminal, &before);

        // One run as it was, one longer, one gone and one new.
        mark_everything(&mut frame);
        let after = highlights([
            run(5, 1..=1, CurrentMatch),
            run(3, 0..=5, Match),
            run(1, 2..=8, Selection),
        ]);
        draw(&mut frame, &mut terminal, &after);
        assert_eq!(repainted_rows(&frame), [3, 4, 5]);
        assert!(all(&row(&frame, 4), background()));

        // Other runs that look the same are no change, though a draw was
        // due to find that out.
        mark_everything(&mut frame);
        let same_look = highlights([
            run(1, 2..=5, Selection),
            run(1, 4..=8, Selection),
            run(3, 0..=5, Match),
            run(5, 1..=1, Selection),
            run(5, 1..=1, CurrentMatch),
            run(9, 0..=3, Match),
        ]);
        assert!(is_stale(&frame, &same_look));
        draw(&mut frame, &mut terminal, &same_look);
        assert!(all(&frame.pixels, MARK));
        assert!(!is_stale(&frame, &same_look));

        // Another kind is a change, and so is the end of a highlight.
        let other_kind = highlights([run(1, 2..=8, Match), run(3, 0..=5, Match)]);
        draw(&mut frame, &mut terminal, &other_kind);
        assert_eq!(repainted_rows(&frame), [1, 5]);
        mark_everything(&mut frame);
        draw(&mut frame, &mut terminal, &Overlay::default());
        assert_eq!(repainted_rows(&frame), [1, 3]);
        assert!(all(&row(&frame, 1), background()));
        assert!(all(&row(&frame, 3), background()));
    }

    #[test]
    fn a_row_the_terminal_changed_keeps_its_highlight() {
        let Some((mut frame, mut terminal)) = frame_of(Size::new(20, 4)) else {
            return;
        };
        let found = highlight_color(&mut frame, Match);
        terminal.advance(b"\x1b[?25l");
        let overlay = highlights([run(1, 0..=4, Match)]);
        draw(&mut frame, &mut terminal, &overlay);

        // A letter arrives on the row, right of the run.
        mark_everything(&mut frame);
        terminal.advance(b"\x1b[2;8Hx");
        draw(&mut frame, &mut terminal, &overlay);
        assert_eq!(repainted_rows(&frame), [1]);
        assert!(all(&cell(&frame, 0, 1), found));
        assert!(all(&cell(&frame, 4, 1), found));
        assert!(all(&cell(&frame, 5, 1), background()));
        assert!(!all(&cell(&frame, 7, 1), background()), "no letter");
    }

    #[test]
    fn a_highlight_takes_in_all_of_a_double_width_character() {
        let Some((mut frame, mut terminal)) = frame_of(Size::new(20, 4)) else {
            return;
        };
        let found = highlight_color(&mut frame, Match);
        // `a`, a character on the second and third columns, `b`.
        terminal.advance("a\u{4e16}b\x1b[?25l".as_bytes());
        let mut picture = |runs: &[Highlight]| {
            let overlay = Overlay {
                highlights: runs.to_vec(),
                ..Overlay::default()
            };
            draw(&mut frame, &mut terminal, &overlay);
            frame.pixels.clone()
        };

        let whole = picture(&[run(0, 0..=2, Match)]);
        let cut = picture(&[run(0, 0..=1, Match)]);
        assert!(cut == whole, "a run that ends on the first half");
        let whole = picture(&[run(0, 1..=3, Match)]);
        let cut = picture(&[run(0, 2..=3, Match)]);
        assert!(cut == whole, "a run that starts on the second half");

        // Where two runs have a half each, the stronger has the character.
        let whole = picture(&[run(0, 0..=0, Selection), run(0, 1..=3, Match)]);
        let cut = picture(&[run(0, 0..=1, Selection), run(0, 2..=3, Match)]);
        assert!(cut == whole, "the stronger run has the second half");
        let whole = picture(&[run(0, 0..=2, Match), run(0, 3..=3, Selection)]);
        let cut = picture(&[run(0, 0..=1, Match), run(0, 2..=3, Selection)]);
        assert!(cut == whole, "the stronger run has the first half");

        // That last picture has the match on both halves, and the selection
        // on neither.
        let selection = highlight_color(&mut frame, Selection);
        for col in [1, 2] {
            let half = cell(&frame, col, 0);
            assert!(half.contains(&found) && none(&half, selection));
        }
        assert!(cell(&frame, 3, 0).contains(&selection));
    }

    #[test]
    fn highlights_are_cut_off_at_the_edges_of_the_grid() {
        let Some((mut frame, mut terminal)) = frame_of(Size::new(20, 4)) else {
            return;
        };
        let found = highlight_color(&mut frame, Match);
        terminal.advance(b"\x1b[?25l");
        let overlay = highlights([
            run(1, 18..=40, Match),
            run(2, 0..=u16::MAX, Match),
            // Not on the grid at all: right of it, below it, far from it.
            run(0, 20..=25, Match),
            run(4, 0..=19, Match),
            run(u16::MAX, u16::MAX..=u16::MAX, Match),
            // From a column to one before it is no cells.
            run(3, RangeInclusive::new(9, 2), Match),
        ]);
        draw(&mut frame, &mut terminal, &overlay);
        assert!(all(&margins(&frame), background()));
        assert!(all(&row(&frame, 0), background()));
        assert!(all(&cell(&frame, 17, 1), background()));
        assert!(all(&cell(&frame, 18, 1), found));
        assert!(all(&cell(&frame, 19, 1), found));
        assert!(all(&row(&frame, 2), found));
        assert!(all(&row(&frame, 3), background()));

        // The same overlay when the frame has shrunk under it.
        let (width, height) = frame.size_of(Size::new(10, 3));
        frame.resize(width + 5, height + 3);
        draw(&mut frame, &mut terminal, &overlay);
        assert!(all(&margins(&frame), background()));
        assert!(all(&row(&frame, 1), background()));
        assert!(all(&row(&frame, 2), found));

        // And when it has grown, with its terminal: more of the runs shows.
        let grid = Size::new(30, 6);
        let (width, height) = frame.size_of(grid);
        frame.resize(width + 5, height + 3);
        terminal.resize(grid);
        draw(&mut frame, &mut terminal, &overlay);
        assert!(all(&margins(&frame), background()));
        assert!(all(&cell(&frame, 17, 1), background()));
        assert!(all(&cell(&frame, 29, 1), found));
        assert!(all(&row(&frame, 2), found));
        assert!(all(&cell(&frame, 19, 4), found));
        assert!(all(&cell(&frame, 20, 4), background()));
        assert!(all(&row(&frame, 5), background()));
    }

    #[test]
    fn the_cursor_is_drawn_over_a_highlight() {
        let Some((mut frame, mut terminal)) = frame_of(Size::new(20, 4)) else {
            return;
        };
        let selection = highlight_color(&mut frame, Selection);
        // The shell's cursor is on the fourth column of the second row.
        terminal.advance(b"\x1b[2;4H");
        let mut overlay = highlights([run(1, 0..=9, Selection)]);
        draw(&mut frame, &mut terminal, &overlay);
        assert!(all(&cell(&frame, 2, 1), selection));
        assert!(all(&cell(&frame, 3, 1), cursor_color()));
        assert!(all(&cell(&frame, 4, 1), selection));

        overlay.cursor = Some((6, 1));
        draw(&mut frame, &mut terminal, &overlay);
        assert!(all(&cell(&frame, 3, 1), selection));
        assert!(all(&cell(&frame, 6, 1), cursor_color()));
    }

    #[test]
    fn the_prompt_is_shown_on_the_bottom_row_with_the_only_cursor() {
        let grid = Size::new(20, 4);
        // Text on every row, and the shell's cursor on the second.
        let rows_above = "\x1b[1;1Haaaa\x1b[2;1Hbbbb\x1b[3;1Hcccc";
        let output = format!("{rows_above}\x1b[4;1Hdddddddddd\x1b[2;3H");
        let Some(shown) = picture(grid, &output, &prompt("/ab")) else {
            return;
        };
        // The same as when the shell has the prompt's text on the bottom
        // row, in its plain colours, and a block cursor after it.
        let typed = format!("{rows_above}\x1b[4;1H/ab");
        let expected = picture(grid, &typed, &Overlay::default()).unwrap();
        assert!(shown == expected);

        // The overlay's cursor is not drawn either, nor its highlights
        // where the prompt is.
        let overlay = Overlay {
            cursor: Some((7, 0)),
            highlights: vec![run(3, 0..=19, Match)],
            ..prompt("/ab")
        };
        let shown = picture(grid, &output, &overlay).unwrap();
        assert!(shown == expected);
    }

    #[test]
    fn a_prompt_that_changes_repaints_the_bottom_row_alone() {
        let Some((mut frame, mut terminal)) = frame_of(Size::new(20, 5)) else {
            return;
        };
        terminal.advance(b"\x1b[?25l");
        draw(&mut frame, &mut terminal, &prompt("/a"));

        mark_everything(&mut frame);
        draw(&mut frame, &mut terminal, &prompt("/ab"));
        assert_eq!(repainted_rows(&frame), [4]);

        mark_everything(&mut frame);
        draw(&mut frame, &mut terminal, &prompt("/ab"));
        assert!(all(&frame.pixels, MARK));

        draw(&mut frame, &mut terminal, &Overlay::default());
        assert_eq!(repainted_rows(&frame), [4]);
        assert!(all(&row(&frame, 4), background()));
    }

    #[test]
    fn a_prompt_that_comes_or_goes_repaints_the_row_of_the_cursor_too() {
        let Some((mut frame, mut terminal)) = frame_of(Size::new(20, 5)) else {
            return;
        };
        // The shell's cursor is on the second row.
        terminal.advance(b"\r\n");
        draw(&mut frame, &mut terminal, &Overlay::default());

        mark_everything(&mut frame);
        draw(&mut frame, &mut terminal, &prompt("/"));
        assert_eq!(repainted_rows(&frame), [1, 4]);
        assert!(all(&row(&frame, 1), background()));

        mark_everything(&mut frame);
        draw(&mut frame, &mut terminal, &Overlay::default());
        assert_eq!(repainted_rows(&frame), [1, 4]);
        assert!(all(&cell(&frame, 0, 1), cursor_color()));
    }

    #[test]
    fn the_prompt_stays_when_the_terminal_changes_its_bottom_row() {
        let Some((mut frame, mut terminal)) = frame_of(Size::new(20, 4)) else {
            return;
        };
        draw(&mut frame, &mut terminal, &prompt("/ab"));
        let before = row(&frame, 3);

        // The row is painted again, as it was.
        mark_everything(&mut frame);
        terminal.advance(b"\x1b[4;1Hdddddddddd\x1b[1;1H");
        draw(&mut frame, &mut terminal, &prompt("/ab"));
        assert_eq!(repainted_rows(&frame), [3]);
        assert!(row(&frame, 3) == before);
    }

    #[test]
    fn a_prompt_too_long_for_the_row_shows_its_end() {
        let grid = Size::new(10, 2);
        let Some(shown) = picture(grid, "", &prompt("/abcdefghijklmnop")) else {
            return;
        };
        // Nine characters, and the cursor in the last column.
        let expected = picture(grid, "\x1b[2;1Hhijklmnop", &Overlay::default()).unwrap();
        assert!(shown == expected);
    }

    #[test]
    fn the_prompt_keeps_to_the_grid_when_the_terminal_is_larger() {
        // What a window shows when it is drawn after it shrank and before
        // its terminal did: the prompt on the last row there is room for,
        // and as much of its end as fits there.
        let grid = Size::new(20, 4);
        let Some((mut frame, _)) = frame_of(grid) else {
            return;
        };
        let overlay = prompt("/abcdefghijklmnopqrstuvwxyz");
        let mut terminal = Terminal::new(Size::new(60, 12));
        draw(&mut frame, &mut terminal, &overlay);
        let expected = picture(grid, "", &overlay).unwrap();
        assert!(frame.pixels == expected);
        assert!(all(&cell(&frame, 19, 3), cursor_color()));
    }

    #[test]
    fn control_characters_in_the_prompt_do_nothing() {
        let grid = Size::new(30, 3);
        // What would clear the screen, turn the text red, move the cursor
        // and ring the bell, were it sent to a terminal as it is.
        let hostile = prompt("a\x1b[2J\x1b[41mb\r\n\tc\u{9b}5D\x07d");
        let Some(shown) = picture(grid, "text", &hostile) else {
            return;
        };
        let harmless = prompt("a[2J[41mbc5Dd");
        let expected = picture(grid, "text", &harmless).unwrap();
        assert!(shown == expected);
    }

    #[test]
    fn a_double_width_character_in_the_prompt_takes_two_cells() {
        let grid = Size::new(10, 2);
        let Some(shown) = picture(grid, "", &prompt("\u{4e16}x")) else {
            return;
        };
        // Two cells for the character and one for the `x`, then the cursor.
        let expected = picture(grid, "\x1b[2;1H\u{4e16}x", &Overlay::default()).unwrap();
        assert!(shown == expected);
    }

    /// An overlay that is a notice and nothing else.
    fn notice<const N: usize>(lines: [&str; N]) -> Overlay {
        Overlay {
            notice: lines.map(str::to_owned).into(),
            ..Overlay::default()
        }
    }

    /// What a terminal has to be sent for one of its rows to look like a
    /// row of a notice that says `text`, in a grid of `cols` columns: the
    /// text after a blank, on a row that is all in the plain colours the
    /// other way round.
    fn as_notice(text: &str, cols: usize) -> String {
        let blanks = cols - 1 - text.chars().count();
        format!("\x1b[7m {text}{}\x1b[0m", " ".repeat(blanks))
    }

    #[test]
    fn a_notice_is_shown_on_the_bottom_rows_from_edge_to_edge() {
        let grid = Size::new(20, 5);
        // Text on every row, and no cursor.
        let rows_above = "\x1b[?25l\x1b[1;1Haaaa\x1b[2;1Hbbbb\x1b[3;1Hcccc";
        let output = format!("{rows_above}\x1b[4;1Hdddddddddd\x1b[5;1Heeee");
        let Some(shown) = picture(grid, &output, &notice(["one", "and two"])) else {
            return;
        };
        // The same as when the shell has the lines on those rows, in its
        // plain colours the other way round.
        let (one, two) = (as_notice("one", 20), as_notice("and two", 20));
        let typed = format!("{rows_above}\x1b[4;1H{one}\x1b[5;1H{two}");
        let expected = picture(grid, &typed, &Overlay::default()).unwrap();
        assert!(shown == expected);

        // Neither a cursor nor a highlight shows on its rows, the shell's
        // cursor no more than the overlay's.
        let overlay = Overlay {
            cursor: Some((2, 4)),
            highlights: vec![run(3, 0..=19, Match)],
            ..notice(["one", "and two"])
        };
        let shown = picture(grid, &output, &overlay).unwrap();
        assert!(shown == expected);
        let on_a_row_of_it = output.replace("\x1b[?25l", "") + "\x1b[4;3H";
        let shown = picture(grid, &on_a_row_of_it, &notice(["one", "and two"])).unwrap();
        assert!(shown == expected);
    }

    #[test]
    fn a_line_of_a_notice_too_long_for_its_row_ends_in_an_ellipsis() {
        let grid = Size::new(10, 3);
        let long = notice(["abcdefghijklmnop", "fits well"]);
        let Some(shown) = picture(grid, "\x1b[?25l", &long) else {
            return;
        };
        // Ten cells: the blank, eight letters and the ellipsis.
        let (cut, whole) = (
            as_notice("abcdefgh\u{2026}", 10),
            as_notice("fits well", 10),
        );
        let typed = format!("\x1b[?25l\x1b[2;1H{cut}\x1b[3;1H{whole}");
        let expected = picture(grid, &typed, &Overlay::default()).unwrap();
        assert!(shown == expected);

        // A double-width character that the end of the row would cut in
        // half goes as a whole.
        let wide = notice(["abcdefg\u{4e16}\u{754c}"]);
        let shown = picture(grid, "\x1b[?25l", &wide).unwrap();
        let typed = format!("\x1b[?25l\x1b[3;1H{}", as_notice("abcdefg \u{2026}", 10));
        assert!(shown == picture(grid, &typed, &Overlay::default()).unwrap());
    }

    #[test]
    fn a_notice_that_comes_or_goes_repaints_its_rows_alone() {
        let Some((mut frame, mut terminal)) = frame_of(Size::new(20, 6)) else {
            return;
        };
        terminal.advance(b"\x1b[?25l\x1b[5;1Hunder it");
        draw(&mut frame, &mut terminal, &Overlay::default());
        let before = [row(&frame, 4), row(&frame, 5)];

        mark_everything(&mut frame);
        let two_lines = notice(["one", "two"]);
        assert!(is_stale(&frame, &two_lines));
        draw(&mut frame, &mut terminal, &two_lines);
        assert_eq!(repainted_rows(&frame), [4, 5]);
        assert_eq!(frame.painted, [rows_rect(&frame, 4..6)]);
        assert!(!is_stale(&frame, &two_lines));

        // The same notice again is no change, and another one is, on the
        // rows that either takes.
        mark_everything(&mut frame);
        draw(&mut frame, &mut terminal, &two_lines.clone());
        assert!(all(&frame.pixels, MARK));
        assert!(is_stale(&frame, &notice(["one", "2"])));
        draw(&mut frame, &mut terminal, &notice(["zero", "one", "two"]));
        assert_eq!(repainted_rows(&frame), [3, 4, 5]);
        mark_everything(&mut frame);
        draw(&mut frame, &mut terminal, &notice(["two"]));
        assert_eq!(repainted_rows(&frame), [3, 4, 5]);

        // Gone, it leaves the terminal's own rows as they were.
        mark_everything(&mut frame);
        assert!(is_stale(&frame, &Overlay::default()));
        draw(&mut frame, &mut terminal, &Overlay::default());
        assert_eq!(repainted_rows(&frame), [5]);
        draw(&mut frame, &mut terminal, &two_lines);
        assert!(row(&frame, 4) != before[0] && row(&frame, 5) != before[1]);
        draw(&mut frame, &mut terminal, &Overlay::default());
        assert!([row(&frame, 4), row(&frame, 5)] == before);
    }

    #[test]
    fn a_notice_stays_when_the_terminal_changes_the_rows_it_is_on() {
        let Some((mut frame, mut terminal)) = frame_of(Size::new(20, 4)) else {
            return;
        };
        terminal.advance(b"\x1b[?25l");
        let overlay = notice(["one", "two"]);
        draw(&mut frame, &mut terminal, &overlay);
        let before = [row(&frame, 2), row(&frame, 3)];

        // The rows are painted again, as they were.
        mark_everything(&mut frame);
        terminal.advance(b"\x1b[3;1Hcccccccccc\x1b[4;1Hdddddddddd");
        draw(&mut frame, &mut terminal, &overlay);
        assert_eq!(repainted_rows(&frame), [2, 3]);
        assert!([row(&frame, 2), row(&frame, 3)] == before);
    }

    #[test]
    fn a_notice_is_above_the_prompt_and_moves_when_that_comes_or_goes() {
        let grid = Size::new(20, 5);
        let both = Overlay {
            prompt: Some("/ab".to_owned()),
            ..notice(["one", "two"])
        };
        let Some(shown) = picture(grid, "", &both) else {
            return;
        };
        let (one, two) = (as_notice("one", 20), as_notice("two", 20));
        let typed = format!("\x1b[3;1H{one}\x1b[4;1H{two}\x1b[5;1H/ab");
        let expected = picture(grid, &typed, &Overlay::default()).unwrap();
        assert!(shown == expected);

        // With the prompt gone the notice is a row further down: three
        // rows change, the one it leaves among them.
        let (mut frame, mut terminal) = frame_of(grid).unwrap();
        terminal.advance(b"\x1b[?25l");
        draw(&mut frame, &mut terminal, &both);
        mark_everything(&mut frame);
        draw(&mut frame, &mut terminal, &notice(["one", "two"]));
        assert_eq!(repainted_rows(&frame), [2, 3, 4]);
        assert!(all(&row(&frame, 2), background()));
        mark_everything(&mut frame);
        draw(&mut frame, &mut terminal, &both);
        assert_eq!(repainted_rows(&frame), [2, 3, 4]);
    }

    #[test]
    fn a_notice_of_more_lines_than_there_are_rows_shows_its_last_ones() {
        let grid = Size::new(20, 2);
        let lines = notice(["one", "two", "three"]);
        let Some(shown) = picture(grid, "\x1b[?25l", &lines) else {
            return;
        };
        let (two, three) = (as_notice("two", 20), as_notice("three", 20));
        let typed = format!("\x1b[?25l\x1b[1;1H{two}\x1b[2;1H{three}");
        assert!(shown == picture(grid, &typed, &Overlay::default()).unwrap());

        // With a prompt on the one row that is left there is none of it.
        let grid = Size::new(20, 1);
        let with_prompt = Overlay {
            prompt: Some("/ab".to_owned()),
            ..lines
        };
        let shown = picture(grid, "", &with_prompt).unwrap();
        assert!(shown == picture(grid, "", &prompt("/ab")).unwrap());
    }

    #[test]
    fn control_characters_in_a_notice_do_nothing() {
        let grid = Size::new(30, 3);
        // What would clear the screen, turn the text red, move the cursor
        // and ring the bell, were it sent to a terminal as it is.
        let hostile = notice(["a\x1b[2J\x1b[41mb\r\n\tc\u{9b}5D\x07d"]);
        let Some(shown) = picture(grid, "text", &hostile) else {
            return;
        };
        let expected = picture(grid, "text", &notice(["a[2J[41mbc5Dd"])).unwrap();
        assert!(shown == expected);
    }

    /// Plain cells that show `text`, a cell to a character.
    pub fn plain(text: &str) -> Vec<Cell> {
        let cell = |ch| Cell {
            ch,
            ..Cell::default()
        };
        text.chars().map(cell).collect()
    }

    /// An overlay that is patches and nothing else: each is plain text
    /// shown from a column of a row on, given as (column, row, text).
    fn patched<const N: usize>(patches: [(u16, u16, &str); N]) -> Overlay {
        let mut overlay = Overlay::default();
        for (col, row, text) in patches {
            overlay.patches.add(col, row, &plain(text));
        }
        overlay
    }

    #[test]
    fn a_patch_shows_its_cells_in_place_of_the_terminals() {
        let grid = Size::new(20, 4);
        let output = "\x1b[?25l\x1b[2;1Habcdefghij";
        let overlay = patched([(2, 1, "XY"), (18, 3, "en")]);
        let Some(shown) = picture(grid, output, &overlay) else {
            return;
        };
        // The same as when the shell has those characters there itself.
        let typed = "\x1b[?25l\x1b[2;1HabXYefghij\x1b[4;19Hen";
        let expected = picture(grid, typed, &Overlay::default()).unwrap();
        assert!(shown == expected);
        assert!(shown != picture(grid, output, &Overlay::default()).unwrap());

        // What its cells are drawn with comes along.
        let bold = Cell {
            attrs: ferterm_core::Attrs::BOLD | ferterm_core::Attrs::UNDERLINE,
            ..plain("X")[0]
        };
        let mut overlay = Overlay::default();
        overlay.patches.add(2, 1, &[bold]);
        let shown = picture(grid, output, &overlay).unwrap();
        let typed = "\x1b[?25l\x1b[2;1Hab\x1b[1;4mX\x1b[0mdefghij";
        assert!(shown == picture(grid, typed, &Overlay::default()).unwrap());
    }

    #[test]
    fn a_highlight_sets_the_cells_of_a_patch_apart_as_it_does_the_terminals() {
        let grid = Size::new(20, 3);
        // An address from the fifth column of the second row on, with a
        // label of two keys on its start, one of them typed.
        let output = "\x1b[?25l\x1b[2;5Hhttp://x.y";
        let looks = vec![
            run(1, 4..=13, Hinted),
            run(1, 4..=4, LabelTyped),
            run(1, 5..=5, Label),
        ];
        let overlay = Overlay {
            highlights: looks.clone(),
            ..patched([(4, 1, "as")])
        };
        let Some(shown) = picture(grid, output, &overlay) else {
            return;
        };
        // The same as those highlights on a terminal that has the keys
        // there itself.
        let typed = "\x1b[?25l\x1b[2;5Hastp://x.y";
        let expected = picture(grid, typed, &highlights_of(looks)).unwrap();
        assert!(shown == expected);

        let (mut frame, mut terminal) = frame_of(grid).unwrap();
        let [tint, label] = [Hinted, Label].map(|kind| highlight_color(&mut frame, kind));
        terminal.advance(output.as_bytes());
        draw(&mut frame, &mut terminal, &overlay);
        for col in [4, 5] {
            let key = cell(&frame, col, 1);
            assert!(key.contains(&label) && !all(&key, label), "column {col}");
            assert!(none(&key, tint), "column {col}");
        }
        // The address shows from its third character on, tinted.
        let letter = cell(&frame, 6, 1);
        assert!(letter.contains(&tint) && !all(&letter, tint));
        assert!(all(&cell(&frame, 3, 1), background()));
        assert!(all(&cell(&frame, 14, 1), background()));
    }

    /// An overlay that is these highlights and nothing else.
    fn highlights_of(runs: Vec<Highlight>) -> Overlay {
        Overlay {
            highlights: runs,
            ..Overlay::default()
        }
    }

    #[test]
    fn a_patch_that_comes_changes_or_goes_repaints_its_rows_alone() {
        let Some((mut frame, mut terminal)) = frame_of(Size::new(20, 6)) else {
            return;
        };
        terminal.advance(b"\x1b[?25l\x1b[2;1Hunder it");
        draw(&mut frame, &mut terminal, &Overlay::default());
        let before = row(&frame, 1);

        mark_everything(&mut frame);
        let two = patched([(0, 1, "ab"), (5, 4, "cd")]);
        assert!(is_stale(&frame, &two));
        draw(&mut frame, &mut terminal, &two);
        assert_eq!(repainted_rows(&frame), [1, 4]);
        assert_eq!(
            frame.painted,
            [rows_rect(&frame, 1..2), rows_rect(&frame, 4..5)]
        );
        assert!(!is_stale(&frame, &two));

        // The same patches again are no change.
        mark_everything(&mut frame);
        draw(&mut frame, &mut terminal, &two.clone());
        assert!(all(&frame.pixels, MARK));

        // One as it was, one with another character, and a new one.
        let three = patched([(0, 1, "ab"), (5, 4, "cX"), (3, 5, "new")]);
        assert!(is_stale(&frame, &three));
        draw(&mut frame, &mut terminal, &three);
        assert_eq!(repainted_rows(&frame), [4, 5]);
        assert_eq!(frame.painted, [rows_rect(&frame, 4..6)]);
        // One a cell further along, and one gone.
        mark_everything(&mut frame);
        draw(
            &mut frame,
            &mut terminal,
            &patched([(1, 1, "ab"), (5, 4, "cX")]),
        );
        assert_eq!(repainted_rows(&frame), [1, 5]);
        assert!(all(&row(&frame, 5), background()));

        // Gone, they leave the terminal's own rows as they were.
        mark_everything(&mut frame);
        draw(&mut frame, &mut terminal, &Overlay::default());
        assert_eq!(repainted_rows(&frame), [1, 4]);
        assert!(row(&frame, 1) == before);
        assert!(all(&row(&frame, 4), background()));
    }

    #[test]
    fn many_patches_of_which_one_changes_repaint_one_row() {
        let grid = Size::new(40, 12);
        let Some((mut frame, mut terminal)) = frame_of(grid) else {
            return;
        };
        terminal.advance(b"\x1b[?25l");
        // Three labels on every row, as a screenful of hints has them.
        let labels = |changed: &str| {
            let mut overlay = Overlay::default();
            for row in 0..grid.rows {
                for col in [0, 13, 26] {
                    let keys = if (col, row) == (13, 7) { changed } else { "as" };
                    overlay.patches.add(col, row, &plain(keys));
                    overlay.highlights.push(run(row, col..=col + 1, Label));
                }
            }
            overlay
        };
        draw(&mut frame, &mut terminal, &labels("as"));
        mark_everything(&mut frame);
        draw(&mut frame, &mut terminal, &labels("ad"));
        assert_eq!(repainted_rows(&frame), [7]);
        assert_eq!(frame.painted, [rows_rect(&frame, 7..8)]);
    }

    #[test]
    fn a_patch_stays_when_the_terminal_changes_the_row_it_is_on() {
        let Some((mut frame, mut terminal)) = frame_of(Size::new(20, 4)) else {
            return;
        };
        terminal.advance(b"\x1b[?25l");
        let overlay = patched([(2, 1, "ab")]);
        draw(&mut frame, &mut terminal, &overlay);
        let before = [cell(&frame, 2, 1), cell(&frame, 3, 1)];

        // Text arrives under it and beside it.
        mark_everything(&mut frame);
        terminal.advance(b"\x1b[2;1Hcccccccccc");
        draw(&mut frame, &mut terminal, &overlay);
        assert_eq!(repainted_rows(&frame), [1]);
        assert!([cell(&frame, 2, 1), cell(&frame, 3, 1)] == before);
        assert!(!all(&cell(&frame, 4, 1), background()), "no text beside it");
    }

    #[test]
    fn patches_are_cut_off_at_the_edges_of_the_grid() {
        let Some((mut frame, mut terminal)) = frame_of(Size::new(20, 4)) else {
            return;
        };
        terminal.advance(b"\x1b[?25l");
        let overlay = patched([
            (18, 1, "abcdef"),
            // Not on the grid at all: right of it, below it, far from it.
            (20, 0, "x"),
            (0, 4, "x"),
            (u16::MAX, u16::MAX, "x"),
        ]);
        draw(&mut frame, &mut terminal, &overlay);
        assert!(all(&margins(&frame), background()));
        assert!(all(&row(&frame, 0), background()));
        assert!(all(&cell(&frame, 17, 1), background()));
        assert!(!all(&cell(&frame, 18, 1), background()));
        assert!(!all(&cell(&frame, 19, 1), background()));
        assert!(all(&row(&frame, 3), background()));

        // The same overlay over a terminal larger than the frame has cells
        // for, and when the frame has shrunk under it.
        let mut large = Terminal::new(Size::new(60, 12));
        large.advance(b"\x1b[?25l");
        draw(&mut frame, &mut large, &overlay);
        assert!(all(&margins(&frame), background()));
        assert!(!all(&cell(&frame, 19, 1), background()));
        let (width, height) = frame.size_of(Size::new(10, 3));
        frame.resize(width + 5, height + 3);
        draw(&mut frame, &mut large, &overlay);
        assert!(all(&below_strip(&frame), background()));
    }

    #[test]
    fn half_a_double_width_character_beside_a_patch_is_blank() {
        let grid = Size::new(10, 2);
        // `a`, a character on the second and third columns, `b`.
        let output = "\x1b[?25la\u{4e16}b";
        let Some(on_first_half) = picture(grid, output, &patched([(1, 0, "X")])) else {
            return;
        };
        let blank_after = picture(grid, "\x1b[?25laX b", &Overlay::default()).unwrap();
        assert!(on_first_half == blank_after);
        let on_second_half = picture(grid, output, &patched([(2, 0, "X")])).unwrap();
        let blank_before = picture(grid, "\x1b[?25la Xb", &Overlay::default()).unwrap();
        assert!(on_second_half == blank_before);
    }

    #[test]
    fn the_cursor_is_drawn_over_a_patch() {
        let grid = Size::new(20, 3);
        // The shell's cursor is on the second row, where a patch is.
        let overlay = patched([(0, 1, "abc")]);
        let Some(shown) = picture(grid, "\r\n", &overlay) else {
            return;
        };
        let typed = picture(grid, "\r\nabc\x1b[2;1H", &Overlay::default()).unwrap();
        assert!(shown == typed);

        // And so is the overlay's own.
        let with_cursor = Overlay {
            cursor: Some((2, 1)),
            ..overlay
        };
        let shown = picture(grid, "\r\n", &with_cursor).unwrap();
        let typed = picture(grid, "\r\nabc\x1b[2;3H", &Overlay::default()).unwrap();
        assert!(shown == typed);
    }

    #[test]
    fn the_rows_of_a_prompt_and_of_a_notice_show_no_patch() {
        let grid = Size::new(20, 5);
        let lines = Overlay {
            prompt: Some("/ab".to_owned()),
            ..notice(["one", "two"])
        };
        let mut both = lines.clone();
        for row in 0..5 {
            both.patches.add(1, row, &plain("patch"));
        }
        let Some(shown) = picture(grid, "", &both) else {
            return;
        };
        let mut above = lines;
        for row in 0..2 {
            above.patches.add(1, row, &plain("patch"));
        }
        assert!(shown == picture(grid, "", &above).unwrap());
    }

    /// An overlay with something of everything, most of it on few cells.
    fn full_overlay() -> Overlay {
        let mut overlay = Overlay {
            cursor: Some((1, 1)),
            highlights: vec![
                run(0, 0..=u16::MAX, Selection),
                run(1, 0..=3, Match),
                run(2, 1..=1, CurrentMatch),
                run(0, 0..=1, Label),
                run(1, 0..=u16::MAX, Listed),
            ],
            patches: Patches::new(),
            prompt: Some("/a prompt with \u{4e16} in it".to_owned()),
            notice: vec!["a notice with \u{4e16} in it".to_owned(), "!".to_owned()],
        };
        overlay.patches.add(0, 0, &plain("a patch that is long"));
        overlay.patches.add(1, 2, &plain("b"));
        overlay
    }

    #[test]
    fn an_overlay_stays_out_of_the_margins_of_the_smallest_grids() {
        let Some(mut frame) = frame() else { return };
        let with_prompt = full_overlay();
        let without = Overlay {
            prompt: None,
            ..full_overlay()
        };
        for grid in [(1, 1), (1, 3), (2, 1), (3, 2)].map(|(cols, rows)| Size::new(cols, rows)) {
            let (width, height) = frame.size_of(grid);
            frame.resize(width + 5, height + 3);
            // A terminal of the frame's grid, and one far too large for it.
            for size in [grid, Size::new(80, 24)] {
                let mut terminal = Terminal::new(size);
                terminal.advance("\u{4e16}\u{754c}xyz".as_bytes());
                for overlay in [&with_prompt, &without, &with_prompt] {
                    draw(&mut frame, &mut terminal, overlay);
                    assert!(all(&margins(&frame), background()), "{grid:?}");
                    let shown = below_strip(&frame);
                    assert!(!all(&shown, background()), "{grid:?} is blank");
                }
            }
        }
    }

    #[test]
    fn an_overlay_on_a_frame_too_small_for_a_cell_can_still_be_drawn() {
        let Some(mut frame) = frame() else { return };
        let overlay = full_overlay();
        for (width, height) in [(0, 0), (3, 2), (0, 9), (5, 0)] {
            frame.resize(width, height);
            let mut terminal = Terminal::new(frame.grid_size());
            draw(&mut frame, &mut terminal, &overlay);
            assert!(!is_stale(&frame, &overlay));
        }
    }

    #[test]
    fn a_frame_is_stale_until_it_has_drawn_the_overlay_asked_about() {
        let Some((mut frame, mut terminal)) = frame_of(Size::new(20, 4)) else {
            return;
        };
        let (none, cursor) = (Overlay::default(), cursor_at(1, 1));
        assert!(is_stale(&frame, &none), "a new frame shows nothing");

        draw(&mut frame, &mut terminal, &none);
        assert!(!is_stale(&frame, &none));
        assert!(is_stale(&frame, &cursor));

        draw(&mut frame, &mut terminal, &cursor);
        assert!(!is_stale(&frame, &cursor));
        assert!(!is_stale(&frame, &cursor.clone()));
        assert!(is_stale(&frame, &cursor_at(1, 2)));
        assert!(is_stale(&frame, &none));

        // Every part of an overlay counts.
        let full = full_overlay();
        draw(&mut frame, &mut terminal, &full);
        assert!(!is_stale(&frame, &full));
        let others = [
            Overlay {
                cursor: None,
                ..full.clone()
            },
            Overlay {
                highlights: full.highlights[1..].to_vec(),
                ..full.clone()
            },
            Overlay {
                patches: patched([(0, 0, "a patch that is long"), (1, 2, "c")]).patches,
                ..full.clone()
            },
            Overlay {
                prompt: Some("/another".to_owned()),
                ..full.clone()
            },
            Overlay {
                notice: full.notice[1..].to_vec(),
                ..full.clone()
            },
        ];
        for other in &others {
            assert!(is_stale(&frame, other), "{other:?}");
        }

        // An overlay that cannot be shown is still the one that was drawn.
        let outside = cursor_at(u16::MAX, u16::MAX);
        draw(&mut frame, &mut terminal, &outside);
        assert!(!is_stale(&frame, &outside));

        frame.resize(frame.width + 1, frame.height);
        assert!(is_stale(&frame, &outside));
        draw(&mut frame, &mut terminal, &outside);
        frame.set_font_px(20.0).unwrap();
        assert!(is_stale(&frame, &outside));
    }

    fn strip_color() -> u32 {
        pixel(Theme::default().strip)
    }

    /// Tabs with these titles and their numbers, as the strip is told of
    /// them.
    fn looks<const N: usize>(titles: [&str; N]) -> [TabLook<'_>; N] {
        titles.map(TabLook::titled)
    }

    #[test]
    fn the_strip_is_along_the_top_and_the_cells_start_below_it() {
        let Some((mut frame, mut terminal)) = frame_of(Size::new(60, 6)) else {
            return;
        };
        // A first row of inverse blanks, which paints every pixel of its
        // cells in the foreground colour, and no cursor.
        let light = pixel(Theme::default().foreground);
        terminal.advance(format!("\x1b[?25l\x1b[7m{}", " ".repeat(60)).as_bytes());
        draw(&mut frame, &mut terminal, &Overlay::default());

        // The strip is 38 pixels tall and as wide as the picture, and all
        // but its buttons' icons is its own colour.
        let strip = strip(&frame);
        assert_eq!(strip.len(), (frame.width * 38) as usize);
        let plain = strip.iter().filter(|&&pixel| pixel == strip_color());
        assert!(plain.count() * 10 > strip.len() * 9);
        for x in [0, frame.width - 1] {
            assert_eq!(area(&frame, x..x + 1, 0..38), [strip_color(); 38]);
            assert_eq!(area(&frame, x..x + 1, 38..39), [background()]);
        }

        // The cells start fifteen pixels below it and fifteen from the left
        // edge.
        assert!(all(&row(&frame, 0), light));
        assert_eq!(area(&frame, 15..16, 53..54), [light]);
        assert_eq!(area(&frame, 14..15, 53..54), [background()]);
        assert_eq!(area(&frame, 15..16, 52..53), [background()]);
        assert!(all(&row(&frame, 1), background()));
        assert!(all(&margins(&frame), background()));
    }

    #[test]
    fn what_the_terminal_and_the_overlay_change_leaves_the_strip_alone() {
        let Some((mut frame, mut terminal)) = frame_of(Size::new(60, 6)) else {
            return;
        };
        frame.set_tabs(looks(["FerTerm"]), 0);
        draw(&mut frame, &mut terminal, &Overlay::default());

        mark_everything(&mut frame);
        terminal.advance(b"text\r\nmore text\r\n");
        draw(&mut frame, &mut terminal, &Overlay::default());
        draw(&mut frame, &mut terminal, &cursor_at(3, 3));
        draw(&mut frame, &mut terminal, &full_overlay());
        assert!(!all(&below_strip(&frame), MARK), "nothing was drawn");
        assert!(all(&strip(&frame), MARK));
    }

    #[test]
    fn a_change_to_the_strip_repaints_the_strip_alone() {
        let Some((mut frame, mut terminal)) = frame_of(Size::new(60, 6)) else {
            return;
        };
        // Something of everything below the strip, to see that it stays.
        terminal.advance(b"text\r\nmore text");
        let overlay = full_overlay();
        frame.set_tabs(looks(["FerTerm"]), 0);

        let changes: [fn(&mut Frame); 7] = [
            |frame| frame.set_tabs(looks(["FerTerm [NORMAL]"]), 0),
            |frame| frame.mark_button(Some((Button::Maximize, Look::Hover))),
            |frame| frame.mark_button(Some((Button::Maximize, Look::Pressed))),
            |frame| frame.mark_button(Some((Button::Close, Look::Pressed))),
            |frame| frame.mark_button(None),
            |frame| frame.set_maximized(true),
            |frame| frame.set_maximized(false),
        ];
        for (index, change) in changes.iter().enumerate() {
            draw(&mut frame, &mut terminal, &overlay);
            let before = strip(&frame);
            mark_everything(&mut frame);
            change(&mut frame);
            assert!(is_stale(&frame, &overlay), "change {index}");
            draw(&mut frame, &mut terminal, &overlay);
            assert!(none(&strip(&frame), MARK), "change {index}");
            assert!(strip(&frame) != before, "change {index} does not show");
            assert!(all(&below_strip(&frame), MARK), "change {index}");
            assert!(!is_stale(&frame, &overlay));

            // What the strip already shows is no change.
            mark_everything(&mut frame);
            change(&mut frame);
            assert!(!is_stale(&frame, &overlay), "change {index}, made again");
            draw(&mut frame, &mut terminal, &overlay);
            assert!(all(&frame.pixels, MARK), "change {index}, made again");
        }
    }

    #[test]
    fn the_strip_is_the_same_whatever_the_size_of_the_terminals_text() {
        let Some((mut frame, mut terminal)) = frame_of(Size::new(60, 6)) else {
            return;
        };
        frame.set_tabs(looks(["FerTerm"]), 0);
        draw(&mut frame, &mut terminal, &Overlay::default());
        let before = strip(&frame);

        for font_px in [40.0, 72.0, 6.0] {
            frame.set_font_px(font_px).unwrap();
            draw(&mut frame, &mut terminal, &Overlay::default());
            assert!(strip(&frame) == before, "at {font_px}");
            // And the cells start where they did.
            let origin = (frame.layout.col_left(0), frame.layout.row_top(0));
            assert_eq!(origin, (15, 53), "at {font_px}");
        }
    }

    #[test]
    fn a_new_scale_changes_the_size_of_everything() {
        let Some((mut frame, mut terminal)) = frame_of(Size::new(60, 6)) else {
            return;
        };
        let plain = Overlay::default();
        frame.set_tabs(looks(["FerTerm"]), 0);
        draw(&mut frame, &mut terminal, &plain);
        let needed = frame.size_of(Size::new(60, 6));

        // The scale it has is no change.
        frame.set_scale(1.0).unwrap();
        assert!(!is_stale(&frame, &plain));

        frame.set_scale(2.0).unwrap();
        assert!(is_stale(&frame, &plain));
        // In the same pixels there is a strip twice as tall, twice the
        // space, and room for fewer cells of twice the size.
        assert_eq!(frame.layout.strip_height(), 76);
        let origin = (frame.layout.col_left(0), frame.layout.row_top(0));
        assert_eq!(origin, (30, 106));
        let grid = frame.grid_size();
        assert!((25..=30).contains(&grid.cols) && grid.rows <= 2, "{grid:?}");
        let (width, height) = frame.size_of(Size::new(60, 6));
        assert!(width > needed.0 * 19 / 10 && height > needed.1 * 19 / 10);

        mark_everything(&mut frame);
        draw(&mut frame, &mut terminal, &plain);
        assert!(none(&frame.pixels, MARK));
        assert_eq!(strip(&frame).len(), (frame.width * 76) as usize);
        assert!(all(&margins(&frame), background()));
    }

    #[test]
    fn a_place_in_the_picture_is_an_edge_a_part_of_the_strip_or_below_it() {
        let Some((mut frame, _)) = frame_of(Size::new(60, 6)) else {
            return;
        };
        let (right, bottom) = (frame.width - 1, frame.height - 1);
        let at = |frame: &Screen, x: u32, y: u32| frame.target_at(f64::from(x), f64::from(y));
        let close = Some(Target::Strip(Part::Button(Button::Close)));
        assert_eq!(at(&frame, 200, 16), Some(Target::Strip(Part::Grip)));
        assert_eq!(at(&frame, right - 20, 16), close);
        assert_eq!(at(&frame, 200, 100), Some(Target::Between));
        assert_eq!(at(&frame, right, 0), Some(Target::Edge(Edge::TopRight)));
        assert_eq!(at(&frame, 200, bottom), Some(Target::Edge(Edge::Bottom)));
        assert_eq!(at(&frame, right + 1, 16), None);
        assert_eq!(frame.target_at(-1.0, 16.0), None);

        // A maximised window has no edges.
        frame.set_maximized(true);
        assert_eq!(at(&frame, right, 0), close);
        assert_eq!(at(&frame, 200, bottom), Some(Target::Between));
        frame.set_maximized(false);
        assert_eq!(at(&frame, right, 0), Some(Target::Edge(Edge::TopRight)));

        // The buttons follow the right edge of the picture, and everything
        // follows the scale.
        frame.resize(400, 300);
        assert_eq!(at(&frame, 380, 16), close);
        assert_eq!(at(&frame, right - 20, 16), None);
        frame.set_scale(2.0).unwrap();
        assert_eq!(at(&frame, 380, 50), close);
        assert_eq!(at(&frame, 20, 75), Some(Target::Strip(Part::Grip)));
        assert_eq!(at(&frame, 20, 76), Some(Target::Between));

        // What is in the strip is where the strip has it, from the moment
        // it is told and before any of it is drawn: the buttons for a new
        // tab and for the profiles, and the tabs before them.
        let button = |button| Some(Target::Strip(Part::Button(button)));
        frame.resize(1000, 300);
        assert_eq!(at(&frame, 60, 50), button(Button::NewTab));
        assert_eq!(at(&frame, 100, 50), button(Button::Profiles));
        frame.set_scale(1.0).unwrap();
        frame.resize(916, 300);
        assert_eq!(at(&frame, 20, 16), button(Button::NewTab));
        assert_eq!(at(&frame, 50, 16), button(Button::Profiles));
        frame.set_tabs(looks(["one", "two", "three"]), 0);
        // Three tabs of 194 pixels share what the other buttons leave.
        assert_eq!(at(&frame, 20, 16), button(Button::Tab(0)));
        assert_eq!(at(&frame, 165, 10), button(Button::TabClose(0)));
        assert_eq!(at(&frame, 581, 31), button(Button::Tab(2)));
        assert_eq!(at(&frame, 582, 16), button(Button::NewTab));
        assert_eq!(at(&frame, 620, 16), button(Button::Profiles));
        assert_eq!(at(&frame, 658, 16), Some(Target::Strip(Part::Grip)));
        assert_eq!(at(&frame, 740, 16), button(Button::Settings));
        assert_eq!(at(&frame, 581, 38), Some(Target::Between));
        // An edge comes before a tab as before anything else.
        assert_eq!(at(&frame, 200, 2), Some(Target::Edge(Edge::Top)));
        frame.set_tabs(looks(["one"]), 0);
        assert_eq!(at(&frame, 199, 16), button(Button::Tab(0)));
        assert_eq!(at(&frame, 200, 16), button(Button::NewTab));
        assert_eq!(at(&frame, 300, 16), Some(Target::Strip(Part::Grip)));
    }

    #[test]
    fn the_tabs_are_the_strips_to_paint_and_nothing_below_it_is_for_them() {
        let Some((mut frame, mut terminal)) = frame_of(Size::new(100, 6)) else {
            return;
        };
        terminal.advance(b"text\r\nmore text");
        let overlay = full_overlay();
        frame.set_tabs(looks(["one"]), 0);
        draw(&mut frame, &mut terminal, &overlay);
        let titled = strip(&frame);

        let changes: [fn(&mut Frame); 5] = [
            |frame| frame.set_tabs(looks(["one", "two"]), 0),
            |frame| frame.set_tabs(looks(["one", "two"]), 1),
            |frame| frame.set_tabs(looks(["one", "two", "three"]), 1),
            |frame| frame.mark_button(Some((Button::Tab(0), Look::Hover))),
            |frame| frame.mark_button(Some((Button::NewTab, Look::Pressed))),
        ];
        for (index, change) in changes.iter().enumerate() {
            let before = strip(&frame);
            mark_everything(&mut frame);
            change(&mut frame);
            assert!(is_stale(&frame, &overlay), "change {index}");
            draw(&mut frame, &mut terminal, &overlay);
            assert!(none(&strip(&frame), MARK), "change {index}");
            assert!(strip(&frame) != before, "change {index} does not show");
            assert!(all(&below_strip(&frame), MARK), "change {index}");

            // What the strip already shows is no change.
            mark_everything(&mut frame);
            change(&mut frame);
            assert!(!is_stale(&frame, &overlay), "change {index}, made again");
            draw(&mut frame, &mut terminal, &overlay);
            assert!(all(&frame.pixels, MARK), "change {index}, made again");
        }

        // With one tab again, the strip is as it was with it.
        frame.mark_button(None);
        frame.set_tabs(looks(["one"]), 0);
        draw(&mut frame, &mut terminal, &overlay);
        assert!(strip(&frame) == titled);
    }

    /// All of the picture, as a rectangle.
    fn everything(frame: &Screen) -> Rect {
        Rect {
            left: 0,
            top: 0,
            width: frame.width,
            height: frame.height,
        }
    }

    /// The pixels that the cells of the grid rows `rows` take, as a
    /// rectangle.
    pub fn rows_rect(frame: &Screen, rows: Range<u32>) -> Rect {
        let cols = u32::from(frame.grid_size().cols);
        let (across, down) = (across(frame, 0..cols), down(frame, rows));
        Rect {
            left: across.start as i32,
            top: down.start as i32,
            width: across.end - across.start,
            height: down.end - down.start,
        }
    }

    #[test]
    fn a_draw_says_which_pixels_it_painted() {
        let Some((mut frame, mut terminal)) = frame_of(Size::new(20, 6)) else {
            return;
        };
        let plain = Overlay::default();
        // All of a picture that is new.
        terminal.advance(b"\x1b[?25l");
        draw(&mut frame, &mut terminal, &plain);
        assert_eq!(frame.painted, [everything(&frame)]);

        // None when nothing has changed.
        draw(&mut frame, &mut terminal, &plain);
        assert_eq!(frame.painted, []);

        // The cells of one row: a letter appears on the third.
        terminal.advance(b"\x1b[3;1Hx");
        draw(&mut frame, &mut terminal, &plain);
        assert_eq!(frame.painted, [rows_rect(&frame, 2..3)]);

        // Rows that are apart, each by itself.
        terminal.advance(b"\x1b[1;1Ha\x1b[5;1Hb");
        draw(&mut frame, &mut terminal, &plain);
        let apart = [rows_rect(&frame, 0..1), rows_rect(&frame, 4..5)];
        assert_eq!(frame.painted, apart);

        // Rows that follow one another, as one: here all of them, which
        // is what a screen that scrolls comes to.
        terminal.advance(b"\x1b[1;1H1\x1b[2;1H2\x1b[3;1H3\x1b[4;1H4\x1b[5;1H5\x1b[6;1H6");
        draw(&mut frame, &mut terminal, &plain);
        assert_eq!(frame.painted, [rows_rect(&frame, 0..6)]);

        // The rows an overlay changes, like those a terminal does.
        draw(&mut frame, &mut terminal, &cursor_at(3, 1));
        assert_eq!(frame.painted, [rows_rect(&frame, 1..2)]);
        draw(&mut frame, &mut terminal, &prompt("/"));
        let rows = [rows_rect(&frame, 1..2), rows_rect(&frame, 5..6)];
        assert_eq!(frame.painted, rows);
        draw(&mut frame, &mut terminal, &plain);
        assert_eq!(frame.painted, [rows_rect(&frame, 5..6)]);

        // The strip, and nothing below it.
        frame.set_tabs(looks(["another title"]), 0);
        draw(&mut frame, &mut terminal, &plain);
        let strip = Rect {
            height: frame.layout.strip_height(),
            ..everything(&frame)
        };
        assert_eq!(frame.painted, [strip]);

        // And all of it again when all of it has changed.
        frame.set_font_px(20.0).unwrap();
        draw(&mut frame, &mut terminal, &plain);
        assert_eq!(frame.painted, [everything(&frame)]);
        frame.resize(frame.width + 9, frame.height + 4);
        draw(&mut frame, &mut terminal, &plain);
        assert_eq!(frame.painted, [everything(&frame)]);
    }

    #[test]
    fn pixels_that_have_lost_the_picture_are_painted_all_over() {
        let grid = Size::new(20, 6);
        let Some((mut frame, mut terminal)) = frame_of(grid) else {
            return;
        };
        terminal.advance(b"some\r\ntext");
        let overlay = full_overlay();
        draw(&mut frame, &mut terminal, &overlay);
        let before = frame.pixels.clone();

        // Nothing has changed that the frame could know of: it is whoever
        // lends the pixels that says they are not those of before.
        frame.lose();
        assert!(!is_stale(&frame, &overlay));
        draw(&mut frame, &mut terminal, &overlay);
        assert!(frame.pixels == before);
        assert_eq!(frame.painted, [everything(&frame)]);

        // From then on they are kept again.
        mark_everything(&mut frame);
        draw(&mut frame, &mut terminal, &overlay);
        assert!(all(&frame.pixels, MARK));
        assert_eq!(frame.painted, []);

        // Lost along with a change, the picture is the one a new frame
        // paints of the same terminal.
        terminal.advance(b"\x1b[4;1Hmore");
        frame.lose();
        draw(&mut frame, &mut terminal, &overlay);
        assert_eq!(frame.painted, [everything(&frame)]);
        let output = "some\r\ntext\x1b[4;1Hmore";
        assert!(frame.pixels == picture(grid, output, &overlay).unwrap());
    }

    #[test]
    fn a_draw_keeps_to_the_memory_it_is_lent() {
        let Some((mut frame, mut terminal)) = frame_of(Size::new(20, 4)) else {
            return;
        };
        let overlay = full_overlay();
        let (width, height) = (frame.width as usize, frame.height as usize);
        let mut lend = |memory: &mut [u32], frame: &mut Screen| {
            let pixels = Pixels {
                memory,
                current: false,
            };
            let view = alone(frame, &overlay);
            frame.frame.draw(pixels, [(view, &mut terminal)], &[]);
        };

        // More than the picture takes: what is behind it is left alone.
        let mut long = vec![MARK; width * height + 2 * width + 3];
        lend(&mut long, &mut frame);
        assert!(none(&long[..width * height], MARK));
        assert!(all(&long[width * height..], MARK));

        // Less: the rows of the picture that fit whole are painted.
        let mut short = vec![MARK; width * (height - 9) + 3];
        lend(&mut short, &mut frame);
        assert!(none(&short[..width * (height - 9)], MARK));
        assert!(all(&short[width * (height - 9)..], MARK));
        assert!(short[..width * (height - 9)] == long[..width * (height - 9)]);

        // And none at all.
        lend(&mut [], &mut frame);
        lend(&mut [MARK; 5], &mut frame);
    }

    #[test]
    fn a_frame_shorter_than_its_strip_shows_as_much_of_the_strip_as_fits() {
        let Some(mut frame) = frame() else { return };
        frame.resize(300, 10);
        let mut terminal = Terminal::new(frame.grid_size());
        terminal.advance(b"x");
        mark_everything(&mut frame);
        draw(&mut frame, &mut terminal, &full_overlay());
        assert!(none(&frame.pixels, MARK));
        assert_eq!(area(&frame, 100..101, 0..10), [strip_color(); 10]);
    }
}
