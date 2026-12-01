---
name: audio-to-pno
description: Transcribe or arrange a recording (mp3, wav, flac, m4a, webm, opus, ogg) into a piano score in the `pno` format. Use it when the user gives an audio file and wants piano notes, a piano arrangement, sheet music or a MIDI of it. Do not use it for MusicXML, .mxl or .mscz input, or to edit a score that exists; the `pno` skill does those.
---

# audio-to-pno

This skill gives evidence and checks. It does not convert audio to a score in one step: the models make many errors, and you decide each bar.

`pno a2p` supplies what you cannot get by ear: the notes that the note models hear, the bar grid, the loudness of any pitch through time, and a comparison of your score with the recording. Read the `pno` skill first; you write and edit the score with it.

The trust levels in this file ("9 of 10 were true") come from tests on recordings with known notes. `docs/audio-to-pno.md` in the pno repository has the test details. `setup.md` in this skill folder tells how `pno a2p` sets itself up (GPU, the Hugging Face login of step `ms`, the programs it needs) and how to update a work folder that an older version made.

```
A2P="pno a2p -w work"
```

- The commands are for Bash. Set `A2P` again in each tool call: shell variables do not stay.
- `-w` is the folder for the files of one song. Use a new folder for each song.
- Each command prints only a summary and the places with a problem. `compare`, `song` and `check` print at most 12 rows for each list (`--rows N` changes it) and write all rows to a file in `work/`. Read that file only when you need the rows.
- Some agent tools truncate long command output (around 30 000 characters). Get a long view in separate tool calls of about 40 bars each (`section 1-40`, `section 41-80`), so that no part is cut and you need no second call to read it.

## Workflow

### 1. Prepare

`$A2P prepare song.webm` converts the audio to `src.wav`, splits it into stems, tracks the beats, and runs the note, chord, voice and sheet-music models. Step `ms` (MuScriptor) runs last, alone on the GPU, and not for solo piano. On a GPU it takes about 1.2 times the length of the song, and step `ms` adds 3 to 5 times the length on a 12 GB GPU; on a CPU, more than 3 times (without step `ms`). If step `sheet`, `dt`, `drumparts` or `ms` fails, `prepare` names it, and the other commands run without its notes, marks and lines.

Give it the file as the user downloaded it: ffmpeg reads each audio format, and each lossy encode removes detail. From YouTube, `yt-dlp -f bestaudio URL` gives the original stream (`--audio-format mp3` encodes it again).

What the later steps read:

| File | Content |
|---|---|
| `lead.wav` | The lead voice without backing vocals (a karaoke model). `tune` reads it. |
| `backing.wav` | SW `bass + guitar + piano + other`. The note models read it, because a voice and drums give them false notes (`backing4.wav`, demucs `bass + other`, feeds the chord model). |
| `drums`, `bass`, `vocals` | Stems of demucs; `bass` is the bass stem of BS-RoFormer SW. basic-pitch reads the bass stem; the bass line also uses the bass notes of MuScriptor. |
| `guitar`, `piano`, `other` | Stems of a second split model. `other` is what stays after the voice, drums, bass, guitar and piano. |
| `strings`, `brass`, `woodwinds`, `organ`, `synth` | Layers of the mix. Step 3 tells how far to trust them. |
| `sheet.json` | The sheet-music model (SheetSage2-Refined) on `src.wav`: the sung melody, the bars, the sections and the keys |
| `dt.json` | A fourth note model (dettato) on `backing.wav` |
| `ms.json` | MuScriptor on `src.wav`: the notes of each instrument. No file for solo piano |
| `drums.json` | Kick, snare and hi-hat hits of the drum stem; `drums` prints them |

A part can be in another stem than its name (an intro instrument was in `other` and `brass`, not in `piano`).

The report tells you what the recording is. Do not trust the title, and do not use notes, key or tempo that you remember for a song.

- **Stems:** a drum or vocal stem near 0% means that part is absent; it does not mean solo piano. A bass stem of about 10% or more means a bass instrument: read its line with `bass` (step 3). A vocal stem of about 10% or more means the melody is sung: read it with `tune` (step 3). A layer near 0% (`silent` in `stems play`) means that the instrument does not play.
- **`notes`:** the note count of each model, and of each group of models that agree on a note. `t` is Transkun (a piano model), `p` is the first piano model, `b` is basic-pitch (sustained notes).
- **"Transkun has N% of the notes that pt and bp agree on":** less than 88% was never solo piano. Solo piano had 88% or more, but some short pop clips had 95% or more, mostly where pt and bp agreed on 22 notes or fewer (`tpb` and `pb` in the `notes:` line; solo piano had 142 or more). From 88%, the other lines and the user decide.
- **`solo piano: MuScriptor does not run`** in `work/prepare.log` (`grep "solo piano" work/prepare.log`): step `ms` found solo piano by the stems (the piano stem 90% or more of the mix, each other stem below 20%). It was right on 19 of 19 solo piano tests and called no band recording of 262 solo piano. Without that line (no GPU, or step `ms` failed), decide by the lines above.
- **"N% of the bp notes repeat a pitch within 0.25 s":** a piano gives less than 10%. A high value (30%) means sustained or tremolo instruments.
- **`stems play`:** the times in seconds where each stem is above -40 dB of the top of the mix (1 s frames): the voice start, where the drums come in and go out, the form. `the mix fades out from A s to B s`: the song ends with a fade. `$A2P levels` without bars prints these lines again.
- **`tuning`:** the instruments (`backing`) and the voice in cents from A440. `tune` corrects the voice for it. A recording 10 cents or more off A440 is resampled to A440 before the models run, and the report says `the recording is N cents from A440`: then the tempo of `src.wav` is up to 3% off that of the recording. A recording near ±50 cents is between two semitones: the key can come out one semitone off, so tell the user.

Decide now if the recording is solo piano. If you are not sure, ask the user. For solo piano, give `--view piano` to each `roll`, `raw` and `section` (steps 3 and 4).

### 2. Fix the grid before any note

