import tempfile
import unittest
from fractions import Fraction
from pathlib import Path

from support import a2p, grid


def note(on, p, off=None, v=80):
    return dict(on=on, off=on + 0.5 if off is None else off, p=p, v=v)


def work_with(folder, **files):
    """A work folder with the note files of `files` (source -> notes); tk, pt and bp are empty when not given."""
    work = Path(folder)
    for source in ('tk', 'pt', 'bp'):
        a2p.write_json(work / f'{source}.json', {'notes': []})
    for source, notes in files.items():
        a2p.write_json(work / f'{source}.json', notes if source == 'ms' else {'notes': notes})
    return work


class CombinedTest(unittest.TestCase):
    def test_combined_compares_onsets_less_the_lag_of_each_file(self):
        lag = a2p.LAG_S['bp'] - a2p.LAG_S['tk']
        with tempfile.TemporaryDirectory() as folder:
            work = work_with(folder, tk=[note(1.0, 60), note(1.0 + a2p.AGREE_S - 0.005, 62)],
                             bp=[note(1.0 + a2p.AGREE_S + lag - 0.002, 60), note(1.0, 62)])
            by = sorted((n['p'], n['by']) for n in a2p.combined(work))
        self.assertEqual(by, [(60, 'tb'), (62, 'b'), (62, 't')])

    def test_combined_pairs_notes_one_to_one_by_nearest_onset(self):
        with tempfile.TemporaryDirectory() as folder:
            work = work_with(folder, tk=[note(1.0, 64), note(1.05, 64), note(2.0, 65), note(2.1, 65)], bp=[note(1.06, 64), note(2.04, 65), note(2.06, 65)])
            notes = [(n['on'], n['by']) for n in a2p.combined(work)]
        self.assertEqual(notes, [(1.0, 't'), (1.05, 'tb'), (2.0, 'tb'), (2.1, 'tb')])

    def test_combined_takes_the_onset_of_the_first_letter_and_the_length_by_rule(self):
        with tempfile.TemporaryDirectory() as folder:
            work = work_with(folder, tk=[note(4.0, 69, off=4.2)], pt=[note(2.0, 67, off=2.4, v=90)],
                             bp=[note(2.01, 67, off=3.0, v=0.3), note(4.01, 69, off=5.0)])
            (order, t_first), (latest, _) = a2p.combined(work), a2p.combined(work, a2p.MODELS, 'max')
        self.assertEqual((order['on'], order['by'], order['v'], order['amp']), (2.0, 'pb', 90, 0.3))
        self.assertAlmostEqual(order['off'], 2.99)
        self.assertEqual(latest['off'], 3.0)
        self.assertEqual(t_first['by'], 'tb')
        self.assertAlmostEqual(t_first['off'], 4.2)

    def test_same_letter_joins_each_file_once_and_keeps_the_longest_length(self):
        notes = [dict(note(1.0, 60, off=1.2), c=1.0, src='tk_piano'), dict(note(1.03, 60, off=1.8), c=1.03, src='bp_guitar'),
                 dict(note(1.05, 60), c=1.05, src='bp_guitar'), dict(note(1.0, 62), c=1.0, src='bp_guitar'),
                 dict(note(1.0 + a2p.AGREE_S + 0.01, 62), c=1.0 + a2p.AGREE_S + 0.01, src='tk_piano')]
        out = [(n['p'], n['on'], round(n['off'], 6), n['srcs']) for n in a2p.same_letter(notes)]
        self.assertEqual(out, [(60, 1.0, 1.77, {'tk_piano', 'bp_guitar'}), (60, 1.05, 1.55, {'bp_guitar'}), (62, 1.0, 1.5, {'bp_guitar'}),
                               (62, 1.09, 1.59, {'tk_piano'})])


def shown(by_and_length, view, readers):
    notes = [dict(on=0, off=length, by=by) for by, length in by_and_length]
    return [n['show'] for n in a2p.viewed(notes, view, readers)]


