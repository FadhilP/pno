# The audio-to-pno skill and `pno a2p`

The `audio-to-pno` skill helps an agent write a piano score of a recording. It does not convert audio to a score in one step. The models make many errors, so the tool gives evidence and checks, and the agent decides each bar. The workflow for the agent is in [`skill/audio-to-pno/SKILL.md`](../skill/audio-to-pno/SKILL.md). The rules for a piano arrangement are in [`skill/audio-to-pno/arranging.md`](../skill/audio-to-pno/arranging.md).

## Files

| File | Role |
|---|---|
| `skill/audio-to-pno/scripts/a2p.py` | The evidence tool: one Python file with all commands |
| `skill/audio-to-pno/scripts/setup_env.py` | Makes the Python environment and downloads the models |
| `skill/audio-to-pno/requirements.txt` | The pinned Python packages |
| `src/a2p.rs` | The `pno a2p` command: runs `a2p.py` in its environment |

## `pno a2p`

The three files above are built into the `pno` binary (`include_str!`). On each run, `pno a2p`:

1. Writes them to `~/.cache/audio-to-pno/pno/`, if they changed.
2. Runs `setup_env.py` if the venv `~/.cache/audio-to-pno/venv` is missing, or if `setup_env.py` or `requirements.txt` changed since the last setup. The stamp file `setup.txt` holds the text of both. The Python for the setup is `python` from the `PATH`, or `PNO_PYTHON`.
3. Runs `a2p.py` with the venv Python and the given arguments, and exits with its exit code.

The setup output goes to stderr, so the output of `a2p.py` stays clean. A new `pno` with changed scripts writes them on its first run.

### The environment

- `setup_env.py` installs a CUDA build of torch (`CUDA_BUILDS`) when `nvidia-smi` is on the `PATH`: cu130 for a driver with CUDA 13.0 or later, else cu126 for a driver with CUDA 12.6 or later and a card up to compute capability 9.0 (cu126 has no code for RTX 50 cards). Then the models of `prepare` run on the GPU. Otherwise it installs the CPU build and says so.
- It downloads the piano transcription model, the beat tracker models (`beat_this-final0.ckpt` and `md_beat_this-run1.ckpt`, CC BY-NC 4.0) and the chord model. The lead-voice model, the models of step `parts` (1.2 GB) and the models of steps `sheet` (SheetSage2-Refined, 2.7 GB in the Hugging Face cache, weights at the fixed revision `SHEET_REVISION`; CC BY-NC 4.0) and `dt` (dettato, 110 MB) download on the first `prepare`, and so do the weights of step `ms` (MuScriptor large, 5.5 GB in the Hugging Face cache, at the fixed revision `MS_REVISION`, CC BY-NC 4.0; gated: a Hugging Face login and the accepted license, see setup.md). The packages of `beats` (`md-beat-this`), `sheet`, `dt` and `ms` are pinned to GitHub commit archives in `requirements.txt`. `a2p.py` fetches the two models that are not in the list of audio-separator itself (`fetch`, from Hugging Face at a fixed commit) into `~/.cache/audio-to-pno/separator`, and joins the four Mega 53 files into one model file (`mega53_heads.ckpt`). Each file that `setup_env.py` (`MODELS`) or `fetch` (`FETCH_SHA256`) downloads must have its SHA-256; a file with another one is deleted, and the setup or the step stops. The libraries fetch the other weights themselves (audio-separator, demucs, SheetSage2-Refined, dettato, MuScriptor).
- About 1.3 GB, or 3.8 GB with CUDA. ffmpeg must be installed.

## The work folder

`-w <folder>` (default `a2p-work`) holds the files of one song. Each command reads and writes there.