`$A2P grid` prints two grids, the tracked grid (it follows the beat tracker and each tempo change) and the best constant grid, and lists the bars where they differ. `--set` saves the tracked grid and `--constant` the constant grid. Each later command reads `grid.json`, so a wrong grid makes each later result wrong. Decide these, in this order.

**1. Which grid.**

- `steady`: use `--constant`.
- The tempo changes: use the tracked grid, also when the line names only one or two bars and the `drift` lines of the constant grid look flatter.
- `only the first or last 8 bars are far` (an intro or an ending): no verdict. Choose by the `drift` lines.
- `the tracker missed N beats`: look at those bars in step 3.
- `drum fit` (with drums): a third grid, from the beat of the drum hits at the phase of the note onsets. For each grid it gives the median offset of the strong drum hits and of the note onsets from the sixteenths (`drums/notes` in ms). `--constant` saves the drum fit when both offsets are smaller than for the constant grid, and says which grid it saves. The saved grid was never farther from the true beats than the constant grid. With swing, or drums in another subdivision than the notes, the fit is not chosen.
- `drift`: the mean offset of the drum onsets and of the `other4` onsets from the sixteenths of each grid, for each 8 bars (+ = the onsets are after the grid). `other4` is the other stem of demucs (`grid` was tuned on it), with the guitar and the piano; it also covers parts without drums. Use the grid whose values stay near one number through the song. Values that grow or fall mean a wrong beat. A value wraps at half a sixteenth.

**2. Beat level.** The tracker often finds a beat that is two, three or four times too fast or too slow, so its tempo is not proof. Take the beat for which the fastest regular notes are sixteenths: in the `onset lock` line, the last division with a high value, before the values fall, gives them. The note value of the beat comes from them, not from the tempo: a quarter of 0.36 s with sixteenths (6/4 at 164) is correct. Only when two levels fit, prefer a beat of 0.4 to 1.0 s.

| `onset lock` values | Give |
|---|---|
| Low to 4, high at 8 | `--set level=double` (splits each beat) |
| High at 1 or 2, low at 4 | `--set level=half` (joins two beats) |
| A factor of four | The field two times: `--set level=half level=half` |
| 3 or 6 beats in a bar; high at 2, low at 4 (the beat is the eighth of 6/8 or 12/8) | `--set level=third quarters_per_beat=1.5 beats_per_bar=2` |
| 3 or 6 beats in a bar; also high at 4 (the beat is the quarter of 3/4 or 6/4) | No level field |
| High at 3 and 6, low at 2 and 4 (the beat is already the dotted quarter) | `--set quarters_per_beat=1.5` |

- At a dotted-quarter beat, 6 is the sixteenths and 12 the 32nd notes: a high value at 12 means that the beat is the dotted half of 6/4 or 3/4.
- `the tracker changed between two beat levels`: the grid has the faster level.
- **Two beat levels** (`the grid has two beat levels`): in the bars that the line names, the beat is half or double the beat of the other bars, so the bar lines are wrong in one part. The constant grid, `backbeat` and `shift` lines do not hold for such a grid. Do not edit `beats.json` or `grid.json`. `level=` fields and `--constant` do not help: a level field acts on all beats, and the constant grid is fitted to both levels. Take the beat from this step and from the tracked downbeats (the bar length divided by the beats in a bar), and give it in seconds: `--set beat=0.45`. The grid then keeps that beat through the song, and the line must be gone. `grid` does not keep fields: give `beat=` in each later `grid` command, with the other fields.
- Two levels can both be correct (4/4 at 150 with eighths, or at 75 with sixteenths). Tell the user which you used.

**3. Bar length and bar 1.** `--set beats_per_bar=4` changes the bar length. `--set shift=1` starts bar 1 one beat later (`shift=-1`: earlier). Shift when less than 80% of the tracked downbeats agree (in `grid` without fields; with fields, the value is the share of the tracked downbeats on the new bar lines), or when `roll` shows the bass after slot 0. Do not use a pickup bar while you work: if the music starts before a downbeat, bar 1 starts with rests. You can change it to a pickup bar after the last check. These lines help:

- **`backbeat`** counts the kick and snare hits on each beat of the bar (`2:0/15`: beat 2 has 0 kicks and 15 snares). There is no verdict for an odd number of beats in a bar.
  - `the snare is on beats 2 and 4`: the bars start right, or two beats off. This verdict was always right in the tests. The drums do not tell beat 1 from beat 3 (the kick can be stronger on beat 3): take that from the tracked downbeats, the bass and `chord change`.
  - `the snare is on beats 1 and 3`: give `shift=1` or `shift=-1`. It is rare (once, in a song with swing): confirm it with `roll`.
  - `the snare is on beat N only`: the beat can be two times too fast (`level=half`), or the drums play half time.
  - `the snare is between the beats`: `level=double`.
- **`chord change`** gives how much the chords change at each beat of the bar (`1:.57 2:.19 3:.71 4:.23`). When another beat changes clearly more than beat 1, the line names it and the `shift` that moves bar 1 there. With the bars two beats off, it always named the right beat in the tests. A song whose chords change on each beat or anticipate the bar gives a weak line: confirm a shift with `roll`.
- **`sheet model`** gives the bars of the sheet-music model against the grid: its beat in grid beats, its meters, where its bar lines are (`97% on a bar line, 2% on beat 2`), and its bars of another meter. It finds the true bar lines and 6/8 more often than the tracker, but it can add bars of another meter, or give a bar two times too short or too long. Do not change the grid on this line alone. Use it as one more vote: most of its bar lines on beat 3 supports a `shift`, its meter can confirm the bar length from `onset lock`, and look at its bars of another meter with `roll`, as at the found bars.
- **`lead starts at 1.2 s, 1 bar before bar 1`:** a stem plays before bar 1, often an intro that the note models do not hear (the voice or the drums alone). Give the `shift` that the line prints, so that bar 1 starts before the music. Check with `levels` that it is music and not noise (a stem near -40 dB for a long time is noise).

