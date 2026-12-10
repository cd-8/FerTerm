//! Tests of what changes the look of a frame that is there: its colours
//! and its fonts.

use super::*;

/// A theme that differs from the default in every colour that a picture of
/// the strip, the cells and the space around them shows.
fn other_theme() -> Theme {
    Theme {
        foreground: Rgb(0x10, 0x20, 0x30),
        background: Rgb(0xF0, 0xE0, 0xD0),
        cursor: Rgb(0xAA, 0x00, 0x55),
        strip: Rgb(0x30, 0x60, 0x90),
        strip_text: Rgb(0xE0, 0xE0, 0x20),
        ..Theme::default()
    }
}

/// Two inverse blanks, which are all foreground, and on the next row the
/// cursor after two letters.
const SHOWING: &[u8] = b"\x1b[7m  \x1b[0m\r\nab";

#[test]
fn a_new_theme_repaints_everything_in_the_new_colours() {
    let Some((mut frame, mut terminal)) = frame_of(Size::new(40, 12)) else {
        return;
    };
    terminal.advance(SHOWING);
    draw(&mut frame, &mut terminal, &Overlay::default());
    let grid = frame.grid_size();
    mark_everything(&mut frame);

    let theme = other_theme();
    frame.set_theme(theme.clone()).unwrap();
    // The size of a cell is the same, and so is the grid.
    assert_eq!(frame.grid_size(), grid);
    draw(&mut frame, &mut terminal, &Overlay::default());
    assert!(none(&frame.pixels, MARK));
    assert!(all(&margins(&frame), pixel(theme.background)));
    assert!(all(&cell(&frame, 1, 0), pixel(theme.foreground)));
    assert!(all(&cell(&frame, 2, 1), pixel(theme.cursor)));
    assert!(all(&cell(&frame, 3, 1), pixel(theme.background)));
    let edge = area(&frame, 0..1, 0..frame.layout.strip_height());
    assert!(all(&edge, pixel(theme.strip)));
}

#[test]
fn a_frame_given_a_theme_is_as_one_made_with_it() {
    let Some(fonts) = usual_fonts() else { return };
    let mut changed = frame_in(fonts.clone(), Theme::default());
    let mut made = frame_in(fonts, other_theme());
    changed.set_theme(other_theme()).unwrap();
    let picture = |frame: &mut Screen| {
        let (width, height) = frame.size_of(Size::new(30, 8));
        frame.resize(width + 5, height + 3);
        frame.set_tabs([TabLook::titled("Sphinx of black quartz")], 0);
        let mut terminal = Terminal::new(frame.grid_size());
        terminal.advance(b"\x1b[7m  \x1b[0m\r\nhello \x1b[31mred\x1b[0m");
        draw(frame, &mut terminal, &Overlay::default());
        frame.pixels.clone()
    };
    // The strip's text is in the strip's new colours too.
    assert!(picture(&mut changed) == picture(&mut made));
}

#[test]
fn a_theme_the_frame_has_already_changes_nothing() {
    let Some((mut frame, mut terminal)) = frame_of(Size::new(20, 4)) else {
        return;
    };
    draw(&mut frame, &mut terminal, &Overlay::default());
    assert!(!is_stale(&frame, &Overlay::default()));
    frame.set_theme(Theme::default()).unwrap();
    assert!(!is_stale(&frame, &Overlay::default()));
    // Another theme is a draw that is due, and the same one again is not
    // another.
    frame.set_theme(other_theme()).unwrap();
    assert!(is_stale(&frame, &Overlay::default()));
    draw(&mut frame, &mut terminal, &Overlay::default());
    frame.set_theme(other_theme()).unwrap();
    assert!(!is_stale(&frame, &Overlay::default()));
}

#[test]
fn the_text_stays_where_it_was_in_a_new_theme_and_keeps_the_size_of_the_text() {
    let Some((mut frame, _)) = frame_of(Size::new(20, 4)) else {
        return;
    };
    frame.set_font_px(20.0).unwrap();
    let (grid, strip) = (frame.grid_size(), frame.layout.strip_height());
    frame.set_theme(other_theme()).unwrap();
    assert_eq!(frame.grid_size(), grid);
    assert_eq!(frame.layout.strip_height(), strip);
    // Another size of text afterwards is in the new colours too.
    frame.set_font_px(24.0).unwrap();
    assert_eq!(*frame.renderer.theme(), other_theme());
}

#[test]
fn new_fonts_are_drawn_in_for_the_terminal_and_the_strip_and_keep_the_colours() {
    let (Some(file), Some(mut usual)) = (font_file(), frame()) else {
        return;
    };
    let fonts = Fonts::from_file(&file).unwrap();
    let mut changed = frame_in(usual_fonts().unwrap(), other_theme());
    let mut made = frame_in(fonts.clone(), other_theme());
    changed.set_fonts(fonts).unwrap();
    // What a frame shows of a title and of a line in a terminal.
    let drawn = |frame: &mut Screen| {
        frame.resize(600, 300);
        frame.set_tabs([TabLook::titled("Sphinx")], 0);
        let mut terminal = Terminal::new(frame.grid_size());
        terminal.advance(b"\x1b[?25lSphinx of black quartz");
        draw(frame, &mut terminal, &Overlay::default());
        (strip(frame), below_strip(frame))
    };
    let after = drawn(&mut changed);
    assert!(after == drawn(&mut made));
    // The letters of another font look different, in the strip too.
    let before = drawn(&mut usual);
    assert!(after.0 != before.0, "the title is in the usual font");
    assert!(after.1 != before.1, "the terminal is in the usual font");
    assert_eq!(*changed.renderer.theme(), other_theme());
}

#[test]
fn new_fonts_have_the_frame_laid_out_again_and_everything_repainted() {
    let (Some(file), Some((mut frame, mut terminal))) = (font_file(), frame_of(Size::new(20, 4)))
    else {
        return;
    };
    draw(&mut frame, &mut terminal, &Overlay::default());
    mark_everything(&mut frame);
    frame.set_fonts(Fonts::from_file(&file).unwrap()).unwrap();
    assert!(is_stale(&frame, &Overlay::default()));
    // The grid is that of the cells of the new fonts, in the same window.
    let (width, height) = (frame.width(), frame.height());
    let grid = frame.grid_size();
    let mut terminal = Terminal::new(grid);
    draw(&mut frame, &mut terminal, &Overlay::default());
    assert!(none(&frame.pixels, MARK));
    assert_eq!((frame.width(), frame.height()), (width, height));
    let (needed_width, needed_height) = frame.size_of(grid);
    assert!(needed_width <= width && needed_height <= height);
}
