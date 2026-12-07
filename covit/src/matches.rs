use anyhow::{Result, anyhow, bail};
use reqwest::blocking::{Client, RequestBuilder};
use serde_json::{Value, json};
use std::{cmp::Reverse, collections::HashMap, time::Duration};
use url::Url;

const SOURCES: &[&str] = &["coverartarchive", "itunes", "discogs", "deezer", "lastfm"];

fn text<'a>(row: &'a Value, key: &str) -> &'a str {
    row[key].as_str().unwrap_or("").trim()
}

fn normalized(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut space = false;
    for ch in value.chars() {
        match ch {
            '’' | '\'' => {}
            '&' => {
                if !out.is_empty() {
                    out.push(' ');
                }
                out.push_str("and");
                space = true;
            }
            ch if ch.is_alphanumeric() || ch == '+' => {
                if space && !out.is_empty() {
                    out.push(' ');
                }
                out.extend(ch.to_lowercase());
                space = false;
            }
            _ => space = true,
        }
    }
    out
}

fn edition_word(word: &str) -> bool {
    matches!(
        word,
        "anniversary"
            | "bonus"
            | "collector"
            | "collectors"
            | "deluxe"
            | "edition"
            | "expanded"
            | "reissue"
            | "remaster"
            | "remastered"
            | "remastering"
    )
}

fn edition_modifier(word: &str, numbered: bool) -> bool {
    matches!(
        word,
        "digital"
            | "digitally"
            | "japan"
            | "japanese"
            | "legacy"
            | "limited"
            | "mono"
            | "special"
            | "standard"
            | "stereo"
            | "super"
            | "tracks"
            | "version"
            | "uk"
            | "us"
    ) || (numbered
        && ((word.len() == 4
            && word
                .parse::<u16>()
                .is_ok_and(|year| (1900..=2099).contains(&year)))
            || ["st", "nd", "rd", "th"].iter().any(|&suffix| {
                word.strip_suffix(suffix)
                    .is_some_and(|number| number.parse::<u16>().is_ok())
            })))
}

fn base_title(title: &str) -> &str {
    let mut suffix = title;
    let mut edition = false;
    let mut numbered = false;
    while let Some((base, word)) = suffix.rsplit_once(' ') {
        if edition_word(word) {
            edition = true;
            numbered |= matches!(
                word,
                "anniversary" | "reissue" | "remaster" | "remastered" | "remastering"
            );
        } else if !edition_modifier(word, numbered) {
            break;
        }
        suffix = base;
    }
    if edition { suffix } else { title }
}

fn cleaned_title(row: &Value) -> String {
    let mut album = normalized(text(row, "album"));
    let edition = normalized(text(row, "edition"));
    if !edition.is_empty()
        && !album
            .strip_suffix(&edition)
            .is_some_and(|base| base.is_empty() || base.ends_with(' '))
    {
        if !album.is_empty() {
            album.push(' ');
        }
        album.push_str(&edition);
    }
    album
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum Names {
    Exact,
    Edition,
    Missing,
    Artist,
    Album,
}

fn names(artist: &str, album: &str, row: &Value) -> Names {
    let found_artist = normalized(text(row, "artist"));
    let found_album = cleaned_title(row);
    if artist.is_empty()
        || album.is_empty()
        || found_artist.is_empty()
        || text(row, "album").is_empty()
    {
        Names::Missing
    } else if artist != found_artist {
        Names::Artist
    } else if album == found_album {
        Names::Exact
    } else if base_title(album) == base_title(&found_album) {
        Names::Edition
    } else {
        Names::Album
    }
}

fn release_scoped(row: &Value) -> bool {
    row["identity_verified"].as_bool() != Some(false)
        && matches!(text(row, "identity_scope"), "" | "release")
}

fn positive_count(value: &Value) -> Option<u64> {
    value
        .as_u64()
        .or_else(|| value.as_str()?.parse().ok())
        .filter(|n| *n > 0)
}

fn year(row: &Value) -> Option<u64> {
    positive_count(&row["year"])
        .or_else(|| text(row, "date").get(..4)?.parse().ok())
        .filter(|year| (1000..=9999).contains(year))
}

fn full_date(row: &Value) -> Option<&str> {
    let date = text(row, "date").get(..10)?;
    let bytes = date.as_bytes();
    (bytes.iter().enumerate().all(|(i, byte)| {
        if matches!(i, 4 | 7) {
            *byte == b'-'
        } else {
            byte.is_ascii_digit()
        }
    }) && (1..=12).contains(&date[5..7].parse::<u8>().ok()?)
        && (1..=31).contains(&date[8..10].parse::<u8>().ok()?))
    .then_some(date)
}

fn release_id(row: &Value) -> Option<&Value> {
    let value = &row["release_id"];
    (value.is_number() || value.as_str().is_some_and(|s| !s.trim().is_empty())).then_some(value)
}

fn ambiguous<'a>(rows: impl Iterator<Item = &'a (Names, Value)>) -> bool {
    let mut sources: HashMap<&str, &Value> = HashMap::new();
    let (mut seen_barcode, mut seen_year, mut seen_date, mut seen_count) = (None, None, None, None);
    for (quality, row) in rows {
        if *quality != Names::Exact || !release_scoped(row) {
            continue;
        }
        if let Some(first) = sources.insert(text(row, "source"), row) {
            let same_release = match (release_id(first), release_id(row)) {
                (Some(first), Some(id)) => first == id,
                _ => !text(row, "url").is_empty() && text(row, "url") == text(first, "url"),
            };
            if !same_release {
                return true;
            }
        }
        let barcode = text(row, "barcode").trim_start_matches('0');
        let barcode =
            (!barcode.is_empty() && barcode.bytes().all(|c| c.is_ascii_digit())).then_some(barcode);
        if conflicts(&mut seen_barcode, barcode)
            || conflicts(&mut seen_year, year(row))
            || conflicts(&mut seen_date, full_date(row))
            || conflicts(&mut seen_count, positive_count(&row["track_count"]))
        {
            return true;
        }
    }
    false
}