**4. Bars of another length.** The line `bars of another length` means that the tracked downbeats moved to another beat, and the grid has one shorter or longer bar there. The bar is the right one in about 6 of 10 cases, and at most one bar off in 8 of 10. Look at 3 bars to each side with `roll`: after the right bar, the bass is at slot 0 and the chords change at bar starts.

- To move a bar, or to add a bar that you hear, give all such bars: `--set bar=33:2 bar=59-66:3` (`bar=1:N`, with N the beats in a bar, means none). The bar fields replace all found bars.
- A 6-beat bar can show as a 2-beat bar some bars later: use `bar=N:6`.
- If a beat near the found bar is two times as long as the others, the tracker lost a beat and the music has no odd bar. Keep the found bar, because the later bars need it. In the score, give that bar its own `time=`, and give the next bar the usual `time=`.

Fields go together, and the level fields come first: `$A2P grid --constant --set level=half beats_per_bar=4 shift=2`.

Confirm with `roll` on some bars at the start, the middle and the end: bass notes must be at slot 0, and chord changes at bar starts. If the bass leaves slot 0 in many bars of a slow, free recording, the tracker did not follow it: tell the user. For the key, use the section keys of the draft line (see **Section keys** below), and check them against the `pitch classes` line, the chords and the bass notes of the first and last bars.

### 3. Read the evidence

```
$A2P section 1-16         # one view of the bars: the levels of the stems that play, the roll lines, and under each bar the tune (T), the bass (B), the drums (D) and the notes of each stem that plays
$A2P roll 1-16            # one line for each bar: chord, bass note, low notes, high notes
$A2P roll 1-16 --view piano   # solo piano: only the notes that Transkun has
$A2P raw 12-13 --lo A4    # the same notes with exact beat positions and velocities, re-onsets not merged; --min-velocity 40 (the default) hides softer notes
$A2P peek 28 G5,B5,E6     # loudness of pitches through time, one character for each slot (--fine: each 1/8 beat); use it when the models disagree
$A2P peek 14 D3,D4 --stem lead   # the same in one stem: lead, vocals, bass, other, drums, guitar, piano, strings, brass, woodwinds, organ, synth or backing
$A2P roll 10-13 --stem piano  # all notes of one instrument: piano (Transkun and dettato), guitar/strings/brass/woodwinds/synth (dettato where step dt ran, else basic-pitch), organ (basic-pitch); also for raw
$A2P roll 9-12 --beats    # also the chord of each beat
$A2P levels 1-16          # the level of each stem and of the mix in each bar
$A2P bass 1-16            # the bass line of the bass stem
$A2P drums 1-16           # the kick, snare and hi-hat slots of each bar
$A2P tune                 # the sung tune; also writes work/tune.json, a draft melody
```

Read a section with `section` first: one command gives what `levels`, `roll`, `tune`, `bass`, `drums` and `roll --stem` give for its bars, in the formats below. Its stem lines use the `all` view of each stem above -40 dB in the bars (`--no-stems` leaves them out). It does not give the `=N`, `inst`, `sheet` and `played` lines of `tune` or the `--beats` line: run `tune` and `roll --beats` for them.

For the form of the whole song, read `levels` (with no bars it gives all bars) and the draft sections in `work/sections.json`, then read each section with `section`. Do not repeat plain `roll`, `levels`, `bass` or `drums` for bars that `section` gave you (still use `roll --beats` on unsure or fast chords, and `tune BARS --contour` or `--fine` on doubtful bars). Run `tune` one time for the whole song (it writes `work/tune.json`).

A parallel phrase or bar, in this file, is the same phrase sung again, or played by an instrument (an intro or an outro often plays the tune). Read an unclear bar together with the bar that repeats it: a strong note that repeats in parallel bars is real.

#### A `roll` line

`5 Em E3 | 0:E2/1tb 2:B2/1 | 0:C5/4 4:B4/4! 8:E5/9x5pb | +5`

- **`Em`** is the chord of the bar from the chord model: the root and the triad (major, `m`, `dim`, `aug`, `sus2`, `sus4`). `Bm>F#m`: the two halves of the bar have different chords (even meters only). `?`: the model is not sure. `-`: no chord. The model does not give sevenths and inversions: read them from the notes and the bass field.
- **`A/B`:** the bass stem holds B through half the bar or more, and B is not the root (only in bars without `>`). That B was the true bass in about 5 of 6 bars. The root is right in about 9 of 10 bars where B is a chord tone (an inversion), and in 2 of 3 where it is not: there, read the notes, because the chord can be another one over the bass.
- **`E3`, the bass field:** the note of the bass stem at the start of the bar: the first note that starts in beat 1, else a note held from the bar before (a pushed bass), else the first note that starts in the bar. Where the stem is silent (solo piano, a bar where the bass rests), it is the lowest shown note that starts in beat 1, and `-` when there is none. It has the right note name in more than 9 of 10 bars, and the right octave in about 9 of 10.
- **A note** is `slot:pitch/length` in sixteenths. `!` marks a strong note. `xN` marks N fast re-onsets of one pitch (3 or more): one sustained or tremolo note, usually of the melody instrument.
- **The letters** are the readers that have the note: `t` Transkun, `p` the first piano model, `b` basic-pitch, `m` MuScriptor, `s` a reader of a stem (Transkun and dettato on `piano.wav`, basic-pitch on the organ stem, dettato on the guitar, strings, brass, woodwinds and synth stems, basic-pitch there when step `dt` did not run), `d` dettato. No letters: every reader of the view has the note (all six in the `mix` view of a folder with `ms.json` and `dt.json`); that note is the most certain. True notes in the `mix` view: all six letters 9 of 10; `m`, `s` and `d` 3 of 4; `s` and `d` without `m` 6 of 10; `m` and `d` without `s` half; `m` and `s` without `d` 1 of 3; `t` and `p` with fewer than two of `m`, `s` and `d` 1 of 4. The piano view has only `t`, `p` and `b`.
- **`?` after a note:** the fourth note model (dettato) does not have it (in the `mix` and `all` views: the note has no `d`). About 4 in 10 of these notes are true (7 in 10 of the other shown notes). Confirm a `?` note with `peek` or a parallel bar before you write it. Without `dt.json` and with `--stem`, there is no `?`.
- **`P` after the letters** (uppercase; `0:C5/4P` is a note that every reader has, with `P`; `roll` and `raw`, views `mix` and `all`): Transkun has the note in the piano stem. 5 of 6 `P` notes are piano notes, and 1 in 7 shown piano notes has no `P`. In songs without a piano, a few notes get `P`: check the piano stem in `levels` first. Only notes from E2 that the `mix` view shows get `P`. No other instrument has a label: use `--stem`.
- **`+5`** counts the hidden notes of the bar. `--view all` shows them. In `raw` it also counts the notes below `--min-velocity` (default 40); `--min-velocity 0` shows them. MuScriptor gives no level: in `raw`, a note that only it has is `a0`.
- **`--beats`** adds a line under each bar: `beats | 1 G .58 (C .37) | 2 C .95 | ...`, the chord of each beat with its probability, and the second chord when it has 0.2 or more. Use it where the bar chord has `?` or `>`, or where the harmony moves inside the bar. The root of the first chord is right on about 9 of 10 beats. Where a second chord shows, the first is right in 6 of 10 and the second in 4 of 10: decide between them with the notes.

