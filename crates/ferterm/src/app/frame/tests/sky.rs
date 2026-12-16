//! Tests of the sky that a theme with a sun paints behind the text.

use super::*;
use crate::render::Sun;
use std::collections::HashSet;

/// Solar's colours, with its sun.
fn sunny() -> Theme {
    Theme {
        foreground: Rgb(0xF3, 0xE9, 0xDC),
        background: Rgb(0x0E, 0x17, 0x16),
        cursor: Rgb(0xE0, 0x8E, 0x4C),
        strip: Rgb(0x18, 0x23, 0x20),
        sun: Some(Sun {
            tint: Rgb(0x6F, 0xA8, 0x94),
            tint_deep: Rgb(0x3E, 0x6B, 0x5E),
            light: Rgb(0xFF, 0x88, 0x2A),
            light_soft: Rgb(0xFF, 0xBA, 0x70),
            light_pale: Rgb(0xFF, 0xDA, 0xA8),
            light_deep: Rgb(0xD2, 0x58, 0x24),
            light_ember: Rgb(0x96, 0x42, 0x28),
        }),
        ..Theme::default()
    }
}

/// A frame of `grid` cells in [`sunny`] colours, as [`frame_of`] makes one.
fn sunny_frame(grid: Size) -> Option<(Screen, Terminal)> {
    let (mut frame, terminal) = frame_of(grid)?;
    frame.set_theme(sunny()).unwrap();
    Some((frame, terminal))
}

/// Whether each of red, green and blue of `pixel` is within `by` of
/// `color`'s.
fn near(pixel: u32, color: Rgb, by: i32) -> bool {
    let Rgb(red, green, blue) = color;
    let channels = [(16, red), (8, green), (0, blue)];
    channels
        .iter()
        .all(|&(shift, channel)| ((pixel >> shift & 0xFF) as i32 - i32::from(channel)).abs() <= by)
}

/// Whether `pixels` are of many colours, as the grain of a sky makes them.
fn grainy(pixels: &[u32]) -> bool {
    pixels.iter().collect::<HashSet<_>>().len() > 20
}

#[test]
fn the_sky_is_behind_the_text_and_around_it_and_the_strip_is_a_panel_over_it() {
    let Some((mut frame, mut terminal)) = sunny_frame(Size::new(40, 12)) else {
        return;
    };
    // Two inverse blanks, which are all foreground, and a word.
    terminal.advance(b"\x1b[7m  \x1b[0m\r\nhello");
    draw(&mut frame, &mut terminal, &Overlay::default());
    let theme = sunny();

    assert!(grainy(&margins(&frame)));
    assert!(grainy(&cell(&frame, 20, 6)));
    // What has a colour of its own is that colour, over the sky or not.
    assert!(all(&cell(&frame, 1, 0), pixel(theme.foreground)));
    let edge = area(&frame, 0..1, 0..frame.layout.strip_height());
    assert!(grainy(&edge));
    assert!(edge.iter().all(|&pixel| near(pixel, theme.strip, 24)));
}

#[test]
fn a_cell_that_is_blank_again_shows_the_sky_it_showed() {
    let Some((mut frame, mut terminal)) = sunny_frame(Size::new(40, 12)) else {
        return;
    };
    draw(&mut frame, &mut terminal, &Overlay::default());
    let blank = row(&frame, 3);

    terminal.advance(b"\x1b[4;1Hsome text and \x1b[44mmore\x1b[0m");
    draw(&mut frame, &mut terminal, &Overlay::default());
    assert!(row(&frame, 3) != blank);
    // The line erased, and the cursor back where it was, so as not to be
    // on it.
    terminal.advance(b"\x1b[2K\x1b[H");
    draw(&mut frame, &mut terminal, &Overlay::default());
    assert!(row(&frame, 3) == blank);
}

#[test]
fn the_sky_stays_where_it_is_while_the_text_scrolls_over_it() {
    let Some((mut frame, mut terminal)) = sunny_frame(Size::new(40, 12)) else {
        return;
    };
    draw(&mut frame, &mut terminal, &Overlay::default());
    let right = |frame: &Screen| area(frame, across(frame, 30..40), down(frame, 2..10));
    let before = right(&frame);

    terminal.advance("x\r\n".repeat(30).as_bytes());
    draw(&mut frame, &mut terminal, &Overlay::default());
    assert!(right(&frame) == before);
}

#[test]
fn the_sky_is_painted_again_for_another_size_or_scale_and_not_kept_without_a_sun() {
    let Some((mut frame, mut terminal)) = sunny_frame(Size::new(40, 12)) else {
        return;
    };
    let theme = sunny();
    draw(&mut frame, &mut terminal, &Overlay::default());
    let margins_at_first = margins(&frame);

    // A canvas paints no sky of another size than its own, so the margins
    // would be the plain background if it were not painted again.
    let (width, height) = (frame.width, frame.height);
    frame.resize(width + 40, height + 30);
    draw(&mut frame, &mut terminal, &Overlay::default());
    assert!(grainy(&margins(&frame)));
    frame.set_scale(2.0).unwrap();
    draw(&mut frame, &mut terminal, &Overlay::default());
    assert!(grainy(&margins(&frame)));

    frame
        .set_theme(Theme {
            sun: None,
            ..theme.clone()
        })
        .unwrap();
    draw(&mut frame, &mut terminal, &Overlay::default());
    assert!(all(&margins(&frame), pixel(theme.background)));
    assert!(frame.sky.is_none());

    // The same scene is the same sky.
    frame.set_scale(1.0).unwrap();
    frame.resize(width, height);
    frame.set_theme(theme).unwrap();
    draw(&mut frame, &mut terminal, &Overlay::default());
    assert!(margins(&frame) == margins_at_first);
}
