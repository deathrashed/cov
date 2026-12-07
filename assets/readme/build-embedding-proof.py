#!/usr/bin/env python3
"""Render the README comparison from two ffprobe runs on one copied FLAC."""
import html
import json
from pathlib import Path
import shutil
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
    return before, after[0]


def main():
    before, picture = capture()
    dimensions = f'{picture["width"]} × {picture["height"]}'
    kind = html.escape(picture["tags"]["comment"])
    description = f"ffprobe found {len(before)} attached pictures before cov embed and one {dimensions} {kind} picture afterward."
    svg = f'''<svg xmlns="http://www.w3.org/2000/svg" width="820" height="216" viewBox="0 0 820 216" role="img" aria-labelledby="title desc">
  <title id="title">Embedded artwork before and after</title>
  <desc id="desc">{description}</desc>
  <rect x="1" y="1" width="818" height="214" rx="16" fill="#101319" stroke="#334155" stroke-width="2"/>
  <rect x="416" y="22" width="382" height="172" rx="11" fill="#17232e" stroke="#356378" stroke-width="2"/>
  <path d="M377 109h30m-8-8 8 8-8 8" fill="none" stroke="#5bd8f5" stroke-width="2.5" stroke-linecap="round" stroke-linejoin="round"/>
  <g font-family="system-ui, sans-serif">
    <g fill="#a8c2d0" font-size="23" font-weight="650">
      <text x="36" y="56">Before</text>
      <text x="444" y="56">After</text>
    </g>
    <g fill="#e8eaf0" font-size="34" font-weight="700">
      <text x="36" y="111">No embedded cover</text>
      <text x="444" y="111">{kind}</text>
    </g>
    <g fill="#b2c2cf" font-size="21">
      <text x="36" y="156">Attached pictures · {len(before)}</text>
      <text x="444" y="156">Attached pictures · 1</text>
      <text x="444" y="180">Image size · {dimensions}</text>
    </g>
  </g>
</svg>
'''
    (MEDIA / "embedding-proof.svg").write_text(svg, encoding="utf-8")
    print(description)


if __name__ == "__main__":
    main()
