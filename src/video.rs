use std::io::{Read, Write};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;

use crate::model::Staff;
use crate::perform::{Performance, Played, TICKS_PER_QUARTER};
use crate::sheet::{self, Place, Sheet, TimedBar};

pub const WIDTH: usize = 1920;
const HEIGHT: usize = 1080;
const FPS: f64 = 60.0;
const KEYBOARD_HEIGHT: usize = 260;
const BLACK_KEY_HEIGHT: usize = KEYBOARD_HEIGHT * 62 / 100;
// The system of the sheet takes at most this part of the frame.
const SHEET_PART: f64 = 0.3;
// A note falls from the top of the frame to the keyboard in this time.
const SECONDS_SHOWN: f64 = 3.0;
// The video starts this long before the music, so that the first notes fall.
const LEAD_IN: f64 = 2.0;
// A note ends this long before the next note on its key, so that the eye sees two notes.
const REPEAT_GAP: f64 = 0.04;
const LOWEST_KEY: u8 = 21;
const HIGHEST_KEY: u8 = 108;
const WHITE_KEYS: f64 = 52.0;

pub type Rgb = [u8; 3];
const BACKGROUND: Rgb = [24, 24, 28];
// The --background picture is darkened to this level, so that the notes stand out, unless
// --background-level gives another.
pub const BACKDROP_LEVEL: f64 = 0.55;

pub struct Background<'a> {
    pub file: &'a Path,
    pub level: f64,
}
const SHADOW: Rgb = [0, 0, 0];
const LINE: Rgb = [255, 255, 255];
const OCTAVE_LINE_TINT: f64 = 0.1;
const BAR_LINE_TINT: f64 = 0.12;
// The press of the pedal, the band while it is down, and the strip above the keyboard.
const PEDAL_MARK: Rgb = [100, 78, 144];
const PEDAL_TINT: f64 = 0.08;
const PEDAL_EDGE: usize = 1;
const PEDAL_STRIP: usize = 2;
const PEDAL_LINE_TINT: f64 = 0.35;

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

const GLOW_SCALE: usize = 4;
const GLOW_WIDTH: usize = WIDTH / GLOW_SCALE;
const GLOW_HEIGHT: usize = HEIGHT / GLOW_SCALE;
const GLOW_RADIUS: usize = 1;
// A second, wide glow at a quarter of the glow size again.
const WIDE_WIDTH: usize = GLOW_WIDTH / GLOW_SCALE;
const WIDE_HEIGHT: usize = GLOW_HEIGHT / GLOW_SCALE;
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

