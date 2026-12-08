#!/usr/bin/env python3
"""Render the comparison from probes and artwork extracted from one copied FLAC."""
from base64 import b64encode
import html
import json
from pathlib import Path
import shutil
from string import Template
import subprocess
import tempfile


MEDIA = Path(__file__).resolve().parent
ROOT = MEDIA.parent.parent


def probe(track):
    result = subprocess.check_output(
        ["ffprobe", "-v", "error", "-show_streams", "-of", "json", track],
        text=True,
    )
    streams = json.loads(result)["streams"]
    return [stream for stream in streams if stream["disposition"]["attached_pic"]]


def capture():
    fixture = ROOT / "tests" / "fixtures"
    with tempfile.TemporaryDirectory(prefix="cov-embed-proof-") as scratch:
        track = Path(scratch) / "01.flac"
        config = Path(scratch) / "cov.toml"
        shutil.copyfile(fixture / "fixture.flac", track)
        config.touch()
        before = probe(track)
        subprocess.run(
            [
                ROOT / "target" / "release" / "cov",
                "--config", config,
                "embed", fixture / "artwork.jpg", track,
            ],
            check=True,
            capture_output=True,
        )
        after = probe(track)
        if before or len(after) != 1 or after[0].get("tags", {}).get("comment") != "Cover (front)":
            raise SystemExit("Expected zero attachments before embedding and one front cover after")
        thumbnail = subprocess.check_output(
            [
                "ffmpeg", "-v", "error", "-i", track, "-map", f'0:{after[0]["index"]}',
                "-frames:v", "1", "-vf", "scale=96:96", "-c:v", "png", "-f", "image2pipe", "-",
            ],
        )
    return before, after[0], b64encode(thumbnail).decode("ascii")


def main():
    before, picture, thumbnail = capture()
    dimensions = f'{picture["width"]} × {picture["height"]}'
    # The Ioskeley Mono outlines have a 60-unit advance. Start left of the right edge.
    dimension_glyphs = "".join(
        f'<use href="#io500-{ord(character):x}" x="{60 * (index - len(dimensions))}"/>'
        for index, character in enumerate(dimensions)
        if character != " "
    )
    kind = html.escape(picture["tags"]["comment"])
    description = f"ffprobe found {len(before)} attached pictures before cov embed and one {dimensions} {kind} picture afterward."
    layout = Template((MEDIA / "embedding-proof-layout.svg").read_text(encoding="utf-8"))
    svg = layout.substitute(
        description=description, dimensions=dimensions, dimension_glyphs=dimension_glyphs,
        thumbnail=thumbnail,
    )
    (MEDIA / "embedding-proof.svg").write_text(svg, encoding="utf-8")
    print(description)


if __name__ == "__main__":
    main()