class ViewTest(unittest.TestCase):
    def test_mix_shows_notes_of_two_voters_or_both_piano_models(self):
        cases = [('tp', 1), ('md', 1), ('sd', 1), ('tpb', 1), ('tb', 1), ('b', 1), ('m', 1), ('tbs', 1)]
        self.assertEqual(shown(cases, 'mix', a2p.READERS), [True, True, True, True, False, False, False, False])

    def test_piano_view_shows_the_notes_of_transkun(self):
        readers = {letter: files for letter, files in a2p.READERS.items() if letter != 'm'}
        self.assertEqual(shown([('t', 1), ('pb', 1), ('tb', 1), ('md', 1)], 'piano', readers), [True, False, True, False])
        self.assertEqual(a2p.view_rule('piano', readers), a2p.VIEWS['piano'])

    def test_mix_without_a_voter_also_shows_two_models_and_long_b(self):
        readers = {letter: files for letter, files in a2p.READERS.items() if letter != 'm'}
        cases = [('tb', 0.1), ('b', a2p.B_LONG_S), ('b', a2p.B_LONG_S - 0.01), ('s', 1), ('tp', 0.1)]
        self.assertEqual(shown(cases, 'mix', readers), [True, True, False, False, True])
        self.assertIn('with no file for m,', a2p.view_rule('mix', readers))
        self.assertEqual(a2p.view_rule('mix', a2p.READERS), a2p.VIEWS['mix'])

    def test_readers_in_drops_files_and_letters_the_folder_does_not_have(self):
        with tempfile.TemporaryDirectory() as folder:
            readers = a2p.readers_in(work_with(folder, ms=[], tk_piano=[]))
        self.assertEqual(readers, dict(t=['tk'], p=['pt'], b=['bp'], m=['ms'], s=['tk_piano']))
        self.assertEqual(a2p.missing_voters(readers), ['d'])

    def test_only_notes_that_mix_shows_keep_the_piano_label(self):
        low = a2p.LABEL_LOWEST - 2
        with tempfile.TemporaryDirectory() as folder:
            work = work_with(folder, tk_piano=[note(1.0, 60), note(2.0, 64), note(3.0, low)], dt=[note(2.0, 64), note(3.0, low)],
                             ms=[dict(note(1.0, 60), inst='voice')])
            notes = {n['p']: (n['by'], n['label']) for n in a2p.view_notes(work, 'all')}
        self.assertEqual(notes, {60: ('s', ''), 64: ('sd', 'P'), low: ('sd', '')})


def merge(*notes):
    """merged on grid(): a beat each 0.5 s from 1 s, 4 slots a beat."""
    return [(start, end, p, onsets, by, show) for start, end, p, _, onsets, _, by, show in a2p.merged(list(notes), grid())]


def shown_note(on, p, by, show=True, off=None):
    return dict(note(on, p, off=on + 0.1 if off is None else off), by=by, show=show)


class MergedTest(unittest.TestCase):
    other = shown_note(3.0, 70, 'p')

    def test_merged_joins_fast_reonsets_of_one_model(self):
        notes = merge(shown_note(1.0, 60, 't'), shown_note(1.15, 60, 't', off=1.3), self.other)
        self.assertEqual(notes[0][2:4], (60, 2))
        self.assertAlmostEqual(notes[0][1], 2.4)

    def test_merged_keeps_a_slow_reonset_and_onsets_of_other_readers(self):
        for case, later in (('two readers', shown_note(1.15, 60, 'tp')), ('other reader', shown_note(1.15, 60, 'm')),
                            ('slow', shown_note(1.5, 60, 't'))):
            with self.subTest(case=case):
                notes = merge(shown_note(1.0, 60, 't'), later, self.other)
                self.assertEqual([(p, by) for _, _, p, _, by, _ in notes], [(60, 't'), (60, later['by']), (70, 'p')])

    def test_merged_does_not_join_a_shown_note_to_a_hidden_one(self):
        notes = merge(shown_note(1.0, 60, 'b', show=False), shown_note(1.15, 60, 't'), self.other)
        self.assertEqual([(by, show) for *_, by, show in notes], [('b', False), ('t', True), ('p', True)])

    def test_merged_keeps_each_onset_of_one_model(self):
        self.assertEqual(len(merge(shown_note(1.0, 60, 't'), shown_note(1.15, 60, 't'))), 2)

    def test_letters_are_dropped_when_each_of_several_readers_has_the_note(self):
        self.assertEqual(a2p.letters('tpb', a2p.MODELS), '')
        self.assertEqual(a2p.letters('tp', a2p.MODELS), 'tp')
        self.assertEqual(a2p.letters('b', {'b': ['bp_guitar']}), 'b')


