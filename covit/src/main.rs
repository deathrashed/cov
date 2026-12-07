mod folder;
mod matches;
mod net;
mod output;
mod page;
mod picker;

use anyhow::{Context, Result, bail, ensure};
use clap::Parser;
use lofty::{file::TaggedFileExt, prelude::Accessor, probe::Probe};
use serde_json::{Value, json};
use std::{path::PathBuf, process::Command, time::Duration};

#[derive(Clone, Copy, Debug, PartialEq)]
enum Mode {
    Pick,
    Query,
    Auto,
}

#[derive(Parser)]
#[command(
    version,
    about = "Pick artwork with COV, or query direct sources without a browser."
)]
struct Cli {
    /// pick (default), query, auto, or a folder to fill missing artwork recursively.
    #[arg(value_name = "MODE|FOLDER")]
    target: Option<PathBuf>,
    /// Folder to process with auto.
    #[arg(value_name = "FOLDER")]
    folder: Option<PathBuf>,
    #[command(flatten)]
    args: Args,
}

#[derive(clap::Args)]
struct Args {
    /// Tagged track, or a folder for recursive auto mode. Explicit tag values win for a track.
    #[arg(long)]
    input: Option<PathBuf>,
    #[arg(long, alias = "query-artist")]
    artist: Option<String>,
    #[arg(long, alias = "query-album")]
    album: Option<String>,
    #[arg(long = "query-identifier")]
    identifier: Option<String>,
    #[arg(long = "query-country")]
    country: Option<String>,
    #[arg(long, alias = "query-sources", value_delimiter = ',')]
    sources: Vec<String>,
    /// Minimum actual image side for auto saves, requested resolution for COV.
    #[arg(long, alias="query-resolution",value_parser=clap::value_parser!(u32).range(1..=10000))]
    resolution: Option<u32>,
    /// Consider close matches, including alternate editions, in unattended modes.
    #[arg(long)]
    best_effort: bool,
    /// Inspect a permitted album page rather than searching provider APIs.
    #[arg(long, conflicts_with = "sources")]
    page: Option<String>,
    /// Render the permitted page in a disposable headless browser before extraction.
    #[arg(long, requires = "page")]
    browser: bool,
    /// Output file or basename. Relative to --input's directory, otherwise the current directory.
    #[arg(long, alias = "primary-output")]
    output: Option<PathBuf>,
    #[arg(long, alias = "primary-overwrite")]
    overwrite: bool,
    #[arg(long)]
    secondary_output: Option<PathBuf>,
    #[arg(long)]
    secondary_overwrite: bool,
    /// Locally configured post-save program and arguments; no shell interpretation.
    #[arg(long)]
    primary_command: Option<String>,
    #[arg(long)]
    secondary_command: Option<String>,
    /// Single track: validate without writing. Folder: list missing covers without network access.
    #[arg(long)]
    dry_run: bool,
    #[arg(long, default_value = "covers.musichoarders.xyz")]
    address: String,
    #[arg(long)]
    remote_agent: Option<String>,
    #[arg(long)]
    remote_text: Option<String>,
    /// Print the picker URL to stderr instead of launching the system browser. Still waits for the pick.
    #[arg(long)]
    no_open: bool,
    #[arg(long, default_value_t=180, value_parser=clap::value_parser!(u64).range(1..=3600))]
    timeout: u64,
}

fn query_input(a: &Args, mode: Mode) -> Result<(String, String, matches::InputIdentity)> {
    let mut identity = matches::InputIdentity::default();
    let mut artist = a.artist.clone();
    let mut album = a.album.clone();
    if let Some(path) = &a.input {
        ensure!(path.is_file(), "--input must name an audio file");
        if mode != Mode::Pick || artist.is_none() || album.is_none() {
            let file = Probe::open(path)?.read().context("reading audio tags")?;
            if let Some(tag) = file.primary_tag().or_else(|| file.first_tag()) {
                use lofty::tag::ItemKey;
                identity.barcode = tag.get_string(&ItemKey::Barcode).map(str::to_owned);
                identity.mbid = tag
                    .get_string(&ItemKey::MusicBrainzReleaseId)
                    .map(str::to_owned);
                artist = artist
                    .or_else(|| tag.get_string(&ItemKey::AlbumArtist).map(str::to_owned))
                    .or_else(|| tag.artist().map(|x| x.into_owned()));
                album = album.or_else(|| tag.album().map(|x| x.into_owned()));
            }
        }
    }
    Ok((
        artist.unwrap_or_default(),
        album.unwrap_or_default(),
        identity,
    ))
}

fn finish(a: &Args, mode: Mode, event: &Value, url: &str, secondary: bool) -> Result<Value> {
    let (dest, overwrite, hook) = if secondary {
        (
            &a.secondary_output,
            a.secondary_overwrite,
            &a.secondary_command,
        )
    } else {
        (&a.output, a.overwrite, &a.primary_command)
    };
    if dest.is_none() && mode == Mode::Pick {
        return Ok(json!({"status":"picked","pick":event}));
    }
    let data = if let Some(site) = a.page.as_deref() {
        page::image_bytes(url, site)
    } else {
        net::get(url, 32 * 1024 * 1024, |_| Ok(())).map(|r| r.0)
    }
    .map_err(|e| output::Rejected(format!("image download failed: {e:#}")))?;
    let min = a
        .resolution
        .unwrap_or(if mode == Mode::Auto { 1000 } else { 1 });
    let (width, height, extension) = output::inspect(&data, min)?;
    let mut result = json!({"status":"validated","width":width,"height":height,"selection":event});
    if !a.dry_run
        && let Some(dest) = dest
    {
        let parent = a
            .input
            .as_deref()
            .and_then(|p| p.parent())
            .unwrap_or(std::path::Path::new("."));
        let path = output::save(
            &data,
            &parent.join(dest),
            extension,
            overwrite,
            mode == Mode::Pick,
        )?;
        result["path"] = json!(path);
        result["status"] = json!("saved");
        if let Some(cmd) = hook {
            let words = shell_words::split(cmd)?;
            let (program, args) = words.split_first().context("empty post-save command")?;
            let path = path.canonicalize()?;
            let status = Command::new(program)
                .args(
                    args.iter()
                        .map(|x| x.replace("@covit_path@", &path.to_string_lossy())),
                )
                .stdout(std::process::Stdio::from(std::io::stderr()))
                .status();
            if !matches!(status,Ok(s) if s.success()) {
                bail!(
                    "cover saved to {}, but post-save command failed",
                    path.display()
                );
            }
        }
    }
    Ok(result)
}

