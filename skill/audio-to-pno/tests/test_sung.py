import tempfile
import unittest
from pathlib import Path

import numpy as np
import soundfile as sf

from support import a2p


def runs(path):
    """(semitone, frames) of each run of one semitone."""
    out = []
    for semitone in path:
        if out and out[-1][0] == semitone:
            out[-1][1] += 1
        else:
            out.append([int(semitone), 1])
    return [tuple(run) for run in out]


class SemitonePathTest(unittest.TestCase):
    def test_vibrato_holds_one_note_and_a_new_pitch_starts_one(self):
        wobble = 0.7 * np.sin(np.arange(120) * 2 * np.pi / 18)
        path = a2p.semitone_path(np.r_[60 + wobble[:60], 62 + wobble[60:]])
        self.assertEqual([semitone for semitone, _ in runs(path)], [60, 62])
        self.assertLessEqual(abs(runs(path)[0][1] - 60), 1)

    def test_a_short_step_away_is_not_a_note(self):
        self.assertEqual(runs(a2p.semitone_path(np.r_[[60.0] * 40, [61.0] * 5, [60.0] * 40])), [(60, 85)])
        self.assertEqual(runs(a2p.semitone_path(np.r_[[60.0] * 40, [61.0] * 30, [60.0] * 40])), [(60, 40), (61, 30), (60, 40)])


class ScoopTest(unittest.TestCase):
    times = np.arange(0, 3, 0.01)

    def joined(self, notes, bright=None):
        return a2p.join_scoops(notes, self.times, np.zeros(len(self.times)) if bright is None else bright)

    def test_a_short_step_up_with_no_gap_is_a_scoop_into_the_next_note(self):
        self.assertEqual(self.joined([(1.0, 1.2, 60), (1.2, 1.8, 62)]), [(1.0, 1.8, 62, True)])
        self.assertEqual(self.joined([(1.0, 1.4, 61), (1.42, 1.8, 62)]), [(1.0, 1.8, 62, True)])
        louder = np.where(self.times < 1.2 + a2p.GAP_S, -20.0, 0.0)
        self.assertEqual(self.joined([(1.0, 1.2, 60), (1.2, 1.8, 62)], louder), [(1.0, 1.8, 62, True)])
        notes = [(0.5, 0.9, 57), (1.0, 1.2, 60), (1.2, 1.8, 62), (1.9, 2.5, 64)]
        self.assertEqual(self.joined(notes), [(0.5, 0.9, 57, False), (1.0, 1.8, 62, True), (1.9, 2.5, 64, False)])

    def test_a_syllable_long_note_gap_or_other_step_keeps_two_notes(self):
        dip = np.where(np.abs(self.times - 1.2) < 0.025, -20.0, 0.0)
        cases = {'syllable': ([(1.0, 1.2, 60), (1.2, 1.8, 62)], dip),
                 'long': ([(1.0, 1.0 + a2p.SCOOP_S[2] + 0.02, 60), (1.35, 1.8, 62)], None),
                 'gap': ([(1.0, 1.2, 60), (1.2 + a2p.GAP_S + 0.02, 1.8, 62)], None),
                 'down': ([(1.0, 1.2, 62), (1.2, 1.8, 60)], None),
                 'leap': ([(1.0, 1.2, 60), (1.2, 1.8, 63)], None)}
        for case, (notes, bright) in cases.items():
            with self.subTest(case=case):
                self.assertEqual(self.joined(notes, bright), [(*n, False) for n in notes])


def sine(path, hz, seconds=3, sr=44100):
    t = np.arange(int(seconds * sr)) / sr
    sf.write(path, 0.5 * np.sin(2 * np.pi * hz * t) + 0.2 * np.sin(4 * np.pi * hz * t), sr)


class TuningTest(unittest.TestCase):
    def test_tuning_reads_the_cents_from_a440(self):
        for hz, cents in ((440, 30), (261.63, -20), (196, 0)):
            with self.subTest(cents=cents), tempfile.TemporaryDirectory() as folder:
                sine(Path(folder) / 'lead.wav', hz * 2 ** (cents / 1200))
                self.assertAlmostEqual(a2p.tuning(Path(folder), 'lead'), cents, delta=2)

    def test_to_a440_moves_the_pitch_to_a440_and_the_length_with_it(self):
        with tempfile.TemporaryDirectory() as folder:
            work = Path(folder)
            for cents in (30, -25):
                with self.subTest(cents=cents):
                    sine(work / 'src.wav', 440 * 2 ** (cents / 1200))
                    before = sf.info(work / 'src.wav')
                    a2p.to_a440(work / 'src.wav', cents)
                    after = sf.info(work / 'src.wav')
                    self.assertAlmostEqual(a2p.tuning(work, 'src'), 0, delta=2)
                    self.assertEqual(after.samplerate, before.samplerate)
                    self.assertAlmostEqual(after.frames / before.frames, 2 ** (cents / 1200), delta=0.001)


if __name__ == '__main__':
    unittest.main()