| File | Written by | Content |
|---|---|---|
| `src.wav` | `prepare` | The recording, converted by ffmpeg, and resampled to A440 when it is `TUNE_FIX_CENTS` (10) cents or more off: pitch and tempo move together |
| `tuning.json` | `prepare` | `cents`: the tuning of the recording from A440 (`tuning` on the mix); `moved`: `src.wav` was resampled to A440 |
| `drums.wav`, `other4.wav`, `vocals.wav` | step `stems` | demucs stems (`other4.wav` is the demucs `other`; `grid` reads it) |
| `bass.wav` | step `stems` | the bass stem of BS-RoFormer SW (bass share .707 to .722 on 24 RWC songs, .567 to .631 on 164 MulTTiPop clips, against the demucs bass) |
| `backing.wav` | step `stems` | SW `bass + guitar + piano + other`: the input of the note models (`tk`, `pt`, `bp`, `dt`) |
| `backing4.wav` | step `stems` | demucs `bass + other`: the input of the chord model (`step chords`) |
| `beats.json`, `beats_md.json` | step `beats` | `beat_this` and `md_beat_this` beats and downbeats; `tracked_beats()` takes the 2-of-3 consensus with `sheet.json` when all three exist, else `beats.json` |
| `sheet.json`, `chords_ss.npy` | step `sheet` | SheetSage2-Refined in one MERT-v2 pass on `src.wav`: melody notes (`track` 0 sung, 1 played), beats, downbeats, bars with meters, sections, keys (start, end, key with one of 9 modes), and 25 Hz triad probabilities (`chords_ss.npy`, from `chord-detail-c3`) |
| `dt.json` | step `dt` | dettato notes of `backing.wav`, without its drum track |
| `dt_guitar.json`, `dt_strings.json`, `dt_brass.json`, `dt_woodwinds.json`, `dt_synth.json`, `dt_piano.json`, `dt_bass.json` | step `dt` | dettato notes of the stems of `DT_STEMS` plus `piano` and `bass`, where the stem is above -40 dB (`dt_guitar.json` and `dt_synth.json` keep notes of velocity `DT_MIN_V` 60 or more). In `mix`, `--stem` and `check`, `DT_STEMS` replace `bp_<stem>.json` while `dt_piano.json` joins `tk_piano.json` (`P` stays strictly from `tk_piano.json`). `dt_bass.json` feeds `save_bass` when `ms.json` is absent. `step parts` and `prepare` remove stale files |
| `ms.json` | step `ms` | MuScriptor large notes of `src.wav` with the fixed instrument list `MS_INSTRUMENTS`, a list of `{on, off, p, inst}`. Not made for solo piano (`solo_piano`: `piano.wav` RMS `>= SOLO_PIANO_RMS` 0.90 and max other stem `< SOLO_OTHER_RMS` 0.20, falling back to `solo_share`/`SOLO_MIN_NOTES` without stem wavs). The merge leaves out the instruments of `MS_OFF` (drums, voice, bass). The bass line (`bass.json`) reads its electric_bass notes |
| `drums.json` | step `drumparts` | Onset times of kick, snare and hi-hat from `dettato-drums` DrumNet (`drums.wav` for kick/snare, mean of `drums.wav` and `src.wav` for hi-hat), gated where `drums.wav` plays. Onset F (50 ms) on 24 RWC dev / sealed songs: kick .915 / .897, snare .790 / .727, hi-hat .783 / .807 |
| `lead.wav` | step `lead` | The lead voice without backing vocals (karaoke model) |
| `tk.json`, `pt.json`, `bp.json` | steps `tk`, `pt`, `bp` | Notes of Transkun, piano_transcription_inference and basic-pitch |
| `bp_bass.json` | step `bass` | basic-pitch notes of the bass stem |
| `bass.json` | steps `bass`, `ms`, `dt` | The bass line, one note at a time. With `ms.json`: the MuScriptor bass notes where the bass stem sounds, and the basic-pitch line where MuScriptor has no note (`fused_bass`); without `ms.json`, `dt_bass.json` leads with `bp_bass` octave snap and fill; else the basic-pitch line. Each of the three steps writes it again |
| `chords.npy` | step `chords` | BTC chord probabilities for each frame: the weighted mean of the passes at the window starts of `CHORD_OFFSETS` and the semitones of `CHORD_SHIFTS`. When `chords_ss.npy` is present, `chord_frames()` takes their normalized geometric mean |
| `guitar.wav`, `piano.wav`, `other.wav` | step `stems` | Guitar, piano and other stems of a 6-stem model (BS-RoFormer SW). In a folder from before, `step parts` first renames the demucs `other.wav` to `other4.wav` and makes them |
| `strings.wav` | step `parts` | The bowed strings stem of `src.wav` (gilliaan bowed strings v2) |
| `brass.wav`, `woodwinds.wav`, `organ.wav`, `synth.wav` | step `parts` | Four heads of Mega 53 in one pass on `src.wav` |
| `tk_piano.json`, `bp_<stem>.json` | step `parts` | Transkun notes of `piano.wav` and basic-pitch notes of `guitar.wav` and the five layer stems, where the stem is above -40 dB |
| `grid.json` | `grid --set` or `grid --constant` | The bar grid that all later commands read: beats in a bar, quarters in a beat, the beat times, and `bars` (`{"57": 2}`) for the bars of another length, if there are any |
| `tune.json` | `tune` | Draft melody: the notes without `?`, and in bars where `sheet.json` has sung notes, those notes instead |
| `sections.json` | `grid --set` or `grid --constant` | Draft `sections` for `song.json` from `sheet.json`, if it has sections |
| `prepare.log` | `prepare` | The output of the steps |
| `score.wav` | `compare` | The score, played by MuseScore through `pno export` |
| `compare.txt`, `check.txt`, `song.txt` | `compare`, `check`, `song` | All rows of their lists |
| `cqt.npy`, `cqt_<stem>.npy`, `f0_lead.npy` | first use | Caches; `prepare` deletes them |

