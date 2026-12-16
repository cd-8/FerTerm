//! The sky that a sun look paints behind its text: a low sun in the
//! bottom-right corner breaking through haze over a tinted sky, with film
//! grain over all of it.
//!
//! It is the scene of the author's tracker for its looks whose scene is the
//! sun (tracker-next's `index.css`, the `.sun-*` rules), painted the way a
//! browser paints those rules, layer by layer, and checked against a
//! browser's own picture of them. Two things are its own. The sun is
//! dimmer, since text goes over it here and the tracker's sun is too bright
//! to read on: where the sky would be brighter than [`KNEE`] once the grain
//! is over it, it is brought down toward [`BRIGHTEST`], keeping its hue,
//! and its centre is not paler than the rest of it, which at that
//! brightness would be grey.
//! And the grain is noise of its own, made to be as strong and as fine as
//! the browser's.
//!
//! Painting it is the costly part, so it is done once for a size of picture
//! and kept, as a [`Sky`], by a few threads at once, each painting some of
//! its rows. A canvas that is given one paints the theme's
//! background as that sky, and the strip as a panel over it.

use std::num::NonZero;
use std::sync::OnceLock;
use std::thread;

use super::color::Rgb;

#[cfg(test)]
mod tests;

/// The colours a sun look paints its sky in, besides the sky itself, which
/// is the theme's background. Their names are the tracker's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sun {
    /// The sky's own glow, in the top-left corner, and the same deeper.
    pub tint: Rgb,
    pub tint_deep: Rgb,
    /// The sun, to its centre.
    pub light: Rgb,
    /// Pale rays and haze.
    pub light_soft: Rgb,
    /// The palest haze.
    pub light_pale: Rgb,
    /// The sun's outer ring.
    pub light_deep: Rgb,
    /// Where the sun's glow fades into the sky.
    pub light_ember: Rgb,
}

/// What a sky is painted from: everything that decides its pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Scene {
    pub sun: Sun,
    /// The sky itself, which is the colour of what lies behind text that
    /// asks for no background: where a canvas is to paint this colour, it
    /// paints the sky.
    pub background: Rgb,
    /// The colour of the panel over the sky that the strip is: where a
    /// canvas is to paint this colour, it paints the sky with a panel of
    /// this colour over it.
    pub panel: Rgb,
    /// The size of the picture in pixels.
    pub width: u32,
    pub height: u32,
    /// The scale of the display, where 1.0 is 100%. The grain is coarser
    /// and stronger on a display of a large scale, as the tracker's is on
    /// a sharp screen, where fine grain all but disappears.
    pub scale: f64,
}

/// A sky painted for a picture of one size.
pub struct Sky {
    scene: Scene,
    /// One pixel of `0x00RRGGBB` for each of the picture, in rows from the
    /// top.
    pixels: Vec<u32>,
    /// The panel's own grain: see [`Grain`].
    grain: Grain,
}

impl Sky {
    /// Paints the sky of `scene`, which takes some milliseconds for a
    /// picture the size of a screen.
    pub fn paint(scene: Scene) -> Sky {
        let grain = Grain::new(scene.scale);
        let pixels = Layers::new(&scene).paint(&grain);
        Sky {
            scene,
            pixels,
            grain,
        }
    }

    /// What the sky was painted from.
    pub fn scene(&self) -> &Scene {
        &self.scene
    }

    /// The width and height of the picture it was painted for.
    pub(super) fn size(&self) -> (u32, u32) {
        (self.scene.width, self.scene.height)
    }

    /// The colour that the sky stands in for.
    pub(super) fn background(&self) -> Rgb {
        self.scene.background
    }

    /// The colour that the sky with a panel over it stands in for.
    pub(super) fn panel(&self) -> Rgb {
        self.scene.panel
    }

    /// The pixels of the sky in row `row`, in the columns `columns`. Both
    /// must be inside the picture.
    pub(super) fn row(&self, row: usize, columns: std::ops::Range<usize>) -> &[u32] {
        let start = row * self.scene.width as usize;
        &self.pixels[start + columns.start..start + columns.end]
    }

