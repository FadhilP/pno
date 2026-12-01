use std::path::Path;

use crate::perform::BarOnsets;
use crate::render;
use crate::video::{Light, Rgb, between};

#[derive(Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub enum Place {
    Below,
    Top,
}

// What the performance plays, in seconds: each key with its start and end, and the times that the
// pedal is down.
pub struct Heard {
    pub keys: Vec<(i32, f64, f64)>,
    pub pedal: Vec<(f64, f64)>,
}

pub struct Source {
    pub place: Place,
    // MusicXML with no title frame and no pedal marks.
    pub xml: String,
    pub bars: Vec<BarOnsets>,
}

// The page is one long line of music: there are no line breaks, and a wide page, whose last system
// MuseScore does not stretch.
fn style(page_width: f64) -> String {
    let printable = page_width - 2.0 * PAGE_MARGIN;
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<museScore version="4.40">
  <Style>
    <pageWidth>{page_width}</pageWidth>
    <pageHeight>{PAGE_HEIGHT}</pageHeight>
    <pagePrintableWidth>{printable}</pagePrintableWidth>
    <pageEvenLeftMargin>{PAGE_MARGIN}</pageEvenLeftMargin>
    <pageOddLeftMargin>{PAGE_MARGIN}</pageOddLeftMargin>
    <pageEvenTopMargin>{PAGE_MARGIN}</pageEvenTopMargin>
    <pageEvenBottomMargin>{PAGE_MARGIN}</pageEvenBottomMargin>
    <pageOddTopMargin>{PAGE_MARGIN}</pageOddTopMargin>
    <pageOddBottomMargin>{PAGE_MARGIN}</pageOddBottomMargin>
    <pageTwosided>0</pageTwosided>
    <enableVerticalSpread>0</enableVerticalSpread>
    <createMultiMeasureRests>0</createMultiMeasureRests>
    <lastSystemFillLimit>1</lastSystemFillLimit>
    <showHeader>0</showHeader>
    <showFooter>0</showFooter>
  </Style>
</museScore>
"#
    )
}
// In inches. A first guess at the width of the line; if the score does not fit, it is laid out again.
const INCHES_PER_BAR: f64 = 2.0;
const PAGE_HEIGHT: f64 = 8.0;
const PAGE_MARGIN: f64 = 0.590551;
// MuseScore draws each note and rest with its stem, flags and accidentals, and each sign on it, in
// a colour that names its group (the notes of a measure that start and end together; a rolled
// note, a grace note and the note after a grace each have a group of their own), and each tie in a
// colour of its own: the codes of the score are counted in order, and code n gets the colour
// #80xxxx with xxxx = n % MARK_CODES. The SVG page keeps the colour exactly; the codes stay below
// #808080, so that no code is a grey. The notes of a bar whose onsets do not match the performance
// stay black. Beams stay black: MuseScore draws its own.
const MARK_CODES: usize = 0x8080;
const MARK_RED: u8 = 0x80;
// MuseScore writes an SVG page in 1200 units to the inch.
const SVG_UNITS_PER_INCH: f64 = 1200.0;

// The page is drawn at DPI times the scale of the video frame.
const DPI: f64 = 160.0;
// MuseScore writes positions in twelfths of a pixel of the -r resolution.
const POSITION_UNIT: f64 = 12.0;
// In inches: the middle of a note head from the left of its segment (0.6 of MuseScore's 1.764 mm
// staff space), and the room of the brace and the marks at the ends of a system, outside its measures.
const HEAD_MIDDLE: f64 = 0.6 * 1.764 / 25.4;
const SIDE: f64 = 0.2;

// A written measure: x positions in the line of music.
pub struct Measure {
    pub left: f64,
    pub right: f64,
    // The note and rest columns, from left to right.
    pub columns: Vec<f64>,
}

// A played bar in seconds, with the time of each written onset.
pub struct TimedBar {
    pub bar: usize,
    pub start: f64,
    pub end: f64,
    pub onsets: Vec<f64>,
}

// The cursor is at x at this time, and moves in a line to the next anchor of the same played bar.
#[derive(Debug, PartialEq)]
pub struct Anchor {
    pub time: f64,
    pub x: f64,
    pub played: usize,
}

// Each played bar has its own anchors, so that a bar whose columns MuseScore lays out
// differently from its onsets (a tremolo, notes across the staves) moves the cursor in a line
// across the bar and the other bars stay exact.
pub fn anchors(measures: &[Measure], played: &[TimedBar]) -> Vec<Anchor> {
    let mut out = Vec::new();
    for (k, bar) in played.iter().enumerate() {
        let m = &measures[bar.bar];
        let one_each = !bar.onsets.is_empty() && bar.onsets.len() == m.columns.len();
        let columns: Vec<(f64, f64)> = if one_each {
            bar.onsets
                .iter()
                .copied()
                .zip(m.columns.iter().copied())
                .collect()
        } else {
            vec![(bar.start, m.columns.first().copied().unwrap_or(m.left))]
        };
        let points = columns.into_iter().chain([(bar.end, m.right)]);
        out.extend(points.map(|(time, x)| Anchor { time, x, played: k }));
    }
    out
}

// The played bar and the x of the cursor at a time; before the first anchor, the first.
pub fn cursor(anchors: &[Anchor], now: f64) -> Option<(usize, f64)> {
    let next = anchors.partition_point(|a| a.time <= now);
    let Some(at) = next.checked_sub(1).map(|i| &anchors[i]) else {
        return anchors.first().map(|a| (a.played, a.x));
    };
    match anchors.get(next) {
        Some(to) if to.played == at.played && to.time > at.time => {
            let part = (now - at.time) / (to.time - at.time);
            Some((at.played, at.x + (to.x - at.x) * part))
        }
        _ => Some((at.played, at.x)),
    }
}

// The ink of the line of music, white on clear: 0 is no ink. `note` is the part of it that is
// notes that can light, and `id` names the note of each pixel (note_id), 0 for none.
pub struct System {
    ink: Vec<u8>,
    note: Vec<u8>,
    id: Vec<u16>,
    width: usize,
    height: usize,
    staff_top: f64,
    staff_bottom: f64,
}

// The id of the notes of a group, as System::id has it; 0 is none.
fn note_id(group: usize) -> u16 {
    (1 + group % MARK_CODES) as u16
}

pub struct Sheet {
    place: Place,
    // The scale of the video frame, for the sizes in pixels of the band.
    scale: f64,
    system: System,
    measures: Vec<Measure>,
    // The written bar of each played bar.
    bars: Vec<usize>,
    glows: Vec<Glow>,
    anchors: Vec<Anchor>,
    views: Vec<View>,
}

// From this time the line slides to show the frame from x `shift` of the line.
struct View {
    start: f64,
    shift: f64,
}

fn views(anchors: &[Anchor], line_width: usize, width: usize) -> Vec<View> {
    let width = width as f64;
    let room = line_width as f64 - width;
    let fit = |x: f64| {
        if room <= 0.0 {
            room / 2.0
        } else {
            (x - LAND_AT * width).clamp(0.0, room)
        }
    };
    let Some(first) = anchors.first() else {
        return Vec::new();
    };
    let mut out = vec![View {
        start: f64::NEG_INFINITY,
        shift: fit(first.x),
    }];
    for (k, a) in anchors.iter().enumerate() {
        let shift = out.last().map_or(0.0, |v| v.shift);
        let turn = shift + TURN_AT * width;
        let (start, x) = match k.checked_sub(1).map(|p| &anchors[p]) {
            Some(p) if a.x > turn && p.played == a.played && p.x < turn => {
                let part = (turn - p.x) / (a.x - p.x);
                (p.time + (a.time - p.time) * part, turn)
            }
            _ if a.x > turn || a.x < shift => (a.time, a.x),
            _ => continue,
        };
        let next = fit(x);
        if next != shift {
            out.push(View { start, shift: next });
        }
    }
    out
}

#[derive(Clone, Copy)]
struct Rect {
    page: usize,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
}

fn positions(path: &Path) -> Result<Vec<Rect>, String> {
    let text = std::fs::read_to_string(path)
        .map_err(|e| format!("cannot read {}: {e}", path.display()))?;
    let doc = roxmltree::Document::parse(&text)
        .map_err(|e| format!("cannot read {}: {e}", path.display()))?;
    let mut out: Vec<(f64, Rect)> = doc
        .descendants()
        .filter(|n| n.has_tag_name("element"))
        .map(|n| {
            let num = |k: &str| {
                n.attribute(k)
                    .and_then(|v| v.parse::<f64>().ok())
                    .ok_or_else(|| format!("{}: an element has no {k}", path.display()))
            };
            let rect = Rect {
                page: num("page")? as usize,
                x: num("x")? / POSITION_UNIT,
                y: num("y")? / POSITION_UNIT,
                w: num("sx")? / POSITION_UNIT,
                h: num("sy")? / POSITION_UNIT,
            };
            Ok((num("id")?, rect))
        })
        .collect::<Result<_, String>>()?;
    out.sort_by(|a, b| a.0.total_cmp(&b.0));
    Ok(out.into_iter().map(|(_, r)| r).collect())
}