## Commands

| Command | What it does |
|---|---|
| `prepare AUDIO` | Converts the audio (resampled to A440 when it is 10 cents or more off: at ±40 cents Transkun and pt lost 90% of their notes), then runs the steps: `stems`, `beats` and `sheet` first, then `tk`, `pt`, `bp`, `bass`, `lead`, `chords`, `parts`, `dt` and `drumparts`, then `ms` alone (MuScriptor needs 11.6 GB of GPU memory, and it reads `tk`, `pt` and `bp` to skip solo piano). In each group the light steps run at the same time, and the heavy steps (`HEAVY_STEPS`: `stems`, `sheet`, `lead`, `parts`, `dt`, `drumparts`, `ms`; 2.2 to 6.4 GB of RAM each) run one at a time beside them: all side by side, they filled 32 GB of RAM. Each failed step is reported at the end. First it deletes the caches and the files of the optional steps (`sheet.json`, `dt.json`, `dt_<stem>.json`, `drums.json`, `ms.json`), so that a failed step leaves no file of an older recording. A failed `sheet`, `dt`, `drumparts` or `ms` (`OPTIONAL_STEPS`) only takes away their notes, marks and lines; another failed step makes `prepare` exit with an error and skips `ms`, and a failed `stems` also skips the second group. Without `ms`, on a 207 s song (RTX 5070) it takes 254 s and uses at most 6.5 GB of RAM (15.3 GB committed). Each step is a separate process with its own numba cache. At the end it prints when each stem plays, the fade-out and the tuning. |
| `step NAME` | Runs one step again, for example for a folder made before that step existed |
| `grid` | Fits a bar grid to the tracked beats and the note onsets, and compares it with a constant grid. It prints the bars of the sheet-music model against the grid, and `--set`/`--constant` also write `sections.json`. It finds bars of another length where the tracked downbeats move to another beat (`phase_path`, `odd_bars`), and places each with the chord changes. `--set FIELD=VALUE` corrects and saves it (`bar=N:beats` gives the bars of another length). With a drum stem it also fits a constant grid to the drum hits (`--constant` saves it when it fits better), counts kick and snare hits on each beat of the bar, and prints the drift of each grid. |
| `roll [BARS]` | Each bar: the chord, the bass note and the model notes, merged across the readers (`combined`, `view_notes`). Letters show which readers have a note (`READERS`: `t`, `p`, `b`, `m` MuScriptor, `s` the stem readers, `d` dettato); `?` marks a note that dettato does not have, an uppercase `P` one that Transkun has in the piano stem (`LABEL_LOWEST`). `--beats` adds the chord of each beat. `--stem piano`, `guitar`, `strings`, `brass`, `woodwinds`, `organ` or `synth` shows all notes of one stem instead. `--split` sets the lowest pitch of the high notes (default B3). |
| `raw [BARS]` | The model notes with exact positions and velocities, not merged; `--stem` as in `roll`. `--lo`, `--hi` (default A0 to C8) and `--min-velocity` (default 40) filter them |
| `bass [BARS]` | The bass line of the bass stem, in the format of `tune`; `--octave N` prints it N octaves higher |
| `tune [BARS]` | The sung tune of `lead.wav`, with marks for scoops, late onsets, notes between two semitones, doubtful notes and notes that the sheet-music model has (`s`), plus parallel phrases and the `sheet`/`played` notes of the sheet-music model that the line does not have. `--contour` and `--fine` show the sung pitch inside each slot. |
| `peek BARS PITCHES` | The loudness of given pitches through time, in the mix or in one stem (`--stem`): one character for each slot, or for each 1/8 beat with `--fine` |
| `drums [BARS]` | The slots of the kick, snare and hi-hat hits of `drums.json` in each bar |
| `levels [BARS]` | The level of each stem and of the mix in each bar; without bars, first when each stem plays, the fade-out and the tuning |
| `section BARS` | One view of the bars: the levels of the stems above `STEM_GATE_DB` in them, the `roll` lines (`--view`, `--split`), and under each bar the tune, the bass line, the drums and the `roll --stem` notes of each stem that plays (`--no-stems` leaves those out) |
| `song SONG` | Checks `song.json` against the recording before a score exists: entries, chords (chord symbols or pitch names at `bar` or `bar:beat`, each held until the next entry; `chord_pcs`), sung pitch, instrument lines (`played`), weak notes. `--init` writes a draft from `tune.json`, `sections.json` and the chord changes of the chord model, and names the bars whose chord has `?` (`--force` writes over a file) |
| `octave SONG RANGES N` | Moves the melody of `song.json` in the ranges by N octaves and records it in `octaves`, so that `compare` and `song` test the sung pitch |
| `cells DRAFT` | Prints a draft as pno: lines `BAR LANE slot:pitch/sixteenths ...` become bar cells of the grid, other lines stay |
| `compare SCORE` | Exports the score with `pno` and compares it with the recording: harmony, notes, melody |
| `check SCORE` | Piano-idiom checks of a score: findings with counts (melody balance, crossed hands) and information without counts (dead spots, the section lines) |