fn run(a: &Args, mode: Mode) -> Result<Value> {
    let (artist, album, identity) = query_input(a, mode)?;
    ensure!(
        matches!(
            a.address.trim_end_matches('/'),
            "covers.musichoarders.xyz" | "https://covers.musichoarders.xyz"
        ),
        "only the official COV site is supported by pick"
    );
    if mode == Mode::Pick {
        ensure!(
            a.page.is_none() && !a.best_effort,
            "--page and --best-effort require auto or query"
        );
        let mut params = Vec::new();
        for (key, val) in [
            ("artist", Some(artist)),
            ("album", Some(album)),
            ("identifier", a.identifier.clone()),
            ("country", a.country.clone()),
            ("sources", Some(a.sources.join(","))),
            ("resolution", a.resolution.map(|n| n.to_string())),
            ("remote.agent", a.remote_agent.clone()),
            ("remote.text", a.remote_text.clone()),
        ] {
            if let Some(v) = val.filter(|s| !s.is_empty()) {
                params.push((key.to_owned(), v));
            }
        }
        let event = picker::pick(
            &params,
            |url| {
                if a.no_open {
                    eprintln!("{url}");
                    return Ok(());
                }
                let opener = if cfg!(target_os = "macos") {
                    "open"
                } else {
                    "xdg-open"
                };
                ensure!(
                    Command::new(opener).arg(url).status()?.success(),
                    "browser launch failed"
                );
                Ok(())
            },
            Duration::from_secs(a.timeout),
        )?;
        return finish(
            a,
            mode,
            &event,
            event["bigCoverUrl"].as_str().context("missing cover URL")?,
            event["action"] == "secondary",
        );
    }
    ensure!(
        a.identifier.is_none()
            && a.country.is_none()
            && !a.no_open
            && a.remote_agent.is_none()
            && a.remote_text.is_none()
            && a.secondary_output.is_none()
            && !a.secondary_overwrite
            && a.secondary_command.is_none(),
        "COV browser options require pick mode"
    );
    ensure!(
        !artist.trim().is_empty() && !album.trim().is_empty(),
        "provide artist and album, or a tagged --input"
    );
    let (rows, mut diagnostics) = if let Some(url) = &a.page {
        (
            matches::rank(
                &artist,
                &album,
                page::candidates(url, a.browser)?,
                a.best_effort,
            ),
            vec![],
        )
    } else {
        matches::search(
            &artist,
            &album,
            &a.sources,
            a.resolution.unwrap_or(1000),
            a.best_effort,
            identity.barcode.as_deref(),
        )?
    };
    let rows = identity.check(&artist, &album, rows, a.best_effort);
    if mode == Mode::Query {
        return Ok(json!({"candidates":rows,"diagnostics":diagnostics}));
    }
    for row in rows.iter().filter(|r| r["eligible"] == true) {
        let url = row["url"].as_str().context("candidate lacks image URL")?;
        match finish(a, mode, row, url, false) {
            Ok(mut value) => {
                value["diagnostics"] = json!(diagnostics);
                return Ok(value);
            }
            Err(e) if e.downcast_ref::<output::Rejected>().is_some() => {
                diagnostics.push(e.to_string())
            }
            Err(e) => return Err(e),
        }
    }
    Ok(
        json!({"status":"skipped","reason":"no eligible artwork met the requirements","candidates":rows,"diagnostics":diagnostics}),
    )
}

fn dispatch(cli: Cli) -> Result<Value> {
    let Cli {
        target,
        folder,
        args,
    } = cli;
    let (mode, root) = match target.as_deref().and_then(|p| p.to_str()) {
        Some("auto") => (Mode::Auto, folder),
        Some("query") | Some("pick") => {
            ensure!(folder.is_none(), "use auto to process a folder");
            (
                if target.as_deref() == Some(std::path::Path::new("pick")) {
                    Mode::Pick
                } else {
                    Mode::Query
                },
                None,
            )
        }
        _ => {
            ensure!(folder.is_none(), "provide a single folder");
            (
                if target.is_some() {
                    Mode::Auto
                } else {
                    Mode::Pick
                },
                target,
            )
        }
    };
    if let Some(root) = root {
        ensure!(
            args.input.is_none(),
            "use a folder argument or --input, not both"
        );
        return folder::run(&root, args);
    }
    if mode == Mode::Auto
        && let Some(root) = args.input.as_ref().filter(|p| p.is_dir()).cloned()
    {
        return folder::run(&root, args);
    }
    run(&args, mode)
}

fn main() {
    match dispatch(Cli::parse()) {
        Ok(v) => {
            println!("{v}");
            if v["status"] == "partial" {
                std::process::exit(1);
            }
        }
        Err(e) => {
            println!("{}", json!({"status":"error","error":format!("{e:#}")}));
            std::process::exit(1);
        }
    }
}