fn keys() -> Vec<Key> {
    let white = WIDTH as f64 / WHITE_KEYS;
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

struct Frame(Vec<u8>);

impl Frame {
    fn new() -> Frame {
        Frame(vec![0; WIDTH * HEIGHT * 3])
    }

    fn fill(&mut self, x: usize, y: usize, w: usize, h: usize, c: Rgb) {
        let (x0, x1) = (x.min(WIDTH), (x + w).min(WIDTH));
        let line = c.repeat(x1 - x0);
        for row in y..(y + h).min(HEIGHT) {
            self.0[(row * WIDTH + x0) * 3..(row * WIDTH + x1) * 3].copy_from_slice(&line);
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
        for row in y..(y + h).min(HEIGHT) {
            for col in x..(x + w).min(WIDTH) {
                let at = (row * WIDTH + col) * 3;
                paint(&mut self.0[at..at + 3], col, row);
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
    glow: Vec<f32>,
    spare: Vec<f32>,
    wide: Vec<f32>,
    wide_spare: Vec<f32>,
    exposure: Vec<f32>,
    // The light that falls on each pixel of the keyboard, as a factor of each colour.
    on_keys: Vec<[f32; 3]>,
}

impl Light {
    fn new() -> Light {
        Light {
            sharp: Frame::new(),
            glow: vec![0.0; GLOW_WIDTH * GLOW_HEIGHT * 3],
            spare: vec![0.0; GLOW_WIDTH * GLOW_HEIGHT * 3],
            wide: vec![0.0; WIDE_WIDTH * WIDE_HEIGHT * 3],
            wide_spare: vec![0.0; WIDE_WIDTH * WIDE_HEIGHT * 3],
            exposure: (0..EXPOSURE_STEPS)
                .map(|e| 1.0 - (-(e as f32) / 255.0).exp())
                .collect(),
            on_keys: vec![[0.0; 3]; WIDTH * KEYBOARD_HEIGHT],
        }
    }

    fn clear(&mut self) {
        self.sharp.0.fill(0);
        self.glow.fill(0.0);
    }

    // A pixel that gives off light as a lit key does: `amount` 1 is a fully lit key.
    pub(crate) fn emit(&mut self, col: usize, row: usize, c: Rgb, amount: f64) {
        let at = (row * WIDTH + col) * 3;
        let core = lighten(c, EMIT_LIGHTEN).map(|v| f64::from(v) * f64::from(EMISSION) * amount);
        for (s, v) in self.sharp.0[at..at + 3].iter_mut().zip(core) {
            *s = (f64::from(*s) + v).min(255.0) as u8;
        }
        let cell = (row / GLOW_SCALE * GLOW_WIDTH + col / GLOW_SCALE) * 3;
        for (g, v) in self.glow[cell..cell + 3].iter_mut().zip(c) {
            *g += (f64::from(v) * KEY_GLOW_GAIN * amount) as f32;
        }
    }

    // Light under something drawn later that lets only this part of it through.
    pub(crate) fn dim_rows(&mut self, rows: std::ops::Range<usize>, keep: f64) {
        for v in &mut self.sharp.0[rows.start * WIDTH * 3..rows.end * WIDTH * 3] {
            *v = (f64::from(*v) * keep) as u8;
        }
    }

    // Light that only glows: each pixel of the rectangle adds `gain` times `c`.
    fn glow_box(&mut self, x: f64, y: f64, w: f64, h: f64, c: Rgb, gain: f64) {
        let at = |v: f64, max: usize| (v.max(0.0) as usize).min(max);
        let (x0, x1) = (at(x, WIDTH), at(x + w, WIDTH));
        let (y0, y1) = (at(y, HEIGHT), at(y + h, HEIGHT));
        let energy = c.map(|v| (f64::from(v) * gain) as f32);
        for row in y0..y1 {
            for col in x0..x1 {
                let cell = (row / GLOW_SCALE * GLOW_WIDTH + col / GLOW_SCALE) * 3;
                for (g, e) in self.glow[cell..cell + 3].iter_mut().zip(energy) {
                    *g += e;
                }
            }
        }
    }

    fn add_to(&mut self, frame: &mut Frame) {
        for (row, line) in self.sharp.0.chunks_exact(WIDTH * 3).enumerate() {
            let start = row / GLOW_SCALE * GLOW_WIDTH * 3;
            for (col, px) in line.chunks_exact(3).enumerate() {
                let at = start + col / GLOW_SCALE * 3;
                for (g, &v) in self.glow[at..at + 3].iter_mut().zip(px) {
                    *g += SHARP_GAIN * f32::from(v);
                }
            }
        }
        blur(
            &mut self.glow,
            &mut self.spare,
            GLOW_WIDTH,
            GLOW_HEIGHT,
            GLOW_RADIUS,
        );
        self.add_wide();
        let gain = GLOW_GAIN / (GLOW_SCALE * GLOW_SCALE) as f32;
        let cols: Vec<_> = (0..WIDTH).map(|col| taps(col, GLOW_WIDTH)).collect();
        let mut glow_row = vec![0.0; GLOW_WIDTH * 3];
        let lines = frame
            .0
            .chunks_exact_mut(WIDTH * 3)
            .zip(self.sharp.0.chunks_exact(WIDTH * 3));
        for (row, (line, sharp)) in lines.enumerate() {
            let (y0, y1, fy) = taps(row, GLOW_HEIGHT);
            let upper = &self.glow[y0 * GLOW_WIDTH * 3..][..GLOW_WIDTH * 3];
            let lower = &self.glow[y1 * GLOW_WIDTH * 3..][..GLOW_WIDTH * 3];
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
        self.wide.fill(0.0);
        let cells = (GLOW_SCALE * GLOW_SCALE) as f32;
        for (row, line) in self.glow.chunks_exact(GLOW_WIDTH * 3).enumerate() {
            let start = (row / GLOW_SCALE).min(WIDE_HEIGHT - 1) * WIDE_WIDTH * 3;
            for (col, px) in line.chunks_exact(3).enumerate() {
                let at = start + (col / GLOW_SCALE).min(WIDE_WIDTH - 1) * 3;
                for (w, &v) in self.wide[at..at + 3].iter_mut().zip(px) {
                    *w += v / cells;
                }
            }
        }
        blur(
            &mut self.wide,
            &mut self.wide_spare,
            WIDE_WIDTH,
            WIDE_HEIGHT,
            WIDE_RADIUS,
        );
        let wide = &self.wide;
        let at = |y: usize, x: usize, c: usize| wide[(y * WIDE_WIDTH + x) * 3 + c];
        for (row, line) in self.glow.chunks_exact_mut(GLOW_WIDTH * 3).enumerate() {
            let (y0, y1, fy) = taps(row, WIDE_HEIGHT);
            for (col, px) in line.chunks_exact_mut(3).enumerate() {
                let (x0, x1, fx) = taps(col, WIDE_WIDTH);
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

// The two cells around a pixel one GLOW_SCALE step finer, and the weight of the second.
fn taps(i: usize, cells: usize) -> (usize, usize, f32) {
    let p = ((i as f32 + 0.5) / GLOW_SCALE as f32 - 0.5).max(0.0);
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
    fn open(b: &Background) -> Result<Backdrop, String> {
        Backdrop::start(b, ["-loop", "1"], Stdio::null())
            .or_else(|_| Backdrop::start(b, ["-stream_loop", "-1"], Stdio::inherit()))
    }

    fn start(b: &Background, looped: [&str; 2], errors: Stdio) -> Result<Backdrop, String> {
        let level = b.level;
        let filter = format!(
            "fps={FPS},scale={WIDTH}:{HEIGHT}:force_original_aspect_ratio=increase,crop={WIDTH}:{HEIGHT},\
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
            .read(&mut Frame::new())
            .map_err(|_| format!("cannot read {} as a picture or a video", b.file.display()))?;
        Ok(backdrop)
    }

    fn read(&mut self, frame: &mut Frame) -> Result<(), String> {
        let out = self
            .0
            .stdout
            .as_mut()
            .ok_or("cannot read the background from ffmpeg")?;
        out.read_exact(&mut frame.0)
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
    keyboard_top: usize,
    hands: Hands,
    sheet: Option<(Sheet, usize)>,
    keys: Vec<Key>,
    // The number of black-key columns left of each column.
    black_before: Vec<u32>,
    notes: Vec<Timed>,
    // The times when the pedal is down.
    pedal: Vec<(f64, f64)>,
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
    draw_lanes(frame, scene, now);
    draw_notes(frame, &mut light.sharp, scene, now);
    let lit = lit_keys(scene, now);
    light_keys(&mut light.on_keys, scene, &lit);
    draw_keyboard(frame, &light.on_keys, scene, &lit);
    draw_key_light(light, scene, &lit);
    draw_sparks(&mut light.sharp, scene, now);
    if let Some((sheet, band_top)) = &scene.sheet {
        let staff_colors = [scene.hands.upper, scene.hands.lower];
        sheet.draw(&mut frame.0, light, WIDTH, *band_top, now, staff_colors);
    }
    light.add_to(frame);
}

fn draw_lanes(frame: &mut Frame, scene: &Scene, now: f64) {
    let top = scene.keyboard_top;
    let row = |t: f64| row_of(t, now, top).clamp(0.0, top as f64).round() as usize;
    for &(from, to) in scene.pedal.iter().filter(|p| falling(now, p.0, p.1)) {
        frame.tint(
            0,
            row(to),
            WIDTH,
            row(from) - row(to),
            PEDAL_MARK,
            PEDAL_TINT,
        );
        if from > now {
            let edge = row(from).saturating_sub(PEDAL_EDGE);
            frame.tint(0, edge, WIDTH, PEDAL_EDGE, PEDAL_MARK, PEDAL_LINE_TINT);
        }
    }
    let each_c = scene
        .keys
        .iter()
        .zip(LOWEST_KEY..)
        .filter(|(_, n)| n % 12 == 0);
    for (k, _) in each_c {
        frame.tint(k.x, 0, 1, top, LINE, OCTAVE_LINE_TINT);
    }
    for &t in scene.bars.iter().filter(|&&t| falling(now, t, t)) {
        frame.tint(0, row(t), WIDTH, 1, LINE, BAR_LINE_TINT);
    }
    let pedal_down = scene
        .pedal
        .iter()
        .any(|&(from, to)| from <= now && now < to);
    if pedal_down {
        let strip = top - PEDAL_STRIP;
        frame.tint(0, strip, WIDTH, PEDAL_STRIP, PEDAL_MARK, PEDAL_LINE_TINT);
    }
}

fn draw_notes(frame: &mut Frame, light: &mut Frame, scene: &Scene, now: f64) {
    let top = scene.keyboard_top;
    for black in [false, true] {
        let visible = scene.notes.iter().filter(|n| falling(now, n.on, n.off));
        for n in visible.filter(|n| scene.keys[n.key].black == black) {
            let k = &scene.keys[n.key];
            let area = Area {
                left: k.x as f64 + 1.0,
                top: row_of(n.off, now, top),
                right: (k.x + k.width) as f64 - 1.0,
                bottom: row_of(n.on, now, top),
            };
            frame.around(area, NOTE_RADIUS, 1.0, top, |px, d, _, _| {
                mix(px, SHADOW, NOTE_BACKING * coverage(d, 1.0));
            });
            let edge = lighten(n.color, NOTE_EDGE_LIGHT);
            light.around(area, NOTE_RADIUS, 1.0, top, |px, d, _, _| {
                let inner = (1.0 + d / NOTE_INNER_REACH).max(0.0).powi(2);
                add(
                    px,
                    n.color,
                    (NOTE_FILL + NOTE_INNER_GLOW * inner) * coverage(d, 1.0),
                );
                let ring = (d + NOTE_LINE / 2.0).abs() - NOTE_LINE / 2.0;
                add(px, edge, NOTE_EDGE_LEVEL * coverage(ring, 1.0));
            });
        }
    }
}

fn light_keys(on_keys: &mut [[f32; 3]], scene: &Scene, lit: &[Lit]) {
    let hit = HIT_GLOW.map(|c| f32::from(c) / 255.0);
    for (row, line) in on_keys.chunks_exact_mut(WIDTH).enumerate() {
        let depth = row as f32 / KEYBOARD_HEIGHT as f32;
        let spill = HIT_SPILL * (-depth * HIT_SPILL_FALL).exp();
        line.fill(std::array::from_fn(|i| AMBIENT[i] + spill * hit[i]));
    }
    for (k, l) in scene.keys.iter().zip(lit).filter(|(_, l)| l.level > 0.0) {
        let color = l.color.map(|c| f32::from(c) / 255.0);
        let lx = k.x as f32 + k.width as f32 / 2.0;
        let front = if k.black {
            BLACK_KEY_HEIGHT
        } else {
            KEYBOARD_HEIGHT
        } as f32;
        let from = (lx - LIGHT_REACH).max(0.0) as usize;
        let to = ((lx + LIGHT_REACH) as usize).min(WIDTH);
        let level = l.level as f32;
        for (row, line) in on_keys.chunks_exact_mut(WIDTH).enumerate() {
            let y = row as f32 + 0.5;
            let back = row < BLACK_KEY_HEIGHT;
            for (col, px) in line.iter_mut().enumerate().take(to).skip(from) {
                let x = col as f32 + 0.5;
                let on_black_key = back && black_column(scene, col);
                let impact_open = if on_black_key {
                    1.0
                } else {
                    1.0 - shadow(scene, lx, -LIGHT_ABOVE, x, y)
                };
                let d = (x - lx).hypot(y + LIGHT_ABOVE) / LIGHT_FALLOFF;
                let impact = POINT_LIGHT * impact_open / (1.0 + d * d);
                let blocked = back && !on_black_key && black_between(scene, k, col);
                // Past a black key, only the part of the glow in front of the black keys reaches.
                let dy = if blocked {
                    BLACK_KEY_HEIGHT as f32 - y
                } else {
                    (y - front).max(0.0)
                };
                let d = (x - lx).hypot(dy) / LIGHT_FALLOFF;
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
    let to = ((BLACK_KEY_HEIGHT as f32 - ly) / (y - ly)).min(1.0);
    if to <= from {
        return 0.0;
    }
    let (xa, xb) = (lx + (x - lx) * from, lx + (x - lx) * to);
    let a = (xa.min(xb).max(0.0) as usize).min(WIDTH - 1);
    let b = (xa.max(xb).ceil() as usize).clamp(a + 1, WIDTH);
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
    let top = scene.keyboard_top;
    let bottom = top + KEYBOARD_HEIGHT;
    let light_at = |col: usize, row: usize| on_keys[(row - top) * WIDTH + col];
    let keys = scene.keys.iter().zip(lit);
    for (k, l) in keys.clone().filter(|(k, _)| !k.black) {
        let given = emission(l);
        let lip_top = bottom - WHITE_LIP;
        frame.each(k.x, top, k.width, KEYBOARD_HEIGHT, |px, col, row| {
            let t = (row - top) as f64 / KEYBOARD_HEIGHT as f64;
            let surface = match () {
                () if row == lip_top => GAP,
                () if row > lip_top => shade(WHITE, 0.7),
                () if col == k.x + 1 => lighten(WHITE, 0.4),
                () => shade(WHITE, 0.9 + 0.1 * t),
            };
            px.copy_from_slice(&shine(surface, light_at(col, row), given));
        });
        frame.fill(k.x, top, 1, KEYBOARD_HEIGHT, GAP);
    }
    for k in scene.keys.iter().filter(|k| k.black) {
        let area = Area {
            left: (k.x + 2) as f64,
            top: top as f64,
            right: (k.x + k.width + 5) as f64,
            bottom: (top + BLACK_KEY_HEIGHT + 6) as f64,
        };
        frame.around(area, 4.0, KEY_SHADOW_SOFT, bottom, |px, d, _, _| {
            mix(px, SHADOW, KEY_SHADOW_ALPHA * coverage(d, KEY_SHADOW_SOFT));
        });
    }
    let reflection = BLACK_REFLECTION.map(|c| f32::from(c) / 255.0);
    // The light a black key gives back: its gloss, the hit line on its top rows, and its own.
    let black_given = |l: &Lit, light: [f32; 3], row: usize| -> [f32; 3] {
        let own = emission(l);
        let near_top = 1.0 - ((row - top) as f32 / REFLECTION_ROWS as f32).min(1.0);
        std::array::from_fn(|i| BLACK_GLOSS * light[i] + 0.5 * near_top * reflection[i] + own[i])
    };
    for (k, l) in keys.filter(|(k, _)| k.black) {
        let key_bottom = (top + BLACK_KEY_HEIGHT) as f64;
        let (left, right) = (k.x as f64, (k.x + k.width) as f64);
        let body = Area {
            left,
            top: top as f64 - 8.0,
            right,
            bottom: key_bottom,
        };
        frame.around(body, 3.0, 1.0, bottom, |px, d, col, row| {
            if row < top {
                return;
            }
            let t = (row - top) as f64 / BLACK_KEY_HEIGHT as f64;
            let edge = col as f64 + 0.5 - left;
            let surface = match () {
                () if edge < 2.0 => lighten(BLACK, 0.12),
                () if edge > right - left - 1.0 => shade(BLACK, 0.6),
                () => shade(BLACK, 0.8 + 0.6 * t),
            };
            let light = light_at(col, row);
            mix(
                px,
                shine(surface, light, black_given(l, light, row)),
                coverage(d, 1.0),
            );
        });
        let cap_height = BLACK_LIP as f64;
        let cap = Area {
            left: left + 2.0,
            top: key_bottom - cap_height - 2.0,
            right: right - 2.0,
            bottom: key_bottom - 1.0,
        };
        frame.around(cap, 4.0, 1.0, bottom, |px, d, col, row| {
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
    let top = scene.keyboard_top;
    let line = top as f64;
    light.sharp.light(
        0,
        top.saturating_sub(1),
        WIDTH,
        HIT_LINE_WIDTH,
        HIT_LINE,
        1.0,
    );
    light.sharp.light(0, top, WIDTH, 1, [255; 3], HIT_CORE);
    light.glow_box(0.0, line - 3.0, WIDTH as f64, 7.0, HIT_GLOW, HIT_GLOW_GAIN);
    for (k, l) in scene.keys.iter().zip(lit).filter(|(_, l)| l.level > 0.0) {
        let height = if k.black {
            BLACK_KEY_HEIGHT
        } else {
            KEYBOARD_HEIGHT
        } as f64;
        let (x, width) = (k.x as f64, k.width as f64);
        light.glow_box(x, line, width, height, l.color, KEY_GLOW_GAIN * l.level);
        let spot = HIT_POINT_KEYS * width;
        let rows = HIT_POINT_ROWS as f64;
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
    let line = scene.keyboard_top as f64;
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
                let x = k.x as f64 + a * k.width as f64 + (b - 0.5) * SPARK_DRIFT * age;
                let rise = SPARK_RISE * (0.3 + c) * age * (1.0 - age / (2.0 * SPARK_LIFE));
                let radius = 1.0 + d * 1.5;
                let fade = (1.0 - age / SPARK_LIFE).powi(2);
                let y = line - rise;
                let dot = Area {
                    left: x - radius,
                    top: y - radius,
                    right: x + radius,
                    bottom: y + radius,
                };
                light.around(dot, radius, 1.5, HEIGHT, |px, d, _, _| {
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

fn pedal_spans(p: &Performance, end: f64) -> Vec<(f64, f64)> {
    let mut spans = Vec::new();
    let mut pressed: Option<f64> = None;
    for &(tick, value) in &p.pedal {
        let t = seconds(&p.tempo, tick);
        match (pressed, value >= 64) {
            (None, true) => pressed = Some(t),
            (Some(from), false) => {
                spans.push((from, t));
                pressed = None;
            }
            (None, false) | (Some(_), true) => {}
        }
    }
    spans.extend(pressed.map(|from| (from, end)));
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
fn layout(p: &Performance, src: Option<&sheet::Source>, hands: Hands) -> Result<Scene, String> {
    let Some(src) = src else {
        return Ok(scene(HEIGHT - KEYBOARD_HEIGHT, None, hands));
    };
    let slot = (HEIGHT as f64 * SHEET_PART) as usize;
    let sheet = sheet::prepare(src, &timed_bars(p, src), WIDTH, slot)?;
    let band = sheet.height();
    Ok(match src.place {
        Place::Below => scene(
            HEIGHT - band - KEYBOARD_HEIGHT,
            Some((sheet, HEIGHT - band)),
            hands,
        ),
        Place::Top => scene(HEIGHT - KEYBOARD_HEIGHT, Some((sheet, 0)), hands),
    })
}

fn scene(keyboard_top: usize, sheet: Option<(Sheet, usize)>, hands: Hands) -> Scene {
    let keys = keys();
    let mut black = vec![0; WIDTH];
    for k in keys.iter().filter(|k| k.black) {
        black[k.x..(k.x + k.width).min(WIDTH)].fill(1);
    }
    let black_before = std::iter::once(0)
        .chain(black.iter().scan(0, |sum, b| {
            *sum += b;
            Some(*sum)
        }))
        .collect();
    Scene {
        keyboard_top,
        hands,
        sheet,
        keys,
        black_before,
        notes: Vec::new(),
        pedal: Vec::new(),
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
        out.write_all(&frame.0)
            .map_err(|e| format!("cannot write the frames to ffmpeg: {e}"))
    };
    std::thread::scope(|s| {
        let lanes: Vec<_> = (0..threads)
            .map(|_| {
                let (job, jobs) = mpsc::channel::<(f64, Frame)>();
                let (done, finished) = mpsc::channel::<Frame>();
                s.spawn(move || {
                    let mut light = Light::new();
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
                Frame::new()
            } else {
                let drawn = finished.recv().map_err(|_| failed())?;
                write(&drawn)?;
                drawn
            };
            match backdrop.as_mut() {
                Some(b) => b.read(&mut frame)?,
                None => frame.fill(0, 0, WIDTH, HEIGHT, BACKGROUND),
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
    out: &Path,
) -> Result<(), String> {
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
        bars: p.bars.iter().map(|b| seconds(&p.tempo, b.start)).collect(),
        ..layout(p, sheet, *hands)?
    };
    let mut backdrop = background.map(Backdrop::open).transpose()?;
    let size = format!("{WIDTH}x{HEIGHT}");
    let mut encoder = ffmpeg()
        .args(["-f", "rawvideo", "-pix_fmt", "rgb24"])
        .args(["-s", &size, "-r", &FPS.to_string(), "-i", "-"])
        // YouTube encodes every upload again: a cleaner source keeps the soft glows free of blocks.
        .args(["-c:v", "libx264", "-preset", "slow", "-crf", "16"])
        .args(["-pix_fmt", "yuv420p", "-an"])
        .arg(out)
        .stdin(Stdio::piped())
        .spawn()
        .map_err(|e| format!("cannot start ffmpeg: {e}. {NO_FFMPEG}"))?;
    let written = {
        let stdin = encoder.stdin.as_mut().ok_or("cannot write to ffmpeg")?;
        let frames = ((LEAD_IN + end) * FPS).ceil() as usize;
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

// The video of `render` with the audio of `wav`, which starts after the lead-in.
pub fn mux(video: &Path, wav: &Path, out: &Path) -> Result<(), String> {
    let delay = format!("adelay={}:all=1", LEAD_IN * 1000.0);
    let status = ffmpeg()
        .arg("-i")
        .arg(video)
        .arg("-i")
        .arg(wav)
        .args(["-c:v", "copy", "-c:a", "aac", "-b:a", "192k", "-af", &delay])
        .args(["-shortest", "-movflags", "+faststart"])
        .arg(out)
        .status()
        .map_err(|e| format!("cannot start ffmpeg: {e}. {NO_FFMPEG}"))?;
    if status.success() {
        return Ok(());
    }
    Err(format!("ffmpeg failed ({status})"))
}
