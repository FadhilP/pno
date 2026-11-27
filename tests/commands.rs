mod common;

use common::{TempDir, path, pno, root, temp_dir, write};

fn score_copy(test: &str) -> (TempDir, std::path::PathBuf) {
    let text =
        std::fs::read_to_string(root().join("tests/fixtures/tristesse.pno")).expect("test score");
    let dir = temp_dir(test);
    let score = write(&dir, "score.pno", &text);
    (dir, score)
}

fn run_ok(args: &[&str]) -> String {
    let run = pno(args);
    assert_eq!(run.code, 0, "{args:?}: {}{}", run.stdout, run.stderr);
    run.stdout
}

fn read(p: &std::path::Path) -> String {
    std::fs::read_to_string(p).expect("file is readable")
}

#[test]
fn sound_shows_held_notes_across_the_barline_and_into_another_voice() {
    let (_dir, f) = score_copy("sound");
    let out = run_ok(&["sound", path(&f), "2"]);
    assert!(
        out.contains("\n2 1      lh B1 | rh A3 D#4~ F#4~\n"),
        "{out}"
    );
    assert!(
        out.contains("\n2 1+1/2  lh B1~ B2~ | rh A3 D#4 G#4\n"),
        "{out}"
    );
}

#[test]
fn sound_and_analyze_take_the_pitches_under_an_ottava_line_as_written() {
    let dir = temp_dir("sound-ottava");
    let f = write(
        &dir,
        "o.pno",
        "@ format=1\n\n1 rh.8va | 8va | - | - | - |\n1 rh     | C7 | - | - | - |\n1 lh     | B5 | - | - | - |\n",
    );
    let sound = run_ok(&["sound", path(&f)]);
    assert!(sound.contains("\n1 1      lh B5 | rh C7\n"), "{sound}");
    let analysis = run_ok(&["analyze", path(&f)]);
    assert!(analysis.contains("rh C7 / lh B5: m9"), "{analysis}");
}

fn inspect_ok(test: &str, text: &str) -> String {
    let dir = temp_dir(test);
    let f = write(&dir, "s.pno", text);
    run_ok(&["inspect", path(&f)])
}