    /// Paints into `target` what lies at row `row`, in the columns that
    /// start at `first`, as the panel over the sky: the sky with the
    /// panel's colour over it, which lets a little of the sky through, and
    /// the panel's grain over that, as the tracker's panels have.
    pub(super) fn paint_panel(&self, row: usize, first: usize, target: &mut [u32]) {
        let sky = self.row(row, first..first + target.len());
        let panel = self.scene.panel;
        for (offset, (pixel, &behind)) in target.iter_mut().zip(sky).enumerate() {
            let behind = Rgb((behind >> 16) as u8, (behind >> 8) as u8, behind as u8);
            let color = behind.mix(panel, PANEL);
            let fleck = self.grain.fleck(first + offset, row);
            let Rgb(red, green, blue) = color.mix(Rgb(fleck, fleck, fleck), self.grain.panel);
            *pixel = u32::from(red) << 16 | u32::from(green) << 8 | u32::from(blue);
        }
    }
}

/// How much of the panel over the sky is the panel's colour, out of 255:
/// the tracker's panels are nine tenths of theirs.
const PANEL: u8 = 230;

/// The luminance, as for the contrast of text, that no pixel of the sky
/// reaches: on it the text of the Solar look has a contrast of 5.
const BRIGHTEST: f32 = 0.12;

/// The luminance up to which a pixel of the sky is as the tracker has it.
/// Above it a pixel is brought down gradually, toward [`BRIGHTEST`], so
/// that no edge shows where that starts. At 100% scale all but the sun is
/// below it; at a larger scale the grain lightens the sky so much that the
/// sky's glow in the top-left corner is a little above it too.
const KNEE: f32 = 0.09;

/// Every so many pixels each way the layers are worked out at 100% scale,
/// and as many more as the scale is larger, and the pixels between take
/// what lies between. Nothing in them changes much over so few pixels: the
/// rays, which change the most, are blurred over as many.
const STEP: f64 = 4.0;

/// The most threads that paint a sky at once, and the fewest rows that one
/// of them paints.
const THREADS: usize = 8;
const BAND: usize = 64;

/// Where the sun is, as parts of the width and the height of the picture.
const SUN: (f32, f32) = (0.86, 0.96);

/// How far the rays are blurred, in pixels at 100% scale.
const RAY_BLUR: f32 = 4.0;

/// The display scale from which the grain is the coarser kind.
const COARSE_SCALE: f64 = 1.5;

/// The layers of the sky, worked out for one size of picture, in the order
/// they go on: each over those before it.
struct Layers {
    width: u32,
    height: u32,
    /// The sky, as red, green and blue from 0 to 1.
    sky: [f32; 3],
    /// The sky's own glow in the top-left corner: the tracker's `sun-tint`.
    tint: [Patch; 3],
    /// Long tilted bands of warm air between the sun and the sky: the
    /// tracker's `sun-haze`. Their places are those of a picture a quarter
    /// larger each way, turned 13 degrees anticlockwise, and `haze_place`
    /// turns a place of the picture into one of that.
    haze: [Patch; 4],
    /// The sine and cosine of those 13 degrees.
    haze_turn: (f32, f32),
    /// Rays of the sun: three uneven sets of thin wedges.
    rays: [Rays; 3],
    /// How far the rays are blurred, in pixels.
    ray_blur: f32,
    /// Every so many pixels each way the layers are worked out: see
    /// [`STEP`].
    step: usize,
    /// The sun itself, and its glow.
    glow: Glow,
    /// Where the sun is, in pixels.
    sun: (f32, f32),
    /// A hundredth of the longer side, in pixels: the unit the tracker
    /// sizes the sun's layers in (`vmax`).
    vmax: f32,
}