fn same_row(a: &Rect, b: &Rect) -> bool {
    a.page == b.page && (a.y - b.y).abs() < 1.0
}

// A shape of the SVG page, in pixels of the page at the -r resolution, ready to fill: how dark its
// ink is (255 for black) and the note id of its colour, 0 for none.
struct Shape {
    path: tiny_skia::Path,
    rule: tiny_skia::FillRule,
    ink: u8,
    id: u16,
    class: Class,
    // A beam: the page x where the part over each stem starts, and its note id.
    parts: Vec<(f32, u16)>,
}

impl Shape {
    fn id_at(&self, x: f32) -> u16 {
        let part = self.parts.iter().rev().find(|p| p.0 <= x);
        part.map_or(self.id, |p| p.1)
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Class {
    Head,
    Stem,
    Hook,
    Beam,
    Trill,
    Tempo,
    Other,
}

// The shapes that MuseScore draws on an SVG page: its `path` and `polyline` elements, filled and
// stroked as SVG does.
// `words_first` names the tempo marks whose first shape is their words, which do not light.
fn page_shapes(svg: &str, dpi: f64, words_first: &[u16]) -> Result<Vec<Shape>, String> {
    let doc =
        roxmltree::Document::parse(svg).map_err(|e| format!("cannot read the score page: {e}"))?;
    let scale = (dpi / SVG_UNITS_PER_INCH) as f32;
    let mut out = Vec::new();
    for e in doc.descendants() {
        let Some(geometry) = svg_geometry(e)? else {
            continue;
        };
        let to_page = tiny_skia::Transform::from_scale(scale, scale).pre_concat(svg_transform(e)?);
        let number = |name: &str, default: f32| {
            e.attribute(name)
                .and_then(|v| v.parse::<f32>().ok())
                .unwrap_or(default)
        };
        let class = match e.attribute("class") {
            Some("Note") => Class::Head,
            Some("TrillSegment") => Class::Trill,
            Some("Stem") => Class::Stem,
            Some("Hook") => Class::Hook,
            Some("Beam") => Class::Beam,
            Some("Tempo") => Class::Tempo,
            _ => Class::Other,
        };
        let fill = svg_color(e.attribute("fill").unwrap_or("#000000"))?;
        if let Some(color) = fill {
            let rule = match e.attribute("fill-rule") {
                Some("evenodd") => tiny_skia::FillRule::EvenOdd,
                _ => tiny_skia::FillRule::Winding,
            };
            out.extend(shape(
                geometry.clone().transform(to_page),
                rule,
                color,
                class,
            ));
        }
        if let Some(color) = svg_color(e.attribute("stroke").unwrap_or("none"))? {
            let stroke = tiny_skia::Stroke {
                width: number("stroke-width", 1.0),
                miter_limit: number("stroke-miterlimit", 4.0),
                line_cap: match e.attribute("stroke-linecap") {
                    Some("round") => tiny_skia::LineCap::Round,
                    Some("square") => tiny_skia::LineCap::Square,
                    _ => tiny_skia::LineCap::Butt,
                },
                line_join: match e.attribute("stroke-linejoin") {
                    Some("round") => tiny_skia::LineJoin::Round,
                    Some("bevel") => tiny_skia::LineJoin::Bevel,
                    _ => tiny_skia::LineJoin::Miter,
                },
                dash: None,
            };
            let outline = geometry
                .stroke(&stroke, scale)
                .and_then(|p| p.transform(to_page));
            out.extend(shape(outline, tiny_skia::FillRule::Winding, color, class));
        }
    }
    light_trills(&mut out);
    light_hooks(&mut out);
    light_beams(&mut out);
    let mut seen = Vec::new();
    for s in out.iter_mut().filter(|s| s.class == Class::Tempo) {
        if words_first.contains(&s.id) && !seen.contains(&s.id) {
            seen.push(s.id);
            s.id = 0;
        }
    }
    Ok(out)
}

// MuseScore draws a trill sign and its wavy line without the colour that the MusicXML gives them.
// The pieces of one trill come in a row, each next to the one before; they take the note id of
// the note head nearest below the sign, within the width of the sign.
fn light_trills(shapes: &mut [Shape]) {
    let mut k = 0;
    while k < shapes.len() {
        if shapes[k].class != Class::Trill {
            k += 1;
            continue;
        }
        let sign = shapes[k].path.bounds();
        let mut end = k + 1;
        while end < shapes.len() && shapes[end].class == Class::Trill {
            let (before, next) = (shapes[end - 1].path.bounds(), shapes[end].path.bounds());
            if next.left() > before.right() + sign.height() {
                break;
            }
            end += 1;
        }
        let middle = (sign.left() + sign.right()) / 2.0;
        let below = |s: &&Shape| {
            let b = s.path.bounds();
            let centred = ((b.left() + b.right()) / 2.0 - middle).abs() <= sign.width();
            s.class == Class::Head && s.id != 0 && centred && b.top() >= sign.bottom()
        };
        let head = shapes
            .iter()
            .filter(below)
            .min_by(|a, b| a.path.bounds().top().total_cmp(&b.path.bounds().top()))
            .map(|s| s.id);
        if let Some(id) = head {
            shapes[k..end].iter_mut().for_each(|s| s.id = id);
        }
        k = end;
    }
}

// MuseScore draws the flag of a note without the colour of its note; the flag starts at the end of
// its stem, so it takes the note id of the stem it touches.
fn light_hooks(shapes: &mut [Shape]) {
    let stems: Vec<(tiny_skia::Rect, u16)> = shapes
        .iter()
        .filter(|s| s.class == Class::Stem && s.id != 0)
        .map(|s| (s.path.bounds(), s.id))
        .collect();
    for hook in shapes.iter_mut().filter(|s| s.class == Class::Hook) {
        let h = hook.path.bounds();
        let gap = |stem: &tiny_skia::Rect| ((stem.left() + stem.right()) / 2.0 - h.left()).abs();
        let touches = |stem: &tiny_skia::Rect| {
            let beside = gap(stem) <= h.width() / 2.0;
            beside && stem.top() <= h.bottom() && stem.bottom() >= h.top()
        };
        let stem = stems
            .iter()
            .filter(|(b, _)| touches(b))
            .min_by(|(a, _), (b, _)| gap(a).total_cmp(&gap(b)));
        if let Some(&(_, id)) = stem {
            hook.id = id;
        }
    }
}

// MuseScore draws a beam without colour. Each stem that reaches the beam lights the part of it
// from halfway to the stem before to halfway to the stem after, so the light moves along it.
fn light_beams(shapes: &mut [Shape]) {
    let stems: Vec<(tiny_skia::Rect, u16)> = shapes
        .iter()
        .filter(|s| s.class == Class::Stem)
        .map(|s| (s.path.bounds(), s.id))
        .collect();
    for beam in shapes.iter_mut().filter(|s| s.class == Class::Beam) {
        let b = beam.path.bounds();
        let mut under: Vec<(f32, u16)> = stems
            .iter()
            .filter(|(s, _)| {
                let x = (s.left() + s.right()) / 2.0;
                let along = x >= b.left() - s.width() && x <= b.right() + s.width();
                along && s.top() <= b.bottom() && s.bottom() >= b.top()
            })
            .map(|(s, id)| ((s.left() + s.right()) / 2.0, *id))
            .collect();
        under.sort_by(|a, b| a.0.total_cmp(&b.0));
        let starts = std::iter::once(f32::NEG_INFINITY)
            .chain(under.windows(2).map(|w| f32::midpoint(w[0].0, w[1].0)));
        beam.parts = starts.zip(under.iter().map(|s| s.1)).collect();
    }
}

fn shape(
    path: Option<tiny_skia::Path>,
    rule: tiny_skia::FillRule,
    [r, g, b]: [u8; 3],
    class: Class,
) -> Option<Shape> {
    let ink = 255 - r.min(g).min(b);
    let id = if r == MARK_RED {
        note_id(usize::from(g) << 8 | usize::from(b))
    } else {
        0
    };
    Some(Shape {
        path: path?,
        rule,
        ink,
        id,
        class,
        parts: Vec::new(),
    })
    .filter(|s| s.ink > 0)
}

// The outline of a `path` (M, L, C and Z, in absolute coordinates, as MuseScore writes them) or a
// `polyline`; None for another element.
fn svg_geometry(e: roxmltree::Node) -> Result<Option<tiny_skia::Path>, String> {
    let numbers = |text: &str| -> Result<Vec<f32>, String> {
        text.split(|c: char| c == ',' || c.is_whitespace())
            .filter(|s| !s.is_empty())
            .map(|s| {
                s.parse::<f32>()
                    .map_err(|_| format!("the score page has a bad number {s}"))
            })
            .collect()
    };
    let mut pb = tiny_skia::PathBuilder::new();
    if e.has_tag_name("polyline") {
        let points = numbers(e.attribute("points").unwrap_or(""))?;
        for (i, p) in points.chunks_exact(2).enumerate() {
            if i == 0 {
                pb.move_to(p[0], p[1]);
            } else {
                pb.line_to(p[0], p[1]);
            }
        }
        return Ok(pb.finish());
    }
    if !e.has_tag_name("path") {
        return Ok(None);
    }
    let d = e.attribute("d").unwrap_or("");
    let starts: Vec<usize> = d
        .char_indices()
        .filter(|(_, c)| c.is_ascii_alphabetic())
        .map(|(i, _)| i)
        .chain([d.len()])
        .collect();
    for at in starts.windows(2) {
        let command = &d[at[0]..=at[0]];
        let args = numbers(&d[at[0] + 1..at[1]])?;
        match command {
            "M" => args.chunks_exact(2).enumerate().for_each(|(i, p)| {
                if i == 0 {
                    pb.move_to(p[0], p[1]);
                } else {
                    pb.line_to(p[0], p[1]);
                }
            }),
            "L" => args.chunks_exact(2).for_each(|p| pb.line_to(p[0], p[1])),
            "C" => args
                .chunks_exact(6)
                .for_each(|p| pb.cubic_to(p[0], p[1], p[2], p[3], p[4], p[5])),
            "Z" | "z" => pb.close(),
            other => {
                return Err(format!(
                    "the score page has an SVG path command {other} that pno does not draw"
                ));
            }
        }
    }
    Ok(pb.finish())
}

// The `transform` of an element: none, or `matrix(a,b,c,d,e,f)` as MuseScore writes it.
fn svg_transform(e: roxmltree::Node) -> Result<tiny_skia::Transform, String> {
    let Some(text) = e.attribute("transform") else {
        return Ok(tiny_skia::Transform::identity());
    };
    let values: Option<Vec<f32>> = text
        .strip_prefix("matrix(")
        .and_then(|t| t.strip_suffix(')'))
        .map(|t| t.split(',').filter_map(|v| v.trim().parse().ok()).collect());
    match values.as_deref() {
        Some(&[a, b, c, d, e, f]) => Ok(tiny_skia::Transform::from_row(a, b, c, d, e, f)),
        _ => Err(format!(
            "the score page has a transform {text} that pno does not draw"
        )),
    }
}

// A colour as MuseScore writes it: `#rrggbb`, or `none`.
fn svg_color(text: &str) -> Result<Option<[u8; 3]>, String> {
    if text == "none" {
        return Ok(None);
    }
    let hex = text.strip_prefix('#').filter(|h| h.len() == 6);
    let channel = |i: usize| hex.and_then(|h| u8::from_str_radix(&h[i..i + 2], 16).ok());
    match (channel(0), channel(2), channel(4)) {
        (Some(r), Some(g), Some(b)) => Ok(Some([r, g, b])),
        _ => Err(format!(
            "the score page has a colour {text} that pno does not read"
        )),
    }
}

// The line of music from x0 to x1, and from the top of its ink to the bottom, at least the staves
// (pixels of the page); drawn at the scale that fits it in slot rows, which it returns too.
fn draw_system(shapes: &[Shape], x0: f64, x1: f64, staves: &Rect, slot: usize) -> (System, f64) {
    // Not Path::bounds: it holds the control points of a curve, far above a slur.
    let bounds = |s: &Shape| {
        let b = s.path.compute_tight_bounds().unwrap_or(s.path.bounds());
        [b.left(), b.top(), b.right(), b.bottom()].map(f64::from)
    };
    let inside: Vec<&Shape> = shapes
        .iter()
        .filter(|s| {
            let [left, _, right, _] = bounds(s);
            right > x0 && left < x1
        })
        .collect();
    let top = inside.iter().map(|s| bounds(s)[1]).fold(staves.y, f64::min);
    let bottom = inside
        .iter()
        .map(|s| bounds(s)[3])
        .fold(staves.y + staves.h, f64::max);
    let fit = (slot as f64 / (bottom - top)).min(1.0);
    let width = ((x1 - x0) * fit).ceil() as usize;
    let height = ((bottom - top) * fit).ceil() as usize;
    let mut ink = vec![0u8; width * height];
    let mut note = vec![0u8; width * height];
    let mut id = vec![0u16; width * height];
    let mut best = vec![0u8; width * height];
    let place = tiny_skia::Transform::from_row(
        fit as f32,
        0.0,
        0.0,
        fit as f32,
        (-x0 * fit) as f32,
        (-top * fit) as f32,
    );
    let over =
        |under: u8, cover: u8| under + ((255 - u16::from(under)) * u16::from(cover) / 255) as u8;
    for s in inside {
        let Some(path) = s.path.clone().transform(place) else {
            continue;
        };
        let b = path.bounds();
        let left = (b.left().floor().max(0.0) as usize).min(width);
        let right = (b.right().ceil().max(0.0) as usize).min(width);
        let upper = (b.top().floor().max(0.0) as usize).min(height);
        let lower = (b.bottom().ceil().max(0.0) as usize).min(height);
        let Some(mut mask) = tiny_skia::Mask::new((right - left) as u32, (lower - upper) as u32)
        else {
            continue;
        };
        let shift = tiny_skia::Transform::from_translate(-(left as f32), -(upper as f32));
        mask.fill_path(&path, s.rule, true, shift);
        for (k, &cover) in mask.data().iter().enumerate() {
            if cover == 0 {
                continue;
            }
            let (row, col) = (upper + k / (right - left), left + k % (right - left));
            let at = row * width + col;
            let dark = (u16::from(cover) * u16::from(s.ink) / 255) as u8;
            ink[at] = over(ink[at], dark);
            let page_x = x0 + (col as f64 + 0.5) / fit;
            let shape_id = s.id_at(page_x as f32);
            if shape_id == 0 {
                continue;
            }
            note[at] = over(note[at], dark);
            if cover > best[at] {
                best[at] = cover;
                id[at] = shape_id;
            }
        }
    }
    let system = System {
        ink,
        note,
        id,
        width,
        height,
        staff_top: (staves.y - top) * fit,
        staff_bottom: (staves.y + staves.h - top) * fit,
    };
    (system, fit)
}

// The score as one line of music at a scale that fits it in slot rows, and the cursor anchors of
// the played bars.
pub fn prepare(
    src: &Source,
    played: &[TimedBar],
    heard: &Heard,
    width: usize,
    slot: usize,
    scale: f64,
) -> Result<Sheet, String> {
    let dir = render::temp_path("sheet");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
    let result = prepare_in(&dir, src, played, heard, width, slot, scale);
    let _ = std::fs::remove_dir_all(&dir);
    result
}

// The notes of a written measure that start and end together: they share a colour code and
// light up together. `onset` is the rank of their onset in the measure, as TimedBar::onsets has it.
// A note that WrittenNote gives a key has `own`: its key, and how many notes of that key at that
// onset come before it. A `short` note goes dark when its key is up.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Group {
    code: usize,
    onset: usize,
    end: i64,
    own: Option<(i32, usize)>,
    short: bool,
}

type GroupKey = (i64, i64, Option<(i32, usize)>, bool);

// A tie from a note of a measure, with a colour code of its own. It lights while the note it ties
// to sounds: from division `from` to division `end` of measure `stop`.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Tie {
    code: usize,
    stop: usize,
    from: i64,
    end: i64,
}

