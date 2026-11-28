use std::path::Path;

use crate::perform::BarOnsets;
use crate::render;
use crate::video::{Light, NO_FFMPEG, Rgb, between, ffmpeg};

#[derive(Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub enum Place {
    Below,
    Top,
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
// MuseScore draws each note and rest with its stem, flags and accidentals in a colour that names
// its onset: the onsets of the score are counted in order, and onset n gets code n % MARK_CODES,
// red 128 + MARK_STEP * (code / 32), green MARK_STEP * (code % 32) and blue 0. MuseScore draws on
// white, so the blue of a pixel tells how much white is mixed in, and the red and green before the
// mix come back from it; a pixel mixed with other ink is off the grid of steps. The notes of a bar
// whose onsets do not match the performance stay black. Beams stay black: MuseScore draws its own.
const MARK_CODES: usize = 512;
const MARK_STEP: f64 = 8.0;
const MARK_TOLERANCE: f64 = 2.5;
// Below this, the colour of a pixel is too mixed with white to read.
const MARK_MIN_COVER: f64 = 0.3;
const BRIDGE: usize = 2;

const DPI: f64 = 160.0;
// MuseScore writes positions in twelfths of a pixel of the -r resolution.
const POSITION_UNIT: f64 = 12.0;
// The middle of a note head from the left of its segment: 0.6 of MuseScore's 1.764 mm staff space.
const HEAD_MIDDLE: f64 = 0.6 * 1.764 / 25.4 * DPI;
// The brace and the marks at the ends of a system are outside its measures.
const SIDE: f64 = 0.2 * DPI;
const INK_MIN: u8 = 16;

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
    // The onset of the bar that this anchor is, whose notes light up when it plays.
    pub onset: Option<usize>,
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
        let notes = (columns.into_iter().enumerate())
            .map(|(onset, (time, x))| (time, x, one_each.then_some(onset)));
        let points = notes.chain([(bar.end, m.right, None)]);
        out.extend(points.map(|(time, x, onset)| Anchor {
            time,
            x,
            played: k,
            onset,
        }));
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

impl System {
    fn scaled(&self, scale: f64) -> System {
        let (width, height) = (self.width, self.height);
        let size = |n: usize| ((n as f64 * scale).round() as usize).max(1);
        let (w, h) = (size(width), size(height));
        let span = |d: usize, n: usize| {
            let from = ((d as f64 / scale) as usize).min(n - 1);
            let to = (((d + 1) as f64 / scale) as usize).clamp(from + 1, n);
            from..to
        };
        let mut out = System {
            ink: vec![0; w * h],
            note: vec![0; w * h],
            id: vec![0; w * h],
            width: w,
            height: h,
            staff_top: self.staff_top * scale,
            staff_bottom: self.staff_bottom * scale,
        };
        for y in 0..h {
            let rows = span(y, height);
            for x in 0..w {
                let cols = span(x, width);
                let count = rows.len() * cols.len();
                let under = rows
                    .clone()
                    .flat_map(|r| r * width + cols.start..r * width + cols.end);
                let (mut ink, mut note, mut best) = (0, 0, (0, 0));
                for i in under {
                    ink += usize::from(self.ink[i]);
                    note += usize::from(self.note[i]);
                    best = best.max((self.note[i], self.id[i]));
                }
                out.ink[y * w + x] = (ink / count) as u8;
                out.note[y * w + x] = (note / count) as u8;
                out.id[y * w + x] = best.1;
            }
        }
        out
    }
}

// The id of the notes of an onset, as System::id has it; 0 is none.
fn note_id(onset: usize) -> u16 {
    (1 + onset % MARK_CODES) as u16
}

// Where a stem crosses a staff line, its pixels mix with the line and lose their id: an inked
// pixel takes the id that the pixels at most BRIDGE rows above and below it share.
fn bridged(ink: &[u8], id: &[u16], width: usize) -> Vec<u16> {
    let height = id.len() / width;
    let mut out = id.to_vec();
    for row in BRIDGE..height.saturating_sub(BRIDGE) {
        for col in 0..width {
            let at = row * width + col;
            if id[at] != 0 || ink[at] <= INK_MIN {
                continue;
            }
            let near = |rows: &mut dyn Iterator<Item = usize>| {
                rows.map(|r| id[r * width + col]).find(|&i| i != 0)
            };
            let above = near(&mut (row - BRIDGE..row).rev());
            let below = near(&mut (row + 1..=row + BRIDGE));
            if let (Some(a), Some(b)) = (above, below)
                && a == b
            {
                out[at] = a;
            }
        }
    }
    out
}