#### How far to trust each source

| Source | Trust | Use |
|---|---|---|
| Solo piano, `--view piano` (the notes that Transkun has) | 99% of the true notes, and 98% to 100% of them true. A note without `t` is false in 9 of 10 cases. | Transcribe from it. Velocities and lengths are from Transkun; a length is the key release, so with the pedal down the sound is longer. |
| Other recordings, the default view `mix` | It shows the notes that two of `m`, `s` and `d` have, or both `t` and `p`. 2 of 3 shown notes from E2 up are true, and they are half of the notes of the accompaniment (all instruments but the drums, the bass and the voices). Without `ms.json`, `dt.json` or the notes of the stem readers (no GPU or Hugging Face login for MuScriptor, a failed step, solo piano), it also shows the notes of two of `t`, `p` and `b` and each note of 0.25 s or longer that `b` has without `t` and `p`: 6 of 10 shown notes true, and fewer notes of the accompaniment (about a third without both `ms.json` and `dt.json`). | Confirm the tune with `peek` and parallel bars. Use `--view all` for a bar where the tune or the bass is absent. |
| The chord (from `backing.wav`, not from the shown notes) | Root and triad right about 6 of 7 times in pop songs (19 of 20 for solo piano). Without `?`: the right root in more than 9 of 10 bars (4 of 5 where the bass field has another note). With `?` (about 1 bar in 8): the right root in about half of the bars, 2 of 3 where the bass field has the same note. | Confirm a `?` chord with the notes and the parallel bars. |
| Velocities | From the piano models only. A value with `a` in `raw`, such as `(a43)`, is the level of another reader: a basic-pitch amplitude, or a velocity of Transkun on the piano stem or of dettato. | Do not use an `a` value for dynamics. |
| Octaves | Octave errors are common, and the harmonics of a loud bass note show as notes. | For the octave of a low voice, use `peek --stem lead`: in the mix the instruments hide it, and in `lead.wav` the sung pitch is louder than the octave below. `--stem bass` does the same for the bass. |

**One instrument: `--stem`** (`roll` and `raw`). Use it to list the layers of a section (`arranging.md`): the piano figure, the guitar riff, a string pad, a horn line, and where each plays. It shows all notes of one model on that stem, each onset as a note (no `xN`), and no notes where the stem is below -40 dB.

- **`piano`:** about 4 of 5 notes true, and about 4 of 5 piano notes found, more than the `t` notes of `roll`; much less in some songs.
- **`guitar`:** about 4 of 10 notes true, and 4 of 10 guitar notes found. Strummed chords give many false notes. Use it for the rhythm and register of a riff, and confirm the pitches with `peek --stem guitar`.
- **Where the instrument does not play,** the stem is usually below -60 dB and gives almost no notes.
- **`strings`, `brass`, `woodwinds`, `organ`, `synth`:** trust them for when the instrument plays, its register and its rhythm, not for its pitches. Their pitches are poor: worst for organ and strings, best for woodwinds and brass. Confirm each pitch with `peek --stem`. `strings` misses quiet string parts, and it can fail on a song (silent, or full of other instruments).

**Levels: `levels`.** The level of each stem and of the mix in each bar, in dB below the top of the mix (`-` = below -60 dB: silent). Use it for the form (where the drums stop, where the voice comes in) and the dynamics: the texture of the piano follows the loudness of the mix. Without `grid.json` it gives one row for each 4 s. `lead` is the lead voice; `vocals` has all the voices, also backing voices and a choir that `lead` can leave out. A stem above -40 dB means that its instrument plays, with these limits:

- `guitar`, `piano`: some bleed where the instrument does not play.
- `brass`, `woodwinds`, `synth`, `organ`: `woodwinds` and `synth` can miss a quiet part.
- `strings`: in some songs it is loud where no strings play, and it misses quiet string parts.
- `other`: also loud where the family does not play.

#### The bass line: `bass`

`$A2P bass 1-16` prints the notes of the bass stem in the `tune` format (`~` as there). When the bass stem is silent it stops with "the bass stem is silent": read the bass from `roll`.

- It is mostly right in pitch class and slot, with or without `ms.json` (without it, dettato reads the bass stem). Without both `ms.json` and `dt.json`, about 7 of 10 notes are a bass note within one sixteenth, and its onsets are often one slot late: prefer the beat.
- A long note can show as some short notes of one pitch.
- Low `roll` notes that are not in this line are mostly chord notes: only half of the `roll` notes below E3 were bass notes.

#### The drums: `drums`

`$A2P drums 1-16` prints the slots of the kick (`K`), snare (`S`) and hi-hat (`H`) hits in each bar. Use it for the rhythm of a bar: the kick slots often match the bass and the left-hand rhythm, and the snare marks the backbeat. About 9 of 10 kick hits, and 8 of 10 snare and hi-hat hits, are right (found and true). It shows no toms or cymbals.

#### The sung tune: `tune`

