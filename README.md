<div align="center">

<p align="center"><img src="assets/readme/hero.svg" width="900" alt="COV, album artwork for macOS, illustrated with a cover file and FLAC track"></p>

<p align="center">
  <a href="#quick-start"><picture><source media="(prefers-color-scheme: dark)" srcset="https://shieldcn.dev/badge/macOS.svg?variant=outline&amp;theme=cyan&amp;logo=apple&amp;logoColor=5bd8f5&amp;size=sm&amp;mode=dark"><img src="https://shieldcn.dev/badge/macOS.svg?variant=outline&amp;theme=cyan&amp;logo=apple&amp;logoColor=007e9d&amp;size=sm&amp;mode=light" alt="macOS toolkit"></picture></a>
  <a href="Cargo.toml"><picture><source media="(prefers-color-scheme: dark)" srcset="https://shieldcn.dev/badge/Rust%202024.svg?variant=outline&amp;theme=cyan&amp;logo=rust&amp;logoColor=5bd8f5&amp;size=sm&amp;mode=dark"><img src="https://shieldcn.dev/badge/Rust%202024.svg?variant=outline&amp;theme=cyan&amp;logo=rust&amp;logoColor=007e9d&amp;size=sm&amp;mode=light" alt="Rust 2024 edition"></picture></a>
  <a href="https://covers.musichoarders.xyz/"><picture><source media="(prefers-color-scheme: dark)" srcset="https://shieldcn.dev/badge/Music%20Hoarders%20COV.svg?variant=outline&amp;theme=cyan&amp;logo=lu%3AImage&amp;logoColor=5bd8f5&amp;size=sm&amp;mode=dark"><img src="https://shieldcn.dev/badge/Music%20Hoarders%20COV.svg?variant=outline&amp;theme=cyan&amp;logo=lu%3AImage&amp;logoColor=007e9d&amp;size=sm&amp;mode=light" alt="Music Hoarders COV picker"></picture></a>
  <a href="#license"><picture><source media="(prefers-color-scheme: dark)" srcset="https://shieldcn.dev/badge/MIT%20License.svg?variant=outline&amp;theme=cyan&amp;logo=lu%3AScale&amp;logoColor=5bd8f5&amp;size=sm&amp;mode=dark"><img src="https://shieldcn.dev/badge/MIT%20License.svg?variant=outline&amp;theme=cyan&amp;logo=lu%3AScale&amp;logoColor=007e9d&amp;size=sm&amp;mode=light" alt="MIT license"></picture></a>
</p>

<p align="center"><strong>Find, save, and embed album artwork from your terminal, Finder, or Swinsian.</strong></p>
<p align="center">Rust toolkit in active development · Standalone provider matching is experimental</p>
<p align="center">
  <a href="#quick-start">Quick Start</a> | <a href="#album-picker">Album Picker</a> | <a href="#workflows">Workflows</a> |
  <a href="#standalone-fetching">Standalone Fetching</a> | <a href="#integrations">Integrations</a> |
  <a href="#configuration">Configuration</a> | <a href="#license">License</a>
</p>

</div>

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark) and (prefers-reduced-motion: no-preference)" srcset="assets/readme/picker.webp">
    <source media="(prefers-color-scheme: light) and (prefers-reduced-motion: no-preference)" srcset="assets/readme/picker.webp">
    <img src="assets/readme/picker.png" width="870" alt="Cov terminal picker showing four fixture albums and the selected album’s cover status">
  </picture>
</p>
<p align="center"><sub>In the demo, <code>cov tui</code> filters a four-album fixture library for missing artwork. <a href="assets/readme/picker.png">Full-size still</a> · <a href="#album-picker">Picker controls</a></sub></p>

---

<a name="quick-start"></a>

## <img src="https://api.iconify.design/lucide/rocket.svg?color=%23008aa9" height="24" align="absmiddle" alt=""> Quick Start

Build on macOS with Rust and Cargo 1.90 or later and the Xcode Command Line Tools. The checkout includes a small audio fixture for a read-only first run.

