# Setup for `audio-to-pno`

## Python environment and models

`pno a2p` sets itself up on its first run, and again after a `pno` update that changes setup. It creates a venv in `~/.cache/audio-to-pno/venv` using `python` from `PATH` (or `PNO_PYTHON`; tested with Python 3.10).

- **GPU / CUDA:** If `nvidia-smi` is on `PATH` and the driver supports CUDA 13.0 (or 12.6 on cards older than RTX 50), it installs CUDA PyTorch and `prepare` runs on the GPU; otherwise it installs the CPU build.
- **Disk usage:** Venv takes ~1.3 GB (~3.8 GB with CUDA); initial `prepare` downloads ~4.7 GB of model weights.
- **Licenses:** `md_beat_this` (`step beats`) and SheetSage2-Refined (`step sheet`) weights are CC BY-NC 4.0 (non-commercial use only).

## MuScriptor (`step ms`, optional)

MuScriptor large transcribes multi-instrument recordings (code MIT; weights CC BY-NC 4.0: non-commercial use only, and you must have rights to the music). It requires an NVIDIA GPU with 12 GB VRAM and a Hugging Face login:

1. Accept the license at https://huggingface.co/MuScriptor/muscriptor-large (granted immediately).
2. Run `~/.cache/audio-to-pno/venv/Scripts/hf auth login` (`bin/hf` on Linux/macOS) once, or set `HF_TOKEN`.
3. The first `prepare` downloads ~5.5 GB of weights. Without login or GPU, `prepare` continues without `step ms`.

## Required programs

Install `ffmpeg`, `pno`, MuseScore (for PDF, `render`, `compare`), and `sfizz` (for video export). If `sfizz_render` is not on `PATH`, set `PNO_SFIZZ` to its path.

## Upgrading older work folders

If you open a work folder created before a newer `a2p` feature, run the missing step once:
- Missing per-instrument stem notes: `$A2P step parts`
- Missing `drums.json`: `$A2P step drumparts`
- Missing `dt.json` (no `?` marks in `roll`): `$A2P step dt`
- Missing `sheet.json` (section keys / sheet melody): `$A2P step sheet`, then re-run `$A2P grid` with the same `--constant` / `--set` flags.
