mod common;

use common::{fixtures, path, pno, temp_dir, write};

const R: &str = "| R |";

fn check_text(name: &str, body: &str) -> common::Run {
    let dir = temp_dir("check");
    let f = write(
        &dir,
        &format!("{name}.pno"),
        &format!("@ format=1\n\n{body}\n"),
    );
    pno(&["check", path(&f)])
}

#[test]
fn fixtures_pass_check() {
    for f in fixtures() {
        let run = pno(&["check", path(&f)]);
        assert_eq!(
            run.code,
            0,
            "{}:\n{}{}",
            f.display(),
            run.stdout,
            run.stderr
        );
    }
}

#[test]
fn invalid_inputs_give_located_errors() {
    let cases: &[(&str, String, &str)] = &[
        (
            "short_bar",
            format!("1 rh | C5 | D5 | E5 |\n1 lh {R}"),
            "1 rh: 3 cells; time=4/4 has 4 cells",
        ),
        (
            "three_slots",
            format!("1 rh | C5 D5 E5 | D5 | E5 | F5 |\n1 lh {R}"),
            "1 rh cell 1: 3 slots. Use 1, 2, 4, 8, 16, 32 or 64 slots, or mark a tuplet",
        ),
        (
            "bad_run",
            format!("1 rh | C5 | - | - E5 | F5 |\n1 lh {R}"),
            "1 rh cell 1: a `-` run of 5 eighths is not one note value",
        ),
        (
            "tie_without_start",
            format!("1 rh | C5 | ~D5 | E5 | F5 |\n1 lh {R}"),
            "1 rh cell 2: ~D5 has no tie start",
        ),
        (
            "x_differs",
            "0 rh | x C5 | D5 |\n0 lh | r | r |".to_string(),
            "0 lh: the x slots differ from those of the rh line",
        ),
        (
            "unknown_lane",
            format!("1 rh | C5 | D5 | E5 | F5 |\n1 lh {R}\n1 rx {R}"),
            "1 rx: unknown lane `rx`",
        ),
        (
            "dash_first",
            format!("1 rh | C5 | D5 | E5 | F5 |\n1 lh {R}\n\n2 rh | - | D5 | E5 | F5 |\n2 lh {R}"),
            "2 rh cell 1: `-` in the first slot of a bar",
        ),
        (
            "dash_after_empty",
            format!("1 rh | _ - | D5 | E5 | F5 |\n1 lh {R}"),
            "1 rh cell 1: `-` after `_` or `x`",
        ),
        (
            "tie_later_alone",
            format!("1 rh | C5^t | D5 | E5 | F5 |\n1 lh {R}"),
            "C5^t has no later ~C5",
        ),
        (
            "open_slur",
            format!("1 rh | C5( | D5 | E5 | F5 |\n1 lh {R}"),
            "1 rh cell 1: an open slur at the end of the file",
        ),
        (
            "numbered_slur_end",
            format!("1 rh | C5 | D5)1 | E5 | F5 |\n1 lh {R}"),
            "1 rh cell 2: )1 has no (1 before it",
        ),
        (
            "missing_lh",
            "1 rh | C5 | D5 | E5 | F5 |".to_string(),
            "1: the bar has no lh line",
        ),
        (
            "missing_rh_beside_bad_rh2",
            format!("1 rh2 | C5 | D5 | E5 |\n1 lh {R}"),
            "1: the bar has no rh line",
        ),
        (
            "bad_label",
            format!("1 rh {R}\n1 lh {R}\n\n3 rh {R}\n3 lh {R}"),
            "3: this bar is number 2 by its position",
        ),
        (
            "header_attr_in_bar",
            format!("1 @ title=\"x\"\n1 rh {R}\n1 lh {R}"),
            "title= is a header attribute",
        ),
        (
            "hairpin_dash",
            format!("1 rh.hp | - | _ | _ | _ |\n1 rh {R}\n1 lh {R}"),
            "1 rh.hp cell 1: `-` with no span to continue",
        ),
        (
            "pedal_dash",
            format!("1 rh {R}\n1 lh {R}\n1 ped | - | _ | _ | _ |"),
            "1 ped cell 1: `-` when no pedal is held",
        ),
        (
            "velocity_range",
            format!("1 rh | C5:v+60 | D5 | E5 | F5 |\n1 lh {R}"),
            "the velocity of C5 is 128; it must be 1 to 127",
        ),
        (
            "tuplet_slots",
            format!("1 rh | 3[C5 D5] | D5 | E5 | F5 |\n1 lh {R}"),
            "1 rh cell 1: 2 slots in a 3-group",
        ),
        (
            "tuplet_ratio",
            format!("1 rh | 9[C5 D5 E5 F5 G5 A5 B5 C6 D6] | D5 | E5 | F5 |\n1 lh {R}"),
            "needs its ratio, for example 9:8[",
        ),
        (
            "two_main_notes",
            format!("1 rh | C5^m+E5^m | D5 | E5 | F5 |\n1 lh {R}"),
            "a chord has one main note",
        ),
        (
            "bad_pitch_mark",
            format!("1 rh | C5^q | D5 | E5 | F5 |\n1 lh {R}"),
            "`^q` is not a pitch mark",
        ),
        (
            "tuplet_ratio_zero",
            format!("1 rh | 3:0[C5 D5 E5] | r | r | r |\n1 lh {R}"),
            "the second number of a tuplet ratio is 1 or more",
        ),
        (
            "infinite_offset",
            format!("1 @ vel.rh=+inf\n1 rh | C5 | D5 | E5 | F5 |\n1 lh {R}"),
            "`+inf` is not a number",
        ),
        (
            "infinite_tempo",
            format!(
                "1 tempo | q={} | _ | _ | _ |\n1 rh | C5 | D5 | E5 | F5 |\n1 lh {R}",
                "9".repeat(400)
            ),
            "9` is not a number",
        ),
        (
            "tiny_tempo",
            format!(
                "1 tempo | ={} | _ | _ | _ |\n1 rh | C5 | D5 | E5 | F5 |\n1 lh {R}",
                format_args!("0.{}1", "0".repeat(320))
            ),
            "a tempo is 1 to 10000 quarter notes per minute",
        ),
        (
            "huge_tempo",
            format!(
                "1 tempo | q={} | _ | _ | _ |\n1 rh | C5 | D5 | E5 | F5 |\n1 lh {R}",
                format_args!("1{}", "0".repeat(305))
            ),
            "a tempo is 1 to 10000 quarter notes per minute",
        ),
        (
            "slow_sixteenth_tempo",
            format!("1 tempo | s=3 | _ | _ | _ |\n1 rh | C5 | D5 | E5 | F5 |\n1 lh {R}"),
            "a tempo is 1 to 10000 quarter notes per minute",
        ),
        (
            "repeated_attack",
            format!("1 rh | C5^a+10^a+20 | r | r | r |\n1 lh {R}"),
            "a pitch takes ^a once",
        ),
        (
            "two_velocity_forms",
            format!("1 rh | C5^v+5:v+10 | r | r | r |\n1 lh {R}"),
            "write the velocity offset as :v on the token or as ^v on each pitch, not both",
        ),
        (
            "two_main_grace_notes",
            format!("1 rh | {{C5^m+E5^m}}G5 | r | r | r |\n1 lh {R}"),
            "a chord has one main note",
        ),
        (
            "note_mark_on_rest",
            format!("1 rh | r:st | r | r | r |\n1 lh {R}"),
            "a rest takes only the marks",
        ),
        (
            "after_grace_on_rest",
            format!("1 rh | r{{C5}} | r | r | r |\n1 lh {R}"),
            "grace notes need a main note",
        ),
        (
            "after_grace_tie_to_another_pitch",
            format!("1 rh | C5{{~G5}} | D5 | E5 | F5 |\n1 lh {R}"),
            "~G5 has no tie start",
        ),
        (
            "grace_value_on_main_note",
            format!("1 rh | C5:16 | r | r | r |\n1 lh {R}"),
            "a value mark (:2 to :64) is only for a grace note",
        ),
        (
            "note_shorter_than_256th",
            format!("1 rh | 3:128[C5 D5 E5] | r | r | r |\n1 lh {R}"),
            "is shorter than a 256th",
        ),
        (
            "note_longer_than_breve",
            format!(
                "1 @ cells=16\n1 rh | C5 | - | - | - | - | - | - | - | - | - | - | - | - | - | - | - |\n1 lh {R}"
            ),
            "a `-` run of 4 whole notes is not one note value",
        ),
    ];
    for (name, body, want) in cases {
        let run = check_text(name, body);
        assert_eq!(run.code, 1, "{name}: expected an error\n{}", run.stdout);
        assert!(
            run.stdout.contains(want),
            "{name}: expected `{want}` in:\n{}",
            run.stdout
        );
    }
}

