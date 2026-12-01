import contextlib
import io
import tempfile
import unittest
from fractions import Fraction
from pathlib import Path
from types import SimpleNamespace

import numpy as np

from support import a2p, grid


def read_song(song):
    with tempfile.TemporaryDirectory() as folder:
        path = Path(folder) / 'song.json'
        a2p.write_json(path, song)
        return a2p.read_song(path)


class ReadSongTest(unittest.TestCase):
    def test_valid_entries_pass(self):
        song = {'melody': {'12:2.5': 'F#4', '1:1': 'Bb3'}, 'octaves': {'14-21,29:3.5-38': -1}, 'chords': {}, 'sections': {'A': '1-8'}}
        self.assertEqual(read_song(song), song)

    def test_each_bad_entry_is_named_and_beat_0_is_rejected(self):
        song = {'melody': {'1:1': 'C4', '2:0': 'D4', '3:0.5': 'E4', '4:1': 'H4', '5:2': 60, '6': 'C4'},
                'octaves': {'1-2': 1, '3-4': True, 'x': 1, '5': 1.0, '8-5': 1, '6:3-6:2': 1}}
        with self.assertRaises(SystemExit) as error:
            read_song(song)
        message = str(error.exception.code)
        for bad in ('"2:0"', '"3:0.5"', '"4:1"', '"5:2"', '"6"', '"3-4"', '"x"', '"5"', '"8-5"', '"6:3-6:2"'):
            self.assertIn(bad, message)
        for good in ('"1:1"', '"1-2"'):
            self.assertNotIn(good, message)

    def test_a_song_or_part_that_is_not_an_object_is_rejected(self):
        for song in ([1], {'melody': [['1:1', 'C4']]}):
            with self.subTest(song=song), self.assertRaises(SystemExit):
                read_song(song)


class OctaveTest(unittest.TestCase):
    def test_octave_moves_melody_in_range_keeps_its_spelling_and_records_the_net_move(self):
        with tempfile.TemporaryDirectory() as folder:
            path = Path(folder) / 'song.json'
            a2p.write_json(path, {'melody': {'4:1': 'Eb4', '5:4.5': 'Cb4', '6:1': 'F#4'}})
            move = lambda ranges, octaves: a2p.cmd_octave(SimpleNamespace(song=path, ranges=ranges, octaves=octaves))
            with contextlib.redirect_stdout(io.StringIO()):
                move('4-5', 1)
                moved = a2p.read_json(path)
                move('4-5', -1)
            back = a2p.read_json(path)
        self.assertEqual(moved, {'melody': {'4:1': 'Eb5', '5:4.5': 'Cb5', '6:1': 'F#4'}, 'octaves': {'4-5': 1}})
        self.assertEqual(back, {'melody': {'4:1': 'Eb4', '5:4.5': 'Cb4', '6:1': 'F#4'}})

    def test_octave_keeps_the_played_notes_and_song_tests_them_unmoved(self):
        with tempfile.TemporaryDirectory() as folder:
            path = Path(folder) / 'song.json'
            a2p.write_json(path, {'melody': {'4:1': 'E4', '5:1': 'G4'}, 'played': '5-6'})
            with contextlib.redirect_stdout(io.StringIO()):
                a2p.cmd_octave(SimpleNamespace(song=path, ranges='4-5', octaves=1))
            song = a2p.read_json(path)
        self.assertEqual(song['melody'], {'4:1': 'E5', '5:1': 'G4'})
        self.assertEqual([a2p.octaves_from_sung(song, 4, 1), a2p.octaves_from_sung(song, 5, 1)], [1, 0])


class SongFindingsTest(unittest.TestCase):
    def test_only_bars_with_half_or_more_notes_outside_the_chord_are_listed(self):
        notes = [(1, True), (1, False), (2, True), (2, False), (2, False), (3, False), (4, True)]
        self.assertEqual(a2p.mostly_outside(notes), ['1 (1 of 2)', '4 (1 of 1)'])

    def test_tune_changes_ignore_key_form_and_recorded_octaves(self):
        draft = {'melody': {'1:1': 'C4', '1:2.5': 'D4', '2:1': 'F4', '2:3': 'G4', '3:1': 'A4', '3:3': 'B4'}}
        song = {'melody': {'1:1.0': 'C5', '1:2.50': 'D5', '2:1': 'F#4', '2:3.5': 'G4', '3:3': 'B4', '4:1': 'C5'},
                'octaves': {'1': 1}, 'played': '3:3-3:4'}
        changes = a2p.tune_changes(song, draft, lambda bar: 4 * (bar - 1))
        self.assertEqual(changes, [('repitched', (2, 1), 65, 66), ('moved', (2, 3), 67, (2, Fraction(7, 2))),
                                   ('removed', (3, 1), 69, None), ('played', (3, 3), 71, None), ('added', (4, 1), None, 72)])

    def test_another_sung_pitch_needs_another_pitch_class(self):
        self.assertEqual(a2p.other_pitch(np.array([62.1, 61.9, 62.0]), 60), 62)
        # a slide around the written pitch: few frames near it, but the median is the written pitch
        self.assertIsNone(a2p.other_pitch(np.array([59.2, 60.8, 59.2, 60.8, 60.0]), 60))
        self.assertIsNone(a2p.other_pitch(np.array([72.0, 72.1, 71.9]), 60))