// A mark of the score with a colour code of its own, at division `at` of a measure. It lights as a
// note does when the cursor reaches it, then glows faintly while it is in effect.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Mark {
    code: usize,
    at: i64,
    kind: MarkKind,
}

// A dynamic is in effect until the next dynamic of its staff (1 or 2), a tempo mark until the next
// tempo mark, and a hairpin until its end: division `end` of measure `stop`, if it has one. A tempo
// mark with words before its metronome mark lights only the metronome mark.
#[derive(Clone, Copy, Debug, PartialEq)]
enum MarkKind {
    Dynamic(i64),
    Tempo(bool),
    Hairpin(Option<(usize, i64)>),
}

impl MarkKind {
    // Marks of one chain end each other.
    fn chain(self) -> Option<(bool, i64)> {
        match self {
            MarkKind::Dynamic(staff) => Some((false, staff)),
            MarkKind::Tempo(_) => Some((true, 0)),
            MarkKind::Hairpin(_) => None,
        }
    }
}

// A written measure in divisions: its onsets, its length, its groups of notes, its ties and its
// marks.
#[derive(Debug, Default)]
struct Written {
    onsets: Vec<i64>,
    len: i64,
    groups: Vec<Group>,
    ties: Vec<Tie>,
    marks: Vec<Mark>,
}