#[test]
fn a_tie_into_a_third_volta_starts_in_the_bar_before_the_first() {
    let run = check_text(
        "volta3",
        &format!(
            "1 @ repeat=start\n1 rh | C5 | D5 | E5 | C5 |\n1 lh {R}\n\n2 @ repeat=end volta=1\n2 rh | G5 | - | - | - |\n2 lh {R}\n\n3 @ repeat=end volta=2\n3 rh | A5 | - | - | - |\n3 lh {R}\n\n4 @ volta=3\n4 rh | ~C5 | - | - | - |\n4 lh {R}"
        ),
    );
    assert_eq!(run.code, 0, "{}", run.stdout);
}

#[test]
fn unknown_header_attribute_is_an_error() {
    let dir = temp_dir("check-header");
    let f = write(
        &dir,
        "h.pno",
        "@ format=1\n@ tempo=3\n\n1 rh | R |\n1 lh | R |\n",
    );
    let run = pno(&["check", path(&f)]);
    assert_eq!(run.code, 1);
    assert!(
        run.stdout.contains("unknown attribute `tempo`"),
        "{}",
        run.stdout
    );
}

#[test]
fn hand_warnings_do_not_fail_the_check() {
    let run = check_text(
        "hands",
        "1 rh | C3 | C4+G5 | E5 | F5 |\n1 lh | C5 | - | - | - |\n2 rh | C4+G5:arp | - | - | - |\n2 lh | R |",
    );
    assert_eq!(run.code, 0, "{}", run.stdout);
    assert!(
        run.stdout.contains("warning: 1 cell 1: the hands cross"),
        "{}",
        run.stdout
    );
    assert!(
        run.stdout
            .contains("warning: 1 rh cell 2: a span of 19 semitones"),
        "{}",
        run.stdout
    );
    assert!(
        !run.stdout.contains("2 rh cell 1: a span"),
        "{}",
        run.stdout
    );
}