class CellsTest(unittest.TestCase):
    def cells(self, draft):
        with tempfile.TemporaryDirectory() as folder:
            work = Path(folder)
            a2p.write_json(work / 'grid.json', dict(beats_per_bar=4, quarters_per_beat=1, beats=[1 + 0.5 * k for k in range(12)]))
            (work / 'draft.txt').write_text(draft, encoding='utf-8')
            out = io.StringIO()
            with contextlib.redirect_stdout(out):
                a2p.cmd_cells(SimpleNamespace(work=work, draft=work / 'draft.txt'))
        return out.getvalue()

    def test_a_pno_mark_after_the_length_stops_with_the_token(self):
        for token in ('2:D5/2:st', '0:C5/4(', '0:C5/4)', '0:D5/4!tp:st'):
            with self.subTest(token=token), self.assertRaises(SystemExit) as stop:
                self.cells(f'1 rh {token}\n')
            self.assertIn(token, str(stop.exception.code))

    def test_marks_of_roll_and_tune_after_the_length_are_dropped(self):
        self.assertEqual(self.cells('1 rh 0:D5/4!tp 4:E5/4?s\n'), '1 rh | D5 | E5 | r | r |\n')

    def test_plus_chord_shorthand_keeps_pno_marks(self):
        self.assertEqual(self.cells('1 rh 0:C4+E4^m+G4/4 4:D4+F#4/4\n'), '1 rh | C4+E4^m+G4 | D4+F#4 | r | r |\n')


class ChordPcsTest(unittest.TestCase):
    def test_parses_pitch_names_chord_symbols_and_no_chord(self):
        self.assertEqual(a2p.chord_pcs('E G B'), {4, 7, 11})
        self.assertEqual(a2p.chord_pcs('Em'), {4, 7, 11})
        self.assertEqual(a2p.chord_pcs('F#m7'), {6, 9, 1, 4})
        self.assertEqual(a2p.chord_pcs('A/B'), {9, 1, 4, 11})
        self.assertEqual(a2p.chord_pcs('Bb'), {10, 2, 5})
        self.assertEqual(a2p.chord_pcs('Dsus4'), {2, 7, 9})
        self.assertEqual(a2p.chord_pcs('-'), set())
        for bad in ('', 'E X', 'Em7x', 'H7', 'A/Z'):
            with self.subTest(bad=bad):
                self.assertIsNone(a2p.chord_pcs(bad))


class InitSongTest(unittest.TestCase):
    def test_init_builds_draft_song_and_guards_overwrite(self):
        with tempfile.TemporaryDirectory() as folder:
            work = Path(folder)
            a2p.write_json(work / 'grid.json', dict(beats_per_bar=4, quarters_per_beat=1, beats=[0.5 * k for k in range(12)]))
            a2p.write_json(work / 'tune.json', {'melody': {'1:1': 'E4', '2:1': 'G4'}})
            a2p.write_json(work / 'sections.json', {'sections': {'verse': '1-3'}})
            # chords.npy: 169 cols (12 roots * 14 kinds + N), ~10.76 frames/s; 3 bars = 6.0s -> 65 frames
            frames = np.zeros((70, 12 * len(a2p.CHORD_KINDS) + 1), dtype=np.float32)
            frames[:43, 4 * len(a2p.CHORD_KINDS) + 0] = 1.0    # bars 1-2 (0-4s): Em
            frames[43:54, 0 * len(a2p.CHORD_KINDS) + 1] = 1.0  # bar 3 first half (4-5s): C
            frames[54:, 7 * len(a2p.CHORD_KINDS) + 1] = 1.0    # bar 3 second half (5-6s): G
            np.save(work / 'chords.npy', frames)
            song_path = work / 'song.json'
            with contextlib.redirect_stdout(io.StringIO()):
                a2p.cmd_song(SimpleNamespace(work=work, song=song_path, init=True, force=False, rows=12))
            draft = a2p.read_json(song_path)
            self.assertEqual(draft['melody'], {'1:1': 'E4', '2:1': 'G4'})
            self.assertEqual(draft['sections'], {'verse': '1-3'})
            self.assertEqual(draft['chords'], {'1': 'Em', '3': 'C', '3:3': 'G'})
            with self.assertRaises(SystemExit):
                a2p.cmd_song(SimpleNamespace(work=work, song=song_path, init=True, force=False, rows=12))
            with contextlib.redirect_stdout(io.StringIO()):
                a2p.cmd_song(SimpleNamespace(work=work, song=song_path, init=True, force=True, rows=12))