// The score with no line breaks and each note in the colour of its group; and the groups of each
// measure. A measure whose onsets do not match the performance has no groups.
fn marked(xml: &str, bars: &[BarOnsets]) -> Result<(String, Vec<Written>), String> {
    let options = roxmltree::ParsingOptions {
        allow_dtd: true,
        ..Default::default()
    };
    let xml = xml
        .replace("      <print new-system=\"yes\"/>\n", "")
        .replace("      <print new-page=\"yes\"/>\n", "");
    let doc = roxmltree::Document::parse_with_options(&xml, options)
        .map_err(|e| format!("cannot read the score: {e}"))?;
    let mut inserts: Vec<(usize, String)> = Vec::new();
    let mut written = Vec::new();
    let mut count = 0;
    let part = doc.descendants().find(|n| n.has_tag_name("part"));
    let measures: Vec<MeasureNotes> = part
        .into_iter()
        .flat_map(|p| p.children())
        .filter(|n| n.has_tag_name("measure"))
        .map(note_onsets)
        .collect();
    for (m, measure) in measures.iter().enumerate() {
        let notes = &measure.notes;
        let mut onsets: Vec<i64> = notes.iter().map(|n| n.onset).collect();
        onsets.sort_unstable();
        onsets.dedup();
        let mut owns: Vec<(i64, i32)> = Vec::new();
        let keyed: Vec<(roxmltree::Node, GroupKey)> = notes
            .iter()
            .map(|n| {
                let own = n.key.map(|k| {
                    let before = owns.iter().filter(|o| **o == (n.from, k)).count();
                    owns.push((n.from, k));
                    (k, before)
                });
                (n.node, (n.from, n.to, own, n.short))
            })
            .collect();
        let mut keys: Vec<GroupKey> = keyed.iter().map(|k| k.1).collect();
        keys.sort_unstable();
        keys.dedup();
        let ties: Vec<(roxmltree::Node, Tie)> = notes
            .iter()
            .enumerate()
            .filter_map(|(i, n)| {
                let arc = tied(n.node, "start")?;
                Some((arc, tie_stop(&measures, m, i)?))
            })
            .enumerate()
            .map(|(t, (arc, (stop, from, end)))| {
                let code = count + keys.len() + t;
                (
                    arc,
                    Tie {
                        code,
                        stop,
                        from,
                        end,
                    },
                )
            })
            .collect();
        let marks: Vec<(&[roxmltree::Node], Mark)> = measure
            .marks
            .iter()
            .enumerate()
            .map(|(d, raw)| {
                let kind = match raw.kind {
                    RawKind::Dynamic(staff) => MarkKind::Dynamic(staff),
                    RawKind::Tempo(words_first) => MarkKind::Tempo(words_first),
                    RawKind::Hairpin(n) => MarkKind::Hairpin(wedge_stop(&measures, m, raw.at, n)),
                };
                let code = count + keys.len() + ties.len() + d;
                let mark = Mark {
                    code,
                    at: raw.at,
                    kind,
                };
                (raw.signs.as_slice(), mark)
            })
            .collect();
        let first = count;
        count += keys.len() + ties.len() + marks.len();
        if bars.get(m).is_none_or(|b| b.onsets.len() != onsets.len()) {
            written.push(Written::default());
            continue;
        }
        let mut paint = |e: roxmltree::Node, code: usize| {
            let after_name = e.range().start + 1 + e.tag_name().name().len();
            let color = format!(" color=\"#{MARK_RED:02X}{:04X}\"", code % MARK_CODES);
            inserts.push((after_name, color));
        };
        for (note, key) in keyed {
            let Ok(rank) = keys.binary_search(&key) else {
                continue;
            };
            let parts = note
                .children()
                .filter(|c| c.has_tag_name("stem") || c.has_tag_name("accidental"))
                .chain(note_signs(note));
            for e in std::iter::once(note).chain(parts) {
                paint(e, first + rank);
            }
        }
        for (arc, tie) in &ties {
            paint(*arc, tie.code);
        }
        for (signs, mark) in &marks {
            for sign in *signs {
                paint(*sign, mark.code);
            }
        }
        let groups = keys
            .iter()
            .enumerate()
            .map(|(rank, &(from, end, own, short))| Group {
                code: first + rank,
                onset: onsets.partition_point(|&o| o < from),
                end,
                own,
                short,
            })
            .collect();
        written.push(Written {
            onsets,
            len: measure.len,
            groups,
            ties: ties.into_iter().map(|t| t.1).collect(),
            marks: marks.into_iter().map(|d| d.1).collect(),
        });
    }
    inserts.sort_by_key(|i| std::cmp::Reverse(i.0));
    let mut out = xml.clone();
    for (at, text) in inserts {
        out.insert_str(at, &text);
    }
    Ok((out, written))
}

// A written note: its column, and the span in which it sounds, in divisions. A note whose key
// sounds away from its written time (rolled, a grace note, the note after a grace) or ends early
// (staccato) has its key. The two chords of a tremolo both sound for the whole tremolo.
struct WrittenNote<'a, 'i> {
    node: roxmltree::Node<'a, 'i>,
    onset: i64,
    from: i64,
    to: i64,
    key: Option<i32>,
    short: bool,
}

// The `tied` mark of a note that starts or stops a tie.
fn tied<'a, 'i>(note: roxmltree::Node<'a, 'i>, kind: &str) -> Option<roxmltree::Node<'a, 'i>> {
    note.children()
        .filter(|c| c.has_tag_name("notations"))
        .flat_map(|n| n.children())
        .find(|t| t.has_tag_name("tied") && t.attribute("type") == Some(kind))
}

// The marks of a `direction`: each dynamic, and "cresc." or "dim." in words; a tempo mark (its words
// and metronome, when the direction sets a tempo or is system text, as the import reads it); and
// hairpin starts and ends.
// Words of a tempo mark with no metronome mark light only up to this many characters ("a tempo",
// "accel."), not "Tempo di valse".
const TEMPO_WORDS_LIT: usize = 12;
fn direction_marks<'a, 'i>(
    d: roxmltree::Node<'a, 'i>,
    at: i64,
    staff: i64,
    marks: &mut Vec<RawMark<'a, 'i>>,
    wedge_stops: &mut Vec<(i64, i64)>,
) {
    let signs = d
        .children()
        .filter(|c| c.has_tag_name("direction-type"))
        .flat_map(|t| t.children())
        .filter(roxmltree::Node::is_element);
    let sets_tempo = d
        .children()
        .any(|c| c.has_tag_name("sound") && c.has_attribute("tempo"));
    let system =
        d.attribute("system") == Some("only-top") || d.attribute("directive") == Some("yes");
    let has_metronome = d.descendants().any(|c| c.has_tag_name("metronome"));
    let tempo = sets_tempo || system || has_metronome;
    let mut tempo_signs = Vec::new();
    let mut mark = |signs: Vec<roxmltree::Node<'a, 'i>>, kind: RawKind| {
        marks.push(RawMark { signs, at, kind });
    };
    for s in signs {
        let text = s.text().unwrap_or("").trim().to_lowercase();
        let change = ["cresc", "decresc", "dim"]
            .iter()
            .any(|w| text.starts_with(w));
        let number = s
            .attribute("number")
            .and_then(|v| v.parse().ok())
            .unwrap_or(1);
        match (s.tag_name().name(), s.attribute("type")) {
            ("dynamics", _) => mark(vec![s], RawKind::Dynamic(staff)),
            ("words", _) if change => mark(vec![s], RawKind::Dynamic(staff)),
            ("words" | "metronome", _) if tempo => tempo_signs.push(s),
            ("wedge", Some("stop")) => wedge_stops.push((number, at)),
            ("wedge", Some(_)) => mark(vec![s], RawKind::Hairpin(number)),
            _ => {}
        }
    }
    if tempo_signs.is_empty() {
        return;
    }
    let length: usize = tempo_signs
        .iter()
        .filter(|s| s.has_tag_name("words"))
        .map(|s| s.text().unwrap_or("").trim().chars().count())
        .sum();
    let words_first = has_metronome && length > 0;
    // Long words with no metronome mark do not light, but they still end the tempo mark before.
    if !has_metronome && length > TEMPO_WORDS_LIT {
        tempo_signs.clear();
    }
    mark(tempo_signs, RawKind::Tempo(words_first));
}
// The measure and the division where the hairpin of this number that starts at division `at` of
// measure m ends: its next wedge stop.
fn wedge_stop(measures: &[MeasureNotes], m: usize, at: i64, number: i64) -> Option<(usize, i64)> {
    measures
        .iter()
        .enumerate()
        .skip(m)
        .flat_map(|(k, measure)| measure.wedge_stops.iter().map(move |s| (k, *s)))
        .find(|&(k, (n, stop))| n == number && (k > m || stop > at))
        .map(|(k, (_, stop))| (k, stop))
}

// The measure, the onset and the end of the note that the tie from note i of measure m goes to:
// the next note of the same key that a tie stops on, in that measure or the next.
fn tie_stop(measures: &[MeasureNotes], m: usize, i: usize) -> Option<(usize, i64, i64)> {
    let from = key(measures[m].notes[i].node)?;
    measures
        .iter()
        .enumerate()
        .skip(m)
        .take(2)
        .flat_map(|(at, measure)| {
            let skip = if at == m { i + 1 } else { 0 };
            measure.notes.iter().skip(skip).map(move |n| (at, n))
        })
        .find(|(_, n)| key(n.node) == Some(from) && tied(n.node, "stop").is_some())
        .map(|(at, n)| (at, n.onset, n.to))
}