fn conflicts<T: Copy + Eq>(known: &mut Option<T>, candidate: Option<T>) -> bool {
    candidate.is_some_and(|candidate| *known.get_or_insert(candidate) != candidate)
}

fn usable_url(raw: &str) -> bool {
    Url::parse(raw).is_ok_and(|url| {
        url.scheme() == "https"
            && url.port_or_known_default() == Some(443)
            && url.domain().is_some()
            && url.username().is_empty()
            && url.password().is_none()
    })
}

#[derive(Default)]
pub struct InputIdentity {
    pub barcode: Option<String>,
    pub mbid: Option<String>,
}

fn gtin(value: &str) -> Option<String> {
    let digits: String = value
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '-')
        .collect();
    (matches!(digits.len(), 8 | 12 | 13 | 14) && digits.bytes().all(|c| c.is_ascii_digit()))
        .then(|| format!("{digits:0>14}"))
}

impl InputIdentity {
    pub fn check(&self, artist: &str, album: &str, rows: Vec<Value>, best: bool) -> Vec<Value> {
        let barcode = self
            .barcode
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let mbid = self
            .mbid
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty());
        if barcode.is_none() && mbid.is_none() {
            return rows;
        }
        let wanted_gtin = barcode.and_then(gtin);
        let (mut verified, mut unknown, mut conflicting) = (vec![], vec![], vec![]);
        for mut row in rows {
            let code = wanted_gtin
                .as_ref()
                .zip(gtin(text(&row, "barcode")))
                .map(|(a, b)| *a == b);
            // Storefront IDs and MusicBrainz release-group IDs are not release MBIDs.
            let id = mbid
                .filter(|_| {
                    text(&row, "source") == "coverartarchive"
                        && !text(&row, "release_id").is_empty()
                })
                .map(|a| a.eq_ignore_ascii_case(text(&row, "release_id")));
            let mismatch = code == Some(false) || id == Some(false);
            if !mismatch && (code == Some(true) || id == Some(true)) {
                row["input_identity"] = json!("matched");
                verified.push(row);
            } else {
                let reason = if mismatch {
                    "conflicts with tagged input identity"
                } else {
                    "cannot verify tagged input identity"
                };
                row["input_identity"] = json!(reason);
                if row["eligible"] == true || !best {
                    row["reason"] = json!(reason);
                }
                if !best {
                    row["eligible"] = json!(false);
                }
                if mismatch {
                    conflicting.push(row);
                } else {
                    unknown.push(row);
                }
            }
        }
        // A different pressing must not make the correctly identified subset ambiguous.
        let mut verified = rank(artist, album, verified, best);
        verified.extend(unknown);
        verified.extend(conflicting);
        verified
    }
}

