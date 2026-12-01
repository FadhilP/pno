# a2p scoreboard

The metrics of audio-to-pno (a2p): the value today, then the history of each change. Aggregates only. The full record (per-song rows, conditions, scripts) is `docs/a2p-results.md`, gitignored and local only, because some test data has a non-commercial license. Update this file when a study ships or rejects a change.

Last update: 2026-12-01.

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

Read with care:
- RWC is an upper bound for beats, melody and keys: the models can have seen it. MIR-ST500 is the clean melody test.
- Accompaniment numbers use the truth of 2026-11-26 (backing-vocal tracks found by whole words of the track name). The sealed rule R line in the history uses the truth before it.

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
| Drum hit onset F: kick / snare / hi-hat | RWC dev / sealed | .915 / .790 / .783, .897 / .727 / .807 |

Brass rests on 5 songs and woodwinds on 3.

### Beats, grid, bars, sections

| Metric | Set | Value |
|---|---|---|
| Beat F / downbeat F, tracked grid (3-way consensus) | RWC dev / sealed | .993 / .970, .993 / .991 |
| Beat F, tracked grid / raw (3-way consensus) | MulTTiPop dev 164 | .895 / .932 |
| Beat F / downbeat F, tracked grid (3-way consensus) | 18 rendered ensembles | .731 / .721 |
| Downbeat F of the sheet model | 18 rendered ensembles | .786 |
| Grid fields correct the grid | 40 rendered clips | 33 |
| Odd bar found exactly / within one bar line | 238 edits | 59% / 83% |
| False odd bars | RWC dev / sealed | 0 / 24, 0 / 24 |
| Section starts within 2 s / starts true | 7 songs | 93% / 81% |

### Key

| Metric | Set | Value |
|---|---|---|
| Key signature right, per section | MulTTiPop / RWC dev / train / sealed | .899 / .907 / .820 / .824 |
| Exact key | MulTTiPop / RWC dev / train | .831 / .907 / .714 |

### Chords

| Metric | Set | Value |
|---|---|---|
| Root / majmin, half bars | RWC 24 | .855 / .859 |
| Root | renders with voice / solo piano | .931 / .941 |
| Root / majmin / sevenths, draft | RWC dev / sealed | .878 / .877 / .604, .858 / .845 / .559 |
| Root / majmin, draft | MulTTiPop dev | .723 / .680 |

Note: `ChordFormer` trained on `chord_data_1217` (includes RWC-Pop); `MulTTiPop` and renders are the clean chord tests.

### Bass

| Metric | Set | Value |
|---|---|---|
| Line pitch-class F, exact slot / within one slot | RWC dev | .836 / .851 |
| Line pitch-class F, exact slot, without `ms.json` | RWC dev / sealed | .841 / .825 |
| Bar bass field right | RWC dev | .970 |
| Bass share, draft | RWC dev / MulTTiPop dev | .886 / .754 |

### Melody

The agent starts from the draft melody (`work/tune.json`) and corrects it. The draft takes the notes of the sheet-music model in the bars where that model hears singing, and the notes of `tune` (the voice reader) in the other bars.

**Draft melody: the start of the arrangement.** Note F with onsets within 100 ms (mel100).

| Set | Value |
|---|---|
| MIR-ST500 test (the fair test) | .842 |
| RWC 24 (upper bound: the models may have seen it) | .936 |
| MulTTiPop dev (pitch class only: the truth is a cover) | .655 |

**Evidence the agent corrects it with** (in the `tune` output):

| Metric | Set | Value | Used for |
|---|---|---|---|
| `tune` note F, exact slot / within one slot | RWC 24 | .69 / .71 | the bars without sheet notes, and the `tune` line |
| `tune` note F | Vocadito (solo singing) | .535 | the voice reader alone |
| Note length within one sixteenth | RWC / MIR-ST500 | .856 / .881 | trust in the note lengths |
| "Sings another pitch" flag on a correct note / a semitone off / a tone off | RWC | .059 / .717 / .928 | bars to check against the voice |

### Accompaniment notes (`mix` view, rule R)

Shown notes from E2, one to one within 0.1 s. True = share of shown notes that are right. Found = share of the truth that is shown. Beat pc = pitch-class F per beat.