// The signs of one note: articulations, ornaments, the fermata and the roll line; not slurs, ties
// or a trill line, which span notes.
fn note_signs<'a, 'i>(
    note: roxmltree::Node<'a, 'i>,
) -> impl Iterator<Item = roxmltree::Node<'a, 'i>> {
    let groups = ["articulations", "ornaments"];
    note.children()
        .filter(|c| c.has_tag_name("notations"))
        .flat_map(|n| n.children())
        .flat_map(move |c| {
            let inner = groups.iter().any(|g| c.has_tag_name(*g));
            let own = c.has_tag_name("fermata") || c.has_tag_name("arpeggiate");
            let signs: Vec<_> = if inner {
                c.children()
                    .filter(|s| s.is_element() && !s.has_tag_name("wavy-line"))
                    .collect()
            } else if own {
                vec![c]
            } else {
                Vec::new()
            };
            signs
        })
}

// The notes of a measure, its length in divisions, its marks with the elements that draw them, and
// the hairpin ends in it: the number of the hairpin and the division.
struct MeasureNotes<'a, 'i> {
    notes: Vec<WrittenNote<'a, 'i>>,
    len: i64,
    marks: Vec<RawMark<'a, 'i>>,
    wedge_stops: Vec<(i64, i64)>,
}

struct RawMark<'a, 'i> {
    signs: Vec<roxmltree::Node<'a, 'i>>,
    at: i64,
    kind: RawKind,
}

// A hairpin start has the number that its end has.
enum RawKind {
    Dynamic(i64),
    Tempo(bool),
    Hairpin(i64),
}

fn note_onsets<'a, 'i>(measure: roxmltree::Node<'a, 'i>) -> MeasureNotes<'a, 'i> {
    let has = |n: roxmltree::Node, tag: &str| n.children().any(|c| c.has_tag_name(tag));
    let marked = |n: roxmltree::Node, tag: &str| n.descendants().any(|d| d.has_tag_name(tag));
    let number = |n: roxmltree::Node, tag: &str| {
        n.children()
            .find(|c| c.has_tag_name(tag))
            .and_then(|d| d.text()?.trim().parse::<i64>().ok())
    };
    let duration = |n: roxmltree::Node| number(n, "duration").unwrap_or(0);
    let (mut time, mut last, mut len) = (0, 0, 0);
    let (mut last_grace, mut after_grace) = (false, false);
    // MusicXML may write the staccato of a chord on its first note only.
    let mut chord_short = false;
    // The onset and the first note of an open tremolo; the span of the second chord of one.
    let mut tremolo: Option<(i64, usize)> = None;
    let mut second: Option<(i64, i64)> = None;
    let mut out: Vec<WrittenNote> = Vec::new();
    let (mut marks, mut wedge_stops) = (Vec::new(), Vec::new());
    for n in measure.children() {
        match n.tag_name().name() {
            "note" => {
                let chord = has(n, "chord");
                let onset = if chord { last } else { time };
                let grace = has(n, "grace");
                let end = if grace { onset } else { onset + duration(n) };
                if !chord {
                    after_grace = last_grace;
                    last_grace = grace;
                    second = None;
                    let kind = n
                        .descendants()
                        .find(|d| d.has_tag_name("tremolo"))
                        .and_then(|t| t.attribute("type"));
                    match (kind, tremolo) {
                        (Some("start"), _) => tremolo = Some((onset, out.len())),
                        (Some("stop"), Some((start, at))) => {
                            for o in &mut out[at..] {
                                o.to = end;
                            }
                            second = Some((start, end));
                            tremolo = None;
                        }
                        _ => {}
                    }
                }
                let moved = grace || after_grace || marked(n, "arpeggiate");
                let short =
                    marked(n, "staccato") || marked(n, "staccatissimo") || (chord && chord_short);
                chord_short = short;
                let (from, to) = second.unwrap_or((onset, end));
                out.push(WrittenNote {
                    node: n,
                    onset,
                    from,
                    to,
                    key: (moved || short).then(|| key(n)).flatten(),
                    short,
                });
                last = onset;
                if !chord && !grace {
                    time += duration(n);
                }
            }
            "direction" => {
                let at = time + number(n, "offset").unwrap_or(0);
                let staff = number(n, "staff").unwrap_or(1);
                direction_marks(n, at, staff, &mut marks, &mut wedge_stops);
            }
            "backup" => time -= duration(n),
            "forward" => time += duration(n),
            _ => {}
        }
        len = len.max(time);
    }
    MeasureNotes {
        notes: out,
        len,
        marks,
        wedge_stops,
    }
}

// The MIDI key of a written note; none for a rest.
fn key(note: roxmltree::Node) -> Option<i32> {
    let pitch = note.children().find(|c| c.has_tag_name("pitch"))?;
    let text = |tag: &str| {
        pitch
            .children()
            .find(|c| c.has_tag_name(tag))
            .and_then(|c| c.text())
            .map(str::trim)
    };
    let step = match text("step")? {
        "C" => 0,
        "D" => 2,
        "E" => 4,
        "F" => 5,
        "G" => 7,
        "A" => 9,
        "B" => 11,
        _ => return None,
    };
    let alter = text("alter")
        .and_then(|a| a.parse::<f64>().ok())
        .unwrap_or(0.0);
    let octave: i32 = text("octave")?.parse().ok()?;
    Some(12 * (octave + 1) + step + alter.round() as i32)
}

// A group of notes that plays: lit from on to off, faint while the pedal still holds it, to held.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Glow {
    id: u16,
    on: f64,
    off: f64,
    held: f64,
}

impl Glow {
    fn level(&self, now: f64) -> f64 {
        let fade = |since: f64| (1.0 - (now - since) / NOTE_FADE).clamp(0.0, 1.0);
        let key = if now < self.off { 1.0 } else { fade(self.off) };
        let ring = if self.held <= self.off {
            0.0
        } else if now < self.held {
            HELD_GLOW
        } else {
            HELD_GLOW * fade(self.held)
        };
        key.max(ring)
    }
}

// The glow of each group of notes in each played bar. An end between two onsets gets its time in
// a line between theirs. A group with its own key lights when that key sounds, nearest its written
// onset and at most MATCH_WINDOW away; the notes of one key at one onset take the keys that sound in
// their order.
fn glows(written: &[Written], played: &[TimedBar], heard: &Heard) -> Vec<Glow> {
    let mut taken = vec![false; heard.keys.len()];
    let mut out = Vec::new();
    // The chain of each mark that plays, and its glow in out.
    let mut chained: Vec<((bool, i64), usize)> = Vec::new();
    for (k, bar) in played.iter().enumerate() {
        let Some(w) = written.get(bar.bar) else {
            continue;
        };
        let time = |div: i64| bar_time(w, bar, div);
        let mut sounded = vec![None; w.groups.len()];
        let mut owns: Vec<(usize, i32, usize, usize)> = w
            .groups
            .iter()
            .enumerate()
            .filter_map(|(i, g)| g.own.map(|(key, n)| (g.onset, key, n, i)))
            .collect();
        owns.sort_unstable();
        for same in owns.chunk_by(|a, b| (a.0, a.1) == (b.0, b.1)) {
            let (onset, key) = (same[0].0, same[0].1);
            let Some(&at) = bar.onsets.get(onset) else {
                continue;
            };
            let gap = |s: usize| (heard.keys[s].1 - at).abs();
            let mut near: Vec<usize> = (0..heard.keys.len())
                .filter(|&s| !taken[s] && heard.keys[s].0 == key && gap(s) <= MATCH_WINDOW)
                .collect();
            near.sort_by(|&a, &b| gap(a).total_cmp(&gap(b)));
            near.truncate(same.len());
            near.sort_by(|&a, &b| heard.keys[a].1.total_cmp(&heard.keys[b].1));
            for (o, &s) in same.iter().zip(&near) {
                taken[s] = true;
                sounded[o.3] = Some((heard.keys[s].1, heard.keys[s].2));
            }
        }
        for (g, sound) in w.groups.iter().zip(sounded) {
            let Some(&at) = bar.onsets.get(g.onset) else {
                continue;
            };
            let on = sound.map_or(at, |s| s.0);
            let off = match sound {
                Some((on, up)) if g.short => up.max(on),
                Some((on, up)) => time(g.end).max(up).max(on),
                None => time(g.end).max(at),
            };
            let held = heard
                .pedal
                .iter()
                .find(|(down, up)| *down <= off && off < *up)
                .map_or(off, |p| p.1);
            out.push(Glow {
                id: note_id(g.code),
                on,
                off,
                held,
            });
        }
        for t in &w.ties {
            let to = played[k..].iter().take(2).find(|b| b.bar == t.stop);
            let Some((b, sw)) = to.zip(written.get(t.stop)) else {
                continue;
            };
            let (on, off) = (bar_time(sw, b, t.from), bar_time(sw, b, t.end));
            out.push(Glow {
                id: note_id(t.code),
                on,
                off,
                held: off,
            });
        }
        for d in &w.marks {
            let next = w
                .onsets
                .iter()
                .copied()
                .find(|&o| o > d.at)
                .unwrap_or(w.len);
            let (on, off) = (time(d.at), time(next));
            let end = match d.kind {
                MarkKind::Hairpin(Some((stop, end))) => {
                    let to = played[k..].iter().find(|b| b.bar == stop);
                    to.zip(written.get(stop))
                        .map(|(b, sw)| bar_time(sw, b, end))
                }
                _ => None,
            };
            if let Some(chain) = d.kind.chain() {
                chained.push((chain, out.len()));
            }
            out.push(Glow {
                id: note_id(d.code),
                on,
                off,
                held: end.map_or(off, |e| e.max(off)),
            });
        }
    }
    let end = played.last().map_or(0.0, |b| b.end);
    for (k, &(chain, at)) in chained.iter().enumerate() {
        let next = chained[k + 1..].iter().find(|m| m.0 == chain);
        out[at].held = next.map_or(end, |m| out[m.1].on);
    }
    out
}

