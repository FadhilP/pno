mod common;

use std::collections::BTreeMap;

use common::compare::{self, Detail};
use common::{fixtures, path, pno, root, temp_dir, write};
use roxmltree::{Document, Node, ParsingOptions};

fn parse(xml: &str) -> Document<'_> {
    let opts = ParsingOptions {
        allow_dtd: true,
        ..ParsingOptions::default()
    };
    Document::parse_with_options(xml, opts).expect("MusicXML parses")
}

fn child<'a>(n: Node<'a, 'a>, tag: &str) -> Option<Node<'a, 'a>> {
    n.children().find(|c| c.has_tag_name(tag))
}

fn text(n: Node, tag: &str) -> String {
    child(n, tag)
        .and_then(|c| c.text())
        .unwrap_or("")
        .trim()
        .to_string()
}

fn int(n: Node, tag: &str) -> i64 {
    text(n, tag).parse().unwrap_or(0)
}

fn export(file: &std::path::Path, name: &str) -> String {
    let dir = temp_dir(&format!("export-{name}"));
    let out = dir.join(format!("{name}.musicxml"));
    let run = pno(&["export", path(file), path(&out)]);
    assert_eq!(run.code, 0, "{name}: {}{}", run.stdout, run.stderr);
    std::fs::read_to_string(out).expect("export is readable")
}

#[test]
fn a_score_with_no_beam_marks_exports_the_beams_that_musescore_draws() {
    // MuseScore ignores <stem> in a file with no <beam>, so the stem of C5 needs these beams.
    let dir = temp_dir("export-default-beams");
    let text_in = "@ format=1\n\n1 rh | C5:down D5 | E5 F5 | G5 A5 B5 C6 | r D6 |\n1 lh | R |\n";
    let f = write(&dir, "b.pno", text_in);
    let xml = export(&f, "default-beams");
    let doc = parse(&xml);
    let beams: Vec<String> = doc
        .descendants()
        .filter(|n| n.has_tag_name("note") && text(*n, "staff") == "1")
        .map(|n| {
            n.children()
                .find(|c| c.has_tag_name("beam") && c.attribute("number") == Some("1"))
                .and_then(|c| c.text())
                .unwrap_or("")
                .to_string()
        })
        .collect();
    let group = ["begin", "continue", "continue", "end"];
    let want: Vec<&str> = group
        .iter()
        .chain(&group)
        .chain(&["", ""])
        .copied()
        .collect();
    assert_eq!(beams, want);
}

#[test]
fn test_score_export_equals_the_original() {
    let original = std::fs::read_to_string(root().join("tests/fixtures/tristesse.musicxml"))
        .expect("original score");
    let mine = export(&root().join("tests/fixtures/tristesse.pno"), "tristesse");
    let want = compare::content(&original, Detail::NoStemsBeams);
    let notes = want
        .measures
        .iter()
        .flatten()
        .filter(|s| s.contains("<note "))
        .count();
    assert_eq!(notes, 415);
    let diffs = compare::differences(&want, &compare::content(&mine, Detail::NoStemsBeams));
    assert!(
        diffs.is_empty(),
        "{}",
        diffs.join(
            "
"
        )
    );
}

#[test]
fn fixtures_export_equal_voices_and_closed_spans() {
    for f in fixtures() {
        let name = f
            .file_stem()
            .and_then(|s| s.to_str())
            .expect("file name")
            .to_string();
        let xml = export(&f, &format!("balance-{name}"));
        let doc = parse(&xml);
        for m in doc.descendants().filter(|n| n.has_tag_name("measure")) {
            let mut voices: BTreeMap<String, i64> = BTreeMap::new();
            for n in m
                .children()
                .filter(|n| n.has_tag_name("note") || n.has_tag_name("forward"))
            {
                let is_chord = child(n, "chord").is_some();
                let is_grace = child(n, "grace").is_some();
                // A forward with no voice only places a direction.
                let no_voice = child(n, "voice").is_none();
                if is_chord || is_grace || no_voice {
                    continue;
                }
                *voices.entry(text(n, "voice")).or_default() += int(n, "duration");
            }
            let lengths: Vec<i64> = voices.values().copied().collect();
            assert!(
                lengths.windows(2).all(|w| w[0] == w[1]),
                "{name} measure {:?}: voices {voices:?}",
                m.attribute("number")
            );
        }
        for tag in [
            "tuplet",
            "slur",
            "tied",
            "wedge",
            "dashes",
            "octave-shift",
            "pedal",
        ] {
            let types: Vec<&str> = doc
                .descendants()
                .filter(|n| n.has_tag_name(tag))
                .filter_map(|n| n.attribute("type"))
                .collect();
            let stops = types.iter().filter(|t| **t == "stop").count();
            let starts = types
                .iter()
                .filter(|t| !["stop", "continue", "change", "let-ring"].contains(*t))
                .count();
            assert_eq!(starts, stops, "{name}: {tag} starts and stops");
        }
    }
}

