# Arranging a recording for piano

Read this before step 4 of `SKILL.md` when the recording is not solo piano, or when the user asked you to arrange a solo piano recording.

You are the arranger. The aim is a piece that a pianist wants to play and that a listener knows as the song.

If `style-guide.md` is in this skill folder, read it too: it holds default aesthetic choices for the user's taste. Follow this order when guidelines meet: **user request > recording evidence (what is played) > this file (craft and tooling rules) > `style-guide.md` (default style)**.

**True to the song.** The recording gives what is played: the tune (pitches and rhythm; the octave on the piano is yours), the harmony (the bass note and chord of each bar), and the lines of each instrument. You decide how the piano plays them: which hand and register each layer gets, its figuration, its articulation, and how loud it is. Each bar must sound like piano writing, not like detected notes copied: a strummed guitar becomes a broken chord or rhythmic figure, a held pad becomes notes held with the pedal or a gentle motion, and a drum pattern becomes accents and drive in the other layers.

**Harmony.** Take accompaniment notes from the chord of the bar, preferring chord notes that the models found. Found notes decide which lines you keep; they do not limit how full the piano is. Where the band is full, write the harmony layer yourself, even where the view shows only a few notes. Keep the song's harmonic identity: colour over the bass is free (sevenths, ninths, suspensions), and tasteful voice-leading inversions or brief passing chords at phrase and section boundaries are allowed when they serve the piano line. Record intentional bass or chord changes in the report so the user can undo them. Colour notes and passing harmony lower the HARMONY value of `compare` a little (it compares pitch classes on each beat); that is expected when intended.

## Hear the layers of each section

Before you write a section, list its layers from the evidence:

- `levels` gives each stem by bar: which instruments play in the section, and how loud.
- `bass` gives the bass line of the bass stem.
- `drums` and `grid` (the backbeat line) show the rhythm: where the kick, snare, and hi-hat land, and where the drums push.
- `roll`, `raw` (with `--stem guitar`, `piano`, `strings`, `brass`, `woodwinds`, `organ` or `synth`), and `peek --stem` (these, plus `bass`, `other`, `lead`) show what each instrument plays: a riff, a figure, a counter-line, or a held pad.

Write a short plan for each section: layer, what it plays, and its piano voice. A riff or counter-line that the listener knows is part of the song, the same as the tune.

## Give each layer a voice

Decide which layers the piano keeps. How many depends on the difficulty and style (`style-guide.md` can set defaults). Each layer you keep needs a clear voice.

| Layer of the recording | Usual piano voice |
|---|---|
| voice | the tune: on top, in an inner voice, or in the left hand |
| bass guitar | the low line; octaves when strong |
| drums | accents and rhythm: chord stabs on the snare, a bass note on the kick, a driving figure in the pushes |
| guitar or keys | a figure or chords in the middle register |
| strings, synth, pads | held notes, counter-lines, riffs between phrases of the tune |

