# a2p scoreboard

The metrics of audio-to-pno (a2p): the value today, then the history of each change. Aggregates only. The full record (per-song rows, conditions, scripts) is `pno-corpus/a2p-eval/RESULTS.md`, outside this repo, because some test data has a non-commercial license. Update this file when a study ships or rejects a change.

Last update: 2026-11-27.

## Test sets

| Set | Size | Truth |
|---|---|---|
| RWC Popular Music, dev | 24 songs | aligned MIDI of all tracks, chords, beats |
| RWC, train | 52 songs | as dev |
| RWC, sealed | 24 songs | as dev; ship gates only, each gate run once; never tune on it |
| MIR-ST500 test | 79 songs | sung melody |
| MulTTiPop dev | 164 clips | melody, chords, beats, keys |
| Vocadito | 40 solo singing clips | notes |
| Rendered clips | 9 piano, 18 ensemble | notes, beats |
| Agent A/B | 4 songs (2 RWC dev, 2 MIR-ST500 test) | as their sets |

Read with care:
- RWC is an upper bound for beats, melody and keys: the models can have seen it. MIR-ST500 is the clean melody test.
- Accompaniment numbers use the truth of 2026-11-26 (backing-vocal tracks found by whole words of the track name). Sealed numbers use the truth before it.
- Agent bass numbers before 2026-11-27 ignore the sustain pedal.

## Today

### Tuning

| Metric | Set | Value |
|---|---|---|
| Change of mix found at +40 / -40 cents | 4 RWC dev songs, shifted | -.003 / -.009 |
| Change of chord root at +40 / -40 cents | same | -.003 / -.001 |

### Stems

| Metric | Set | Value |
|---|---|---|
| Piano note F (Transkun on the SW piano stem) | 12 RWC songs | .81 |
| Guitar note F (basic-pitch on the SW guitar stem) | 12 RWC songs | .39 |
| Layer note F, gated: strings / brass / woodwinds / organ / synth | 24 RWC songs | .27 / .55 / .66 / .14 / .30 |
| Drum hit onset F: kick / snare / hi-hat | RWC held out | .879 / .720 / .747 |

Brass rests on 5 songs and woodwinds on 3.

### Beats, grid, bars, sections

| Metric | Set | Value |
|---|---|---|
| Beat F / downbeat F | RWC 24 | .995 / .966 |
| Downbeat F of the sheet model | 18 rendered ensembles | .786 |
| Grid fields correct the grid | 40 rendered clips | 33 |
| Odd bar found exactly / within one bar line | 238 edits | 59% / 83% |
| False odd bars | 93 regular RWC songs | 0 |
| Section starts within 2 s / starts true | 7 songs | 93% / 81% |

### Key

| Metric | Set | Value |
|---|---|---|
| Key signature right, per section | MulTTiPop / RWC dev / train / sealed | .899 / .907 / .820 / .824 |
| Exact key | MulTTiPop / RWC dev / train | .831 / .907 / .714 |

### Chords

| Metric | Set | Value |
|---|---|---|
| Root / majmin | RWC 24 | .857 / .856 |
| Root | renders with voice / solo piano | .938 / .945 |
| Root / majmin / sevenths, draft | RWC dev | .860 / .859 / .594 |
| Root / majmin, draft | MulTTiPop dev | .709 / .660 |

### Bass

| Metric | Set | Value |
|---|---|---|
| Line pitch-class F, exact slot | RWC held out | .712 |
| Bar bass field right | RWC dev | .937 |
| Bass share, draft | RWC dev / MulTTiPop dev | .722 / .631 |

### Sung tune and melody

| Metric | Set | Value |
|---|---|---|
| `tune` exact F / near F | RWC 24 | .69 / .71 |
| `tune` F | Vocadito | .535 |
| Draft melody F (mel100) | MIR-ST500 / RWC / MulTTiPop (pitch class) | .842 / .936 / .655 |
| Note length within one sixteenth | RWC / MIR-ST500 | .856 / .881 |
| "Sings another pitch" flags: correct note / semitone off / tone off | RWC | .059 / .717 / .928 |

### Accompaniment notes (`mix` view, rule R)

Shown notes from E2, one to one within 0.1 s. True = share of shown notes that are right. Found = share of the truth that is shown. Beat pc = pitch-class F per beat.

| Set | Shown | True | Found | Beat pc |
|---|---|---|---|---|
| dev | 77236 | .657 | .526 | .876 |
| train | 144874 | .672 | .498 | .863 |
| sealed | 72290 | .715 | .470 | .849 |

A reader missing (dev; true / found / beat pc):

| Missing | Value |
|---|---|
| `ms.json` | .618 / .457 / .864 |
| `dt.json` | .599 / .409 / .852 |
| stem readers | .611 / .454 / .872 |
| `ms.json` and `dt.json` | .600 / .280 / .790 |

### Labels

