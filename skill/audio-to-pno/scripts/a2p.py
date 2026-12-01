"""Evidence and checks for a piano transcription of a recording into pno. The workflow is in SKILL.md."""
import argparse, json, math, os, re, subprocess, sys, tempfile
from collections import Counter
from fractions import Fraction
from pathlib import Path

import numpy as np

SR, HOP, LOWEST_MIDI, BINS = 22050, 512, 24, 84
NAMES = ['C', 'C#', 'D', 'D#', 'E', 'F', 'F#', 'G', 'G#', 'A', 'A#', 'B']
MAJOR_KEYS = ['C', 'Db', 'D', 'Eb', 'E', 'F', 'Gb', 'G', 'Ab', 'A', 'Bb', 'B']       # pno key names with the fewest signs; Gb as its relative Ebm
MINOR_KEYS = ['Cm', 'C#m', 'Dm', 'Ebm', 'Em', 'Fm', 'F#m', 'Gm', 'G#m', 'Am', 'Bbm', 'Bm']
STEP = {'C': 0, 'D': 2, 'E': 4, 'F': 5, 'G': 7, 'A': 9, 'B': 11}
PITCH = re.compile(r'([A-G])(#*|b*)(-?\d)')
RANGE = r'\d+(:\d+(\.\d+)?)?(-\d+(:\d+(\.\d+)?)?)?'
RANGES = re.compile(rf'{RANGE}(,{RANGE})*')
MELODY_KEY = re.compile(r'[1-9]\d*:[1-9]\d*(\.\d+)?')
DRAFT_LINE = re.compile(r'\s*(\d+)\s+((?:rh|lh)\d*)(\s[^|]*)?')
LANE_LINE = re.compile(r'\s*(\d+)\s+((?:rh|lh)\d*)(?:\s|$)')     # a draft line or a pno line of a voice lane
BAR_LINE = re.compile(r'\s*(\d+)\s')
SLOT_NOTE = re.compile(r'(\d+):(.+?)/([1-9]\d*)(\S*)')    # slot:pitch/sixteenths as roll and tune print it, with their marks after it
STRONG = 85          # piano-model velocity that marks a prominent note
MELODY_FLOOR = 69    # with no song file, the tune is the top score note from A4
MODELS = {'t': ['tk'], 'p': ['pt'], 'b': ['bp']}      # the letter of a model in the output, and its note files
AGREE_S = 0.08       # two models have the same note when their onsets are this near
SOLO_SHARE = 0.95    # solo_share: solo piano tests .888 or more (5 of 19 below this), renders without solo piano .94 or less; 11 of 164 pop clips .95+
SOLO_MIN_NOTES = 50  # notes that pt and bp agree on: solo piano tests 142 or more; 7 of those 11 pop clips 22 or fewer, the others 84 or more
# stem-level solo piano check (19/19 solo piano tests: piano >= .974, other stems <= .111; 76 RWC & 162 MulTTiPop band/duo clips: other stems >= .415)
SOLO_PIANO_RMS, SOLO_OTHER_RMS = 0.90, 0.20
BEAT_MODEL = Path.home() / '.cache' / 'audio-to-pno' / 'beat_this-final0.ckpt'
MD_BEAT_MODEL = BEAT_MODEL.parent / 'md_beat_this-run1.ckpt'
# the lead voice without backing vocals: in 24 pop songs it gave `tune` 3 points more than the vocals of demucs
LEAD_MODEL, LEAD_MODEL_DIR = 'bs_roformer_karaoke_frazer_becruily.ckpt', BEAT_MODEL.parent / 'separator'
# guitar.wav and piano.wav, and the model that reads each: in 12 RWC songs this split gave piano notes F .81 (bp on the demucs
# other stem .39, Transkun on backing.wav .55, htdemucs_6s .40) and guitar notes F .39 (.34; htdemucs_6s .34)
PARTS_MODEL = 'BS-Roformer-SW.ckpt'
SW_PARTS = ('guitar', 'piano', 'other')
# bp notes of more stems, in 24 RWC songs: note F of the instrument family / share of the seconds without it where the stem plays.
# The other stem of SW: strings .18 / .57, brass .16 / .86, woodwinds .20 / .77, synth .28 / .58 (htdemucs other: .06-.16 / .96-.98).
# strings: gilliaan bowed strings v2 on src.wav (CC BY-NC-SA 4.0) .22 / .22, but it misses quiet parts; Mega 53 (no licence stated): brass .21 / .06 (5 songs),
# woodwinds .39 / .05 (3 songs), organ .10 / .18 (htdemucs other .05 / .98), synth .25 / .09. With the gate of audible_notes, F of
# strings .27, brass .55, woodwinds .66, organ .14, synth .30
LAYERS = ('strings', 'brass', 'woodwinds', 'organ', 'synth')
PART_NOTES = {'guitar': {'b': ['bp_guitar']}, 'piano': {'t': ['tk_piano']}} | {layer: {'b': [f'bp_{layer}']} for layer in LAYERS}
# MuScriptor large (`step ms`, weights CC BY-NC 4.0) on src.wav with a fixed instrument list; its notes of MS_OFF are not accompaniment
MS_REVISION = '8809fdfbed2affa7ade94a7059e746e3880720e7'      # its weights at a fixed revision
# the weights of dettato at fixed revisions, one for each of its model repos: Dettato.from_pretrained takes no revision
DT_REVISIONS = dict(transcriber='a0d1e354d282c4ed458b83b287065587979b053e', evidence='5633f28ee330a48bc31bdd3f9f98bb1a71206141',
                    grouper='5a94cea2329f53228d7bcf1fd6a9f8d9778cc75b', drums='97801f2328e32e4c87b12586aa81121f62cacacb')
MS_INSTRUMENTS = ['acoustic_piano', 'electric_piano', 'acoustic_guitar', 'clean_electric_guitar', 'distorted_electric_guitar', 'electric_bass',
                  'string_ensemble', 'brass_section', 'flutes', 'soprano_and_alto_sax', 'organ', 'synth_lead', 'synth_pad', 'voice', 'drums']
MS_OFF = {'drums', 'voice', 'electric_bass', 'acoustic_bass'}
# P after the letters of a note: Transkun has it in the piano stem. Of these notes of the mix view from E2, .92 were piano notes on
# 52 RWC songs and .83 on 24 others; below E2 .73 on the 24 (bass bleed). A guitar label was right for .64 at best: there is none
LABEL_LOWEST = 40
LABEL_KEY = '; P = Transkun has the note in the piano stem'
# dettato reads these stems in place of basic-pitch: `step dt` writes dt_<stem>.json, and without that file the reader is bp_<stem>.
# 52 RWC songs: note F of the family guitar .30 -> .38 (v>=60), strings .23 -> .40, brass .43 -> .57, woodwinds .26 -> .42;
# 24 others: strings/brass/woodwinds found .526 -> .537 (true .657 -> .661); guitar v>=60 found .537 -> .549 (true .661 -> .667);
# synth v>=60 on SW backing: synth family F .266 -> .428, mix found .550 -> .555, beat pc .879 -> .882 (true .690 -> .689).
# Not on organ: dettato has more notes (.06 -> .10), but mix-view F1 CI crosses 0 at all velocity floors
DT_STEMS = ('guitar', 'strings', 'brass', 'woodwinds', 'synth')
DT_MIN_V = dict(guitar=60, synth=60)      # without a velocity floor, dt_guitar and dt_synth lower mix-view true
# the readers of the accompaniment, by letter: m MuScriptor, s the readers of the stems (one reader), d dettato
STEM_READERS = ['tk_piano', 'dt_piano', *(f'{reader}_{part}' for part in ('guitar', *LAYERS) for reader in (('bp', 'dt') if part in DT_STEMS else ('bp',)))]
READERS = MODELS | dict(m=['ms'], s=STEM_READERS, d=['dt'])
# the median onset lag of each note file against the RWC MIDI in seconds: the merge compares onsets less it
LAG_S = dict(tk=.0070, pt=.0115, bp=.0201, dt=.0097, tk_piano=.0116, dt_piano=.0124, dt_bass=.0148,
             bp_guitar=.0219, bp_strings=.0342, bp_brass=.0323, bp_woodwinds=.0311, bp_organ=.0147, bp_synth=.0198, ms=.0229,
             dt_guitar=.0124, dt_strings=-.0044, dt_brass=.0104, dt_woodwinds=.0251, dt_synth=.0120)
STRINGS_MODEL = (LEAD_MODEL_DIR / 'gilliaan_bsroformer_bowedstrings_v2.ckpt', 'https://huggingface.co/gilliaan/Stem-Separation-Models/resolve/'
                 '62fe7d8e363e7285d1d24aaaab87351ebc566bae/BowedStrings/BandSplitRoformer/gilliaan_bsroformer_bowedstrings_v2.ckpt')
MEGA_URL = 'https://huggingface.co/noblebarkrr/BS-Roformer-MVSep-Mega-53-stems/resolve/0677941f9cdfd891a6bc3336229244e197035327/v1/bs_mega_53stem_'
FETCH_SHA256 = {      # the files of `fetch`
    'gilliaan_bsroformer_bowedstrings_v2.ckpt': 'e49feede4125404930ea4dd2cd634b8a5850cc9e24dc0565a01ccac466a5bbff',
    'gilliaan_bsroformer_bowedstrings_v2.yaml': 'f32c4491984d6d3656cb078626758bef30ed0367e0d19c50d96392812a6eca74',
    'bs_mega_53stem_brass_mvsep_config.yaml': 'bcd8b505b2718692111a5b18aedb001bda80339135985e4337a3abc842ad16ce',
    'bs_mega_53stem_brass_mvsep.ckpt': 'e7d7bf86a031f3253019ff9dc424485d8085946fc428ab66522c568ee17b8027',
    'bs_mega_53stem_woodwind_mvsep.ckpt': '9a1335d2cd21cd4fdd6964e7ab96c9e9776b2643644f763e2f59bb6c53d39060',
    'bs_mega_53stem_organ_mvsep.ckpt': '14c1c2a26fbd5061be85a31a170b6989ba296871895905ea6a1a048d200895ba',
    'bs_mega_53stem_synth_mvsep.ckpt': '04749df7e2fab770a0d26bf9aa4850c1a6cd89547fc8bfe9c9d223602c0afb82',
}
# the Mega 53 files have one head each on the same backbone: one model with the four heads gives the same stems in a quarter of the time
MEGA_HEADS = {'brass': 'brass', 'woodwind': 'woodwinds', 'organ': 'organ', 'synth': 'synth'}
# dettato-drums DrumNet kit head (50 fps): kick and snare on drums.wav, hi-hat on 0.5*(drums+src), thresholds tuned on 52 RWC train songs
# 24 RWC dev onset F (50 ms): kick .865 -> .915, snare .747 -> .790, hi-hat .730 -> .783 (train .818 -> .859, .685 -> .780, .662 -> .787)
DRUM_PARTS = dict(kick=({35, 36}, 0.55), snare=({37, 38, 39, 40}, 0.45), hh=({42, 44, 46}, 0.50))
# the chord model BTC reads the log CQT of 22.05 kHz audio (24 bins an octave from C1) in windows of 108 frames of 93 ms
CHORD_MODEL = BEAT_MODEL.parent / 'btc_model_large_voca.pt'
CHORD_SR, CHORD_HOP, CHORD_BINS, CHORD_WINDOW = 22050, 2048, 144, 108
SHEET_CHORD_HZ = 25     # frame rate of chords_ss.npy (SheetSage2-Refined chord-detail-c3 head)
CF_MODELS = tuple(BEAT_MODEL.parent / f'chordformer-s{i}.sdict' for i in range(5))
CF_HOP, CF_HZ, CF_SHIFTS = 512, CHORD_SR / 512, (-1, 0, 1)
# ChordFormer 73-class triad order (0=N, then maj/min/sus4/sus2/dim/aug x 12 roots) -> a2p triad order (root x m/''/dim/aug/sus2/sus4, then '-')
CF_ORDER = [13 + r if k == 0 else 1 + r if k == 1 else 49 + r if k == 2 else 61 + r if k == 3 else 37 + r if k == 4 else 25 + r for r in range(12) for k in range(6)] + [0]
# BTC reads each frame in windows that start at these frames, and the recording as it is and a semitone up and down (CQT bins):
# on 52 RWC songs majmin .834 -> .847 (windows alone +.005, semitones alone +.009), on 24 others .859 -> .865; 12 passes of BTC
CHORD_OFFSETS, CHORD_SHIFTS = (0, 27, 54, 81), (0, 2, -2)
# the 14 chord types of BTC, in its order, as the triad that `roll` prints: in 24 pop songs 1 of 3 of its sevenths was false
CHORD_KINDS = ['m', '', 'dim', 'aug', 'm', '', 'm', 'm', '', '', 'dim', 'dim', 'sus2', 'sus4']
UNSURE = 0.6        # 24 pop songs: below this probability the root of the chord was right half of the time, above it 9 times of 10
SECOND_CHORD = 0.2  # roll --beats shows the second chord of a beat from this probability
# beat repair, tuned on rendered clips: a gap of 0.5 or 1.5 beats (this near) in this share of the gaps means two beat levels;
# a tracked beat less than EXTRA_BEAT of a beat after the last one is not a beat when the next one follows in time or is on the grid;
# a grid whose tempo has a 95th/5th percentile ratio of LEVEL_RATIO or more has two beat levels (A/B songs: 2.2 with two, at most 1.22 with one)
LEVEL_REACH, LEVEL_SHARE, EXTRA_BEAT, LEVEL_RATIO = 0.15, 0.15, 0.6, 1.7
# tuned on rendered ensembles: the piano models do not hear a lead instrument that is not a piano,
# so where m, s or d has no file the mix view (viewed) also shows a note that only bp has when it is this long
B_LONG_S = 0.25
VIEWS = {'piano': 'notes that Transkun has', 'mix': 'notes of two of MuScriptor, the stem readers and dettato (m, s, d), or of both piano models (t, p)',
         'all': 'all notes'}
MIX_MORE = 'notes of two of t, p and b, and long notes of b without t and p'
GRID_FIELDS = 'beat=S beats_per_bar=N shift=N level=half|third|double quarters_per_beat=1.5 bar=N:beats'
# a bar of another length: the bars start on another beat when this many more tracked downbeats are on it (93 pop songs with regular
# bars: no false bar from 4 up; 238 edits of 30 recordings, each with one bar made shorter or longer: all found up to 8)
PHASE_MOVE = 6
# its place, tuned on 96 of the edits: bars to each side of the place that the tracker gives; a tracked downbeat counts as this much chord change
PLACE_REACH, PLACE_DOWNBEAT = 3, 0.25
# f0 of the vocal stem, one frame each 10 ms; 0.2 semitone bins are 4 times faster than 0.1 and give the same notes
F0_SR, F0_HOP, F0_FRAME, F0_MIN, F0_MAX, F0_STEP = 16000, 160, 1024, 65, 1050, 0.2
BRIGHT_FRAME, BRIGHT_HZ = 512, 1000     # the level above 1 kHz in 32 ms frames: a consonant lowers it more than the full level
# sung notes, tuned on Vocadito (40 solo singing clips with annotated notes); each value has a flat optimum
SUNG_GATE_DB = -22  # a frame is sung when lead.wav is above this level, relative to the 99th percentile of the mix (tuned on 24 pop songs)
BASS_GATE_DB = -40  # a frame has a bass note when bass.wav is above this level, relative to the 99th percentile of the mix
SIGMA = 0.5         # semitones: how far vibrato and drift go from the note
CHANGE = 16         # cost of a new note; with SIGMA it sets how long a pitch must hold to be a note
MIN_S = 0.1         # a shorter note joins its neighbour
DIP_DB = 10         # a dip this deep in the level above 1 kHz is a consonant: a new syllable starts
BETWEEN_C = 45      # a note whose steady middle is this many cents from its semitone is sung between two semitones
# windows of a melody note in seconds, not beats, so that the meter of the grid does not change the result (RWC: true notes flagged
# .084 -> .059 by song, .189 -> .163 by MELODY; wrong notes flagged as often)
SUNG_FROM_S, SUNG_TO_S = 0.05, 0.5    # song: the f0 from this long after the onset, until the next note or this long after the onset
MELODY_S = 0.4      # tune_level: the CQT from the onset, until the next note or this long after it
WEAK_S = 0.16       # Vocadito: 6 of 10 shorter notes are true, 9 of 10 longer notes
LEAP = 12           # semitones from the median of the reliable notes around it: often an octave error or a backing voice
SOFT_DB, SOFT_REACH_S = 12, 1.5    # this much softer than a note this near: a fading end, a breath or bleed (true in 1 of 3 on Vocadito)
OCTAVE_DB = 30      # the stem this much weaker at the pitch than an octave higher: pYIN took half the frequency (no Vocadito note)
SCOOP_S = {1: 0.45, 2: 0.33}       # a scoop from this many semitones below the note it leads into is shorter than this
GAP_S = 0.03        # notes this near have no gap between them
START_DB, START_REACH_S = 10, 0.25  # a note starts where it comes within START_DB of its top, at most this late
LATE = 0.25         # slots after its slot: the onset can belong to the next slot
EIGHTH_S = 0.111    # a sixteenth shorter than this (above 135 BPM): the voice sings eighths (of 88 pop songs, no faster one had 1 note in 10 between them)
BASS_MIN_S = 0.08   # the shortest bp note (run_basic_pitch); a bass note cut shorter by the next note is dropped
BASS_LAG_S = 0.03   # bp starts bass notes late (RWC median 26 ms); exact-slot pitch class F of the line .665 -> .699 held out (tuned on odd RWC)
# the bass line with ms.json (fused_bass), chosen on 52 RWC songs: exact-slot pitch class F .720 -> .836 on 24 others, bass share .722 -> .809
BASS_TOGETHER_S = 0.05      # two MuScriptor bass notes that start this near: the lowest one is the bass
BASS_FILL_S = 0.2           # a note of the bp line fills in where no MuScriptor note sounds this near
BASS_DT_TOP = 48            # the dettato notes up to C3 can confirm a short bass note
# parallel bars, tuned on 12 pop songs with known notes and one song of piano and voice
PAR_REACH = 1       # slots between a note and the same note in the parallel bar
PAR_SHARE = 0.6     # share of the notes of a bar that the parallel bar has
PAR_NOTES = 6       # notes that a run of parallel bars shares
INST_SHARE = 0.75   # the notes of an instrument are dense, so more of the sung bar must be in them
# stem levels, in dB relative to the 99th percentile of the mix in frames of LEVEL_S
LEVEL_S = 0.1
STEM_GATE_DB = -40  # a stem plays where its level in 1 s is above this (moored: the drum stem -60 dB without drums, -20 with them)
SPAN_GAP_S = 4      # a stem that stops for a shorter time still plays
FADE_DB, FADE_S = 6, 4      # the mix ends with a fade when it is this much below its median level for this long before its end
TUNING_FRAME = 16384        # 0.37 s at 44.1 kHz: 2.7 Hz bins
# prepare resamples src.wav to A440 from this far off: the 24 RWC dev mixes read -7 to +6; a copy of one at -13 cents lost 30% of the
# basic-pitch notes, and at +-40 Transkun and pt lost 90% of theirs (D:/Temp/a2p-e2e/tuning_gate.txt)
TUNE_FIX_CENTS = 10
# onsets of a stem: peaks of the spectral flux of 23 ms frames each 5.4 ms at 44.1 kHz (noise bursts: 1 ms early, sd 2 ms)
ONSET_FRAME, ONSET_HOP, ONSET_GAP_S = 1024, 240, 0.09
KICK_HZ, SNARE_HZ = (30, 150), (180, 2500)
STRONG_HIT = 0.3    # of the 99.8th percentile of the flux: a strong drum hit
FIT_REACH_S = 0.035 # strong drum hits this near an eighth of the grid fit it (moored: 106 hits gave the beat of the hand grid within 0.1 ms)
DRIFT_BARS = 8
LEVELS_S = 4        # `levels` without a grid: seconds in a row
DEAD_S = 1.5        # check: a gap with no new note; not tuned (2 beats at 80 BPM)
CHANGE_LEAD = 1.15     # `grid`: a beat of the bar with this times the chord change of beat 1 is named; 24 RWC songs with known bars: at most 1.07, shifted by 2 beats at least 1.26
GRID_STEMS = ('drums', 'bass', 'other4', 'lead')   # the start of the music and the drift of `grid` were tuned on the htdemucs other stem
# SheetSage2-Refined (`step sheet`): its weights at a fixed revision
SHEET_REVISION = '5e9c494941b8c0bb322d9f17f365a6f886d5e562'
SHEET_REACH_S = 0.07    # `grid`: a bar line of the sheet model this near a beat is on that beat


def spelled(pc, key=None):
    """The name of pitch class pc in a pno key such as 'Eb' or 'C#m', with sharps without a key: the notes of the key signature as it
    has them, the raised 6th and 7th of a minor key on the sharp side (G# in Am), the other notes on the line of fifths from 4 flats to 7
    sharps from the key (Ab Eb Bb F# C# in C) with one sign at most."""
    if key is None:
        return NAMES[pc]
    m = re.fullmatch(r'([A-G])(#*|b*)(m?)', key)
    with_pc = lambda places: next((f for f in places if 7 * f % 12 == pc), None)     # a place on the line of fifths: C 0, G 1, F -1
    k = 'FCGDAEB'.index(m[1]) - 1 + 7 * (m[2].count('#') - m[2].count('b')) - 3 * bool(m[3])     # the place of the signature
    f = with_pc(range(k - 1, k + 6))
    if f is None and m[3]:
        f = with_pc((k + 6, k + 8))
    if f is None:
        f = with_pc(range(k - 4, k + 8))
        if f > 10:
            f -= 12
        if f < -6:
            f += 12
    signs = (f + 1) // 7
    return 'FCGDAEB'[(f + 1) % 7] + ('#' * signs if signs > 0 else 'b' * -signs)


