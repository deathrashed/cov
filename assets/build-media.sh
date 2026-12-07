#!/usr/bin/env bash
set -euo pipefail

root=$(cd "$(dirname "$0")/.." && pwd)
cd "$root"
cargo build --release --locked
python3 assets/readme/build-embedding-proof.py

capture=$(mktemp -d "${TMPDIR:-/tmp}/cov-media-cache.XXXXXX")
trap '/bin/rm -rf "$capture"' EXIT
export PATH="$root/target/release:$PATH"
unset NO_COLOR MUSIC_DIR
out="$root/assets/readme"

cd "$capture"
touch demo.toml
for album in 'Atlas/Low Tide' 'Atlas/Night Drive' 'Signal/After Hours' 'Signal/Night Radio'; do
    mkdir -p "Library/$album"
    cp "$root/tests/fixtures/fixture.flac" "Library/$album/01.flac"
done
cp "$root/tests/fixtures/artwork.jpg" 'Library/Atlas/Low Tide/cover.jpg'
cov --config demo.toml embed 'Library/Atlas/Low Tide/cover.jpg' 'Library/Signal/After Hours' > fixture.log

vhs "$out/picker.tape"
ffmpeg -hide_banner -loglevel error -i picker.mp4 -vf fps=12 \
    -c:v libwebp_anim -lossless 1 -compression_level 6 -loop 0 picker.webp
rsvg-convert "$out/picker-annotations.svg" -o picker-annotations.png
magick picker-filtered.png -background '#101319' -gravity south -extent 1740x774 \
    picker-annotations.png -compose over -composite -define webp:lossless=true picker-annotated.webp
cp picker.webp picker.png picker-annotated.webp settings.png "$out/"