// The time of a division of a written measure in a played bar: an end between two onsets gets its
// time in a line between theirs.
fn bar_time(w: &Written, bar: &TimedBar, div: i64) -> f64 {
    let mut points: Vec<(i64, f64)> = w
        .onsets
        .iter()
        .copied()
        .zip(bar.onsets.iter().copied())
        .collect();
    if points.first().is_none_or(|p| p.0 > 0) {
        points.insert(0, (0, bar.start));
    }
    points.push((w.len, bar.end));
    match points.windows(2).find(|p| p[0].0 <= div && div < p[1].0) {
        Some(p) => p[0].1 + (p[1].1 - p[0].1) * (div - p[0].0) as f64 / (p[1].0 - p[0].0) as f64,
        None => bar.end,
    }
}

fn one_line(boxes: &[Rect]) -> bool {
    boxes.windows(2).all(|w| same_row(&w[0], &w[1]))
}

fn prepare_in(
    dir: &Path,
    src: &Source,
    played: &[TimedBar],
    heard: &Heard,
    width: usize,
    slot: usize,
    scale: f64,
) -> Result<Sheet, String> {
    let write = |name: &str, text: &str| {
        let p = dir.join(name);
        std::fs::write(&p, text).map_err(|e| format!("cannot write {}: {e}", p.display()))?;
        Ok::<_, String>(p)
    };
    let (marked_xml, written) = marked(&src.xml, &src.bars)?;
    let xml = write("score.musicxml", &marked_xml)?;
    let (mpos, spos, svg) = (
        dir.join("score.mpos"),
        dir.join("score.spos"),
        dir.join("score.svg"),
    );
    let dpi = (DPI * scale).round();
    let dpi_arg = dpi.to_string();
    let lay_out = |page_width: f64| {
        let style = write("style.mss", &style(page_width))?;
        let style_arg = style.to_string_lossy();
        render::convert_all(
            &xml,
            &[mpos.clone(), spos.clone(), svg.clone()],
            &["-S", &style_arg, "-r", &dpi_arg],
        )?;
        let boxes = positions(&mpos)?;
        if boxes.len() != src.bars.len() {
            return Err(format!(
                "MuseScore laid out {} measures for {} bars",
                boxes.len(),
                src.bars.len()
            ));
        }
        Ok(boxes)
    };
    let guess = src.bars.len() as f64 * INCHES_PER_BAR + 2.0 * PAGE_MARGIN;
    let mut boxes = lay_out(guess)?;
    if !one_line(&boxes) {
        let natural = boxes.iter().map(|b| b.w).sum::<f64>() / dpi;
        boxes = lay_out(natural + 2.0 * PAGE_MARGIN + 1.0)?;
    }
    let (Some(first), true) = (boxes.first(), one_line(&boxes)) else {
        return Err("MuseScore did not lay out the score in one line".into());
    };
    let page = if svg.is_file() {
        svg.clone()
    } else {
        render::pages(&svg)
            .nth(first.page)
            .ok_or_else(|| format!("MuseScore wrote no page {}", first.page + 1))?
    };
    let page = std::fs::read_to_string(&page)
        .map_err(|e| format!("cannot read {}: {e}", page.display()))?;
    let words_first: Vec<u16> = written
        .iter()
        .flat_map(|w| &w.marks)
        .filter(|m| m.kind == MarkKind::Tempo(true))
        .map(|m| note_id(m.code))
        .collect();
    let shapes = page_shapes(&page, dpi, &words_first)?;
    let side = SIDE * dpi;
    let crop_left = (first.x - side).max(0.0);
    let crop_right = boxes.iter().map(|b| b.x + b.w).fold(0.0, f64::max) + side;
    let (system, fit) = draw_system(&shapes, crop_left, crop_right, first, slot);
    let strip_x = |x: f64| (x - crop_left) * fit;
    let segments = positions(&spos)?;
    let measures: Vec<Measure> = boxes
        .iter()
        .map(|b| {
            let inside = |s: &&Rect| same_row(s, b) && b.x <= s.x && s.x < b.x + b.w;
            let mut columns: Vec<f64> = segments
                .iter()
                .filter(inside)
                .map(|s| strip_x(s.x + HEAD_MIDDLE * dpi))
                .collect();
            columns.sort_by(f64::total_cmp);
            Measure {
                left: strip_x(b.x),
                right: strip_x(b.x + b.w),
                columns,
            }
        })
        .collect();
    let anchors = anchors(&measures, played);
    Ok(Sheet {
        place: src.place,
        scale,
        views: views(&anchors, system.width, width),
        system,
        anchors,
        measures,
        bars: played.iter().map(|b| b.bar).collect(),
        glows: glows(&written, played, heard),
    })
}

const PAD: usize = 12;
// The line of music stands still while the cursor moves. When the cursor passes TURN_AT of the
// frame width, or goes out of the frame at a repeat, the line jumps so that the cursor is at LAND_AT.
const TURN_AT: f64 = 0.85;
const LAND_AT: f64 = 0.15;
// Dark paper that lets what lies behind it show through, with light ink.
const PAPER: Rgb = [10, 10, 14];
const PAPER_ALPHA: f64 = 0.6;
// The band at the top has no paper; the falling notes under it show at this level.
const NOTES_UNDER_SHEET: f64 = 0.12;
// Over this many rows at the bottom of the band, the falling notes go from dim to full.
const BAND_EDGE: f64 = 24.0;
const INK: Rgb = [215, 218, 226];
// All ink shows at this level, except the notes that play: they light up in the colour of their
// staff until their written end, glow faintly while the pedal holds them, then fade.
const DIM_ALPHA: f64 = 0.2;
const NOTE_FADE: f64 = 0.3;
const HELD_GLOW: f64 = 0.15;
// A lit note gives off this part of the light of a lit key (the user found 1 too bright).
const SHEET_LIGHT: f64 = 0.6;
// In seconds: a roll of many wide steps, or a run of grace notes, is shorter.
const MATCH_WINDOW: f64 = 1.0;
const CURSOR: Rgb = [230, 90, 80];
const CURSOR_WIDTH: f64 = 2.0;
const CURSOR_ALPHA: u8 = 70;
const BAR_BOX: Rgb = [70, 130, 230];
const BAR_BOX_ALPHA: f64 = 40.0;
// The cursor and the bar box reach this far above and below the staves.
const REACH: f64 = 10.0;

fn blend(px: &mut [u8], c: Rgb, alpha: u8) {
    for (v, c) in px.iter_mut().zip(c) {
        let (v16, c16, a) = (u16::from(*v), u16::from(c), u16::from(alpha));
        *v = ((v16 * (255 - a) + c16 * a) / 255) as u8;
    }
}

impl Sheet {
    pub fn height(&self) -> usize {
        self.system.height + 2 * self.pad()
    }

    fn pad(&self) -> usize {
        (PAD as f64 * self.scale).round() as usize
    }