The note models do not read the vocal stem, so `roll` does not show the voice. `tune` follows the pitch of `lead.wav` and gives one note at a time, in the `roll` slots and in the sung octave. `$A2P tune 9-16 --octave 1` prints and saves some bars one octave higher (for a low voice); the other bars of `tune.json` stay in the sung octave.

`29 | 0:C#5/4^ 4:D4/2~ 6:D3/1? 7:D4/1~? 8:E5/3^? 12:B4/7`

| Mark | Meaning | What to do |
|---|---|---|
| `^` | A scoop: the singer starts one semitone low for up to 0.45 s, or two semitones low for up to 0.33 s, with no new syllable at the step up. The note is written at the start of the scoop, where the beat is. | Keep it at its slot. A real short pickup a step below the next note is also joined and marked `^`: about 1 in 5 `^` notes is one or two slots early, and then the lower note was a real note. Write the lower note at that slot and the main note one slot later only when a parallel phrase has the lower note. |
| `~` | The onset is late in its slot, so it can belong to the next slot. | Decide the slot with the parallel phrase. Without one, prefer the beat or the eighth position. |
| `+` or `-` | The steady part is 45 cents or more above or below the written pitch. 6 of 10 of them are not the written pitch, usually the semitone in the direction of the mark. | Choose between the written pitch and the semitone above (`+`) or below (`-`) with the chord of the bar and the parallel phrase. |
| `?` | Doubtful: shorter than 0.16 s; or 12 dB or more softer than a note within 1.5 s (a fading end, a breath, bleed); or an octave error (almost no sound at the pitch and much an octave higher); or an octave or more from the reliable notes around it. Less than half are true. | Add a `?` note only when a parallel phrase has it. A `?` note an octave below the line is usually an octave error: write it an octave higher when a parallel phrase agrees. |
| `s` | The sheet-music model has a sung note of the same pitch class within one slot. About 95 of 100 `s` notes are true, and 3 of 4 of the `?` notes with `s`. | A note without `s` is not always false (up to a third of them are true in songs, half on solo singing): before you delete one, read it with `--contour` and the parallel phrase. Without `sheet.json` there are no `s` marks. |

Lines under a bar:

- **`sheet | 6:E4 11:E4`:** sung notes of the sheet-music model that the line does not have, as slot:pitch. 1 to 4 of 10 are true; more where `tune` finds few sung notes, but then often in the wrong octave. Add one only with other evidence (`--contour`, a `=` bar).
- **`played | ...`** under a bar with no sung note: the melody that the sheet-music model hears played there (an intro, a solo). In some songs most of them are right, in others almost none: confirm them with `roll`.
- **`=25,41`** after a bar: the voice sings the phrase of the bar again in bars 25 and 41. 19 of 20 of these pairs are true, but `tune` finds only about half of the repeats: a bar without `=` can have one.
  - A note that a `=` bar also has (same pitch, at most one slot away) is true in 9 of 10 cases; a note that no `=` bar has, in less than half. For a `?` note: 7 of 10, and 2 of 10.
  - Do not add a note only because a `=` bar has it: that was right in 4 of 10 cases.
  - Move a note to another slot only when two or more `=` bars have it at that slot and no `=` bar has it at its own slot (right about 3 times for each wrong). One `=` bar with another slot shows nothing.
- **`inst 1`:** an instrument plays the phrase of the bar in bar 1. The line has the top notes of that bar as slot:pitch, in the octave of the tune, with the model letters of `roll`. `tune` finds this only where the note models hear the instrument clearly (piano and voice); in band recordings it finds almost none, also where an instrument plays the tune. The phrase often goes on in the next bars: read `roll` there.
  - Take the rhythm from an `inst` line: its onsets are sharp, and those of the voice are not. When a note there that `t` or `p` has (no letters, or letters with `t` or `p`) is one or two slots from the `tune` note of the same pitch, write its slot. A note without `t` and `p` has no sharp onset of a piano model. This was right on one piano-and-voice song; in two band songs, 11 of 13 tune notes moved to an `inst` slot were wrong, so in a band recording keep the `tune` slot.
  - Without an `inst` line, do not move a `tune` note to a `roll` note of the same pitch: that was wrong 2 times in 3.

The first line gives the sung bars, the range, the count of each mark and the count of the `sheet` and `played` notes.

Rules for the tune:

- About 3 of 4 notes without `?` are the sung note in pitch and slot (2 of 3 above 135 BPM), and about 1 in 5 is false. Correct them with the parallel phrase.
- Above 135 BPM (a sixteenth shorter than 0.11 s), `tune` writes the notes on eighths (even slots), and `bass` stays on sixteenths. Sung sixteenths are rare there (in 88 pop songs, fewer than 1 note in 10). In a test run at 169 BPM, none of 45 pickups and scoop notes added to `song.json` by ear was sung: add a sung note between the eighths only when a parallel phrase and `peek` both have it. A pickup or ornament of your own goes in the score, not in `song.json`.
- A bar with no notes after `|` is not sung. Take the tune there from `roll` (an intro or a solo is often an instrument). The `mix` view can hide an instrument tune and its octaves: read `roll --stem guitar` (or the stem of that instrument) and the `played` line, and give those bars in `played` of `song.json`.
- Write the syllables as the tune notes. A note shorter than 0.2 s that starts with no new syllable (no `'` at it in `--contour`) is usually a slide or a turn of the singer: it was a real note in 4 of 10 cases. Write it as a grace note or leave it out, unless a `=` bar has it. A short note that starts a syllable was real in 6 of 10.
- Notes with no gap between them can be one syllable (a melisma): keep the first note and the long ones.
- `tune` starts a new note at each consonant inside one pitch (a dip in the level above 1 kHz); it finds about 6 of 10 repeated syllables on one pitch. A soft end or a breath gets `?`.
- Many `?` notes and leaps of a fourth, fifth or octave in one phrase mean backing vocals: follow the lead voice.
- Some octave errors have no `?`: read the line around each note.
- Note lengths: about 9 of 10 are right within one sixteenth, with no bias to long or short.
- The line is in the sung octave. Put the tune where the piano carries it; `--octave 1` prints and saves it one octave higher.
- **`work/tune.json`** is a draft melody: the notes without `?`, and in a bar where the sheet-music model has sung notes, the notes of that model instead (the `s` notes and the `sheet` line). About 83 of 100 of its notes are true, and it has about 86 of 100 sung notes. Copy it into `song.json` and correct it there. `tune` writes over `tune.json` each time.
- **`--contour`** adds a line under each bar, `f0 | 0[D4 D4+] 5['. C#4-] 7[B3 A#3 'A3-]`: the pitch of the voice in each slot in 4 steps, as `tune` reads it (corrected for the tuning). `+` or `-` is 30 cents or more above or below, `'` a new syllable (a consonant), `.` no voice. Use it to see what `tune` did with a slide, a scoop, a held note or a repeated syllable before you change a note.
- **`--fine`** adds a row for each slot in 3 steps: `pitch level/bright`, in dB below the top of `lead.wav`. A dip in `bright` (the level above 1 kHz) is a consonant; a low `level` is a breath, a rest or a fading end. Use it for one or two bars. The two views show the input of `tune`; they were not tested on their own.