impl Layers {
    fn new(scene: &Scene) -> Layers {
        let Sun {
            tint,
            tint_deep,
            light,
            light_soft,
            light_pale,
            light_deep,
            light_ember,
        } = scene.sun;
        let (width, height) = (scene.width as f32, scene.height as f32);
        let vmax = width.max(height) / 100.0;
        // The tracker's `radial-gradient(rx ry at x y, color / alpha,
        // transparent fade)`, with x and y as parts of a frame of the size
        // given, and the radii in vmax.
        let patch = |color: Rgb,
                     alpha: f32,
                     (x, y): (f32, f32),
                     (rx, ry): (f32, f32),
                     fade: f32,
                     (frame_width, frame_height): (f32, f32)| Patch {
            color: rgb(color),
            alpha,
            center: (x * frame_width, y * frame_height),
            inverse_radii: (1.0 / (rx * vmax), 1.0 / (ry * vmax)),
            fade,
        };
        let picture = (width, height);
        let haze_frame = (1.5 * width, 1.5 * height);
        let turn = 13f32.to_radians();
        Layers {
            width: scene.width,
            height: scene.height,
            sky: rgb(scene.background),
            tint: [
                patch(tint_deep, 0.24, (1.0, 0.0), (60.0, 40.0), 0.7, picture),
                patch(tint_deep, 0.32, (0.3, 0.06), (45.0, 35.0), 0.7, picture),
                patch(tint, 0.34, (0.0, 0.0), (75.0, 60.0), 0.7, picture),
            ],
            haze: [
                patch(
                    light_pale,
                    0.06,
                    (0.72, 0.64),
                    (55.0, 5.0),
                    0.72,
                    haze_frame,
                ),
                patch(
                    light_ember,
                    0.18,
                    (0.5, 0.84),
                    (70.0, 8.0),
                    0.72,
                    haze_frame,
                ),
                patch(
                    light_deep,
                    0.2,
                    (0.58, 0.77),
                    (80.0, 11.0),
                    0.72,
                    haze_frame,
                ),
                patch(light_soft, 0.1, (0.64, 0.71), (62.0, 7.0), 0.72, haze_frame),
            ],
            haze_turn: (turn.sin(), turn.cos()),
            rays: [
                Rays::new(light_pale, 0.08, 4.1, 4.7, 17.9),
                Rays::new(light, 0.13, 1.3, 2.1, 7.3),
                Rays::new(light_soft, 0.16, 0.0, 0.9, 3.1),
            ],
            ray_blur: RAY_BLUR * scene.scale as f32,
            step: (STEP * scene.scale).round().max(STEP) as usize,
            glow: Glow::new(light, light_deep, light_ember),
            sun: (SUN.0 * width, SUN.1 * height),
            vmax,
        }
    }

    /// The pixels of the sky, with `grain` over it: bands of rows, each
    /// painted by a thread of its own.
    fn paint(&self, grain: &Grain) -> Vec<u32> {
        let (width, height) = (self.width as usize, self.height as usize);
        let mut pixels = vec![0; width * height];
        if pixels.is_empty() {
            return pixels;
        }
        let threads = thread::available_parallelism().map_or(1, NonZero::get);
        let threads = threads.min(THREADS).min(height.div_ceil(BAND));
        // Whole steps of rows, so that each band starts on a row of the
        // layers.
        let band = height.div_ceil(threads).next_multiple_of(self.step);
        thread::scope(|scope| {
            for (index, rows) in pixels.chunks_mut(band * width).enumerate() {
                scope.spawn(move || self.paint_band(grain, index * band, rows));
            }
        });
        pixels
    }

    /// Paints `pixels`, which are whole rows of the picture from row `top`
    /// on, a row of the layers being every `step` rows from there.
    ///
    /// The layers are worked out at every `step` pixels each way, a row of
    /// those at a time, and the pixels between them take what lies between,
    /// so that no more than two such rows are kept.
    fn paint_band(&self, grain: &Grain, top: usize, pixels: &mut [u32]) {
        let (width, step) = (self.width as usize, self.step);
        let curves = Curves::get();
        // One more than covers the width, for the pixels after the last.
        let samples = width.div_ceil(step) + 1;
        let mut above = vec![[0.0; 3]; samples];
        let mut below = vec![[0.0; 3]; samples];
        // The layers on one row of pixels, at every `step` along it.
        let mut between = vec![[0.0; 3]; samples];
        let per_step = 1.0 / step as f32;
        self.sample_row(top, &mut above);
        for (index, rows) in pixels.chunks_mut(step * width).enumerate() {
            let first = top + index * step;
            self.sample_row(first + step, &mut below);
            for (down, row) in rows.chunks_mut(width).enumerate() {
                let y = first + down;
                let part = down as f32 * per_step;
                for (layers, (upper, lower)) in between.iter_mut().zip(above.iter().zip(&below)) {
                    *layers = lerp3(*upper, *lower, part);
                }
                for (sample, run) in row.chunks_mut(step).enumerate() {
                    let (from, to) = (between[sample], between[sample + 1]);
                    for (offset, pixel) in run.iter_mut().enumerate() {
                        let x = sample * step + offset;
                        let layers = lerp3(from, to, offset as f32 * per_step);
                        *pixel = dimmed(grain.over(layers, x, y), curves);
                    }
                }
            }
            std::mem::swap(&mut above, &mut below);
        }
    }