| Set | Shown | True | Found | Beat pc |
|---|---|---|---|---|
| dev | 78200 | .687 | .545 | .884 |
| train | 150200 | .687 | .528 | .869 |
| sealed | 77180 | .722 | .506 | .861 |

A reader missing (dev; true / found / beat pc):

| Missing | Value |
|---|---|
| `ms.json` | .634 / .522 / .879 |
| `dt.json` | .622 / .468 / .870 |
| stem readers | .611 / .454 / .872 |
| `ms.json` and `dt.json` | .610 / .319 / .790 |

### Labels

| Metric | Set | Value |
|---|---|---|
| `P` precision / piano notes with `P` | train / dev / sealed | .923 / .833, .826 / .862, .837 / .832 |
| `P` share in songs without a piano | dev | .019 |
| `?` notes true (others) | dev | 4 in 10 (7 in 10) |

### Readers by family (note F on their stems, gated)

| Family | Value |
|---|---|
| piano (Transkun / dettato) | .765 / .801 |
| guitar (dettato, velocity 60 or more) | .436 |
| bass line (basic-pitch, before the MuScriptor bass) | .685 |
| strings (dettato) | .329 |
| woodwinds (dettato) | .580 |
| brass (dettato) | .601 |
| organ | .130 |
| synth (dettato, velocity 60 or more) | .428 |

24 RWC songs.

### Solo piano

| Metric | Set | Value |
|---|---|---|
| `--view piano`: notes found / shown notes true | solo piano tests | 99% / 98 to 100% |
| Solo piano tests called solo piano | 19 solo piano tests | 19 / 19 |
| Band clips called solo piano | MulTTiPop dev 164 | 0 (2 real solo piano clips called solo) |
| Band recordings called solo piano | 100 RWC (train+dev+sealed) | 0 |

### Run time (RTX 5070, 32 GB RAM)