#### Write `song.json`

Find the form first (which bars repeat), then the bass note and chord of each bar, then the melody. Write what you found to `work/song.json` now, before the score. `compare` and `check` test the score against this file, so it must come from the recording and not from the score.

Start `song.json` from the draft that `$A2P song work/song.json --init` writes; do not write it from nothing. The draft has the melody of `work/tune.json` (run `tune` first), the sections of `work/sections.json`, and each chord change of the chord model (`roll`), with the bass of `A/B`. It names the bars whose chord has `?`: check them with `roll --beats`. It does not write over a file without `--force`. Correct the draft with what you found.

```json
{
  "melody":    {"4:3": "B4", "4:3.5": "B4", "5:1": "C5", "5:2": "B4"},
  "chords":    {"4": "Em", "5": "Am", "5:3": "B7", "7": "-"},
  "free_bars": "1-4,21,22,39-43",
  "played":    "1-4,13:3-13:4.75",
  "inner":     "14-21",
  "sections":  {"intro": "1-4", "verse 1": "5-12", "chorus 1": "13-20"}
}
```

A range of `played`, `inner`, `octaves` and the `octave` command is `bar` or `bar:beat` (beat 1 is the first beat), both ends included: `13:4.5-25,30`. `free_bars` takes whole bars only: `1-4,21`, not `1-4:3`.

| Field | Content |
|---|---|
| `melody` | The tune as `bar:beat`, in the octave where you will put it, in either hand. |
| `chords` | An entry where the chord changes: `bar`, or `bar:beat` inside a bar (`"5"` and `"5:3"` above). A chord holds until the next entry, also into the next bars; `-` is no chord. Give the chord as a symbol (`Em`, `B7`, `F#m7`, `Dsus4`, `Bbmaj7`, `A/B`; one letter alone, such as `E`, is the major triad) or as pitch names, root first (`E G B`). `song` lists a symbol that it does not know. |
| `free_bars` | Bars (no `:beat`) where a hold or a free figure is intended (intro, ending, a rest bar). |
| `played` | Ranges where an instrument plays the tune (an intro, a riff, a solo, or riff notes under a held sung note). `song` tests those notes against the note models of the mix and of the stems, in any octave, and not against the voice. |
| `inner` | Ranges where the tune is intended below the top line (an inner voice or the left hand). `check` does not list those notes as below another note. |
| `sections` | The form: a name and one bar range for each section of the recording, each name once (`verse 2`, `chorus 2`). `check` then prints a line for each section. |

- **Sections draft:** `grid --set` and `grid --constant` write a draft to `work/sections.json` from the sheet-music model; sections with the same name in a row are one section there. It finds most section starts within 2 s, but about 1 in 5 of its starts is false. It can join an intro, a verse and a pre-chorus into one `verse`. Correct the names and the starts with `levels` and `roll`, then copy it into `song.json`.
- **Section keys:** the draft line gives the key of each section as `pno` spells it, such as `verse 1 22-29 (Cm)`: the key signature that the key model of SheetSage2-Refined gives for most of the seconds of the section, and of that signature the major key or its relative minor, whichever lasts longer. Its key signature is right in most sections (about 3 of 4 on a new song), more often than the `pitch classes` line, so use it first. The mode is wrong more often: choose between the major key and its relative minor (`E` or `C#m`, the same signature) by the chords and the bass notes in `roll`. Where the signature of a section differs from the main key of the song, the chords agreed with the section key in almost all tests, and it found each key change within about 3 s. Write a change only when `roll` confirms it: the chords of the new key hold for some bars. Then put `@ key=` on the bar where the harmony changes, which can be some bars before or after the start of the draft section.
- **Another octave:** to put a part of the tune in another octave than the sung one (a verse an octave below the chorus), run `$A2P octave work/song.json 29:3.5-38 1` (`-1` moves down). It moves every melody note in the ranges but not the `played` notes (it prints how many it kept; move those by hand), and records the move in `octaves` in the file, so that `compare` and `song` test the sung pitch there. Do not change `octaves` by hand. A note that you move by hand is tested at its new pitch.

Then run `$A2P song work/song.json` before you write a note of the score. It tests the file against the recording and prints each finding with its count, as `check` does (all rows in `work/song.txt`):