    /// Works out the layers at every `step` pixels along row `y`.
    fn sample_row(&self, y: usize, samples: &mut [[f32; 3]]) {
        let y = y as f32 + 0.5;
        for (index, sample) in samples.iter_mut().enumerate() {
            let x = (index * self.step) as f32 + 0.5;
            *sample = self.at(x, y);
        }
    }

    /// The sky at the point (x, y) of the picture, without the grain.
    fn at(&self, x: f32, y: f32) -> [f32; 3] {
        let mut color = self.sky;
        for patch in &self.tint {
            color = over(color, patch.color, patch.alpha_at(x, y));
        }
        let (haze_x, haze_y) = self.haze_place(x, y);
        for patch in &self.haze {
            color = over(color, patch.color, patch.alpha_at(haze_x, haze_y));
        }
        let (dx, dy) = (x - self.sun.0, y - self.sun.1);
        let distance = (dx * dx + dy * dy).sqrt();
        // Clockwise from straight up, as a conic gradient's angles are.
        let angle = atan2(dx, -dy).to_degrees();
        let angle = if angle < 0.0 { angle + 360.0 } else { angle };
        color = screen(color, self.rays_at(distance, angle));
        screen(color, self.glow.at(distance / self.vmax))
    }

    /// Where the point (x, y) of the picture is in the frame of the haze:
    /// one a quarter larger than the picture each way, turned 13 degrees
    /// anticlockwise about the middle.
    fn haze_place(&self, x: f32, y: f32) -> (f32, f32) {
        let (width, height) = (self.width as f32, self.height as f32);
        let (dx, dy) = (x - width / 2.0, y - height / 2.0);
        let (sin, cos) = self.haze_turn;
        (
            cos * dx - sin * dy + 0.75 * width,
            sin * dx + cos * dy + 0.75 * height,
        )
    }

    /// The light of the rays at `distance` pixels from the sun, at `angle`
    /// degrees clockwise from straight up, with its alpha in it. The rays
    /// are blurred over `ray_blur` pixels, which across a ray is so many
    /// degrees fewer the further from the sun, and they fade with distance
    /// and with direction, the way light breaks through gaps in cloud.
    fn rays_at(&self, distance: f32, angle: f32) -> [f32; 3] {
        let reach = REACH.at(distance / self.vmax);
        if reach <= 0.0 {
            return [0.0; 3];
        }
        let from_below = if angle < 180.0 {
            angle + 180.0
        } else {
            angle - 180.0
        };
        let strength = reach * DIRECTIONS.at(from_below);
        // A blur of a box over a width that has the spread of a Gaussian
        // of this deviation, which looks the same.
        let blur = (self.ray_blur / distance).to_degrees() * 12f32.sqrt();
        let mut light = [0.0; 3];
        for rays in &self.rays {
            let lit = rays.lit(angle, blur);
            for (channel, color) in light.iter_mut().zip(rays.light) {
                *channel += color * lit * strength;
            }
        }
        light
    }
}

/// A patch of colour that fades out from its centre in an ellipse: the
/// tracker's `radial-gradient(rx ry at x y, color / alpha, transparent
/// fade)`.
struct Patch {
    color: [f32; 3],
    alpha: f32,
    center: (f32, f32),
    inverse_radii: (f32, f32),
    /// The part of the way to the ellipse at which it has faded out.
    fade: f32,
}

impl Patch {
    fn alpha_at(&self, x: f32, y: f32) -> f32 {
        let across = (x - self.center.0) * self.inverse_radii.0;
        let down = (y - self.center.1) * self.inverse_radii.1;
        let square = across * across + down * down;
        // Most of the picture is outside most patches, and needs no root.
        if square >= self.fade * self.fade {
            return 0.0;
        }
        self.alpha * (1.0 - square.sqrt() / self.fade)
    }
}

/// A set of rays: wedges from the sun `lit` degrees wide, one every
/// `period` degrees from `start` on, in a light with its alpha in it.
struct Rays {
    light: [f32; 3],
    start: f32,
    lit: f32,
    period: f32,
}

impl Rays {
    fn new(color: Rgb, alpha: f32, start: f32, lit: f32, period: f32) -> Rays {
        Rays {
            light: rgb(color).map(|channel| channel * alpha),
            start,
            lit,
            period,
        }
    }