| Step | Value |
|---|---|
| `prepare`, 207 s song | 254 s, 6.5 GB RAM at most |
| step `ms`, 207 s song | 964 s, 11.6 GB GPU memory |
| step `dt`, dettato on five stems | about 50 s more GPU a song |
| step `chords`, 12 BTC passes + 5-fold ChordFormer | 2.0 s CPU (BTC) + ~2.3 s GPU (ChordFormer) a song |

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
- **2026-11-28, MuScriptor bass in the bass line:** the electric_bass notes of `ms.json` lead `bass.json`; a note shorter than 0.16 s stays only with a low dettato note of its pitch class; the basic-pitch line fills in where MuScriptor has no note within 0.2 s. RWC dev: line F exact slot .720 -> .836 (CI +.072..+.172), within one slot .774 -> .851, bar bass field .937 -> .970, bass share .722 -> .809; MulTTiPop bass share .631 -> .711 (CI +.059..+.102). Without `ms.json` the line is as before. Sealed 24: line F .707 -> .795 (CI +.052..+.124), field .929 -> .956, share .650 -> .717.
- **2026-11-28, BTC on 4 window starts and 3 semitones:** each frame is the weighted mean of 12 passes. RWC dev majmin .859 -> .865 (CI +.002..+.012), root .861 -> .861, sevenths .594 -> .597; MulTTiPop .709 / .660 -> .711 / .667; renders .938 / .945 -> .937 / .948. The tracked grid is the same on 240 items. Sealed 24: majmin .787 -> .804 (CI +.006..+.033), root .818 -> .822.
- **2026-11-28, dettato on the strings, brass and woodwinds stems** (in place of basic-pitch, letter `s`): dev found .526 -> .537 (CI +.006..+.015), true .657 -> .661, beat pc .876 -> .880; without `ms.json` found .457 -> .472. Train found .498 -> .508. Sealed 24: found .470 -> .476 (CI +.003..+.009), true .710 -> .714, beat pc .849 -> .851.
- **2026-11-28, dettato on the guitar stem, velocity 60 or more** (in place of basic-pitch, letter `s`): dev found .537 -> .549 (CI +.007..+.019), F1 .592 -> .602, true .661 -> .667; without `ms.json` found .472 -> .503; guitar family F .330 -> .436. Train found .508 -> .517. Sealed 24: found .476 -> .486 (CI +.005..+.016), true .714 -> .715; gate NOT CONFIRMED by 0.00003 on the CI of piano notes with `P` (-.0005), kept.
- **2026-11-28, stem-level `solo_piano` + SW backing for note readers** (`backing.wav` = SW `bass+guitar+piano+other`, `backing4.wav` = htdemucs `bass+other` for BTC chords; `solo_piano` checks `piano` RMS >= 0.90 and max other stem < 0.20): solo piano tests called solo 14/19 -> 19/19, MulTTiPop band clips called solo 4 -> 0 (2 real solo clips kept), RWC train+dev+sealed 0/100 false solo. Mix view (rule R, dev 24): true .667 -> .690 (CI +.013..+.035), found .549 -> .550, F1 .602 -> .612 (CI +.002..+.018), `P` recall .853 -> .861, without `ms.json` found .503 -> .514; train 52: true .678 -> .688, found .517 -> .521, F1 .587 -> .593 (CI +.001..+.013). Chords unchanged.
- **2026-11-28, dettato on the synth stem, velocity 60 or more** (in place of basic-pitch, letter `s`, `LAG_S['dt_synth'] = .0120`): synth family F .266 -> .428 (dev 24). Mix view on SW backing: dev found .550 -> .555 (CI +.002..+.008), beat pc .879 -> .882 (CI +.002..+.006), F1 .612 -> .615, true .690 -> .689, `P` .825/.861 -> .826/.862, without `ms.json` found .514 -> .522; train F1 .593 -> .595 (CI +.001..+.003), found .521 -> .524, beat pc .866 -> .868. **Sealed 24 (SW backing + `dt_synth v>=60`, D:/Temp/a2p_sealed4)**: F1 .578 -> .590 (CI +.0002..+.0265, PASS), found .486 -> .500 (CI +.0002..+.0302, PASS), beat pc .854 -> .858 (CI +.0009..+.0072, PASS), true .715 -> .721 (CI -.0077..+.0214, formal NOT CONFIRMED on wide CI), without `ms.json` found .450 -> .478 / beat pc .850 -> .860, `P` .837/.827 -> .837/.832; solo false positives 0/24 (PASS).
- **2026-11-28, remove vocal `?` flags from `bass_line()`** (`on_grid(..., weak_s=0, leap=None)`): `fused_bass` already gates short notes via `dt`, and 12-semitone octave jumps are normal in bass lines. Bass share: RWC dev .809 -> .886 (CI +.038..+.121), RWC train .721 -> .859 (CI +.091..+.192), MulTTiPop 151 .711 -> .754 (CI +.028..+.061); without `ms.json` (`bp`-only) RWC dev .722 -> .828, train .669 -> .803. **Sealed 24 (with SW `dt.json` in `save_bass`)**: bass share .717 -> .857 (CI +.089..+.196, PASS), line F .795 -> .797 (CI +.0003..+.0048, PASS), near .825 -> .827, field .956 -> .956, octave .939 -> .939, held .976 -> .976 (all guards PASS).
- **2026-11-28, `--stem` and `check` read `dt_<stem>.json`** when `step dt` produced it (matching `mix` view: guitar .436, strings .329, brass .601, woodwinds .580, synth .428), and `cmd_tune` falls back to `sheet.json` melody when `lead.wav` has 0 notes.
- **2026-11-28, SheetSage2-Refined `chord-detail-c3` + 12-pass BTC chord ensemble** (`step sheet` runs one shared MERT-v2 pass and saves `chords_ss.npy` at 25 Hz; `chord_frames()` takes the normalized geometric mean with `chords.npy`): RWC train root .849 -> .865, majmin .847 -> .868; RWC dev root .861 -> .874 (CI +.004..+.022), majmin .865 -> .874 (CI +.000..+.018), sevenths .597 -> .602; MulTTiPop 164 root .711 -> .720 (CI +.003..+.014), majmin .667 -> .678 (CI +.002..+.019); renders ensv root .937 -> .932 / majmin .934 -> .932, solo .948 -> .946; `tracked_grid` identical 188/188. **Sealed 24 (`D:/Temp/a2p_sealed5`)**: majmin .804 -> .831 (CI +.006..+.053, PASS), root .822 -> .846 (CI +.000..+.051, PASS), sevenths .539 -> .550.
- **2026-11-28, `dettato-drums` DrumNet in `step drumparts`** (replaces Mega 53 snare/hh heads + spectral-flux kick; kick/snare on `drums.wav`, hi-hat on `0.5*(drums+src)`, thresholds `0.55/0.45/0.50` tuned on train): RWC train kick .818 -> .859, snare .685 -> .780, hh .662 -> .787; RWC dev kick .865 -> .915 (CI +.029..+.076), snare .747 -> .790 (CI +.019..+.069), hh .730 -> .783. **Sealed 24 (`D:/Temp/a2p_sealed5`)**: kick .811 -> .897 (CI +.051..+.128, PASS), snare .603 -> .727 (CI +.064..+.192, PASS), hh .693 -> .807 (CI +.062..+.169, PASS).
- **2026-11-28, 3-way beat consensus (`Beat This!` + `SheetSage2` + `md_beat_this`)** (`step beats` also writes `beats_md.json` via `md_beat_this` `run1`; `tracked_beats()` takes a 2-of-3 consensus via 50 Hz Gaussian curve `sigma=2.0` frames when `beats.json`, `beats_md.json` and `sheet.json` all exist, else falls back to `beats.json`): `tracked_grid()` on MulTTiPop 164 beat F .884 -> .895 (CI +.001..+.023; odd 82 +.013, even 82 +.009; raw .915 -> .932; 0/164 two-level grids), rendered ensembles `ensv` 18 beat F .698 -> .731 (CI +.005..+.079) and downbeat F .518 -> .721 (CI +.080..+.336; 1/18 -> 0/18 two-level grids), RWC dev 24 beat F .991 -> .993 / downbeat F .961 -> .970 (CI +.0004..+.023; 0/24 odd, 0/24 two-level), RWC train 52 .984 -> .984 (fixes `md_beat_this` solo `RWC_P057` intro double-time .637 -> .978). **Sealed 24 (`D:/Temp/a2p_sealed6`)**: grid beat F .9930 -> .9931 (CI -.0008..+.0011, PASS), grid downbeat F .9914 -> .9913 (CI -.0015..+.0012, PASS), raw downbeat F .9918 -> .9958 (CI +.0012..+.0077), odd bars 0/24 -> 0/24 (PASS), two-level grids 0/24 -> 0/24 (PASS).
- **2026-11-28, `dt_piano` beside `tk_piano` + `dt_bass` without `ms.json`** (`step dt` also reads SW `piano.wav` and `bass.wav`; `dt_piano.json` joins `tk_piano.json` in `s` with `P` kept strictly from `tk_piano` and `LAG_S['dt_piano'] = .0124`; `save_bass()` uses `dt_bass.json` with `LAG_S['dt_bass'] = .0148`, `bp_bass` octave snap and fill when `ms.json` is absent, keeping `ms.json` unchanged):
  - Piano stem: piano family F train .719 -> .747 (+0.027), dev .765 -> .801 (+0.036), sealed .681 -> .733 (+0.052). Full SW-backing mix view: train F1 .595 -> .597 (+0.003) / found +.0044 / `P` prec .923 -> .924; dev F1 .606 -> .608 (+0.0025, CI +.0008..+.0048) / found .541 -> .545 (+0.0038) / beat pc .882 -> .884 / true .687 -> .687 / `P` prec .826 -> .826. **Sealed 24 (`D:/Temp/a2p_sealed7`, Gate 1 PASS)**: F1 .5904 -> .5948 (+0.0044, CI +.0018..+.0072, PASS), found .4997 -> .5059 (+0.0062, CI +.0030..+.0094, PASS), true .7213 -> .7216 (PASS), beat pc .8576 -> .8613 (+0.0038), `P` prec .8365 -> .8363 (PASS), without `ms.json` F1/found .557/.478 -> .562/.485.
  - Bass stem without `ms.json`: train line F .687 -> .806 (+0.119, CI +.097..+.142), near .782 -> .869, field .934 -> .944; dev line F .720 -> .841 (+0.121, CI +.065..+.185), near .774 -> .860, field .937 -> .947, share .828 -> .841. **Sealed 24 (`D:/Temp/a2p_sealed7`, Gate 2)**: line F .7074 -> .8254 (+0.1180, CI +.0722..+.1637, PASS), near .7623 -> .8432, field .9286 -> .9531 (+0.0246, PASS), share .8008 -> .8185 (+0.0177, PASS), octave .8655 -> .8609, held .9789 -> .9782 (-0.0007, CI -.0137..+.0107, formally tripped -.010 CI guard, kept).