#[test]
fn inspect_gives_the_cells_of_each_bar_from_its_meter() {
    let out = inspect_ok(
        "inspect-meters",
        "@ format=1\n\n1 @  time=2+3/4\n1 rh | C5 | D5 | E5 | F5 | G5 |\n1 lh | R |\n\n\
         2 @  time=3/4(2+1)\n2 rh | C5 | D5 | E5 |\n2 lh | R |\n\n\
         3 @  time=4/4 cells=6\n3 rh | C5 | D5 | E5 | F5 | G5 | A5 |\n3 lh | R |\n",
    );
    assert!(out.contains(r#""label":"1","number":1,"start":"0","length":"5","lead":"0","trail":"0","cells":["1","1","1","1","1"]"#), "{out}");
    assert!(out.contains(r#""label":"2","number":2,"start":"5","length":"3","lead":"0","trail":"0","cells":["1","1","1"]"#), "{out}");
    assert!(out.contains(r#""label":"3","number":3,"start":"8","length":"6","lead":"0","trail":"0","cells":["1","1","1","1","1","1"]"#), "{out}");

    let dir = temp_dir("inspect-five-eight");
    let f = write(
        &dir,
        "s.pno",
        "@ format=1\n@ time=5/8\n\n1 rh | C5 D5 E5 F5 G5 |\n1 lh | R |\n",
    );
    let run = pno(&["inspect", path(&f)]);
    assert_eq!(run.code, 1, "{}", run.stdout);
    assert!(
        run.stdout.contains("time=5/8 needs a beat pattern"),
        "{}",
        run.stdout
    );
}

#[test]
fn inspect_gives_written_times_of_a_pickup_a_split_bar_ties_and_an_ottava() {
    let out = inspect_ok(
        "inspect-parts",
        "@ format=1\n@ time=2/4\n\n0 rh.8va | x 8va |\n0 rh     | x C7 |\n0 lh     | x r |\n\n\
         1 rh | C5 | D5 |\n1 lh | C3 | - |\n\n2 rh | E5 x |\n2 lh | ~C3 x |\n\n\
         2b rh | x F5 |\n2b lh | x r |\n\n3 ped | P | - |\n3 rh  | G5 | ~G5 |\n3 lh  | R |\n",
    );
    assert!(
        out.contains(r#""label":"0","number":0,"start":"-1/2","length":"1/2","lead":"1/2""#),
        "{out}"
    );
    assert!(
        out.contains(r#""label":"2b","number":2,"start":"5/2","length":"1/2","lead":"1/2""#),
        "{out}"
    );
    assert!(out.contains(r#""bar":"0","lane":"rh","hand":"rh","pitch":96,"velocity":68,"on":"0","off":"1/2","tied":false"#), "{out}");
    assert!(out.contains(r#""bar":"2","lane":"lh","hand":"lh","pitch":48,"velocity":68,"on":"5/2","off":"3","tied":true"#), "{out}");
    assert!(out.contains(r#""pedal":[{"bar":"3","at":"7/2"}]"#), "{out}");
    assert!(
        out.contains(r#"{"hand":"rh","pitch":96,"velocity":68,"on":0,"#),
        "{out}"
    );
    assert!(
        out.contains(r#"{"hand":"rh","pitch":79,"velocity":68,"on":3.5,"off":5.45}"#),
        "{out}"
    );
    assert!(out.contains(r#"{"label":"2b","start":3}"#), "{out}");
}

#[test]
fn inspect_gives_the_seconds_that_musescore_plays() {
    let out = inspect_ok(
        "inspect-seconds",
        "@ format=1\n\n1 tempo | q=60 | _ | _ | _ |\n1 rh | C5 | D5 | E5 | F5 |\n1 lh | R |\n\n\
         2 tempo | q=120 | _ | _ | _ |\n2 rh | C5 | D5 | E5 | F5:ferm |\n2 lh | R |\n\n\
         3 tempo | \"rit.\" | - | - | - |\n3 phrase | _ | _ | breath | _ |\n3 rh | C5 | D5 | E5 | F5 |\n3 lh | R |\n\n\
         4 @ barline=final:ferm\n4 rh | C5 | D5 | E5 | F5 |\n4 lh | R |\n",
    );
    // the fermata on a note doubles its time; MuseScore does not play "rit.", a breath mark or a barline fermata
    assert!(
        out.contains(r#""seconds":[[0,0],[4,4],[7,5.5],[8,6.5],[16,10.5]]"#),
        "{out}"
    );
}

#[test]
fn sound_adds_the_notes_that_the_pedal_holds() {
    let dir = temp_dir("sound-pedal");
    let text = "@ format=1

1 ped* | P | - | - | - |
1 rh   | E5 | F5 | G5 | A5 |
1 lh   | C3 | G3 | E4 | G3 |

2 rh   | ~A5 | - | - | - |
2 lh   | F3 | C4 | A4 | C4 |
";
    let f = write(&dir, "p.pno", text);
    let out = run_ok(&["sound", path(&f), "--pedal"]);
    assert!(
        out.contains("\n1 3      lh C3* G3* E4 | rh E5* F5* G5\n"),
        "{out}"
    );
    // The change at the barline ends the pedal notes; A5 is still held by its key.
    assert!(
        out.contains("\n2 1      lh F3 | rh A5~  [pedal change]\n"),
        "{out}"
    );
    let plain = run_ok(&["sound", path(&f), "1"]);
    assert!(plain.contains("\n1 3      lh E4 | rh G5\n"), "{plain}");
}

#[test]
fn sound_velocity_shows_the_midi_velocity_of_each_new_note() {
    let dir = temp_dir("sound-velocity");
    let text = "@ format=1

1 rh   | C5+E5^v-20 | - | G5 | - |
1 lh   | C3:v+10 | - | - | - |
";
    let f = write(&dir, "v.pno", text);
    let out = run_ok(&["sound", path(&f), "--velocity"]);
    assert!(
        out.contains("\n1 1      lh C3@78 | rh C5@68 E5@48\n"),
        "{out}"
    );
    assert!(out.contains("\n1 3      lh C3~ | rh G5@68\n"), "{out}");
    let mid = dir.join("v.mid");
    run_ok(&["export", path(&f), path(&mid)]);
    let bytes = std::fs::read(&mid).expect("MIDI is written");
    for (key, velocity) in [(48u8, 78u8), (72, 68), (76, 48), (79, 68)] {
        assert!(
            bytes.windows(3).any(|w| w == [0x90, key, velocity]),
            "the MIDI has no note-on {key} at {velocity}"
        );
    }
}

#[test]
fn voicing_lowers_each_chord_note_but_the_main_note() {
    let dir = temp_dir("voicing");
    let text = "@ format=1
@ voicing.rh=-12
@ voicing.lh=-8

1 rh | C5+E5+G5+C6 | E4+G4^m+C5 | G5 | - |
1 lh | C3+G3+E4 | - | - | - |
";
    let f = write(&dir, "v.pno", text);
    let out = run_ok(&["sound", path(&f), "--velocity"]);
    // Top note in the right hand, bottom note in the left hand; the octave copy of the main note gets half.
    assert!(
        out.contains("\n1 1      lh C3@68 G3@60 E4@60 | rh C5@62 E5@56 G5@56 C6@68\n"),
        "{out}"
    );
    assert!(out.contains("| rh E4@56 G4@68 C5@56\n"), "{out}");
    assert!(out.contains("| rh G5@68\n"), "{out}");
}

#[test]
fn analyze_names_chords_and_repeated_bars() {
    let (_dir, f) = score_copy("analyze");
    let out = run_ok(&["analyze", path(&f), "2,10"]);
    // D#4 and F#4 are tied from bar 1 under the G#4.
    assert!(out.contains("\n2    B7 add G# | E\n"), "{out}");
    assert!(out.contains("\n10 rh = 2 rh\n"), "{out}");
}

#[test]
fn analyze_lists_held_clashes_and_pedal_blur_but_not_short_notes_or_the_tune() {
    let dir = temp_dir("analyze-clashes");
    let text = "@ format=1\n@ time=4/4\n\n1 rh | E5 | F5 | G5 | A5 |\n1 lh | C3 | D3 | E3 | F3 |\n1 ped | P | - | - | - |\n\n2 rh | B4 G4 | E5 | - | - |\n2 lh | C4 | - | - | - |\n2 ped | _ | _ | _ | _ |\n";
    let f = write(&dir, "clash.pno", text);
    let out = run_ok(&["analyze", path(&f), "--all"]);
    assert!(out.contains("\n1 2      lh C3 (pedal) / D3: M2\n"), "{out}");
    assert!(!out.contains("(pedal) / F5"), "{out}");
    assert!(!out.contains("rh B4 / lh C4"), "{out}");
}

#[test]
fn analyze_finds_clashes_when_the_hands_cross() {
    let dir = temp_dir("analyze-crossed");
    let f = write(
        &dir,
        "c.pno",
        "@ format=1\n\n1 rh | C4 | - | - | - |\n1 lh | Db4 | - | - | - |\n",
    );
    let out = run_ok(&["analyze", path(&f)]);
    assert!(out.contains("rh C4 / lh Db4: m2"), "{out}");
}

#[test]
fn sound_names_the_end_of_a_pickup_bar() {
    let dir = temp_dir("sound-pickup-end");
    let f = write(
        &dir,
        "p.pno",
        "@ format=1\n@ time=2/4\n\n0 rh  | x B3 |\n0 lh  | x r |\n0 ped | x P |\n",
    );
    let out = run_ok(&["sound", path(&f)]);
    assert!(out.contains("\n0 end    lh - | rh -  [pedal up]"), "{out}");
}

#[test]
fn fmt_reports_check_errors() {
    let dir = temp_dir("fmt-check");
    let text = "@ format=1

1 rh | C5 | - | - | D5 |
1 lh | R |

2 rh | ~C5 | - | - | - |
2 lh | R |
";
    let f = write(&dir, "t.pno", text);
    let run = pno(&["fmt", path(&f)]);
    assert_eq!(run.code, 1, "{}", run.stdout);
    assert!(run.stdout.contains("error"), "{}", run.stdout);
}

#[test]
fn copy_then_delete_gives_the_same_file() {
    let (_dir, f) = score_copy("copy");
    let before = read(&f);
    run_ok(&["bars", "copy", path(&f), "14", "15"]);
    let copied = read(&f);
    assert!(
        copied.contains("\n17 rh.txt2 | _ \"ritenuto\":below | _ |\n"),
        "one more bar"
    );
    run_ok(&["bars", "delete", path(&f), "15"]);
    assert_eq!(read(&f), before);
}

#[test]
fn insert_writes_rest_bars_in_the_meter_before_them() {
    let dir = temp_dir("insert");
    let f = write(
        &dir,
        "i.pno",
        "@ format=1\n@ time=3/4\n\n1 rh | C5 | D5 | E5 |\n1 lh | R |\n",
    );
    run_ok(&["bars", "insert", path(&f), "end", "--count", "2"]);
    assert_eq!(
        read(&f),
        "@ format=1\n@ time=3/4\n\n1 rh | C5 | D5 | E5 |\n1 lh | R |\n\n2 rh | R |\n2 lh | R |\n\n3 rh | R |\n3 lh | R |\n"
    );
}

#[test]
fn insert_on_a_one_staff_score_writes_no_lh_line() {
    let dir = temp_dir("insert-one-staff");
    let f = write(
        &dir,
        "i.pno",
        "@ format=1\n@ staves=1\n\n1 rh | C5 | D5 | E5 | F5 |\n",
    );
    run_ok(&["bars", "insert", path(&f), "end"]);
    assert_eq!(
        read(&f),
        "@ format=1\n@ staves=1\n\n1 rh | C5 | D5 | E5 | F5 |\n\n2 rh | R |\n"
    );
}

#[test]
fn an_edit_that_fails_check_leaves_the_file_unchanged() {
    let dir = temp_dir("edit-fails");
    let text = "@ format=1\n\n1 rh | C5 | - | - | - |\n1 lh | R |\n\n2 rh | ~C5 | - | - | - |\n2 lh | R |\n";
    let f = write(&dir, "t.pno", text);
    let run = pno(&["bars", "delete", path(&f), "1"]);
    assert_eq!(run.code, 1, "{}", run.stdout);
    assert!(run.stderr.contains("is not changed"), "{}", run.stderr);
    assert_eq!(read(&f), text);
}

#[test]
fn transpose_spells_in_the_new_key_and_returns() {
    let (_dir, f) = score_copy("transpose");
    let before = read(&f);
    run_ok(&["transpose", path(&f), "2"]);
    let up = read(&f);
    assert!(up.contains("@ key=6#\n"), "{up}");
    assert!(
        up.contains("\n1  lh      | F#2 C#3:ac - C#3 | C#2 C#3:ac - C#3 |\n"),
        "{up}"
    );
    assert!(up.contains("\n2  rh3     | ~E#4 E#4 | _ |\n"), "{up}");
    run_ok(&["transpose", path(&f), "-2"]);
    assert_eq!(read(&f), before);
}

#[test]
fn transpose_down_a_semitone_from_a_sharp_key_and_back() {
    let (_dir, f) = score_copy("transpose-semitone");
    let before = read(&f);
    run_ok(&["transpose", path(&f), "-1"]);
    let down = read(&f);
    assert!(down.contains("@ key=3b\n"), "{down}");
    assert!(down.contains("\n0  rh      | x Bb3:su( |\n"), "{down}");
    run_ok(&["transpose", path(&f), "1"]);
    assert_eq!(read(&f), before);
}

#[test]
fn a_transposition_past_the_octave_range_names_the_pitch() {
    let dir = temp_dir("transpose-range");
    let text = "@ format=1\n\n1 rh | C8 | - | - | - |\n1 lh | R |\n";
    let f = write(&dir, "t.pno", text);
    let run = pno(&["transpose", path(&f), "24"]);
    assert_eq!(run.code, 1, "{}", run.stdout);
    assert!(
        run.stderr
            .contains("C8 is out of range after the transposition"),
        "{}",
        run.stderr
    );
    assert_eq!(read(&f), text);
}

#[test]
fn set_replaces_a_lane_and_adds_a_lane() {
    let dir = temp_dir("set");
    let f = write(
        &dir,
        "s.pno",
        "@ format=1

1 rh | C5 | D5 | E5 | F5 |
1 lh | R |

2 rh | G5 | - | - | - |
2 lh | R |
",
    );
    let out = run_ok(&[
        "set",
        path(&f),
        "2 lh | C3 | - | - | - |",
        "1 rh2 | A4 | - | - | - |",
    ]);
    assert_eq!(
        read(&f),
        "@ format=1

1 rh  | C5 | D5 | E5 | F5 |
1 rh2 | A4 | - | - | - |
1 lh  | R |

2 rh  | G5 | - | - | - |
2 lh  | C3 | - | - | - |
"
    );
    assert!(!out.contains("1 rh |"), "{out}");
    assert!(!out.contains("1 rh  |"), "{out}");
    assert!(
        out.contains(
            "-2 lh | R |
"
        ),
        "{out}"
    );
    assert!(
        out.contains(
            "+2 lh  | C3 | - | - | - |
"
        ),
        "{out}"
    );
}

#[test]
fn set_with_an_error_or_an_unknown_bar_leaves_the_file_unchanged() {
    let dir = temp_dir("set-fails");
    let text = "@ format=1

1 rh | C5 | D5 | E5 | F5 |
1 lh | R |
";
    let f = write(&dir, "s.pno", text);
    let run = pno(&["set", path(&f), "1 lh | C3 | - | - |"]);
    assert_eq!(run.code, 1, "{}", run.stdout);
    assert!(run.stderr.contains("is not changed"), "{}", run.stderr);
    let run = pno(&["set", path(&f), "7 lh | C3 | - | - | - |"]);
    assert_eq!(run.code, 2, "{}", run.stdout);
    assert!(run.stderr.contains("there is no bar 7"), "{}", run.stderr);
    let run = pno(&["set", path(&f), "@ vel.rh=-8"]);
    assert_eq!(run.code, 2, "{}", run.stdout);
    assert!(run.stderr.contains("is a header line"), "{}", run.stderr);
    assert_eq!(read(&f), text);
}

#[test]
fn a_bar_list_where_one_range_is_needed_is_a_usage_error() {
    let dir = temp_dir("bar-list");
    let text = "@ format=1\n\n1 rh | C5 | D5 | E5 | F5 |\n1 lh | R |\n\n2 rh | C5 | D5 | E5 | F5 |\n2 lh | R |\n";
    let f = write(&dir, "s.pno", text);
    let run = pno(&["transpose", path(&f), "2", "1,2"]);
    assert_eq!(run.code, 2, "{}", run.stdout);
    assert!(run.stderr.contains("takes one bar range"), "{}", run.stderr);
    assert_eq!(read(&f), text);
}
