use crate::{Args, Mode};
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::fs;
use std::io::IsTerminal;
use std::path::{Path, PathBuf};

fn disc_dir(path: &Path) -> bool {
    let name = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    ["cd", "disc", "disk"].iter().any(|prefix| {
        name.strip_prefix(prefix).is_some_and(|tail| {
            let tail = tail.trim_start();
            tail.bytes().all(|c| c.is_ascii_digit()) && tail.bytes().any(|c| c != b'0')
        })
    })
}

fn cover(path: &Path) -> bool {
    let is = |s: Option<&std::ffi::OsStr>, names: &[&str]| {
        s.is_some_and(|s| names.iter().any(|n| s.eq_ignore_ascii_case(n)))
    };
    is(path.file_stem(), &["cover", "front", "folder"])
        && is(path.extension(), &["jpg", "jpeg", "png", "webp"])
}

#[derive(Default)]
struct Album {
    track: Option<PathBuf>,
    covered: bool,
}

fn scan(root: &Path) -> Result<BTreeMap<PathBuf, Album>> {
    let mut albums: BTreeMap<PathBuf, Album> = BTreeMap::new();
    let mut dirs = vec![root.to_path_buf()];
    while let Some(dir) = dirs.pop() {
        let album_dir = if dir != root && disc_dir(&dir) {
            dir.parent().unwrap_or(&dir)
        } else {
            &dir
        };
        let mut first = None;
        for entry in fs::read_dir(&dir).with_context(|| format!("scanning {}", dir.display()))? {
            let entry = entry?;
            if entry.file_name().as_encoded_bytes().starts_with(b".") {
                continue;
            }
            let kind = entry.file_type()?;
            let path = entry.path();
            if kind.is_dir() {
                dirs.push(path);
                continue;
            }
            if cover(&path) && (kind.is_file() || kind.is_symlink()) {
                albums.entry(dir.clone()).or_default().covered = true;
            } else if kind.is_file()
                && path.extension().is_some_and(|ext| {
                    [
                        "flac", "mp3", "m4a", "mp4", "ogg", "opus", "aif", "aiff", "wav", "dsf",
                        "ape", "wv", "tak",
                    ]
                    .iter()
                    .any(|x| ext.eq_ignore_ascii_case(x))
                })
                && first.as_ref().is_none_or(|p| &path < p)
            {
                first = Some(path);
            }
        }
        if let Some(track) = first {
            let selected = &mut albums.entry(album_dir.to_owned()).or_default().track;
            if selected.as_ref().is_none_or(|p| &track < p) {
                *selected = Some(track);
            }
        }
    }
    Ok(albums)
}

pub(super) fn run(root: &Path, mut args: Args) -> Result<Value> {
    let root = root
        .canonicalize()
        .with_context(|| format!("opening folder {}", root.display()))?;
    ensure!(root.is_dir(), "expected an album or library folder");
    ensure!(
        !args.overwrite
            && args
                .output
                .as_deref()
                .is_none_or(|p| p == Path::new("cover")),
        "folder mode saves missing covers at each album root; --overwrite and custom output paths are not supported"
    );
    ensure!(
        args.artist.is_none()
            && args.album.is_none()
            && args.page.is_none()
            && args.primary_command.is_none()
            && args.identifier.is_none()
            && args.country.is_none()
            && args.remote_agent.is_none()
            && args.remote_text.is_none()
            && !args.no_open
            && args.secondary_command.is_none()
            && args.secondary_output.is_none()
            && !args.secondary_overwrite,
        "folder mode accepts per-library options only: --dry-run, --best-effort, --resolution and --sources"
    );
    let mut rows = Vec::new();
    let (mut covered, mut saved, mut skipped, mut errors) = (0, 0, 0, 0);
    for (album_dir, album) in scan(&root)? {
        let Some(track) = album.track else { continue };
        if album.covered {
            covered += 1;
            continue;
        }
        let output = album_dir.join("cover");
        let mut row = json!({"album_dir":album_dir,"input":track,"output":output});
        if args.dry_run {
            row["status"] = json!("missing");
        } else {
            if std::io::stderr().is_terminal() {
                eprintln!("Checking {}", album_dir.display());
            }
            args.input = Some(track);
            args.output = Some(output);
            match crate::run(&args, Mode::Auto) {
                Ok(mut r) => {
                    if r["status"] == "saved" {
                        saved += 1;
                    } else {
                        skipped += 1;
                    }
                    for key in ["status", "reason", "path", "diagnostics"] {
                        if !r[key].is_null() {
                            row[key] = r[key].take();
                        }
                    }
                }
                Err(e) => {
                    errors += 1;
                    row["status"] = json!("error");
                    row["error"] = json!(format!("{e:#}"));
                }
            }
        }
        rows.push(row);
    }
    Ok(
        json!({"status":if errors>0 {"partial"} else if args.dry_run {"preview"} else {"complete"},"root":root,"covered":covered,"missing":rows.len(),"saved":saved,"skipped":skipped,"errors":errors,"albums":rows}),
    )
}