    // The rows top..top + height() of a frame of RGB pixels that is this wide. Played notes give
    // off light in the colour of their staff, as lit keys do.
    pub fn draw(
        &self,
        pixels: &mut [u8],
        light: &mut Light,
        width: usize,
        top: usize,
        now: f64,
        staff_colors: [Rgb; 2],
    ) {
        let Some((played, cursor_x)) = cursor(&self.anchors, now) else {
            return;
        };
        let bottom = top + self.height();
        let paint = |pixels: &mut [u8], [x0, x1, y0, y1]: [f64; 4], c: Rgb, alpha: u8| {
            let rows = (y0.max(top as f64) as usize)..(y1.min(bottom as f64).max(0.0) as usize);
            let cols = (x0.max(0.0) as usize)..(x1.min(width as f64).max(0.0) as usize);
            for r in rows {
                for col in cols.clone() {
                    let at = (r * width + col) * 3;
                    blend(&mut pixels[at..at + 3], c, alpha);
                }
            }
        };
        match self.place {
            Place::Below => {
                let paper = (PAPER_ALPHA * 255.0) as u8;
                paint(
                    pixels,
                    [0.0, width as f64, top as f64, bottom as f64],
                    PAPER,
                    paper,
                );
                light.dim_rows(top..bottom, 1.0 - PAPER_ALPHA);
            }
            Place::Top => {
                for r in top..bottom {
                    let from_edge = (bottom - r) as f64 / (BAND_EDGE * self.scale);
                    let keep =
                        NOTES_UNDER_SHEET + (1.0 - NOTES_UNDER_SHEET) * (1.0 - from_edge).max(0.0);
                    light.dim_rows(r..r + 1, keep);
                }
            }
        }
        let s = &self.system;
        let shift = self.shift(now);
        let (pad, reach) = (self.pad(), REACH * self.scale);
        let y = (top + pad) as f64;
        let (y0, y1) = (y + s.staff_top - reach, y + s.staff_bottom + reach);
        let m = &self.measures[self.bars[played]];
        let bar_box = [m.left - shift, m.right - shift, y0, y1];
        paint(pixels, bar_box, BAR_BOX, BAR_BOX_ALPHA as u8);
        let lit = self.lit_columns(now);
        let middle = (s.staff_top + s.staff_bottom) / 2.0;
        for row in 0..s.height {
            let r = top + pad + row;
            let color = staff_colors[usize::from(row as f64 > middle)];
            let line = row * s.width;
            for col in 0..width {
                let x = col as f64 + shift;
                if x < 0.0 || x >= (s.width - 1) as f64 {
                    continue;
                }
                let (i, f) = (x as usize, x.fract());
                let mix =
                    |v: &[u8]| f64::from(v[line + i]) * (1.0 - f) + f64::from(v[line + i + 1]) * f;
                let ink = mix(&s.ink);
                if ink < 1.0 {
                    continue;
                }
                let note = mix(&s.note).min(ink);
                let id = s.id[line + i + usize::from(f >= 0.5)];
                let level = lit
                    .iter()
                    .filter(|l| id != 0 && l.0 == id)
                    .map(|l| l.1)
                    .fold(0.0, f64::max);
                let at = (r * width + col) * 3;
                blend(
                    &mut pixels[at..at + 3],
                    INK,
                    ((ink - note) * DIM_ALPHA) as u8,
                );
                let shown = note * (DIM_ALPHA + (1.0 - DIM_ALPHA) * level);
                blend(
                    &mut pixels[at..at + 3],
                    between(INK, color, level),
                    shown as u8,
                );
                if level > 0.0 {
                    light.emit(col, r, color, SHEET_LIGHT * level * note / 255.0);
                }
            }
        }
        let half = CURSOR_WIDTH * self.scale / 2.0;
        let x = cursor_x - shift;
        paint(pixels, [x - half, x + half, y0, y1], CURSOR, CURSOR_ALPHA);
    }

    // The x in the line of music at the left of the frame.
    fn shift(&self, now: f64) -> f64 {
        let v = self.views.partition_point(|v| v.start <= now);
        v.checked_sub(1).map_or(0.0, |v| self.views[v].shift)
    }