class StemBassTest(unittest.TestCase):
    def test_a_bar_with_no_onset_in_beat_1_shows_the_note_held_from_the_bar_before(self):
        # bar 1: a push at beat 4.5 tied into bar 2; bar 2: the next onset on beat 2; bar 3: an onset on beat 1 under a held note
        line = [(14, 6, 45, ''), (20, 2, 52, ''), (30, 4, 47, ''), (32, 4, 40, '')]
        self.assertEqual(a2p.stem_bass(line, grid()), {1: 45, 2: 45, 3: 40})

    def test_bass_line_keeps_short_notes_and_octave_leaps_without_question_mark(self):
        with tempfile.TemporaryDirectory() as folder:
            work = work_with(folder, bass=[note(1.0, 36, off=1.10), note(1.25, 48, off=1.75), note(1.75, 36, off=2.25), note(2.25, 36, off=2.75)])
            marks = [m for *_, m in a2p.bass_line(work, grid())]
        self.assertTrue(all('?' not in m for m in marks))


class PartReadersTest(unittest.TestCase):
    def test_part_readers_prefers_dt_stem_when_present(self):
        with tempfile.TemporaryDirectory() as folder:
            work = work_with(folder, bp_guitar=[], dt_guitar=[], bp_synth=[])
            self.assertEqual(a2p.part_readers(work, 'guitar'), {'d': ['dt_guitar']})
            self.assertEqual(a2p.part_readers(work, 'strings'), {'b': ['bp_strings']})
            self.assertEqual(a2p.part_readers(work, 'synth'), {'b': ['bp_synth']})
            self.assertEqual(a2p.part_readers(work, 'piano'), {'t': ['tk_piano']})
            a2p.save_notes(work, 'dt_piano', [note(1.0, 60)])
            self.assertEqual(a2p.part_readers(work, 'piano'), {'t': ['tk_piano'], 'd': ['dt_piano']})
            # readers_in keeps both tk_piano and dt_piano in s, and P label comes strictly from tk_piano
            for src in ('tk', 'pt', 'bp', 'dt', 'tk_piano'):
                a2p.save_notes(work, src, [note(1.0, 60)] if src != 'tk_piano' else [note(2.0, 62)])
            self.assertEqual(a2p.readers_in(work)['s'][:2], ['tk_piano', 'dt_piano'])
            shown = [n for n in a2p.view_notes(work, 'mix') if n['show']]
            by_p = {n['p']: n for n in shown}
            self.assertEqual(by_p[60]['label'], '')         # dt_piano alone does not set P
            a2p.save_notes(work, 'tk_piano', [note(1.0, 60)])
            by_p = {n['p']: n for n in a2p.view_notes(work, 'mix') if n['show']}
            self.assertEqual(by_p[60]['label'], 'P')

    def test_save_bass_uses_dt_bass_with_octave_snap_without_ms(self):
        import numpy as np, soundfile as sf
        t = np.arange(44100 * 3) / 44100
        tone = (0.5 * np.sin(2 * np.pi * 82.4 * t)).astype(np.float32)
        with tempfile.TemporaryDirectory() as folder:
            work = Path(folder)
            sf.write(work / 'src.wav', tone, 44100)
            sf.write(work / 'bass.wav', tone, 44100)
            # bp_bass has E2 (40) at 1.03s (lag 0.03 -> 1.00s); dt_bass has E3 (52) at 1.015s (lag 0.0148 -> 1.00s) and G2 (43) at 2.015s
            a2p.save_notes(work, 'bp_bass', [note(1.03, 40, off=1.63)])
            a2p.save_notes(work, 'dt_bass', [note(1.015, 52, off=1.615), note(2.015, 43, off=2.615)])
            a2p.save_bass(work)
            out = a2p.model_notes(work, 'bass')
            self.assertEqual([n['p'] for n in out], [40, 43])   # E3 snapped down to bp's E2, G2 kept from dt_bass


