"""Turns the frames of tools/make_clip.sh into a moving picture that GitHub shows.

Usage: python3 make_clip.py <folder of frames> <out.webp>
"""

import sys
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

from PIL import Image

FILMED, SHOWN = (1280, 720), (800, 450)
# Every second frame of 30 a second.
SKIP, MILLISECONDS = 2, 67


def load(path):
    return Image.frombytes("RGBA", FILMED, path.read_bytes()).convert("RGB").resize(SHOWN, Image.LANCZOS)


frames = sorted(Path(sys.argv[1]).glob("*.rgba"))[::SKIP]
with ThreadPoolExecutor(6) as pool:
    first, *rest = pool.map(load, frames)
first.save(sys.argv[2], save_all=True, append_images=rest, duration=MILLISECONDS, loop=0, quality=62, method=4)
print(f"{len(frames)} frames, {Path(sys.argv[2]).stat().st_size / 1e6:.1f} MB")