```sh
git clone https://github.com/deathrashed/cov.git
cd cov
./install.sh
export PATH="$HOME/.local/bin:$PATH"
cov scan missing-sidecar tests/fixtures
```

The scan prints `tests/fixtures` because that folder has audio and no `cover.*` sidecar. The installer links `cov` and its `cov-*` wrappers into `~/.local/bin`. To try the toolkit directly from the checkout, run `cargo run --locked -- scan missing-sidecar tests/fixtures`.

> [!NOTE]
> Browser selection needs an installed picker and a default browser. Use the official `covit` from the [Music Hoarders COV website](https://covers.musichoarders.xyz/) or build the [standalone Rust picker](#standalone-fetching). Run `cov doctor` to see the configured executable path.

<a name="album-picker"></a>

## <img src="https://api.iconify.design/lucide/layout-list.svg?color=%23008aa9" height="24" align="absmiddle" alt=""> Album Picker

Point the terminal picker at a music folder. Type part of an artist or album name to search, then check the selected folder’s track count and artwork status in the preview.

```sh
cov tui --library "/path/to/music"
```

<p align="center"><a href="assets/readme/picker-annotated.webp"><img src="assets/readme/picker-annotated.webp" width="870" alt="Cov searches for Atlas. The Needs Cover filter leaves Night Drive in the results, and its preview reports no artwork."></a></p>

Type a search, then press <kbd>Ctrl</kbd>+<kbd>F</kbd> to cycle to **Needs Cover**. The preview shows the artwork status of the selected album.

| Key | Action |
| --- | --- |
| <kbd>↑</kbd> / <kbd>↓</kbd> | Move through the results |
| <kbd>Enter</kbd> | Open COV and use the configured save or embed action |
| <kbd>Ctrl</kbd>+<kbd>S</kbd> / <kbd>Ctrl</kbd>+<kbd>E</kbd> | Save a cover / save and embed it |
| <kbd>Ctrl</kbd>+<kbd>F</kbd> | Cycle through all albums, missing artwork, and artwork that needs embedding |
| <kbd>Ctrl</kbd>+<kbd>R</kbd> / <kbd>Ctrl</kbd>+<kbd>O</kbd> | Refresh the library index / open Settings |
| <kbd>?</kbd> / <kbd>Esc</kbd> | Show help / clear search or exit |

The picker loads a saved index for the current library when available. Artwork checks run in the background.

<details>
<summary><img src="https://api.iconify.design/lucide/settings.svg?color=%23008aa9" height="14" align="absmiddle" alt=""> <strong>Picker Settings</strong></summary>

<p align="center"><a href="assets/readme/settings.png"><img src="assets/readme/settings.png" width="870" alt="Cov settings for library folder, Enter action, cover filename, resolution, and providers"></a></p>

In Settings, <kbd>Enter</kbd> saves changes and <kbd>Esc</kbd> discards them.

</details>

<details>
<summary><img src="https://api.iconify.design/lucide/search.svg?color=%23008aa9" height="14" align="absmiddle" alt=""> <strong>fzf Picker</strong></summary>

`cov-fzf` uses the actual folder tree for quick navigation. It requires `fd` and `fzf` and skips artwork checks.

```sh
cov-fzf --library "/path/to/music" "slayer"
```

Root selection uses `--library`, then `COV_LIBRARY_ROOT` or `MUSIC_DIR`, with configured `library_root` as the fallback for an invalid or unset root. Set `COV_FZF_PREVIEW_MODE` to `top` (default), `right`, or `off`. `COV_BIN` selects the toolkit binary.

| Key | Action |
| --- | --- |
| <kbd>Enter</kbd> / <kbd>Ctrl</kbd>+<kbd>O</kbd> | Open the folder in Finder |
| <kbd>Ctrl</kbd>+<kbd>R</kbd> / <kbd>Ctrl</kbd>+<kbd>Y</kbd> | Reveal the folder / copy its path |
| <kbd>Ctrl</kbd>+<kbd>G</kbd> / <kbd>Ctrl</kbd>+<kbd>E</kbd> | Open COV / open COV and embed the selection |

</details>

<a name="workflows"></a>

## <img src="https://api.iconify.design/lucide/workflow.svg?color=%23008aa9" height="24" align="absmiddle" alt=""> Workflows

`cov open` uses a track or album folder to open the Music Hoarders COV picker at <https://covers.musichoarders.xyz/>. Choose a cover in the browser to save it beside the album. Use `--embed` to write the selection into the tracks as well.

`covit-rs FOLDER` checks for missing sidecars and fetches candidate covers from providers. Its folder `--dry-run` ends after the local scan.

<p align="center"><img src="assets/readme/artwork-flow.svg" width="820" alt="Interactive cov open waits for a browser choice, saves a cover and can embed it. Standalone covit-rs scans for missing covers and fetches provider matches. Folder dry-run stops after scanning."></p>

| I Want To | Run | Result |
| --- | --- | --- |
| Save a cover beside an album | `cov open "/music/Artist/Album"` | Choose the image in the browser |
| Save and embed my selection | `cov open --embed "/music/Artist/Album"` | Save the image, then embed it in supported tracks in that folder |
| Preview embedding a file I already have | `cov embed cover.jpg "/music/Artist/Album" --dry-run` | List the tracks the embedder would target |
| List folders without cover files | `cov scan missing-sidecar "/music"` | Print album folders, one path per line |
| List tracks without embedded artwork | `cov scan missing-embedded "/music"` | Print tracks, one path per line |
| Fill missing sidecars from providers | `covit-rs "/music"` | Fetch and save missing covers with strict matching by default |

> [!WARNING]
> `cov open` can replace an existing cover file. `cov open --embed` and `cov embed` also write audio tags. Try `--dry-run` with `cov embed` and verify the write on copied tracks first.

The maintenance scans traverse the library directly and work without a picker. `missing-sidecar` looks for `cover.jpg`, `cover.jpeg`, or `cover.png` beside audio. `missing-embedded` looks for a front or `Other` picture in each track’s tags. If you omit the root, both use the configured library.

<a name="standalone-fetching"></a>

## <img src="https://api.iconify.design/lucide/download.svg?color=%23008aa9" height="24" align="absmiddle" alt=""> Standalone Fetching

The [`covit` crate](covit/README.md) serves as a browser picker and also offers direct provider search. Install it under a separate name alongside the official executable.

```sh
cargo build --manifest-path covit/Cargo.toml --release --locked
mkdir -p "$HOME/.local/bin"
install -m 755 covit/target/release/covit "$HOME/.local/bin/covit-rs"

covit-rs "/path/to/music" --dry-run
covit-rs "/path/to/music"
```

Folder preview scans locally. A live run requests artwork for albums without a sidecar and saves one `cover.<format>` per match. It groups common numbered disc subfolders under the parent album and skips existing `cover`, `front`, or `folder` images in JPEG, PNG, or WebP. Add `--best-effort` to consider alternate editions. Folder mode skips existing covers in either matching mode.

| Entry Point | Purpose |
| --- | --- |
| `covit-rs pick` | Open a visible Music Hoarders COV session and wait for a selection |
| `covit-rs query` | Inspect candidate metadata and match reasons |
| `covit-rs auto` | Validate the selected image and optionally save it |
| `covit-rs FOLDER` | Recursively fill missing album sidecars |

To use `covit-rs` behind `cov open`, set `covit_path` to the absolute path from `command -v covit-rs`, then check `cov doctor`. Toolkit integrations still open the interactive picker. Provider options, identity checks, and permitted album-page workflows are documented in the [standalone guide](covit/README.md).

<a name="embedding--audio-support"></a>
<a name="embedding"></a>

## <img src="https://api.iconify.design/lucide/disc-3.svg?color=%23008aa9" height="24" align="absmiddle" alt=""> Embedding

Pass a local JPEG or PNG and an audio file or album directory. A file target updates that file. A directory target updates supported files immediately inside it. For disc subfolders, run once per disc or target individual tracks.

```sh
cov embed "/path/to/cover.jpg" "/path/to/album" --dry-run
```

### <img src="https://api.iconify.design/lucide/scan-search.svg?color=%23008aa9" height="20" align="absmiddle" alt=""> Before and After

On a copy of the checked-in FLAC fixture, `ffprobe` detected zero attached pictures before `cov embed` and one 256 × 256 front cover afterward. The [proof generator](assets/readme/build-embedding-proof.py) reads the thumbnail back from that attachment.

<p align="center"><img src="assets/readme/embedding-proof.svg" width="820" alt="The same FLAC fixture has zero attached pictures before embedding and one 256 by 256 front cover afterward"></p>

| Audio | Extensions | Artwork Storage |
| --- | --- | --- |
| MP3 | `.mp3` | ID3v2.3 `APIC` |
| FLAC | `.flac` | FLAC picture block |
| M4A / MP4 | `.m4a`, `.mp4` | MP4 `covr` |
| Ogg Vorbis / Opus | `.ogg`, `.opus` | `METADATA_BLOCK_PICTURE` |
| WAV / AIFF | `.wav`, `.aiff`, `.aif` | ID3 `APIC` |
| Monkey’s Audio / WavPack | `.ape`, `.wv` | APEv2 `Cover Art (Front)` |

The embedder updates the front picture and handles the MP4 `Other` picture convention. `--rescan-swinsian` requests a Swinsian rescan after embedding. A failed track can leave earlier tracks updated, so inspect the summary before a retry.

<a name="integrations"></a>

## <img src="https://api.iconify.design/lucide/plug.svg?color=%23008aa9" height="24" align="absmiddle" alt=""> Integrations

Use the `save` or `embed` action with commands that pick up a path from macOS. The default for these commands is `save`.

| Entry Point | Uses |
| --- | --- |
| `cov swinsian [save\|embed]` | Selected track in Swinsian, with the playing track as fallback |
| `cov finder [save\|embed]` | First selected file or folder in Finder |
| `cov choose [save\|embed]` | Native folder chooser |
| `cov clipboard [save\|embed]` | An existing file or folder path copied as text |
| `cov context [save\|embed]` | Frontmost Swinsian or Finder window, or a clipboard path from other apps |
| `cov ghostty` | A dedicated Ghostty window running the picker |

<details>
<summary><img src="https://api.iconify.design/lucide/mouse-pointer-2.svg?color=%23008aa9" height="14" align="absmiddle" alt=""> <strong>Finder and Swinsian Scripts</strong></summary>

Use the AppleScripts from Script Editor, launchers, or a keyboard shortcut.

| App | Save | Save and Embed |
| --- | --- | --- |
| Finder | [Finder Script](integrations/finder-cov.applescript) | [Finder Embed Script](integrations/finder-cov-embed.applescript) |
| Swinsian | [Swinsian Script](integrations/swinsian-cov.applescript) | [Swinsian Embed Script](integrations/swinsian-cov-embed.applescript) |

</details>

<details>
<summary><img src="https://api.iconify.design/lucide/keyboard.svg?color=%23008aa9" height="14" align="absmiddle" alt=""> <strong>Keyboard Maestro</strong></summary>

Import the [COV Toolkit macros](integrations/keyboard-maestro/COV%20Toolkit.kmmacros) or paste an integration script into an **Execute AppleScript** action. The scripts resolve `cov` from `~/.local/bin`. See the [integration recipes](docs/INTEGRATIONS.md) for setup.

</details>

<details>
<summary><img src="https://api.iconify.design/lucide/zap.svg?color=%23008aa9" height="14" align="absmiddle" alt=""> <strong>Raycast</strong></summary>

Run the toolkit with a separate executable path and argument list from your extension.

```ts
import { execFile } from "node:child_process";
import { homedir } from "node:os";
import { join } from "node:path";
import { promisify } from "node:util";

await promisify(execFile)(join(homedir(), ".local", "bin", "cov"), [
  "open", "--embed", trackPath,
]);
```

</details>

<a name="commands"></a>

## <img src="https://api.iconify.design/lucide/terminal.svg?color=%23008aa9" height="24" align="absmiddle" alt=""> Commands

| Command | Purpose |
| --- | --- |
| `cov open PATH [OUTPUT]` | Start the interactive browser picker |
| `cov embed ARTWORK TARGET` | Write local artwork to audio tags |
| `cov scan missing-sidecar [ROOT]` | Print directories missing a sidecar |
| `cov scan missing-embedded [ROOT]` | Print tracks missing a front picture |
| `cov tui` / `cov-fzf` | Search for an album in the terminal |
| `cov context`, `cov swinsian`, `cov finder`, `cov choose`, `cov clipboard` | Open COV from a macOS context |
| `cov ghostty` | Start the TUI in Ghostty |
| `cov doctor` | Report tools, library, and log paths |
| `cov log show` / `cov log follow` | Read or follow the picker log |

<details>
<summary><img src="https://api.iconify.design/lucide/list-filter.svg?color=%23008aa9" height="14" align="absmiddle" alt=""> <strong>Command Options</strong></summary>

| Scope | Options |
| --- | --- |
| Global | `--config FILE` selects a TOML file. `--debug` appends TUI diagnostics to `~/Library/Logs/cov-tui.log`. |
| `open` | `--embed` enables tag writes. `--covit` and `--log` override paths. `--foreground` runs the picker attached for debugging. |
| `open` query | `--artist`, `--album`, `--identifier`, `--country`, `--resolution`, and `--sources` pass filters to COV. |
| `embed` | `--dry-run` previews targets. `--rescan-swinsian` requests a rescan. |
| `tui` | `--library` overrides the root. `--no-cache` disables the index. `--cache-path` selects the file. `--rescan` refreshes on launch. |

Run `cov <command> --help` for argument syntax. The [integration table](#integrations) lists the macOS commands.

</details>

<a name="configuration"></a>

## <img src="https://api.iconify.design/lucide/sliders-horizontal.svg?color=%23008aa9" height="24" align="absmiddle" alt=""> Configuration

On macOS, the default config file is `~/Library/Application Support/xyz.musichoarders.cov/config.toml`. Use absolute paths in TOML. When no usable `library_root` is configured, Cov checks `MUSIC_DIR`.

```toml
library_root = "/path/to/music"
covit_path = "/absolute/path/to/covit-rs"
default_mode = "save"
output_basename = "cover"
theme = "default"
# log_path = "/absolute/path/to/cov-toolkit.log"
# default_resolution = 1500
# default_sources = "bandcamp,deezer"

[cache]
enabled = true
refresh = "manual"
# path = "/absolute/path/to/cov-library-index.json"
```

| Setting | Behavior |
| --- | --- |
| `library_root`, `covit_path` | Library for the picker and scans, and executable for browser selection. The picker executable defaults to `~/.local/bin/covit`. |
| `default_mode` | `save` or `embed` for Enter in the TUI |
| `output_basename` | Sidecar basename for `cov open` and the TUI, normally `cover` |
| `default_resolution`, `default_sources` | Optional resolution and comma-separated provider filters for COV |
| `theme`, `log_path` | TUI theme name or TOML file and picker log destination |
| `cache.enabled`, `cache.path` | Enable the per-library JSON index and optionally set its file path |
| `cache.refresh` | `manual` reuses the saved index until you refresh. `startup` shows the cache first and scans in the background. |

> [!TIP]
> Press <kbd>Ctrl</kbd>+<kbd>O</kbd> in the picker to change its library, Enter action, cover filename, resolution, or providers.

<a name="documentation--logs"></a>
<a name="troubleshooting"></a>

## <img src="https://api.iconify.design/lucide/life-buoy.svg?color=%23008aa9" height="24" align="absmiddle" alt=""> Troubleshooting

<details>
<summary><img src="https://api.iconify.design/lucide/circle-alert.svg?color=%23008aa9" height="14" align="absmiddle" alt=""> <strong>Picker Missing</strong></summary>

Check `cov doctor` for the path Cov expects. Install a picker there, set `covit_path`, or use `cov open PATH --covit /absolute/path/to/covit`. For browser-launch errors, run `cov open PATH --foreground` to see the picker output in the terminal.

</details>

<details>
<summary><img src="https://api.iconify.design/lucide/refresh-cw.svg?color=%23008aa9" height="14" align="absmiddle" alt=""> <strong>Missing Albums</strong></summary>

Check `library_root` or start with `cov tui --library "/path/to/music"`. Press <kbd>Ctrl</kbd>+<kbd>R</kbd> to refresh an older index. For a fresh scan without reading or writing a cache file, use `cov tui --no-cache`.

</details>

<details>
<summary><img src="https://api.iconify.design/lucide/file-text.svg?color=%23008aa9" height="14" align="absmiddle" alt=""> <strong>Picker Logs</strong></summary>

The background picker log defaults to `~/Library/Logs/cov-toolkit.log`. Use `cov log show` for the current log or `cov log follow` to tail it. For app permissions and integration checks, see the [troubleshooting guide](docs/TROUBLESHOOTING.md).

</details>

<a name="repository-structure"></a>
<a name="structure"></a>

## <img src="https://api.iconify.design/lucide/folder-tree.svg?color=%23008aa9" height="24" align="absmiddle" alt=""> Structure

```text
cov/
├── assets/        # Toolkit icon, README captures, and media builder
├── bin/           # Compatibility wrappers and the fzf picker
├── covit/         # Standalone Rust picker and provider CLI
├── docs/          # Setup, integrations, troubleshooting, and history
├── integrations/  # AppleScripts and Keyboard Maestro macros
├── src/           # Toolkit CLI, launcher, embedder, scans, and TUI
├── tests/         # Launch contracts, audio fixtures, and embedding checks
├── themes/        # Built-in terminal theme
└── install.sh     # Build and link the toolkit into ~/.local/bin
```

<a name="development"></a>

## <img src="https://api.iconify.design/lucide/wrench.svg?color=%23008aa9" height="24" align="absmiddle" alt=""> Development

```sh
cargo build --locked
cargo test --locked
cargo test --manifest-path covit/Cargo.toml --locked
```

Run `bash assets/build-media.sh` to reproduce the terminal captures and embedding panel. The rebuild uses Python 3, VHS, ttyd, JetBrains Mono, FFmpeg with `libwebp_anim`, FFprobe, librsvg, and ImageMagick. The [VHS tape](assets/readme/picker.tape) drives the real TUI against copies of the checked-in fixtures. The [annotation layer](assets/readme/picker-annotations.svg) adds labels to the filtered state.

The annotation uses Geist with a system fallback. The routing and embedding panels use system sans-serif and monospace. The [embedding layout](assets/readme/embedding-proof-layout.svg) gets its thumbnail and dimensions from the fixture run.

[Setup](docs/REPOSITORY_SETUP.md) · [Test Record](docs/TESTING.md) · [Implementation Notes](docs/IMPLEMENTATION_SUMMARY.md) · [Sources and Prior Art](docs/SOURCES_AND_PRIOR_ART.md) · [Changelog](CHANGELOG.md)

<p align="center"><a href="https://github.com/deathrashed/agents/skills/riley-readme-forge"><img src="assets/readme/made-with-beautify.svg" width="315" alt="README made with beautify-github-readme"></a></p>

<a name="license"></a>

## <img src="https://api.iconify.design/lucide/scale.svg?color=%23008aa9" height="24" align="absmiddle" alt=""> License

<div align="center">

[**𝗠𝗜𝗧 𝗟𝗜𝗖𝗘𝗡𝗦𝗘**](LICENSE)

<a href="LICENSE"><img src="https://raw.githubusercontent.com/deathrashed/gupload/refs/heads/main/uploads/files/licenses/mit/mit-license-badge.svg" alt="MIT License" width="180"></a>

**Copyright © 2026 COV Toolkit contributors**

</div>