    /// How much of the part of the sky that is `blur` degrees wide about
    /// `angle` is in the rays, from 0 to 1.
    fn lit(&self, angle: f32, blur: f32) -> f32 {
        let (lit, period) = (self.lit, self.period);
        // Over many periods, which the sun's centre is, where the blur is
        // endless, it is as lit as the rays are on the whole.
        if blur >= 50.0 * period {
            return lit / period;
        }
        // Multiplied by, which is quicker than dividing.
        let per_period = 1.0 / period;
        let phase = angle - self.start;
        let phase = phase - floor(phase * per_period) * period;
        // How many degrees of rays there are from the start of the rays
        // at `phase` to `to`.
        let lit_until = |to: f32| {
            let periods = floor(to * per_period);
            periods * lit + (to - periods * period).min(lit)
        };
        let half = blur / 2.0;
        (lit_until(phase + half) - lit_until(phase - half)) / blur
    }
}

/// The sun and its glow, from its centre out: a colour with its alpha in
/// it for every so many `vmax` from the centre, mixed as the tracker's
/// browser mixes the stops of its gradient, in Oklab.
struct Glow {
    /// The colour at every `GLOW_STEP` vmax from the centre.
    light: Vec<[f32; 3]>,
}

/// How far apart, in vmax, the colours of the glow are worked out.
const GLOW_STEP: f32 = 0.125;

impl Glow {
    fn new(light: Rgb, deep: Rgb, ember: Rgb) -> Glow {
        let (light, deep, ember) = (rgb(light), rgb(deep), rgb(ember));
        // The tracker's `sun-glow`: how far from the centre in vmax, the
        // colour and its alpha. Its centre is paler, a hot white that only
        // shows as brighter than the rest of the sun, and the sun is dimmed
        // here to one brightness all over: a paler centre would be a grey
        // patch, so the sun is its light colour to the centre.
        let stops = [
            (0.0, light, 1.0),
            (4.6, light, 0.92),
            (9.0, light, 0.94),
            (16.0, mix_oklab(light, deep, 0.28), 0.74),
            (27.0, deep, 0.52),
            (40.0, ember, 0.32),
            (55.0, ember, 0.12),
            (74.0, ember, 0.0),
        ];
        let end = stops[stops.len() - 1].0;
        let count = (end / GLOW_STEP) as usize + 1;
        let light = (0..count)
            .map(|index| {
                let at = index as f32 * GLOW_STEP;
                let next = stops.iter().position(|stop| stop.0 >= at).unwrap_or(0);
                let (from, to) = (stops[next.saturating_sub(1)], stops[next]);
                let part = if to.0 > from.0 {
                    (at - from.0) / (to.0 - from.0)
                } else {
                    0.0
                };
                // The colours mix with their alphas in them, as a browser
                // mixes the stops of a gradient.
                let (lab_from, lab_to) = (oklab(from.1), oklab(to.1));
                let alpha = from.2 + (to.2 - from.2) * part;
                if alpha <= 0.0 {
                    return [0.0; 3];
                }
                let lab: [f32; 3] = std::array::from_fn(|channel| {
                    let mixed =
                        lab_from[channel] * from.2 * (1.0 - part) + lab_to[channel] * to.2 * part;
                    mixed / alpha
                });
                from_oklab(lab).map(|channel| channel * alpha)
            })
            .collect();
        Glow { light }
    }

    /// The glow at `distance` vmax from the centre of the sun.
    fn at(&self, distance: f32) -> [f32; 3] {
        let place = distance / GLOW_STEP;
        let index = place as usize;
        match (self.light.get(index), self.light.get(index + 1)) {
            (Some(&near), Some(&far)) => lerp3(near, far, place - index as f32),
            _ => [0.0; 3],
        }
    }
}

/// How strong the rays are with distance from the sun, in vmax: the
/// tracker's radial mask of `sun-rays`.
const REACH: Stops = Stops(&[(0.0, 0.35), (9.0, 1.0), (22.0, 0.6), (68.0, 0.0)]);

/// How strong the rays are in each direction, in degrees clockwise from
/// straight down: the tracker's conic mask of `sun-rays`.
const DIRECTIONS: Stops = Stops(&[
    (0.0, 0.3),
    (14.0, 1.0),
    (31.0, 0.15),
    (43.0, 0.85),
    (52.0, 1.0),
    (66.0, 0.1),
    (79.0, 0.7),
    (90.0, 0.25),
    (360.0, 0.3),
]);