/// Rank provider or page rows without fetching artwork. Rows keep their metadata, including rejected rows.
pub fn rank(artist: &str, album: &str, rows: Vec<Value>, best_effort: bool) -> Vec<Value> {
    let artist = normalized(artist);
    let album = normalized(album);
    let mut rows: Vec<_> = rows
        .into_iter()
        .map(|row| (names(&artist, &album, &row), row))
        .collect();
    let ambiguous = ambiguous(rows.iter());
    let mut ranked = Vec::with_capacity(rows.len());
    for (quality, mut row) in rows.drain(..) {
        let (tier, eligible, reason) = match quality {
            Names::Missing => (4, false, "missing artist or album metadata"),
            Names::Artist => (4, false, "artist does not match"),
            Names::Album => (4, false, "album does not match"),
            Names::Edition if !best_effort => (3, false, "different edition"),
            _ if !usable_url(text(&row, "url")) => (4, false, "no usable HTTPS cover URL"),
            Names::Edition => (3, true, "best effort: different edition"),
            Names::Exact if !release_scoped(&row) => match best_effort {
                true => (
                    2,
                    true,
                    "best effort: exact titles; specific release not verified",
                ),
                false => (2, false, "specific release not verified"),
            },
            Names::Exact if ambiguous => match best_effort {
                true => (1, true, "best effort: ambiguous release identity"),
                false => (1, false, "ambiguous release identity"),
            },
            Names::Exact => (
                0,
                true,
                "exact artist and album; no conflicting release evidence",
            ),
        };
        if !row.is_object() {
            row = json!({});
        }
        for key in ["source", "url", "artist", "album"] {
            if !row[key].is_string() {
                row[key] = json!("");
            }
        }
        row["eligible"] = json!(eligible);
        row["reason"] = json!(reason);
        ranked.push((!eligible, tier, row));
    }
    ranked.sort_by(|(skip_a, tier_a, a), (skip_b, tier_b, b)| {
        let source_rank = |row: &Value| {
            SOURCES
                .iter()
                .position(|source| *source == text(row, "source"))
                .unwrap_or(SOURCES.len())
        };
        (
            skip_a,
            tier_a,
            source_rank(a),
            Reverse(positive_count(&a["guess_px"])),
        )
            .cmp(&(
                skip_b,
                tier_b,
                source_rank(b),
                Reverse(positive_count(&b["guess_px"])),
            ))
            .then_with(|| {
                ["source", "url", "artist", "album", "release_id"]
                    .iter()
                    .map(|key| text(a, key).cmp(text(b, key)))
                    .find(|order| !order.is_eq())
                    .unwrap_or_else(|| {
                        if a == b {
                            std::cmp::Ordering::Equal
                        } else {
                            a.to_string().cmp(&b.to_string())
                        }
                    })
            })
    });
    ranked.into_iter().map(|(_, _, row)| row).collect()
}

fn metadata(request: RequestBuilder) -> Result<Value> {
    let response = request.send().map_err(|error| {
        if error.is_timeout() {
            anyhow!("provider request timed out")
        } else {
            anyhow!("provider request failed")
        }
    })?;
    if !response.status().is_success() {
        bail!("provider returned HTTP {}", response.status().as_u16());
    }
    response
        .json()
        .map_err(|_| anyhow!("invalid provider metadata"))
}

fn items<'a>(payload: &'a Value, field: &str) -> Result<&'a [Value]> {
    if !payload["error"].is_null() {
        bail!("provider reported an API error");
    }
    payload[field]
        .as_array()
        .map(Vec::as_slice)
        .ok_or_else(|| anyhow!("missing provider result list"))
}

fn itunes_rows(payload: &Value, size: u32) -> Result<Vec<Value>> {
    // Apple fits into the requested box; leave room for the shorter side.
    let size = (u64::from(size) * 115).div_ceil(100).max(600);
    Ok(items(payload, "results")?
        .iter()
        .map(|item| {
            let original = text(item, "artworkUrl100");
            let mut url = original.to_owned();
            let mut guess = 100;
            if let Some((prefix, filename)) = original.rsplit_once('/')
                && let Some(suffix) = filename.strip_prefix("100x100bb")
            {
                url = format!("{prefix}/{size}x{size}bb{suffix}");
                guess = size;
            }
            json!({
                "source": "itunes", "artist": item["artistName"], "album": item["collectionName"],
                "release_id": item["collectionId"], "url": url, "guess_px": guess,
                "date": item["releaseDate"], "track_count": item["trackCount"],
                "identity_verified": item["collectionId"].is_number(),
            })
        })
        .collect())
}

fn deezer_request(client: &Client, artist: &str, album: &str) -> RequestBuilder {
    // The album-search endpoint treats fielded search syntax as ordinary text.
    client
        .get("https://api.deezer.com/search/album")
        .query(&[("q", format!("{artist} {album}").as_str()), ("limit", "20")])
}