#[test]
fn spec_examples_export_their_notation() {
    let spec = root().join("tests/fixtures/spec");
    let grace = export(&spec.join("grace.pno"), "grace");
    assert!(grace.contains("<grace slash=\"yes\"/>"));
    assert!(grace.contains("<grace steal-time-previous=\"50\"/>"));
    let tuplets = export(&spec.join("tuplet_spans.pno"), "tuplet_spans");
    assert!(
        tuplets
            .contains("<actual-notes>4</actual-notes>\n          <normal-notes>3</normal-notes>")
    );
    assert!(tuplets.contains("bracket=\"no\" show-number=\"none\""));
    let triplets = export(&spec.join("tuplets.pno"), "spec-tuplets");
    // Only the quarter G5 in a triplet of eighths names the unit.
    assert_eq!(
        triplets
            .matches("<normal-type>eighth</normal-type>")
            .count(),
        1,
        "{triplets}"
    );
    let ottava = export(&spec.join("ottava.pno"), "spec-ottava");
    assert!(
        ottava.contains(
            "placement=\"above\">\n        <direction-type>\n          <octave-shift type=\"stop\""
        ),
        "{ottava}"
    );
    let orn = export(&spec.join("ornaments.pno"), "ornaments");
    assert!(orn.contains(
        "<trill-mark/>\n            <accidental-mark placement=\"above\">flat</accidental-mark>"
    ));
    assert!(orn.contains("<delayed-turn/>"));
    assert!(orn.contains("<words>dolce</words>"));
    let cross = export(&spec.join("cross_staff.pno"), "cross_staff");
    assert!(
        cross.contains("<voice>5</voice>\n        <type>eighth</type>\n        <staff>1</staff>")
    );
    let tremolo = export(&spec.join("tremolo.pno"), "tremolo");
    assert!(tremolo.contains("<tremolo type=\"start\">3</tremolo>"));
    assert!(tremolo.contains("<type>half</type>"));
    let hidden = export(&spec.join("hidden_silent.pno"), "hidden_silent");
    assert!(hidden.contains("<note print-object=\"no\">"));
    assert!(hidden.contains("<note dynamics=\"0\">"));
    // A hidden F#5 does not change the alteration, so only the shown F#5 has a sign.
    assert_eq!(hidden.matches("<accidental>").count(), 1, "{hidden}");
    let dyn_text = export(&spec.join("dynamic_text.pno"), "dynamic_text");
    assert!(
        dyn_text.contains(
            "<other-dynamics>sempre pp</other-dynamics></dynamics>
        </direction-type>
        <staff>1</staff>
        <sound dynamics=\"36.67\"/>"
        ),
        "{dyn_text}"
    );
    let marks = export(&spec.join("mark_tuplets.pno"), "mark_tuplets");
    let at = |s: &str| marks.find(s).unwrap_or(usize::MAX);
    // The hairpin starts on the second triplet eighth (D5) and stops before the third of beat 3 (B5).
    assert!(at("<step>C</step>") < at("crescendo"));
    assert!(at("crescendo") < at("<step>D</step>"));
    assert!(at("<step>A</step>") < at("<wedge type=\"stop\""));
    assert!(at("<wedge type=\"stop\"") < at("<step>B</step>"));
}