## How `a2p.py` is organized

The file has one section for each area, marked with `# ----` lines:

| Section | Main functions |
|---|---|
| (top) | Constants with the reason for each value, `Grid` (the bar grid of a song: all bar positions come from its `odd` bars) and `saved_grid`, `combined`, `same_letter`, `view_notes` and `viewed` (model notes), `in_ranges` and `octaves_from_sung` (ranges of `song.json`) |
| (top, after the constants) | `levels` (stem levels in dB), `stem_onsets` (spectral-flux onsets with kick and snare bands) |
| prepare | `run_stems`, `run_beat_tracker`, `run_lead`, `run_transkun`, `run_pt`, `run_basic_pitch`, `run_bass`, `save_bass` (`bp_bass_line`, `one_at_a_time`, `fused_bass`, `save_bass_again`), `run_parts` (`separate`, `fetch`, `strings_config`, `mega_model`), `audible_notes`, `run_chords` (`chord_logits`; `btc_logits` is the BTC forward pass), `run_drumparts`, `run_sheet`, `run_dettato`, `run_muscriptor`, `cmd_prepare`, `to_a440`, `stem_report`, `tuning` |
| sung tune | `vocal_f0` (pYIN on `lead.wav`), `semitone_path` (Viterbi), `sung_notes` (syllable cuts, scoop joins, loud starts, soft notes), `octave_errors`, `on_grid`, `parallel_bars`, `contour`, `fine_rows`, `cmd_tune` |
| bass line | `bass_line`, `drum_bars`, `cmd_drums`, `cmd_bass` |
| grid | `repair`, `cover`, `snap`, `phase_path`, `bar_phase`, `line_evidence`, `odd_bars`, `fuse_beats`, `tracked_beats`, `tracked_grid`, `drum_fit`, `drift`, `backbeat`, `chord_change`, `cmd_grid` |
| evidence | `merged`, `bar_bass`, `chord_choices`, `chord`, `beat_chords`, `bar_chord`, `roll_notes` and `bar_heads` (the lines of `roll`), `cmd_roll`, `cmd_levels`, `cmd_section`, `cmd_raw`, `cmd_peek` |
| compare | `pno` (runs `PNO_EXE`, which `pno a2p` sets to itself, else `pno` on the `PATH`), `inspect` (the JSON of `pno inspect`), `score_notes` (the notes of the MuseScore audio and its seconds at each beat, with each tempo mark and fermata), `tune_level`, `cmd_compare` |
| song | `chord_pcs`, `init_song`, `cmd_song`, `cmd_octave` |
| cells | `cmd_cells`, `slot_cells` |
| check | `onsets` (the rows of `pno sound --velocity` from `pno inspect`; a beat is `quarters_per_beat` quarter notes of the grid), `lh_pattern`, `is_variant` (the left-hand bars), `section_lines`, `cmd_check`, `print_findings` |
| command line | `main`: one subcommand for each `cmd_` function |