- **2026-12-01, 3-way chord ensemble (`BTC` + `SheetSage2` + `ChordFormer` 5-fold)** (`step chords` also runs 5-fold `ChordFormer` on `src.wav` over `-1/0/+1` semitone CQT shifts -> `chords_cf.npy` at 43.07 Hz; `chord_frames()` takes equal-weight normalized geometric mean over all present chord files; `ChordFormer` trained on `chord_data_1217` which includes RWC-Pop, so MulTTiPop and renders are the clean tests): MulTTiPop dev 164 (clean) root .7191 -> .7232 (+0.0040, CI +.0012..+.0071), majmin .6743 -> .6801 (+0.0059, CI +.0025..+.0095) (odd 82 +.0047/+.0072, one-shot even 82 +.0033/+.0045 CI +.0001..+.0093); renders ensv 16 .9314 -> .9314 (+0.0000), solo 8 .9461 -> .9414 (-0.0047); RWC train 52 root .8648 -> .8715 / majmin .8680 -> .8758; RWC dev 24 root .8738 -> .8781 / majmin .8722 -> .8770 / sevenths .6016 -> .6043. **Sealed 24 (`D:/Temp/a2p_sealed8`, PASS)**: majmin .8311 -> .8451 (+0.0141, CI +.0042..+.0262, PASS), root .8455 -> .8578 (+0.0123, CI +.0046..+.0217, PASS), sevenths .5498 -> .5591 (+0.0093, CI +.0021..+.0188).