| Metric | Set | Value |
|---|---|---|
| `P` precision / piano notes with `P` | train / dev | .922 / .838, .825 / .859 |
| `P` share in songs without a piano | dev | .020 |
| `?` notes true (others) | dev | 1 in 3 (7 in 10) |

### Readers by family (note F on their stems, gated)

| Family | Value |
|---|---|
| piano | .723 |
| guitar | .330 |
| bass line | .685 |
| strings | .176 |
| woodwinds | .568 |
| brass | .448 |
| organ | .130 |
| synth | .263 |

24 RWC songs.

### Solo piano

| Metric | Set | Value |
|---|---|---|
| `--view piano`: notes found / shown notes true | solo piano tests | 99% / 98 to 100% |
| Band clips called solo piano | MulTTiPop dev 164 | 4 |
| Band recordings called solo piano | 525 folders | 0 |

### Agent (end to end)

| Metric | Set | Value |
|---|---|---|
| Melody: draft / arm A / arm B2 | A/B, 4 songs | .882 / .847 / .855 |
| Chord root: arm A / arm B2 | A/B | .877 / .865 |
| Bass with the pedal: arm A / arm B2 | A/B | about .79 / .84 |

Arm A: the rule R view. Arm B2: the view before. By ear: A better on the sparse song, B2 fuller on the band songs.

### Run time (RTX 5070, 32 GB RAM)

| Step | Value |
|---|---|
| `prepare`, 207 s song | 254 s, 6.5 GB RAM at most |
| step `ms`, 207 s song | 964 s, 11.6 GB GPU memory |

## History

Shipped changes, oldest first. Before -> after.

- **2026-11-18, lead-voice model** (karaoke frazer-becruily, gate -22 dB): `tune` exact F held out .571 -> .632.
- **2026-11-18, syllable dips and eighths above 135 BPM:** `tune` exact F .62 -> .69 (held out .631 -> .706).
- **2026-11-18, BTC chords** (half bars): RWC root / majmin .691 / .682 -> .857 / .856; renders with voice .878 -> .938; solo piano .918 -> .945.
- **2026-11-18, odd bars:** bar lines off 8394 -> 175 of 25328 (238 edits).
- **2026-11-21, melody windows in seconds:** "sings another pitch" on a correct note .084 -> .059.
- **2026-11-22, sheet notes in the draft melody:** MIR-ST500 .726 -> .842; RWC .766 -> .936; MulTTiPop .507 -> .655.
- **2026-11-23, bass onset lag** (`BASS_LAG_S`): line F held out .665 -> .699.
- **2026-11-24, SW bass stem:** line F held out .699 -> .712; bass share RWC .707 -> .722, MulTTiPop .567 -> .631.
- **2026-11-24, MuScriptor** (short instrument list): combined note F, 24 RWC, .382 -> .463.
- **2026-11-26, rule R mix view:** dev true / found / beat pc .605 / .264 / .638 -> .657 / .526 / .876; train .611 / .267 / .660 -> .672 / .498 / .863; sealed .621 / .219 / .607 -> .715 / .470 / .849.
- **2026-11-26, key per section** (key head): signature against the Albrecht profile: MulTTiPop .843 -> .899, dev .736 -> .907, train .636 -> .820, sealed .713 -> .824.
- **2026-11-26, resample to A440:** mix found at +-40 cents -.141 / -.147 -> -.003 / -.009; MulTTiPop clips 10+ cents off: bass +.064, root +.015.
- **2026-11-26, `SOLO_MIN_NOTES` 50:** band clips called solo piano 11 -> 4.
- **2026-11-27, held bass in the bar bass field:** .892 -> .937.
- **2026-11-27, beat repair:** grids with two beat levels 7 -> 4 of 677; RWC dev grids unchanged.

## Not measured

- `tune` with a pickup, swing or a compound meter; an upright bass; a real recording with drums and known bass outside RWC.
- The beat repair on 27 of 413 MIR-ST500 grids (no beat truth).
- The agent with the 2026-11-27 `arranging.md` rule.
- Grid accuracy on a clean set.

## Rejected

Do not test again without a new reason.

- **Tune:** SOME; RMVPE, FCPE, CREPE (worse than pYIN); plain vocal models (+0.5 held out); ornament runs (.688 -> .651 to .690).
- **Stems:** all SW stems for htdemucs (MulTTiPop root .709 -> .705); Mega 53 fine string and woodwind heads; AudioSep-hive; xlance; UVR wind.
- **Readers:** YourMT3+ (better only on strings, .261 against .176); MuScriptor on the voice (F .19).
- **Chords:** Tsumugi-Chords (.883 against .887); triads from the notes; sevenths in `roll` (32% false).
- **Accompaniment:** the learned note judge (+.016 found; the gate asked +.02).
- **Labels:** a guitar label (precision .642; the gate asked .78).
- **Arranging aids:** strum onsets (no gain); the `check` leap lines (deleted 2026-11-27).
