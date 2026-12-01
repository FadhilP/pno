use std::io::{Read, Write};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;

use crate::model::Staff;
use crate::perform::{Performance, Played, TICKS_PER_QUARTER};
use crate::sheet::{self, Place, Sheet, TimedBar};

const FPS: f64 = 60.0;
// The sizes in pixels below are for a frame of BASE_HEIGHT rows; `Size` scales them to the frame.
const BASE_HEIGHT: f64 = 1080.0;
const KEYBOARD_HEIGHT: f64 = 260.0;
// The system of the sheet takes at most this part of the frame.
const SHEET_PART: f64 = 0.3;
// A note falls from the top of the frame to the keyboard in this time.
const SECONDS_SHOWN: f64 = 3.0;
// The video starts this long before the music, so that the first notes fall.
const LEAD_IN: f64 = 2.0;
// The video goes on this long after the music, so that the last notes ring and the end is not abrupt.
const TAIL: f64 = 2.0;
// A note ends this long before the next note on its key, so that the eye sees two notes.
const REPEAT_GAP: f64 = 0.04;
const LOWEST_KEY: u8 = 21;
const HIGHEST_KEY: u8 = 108;
const WHITE_KEYS: f64 = 52.0;

// The frame size of the video.
#[derive(Clone, Copy, PartialEq, Eq, Default, clap::ValueEnum)]
pub enum Resolution {
    // 1920×1080
    #[default]
    Hd,
    // 2560×1440
    #[value(name = "2k")]
    Qhd,
}

// The frame in pixels, with the sizes that depend on it.
#[derive(Clone, Copy)]
struct Size {
    width: usize,
    height: usize,
    scale: f64,
    keyboard: usize,
    black_key: usize,
    glow_cell: usize,
    // A thin line: 1 pixel at BASE_HEIGHT.
    line: usize,
}

impl Size {
    fn new(r: Resolution) -> Size {
        let height = match r {
            Resolution::Hd => 1080,
            Resolution::Qhd => 1440,
        };
        let scale = height as f64 / BASE_HEIGHT;
        let rows = |v: f64| ((v * scale).round() as usize).max(1);
        let keyboard = rows(KEYBOARD_HEIGHT);
        Size {
            width: height * 16 / 9,
            height,
            scale,
            keyboard,
            black_key: keyboard * 62 / 100,
            glow_cell: rows(GLOW_CELL),
            line: rows(1.0),
        }
    }

    fn px(self, v: f64) -> f64 {
        v * self.scale
    }

    fn rows(self, v: usize) -> usize {
        ((v as f64 * self.scale).round() as usize).max(1)
    }
}

pub type Rgb = [u8; 3];
const BACKGROUND: Rgb = [24, 24, 28];
// The --background picture is darkened to this level, so that the notes stand out, unless
// --background-level gives another.
pub const BACKDROP_LEVEL: f64 = 0.45;

pub struct Background<'a> {
    pub file: &'a Path,
    pub level: f64,
}
const SHADOW: Rgb = [0, 0, 0];
const LINE: Rgb = [255, 255, 255];
const OCTAVE_LINE_TINT: f64 = 0.09;
const BAR_LINE_TINT: f64 = 0.12;
// The press of the pedal, the band while it is down, and the strip above the keyboard.
const PEDAL_MARK: Rgb = [200, 210, 230];
const PEDAL_TINT: f64 = 0.02;
const PEDAL_EDGE: usize = 1;
const PEDAL_STRIP: usize = 2;
// The pedal lines unless --pedal-level gives another.
pub const PEDAL_LINE_TINT: f64 = 0.38;

const NOTE_RADIUS: f64 = 7.0;
const NOTE_LINE: f64 = 2.5;
const NOTE_EDGE_LIGHT: f64 = 0.55;
// The brightness of the outline; lower gives a thinner halo.
const NOTE_EDGE_LEVEL: f64 = 0.6;
// The light inside a note: a base level, and a glow along the inside of its edge.
const NOTE_FILL: f64 = 0.06;
const NOTE_INNER_GLOW: f64 = 0.35;
const NOTE_INNER_REACH: f64 = 10.0;
// The darkening inside a note, so that it reads on a bright background.
const NOTE_BACKING: f64 = 0.2;

// The colours of the key surfaces; the light on the keys (`light_keys`) scales them.
const WHITE: Rgb = [232, 234, 238];
const BLACK: Rgb = [22, 22, 26];
const BLACK_FRONT: Rgb = [58, 58, 66];
const GAP: Rgb = [60, 62, 70];
const WHITE_LIP: usize = 3;
const BLACK_LIP: usize = 12;
const KEY_SHADOW_SOFT: f64 = 8.0;
const KEY_SHADOW_ALPHA: f64 = 0.45;
// A key lights up over PRESS_FADE seconds and goes dark over RELEASE_FADE seconds.
const PRESS_FADE: f64 = 0.04;
const RELEASE_FADE: f64 = 0.1;
// The light on the keys: a base level of each colour, and the light of the hit line, which falls
// off downward by HIT_SPILL_FALL per keyboard height.
const AMBIENT: [f32; 3] = [0.34, 0.38, 0.46];
const HIT_SPILL: f32 = 0.35;
const HIT_SPILL_FALL: f32 = 13.0;
// A lit key gives two lights: the impact of the note, a point LIGHT_ABOVE rows above its back end,
// and the glow of the key, a line from its back to its front end. Black keys between the key and
// the back of a white key block the back part of the glow. Each light halves at LIGHT_FALLOFF
// pixels, and it reaches LIGHT_REACH pixels to each side.
const POINT_LIGHT: f32 = 0.6;
const BODY_LIGHT: f32 = 0.3;
const LIGHT_ABOVE: f32 = 30.0;
const LIGHT_FALLOFF: f32 = 60.0;
const LIGHT_REACH: f32 = 200.0;
// A light LIGHT_HEIGHT above the keys is blocked by black keys that rise BLACK_KEY_RISE above the
// white keys, only near the point it lights.
const LIGHT_HEIGHT: f32 = 45.0;
const BLACK_KEY_RISE: f32 = 14.0;
// The light that a lit key gives off itself, of its colour lightened by EMIT_LIGHTEN.
const EMISSION: f32 = 1.6;
const EMIT_LIGHTEN: f64 = 0.35;
// Black keys reflect part of the light on them, and the hit line on their top rows.
const BLACK_GLOSS: f32 = 0.1;
const BLACK_REFLECTION: Rgb = [90, 70, 140];
const REFLECTION_ROWS: usize = 20;

const HIT_LINE: Rgb = [150, 165, 255];
const HIT_LINE_WIDTH: usize = 2;
const HIT_CORE: f64 = 0.9;
// Light energy put straight into the glow: the hit line, a lit key, and the hit point above it.
const HIT_GLOW: Rgb = [120, 150, 255];
const HIT_GLOW_GAIN: f64 = 1.2;
const KEY_GLOW_GAIN: f64 = 0.6;
const HIT_POINT_GAIN: f64 = 1.8;
const HIT_POINT_KEYS: f64 = 2.4;
const HIT_POINT_ROWS: usize = 20;

