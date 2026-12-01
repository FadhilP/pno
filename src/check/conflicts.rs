// Warnings for marks that the music undoes: a dynamic inside a hairpin, a mark that a tie or the
// pedal cancels, a tempo word that does nothing.

use std::collections::{BTreeMap, BTreeSet};

use crate::analysis::{Analysis, Leaf, PedalAction, Span};
use crate::diag::Diag;
use crate::frac::Frac;
use crate::model::{Articulation, Attr, Hairpin, Lane, MarkKind, Staff, Tok, TokMark};
use crate::perform::{self, TempoWord};

pub fn warn(a: &Analysis, diags: &mut Vec<Diag>) {
    pedal_staccato(a, diags);
    dynamic_in_hairpin(a, diags);
    tied_marks(a, diags);
    tempo_words(a, diags);
}

fn leaf_warning(a: &Analysis, leaf: &Leaf, msg: String) -> Diag {
    Diag::warning(leaf.src, a.location(leaf.bar, leaf.lane, leaf.start), msg)
}

fn span_warning(a: &Analysis, s: &Span, msg: String) -> Diag {
    let (bar, t) = s.start;
    Diag::warning(a.src_of(bar, s.lane), a.location(bar, s.lane, t), msg)
}

fn fermata(leaf: &Leaf) -> bool {
    leaf.event().is_some_and(|ev| {
        ev.marks
            .iter()
            .any(|m| matches!(m, TokMark::Fermata { .. }))
    })
}

// A staccato note that the pedal still holds when its key goes up rings on, so it does not sound
// short. A lift or a new press at that moment does not hold it: the press comes after the beat.
fn pedal_staccato(a: &Analysis, diags: &mut Vec<Diag>) {
    let time = |f: Frac| f.num() as f64 / f.den() as f64;
    let pedal: Vec<(f64, bool)> = a
        .pedals
        .iter()
        .map(|p| (time(a.abs(p.bar, p.at)), p.action != PedalAction::Stop))
        .collect();
    let held_at = |up: f64| {
        let before = pedal
            .iter()
            .filter(|p| p.0 < up)
            .max_by(|x, y| x.0.total_cmp(&y.0));
        let lifted = pedal.iter().any(|p| p.0 == up);
        before.is_some_and(|p| p.1) && !lifted
    };
    let slurred = perform::slurred_leaves(a);
    // The first held staccato of each bar and staff.
    let mut held = BTreeMap::new();
    for (i, leaf) in a.leaves.iter().enumerate() {
        let Some(ev) = leaf.event() else {
            continue;
        };
        let Some(share) = perform::short_share(&ev.marks, slurred.contains(&i)) else {
            continue;
        };
        let up = time(a.abs(leaf.bar, leaf.start)) + time(leaf.end() - leaf.start) * share;
        if held_at(up) {
            held.entry((Analysis::home_staff(leaf.lane), leaf.bar))
                .or_insert(leaf);
        }
    }
    // One warning for each run of bars in a row, as a pedal rule gives.
    let mut runs: Vec<(&Leaf, usize)> = Vec::new();
    for (&(staff, bar), leaf) in &held {
        match runs.last_mut() {
            Some((first, last))
                if Analysis::home_staff(first.lane) == staff && *last + 1 == bar =>
            {
                *last = bar;
            }
            _ => runs.push((leaf, bar)),
        }
    }
    for (leaf, last) in runs {
        let more = if last == leaf.bar {
            String::new()
        } else {
            format!(" (in each bar to bar {})", a.score.bars[last].label)
        };
        let msg = format!(
            "the pedal holds this staccato after its key goes up, so it does not sound short{more}"
        );
        diags.push(leaf_warning(a, leaf, msg));
    }
}

// The dynamic marks of a staff that set a level: (time, span).
fn level_marks<'s>(a: &'s Analysis, staff: Staff) -> impl Iterator<Item = (Frac, &'s Span<'s>)> {
    a.spans.iter().filter_map(move |s| {
        let sets = match (s.lane, s.tok) {
            (Lane::Mark(st, MarkKind::Dyn, _), Tok::Dyn(d)) => {
                st == staff && !d.mark.is_momentary()
            }
            (Lane::Mark(st, MarkKind::Dyn, _), Tok::DynText(d)) => st == staff && d.level.is_some(),
            _ => false,
        };
        sets.then(|| (a.abs(s.start.0, s.start.1), s))
    })
}

// A "cresc." or "dim." word of a staff.
fn change_word(s: &Span) -> Option<(Staff, Hairpin, bool)> {
    let (text, ext) = match (s.lane, s.tok) {
        (Lane::Mark(_, MarkKind::Dyn | MarkKind::Text, _), Tok::DynText(d)) => (&d.text, false),
        (Lane::Mark(_, MarkKind::Dyn | MarkKind::Text, _), Tok::Text(t)) => (&t.text, t.ext),
        _ => return None,
    };
    let Lane::Mark(staff, ..) = s.lane else {
        return None;
    };
    let t = text.trim().to_lowercase();
    let kind = if t.starts_with("cresc") {
        Hairpin::Cresc
    } else if t.starts_with("dim") || t.starts_with("decresc") {
        Hairpin::Dim
    } else {
        return None;
    };
    Some((staff, kind, ext))
}

fn hairpin_of(s: &Span) -> Option<(Staff, Hairpin)> {
    match (s.lane, s.tok) {
        (Lane::Mark(staff, MarkKind::Hairpin, _), Tok::Hairpin(kind, ..)) => Some((staff, *kind)),
        _ => None,
    }
}

