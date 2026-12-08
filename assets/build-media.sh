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

# Capture the filtered view at a narrower terminal width so the crop keeps native type size.
sed -n '/^Ctrl+o/q
    s/^Output picker\.mp4$/Output picker-detail.mp4/
    s/^Set Width 1740$/Set Width 1288/
    /^Screenshot picker\.png$/d
    p' "$out/picker.tape" > picker-detail.tape
printf 'Hide\nCtrl+c\n' >> picker-detail.tape
vhs picker-detail.tape

rsvg-convert "$out/picker-annotations.svg" -o picker-annotations.png
magick -size 1740x514 xc:none \
    \( picker-filtered.png -crop 1200x291+44+34 +repage \) -geometry +40+182 -composite \
    picker-annotations.png -geometry +0+0 -composite -define webp:lossless=true picker-annotated.webp
cp picker.webp picker.png picker-annotated.webp settings.png "$out/"
