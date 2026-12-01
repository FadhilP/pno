---
name: pno
description: Read, edit and check piano scores in the `pno` text format with the `pno` CLI. Use it when a task changes notes, rhythm, voices, dynamics or structure of a piano score, or when a MusicXML, .mxl or .mscz piano file must be edited.
---

# pno

A `pno` file is a piano score as text: one line for each bar and lane. A text edit of a line is a score edit.

## Workflow

1. A MusicXML, `.mxl` or `.mscz` file: `pno import score.musicxml` writes `score.pno`. The report lists what the format does not keep.
2. Read only the bars you need: search for lines that start with the bar number (`^9 `). A pickup bar is bar 0.
3. Before you change the music, look at it. `BARS` is a range or a list (`9-10,13-14`); without it, all bars. `check`, `sound` and `analyze` take a list. `render`, `export --bars`, `bars` and `transpose` take one range only (`9-14`).
   - `pno sound score.pno 9-10,13-14`: the pitches of each hand at each onset (`lh ... | rh ...`). A `~` after a pitch is a note that sounds from before. `--pedal` adds the notes that the pedal holds (`*`). `--velocity` adds the MIDI velocity of each new note (`C5@80`), to check the balance of the hands. Set the balance with `@ vel.rh=-8` (a lane level) and `@ voicing.rh=-12` (each chord note softer than the main note: top in `rh`, bottom in `lh`, or the pitch with `^m`), not with `^v` on each chord pitch (`pno spec 3.5`).
   - `pno analyze score.pno`: the chord of each beat, strong dissonances that sound together a beat or more (`--all` adds the mild ones) between the hands and of an inner or bass note with a note that the pedal holds (pedal blur; the tune can step under the pedal), and bars that repeat an earlier bar.
4. Edit the lines with `pno set` (see below). If you edit the text in another way, read the result: a `sed` with no match changes nothing and says nothing.
5. `pno fmt score.pno` until it prints `ok: N bars, M warnings`. It writes the canonical form (column padding too), then checks the full file. If the file does not parse, it writes nothing. `pno fmt --fix score.pno` also splits each `-` run that is not one written value into tied notes, and numbers the bars again in sequence. Each error gives the bar, the lane and the cell; most give a correction. Warnings (hands cross, a wide span in one hand, a note outside the piano, a staccato that the pedal holds, a dynamic inside a hairpin, a staccato on a note that ties on, an accent on a tied note, "a tempo" with no change before it, a tempo change inside another) do not stop the work, but read them and fix the ones that are mistakes. For a held staccato, lift the pedal before the key goes up, or remove the staccato.
6. Render one time, after the edit, if the look matters (beams, voices, marks): `pno render score.pno 9-14 -o bars.png`, then look at the image. Line breaks in a range render are not the line breaks of the score; for the page layout, use `pno render score.pno`.
7. Export: `pno export score.pno OUT...`. The extension of each output selects its format; one command can write several, for example `pno export score.pno out.mid out.musicxml out.pdf out.mp4 --sound piano.sfz --humanize --phrase --sheet top`. MIDI, audio and video then play the same performance.
   - Default: add `--humanize` and `--phrase` when the outputs include MIDI, or audio or video with `--sound`. They apply only to that output, and the command stops if no output uses them. With them, each audio output needs `--sound`: MuseScore audio plays only the notation. Add `--sheet top` when the outputs have a video. Leave one out only when the user asks.
   - MusicXML and MIDI are direct. PDF, PNG and SVG go through MuseScore and show no pedal marks; MusicXML, `.mxl` and `.mscz` keep them, and the pedal still plays. `pno render` shows the pedal marks.
   - Audio (`.wav`, `.mp3`, `.flac`, `.ogg`) and video (`.mp4`, falling notes on a keyboard) need `--sound piano.sfz` (sfizz and ffmpeg). They play in a hall reverb; give the user the `sound:` and `reverb:` credit lines that the export prints, for the video description. `--no-reverb` plays dry, only when the user asks.
   - Video colours: `--colors RH,LH` in hex. Choose two colours whose mood fits the music. Any hue is free, violet too, but not grey or black. Each colour needs a contrast of 4.5:1 or more on the dark background, and the two must be easy to tell apart. Without `--colors`, `rh` is green and `lh` is blue.
   - Video background: `--background FILE` (a picture or a video) only when the user gives a file. Over a bright background, prefer light colours. `--background-level LEVEL` (0 to 1, default 0.45) sets its brightness; use it only when the user asks for a brighter or darker background. `--pedal-level LEVEL` (0 to 1, default 0.38) sets the opacity of the pedal lines; use it only when the user asks.
   - Video size: 1920×1080 by default; `--resolution 2k` gives 2560×1440, only when the user asks for it.
   - `--humanize` adds small changes of timing and velocity and a final ritardando, and plays the melody (`^m` in the upper staff, else the top note of `rh`) and the bass (the lowest `lh` note of each beat) 6 louder; a note with its own `:v` or `^v` gets none of this boost, so its offset is the whole change. It prints its seed; `--seed N` repeats the performance. `--bars 9-14` plays only those bars. Tempo words such as "rit." and "a tempo" always play.
   - `--phrase` shapes each phrase with tempo and velocity (`--phrase=2` doubles the curve). It finds the phrases itself, or reads them from a `phrase` lane: `/` starts a phrase, `//` a section, `breath` and `caesura` start a phrase and are drawn (`pno spec 3.5`). Write a `phrase` lane or run `pno phrase` (it writes the found phrases as marks, with the reason for each) only when the user asks for manual phrasing.