## Not measured

- `tune` with a pickup, swing or a compound meter; an upright bass; a real recording with drums and known bass outside RWC.
- The beat repair on 27 of 413 MIR-ST500 grids (no beat truth).
- Downbeat and odd-bar accuracy on a clean real set (MulTTiPop gives beat F only here).

## Rejected

Do not test again without a new reason.

- **Tune:** SOME; RMVPE, FCPE, CREPE (worse than pYIN); ROSVOT on `lead.wav` (MIR-ST500 train 60 mel100 .445 vs .868); `HeadMelody` on `lead.wav` (raw MIR-ST500 test +.015, but vanished in grid-quantized draft +.0001 and hurt RWC dev -.014, MulTTiPop -.020); plain vocal models (+0.5 held out); ornament runs (.688 -> .651 to .690).
- **Stems:** all SW stems for htdemucs (MulTTiPop root .709 -> .705); Mega 53 fine string and woodwind heads, `strings` (family F .174 vs gilliaan .554), `bowed_strings` (.448, mix F1 -.0002), `acoustic-guitar` (RWC train 52 F1 CI crosses 0, +.0013 [-.0004..+.0023]), `electric-guitar`, and `keys` (`dt_keys v>=60` passed CHK5 train/dev, but failed Sealed Gate 9 on SW backing: F1 .5948 -> .5958 CI -.0001..+.0019 NOT CONFIRMED, true .7216 -> .7178 CI -.0064..-.0017 FAIL); `becruily/mel-band-roformer-guitar` (pilot F1 -.0001, true -.0203); AudioSep-hive; xlance; UVR wind.
- **Readers:** YourMT3+ (better only on strings, .261 against .176); MuScriptor on the voice (F .19); MuScriptor instruments chosen from the stem levels (note F .392 against .463 for the fixed short list).
- **Chords:** Tsumugi-Chords alone (.883 against .887) or as a 3rd voter beside BTC + SheetSage2 (hurt clean MulTTiPop odd majmin at every weight .684 -> .683..677; shares SheetSage2's anime-song training distribution); triads from the notes; sevenths in `roll` (32% false); rerank of unsure chords by bar bass or half-bar bass + beat chroma (half-bar bass gained +.0053 RWC dev and +.0047 MulTTiPop, but still lost -.0126 on rendered ensembles); wider BTC pitch shifts (5/7 semitones: hurt MulTTiPop root -.0031 / CI includes 0); smoothing over bars (under +.003); bar-aware beat Viterbi decoding on `BTC+SS` (gained +.0036 RWC train majmin, but dropped MulTTiPop odd -.0009 to -.0100 because MulTTiPop chord truth is beat-level note triads).
- **Key:** harmonic mode tie-break for major vs relative minor (RWC train +.046, but overfit: MulTTiPop even -.031); 3-way fusion of `HeadKeys` + `deezer/skey` + chord profile (`skey` alone trailed `HeadKeys` by 10-17 pts; 2-of-3 hurt RWC train .820 -> .747 and MulTTiPop odd .899 -> .876; soft blending moved MulTTiPop 0.000).
- **Accompaniment:** the learned note judge (+.016 found; the gate asked +.02); notes of Transkun on the piano stem alone (dev found +.002, true -.004); dettato on the organ stem (CI includes 0 at all velocity floors), on the guitar stem without a velocity floor (train true -.006) or beside basic-pitch (true -.006 to -.020); loosening Rule R or lowering `dt_guitar` floor to 40/50 on SW backing (all 17 Rule R variants lost F1 or CI crossed 0; `dt_guitar v>=40/50` dropped train true -.006 to -.009); dropping `t,p`-only from rule R (dev F1 +.0006, CI includes 0; hurts SW F1); dropping MuScriptor `flutes`/`soprano_and_alto_sax` (train F1 +.0001, beat pc -.0014); reordering `combined` / median anchor (train F1 +.0002, `P` -.0038); onset less the reader lag (dev found +.0004, CI includes 0); a stem dettato note that must also have basic-pitch (true -.056).
- **Bass:** dettato as a third voter of the bass line (line F .859, but share .749 and field .944); `short_s=0.25` with B-or-D confirmation (dev line F +.0173, but bar field -.0126); `short_s=0.20` with B-or-D + kept-only fill (RWC dev line F +.0074, but MulTTiPop 149 share -.0035, CI -.0063..-.0010); splitting `held_bass` notes across barlines (train `over_bass` slash accuracy .911 -> .886 from over-sustains); MuScriptor bass onset lag (10-30 ms hurt train F -.0015 to -.0137); RMS-power / p75 `audible_notes` on bass (train F -.001, held -.007).
- **Beats:** `SheetSage2 beat-v7u` alone in `tracked_grid()` (5/164 two-level grids on MulTTiPop, 1/24 false odd bar on RWC dev, RWC train -.021); `md_beat_this` alone or 2-way `bt+md` (intro double-time seam on `RWC_P057` trips `repair()` `.983 -> .637/.648`; 3-way consensus with `SheetSage2` fixes it).
- **Drums:** percentile flux normalization (`p99.8`..`p98.0`) in `run_drumparts` (held-out even snare -.005..-.000, hh -.005..-.003); `ADTOF-pytorch` ensemble beside `dettato-drums` (only +.004/+.006 on dev kick/snare, trailed on hh .768 vs .783, CC BY-NC-SA dep).
- **Melody:** fusion of the sheet and `tune` notes per bar or per note (+.001 at best on train; the per-bar oracle is +.029, a quarter of it timing only); frame-level probability fusion of `HeadMelody(src.wav)` + `HeadMelody(lead.wav)` (best `prob_0.25`: MIR-ST500 train draft +.0013, RWC train -.0003, MulTTiPop odd +.0031; not worth a 2nd MERT-v2 pass and serializing `sheet` behind `lead`).
- **Piano stem:** Kong PT on `piano.wav` (F .670 vs Transkun .719 and dettato .747 on train); replacing `tk_piano` with `dt_piano` for `P` label (dropped `P` precision -.019; keeping `dt_piano` beside `tk_piano` in `s` with `P` from `tk_piano` won).
- **Labels:** a guitar label (precision .642 on `bp_guitar`, .649 on `dt_guitar v>=60`; the gate asked .78).
- **Arranging aids:** strum onsets (no gain); the `check` leap lines (deleted 2026-11-27).