const SPARK_LIFE: f64 = 0.8;
const SPARK_EVERY: f64 = 0.1;
const SPARKS_AT_PRESS: u64 = 10;
const SPARKS_HELD: u64 = 2;
// Pixels per second.
const SPARK_RISE: f64 = 260.0;
const SPARK_DRIFT: f64 = 70.0;

// The glow is drawn in cells of GLOW_CELL pixels a side.
const GLOW_CELL: f64 = 4.0;
const GLOW_RADIUS: usize = 1;
// A second, wide glow in cells of WIDE_CELL glow cells a side.
const WIDE_CELL: usize = 4;
const WIDE_RADIUS: usize = 2;
const WIDE_WEIGHT: f32 = 0.25;
const BLUR_PASSES: usize = 3;
const GLOW_GAIN: f32 = 2.0;
// The sharp light counts this much more than its u8 value, so that a thin line can be white.
const SHARP_GAIN: f32 = 2.0;
// Light energy is soft-clipped: a pixel moves toward white by 1 - exp(-energy / 255).
const EXPOSURE_STEPS: usize = 2048;
const MAX_DRAW_THREADS: usize = 8;

// The colours of the notes of each staff.
#[derive(Clone, Copy)]
pub struct Hands {
    pub upper: Rgb,
    pub lower: Rgb,
}

impl Default for Hands {
    fn default() -> Self {
        Hands {
            upper: [92, 196, 120],
            lower: [84, 148, 228],
        }
    }
}

impl Hands {
    // `RRGGBB,RRGGBB` for the upper and the lower staff; a `#` before each is permitted.
    pub fn parse(s: &str) -> Result<Hands, String> {
        let bad = || format!("--colors needs two hex colours such as 5CC478,5494E4, not `{s}`");
        let rgb = |c: &str| -> Option<Rgb> {
            let c = c.trim().trim_start_matches('#');
            if c.len() != 6 {
                return None;
            }
            let byte = |i: usize| u8::from_str_radix(c.get(i..i + 2)?, 16).ok();
            Some([byte(0)?, byte(2)?, byte(4)?])
        };
        let (upper, lower) = s.split_once(',').ok_or_else(bad)?;
        Ok(Hands {
            upper: rgb(upper).ok_or_else(bad)?,
            lower: rgb(lower).ok_or_else(bad)?,
        })
    }
}

struct Key {
    x: usize,
    width: usize,
    black: bool,
}

fn is_black(key: u8) -> bool {
    matches!(key % 12, 1 | 3 | 6 | 8 | 10)
}

fn keys(width: usize) -> Vec<Key> {
    let white = width as f64 / WHITE_KEYS;
    let mut whites_before = 0.0;
    (LOWEST_KEY..=HIGHEST_KEY)
        .map(|k| {
            if is_black(k) {
                let width = white * 0.6;
                return Key {
                    x: (whites_before * white - width / 2.0).round() as usize,
                    width: width.round() as usize,
                    black: true,
                };
            }
            let x = (whites_before * white).round() as usize;
            whites_before += 1.0;
            Key {
                x,
                width: (whites_before * white).round() as usize - x,
                black: false,
            }
        })
        .collect()
}

// The time in seconds of each tempo change, to turn ticks into seconds.
pub(crate) fn seconds(tempo: &[(f64, f64)], tick: f64) -> f64 {
    let mut s = 0.0;
    let mut from = 0.0;
    let mut qpm = 120.0;
    for &(t, q) in tempo.iter().take_while(|p| p.0 <= tick) {
        s += (t - from) / TICKS_PER_QUARTER * 60.0 / qpm;
        from = t;
        qpm = q;
    }
    s + (tick - from) / TICKS_PER_QUARTER * 60.0 / qpm
}

struct Frame {
    px: Vec<u8>,
    width: usize,
    height: usize,
}

impl Frame {
    fn new(size: Size) -> Frame {
        Frame {
            px: vec![0; size.width * size.height * 3],
            width: size.width,
            height: size.height,
        }
    }

    fn fill(&mut self, x: usize, y: usize, w: usize, h: usize, c: Rgb) {
        let width = self.width;
        let (x0, x1) = (x.min(width), (x + w).min(width));
        let line = c.repeat(x1 - x0);
        for row in y..(y + h).min(self.height) {
            self.px[(row * width + x0) * 3..(row * width + x1) * 3].copy_from_slice(&line);
        }
    }

    // Calls `paint` with each pixel of the rectangle that is in the frame, and its column and row.
    fn each(
        &mut self,
        x: usize,
        y: usize,
        w: usize,
        h: usize,
        mut paint: impl FnMut(&mut [u8], usize, usize),
    ) {
        let width = self.width;
        for row in y..(y + h).min(self.height) {
            for col in x..(x + w).min(width) {
                let at = (row * width + col) * 3;
                paint(&mut self.px[at..at + 3], col, row);
            }
        }
    }

    fn tint(&mut self, x: usize, y: usize, w: usize, h: usize, c: Rgb, alpha: f64) {
        self.each(x, y, w, h, |px, _, _| mix(px, c, alpha));
    }

    fn light(&mut self, x: usize, y: usize, w: usize, h: usize, c: Rgb, amount: f64) {
        self.each(x, y, w, h, |px, _, _| add(px, c, amount));
    }

    // Calls `paint` with each pixel within `reach` of the box with rounded corners and above
    // row `limit`, the signed distance from the pixel centre to the edge of the box (negative
    // inside), and the column and row.
    fn around(
        &mut self,
        a: Area,
        radius: f64,
        reach: f64,
        limit: usize,
        mut paint: impl FnMut(&mut [u8], f64, usize, usize),
    ) {
        let half = ((a.right - a.left) / 2.0, (a.bottom - a.top) / 2.0);
        let r = radius.min(half.0).min(half.1).max(0.0);
        let centre = (a.left + half.0, a.top + half.1);
        let at = |v: f64| v.max(0.0) as usize;
        let (x0, y0) = (at((a.left - reach).floor()), at((a.top - reach).floor()));
        let (x1, y1) = (
            at((a.right + reach).ceil()),
            at((a.bottom + reach).ceil()).min(limit),
        );
        self.each(
            x0,
            y0,
            x1.saturating_sub(x0),
            y1.saturating_sub(y0),
            |px, col, row| {
                let qx = (col as f64 + 0.5 - centre.0).abs() - (half.0 - r);
                let qy = (row as f64 + 0.5 - centre.1).abs() - (half.1 - r);
                let outside = qx.max(0.0).hypot(qy.max(0.0));
                let inside = qx.max(qy).min(0.0);
                paint(px, outside + inside - r, col, row);
            },
        );
    }
}

#[derive(Clone, Copy)]
struct Area {
    left: f64,
    top: f64,
    right: f64,
    bottom: f64,
}

