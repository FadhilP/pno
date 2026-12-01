# Playback and export

The user-facing rules of playback are in the README section "Playback". This document shows how the code does it.

## Export dispatch (`main.rs`)

`pno export FILE OUT...` can write several files in one run. Each output file gets a kind from its extension (`output_kind`):

| Kind | Extensions | Made from |
|---|---|---|
| `Midi` | `.mid`, `.midi` | The performance without a release tail |
| `Audio` | `.wav`, `.mp3`, `.flac`, `.ogg` | With `--sound`: the performance with a release tail, through sfizz. Without: MusicXML through MuseScore |
| `Video` | `.mp4` | The performance with a release tail (needs `--sound`) |
| `MusicXml` | `.musicxml`, `.xml` | MusicXML with pedal marks |
| `ScoreFile` | `.mxl`, `.mscz`, `.mscx` | MusicXML with pedal marks, through MuseScore |
| `Notation` | every other extension (PDF, PNG, SVG) | MusicXML without pedal marks, through MuseScore |

1. The Export arm checks the options against the kinds (for example, `--colors` needs a video, and `--humanize` needs MIDI, audio or video).
2. It builds each shared product only once, and only if an output needs it: the plain performance, the performance with a tail, the MusicXML with pedal marks, and the MusicXML without them (`Sources`).
3. `export_one` writes each file. A failed file is reported, and the other files are still written. So MIDI, audio and video of one run play one performance.

## The performance (`perform.rs`)

`perform(analysis, options)` returns a `Performance`: the played notes (`Played`: on, off, key, velocity, staff), the pedal, the tempo map, the meters and the bar times. `Options` has `humanize` (off or a seed), `shaping` (off or `--phrase` amount), `bars` (a range), `player` (`MidiFile`, or `Sfizz`: the release time after the last note and the half pedal value of Accurate-Salamander) and `timing` (`Performed`, or `Notation` for `inspect`: only the tempo marks and the fermatas on notes and rests, as MuseScore plays the MusicXML; it does not play tempo words, breath marks, caesuras or barline fermatas).

The stages, in order:

1. **Play order.** `play_order` plays out repeats, voltas and jumps. After a jump, repeats do not play again, and each volta plays its last ending.
2. **Phrase arcs** (only with `--phrase`). `Arcs` gives a tempo and velocity curve for each phrase.
3. **Tempo map.** Tempo marks, tempo words (`rit.`, `accel.`, `a tempo`, `Tempo I`), fermatas and pauses become a map from score time to ticks. A fermata holds from the last onset under its note (`fermata_from`); with `Notation` timing, as MuseScore plays it, the whole note.
4. **Window.** With `--bars`, only that range plays, with the tempo in effect there.
5. **Notes.** `leaf_notes` makes the raw notes of each written note, with grace notes and notes after. The velocity comes from `Analysis::velocity`, before any timing change.
6. **Ties.** `join_ties` joins tied notes.
7. **Figures.** `play_figure` plays ornaments and tremolos. Each ornament note after the first is softer.
8. **Timing.** `timed` adds the attack offsets, spreads arpeggios so that they end on the beat, or start on it with `:arpb` (each step 40 ms plus 6 ms a semitone, at most 130 ms), and, with `--humanize`, changes timing and velocity a little (the onsets drift as 1/f noise, `Pink`, that both hands share, plus a small shift for each hand) and plays the melody (`^m`, else the top note of the upper staff) and the bass (the lowest note that the lower staff starts in each beat) louder, except a note with `:v` or `^v`. Then a louder note of an onset sounds earlier than the softest one, by the difference of their key-to-string times (`travel_ms`). Below mf (68), the velocity changes of `--humanize` and `--phrase` are in proportion to the velocity, down to half (`at_level`).
9. **Overlaps.** `remove_overlaps` merges two strikes of one key that are very near, and else cuts the earlier note just before the next one.
10. **Pedal.** The pedal lanes become CC 64 events. Each press comes 60 ms after its beat (`PEDAL_CHANGE_MS`), after the keys that end on that beat are up, so a new pedal does not catch them; at a change the lift is on the beat: 127 for a full pedal; for a half pedal (`H`), 64 in a MIDI file and 50 for sfizz.11. **Tail.** For audio and video, the release time of the last notes is added, because sfizz stops at the end of the MIDI.

## MIDI (`midi.rs`)

A format 1 file with three tracks: a conductor track (tempo and time signatures), `rh` and `lh`. Both staves use one channel, so the pedal holds both. Note-offs have velocity 64. At one tick, note-offs come before controls, and controls come before note-ons.

## Audio (`audio.rs`)

`render` writes the MIDI to a temporary file and runs `sfizz_render` with the SFZ instrument (`PNO_SFIZZ`, else the `PATH`). Unless `--no-reverb`, `render` writes the built-in impulse response (`ROOM_IR`, the Brahmssaal) to a temporary file, and `graph` convolves the WAV with it (`afir`, after cutting its leading silence), mixes it in `WET` below the dry sound and cuts the treble a little (`TONE`). `level` measures the loudness with ffmpeg's `ebur128` filter and sets it to -14 LUFS, with `alimiter` below -1.5 dBFS (at most 8 dB of limiting, so a sparse piece can stay below -14 LUFS; 300 ms release, so loud chords do not pump), then writes 16-bit PCM with triangular dither. `trim` cuts the silence at the end. After the export, `pno` prints the credit of the reverb and, from a `// credit:` line of the SFZ file (`sound_credit`), the credit of the samples. It converts other formats with ffmpeg (`PNO_FFMPEG`).