/// Values at points, with what lies between them in between, and the first
/// before them all and the last after.
struct Stops(&'static [(f32, f32)]);

impl Stops {
    fn at(&self, at: f32) -> f32 {
        let stops = self.0;
        let next = stops.partition_point(|&(place, _)| place < at);
        match (
            next.checked_sub(1).map(|index| stops[index]),
            stops.get(next),
        ) {
            (Some((from, low)), Some(&(to, high))) => {
                low + (high - low) * (at - from) / (to - from)
            }
            (None, Some(&(_, value))) | (Some((_, value)), None) => value,
            (None, None) => 0.0,
        }
    }
}

/// The film grain over the sky, and over the panel of the strip.
///
/// There are two kinds of it, as the tracker has. Specks change the colour
/// under them, more where it is brighter: grey noise laid over it as a
/// browser's `overlay` blend lays it. Flecks are grey noise over all of it,
/// faintly, which keeps the dark corners from looking flat. Both are drawn
/// from tiles of noise that repeat.
///
/// Each speck and each fleck is one pixel, which at 100% scale is as coarse
/// as the tracker's are on such a screen, and as strong. At a larger scale
/// they are about two pixels across, and much stronger: otherwise they all
/// but disappear, as the tracker's do on a sharp screen if not made so.
struct Grain {
    specks: Vec<u8>,
    flecks: Vec<u8>,
    /// How much the specks change the colour, and how much the flecks are
    /// of the sky and of the panel, from 0 to 1, and out of 255.
    overlay: f32,
    dust: f32,
    panel: u8,
}

/// The side of a tile of noise, in pixels: a power of two.
const TILE: usize = 256;

impl Grain {
    fn new(scale: f64) -> Grain {
        let coarse = scale >= COARSE_SCALE;
        let (overlay, dust) = if coarse { (0.84, 0.16) } else { (0.3, 0.08) };
        Grain {
            // How far the noise strays from the middle grey, in light:
            // what makes the grain as strong as the browser's.
            specks: noise_tile(0x5EC5, 0.2, coarse),
            flecks: noise_tile(0xF1EC, 0.15, coarse),
            overlay,
            dust,
            panel: (dust * 255.0).round() as u8,
        }
    }

    /// The fleck at pixel (x, y), as a grey.
    fn fleck(&self, x: usize, y: usize) -> u8 {
        self.flecks[(y % TILE) * TILE + x % TILE]
    }

    /// `color`, as red, green and blue from 0 to 1, at pixel (x, y) with
    /// the grain over it.
    fn over(&self, color: [f32; 3], x: usize, y: usize) -> [f32; 3] {
        let at = (y % TILE) * TILE + x % TILE;
        let speck = f32::from(self.specks[at]) / 255.0;
        let fleck = f32::from(self.flecks[at]) / 255.0;
        color.map(|value| {
            let laid = if value < 0.5 {
                2.0 * value * speck
            } else {
                1.0 - 2.0 * (1.0 - value) * (1.0 - speck)
            };
            let value = value + self.overlay * (laid - value);
            (value + self.dust * (fleck - value)).clamp(0.0, 1.0)
        })
    }
}

/// A tile of grey noise: a grey for each pixel, about the middle grey in
/// light and straying from it by `spread`, as red, green and blue for a
/// screen. Coarse noise is blurred a little, which makes its grains about
/// two pixels across.
fn noise_tile(seed: u32, spread: f32, coarse: bool) -> Vec<u8> {
    let count = TILE * TILE;
    let mut noise: Vec<f32> = (0..count as u32)
        .map(|index| {
            // Four even draws from one hash, added, which is near enough a
            // normal draw, and scaled so that it strays by 1.
            let hash = mix_bits(index ^ seed.wrapping_mul(0x9E37_79B9));
            let draws = hash.to_le_bytes().map(|byte| f32::from(byte) / 255.0);
            (draws.iter().sum::<f32>() - 2.0) * 3f32.sqrt()
        })
        .collect();
    if coarse {
        // Each grain with a fifth of each of its neighbours, along the rows
        // and down the columns, round the tile's edges.
        const SIDE: f32 = 0.2;
        let mut blurred = vec![0.0; count];
        for (index, value) in blurred.iter_mut().enumerate() {
            let (x, y) = (index % TILE, index / TILE);
            let at = |x: usize| noise[y * TILE + x % TILE];
            *value = at(x + TILE - 1) * SIDE + at(x) + at(x + 1) * SIDE;
        }
        for (index, value) in noise.iter_mut().enumerate() {
            let (x, y) = (index % TILE, index / TILE);
            let at = |y: usize| blurred[(y % TILE) * TILE + x];
            // Back to straying by 1.
            let spread = 1.0 + 2.0 * SIDE * SIDE;
            *value = (at(y + TILE - 1) * SIDE + at(y) + at(y + 1) * SIDE) / spread;
        }
    }
    noise
        .into_iter()
        .map(|value| (to_srgb((0.5 + spread * value).clamp(0.0, 1.0)) * 255.0).round() as u8)
        .collect()
}

/// Scatters the bits of `value`: "lowbias32", by Chris Wellons.
fn mix_bits(mut value: u32) -> u32 {
    value ^= value >> 16;
    value = value.wrapping_mul(0x7FEB_352D);
    value ^= value >> 15;
    value = value.wrapping_mul(0x846C_A68B);
    value ^ (value >> 16)
}

/// The pixel of `color`, as red, green and blue from 0 to 1, brought down
/// toward [`BRIGHTEST`] where it is brighter than [`KNEE`], keeping its
/// hue.
fn dimmed(color: [f32; 3], curves: &Curves) -> u32 {
    let pixel = pixel_of(color);
    let light =
        [pixel >> 16, pixel >> 8, pixel].map(|channel| curves.linear[channel as u8 as usize]);
    let luminance = 0.2126 * light[0] + 0.7152 * light[1] + 0.0722 * light[2];
    if luminance <= KNEE {
        return pixel;
    }
    // Up from the knee as steeply as below it at first, and then less and
    // less, so that no pixel reaches the brightest.
    let room = BRIGHTEST - KNEE;
    let above = (luminance - KNEE) / room;
    let brought = KNEE + room * above / (1.0 + above * above).sqrt();
    pixel_of(light.map(|channel| curves.srgb(channel * brought / luminance)))
}

/// [`to_linear`] and [`to_srgb`] worked out ahead, for the millions of
/// pixels of a sky.
struct Curves {
    /// The light of each of the 256 values of a channel of a pixel.
    linear: [f32; 256],
    /// The channel of a colour for a screen for each of `SRGB_STEPS` values
    /// of light, evenly from 0 to 1.
    srgb: Vec<f32>,
}

/// So many values of light that no two next to each other are a 255th
/// apart as a colour for a screen.
const SRGB_STEPS: usize = 4096;

impl Curves {
    fn get() -> &'static Curves {
        static CURVES: OnceLock<Curves> = OnceLock::new();
        CURVES.get_or_init(|| Curves {
            linear: std::array::from_fn(|value| to_linear(value as f32 / 255.0)),
            srgb: (0..SRGB_STEPS)
                .map(|step| to_srgb(step as f32 / (SRGB_STEPS - 1) as f32))
                .collect(),
        })
    }

    /// `to_srgb(light)`, for light from 0 to 1.
    fn srgb(&self, light: f32) -> f32 {
        let place = light.clamp(0.0, 1.0) * (SRGB_STEPS - 1) as f32;
        // Rounded as `pixel_of` rounds.
        self.srgb[(place + 0.5) as usize]
    }
}