The constants are tuned values. Each has a comment with the reason or the test that chose it. Change one only with a new measurement.

## Models

| Model | Use | License |
|---|---|---|
| demucs htdemucs | Stems | MIT code |
| beat_this | Beats and downbeats | MIT |
| Transkun | Piano notes | MIT |
| piano_transcription_inference | Piano notes | MIT |
| basic-pitch | Notes of any instrument, and the bass line | Apache 2.0 |
| BS-RoFormer karaoke (frazer-becruily), through audio-separator | The lead voice | No stated license |
| BTC | Chords | MIT |
| BS-RoFormer SW (jarredou), through audio-separator | Guitar, piano and other stems | No stated license |
| BS-RoFormer bowed strings v2 (model by gilliaan, huggingface.co/gilliaan/Stem-Separation-Models), through audio-separator | Strings stem | CC BY-NC-SA 4.0: non-commercial use only, with attribution to gilliaan |
| BS-RoFormer Mega 53 (ZFTurbo, MVSep; one head a file in huggingface.co/noblebarkrr/BS-Roformer-MVSep-Mega-53-stems), through audio-separator | Brass, woodwinds, organ and synth stems | No stated license (the MSST code is MIT) |
| SheetSage2-Refined (anime-song) | Sung melody, bars and sections (`step sheet`) | MIT code; weights CC BY-NC 4.0 |
| dettato | Notes of `backing.wav` (`step dt`); kick, snare and hi-hat hits (`dettato-drums`, `step drumparts`) | Apache 2.0 |
| MuScriptor large (Mirelo and Kyutai) | Notes of each instrument of `src.wav` (`step ms`) | MIT code; weights CC BY-NC 4.0 with conditions of use, gated on Hugging Face |
| librosa pYIN | The pitch of the voice | ISC |

No model weights are in the repo. They download at setup or on first use.

## Accuracy and tests

The trust levels that the agent needs are in `SKILL.md`. `docs/a2p-scores.md` is the scoreboard: each metric with its value today and its history.

### Where the trust levels of SKILL.md come from

SKILL.md gives each trust level as the agent needs it. These are the test details that it leaves out.