def name(p, key=None):
    text = spelled(p % 12, key)
    return text + str((p - midi(text + '0')) // 12)


def midi(token):
    m = PITCH.fullmatch(token)
    if not m:
        sys.exit(f'not a pitch: {token}')
    return STEP[m[1]] + m[2].count('#') - m[2].count('b') + 12 * (int(m[3]) + 1)


def bar_list(spec):
    bars = []
    for part in str(spec).split(','):
        m = re.fullmatch(r'\s*(\d+)(?:-(\d+))?\s*', part)
        if not m or int(m[2] or m[1]) < int(m[1]):
            sys.exit(f'not bars such as 5-8,12: {spec}')
        bars += range(int(m[1]), int(m[2] or m[1]) + 1)
    return bars


def bounds(part):
    """The first and the last (bar, beat) of one range such as 29:3.5-38 (beat 1 is the first beat), both ends included."""
    def position(text, end):
        bar, _, beat = text.partition(':')
        return int(bar), float(beat) if beat else math.inf if end else 1

    first, _, last = part.partition('-')
    return position(first, False), position(last or first, True)


def valid_ranges(spec):
    """True for bar ranges such as 14-21,29:3.5-38 where no range ends before it starts."""
    return bool(RANGES.fullmatch(str(spec))) and all(start <= end for start, end in map(bounds, str(spec).split(',')))


def checked_ranges(spec):
    """spec, when it is bar ranges such as 14-21,29:3.5-38."""
    if not valid_ranges(spec):
        sys.exit(f'not bar ranges such as 14-21,29:3.5-38 (no range ends before it starts): {spec}')
    return spec


def in_ranges(spec, bar, beat):
    """True when bar:beat (beat 1 is the first beat) is in ranges such as 14-21,29:3.5-38, both ends included."""
    checked_ranges(spec)
    return any(start <= (bar, beat) <= end for start, end in map(bounds, spec.split(',')))


def octaves_from_sung(song, bar, beat):
    """The octaves from the sung pitch to the melody of song.json at bar:beat, as `octave` recorded them; 0 in `played`, which `octave` does not move."""
    if song.get('played') and in_ranges(song['played'], bar, beat):
        return 0
    return sum(n for spec, n in song.get('octaves', {}).items() if in_ranges(spec, bar, beat))


def bar_ranges(bars):
    """Sorted bar numbers as text: 3-9, 14, 20-22."""
    runs = []
    for bar in bars:
        if runs and bar == runs[-1][1] + 1:
            runs[-1][1] = bar
        else:
            runs.append([bar, bar])
    return ', '.join(str(a) if a == b else f'{a}-{b}' for a, b in runs)


def by_bar(items):
    groups = {}
    for bar, text in items:
        groups.setdefault(bar, []).append(text)
    return [f'  {bar}: ' + ' '.join(groups[bar]) for bar in sorted(groups)]


def short(x):
    return f'{x:.2f}'.lstrip('0')       # 0.71 -> .71


def first_rows(lines, rows):
    return lines[:rows] + ([f'  ... {len(lines) - rows} more'] if len(lines) > rows else [])


def write_detail(work, file, lines):
    work.mkdir(parents=True, exist_ok=True)
    (work / file).write_text('\n'.join(lines) + '\n', encoding='utf-8')
    print(f'all rows: {(work / file).as_posix()}')


def read_json(path):
    return json.loads(Path(path).read_text(encoding='utf-8'))


def read_song(path):
    """song.json, when its parts are objects, each melody entry is bar:beat and a pitch, and each octaves entry is bar ranges and a whole number."""
    song = read_json(path)
    if not isinstance(song, dict) or not all(isinstance(song.get(part, {}), dict) for part in ('melody', 'chords', 'sections', 'octaves')):
        sys.exit(f'{path}: song.json is an object, and its melody, chords, sections and octaves are objects')
    bad = [f'melody "{key}": {token!r}' for key, token in song.get('melody', {}).items()
           if not (MELODY_KEY.fullmatch(key) and isinstance(token, str) and PITCH.fullmatch(token))]
    bad += [f'octaves "{spec}": {n!r}' for spec, n in song.get('octaves', {}).items() if not (valid_ranges(spec) and type(n) is int)]
    if bad:
        sys.exit(f'{path}: entries that are not valid (melody such as "12:2.5": "F#4", beat 1 is the first beat; octaves such as "14-21,29:3.5-38": -1): '
                 + ', '.join(bad))
    return song


def replace_with(path, write):
    """Through a part file of this process: an interrupted write or a run beside it leaves the file whole."""
    part = path.with_name(f'{path.stem}.{os.getpid()}.part{path.suffix}')
    write(part)
    part.replace(path)


def write_json(path, data, **options):
    replace_with(path, lambda part: part.write_text(json.dumps(data, ensure_ascii=False, **options) + '\n', encoding='utf-8', newline=''))


def beat_at(beats, seconds):
    i = np.clip(np.searchsorted(beats, seconds, side='right') - 1, 0, len(beats) - 2)
    return i + (seconds - beats[i]) / (beats[i + 1] - beats[i])


class Grid:
    """The bar grid of one song, saved by `grid --set` and read by every later command."""

    def __init__(self, g):
        self.per_bar, self.quarters = g['beats_per_bar'], g['quarters_per_beat']
        self.odd = {int(bar): count for bar, count in g.get('bars', {}).items()}    # the beats of each bar that does not have per_bar beats
        self.slots = 6 if self.quarters == 1.5 else 4      # sixteenths in one beat
        self.beats = np.array(g['beats'])                  # the time of each beat, from beat 1 of bar 1

    def beat(self, seconds):
        """Beats from the start of bar 1. Before the first and after the last beat, the nearest tempo continues."""
        return beat_at(self.beats, seconds)

    def time(self, beat):
        i = min(max(math.floor(beat), 0), len(self.beats) - 2)
        return float(self.beats[i] + (beat - i) * (self.beats[i + 1] - self.beats[i]))

    def slot(self, seconds):
        return self.beat(seconds) * self.slots

    def count(self, bar):
        return self.odd.get(bar, self.per_bar)

    def first(self, bar):
        """The beat that starts the bar, counted from the start of bar 1."""
        return (bar - 1) * self.per_bar + sum(count - self.per_bar for odd, count in self.odd.items() if odd < bar)

    def bar_at(self, position, unit=1):
        """The bar at a position in beats from the start of bar 1 (in slots with unit=self.slots), and the position in that bar."""
        regular, moved = self.per_bar * unit, 0
        for bar, count in sorted(self.odd.items()):
            start = (bar - 1) * regular + moved
            if position < start:
                break
            if position < start + count * unit:
                return bar, position - start
            moved += count * unit - regular
        bars = (position - moved) // regular
        return int(bars) + 1, position - moved - bars * regular

    def place(self, slot):
        return self.bar_at(slot, self.slots)

    def label(self, bar, unit=1):
        """The bar number; a bar that does not have per_bar beats also shows its beats (its slots with unit=self.slots)."""
        return f"{bar} ({self.odd[bar] * unit} {'beats' if unit == 1 else 'slots'})" if bar in self.odd else str(bar)

    def bar_start(self, bar):
        return self.time(self.first(bar))

    def last_bar(self):
        return self.bar_at(len(self.beats) - 1)[0]


def saved_grid(work):
    path = work / 'grid.json'
    if not path.exists():
        sys.exit(f'{path} is missing: run `grid`, then `grid --set`')
    return Grid(read_json(path))


def model_notes(work, source):
    path = work / f'{source}.json'
    if not path.exists():
        sys.exit(f'{path} is missing: run `prepare` (`step parts` for the notes of a stem)')
    return sorted(read_json(path)['notes'], key=lambda n: (n['on'], n['p']))


def reader_notes(work, source):
    """The notes of one note file with `c`, the onset less the lag of the file, and `src`: the file, or the MuScriptor instrument."""
    if source == 'ms':
        return [dict(n, c=n['on'] - LAG_S[source], src=n['inst']) for n in read_json(work / 'ms.json') if n['inst'] not in MS_OFF]
    return [dict(n, c=n['on'] - LAG_S[source], src=source) for n in model_notes(work, source)]


def same_letter(notes):
    """One note where several files of one letter (the stem readers, the instruments of MuScriptor) have the same pitch and onset:
    in pitch and onset order, a note joins the first group of its pitch whose first note is within AGREE_S and that has no note of
    its `src`. The group keeps the onset of its first note and the longest length (the first length alone cost beat pc .011)."""
    out, live = [], []
    for n in sorted(notes, key=lambda n: (n['p'], n['c'])):
        live = [g for g in live if g['p'] == n['p'] and n['c'] - g['c'] <= AGREE_S]
        group = next((g for g in live if n['src'] not in g['srcs']), None)
        if group:
            group['srcs'].add(n['src'])
            group['off'] = max(group['off'], group['on'] + n['off'] - n['on'])
            continue
        group = dict(n, srcs={n['src']})
        live.append(group)
        out.append(group)
    return out


def combined(work, models=MODELS, length='order'):
    """One note list from the note files of `models` (letter -> files; by default the three of MODELS). `by` has the letters
    that have the note. Per pitch, the notes of each letter in turn join the groups one to one: a note joins the group whose first
    note is nearest by onset less lag (LAG_S), within AGREE_S, and that has no note of its letter yet; the others start groups.
    The onset is from the first letter of the group. The length: with 'order' from the first of t, b, p (then m, s, d), with 'max'
    to the latest end of the group. `v` is a velocity of a piano model (None without t and p); `amp` is the level of the first
    other reader of the group that gives one: the bp amplitude, else that of a stem reader or dettato (0 when MuScriptor alone has the note).
    `label` is P where Transkun has the note in the piano stem (the note of s is from tk_piano), from LABEL_LOWEST."""
    from scipy.optimize import linear_sum_assignment
    lead_of = lambda by: next(iter(by.values()))     # the note of the first letter of the group
    rows = {}
    for letter, files in models.items():
        for n in same_letter([n for source in files for n in reader_notes(work, source)]):
            rows.setdefault(n['p'], {}).setdefault(letter, []).append(n)
    notes = []
    for pitch in sorted(rows):
        groups = []
        for letter, row in rows[pitch].items():
            joined = set()
            if groups:
                gap = np.abs(np.array([n['c'] for n in row])[:, None] - np.array([lead_of(g)['c'] for g in groups])[None])
                for i, k in zip(*linear_sum_assignment(np.where(gap <= AGREE_S, gap, 1e3))):
                    if gap[i, k] <= AGREE_S:
                        groups[k][letter] = row[i]
                        joined.add(i)
            groups += [{letter: n} for i, n in enumerate(row) if i not in joined]
        for by in groups:
            lead = lead_of(by)
            if length == 'max':
                off = max(lead['on'], *(n['off'] for n in by.values()))
            else:
                first = next(by[letter] for letter in 'tbpmsd' if letter in by)
                off = lead['on'] + first['off'] - first['on']
            piano = by.get('t') or by.get('p')
            amp = next((n['v'] for letter, n in by.items() if letter not in 'tp' and 'v' in n), 0)
            stems = by['s']['srcs'] if 's' in by else ()
            label = 'P' if 'tk_piano' in stems and pitch >= LABEL_LOWEST else ''
            notes.append(dict(on=lead['on'], off=off, p=pitch, v=piano['v'] if piano else None, amp=amp, by=''.join(by), label=label))
    return sorted(notes, key=lambda n: (n['on'], n['p']))


def readers_in(work):
    """READERS without the files of m, s and d that the folder does not have (older folders, a failed optional step), without
    bp_<stem> where the folder has dt_<stem>, and without a letter that has none of its files."""
    has = lambda source: (work / f'{source}.json').exists()
    replaced = {f'bp_{stem}' for stem in DT_STEMS if has(f'dt_{stem}')}
    in_folder = lambda files: [source for source in files if has(source) and source not in replaced]
    present = {letter: files if letter in MODELS else in_folder(files) for letter, files in READERS.items()}
    return {letter: files for letter, files in present.items() if files}


def view_notes(work, view):
    """The merged notes with `show` set for the view: in the piano view of the models of MODELS, with the length of Transkun; in the
    others of all readers that the folder has, with the latest end of the group. Only a note that the mix view shows keeps its
    label: of the P notes that it hides, 1 in 4 to 4 in 10 were piano notes."""
    if view == 'piano':
        return viewed(combined(work), view)
    readers = readers_in(work)
    in_mix = viewed(combined(work, readers, 'max'), 'mix', readers)
    return viewed([dict(n, label=n['label'] if n['show'] else '') for n in in_mix], view, readers)


def part_readers(work, stem):
    """The reader map for one stem: dt_<stem> where `step dt` wrote it (beside tk_piano for piano), else PART_NOTES[stem]."""
    if stem == 'piano' and (work / 'dt_piano.json').exists():
        return {'t': ['tk_piano'], 'd': ['dt_piano']}
    if stem in DT_STEMS and (work / f'dt_{stem}.json').exists():
        return {'d': [f'dt_{stem}']}
    return PART_NOTES[stem]


def shown_notes(a):
    """The merged notes in the view of `a`, and the readers of the view; with --stem, all notes of the model of that stem."""
    if a.stem:
        readers = part_readers(a.work, a.stem)
        return viewed(combined(a.work, readers), 'all'), readers
    return view_notes(a.work, a.view), MODELS if a.view == 'piano' else readers_in(a.work)


def solo_share(notes):
    groups = Counter(n['by'] for n in notes)
    return groups['tpb'] / max(1, groups['tpb'] + groups['pb'])


def solo_piano(notes, work=None):
    if work is not None and (work / 'src.wav').exists() and (work / 'piano.wav').exists():
        import soundfile as sf
        rms = lambda stem: float(np.sqrt((sf.read(work / f'{stem}.wav', dtype='float32')[0] ** 2).mean()))
        mix = rms('src')
        if mix > 0:
            others = [rms(stem) / mix for stem in ('drums', 'vocals', 'bass', 'guitar', 'other') if (work / f'{stem}.wav').exists()]
            if others:
                return rms('piano') / mix >= SOLO_PIANO_RMS and max(others) < SOLO_OTHER_RMS
    groups = Counter(n['by'] for n in notes)
    return groups['tpb'] + groups['pb'] >= SOLO_MIN_NOTES and solo_share(notes) >= SOLO_SHARE


def missing_voters(readers):
    """The letters of m, s and d that `readers` does not have: then the mix view also shows MIX_MORE."""
    return [letter for letter in 'msd' if letter not in readers]


def view_rule(view, readers):
    """The rule of `viewed` for the notes of `readers`."""
    missing = missing_voters(readers) if view == 'mix' else []
    return VIEWS[view] + (f'; with no file for {" and ".join(missing)}, also {MIX_MORE}' if missing else '')


def viewed(notes, view, readers=MODELS):
    """The notes with `show` set; `readers` made them. Where m, s or d has no file, mix also shows the notes of two of t, p and b and
    the long notes of b without t and p: on 24 RWC songs without ms.json that kept 6 of 10 shown notes true and found .457 of the accompaniment
    (two of s and d, or t and p: .727 and .419); without dt.json .599 and .409 (.712 and .354); without both .600 and .280 (.811 and .138)."""
    count = lambda n, letters: sum(letter in n['by'] for letter in letters)
    long_b = lambda n: count(n, 'tpb') == 1 and 'b' in n['by'] and n['off'] - n['on'] >= B_LONG_S
    voted = lambda n: count(n, 'msd') >= 2 or count(n, 'tp') == 2
    voted_or_two_models = lambda n: voted(n) or count(n, 'tpb') >= 2 or long_b(n)
    shown = {'piano': lambda n: 't' in n['by'],
             'mix': voted_or_two_models if missing_voters(readers) else voted,
             'all': lambda n: True}[view]
    return [dict(n, show=shown(n)) for n in notes]


def cqt(wav, cache=None):
    if cache and cache.exists():
        spectrum = np.load(cache)
    else:
        import librosa
        y, _ = librosa.load(wav, sr=SR, mono=True)
        spectrum = np.abs(librosa.cqt(y, sr=SR, hop_length=HOP, fmin=librosa.midi_to_hz(LOWEST_MIDI), n_bins=BINS))
        if cache:
            replace_with(cache, lambda part: np.save(part, spectrum))
    return spectrum, np.arange(spectrum.shape[1]) * HOP / SR


def source_cqt(work):
    return cqt(work / 'src.wav', work / 'cqt.npy')


def window(spectrum, times, start, end):
    frames = spectrum[:, (times >= start) & (times < end)]
    return frames.mean(1) if frames.shape[1] else np.zeros(spectrum.shape[0])


def chroma(bins):
    return np.array([bins[k::12].sum() for k in range(12)])


def strongest(profile, count, key=None):
    """The `count` strongest pitch classes of a chroma profile, each with its share of the strongest one."""
    top = max(profile.max(), 1e-9)
    return ' '.join(f'{spelled(k, key)} {short(profile[k] / top)}' for k in np.argsort(profile)[::-1][:count])


def unit(v):
    return v / (np.linalg.norm(v) + 1e-9)


def stem_wav(work, stem):
    path = work / f'{stem}.wav'
    if not path.exists():
        sys.exit(f'{path} is missing: run `step parts` (older work folders do not have it)')
    return path


def mono(work, stem):
    import soundfile as sf
    x, sr = sf.read(stem_wav(work, stem), dtype='float32')
    return x.reshape(len(x), -1).mean(1), sr


def power(work, stem):
    """The mean square of a stem in frames of LEVEL_S."""
    x, sr = mono(work, stem)
    n = int(sr * LEVEL_S)
    return (x[:len(x) // n * n].reshape(-1, n) ** 2).mean(1)


def levels(work, stems, edges):
    """{stem: level in dB between each two times of `edges`}, relative to the 99th percentile of the mix in frames of LEVEL_S."""
    top = np.percentile(power(work, 'src'), 99)
    out = {}
    for stem in stems:
        p = power(work, stem)
        cuts = np.clip(np.round(np.asarray(edges) / LEVEL_S).astype(int), 0, len(p))
        out[stem] = np.array([10 * np.log10(p[a:max(b, a + 1)].mean() / top + 1e-12) if a < len(p) else -120.0 for a, b in zip(cuts, cuts[1:])])
    return out


def played_stems(work, stems=('drums', 'bass', 'other', 'lead', 'vocals', *PART_NOTES)):
    return [stem for stem in stems if (work / f'{stem}.wav').exists()]


def spans(level):
    """(first, end) frame of the runs of frames above STEM_GATE_DB; a gap shorter than SPAN_GAP_S frames joins two runs.
    The frames must be 1 s long (as in stem_report), so that the frames are seconds and SPAN_GAP_S is in seconds."""
    runs = []
    for frame in np.flatnonzero(level > STEM_GATE_DB):
        if runs and frame - runs[-1][1] < SPAN_GAP_S:
            runs[-1][1] = frame + 1
        else:
            runs.append([frame, frame + 1])
    return [(int(a), int(b)) for a, b in runs]


def stem_plays(work, stem, times):
    """True at each time where the stem plays: above STEM_GATE_DB in its 1 s frame."""
    level = levels(work, [stem], np.arange(0, np.max(times, initial=0) + 2))[stem]
    return level[np.asarray(times).astype(int)] > STEM_GATE_DB


def stem_onsets(work, stem):
    """The onsets of a stem where it plays: times, strength (1 at the 99.8th percentile of the spectral flux), and the rise
    in the kick band and in the snare band (each 1 at its 95th percentile)."""
    from scipy.signal import find_peaks, stft
    x, sr = mono(work, stem)
    freqs, times, spectrum = stft(x, sr, nperseg=ONSET_FRAME, noverlap=ONSET_FRAME - ONSET_HOP)
    magnitude = np.log1p(50 * np.abs(spectrum))
    rise = np.maximum(np.diff(magnitude, axis=1, prepend=magnitude[:, :1]), 0)
    flux = rise.sum(0)
    top = np.percentile(flux, 99.8)
    peaks, _ = find_peaks(flux, height=0.1 * top, distance=int(ONSET_GAP_S * sr / ONSET_HOP))
    peaks = peaks[stem_plays(work, stem, times[peaks])]
    if not len(peaks):
        return np.zeros((4, 0))

    def band(low, high):
        rises = np.array([rise[(freqs >= low) & (freqs < high), p:p + 3].sum() for p in peaks])
        return rises / (np.percentile(rises, 95) + 1e-9)

    return np.array([times[peaks], flux[peaks] / top, band(*KICK_HZ), band(*SNARE_HZ)])


# ---------------------------------------------------------------- prepare

def save_notes(work, source, notes):
    write_json(work / f'{source}.json', dict(notes=notes))


def device():
    import torch
    return 'cuda' if torch.cuda.is_available() else 'cpu'


def run_lead(work):
    from audio_separator.separator import Separator
    # threshold 1.0 keeps the level of the model: `tune` gates the stem against the level of the mix; overlap 1: 4 gave the same notes
    separator = Separator(output_dir=str(work), model_file_dir=str(LEAD_MODEL_DIR), output_format='WAV', normalization_threshold=1.0,
                          use_soundfile=True, output_single_stem='Vocals',
                          mdxc_params=dict(segment_size=256, override_model_segment_size=False, batch_size=1, pitch_shift=0, overlap=1))
    separator.load_model(model_filename=LEAD_MODEL)
    separator.separate(str(work / 'src.wav'), custom_output_names={'Vocals': 'lead'})


def run_stems(work):
    import soundfile as sf, torch
    from demucs.apply import apply_model
    from demucs.pretrained import get_model
    mix, sr = sf.read(work / 'src.wav', dtype='float32')
    model = get_model('htdemucs')
    model.eval()
    x = torch.from_numpy(mix.T)[None]
    ref = x.mean(1)
    with torch.no_grad():
        stems = apply_model(model, (x - ref.mean()) / ref.std(), device=device(), split=True, overlap=0.25)[0]
    stems = stems * ref.std() + ref.mean()
    for stem, signal in zip(model.sources, stems):
        if stem != 'bass':
            sf.write(work / f'{"other4" if stem == "other" else stem}.wav', signal.numpy().T, sr)
    # BTC reads this: on the SW sum its majmin fell .660 -> .652 on 164 MulTTiPop clips
    sf.write(work / 'backing4.wav', sum(signal for stem, signal in zip(model.sources, stems) if stem in ('bass', 'other')).numpy().T, sr)
    # bass.wav from SW: bass share .707 -> .722 (24 RWC), .567 -> .631 (164 MulTTiPop clips); tune, chords and beats the same
    with tempfile.TemporaryDirectory(dir=work) as folder:
        separate(work, folder, 'src', {stem: stem for stem in ('bass', *SW_PARTS)}, PARTS_MODEL)
    # the note models read this: SW sum vs htdemucs bass+other, mix view of 24 / 52 RWC songs: true .667 -> .690 / .678 -> .688, F1 .602 -> .612 / .587 -> .593
    sf.write(work / 'backing.wav', sum(sf.read(work / f'{stem}.wav', dtype='float32')[0] for stem in ('bass', *SW_PARTS)), sr)


def run_transkun(work, source='backing', target='tk', gate_db=None):
    import moduleconf, soundfile as sf, soxr, torch
    from importlib.resources import files
    folder = files('transkun') / 'pretrained'
    conf = moduleconf.parseFromFile(str(folder / '2.0.conf'))['Model']
    model = conf.module.TransKun(conf=conf.config)
    state = torch.load(str(folder / '2.0.pt'), map_location='cpu')
    model.load_state_dict(state.get('best_state_dict', state.get('state_dict')), strict=False)
    model.to(device()).eval()
    audio, rate = sf.read(work / f'{source}.wav', dtype='float32')
    with torch.no_grad():
        events = model.transcribe(torch.from_numpy(soxr.resample(audio, rate, model.fs)).to(device()), discardSecondHalf=False)
    # a pedal event has a negative pitch
    notes = [dict(on=float(e.start), off=float(e.end), p=int(e.pitch), v=int(e.velocity)) for e in events if e.pitch > 0]
    save_notes(work, target, notes if gate_db is None else audible_notes(work, source, notes, gate_db))


def run_pt(work):
    import librosa
    from piano_transcription_inference import PianoTranscription, sample_rate
    audio, _ = librosa.load(work / 'backing.wav', sr=sample_rate, mono=True)
    result = PianoTranscription(device=device(), checkpoint_path=None).transcribe(audio, None)
    save_notes(work, 'pt', [dict(on=float(e['onset_time']), off=float(e['offset_time']), p=int(e['midi_note']), v=int(e['velocity']))
                            for e in result['est_note_events']])


def run_basic_pitch(work, source='backing', target='bp', gate_db=None):
    from basic_pitch import ICASSP_2022_MODEL_PATH
    from basic_pitch.inference import predict
    _, _, events = predict(str(work / f'{source}.wav'), ICASSP_2022_MODEL_PATH, minimum_note_length=80)
    # `v` of a bp note is an amplitude, not a key velocity
    notes = [dict(on=float(s), off=float(e), p=int(p), v=int(round(amp * 127))) for s, e, p, amp, _ in events]
    save_notes(work, target, notes if gate_db is None else audible_notes(work, source, notes, gate_db))


def audible_notes(work, stem, notes, gate_db):
    """The notes where the stem is above gate_db, relative to the 99th percentile of the mix: a silent stem has the rest of the
    other instruments, and the note models give notes for it (bp in the bass stem of a solo piano: about 100 in a minute)."""
    import librosa
    level = lambda name: 20 * np.log10(librosa.feature.rms(y=librosa.load(work / f'{name}.wav', sr=F0_SR, mono=True)[0],
                                                           frame_length=F0_FRAME, hop_length=F0_HOP)[0] + 1e-9)
    stem_level, floor = level(stem), np.percentile(level('src'), 99) + gate_db
    frame = lambda seconds: min(int(seconds * F0_SR / F0_HOP), len(stem_level) - 1)
    return [n for n in notes if stem_level[frame(n['on']):frame(n['off']) + 1].mean() > floor]


def run_bass(work):
    run_basic_pitch(work, 'bass', 'bp_bass')
    save_bass(work)


def save_bass(work):
    """bass.json: the bass line of the bass stem, one note at a time. No notes where the stem is silent. With ms.json, the bass notes
    of MuScriptor lead (fused_bass); without ms.json, dt_bass.json leads with bp_bass octave snap and fill; else the basic-pitch line.
    `step bass`, `step ms` and `step dt` all write it again from bp_bass.json."""
    ms = [n for n in read_json(work / 'ms.json') if n['inst'] == 'electric_bass'] if (work / 'ms.json').exists() else []
    heard = audible_notes(work, 'bass', model_notes(work, 'bp_bass') + ms, BASS_GATE_DB)
    line = bp_bass_line([n for n in heard if 'inst' not in n])
    if ms:
        dt = [dict(n, on=n['c']) for n in reader_notes(work, 'dt') if n['p'] <= BASS_DT_TOP] if (work / 'dt.json').exists() else None
        line = fused_bass(line, [n for n in heard if 'inst' in n], dt)
    elif (work / 'dt_bass.json').exists():
        dt_b = [dict(n, on=n['c'], off=n['off'] - LAG_S['dt_bass']) for n in reader_notes(work, 'dt_bass') if n['p'] <= BASS_DT_TOP]
        dt_b = one_at_a_time(audible_notes(work, 'bass', dt_b, BASS_GATE_DB), True)
        if dt_b:
            snapped = []
            for n in dt_b:
                near = [b for b in line if (b['p'] - n['p']) % 12 == 0 and abs(b['on'] - n['on']) <= 0.10]
                snapped.append(dict(n, p=min(near, key=lambda b: abs(b['on'] - n['on']))['p']) if near else n)
            line = fused_bass(line, snapped, snapped)
    save_notes(work, 'bass', line)


def bp_bass_line(notes):
    """The bass line of the bp notes of bass.wav."""
    line = []
    for n in notes:
        last = line[-1] if line else None
        if not last or n['on'] >= last['off'] - 0.03:
            line.append(n)
        elif n['p'] == last['p']:
            last['off'] = max(last['off'], n['off'])        # bp starts a sounding note again
        elif n['v'] > last['v'] and n['on'] - last['on'] <= AGREE_S:
            line[-1] = n                                    # of two notes that start together, the louder one: the other is a harmonic
        elif n['v'] > last['v']:
            last['off'] = n['on']
            line.append(n)
    return [dict(n, on=n['on'] - BASS_LAG_S, off=n['off'] - BASS_LAG_S) for n in line if n['off'] - n['on'] >= BASS_MIN_S]


def one_at_a_time(notes, lowest):
    """A line of the notes: a note ends where the next one starts, and a note of the same pitch makes it longer; of two notes that
    start within BASS_TOGETHER_S the lowest one stays (`lowest`), else the later one. A note shorter than BASS_MIN_S is left out
    first (MuScriptor gives such notes, and one must not take the place of a long note), and so is a note cut shorter than that."""
    line = []
    for n in sorted((n for n in notes if n['off'] - n['on'] >= BASS_MIN_S), key=lambda n: (n['on'], n['p'])):
        n = dict(n)
        last = line[-1] if line else None
        if not last or n['on'] >= last['off'] - 0.03:
            line.append(n)
        elif n['p'] == last['p']:
            last['off'] = max(last['off'], n['off'])
        elif n['on'] - last['on'] <= BASS_TOGETHER_S:
            if not lowest or n['p'] < last['p']:
                line[-1] = n
        else:
            last['off'] = n['on']
            line.append(n)
    return [n for n in line if n['off'] - n['on'] >= BASS_MIN_S]


def fused_bass(line, ms, dt):
    """The bass line from the MuScriptor bass notes `ms` (where the bass stem sounds), the bp line and the low dettato notes `dt`
    (None without dt.json). A MuScriptor note shorter than WEAK_S stays only when dettato has its pitch class within AGREE_S (with
    no dt.json it stays). A note of the bp line that MuScriptor does not have fills in where no kept MuScriptor note sounds within
    BASS_FILL_S: MuScriptor has no acoustic or synth bass. 52 RWC songs: MuScriptor alone .807, with the two rules .816 (bp line .687)."""
    has = lambda n, others: any(abs(o['on'] - n['on']) <= AGREE_S and (o['p'] - n['p']) % 12 == 0 for o in others)
    ms = one_at_a_time(ms, True)
    kept = [n for n in ms if n['off'] - n['on'] >= WEAK_S or dt is None or has(n, dt)]
    sounds = lambda n: any(k['on'] - BASS_FILL_S < n['on'] < k['off'] + BASS_FILL_S for k in kept)
    fill = [n for n in line if not has(n, ms) and not sounds(n)]
    return [dict(on=n['on'], off=n['off'], p=n['p'], v=n.get('v', 0)) for n in one_at_a_time(kept + fill, False)]


def fetch(path, url):
    if not path.exists():
        import hashlib, urllib.request
        path.parent.mkdir(parents=True, exist_ok=True)
        part = path.with_suffix('.part')
        urllib.request.urlretrieve(url, part)
        digest = hashlib.sha256()
        with open(part, 'rb') as f:
            for block in iter(lambda: f.read(1 << 20), b''):
                digest.update(block)
        if digest.hexdigest() != FETCH_SHA256[path.name]:
            part.unlink()
            sys.exit(f'{url} gave a file whose SHA-256 is not {FETCH_SHA256[path.name]}; it is deleted. Run the step again later')
        part.replace(path)
    return path


def strings_config():
    import yaml
    path, url = STRINGS_MODEL
    return yaml.load(fetch(path.with_suffix('.yaml'), url.replace('.ckpt', '.yaml')).read_text(encoding='utf-8'), Loader=yaml.FullLoader)


def mega_model(heads=tuple(MEGA_HEADS), name='mega53_heads.ckpt'):
    """One model file with these Mega 53 heads, and its config."""
    import torch, yaml
    config = yaml.load(fetch(LEAD_MODEL_DIR / 'bs_mega_53stem_brass_mvsep_config.yaml', MEGA_URL + 'brass_mvsep_config.yaml').read_text(encoding='utf-8'),
                       Loader=yaml.FullLoader)
    config['model']['num_stems'] = len(heads)
    config['training'] = dict(instruments=list(heads), target_instrument=None)
    path = LEAD_MODEL_DIR / name
    if not path.exists():
        state = {}
        for k, head in enumerate(heads):
            single = fetch(LEAD_MODEL_DIR / f'bs_mega_53stem_{head}_mvsep.ckpt', f'{MEGA_URL}{head}_mvsep.ckpt')
            state |= {key.replace('mask_estimators.0.', f'mask_estimators.{k}.'): value
                      for key, value in torch.load(single, map_location='cpu', weights_only=True).items()}
        torch.save(state, path.with_suffix('.part'))
        path.with_suffix('.part').replace(path)
        for head in heads:
            (LEAD_MODEL_DIR / f'bs_mega_53stem_{head}_mvsep.ckpt').unlink()
    return path, config


def separate(work, folder, source, names, model, config=None, move=True):
    """The stems `names` ({model stem: file name}) of source.wav into the work folder (with move=False, they stay in `folder`);
    the other stems stay in `folder`."""
    from audio_separator.separator import Separator
    separator = Separator(output_dir=folder, model_file_dir=str(LEAD_MODEL_DIR), output_format='WAV', normalization_threshold=1.0,
                          use_soundfile=True, sample_rate=config['audio']['sample_rate'] if config else 44100,
                          mdxc_params=dict(segment_size=256, override_model_segment_size=False, batch_size=1, pitch_shift=0, overlap=2))
    if config:
        # audio-separator 0.48 loads only the models of its list
        config['is_roformer'] = True
        separator.download_model_files = lambda name: (name, 'MDXC', name, str(model), 'config')
        separator.load_model_data_from_yaml = lambda _: config
    separator.load_model(model_filename=Path(model).name)
    separator.separate(str(work / f'{source}.wav'), custom_output_names=names)
    if move:
        for name in names.values():
            Path(folder, f'{name}.wav').replace(work / f'{name}.wav')


def run_parts(work):
    for stem in (*DT_STEMS, 'piano'):       # of the stems before: `step dt` reads the new ones again
        (work / f'dt_{stem}.json').unlink(missing_ok=True)
    if (work / 'other.wav').exists() and not (work / 'other4.wav').exists():
        (work / 'other.wav').replace(work / 'other4.wav')      # a work folder from before: other.wav is the htdemucs stem
    with tempfile.TemporaryDirectory(dir=work) as folder:
        if not (work / 'guitar.wav').exists():      # a work folder from before: `stems` makes them now
            separate(work, folder, 'src', {stem: stem for stem in SW_PARTS}, PARTS_MODEL)
        separate(work, folder, 'src', {'strings': 'strings'}, fetch(*STRINGS_MODEL), strings_config())
        separate(work, folder, 'src', MEGA_HEADS, *mega_model())
    run_transkun(work, 'piano', 'tk_piano', STEM_GATE_DB)
    for part in ('guitar', *LAYERS):
        run_basic_pitch(work, part, f'bp_{part}', STEM_GATE_DB)


def run_beat_tracker(work):
    from beat_this.inference import File2Beats
    from md_beat_this.inference import File2Beats as MDFile2Beats
    for model in (BEAT_MODEL, MD_BEAT_MODEL):
        if not model.exists():
            sys.exit(f'{model} is missing: run `python {Path(__file__).with_name("setup_env.py")}`')
    src, dev = str(work / 'src.wav'), device()
    beats, downbeats = File2Beats(checkpoint_path=str(BEAT_MODEL), device=dev, dbn=False)(src)
    write_json(work / 'beats.json', dict(beats=[float(b) for b in beats], downbeats=[float(d) for d in downbeats]))
    beats, downbeats = MDFile2Beats(checkpoint_path=str(MD_BEAT_MODEL), device=dev)(src)
    write_json(work / 'beats_md.json', dict(beats=[float(b) for b in beats], downbeats=[float(d) for d in downbeats]))


def btc_logits(w, x):
    """BTC (Park et al. 2019) from its weights: a transformer that reads each window to the past and to the future.
    x is [windows, CHORD_WINDOW, CHORD_BINS]; the result has the 170 chords of each frame."""
    import torch
    import torch.nn.functional as F
    norm = lambda h, key: w[key + '.gamma'] * (h - h.mean(-1, keepdim=True)) / (h.std(-1, keepdim=True) + 1e-6) + w[key + '.beta']
    heads = lambda h: h.view(*h.shape[:2], 4, -1).transpose(1, 2)
    turn = torch.arange(CHORD_WINDOW)[:, None] * torch.exp(torch.arange(64) * -(math.log(1e4) / 63))
    future = torch.triu(torch.full((CHORD_WINDOW, CHORD_WINDOW), -torch.inf), 1)
    h = x @ w['self_attn_layers.embedding_proj.weight'].T + torch.cat([turn.sin(), turn.cos()], 1)
    for layer in range(8):
        sides = []
        for side, mask in (('attn_block', future), ('backward_attn_block', future.T)):
            key = f'self_attn_layers.self_attn_layers.{layer}.{side}.'
            q, k, v = (heads(norm(h, key + 'layer_norm_mha') @ w[f'{key}multi_head_attention.{part}_linear.weight'].T) for part in ('query', 'key', 'value'))
            seen = torch.softmax(q @ k.transpose(-1, -2) / q.shape[-1] ** 0.5 + mask, -1) @ v
            y = h + seen.transpose(1, 2).reshape(h.shape) @ w[key + 'multi_head_attention.output_linear.weight'].T
            f = norm(y, key + 'layer_norm_ffn').transpose(1, 2)
            for index in (0, 1):
                conv = f'{key}positionwise_convolution.layers.{index}.conv.'
                f = F.relu(F.conv1d(f, w[conv + 'weight'], w[conv + 'bias'], padding=1))
            sides.append(y + f.transpose(1, 2))
        key = f'self_attn_layers.self_attn_layers.{layer}.linear.'
        h = torch.cat(sides, -1) @ w[key + 'weight'].T + w[key + 'bias']
    return norm(h, 'self_attn_layers.layer_norm') @ w['output_layer.output_projection.weight'].T + w['output_layer.output_projection.bias']


def chord_logits(w, x, front, bins):
    """The BTC logits of each frame of the features x moved up by `bins` CQT bins, with the roots of the chords moved back; the
    first window starts `front` frames before x. A bin that comes in at the border has the lowest value of its frame."""
    import torch
    moved = np.repeat(x.min(1, keepdims=True), x.shape[1], 1) if bins else x
    if bins > 0:
        moved[:, bins:] = x[:, :-bins]
    elif bins < 0:
        moved[:, :bins] = x[:, -bins:]
    padded = np.pad(moved, ((front, -(front + len(x)) % CHORD_WINDOW), (0, 0)))
    with torch.no_grad():
        logits = btc_logits(w, torch.from_numpy(padded).float().view(-1, CHORD_WINDOW, CHORD_BINS))
    logits = logits.view(-1, logits.shape[-1])[front:front + len(x)].numpy()
    chords = 12 * len(CHORD_KINDS)
    logits[:, :chords] = np.roll(logits[:, :chords].reshape(len(x), 12, -1), -(bins // 2), 1).reshape(len(x), -1)
    return logits


def run_chords(work):
    """chords.npy: the probability of each of the 170 chords of BTC in each frame of backing.wav. A frame at the border of a window
    has little context (the first 9 frames of a window: root .02 lower), so the logits are a mean over the windows of CHORD_OFFSETS,
    each weighted by the distance of the frame to the border of its window or of the recording (the frames that pad a window are no
    context), and over the semitones of CHORD_SHIFTS."""
    import librosa, torch
    if not CHORD_MODEL.exists():
        sys.exit(f'{CHORD_MODEL} is missing: run `python {Path(__file__).with_name("setup_env.py")}`')
    # the file has two numpy numbers beside the weights; nothing else can come out of the pickle
    with torch.serialization.safe_globals([(np._core.multiarray.scalar, 'numpy.core.multiarray.scalar'), np.dtype, np.dtypes.Float64DType]):
        saved = torch.load(CHORD_MODEL, map_location='cpu', weights_only=True)
    source = work / 'backing4.wav' if (work / 'backing4.wav').exists() else work / 'backing.wav'
    audio, _ = librosa.load(source, sr=CHORD_SR, mono=True)
    cqt = librosa.cqt(audio, sr=CHORD_SR, hop_length=CHORD_HOP, fmin=librosa.note_to_hz('C1'), n_bins=CHORD_BINS, bins_per_octave=24)
    x = (np.log(np.abs(cqt.T) + 1e-6) - saved['mean']) / saved['std']
    total, weights, frame = 0, 0, np.arange(len(x))
    for offset in CHORD_OFFSETS:
        front = -offset % CHORD_WINDOW
        place = (frame + front) % CHORD_WINDOW
        weight = np.minimum(np.minimum(place, CHORD_WINDOW - 1 - place), np.minimum(frame, len(x) - 1 - frame)) + 0.5
        total += weight[:, None] * np.mean([chord_logits(saved['model'], x, front, bins) for bins in CHORD_SHIFTS], 0)
        weights += weight
    p = torch.softmax(torch.from_numpy(total / weights[:, None]), -1)
    replace_with(work / 'chords.npy', lambda part: np.save(part, p.numpy().astype(np.float16)))
    run_chordformer(work)


def cf_logits(w, x):
    """ChordFormer (Akram et al. 2026) 4-layer 16-head Conformer triad logits from its state dict; x is [1, T, 252]."""
    import torch.nn.functional as F
    h = F.pad(x, (0, 4))
    ln = lambda t, k: F.layer_norm(t, (256,), w[k + '.weight'], w[k + '.bias'])
    ffn = lambda t, k: F.linear(F.silu(F.linear(ln(t, k + '.0'), w[k + '.1.weight'], w[k + '.1.bias'])), w[k + '.4.weight'], w[k + '.4.bias'])
    for i in range(4):
        p = f'chordfor.conformer_layers.{i}.'
        h = h + 0.5 * ffn(h, p + 'ffn1.sequential')
        c = ln(h, p + 'conv_module.layer_norm').transpose(1, 2)
        c = F.glu(F.conv1d(c, w[p + 'conv_module.sequential.0.weight'], w[p + 'conv_module.sequential.0.bias']), dim=1)
        c = F.conv1d(c, w[p + 'conv_module.sequential.2.weight'], w[p + 'conv_module.sequential.2.bias'], padding=15, groups=256)
        c = F.silu(F.group_norm(c, 1, w[p + 'conv_module.sequential.3.weight'], w[p + 'conv_module.sequential.3.bias']))
        h = h + F.conv1d(c, w[p + 'conv_module.sequential.5.weight'], w[p + 'conv_module.sequential.5.bias']).transpose(1, 2)
        qkv = F.linear(ln(h, p + 'self_attn_layer_norm'), w[p + 'self_attn.in_proj_weight'], w[p + 'self_attn.in_proj_bias']).view(h.shape[0], h.shape[1], 3, 16, 16)
        q, k, v = (qkv[:, :, j].transpose(1, 2) for j in range(3))
        a = F.scaled_dot_product_attention(q, k, v).transpose(1, 2).reshape(h.shape)
        h = h + F.linear(a, w[p + 'self_attn.out_proj.weight'], w[p + 'self_attn.out_proj.bias'])
        h = ln(h + 0.5 * ffn(h, p + 'ffn2.sequential'), p + 'final_layer_norm')
    return F.linear(h, w['chordfor.output_layer.weight'], w['chordfor.output_layer.bias'])[:, :, :73]


def run_chordformer(work):
    """chords_cf.npy: 5-fold ChordFormer triad probabilities on src.wav (43.07 Hz) averaged over CF_SHIFTS semitones."""
    if not (work / 'src.wav').exists() or not all(p.exists() for p in CF_MODELS):
        return
    import librosa, soundfile as sf, soxr, torch
    import torch.nn.functional as F
    y, sr = sf.read(work / 'src.wav', dtype='float32')
    if y.ndim > 1:
        y = y.mean(1)
    if sr != CHORD_SR:
        y = soxr.resample(y, sr, CHORD_SR, quality='HQ').astype(np.float32)
    cqt = librosa.amplitude_to_db(
        np.abs(librosa.core.hybrid_cqt(y, sr=CHORD_SR, bins_per_octave=36, fmin=librosa.note_to_hz('F#0'), n_bins=288, tuning=0.0, hop_length=CF_HOP).T).astype(np.float32),
        ref=np.max,
    )
    dev = torch.device(device())
    folds = [{k: v.to(dev) for k, v in torch.load(p, map_location='cpu', weights_only=True)['net'].items()} for p in CF_MODELS]
    n_frames, chunk, hop = len(cqt), 2000, 1500
    total = np.zeros((n_frames, 73), dtype=np.float64)
    with torch.no_grad():
        for shift in CF_SHIFTS:
            x_np = cqt[:, 18 + 3 * shift:18 + 3 * shift + 252]
            probs_sum, w_sum = np.zeros((n_frames, 73), dtype=np.float64), np.zeros((n_frames, 1), dtype=np.float64)
            for w in folds:
                if n_frames <= 2500:
                    probs_sum += F.softmax(cf_logits(w, torch.from_numpy(x_np).unsqueeze(0).to(dev))[0], -1).cpu().numpy()
                    w_sum += 1.0
                else:
                    for i0 in range(0, n_frames, hop):
                        i1 = min(i0 + chunk, n_frames)
                        p = F.softmax(cf_logits(w, torch.from_numpy(x_np[i0:i1]).unsqueeze(0).to(dev))[0], -1).cpu().numpy()
                        wt = np.ones((i1 - i0, 1), dtype=np.float64)
                        if i0 > 0:
                            ov = min(chunk - hop, i1 - i0)
                            wt[:ov, 0] = np.linspace(0.05, 1.0, ov)
                        if i1 < n_frames:
                            ov = min(chunk - hop, i1 - i0)
                            wt[-ov:, 0] = np.linspace(1.0, 0.05, ov)
                        probs_sum[i0:i1] += p * wt
                        w_sum[i0:i1] += wt
                        if i1 == n_frames:
                            break
            p_a2p = (probs_sum / np.maximum(w_sum, 1e-8))[:, CF_ORDER]
            if shift:
                p_a2p[:, :72] = np.roll(p_a2p[:, :72].reshape(n_frames, 12, 6), shift, 1).reshape(n_frames, 72)
            total += p_a2p
    replace_with(work / 'chords_cf.npy', lambda part: np.save(part, (total / len(CF_SHIFTS)).astype(np.float16)))


def pin_dettato_hub():
    from dettato import hub
    if not getattr(hub.fetch, '_a2p_pinned', False):
        orig = hub.fetch
        pinned = lambda stage, filename, revision=None: orig(stage, filename, DT_REVISIONS[stage])
        pinned._a2p_pinned = True
        hub.fetch = pinned


def run_drumparts(work):
    """drums.json: onset times of kick, snare and hi-hat from dettato-drums DrumNet (kick/snare on drums.wav, hi-hat on
    the mean of drums.wav and src.wav so high-frequency transients survive demucs), where the drum stem plays."""
    import soundfile as sf, torch
    from dettato.drums import DrumTranscriber
    from dettato.drums.features import SR as DRUM_SR, features as drum_features
    from dettato.drums.infer import FPS as DRUM_FPS, peaks as drum_peaks
    from dettato.drums.model import KEYS as DRUM_KEYS
    pin_dettato_hub()
    dev = device()
    kit = DrumTranscriber.from_pretrained(dev).kit

    def kit_probs(stem):
        x, sr = sf.read(work / f'{stem}.wav', dtype='float32')
        x = x.mean(1) if x.ndim == 2 else x
        if sr != DRUM_SR:
            import soxr
            x = soxr.resample(x, sr, DRUM_SR, quality='HQ').astype(np.float32)
        feats = drum_features(x).astype(np.float32)
        frames = feats.shape[0] // 2 * 2
        t_in = torch.from_numpy(np.ascontiguousarray(feats[:frames, :160]))[None].to(dev)
        with torch.no_grad(), torch.autocast('cuda', dtype=torch.bfloat16, enabled=dev == 'cuda'):
            logits, _ = kit(t_in)
        return torch.sigmoid(logits[0].float()).cpu().numpy()

    p_drums, p_src = kit_probs('drums'), kit_probs('src')
    hits = {}
    for part, (gm_keys, threshold) in DRUM_PARTS.items():
        lanes = [i for i, k in enumerate(DRUM_KEYS) if k in gm_keys]
        if part == 'hh':
            n = min(len(p_drums), len(p_src))
            prob = 0.5 * (p_drums[:n, lanes].max(1) + p_src[:n, lanes].max(1))
        else:
            prob = p_drums[:, lanes].max(1)
        frames, _ = drum_peaks(prob[:, None], threshold, gap=3)
        onsets = frames / DRUM_FPS
        hits[part] = onsets[stem_plays(work, 'drums', onsets)].tolist() if len(onsets) else []
    write_json(work / 'drums.json', hits)


def sheet_chord_matrix():
    """Map the 745 classes of SheetSage2-Refined chord-detail-c3 (12 * 62 qualities + N) to the 73 triad classes of chord_frames."""
    from sheetsage2_refined.theory import QUALITIES, QUALITY_BASE
    kinds = list(dict.fromkeys(CHORD_KINDS))
    to_kind = {'maj': '', '5': '', 'maj6': '', 'maj7': '', '7': '', 'min': 'm', 'min6': 'm', 'min7': 'm',
               'minmaj7': 'm', 'dim': 'dim', 'dim7': 'dim', 'hdim7': 'dim', 'aug': 'aug', 'sus2': 'sus2', 'sus4': 'sus4'}
    matrix = np.zeros((12 * len(QUALITIES) + 1, 12 * len(kinds) + 1), dtype=np.float32)
    for qi, quality in enumerate(QUALITIES):
        ki = kinds.index(to_kind[QUALITY_BASE[quality.replace(' ', '').partition('(')[0]][0]])
        for root in range(12):
            matrix[12 * qi + root, len(kinds) * root + ki] = 1.0
    matrix[-1, -1] = 1.0
    return matrix


def run_sheet(work):
    """sheet.json and chords_ss.npy: one MERT-v2 encoder pass on src.wav feeds melody, beats/bars/sections, keys and chord-detail-c3."""
    import torch
    from sheetsage2_refined.beats import encode_windows
    from sheetsage2_refined.heads import CHUNK, LINE
    from sheetsage2_refined.keys import HeadKeys
    from sheetsage2_refined.melody import LINE_OPTIONS, line_notes
    from sheetsage2_refined.pipeline import DEFAULT_MODEL, model_folder
    from sheetsage2_refined.sections import BLOCKS, HeadSections, load_sections, section_files
    from sheetsage2_refined.transcribe import load_waveform

    key_head = HeadKeys.load(revision=SHEET_REVISION)
    dev = key_head.device
    folder = model_folder(DEFAULT_MODEL, SHEET_REVISION, section_files)
    config = read_json(folder / 'config.json')
    sec_model, priors = load_sections(folder / config['section_tracker']['head'], dev)
    sec_head = HeadSections(key_head.heads.beats, key_head.heads.melody, sec_model, priors, dev,
                            **(config['section_tracker'].get('decoding') or {}))
    mel_opts = {k: v for k, v in ((config.get('melody_tracker') or {}).get('decoding') or {}).items() if k in LINE_OPTIONS}

    encoder = key_head.heads.beats.encoder
    wave = load_waveform(work / 'src.wav', encoder.config.sample_rate)
    groups, beat_out, mel_out, chord_out, detail_out = [], [], [], [], []
    with torch.no_grad():
        for states, keep in encode_windows(encoder, wave, dev):
            groups.append(torch.stack([torch.stack(states[lo:hi]).float().mean(0)[0] for lo, hi in BLOCKS], 1)[:keep].half())
            beat_out.append({k: v[:, :keep] for k, v in key_head.heads.beats.head(states, CHUNK).items()})
            mel_out.append({k: v[:, :keep] for k, v in key_head.heads.melody(states, CHUNK).items()})
            c = key_head.chord(states, CHUNK)
            chord_out.append(torch.cat([torch.softmax(c['root'].float(), -1), torch.softmax(c['bass'].float(), -1),
                                        torch.sigmoid(c['tones'].float())], -1)[0, :keep].cpu())
            detail_out.append(torch.softmax(c['detail'].float(), -1)[0, :keep].cpu().numpy())
            del states

    b_cat = {k: torch.cat([o[k] for o in beat_out], 1)[0].float().cpu() for k in beat_out[0]}
    probs = {k: torch.sigmoid(b_cat[k]).numpy() for k in ('beat', 'downbeat')}
    probs |= {k: torch.softmax(b_cat[k], -1).numpy() for k in ('bar_beats', 'beats_left', 'bar_unit') if k in b_cat}
    probs |= {k: b_cat[k].numpy() for k in ('beat_offset', 'downbeat_offset') if k in b_cat}

    m_cat = {k: torch.cat([o[k] for o in mel_out], 1)[0].float().cpu() for k in mel_out[0]}
    m_probs = {k: torch.sigmoid(m_cat[k]).numpy() for k in ('melody', 'melody_on', 'melody_vocal') if k in m_cat}
    m_probs |= {k: torch.softmax(m_cat[k], -1).numpy() for k in LINE if k in m_cat}
    m_probs['melody_offset'] = m_cat['melody_offset'].numpy()
    melody = line_notes(m_probs, **mel_opts)

    pitch = m_probs['melody_pitch']
    sung = (1 - pitch[:, 0]) * m_probs['melody_vocal']
    frames = dict(probs=probs, states=torch.cat(groups).cpu(), pitch=pitch, sung=sung,
                  chord=torch.cat(chord_out), duration=len(wave) / encoder.config.sample_rate)
    form = sec_head.sections(frames)
    keys = key_head.keys(frames)['keys']
    write_json(work / 'sheet.json', dict(melody=melody, keys=keys, **{key: form[key] for key in ('beats', 'downbeats', 'bars', 'sections')}), default=float)
    chords = (np.concatenate(detail_out, 0) @ sheet_chord_matrix()).astype(np.float16)
    replace_with(work / 'chords_ss.npy', lambda part: np.save(part, chords))


def run_muscriptor(work):
    """ms.json: the notes of MuScriptor large on src.wav, a list of {on, off, p, inst}. None for solo piano (solo_piano)."""
    if solo_piano(combined(work), work):
        (work / 'ms.json').unlink(missing_ok=True)
        print('solo piano: MuScriptor does not run')
        save_bass_again(work)
        return
    if device() == 'cpu':
        sys.exit('MuScriptor large needs a CUDA GPU with 12 GB of memory')
    from muscriptor import TranscriptionModel
    from muscriptor.events import NoteEndEvent
    from huggingface_hub import hf_hub_download
    hf_hub_download('MuScriptor/muscriptor-large', 'config.json', revision=MS_REVISION)        # muscriptor reads the size from it, beside the weights
    weights = hf_hub_download('MuScriptor/muscriptor-large', 'model.safetensors', revision=MS_REVISION)
    events = TranscriptionModel.load_model(weights).transcribe(work / 'src.wav', instruments=MS_INSTRUMENTS)
    write_json(work / 'ms.json', [dict(on=float(e.start_event.start_time), off=float(e.end_time), p=int(e.start_event.pitch), inst=e.start_event.instrument)
                                  for e in events if isinstance(e, NoteEndEvent)])
    save_bass_again(work)


def save_bass_again(work):
    """bass.json again after a step that changes what save_bass reads; not in a folder where `step bass` did not run."""
    if (work / 'bp_bass.json').exists():
        save_bass(work)


def run_dettato(work):
    """dt.json: the notes of dettato on backing.wav, without its drum track. dt_<stem>.json: the same on each stem of DT_STEMS plus
    piano and bass where the stem is above STEM_GATE_DB. A stem that never is keeps bp_<stem> (or tk_piano / bp_bass)."""
    import soundfile as sf
    from dettato import Dettato
    pin_dettato_hub()
    model = Dettato.from_pretrained(device())
    notes = lambda stem: [dict(on=float(on), off=float(off), p=int(p), v=int(v)) for track in model.transcribe(str(work / f'{stem}.wav')).tracks
                          if not track.is_drum for on, off, p, v in track.notes]
    save_notes(work, 'dt', notes('backing'))
    seconds = np.arange(0, sf.info(work / 'src.wav').duration + 1)
    for stem in (*DT_STEMS, 'piano', 'bass'):
        plays = (work / f'{stem}.wav').exists() and (levels(work, [stem], seconds)[stem] > STEM_GATE_DB).any()
        if plays:
            min_v = DT_MIN_V.get(stem, 0)
            save_notes(work, f'dt_{stem}', [n for n in audible_notes(work, stem, notes(stem), STEM_GATE_DB) if n['v'] >= min_v])
        else:
            (work / f'dt_{stem}.json').unlink(missing_ok=True)
    save_bass_again(work)


STEPS = dict(stems=run_stems, beats=run_beat_tracker, sheet=run_sheet)      # these read src.wav
OPTIONAL_STEPS = {'sheet', 'dt', 'drumparts', 'ms'}       # the other commands run without their evidence
# 2.2 to 6.4 GB of RAM each on a 207 s song; side by side they filled 32 GB, so they run one at a time beside the light steps
HEAVY_STEPS = {'stems', 'sheet', 'lead', 'parts', 'dt', 'drumparts', 'ms'}
# lead reads src.wav too: it runs here so that it shares the GPU with demucs less
AFTER_STEMS = dict(tk=run_transkun, pt=run_pt, bp=run_basic_pitch, bass=run_bass, lead=run_lead, chords=run_chords, parts=run_parts, dt=run_dettato, drumparts=run_drumparts)
# MuScriptor needs 11.6 GB of VRAM, so no other step runs beside it; it reads the notes of tk, pt and bp
LAST = dict(ms=run_muscriptor)


# the stems that each step writes: a rerun clears the caches made from them
STEP_STEMS = dict(stems=('drums', 'vocals', 'backing', 'backing4', 'bass', *SW_PARTS), lead=('lead',), parts=(*SW_PARTS, *LAYERS))


def cmd_step(a):
    for stem in STEP_STEMS.get(a.name, ()):
        for cache in (a.work / f'cqt_{stem}.npy', a.work / f'f0_{stem}.npy'):
            cache.unlink(missing_ok=True)
    (STEPS | AFTER_STEMS | LAST)[a.name](a.work)


def cmd_prepare(a):
    import soundfile as sf
    a.work.mkdir(parents=True, exist_ok=True)
    wav = a.work / 'src.wav'
    subprocess.run(['ffmpeg', '-hide_banner', '-loglevel', 'error', '-y', '-i', a.audio,
                    '-ac', '2', '-ar', '44100', str(wav)], check=True)
    if not np.abs(sf.read(wav, dtype='float32')[0]).max():
        sys.exit(f'{a.audio} is silent')
    cents = tuning(a.work, 'src')
    moved = abs(cents) >= TUNE_FIX_CENTS
    if moved:
        to_a440(wav, cents)
    write_json(a.work / 'tuning.json', dict(cents=cents, moved=moved))
    # the files of the optional steps too: a step that fails must not leave those of an older src.wav
    for cache in [*a.work.glob('cqt*.npy'), a.work / 'f0_lead.npy', a.work / 'chords_ss.npy', a.work / 'chords_cf.npy', a.work / 'beats_md.json', *(a.work / f'{output}.json' for output in ('sheet', 'dt', 'drums', 'ms', *(f'dt_{s}' for s in (*DT_STEMS, 'piano', 'bass'))))]:
        cache.unlink(missing_ok=True)

    log = a.work / 'prepare.log'
    # steps run side by side; with no thread limit they slow each other and take longer than one after the other
    threads = str(max(1, (os.cpu_count() or 1) // 3))
    with open(log, 'w') as out:         # the models print progress; it goes to the log
        # steps that run at the same time and write one numba cache can damage it; librosa.pyin in `tune` then crashes
        start = lambda step: subprocess.Popen([sys.executable, __file__, '-w', str(a.work), 'step', step], stdout=out, stderr=out,
                                              env=dict(os.environ, OMP_NUM_THREADS=threads, MKL_NUM_THREADS=threads,
                                                       NUMBA_CACHE_DIR=str(BEAT_MODEL.parent / 'numba' / step)))
        failed = []
        for group in (STEPS, AFTER_STEMS, LAST):
            # MuScriptor takes 10 to 15 minutes, and it reads tk, pt and bp
            stopped_by = set(failed) - OPTIONAL_STEPS if group is LAST else {'stems'} & set(failed)
            if not stopped_by:
                running = {step: start(step) for step in group if step not in HEAVY_STEPS}
                failed += [step for step in group if step in HEAVY_STEPS and start(step).wait()]
                failed += [step for step, process in running.items() if process.wait()]
    if set(failed) - OPTIONAL_STEPS:
        sys.exit(f'failed: {", ".join(failed)}; read {log.as_posix()}')
    if failed:
        print(f'failed: {", ".join(failed)} (read {log.as_posix()}); the other commands run without them. `step NAME` runs one again')

    rms = lambda path: float(np.sqrt((sf.read(path, dtype='float32')[0] ** 2).mean()))
    mix = rms(wav)
    print(f'{sf.info(wav).duration:.0f} s; stems, share of the mix level: '
          + ' '.join(f'{stem} {rms(a.work / f"{stem}.wav") / mix:.0%}' for stem in ('drums', 'bass', 'other', 'vocals', *PART_NOTES)))
    notes = combined(a.work)
    groups = Counter(n['by'] for n in notes)
    print('notes: ' + ' '.join(f'{source} {len(model_notes(a.work, source))}' for files in MODELS.values() for source in files)
          + f'; merged {len(notes)}: ' + ' '.join(f'{by} {count}' for by, count in groups.most_common()))
    print(f'Transkun has {solo_share(notes):.0%} of the notes that pt and bp agree on (in the tests solo piano had 88% or more; other recordings 94% or less, but 11 of 164 short pop clips {SOLO_SHARE:.0%} or more, '
          f'7 of them with fewer than {SOLO_MIN_NOTES} notes that pt and bp agree on)')
    last_onset, again = {}, 0
    bp = model_notes(a.work, 'bp')
    for n in bp:
        again += n['on'] - last_onset.get(n['p'], -9) < 0.25
        last_onset[n['p']] = n['on']
    print(f'{again / max(1, len(bp)):.0%} of the bp notes repeat a pitch within 0.25 s (solo piano: below 10%)')
    stem_report(a.work)
    if moved:
        print(f'the recording is {cents:+.0f} cents from A440: src.wav is resampled to A440, so its tempo is {2 ** (-cents / 1200):.1%} '
              'of the recording\'s, and all times are those of src.wav')


def to_a440(wav, cents):
    """src.wav resampled to A440. Pitch and tempo move together: a time stretch that kept the length moved onsets by up to 36 ms
    (ffmpeg atempo), and rubberband missed the pitch by up to 4 cents."""
    import soundfile as sf
    import soxr
    x, sr = sf.read(wav, dtype='float32')
    y = soxr.resample(x, sr * 2 ** (-cents / 1200), sr, quality='VHQ')
    sf.write(wav, y / max(1.0, float(np.abs(y).max())), sr)     # resampling raises the peaks; s16 would clip them


def stem_report(work):
    import soundfile as sf
    if not (work / 'other4.wav').exists():
        print(f'an older work folder: other is the htdemucs stem, and {", ".join(LAYERS)} are missing; `step parts` makes them')
    level = levels(work, played_stems(work) + ['src'], np.arange(0, sf.info(work / 'src.wav').duration + 1))
    mix = level.pop('src')
    print(f'stems play (above {STEM_GATE_DB} dB of the mix top in 1 s frames): '
          + '; '.join(f'{stem} ' + (', '.join(f'{start}-{end}' for start, end in spans(l)) + ' s' if spans(l) else 'silent') for stem, l in level.items()))
    playing = np.flatnonzero(mix > STEM_GATE_DB)
    loud = np.flatnonzero(mix >= np.median(mix[playing]) - FADE_DB)[-1] + 1 if len(playing) else 0
    if len(playing) and playing[-1] + 1 - loud >= FADE_S:
        print(f'the mix fades out from {loud} s to {playing[-1] + 1} s')
    print('tuning, cents from A440: ' + ', '.join(f'{stem} {tuning(work, stem):+.0f}' for stem in ('backing', 'lead') if (work / f'{stem}.wav').exists()))


def tuning(work, stem):
    """Cents from A440: the circular mean of the distances of the spectral peaks from 80 Hz to 1.5 kHz to their semitones,
    weighted by magnitude."""
    # not librosa.estimate_tuning: its numba localmax crashed in the venv on float32 input (a damaged numba cache)
    from scipy.signal import stft
    x, sr = mono(work, stem)
    freqs, _, spectrum = stft(x, sr, nperseg=TUNING_FRAME, noverlap=TUNING_FRAME - TUNING_FRAME // 4)
    rows = np.flatnonzero((freqs >= 80) & (freqs < 1500))
    m = np.abs(spectrum[rows[0] - 1:rows[-1] + 2])
    left, middle, right = (np.log(m[k:len(m) - 2 + k] + 1e-12) for k in range(3))
    peak = (middle > left) & (middle >= right) & (m[1:-1] > 0.2 * m.max(0))
    hz = (rows[:, None] + 0.5 * (left - right) / (left - 2 * middle + right - 1e-12)) * sr / TUNING_FRAME
    turn = np.sum(m[1:-1][peak] * np.exp(2j * np.pi * 12 * np.log2(hz[peak] / 440)))
    return 100 * float(np.angle(turn)) / (2 * np.pi)


# ---------------------------------------------------------------- sung tune

def vocal_f0(work):
    """Frame times, MIDI pitch (nan where not sung), level in dB and level above BRIGHT_HZ in dB of lead.wav."""
    import librosa
    if not (work / 'lead.wav').exists():
        sys.exit(f'{work / "lead.wav"} is missing: run `prepare`, or `step lead` for a folder made before lead.wav')
    y, _ = librosa.load(work / 'lead.wav', sr=F0_SR, mono=True)
    cache = work / 'f0_lead.npy'
    if cache.exists():
        f0 = np.load(cache)
    else:
        f0, voiced, _ = librosa.pyin(y, sr=F0_SR, frame_length=F0_FRAME, hop_length=F0_HOP, fmin=F0_MIN, fmax=F0_MAX, resolution=F0_STEP)
        f0 = np.where(voiced, f0, np.nan)
        replace_with(cache, lambda part: np.save(part, f0))
    level = lambda signal: 20 * np.log10(librosa.feature.rms(y=signal, frame_length=F0_FRAME, hop_length=F0_HOP)[0] + 1e-9)
    stem, mix = level(y), level(librosa.load(work / 'src.wav', sr=F0_SR, mono=True)[0])
    # the level of the mix, not of the stem: a stem with no voice has only bleed, and all of it is near its own top level
    sung = stem > np.percentile(mix, 99) + SUNG_GATE_DB
    power = np.abs(librosa.stft(y, n_fft=BRIGHT_FRAME, hop_length=F0_HOP)[BRIGHT_HZ * BRIGHT_FRAME // F0_SR:]) ** 2
    return np.arange(len(f0)) * F0_HOP / F0_SR, np.where(sung, 69 + 12 * np.log2(f0 / 440), np.nan), stem, 10 * np.log10(power.sum(axis=0) + 1e-12)


def semitone_path(pitch):
    """The cheapest sequence of semitones for one sung run: squared distance to the note, plus CHANGE for each new note."""
    states = np.arange(int(np.floor(pitch.min())) - 1, int(np.ceil(pitch.max())) + 2)
    emit = np.minimum((pitch[:, None] - states[None]) ** 2, 9.0) / (2 * SIGMA ** 2)
    cost, back = emit[0].copy(), np.zeros(emit.shape, int)
    for f in range(1, len(pitch)):
        best = int(cost.argmin())
        stay = cost <= cost[best] + CHANGE
        back[f] = np.where(stay, np.arange(len(states)), best)
        cost = np.where(stay, cost, cost[best] + CHANGE) + emit[f]
    path = [int(cost.argmin())]
    for f in range(len(pitch) - 1, 0, -1):
        path.append(back[f, path[-1]])
    return states[path[::-1]]


def at_dips(bright, start, end, least):
    """[start, end) cut at each dip of DIP_DB or more in the bright level, at least `least` frames from the ends."""
    from scipy.signal import find_peaks
    dips, _ = find_peaks(-bright[start:end], prominence=DIP_DB, distance=least)
    cuts = [start, *(start + int(d) for d in dips if least <= d <= end - start - least), end]
    return list(zip(cuts, cuts[1:]))


def syllable_at(step, start, end, times, bright):
    """True when the bright level within GAP_S of `step` is DIP_DB below its top in [start, step) and in [step, end)."""
    part = lambda a, b: bright[(times >= a) & (times < b)]
    return min(part(start, step).max(), part(step, end).max()) - part(step - GAP_S, step + GAP_S).min() >= DIP_DB


def join_scoops(notes, times, bright):
    """A short note that steps up into the next note with no gap is the start of that note: the singer scoops into it, and the
    beat is at the scoop. When a syllable starts at the step, the short note is a note of its own.
    Notes as (onset s, end s, MIDI pitch, starts with a scoop)."""
    out, i = [], 0
    while i < len(notes):
        on, off, p = notes[i]
        if i + 1 < len(notes):
            on2, off2, p2 = notes[i + 1]
            short = off - on < SCOOP_S.get(p2 - p, 0)
            if short and on2 - off <= GAP_S and not syllable_at(on2, on, off2, times, bright):
                out.append((on, off2, p2, True))
                i += 2
                continue
        out.append((on, off, p, False))
        i += 1
    return out


def loud_starts(notes, times, level):
    """A note after a gap, or after a dip in one pitch, starts where its level comes within START_DB of its top:
    pYIN hears the pitch before the vowel is loud."""
    out = []
    for on, off, p, scoop in notes:
        prev = out[-1] if out else None
        after_gap = prev is None or on - prev[1] > GAP_S
        after_dip = not after_gap and prev[2] == p
        if after_gap or after_dip:
            frames = np.flatnonzero((times >= on - 0.005) & (times < min(off, on + START_REACH_S)))
            if len(frames):
                loud = float(times[frames[level[frames] >= level[frames].max() - START_DB][0]])
                on = loud if off - loud >= MIN_S else on
        out.append((on, off, p, scoop))
    return out


def soft_notes(notes, times, level):
    """The notes with a flag: SOFT_DB or more below the loudest note that starts within SOFT_REACH_S."""
    peaks = [level[(times >= on) & (times < off)].max(initial=-120.0) for on, off, *_ in notes]
    out = []
    for note, peak in zip(notes, peaks):
        near = [other for (on, *_), other in zip(notes, peaks) if abs(on - note[0]) <= SOFT_REACH_S]
        out.append((*note, max(near) - peak >= SOFT_DB))
    return out


def octave_errors(notes, work):
    """The notes with the doubt flag also set where the vocal stem is OCTAVE_DB weaker at the pitch than an octave higher."""
    spectrum, times = cqt(work / 'lead.wav', work / 'cqt_lead.npy')
    out = []
    for on, off, pitch, scoop, doubt, detune in notes:
        frames = (times >= on) & (times < off)
        k = pitch - LOWEST_MIDI
        if frames.any() and 0 <= k < len(spectrum) - 12:
            below = np.median(20 * np.log10((spectrum[k, frames] + 1e-9) / (spectrum[k + 12, frames] + 1e-9)))
            doubt = doubt or below <= -OCTAVE_DB
        out.append((on, off, pitch, scoop, doubt, detune))
    return out


def sung_notes(times, pitch, level, bright):
    """Notes as (onset s, end s, MIDI pitch, starts with a scoop, doubtful: much softer than the notes near it, between())."""
    hop = times[1] - times[0]
    least = round(MIN_S / hop)
    voiced = ~np.isnan(pitch)
    if not voiced.any():
        return []
    pitch = in_tune(pitch)
    edges = np.flatnonzero(np.diff(np.concatenate([[0], voiced.astype(int), [0]])))
    notes = []
    for a, b in zip(edges[::2], edges[1::2]):
        if b - a < least:
            continue
        path = semitone_path(pitch[a:b])
        cuts = [0, *(np.flatnonzero(np.diff(path)) + 1), b - a]
        parts = [[a + s, a + e, int(path[s])] for s, e in zip(cuts, cuts[1:])]
        while len(parts) > 1:
            k = min(range(len(parts)), key=lambda i: parts[i][1] - parts[i][0])
            if parts[k][1] - parts[k][0] >= least:
                break
            j = min((i for i in (k - 1, k + 1) if 0 <= i < len(parts)), key=lambda i: abs(parts[i][2] - parts[k][2]))
            parts[j][0], parts[j][1] = min(parts[j][0], parts[k][0]), max(parts[j][1], parts[k][1])
            del parts[k]
        joined = [parts[0]]
        for part in parts[1:]:
            if part[2] == joined[-1][2]:
                joined[-1][1] = part[1]
            else:
                joined.append(part)
        notes += [(times[s], times[e - 1] + hop, p) for start, end, p in joined for s, e in at_dips(bright, start, end, least)]
    notes = soft_notes(loud_starts(join_scoops(notes, times, bright), times, level), times, level)
    return [(*note, between(note, times, pitch)) for note in notes]


def in_tune(pitch):
    """The pitch moved by the circular mean of its distances to the nearest semitone: the singer or the recording can be off A440."""
    voiced = pitch[~np.isnan(pitch)]
    if not len(voiced):
        return pitch
    return pitch - np.angle(np.exp(2j * np.pi * (voiced - np.round(voiced))).mean()) / (2 * np.pi)


def sung_name(pitch, key):
    """The semitone of a sung pitch, with + or - when it is 30 cents or more above or below it; . when not sung."""
    if np.isnan(pitch):
        return '.'
    near = int(round(pitch))
    return name(near, key) + ('+' if pitch - near >= 0.3 else '-' if pitch - near <= -0.3 else '')


def contour(bar, grid, times, pitch, dips, key):
    """The sung pitch of each slot of the bar in 4 steps, equal steps joined; ' marks a step with a syllable start (a dip)."""
    cells = []
    for slot in range(grid.count(bar) * grid.slots):
        steps = []
        for k in range(4):
            start, end = (grid.time(grid.first(bar) + (slot + x / 4) / grid.slots) for x in (k, k + 1))
            inside = pitch[(times >= start) & (times < end)]
            sung = inside[~np.isnan(inside)]
            text = sung_name(np.median(sung), key) if len(sung) and len(sung) >= len(inside) / 2 else '.'
            steps.append(("'" if ((dips >= start) & (dips < end)).any() else '') + text)
        joined = [step for i, step in enumerate(steps) if i == 0 or step != steps[i - 1]]
        if joined != ['.']:
            cells.append(f'{slot}[{" ".join(joined)}]')
    return ' '.join(cells)


def fine_rows(bar, grid, times, pitch, level, bright, key):
    """Each slot of the bar in 3 steps: the sung pitch, and the level and the level above BRIGHT_HZ in dB below their 99th percentile."""
    top, bright_top = np.percentile(level, 99), np.percentile(bright, 99)
    rows = []
    for slot in range(grid.count(bar) * grid.slots):
        steps = []
        for k in range(3):
            start, end = (grid.time(grid.first(bar) + (slot + x / 3) / grid.slots) for x in (k, k + 1))
            inside = (times >= start) & (times < end)
            sung = pitch[inside][~np.isnan(pitch[inside])]
            text = sung_name(np.median(sung), key) if len(sung) > inside.sum() / 2 else '.'
            steps.append(f'{text} {level[inside].max(initial=-120) - top:.0f}/{bright[inside].max(initial=-120) - bright_top:.0f}')
        rows.append(f'    {slot}: ' + '  '.join(f'{step:<13}' for step in steps).rstrip())
    return rows


def between(note, times, pitch):
    """+1 or -1 when the middle half of the note is BETWEEN_C or more above or below its semitone, else 0."""
    sung = pitch[(times >= note[0]) & (times < note[1])]
    sung = sung[~np.isnan(sung)]
    quarter = len(sung) // 4
    cents = 100 * (np.median(sung[quarter:len(sung) - quarter]) - note[2]) if len(sung) else 0.0
    return int(np.sign(cents)) if abs(cents) >= BETWEEN_C else 0


def sung_width(grid):
    """Sixteenths in a slot of the sung tune: 2 in a fast song."""
    return 2 if float(np.median(np.diff(grid.beats))) / grid.slots < EIGHTH_S else 1


def on_grid(notes, grid, width=1, weak_s=WEAK_S, leap=LEAP):
    """Notes as [slot, sixteenths, pitch, marks], one for each slot of `width` sixteenths; marks are ^ (scoop), ~ (onset late in its slot),
    + or - (sung between the pitch and the semitone above or below) and ? (doubtful).
    Of two notes that round to one slot, the later one moves a slot on when it starts after the slot; else the longer one stays."""
    out = []
    for on, off, pitch, scoop, soft, detune in notes:
        start = grid.slot(on) / width
        note = [int(round(start)), int(round(grid.slot(off) / width)), pitch, off - on < weak_s or soft, off - on, scoop, start, detune]
        if out and note[0] <= out[-1][0]:
            note[0] = out[-1][0]
            if start > note[0] and off - on >= WEAK_S / 2:
                note[0] += 1
            elif out[-1][4] >= off - on:
                continue
            else:
                out.pop()
        out.append(note)
    reliable = [i for i, note in enumerate(out) if not note[3]]
    marked = []
    for i, (slot, end, pitch, weak, _, scoop, start, detune) in enumerate(out):
        length = max(1, min(end, out[i + 1][0] if i + 1 < len(out) else end) - slot)
        before, after = [j for j in reliable if j < i][-3:], [j for j in reliable if j > i][:3]
        near = [out[j][2] for j in before + after]
        is_leap = leap is not None and len(near) > 1 and abs(pitch - float(np.median(near))) >= leap
        marks = ('^' if scoop else '') + ('~' if start - slot > LATE else '') + {1: '+', -1: '-', 0: ''}[detune] + ('?' if weak or is_leap else '')
        marked.append([slot * width, length * width, pitch, marks])
    return marked


def line_bars(notes, grid, octave):
    """on_grid notes as {bar: [(slot in the bar, sixteenths, pitch, marks)]}, and the count of notes before bar 1 (`roll` does not show them)."""
    bars, early = {}, 0
    for slot, length, pitch, marks in notes:
        if slot < 0:
            early += 1
            continue
        bar, place = grid.place(slot)
        bars.setdefault(bar, []).append((place, length, pitch + 12 * octave, marks))
    return bars, early


def top_line(notes, floor):
    """The highest note of each slot among the (slot, pitch) notes from `floor` up."""
    top = {}
    for slot, pitch in notes:
        if pitch >= floor:
            top[slot] = max(pitch, top.get(slot, 0))
    return sorted(top.items())


def parallel_bars(line, other, grid, octaves, share, least, instrument):
    """(bar, other bar, octaves up) where a bar of `line` and a bar of `other` have the same phrase; both are (slot, pitch) notes.
    Two bars pass when `share` of the notes of the bar are in the other bar, the octaves higher and at most PAR_REACH slots away,
    and PAR_SHARE of the notes of the other bar are in the bar. Of an instrument, the other bar is its top line from the lowest
    note of the bar: the chords below it are not the phrase. Bars count in a run of 2 or more at one distance and octave that
    shares PAR_NOTES notes. With an instrument, one bar between two passing bars is in the run: a bar where the voice is 2 slots
    from the instrument does not pass, and that bar needs the instrument most."""
    near = lambda notes: {(slot + d, pitch) for slot, pitch in notes for d in range(-PAR_REACH, PAR_REACH + 1)}

    def bars(notes):
        groups = {}
        for note in notes:
            groups.setdefault(grid.place(note[0])[0], []).append(note)
        return groups

    line_near, other_near, other_bars, shared = near(line), near(other), bars(other), {}
    for a, sung in bars(line).items():
        if len(sung) < least:
            continue
        low = min(pitch for _, pitch in sung)
        for b, played in other_bars.items():
            if a == b and not instrument:
                continue
            for octave in octaves:
                shift, up = (grid.first(b) - grid.first(a)) * grid.slots, 12 * octave
                played_line = top_line(played, low + up) if instrument else played
                here = sum((slot + shift, pitch + up) in other_near for slot, pitch in sung)
                there = sum((slot - shift, pitch - up) in line_near for slot, pitch in played_line)
                if here >= share * len(sung) and len(played_line) >= least and there >= PAR_SHARE * len(played_line):
                    shared[a, b, octave] = here
    passes = lambda a, b, octave: (a, b, octave) in shared
    in_run = lambda a, b, octave: passes(a, b, octave) or (instrument and passes(a - 1, b - 1, octave) and passes(a + 1, b + 1, octave))
    out = []
    for a, b, octave in shared:
        if in_run(a - 1, b - 1, octave):
            continue
        run = 1
        while in_run(a + run, b + run, octave):
            run += 1
        if run >= 2 and sum(shared.get((a + i, b + i, octave), 0) for i in range(run)) >= PAR_NOTES:
            out += [(a + i, b + i, octave) for i in range(run)]
    return sorted(out)


def sung_again(notes, grid):
    """Bar pairs where the voice sings one phrase again; each pair in both orders."""
    sung = [(slot, pitch) for slot, _, pitch, _ in notes if slot >= 0]
    return [(a, b) for a, b, _ in parallel_bars(sung, sung, grid, [0], PAR_SHARE, 3, False)]


def played_phrases(notes, work, grid):
    """(sung bar, bar of the instrument, octaves that the instrument is higher) where the shown notes of the models have the sung
    phrase, and the model letters of each shown note by (slot, pitch). The doubtful sung notes do not count."""
    sure = [(slot, pitch) for slot, _, pitch, marks in notes if slot >= 0 and '?' not in marks]
    played = {(round(n[0]), n[2]): n[6] for n in merged(view_notes(work, 'mix'), grid) if n[7] and round(n[0]) >= 0}
    return parallel_bars(sure, sorted(played), grid, range(-2, 3), INST_SHARE, 2, True), played


def sheet(work):
    """sheet.json of `step sheet`, or None in a folder made before it."""
    path = work / 'sheet.json'
    return read_json(path) if path.exists() else None


def has_pitch_class(slot, pitch, notes, width):
    return any(abs(slot - s) <= width and (pitch - p) % 12 == 0 for s, p in notes)


def sheet_marks(notes, sung, width):
    """The on_grid notes with s where the sung melody of the sheet model has the pitch class within one slot (4 songs: 93-99% of
    the s notes true; Vocadito, solo voice: 76% true, and 52% of the other notes)."""
    return [[slot, length, pitch, marks + 's' * has_pitch_class(slot, pitch, sung, width)] for slot, length, pitch, marks in notes]


def sheet_lines(melody, grid, width, track, octave):
    """{bar: [(slot in the bar, pitch)]} of the sheet melody notes of one track (0 sung, 1 played), all as (slot, pitch), and {(bar, slot in the bar): length}."""
    placed = on_grid([(n['start'], n['end'], n['pitch'], False, False, 0) for n in melody if n['track'] == track], grid, width)
    notes = [(slot, p) for slot, _, p, _ in placed]
    bars, lengths = {}, {}
    for slot, length, p, _ in placed:
        if slot >= 0:
            bar, place = grid.place(slot)
            bars.setdefault(bar, []).append((place, p + 12 * octave))
            lengths[bar, place] = length
    return bars, notes, lengths


def cmd_tune(a):
    from scipy.signal import find_peaks
    grid = saved_grid(a.work)
    width = sung_width(grid)
    times, pitch, level, bright = f0 = vocal_f0(a.work)
    notes = on_grid(octave_errors(sung_notes(*f0), a.work), grid, width)
    form = sheet(a.work)
    if not notes and not (form and form.get('melody')):
        sys.exit('no sung notes in lead.wav')
    again = sung_again(notes, grid)
    key = bar_keys(a.work, grid)
    doubled, played = played_phrases(notes, a.work, grid)
    covered, extra, played_by_sheet, sheet_lengths = {}, {}, {}, {}
    if form:
        covered, sung, sheet_lengths = sheet_lines(form['melody'], grid, width, 0, a.octave)
        mine = [(slot, p) for slot, _, p, _ in notes]
        for slot, p in sung:
            if slot >= 0 and not has_pitch_class(slot, p, mine, width):
                bar, place = grid.place(slot)
                extra.setdefault(bar, []).append((place, p + 12 * a.octave))
        played_by_sheet = sheet_lines(form['melody'], grid, width, 1, a.octave)[0]
        notes = sheet_marks(notes, sung, width)
    bars, early = line_bars(notes, grid, a.octave)
    played_by_sheet = {bar: line for bar, line in played_by_sheet.items() if bar not in bars}
    # 79 MIR-ST500 songs: note F .84 with the sheet notes in their bars, .73 with only the s notes there (fewer notes, later onsets)
    lines = {bar: [(slot, p) for slot, _, p, marks in line if '?' not in marks] for bar, line in bars.items()} | covered
    beat_key = lambda bar, slot: f'{bar}:{round(1 + slot / grid.slots, 3):g}'
    lengths = {beat_key(bar, slot): length for bar, line in bars.items() if bar not in covered for slot, length, _, marks in line if '?' not in marks}
    lengths |= {beat_key(bar, slot): length for (bar, slot), length in sheet_lengths.items() if bar in covered}
    raised = set(bar_list(a.bars)) if a.bars else set(lines)
    melody = {beat_key(bar, slot): name(p if bar in raised else p - 12 * a.octave, key(bar)) for bar in sorted(lines) for slot, p in lines[bar]}
    pitches = sorted(n[2] for n in notes)
    count = lambda mark: sum(mark in n[3] for n in notes)
    range_text = f'; sung range {name(pitches[0])}-{name(pitches[-1])}, median {name(pitches[len(pitches) // 2])}' if pitches else ''
    print(f'{len(notes) - early} sung notes in bars {bar_ranges(sorted(bars))}' + (f' and {early} before bar 1' if early else '') + range_text
          + (f', printed {a.octave:+d} octave' if a.octave else '') + f'; {count("^")} scoops (^), {count("~")} late in the slot (~), {count("?")} doubtful (?)' + (f', {count("s")} in the sheet model (s); sheet notes that the line does not have: {sum(map(len, extra.values()))} in sung bars, {sum(map(len, played_by_sheet.values()))} played in bars with no sung note' if form else '; no sheet.json: `step sheet` adds the s marks')
          + f'; tune.json gets {len(melody)} notes: the line without the ? notes' + ('; in bars where the sheet model has sung notes, its notes instead' if form else ''))
    print(f'bar | slot:pitch/sixteenths, {grid.per_bar * grid.slots} slots in a bar; ^ = starts with a scoop from below, written at the scoop; '
          f'~ = the onset is late in its slot; ' + ('the song is fast: the notes are on eighths (even slots); ' if width == 2 else '') + f'+ or - = sung {BETWEEN_C} cents or more above or below the pitch; ? = shorter than {WEAK_S} s, {SOFT_DB} dB softer than a note near it, an octave error, or an octave from the notes around it' + ('; s = the sheet model has the pitch class within one slot' if form else ''))
    if extra or played_by_sheet:
        print('`sheet` under a bar: sung notes of the sheet model that the line does not have; `played`: its played melody in a bar with no sung note; as slot:pitch')
    if again:
        print('=N after a bar: the voice sings the phrase of the bar again in bar N')
    if doubled:
        print('`inst N` under a bar: an instrument plays the phrase of the bar in bar N; its notes as slot:pitch in the octave of the tune, with the model letters of `roll`')
    tuned = in_tune(pitch) + 12 * a.octave
    dips = times[find_peaks(-bright, prominence=DIP_DB, distance=round(MIN_S / (times[1] - times[0])))[0]]
    if a.contour:
        print("`f0` under a bar: the sung pitch of each slot in 4 steps, slot[pitches]; + or - = 30 cents or more above or below; ' = a syllable starts")
    if a.fine:
        print(f'under a bar, each slot in 3 steps: pitch level/bright, in dB below the 99th percentile of lead.wav; bright is the level above {BRIGHT_HZ} Hz: a consonant lowers it')
    for bar in bar_list(a.bars) if a.bars else sorted(set(bars) | set(extra) | set(played_by_sheet)):
        same = [str(b) for x, b in again if x == bar]
        print(f'{grid.label(bar, grid.slots)} | ' + ' '.join(f'{slot}:{name(p, key(bar))}/{length}{marks}' for slot, length, p, marks in bars.get(bar, []))
              + (' | =' + ','.join(same) if same else ''))
        sure = [p for _, _, p, marks in bars.get(bar, []) if '?' not in marks]
        instrument = [(b, octave) for x, b, octave in doubled if x == bar]
        if sure and instrument:
            b, octave = instrument[0]
            there = top_line([n for n in played if grid.place(n[0])[0] == b], min(sure) + 12 * (octave - a.octave))
            print(f'  inst {b} | ' + ' '.join(f'{grid.place(slot)[1]}:{name(p + 12 * (a.octave - octave), key(bar))}{letters(played[slot, p], readers_in(a.work))}' for slot, p in there))
        for label, lines in (('sheet', extra), ('played', played_by_sheet)):
            if lines.get(bar):
                print(f'  {label} | ' + ' '.join(f'{place}:{name(p, key(bar))}' for place, p in lines[bar]))
        if a.contour:
            print(f'  f0 | {contour(bar, grid, times, tuned, dips, key(bar))}')
        if a.fine:
            print('\n'.join(fine_rows(bar, grid, times, tuned, level, bright, key(bar))))
    write_json(a.work / 'tune.json', dict(melody=melody, lengths={key: lengths[key] for key in melody if key in lengths}), indent=1)
    print(f'draft melody without the doubtful notes' + ('; in bars where the sheet model has sung notes, its notes instead' if form else '') + f': {(a.work / "tune.json").as_posix()} ({len(melody)} notes)')


# ---------------------------------------------------------------- bass line

def bass_line(work, grid):
    """The bass stem as [slot, sixteenths, pitch, marks] of on_grid. Empty when the stem is silent.
    weak_s=0 and leap=None: fused_bass already confirms short notes with dt, and octave leaps are normal in bass lines
    (without vocal ? flags, bass share rises .809 -> .886 on 24 RWC dev, .721 -> .859 train, .711 -> .754 MulTTiPop)."""
    return on_grid([(n['on'], n['off'], n['p'], False, False, 0) for n in model_notes(work, 'bass')], grid, weak_s=0, leap=None)


def drum_bars(work, grid):
    """{bar: {letter: {slots}}} from drums.json, or {} when absent or silent."""
    path = work / 'drums.json'
    if not path.exists():
        return {}
    bars = {}
    for drum, letter in (('kick', 'K'), ('snare', 'S'), ('hh', 'H')):
        for t in read_json(path).get(drum, []):
            slot = int(round(grid.slot(t)))
            if slot >= 0:
                bar, place = grid.place(slot)
                bars.setdefault(bar, {}).setdefault(letter, set()).add(place)
    return bars


def drum_text(cells):
    return ' | '.join(f'{k} ' + ' '.join(map(str, sorted(cells[k]))) for k in 'KSH' if k in cells)


def cmd_drums(a):
    grid = saved_grid(a.work)
    if not (a.work / 'drums.json').exists():
        sys.exit('no drums.json: `step drumparts` makes it')
    bars = drum_bars(a.work, grid)
    if not bars:
        sys.exit('no drum hits: the drum stem is silent')
    print(f'drums: bar | K kick, S snare, H hi-hat ({grid.per_bar * grid.slots} slots/bar; no toms/cymbals)')
    for bar in bar_list(a.bars) if a.bars else sorted(bars):
        print(f'{grid.label(bar, grid.slots)} | ' + drum_text(bars.get(bar, {})))


def cmd_bass(a):
    grid = saved_grid(a.work)
    bars, _ = line_bars(bass_line(a.work, grid), grid, a.octave)
    key = bar_keys(a.work, grid)
    if not bars:
        sys.exit('the bass stem is silent: read the bass from `roll`')
    print(f'bass stem: notes in bars {bar_ranges(sorted(bars))}; bar | slot:pitch/sixteenths, {grid.per_bar * grid.slots} slots in a bar; '
          '~ = the onset is late in its slot')
    for bar in bar_list(a.bars) if a.bars else sorted(bars):
        print(f'{grid.label(bar, grid.slots)} | ' + ' '.join(f'{slot}:{name(p, key(bar))}/{length}{marks}' for slot, length, p, marks in bars.get(bar, [])))


# ---------------------------------------------------------------- grid

def repair(beats, beat=None):
    """Merge two beats that are too near, bring all beats to one metric level, drop a beat between two beats, and fill gaps.
    With `beat` (s), that beat is the level, and the local beat stays within 0.7 to 1.4 of it.
    Returns the beats, and the times of the beats that were added (None when the tracker had two levels: then half of them are added)."""
    kept = [float(beats[0])]
    rough = float(np.median(np.diff(beats)))
    for b in map(float, beats[1:]):
        if b - kept[-1] < 0.25 * rough:               # the tracker gave one beat as two peaks
            kept[-1] = (kept[-1] + b) / 2
        else:
            kept.append(b)
    gaps = np.diff(kept)
    period = beat or float(np.median(gaps))
    ratio = gaps / period
    two_levels = beat is None and np.mean(np.minimum(np.abs(ratio - 0.5), np.abs(ratio - 1.5)) <= LEVEL_REACH) >= LEVEL_SHARE
    if two_levels:
        period /= 2                                   # use the fast one
    out, recent, added = [kept[0]], [period], []
    for i in range(1, len(kept)):
        local = float(np.median(recent[-4:]))
        ratio = (kept[i] - out[-1]) / local
        if ratio < EXTRA_BEAT and i + 1 < len(kept):
            after = (kept[i + 1] - out[-1]) / local
            next_in_time = after < 1.4
            # an off-beat of the tracker: kept, its short step pulled the local beat to half (MIR-ST500 401)
            next_on_grid = abs(after - round(after)) <= LEVEL_REACH
            if next_in_time or next_on_grid:
                continue                              # a beat between two beats of the grid
        count = round(ratio) if ratio >= 1.7 else 1   # rubato can make one beat 1.6 times as long
        step = (kept[i] - out[-1]) / count
        added += [out[-1] + step * k for k in range(1, count)]
        out += [out[-1] + step * k for k in range(1, count)] + [kept[i]]
        if beat is None or 0.7 < step / beat < 1.4:
            recent.append(step)
    return np.array(out), None if two_levels else added


def cover(beats, first, last):
    """Add beats at the local tempo until the grid starts before `first` and ends after `last`."""
    beats = list(beats)
    head, tail = float(np.median(np.diff(beats[:5]))), float(np.median(np.diff(beats[-5:])))
    while beats[0] > first + 0.25 * head:
        beats.insert(0, beats[0] - head)
    while beats[-1] < last:
        beats.append(beats[-1] + tail)
    return np.array(beats)


def snap(beats, onsets, weights, reach=0.04):
    """Move each beat to the weighted mean of the note onsets next to it (the tracker has steps of 20 ms)."""
    out = []
    for b in beats:
        close = np.abs(onsets - b) <= reach
        out.append(float(np.average(onsets[close], weights=weights[close])) if close.any() else float(b))
    return np.array(out)


def phase_path(phase, per_bar):
    """The beat of the bar that the bars start on at each tracked downbeat: the path with the fewest downbeats off it, where a move
    to another beat costs PHASE_MOVE downbeats. Of two equal paths, the one that moves later."""
    off = phase[:, None] != np.arange(per_bar)
    cost, back = off[0].astype(float), []
    for row in off[1:]:
        moved = cost.min() + PHASE_MOVE
        back.append(np.where(cost < moved, np.arange(per_bar), cost.argmin()))
        cost = np.minimum(cost, moved) + row
    path = [int(cost.argmin())]
    for step in reversed(back):
        path.append(int(step[path[-1]]))
    return np.array(path[::-1])


def bar_phase(beats, downbeats, first_onset):
    """Beats in a bar, and the index of the beat that starts bar 1 (the bar with the first note)."""
    # two downbeats near one beat count once, as in odd_bars; else the median gap can be 0 beats
    index = np.unique([int(np.abs(beats - d).argmin()) for d in downbeats])
    if len(index) < 2:
        sys.exit('the tracked downbeats fall on fewer than two beats: the recording is too short or has no steady beat')
    per_bar = int(np.median(np.diff(index)))
    path = phase_path(index % per_bar, per_bar)
    first_beat = int(np.searchsorted(beats, first_onset + 0.25 * np.median(np.diff(beats)), side='right')) - 1
    phase = int(path[min(np.searchsorted(index, first_beat), len(path) - 1)])
    return per_bar, first_beat - (first_beat - phase) % per_bar


def line_evidence(work, beats, downbeats):
    """For each beat, how much it is a bar line: the share of the chord probabilities that changes at the beat, and PLACE_DOWNBEAT
    for a tracked downbeat (`downbeats` has their beat indexes)."""
    _, frames = chord_frames(work)
    frame = lambda seconds: min(round(max(seconds, 0) * CHORD_SR / CHORD_HOP), len(frames) - 1)
    chords = np.array([frames[frame(a):max(frame(b), frame(a) + 1)].mean(0) for a, b in zip(beats, beats[1:])])
    evidence = PLACE_DOWNBEAT * np.isin(np.arange(len(beats)), downbeats)
    evidence[1:-1] += 1 - np.minimum(chords[:-1], chords[1:]).sum(1)
    return evidence


def odd_bars(work, beats, downbeats, per_bar, first):
    """{bar: beats} of the bars that do not have per_bar beats. Where the tracked downbeats move to another beat of the bar and stay
    there, one bar is shorter or longer: of the bars up to PLACE_REACH bars from the move, the one that puts the most evidence on
    the bar lines around it. A bar has 2 to per_bar + 1 beats. `first` is the index of the beat that starts bar 1."""
    index = np.unique([int(np.abs(beats - d).argmin()) for d in downbeats])
    phase = (index - first) % per_bar
    path = phase_path(phase, per_bar)
    lines, state = index[phase == path], path[phase == path]
    if (state == state[0]).all():
        return {}
    evidence = line_evidence(work, beats, index)
    on_lines = lambda start, end: sum(evidence[line] for line in range(start, end + 1, per_bar) if 0 <= line < len(beats))
    out = [int(lines[0])]
    for a, b, same in zip(lines, lines[1:], state[:-1] == state[1:]):
        if same:
            out += range(out[-1] + per_bar, b + 1, per_bar)
            continue
        after = lambda last: b + per_bar * -((b - last - 2) // per_bar)        # the first bar line of the new part: 2 beats or more after `last`
        tracked = a + per_bar * ((b - 2 - a) // per_bar)                       # regular bars as far as they go before the move
        places = [tracked + per_bar * k for k in range(-PLACE_REACH, PLACE_REACH + 1)]
        last = max(places, key=lambda place: (on_lines(places[0], place) + on_lines(after(place), after(places[-1])), -abs(place - tracked)))
        out = [line for line in out if line < places[0]] or places[:1]
        out += [*range(out[-1] + per_bar, last + 1, per_bar), *range(after(last), max(b, after(last)) + 1, per_bar)]
    # the bars of the part with bar 1 start on beat `own` of the bars of the grid, when a field moved bar 1
    own = int(state[max(np.searchsorted(lines, first, side='right') - 1, 0)])
    out = np.array(out) - own + per_bar * (own > per_bar // 2)
    out = np.r_[first, np.arange(out[0] - per_bar, first, -per_bar)[::-1], out[out > first]]
    return {bar: int(count) for bar, count in enumerate(np.diff(out), 1) if count != per_bar}


def field_value(pair, pattern):
    """The value of a grid field such as shift=-2, when it matches the pattern."""
    value = pair.partition('=')[2]
    if not re.fullmatch(pattern, value):
        sys.exit(f'not a valid grid field: {pair}; fields: {GRID_FIELDS}')
    return value


def fuse_beats(sources, fps=50, sigma=2.0, min_dist=7):
    """2-of-3 consensus beats and downbeats from 3 trackers via a 50 Hz Gaussian curve (sigma=40 ms)."""
    from scipy.ndimage import maximum_filter1d
    max_t = max((max(s['beats'], default=0.0) for s in sources), default=0.0) + 1.0
    if max_t <= 1.0:
        return sources[0]
    n, radius = int(math.ceil(max_t * fps)) + 1, int(math.ceil(4 * sigma))
    def curve(key):
        out = np.zeros(n)
        for s in sources:
            c = np.zeros(n)
            for t in s.get(key) or ():
                center = t * fps
                i0 = round(center)
                lo, hi = max(0, i0 - radius), min(n, i0 + radius + 1)
                if lo < hi:
                    c[lo:hi] = np.maximum(c[lo:hi], np.exp(-0.5 * ((np.arange(lo, hi) - center) / sigma) ** 2))
            out += c
        return out / len(sources)
    bc, dc = curve('beats'), curve('downbeats')
    mx = maximum_filter1d(bc, size=2 * min_dist + 1, mode='constant')
    beats, last_i = [], -min_dist
    for i in np.where((bc == mx) & (bc >= 0.5))[0]:
        if i - last_i < min_dist:
            continue
        last_i = int(i)
        delta = 0.0
        if 0 < i < n - 1:
            denom = bc[i - 1] - 2 * bc[i] + bc[i + 1]
            if abs(denom) > 1e-9:
                delta = float(np.clip(0.5 * (bc[i - 1] - bc[i + 1]) / denom, -0.5, 0.5))
        beats.append((i + delta) / fps)
    if len(beats) < 4:
        return sources[0]
    downbeats = [t for t in beats if dc[max(0, round(t * fps) - 3):min(n, round(t * fps) + 4)].max() >= 0.5]
    if len(downbeats) < 2:
        downbeats = list(sources[0].get('downbeats') or ())
    return dict(beats=beats, downbeats=downbeats)


def tracked_beats(work):
    """2-of-3 consensus of Beat This!, SheetSage2 and md_beat_this when all three exist, else beats.json."""
    bt = read_json(work / 'beats.json')
    md_path, ss_path = work / 'beats_md.json', work / 'sheet.json'
    if not (md_path.exists() and ss_path.exists()):
        return bt
    md, ss = read_json(md_path), read_json(ss_path)
    if not (md.get('beats') and ss.get('beats')):
        return bt
    return fuse_beats([bt, ss, md])


def tracked_grid(work, fields):
    """The grid after the grid fields, as grid.json has it (beats from beat 1 of bar 1), and a dict with what `grid` reports."""
    notes = [n for n in combined(work) if len(n['by']) > 1]      # onsets that two or more models have
    on = np.array([n['on'] for n in notes])
    weight = np.array([n['v'] or n['amp'] or 1 for n in notes], float)
    tracked = tracked_beats(work)
    if not notes:
        sys.exit('no note onset that two models have: there is nothing to fit a grid to')
    if len(tracked['downbeats']) < 2:
        sys.exit('the beat tracker found fewer than two bars: the recording is too short or has no steady beat')
    beat = None
    for pair in fields:
        if pair.partition('=')[0] == 'beat':
            beat = float(field_value(pair, r'(?=.*[1-9])\d+(\.\d+)?'))
    beats, added = repair(np.array(tracked['beats']), beat)
    beats = cover(beats, on.min(), on.max())
    downbeats = np.array(tracked['downbeats'])
    per_bar, first = bar_phase(beats, downbeats, on.min())
    quarters, declared = 1, {}
    for pair in fields:
        key, _, value = pair.partition('=')
        if key == 'beat':
            continue                                # repair used it
        if key == 'beats_per_bar':
            per_bar = int(field_value(pair, r'[1-9]\d*'))
        elif key == 'shift':                        # bar 1 starts this number of beats later (negative: earlier)
            first += int(field_value(pair, r'-?\d+'))
        elif pair in ('level=half', 'level=third'): # the true beat is two or three tracked beats
            count = 2 if value == 'half' else 3
            beats, first = beats[first % count::count], first // count
            beats = cover(beats, beats[0], on.max())     # taking every second or third beat can end the grid before the last onset
        elif pair == 'level=double':                # the true beat is half a tracked beat
            beats, first = np.sort(np.r_[beats, (beats[:-1] + beats[1:]) / 2]), first * 2
        elif key == 'quarters_per_beat':
            quarters = float(field_value(pair, r'[1-9]\d*(\.\d+)?'))
        elif re.fullmatch(r'bar=[1-9]\d*(-\d+)?:[1-9]\d*', pair):   # bar=33:2 or bar=59-66:3: these bars have this number of beats
            bars, _, count = value.partition(':')
            declared |= dict.fromkeys(bar_list(bars), int(count))
        else:
            sys.exit(f'unknown grid field {pair}; fields: {GRID_FIELDS}')
    while first < 0:
        beats, first = np.r_[2 * beats[0] - beats[1], beats], first + 1
    if len(beats) - first < 2:
        sys.exit(f'the grid fields leave fewer than two beats from bar 1: {" ".join(fields)}')
    found = odd_bars(work, beats, downbeats, per_bar, first)
    # bar fields give all the bars of another length: each one moves the later bars, also away from the place where a bar was found
    bars = {bar: count for bar, count in sorted((declared or found).items()) if count != per_bar}
    grid = dict(beats_per_bar=per_bar, quarters_per_beat=quarters, **({'bars': bars} if bars else {}), beats=snap(beats[first:], on, weight))
    placed = Grid(grid)
    agree = float(np.mean([placed.bar_at(position)[1] == 0 for position in np.round(placed.beat(downbeats))]))
    return grid, dict(agree=agree, added=added, on=on, weight=weight, found=found)


def drum_fit(times, strength, beat_s, start, eighths):
    """The constant grid (beat s, time of beat 0) fitted to the strong drum hits near its eighth notes (`eighths` in a beat: 2, or 3
    in a compound beat), from the given grid, and the count of the hits that fit; None for fewer than 16."""
    strong = strength > STRONG_HIT
    for _ in range(8):
        eighth = np.round((times - start) / (beat_s / eighths))
        fits = strong & (np.abs(times - start - eighth * beat_s / eighths) < FIT_REACH_S)
        if fits.sum() < 16:
            return None
        beat_s, start = np.linalg.lstsq(np.c_[eighth[fits] / eighths, np.ones(fits.sum())], times[fits], rcond=None)[0]
    return float(beat_s), float(start), int(fits.sum())


def sixteenth_offsets(beats, times, slots):
    """Seconds from each time to the nearest sixteenth of the beats (`slots` in a beat)."""
    position = slots * beat_at(beats, times)
    return (position - np.round(position)) * float(np.median(np.diff(beats))) / slots


def drift(grid, beats, onsets):
    """The mean offset in ms of the onsets from the sixteenths of the beats (a circular mean, weighted by strength), in windows of
    DRIFT_BARS bars from bar 1; '--' for a window with fewer than 8 onsets."""
    times, strength = onsets[:2]
    position = beat_at(beats, times)
    window = np.array([(grid.bar_at(p)[0] - 1) // DRIFT_BARS for p in position], int)
    sixteenth_ms = 1000 * float(np.median(np.diff(beats))) / grid.slots
    out = []
    for w in range(max(window.max(initial=0), 0) + 1):
        inside = window == w
        turn = np.sum(strength[inside] * np.exp(2j * np.pi * grid.slots * position[inside]))
        out.append(f'{w * DRIFT_BARS + 1}:' + (f'{np.angle(turn) / (2 * np.pi) * sixteenth_ms:+.0f}' if inside.sum() >= 8 else '--'))
    return ' '.join(out)


def backbeat(grid, beats, drums):
    """Where the kick and the snare fall in the bars of the grid, and what the snare says of the bar start. The kick does not tell
    beat 1 from beat 3: in 22 RWC songs it was stronger on beat 3 in 6."""
    times, strength, kick_rise, snare_rise = drums
    strong = strength > STRONG_HIT
    kick = strong & (kick_rise > 0.5) & (kick_rise > snare_rise)
    snare = strong & (snare_rise > 0.5) & (snare_rise > kick_rise)
    places = [grid.bar_at(p) for p in beat_at(beats, times)]
    regular = np.array([bar >= 1 and bar not in grid.odd for bar, _ in places])
    per_beat = grid.slots // 2         # eighths in a beat: 3 in a compound beat
    eighth = np.array([round(per_beat * x) for _, x in places], int) % (per_beat * grid.per_bar)
    on_beat = eighth % per_beat == 0
    count = lambda hits: np.bincount(eighth[hits & regular & on_beat] // per_beat, minlength=grid.per_bar)
    kicks, snares, between = count(kick), count(snare), int((snare & regular & ~on_beat).sum())
    text = ('backbeat, kick/snare hits on each beat of the bar: ' + ' '.join(f'{b + 1}:{k}/{s}' for b, (k, s) in enumerate(zip(kicks, snares)))
            + f', snare between the beats {between}')
    if snares.sum() + between < 16 or grid.per_bar % 2:
        return text
    if between > snares.sum():
        # level=double makes a compound beat a dotted eighth
        return text if grid.slots == 6 else text + ': the snare is between the beats: the beat can be two times too slow (level=double)'
    if snares.sum() < 16:
        return text
    if grid.per_bar > 2 and np.sort(snares)[-1] >= 3 * np.sort(snares)[-2]:
        return text + f': the snare is on beat {snares.argmax() + 1} only: the beat can be two times too fast (level=half), or the drums play half time'
    beats_of = lambda first: ' and '.join(map(str, range(first, grid.per_bar + 1, 2)))
    if grid.per_bar == 2 and snares[1] >= 2 * snares[0]:
        return text + ': the snare is on beat 2: the bars start right'
    if snares[1::2].sum() >= 2 * snares[::2].sum():
        return text + f': the snare is on beats {beats_of(2)}: the bars start right, or {grid.per_bar // 2} beats off (the drums do not tell which)'
    if snares[::2].sum() >= 2 * snares[1::2].sum():
        return text + f': the snare is on beats {beats_of(1)}: the bars start one beat off: --set shift=1 or shift=-1'
    return text


def chord_change(work, grid):
    """How much the chords change at each beat of the bar (half the total variation of the chord probabilities of the beat before
    and the beat after it, a mean over the bars of per_bar beats), and what that says of the bar start; None without chords.npy."""
    if not (work / 'chords.npy').exists() or grid.per_bar < 2:
        return None
    _, frames = chord_frames(work)
    frame = lambda beat: round(max(grid.time(beat), 0) * CHORD_SR / CHORD_HOP)
    mean = lambda b0, b1: frames[frame(b0):max(frame(b1), frame(b0) + 1)].mean(0)
    reach, last = 1, grid.last_bar()
    bars = [bar for bar in range(2, last) if bar not in grid.odd and frame(grid.first(bar + 1) + reach) <= len(frames)]
    if len(bars) < 8:
        return None
    change = np.array([np.mean([0.5 * np.abs(mean(b - reach, b) - mean(b, b + reach)).sum() for b in (grid.first(bar) + k for bar in bars)])
                       for k in range(grid.per_bar)])
    text = 'chord change at each beat of the bar: ' + ' '.join(f'{k + 1}:{short(c)}' for k, c in enumerate(change))
    top = int(change.argmax())
    if top and change[top] >= CHANGE_LEAD * change[0]:
        return text + f': the chords change most on beat {top + 1}: the bars can start {top} beat{"s" * (top > 1)} off: add shift={top} or shift={top - grid.per_bar} to the fields'
    return text + (': the chords change most on beat 1' if not top else '')


def sheet_bars(work, grid):
    """One line on the bars of the sheet model against the grid, or None without sheet.json."""
    form = sheet(work)
    if form is None or not form['bars'] or len(form['beats']) < 2:
        return None
    inside = [line for line in form['bars'] if grid.beats[0] - SHEET_REACH_S <= line['start'] <= grid.beats[-1]]
    if not inside:
        return None
    meters = Counter(line['meter'] for line in inside)      # bars outside the grid have no bar number to print
    usual = meters.most_common(1)[0][0]
    ratio = float(np.median(np.diff(form['beats'])) / np.median(np.diff(grid.beats)))
    where, other = Counter(), set()
    for line in inside:
        beat = round(grid.beat(line['start']))
        bar, place = grid.bar_at(beat)
        if abs(grid.time(beat) - line['start']) > SHEET_REACH_S:
            where['between two beats'] += 1
        else:
            where['on a bar line' if place == 0 else f'on beat {int(place) + 1}'] += 1
        if line['meter'] != usual:
            other.add(bar + (place > grid.count(bar) / 2))
    total = max(1, sum(where.values()))
    text = (f'sheet model: its beat is {ratio:.2f} grid beats; its bars ' + ', '.join(f'{meter} {count}' for meter, count in meters.most_common(3))
            + f'; of its {total} bar lines in the grid: ' + ', '.join(f'{count / total:.0%} {place}' for place, count in where.most_common(4)))
    return text + (f'; its bars of another meter start at bars {bar_ranges(sorted(other))}' if other else '')


def key_of(name):
    """A key of the sheet model ('E:dorian') as (pitch class of the major key of its signature, minor). The other modes are the major
    (lydian, mixolydian) or minor key of their tonic, one sign off; phrygian dominant is the harmonic minor a fifth below (E -> Am)."""
    tonic, mode = name.split(':')
    pitch = NAMES.index(tonic)
    if mode == 'phrygian_dominant':
        pitch, minor = (pitch + 5) % 12, True
    else:
        minor = mode not in ('major', 'lydian', 'mixolydian')
    return (pitch + 3 * minor) % 12, minor


def sheet_key(keys, start, end):
    """The key of the sheet model in the seconds [start, end) as a pno key name, or None when it has no key there: the key signature
    with the most seconds, and of its major and relative minor key the one with more seconds."""
    seconds = Counter()
    for k in keys:
        inside = min(k['end'], end) - max(k['start'], start)
        if inside > 0:
            seconds[key_of(k['key'])] += inside
    if not seconds:
        return None
    signatures = Counter()
    for (major, _), inside in seconds.items():
        signatures[major] += inside
    major = signatures.most_common(1)[0][0]
    return MINOR_KEYS[(major - 3) % 12] if seconds[major, True] > seconds[major, False] else MAJOR_KEYS[major]


def bar_keys(work, grid):
    """A function of a bar that gives the key of its pitch names: the key of its draft section, else of the nearest bar in a draft
    section with a key; None (sharps) without keys in sheet.json."""
    sections = sheet_sections(work, grid) or {}
    keys = section_keys(work, grid, sections) or {}
    by_bar = {bar: keys[label] for label, text in sections.items() if label in keys for bar in section_bars(text)}

    def key(bar):
        if not by_bar:
            return None
        return by_bar.get(bar) or by_bar[min(by_bar, key=lambda b: abs(b - bar))]
    return key


def section_keys(work, grid, sections):
    """The sheet_key of each section of sheet_sections that has one. None when sheet.json has no keys."""
    keys = (sheet(work) or {}).get('keys')
    if not keys:
        return None
    out = {}
    for label, text in sections.items():
        bars = section_bars(text)
        key = sheet_key(keys, grid.bar_start(bars[0]), grid.bar_start(bars[-1] + 1))
        if key:
            out[label] = key
    return out


def sheet_sections(work, grid):
    """The sections of the sheet model in the form of song.json ({name: "A-B"}): a section joins the one before it when they have the
    same name (on 7 songs it then found 93% of the section starts within 2 s, and 81% of its starts were true), silence left out.
    None without sheet.json."""
    form = sheet(work)
    if form is None:
        return None
    last = grid.last_bar()

    def bar_line(seconds):
        bar, place = grid.bar_at(grid.beat(seconds))
        return bar + (place > grid.count(bar) / 2)

    runs = []
    for section in form['sections']:
        start, end = max(1, bar_line(section['start'])), min(last, bar_line(section['end']) - 1)
        if runs and runs[-1][0] == section['label']:
            runs[-1][2] = end
        else:
            runs.append([section['label'], start, end])
    for run, after in zip(runs, runs[1:]):
        run[2] = min(run[2], after[1] - 1)
    runs = [run for run in runs if run[1] <= run[2] and run[0] != 'silence']
    count, seen, out = Counter(label for label, *_ in runs), Counter(), {}
    for label, start, end in runs:
        seen[label] += 1
        out[f'{label} {seen[label]}' if count[label] > 1 else label] = f'{start}-{end}' if end > start else str(start)
    return out


def ends_only(bars, last):
    """True when each of `bars` is in the first or last 8 bars of a grid of more than 16 bars."""
    return last > 16 and all(bar <= 8 or bar > last - 8 for bar in bars)


def lead_in(before, first, period, per_bar):
    """(stem, start of its first loud frame, bars before `first`) for the stem that sounds first; `before` has the stem levels in frames
    of LEVEL_S from 0 s to `first`, the time of beat 1 of bar 1. The bars count from the end of the frame, because a stem that starts
    at 0.12 s makes the frame from 0 s loud."""
    sounding = [((np.flatnonzero(level > STEM_GATE_DB)[0] + 1) * LEVEL_S, stem) for stem, level in before.items() if (level > STEM_GATE_DB).any()]
    end, stem = min(sounding, default=(first, ''))
    return stem, end - LEVEL_S, math.ceil((first - end - 0.25 * period) / (per_bar * period))


def cmd_grid(a):
    g, report = tracked_grid(a.work, a.set or [])
    grid = Grid(g)
    beats, per_bar, on, weight = grid.beats, grid.per_bar, report['on'], report['weight']
    period = float(np.median(np.diff(beats)))
    index = np.arange(len(beats))
    beat_s, t0 = np.polyfit(index, beats, 1)
    constant = t0 + beat_s * index
    apart = np.abs(beats - constant)
    far_bars = sorted({grid.bar_at(i)[0] for i in index[apart > period / (2 * grid.slots)]})
    tempo = 60 / np.diff(beats)
    bar_of = lambda seconds: grid.bar_at(grid.beat(seconds))[0]
    print(f'tracked grid: beat {period:.3f} s = {60 / period:.0f} BPM ({np.percentile(tempo, 5):.0f} to {np.percentile(tempo, 95):.0f}), '
          f'{per_bar} beats in a bar ({report["agree"]:.0%} of the tracked downbeats agree), bar 1 at {beats[0]:.2f} s, {grid.last_bar()} bars')
    found = ', '.join(f'{bar} ({count} beats)' for bar, count in report['found'].items())
    if any(field.startswith('bar=') for field in a.set or []):
        print('bars of another length: ' + (', '.join(map(grid.label, grid.odd)) or 'none')
              + f'; the bar fields replace the bars that the tracked downbeats give: {found}' * bool(found))
    elif found:
        print(f'bars of another length: {found}. The tracked downbeats give them; the true bar can be a bar or two earlier or later: '
              f'look at the bars around it with roll. bar= fields replace them all (bar=1:{per_bar}: no such bar)')
    if far_bars and ends_only(far_bars, grid.last_bar()):
        print(f'constant grid: beat {beat_s:.4f} s from {t0:.3f} s; the tracked beats are more than half a sixteenth from it in '
              f'{len(far_bars)} bars ({bar_ranges(far_bars)}), at most {1000 * apart.max():.0f} ms: only the first or last 8 bars are far')
    elif far_bars:
        print(f'constant grid: beat {beat_s:.4f} s from {t0:.3f} s; the tracked beats are more than half a sixteenth from it in '
              f'{len(far_bars)} bars ({bar_ranges(far_bars)}), at most {1000 * apart.max():.0f} ms: the tempo changes, use the tracked grid')
    else:
        print(f'constant grid: beat {beat_s:.4f} s from {t0:.3f} s; the tracked beats are less than half a sixteenth from it in all bars '
              f'(at most {1000 * apart.max():.0f} ms): steady, use --constant')
    mixed = np.percentile(tempo, 95) / np.percentile(tempo, 5) >= LEVEL_RATIO
    if report['added'] is None:
        if not any(field.startswith('level=') for field in a.set or []) and not mixed:
            print('the tracker changed between two beat levels: the grid has the fast one (level=half gives the slow one)')
    else:
        added = [t for t in report['added'] if beats[0] <= t <= beats[-1]]
        if added:
            print(f'the tracker missed {len(added)} beats, added in bars {bar_ranges(sorted({bar_of(t) for t in added}))}: look at these bars with roll')
    if mixed:
        gaps = np.diff(beats)
        other = sorted({grid.bar_at(i)[0] for i in index[:-1][(gaps > 1.4 * period) | (gaps < 0.7 * period)]})
        print(f'the grid has two beat levels: beats of {np.percentile(gaps, 5):.2f} to {np.percentile(gaps, 95):.2f} s (median {period:.2f} s)'
              + (f', the other level in bars {bar_ranges(other)}' if other else '') + '. The constant grid, backbeat and shift lines do not hold for this grid; give the beat in s: --set beat=S (SKILL.md step 2, "Two beat levels")')
    position = beat_at(beats, on)
    lock = lambda division: abs(np.sum(weight * np.exp(2j * np.pi * position * division))) / weight.sum()
    print('onset lock by divisions of the beat: ' + ' '.join(f'{d}:{short(lock(d))}' for d in (1, 2, 3, 4, 6, 8, 12)))
    drums, other = stem_onsets(a.work, 'drums'), stem_onsets(a.work, 'other4')
    fit = drum_fit(drums[0], drums[1], beat_s, t0, grid.slots // 2)
    grids, saved_as = {'tracked grid': beats, 'constant grid': constant}, 'constant grid'
    if fit:
        fit_beat, fit_start, count = fit
        # the phase of the note onsets, as the tracked grid has it: in moored they were 12 ms before the drum hits
        fit_start += np.angle(np.sum(weight * np.exp(2j * np.pi * grid.slots * beat_at(fit_start + fit_beat * index, on)))) / (2 * np.pi) * fit_beat / grid.slots
        grids['drum fit'] = fit_start + fit_beat * index
        strong = drums[0][drums[1] > STRONG_HIT]
        miss = {label: [1000 * float(np.median(np.abs(sixteenth_offsets(b, times, grid.slots)))) for times in (strong, on)] for label, b in grids.items()}
        # the drums can fit another subdivision than the notes (swing, compound meter): then the notes are farther from the fit
        if miss['drum fit'][0] < miss['constant grid'][0] and miss['drum fit'][1] <= miss['constant grid'][1]:
            constant, saved_as = grids['drum fit'], 'drum fit'
        print(f'drum fit: beat {fit_beat:.4f} s from {fit_start:.3f} s (the beat of {count} drum hits, the phase of the note onsets); median offset from the sixteenths of the {len(strong)} strong '
              f'drum hits / the {len(on)} note onsets: ' + ', '.join(f'{label} {d:.0f}/{n:.0f} ms' for label, (d, n) in miss.items()) + f': --constant saves the {saved_as}')
    if len(drums[0]):
        print(backbeat(grid, beats, drums))
    harmony = chord_change(a.work, grid)
    if harmony:
        print(harmony)
    print(sheet_bars(a.work, grid) or 'no bars of the sheet model: sheet.json is missing or has none (`step sheet` writes it)')
    chosen = constant if a.constant else beats
    stem, start, early = lead_in(levels(a.work, played_stems(a.work, GRID_STEMS), np.arange(0, chosen[0], LEVEL_S)), chosen[0], period, per_bar)
    if early > 0:
        print(f'{stem} starts at {start:.1f} s, {early} bar{"s" * (early > 1)} before bar 1: --set shift={-early * per_bar} starts bar 1 before it')
    print(f'drift, mean onset offset from the sixteenths in ms by {DRIFT_BARS} bars from bar 1 (+ = after the grid):')
    for label in grids:
        print(f'  {label}: ' + ' | '.join(f'{stem} {drift(grid, grids[label], onsets)}' for stem, onsets in (('drums', drums), ('other4', other)) if len(onsets[0])))
    if a.set is None and not a.constant:
        spectrum, times = source_cqt(a.work)
        profile = chroma(window(spectrum, times, 0, times[-1]))
        print('pitch classes, strongest first: ' + strongest(profile, 8))
        return
    saved = g | dict(beats=[round(float(b), 4) for b in chosen])
    before = read_json(a.work / 'grid.json') if (a.work / 'grid.json').exists() else None
    write_json(a.work / 'grid.json', saved)
    stale = (a.work / 'tune.json').exists() and before != read_json(a.work / 'grid.json')
    print(f'saved grid.json: the {"constant" if a.constant else "tracked"} grid' + (' (the drum fit)' if a.constant and saved_as == 'drum fit' else '')
          + f', {per_bar} beats in a bar' + ('; tune.json is from the grid before: run tune again' if stale else ''))
    sections = sheet_sections(a.work, Grid(saved))
    if sections:
        write_json(a.work / 'sections.json', dict(sections=sections), indent=1)
        keys = section_keys(a.work, Grid(saved), sections) or {}
        print(f'draft sections of the sheet model: {(a.work / "sections.json").as_posix()}: '
              + ', '.join(f'{label} {bars}' + (f' ({keys[label]})' if label in keys else '') for label, bars in sections.items()))


# ---------------------------------------------------------------- evidence

def merged(notes, grid):
    """Notes as [start slot, end slot, pitch, velocity, onsets, last onset slot, model letters, show], where fast re-onsets of one pitch
    are one note. An onset that two or more readers have is a new note: only a sustained or tremolo note gives re-onsets in one model
    of the mix (t, p or b). A note of one other reader (m, s or d) stays a note: as re-onsets, they made the shown
    notes longer and fewer of them right within one sixteenth (52 RWC songs: .49 -> .44).
    With the notes of one model (--stem), each onset is a note."""
    out, last = [], {}
    several = len({mark for n in notes for mark in n['by']}) > 1
    for n in sorted(notes, key=lambda n: (n['p'], n['on'])):
        start, end = grid.slot(n['on']), grid.slot(n['off'])
        prev = last.get(n['p'])
        # joined, a shown note would show the hidden note with its letters and onset
        shows_hidden = prev is not None and n['show'] and not prev[7]
        again = prev is not None and n['by'] in MODELS and not shows_hidden
        if again and several and (start - prev[1] <= 0.3 * grid.slots or start - prev[5] <= 0.35 * grid.slots):
            prev[1], prev[3], prev[4], prev[5] = max(prev[1], end), max(prev[3], n['v'] or 0), prev[4] + 1, start
            continue
        last[n['p']] = [start, end, n['p'], n['v'] or 0, 1, start, n['by'], n['show']]
        out.append(last[n['p']])
    return sorted(out, key=lambda note: (note[0], note[2]))


def letters(by, readers):
    """No letters where each of several readers has the note."""
    return '' if len(readers) > 1 and len(by) == len(readers) else by


def stem_bass(line, grid):
    """bar -> the pitch of the bass stem at the start of the bar: the first note when it starts in beat 1, else a note held from the bar
    before (a pushed bass), else the first note. `line` is sorted by slot."""
    first, held = {}, {}
    for slot, length, pitch, _ in line:
        bar, place = grid.place(slot)
        first.setdefault(bar, (place, pitch))
        for later in range(bar + 1, grid.place(slot + length - 1)[0] + 1):
            held[later] = pitch
    out = {}
    for bar in first.keys() | held.keys():
        place, pitch = first.get(bar, (math.inf, None))
        out[bar] = held[bar] if place >= grid.slots and bar in held else pitch
    return out


def bar_bass(notes, bass, bar, grid):
    """The bass stem note of the bar (stem_bass); where the stem has none, the lowest shown note that starts in beat 1
    (None when there is none)."""
    first = grid.first(bar) * grid.slots
    early = [pitch for start, _, pitch, *_, show in notes if show and first <= round(start) < first + grid.slots]
    return bass.get(bar) or (min(early) if early else None)


def chord_frames(work):
    """The chord names of `roll`, and their probability in each frame of chords.npy: each root with each triad
    (the sevenths and sixths of BTC join their triad), then no chord. When chords_ss.npy (SheetSage2-Refined) and/or
    chords_cf.npy (ChordFormer) are present, takes their equal-weight normalized geometric mean with BTC."""
    path = work / 'chords.npy'
    if not path.exists():
        sys.exit(f'{path} is missing: run `step chords`')
    p = np.load(path).astype(float)
    kinds = list(dict.fromkeys(CHORD_KINDS))
    types = p[:, :12 * len(CHORD_KINDS)].reshape(len(p), 12, -1)
    triads = np.stack([types[:, :, [k == kind for k in CHORD_KINDS]].sum(-1) for kind in kinds], -1).reshape(len(p), -1)
    btc = np.hstack([triads, 1 - triads.sum(1, keepdims=True)])
    parts = [btc]
    for name, hz in (('chords_ss.npy', SHEET_CHORD_HZ), ('chords_cf.npy', CF_HZ)):
        extra = work / name
        if extra.exists():
            arr = np.load(extra).astype(float)
            if len(arr) and arr.shape[1] == btc.shape[1]:
                edges = np.arange(len(btc) + 1) * CHORD_HOP / CHORD_SR * hz
                lo = np.clip(np.round(edges[:-1]).astype(int), 0, len(arr) - 1)
                hi = np.clip(np.maximum(np.round(edges[1:]).astype(int), lo + 1), 1, len(arr))
                cs = np.vstack([np.zeros((1, arr.shape[1])), np.cumsum(arr, 0)])
                parts.append((cs[hi] - cs[lo]) / (hi - lo)[:, None])
    if len(parts) > 1:
        log_p = sum(np.log(np.clip(a, 1e-6, 1.0)) for a in parts) / len(parts)
        btc = np.exp(log_p - log_p.max(1, keepdims=True))
        btc /= btc.sum(1, keepdims=True)
    return [NAMES[root] + kind for root in range(12) for kind in kinds] + ['-'], btc


def chord_choices(names, frames, start, end):
    """The two most probable chords between two times, with their probabilities."""
    first, last = (round(max(seconds, 0) * CHORD_SR / CHORD_HOP) for seconds in (start, end))
    inside = frames[first:max(last, first + 1)]
    if not len(inside):
        return [('-', 1.0), ('-', 0.0)]
    mean = inside.mean(0)
    return [(names[k], float(mean[k])) for k in np.argsort(mean)[::-1][:2]]


def chord(names, frames, start, end):
    """The most probable chord between two times, with ? where its probability is below UNSURE."""
    (best, p), _ = chord_choices(names, frames, start, end)
    return best + ('?' if p < UNSURE else '')


def beat_chords(names, frames, bar, grid):
    """The chord of each beat of the bar with its probability, and the second chord where its probability is SECOND_CHORD or more."""
    cells = []
    for beat in range(grid.count(bar)):
        start = grid.first(bar) + beat
        (best, p), (other, q) = chord_choices(names, frames, grid.time(start), grid.time(start + 1))
        cells.append(f'{beat + 1} {best} {short(p)}' + (f' ({other} {short(q)})' if q >= SECOND_CHORD else ''))
    return ' | '.join(cells)


def held_bass(line, grid):
    """bar -> pitch class where the bass line plays one pitch class through half the bar or more."""
    notes = {}
    for slot, length, pitch, _ in line:
        bar = grid.place(slot)[0]
        end = grid.first(bar + 1) * grid.slots
        notes.setdefault(bar, []).append((pitch % 12, min(slot + length, end) - slot))
    return {bar: pcs[0][0] for bar, pcs in notes.items()
            if len({pc for pc, _ in pcs}) == 1 and sum(length for _, length in pcs) >= grid.count(bar) * grid.slots / 2}


def over_bass(text, pc):
    """The chord as A/B where the bass holds a pitch class that is not its root: in 62 such bars of 24 RWC songs the annotated bass
    was that note in 84%, and the root of the chord was right in 89% where the bass is a chord tone, in 2 of 3 where it is not."""
    chord_name = text.rstrip('?')
    if pc is None or '>' in text or chord_name == '-':
        return text
    root = chord_name[:2] if chord_name[1:2] == '#' else chord_name[:1]
    return text if NAMES.index(root) == pc else f'{chord_name}/{NAMES[pc]}' + '?' * text.endswith('?')


def spelled_chord(text, key):
    """Chord text made of the names of chord_frames, which have sharps, with its pitch classes spelled in the key."""
    return re.sub(r'[A-G]#?', lambda m: spelled(NAMES.index(m[0]), key), text)


def bar_chord(names, frames, bar, grid):
    """The chord of the bar, or first>second where the two halves of a bar of an even meter have different chords."""
    edges = [grid.time(grid.first(bar) + k * grid.count(bar) / 2) for k in range(3)]
    halves = [chord(names, frames, a, b) for a, b in zip(edges, edges[1:])]
    if grid.count(bar) % 2 or halves[0].rstrip('?') == halves[1].rstrip('?'):
        return chord(names, frames, edges[0], edges[2])
    return '>'.join(halves)


def dettato_onsets(work):
    """The onsets of each pitch in dt.json, or None in a folder made before `step dt`."""
    if not (work / 'dt.json').exists():
        return None
    onsets = {}
    for n in model_notes(work, 'dt'):
        onsets.setdefault(n['p'], []).append(n['on'])
    return {p: np.array(times) for p, times in onsets.items()}


def roll_notes(a, grid, key):
    """The shown notes of `roll` for a.view or a.stem, merged: (notes, readers, doubts, labelled, hidden, text), where
    text(bar, lowest, highest) gives the notes of the bar from `lowest` to below `highest`."""
    notes, readers = shown_notes(a)
    # a note with a label has the letter s, so `merged` starts a note at it: the start slot, the pitch and the letters find its label
    labels = {(grid.slot(n['on']), n['p'], n['by']): n['label'] for n in notes if n['label']}
    notes = merged(notes, grid)
    hidden = Counter(grid.place(round(n[0]))[0] for n in notes if not n[7])
    # dettato on backing.wav: of the shown notes that it does not have, 8% were true in rendered ensembles (92% of the others) and 1 in 5 was in
    # an agent's score of a real song (1 in 2 of the others)
    onsets = dettato_onsets(a.work) if a.view == 'piano' and not a.stem else None
    doubts = 'd' in readers or onsets is not None

    def unheard(start, p, by):
        if 'd' in readers:
            return 'd' not in by
        return onsets is not None and not (np.abs(onsets.get(p, np.empty(0)) - grid.time(start / grid.slots)) <= AGREE_S).any()

    def text(bar, lowest, highest):
        first, end = grid.first(bar) * grid.slots, grid.first(bar + 1) * grid.slots
        return ' '.join(f'{round(s) - first}:{name(p, key(bar))}/{max(1, round(e - s))}' + ('!' if v >= STRONG else '') + (f'x{k}' if k >= 3 else '')
                        + letters(by, readers) + labels.get((s, p, by), '') + '?' * unheard(s, p, by)
                        for s, e, p, v, k, _, by, show in notes if show and first <= round(s) < end and lowest <= p < highest)
    return notes, readers, doubts, bool(labels), hidden, text


def bar_heads(work, grid, key):
    """(head, bass line notes): head(bar, notes) is the bar, its chord and its bass note, as a `roll` line starts."""
    line_notes = bass_line(work, grid) if (work / 'bass.json').exists() else []
    bass, held = stem_bass(line_notes, grid), held_bass(line_notes, grid)
    chords = chord_frames(work)

    def head(bar, notes):
        low = bar_bass(notes, bass, bar, grid)
        chord_text = spelled_chord(over_bass(bar_chord(*chords, bar, grid), held.get(bar)), key(bar))
        return f'{grid.label(bar, grid.slots)} {chord_text} {name(low, key(bar)) if low else "-"}'
    return head, line_notes


def cmd_roll(a):
    grid = saved_grid(a.work)
    key = bar_keys(a.work, grid)
    notes, readers, doubts, labelled, hidden, text = roll_notes(a, grid, key)
    head, _ = bar_heads(a.work, grid, key)
    chords = chord_frames(a.work) if a.beats else None
    print(f'bar chord bass | below {name(a.split)} | from {name(a.split)} | +hidden notes'
          + (f'; all notes of {a.stem}.wav' if a.stem else f'; view {a.view}: {view_rule(a.view, readers)}') + f'; slot:pitch/sixteenths, {grid.per_bar * grid.slots} in a bar' + ('; ? = dettato does not have the note' if doubts else '') + (LABEL_KEY if labelled else ''))
    for bar in bar_list(a.bars):
        print(f'{head(bar, notes)} | {text(bar, 0, a.split)} | {text(bar, a.split, 128)}' + (f' | +{hidden[bar]}' if hidden[bar] else ''))
        if a.beats:
            print(f'  beats | {spelled_chord(beat_chords(*chords, bar, grid), key(bar))}')


def cmd_levels(a):
    if not a.bars:
        stem_report(a.work)
    stems = played_stems(a.work) + ['src']
    by_bar = (a.work / 'grid.json').exists()
    if by_bar:
        grid = saved_grid(a.work)
        last = grid.last_bar()
        level = levels(a.work, stems, [grid.bar_start(bar) for bar in range(1, last + 2)])
        rows = [(grid.label(bar), bar - 1) for bar in (bar_list(a.bars) if a.bars else range(1, last + 1)) if 1 <= bar <= last]
    else:
        import soundfile as sf
        level = levels(a.work, stems, np.arange(0, sf.info(a.work / 'src.wav').duration + LEVELS_S, LEVELS_S))
        rows = [(f'{k * LEVELS_S} s', k) for k in range(len(level['src']))]
    shown = lambda db: '-' if db < -60 else f'{db:.0f}'
    print(f'{"bar" if by_bar else "time"} | dB below mix top: {" ".join(stems[:-1])} | mix (- = < -60 dB)')
    for label, k in rows:
        print(f'{label} | ' + ' '.join(shown(level[stem][k]) for stem in stems[:-1]) + f' | {shown(level["src"][k])}')


def cmd_section(a):
    grid = saved_grid(a.work)
    last = grid.last_bar()
    bars = [b for b in bar_list(a.bars) if 1 <= b <= last]
    if not bars:
        sys.exit(f'no bars of the grid in {a.bars}')
    key = bar_keys(a.work, grid)
    all_stems = played_stems(a.work) + ['src']
    level = levels(a.work, all_stems, [grid.bar_start(bar) for bar in range(1, last + 2)])
    active = [s for s in all_stems[:-1] if any(level[s][b - 1] >= STEM_GATE_DB for b in bars)]
    shown_db = lambda db: '-' if db < -60 else f'{db:.0f}'
    print(f'levels (dB) | {" ".join(active)} | mix')
    for bar in bars:
        print(f'{grid.label(bar)} | ' + ' '.join(shown_db(level[s][bar - 1]) for s in active) + f' | {shown_db(level["src"][bar - 1])}')

    notes, readers, doubts, labelled, hidden, text = roll_notes(argparse.Namespace(work=a.work, view=a.view, stem=None), grid, key)
    head, line_notes = bar_heads(a.work, grid, key)
    bass_lines = line_bars(line_notes, grid, 0)[0] if line_notes else {}
    drums = drum_bars(a.work, grid)
    tune_bars = {}
    if 'lead' in active and (a.work / 'lead.wav').exists():
        width = sung_width(grid)
        sung = on_grid(octave_errors(sung_notes(*vocal_f0(a.work)), a.work), grid, width)
        form = sheet(a.work)
        if form:
            _, s_sung, _ = sheet_lines(form['melody'], grid, width, 0, 0)
            sung = sheet_marks(sung, s_sung, width)
        tune_bars = line_bars(sung, grid, 0)[0]
    stem_text = {} if a.no_stems else {s: roll_notes(argparse.Namespace(work=a.work, view='all', stem=s), grid, key)[5]
                                       for s in active if s in PART_NOTES}

    print(f'bar chord bass | <{name(a.split)} | >={name(a.split)} | T tune, B bass, D drums ({grid.per_bar * grid.slots} slots/bar; view {a.view})'
          + ('; ? = no d' if doubts else '') + ('; P = piano stem' if labelled else ''))
    for bar in bars:
        print(f'{head(bar, notes)} | {text(bar, 0, a.split)} | {text(bar, a.split, 128)}' + (f' | +{hidden[bar]}' if hidden[bar] else ''))
        for label, line in (('T', tune_bars.get(bar)), ('B', bass_lines.get(bar))):
            if line:
                print(f'  {label} | ' + ' '.join(f'{slot}:{name(p, key(bar))}/{length}{marks}' for slot, length, p, marks in line))
        if drums.get(bar):
            print('  D | ' + drum_text(drums[bar]))
        for s, s_text in stem_text.items():
            if s_line := s_text(bar, 0, 128):
                print(f'  {s} | {s_line}')


def cmd_raw(a):
    grid = saved_grid(a.work)
    notes, readers = shown_notes(a)
    key = bar_keys(a.work, grid)
    print(f'bar | beat:pitch/beats(velocity of a piano model, or a and the level of another reader; MuScriptor has none) | +notes hidden by the view or below --min-velocity {a.min_velocity}; '
          + (f'all notes of {a.stem}.wav' if a.stem else f'view {a.view}') + (LABEL_KEY if any(n['label'] for n in notes) else ''))
    for bar in bar_list(a.bars):
        first = grid.first(bar)
        row, hidden = [], 0
        for n in notes:
            beat = grid.beat(n['on']) - first
            level = n['amp'] if n['v'] is None else n['v']
            if not (-0.06 <= beat < grid.count(bar) - 0.06 and a.lo <= n['p'] <= a.hi):
                continue
            if not n['show'] or level < a.min_velocity:
                hidden += 1
                continue
            row.append(f"{beat + 1:.2f}:{name(n['p'], key(bar))}/{grid.beat(n['off']) - grid.beat(n['on']):.1f}"
                       f"({'a' if n['v'] is None else ''}{level}){letters(n['by'], readers)}{n['label']}")
        print(f'{grid.label(bar)} | ' + ' '.join(row) + (f' | +{hidden}' if hidden else ''))


def cmd_peek(a):
    tokens = a.pitches.split(',')
    pitches = [midi(token) for token in tokens]
    outside = [token for token, pitch in zip(tokens, pitches) if not LOWEST_MIDI <= pitch < LOWEST_MIDI + BINS]
    if outside:
        sys.exit(f'peek reads {name(LOWEST_MIDI)} to {name(LOWEST_MIDI + BINS - 1)}, not {", ".join(outside)}')
    grid = saved_grid(a.work)
    spectrum, times = source_cqt(a.work) if a.stem == 'src' else cqt(stem_wav(a.work, a.stem), a.work / f'cqt_{a.stem}.npy')
    source = 'the mix' if a.stem == 'src' else f'{a.stem}.wav'
    steps = 8 if a.fine else grid.slots
    beats = [(beat, [window(spectrum, times, grid.time(grid.first(bar) + beat + k / steps), grid.time(grid.first(bar) + beat + (k + 1) / steps))
                     for k in range(steps)])
             for bar in bar_list(a.bars) for beat in range(grid.count(bar))]
    top = max((column.max() for _, columns in beats for column in columns), default=0)
    if not top:
        sys.exit(f'{source} is silent in bars {a.bars}')
    unit = '1/8 beat' if a.fine else '1 slot'
    print(f'1 char = {unit}; space = beat, | = bar; " .:-=+*#%@" vs peak ({20 * np.log10(top / spectrum.max()):.0f} dB of {source})')
    rows = {pitch: [] for pitch in pitches}
    for beat, columns in beats:
        for pitch in pitches:
            rows[pitch].append(('|' if beat == 0 else ' ') + ''.join(' .:-=+*#%@'[min(9, int(15 * (c[pitch - LOWEST_MIDI] / top) ** 0.5))] for c in columns))
    for token, pitch in zip(tokens, pitches):
        print(token.ljust(4) + ''.join(rows[pitch]))


# ---------------------------------------------------------------- compare

def pno(*arguments):
    """The output of a pno command; pno's message when it fails. `pno a2p` gives its own pno in PNO_EXE."""
    done = subprocess.run([os.environ.get('PNO_EXE', 'pno'), *arguments], capture_output=True, encoding='utf-8')
    if done.returncode:
        sys.exit(f'pno {arguments[0]} failed:\n' + (done.stdout + done.stderr).strip())
    return done.stdout


def export(score, target):
    pno('export', str(score), str(target))
    if not target.exists():
        sys.exit(f'pno export did not write {target}')


def inspect(score):
    """The bars, notes and pedal events of a score, and the notes and seconds of its MuseScore audio (`pno inspect`)."""
    return json.loads(pno('inspect', str(score)))


def score_notes(score, grid):
    """Notes of the MuseScore audio of the score as (start slot, end slot, pitch) from the start of bar 1, and the time in that audio
    of a beat from the start of bar 1."""
    audio = inspect(score)['audio']
    first = next((bar['start'] for bar in audio['bars'] if bar['label'] == '1'), 0)
    slot = lambda quarters: (quarters - first) / grid.quarters * grid.slots
    quarters, seconds = np.array(audio['seconds'], dtype=float).T
    # MuseScore starts the audio with the first bar; pno plays grace notes before it
    seconds -= np.interp(audio['bars'][0]['start'], quarters, seconds) if audio['bars'] else 0

    def time(beat):
        at = first + beat * grid.quarters
        after = max(0, at - quarters[-1]) * np.diff(seconds)[-1] / np.diff(quarters)[-1] if len(quarters) > 1 else 0    # the last tempo continues
        return float(np.interp(at, quarters, seconds) + after)
    return sorted((slot(n['on']), slot(n['off']), n['pitch']) for n in audio['notes']), time


def tune_level(spectrum, times, onset, next_onset, pitch):
    """The level of a tune note in the recording at its onset against the loudest pitch from an octave below to an octave above,
    and the louder pitch near it when the note is weak (None when it is not). Both None for a pitch outside the CQT."""
    s = window(spectrum, times, onset, min(next_onset, onset + MELODY_S))
    k = pitch - LOWEST_MIDI
    if not 0 <= k < len(s):
        return None, None
    low = max(0, k - 12)
    octave, close = s[low:k + 13], s[max(0, k - 2):k + 3]
    louder = None
    if s[k] < 0.7 * close.max():
        louder = int(close.argmax()) + max(0, k - 2) + LOWEST_MIDI
    elif s[k] < 0.25 * octave.max():
        louder = int(octave.argmax()) + low + LOWEST_MIDI
    return s[k] / (octave.max() + 1e-9), louder


def cmd_compare(a):
    grid = saved_grid(a.work)
    export(a.score, a.work / 'score.wav')
    score, score_time = score_notes(a.score, grid)
    if not score:
        sys.exit(f'{a.score} has no notes')
    bars = grid.place(max(end for _, end, _ in score) - 1e-6)[0]
    src, src_t = source_cqt(a.work)
    out, out_t = cqt(a.work / 'score.wav')
    both = lambda start, end: (window(src, src_t, grid.time(start), grid.time(end)),
                               window(out, out_t, score_time(start), score_time(end)))
    full = []

    def beat_match(i):
        s, o = both(i, i + 1)
        return float(unit(chroma(s)) @ unit(chroma(o)))

    match = np.array([np.mean([beat_match(i) for i in range(grid.first(bar), grid.first(bar + 1))]) for bar in range(1, bars + 1)])
    print(f'HARMONY (beat chroma, octaves folded): mean {match.mean():.2f}; lowest bars: '
          + ' '.join(f'{i + 1}:{short(match[i])}' for i in np.argsort(match)[:8]))
    full.append('HARMONY of each bar: ' + ' '.join(f'{i + 1}:{short(m)}' for i, m in enumerate(match)))

    models = [(grid.slot(n['on']), n['p'], n['v']) for n in combined(a.work, readers_in(a.work))]
    models += [(grid.slot(on), pitch, None) for on, _, pitch, *_ in sung_notes(*vocal_f0(a.work))]        # the note models do not read the voice
    near = lambda notes, slot, pitch, reach, any_octave=False: any(
        abs(s - slot) <= reach and (p == pitch or (any_octave and p % 12 == pitch % 12)) for s, p, *_ in notes)
    bar_of = lambda slot: grid.place(round(slot))[0]
    key = bar_keys(a.work, grid)
    place = lambda slot, pitch: f'{grid.place(round(slot))[1]}:{name(pitch, key(bar_of(slot)))}'

    def report(label, items, total):
        """items are (bar, text, the pitch is there in another octave). Print the ones in no octave; all go to the file."""
        alone = by_bar((bar, text) for bar, text, octave in items if not octave)
        print(f'{label}: {len(items)} of {total}; in no octave: {sum(not octave for _, _, octave in items)}')
        if alone:
            print('\n'.join(first_rows(alone, a.rows)))
        full.extend([f'{label} (!! in no octave):'] + by_bar((bar, text + ('' if octave else '!!')) for bar, text, octave in items))

    report('NOTES: score notes that no model has', [(bar_of(s), place(s, p), near(models, s, p, 1.1, True))
                                                    for s, _, p in score if not near(models, s, p, 1.1)], len(score))
    strong = [(s, p) for s, p, v in models if v is not None and v >= STRONG]
    written = [(start, pitch) for start, _, pitch in score]
    report('NOTES: strong piano-model notes that the score does not have', [(bar_of(s), place(s, p), near(written, s, p, 1.6, True))
                                                                           for s, p in strong if not near(written, s, p, 1.6)], len(strong))

    if a.song:
        song = read_song(a.song)
        tune, moved = [], 0
        for place, pitch in song.get('melody', {}).items():
            bar, _, beat = place.partition(':')
            octaves = octaves_from_sung(song, int(bar), float(beat))
            tune.append((grid.first(int(bar)) + float(beat) - 1, midi(pitch) - 12 * octaves, pitch))
            moved += octaves != 0
        if moved:
            print(f'MELODY tests {moved} notes at the sung pitch: `octaves` in the song file moves them from it')
    else:
        tune = [(start / grid.slots, pitch, name(pitch, key(bar_of(start)))) for start, pitch in top_line([(s, p) for s, _, p in score], MELODY_FLOOR)]
    tune.sort()
    onsets = [grid.time(beat) for beat, *_ in tune] + [math.inf]
    weak, octave = [], []
    for i, (beat, pitch, written) in enumerate(tune):
        level, louder = tune_level(src, src_t, onsets[i], onsets[i + 1], pitch)
        bar, in_bar = grid.bar_at(beat)
        # the pitch of the song file, as `song` prints it; the louder pitch is in the recording
        text = f'{bar}:{in_bar + 1:g} {written}' + (f'<{name(louder, key(bar))}' if louder is not None else '')
        full.append(f'MELODY {text} level ' + ('-' if level is None else short(level)))
        if louder is not None and abs(louder - pitch) == 12:
            octave.append(bar)
        elif louder is not None:
            weak.append(text)
    print(f'MELODY ({"the tune of the song file" if a.song else f"top score notes from {name(MELODY_FLOOR)}"}): {len(weak) + len(octave)} of {len(tune)} tune notes are weak '
          'in the recording at their onset (bar:beat pitch<louder pitch near it)' + (':' if weak else ''))
    if octave:
        print(f'  {len(octave)} with the louder pitch one octave away, in bars {bar_ranges(sorted(set(octave)))}')
    if weak:
        print('  ' + ' | '.join(weak[:a.rows]) + (f' | ... {len(weak) - a.rows} more' if len(weak) > a.rows else ''))

    for bar in bar_list(a.bars) if a.bars else []:
        s, o = (chroma(v) for v in both(grid.first(bar), grid.first(bar + 1)))
        print(f'bar {bar} pitch classes, source: {strongest(s, 6, key(bar))} | score: {strongest(o, 6, key(bar))}')
    write_detail(a.work, 'compare.txt', full)


# ---------------------------------------------------------------- song

def section_bars(text):
    """The bars of a section range of song.json such as "30-37", or None when it is not one."""
    m = re.fullmatch(r'([1-9]\d*)(?:-([1-9]\d*))?', str(text))
    if not m or int(m[2] or m[1]) < int(m[1]):
        return None
    return range(int(m[1]), int(m[2] or m[1]) + 1)


def other_pitch(sung, m):
    """The median of the sung pitches (frames of one note) when the voice sings another pitch class than m there, else None."""
    apart = np.abs((sung - m + 6) % 12 - 6)
    heard = int(round(np.median(sung)))
    # few frames near m can also mean a slide or vibrato around m: the median then rounds to m
    if (apart.min() > 0.6 or np.mean(apart <= 0.7) < 0.25) and heard % 12 != m % 12:
        return heard
    return None


def mostly_outside(notes):
    """'bar (k of n)' for the bars where k of the n melody notes, half or more, are outside their chord; notes as (bar, outside)."""
    tested, outside = Counter(bar for bar, _ in notes), Counter(bar for bar, out in notes if out)
    return [f'{bar} ({outside[bar]} of {tested[bar]})' for bar in sorted(tested) if 2 * outside[bar] >= tested[bar]]


CHORD_QUALITIES = {
    '': (0, 4, 7), 'maj': (0, 4, 7), 'M': (0, 4, 7),
    'm': (0, 3, 7), 'min': (0, 3, 7),
    'dim': (0, 3, 6), 'aug': (0, 4, 8), '+': (0, 4, 8),
    'sus2': (0, 2, 7), 'sus4': (0, 5, 7), 'sus': (0, 5, 7),
    '5': (0, 7),
    '6': (0, 4, 7, 9), 'm6': (0, 3, 7, 9),
    '7': (0, 4, 7, 10), 'maj7': (0, 4, 7, 11), 'M7': (0, 4, 7, 11),
    'm7': (0, 3, 7, 10), 'mmaj7': (0, 3, 7, 11), 'mM7': (0, 3, 7, 11),
    'dim7': (0, 3, 6, 9), 'm7b5': (0, 3, 6, 10), 'hdim7': (0, 3, 6, 10),
    'aug7': (0, 4, 8, 10), '7sus4': (0, 5, 7, 10),
    'add9': (0, 4, 7, 2), 'madd9': (0, 3, 7, 2),
    '9': (0, 4, 7, 10, 2), 'maj9': (0, 4, 7, 11, 2), 'm9': (0, 3, 7, 10, 2),
}
CHORD_SYMBOL = re.compile(r'([A-G](?:#|b)?)([^/]*)(?:/([A-G](?:#|b)?))?')


def chord_pcs(text):
    """Pitch classes of a chord entry: '-' (no chord), pitch names ('E G B'), or a chord symbol ('Em', 'F#m7', 'A/B'). None if invalid."""
    raw = str(text).strip()
    if raw == '-':
        return set()
    notes = raw.split()
    if not notes:
        return None
    if len(notes) > 1:
        return {midi(t + '4') % 12 for t in notes} if all(PITCH.fullmatch(t + '4') for t in notes) else None
    m = CHORD_SYMBOL.fullmatch(notes[0])
    if not m or m[2] not in CHORD_QUALITIES:
        return None
    root = midi(m[1] + '4') % 12
    pcs = {(root + step) % 12 for step in CHORD_QUALITIES[m[2]]}
    if m[3]:
        pcs.add(midi(m[3] + '4') % 12)
    return pcs


def song_draft(song, grid, tune=None):
    """`#` lines for each bar with the tune and the chord changes of song.json in slot form, to write the draft under (`cells` leaves them out).
    A tune note takes the sung length that `tune` saved for the same onset and pitch class (at most to the next tune note); else it lasts until
    the next note, at most to the end of its bar, with `?` after the length. `= N`: the tune of the bar is the tune of bar N."""
    def at(key):
        bar, _, beat = key.partition(':')
        return int(bar), round((float(beat or 1) - 1) * grid.slots)
    tune = tune or {}
    sung = {at(key): (midi(pitch) % 12, tune.get('lengths', {}).get(key)) for key, pitch in tune.get('melody', {}).items()}
    notes = sorted((at(key), pitch) for key, pitch in song.get('melody', {}).items())
    global_slots = [grid.first(b) * grid.slots + slot for (b, slot), _ in notes]
    by_bar = {}
    for i, ((b, slot), pitch) in enumerate(notes):
        gap = global_slots[i + 1] - global_slots[i] if i + 1 < len(notes) else None
        by_bar.setdefault(b, []).append((slot, pitch, gap))
    chords_by_bar = {}
    for (b, slot), chord in sorted((at(key), chord.replace(' ', '+')) for key, chord in song.get('chords', {}).items()):
        chords_by_bar.setdefault(b, []).append(f'{slot}:{chord}')
    sec_starts = {}
    for sec_name, spec in song.get('sections', {}).items():
        for part in str(spec).split(','):
            bars = bar_list(part)
            if bars:
                sec_starts.setdefault(bars[0], []).append(f'{sec_name} ({part.strip()})')
    lines, first_bar_of = ['# the tune and the chord changes of song.json, facts and not a setting: set the tune of each section as arranging.md says'], {}
    first_bar = 0 if 0 in by_bar or 0 in chords_by_bar else 1
    for bar in range(first_bar, grid.last_bar() + 1):
        for heading in sec_starts.get(bar, ()):
            lines.append(f'# === {heading} ===')
        here = by_bar.get(bar, [])
        ends = [slot for slot, _, _ in here[1:]] + [grid.count(bar) * grid.slots]
        tokens = []
        for (slot, pitch, gap), end in zip(here, ends):
            pitch_class, length = sung.get((bar, slot), (None, None))
            known = length and pitch_class == midi(pitch) % 12
            if known:
                dur = max(1, min(length, gap) if gap is not None else length)
            else:
                dur = max(1, end - slot)
            tokens.append(f'{slot}:{pitch}/{dur}' + ('' if known else '?'))
        if tokens:
            line = ' '.join(tokens)
            same = first_bar_of.setdefault(line, bar)
            lines.append(f'# {bar} tune {line}' + (f' = {same}' if same != bar else ''))
        if chords := chords_by_bar.get(bar):
            lines.append(f'# {bar} chords ' + ' '.join(chords))
    return lines


def tune_changes(song, tune, first):
    """The melody of song.json against the draft melody of tune.json: (kind, (bar, beat), draft pitch, pitch now, or the new place of a moved
    note). A move by whole octaves that `octave` recorded is not a change. A note of the draft at the same pitch one beat or less from its place
    (`first(bar)` is the first beat of the bar) is moved; a draft note at a place in `played` is played."""
    def place(key):
        bar, _, beat = key.partition(':')
        return int(bar), Fraction(beat or 1).limit_denominator(48)
    draft = {place(key): midi(pitch) for key, pitch in tune.get('melody', {}).items()}
    now, played = {}, set()
    for key, pitch in song.get('melody', {}).items():
        bar, beat = place(key)
        if song.get('played') and in_ranges(song['played'], bar, float(beat)):
            played.add((bar, beat))
        else:
            now[bar, beat] = midi(pitch) - 12 * octaves_from_sung(song, bar, float(beat))
    changes, removed = [], []
    for at in sorted(draft):
        if at in now:
            if now[at] != draft[at]:
                changes.append(('repitched', at, draft[at], now[at]))
        elif at in played:
            changes.append(('played', at, draft[at], None))
        else:
            removed.append(at)
    added = [at for at in sorted(now) if at not in draft]
    beat_of = lambda at: first(at[0]) + at[1] - 1
    for at in removed:
        near = [new for new in added if now[new] == draft[at] and abs(beat_of(new) - beat_of(at)) <= 1]
        if near:
            new = min(near, key=lambda new: abs(beat_of(new) - beat_of(at)))
            added.remove(new)
            changes.append(('moved', at, draft[at], new))
        else:
            changes.append(('removed', at, draft[at], None))
    changes += [('added', at, None, now[at]) for at in added]
    return sorted(changes, key=lambda change: change[1])


def init_song(a):
    if a.song.exists() and not a.force:
        sys.exit(f'{a.song} already exists (pass --force to overwrite)')
    grid = saved_grid(a.work)
    last = grid.last_bar()
    key = bar_keys(a.work, grid)
    tune_path = a.work / 'tune.json'
    melody = read_json(tune_path).get('melody', {}) if tune_path.exists() else {}
    sections_path = a.work / 'sections.json'
    sections = read_json(sections_path).get('sections', {}) if sections_path.exists() else {}
    chords_out, unsure = {}, []
    if (a.work / 'chords.npy').exists():
        chords = chord_frames(a.work)
        held = held_bass(bass_line(a.work, grid), grid) if (a.work / 'bass.json').exists() else {}
        prev = '-'
        for bar in range(1, last + 1):
            raw = over_bass(bar_chord(*chords, bar, grid), held.get(bar))
            if '?' in raw:
                unsure.append(bar)
                raw = raw.replace('?', '')
            spelled = spelled_chord(raw, key(bar))
            if '>' in spelled:
                first, second = spelled.split('>', 1)
                if first != prev:
                    chords_out[str(bar)] = first
                    prev = first
                if second != prev:
                    chords_out[f'{bar}:{round(1 + grid.count(bar) / 2, 3):g}'] = second
                    prev = second
            elif spelled != prev:
                chords_out[str(bar)] = spelled
                prev = spelled
    draft = {'melody': melody, 'chords': chords_out, 'sections': sections}
    write_json(a.song, draft, indent=1)
    note = '' if tune_path.exists() else ' (tune.json not found; run `tune` first for sung songs)'
    print(f'wrote {a.song.as_posix()}: {len(melody)} melody notes, {len(chords_out)} chord changes, {len(sections)} sections{note}')
    if unsure:
        print(f'chords the model is not sure of (? in roll), check them with roll --beats: bars {bar_ranges(unsure)}')


def cmd_song(a):
    if a.init:
        init_song(a)
        return
    if a.draft:
        tune_path = a.work / 'tune.json'
        print('\n'.join(song_draft(read_song(a.song), saved_grid(a.work), read_json(tune_path) if tune_path.exists() else None)))
        return
    grid = saved_grid(a.work)
    song = read_song(a.song)
    last = grid.last_bar()
    on_slot = lambda beat: abs((beat - 1) * grid.slots - round((beat - 1) * grid.slots)) < 0.02
    tune, bad = [], []
    for key, token in song.get('melody', {}).items():
        bar, _, beat = key.partition(':')
        bar, beat = int(bar), float(beat)
        if bar <= last and beat < grid.count(bar) + 1 and on_slot(beat):
            tune.append((grid.first(bar) + beat - 1, f'{key} {token}', bar, midi(token) - 12 * octaves_from_sung(song, bar, beat)))
        else:
            bad.append(f'{key} {token}')
    tune.sort()
    tones, bad_chords = {}, []      # (bar, beat) -> pitch classes (empty set = '-'); holds forward until the next entry
    for key, text in song.get('chords', {}).items():
        bar, _, beat = str(key).partition(':')
        pcs = chord_pcs(text)
        valid = re.fullmatch(r'[1-9]\d*', bar) and re.fullmatch(r'(\d+(\.\d+)?)?', beat) and pcs is not None
        if valid and int(bar) <= last and 1 <= float(beat or 1) < grid.count(int(bar)) + 1 and on_slot(float(beat or 1)):
            tones[int(bar), float(beat or 1)] = pcs
        else:
            bad_chords.append(f'{key}: {text}')
    events = sorted(tones)

    def chord_at(bar, beat):
        active = None
        for cb, cs in events:
            if (cb, cs) > (bar, beat):
                break
            active = tones[cb, cs]
        return active or None

    chord_bars = {b for b in range(1, last + 1)
                  if chord_at(b, 1) or any(tones[cb, cs] for cb, cs in events if cb == b)}
    bad_sections, owner = [], {}
    for label, text in song.get('sections', {}).items():
        bars = section_bars(text)
        if not bars or bars[-1] > last:
            bad_sections.append(f'{label}: {text}')
            continue
        for bar in bars:
            owner.setdefault(bar, []).append(label)
    times, pitch = vocal_f0(a.work)[:2]
    pitch = in_tune(pitch)
    src, src_t = source_cqt(a.work)
    notes = combined(a.work, readers_in(a.work))
    played = song.get('played')
    key = bar_keys(a.work, grid)
    near = lambda pool, beat, same: any(abs(grid.slot(n['on']) - beat * grid.slots) <= 1 and same(n['p']) for n in pool)
    unsung, unplayed, unheard, weak = [], [], [], []
    onsets = [grid.time(beat) for beat, *_ in tune] + [math.inf]
    for i, (beat, text, bar, m) in enumerate(tune):
        on, after = onsets[i], onsets[i + 1]
        sung = pitch[(times >= on + SUNG_FROM_S) & (times < min(after, on + SUNG_TO_S))]
        sung = sung[~np.isnan(sung)]
        if played and in_ranges(played, bar, beat - grid.first(bar) + 1):
            # an instrument line: the voice tests do not apply; any octave, because the stems often have it in another octave than the mix models
            if not near(notes, beat, lambda p: (p - m) % 12 == 0):
                unheard.append(text)
        elif len(sung) >= 3:
            other = other_pitch(sung, m)
            if other is not None:
                unsung.append(f'{text}<{name(other, key(bar))}')
        elif not near(notes, beat, lambda p: p == m):
            unplayed.append(text)
        louder = tune_level(src, src_t, on, after, m)[1]
        if louder is not None:
            weak.append(f'{text}<{name(louder, key(bar))}')
    changed = []
    draft_path = a.work / 'tune.json'
    for kind, (bar, beat), was, now in tune_changes(song, read_json(draft_path), grid.first) if draft_path.exists() else []:
        on = grid.time(grid.first(bar) + float(beat) - 1)
        sung = pitch[(times >= on + SUNG_FROM_S) & (times < on + SUNG_TO_S)]
        sung = sung[~np.isnan(sung)]
        voiced = kind in ('repitched', 'removed', 'played') and len(sung) >= 3 and other_pitch(sung, was) is None
        to = {'repitched': lambda: name(now, key(bar)), 'moved': lambda: f'{now[0]}:{float(now[1]):g}',
              'played': lambda: 'played', 'removed': lambda: '-', 'added': lambda: None}[kind]()
        text = f'+{name(now, key(bar))}' if kind == 'added' else f'{name(was, key(bar))}>{to}'
        changed.append(f'{bar}:{float(beat):g} {text}' + (' sung' if voiced else ''))
    print(f'{len(tune)} melody notes in bars {bar_ranges(sorted({bar for *_, bar, _ in tune}))}; chords for {len(chord_bars)} of {last} bars')
    findings = {
        'melody entries that are not valid (bar:beat on a sixteenth of a bar of the grid)': bad,
        'chord entries that are not valid (bar or bar:beat on a sixteenth, and a chord symbol such as "Em", pitch names such as "E G B", or "-")': bad_chords,
        'section entries that are not valid (a name and one bar range of the grid, such as "chorus 2": "30-37")': bad_sections,
        'bars in two sections': [f'{bar} ({" / ".join(labels)})' for bar, labels in sorted(owner.items()) if len(labels) > 1],
        'bars with no chord (song does not test their melody notes)': bar_ranges([bar for bar in range(1, last + 1) if bar not in chord_bars]).split(', ') if len(chord_bars) < last else [],
        'bars where half or more of the melody notes are outside their chord (bar (outside of tested))': mostly_outside(
            [(bar, m % 12 not in chord) for beat, _, bar, m in tune if (chord := chord_at(bar, beat - grid.first(bar) + 1))]),
        'melody notes where the voice sings another pitch (bar:beat pitch<sung pitch; octaves not counted)': unsung,
        'melody notes where the voice does not sing, that no reader of the mix or of a stem has within one slot': unplayed,
        'melody notes in played that no reader of the mix or of a stem has within one slot, in any octave': unheard,
        'melody notes weak in the recording at their onset (bar:beat pitch<louder pitch near it; the MELODY test of compare)': weak,
        'changes to the draft melody of tune.json, for the report (bar:beat draft>now: - removed, +added, a bar:beat moved, played; sung = the voice sings the pitch class of the draft there)': changed}
    print_findings(a, findings, 'song.txt')


def cmd_octave(a):
    song = read_song(a.song)
    moved = kept = 0
    for key, token in song.get('melody', {}).items():
        bar, _, beat = key.partition(':')
        if not in_ranges(a.ranges, int(bar), float(beat)):
            continue
        if song.get('played') and in_ranges(song['played'], int(bar), float(beat)):
            kept += 1
        else:
            m = PITCH.fullmatch(token)
            song['melody'][key] = f'{m[1]}{m[2]}{int(m[3]) + a.octaves}'
            moved += 1
    record = song.setdefault('octaves', {})
    record[a.ranges] = record.get(a.ranges, 0) + a.octaves
    song['octaves'] = {spec: n for spec, n in record.items() if n}
    if not song['octaves']:
        del song['octaves']
    write_json(a.song, song, indent=1)
    print(f'moved {moved} melody notes in {a.ranges} by {a.octaves:+d} octave{"s" * (abs(a.octaves) != 1)}; `octaves` in {a.song.name} records it, so that compare and song test the sung pitch'
          + (f'; kept {kept} notes in `played` (move them by hand)' if kept else ''))


# ---------------------------------------------------------------- cells

def cmd_cells(a):
    grid = saved_grid(a.work)
    lines = a.draft.read_text(encoding='utf-8').splitlines()
    drafted = {(int(m[1]), m[2]) for m in map(LANE_LINE.match, lines) if m}
    last_bar = max((int(m[1]) for m in map(BAR_LINE.match, lines) if m), default=0)
    carried = {}

    def print_ties(before):
        """Print the bars before `before` that a tie sounds into and the draft has no line of that lane for."""
        while due := sorted(((bar, lane, token, length) for lane, (bar, token, length) in carried.items()
                             if bar < before and bar <= last_bar and (bar, lane) not in drafted), key=lambda tie: tie[0]):
            for bar, lane, token, length in due:
                del carried[lane]
                print(f'{bar} {lane} | ' + ' | '.join(slot_cells(grid, bar, lane, [(0, token, length)], carried)) + ' |')

    current = 0
    for line in lines:
        if line.lstrip().startswith('#'):        # the reference lines of `song --draft`
            continue
        bar_line = BAR_LINE.match(line)
        if bar_line:
            current = int(bar_line[1])
            print_ties(current)
        else:
            print_ties(current + 1)
        m = DRAFT_LINE.fullmatch(line)
        if not m:
            print(line)
            continue
        bar, lane = int(m[1]), m[2]
        notes = []
        for item in (m[3] or '').split():
            note = SLOT_NOTE.fullmatch(item)
            if not note or int(note[1]) >= grid.count(bar) * grid.slots:
                sys.exit(f'bar {bar} {lane}: not slot:pitch/sixteenths in the bar, with 1 or more sixteenths: {item}')
            if set(note[4]) & set(':()'):
                sys.exit(f'bar {bar} {lane}: {item}: cells drops the marks after the length; give a pno mark after the pitch, such as 0:F#6:v+4(/2')
            notes.append((int(note[1]), note[2], int(note[3])))
        tie = carried.pop(lane, None)
        if tie and tie[0] == bar and all(slot for slot, _, _ in notes):
            notes.append((0, *tie[1:]))
        print(f'{bar} {lane} | ' + ' | '.join(slot_cells(grid, bar, lane, notes, carried)) + ' |')
    print_ties(last_bar + 1)


def slot_cells(grid, bar, lane, notes, carried):
    """The pno cells of a bar of a lane from (slot, token, sixteenths). Notes on one slot make a chord; a note ends where the next
    one starts, and one that sounds into the next bar goes into carried as a tie."""
    size = grid.count(bar) * grid.slots
    tokens = ['_'] * size
    starts = sorted({slot for slot, _, _ in notes})
    for start, after in zip(starts, starts[1:] + [size]):
        chord = [(token, length) for slot, token, length in notes if slot == start]
        end = start + max(length for _, length in chord)
        stop = min(end, after)
        tokens[start:stop] = ['+'.join(token for token, _ in chord)] + ['-'] * (stop - start - 1)
        pitches = [p[0] for token, _ in chord for p in PITCH.finditer(token)]
        if after == size and end > size and pitches:
            carried[lane] = (bar + 1, '+'.join('~' + p for p in pitches), end - size)
    if lane in ('rh', 'lh'):
        if not notes:
            return ['R']
        i = 0
        while i < size:
            if tokens[i] != '_':
                i += 1
                continue
            for length in (grid.slots, 2, 1):
                if i % length == 0 and i + length <= size and all(token == '_' for token in tokens[i:i + length]):
                    break
            tokens[i:i + length] = ['r'] + ['-'] * (length - 1)
            i += length
    cells = []
    for first in range(0, size, grid.slots):
        cell = tokens[first:first + grid.slots]
        for count in (1, 3, 6) if grid.slots == 6 else (1, 2, 4):
            step = grid.slots // count
            if all(token == ('_' if cell[i - i % step] == '_' else '-') for i, token in enumerate(cell) if i % step):
                break
        cells.append(' '.join(cell[::step]))
    return cells


# ---------------------------------------------------------------- check

def onsets(score, grid):
    """The rows of `pno sound`, one per onset and pedal event: bar, beat from 0, then new and held pitches of each hand; the beat
    where each bar number starts, from the start of the score; and the pitch and velocity of each new note by (bar, beat).
    A beat is grid.quarters quarter notes. The second part of a split bar (`8b`) is in its bar, after the first part."""
    s = inspect(score)
    unit = Fraction(str(grid.quarters))
    number = {bar['label']: bar['number'] for bar in s['bars']}
    starts = {}
    for bar in s['bars']:
        starts.setdefault(bar['number'], Fraction(bar['start']) / unit)
    notes = sorted((Fraction(n['on']), Fraction(n['off']), n['hand'], n['pitch'], n['velocity'], n['tied']) for n in s['notes'])
    times = {Fraction(n['on']): n['bar'] for n in s['notes'] if not n['tied']} | {Fraction(p['at']): p['bar'] for p in s['pedal']}
    rows, struck, sounding, i = [], {}, [], 0
    for t, label in sorted(times.items()):
        while i < len(notes) and notes[i][0] <= t:
            sounding.append(notes[i])
            i += 1
        sounding = [n for n in sounding if n[1] > t]
        bar = number[label]
        beat = t / unit - starts[bar]
        hands = []
        for hand in ('lh', 'rh'):
            new = {}
            for on, _, h, pitch, velocity, tied in sounding:
                if h == hand and on == t and not tied:
                    new[pitch] = max(velocity, new.get(pitch, 0))
            held = {pitch for _, _, h, pitch, _, _ in sounding if h == hand} - set(new)
            hands += [sorted(new), sorted(held)]
            struck.setdefault((bar, beat), []).extend(sorted(new.items()))
        rows.append((bar, beat, *hands))
    return rows, starts, struck


def lh_pattern(onsets, slots):
    """(beat, new pitches) of the left-hand onsets of one bar -> (sixteenths of the onsets, `slots` in a beat; contour of the lowest note: 0 same, 1 step, 2 leap, minus down); None below 2 onsets."""
    if len(onsets) < 2:
        return None
    line = [min(new) for _, new in onsets]
    moves = [b - a for a, b in zip(line, line[1:])]
    return frozenset(round(beat * slots) for beat, _ in onsets), tuple((m > 0) - (m < 0) if abs(m) <= 2 else 2 * ((m > 0) - (m < 0)) for m in moves)


def is_variant(a, b):
    """Two bar patterns are one idea: 0.6 or more of the onsets on the same sixteenths, and 0.6 or more of the contour in order."""
    common = [[0] * (len(b[1]) + 1) for _ in range(len(a[1]) + 1)]
    for i, x in enumerate(a[1]):
        for j, y in enumerate(b[1]):
            common[i + 1][j + 1] = common[i][j] + 1 if x == y else max(common[i][j + 1], common[i + 1][j])
    return len(a[0] & b[0]) / len(a[0] | b[0]) >= 0.6 and common[-1][-1] / max(len(a[1]), len(b[1]), 1) >= 0.6


def section_lines(work, sections, rows, shape, velocities):
    """One line for each section of song.json: the notes in a beat of each hand, the left-hand bars that vary the bar before, the
    most common left-hand rhythm, the level of the mix against the mean velocity of the score, and for each stem with notes there,
    how many of its notes the score strikes (the pitch class within one slot) and the beats where it strikes fewer than half."""
    grid = saved_grid(work)
    struck = {}
    for bar, beat, ln, _, rn, _ in rows:
        struck.setdefault(round((grid.first(bar) + beat) * grid.slots), set()).update(p % 12 for p in ln + rn)
    last = grid.last_bar()
    mix = levels(work, ['src'], [grid.bar_start(bar) for bar in range(1, last + 2)])['src']
    stems = {'bass': model_notes(work, 'bass')} if (work / 'bass.json').exists() else {}
    stems |= {stem: combined(work, readers) for stem in PART_NOTES for readers in [part_readers(work, stem)]
              if all((work / f'{m}.json').exists() for files in readers.values() for m in files)}
    lines = ['sections: notes in a beat (lh/rh) | left-hand bars that are a variant of the bar before (exact copies) | the most common left-hand rhythm '
             '(sixteenths) | mix dB, mean velocity | struck notes of each stem (beats with fewer than half)']
    for label, text in sections.items():
        bars = section_bars(text)
        if not bars:
            sys.exit(f'section {label}: not a bar range such as "30-37": {text}')
        beats = sum(grid.count(bar) for bar in bars)
        lh = sum(len(ln) for bar, _, ln, *_ in rows if bar in bars)
        rh = sum(len(rn) for bar, _, _, _, rn, _ in rows if bar in bars)
        pairs = [(shape.get(bar), shape.get(bar - 1)) for bar in bars if bar - 1 in bars]
        pairs = [(x, y) for x, y in pairs if x and y]
        rhythms = Counter(shape[bar][0] for bar in bars if shape.get(bar))
        if rhythms:
            onsets, count = rhythms.most_common(1)[0]
            rhythm = f'{" ".join(map(str, sorted(onsets)))} in {count} of {sum(rhythms.values())} bars'
        else:
            rhythm = '-'
        heard = [mix[bar - 1] for bar in bars if bar <= last]
        played = [v for (bar, _), notes in velocities.items() if bar in bars for _, v in notes]
        loudness = f'{np.mean(heard):.0f} dB, ' + (f'{np.mean(played):.0f}' if played else '-') if heard else '-'
        kept = []
        for stem, notes in stems.items():
            slots = [round(grid.slot(n['on'])) for n in notes if grid.place(round(grid.slot(n['on'])))[0] in bars]
            pcs = [n['p'] % 12 for n in notes if grid.place(round(grid.slot(n['on'])))[0] in bars]
            if len(slots) >= len(bars):
                hits = [any(pc in struck.get(s + d, ()) for d in (-1, 0, 1)) for s, pc in zip(slots, pcs)]
                beat_of = [int(grid.place(s)[1] // grid.slots) + 1 for s in slots]
                missed = [b for b in sorted(set(beat_of)) if 2 * sum(h for h, x in zip(hits, beat_of) if x == b) < beat_of.count(b)]
                kept.append(f'{stem} {sum(hits)}/{len(slots)}' + (f' ({" ".join(map(str, missed))})' if missed else ''))
        lines.append(f'{label} {text}: {lh / beats:.1f}/{rh / beats:.1f} | {sum(is_variant(x, y) for x, y in pairs)} of {len(pairs)} '
                     f'({sum(x == y for x, y in pairs)}) | {rhythm} | {loudness} | ' + (', '.join(kept) or 'no stem notes'))
    return lines


def cmd_check(a):
    grid = saved_grid(a.work)
    rows, starts, struck = onsets(a.score, grid)
    song = read_song(a.song) if a.song else {}
    free = set(bar_list(song['free_bars'])) if song.get('free_bars') else set()
    at = lambda bar, beat: f'{bar}:{float(beat) + 1:g}'
    clock = lambda bar, beat: starts[bar] - starts.get(1, 0) + beat
    findings, info = {}, {}

    key = bar_keys(a.work, grid)
    if 'melody' in song:
        tune, written = {}, {}
        for place, pitch in song['melody'].items():
            bar, beat = place.split(':')
            at_beat = (int(bar), Fraction(beat).limit_denominator(48) - 1)
            tune[at_beat], written[at_beat] = midi(pitch), pitch
        heard = {(bar, beat): ln + lh + rn + rh for bar, beat, ln, lh, rn, rh in rows}
        new = {place: [pitch for pitch, _ in notes] for place, notes in struck.items()}
        inner = lambda place: song.get('inner') and in_ranges(song['inner'], place[0], float(place[1]) + 1)
        findings['melody notes that are not in the score'] = [
            f'{at(*place)} {written[place]}' for place, pitch in sorted(tune.items()) if pitch not in new.get(place, [])]
        findings['melody notes below another note (an octave doubling above is not counted)'] = [
            f'{at(*place)} {written[place]} below {name(max(heard[place]), key(place[0]))}' for place, pitch in sorted(tune.items())
            if pitch in new.get(place, []) and max(heard[place]) % 12 != pitch % 12 and not inner(place)]
        quiet = []
        for place, pitch in sorted(tune.items()):
            together = struck.get(place, [])
            own = [v for p, v in together if p == pitch]
            others = [v for p, v in together if p % 12 != pitch % 12]
            if own and others and max(own) <= max(others):
                quiet.append(f'{at(*place)} {written[place]} {max(own)} against {max(others)}')
        findings['melody notes not louder than the other notes struck with them (velocity)'] = quiet
        velocities = [v for notes in struck.values() for _, v in notes]
        if velocities:
            low, high = min(velocities), max(velocities)
            info['velocities in the score'] = [str(low) if low == high else f'{low} to {high}']

    seconds = lambda bar, beat: grid.time(clock(bar, beat))
    times = sorted({seconds(bar, beat): (bar, beat) for bar, beat, ln, _, rn, _ in rows if ln or rn}.items())
    info[f'dead spots: {DEAD_S:g} s or more with no new note'] = [
        f'bar {bar} beat {float(beat) + 1:g}: {s1 - s0:.1f} s'
        for (s0, (bar, beat)), (s1, _) in zip(times, times[1:]) if s1 - s0 >= DEAD_S and bar not in free]

    left = [(seconds(bar, beat), bar, beat, ln) for bar, beat, ln, _, _, _ in rows if ln]
    findings['hands overlap or cross'] = [at(bar, beat) for bar, beat, ln, lh, rn, rh in rows
                                          if ln + lh and rn + rh and max(ln + lh) >= min(rn + rh)]

    shape = {bar: lh_pattern([(beat, ln) for _, b, beat, ln in left if b == bar], grid.slots) for bar in {bar for bar, *_ in rows} if bar not in free}
    if 'sections' in song:
        for line in section_lines(a.work, song['sections'], rows, shape, struck):
            print(line)

    print_findings(a, findings, 'check.txt', info)


def print_findings(a, findings, file, info={}):
    """Findings with their counts, then information without counts: a count invites a fix to zero of what is intended."""
    for label, items in findings.items():
        if items:
            print(f'[{len(items)}] {label}: ' + ' | '.join(items[:a.rows]) + (f' | ... {len(items) - a.rows} more' if len(items) > a.rows else ''))
    clean = [label for label, items in findings.items() if not items]
    if clean:
        print('[0] ' + '; '.join(clean))
    for label, items in info.items():
        if items:
            print(f'- {label}: ' + ' | '.join(items[:a.rows]) + (' | ...' if len(items) > a.rows else ''))
    write_detail(a.work, file, [f'[{len(items)}] {label}: ' + ' | '.join(items) for label, items in findings.items()]
                 + [f'- {label}: ' + ' | '.join(items) for label, items in info.items()])


# ---------------------------------------------------------------- command line

def main():
    for stream in (sys.stdout, sys.stderr):
        stream.reconfigure(encoding='utf-8')
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('-w', '--work', type=Path, default=Path('a2p-work'), help='folder for the files of one song')
    commands = parser.add_subparsers(dest='command', required=True)

    def command(function, text, *arguments):
        sub = commands.add_parser(function.__name__[4:], help=text)
        sub.set_defaults(run=function)
        for flags, options in arguments:
            sub.add_argument(*flags, **options)

    bars = (['bars'], dict(help='bars, for example 5-8,12'))
    view = (['--view'], dict(choices=list(VIEWS), default='mix', help='the notes to show (default mix); ' + '; '.join(f'{k}: {v}' for k, v in VIEWS.items())
                                                         + f'; where m, s or d has no file, mix also shows {MIX_MORE}'))
    rows = (['--rows'], dict(type=int, default=12, help='rows to print for each list (default 12); the file has all rows'))
    stem = (['--stem'], dict(choices=list(PART_NOTES), help='instead: all notes of one model on this stem (Transkun on piano.wav, dettato on guitar/strings/brass/woodwinds where step dt ran, basic-pitch on the others)'))
    command(cmd_prepare, 'convert the audio, split stems and track beats, then run the note models on the stems', (['audio'], {}))
    command(cmd_step, 'one step of prepare', (['name'], dict(choices=list(STEPS | AFTER_STEMS | LAST))))
    command(cmd_grid, 'the tracked grid, the constant grid, and where they differ; --set or --constant saves grid.json',
            (['--constant'], dict(action='store_true', help='save the constant grid')),
            (['--set'], dict(nargs='*', metavar='FIELD=VALUE', help=f'save the grid; fields: {GRID_FIELDS}')))
    command(cmd_roll, 'merged model notes of each bar', bars,
            view,
            stem,
            (['--split'], dict(type=midi, default=59, help='lowest pitch of the high notes (default B3)')),
            (['--beats'], dict(action='store_true', help='also print the chord of each beat, and the second chord where it is likely')))
    command(cmd_raw, 'model notes of each bar with exact beat positions and velocities, re-onsets not merged', bars,
            view, stem,
            (['--lo'], dict(type=midi, default=21)), (['--hi'], dict(type=midi, default=108)),
            (['--min-velocity'], dict(type=int, default=40, help='hide softer notes (default 40); +N counts them')))
    command(cmd_bass, 'the bass line of the bass stem, one line for each bar',
            (['bars'], dict(nargs='?', help='bars, for example 5-8,12 (default: each bar with bass notes)')),
            (['--octave'], dict(type=int, default=0, help='print the line this many octaves higher')))
    command(cmd_drums, 'the kick, snare and hi-hat hits of the drum stem, one line for each bar',
            (['bars'], dict(nargs='?', help='bars, for example 5-8,12 (default: each bar with drum hits)')))
    command(cmd_tune, 'the sung tune of the vocal stem, one line for each bar; writes a draft melody to tune.json',
            (['bars'], dict(nargs='?', help='bars, for example 5-8,12 (default: each sung bar)')),
            (['--octave'], dict(type=int, default=0, help='print and save the tune this many octaves higher')),
            (['--contour'], dict(action='store_true', help='also print the sung pitch of each slot in 4 steps, with syllable starts')),
            (['--fine'], dict(action='store_true', help='also print each slot in 3 steps with pitch and level (for one or two bars)')))
    command(cmd_peek, 'loudness of given pitches through time', bars, (['pitches'], dict(help='for example F#5,G5')),
            (['--stem'], dict(choices=['src', 'drums', 'bass', 'other', 'vocals', 'lead', 'backing', *PART_NOTES], default='src', help='the audio to read (default src, the mix)')),
            (['--fine'], dict(action='store_true', help='1/8-beat resolution (default: 1 char per sixteenth slot)')))
    command(cmd_section, 'bundled levels, roll, tune, bass, drums and active stems for a bar range', bars,
            view,
            (['--split'], dict(type=midi, default=59, help='lowest pitch of the high notes (default B3)')),
            (['--no-stems'], dict(action='store_true', help='omit per-instrument stem note lines')))
    command(cmd_compare, 'compare a score with the recording', (['score'], dict(type=Path)), rows,
            (['--song'], dict(help='JSON with the melody: MELODY tests these notes')),
            (['--bars'], dict(help='also print pitch-class profiles of these bars')))
    command(cmd_song, 'checks of song.json against the recording, or --init to build a draft song.json', (['song'], dict(type=Path)), rows,
            (['--init'], dict(action='store_true', help='create a draft song.json from tune.json, sections.json and the chord model')),
            (['--force'], dict(action='store_true', help='overwrite an existing song.json with --init')),
            (['--draft'], dict(action='store_true', help='print # lines with the tune and the chords of each bar in slot form, to start draft.txt')))
    command(cmd_levels, 'when each stem plays, the tuning, and the level of each stem in each bar (each 4 s without a grid)',
            (['bars'], dict(nargs='?', help='bars, for example 5-8,12 (default: all)')))
    command(cmd_octave, 'move the melody of song.json in bar ranges by octaves, and record the move from the sung pitch',
            (['song'], dict(type=Path)), (['ranges'], dict(type=checked_ranges, help='for example 14-21,29:3.5-38 (bar:beat; both ends included)')),
            (['octaves'], dict(type=int, help='for example 1 or -1')))
    command(cmd_cells, 'print a draft as pno: lines `BAR LANE slot:pitch/sixteenths ...` (rh, lh, rh2, ...) become bar cells, other lines stay',
            (['draft'], dict(type=Path)))
    command(cmd_check, 'piano-idiom checks of a score', (['score'], dict(type=Path)), rows,
            (['--song'], dict(help='JSON with melody, chords, free_bars, inner, played and sections')))
    arguments = parser.parse_args()
    arguments.run(arguments)


if __name__ == '__main__':
    main()
