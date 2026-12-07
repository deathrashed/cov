# covit

A Rust artwork CLI. `pick` uses the [official COV website](https://covers.musichoarders.xyz/) for interactive selection. `query` and `auto` work independently of COV, using provider APIs or a permitted album page. No Python runtime or original `covit` binary is required.

Build from this directory with `cargo build --release --locked`. The executable is `target/release/covit`. To try it with the macOS `cov` toolkit, point the toolkit's `covit_path` at the absolute path to that executable. No global installation or replacement is necessary.

```sh
# Current cov launcher flags are accepted; `pick` is the default mode.
./target/release/covit pick --input '/music/Artist/Album/01.flac' --primary-output cover

# Metadata only: show candidates and the reason each qualifies or is skipped.
./target/release/covit query --artist 'Portishead' --album 'Dummy' --sources itunes,deezer

# Unattended: decode the actual file and check its shorter side before saving.
./target/release/covit auto --artist 'Portishead' --album 'Dummy' --resolution 1200 --output cover

# Preview missing album covers recursively without contacting providers. Omit --dry-run to fill them.
./target/release/covit '/music/Downloads/Deemix' --dry-run

# Explicitly consider close and alternate-edition matches; download and validate, do not save.
./target/release/covit auto --best-effort --artist 'Portishead' --album 'Dummy' --dry-run
```

**Folder mode.** Pass an album, artist, or library directory directly (or `covit auto --input DIR`). It processes each album once, using the first audio path in filename order. `CD1`, `Disc 02`, and `Disk 2` below the supplied folder share their parent album's output. The command skips albums with a `cover`, `front`, or `folder` JPG/JPEG/PNG/WebP at the album root, ignoring case. Embedded art alone is not a sidecar. Hidden entries and symlinked tracks/directories inside the tree are not followed. Actual runs save `cover.<format>` without overwriting. `--dry-run` only scans; `--sources`, `--resolution`, and `--best-effort` apply to fetching. JSON reports counts and per-missing-album results; a per-album error does not stop later albums and makes the final exit code nonzero.

**Choosing a match.** Strict mode keeps edition wording and rejects ambiguous matches. Results are limited to evidence returned by the sources: an exact online listing is not proof that it is the physical pressing in your hands. Inspect the JSON `reason` and release metadata if that distinction matters. `--best-effort` changes matching, not the minimum resolution, overwrite policy, or permissions. `query` never downloads the image. `auto` without `--output` validates the selected image and returns JSON; no album files change. `status: skipped` is a completed search, not a successful save.

With a tagged `--input`, strict mode requires a candidate to agree with at least one available barcode or MusicBrainz release ID, with no known conflict. A provider-local numeric ID is not a MusicBrainz release ID. `--best-effort` can use unverified or conflicting alternatives after verified matches; inspect `input_identity` in the JSON. Inputs without these tags retain the name-and-edition rules above.

**Local actions.** Paths are chosen by the caller, never by a website. A basename such as `cover` acquires the decoded format's extension. A supplied extension must match. Relative paths resolve beside `--input`, or in the current directory without it. Auto saves do not overwrite by default; interactive picks use numbered alternatives. `--overwrite` explicitly permits replacement. `--secondary-output` selects a different destination for shift-click. A trusted local `--primary-command` or `--secondary-command` can pass `@covit_path@` to the toolkit's embedder after a successful save. Arguments are split before substitution; shell pipelines and redirections are not executed. No hook runs during a dry run.

**Album-page integrations.** Use only on pages you are permitted to automate. Set `COVIT_PAGE_HOSTS` to the permitted HTTPS hosts and pass `--page URL` to `query` or `auto`. Add `--browser` for JavaScript-rendered metadata. The renderer needs an installed Chromium-family browser (`COVIT_BROWSER` can name its executable). For example, on a site you operate:

```sh
COVIT_PAGE_HOSTS=music.example.org ./target/release/covit query --page https://music.example.org/releases/demo \
  --artist 'Example Artist' --album 'Demo' --browser
```

This is a metadata extractor, not a general-purpose logged-in browser. A client-rendered site that cannot expose album metadata under the renderer's restrictions can return no verified match. The site must permit automated access; COV itself is not an unattended page source. For COV, keep the official picker visible. `pick --no-open` prints the session URL on stderr for a browser of your choice and waits for the callback. Keep the picker and listener on the same machine; allow localhost access in the browser only if you intend that connection.

Page hosts and artwork hosts are separate: list any authorized artwork CDN in `COVIT_IMAGE_HOSTS`. The renderer starts a fresh Chromium profile and blocks live browser requests. Linux also requires `bwrap`. Only the album HTML and permitted same-host classic scripts are fetched before rendering; the renderer cannot use a logged-in browser or load live API data. The direct providers are `itunes`, `deezer`, `coverartarchive`, `discogs` (`DISCOGS_API_TOKEN`), and `lastfm` (`LASTFM_API_KEY`).

Run offline checks with `cargo test --locked`. For a repeatable real-site check, run `cargo test --test live_pick -- --ignored --nocapture` and click one cover; this test receives the selection but does not save it.