/// A pixel of `0x00RRGGBB` for `color`, as red, green and blue from 0 to 1.
/// Each is rounded by adding a half and cutting off what is after the
/// point, which for a value that is not below 0 is what `f32::round` does,
/// in a fraction of the time: it calls on a library for that where the
/// processor is not known to have an instruction for it.
fn pixel_of(color: [f32; 3]) -> u32 {
    color
        .iter()
        .fold(0, |pixel, &value| pixel << 8 | (value * 255.0 + 0.5) as u32)
}

/// The largest whole number that is not above `value`, as `f32::floor`
/// gives it for a value well within the range of an `i32`, and for the same
/// reason as [`pixel_of`] rounds as it does.
fn floor(value: f32) -> f32 {
    let cut = value as i32 as f32;
    if cut > value { cut - 1.0 } else { cut }
}

/// `color` with `top` over it, `alpha` of the way.
fn over(color: [f32; 3], top: [f32; 3], alpha: f32) -> [f32; 3] {
    lerp3(color, top, alpha)
}

/// `color` with `light`, which has its alpha in it, laid over it as a
/// browser's `screen` blend lays it: lighter everywhere it is not black.
fn screen(color: [f32; 3], light: [f32; 3]) -> [f32; 3] {
    std::array::from_fn(|channel| color[channel] + light[channel] * (1.0 - color[channel]))
}

