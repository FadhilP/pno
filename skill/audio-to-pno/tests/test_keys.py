import re
import tempfile
import unittest
from pathlib import Path

from support import a2p, grid

STEP = {'C': 0, 'D': 2, 'E': 4, 'F': 5, 'G': 7, 'A': 9, 'B': 11}


def to_midi(text):
    m = re.fullmatch(r'([A-G])(#*|b*)(-?\d+)', text)
    return STEP[m[1]] + len(m[2]) * (1 if '#' in m[2] else -1) + 12 * (int(m[3]) + 1)


def spelled(key, pcs):
    return [a2p.spelled(pc, key) for pc in pcs]


class SpellerTest(unittest.TestCase):
    def test_every_pitch_keeps_its_midi_number_in_every_key(self):
        for key in [*a2p.MAJOR_KEYS, *a2p.MINOR_KEYS, 'C#', 'Cb', 'F#', 'D#m', 'A#m', 'Abm', None]:
            with self.subTest(key=key):
                self.assertEqual([p for p in range(128) if to_midi(a2p.name(p, key)) != p], [])
        self.assertEqual(a2p.name(59, 'Gb'), 'Cb4')
        self.assertEqual(a2p.name(60, 'C#m'), 'B#3')

    def test_no_key_names_sharps(self):
        self.assertEqual([a2p.name(p) for p in (60, 61, 70, 21)], ['C4', 'C#4', 'A#4', 'A0'])

    def test_notes_of_the_signature_take_its_signs(self):
        self.assertEqual(spelled('Eb', (3, 8, 10)), ['Eb', 'Ab', 'Bb'])
        self.assertEqual(spelled('Gb', (11, 6)), ['Cb', 'Gb'])
        self.assertEqual(spelled('F#m', (1, 6, 8)), ['C#', 'F#', 'G#'])

    def test_minor_keys_raise_the_sixth_and_seventh_on_the_sharp_side(self):
        self.assertEqual(spelled('Am', (6, 8)), ['F#', 'G#'])
        self.assertEqual(spelled('Cm', (9, 11)), ['A', 'B'])
        self.assertEqual(spelled('C#m', (10, 0)), ['A#', 'B#'])
        self.assertEqual(spelled('G#m', (5, 7)), ['E#', 'F##'])

    def test_other_notes_take_one_sign_at_most_from_four_flats_to_seven_sharps(self):
        self.assertEqual(spelled('C', (1, 3, 6, 8, 10)), ['C#', 'Eb', 'F#', 'Ab', 'Bb'])
        self.assertEqual(spelled('C#', (2, 9)), ['D', 'A'])
        self.assertEqual(spelled('Cb', (7, 2)), ['G', 'D'])


def keys(*spans):
    return [dict(start=start, end=end, key=key) for start, end, key in spans]


class SheetKeyTest(unittest.TestCase):
    def test_the_signature_with_the_most_seconds_wins_over_the_longest_key(self):
        self.assertEqual(a2p.sheet_key(keys((0, 4, 'G:major'), (4, 7, 'C:major'), (7, 9, 'A:minor')), 0, 9), 'C')

    def test_major_or_minor_by_their_own_seconds(self):
        self.assertEqual(a2p.sheet_key(keys((0, 2, 'C:major'), (2, 5, 'A:minor')), 0, 5), 'Am')

    def test_only_seconds_inside_the_span_count(self):
        spans = keys((0, 4, 'G:major'), (4, 10, 'D:major'))
        self.assertEqual(a2p.sheet_key(spans, 0, 5), 'G')
        self.assertEqual(a2p.sheet_key(spans, 3, 6), 'D')
        self.assertIsNone(a2p.sheet_key(spans, 10, 12))

    def test_six_flats_pair_gb_with_ebm(self):
        self.assertEqual(a2p.sheet_key(keys((0, 1, 'F#:major')), 0, 1), 'Gb')
        self.assertEqual(a2p.sheet_key(keys((0, 1, 'D#:minor')), 0, 1), 'Ebm')
        self.assertEqual(a2p.sheet_key(keys((0, 1, 'C#:minor')), 0, 1), 'C#m')

    def test_modes_take_the_key_of_their_tonic_and_phrygian_dominant_a_fifth_below(self):
        named = lambda mode: a2p.sheet_key(keys((0, 1, mode)), 0, 1)
        self.assertEqual([named(mode) for mode in ('E:phrygian_dominant', 'E:dorian', 'D:mixolydian', 'F:lydian')], ['Am', 'Em', 'D', 'F'])


class BarKeysTest(unittest.TestCase):
    def test_a_bar_takes_the_key_of_its_section_else_of_the_nearest_section_with_one(self):
        sections = [dict(start=1, end=5, label='intro'), dict(start=5, end=13, label='verse'), dict(start=13, end=21, label='chorus')]
        with tempfile.TemporaryDirectory() as folder:
            work = Path(folder)
            self.assertIsNone(a2p.bar_keys(work, grid())(2))
            a2p.write_json(work / 'sheet.json', dict(sections=sections, keys=keys((5, 13, 'C:major'), (13, 21, 'D#:minor'))))
            key = a2p.bar_keys(work, grid())
            self.assertEqual([key(bar) for bar in (1, 4, 8, 10)], ['C', 'C', 'Ebm', 'Ebm'])
            a2p.write_json(work / 'sheet.json', dict(sections=sections, keys=[]))
            self.assertIsNone(a2p.bar_keys(work, grid())(2))


if __name__ == '__main__':
    unittest.main()