    // The note id and light level of each group of notes and tie that still glows.
    fn lit_columns(&self, now: f64) -> Vec<(u16, f64)> {
        self.glows
            .iter()
            .filter(|g| g.on <= now && now < g.held + NOTE_FADE)
            .map(|g| (g.id, g.level(now)))
            .filter(|l| l.1 > 0.0)
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn measure(left: f64, columns: &[f64]) -> Measure {
        Measure {
            left,
            right: left + 100.0,
            columns: columns.to_vec(),
        }
    }

    fn bar(bar: usize, start: f64, onsets: &[f64]) -> TimedBar {
        TimedBar {
            bar,
            start,
            end: start + 2.0,
            onsets: onsets.to_vec(),
        }
    }

    fn x_at(anchors: &[Anchor], t: f64) -> f64 {
        cursor(anchors, t).expect("a cursor").1
    }

    #[test]
    fn the_cursor_is_on_each_column_at_its_onset_and_moves_between_them() {
        let measures = [measure(0.0, &[10.0, 40.0, 70.0])];
        let a = anchors(&measures, &[bar(0, 1.0, &[1.0, 1.5, 2.4])]);
        assert_eq!(x_at(&a, 1.0), 10.0);
        assert_eq!(x_at(&a, 1.25), 25.0);
        assert_eq!(x_at(&a, 1.5), 40.0);
        assert_eq!(x_at(&a, 2.4), 70.0);
        assert_eq!(x_at(&a, 3.0), 100.0);
    }

    #[test]
    fn a_bar_whose_columns_do_not_match_moves_in_a_line_and_the_next_bar_stays_exact() {
        let measures = [measure(0.0, &[10.0, 50.0]), measure(100.0, &[110.0, 160.0])];
        let played = [bar(0, 0.0, &[0.0, 0.5, 1.0]), bar(1, 2.0, &[2.0, 3.5])];
        let a = anchors(&measures, &played);
        assert_eq!(x_at(&a, 0.0), 10.0);
        assert_eq!(x_at(&a, 1.0), 55.0);
        assert_eq!(x_at(&a, 2.0), 110.0);
        assert_eq!(x_at(&a, 3.5), 160.0);
    }

    #[test]
    fn a_long_note_stays_lit_while_another_voice_moves_and_glows_faintly_under_the_pedal() {
        let note = |step: &str, ticks: u32, voice: u32| {
            format!(
                "<note><pitch><step>{step}</step><octave>4</octave></pitch><duration>{ticks}</duration><voice>{voice}</voice></note>"
            )
        };
        let xml = format!(
            "<score-partwise><part id=\"P1\"><measure number=\"1\">{}<backup><duration>2</duration></backup>{}{}</measure></part></score-partwise>",
            note("C", 2, 1),
            note("E", 1, 2),
            note("G", 1, 2),
        );
        let onsets = [BarOnsets {
            onsets: vec![0.0, 480.0],
            length: 960.0,
        }];
        let (_, written) = marked(&xml, &onsets).expect("marked");
        let heard = Heard {
            keys: Vec::new(),
            pedal: vec![(0.0, 3.0)],
        };
        let g = glows(&written, &[bar(0, 0.0, &[0.0, 1.0])], &heard);
        let (half, quarter) = (g[1], g[0]);
        assert_ne!(half.id, quarter.id);
        assert_eq!((half.off, quarter.off), (2.0, 1.0));
        assert_eq!((half.level(1.5), quarter.level(1.5)), (1.0, HELD_GLOW));
        assert_eq!(quarter.level(3.0 + NOTE_FADE + 0.01), 0.0);
    }

    #[test]
    fn a_grace_note_and_each_note_of_a_roll_light_when_their_keys_sound() {
        let note = |step: &str, extra: &str| {
            format!(
                "<note>{extra}<pitch><step>{step}</step><octave>4</octave></pitch><duration>4</duration><notations><arpeggiate/></notations></note>"
            )
        };
        let xml = format!(
            "<score-partwise><part id=\"P1\"><measure number=\"1\"><note><grace/><pitch><step>D</step><octave>4</octave></pitch></note>{}{}{}</measure></part></score-partwise>",
            note("C", ""),
            note("E", "<chord/>"),
            note("G", "<chord/>"),
        );
        let onsets = [BarOnsets {
            onsets: vec![0.0],
            length: 960.0,
        }];
        let (_, written) = marked(&xml, &onsets).expect("marked");
        let heard = Heard {
            keys: vec![
                (62, -0.1, 0.0),
                (60, 0.0, 2.0),
                (64, 0.08, 2.0),
                (67, 0.16, 2.0),
            ],
            pedal: Vec::new(),
        };
        let g = glows(&written, &[bar(0, 0.0, &[0.0])], &heard);
        let on: Vec<f64> = g.iter().map(|g| g.on).collect();
        assert_eq!(on, [-0.1, 0.0, 0.08, 0.16]);
        assert_eq!((g[0].off, g[3].off), (0.0, 2.0));
    }

    #[test]
    fn both_chords_of_a_tremolo_stay_lit_for_all_of_it_and_a_staccato_note_goes_dark_with_its_key()
    {
        let note = |step: &str, ticks: u32, marks: &str| {
            format!(
                "<note><pitch><step>{step}</step><octave>5</octave></pitch><duration>{ticks}</duration><notations>{marks}</notations></note>"
            )
        };
        let xml = format!(
            "<score-partwise><part id=\"P1\"><measure number=\"1\">{}{}{}</measure></part></score-partwise>",
            note(
                "C",
                1,
                "<ornaments><tremolo type=\"start\">3</tremolo></ornaments>"
            ),
            note(
                "G",
                1,
                "<ornaments><tremolo type=\"stop\">3</tremolo></ornaments>"
            ),
            note("E", 2, "<articulations><staccato/></articulations>")
                + "<note><chord/><pitch><step>G</step><octave>5</octave></pitch><duration>2</duration></note>",
        );
        let onsets = [BarOnsets {
            onsets: vec![0.0, 480.0, 960.0],
            length: 1920.0,
        }];
        let (out, written) = marked(&xml, &onsets).expect("marked");
        assert!(
            out.contains("<staccato color="),
            "the dot glows with its note"
        );
        assert_eq!(written[0].onsets, [0, 1, 2]);
        let heard = Heard {
            keys: vec![(76, 1.0, 1.25), (79, 1.0, 1.2)],
            pedal: Vec::new(),
        };
        let g = glows(&written, &[bar(0, 0.0, &[0.0, 0.5, 1.0])], &heard);
        let spans: Vec<(f64, f64)> = g.iter().map(|g| (g.on, g.off)).collect();
        assert_eq!(spans, [(0.0, 1.0), (1.0, 1.25), (1.0, 1.2)]);
    }

    #[test]
    fn a_tie_lights_while_the_note_it_ties_to_sounds() {
        let note = |step: &str, ticks: u32, tie: &str| {
            format!(
                "<note><pitch><step>{step}</step><octave>5</octave></pitch><duration>{ticks}</duration><notations>{tie}</notations></note>"
            )
        };
        let xml = format!(
            "<score-partwise><part id=\"P1\"><measure number=\"1\">{}{}</measure><measure number=\"2\">{}</measure></part></score-partwise>",
            note("C", 2, "<tied type=\"start\"/>"),
            note("D", 2, ""),
            note("C", 4, "<tied type=\"stop\"/>"),
        );
        let onsets = [
            BarOnsets {
                onsets: vec![0.0, 960.0],
                length: 1920.0,
            },
            BarOnsets {
                onsets: vec![0.0],
                length: 1920.0,
            },
        ];
        let (out, written) = marked(&xml, &onsets).expect("marked");
        assert!(
            out.contains("<tied color="),
            "the arc has a colour of its own"
        );
        let heard = Heard {
            keys: Vec::new(),
            pedal: Vec::new(),
        };
        let played = [bar(0, 0.0, &[0.0, 1.0]), bar(1, 2.0, &[2.0])];
        let tie = note_id(written[0].ties[0].code);
        let ties: Vec<(f64, f64)> = glows(&written, &played, &heard)
            .iter()
            .filter(|g| g.id == tie)
            .map(|g| (g.on, g.off))
            .collect();
        assert_eq!(ties, [(2.0, 4.0)]);
    }

    #[test]
    fn the_svg_page_is_drawn_with_the_note_id_of_each_colour_and_a_trill_flag_or_beam_takes_its_note()
     {
        let svg = r##"<svg viewBox="0 0 1200 600">
<path class="" fill="#ffffff" d="M0,0 L1200,0 L1200,600 L0,600 L0,0 "/>
<polyline class="StaffLines" fill="none" stroke="#000000" stroke-width="12" points="0,300 1200,300" />
<path class="Note" fill="#800005" d="M100,280 L160,280 L160,320 L100,320 Z"/>
<path class="TrillSegment" d="M110,100 L150,100 L150,140 L110,140 Z"/>
<path class="TrillSegment" d="M150,110 L400,110 L400,130 L150,130 Z"/>
<path class="Tempo" fill="#800007" d="M500,100 L560,100 L560,140 L500,140 Z"/>
<path class="Tempo" fill="#800007" d="M600,100 L660,100 L660,140 L600,140 Z"/>
<polyline class="Stem" fill="none" stroke="#800009" stroke-width="8" points="800,300 800,120" />
<path class="Hook" d="M796,115 L860,115 L860,200 L796,200 Z"/>
<polyline class="Stem" fill="none" stroke="#80000B" stroke-width="8" points="900,300 900,150" />
<polyline class="Stem" fill="none" stroke="#80000C" stroke-width="8" points="1100,300 1100,150" />
<path class="Beam" d="M896,150 L1104,150 L1104,165 L896,165 Z"/>
</svg>"##;
        let shapes = page_shapes(svg, 1200.0, &[note_id(7)]).expect("the page is read");
        let staves = Rect {
            page: 0,
            x: 0.0,
            y: 250.0,
            w: 1200.0,
            h: 100.0,
        };
        let (s, fit) = draw_system(&shapes, 0.0, 1200.0, &staves, 1000);
        assert_eq!(fit, 1.0);
        let at = |x: f64, y: f64| (y - 100.0) as usize * s.width + x as usize;
        assert_eq!(s.id[at(130.0, 290.0)], note_id(5), "the note head");
        assert_eq!(s.id[at(300.0, 120.0)], note_id(5), "the trill line");
        assert_eq!(s.id[at(600.0, 300.0)], 0, "the staff line");
        assert!(s.ink[at(600.0, 300.0)] > 200, "the staff line is ink");
        assert_eq!(s.note[at(600.0, 300.0)], 0);
        assert_eq!(s.ink[at(600.0, 200.0)], 0, "the white page is no ink");
        assert_eq!(s.id[at(530.0, 120.0)], 0, "the words of a tempo mark");
        assert_eq!(s.id[at(630.0, 120.0)], note_id(7), "its metronome mark");
        assert_eq!(s.id[at(840.0, 180.0)], note_id(9), "the flag of a stem");
        assert_eq!(
            s.id[at(950.0, 157.0)],
            note_id(11),
            "the beam over the first stem"
        );
        assert_eq!(
            s.id[at(1050.0, 157.0)],
            note_id(12),
            "the beam over the second stem"
        );
    }

    #[test]
    fn a_mark_lights_when_the_cursor_reaches_it_and_glows_faintly_while_it_is_in_effect() {
        let note = |step: &str, ticks: u32| {
            format!(
                "<note><pitch><step>{step}</step><octave>5</octave></pitch><duration>{ticks}</duration></note>"
            )
        };
        let direction = |attrs: &str, signs: &str| {
            format!(
                "<direction{attrs}><direction-type>{signs}</direction-type><staff>1</staff></direction>"
            )
        };
        let xml = format!(
            "<score-partwise><part id=\"P1\"><measure number=\"1\">{}{}{}{}{}</measure><measure number=\"2\">{}{}{}</measure></part></score-partwise>",
            direction("", "<dynamics><p/></dynamics>"),
            direction("", "<wedge type=\"crescendo\" number=\"1\"/>"),
            note("C", 2),
            note("D", 2),
            direction("", "<wedge type=\"stop\" number=\"1\"/>"),
            direction("", "<dynamics><f/></dynamics>"),
            direction(" system=\"only-top\"", "<words>rit.</words>"),
            note("E", 4),
        );
        let onsets = [
            BarOnsets {
                onsets: vec![0.0, 960.0],
                length: 1920.0,
            },
            BarOnsets {
                onsets: vec![0.0],
                length: 1920.0,
            },
        ];
        let (out, written) = marked(&xml, &onsets).expect("marked");
        for sign in ["<dynamics color=", "<wedge color=", "<words color="] {
            assert!(out.contains(sign), "{sign}");
        }
        let heard = Heard {
            keys: Vec::new(),
            pedal: Vec::new(),
        };
        let played = [bar(0, 0.0, &[0.0, 1.0]), bar(1, 2.0, &[2.0])];
        let lit = glows(&written, &played, &heard);
        let glow_of = |code: usize| {
            let g = lit.iter().find(|g| g.id == note_id(code)).expect("a glow");
            (g.on, g.off, g.held)
        };
        let [p, hairpin] = [0, 1].map(|i| glow_of(written[0].marks[i].code));
        let [f, rit] = [0, 1].map(|i| glow_of(written[1].marks[i].code));
        assert_eq!(p, (0.0, 1.0, 2.0), "until the f");
        assert_eq!(hairpin, (0.0, 1.0, 2.0), "until its end");
        assert_eq!(f, (2.0, 4.0, 4.0), "until the end of the piece");
        assert_eq!(rit, (2.0, 4.0, 4.0));
    }

    #[test]
    fn short_tempo_words_light_and_long_ones_only_end_the_tempo_mark_before() {
        let marks_of = |text: &str| {
            let xml = format!(
                "<direction system=\"only-top\"><direction-type><words>{text}</words></direction-type></direction>"
            );
            let doc = roxmltree::Document::parse(&xml).expect("xml");
            let (mut marks, mut stops) = (Vec::new(), Vec::new());
            direction_marks(doc.root_element(), 0, 1, &mut marks, &mut stops);
            marks.iter().map(|m| m.signs.len()).collect::<Vec<_>>()
        };
        assert_eq!(marks_of("a tempo"), [1]);
        assert_eq!(marks_of("Tempo di valse"), [0]);
    }

    #[test]
    fn a_repeat_jumps_back_and_the_lead_in_waits_at_the_first_column() {
        let measures = [measure(0.0, &[10.0]), measure(100.0, &[110.0])];
        let played = [
            bar(0, 0.0, &[0.0]),
            bar(1, 2.0, &[2.0]),
            bar(0, 4.0, &[4.0]),
            bar(1, 6.0, &[6.0]),
        ];
        let a = anchors(&measures, &played);
        assert_eq!(cursor(&a, -2.0), Some((0, 10.0)));
        assert_eq!(x_at(&a, 3.0), 155.0);
        assert_eq!(cursor(&a, 4.0), Some((2, 10.0)));
        assert_eq!(cursor(&a, 6.0), Some((3, 110.0)));
    }
}