## Video (`video.rs`)

`render` draws each frame (falling notes, a keyboard with the held keys lit, bar lines, the pedal) and pipes raw RGB frames to ffmpeg (H.264). The sizes in pixels are for a frame of 1080 rows; `Size` scales them to the frame of `--resolution`, the glow cells to a whole number of pixels, and `sheet.rs` draws the page at a DPI scaled the same way. The pedal marks (the band, the press line and the strip above the keyboard; the lines at `--pedal-level`, else `PEDAL_LINE_TINT`) are left out where a falling note covers the frame (`cover_notes`), so they stay behind the notes. The frames are drawn on several threads (`draw_all`) and written in order. Each frame starts from the background: `BACKGROUND`, or with `--background` a frame from a second ffmpeg that scales, darkens (to `--background-level`, else `BACKDROP_LEVEL`) and loops the picture or video (`Backdrop`). The glowing parts (note outlines, the hit line, key beams, sparks) go to a separate light layer (`Light`); it is added to the frame together with a blurred copy at a quarter of the size, after the sheet band is drawn, so lit notes on the sheet glow too. Every effect is a function of the time only: a key's light comes from the time since the press and the release (`level`), and the sparks from a hash of the note index (`random`). `mux` adds the audio (AAC), delayed by the lead-in of the video. The video goes on `TAIL` seconds after the end of the music; silence pads the audio to that length. The audio and the frames render at the same time in two threads.

With `--sheet`, `sheet.rs` adds a band with the score as one line of music. `marked` removes the line and page breaks of the MusicXML without a title frame, and gives each group of notes and rests (with stems, accidentals and the signs on them; `note_signs`) and each tie a colour code: the codes are numbered through the score, and code n gets `#80xxxx` with xxxx = n % `MARK_CODES` in hex. The codes stay below `#808080`, so no code is a grey that MuseScore draws. The notes of a bar whose count of onsets differs from the performance stay black and do not light. One MuseScore run (a job file) writes the measure boxes (`.mpos`), the note columns (`.spos`) and the page (SVG) on a page `INCHES_PER_BAR` wide per bar whose last system is not stretched (`lastSystemFillLimit` 1). If the score still takes more than one line, it runs again on a page as wide as the measures of that layout. `page_shapes` reads the `path` and `polyline` elements of the SVG page (the colour of each is exact) and `draw_system` fills them with `tiny-skia`, at the scale that fits the line in the band: ink alpha, the ink of notes, and the note id of each pixel (the id of the shape that covers it most). MuseScore draws a trill sign and its line without our colour; `light_trills` gives them the id of the note head below the sign. It also draws the flag of a note without colour; `light_hooks` gives it the id of the stem it touches. A beam has no colour either; `light_beams` splits it at the halfway points between the stems that reach it, and each part takes the id of its stem, so the light moves along the beam. A tie lights while the note it ties to sounds. Each mark (`direction_marks`: a dynamic, "cresc." or "dim." words, a hairpin, a tempo mark as the import reads one) has a code of its own; it lights until the next onset of its measure, then glows at `HELD_GLOW` while it is in effect (`MarkKind`). Of a tempo mark with words and a metronome mark, only the metronome mark lights: MuseScore draws the words as the first shape of the `Tempo` element, and `page_shapes` leaves it unlit. Tempo words with no metronome mark light only up to `TEMPO_WORDS_LIT` characters. Below the keyboard the band draws dark paper at 60 % opacity and dims the light under it by the same amount; at the top there is no paper, and the light of the falling notes under the band is cut to `NOTES_UNDER_SHEET`, rising to full over the last `BAND_EDGE` rows. Both are done before the light layer is added. The line stands still while the cursor moves; when the cursor passes `TURN_AT` of the frame width, or leaves the frame at a repeat, it jumps so the cursor is at `LAND_AT` (`views`). All ink shows at `DIM_ALPHA`. The pixels whose note id is that of an onset that plays show in full, in the colour of their staff (upper or lower half of the line), and give off light through `Light::emit`, as a lit key does; an onset stays lit until the next anchor, then fades over `NOTE_FADE`. The cursor follows the performance, not MuseScore's timing: each played bar maps to its written measure, and the written onsets of the bar map to the note columns of the measure, in order. The times come from the tempo map of the performance, so rubato, fermatas, repeats and `--bars` move the cursor too. If the number of onsets and columns of a bar is not the same, the cursor moves in a line across that bar and its notes do not light; other bars are not changed (`sheet::anchors`).

## MusicXML (`musicxml.rs`, `musicxml/`)

- **Export.** `musicxml::export(analysis, scope, pedal_marks)` writes one measure for each bar: attributes, notes and chords, notations, directions, tempo, and the pedal (only with `PedalMarks::Show`).
- **Import.** `musicxml::import` reads the file (`read`), builds the `.pno` model (`build`), fixes ties, slurs and velocities, writes the canonical text (`fmt::format`), and parses the result again to verify it. It returns the text and a report of each dropped element (`import/report.rs`).

## MuseScore (`render.rs`)

`find_musescore` uses `PNO_MUSESCORE`, then the `PATH`, then the standard install places. `convert` first deletes old output files, because MuseScore reports success when it cannot replace a file. Then it runs MuseScore and collects the output (one file, or numbered pages). `pno render` and the PDF, PNG, SVG, `.mscz` and audio exports use it. `convert_all` makes several outputs of one input in one MuseScore run, for the video sheet.
