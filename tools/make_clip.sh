#!/bin/sh
# Films the staged scenes of crates/client/src/clip.rs and cuts them together as
# docs/images/gameplay.webp for the README. Needs ffmpeg, and Python with Pillow.
# Usage: tools/make_clip.sh <empty folder for the frames, about 2 GB>
set -eu
frames=$1
cd "$(dirname "$0")/.."
cargo run --release -p qf-client -- --clip "$frames"
cat "$frames"/*.rgba | ffmpeg -loglevel error -y -f rawvideo -pixel_format rgba \
    -video_size 1280x720 -framerate 30 -i - -c:v libx264 -crf 16 -pix_fmt yuv420p \
    "$frames/gameplay.mp4"
python3 tools/make_clip.py "$frames" docs/images/gameplay.webp
