import contextlib
import io
import tempfile
import unittest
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