- entries that are not valid: a bar that the grid does not have, a beat that is not on a sixteenth, a chord that is not a chord symbol, pitch names or `-`. A melody entry that is not `bar:beat` and a pitch, or an `octaves` entry that is not ranges and a whole number, stops `song`, `compare`, `check` and `octave` with the entries named;
- bars with no chord (before the first entry, or after `-`): `song` does not test their melody notes;
- the bars where half or more of the melody notes are outside their chord, as `bar (outside of tested)`;
- melody notes outside `played` where the voice sings another pitch (`2:2.75 D5<G4`; octaves do not count, so a tune moved with `--octave` passes). It marks about 6 of 100 correct notes, 7 of 10 notes a semitone wrong and 9 of 10 notes a tone wrong. A row is a reason to look, not to change: change the note only when `peek` and a parallel bar agree;
- melody notes outside `played` where the voice does not sing and no reader of the mix or of a stem has the pitch within one slot (an instrument tune that `roll` does not show: give it in `played`);
- melody notes in `played` that no reader of the mix or of a stem has within one slot, in any octave;
- melody notes that are weak in the recording at their onset: the MELODY test of `compare` (step 5);
- each change to the draft melody of `work/tune.json`: repitched (`12:2.5 F#4>G4`), removed (`>-`), added (`+A4`), moved by one beat or less (`>12:2.75`), or given to `played`. Octave moves of `octave` are not changes. `sung` after a repitched, removed or played note means that the voice sings the pitch class of the draft there. In 8 test runs, 6 ended with a worse melody than the draft: list each change in the report with its evidence, and undo a change that has none. `song.json` holds what the voice sings; the grace notes, pickup runs and flourishes that `style-guide.md` allows go only in the score.

Look at each finding with `tune --contour`, `roll` or `peek`, then correct the file or keep the note.

### 4. Write the score

Write `song.pno` with the `pno` skill: `@ key`, `@ time`, a tempo mark, `ped*`, then all bars. `pno fmt --fix` splits long notes into legal tied values. At a key change, give the new key on the bar where it starts: `22 @ key=Cm` (`pno spec 3.8`). a2p names each pitch and chord of a bar in the key of its draft section (sharps when `sheet.json` has no keys, and in lines with no bar such as `pitch classes`): copy the names, and respell them only where your `@ key=` differs.

**Draft in slot form.** Do not write a generator, and do not build or copy bars with a script, also not bars that repeat: write each line of the draft yourself, so that a repeated bar can become a variant (`arranging.md`). Write a draft with lines `BAR LANE slot:pitch/sixteenths ...` (lanes `rh`, `lh`, `rh2`, `lh2`) and all other lines in pno form, then run `$A2P cells draft.txt > song.pno` and `pno fmt --fix song.pno`.

- `$A2P song work/song.json --draft > draft.txt` starts the draft with `#` lines of facts, not a setting: `# === section (bars) ===` headers from `song.json`, `# BAR tune` with the melody in slot form (each note keeps the sung length that `tune` saved for the same onset and pitch class, including across barlines, capped at the next tune note; else it lasts until the next note in the bar with `?` after the length — check those with `tune` or `peek`; `= N` at the end means the tune of the bar matches bar N, so write a variant), and `# BAR chords` at each chord change. Set the tune of each section as `arranging.md` says, and write your own lines of each bar under its `#` lines; `cells` leaves out the lines that start with `#`. A `tune.json` from before 2026-11-29 has no lengths: run `tune` again.

- It writes each slot line as the bar cells of the grid and copies the other lines.
- Marks after the length (`!`, `x4`, model letters, `^`, `?`) are ignored; pno marks in the pitch stay (`0:F#6:v+4(/2`, `0:~A4/4`). A pno mark after the length (`2:D5/2:st`) stops `cells` with the token named.
- Notes on one slot make a chord: write them as one token, `0:C4+E4+G4/4`, with pno marks in each pitch (`0:C4+E4^m+G4/4`). A note ends where the next one starts. A note longer than the bar goes on with a tie into the next bar of the lane, also a bar that the draft has no line of that lane for.
- Gaps are rests in `rh` and `lh`, one for each beat or part of a beat, and `_` in the other lanes.
- Write the lines of a bar together, in bar order.

**Solo piano: transcribe.** Write what the pianist plays: the notes, voicing, register, figuration and hand split, with velocities that follow the velocities in `raw` (`pno spec 3.5` has the syntax). Do not add, remove or re-voice notes to make a better piece.

**All other recordings, or when the user asks for an arrangement: arrange.** Read `arranging.md` in this skill folder before you write a note. Keep the tune and the bass as detected, and change them only on evidence (`peek`, a parallel bar). Record each change to the tune, the bass or a chord: the report must list them. A tune or a layer moved to another octave is an arranging choice, not a change.

**Mark slurs and articulations** in both cases. The export plays the marks (`pno spec 3.7` has the syntax).

- Slurs over the phrases of the tune. `--phrase` takes a slur of two bars or longer in `rh` as a phrase.
- Articulations: mark only what you can hear (`:st`, `:ten`, `:ac`). Do not mark each note.
- Do not write a `phrase` line or run `pno phrase` unless the user asks for manual phrasing. `--phrase` finds the phrases itself.

### 5. Compare with the recording

`$A2P compare song.pno --song work/song.json` exports the score through `pno` and prints three sections. Run it again after each group of edits: its output is not valid for a score that changed. All rows are in `work/compare.txt`.

| Section | What it prints | What it cannot tell you |
|---|---|---|
| HARMONY | Pitch classes of each beat, score against recording: the mean and the lowest bars. | Nothing about octaves or the melody. It changes little when the right hand changes. |
| NOTES | The count of score notes that no model has, and of strong piano-model notes that the score does not have. It lists only the notes that are there in no octave. It also counts the sung notes of `tune` as model notes. | It is circular: you wrote the score from these models. Use it to find invented notes and forgotten notes, not as proof. |
| MELODY | The tune notes of the song file that are weak in the recording at their onset, as `bar:beat pitch<louder pitch near it`. With `octaves` in the song file, it tests the sung pitch of those notes. Notes whose louder pitch is one octave away are one line of bar ranges: a tune in the wrong octave, or an octave doubling in the recording. | It is not proof. It marks about 1 of 6 correct notes, 7 of 10 notes a semitone wrong and 9 of 10 notes a tone wrong. A low tune below loud harmony is marked more often. |

- MELODY is the only independent test of the tune. Look at each marked note with `peek`, then change the note or keep it. Without `--song`, MELODY tests the top score notes from A4 and cannot see a tune below that.
- `--bars 9,18` adds the pitch-class profile of bars with a low HARMONY value, to see which note is too strong or absent. If a bar matches badly after you add accompaniment notes, an added note is not in the chord of the recording.