// The id of the onset whose colour a pixel shows, or 0.
fn read_mark(p: &[u8]) -> u16 {
    let [r, g, b] = [p[0], p[1], p[2]].map(f64::from);
    let cover = (255.0 - b) / 255.0;
    if cover < MARK_MIN_COVER {
        return 0;
    }
    let unmix = |v: f64| 255.0 - (255.0 - v) / cover;
    let (red, green) = (unmix(r) - 128.0, unmix(g));
    let (high, low) = ((red / MARK_STEP).round(), (green / MARK_STEP).round());
    let on_grid = (red - high * MARK_STEP).abs() <= MARK_TOLERANCE
        && (green - low * MARK_STEP).abs() <= MARK_TOLERANCE;
    let in_range = (0.0..16.0).contains(&high) && (0.0..32.0).contains(&low);
    if !(on_grid && in_range) {
        return 0;
    }
    note_id((high * 32.0 + low) as usize)
}

pub struct Sheet {
    place: Place,
    system: System,
    measures: Vec<Measure>,
    // The written bar of each played bar.
    bars: Vec<usize>,
    // The number of the first onset of each written bar.
    first_onset: Vec<usize>,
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

// The ink of a page, dark and opaque being 255, and the note id of each pixel; and the width.
fn page_ink(page: &Path) -> Result<(Vec<u8>, Vec<u16>, usize), String> {
    let bytes = std::fs::read(page).map_err(|e| format!("cannot read {}: {e}", page.display()))?;
    let size = |at: usize| {
        let b: [u8; 4] = bytes.get(at..at + 4)?.try_into().ok()?;
        Some(u32::from_be_bytes(b) as usize)
    };
    let (width, height) = size(16)
        .zip(size(20))
        .ok_or_else(|| format!("{} is not a PNG", page.display()))?;
    let out = ffmpeg()
        .arg("-i")
        .arg(page)
        .args(["-f", "rawvideo", "-pix_fmt", "rgba", "-"])
        .output()
        .map_err(|e| format!("cannot start ffmpeg: {e}. {NO_FFMPEG}"))?;
    if !out.status.success() || out.stdout.len() != width * height * 4 {
        return Err(format!("ffmpeg cannot read {}", page.display()));
    }
    let of_alpha = |v: u8, a: u8| (u16::from(v) * u16::from(a) / 255) as u8;
    let (ink, id): (Vec<u8>, Vec<u16>) = out
        .stdout
        .chunks_exact(4)
        .map(|p| (of_alpha(255 - p[0].min(p[1]).min(p[2]), p[3]), read_mark(p)))
        .unzip();
    let id = bridged(&ink, &id, width);
    Ok((ink, id, width))
}

// The rows of the page with ink, and at least the staves, so that ledger lines, dynamics and
// slurs stay with the line of music.
fn cut_system(
    (ink, id, page_width): &(Vec<u8>, Vec<u16>, usize),
    columns: std::ops::Range<usize>,
    staves: &Rect,
) -> System {
    let page_height = ink.len() / page_width;
    let line = |r: usize| r * page_width + columns.start..r * page_width + columns.end;
    let mut inked = (0..page_height).filter(|&r| ink[line(r)].iter().any(|&v| v > INK_MIN));
    let first = inked.next().unwrap_or(page_height).min(staves.y as usize);
    let last = inked
        .next_back()
        .unwrap_or(0)
        .max((staves.y + staves.h) as usize)
        .min(page_height - 1);
    let ink: Vec<u8> = (first..=last)
        .flat_map(|r| &ink[line(r)])
        .copied()
        .collect();
    let id: Vec<u16> = (first..=last).flat_map(|r| &id[line(r)]).copied().collect();
    let note = ink
        .iter()
        .zip(&id)
        .map(|(&v, &i)| if i == 0 { 0 } else { v })
        .collect();
    System {
        ink,
        note,
        id,
        width: columns.len(),
        height: last + 1 - first,
        staff_top: staves.y - first as f64,
        staff_bottom: staves.y + staves.h - first as f64,
    }
}

// The score as one line of music at a scale that fits it in slot rows, and the cursor anchors of
// the played bars.
pub fn prepare(
    src: &Source,
    played: &[TimedBar],
    width: usize,
    slot: usize,
) -> Result<Sheet, String> {
    let dir = render::temp_path("sheet");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
    let result = prepare_in(&dir, src, played, width, slot);
    let _ = std::fs::remove_dir_all(&dir);
    result
}

// The score with no line breaks and each note in the colour of its onset; and the number of the
// first onset of each measure.
fn marked(xml: &str, bars: &[BarOnsets]) -> Result<(String, Vec<usize>), String> {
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
    let mut first_onset = Vec::new();
    let mut count = 0;
    let part = doc.descendants().find(|n| n.has_tag_name("part"));
    let measures = part
        .into_iter()
        .flat_map(|p| p.children())
        .filter(|n| n.has_tag_name("measure"));
    for (m, measure) in measures.enumerate() {
        let notes = note_onsets(measure);
        let mut distinct: Vec<i64> = notes.iter().map(|n| n.1).collect();
        distinct.sort_unstable();
        distinct.dedup();
        first_onset.push(count);
        count += distinct.len();
        if bars.get(m).is_none_or(|b| b.onsets.len() != distinct.len()) {
            continue;
        }
        for (note, onset) in notes {
            let Ok(rank) = distinct.binary_search(&onset) else {
                continue;
            };
            let code = (first_onset[m] + rank) % MARK_CODES;
            let red = 128 + MARK_STEP as usize * (code / 32);
            let green = MARK_STEP as usize * (code % 32);
            let color = format!(" color=\"#{red:02X}{green:02X}00\"");
            let parts = note
                .children()
                .filter(|c| c.has_tag_name("stem") || c.has_tag_name("accidental"));
            for e in std::iter::once(note).chain(parts) {
                let after_name = e.range().start + 1 + e.tag_name().name().len();
                inserts.push((after_name, color.clone()));
            }
        }
    }
    inserts.sort_by_key(|i| std::cmp::Reverse(i.0));
    let mut out = xml.clone();
    for (at, text) in inserts {
        out.insert_str(at, &text);
    }
    Ok((out, first_onset))
}

// Each note of a measure with its onset in divisions.
fn note_onsets<'a, 'i>(measure: roxmltree::Node<'a, 'i>) -> Vec<(roxmltree::Node<'a, 'i>, i64)> {
    let has = |n: roxmltree::Node, tag: &str| n.children().any(|c| c.has_tag_name(tag));
    let duration = |n: roxmltree::Node| {
        n.children()
            .find(|c| c.has_tag_name("duration"))
            .and_then(|d| d.text()?.trim().parse::<i64>().ok())
            .unwrap_or(0)
    };
    let (mut time, mut last) = (0, 0);
    let mut out = Vec::new();
    for n in measure.children() {
        match n.tag_name().name() {
            "note" => {
                let chord = has(n, "chord");
                let onset = if chord { last } else { time };
                out.push((n, onset));
                last = onset;
                if !chord && !has(n, "grace") {
                    time += duration(n);
                }
            }
            "backup" => time -= duration(n),
            "forward" => time += duration(n),
            _ => {}
        }
    }
    out
}

fn one_line(boxes: &[Rect]) -> bool {
    boxes.windows(2).all(|w| same_row(&w[0], &w[1]))
}

fn prepare_in(
    dir: &Path,
    src: &Source,
    played: &[TimedBar],
    width: usize,
    slot: usize,
) -> Result<Sheet, String> {
    let write = |name: &str, text: &str| {
        let p = dir.join(name);
        std::fs::write(&p, text).map_err(|e| format!("cannot write {}: {e}", p.display()))?;
        Ok::<_, String>(p)
    };
    let (marked_xml, first_onset) = marked(&src.xml, &src.bars)?;
    let xml = write("score.musicxml", &marked_xml)?;
    let (mpos, spos, png) = (
        dir.join("score.mpos"),
        dir.join("score.spos"),
        dir.join("score.png"),
    );
    let dpi = DPI.to_string();
    let lay_out = |page_width: f64| {
        let style = write("style.mss", &style(page_width))?;
        let style_arg = style.to_string_lossy();
        render::convert_all(
            &xml,
            &[mpos.clone(), spos.clone(), png.clone()],
            &["-S", &style_arg, "-r", &dpi],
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
        let natural = boxes.iter().map(|b| b.w).sum::<f64>() / DPI;
        boxes = lay_out(natural + 2.0 * PAGE_MARGIN + 1.0)?;
    }
    let (Some(first), true) = (boxes.first(), one_line(&boxes)) else {
        return Err("MuseScore did not lay out the score in one line".into());
    };
    let page = if png.is_file() {
        png.clone()
    } else {
        render::pages(&png)
            .nth(first.page)
            .ok_or_else(|| format!("MuseScore wrote no page {}", first.page + 1))?
    };
    let page = page_ink(&page)?;
    let crop_left = (first.x - SIDE).max(0.0);
    let crop_right = boxes.iter().map(|b| b.x + b.w).fold(0.0, f64::max) + SIDE;
    let columns = crop_left as usize..(crop_right as usize).min(page.2);
    let full = cut_system(&page, columns, first);
    let scale = (slot as f64 / full.height as f64).min(1.0);
    let system = full.scaled(scale);
    let strip_x = |x: f64| (x - crop_left) * scale;
    let segments = positions(&spos)?;
    let measures: Vec<Measure> = boxes
        .iter()
        .map(|b| {
            let inside = |s: &&Rect| same_row(s, b) && b.x <= s.x && s.x < b.x + b.w;
            let mut columns: Vec<f64> = segments
                .iter()
                .filter(inside)
                .map(|s| strip_x(s.x + HEAD_MIDDLE))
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
        views: views(&anchors, system.width, width),
        system,
        anchors,
        measures,
        bars: played.iter().map(|b| b.bar).collect(),
        first_onset,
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
// staff until the next onset, then fade.
const DIM_ALPHA: f64 = 0.2;
const NOTE_FADE: f64 = 0.3;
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
        self.system.height + 2 * PAD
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
                    let from_edge = (bottom - r) as f64 / BAND_EDGE;
                    let keep =
                        NOTES_UNDER_SHEET + (1.0 - NOTES_UNDER_SHEET) * (1.0 - from_edge).max(0.0);
                    light.dim_rows(r..r + 1, keep);
                }
            }
        }
        let s = &self.system;
        let shift = self.shift(now);
        let y = (top + PAD) as f64;
        let (y0, y1) = (y + s.staff_top - REACH, y + s.staff_bottom + REACH);
        let m = &self.measures[self.bars[played]];
        let bar_box = [m.left - shift, m.right - shift, y0, y1];
        paint(pixels, bar_box, BAR_BOX, BAR_BOX_ALPHA as u8);
        let lit = self.lit_columns(now);
        let middle = (s.staff_top + s.staff_bottom) / 2.0;
        for row in 0..s.height {
            let r = top + PAD + row;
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
                    light.emit(col, r, color, level * note / 255.0);
                }
            }
        }
        let half = CURSOR_WIDTH / 2.0;
        let x = cursor_x - shift;
        paint(pixels, [x - half, x + half, y0, y1], CURSOR, CURSOR_ALPHA);
    }

    // The x in the line of music at the left of the frame.
    fn shift(&self, now: f64) -> f64 {
        let v = self.views.partition_point(|v| v.start <= now);
        v.checked_sub(1).map_or(0.0, |v| self.views[v].shift)
    }

    // The note id and light level of each onset that has played and still glows: it is lit until
    // the next anchor, then fades.
    fn lit_columns(&self, now: f64) -> Vec<(u16, f64)> {
        let played = self.anchors.partition_point(|a| a.time <= now);
        self.anchors[..played]
            .iter()
            .enumerate()
            .rev()
            .take_while(|(k, _)| {
                let next = self.anchors.get(k + 1);
                next.is_none_or(|n| now - n.time < NOTE_FADE)
            })
            .filter_map(|(k, a)| {
                let onset = a.onset?;
                let level = match self.anchors.get(k + 1) {
                    Some(n) if n.time <= now => 1.0 - (now - n.time) / NOTE_FADE,
                    _ => 1.0,
                };
                let first = self.first_onset.get(self.bars[a.played])?;
                let id = note_id(first + onset);
                (level > 0.0).then_some((id, level))
            })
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