fn deezer_rows(payload: &Value) -> Result<Vec<Value>> {
    Ok(items(payload, "data")?.iter().map(deezer_row).collect())
}

fn deezer_row(item: &Value) -> Value {
    let (url, guess) = [
        ("cover_xl", 1000),
        ("cover_big", 500),
        ("cover_medium", 250),
    ]
    .into_iter()
    .find_map(|(key, px)| {
        let url = text(item, key);
        (!url.is_empty()).then_some((url, px))
    })
    .unwrap_or(("", 0));
    json!({
        "source": "deezer", "artist": item["artist"]["name"], "album": item["title"],
        "release_id": item["id"], "url": url, "guess_px": guess,
        "barcode": item["upc"],
        "date": item["release_date"], "track_count": item["nb_tracks"],
        "identity_verified": item["id"].is_number(),
    })
}

// Only trust a UPC returned by the provider, not the lookup key or an artwork filename.
fn add_deezer_release(rows: &mut Vec<Value>, detail: &Value, expected: &str) -> Result<()> {
    if detail["id"].as_u64().is_none()
        || gtin(text(detail, "upc")).is_none_or(|code| code != expected)
    {
        bail!("album lookup did not confirm the requested UPC");
    }
    let confirmed = deezer_row(detail);
    if let Some(row) = rows
        .iter_mut()
        .find(|row| row["release_id"] == confirmed["release_id"])
    {
        *row = confirmed;
    } else {
        rows.push(confirmed);
    }
    Ok(())
}

fn quoted(value: &str) -> String {
    value.replace('\\', "\\\\").replace('"', "\\\"")
}

fn musicbrainz_rows(payload: &Value, size: u32) -> Result<Vec<Value>> {
    let front = if size <= 1200 { "front-1200" } else { "front" };
    Ok(items(payload, "releases")?.iter().map(|item| {
        let id = text(item, "id");
        let valid_id = id.len() == 36 && id.bytes().all(|c| c.is_ascii_hexdigit() || c == b'-');
        let url = if valid_id && item["cover-art-archive"]["front"].as_bool() != Some(false) {
            format!("https://coverartarchive.org/release/{id}/{front}")
        } else {
            String::new()
        };
        let mut artist = String::new();
        if let Some(credits) = item["artist-credit"].as_array() {
            for credit in credits {
                let name = text(credit, "name");
                artist.push_str(if name.is_empty() { text(&credit["artist"], "name") } else { name });
                artist.push_str(credit["joinphrase"].as_str().unwrap_or(""));
            }
        }
        let count = positive_count(&item["track-count"]).or_else(|| {
            item["media"].as_array()?.iter().try_fold(0u64, |n, medium| {
                n.checked_add(positive_count(&medium["track-count"])?)
            }).filter(|n| *n > 0)
        });
        let note = text(item, "disambiguation");
        let edition = if matches!(text(item, "status"), "Bootleg" | "Promotion") {
            text(item, "status")
        } else if normalized(note).split_whitespace().any(edition_word) {
            note
        } else {
            ""
        };
        json!({
            "source": "coverartarchive", "artist": artist, "album": item["title"], "edition": edition,
            "release_id": id, "url": url, "guess_px": 1200, "date": item["date"],
            "barcode": item["barcode"], "track_count": count, "identity_verified": valid_id,
        })
    }).collect())
}

fn lastfm_rows(payload: &Value) -> Result<Vec<Value>> {
    // album.getInfo represents an artist/title entry, not a pressing or storefront edition.
    if payload["error"].as_u64() == Some(6) {
        return Ok(Vec::new());
    }
    if !payload["error"].is_null() || !payload["album"].is_object() {
        bail!("provider did not return album metadata");
    }
    let album = &payload["album"];
    let url = album["image"]
        .as_array()
        .and_then(|images| {
            images
                .iter()
                .rev()
                .map(|image| text(image, "#text"))
                .find(|url| !url.is_empty() && !url.contains("2a96cbd8b46e442fc41c2b86b821562f"))
        })
        .map(|url| {
            if let Some((host, tail)) = url.split_once("/i/u/")
                && let Some((size, name)) = tail.split_once('/')
                && (size == "ar0" || size.bytes().next().is_some_and(|c| c.is_ascii_digit()))
            {
                return format!("{host}/i/u/{name}");
            }
            url.to_owned()
        });
    Ok(vec![json!({
        "source": "lastfm", "artist": album["artist"], "album": album["name"],
        "url": url, "guess_px": 600, "identity_scope": "release_group",
    })])
}

