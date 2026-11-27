import importlib.util
from pathlib import Path

_spec = importlib.util.spec_from_file_location('a2p', Path(__file__).resolve().parent.parent / 'scripts' / 'a2p.py')
a2p = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(a2p)


def grid(beats=40, per_bar=4, bars=None, quarters=1):
    """A grid with a beat each 0.5 s from 1 s."""
    return a2p.Grid(dict(beats_per_bar=per_bar, quarters_per_beat=quarters, bars=bars or {}, beats=[1 + 0.5 * k for k in range(beats)]))