fn lerp3(from: [f32; 3], to: [f32; 3], part: f32) -> [f32; 3] {
    std::array::from_fn(|channel| from[channel] + (to[channel] - from[channel]) * part)
}

/// A colour as red, green and blue from 0 to 1.
fn rgb(Rgb(red, green, blue): Rgb) -> [f32; 3] {
    [red, green, blue].map(|channel| f32::from(channel) / 255.0)
}

/// The angle of the point (x, y) from the x axis toward the y axis, in
/// radians, as `f32::atan2` gives it, to within 0.00001, and in a fraction
/// of its time.
fn atan2(y: f32, x: f32) -> f32 {
    use std::f32::consts::{FRAC_PI_2, PI};
    let (across, up) = (x.abs(), y.abs());
    if across == 0.0 && up == 0.0 {
        return 0.0;
    }
    let steep = up > across;
    let ratio = if steep { across / up } else { up / across };
    // Hastings's polynomial for the arctangent from 0 to 1.
    let square = ratio * ratio;
    let mut angle = ratio
        * (0.999_977_26
            + square
                * (-0.332_623_47
                    + square
                        * (0.193_543_46
                            + square
                                * (-0.116_432_87
                                    + square * (0.052_653_32 - square * 0.011_721_2)))));
    if steep {
        angle = FRAC_PI_2 - angle;
    }
    if x < 0.0 {
        angle = PI - angle;
    }
    if y < 0.0 { -angle } else { angle }
}

/// A channel of a colour for a screen as one of light, both from 0 to 1.
fn to_linear(value: f32) -> f32 {
    if value <= 0.04045 {
        value / 12.92
    } else {
        ((value + 0.055) / 1.055).powf(2.4)
    }
}

/// The other way.
fn to_srgb(value: f32) -> f32 {
    if value <= 0.003_130_8 {
        value * 12.92
    } else {
        1.055 * value.powf(1.0 / 2.4) - 0.055
    }
}

/// A colour in Oklab: lightness and two axes of hue.
fn oklab(color: [f32; 3]) -> [f32; 3] {
    let [red, green, blue] = color.map(to_linear);
    let long = (0.412_221_46 * red + 0.536_332_55 * green + 0.051_445_995 * blue).cbrt();
    let middle = (0.211_903_5 * red + 0.680_699_5 * green + 0.107_396_96 * blue).cbrt();
    let short = (0.088_302_46 * red + 0.281_718_85 * green + 0.629_978_7 * blue).cbrt();
    [
        0.210_454_26 * long + 0.793_617_8 * middle - 0.004_072_047 * short,
        1.977_998_5 * long - 2.428_592_2 * middle + 0.450_593_7 * short,
        0.025_904_037 * long + 0.782_771_77 * middle - 0.808_675_77 * short,
    ]
}

/// The other way, as a colour for a screen, within its range.
fn from_oklab([lightness, a, b]: [f32; 3]) -> [f32; 3] {
    let long = (lightness + 0.396_337_78 * a + 0.215_803_76 * b).powi(3);
    let middle = (lightness - 0.105_561_346 * a - 0.063_854_17 * b).powi(3);
    let short = (lightness - 0.089_484_18 * a - 1.291_485_5 * b).powi(3);
    [
        4.076_741_7 * long - 3.307_711_6 * middle + 0.230_969_94 * short,
        -1.268_438 * long + 2.609_757_4 * middle - 0.341_319_38 * short,
        -0.004_196_086_3 * long - 0.703_418_6 * middle + 1.707_614_7 * short,
    ]
    .map(|channel| to_srgb(channel.clamp(0.0, 1.0)))
}

/// The colour `part` of the way from `from` to `to`, mixed in Oklab.
fn mix_oklab(from: [f32; 3], to: [f32; 3], part: f32) -> [f32; 3] {
    from_oklab(lerp3(oklab(from), oklab(to), part))
}