// The part of a pixel inside an edge at signed distance `d`, for an edge `soft` pixels wide.
fn coverage(d: f64, soft: f64) -> f64 {
    (0.5 - d / soft).clamp(0.0, 1.0)
}

fn mix(px: &mut [u8], c: Rgb, alpha: f64) {
    for (v, c) in px.iter_mut().zip(c) {
        *v = (f64::from(*v) + (f64::from(c) - f64::from(*v)) * alpha).round() as u8;
    }
}

fn add(px: &mut [u8], c: Rgb, amount: f64) {
    for (v, c) in px.iter_mut().zip(c) {
        *v = (f64::from(*v) + f64::from(c) * amount).round().min(255.0) as u8;
    }
}

fn shade(c: Rgb, f: f64) -> Rgb {
    c.map(|v| (f64::from(v) * f).round().min(255.0) as u8)
}

pub(crate) fn between(a: Rgb, b: Rgb, f: f64) -> Rgb {
    let mut c = a;
    mix(&mut c, b, f);
    c
}

pub(crate) fn lighten(c: Rgb, f: f64) -> Rgb {
    between(c, [255; 3], f)
}

// Light that glows: drawn sharp, or put straight into the glow, then added to the frame with
// two blurred copies, so that a light can be brighter than white.
pub(crate) struct Light {
    sharp: Frame,
    // The falling notes, for the pedal band to stay behind (`cover_notes`).
    cover: Frame,
    // The pixels of a glow cell along each side, and the cells of the glow and the wide glow.
    cell: usize,
    glow_size: (usize, usize),
    wide_size: (usize, usize),
    glow: Vec<f32>,
    spare: Vec<f32>,
    wide: Vec<f32>,
    wide_spare: Vec<f32>,
    exposure: Vec<f32>,
    // The light that falls on each pixel of the keyboard, as a factor of each colour.
    on_keys: Vec<[f32; 3]>,
}

impl Light {
    fn new(size: Size) -> Light {
        let cell = size.glow_cell;
        let (gw, gh) = (size.width.div_ceil(cell), size.height.div_ceil(cell));
        let (ww, wh) = (gw / WIDE_CELL, gh / WIDE_CELL);
        Light {
            sharp: Frame::new(size),
            cover: Frame::new(size),
            cell,
            glow_size: (gw, gh),
            wide_size: (ww, wh),
            glow: vec![0.0; gw * gh * 3],
            spare: vec![0.0; gw * gh * 3],
            wide: vec![0.0; ww * wh * 3],
            wide_spare: vec![0.0; ww * wh * 3],
            exposure: (0..EXPOSURE_STEPS)
                .map(|e| 1.0 - (-(e as f32) / 255.0).exp())
                .collect(),
            on_keys: vec![[0.0; 3]; size.width * size.keyboard],
        }
    }

    fn clear(&mut self) {
        self.sharp.px.fill(0);
        self.glow.fill(0.0);
    }

    // The index in `glow` of the cell of a pixel.
    fn cell_of(&self, col: usize, row: usize) -> usize {
        (row / self.cell * self.glow_size.0 + col / self.cell) * 3
    }

    // A pixel that gives off light as a lit key does: `amount` 1 is a fully lit key.
    pub(crate) fn emit(&mut self, col: usize, row: usize, c: Rgb, amount: f64) {
        let at = (row * self.sharp.width + col) * 3;
        let core = lighten(c, EMIT_LIGHTEN).map(|v| f64::from(v) * f64::from(EMISSION) * amount);
        for (s, v) in self.sharp.px[at..at + 3].iter_mut().zip(core) {
            *s = (f64::from(*s) + v).min(255.0) as u8;
        }
        let cell = self.cell_of(col, row);
        for (g, v) in self.glow[cell..cell + 3].iter_mut().zip(c) {
            *g += (f64::from(v) * KEY_GLOW_GAIN * amount) as f32;
        }
    }

    // Light under something drawn later that lets only this part of it through.
    pub(crate) fn dim_rows(&mut self, rows: std::ops::Range<usize>, keep: f64) {
        let line = self.sharp.width * 3;
        for v in &mut self.sharp.px[rows.start * line..rows.end * line] {
            *v = (f64::from(*v) * keep) as u8;
        }
    }

    // Light that only glows: each pixel of the rectangle adds `gain` times `c`.
    fn glow_box(&mut self, x: f64, y: f64, w: f64, h: f64, c: Rgb, gain: f64) {
        let at = |v: f64, max: usize| (v.max(0.0) as usize).min(max);
        let (x0, x1) = (at(x, self.sharp.width), at(x + w, self.sharp.width));
        let (y0, y1) = (at(y, self.sharp.height), at(y + h, self.sharp.height));
        let energy = c.map(|v| (f64::from(v) * gain) as f32);
        for row in y0..y1 {
            for col in x0..x1 {
                let cell = self.cell_of(col, row);
                for (g, e) in self.glow[cell..cell + 3].iter_mut().zip(energy) {
                    *g += e;
                }
            }
        }
    }

    fn add_to(&mut self, frame: &mut Frame) {
        let (width, cell) = (self.sharp.width, self.cell);
        let (gw, gh) = self.glow_size;
        for (row, line) in self.sharp.px.chunks_exact(width * 3).enumerate() {
            let start = row / cell * gw * 3;
            for (col, px) in line.chunks_exact(3).enumerate() {
                let at = start + col / cell * 3;
                for (g, &v) in self.glow[at..at + 3].iter_mut().zip(px) {
                    *g += SHARP_GAIN * f32::from(v);
                }
            }
        }
        blur(&mut self.glow, &mut self.spare, gw, gh, GLOW_RADIUS);
        self.add_wide();
        let gain = GLOW_GAIN / (cell * cell) as f32;
        let cols: Vec<_> = (0..width).map(|col| taps(col, gw, cell)).collect();
        let mut glow_row = vec![0.0; gw * 3];
        let lines = frame
            .px
            .chunks_exact_mut(width * 3)
            .zip(self.sharp.px.chunks_exact(width * 3));
        for (row, (line, sharp)) in lines.enumerate() {
            let (y0, y1, fy) = taps(row, gh, cell);
            let upper = &self.glow[y0 * gw * 3..][..gw * 3];
            let lower = &self.glow[y1 * gw * 3..][..gw * 3];
            for ((g, &u), &l) in glow_row.iter_mut().zip(upper).zip(lower) {
                *g = gain * (u + (l - u) * fy);
            }
            let pixels = line
                .chunks_exact_mut(3)
                .zip(sharp.chunks_exact(3))
                .zip(&cols)
                .enumerate();
            for (col, ((px, sharp), &(x0, x1, fx))) in pixels {
                let left = &glow_row[x0 * 3..x0 * 3 + 3];
                let right = &glow_row[x1 * 3..x1 * 3 + 3];
                let noise = dither(col, row);
                for c in 0..3 {
                    let energy =
                        SHARP_GAIN * f32::from(sharp[c]) + left[c] + (right[c] - left[c]) * fx;
                    let step = (energy.max(0.0) as usize).min(EXPOSURE_STEPS - 1);
                    let v = f32::from(px[c]);
                    let lit = v + (255.0 - v) * self.exposure[step];
                    px[c] = (lit + 0.5 + noise).clamp(0.0, 255.0) as u8;
                }
            }
        }
    }