fn discogs_name(name: &str) -> &str {
    name.rsplit_once(" (")
        .and_then(|(base, tail)| tail.strip_suffix(')')?.parse::<u32>().ok().map(|_| base))
        .unwrap_or(name)
}

fn discogs_names<'a>(title: &'a str, artist: &str) -> (&'a str, &'a str) {
    for (offset, _) in title.match_indices(" - ") {
        let name = discogs_name(&title[..offset]);
        if normalized(name) == artist {
            return (name, &title[offset + 3..]);
        }
    }
    title
        .split_once(" - ")
        .map(|(name, album)| (discogs_name(name), album))
        .unwrap_or(("", ""))
}

fn discogs(
    client: &Client,
    artist: &str,
    album: &str,
    token: &str,
    mut warn: impl FnMut(&str),
) -> Result<Vec<Value>> {
    let headers = format!("Discogs token={token}");
    let payload = metadata(
        client
            .get("https://api.discogs.com/database/search")
            .header("Authorization", headers.as_str())
            .query(&[
                ("artist", artist),
                ("release_title", album),
                ("type", "release"),
                ("per_page", "12"),
            ]),
    )?;
    let wanted_artist = normalized(artist);
    let wanted_album = normalized(album);
    let mut out = Vec::new();
    for result in items(&payload, "results")? {
        let (artist, album) = discogs_names(text(result, "title"), &wanted_artist);
        let id = result["id"].as_u64();
        let mut row = json!({
            "source": "discogs", "release_id": id, "artist": artist, "album": album,
            "year": result["year"], "url": result["cover_image"], "guess_px": 600,
            "identity_verified": id.is_some(),
        });
        // Only matching names need details. Search-result metadata still exposes other pressings.
        if matches!(
            names(&wanted_artist, &wanted_album, &row),
            Names::Exact | Names::Edition
        ) && let Some(id) = id
        {
            match metadata(
                client
                    .get(format!("https://api.discogs.com/releases/{id}"))
                    .header("Authorization", &headers),
            ) {
                Ok(detail) => {
                    if let Some(artists) = detail["artists"].as_array() {
                        let mut credit = String::new();
                        for item in artists {
                            let name = discogs_name(text(item, "name"));
                            if !credit.is_empty() {
                                credit.push(' ');
                            }
                            credit.push_str(name);
                            let join = text(item, "join");
                            if !join.is_empty() {
                                credit.push(' ');
                                credit.push_str(join);
                            }
                        }
                        if !credit.is_empty() {
                            row["artist"] = json!(credit);
                        }
                    }
                    if let Some(title) = detail["title"].as_str() {
                        row["album"] = json!(title);
                    }
                    if let Some(barcode) =
                        detail["identifiers"].as_array().and_then(|identifiers| {
                            identifiers.iter().find(|id| text(id, "type") == "Barcode")
                        })
                    {
                        let digits: String = text(barcode, "value")
                            .chars()
                            .filter(char::is_ascii_digit)
                            .collect();
                        row["barcode"] = json!(digits);
                    }
                    if let Some(image) = detail["images"].as_array().and_then(|images| {
                        images.iter().find(|image| {
                            text(image, "type") == "primary" && !text(image, "uri").is_empty()
                        })
                    }) {
                        row["url"] = image["uri"].clone();
                        row["guess_px"] = json!(
                            positive_count(&image["width"])
                                .zip(positive_count(&image["height"]))
                                .map(|(w, h)| w.min(h))
                                .unwrap_or(600)
                        );
                    }
                }
                Err(_) => warn("one release detail request failed; using search metadata"),
            }
        }
        out.push(row);
    }
    Ok(out)
}

fn credential(key: &str) -> Result<String> {
    std::env::var(key)
        .ok()
        .filter(|value| !value.trim().is_empty())
        .ok_or_else(|| anyhow!("skipped: {key} is not set"))
}