### 6. Check the piano writing

`$A2P check song.pno --song work/song.json` prints two classes (all rows in `work/check.txt`):

- **Findings**, with their count:
  - melody notes of the song file that are absent (the score does not strike that pitch at that onset; a repeat merged into the note before counts as absent), below another note (not in the `inner` ranges), or not louder than the notes struck with them;
  - hands that overlap or cross.
  - The line `[0]` names the findings with no rows.
- **Information**, lines that start with `-` and have no count: dead spots (1.5 s or more with no new note) and, with the melody of the song file, the velocity range of the score (one value means that no voice has a level).
- **With `sections`** in the song file, it first prints a line for each section. Compare sections and runs, not single values: the stem notes are rough (step 3).
  - the new notes in a beat of each hand: the build from section to section;
  - how many left-hand bars are a variant of the bar before (the same idea changed: 0.6 or more of the onsets and of the contour shared; a new figure does not count, so bars that alternate two figures give 0), and how many copy it exactly;
  - the most common left-hand rhythm and in how many bars it is (one rhythm in most bars of many sections is one frame for the piece);
  - the level of the mix in dB against the mean velocity of the score: a louder section needs a higher velocity;
  - for each stem with notes in the section, how many of its notes the score strikes (the pitch class within one slot: a layer that you kept has a high count, a layer that you left out a low one), and in brackets the beats of the bar where the score strikes fewer than half of them (a rhythm of the layer that the score does not have).

A count is not a target: do not change the music only to remove a row. The findings are places to look at, not rules. A crossing, a leap, a new figure or a tune below the top note is correct when you intended it; in a solo piano transcription, a finding that matches the recording is correct. Correct only what you did not intend.

- A melody note that is below another note or not louder than its accompaniment needs a velocity change: a `voicing.` level for the lane, `^m` on a tune note inside a chord, or a `vel.` level (`arranging.md`, "Make the tune heard").
- `pno fmt` and `pno check` warn about a span of more than a tenth in one hand, except in a rolled chord (`:arp`, `pno spec 3.8`): roll a wide chord that the hand plays, or split it between the hands.

Then render (`pno render song.pno -o work/page.png`) and look at the pages.

### 7. Export, and each later pass

The user judges by ear and by eye, so each version must reach them as files. After the first version and after each later pass, also when the user did not ask again:

```
pno export song.pno song.mid song.musicxml song.pdf song.mp4 --sound piano.sfz --humanize --phrase --sheet top --colors RRGGBB,RRGGBB
```

- One command writes the four files: the MIDI to listen, the MusicXML for a notation program, the PDF to read and print (through MuseScore), and the video to watch. The MIDI and the video play the same performance.
- The video shows the notes falling onto a keyboard, with the audio of a sampled piano. It needs an SFZ piano: use the one that the user gave before; if you do not know one, ask the user one time for its path. Choose the two colours for the character of the recording, as the `pno` skill says (step 7). A video takes about half a minute for each minute of music.
- `pno export` prints `wrote` for each file, and names each file that it cannot write, for example one that a player has open. Export that file to a new name and tell the user.
- `--humanize` prints its seed; give it to the user (`--seed N` repeats the performance). Use `--phrase` with no amount: a larger amount is for phrase marks that the user wrote.

For each later pass:

1. Before the pass, copy the score (`cp song.pno work/v1.pno`, then `v2`, ...), so that the user can go back.
2. Run `check` on the copy and on the new version, to get a before and after table.
3. After the pass, `diff` the `rh` lines against the copy: a re-voicing pass can remove a melody correction from an earlier pass without any check failing.
4. If the pass moves the tune, write a new `song.json` for the new version, and run `check` on the new version with the old file one time: it shows which melody notes moved.

After each version, write `work/notes.md` for the next pass: the current version number (`v1`, `v2`, ...) and prior user feedback/changes, the form with its bars and macro dynamics/arc, the layers of each section and the piano voice of each, grid `--set` fields and any bar offset between `song.pno` and `work/grid.json`, each change to the tune, the bass or a chord, accepted `check`/`compare` findings and why they were kept, open doubts, and the export command with its seed and colours. Then a later pass can start in a new session from `song.pno`, `work/song.json` and `work/notes.md`. That session does not have the evidence of the first one: it runs the views again only for the bars that the pass changes.

### 8. Report

Give the user, in this order:

- the names of the exported MIDI, MusicXML, PDF and video files. You cannot hear the result; their ear is the last test;
- the tempo, meter, key, number of bars, which grid you used, and what the recording is (a solo piano, or an ensemble that you arranged, and for which difficulty);
- the HARMONY mean and the lowest bars, and the before and after table of `check` (for the first version: the first `check` run against the last one);
- each place where the tune, the bass or a chord differs from the recording, so that they can undo it;
- the notes you are least sure of.

## Limits

Known failures:

- Slow, free piano playing: the notes were correct, but the tracked grid was not. The tracker changed between two beat levels.
- The beat level and the first beat of bar 1 are often wrong. The grid fields correct most of them; some need `shift`, and a few grids no field corrects.
- A sung tune (`tune`): a `^` note can be one or two slots early, and a note reached by a step up with no gap one or two slots late. A repeated syllable on one pitch with a soft consonant stays one note. Backing vocals that the lead-voice model keeps give octave errors.
- A synth bass can go to the `other` stem. Then the bass field and the `bass` line are poor, and nothing detects it: compare the bass field with the low `roll` notes.
- Drums can leak into a bass stem with a sparse bass part: then about half of the line is false (the bass field of the bar stays correct).
- Velocities come from `backing.wav`, so a song with a voice and drums has fewer `!` notes.
- Bars of another length: no false one in the tests. `grid` does not find a section in another meter (it finds only the net move: give the section with `bar=A-B:n`), a 2-beat bar when the tracker marks half bars as downbeats, or a change when the tracker keeps its bar phase.
- Not tested: a pickup, swing, compound meters for `tune`, an upright bass.

Tell the user when a song is outside the tested range.