#[test]
fn a_staccato_that_the_pedal_holds_is_one_warning_for_a_run_of_bars() {
    let bar = |n: u32| format!("{n} rh | R |\n{n} lh | D2 | D4+F4:st | D4+F4:st |");
    let run = check_text(
        "pedal_staccato",
        &format!(
            "@ time=3/4\n\n{}\n1 ped* | P | - | _ |\n\n{}\n\n{}\n\n{}\n4 ped | P | _ | _ |",
            bar(1),
            bar(2),
            bar(3),
            bar(4)
        ),
    );
    assert_eq!(run.code, 0, "{}", run.stdout);
    let held: Vec<&str> = run
        .stdout
        .lines()
        .filter(|l| l.contains("the pedal holds this staccato"))
        .collect();
    assert_eq!(held.len(), 1, "{}", run.stdout);
    assert!(
        held[0].contains("1 lh cell 2") && held[0].ends_with("(in each bar to bar 3)"),
        "{}",
        run.stdout
    );
}

#[test]
fn marks_that_the_music_undoes_are_warnings() {
    let cases: &[(&str, &str, &str)] = &[
        (
            "dynamic_in_hairpin",
            "1 rh.dyn | p | mf | _ | f |\n1 rh.hp | < | - | - | _ |\n1 rh | C5 | D5 | E5 | F5 |\n1 lh | R |",
            "1 rh.dyn cell 2: a dynamic mark inside a hairpin",
        ),
        (
            "staccato_tie",
            "1 rh | C5:st | ~C5 | D5 | E5 |\n1 lh | R |",
            "1 rh cell 1: a staccato on a note that ties on",
        ),
        (
            "accent_on_tied",
            "1 rh | C5 | ~C5:ac | D5 | E5 |\n1 lh | R |",
            "1 rh cell 2: an accent on a tied note does nothing",
        ),
        (
            "a_tempo_alone",
            "1 tempo | \"a tempo\" | _ | _ | _ |\n1 rh | C5 | D5 | E5 | F5 |\n1 lh | R |",
            "1 tempo cell 1: a return to the tempo with no tempo change before it",
        ),
        (
            "change_in_change",
            "1 tempo | \"rit.\" | _ | \"accel.\" | _ |\n1 rh | C5 | D5 | E5 | F5 |\n1 lh | R |",
            "1 tempo cell 3: this tempo change starts while the one at 1 tempo cell 1 still runs",
        ),
    ];
    for (name, body, want) in cases {
        let run = check_text(name, body);
        assert_eq!(run.code, 0, "{name}:\n{}", run.stdout);
        assert!(
            run.stdout.contains(&format!("warning: {want}")),
            "{name}: expected `{want}` in:\n{}",
            run.stdout
        );
    }
    let in_order = [
        "1 tempo | \"rit.\" | _ | _ | _ |\n1 rh | C5 | D5 | E5 | F5 |\n1 lh | R |\n\n2 tempo | \"a tempo\" | _ | _ | _ |\n2 rh | C5 | D5 | E5 | F5 |\n2 lh | R |",
        "1 rh | {E5,F#5}C5+E5 | D5 | E5 | F5 |\n1 lh | R |",
        "1 rh.dyn | p | _ | _ | f |\n1 rh.hp | < | - | - | _ |\n1 rh | C5 | D5 | E5 | F5 |\n1 lh | R |",
    ];
    for body in in_order {
        let run = check_text("in_order", body);
        assert!(!run.stdout.contains("warning:"), "{body}:\n{}", run.stdout);
    }
}