- **Which grid:** in 40 test songs (36 MulTTiPop clips, 4 RWC songs) where only single bars were far from the constant grid, the tracked grid was nearer the annotated beats in 5 and the constant grid in 2, the same in the rest (mean offset 14 ms against 17 ms).
- **Drum fit:** on a test song it matched a hand-made grid (beat within 0.1 ms, phase within 3 ms), where the constant grid was 57 ms late at the start and 42 ms early at the end. In 39 songs with drums `--constant` chose it in 16, and against the annotated beats of 22 RWC songs the saved grid was never farther than the constant grid (up to 23 ms nearer). `grid` was tuned on the `other4` stem.
- **Backbeat:** the verdict `2 and 4` was right in all 20 songs with known bars where it came (19 RWC songs and the test song), and agreed with the tracked downbeats in 12 other band songs. `1 and 3` came once, against 98% of the tracked downbeats, in a song with swing. The kick was stronger on beat 3 than on beat 1 in 6 of 22 RWC songs.
- **Chord change:** on 24 RWC songs with known bars, beat 1 led in 23 (in the other, beat 4 had 1.07 times beat 1). With the bars two beats off, the line named the right beat in all 24 and in the test song.
- **Sheet-model bars:** in 18 rendered clips its bar lines were on the true bar lines more often than those of the tracker (downbeat F .79 against .61), and it gave the 6/8 bar in all 4 rendered 6/8 clips, the tracker in none. In one 4/4 song it added 3/4 bars, and in 2 of 8 rendered 4/4 clips its bar was two times too short or too long.
- **Slash chords (`A/B`):** 62 such bars of 24 RWC songs; the bass of the annotated chord was that note in 84%, and the root was right in 89% where the bass is a chord tone.
- **The `mix` view:** the rule (two of `m`, `s`, `d`, or both `t` and `p`), the one-to-one merge with the onset lags `LAG_S`, the merge of each letter first (`same_letter`) and the latest end of a group were chosen on 52 RWC songs (train) and tested on the 24 RWC songs of SKILL.md (dev), against the MIDI notes of all instruments but the drums, the bass and the backing vocals, with unisons as one note (one note per pitch within 50 ms). The numbers are from the truth fixed on 2026-11-26: a backing-vocal track is found by whole words of its name, so tracks such as CHORD, HARPSICHORD, Harmonica and Vibraphone are now accompaniment (dev 95868 to 96404 notes). Shown notes from E2 (pitch 40), one to one within 0.1 s: dev 77236 shown, .657 true, .526 of the accompaniment found, beat pitch-class F .876; the view before: .605, .264, .638. Train: .672, .498, .863. Without one reader (dev), the rule alone: no `ms.json` .727, .419, .847; no `dt.json` .712, .354, .822; no stem readers .709, .413, .857; the rule before on the same notes .59 to .60, .29, .80. Where a letter of `m`, `s` and `d` has no file, `viewed` shows the notes of the rule or of the rule before (dev: no `ms.json` .618, .457, .864; no `dt.json` .599, .409, .852; no stem readers .611, .454, .872; neither `ms.json` nor `dt.json` .600, .280, .790, where the rule alone gives .811, .138, .48): its true share is .02 higher than that of the rule before on the same notes without `ms.json` (dev .618 against .597, train .618 against .603) and within .01 in the other cases (dev .599 against .595, .611 against .601, .600 against .600), and it finds the most notes (train without `ms.json`, `dt.json`, both: .618, .444; .604, .398; .605, .280). Which letters have a file decides, not which have notes. Train gave the same order. Length (dev, the shown notes against the matched MIDI notes): the latest end of the group is within one sixteenth in .496 (median error 1.01 sixteenths, median 0.72 too long); the first of t, b, p, m, s, d gives .509 (0.97, 0.33 too short). `merged` takes only a one-letter `t`, `p` or `b` note as a re-onset, and not a shown one of a hidden note (that showed the hidden note with its letters): with any one-letter note, .439 of the `roll` lengths of the shown notes were within one sixteenth on train (against .495; dev .421 against .488), and 14% of the notes had `x3` or more (1.4%). These values are from the choice of the rule on 2026-11-26. The SW backing and the dettato stem readers of 2026-11-28 raised them: today dev .687 true, .545 found, beat pitch-class F .884; without `ms.json` .634 and .522, without `dt.json` .622 and .468, without both .610 and .319 (`docs/a2p-scores.md`).
- **The `P` label:** a note that the `mix` view shows gets `P` (also in `--view all`) when its stem-reader note is from `tk_piano`. The variants (alone; also `d`; also a MuScriptor piano; one of the two; both) and the gate were fixed before scoring, chosen on the 52 train songs and tested on the 24 dev songs, with the truth and the one-to-one match of the `mix` view; a `P` note is right when a piano track is in the unison group of its MIDI note. Alone, train: 43648 `P` notes, .922 right, .050 false, .028 of another family; .838 of the shown piano notes have `P`; of 40 songs with a piano and 50 or more `P` notes, median .963 and 10th percentile .771; in 9 songs without a piano no shown note had `P`. Dev: 19399, .825, .089, .086; .859; 17 songs, .935 and .573; 7 songs without a piano: .020 of the shown notes, .085 at most. The other variants were right more often by .01 to .07 and labelled .84 or .40 of the shown piano notes (dev). `P` notes that the `mix` view hides: .394 right (dev .232), so only a shown note keeps the label (`view_notes`). Below E2: .903 (dev .734 of 576 notes; 1 in 4 false, nearly all of them a note of a bass track), so no `P` there (`LABEL_LOWEST`). Without `ms.json`, `dt.json`, both: .925, .926, .937 (dev .828, .833, .844). No guitar label: a `bp_guitar` note alone .528 right (dev .523), also `d` .561, also a MuScriptor guitar .585, both .642 (dev .627, .283 false; per-song median .656 and .675). Of the shown notes with a `tk_piano` or `bp_guitar` note, 7% have both (dev 8%): piano and guitar in unison in 67% (dev 49%), piano only 26% (32%), guitar only 5% (10%).
- **`?` in `roll`:** in the `mix` view of the 24 dev songs, 4 in 10 of these notes were true (7 in 10 of the others). Before MuScriptor, on a real song, 1 in 5 of these notes was in the score of an agent, and 1 in 2 of the other shown notes.
- **Solo piano** (`solo_piano`, the stem check of step `ms`): 19 of 19 solo piano tests called solo piano; no band clip of 162 MulTTiPop band clips (its 2 real solo piano clips were called solo) and none of 100 RWC songs (train, dev and sealed).
- **Bass line** (RWC dev, pitch-class F of the line): with `ms.json` .836 in the exact slot, .851 within one slot; without it (`dt_bass` leads) .841, sealed .825. The bar bass field is right in .970. The "7 of 10 within one sixteenth" of SKILL.md is the basic-pitch line alone, without `ms.json` and `dt.json`.
- **Drums** (`dettato-drums` in step `drumparts`): onset F of kick, snare and hi-hat .915, .790, .783 on RWC dev, .897, .727, .807 sealed.
- **`--beats`:** 24 RWC songs; the root of the first chord was right on 88% of the beats, and where a second chord came, one of the two was right in 86%.
- **Stems with `--stem`:** piano and guitar on 12 RWC pop songs (the piano stem was .16 in one song, and gave 0 to 15 notes in a song without a piano). The layer stems on 24 RWC songs: strings 11 songs, brass 5, woodwinds 3, organ 10, synth 15; without the -40 dB gate, F was .10 to .39. The string notes of `strings` were a little better than those of `other` (F .22 against .18, both without the gate).
- **`bass`, `tune` marks, `=` bars, short notes, `song` and MELODY:** 24 pop songs with known notes. The `s` mark: 4 songs. The `sheet` line: 3 songs, and an orchestral song where `tune` found only a third of the sung notes (7 of 10 true there, 1 in 3 in the wrong octave). The `played` line: 3 songs. `inst` rhythm: one song.
- **`tune.json`:** 79 MIR-ST500 songs (note F .84 against .73 with only the `s` notes in the sheet bars).
- **Sections draft:** 7 songs; 93% of the section starts within 2 s, 81% of its starts true.
- **Section keys** (`section_keys`: in each draft section the key signature of the key head with the most seconds, and of it the major or relative minor key with more seconds; the modes as the major or minor key of their tonic, phrygian dominant as the harmonic minor a fifth below): key signature right in .899 of 89 sections of 82 MulTTiPop clips, .907 of 129 sections of 13 RWC dev songs and .820 of 217 sections of 24 RWC train songs (the songs whose MIDI key is not C major, the MIDI default); the Albrecht profile on the chords and the tune: .843, .736, .636. Keys of RWC, HookTheory and Lakh can be in the training of the model. Exact key: .831, .907, .714. Key signature on the 24 sealed RWC songs: .824. Of 56 RWC dev and train sections whose key signature differs from the song key, the annotated chord tones fit the section key better in 55 (indirect). Two MIDI files with key changes: RWC_P053 (C, Ab, C, Ab) .972 of the seconds right, each change found within 3.1 s; Slakh Track02051 (C, D, C, D) all changes found. Step `sheet` on a 207 s song: +6.5 s; peak working set 5.9 -> 6.6 GB (sampled; `prepare` not measured again).
- **Pitch names** (`spelled`, `bar_keys`): each pitch and chord root of a bar is named in the section key of the bar (a bar outside the draft sections takes the key of the nearest one; sharps without keys in `sheet.json`, and in lines with no bar: `pitch classes`, the sung range of `tune`, the `roll` header): the notes of the key signature as it has them, the raised 6th and 7th of a minor key on the sharp side, the other notes on the line of fifths from 4 flats to 7 sharps from the key with one sign at most (C: C# Eb F# Ab Bb). Only the name changes, never the pitch. `octave` keeps the spelling of the song file, and `compare`, `song` and `check` print its melody notes as written.
- **`octave`:** on the test song MELODY marked 54 notes weak without the record and 23 with it, the same as with a copy of the file in the sung octave.
- **`song`:** on one test song, marking the riff and solo bars as `played` changed 78 findings of the two voice tests to 3 of them and 7 of the `played` test; it found the same notes as a hand check.
- **`inner`:** on the test song it removed 30 and 46 intended findings of two arrangements and changed no other finding.
- **`cells`:** on the 42 bars of a test arrangement it gave the same score as the generator of the agent.
- **`prepare`:** 254 s for a 207 s song on an RTX 5070, with at most 6.5 GB of RAM; on a CPU the lead-voice model and the stem models take most of the time (not measured on a full run). Downloads: setup 172 MB, 81 MB and 12 MB; the first `prepare` 204 MB (lead voice), 1.2 GB (step `parts`), 2.7 GB (step `sheet`), 110 MB (step `dt`) and 5.5 GB (step `ms`). Step `ms` alone on an RTX 5070 (12 GB): 964 s for a 207 s song and 706 s for a 257 s song, at most 11.6 GB of GPU memory with the desktop (it reads `src.wav` in 5 s chunks with float16 autocast).

The guitar and piano stems were chosen on 12 RWC pop songs, against the MIDI track of each instrument (note F1, onsets within 0.1 s). Piano: Transkun on `piano.wav` .81, basic-pitch on it .66, Transkun on `backing.wav` .55, basic-pitch on the demucs `other` stem .39, htdemucs_6s .40. Guitar: basic-pitch on `guitar.wav` .39, on `other` .34, htdemucs_6s .34. Where the instrument did not play, the stems were usually below -60 dB. Since 2026-11-28 dettato also reads the piano stem beside Transkun (`dt_piano`; piano family F on dev .801 against .765 for Transkun alone, `P` stays from Transkun) and the guitar stem in place of basic-pitch (velocity 60 or more, F .436). The step adds 27 s to `prepare` of a 4-minute song on an RTX 5070 (86 s to 113 s); alone it takes 35 s to split, 2.4 GB of GPU memory and 3 GB of RAM.

The layer stems were chosen on 24 RWC songs against the MIDI notes of each instrument family (basic-pitch notes without the -40 dB gate, note F1; activity = share of the seconds above -40 dB where the family plays / does not play). The `other` stem of SW was better than the demucs `other` for each family: strings F .18 (demucs .08), brass .16 (.08), woodwinds .20 (.06), synth .28 (.16); not playing .57 to .86 (.96 to .98). `strings` (gilliaan bowed strings v2 on `src.wav`): F .22, activity .84 / .22 (11 songs). It misses quiet string parts, and it failed on 2 of the 11 songs (F .03 or less: on one the stem was silent, on the other it kept other instruments). The xlance second stage on the SW `other` gave F .21, activity .98 / .57, because it keeps most of `other`. Mega 53: brass .21, .95 / .06 (5 songs); woodwinds .39, .86 / .05 (3 songs); organ .10, .94 / .18 (10 songs); synth .25, .86 / .09 (15 songs). With the gate of `step parts`, basic-pitch gave strings .27 (xlance .23), brass .55, woodwinds .66, organ .14, synth .30. Since 2026-11-28 dettato reads the strings, brass, woodwinds and synth stems where step `dt` ran (synth velocity 60 or more), and `--stem` shows its notes: strings .329, brass .601, woodwinds .580, synth .428 (dev 24); organ stays basic-pitch (.130). Brass rests on 5 songs and woodwinds on 3. Mega 53 strings (.08) and the UVR wind model (no flute) were worse. The four Mega 53 heads share one backbone: one pass gives the same stems as four single passes (equal samples) in 34 s instead of 4 x 31 s. Rescored after the integration, all values were the same within .003. On `prepare` of a 4-minute song the layers add 100 s (110 s to 211 s); the peak GPU memory (8.4 GB above the desktop, from the steps that run at the same time) and the lowest free RAM (7 GB of 32 GB) did not change. The full test record (RWC Popular Music, Vocadito, rendered ensembles, one piano and voice song) is kept outside the repo, because some of its data has a non-commercial license. Do not add RWC data or copyrighted arrangements to the repo.