/// Search official provider metadata. Failed sources are reported without printing request URLs or credentials.
pub fn search(
    artist: &str,
    album: &str,
    sources: &[String],
    size: u32,
    best_effort: bool,
    barcode: Option<&str>,
) -> Result<(Vec<Value>, Vec<String>)> {
    if normalized(artist).is_empty() || normalized(album).is_empty() {
        bail!("artist and album are required");
    }
    let mut warnings = Vec::new();
    let mut selected = Vec::new();
    if sources.is_empty() {
        selected.extend_from_slice(SOURCES);
    } else {
        for source in sources {
            match SOURCES
                .iter()
                .copied()
                .find(|s| s.eq_ignore_ascii_case(source.trim()))
            {
                Some(source) if !selected.contains(&source) => selected.push(source),
                Some(_) => {}
                None => bail!("unknown cover source; choose {}", SOURCES.join(", ")),
            }
        }
    }
    let client = Client::builder()
        .user_agent("covit/0.1 (https://github.com/deathrashed/cov)")
        .connect_timeout(Duration::from_secs(5))
        .timeout(Duration::from_secs(12))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|_| anyhow!("could not initialize provider HTTP client"))?;
    let mut rows = Vec::new();
    for source in selected {
        let results = match source {
            "coverartarchive" => metadata(
                client.get("https://musicbrainz.org/ws/2/release/").query(&[
                    (
                        "query",
                        format!(
                            "artist:\"{}\" AND release:\"{}\"",
                            quoted(artist),
                            quoted(album)
                        )
                        .as_str(),
                    ),
                    ("fmt", "json"),
                    ("limit", "20"),
                ]),
            )
            .and_then(|payload| musicbrainz_rows(&payload, size)),
            "itunes" => metadata(client.get("https://itunes.apple.com/search").query(&[
                ("term", format!("{artist} {album}").as_str()),
                ("entity", "album"),
                ("limit", "20"),
            ]))
            .and_then(|payload| itunes_rows(&payload, size)),
            "discogs" => credential("DISCOGS_API_TOKEN").and_then(|token| {
                discogs(&client, artist, album, token.trim(), |message| {
                    let warning = format!("discogs: {message}");
                    if !warnings.contains(&warning) {
                        warnings.push(warning);
                    }
                })
            }),
            "deezer" => {
                let found = metadata(deezer_request(&client, artist, album))
                    .and_then(|data| deezer_rows(&data));
                if let Some((raw, code)) = barcode.and_then(|s| gtin(s).map(|code| (s, code))) {
                    let mut rows = found.unwrap_or_else(|err| {
                        warnings.push(format!("deezer: {err}"));
                        vec![]
                    });
                    let digits: String = raw.chars().filter(char::is_ascii_digit).collect();
                    let url = format!("https://api.deezer.com/album/upc:{digits}");
                    if let Err(err) = metadata(client.get(url))
                        .and_then(|detail| add_deezer_release(&mut rows, &detail, &code))
                    {
                        warnings.push(format!("deezer: {err}"));
                    }
                    Ok(rows)
                } else {
                    found
                }
            }
            "lastfm" => credential("LASTFM_API_KEY").and_then(|key| {
                metadata(client.get("https://ws.audioscrobbler.com/2.0/").query(&[
                    ("method", "album.getinfo"),
                    ("artist", artist),
                    ("album", album),
                    ("api_key", key.trim()),
                    ("format", "json"),
                    ("autocorrect", "0"),
                ]))
                .and_then(|payload| lastfm_rows(&payload))
            }),
            _ => unreachable!("sources validated above"),
        };
        match results {
            Ok(found) if found.is_empty() => warnings.push(format!("{source}: no album results")),
            Ok(found) => rows.extend(found),
            Err(error) => warnings.push(format!("{source}: {error}")),
        }
    }
    let ranked = rank(artist, album, rows, best_effort);
    if best_effort && !ranked.iter().any(|r| r["eligible"] == true) {
        let title = normalized(album);
        let base = base_title(&title);
        if base != title {
            // A provider may return nothing for an edition it doesn't list. Search
            // the base once, but still rank the results against the requested edition.
            let (alternatives, notes) = search(artist, base, sources, size, false, barcode)?;
            warnings.push(format!("best effort: also searched for {base}"));
            for note in notes {
                if !warnings.contains(&note) {
                    warnings.push(note);
                }
            }
            if !alternatives.is_empty() {
                return Ok((rank(artist, album, alternatives, true), warnings));
            }
        }
    }
    Ok((ranked, warnings))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(source: &str, id: &str, artist: &str, album: &str) -> Value {
        json!({"source": source, "release_id": id, "artist": artist, "album": album,
               "url": format!("https://images.example/{source}/{id}.jpg")})
    }

    #[test]
    fn deezer_detail_can_confirm_search_result_without_relaxing_strict_matching() {
        let detail = json!({"id":42,"title":"Album","artist":{"name":"Artist"},"cover_xl":"https://images.example/art","upc":"0123456789012"});
        let mut summary = detail.clone();
        summary.as_object_mut().unwrap().remove("upc");
        let identity = InputIdentity {
            barcode: Some("123456789012".into()),
            mbid: None,
        };
        let mut rows = vec![deezer_row(&summary)];
        let checked = |rows| {
            identity.check(
                "Artist",
                "Album",
                rank("Artist", "Album", rows, false),
                false,
            )
        };
        assert_eq!(checked(rows.clone())[0]["eligible"], false);
        let code = gtin("123456789012").unwrap();
        assert!(add_deezer_release(&mut rows, &summary, &code).is_err());
        assert!(add_deezer_release(&mut rows, &detail, "00000000000000").is_err());
        assert_eq!(checked(rows.clone())[0]["eligible"], false);
        add_deezer_release(&mut rows, &detail, &code).unwrap();
        assert_eq!(rows.len(), 1);
        let result = checked(rows);
        assert_eq!(result[0]["input_identity"], "matched");
        assert_eq!(result[0]["eligible"], true);
    }

    #[test]
    fn tagged_input_identifies_one_pressing_and_rejects_conflicts() {
        let identity = InputIdentity {
            barcode: Some("123456789012".into()),
            mbid: Some("release-a".into()),
        };
        let mut correct = row("coverartarchive", "release-a", "Artist", "Album");
        correct["barcode"] = json!("0123456789012");
        let mut wrong_barcode = correct.clone();
        wrong_barcode["barcode"] = json!("999999999999");
        let mut wrong_id = correct.clone();
        wrong_id["release_id"] = json!("release-b");
        let no_evidence = row("itunes", "release-a", "Artist", "Album");
        let candidates = vec![wrong_id, no_evidence, wrong_barcode, correct];
        for best in [false, true] {
            let rows = identity.check(
                "Artist",
                "Album",
                rank("Artist", "Album", candidates.clone(), best),
                best,
            );
            assert_eq!(rows[0]["input_identity"], "matched");
            assert_eq!(rows[0]["eligible"], true);
            assert_eq!(
                rows.iter().filter(|r| r["eligible"] == true).count(),
                if best { 4 } else { 1 }
            );
            assert_eq!(
                rows.iter()
                    .filter(|r| r["input_identity"] == "conflicts with tagged input identity")
                    .count(),
                2
            );
        }
        let rows = rank(
            "Artist",
            "Album",
            vec![row("itunes", "123", "Artist", "Album")],
            false,
        );
        assert_eq!(
            InputIdentity::default().check("Artist", "Album", rows.clone(), false),
            rows
        );
    }

    #[test]
    fn strict_preserves_the_requested_edition_and_keeps_unrelated_rows_ineligible() {
        let rows = vec![
            row("itunes", "normal", "The Band", "Album"),
            row("itunes", "right", "THE BAND", "Album - 2011 Remaster"),
            row("itunes", "other-year", "The Band", "Album (2012 Remaster)"),
            row(
                "deezer",
                "other-artist",
                "Different Band",
                "Album (2011 Remaster)",
            ),
            row("deezer", "live", "The Band", "Album (Live)"),
        ];
        let strict = rank("The Band", "Album (2011 Remaster)", rows.clone(), false);
        assert_eq!(strict[0]["release_id"], "right");
        assert_eq!(strict[0]["eligible"], true);
        assert!(strict[1..].iter().all(|row| row["eligible"] == false));
        let relaxed = rank("The Band", "Album (2011 Remaster)", rows, true);
        assert_eq!(relaxed[0]["release_id"], "right");
        let eligible: Vec<_> = relaxed
            .iter()
            .filter(|row| row["eligible"] == true)
            .collect();
        assert_eq!(eligible.len(), 3);
        assert!(
            eligible[1..]
                .iter()
                .all(|row| text(row, "reason").contains("edition"))
        );
    }

    #[test]
    fn best_effort_never_substitutes_another_numbered_volume() {
        let rows = vec![row("itunes", "2", "A", "Volume 2 Deluxe")];
        let ranked = rank("A", "Volume 1 Deluxe", rows, true);
        assert_eq!(ranked[0]["eligible"], false);
    }

    #[test]
    fn distinct_same_title_releases_are_ambiguous_even_if_one_has_no_art() {
        let original = row("itunes", "1", "A", "B");
        let mut reissue = row("itunes", "2", "A", "B");
        reissue["url"] = json!("");
        let rows = vec![reissue, original];
        let strict = rank("A", "B", rows.clone(), false);
        assert!(strict.iter().all(|row| row["eligible"] == false));
        assert!(
            strict
                .iter()
                .any(|row| text(row, "reason").contains("ambiguous"))
        );
        let relaxed = rank("A", "B", rows, true);
        assert_eq!(relaxed[0]["release_id"], "1");
        assert_eq!(relaxed[0]["eligible"], true);
        assert!(text(&relaxed[0], "reason").contains("ambiguous"));
    }

    #[test]
    fn conflicting_release_metadata_is_ambiguous_across_catalogues() {
        let mut one = row("itunes", "1", "A", "B");
        one["track_count"] = json!(10);
        let mut two = row("deezer", "2", "A", "B");
        two["track_count"] = json!(13);
        let rows = vec![one, two];
        assert!(
            rank("A", "B", rows.clone(), false)
                .iter()
                .all(|row| row["eligible"] == false)
        );
        let mut reversed = rows.clone();
        reversed.reverse();
        assert_eq!(rank("A", "B", rows, true), rank("A", "B", reversed, true));
    }

    #[test]
    fn alternate_art_for_one_release_does_not_make_its_identity_ambiguous() {
        let first = row("discogs", "1", "A", "B");
        let mut second = first.clone();
        second["url"] = json!("https://images.example/alternate.jpg");
        let ranked = rank("A", "B", vec![first, second], false);
        assert!(ranked.iter().all(|row| row["eligible"] == true));
    }

    #[test]
    fn release_group_art_requires_best_effort() {
        let mut item = row("lastfm", "group1", "A", "B");
        item["identity_scope"] = json!("release_group");
        let strict = rank("A", "B", vec![item.clone()], false);
        assert_eq!(strict[0]["eligible"], false);
        let relaxed = rank("A", "B", vec![item], true);
        assert_eq!(relaxed[0]["eligible"], true);
        assert!(text(&relaxed[0], "reason").contains("release"));
    }

    #[test]
    fn provider_metadata_preserves_distinct_ids_and_missing_images() {
        let reply = json!({"results": [
            {"collectionId": 1, "artistName": "A", "collectionName": "B",
             "artworkUrl100": "https://images.example/path/100x100bb.jpg", "trackCount": 12},
            {"collectionId": 2, "artistName": "A", "collectionName": "B", "trackCount": 12}
        ]});
        let rows = itunes_rows(&reply, 1400).unwrap();
        let strict = rank("A", "B", rows.clone(), false);
        assert!(strict.iter().all(|row| row["eligible"] == false));
        let relaxed = rank("A", "B", rows, true);
        assert_eq!(
            relaxed[0]["url"],
            "https://images.example/path/1610x1610bb.jpg"
        );
        assert_eq!(relaxed[0]["eligible"], true);
        assert_eq!(
            itunes_rows(&reply, 600).unwrap()[0]["url"],
            "https://images.example/path/690x690bb.jpg"
        );
    }

    #[test]
    fn deezer_search_sends_plain_album_query_and_rejects_unrelated_results() {
        let request = deezer_request(&Client::new(), "Portishead", "Dummy")
            .build()
            .unwrap();
        assert_eq!(request.url().path(), "/search/album");
        assert_eq!(
            request
                .url()
                .query_pairs()
                .find(|(key, _)| key == "q")
                .unwrap()
                .1,
            "Portishead Dummy"
        );
        let reply = json!({"data": [
            {"id": 109301, "title": "Dummy", "artist": {"name": "Portishead"},
             "cover_xl": "https://images.example/dummy.jpg"},
            {"id": 120989, "title": "Roseland NYC Live", "artist": {"name": "Portishead"},
             "cover_xl": "https://images.example/roseland.jpg"}
        ]});
        let ranked = rank("Portishead", "Dummy", deezer_rows(&reply).unwrap(), false);
        assert_eq!(ranked[0]["release_id"], 109301);
        assert_eq!(ranked[0]["eligible"], true);
        assert_eq!(ranked[1]["eligible"], false);
    }

    #[test]
    fn archive_metadata_keeps_artist_join_phrases_and_uses_release_not_group_art() {
        let reply = json!({"releases": [{
            "id": "87922958-51f0-41d0-9030-a238835f77ed", "title": "Record",
            "artist-credit": [
                {"name": "First Band", "joinphrase": " feat. "},
                {"name": "Second Band", "joinphrase": ""}
            ],
            "status": "Official"
        }]});
        let rows = musicbrainz_rows(&reply, 1000).unwrap();
        let ranked = rank("First Band feat. Second Band", "Record", rows, false);
        assert_eq!(ranked[0]["eligible"], true);
        assert_eq!(
            ranked[0]["url"],
            "https://coverartarchive.org/release/87922958-51f0-41d0-9030-a238835f77ed/front-1200"
        );
    }
}