class SectionAndLevelsTest(unittest.TestCase):
    def test_levels_range_skips_stem_report_and_section_bundles_active_layers(self):
        import soundfile as sf
        with tempfile.TemporaryDirectory() as folder:
            work = Path(folder)
            sr = 22050
            t = np.linspace(0, 4.0, 4 * sr, endpoint=False, dtype=np.float32)
            tone = 0.5 * np.sin(2 * np.pi * 440 * t)
            sf.write(work / 'src.wav', tone, sr)
            sf.write(work / 'drums.wav', tone, sr)
            sf.write(work / 'guitar.wav', np.zeros_like(tone), sr)
            a2p.write_json(work / 'grid.json', dict(beats_per_bar=4, quarters_per_beat=1, beats=[0.5 * k for k in range(8)]))
            a2p.write_json(work / 'drums.json', {'kick': [0.0], 'snare': [0.5], 'hh': []})
            notes = {'notes': [{'on': 0.0, 'off': 0.5, 'p': 64, 'v': 90}]}
            for name in ('tk', 'pt', 'bp'):
                a2p.write_json(work / f'{name}.json', notes)
            frames = np.zeros((50, 12 * len(a2p.CHORD_KINDS) + 1), dtype=np.float32)
            frames[:, 4 * len(a2p.CHORD_KINDS) + 0] = 1.0
            np.save(work / 'chords.npy', frames)

            full, ranged, sec = io.StringIO(), io.StringIO(), io.StringIO()
            with contextlib.redirect_stdout(full):
                a2p.cmd_levels(SimpleNamespace(work=work, bars=None))
            with contextlib.redirect_stdout(ranged):
                a2p.cmd_levels(SimpleNamespace(work=work, bars='1-2'))
            with contextlib.redirect_stdout(sec):
                a2p.cmd_section(SimpleNamespace(work=work, bars='1-2', view='mix', split=59, no_stems=False))

            self.assertIn('stems play', full.getvalue())
            self.assertNotIn('stems play', ranged.getvalue())
            out = sec.getvalue()
            self.assertIn('levels (dB) | drums | mix', out)
            self.assertNotIn('guitar', out)
            self.assertIn('1 Em E4', out)
            self.assertIn('  D | K 0 | S 4', out)


class RangesTest(unittest.TestCase):
    def test_ranges_include_both_ends_and_a_whole_last_bar(self):
        inside = lambda bar, beat: a2p.in_ranges('13:4.5-25,30', bar, beat)
        self.assertEqual([inside(13, 4.4), inside(13, 4.5), inside(25, 9), inside(26, 1), inside(30, 1), inside(30, 4.9)],
                         [False, True, True, False, True, True])

    def test_a_range_that_ends_before_it_starts_is_rejected(self):
        with self.assertRaises(SystemExit):
            a2p.in_ranges('8-5', 6, 1)


class BarListTest(unittest.TestCase):
    def test_bar_list_expands_ranges_and_rejects_reversed_ones(self):
        self.assertEqual(a2p.bar_list('5-8, 12'), [5, 6, 7, 8, 12])
        for bad in ('8-5', 'a', '5-'):
            with self.subTest(bad=bad), self.assertRaises(SystemExit):
                a2p.bar_list(bad)


