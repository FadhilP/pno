import tempfile
import unittest
from pathlib import Path

import numpy as np

from support import a2p, grid


class GridTest(unittest.TestCase):
    def test_odd_bars_move_the_bars_after_them(self):
        g = grid(bars={'3': 2, '5': 5})
        self.assertEqual([g.first(bar) for bar in (3, 4, 5, 6)], [8, 10, 14, 19])
        self.assertEqual(g.bar_at(7.5), (2, 3.5))
        self.assertEqual(g.bar_at(9), (3, 1))
        self.assertEqual(g.bar_at(18.5), (5, 4.5))
        self.assertEqual(g.bar_at(19), (6, 0))

    def test_bar_at_inverts_first_in_beats_and_slots(self):
        for quarters in (1, 1.5):
            g = grid(bars={'2': 3, '4': 6, '7': 2}, quarters=quarters)
            for unit in (1, g.slots):
                for bar in range(1, 12):
                    with self.subTest(quarters=quarters, unit=unit, bar=bar):
                        start, size = g.first(bar) * unit, g.count(bar) * unit
                        self.assertEqual(g.bar_at(start, unit), (bar, 0))
                        self.assertEqual(g.bar_at(start + size - 0.5, unit), (bar, size - 0.5))

    def test_time_outside_the_beats_continues_the_nearest_tempo(self):
        g = a2p.Grid(dict(beats_per_bar=4, quarters_per_beat=1, beats=[1, 1.5, 2, 3, 4]))
        self.assertAlmostEqual(g.beat(0.5), -1)
        self.assertAlmostEqual(g.beat(5), 5)
        self.assertAlmostEqual(g.time(-1), 0.5)
        self.assertAlmostEqual(g.time(5), 5)

    def test_last_bar_counts_odd_bars(self):
        self.assertEqual(grid(beats=12, bars={'2': 3}).last_bar(), 4)


class RepairTest(unittest.TestCase):
    def test_off_beats_of_the_tracker_do_not_halve_the_beat(self):
        # slow beats, then the tracker on off-beats (a short gap, then the rest of two beats), then the beat of the median
        gaps = [0.86] * 20 + [0.22, 0.64] * 6 + [0.43] * 100
        beats, _ = a2p.repair(np.cumsum([1.0] + gaps))
        steps = np.diff(beats)
        self.assertLess(steps.max() / steps.min(), 1.2)

    def test_a_given_beat_keeps_its_level_through_long_steps(self):
        # 1.5-beat steps pull the local beat up to the slow level without beat=
        gaps = [0.44] * 40 + [0.66] * 6 + [0.88] * 40
        steps = np.diff(a2p.repair(np.cumsum([1.0] + gaps), beat=0.44)[0])
        self.assertLess(np.percentile(steps, 95) / np.percentile(steps, 5), 1.7)


class GridLinesTest(unittest.TestCase):
    def test_far_bars_only_in_the_first_or_last_8_bars_of_a_long_grid(self):
        self.assertTrue(a2p.ends_only([1, 2, 100], 107))
        self.assertFalse(a2p.ends_only([1, 50], 107))
        self.assertFalse(a2p.ends_only([1, 2], 16))

    def test_lead_in_counts_from_the_end_of_the_first_loud_frame(self):
        loud, quiet = a2p.STEM_GATE_DB + 10, a2p.STEM_GATE_DB - 10
        # a stem that starts with bar 1 at 0.117 s is loud in the frame from 0 s: no bar before bar 1
        self.assertEqual(a2p.lead_in({'bass': np.array([loud])}, 0.117, 0.36, 4)[2], 0)
        frames = np.array([quiet] * 15 + [loud] * 24)
        stem, start, early = a2p.lead_in({'lead': frames, 'bass': np.full(39, quiet)}, 4.0, 0.5, 4)
        self.assertEqual((stem, early), ('lead', 2))
        self.assertAlmostEqual(start, 1.5)


class PhaseTest(unittest.TestCase):
    def test_bar_phase_counts_downbeats_near_one_beat_once(self):
        beats = np.arange(40) * 0.5
        downbeats = np.repeat(beats[::4], 3) + np.tile([0, 0.01, 0.02], 10)
        self.assertEqual(a2p.bar_phase(beats, downbeats, 0.0), (4, 0))

    def test_phase_path_ignores_a_run_shorter_than_two_moves(self):
        phase = np.array([0] * 8 + [1] * (2 * a2p.PHASE_MOVE - 1) + [0] * 8)
        self.assertEqual(a2p.phase_path(phase, 4).tolist(), [0] * len(phase))

    def test_phase_path_follows_a_lasting_move_as_late_as_it_can(self):
        phase = np.array([0] * 8 + [2] + [1] * 10)
        self.assertEqual(a2p.phase_path(phase, 4).tolist(), [0] * 9 + [1] * 10)