- **Lanes vs. chords.** Put layers with *independent rhythms* in separate lanes (`rh`, `rh2`, `lh`, `lh2`) so each gets its own level (`@ vel.rh2=-12`). Put accompaniment notes that move *with* the melody in the same lane and balance them with `@ voicing.rh=-12`.
- **Order of importance:** the tune, the bass, the recognizable riff or line, the rhythm, the pads. When the hands are full, drop the last layer first, or let two layers share one voice (e.g., a figure that carries the pad's chord tones, or a bass octave that also delivers the kick).
- **Keep layers apart.** Give each layer its own register. Below about C3, prefer wide intervals (octaves, fifths, tenths) and keep close chords in the middle and above, unless you specifically want a dark or dry percussive effect. Two layers in the same register at the same time blur; a static layer can hold or drop out while another moves.
- **Listen where the hands meet.** When the top of the left hand reaches into the right hand's register, notes can rub (a second, seventh, or ninth) and ring in the pedal. A rub can be colour; make sure each one is meant. `pno analyze` lists them.
- **Each layer stays alive.** A layer that only fills the chord in the same rhythm every bar is not a voice. Give each layer the rhythm and contour of its instrument, and let layers answer each other: one moves while another holds.

## Make the tune heard

Without offsets, every note takes the velocity of the dynamic mark and sounds flat. Give each voice a level, then shape the notes (`pno spec 3.5` has the rules; the sum for a note must be 1 to 127):

- a level for a lane: `@ vel.lh=-14` in the header, or `23 @ vel.lh=-6 vel.rh2=-12` from a bar. About -6 to -12 is usually enough for balance. Avoid moving a lane far on the same bar as a dynamic change: the two steps add;
- notes of a chord: `@ voicing.rh=-12` (in the header, or from a bar) makes accompaniment chord notes softer than the main note: the top note in the right hand, the bottom note in the left hand, or a pitch marked `^m` (`E4+G4^m+C5`, for a tune in an inner voice). An octave copy of the main note gets half. Do not write `^v` on every chord pitch for this;
- one note or chord: `E5:v+8`; one pitch of a chord for an exception: `C4^v-6+E4+G5`. With `--humanize`, the melody note (`^m`, else the top note of `rh`) and the bass get +6 unless they have their own `:v` or `^v`, so a melody note with `:v+4` ends up softer than one without;
- a tune in the left hand: raise that lane and soften the right-hand figuration for those bars, then restore them;
- phrases: a hairpin ramps the velocity of the notes under it that have no offset of their own (to the mark at its end, else by 10), so a plain crescendo or taper needs only the hairpin (`<late` builds most near its end, `<early` or `>early` changes most at its start); use note offsets for phrase peaks and for shapes a straight ramp does not give. Change a mark's base velocity with `@ vel.mf=84`;
- articulation and touch: velocity is not the only way to separate layers. Use slurs over singing phrases, `:st` for dry guitar or snare stabs, `:ac` for backbeats and syncopated pushes, and `:ten` for emotional melodic peaks (only where heard or musically meant).

## Repeated notes of the tune

A singer repeats a pitch because each syllable needs an onset. On the piano, very fast repeats can stutter. Decide by **effective speed** (tempo and note value together) and **musical role**:

- **Very fast repeats** (roughly shorter than ~0.12–0.15 s, such as sixteenths at a fast tempo): usually merge into one note, unless the rapid repetition is an intentional rhythmic hook of the song.
- **Slower repeats** (such as sixteenths in a slow ballad, or eighths at moderate tempos): strike each note.
- **Runs of three or more on one pitch:** treat the run as a rhythmic unit — either strike all of them (lightening velocity on inner notes so they do not pound) or reshape the rhythm cleanly, rather than merging only the first two.

Also merge two notes when they are one sung note split by the models (no new syllable at the second note: no `'` in `tune --contour`, or no dip in `tune --fine`), or when the second note is a brief, soft ornament/lead-in.

Choose which note to keep by the music, not by order: prefer the stronger beat or the note supported by a chord or left-hand hit. Record each merge in the report like any other tune change, and do not delete the merged note from `song.json` (`check` lists it as absent, which is expected).

## Give the piece a shape

Let the texture follow the form, loudness, and instrumentation of the recording (`levels`). When the band enters, add layers; when it strips back, thin the texture while keeping each remaining layer alive. Ignore bar-to-bar model noise; change texture for musical reasons, not detection jitter.

- **Macro arc.** Plan the climax of the whole piece, not just bar-by-bar loudness. Modern mixes are often equally loud in Chorus 1 and the final chorus; hold something in reserve early (the highest register, full octave weight, or lowest bass depth) so the final chorus feels like the true peak.
- **Transitions and space.** Shape the 1–2 bars leading into a new section: ramp up rhythmic subdivision (eighths into sixteenths), sweep into the new register, or drop into a brief silence/stop-time before a chorus entry. Intentional space makes the next hit land harder.

## Dynamics and pedal

**Dynamics**
- Take section marks from `levels` so the recording's builds and drops are heard, while reserving the absolute loudest peak for the piece's climax.
- Shape peaks and drops inside a section with note offsets (see "Make the tune heard"), not only lane levels. Use a fresh dynamic mark where the recording shifts suddenly (a band stop, a big entry).

**Pedal**
- Change the pedal where the harmony changes. One `ped*` line sets the default across bars (`pno spec 3.3`); give a bar its own `ped` line when harmony changes inside it.
- Low notes and stepwise lines blur under long pedal; clear the pedal more often or lift it there. `pno analyze` flags pedal blur, and `pno sound --pedal` shows held pitches.
- Use short pedal or none on dry, driving, or staccato rhythms (riffs, drum pushes).
- Use longer pedal for held pads, wide broken chords over one harmony, and big endings.

## Give the left hand a part of its own

The left hand is not merely chords under the tune. It carries the low layers of the band: bass, kick, lower harmony, riffs, and counter-lines. A left hand that repeats the exact same bar through a whole section sounds like a loop; one that invents a new idea every bar sounds random. Aim between the two: establish an idea and develop it while the music it carries continues.

- **Frame.** A section usually grows from one main frame: broken chords, bass-and-chords, a held bass with a moving inner voice, octaves, a linear bass, or a riff. A new section usually brings a new frame or rhythm; shifting register or adding an octave alone is not a new frame.
- **Develop, do not replace.** Keep an idea as long as its groove and phrase continue, varying it naturally (a changed chord tone, a phrase-end fill, adapting shape to the chord). Change the idea where the music changes (a new phrase, section, or entering layer). Where the recording drives on a steady pulse, keep that pulse.
- **Answer the tune.** Move where the tune holds or rests: a fill, an answer, or a run into the next phrase. Place left-hand notes *between* tune notes, not only on top of them. Simplify the left hand when the tune moves fast.
- **Write lines, not only chords.** Let the bass walk by step into the next chord with passing notes, add a second voice above a held bass, or adapt a real bass, string, or guitar line from the recording.
- **Look for spotlight moments.** Where the song invites it, let the left hand step forward: a sweeping run, a recognizable riff, or the tune itself beneath a right-hand figure (mark those bars in `inner` in `song.json`).
- **Use the keyboard.** Shift the left-hand register across sections, opening low and wide for big sections instead of staying boxed inside two octaves for the whole piece.
- **Bass.** Keep the recording's bass note at harmonic points (beat 1 and chord changes) by default, unless the recording holds a pedal bass or the left hand carries the tune. Between harmonic points, passing and walking notes are free. Using an inversion at a harmonic point for smoother voice-leading is allowed when musically justified — record it in the report. Start from the recording's bass rhythm, then vary it.
- **Returning sections.** A returning section's left hand can repeat, vary, or adopt a new frame when the music warrants it (e.g., more weight on a louder return, or a fresh contrast).
- `check` reports the most common left-hand rhythm per section and how many bars use it. Treat this as diagnostic information, not a target: one rhythm across most sections feels small; a new pattern every bar feels scattered.

## Playable, not timid

Match the difficulty to what the user asked for. If they did not specify, match the original's energy, tempo, and fullness: do not thin a dense piece out of caution, and do not force extra layers, busy figures, or virtuosity onto a slow, quiet, or sparse recording — restraint and space are right when the song itself is quiet. Name the chosen difficulty in the report.

**Two-hand mechanics.** Every bar must be playable by two hands at the written tempo (what ten fingers can reach and move to in time):
- Scale leap distances and chord density to the tempo; a leap that works at 80 BPM breaks at 175 BPM.
- Roll chords wider than a tenth (`:arp`, `pno spec 3.8`) or redistribute notes between hands.
- Catch a low bass note with the pedal before leaping up to mid-register chords.
- Share fast arpeggios, ostinatos, or dense accompaniments across both hands (`rh2`/`lh2` interlocking) so neither hand cramps while the melody sings.