// A standard dynamic mark inside a hairpin, or inside the line of a "cresc." or "dim." word, of
// its staff. A text such as "con forza" can be where the line leads, so it does not count.
fn dynamic_in_hairpin(a: &Analysis, diags: &mut Vec<Diag>) {
    for s in &a.spans {
        let staff = match (hairpin_of(s), change_word(s)) {
            (Some((staff, _)), _) | (None, Some((staff, _, true))) => staff,
            _ => continue,
        };
        let (start, end) = (a.abs(s.start.0, s.start.1), a.abs(s.end.0, s.end.1));
        let inside = level_marks(a, staff)
            .filter(|(_, m)| matches!(m.tok, Tok::Dyn(_)))
            .find(|(t, _)| start < *t && *t < end);
        if let Some((_, mark)) = inside {
            let msg =
                "a dynamic mark inside a hairpin or a cresc./dim. line: end the line at the mark";
            diags.push(span_warning(a, mark, msg.to_string()));
        }
    }
}

// A tie holds the key, so a short mark on the note it starts from is lost, and an accent on the
// note it ties to has no key stroke to act on.
fn tied_marks(a: &Analysis, diags: &mut Vec<Diag>) {
    let mut starts: BTreeSet<usize> = BTreeSet::new();
    starts.extend(a.tie_starts.keys().map(|r| r.leaf));
    for &id in &starts {
        let leaf = &a.leaves[id];
        let short = leaf
            .event()
            .and_then(|ev| perform::short_share(&ev.marks, false));
        if short.is_some() {
            let msg = "a staccato on a note that ties on: the tie holds it".to_string();
            diags.push(leaf_warning(a, leaf, msg));
        }
    }
    for leaf in &a.leaves {
        let Some(ev) = leaf.event() else {
            continue;
        };
        let all_tied = !ev.notes().is_empty() && ev.notes().iter().all(|n| n.tied);
        let accent = |m: &TokMark| {
            let accents = [
                Articulation::Accent,
                Articulation::Marcato,
                Articulation::MarcatoDown,
            ];
            matches!(m, TokMark::Art(art) if accents.contains(art))
        };
        // A staccato at the end of a tie is in order: it ends the held note short.
        if all_tied && ev.marks.iter().any(accent) {
            let msg = "an accent on a tied note does nothing: the key is not struck again";
            diags.push(leaf_warning(a, leaf, msg.to_string()));
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum TempoEvent {
    // A fermata, breath mark, caesura or barline fermata: "a tempo" after it is in order.
    Pause,
    Mark,
    Word(usize),
}

// "a tempo" or "Tempo I" with no tempo change before it, and a "rit." or "accel." that starts
// while another still runs.
fn tempo_words(a: &Analysis, diags: &mut Vec<Diag>) {
    let mut events: BTreeSet<(Frac, TempoEvent)> = BTreeSet::new();
    for (id, leaf) in a.leaves.iter().enumerate() {
        if fermata(leaf) {
            events.insert((a.abs(leaf.bar, leaf.start), TempoEvent::Pause));
        }
        if a.pauses.contains_key(&id) {
            events.insert((a.abs(leaf.bar, leaf.start) + leaf.dur, TempoEvent::Pause));
        }
    }
    for (b, bar) in a.score.bars.iter().enumerate() {
        let held = bar
            .attrs
            .iter()
            .any(|at| matches!(at, Attr::Barline { fermata: true, .. }));
        if held {
            events.insert((a.bar_end(b), TempoEvent::Pause));
        }
    }
    let mut words: Vec<(&Span, Option<TempoWord>, Frac)> = Vec::new();
    for s in &a.spans {
        let (text, ext, mark) = match (s.lane, s.tok) {
            (Lane::Tempo, Tok::Tempo(t)) => (t.text.as_deref(), t.ext, t.mark.is_some()),
            (Lane::Mark(_, MarkKind::Text, _), Tok::Text(t)) => {
                (Some(t.text.as_str()), t.ext, false)
            }
            _ => continue,
        };
        let start = a.abs(s.start.0, s.start.1);
        if mark {
            events.insert((start, TempoEvent::Mark));
        }
        let word = text.and_then(perform::tempo_word);
        let tempo_lane = s.lane == Lane::Tempo && text.is_some();
        if word.is_none() && !tempo_lane {
            continue;
        }
        let end = if ext {
            a.abs(s.end.0, s.end.1)
        } else {
            start + a.score.bars[s.start.0].layout.length()
        };
        events.insert((start, TempoEvent::Word(words.len())));
        words.push((s, word, end));
    }
    let mut marks = 0;
    let mut changed = false;
    let mut running: Option<(Frac, usize)> = None;
    for &(t, event) in &events {
        let k = match event {
            TempoEvent::Pause => {
                changed = true;
                continue;
            }
            TempoEvent::Mark => {
                changed |= marks > 0;
                marks += 1;
                continue;
            }
            TempoEvent::Word(k) => k,
        };
        let (s, word, end) = words[k];
        match word {
            Some(TempoWord::Back | TempoWord::First) => {
                if !changed {
                    let msg = "a return to the tempo with no tempo change before it".to_string();
                    diags.push(span_warning(a, s, msg));
                }
                changed = false;
                running = None;
            }
            Some(TempoWord::Change(_)) => {
                if let Some((_, before)) = running.filter(|(until, _)| t < *until) {
                    let msg = format!(
                        "this tempo change starts while the one at {} still runs",
                        a.location(
                            words[before].0.start.0,
                            words[before].0.lane,
                            words[before].0.start.1
                        )
                    );
                    diags.push(span_warning(a, s, msg));
                }
                changed = true;
                running = Some((end, k));
            }
            None => changed = true,
        }
    }
}