class SongDraftTest(unittest.TestCase):
    def test_sung_lengths_where_onset_and_pitch_class_agree_else_to_the_next_note_with_a_mark(self):
        song = {'melody': {'1:1': 'C5', '1:3': 'D5', '2:1': 'C5', '2:3': 'D5', '3:2': 'E5'}, 'chords': {'1': 'C', '2:3': 'G7'}}
        tune = {'melody': {'1:1': 'C4', '1:3': 'D4', '2:1': 'C4', '2:3': 'D4', '3:2': 'F4'}, 'lengths': {'1:1': 6, '1:3': 4, '2:1': 6, '2:3': 4, '3:2': 2}}
        self.assertEqual(a2p.song_draft(song, grid(beats=12), tune)[1:],
                         ['# 1 tune 0:C5/6 8:D5/4', '# 1 chords 0:C', '# 2 tune 0:C5/6 8:D5/4 = 1', '# 2 chords 8:G7', '# 3 tune 4:E5/12?'])

    def test_cross_bar_sung_lengths_sections_and_pickup_bar(self):
        song = {'melody': {'0:4': 'G4', '1:4': 'C5', '2:3': 'D5', '3:1': 'E5'},
                'chords': {'1': 'C'}, 'sections': {'verse': '1-2', 'chorus': '3'}}
        tune = {'melody': {'0:4': 'G4', '1:4': 'C4', '2:3': 'D4', '3:1': 'E4'},
                'lengths': {'0:4': 4, '1:4': 12, '2:3': 12, '3:1': 16}}
        self.assertEqual(a2p.song_draft(song, grid(beats=12), tune)[1:],
                         ['# 0 tune 12:G4/4',
                          '# === verse (1-2) ===', '# 1 tune 12:C5/12', '# 1 chords 0:C',
                          '# 2 tune 8:D5/8',
                          '# === chorus (3) ===', '# 3 tune 0:E5/16'])

    def test_duplicate_slot_never_emits_zero_length(self):
        song = {'melody': {'1:1': 'C5', '1:1.0': 'C5'}}
        tune = {'melody': {'1:1': 'C4'}, 'lengths': {'1:1': 8}}
        self.assertEqual(a2p.song_draft(song, grid(beats=4), tune)[1:], ['# 1 tune 0:C5/1 0:C5/8'])

    def test_cells_leaves_out_the_hash_lines(self):
        with tempfile.TemporaryDirectory() as folder:
            work = Path(folder)
            a2p.write_json(work / 'grid.json', dict(beats_per_bar=4, quarters_per_beat=1, beats=[1 + 0.5 * k for k in range(8)]))
            (work / 'draft.txt').write_text('# 1 tune 0:C5/16\n1 rh 0:C5/16\n', encoding='utf-8')
            out = io.StringIO()
            with contextlib.redirect_stdout(out):
                a2p.cmd_cells(SimpleNamespace(work=work, draft=work / 'draft.txt'))
            self.assertEqual(out.getvalue(), '1 rh | C5 | - | - | - |\n')


class SlotCellsTest(unittest.TestCase):
    def cells(self, notes, lane='rh', g=None, bar=1):
        carried = {}
        return a2p.slot_cells(g or grid(), bar, lane, notes, carried), carried

    def test_a_note_ends_where_the_next_onset_starts_and_one_slot_makes_a_chord(self):
        cells, carried = self.cells([(0, 'C4', 20), (4, 'E4', 4), (4, 'G4', 4)])
        self.assertEqual(cells, ['C4', 'E4+G4', 'r', 'r'])
        self.assertEqual(carried, {})

    def test_a_note_past_the_bar_is_carried_as_a_tie(self):
        cells, carried = self.cells([(12, 'C4+E4', 8)], lane='lh')
        self.assertEqual(cells, ['r', 'r', 'r', 'C4+E4'])
        self.assertEqual(carried, {'lh': (2, '~C4+~E4', 4)})

    def test_rests_do_not_cross_a_beat(self):
        cells, _ = self.cells([(6, 'C4', 1)])
        self.assertEqual(cells, ['r', 'r - C4 r', 'r', 'r'])

    def test_an_empty_bar_is_one_rest_and_an_odd_bar_has_its_own_size(self):
        self.assertEqual(self.cells([])[0], ['R'])
        self.assertEqual(self.cells([(4, 'E4', 4)], lane='rh2')[0], ['_', 'E4', '_', '_'])
        self.assertEqual(self.cells([(0, 'D5', 8)], g=grid(bars={'1': 3}))[0], ['D5', '-', 'r'])

    def test_compound_beats_split_in_three(self):
        cells, _ = self.cells([(0, 'C4', 2), (2, 'D4', 2), (4, 'E4', 2), (6, 'F4', 6)], g=grid(per_bar=2, quarters=1.5))
        self.assertEqual(cells, ['C4 D4 E4', 'F4'])


if __name__ == '__main__':
    unittest.main()