def song_with_odd_bar(work, count):
    """Beats each 0.5 s; bars of 4 beats, bar 9 of `count` beats; the chord changes on each bar line. Returns the beats and the
    tracked downbeats, which keep the old beat of the bar for two bars after bar 9."""
    lines = [*range(0, 33, 4), *range(32 + count, 80, 4)]
    tracked = [*range(0, 41, 4), *range(32 + count + 12, 80, 4)]
    beats = chord_per_bar(work, lines, 81)
    return beats, beats[tracked]


def chord_per_bar(work, lines, count):
    """chords.npy for beats each 0.5 s where the chord changes on each bar line (beat indexes); returns the beats."""
    beats = 0.5 + 0.5 * np.arange(count)
    fps = a2p.CHORD_SR / a2p.CHORD_HOP
    frames = np.zeros((int(beats[-1] * fps) + 2, 170))
    for k in range(len(frames)):
        bar = np.searchsorted(lines, a2p.beat_at(beats, k / fps), side='right') - 1
        frames[k, 7 * 14 * (bar % 2) + 1] = 1
    np.save(work / 'chords.npy', frames)
    return beats


class OddBarsTest(unittest.TestCase):
    def test_odd_bars_finds_the_bar_where_the_downbeats_move(self):
        for count in (2, 3, 5):
            with self.subTest(count=count), tempfile.TemporaryDirectory() as folder:
                beats, downbeats = song_with_odd_bar(Path(folder), count)
                self.assertEqual(a2p.odd_bars(Path(folder), beats, downbeats, 4, 0), {9: count})

    def test_odd_bars_finds_two_odd_bars_far_apart(self):
        lines = [*range(0, 33, 4), *range(35, 72, 4), *range(73, 130, 4)]
        with tempfile.TemporaryDirectory() as folder:
            beats = chord_per_bar(Path(folder), lines, 130)
            self.assertEqual(a2p.odd_bars(Path(folder), beats, beats[lines], 4, 0), {9: 3, 19: 2})

    def test_odd_bars_ignore_one_stray_downbeat(self):
        beats = 0.5 + 0.5 * np.arange(81)
        downbeats = beats[[*range(0, 40, 4), 42, *range(44, 80, 4)]]
        with tempfile.TemporaryDirectory() as folder:
            self.assertEqual(a2p.odd_bars(Path(folder), beats, downbeats, 4, 0), {})


class FuseBeatsTest(unittest.TestCase):
    def test_majority_vote_drops_one_trackers_double_time(self):
        slow = [1.0 + i for i in range(16)]
        fast = [1.0 + 0.5 * i for i in range(31)]
        bt = dict(beats=slow, downbeats=slow[::4])
        ss = dict(beats=[t + 0.01 for t in slow], downbeats=[t + 0.01 for t in slow[::4]])
        md = dict(beats=fast, downbeats=fast[::8])
        fused = a2p.fuse_beats([bt, ss, md])
        self.assertEqual(len(fused['beats']), len(slow))
        self.assertLess(np.max(np.abs(np.array(fused['beats']) - np.array(slow))), 0.015)
        self.assertEqual(len(fused['downbeats']), 4)

    def test_two_agreeing_trackers_fuse_near_midpoint(self):
        a = [1.0 + 0.5 * i for i in range(10)]
        b = [t + 0.03 for t in a]
        c = [t + 0.25 for t in a]
        fused = a2p.fuse_beats([dict(beats=a, downbeats=a[::4]), dict(beats=b, downbeats=b[::4]), dict(beats=c, downbeats=c[::4])])
        self.assertEqual(len(fused['beats']), len(a))
        self.assertLess(np.max(np.abs(np.array(fused['beats']) - (np.array(a) + 0.015))), 0.005)

    def test_tracked_beats_requires_all_three_and_fuse_falls_back_on_split(self):
        a = [1.0 + 0.6 * i for i in range(8)]
        b = [t + 0.20 for t in a]
        c = [t + 0.40 for t in a]
        bt = dict(beats=a, downbeats=a[::4])
        self.assertEqual(a2p.fuse_beats([bt, dict(beats=b, downbeats=b[::4]), dict(beats=c, downbeats=c[::4])]), bt)
        with tempfile.TemporaryDirectory() as folder:
            w = Path(folder)
            a2p.write_json(w / 'beats.json', bt)
            a2p.write_json(w / 'beats_md.json', dict(beats=b, downbeats=b[::4]))
            # Without sheet.json, never runs 2-way fusion
            self.assertEqual(a2p.tracked_beats(w), bt)
            a2p.write_json(w / 'sheet.json', dict(beats=a, downbeats=a[::4]))
            self.assertEqual(len(a2p.tracked_beats(w)['beats']), len(a))


if __name__ == '__main__':
    unittest.main()