#[test]
fn bar_range_limits_the_report_but_not_the_result() {
    let body =
        format!("1 rh | C5 | ~D5 | E5 | F5 |\n1 lh {R}\n\n2 rh | C5 | D5 | E5 | F5 |\n2 lh {R}");
    let dir = temp_dir("check-range");
    let f = write(&dir, "r.pno", &format!("@ format=1\n\n{body}\n"));
    let run = pno(&["check", path(&f), "2"]);
    assert_eq!(run.code, 1, "{}", run.stdout);
    assert!(!run.stdout.contains("error"), "{}", run.stdout);
    assert!(
        run.stderr.contains("1 errors in other bars"),
        "{}",
        run.stderr
    );
    let run = pno(&["check", path(&f), "1-2"]);
    assert_eq!(run.code, 1, "{}", run.stdout);
    assert!(run.stdout.contains("error"), "{}", run.stdout);
}

#[test]
fn every_key_name_passes_check() {
    // `F#` and `C#` end in `#` like the sign count `6#`.
    for key in ["Cb", "F", "F#", "C#", "Abm", "D#m", "A#m", "6#", "7b", "0"] {
        let run = check_text(
            "key",
            &format!("@ key={key}\n\n1 rh | C5 | - | - | - |\n1 lh {R}"),
        );
        assert_eq!(run.code, 0, "key={key}: {}{}", run.stdout, run.stderr);
    }
}