class SoloTest(unittest.TestCase):
    def test_solo_piano_needs_enough_agreed_notes_and_share(self):
        notes = lambda tpb, pb: [{'by': 'tpb'}] * tpb + [{'by': 'pb'}] * pb + [{'by': 'tp'}] * 100
        self.assertFalse(a2p.solo_piano(notes(a2p.SOLO_MIN_NOTES - 1, 0)))
        self.assertTrue(a2p.solo_piano(notes(a2p.SOLO_MIN_NOTES, 0)))
        self.assertTrue(a2p.solo_piano(notes(95, 5)))
        self.assertFalse(a2p.solo_piano(notes(94, 6)))

    def test_solo_piano_uses_stem_levels_when_work_has_stems(self):
        import numpy as np, soundfile as sf
        t = np.arange(4410) / 44100
        tone = (0.5 * np.sin(2 * np.pi * 440 * t)).astype(np.float32)
        quiet = np.zeros_like(tone)
        with tempfile.TemporaryDirectory() as folder:
            work = Path(folder)
            sf.write(work / 'src.wav', tone, 44100)
            sf.write(work / 'piano.wav', tone, 44100)
            for s in ('drums', 'vocals', 'bass', 'guitar', 'other'):
                sf.write(work / f'{s}.wav', quiet, 44100)
            self.assertTrue(a2p.solo_piano([{'by': 'pb'}] * 100, work))
            sf.write(work / 'vocals.wav', 0.5 * tone, 44100)
            self.assertFalse(a2p.solo_piano([{'by': 'tpb'}] * 200, work))


class ChordFramesTest(unittest.TestCase):
    def test_chord_frames_blends_chords_ss_with_geometric_mean(self):
        import numpy as np
        with tempfile.TemporaryDirectory() as folder:
            work = Path(folder)
            # 10 BTC frames (~0.93s): BTC puts 0.55 on C (idx 1) and 0.45 on Am (idx 54 = 9*6 + 0)
            btc = np.zeros((10, 170), dtype=np.float16)
            btc[:, 1] = 0.55            # C major (root 0, kind 1 = '')
            btc[:, 9 * 14 + 0] = 0.45   # Am (root 9, kind 0 = 'm')
            np.save(work / 'chords.npy', btc)
            names, fr_only = a2p.chord_frames(work)
            self.assertEqual(names[int(fr_only[0].argmax())], 'C')
            # SheetSage2 (25 Hz) strongly prefers Am (idx 54) over C (idx 1)
            ss = np.full((25, len(names)), 1e-4, dtype=np.float16)
            ss[:, names.index('Am')] = 0.85
            ss[:, names.index('C')] = 0.10
            np.save(work / 'chords_ss.npy', ss)
            _, fr_blend = a2p.chord_frames(work)
            self.assertEqual(names[int(fr_blend[0].argmax())], 'Am')
            self.assertAlmostEqual(float(fr_blend[0].sum()), 1.0, places=5)
            # Adding ChordFormer (43.07 Hz) strongly preferring C flips 3-way geometric mean back to C
            cf = np.full((43, len(names)), 1e-4, dtype=np.float16)
            cf[:, names.index('C')] = 0.90
            cf[:, names.index('Am')] = 0.05
            np.save(work / 'chords_cf.npy', cf)
            _, fr_3way = a2p.chord_frames(work)
            self.assertEqual(names[int(fr_3way[0].argmax())], 'C')
            self.assertAlmostEqual(float(fr_3way[0].sum()), 1.0, places=5)
            self.assertEqual(sorted(a2p.CF_ORDER), list(range(73)))


if __name__ == '__main__':
    unittest.main()