`sound`, `analyze`, `render` and `export` stop with the errors of `check` if the file has errors. `pno check score.pno 9-10` shows only the messages of bars 9-10, but prints `ok` only if the full file is correct.

Structural edits: `pno bars insert|delete|copy` and `pno transpose`. To change bars, prefer `pno set score.pno '9 lh | C3 | - | - | - |' '9 rh2 | ...'`: each line replaces the line with the same bar and lane, or adds that lane to the bar, and the command prints the changed lines. `pno set` takes bar lines only. Edit a header `@` line (a line with no bar number, such as `@ vel.rh=-8`) in the text. A bar `@` line (`9 @ vel.rh=-8`) is replaced as a whole: write again each value of it that you keep. The file must be formatted (`pno fmt`) and correct; these commands write it only if the result passes `check`.

## Grammar

```
@ format=1
@ key=C

1  ped*   | P | - | - | - |
1  rh     | E5 | - D5 | C5 B4 | - |
1  lh     | C3 G3 | E4 | A2 E3 | C4 |
1  rh.dyn | p | _ | _ | _ |
```

- A line is `<bar> <lane> | cell | cell | ... |`. A cell is one beat of the time signature: a quarter in 4/4, a dotted quarter in 6/8. With no `@ time=` line the time is 4/4.
- The tokens in a cell share the beat equally: `| C4 D4 |` is two eighths in 4/4. A plain cell has 1, 2, 4, 8, 16, 32 or 64 slots; a dotted cell has 1, 3, 6, 12, 24 or 48.
- Pitches are absolute: `Bb2`, `C#5`. A chord is one token: `C4+E4+G4`.
- `-` continues the note before it. The full run must be one written value; `check` tells you if not.
- `~` before a pitch ties it to the same pitch before it. Across a barline a held note needs `~`, not `-`: `| ... C5 |` then `| ~C5 ... |`.
- `r` is a rest, `R` a rest for the full bar, `_` is nothing in that voice or lane.
- `_C5` is a note that sounds and is not drawn; `C5:v0` is a note that is drawn and does not sound.
- Lanes: `rh` and `lh` are the first voice of each staff; `rh2`, `lh2` are more voices. Marks: `rh.dyn` (`p`, `mf`, `sfz`, or a text: `"cresc."`), `rh.hp` (`<`, `>`, `-`), `rh.txt` (`"dolce"`), `tempo`, `ped` and `ped*` (`P` press, `C` change, `H` half pedal, `-` hold). `ped*` repeats in each bar after it.
- Token marks: `:st` staccato, `:ac` accent, `:ten`, `:ferm`, `:arp` (ends on the beat; `:arpb` starts on it). Slur: `(` after the first note, `)` after the last. Two slurs on one note: `C5:su((d` (`:su` is the outer slur, `d` the inner one).
- Tuplet: `3[C4 D4 E4]` in one slot or cell.
- Accidental signs follow from the key and the bar, as in printed music. Write the pitch only.

For other notation, `pno spec 3.7` prints one section of the format: 3.2 grid rules, 3.3 lanes (clef, ottava, tempo, pedal), 3.4 presentation overrides (stems, small notes, cross-staff), 3.5 playback (velocity, offsets), 3.6 meter and bars (pickups, cadenzas), 3.7 marks, spans and lane tokens (grace notes, trills), 3.8 structure and header (repeats, voltas), 3.9 canonical form and errors, 3.10 symbols, 3.11 examples, 3.12 what version 1 does not have.