#[test]
fn velocity_lines_go_to_the_miscellaneous_block() {
    let dir = temp_dir("export-vel");
    let f = write(
        &dir,
        "v.pno",
        "@ format=1\n@ vel.p=52\n\n1 @ vel.rh=+10\n1 rh.dyn | p | _ | _ | _ |\n1 rh | C5 | D5:v-10 | E5 | F5 |\n1 lh | C3 | - | - | - |\n",
    );
    let xml = export(&f, "v");
    assert!(
        xml.contains("<miscellaneous-field name=\"pno-vel-1\">@ vel.p=52</miscellaneous-field>")
    );
    assert!(
        xml.contains(
            "<miscellaneous-field name=\"pno-vel-2\">1 @ vel.rh=+10</miscellaneous-field>"
        )
    );
    // p is 52; rh adds 10, so C5 is 62 and D5 is back at 52. The lh is at the level of the mark.
    assert!(xml.contains("<sound dynamics=\"57.78\"/>"));
    assert_eq!(
        xml.matches("dynamics=\"68.89\"").count(),
        3,
        "C5, E5 and F5 at 62"
    );
    assert!(
        !xml.contains("<note dynamics=\"57.78\""),
        "no attribute at the mark level"
    );
}

#[test]
fn an_empty_run_that_is_no_note_value_in_a_tuplet_survives_export_and_import() {
    // Bach BWV 874 bar 40: five empty eighths in an 8:12 group.
    let cells = "| 8:12h[C5 _ | _ _ | _ _ | r -] |";
    let dir = temp_dir("export-empty-run");
    let src = write(
        &dir,
        "e.pno",
        &format!("@ format=1\n@ time=12/8\n\n1 rh {cells}\n1 lh | R |\n"),
    );
    let xml = dir.join("e.musicxml");
    let run = pno(&["export", path(&src), path(&xml)]);
    assert_eq!(run.code, 0, "{}{}", run.stdout, run.stderr);
    let back = dir.join("back.pno");
    let run = pno(&["import", path(&xml), "-o", path(&back)]);
    assert_eq!(run.code, 0, "{}{}", run.stdout, run.stderr);
    let text = std::fs::read_to_string(back).expect("import is readable");
    assert!(text.contains(cells), "{text}");
}

#[test]
fn a_bar_range_that_cuts_a_volta_opens_and_closes_its_brackets() {
    let dir = temp_dir("render-volta");
    let score = write(
        &dir,
        "v.pno",
        "@ format=1\n\n1 @ repeat=start\n1 rh | C5 | D5 | E5 | F5 |\n1 lh | R |\n\n2 @ volta=1\n2 rh | G5 | - | - | - |\n2 lh | R |\n\n3 @ repeat=end volta=1\n3 rh | A5 | - | - | - |\n3 lh | R |\n\n4 @ barline=final volta=2\n4 rh | C5 | - | - | - |\n4 lh | R |\n",
    );
    let captured = dir.join("captured.musicxml");
    // A stand-in for MuseScore that keeps the MusicXML that `pno render` gives it.
    let fake = if cfg!(windows) {
        write(
            &dir,
            "ms.bat",
            &format!(
                "@echo off\r\n:loop\r\nif \"%~1\"==\"\" exit /b 1\r\nif /i \"%~x1\"==\".musicxml\" copy /y \"%~1\" \"{}\" >nul\r\nshift\r\ngoto loop\r\n",
                captured.display()
            ),
        )
    } else {
        write(
            &dir,
            "ms.sh",
            &format!(
                "#!/bin/sh\nfor a in \"$@\"; do case \"$a\" in *.musicxml) cp \"$a\" '{}';; esac; done\nexit 1\n",
                captured.display()
            ),
        )
    };
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755))
            .expect("script is executable");
    }
    std::process::Command::new(env!("CARGO_BIN_EXE_pno"))
        .args(["render", path(&score), "3-4"])
        .env("PNO_MUSESCORE", &fake)
        .output()
        .expect("pno runs");
    let xml = std::fs::read_to_string(&captured).expect("render passes MusicXML to MuseScore");
    let doc = parse(&xml);
    let endings: Vec<(&str, &str)> = doc
        .descendants()
        .filter(|n| n.has_tag_name("ending"))
        .map(|n| {
            (
                n.attribute("number").unwrap_or(""),
                n.attribute("type").unwrap_or(""),
            )
        })
        .collect();
    assert_eq!(
        endings,
        [
            ("1", "start"),
            ("1", "stop"),
            ("2", "start"),
            ("2", "discontinue")
        ]
    );
}

#[test]
fn a_mark_of_a_second_dynamics_lane_goes_before_the_level_mark_at_its_time() {
    // MusicXML readers keep the level of the last mark at a time: `f` must come after `fp`.
    let dir = temp_dir("export-dyn-order");
    let src = write(
        &dir,
        "d.pno",
        "@ format=1\n@ time=2/4\n\n1 rh.dyn  | f | _ |\n1 rh.dyn2 | fp | _ |\n1 rh | C5 | D5 |\n1 lh | R |\n",
    );
    let xml = export(&src, "dyn-order");
    let fp = xml.find("<fp/>").expect("an fp mark");
    let f = xml.find("<f/>").expect("an f mark");
    assert!(fp < f, "{xml}");
}

