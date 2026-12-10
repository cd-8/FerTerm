//! What changes how everything in a frame is drawn, while the frame is
//! there: its colours and its fonts.
//!
//! Both are set at the start, and both change when the user picks another
//! colour scheme or has changed them in the config file. The text in the
//! frame is drawn by renderers that a size, a scale, fonts and colours are
//! built into, none of which can be changed afterwards, so another renderer
//! is made, as for another size of text, and put in place of the one that
//! was there. Nothing that was painted can be kept then: the next draw
//! paints it all.

use std::io;

use super::{Frame, renderer};
use crate::render::{Fonts, Theme};

impl Frame {
    /// Changes the colours of everything in the frame: the cells of the
    /// terminals, the space around them, the lines between panes and the
    /// strip. Does nothing when given the colours it has. The size of a cell
    /// stays as it was, so [`Frame::grid_size`] does too. On an error the
    /// frame keeps drawing as before.
    pub fn set_theme(&mut self, theme: Theme) -> io::Result<()> {
        if theme == *self.renderer.theme() {
            return Ok(());
        }
        // Both follow the colours or neither does.
        let text = renderer(&self.fonts, self.font_px, self.scale, theme.clone())?;
        self.strip.set_theme(self.scale, &theme)?;
        self.renderer = text;
        self.stale = true;
        Ok(())
    }

    /// Changes the fonts all of the frame's text is drawn in, which changes
    /// the size of a cell and so [`Frame::grid_size`], as another font size
    /// does. The colours stay as they were. On an error the frame keeps
    /// drawing as before.
    ///
    /// The fonts are not compared: one that is given is used, and it is for
    /// the caller to ask only when what the fonts are made of has changed.
    pub fn set_fonts(&mut self, fonts: Fonts) -> io::Result<()> {
        let theme = self.renderer.theme().clone();
        // Both follow the fonts or neither does.
        let text = renderer(&fonts, self.font_px, self.scale, theme)?;
        self.strip.set_fonts(self.scale, fonts.clone())?;
        self.renderer = text;
        self.fonts = fonts;
        self.lay_out();
        Ok(())
    }
}
