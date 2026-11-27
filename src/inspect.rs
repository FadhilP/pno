use crate::analysis::Analysis;
use crate::analyze;
use crate::frac::Frac;
use crate::perform::{Performance, TICKS_PER_QUARTER, ticks};
use crate::video::seconds;

// Written times are exact quarter notes as text, such as "7/3", so that a program can compare
// them; the times of the performance are quarter notes as numbers.
fn quarters(f: Frac) -> String {
    format!("\"{}\"", f * 4)
}

// The bars, the written notes and the pedal events in written order, then the performance
// `p`: its notes, the start of each bar it plays, and its time in seconds at each tempo change.
pub fn inspect(a: &Analysis, p: &Performance) -> String {
    let score = a.score;
    let bars: Vec<String> = score
        .bars
        .iter()
        .enumerate()
        .map(|(i, bar)| {
            let l = &bar.layout;
            let number: String = bar.label.chars().take_while(char::is_ascii_digit).collect();
            let cells: Vec<String> = l.cells.iter().map(|c| quarters(*c)).collect();
            format!(
                r#"{{"label":"{}","number":{number},"start":{},"length":{},"lead":{},"trail":{},"cells":[{}]}}"#,
                bar.label,
                quarters(a.abs(i, Frac::ZERO)),
                quarters(l.length()),
                quarters(l.lead),
                quarters(l.trail),
                cells.join(",")
            )
        })
        .collect();
    let notes: Vec<String> = analyze::keys(a)
        .iter()
        .map(|k| {
            format!(
                r#"{{"bar":"{}","lane":"{}","hand":"{}","pitch":{},"velocity":{},"on":{},"off":{},"tied":{}}}"#,
                score.bars[k.bar].label,
                k.lane,
                k.hand.name(),
                k.pitch.midi(),
                k.velocity,
                quarters(k.start),
                quarters(k.end),
                k.tied
            )
        })
        .collect();
    let mut pedal_times = analyze::pedal_times(a);
    pedal_times.sort();
    pedal_times.dedup();
    let pedal: Vec<String> = pedal_times
        .into_iter()
        .filter(|&(bar, t)| t < a.bar_end(bar))
        .map(|(bar, t)| {
            let label = &score.bars[bar].label;
            format!(r#"{{"bar":"{label}","at":{}}}"#, quarters(a.abs(bar, t)))
        })
        .collect();
    let q = |t: f64| t / TICKS_PER_QUARTER;
    let played: Vec<String> = p
        .notes
        .iter()
        .map(|n| {
            format!(
                r#"{{"hand":"{}","pitch":{},"velocity":{},"on":{},"off":{}}}"#,
                n.staff.name(),
                n.key,
                n.velocity,
                q(n.on),
                q(n.off)
            )
        })
        .collect();
    let played_bars: Vec<String> = p
        .bars
        .iter()
        .map(|b| {
            let label = &score.bars[b.bar].label;
            format!(r#"{{"label":"{label}","start":{}}}"#, q(b.start))
        })
        .collect();
    let bars_end = p
        .bars
        .last()
        .map_or(0.0, |b| b.start + ticks(score.bars[b.bar].layout.length()));
    let end = p.end.max(bars_end);
    let mut times: Vec<f64> = p.tempo.iter().map(|t| t.0).filter(|t| *t < end).collect();
    times.push(end);
    let timeline: Vec<String> = times
        .iter()
        .map(|&t| format!("[{},{}]", q(t), seconds(&p.tempo, t)))
        .collect();
    format!(
        r#"{{"bars":[{}],"notes":[{}],"pedal":[{}],"audio":{{"notes":[{}],"bars":[{}],"seconds":[{}]}}}}"#,
        bars.join(","),
        notes.join(","),
        pedal.join(","),
        played.join(","),
        played_bars.join(","),
        timeline.join(",")
    )
}