fn types<'a>(doc: &'a Document, tag: &str) -> Vec<&'a str> {
    doc.descendants()
        .filter(|n| n.has_tag_name(tag))
        .map(|n| n.attribute("type").unwrap_or(""))
        .collect()
}

#[test]
fn a_pedal_goes_on_across_the_x_of_a_split_bar() {
    let dir = temp_dir("export-split-pedal");
    let score = |ped: &str| {
        format!(
            "@ format=1\n\n1 @ cells=3\n1 rh | C5 | D5 | E5 x |\n1 lh | C3 | D3 | E3 x |\n1 ped | P | - | - x |\n\n1b @ cells=2\n1b rh | x F5 | G5 |\n1b lh | x F3 | G3 |\n1b ped | x {ped} | - |\n\n2 rh | R |\n2 lh | R |\n"
        )
    };
    for (ped, want) in [
        ("-", vec!["start", "stop"]),
        ("C", vec!["start", "change", "stop"]),
    ] {
        let xml = export(&write(&dir, "p.pno", &score(ped)), "split-pedal");
        assert_eq!(types(&parse(&xml), "pedal"), want, "{ped}");
    }
}

#[test]
fn a_text_line_goes_on_across_a_barline_and_into_a_tuplet() {
    let dir = temp_dir("export-text-line");
    let across = "@ format=1\n\n1 tempo | _ | _ | _ | \"rit.\" |\n1 rh | C5 | D5 | E5 | F5 |\n1 lh | R |\n\n2 tempo | - | - | _ | _ |\n2 rh | C5 | D5 | E5 | F5 |\n2 lh | R |\n";
    let tuplet = "@ format=1\n\n1 rh.txt | \"cresc.\" | 3[- _ _] | _ | _ |\n1 rh | C5 | D5 | E5 | F5 |\n1 lh | R |\n";
    for score in [across, tuplet] {
        let xml = export(&write(&dir, "t.pno", score), "text-line");
        assert_eq!(types(&parse(&xml), "dashes"), ["start", "stop"], "{score}");
    }
}

#[test]
fn a_trill_line_from_a_pickup_bar_stops_on_the_note_at_its_end() {
    let dir = temp_dir("export-pickup-trill");
    let score = "@ format=1\n@ time=2/4\n\n0 rh.trl | x tr |\n0 rh     | x C5:tr |\n0 lh     | x r |\n\n1 rh.trl | - _ | _ |\n1 rh     | D5 E5 | F5 |\n1 lh     | R |\n";
    let xml = export(&write(&dir, "t.pno", score), "pickup-trill");
    let doc = parse(&xml);
    let stops: Vec<String> = doc
        .descendants()
        .filter(|n| n.has_tag_name("wavy-line") && n.attribute("type") == Some("stop"))
        .filter_map(|w| w.ancestors().find(|a| a.has_tag_name("note")))
        .filter_map(|n| child(n, "pitch"))
        .map(|p| format!("{}{}", text(p, "step"), text(p, "octave")))
        .collect();
    assert_eq!(stops, ["D5"]);
}

#[test]
fn notes_at_one_time_with_different_alterations_on_one_position_all_get_a_sign() {
    let dir = temp_dir("export-signs");
    let score = "@ format=1\n\n1 rh  | F#4 | - | - | - |\n1 rh2 | F#4 | - | - | - |\n1 lh  | R |\n\n2 rh  | F#4 | - | - | - |\n2 rh2 | F4 | - | - | - |\n2 lh  | R |\n\n3 rh  | Fb4 | F#4 | - | - |\n3 rh2 | r | F4 | - | - |\n3 lh  | R |\n";
    let xml = export(&write(&dir, "s.pno", score), "signs");
    let doc = parse(&xml);
    let signs: Vec<&str> = doc
        .descendants()
        .filter(|n| n.has_tag_name("accidental"))
        .filter_map(|n| n.text())
        .collect();
    assert_eq!(
        signs,
        [
            "sharp", "sharp", "sharp", "natural", "flat", "sharp", "natural"
        ]
    );
}
