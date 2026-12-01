"""Create the analysis environment outside the skill folder, and download the models."""
import hashlib, re, shutil, subprocess, sys, urllib.request, venv
from pathlib import Path

CACHE = Path.home() / '.cache' / 'audio-to-pno'
ENV = CACHE / 'venv'
PYTHON = ENV / ('Scripts/python.exe' if sys.platform == 'win32' else 'bin/python')
# the CUDA builds of the pinned torch: (the driver CUDA version it needs, the newest card it has code for); cu126 has none for sm_100 and sm_120
CUDA_BUILDS = {'cu130': ((13, 0), None), 'cu126': ((12, 6), (9, 0))}
MODELS = {      # file: (URL, SHA-256)
    # piano_transcription_inference fetches this file with `wget`, which Windows does not have
    Path.home() / 'piano_transcription_inference_data' / 'note_F1=0.9677_pedal_F1=0.9186.pth':
        ('https://zenodo.org/record/4034264/files/CRNN_note_F1%3D0.9677_pedal_F1%3D0.9186.pth?download=1',
         'c3fa9730725bf4a762f1c14bc80cd5986eacda01b026f5a4a2525cd607876141'),
    # beat_this puts it in the torch hub cache if a2p.py does not give it this file
    CACHE / 'beat_this-final0.ckpt': ('https://cloud.cp.jku.at/public.php/dav/files/7ik4RrBKTS273gp/final0.ckpt',
                                      '8c328b45f59d8dd3dff219253ff6a8d6482be57d0133a29140e2febbf8eb8331'),
    # md_beat_this run1 ensemble (CC BY-NC 4.0) for 3-way beat consensus with beat_this and SheetSage2
    CACHE / 'md_beat_this-run1.ckpt': ('https://github.com/fosfrancesco/md_beat_this/releases/download/v1.0/run1.ckpt',
                                       '970d40b0b1f834029684c9c19609fa405d1dbb1daabf973d3c4d894776dfd3f0'),
    # the chord model of `roll` (BTC, MIT license), at a fixed commit
    CACHE / 'btc_model_large_voca.pt': ('https://raw.githubusercontent.com/jayg996/BTC-ISMIR19/2682317be668032e6e4b269ded36adaa2ad57df0/test/btc_model_large_voca.pt',
                                        '1673d23f8f9a55ae7f9e8b80a51da616debb22675b8d8b67ea6ce0ef37b0ab51'),
    # ChordFormer 5-fold ensemble (upstream ISMIR2019-LVCR MIT; no repo-level LICENSE) at commit 3da11c07
    CACHE / 'chordformer-s0.sdict': ('https://raw.githubusercontent.com/mwaseemrandhawa/ChordFormer/3da11c078c802b3f5a2ff0f6f8ec184a41537844/cache_data/chordformer_head16(1.0%2C1.0)_s0.best.sdict',
                                     '2c496ad69036bd58e59a78ec1f42f60c23840c20553f08c8dd8f93b0711f5c57'),
    CACHE / 'chordformer-s1.sdict': ('https://raw.githubusercontent.com/mwaseemrandhawa/ChordFormer/3da11c078c802b3f5a2ff0f6f8ec184a41537844/cache_data/chordformer_head16(1.0%2C1.0)_s1.best.sdict',
                                     'c6072f4237bc64472bb0efc5e6ced5a8e76b15fd5a171d6b250fe88029d6647d'),
    CACHE / 'chordformer-s2.sdict': ('https://raw.githubusercontent.com/mwaseemrandhawa/ChordFormer/3da11c078c802b3f5a2ff0f6f8ec184a41537844/cache_data/chordformer_head16(1.0%2C1.0)_s2.best.sdict',
                                     '239a96e76da24c0d654739d2657e1f8341dd649cb052ce90437b4b22a8ff6e51'),
    CACHE / 'chordformer-s3.sdict': ('https://raw.githubusercontent.com/mwaseemrandhawa/ChordFormer/3da11c078c802b3f5a2ff0f6f8ec184a41537844/cache_data/chordformer_head16(1.0%2C1.0)_s3.best.sdict',
                                     '0e04b933293ad7cb6895c91a63aa6940832adb46a1b895e77afd3d837a24af1b'),
    CACHE / 'chordformer-s4.sdict': ('https://raw.githubusercontent.com/mwaseemrandhawa/ChordFormer/3da11c078c802b3f5a2ff0f6f8ec184a41537844/cache_data/chordformer_head16(1.0%2C1.0)_s4.best.sdict',
                                     'e46e18ff3f2b3f8bef8446b744f4b544d4e6d98cf937ae2b98d42bb22b3da906'),
}


def sha256(path):
    digest = hashlib.sha256()
    with open(path, 'rb') as f:
        for block in iter(lambda: f.read(1 << 20), b''):
            digest.update(block)
    return digest.hexdigest()


def torch_build(smi, cards):
    """The first CUDA build that runs with the driver of the nvidia-smi output `smi` and the compute capabilities `cards`, else 'cpu'."""
    m = re.search(r'CUDA (?:UMD )?Version: *(\d+)\.(\d+)', smi)
    driver = (int(m[1]), int(m[2])) if m else (0, 0)
    newest = max((tuple(map(int, c.split('.'))) for c in re.findall(r'\d+\.\d+', cards)), default=(99, 0))
    for build, (needs, last_card) in CUDA_BUILDS.items():
        has_code = last_card is None or newest <= last_card
        if driver >= needs and has_code:
            return build
    print(f'the NVIDIA driver supports CUDA {f"{m[1]}.{m[2]}" if m else "(unknown)"}, and the pinned torch has no CUDA build for it and this card '
          f'({", ".join(CUDA_BUILDS)}), so the CPU build is installed and the models run on the CPU')
    return 'cpu'


if not PYTHON.exists():
    venv.create(ENV, with_pip=True)
# the pip of Python 3.10 cannot build `sox`, which transkun installs
subprocess.run([str(PYTHON), '-m', 'pip', 'install', '-q', '--upgrade', 'pip'], check=True)
requirements = Path(__file__).resolve().parent.parent / 'requirements.txt'
if shutil.which('nvidia-smi'):
    # the CUDA build of the pinned torch, or its CPU build for an older driver: with CUDA the models run on the GPU (a2p.device); it satisfies the pin of requirements.txt
    torch = next(line.strip() for line in requirements.read_text().splitlines() if line.startswith('torch=='))
    smi = lambda *options: subprocess.run(['nvidia-smi', *options], capture_output=True, text=True).stdout
    build = torch_build(smi(), smi('--query-gpu=compute_cap', '--format=csv,noheader'))
    subprocess.run([str(PYTHON), '-m', 'pip', 'install', '-q', f'{torch}+{build}', '--index-url', f'https://download.pytorch.org/whl/{build}'], check=True)
subprocess.run([str(PYTHON), '-m', 'pip', 'install', '-q', '-r', str(requirements)], check=True)
for target, (url, digest) in MODELS.items():
    if not target.exists():
        target.parent.mkdir(parents=True, exist_ok=True)
        part = target.with_suffix('.part')
        urllib.request.urlretrieve(url, part)
        if sha256(part) != digest:
            part.unlink()
            sys.exit(f'{url} gave a file whose SHA-256 is not {digest}; it is deleted. Run setup_env.py again later')
        part.rename(target)