    fn add_wide(&mut self) {
        let (gw, _) = self.glow_size;
        let (ww, wh) = self.wide_size;
        self.wide.fill(0.0);
        let cells = (WIDE_CELL * WIDE_CELL) as f32;
        for (row, line) in self.glow.chunks_exact(gw * 3).enumerate() {
            let start = (row / WIDE_CELL).min(wh - 1) * ww * 3;
            for (col, px) in line.chunks_exact(3).enumerate() {
                let at = start + (col / WIDE_CELL).min(ww - 1) * 3;
                for (w, &v) in self.wide[at..at + 3].iter_mut().zip(px) {
                    *w += v / cells;
                }
            }
        }
        blur(&mut self.wide, &mut self.wide_spare, ww, wh, WIDE_RADIUS);
        let wide = &self.wide;
        let at = |y: usize, x: usize, c: usize| wide[(y * ww + x) * 3 + c];
        for (row, line) in self.glow.chunks_exact_mut(gw * 3).enumerate() {
            let (y0, y1, fy) = taps(row, wh, WIDE_CELL);
            for (col, px) in line.chunks_exact_mut(3).enumerate() {
                let (x0, x1, fx) = taps(col, ww, WIDE_CELL);
                for (c, g) in px.iter_mut().enumerate() {
                    let upper = at(y0, x0, c) + (at(y0, x1, c) - at(y0, x0, c)) * fx;
                    let lower = at(y1, x0, c) + (at(y1, x1, c) - at(y1, x0, c)) * fx;
                    *g += WIDE_WEIGHT * (upper + (lower - upper) * fy);
                }
            }
        }
    }
}

fn blur(buf: &mut [f32], spare: &mut [f32], width: usize, height: usize, radius: usize) {
    for _ in 0..BLUR_PASSES {
        for row in 0..height {
            for c in 0..3 {
                blur_line(buf, spare, row * width * 3 + c, 3, width, radius);
            }
        }
        for col in 0..width {
            for c in 0..3 {
                blur_line(spare, buf, col * 3 + c, width * 3, height, radius);
            }
        }
    }
}

// A box blur along one line of `n` values, `step` apart from `first`.
fn blur_line(src: &[f32], dst: &mut [f32], first: usize, step: usize, n: usize, radius: usize) {
    let r = radius as isize;
    let last = n as isize - 1;
    let at = |i: isize| src[first + i.clamp(0, last) as usize * step];
    let mut sum: f32 = (-r..=r).map(at).sum();
    let width = (2 * r + 1) as f32;
    for i in 0..n as isize {
        dst[first + i as usize * step] = sum / width;
        sum += at(i + r + 1) - at(i - r);
    }
}

// The two cells around a pixel of a grid `step` times finer, and the weight of the second.
fn taps(i: usize, cells: usize, step: usize) -> (usize, usize, f32) {
    let p = ((i as f32 + 0.5) / step as f32 - 0.5).max(0.0);
    let a = (p as usize).min(cells - 1);
    (a, (a + 1).min(cells - 1), p - a as f32)
}

// Noise from -0.5 to 0.5 that breaks the bands of a smooth glow.
fn dither(col: usize, row: usize) -> f32 {
    let h = (col as u32).wrapping_mul(0x9E37_79B1) ^ (row as u32).wrapping_mul(0x85EB_CA77);
    let h = (h ^ (h >> 15)).wrapping_mul(0x2C1B_3C6D);
    (h >> 8) as f32 / (1u32 << 24) as f32 - 0.5
}

// Four numbers from 0 to 1 that depend only on the seed, so that every frame draws the same sparks.
fn random(seed: u64) -> [f64; 4] {
    let mut z = seed;
    std::array::from_fn(|_| {
        z = z.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut x = z;
        x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        x ^= x >> 31;
        (x >> 11) as f64 / (1u64 << 53) as f64
    })
}

// The frames of the --background picture or video: scaled to cover the frame, darkened, and looped.
struct Backdrop(Child);

impl Backdrop {
    // ffmpeg loops a still picture only with `-loop 1`: with `-stream_loop` it sends no frame.
    // Other inputs refuse `-loop`, so its error is hidden and the second try shows the errors.
    fn open(b: &Background, size: Size) -> Result<Backdrop, String> {
        Backdrop::start(b, size, ["-loop", "1"], Stdio::null())
            .or_else(|_| Backdrop::start(b, size, ["-stream_loop", "-1"], Stdio::inherit()))
    }

    fn start(
        b: &Background,
        size: Size,
        looped: [&str; 2],
        errors: Stdio,
    ) -> Result<Backdrop, String> {
        let (level, width, height) = (b.level, size.width, size.height);
        let filter = format!(
            "fps={FPS},scale={width}:{height}:force_original_aspect_ratio=increase,crop={width}:{height},\
             lutrgb=r=val*{level}:g=val*{level}:b=val*{level}"
        );
        let decoder = ffmpeg()
            .args(looped)
            .arg("-i")
            .arg(b.file)
            .args(["-vf", &filter, "-f", "rawvideo", "-pix_fmt", "rgb24", "-"])
            .stdout(Stdio::piped())
            .stderr(errors)
            .spawn()
            .map_err(|e| format!("cannot start ffmpeg: {e}. {NO_FFMPEG}"))?;
        let mut backdrop = Backdrop(decoder);
        backdrop
            .read(&mut Frame::new(size))
            .map_err(|_| format!("cannot read {} as a picture or a video", b.file.display()))?;
        Ok(backdrop)
    }

    fn read(&mut self, frame: &mut Frame) -> Result<(), String> {
        let out = self
            .0
            .stdout
            .as_mut()
            .ok_or("cannot read the background from ffmpeg")?;
        out.read_exact(&mut frame.px)
            .map_err(|e| format!("cannot read the background from ffmpeg: {e}"))
    }
}

impl Drop for Backdrop {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

struct Timed {
    on: f64,
    off: f64,
    key: usize,
    color: Rgb,
}

struct Scene {
    size: Size,
    keyboard_top: usize,
    hands: Hands,
    sheet: Option<(Sheet, usize)>,
    keys: Vec<Key>,
    // The number of black-key columns left of each column.
    black_before: Vec<u32>,
    notes: Vec<Timed>,
    // The times when the pedal is down.
    pedal: Vec<PedalSpan>,
    pedal_line: f64,
    bars: Vec<f64>,
}

fn falling(now: f64, from: f64, to: f64) -> bool {
    from < now + SECONDS_SHOWN && to > now
}

// The row of time `t`: the keyboard line is `now`. It is outside the falling area for a time
// out of view, so that a note that comes in at the top or goes into a key shows no edge there.
fn row_of(t: f64, now: f64, keyboard_top: usize) -> f64 {
    let top = keyboard_top as f64;
    top - (t - now) * top / SECONDS_SHOWN
}

// How bright a note makes its key: it rises at the press and falls after the release.
fn level(n: &Timed, now: f64) -> f64 {
    if now < n.on {
        return 0.0;
    }
    if now < n.off {
        return ((now - n.on) / PRESS_FADE).min(1.0);
    }
    (1.0 - (now - n.off) / RELEASE_FADE).max(0.0)
}

#[derive(Clone, Copy)]
struct Lit {
    color: Rgb,
    level: f64,
    pressed_at: f64,
}

fn lit_keys(scene: &Scene, now: f64) -> Vec<Lit> {
    let dark = Lit {
        color: WHITE,
        level: 0.0,
        pressed_at: f64::NEG_INFINITY,
    };
    let mut lit = vec![dark; scene.keys.len()];
    let near = scene
        .notes
        .iter()
        .filter(|n| n.on <= now && now < n.off + RELEASE_FADE);
    // The last press of a key sets its light, so that a repeated note lights up again.
    for n in near {
        if n.on < lit[n.key].pressed_at {
            continue;
        }
        lit[n.key] = Lit {
            color: n.color,
            level: level(n, now),
            pressed_at: n.on,
        };
    }
    lit
}

fn draw(frame: &mut Frame, light: &mut Light, scene: &Scene, now: f64) {
    light.clear();
    draw_lanes(frame, &mut light.cover, scene, now);
    draw_notes(frame, &mut light.sharp, scene, now);
    let lit = lit_keys(scene, now);
    light_keys(&mut light.on_keys, scene, &lit);
    draw_keyboard(frame, &light.on_keys, scene, &lit);
    draw_key_light(light, scene, &lit);
    draw_sparks(&mut light.sharp, scene, now);
    if let Some((sheet, band_top)) = &scene.sheet {
        let staff_colors = [scene.hands.upper, scene.hands.lower];
        sheet.draw(
            &mut frame.px,
            light,
            scene.size.width,
            *band_top,
            now,
            staff_colors,
        );
    }
    light.add_to(frame);
}

fn draw_lanes(frame: &mut Frame, cover: &mut Frame, scene: &Scene, now: f64) {
    let (top, s) = (scene.keyboard_top, scene.size);
    let row = |t: f64| row_of(t, now, top).clamp(0.0, top as f64).round() as usize;
    let mut held = scene
        .pedal
        .iter()
        .filter(|p| falling(now, p.from, p.to))
        .peekable();
    if held.peek().is_some() {
        cover_notes(cover, scene, now);
    }
    for p in held {
        let (top_row, bottom_row) = (row(p.to), row(p.from));
        pedal_mark(
            frame,
            cover,
            top_row,
            bottom_row - top_row,
            PEDAL_TINT * p.depth,
        );
        if p.from > now {
            let edge = s.rows(PEDAL_EDGE);
            let at = bottom_row.saturating_sub(edge);
            pedal_mark(frame, cover, at, edge, scene.pedal_line * p.depth);
        }
    }
    let each_c = scene
        .keys
        .iter()
        .zip(LOWEST_KEY..)
        .filter(|(_, n)| n % 12 == 0);
    for (k, _) in each_c {
        frame.tint(k.x, 0, s.line, top, LINE, OCTAVE_LINE_TINT);
    }
    for &t in scene.bars.iter().filter(|&&t| falling(now, t, t)) {
        frame.tint(0, row(t), s.width, s.line, LINE, BAR_LINE_TINT);
    }
    let pedal_down = scene.pedal.iter().find(|p| p.from <= now && now < p.to);
    if let Some(p) = pedal_down {
        let strip = s.rows(PEDAL_STRIP);
        pedal_mark(frame, cover, top - strip, strip, scene.pedal_line * p.depth);
    }
}

// A pedal mark across the frame, behind the falling notes (`cover_notes`).
fn pedal_mark(frame: &mut Frame, cover: &Frame, y: usize, h: usize, alpha: f64) {
    let width = frame.width;
    frame.each(0, y, width, h, |px, col, row| {
        let behind = 1.0 - f64::from(cover.px[(row * width + col) * 3]) / 255.0;
        mix(px, PEDAL_MARK, alpha * behind);
    });
}

fn note_area(scene: &Scene, n: &Timed, now: f64) -> Area {
    let (k, s, top) = (&scene.keys[n.key], scene.size, scene.keyboard_top);
    Area {
        left: k.x as f64 + s.px(1.0),
        top: row_of(n.off, now, top),
        right: (k.x + k.width) as f64 - s.px(1.0),
        bottom: row_of(n.on, now, top),
    }
}

// How much the falling notes cover each pixel, from 0 to 255, in the first byte of the pixel.
fn cover_notes(cover: &mut Frame, scene: &Scene, now: f64) {
    let (top, radius) = (scene.keyboard_top, scene.size.px(NOTE_RADIUS));
    cover.fill(0, 0, cover.width, top, [0; 3]);
    for n in scene.notes.iter().filter(|n| falling(now, n.on, n.off)) {
        cover.around(note_area(scene, n, now), radius, 1.0, top, |px, d, _, _| {
            px[0] = px[0].max((255.0 * coverage(d, 1.0)).round() as u8);
        });
    }
}

fn draw_notes(frame: &mut Frame, light: &mut Frame, scene: &Scene, now: f64) {
    let (top, s) = (scene.keyboard_top, scene.size);
    let (radius, reach, width) = (s.px(NOTE_RADIUS), s.px(NOTE_INNER_REACH), s.px(NOTE_LINE));
    for black in [false, true] {
        let visible = scene.notes.iter().filter(|n| falling(now, n.on, n.off));
        for n in visible.filter(|n| scene.keys[n.key].black == black) {
            let area = note_area(scene, n, now);
            frame.around(area, radius, 1.0, top, |px, d, _, _| {
                mix(px, SHADOW, NOTE_BACKING * coverage(d, 1.0));
            });
            let edge = lighten(n.color, NOTE_EDGE_LIGHT);
            light.around(area, radius, 1.0, top, |px, d, _, _| {
                let inner = (1.0 + d / reach).max(0.0).powi(2);
                add(
                    px,
                    n.color,
                    (NOTE_FILL + NOTE_INNER_GLOW * inner) * coverage(d, 1.0),
                );
                let ring = (d + width / 2.0).abs() - width / 2.0;
                add(px, edge, NOTE_EDGE_LEVEL * coverage(ring, 1.0));
            });
        }
    }
}

fn light_keys(on_keys: &mut [[f32; 3]], scene: &Scene, lit: &[Lit]) {
    let s = scene.size;
    let scale = s.scale as f32;
    let (above, falloff, reach) = (
        LIGHT_ABOVE * scale,
        LIGHT_FALLOFF * scale,
        LIGHT_REACH * scale,
    );
    let hit = HIT_GLOW.map(|c| f32::from(c) / 255.0);
    for (row, line) in on_keys.chunks_exact_mut(s.width).enumerate() {
        let depth = row as f32 / s.keyboard as f32;
        let spill = HIT_SPILL * (-depth * HIT_SPILL_FALL).exp();
        line.fill(std::array::from_fn(|i| AMBIENT[i] + spill * hit[i]));
    }
    for (k, l) in scene.keys.iter().zip(lit).filter(|(_, l)| l.level > 0.0) {
        let color = l.color.map(|c| f32::from(c) / 255.0);
        let lx = k.x as f32 + k.width as f32 / 2.0;
        let front = if k.black { s.black_key } else { s.keyboard } as f32;
        let from = (lx - reach).max(0.0) as usize;
        let to = ((lx + reach) as usize).min(s.width);
        let level = l.level as f32;
        for (row, line) in on_keys.chunks_exact_mut(s.width).enumerate() {
            let y = row as f32 + 0.5;
            let back = row < s.black_key;
            for (col, px) in line.iter_mut().enumerate().take(to).skip(from) {
                let x = col as f32 + 0.5;
                let on_black_key = back && black_column(scene, col);
                let impact_open = if on_black_key {
                    1.0
                } else {
                    1.0 - shadow(scene, lx, -above, x, y)
                };
                let d = (x - lx).hypot(y + above) / falloff;
                let impact = POINT_LIGHT * impact_open / (1.0 + d * d);
                let blocked = back && !on_black_key && black_between(scene, k, col);
                // Past a black key, only the part of the glow in front of the black keys reaches.
                let dy = if blocked {
                    s.black_key as f32 - y
                } else {
                    (y - front).max(0.0)
                };
                let d = (x - lx).hypot(dy) / falloff;
                let body = BODY_LIGHT / (1.0 + d * d);
                let f = level * (impact + body);
                for (v, c) in px.iter_mut().zip(color) {
                    *v += c * f;
                }
            }
        }
    }
}

// A raised black key between key `k` and column `col` blocks the light that `k` gives off sideways.
fn black_between(scene: &Scene, k: &Key, col: usize) -> bool {
    let (a, b) = if col >= k.x + k.width {
        (k.x + k.width, col)
    } else if col < k.x {
        (col + 1, k.x)
    } else {
        return false;
    };
    scene.black_before[b] > scene.black_before[a]
}

fn black_column(scene: &Scene, col: usize) -> bool {
    scene.black_before[col + 1] > scene.black_before[col]
}

// The part of the light at (lx, ly) that black keys block before it reaches the white key at
// (x, y): the share of black-key columns under the end of the ray that is low enough to hit them.
fn shadow(scene: &Scene, lx: f32, ly: f32, x: f32, y: f32) -> f32 {
    if y <= ly {
        return 0.0;
    }
    let low = 1.0 - BLACK_KEY_RISE / LIGHT_HEIGHT;
    let from = low.max(-ly / (y - ly));
    let width = scene.size.width;
    let to = ((scene.size.black_key as f32 - ly) / (y - ly)).min(1.0);
    if to <= from {
        return 0.0;
    }
    let (xa, xb) = (lx + (x - lx) * from, lx + (x - lx) * to);
    let a = (xa.min(xb).max(0.0) as usize).min(width - 1);
    let b = (xa.max(xb).ceil() as usize).clamp(a + 1, width);
    (scene.black_before[b] - scene.black_before[a]) as f32 / (b - a) as f32
}

// A key surface in the light on it, with the light it gives off, soft-clipped toward white.
fn shine(surface: Rgb, light: [f32; 3], given: [f32; 3]) -> Rgb {
    let soft = |v: f32| {
        if v < 0.8 {
            return v;
        }
        0.8 + 0.2 * (1.0 - (-(v - 0.8) / 0.2).exp())
    };
    std::array::from_fn(|i| {
        let v = f32::from(surface[i]) / 255.0 * light[i] + given[i];
        (soft(v) * 255.0) as u8
    })
}

// The light a lit key gives off.
fn emission(l: &Lit) -> [f32; 3] {
    lighten(l.color, EMIT_LIGHTEN).map(|c| f32::from(c) / 255.0 * EMISSION * l.level as f32)
}

fn draw_keyboard(frame: &mut Frame, on_keys: &[[f32; 3]], scene: &Scene, lit: &[Lit]) {
    let (top, s) = (scene.keyboard_top, scene.size);
    let bottom = top + s.keyboard;
    let light_at = |col: usize, row: usize| on_keys[(row - top) * s.width + col];
    let keys = scene.keys.iter().zip(lit);
    for (k, l) in keys.clone().filter(|(k, _)| !k.black) {
        let given = emission(l);
        let lip_top = bottom - s.rows(WHITE_LIP);
        frame.each(k.x, top, k.width, s.keyboard, |px, col, row| {
            let t = (row - top) as f64 / s.keyboard as f64;
            let surface = match () {
                () if row == lip_top => GAP,
                () if row > lip_top => shade(WHITE, 0.7),
                () if col > k.x && col <= k.x + s.line => lighten(WHITE, 0.4),
                () => shade(WHITE, 0.9 + 0.1 * t),
            };
            px.copy_from_slice(&shine(surface, light_at(col, row), given));
        });
        frame.fill(k.x, top, s.line, s.keyboard, GAP);
    }
    let soft = s.px(KEY_SHADOW_SOFT);
    for k in scene.keys.iter().filter(|k| k.black) {
        let area = Area {
            left: k.x as f64 + s.px(2.0),
            top: top as f64,
            right: (k.x + k.width) as f64 + s.px(5.0),
            bottom: (top + s.black_key) as f64 + s.px(6.0),
        };
        frame.around(area, s.px(4.0), soft, bottom, |px, d, _, _| {
            mix(px, SHADOW, KEY_SHADOW_ALPHA * coverage(d, soft));
        });
    }
    let reflection = BLACK_REFLECTION.map(|c| f32::from(c) / 255.0);
    // The light a black key gives back: its gloss, the hit line on its top rows, and its own.
    let black_given = |l: &Lit, light: [f32; 3], row: usize| -> [f32; 3] {
        let own = emission(l);
        let near_top = 1.0 - ((row - top) as f32 / s.rows(REFLECTION_ROWS) as f32).min(1.0);
        std::array::from_fn(|i| BLACK_GLOSS * light[i] + 0.5 * near_top * reflection[i] + own[i])
    };
    for (k, l) in keys.filter(|(k, _)| k.black) {
        let key_bottom = (top + s.black_key) as f64;
        let (left, right) = (k.x as f64, (k.x + k.width) as f64);
        let body = Area {
            left,
            top: top as f64 - s.px(8.0),
            right,
            bottom: key_bottom,
        };
        frame.around(body, s.px(3.0), 1.0, bottom, |px, d, col, row| {
            if row < top {
                return;
            }
            let t = (row - top) as f64 / s.black_key as f64;
            let edge = col as f64 + 0.5 - left;
            let surface = match () {
                () if edge < s.px(2.0) => lighten(BLACK, 0.12),
                () if edge > right - left - s.px(1.0) => shade(BLACK, 0.6),
                () => shade(BLACK, 0.8 + 0.6 * t),
            };
            let light = light_at(col, row);
            mix(
                px,
                shine(surface, light, black_given(l, light, row)),
                coverage(d, 1.0),
            );
        });
        let cap_height = s.px(BLACK_LIP as f64);
        let cap = Area {
            left: left + s.px(2.0),
            top: key_bottom - cap_height - s.px(2.0),
            right: right - s.px(2.0),
            bottom: key_bottom - s.px(1.0),
        };
        frame.around(cap, s.px(4.0), 1.0, bottom, |px, d, col, row| {
            let t = (row as f64 + 0.5 - cap.top) / cap_height;
            let surface = lighten(BLACK_FRONT, 0.3 * (1.0 - t).clamp(0.0, 1.0));
            let light = light_at(col, row);
            mix(
                px,
                shine(surface, light, black_given(l, light, row)),
                coverage(d, 1.0),
            );
        });
    }
}

fn draw_key_light(light: &mut Light, scene: &Scene, lit: &[Lit]) {
    let (top, s) = (scene.keyboard_top, scene.size);
    let line = top as f64;
    let hit = s.rows(HIT_LINE_WIDTH);
    let width = s.width;
    light
        .sharp
        .light(0, top.saturating_sub(hit / 2), width, hit, HIT_LINE, 1.0);
    light.sharp.light(0, top, width, s.line, [255; 3], HIT_CORE);
    let glow = (line - s.px(3.0), s.px(7.0));
    light.glow_box(0.0, glow.0, width as f64, glow.1, HIT_GLOW, HIT_GLOW_GAIN);
    for (k, l) in scene.keys.iter().zip(lit).filter(|(_, l)| l.level > 0.0) {
        let height = if k.black { s.black_key } else { s.keyboard } as f64;
        let (x, width) = (k.x as f64, k.width as f64);
        light.glow_box(x, line, width, height, l.color, KEY_GLOW_GAIN * l.level);
        let spot = HIT_POINT_KEYS * width;
        let rows = s.px(HIT_POINT_ROWS as f64);
        let left = x + width / 2.0 - spot / 2.0;
        light.glow_box(
            left,
            line - rows / 2.0,
            spot,
            rows,
            l.color,
            HIT_POINT_GAIN * l.level,
        );
    }
}

// Sparks rise from the hit line at each press, and fewer while the key is held.
fn draw_sparks(light: &mut Frame, scene: &Scene, now: f64) {
    let (line, s) = (scene.keyboard_top as f64, scene.size);
    let active = scene.notes.iter().enumerate();
    for (i, n) in active.filter(|(_, n)| n.on <= now && now < n.off + SPARK_LIFE) {
        let k = &scene.keys[n.key];
        let color = lighten(n.color, 0.6);
        let first = ((now - SPARK_LIFE - n.on) / SPARK_EVERY).ceil().max(0.0) as u64;
        let last = ((now.min(n.off) - n.on) / SPARK_EVERY).floor() as u64;
        for burst in first..=last {
            let age = now - (n.on + burst as f64 * SPARK_EVERY);
            let count = if burst == 0 {
                SPARKS_AT_PRESS
            } else {
                SPARKS_HELD
            };
            for j in 0..count {
                let [a, b, c, d] = random((i as u64) << 24 | burst << 8 | j);
                let x = k.x as f64 + a * k.width as f64 + (b - 0.5) * s.px(SPARK_DRIFT) * age;
                let rise = s.px(SPARK_RISE) * (0.3 + c) * age * (1.0 - age / (2.0 * SPARK_LIFE));
                let radius = s.px(1.0 + d * 1.5);
                let fade = (1.0 - age / SPARK_LIFE).powi(2);
                let y = line - rise;
                let dot = Area {
                    left: x - radius,
                    top: y - radius,
                    right: x + radius,
                    bottom: y + radius,
                };
                light.around(dot, radius, 1.5, s.height, |px, d, _, _| {
                    add(px, color, fade * coverage(d, 1.5));
                });
            }
        }
    }
}

fn timed(p: &Performance, hands: &Hands, played: &Played) -> Option<Timed> {
    let in_range = (LOWEST_KEY..=HIGHEST_KEY).contains(&played.key);
    if !in_range {
        return None;
    }
    let loud = 0.6 + 0.4 * f64::from(played.velocity) / 127.0;
    Some(Timed {
        on: seconds(&p.tempo, played.on),
        off: seconds(&p.tempo, played.off),
        key: usize::from(played.key - LOWEST_KEY),
        color: shade(
            match played.staff {
                Staff::Upper => hands.upper,
                Staff::Lower => hands.lower,
            },
            loud,
        ),
    })
}

#[derive(Clone, Copy)]
struct PedalSpan {
    from: f64,
    to: f64,
    // How far the pedal is down, from 0 to 1: a half pedal is drawn fainter.
    depth: f64,
}

fn pedal_spans(p: &Performance, end: f64) -> Vec<PedalSpan> {
    let mut spans = Vec::new();
    let mut pressed: Option<(f64, u8)> = None;
    let span = |(from, value): (f64, u8), to| PedalSpan {
        from,
        to,
        depth: f64::from(value) / 127.0,
    };
    for &(tick, value) in &p.pedal {
        let t = seconds(&p.tempo, tick);
        if pressed.is_some_and(|(_, v)| v == value) {
            continue;
        }
        spans.extend(pressed.take().map(|s| span(s, t)));
        if value > 0 {
            pressed = Some((t, value));
        }
    }
    spans.extend(pressed.map(|s| span(s, end)));
    spans
}

pub fn ffmpeg() -> Command {
    let program = std::env::var_os("PNO_FFMPEG").unwrap_or_else(|| "ffmpeg".into());
    let mut cmd = Command::new(program);
    cmd.args(["-y", "-loglevel", "error"]);
    cmd
}

pub const NO_FFMPEG: &str = "Install ffmpeg and put it on the PATH, or set PNO_FFMPEG to its path";

fn timed_bars(p: &Performance, src: &sheet::Source) -> Vec<TimedBar> {
    let at = |tick: f64| seconds(&p.tempo, tick);
    p.bars
        .iter()
        .map(|b| {
            let written = &src.bars[b.bar];
            TimedBar {
                bar: b.bar,
                start: at(b.start),
                end: at(b.start + written.length),
                onsets: written.onsets.iter().map(|&t| at(b.start + t)).collect(),
            }
        })
        .collect()
}

// The rows of the falling notes and the keyboard, and the sheet with the top of its band.
fn layout(
    p: &Performance,
    src: Option<&sheet::Source>,
    hands: Hands,
    size: Size,
) -> Result<Scene, String> {
    let above_keys = size.height - size.keyboard;
    let Some(src) = src else {
        return Ok(scene(size, above_keys, None, hands));
    };
    let slot = (size.height as f64 * SHEET_PART) as usize;
    let heard = sheet::Heard {
        keys: p
            .notes
            .iter()
            .map(|n| {
                let at = |tick: f64| seconds(&p.tempo, tick);
                (i32::from(n.key), at(n.on), at(n.off))
            })
            .collect(),
        pedal: pedal_spans(p, f64::INFINITY)
            .iter()
            .map(|s| (s.from, s.to))
            .collect(),
    };
    let sheet = sheet::prepare(
        src,
        &timed_bars(p, src),
        &heard,
        size.width,
        slot,
        size.scale,
    )?;
    let band = sheet.height();
    Ok(match src.place {
        Place::Below => scene(
            size,
            above_keys - band,
            Some((sheet, size.height - band)),
            hands,
        ),
        Place::Top => scene(size, above_keys, Some((sheet, 0)), hands),
    })
}

fn scene(size: Size, keyboard_top: usize, sheet: Option<(Sheet, usize)>, hands: Hands) -> Scene {
    let keys = keys(size.width);
    let mut black = vec![0; size.width];
    for k in keys.iter().filter(|k| k.black) {
        black[k.x..(k.x + k.width).min(size.width)].fill(1);
    }
    let black_before = std::iter::once(0)
        .chain(black.iter().scan(0, |sum, b| {
            *sum += b;
            Some(*sum)
        }))
        .collect();
    Scene {
        size,
        keyboard_top,
        hands,
        sheet,
        keys,
        black_before,
        notes: Vec::new(),
        pedal: Vec::new(),
        pedal_line: PEDAL_LINE_TINT,
        bars: Vec::new(),
    }
}

// The frames are drawn on several threads, but written in order. Each thread draws every
// `threads`-th frame, so the next frame to write is always from the thread of the frame to send.
fn draw_all(
    scene: &Scene,
    mut backdrop: Option<&mut Backdrop>,
    frames: usize,
    out: &mut impl Write,
) -> Result<(), String> {
    let cores = std::thread::available_parallelism().map_or(1, std::num::NonZero::get);
    // ffmpeg encodes on the other cores.
    let threads = (cores / 2).clamp(1, MAX_DRAW_THREADS);
    let failed = || "a drawing thread failed".to_string();
    let mut write = |frame: &Frame| {
        out.write_all(&frame.px)
            .map_err(|e| format!("cannot write the frames to ffmpeg: {e}"))
    };
    std::thread::scope(|s| {
        let lanes: Vec<_> = (0..threads)
            .map(|_| {
                let (job, jobs) = mpsc::channel::<(f64, Frame)>();
                let (done, finished) = mpsc::channel::<Frame>();
                s.spawn(move || {
                    let mut light = Light::new(scene.size);
                    for (now, mut frame) in jobs {
                        draw(&mut frame, &mut light, scene, now);
                        if done.send(frame).is_err() {
                            return;
                        }
                    }
                });
                (job, finished)
            })
            .collect();
        for i in 0..frames {
            let (job, finished) = &lanes[i % threads];
            let mut frame = if i < threads {
                Frame::new(scene.size)
            } else {
                let drawn = finished.recv().map_err(|_| failed())?;
                write(&drawn)?;
                drawn
            };
            match backdrop.as_mut() {
                Some(b) => b.read(&mut frame)?,
                None => frame.fill(0, 0, scene.size.width, scene.size.height, BACKGROUND),
            }
            job.send((i as f64 / FPS - LEAD_IN, frame))
                .map_err(|_| failed())?;
        }
        for i in frames.saturating_sub(threads)..frames {
            let drawn = lanes[i % threads].1.recv().map_err(|_| failed())?;
            write(&drawn)?;
        }
        Ok(())
    })
}

// Falling notes over a keyboard, encoded by ffmpeg with no audio.
pub fn render(
    p: &Performance,
    hands: &Hands,
    sheet: Option<&sheet::Source>,
    background: Option<&Background>,
    resolution: Resolution,
    pedal_line: f64,
    out: &Path,
) -> Result<(), String> {
    let size = Size::new(resolution);
    let end = seconds(&p.tempo, p.end);
    let mut notes: Vec<Timed> = p.notes.iter().filter_map(|n| timed(p, hands, n)).collect();
    let mut next_on = [f64::INFINITY; 88];
    for n in notes.iter_mut().rev() {
        let gap = REPEAT_GAP.min((next_on[n.key] - n.on) / 2.0);
        n.off = n.off.min(next_on[n.key] - gap);
        next_on[n.key] = n.on;
    }
    let scene = Scene {
        notes,
        pedal: pedal_spans(p, end),
        pedal_line,
        bars: p.bars.iter().map(|b| seconds(&p.tempo, b.start)).collect(),
        ..layout(p, sheet, *hands, size)?
    };
    let mut backdrop = background.map(|b| Backdrop::open(b, size)).transpose()?;
    let frame_size = format!("{}x{}", size.width, size.height);
    let mut encoder = ffmpeg()
        .args(["-f", "rawvideo", "-pix_fmt", "rgb24"])
        .args(["-s", &frame_size, "-r", &FPS.to_string(), "-i", "-"])
        // YouTube encodes every upload again: a cleaner source keeps the soft glows free of blocks.
        .args(["-c:v", "libx264", "-preset", "slow", "-crf", "16"])
        .args(["-pix_fmt", "yuv420p", "-an"])
        .arg(out)
        .stdin(Stdio::piped())
        .spawn()
        .map_err(|e| format!("cannot start ffmpeg: {e}. {NO_FFMPEG}"))?;
    let written = {
        let stdin = encoder.stdin.as_mut().ok_or("cannot write to ffmpeg")?;
        let frames = ((LEAD_IN + end + TAIL) * FPS).ceil() as usize;
        draw_all(&scene, backdrop.as_mut(), frames, stdin)
    };
    drop(encoder.stdin.take());
    let status = encoder.wait().map_err(|e| format!("ffmpeg failed: {e}"))?;
    match (status.success(), written) {
        (false, _) => Err(format!("ffmpeg failed ({status})")),
        (true, Err(e)) => Err(e),
        (true, Ok(())) => Ok(()),
    }
}

// YouTube encodes every upload again; this is the stereo AAC rate that it recommends.
const AAC_RATE: &str = "384k";

// The video of `render` with the audio of `wav`, which starts after the lead-in; silence pads the audio to the end of the video.
pub fn mux(video: &Path, wav: &Path, out: &Path) -> Result<(), String> {
    let delay = format!("adelay={}:all=1,apad", LEAD_IN * 1000.0);
    let status = ffmpeg()
        .arg("-i")
        .arg(video)
        .arg("-i")
        .arg(wav)
        .args([
            "-c:v", "copy", "-c:a", "aac", "-b:a", AAC_RATE, "-af", &delay,
        ])
        .args(["-shortest", "-movflags", "+faststart"])
        .arg(out)
        .status()
        .map_err(|e| format!("cannot start ffmpeg: {e}. {NO_FFMPEG}"))?;
    if status.success() {
        return Ok(());
    }
    Err(format!("ffmpeg failed ({status})"))
}
