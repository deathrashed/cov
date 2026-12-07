//! Opt-in public album pages. COVIT_PAGE_HOSTS and COVIT_IMAGE_HOSTS list exact,
//! comma-separated hostnames you have permission to use. Neither enables COV.
use anyhow::{Context, Result, bail, ensure};
use scraper::{Html, Node, Selector};
use serde_json::{Value, json};
use std::{
    collections::{HashMap, HashSet},
    env,
    ffi::OsString,
    io::{BufRead, BufReader, Read, Write},
    path::{Path, PathBuf},
    process::{Child, ChildStdin, Command, Stdio},
    sync::mpsc::{Receiver, sync_channel},
    thread,
    time::{Duration, Instant},
};
use url::Url;

use crate::net;

const PAGE_MAX: usize = 2 * 1024 * 1024;
const ROBOTS_MAX: usize = 512 * 1024;
const IMAGE_MAX: usize = 32 * 1024 * 1024;

fn public_host(url: &Url) -> Result<&str> {
    ensure!(
        url.scheme() == "https"
            && url.port_or_known_default() == Some(443)
            && url.username().is_empty()
            && url.password().is_none(),
        "only public HTTPS without credentials or a custom port is supported"
    );
    let host = url.domain().context("a public DNS hostname is required")?;
    ensure!(
        host.contains('.')
            && !host.ends_with('.')
            && !host.ends_with(".localhost")
            && !host.ends_with(".local")
            && !host.ends_with(".internal"),
        "local page and image hosts are not supported"
    );
    ensure!(
        host != "musichoarders.xyz" && !host.ends_with(".musichoarders.xyz"),
        "COV does not support automated page or artwork fetches"
    );
    Ok(host)
}

fn listed(host: &str, list: &str) -> bool {
    list.split(',')
        .any(|item| host.eq_ignore_ascii_case(item.trim()))
}

fn allowed_page(url: &Url, list: &str) -> Result<()> {
    let host = public_host(url)?;
    ensure!(listed(host, list), "{host} is not in COVIT_PAGE_HOSTS");
    Ok(())
}

fn allowed_image(url: &Url, page: &Url, list: &str) -> Result<()> {
    let host = public_host(url)?;
    ensure!(
        page.host_str() == Some(host) || listed(host, list),
        "{host} is neither the page host nor in COVIT_IMAGE_HOSTS"
    );
    Ok(())
}

fn same_host(url: &Url, origin: &Url) -> Result<()> {
    ensure!(
        Some(public_host(url)?) == origin.host_str(),
        "cross-origin page redirect or asset rejected"
    );
    Ok(())
}

fn normalized_path(raw: &str) -> String {
    const HEX: &[u8] = b"0123456789ABCDEF";
    let mut out = String::with_capacity(raw.len());
    let mut bytes = raw.bytes().peekable();
    while let Some(mut b) = bytes.next() {
        let mut escaped = false;
        if b == b'%' {
            let mut next = bytes.clone();
            let digits = next.next().and_then(|hi| {
                Some((
                    (hi as char).to_digit(16)?,
                    (next.next()? as char).to_digit(16)?,
                ))
            });
            if let Some((hi, lo)) = digits {
                b = ((hi << 4) | lo) as u8;
                bytes = next;
                escaped = !b.is_ascii_alphanumeric() && !b"-._~".contains(&b);
            } else {
                escaped = true;
            }
        }
        if escaped || !b.is_ascii() {
            out.push('%');
            out.push(HEX[(b >> 4) as usize] as char);
            out.push(HEX[(b & 15) as usize] as char);
        } else {
            out.push(b as char);
        }
    }
    out
}

fn robot_match(pattern: &str, path: &str) -> bool {
    let anchored = pattern.ends_with('$');
    let rule = pattern.strip_suffix('$').unwrap_or(pattern).as_bytes();
    let path = path.as_bytes();
    let (mut r, mut p, mut star) = (0, 0, None);
    loop {
        if r == rule.len() && (!anchored || p == path.len()) {
            return true;
        }
        if rule.get(r) == Some(&b'*') {
            r += 1;
            star = Some((r, p));
        } else if p < path.len() && rule.get(r) == path.get(p) {
            r += 1;
            p += 1;
        } else if let Some((after, consumed)) = star.filter(|&(_, consumed)| consumed < path.len())
        {
            p = consumed + 1;
            r = after;
            star = Some((after, p));
        } else {
            return false;
        }
    }
}

#[derive(Default)]
struct Robots(Vec<(String, bool)>);

impl Robots {
    fn parse(text: &str) -> Result<Self> {
        let mut agents = Vec::new();
        let mut rules = Vec::new();
        let mut groups = Vec::new();
        let mut had_rule = false;
        let mut recognized = false;
        let mut has_content = false;
        for line in text.trim_start_matches('\u{feff}').lines() {
            let line = line.split('#').next().unwrap_or("").trim();
            if line.is_empty() {
                continue;
            }
            has_content = true;
            let Some((key, value)) = line.split_once(':') else {
                continue;
            };
            let value = value.trim();
            match key.trim().to_ascii_lowercase().as_str() {
                "user-agent" if !value.is_empty() => {
                    recognized = true;
                    if had_rule {
                        groups.push((std::mem::take(&mut agents), std::mem::take(&mut rules)));
                        had_rule = false;
                    }
                    agents.push(value.to_ascii_lowercase());
                }
                key @ ("allow" | "disallow") if !agents.is_empty() => {
                    had_rule = true;
                    if value.starts_with('/') {
                        rules.push((normalized_path(value), key == "allow"));
                    }
                }
                "sitemap" => recognized = true,
                _ => {}
            }
        }
        ensure!(
            !text
                .trim_start_matches('\u{feff}')
                .trim_start()
                .starts_with('<')
                && (!has_content || recognized),
            "site did not return recognizable robots.txt"
        );
        groups.push((agents, rules));
        let agent = if groups
            .iter()
            .any(|(names, _)| names.iter().any(|x| x == "covit"))
        {
            "covit"
        } else {
            "*"
        };
        Ok(Self(
            groups
                .into_iter()
                .filter(|(names, _)| names.iter().any(|name| name == agent))
                .flat_map(|(_, rules)| rules)
                .collect(),
        ))
    }

    fn read(origin: &Url) -> Result<Self> {
        let url = origin.join("/robots.txt")?;
        match net::get(url.as_str(), ROBOTS_MAX, |next| same_host(next, origin)) {
            Ok((body, _)) => Self::parse(std::str::from_utf8(&body)?),
            Err(error)
                if matches!(
                    error
                        .downcast_ref::<reqwest::Error>()
                        .and_then(reqwest::Error::status),
                    Some(reqwest::StatusCode::NOT_FOUND | reqwest::StatusCode::GONE)
                ) =>
            {
                Ok(Self::default())
            }
            Err(error) => Err(error).context("could not establish robots.txt permissions"),
        }
    }

    fn allows(&self, url: &Url) -> bool {
        let path = normalized_path(&url[url::Position::BeforePath..url::Position::AfterQuery]);
        self.0
            .iter()
            .filter(|(pattern, _)| robot_match(pattern, &path))
            .max_by_key(|(pattern, allow)| (pattern.len(), *allow))
            .is_none_or(|(_, allow)| *allow)
    }

    fn check(&self, url: &Url) -> Result<()> {
        ensure!(self.allows(url), "robots.txt disallows this resource");
        Ok(())
    }
}

fn text(value: &Value) -> Option<&str> {
    value.as_str().map(str::trim).filter(|s| !s.is_empty())
}

fn typed(value: &Value, want: &str) -> bool {
    let matches = |kind: &Value| {
        text(kind).is_some_and(|s| {
            s.strip_prefix("https://schema.org/")
                .or_else(|| s.strip_prefix("http://schema.org/"))
                .or_else(|| s.strip_prefix("schema:"))
                .unwrap_or(s)
                == want
        })
    };
    value["@type"].as_array().map_or_else(
        || matches(&value["@type"]),
        |types| types.iter().any(matches),
    )
}

fn entries<'a>(node: &'a Value, out: &mut Vec<&'a Value>) {
    if let Some(list) = node.as_array() {
        for item in list {
            entries(item, out);
        }
    } else if node.is_object() {
        out.push(node);
        entries(&node["@graph"], out);
        entries(&node["mainEntity"], out);
        entries(&node["@list"], out);
    }
}

fn values(node: &Value) -> &[Value] {
    node.as_array()
        .map_or_else(|| std::slice::from_ref(node), Vec::as_slice)
}

fn resolved<'a>(node: &'a Value, index: &HashMap<&str, &'a Value>) -> &'a Value {
    if node.as_object().is_some_and(|fields| fields.len() == 1)
        && let Some(found) = text(&node["@id"]).and_then(|id| index.get(id))
    {
        return found;
    }
    node
}

fn candidate_url(base: &Url, value: &str, image_hosts: &str) -> Option<Url> {
    let mut url = base.join(value).ok()?;
    allowed_image(&url, base, image_hosts).ok()?;
    url.set_fragment(None);
    Some(url)
}

fn extract(doc: &Html, page: &Url, image_hosts: &str) -> Vec<Value> {
    let ld = Selector::parse("script[type='application/ld+json' i]").expect("literal selector");
    let data: Vec<Value> = doc
        .select(&ld)
        .filter_map(|script| serde_json::from_str(&script.text().collect::<String>()).ok())
        .collect();
    let mut nodes = Vec::new();
    for node in &data {
        entries(node, &mut nodes);
    }
    let index: HashMap<_, _> = nodes
        .iter()
        .filter_map(|&node| Some((text(&node["@id"])?, node)))
        .collect();
    let mut rows = Vec::new();
    let mut seen = HashSet::new();
    for album in nodes.into_iter().filter(|node| typed(node, "MusicAlbum")) {
        let Some(title) = text(&album["name"]) else {
            continue;
        };
        let artist = values(&album["byArtist"])
            .iter()
            .filter_map(|artist| {
                let artist = resolved(artist, &index);
                text(&artist["name"]).or_else(|| text(artist))
            })
            .collect::<Vec<_>>()
            .join(" & ");
        if artist.is_empty() {
            continue;
        }
        let releases: Vec<_> = values(&album["albumRelease"])
            .iter()
            .map(|node| resolved(node, &index))
            .filter(|node| typed(node, "MusicRelease"))
            .filter_map(|node| text(&node["@id"]))
            .filter_map(|id| page.join(id).ok())
            .filter(|id| same_host(id, page).is_ok())
            .collect();
        let album_id = text(&album["@id"]).and_then(|id| page.join(id).ok());
        let release = releases
            .iter()
            .find(|id| album_id.as_ref() == Some(*id))
            .or_else(|| {
                releases
                    .first()
                    .filter(|first| releases.iter().all(|other| other == *first))
            });
        for image in values(&album["image"]) {
            let image = resolved(image, &index);
            let Some(url) = text(image)
                .or_else(|| text(&image["contentUrl"]))
                .or_else(|| text(&image["url"]))
                .or_else(|| text(&image["@id"]).filter(|id| !id.starts_with('#')))
                .and_then(|url| candidate_url(page, url, image_hosts))
            else {
                continue;
            };
            if !seen.insert((artist.clone(), title, url.clone(), release.cloned())) {
                if release.is_none() {
                    break;
                }
                continue;
            }
            let mut row = json!({
                "source": "page", "url": url.as_str(), "page_url": page.as_str(),
                "artist": artist, "album": title, "identity_verified": true,
            });
            if let Some(release) = release {
                row["release_id"] = json!(release.as_str());
            }
            if let Some(tracks) = album["numTracks"].as_u64() {
                row["track_count"] = json!(tracks);
            }
            if let Some(date) = text(&album["datePublished"]) {
                row["date"] = json!(date);
            }
            rows.push(row);
            // Alternate covers without a shared release ID would read as conflicting editions.
            if release.is_none() {
                break;
            }
        }
    }
    if !rows.is_empty() {
        return rows;
    }

    let meta = Selector::parse("meta[content]").expect("literal selector");
    let mut title = None;
    let mut artist = None;
    let mut images = HashSet::new();
    for tag in doc.select(&meta) {
        let Some(value) = tag.attr("content").map(str::trim).filter(|s| !s.is_empty()) else {
            continue;
        };
        match tag
            .attr("property")
            .or_else(|| tag.attr("name"))
            .unwrap_or("")
            .to_ascii_lowercase()
            .as_str()
        {
            "og:title" if title.is_none() => title = Some(value),
            "music:musician" | "og:music:musician" if artist.is_none() => artist = Some(value),
            "og:image" | "og:image:url" | "og:image:secure_url" => {
                if let Some(url) = candidate_url(page, value, image_hosts)
                    && images.insert(url.clone())
                {
                    rows.push(json!({
                        "source": "page", "url": url.as_str(), "page_url": page.as_str(),
                        "identity_verified": false,
                    }));
                }
            }
            _ => {}
        }
    }
    for row in &mut rows {
        row["artist"] = json!(artist);
        row["album"] = json!(title);
    }
    rows
}

/// Same-origin classic scripts are buffered by the trusted client, never by Chromium.
fn buffer_scripts(
    doc: &mut Html,
    page: &Url,
    robots: &Robots,
    mut fetch: impl FnMut(&Url, usize) -> Result<Vec<u8>>,
) {
    let scripts = Selector::parse("script[src]").expect("literal selector");
    let requested: Vec<_> = doc
        .select(&scripts)
        .filter_map(|script| {
            if !matches!(
                script
                    .attr("type")
                    .unwrap_or("")
                    .trim()
                    .to_ascii_lowercase()
                    .as_str(),
                "" | "text/javascript" | "application/javascript"
            ) {
                return None;
            }
            let src = script.attr("src")?.trim();
            if src.is_empty() {
                return None;
            }
            let url = page.join(src).ok()?;
            same_host(&url, page).ok()?;
            robots.check(&url).ok()?;
            Some((script.id(), url))
        })
        .take(8)
        .collect();
    let mut remaining = 512 * 1024;
    for (id, url) in requested {
        if remaining == 0 {
            break;
        }
        let Ok(body) = fetch(&url, remaining.min(128 * 1024)) else {
            continue;
        };
        remaining -= body.len();
        let Some(mut node) = doc.tree.get_mut(id) else {
            continue;
        };
        let Node::Element(element) = node.value() else {
            continue;
        };
        let Some((_, src)) = element
            .attrs
            .iter_mut()
            .find(|(name, _)| name.local.as_ref() == "src")
        else {
            continue;
        };
        let mut data = String::with_capacity(34 + body.len() * 3);
        data.push_str("data:text/javascript;charset=utf-8,");
        const HEX: &[u8] = b"0123456789ABCDEF";
        for byte in body {
            data.push('%');
            data.push(HEX[(byte >> 4) as usize] as char);
            data.push(HEX[(byte & 15) as usize] as char);
        }
        *src = data.as_str().into();
    }
}

fn on_path(name: &str) -> Option<PathBuf> {
    let paths = env::var_os("PATH")?;
    env::split_paths(&paths)
        .map(|path| path.join(name))
        .find(|path| path.is_file())
}

fn browser_path() -> Result<PathBuf> {
    if let Some(path) = env::var_os("COVIT_BROWSER") {
        return PathBuf::from(path)
            .canonicalize()
            .context("COVIT_BROWSER must name an installed Chromium executable");
    }
    [
        "chromium",
        "chromium-browser",
        "google-chrome",
        "google-chrome-stable",
    ]
    .into_iter()
    .find_map(on_path)
    .or_else(|| {
        [
            "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
            "/Applications/Chromium.app/Contents/MacOS/Chromium",
        ]
        .into_iter()
        .map(PathBuf::from)
        .find(|path| path.is_file())
    })
    .context("install Chromium or set COVIT_BROWSER to its executable path")
}

fn browser_command(chrome: &Path, writable: &Path) -> Result<Command> {
    let mut command = if cfg!(target_os = "macos") {
        // An outer Seatbelt profile prevents Chromium's subprocesses from initializing
        // their own sandbox. Keep the native sandbox and lock egress via browser controls.
        Command::new("/bin/sh")
    } else if cfg!(target_os = "linux") {
        let wrapper = on_path("bwrap").context("offline Chromium requires bubblewrap (bwrap)")?;
        let mut command = Command::new(wrapper);
        command
            .args([
                "--unshare-net",
                "--unshare-pid",
                "--die-with-parent",
                "--new-session",
                "--ro-bind",
                "/",
                "/",
                "--proc",
                "/proc",
                "--dev",
                "/dev",
                "--bind",
            ])
            .arg(writable)
            .arg(writable)
            .args(["--", "/bin/sh"]);
        command
    } else {
        bail!("offline Chromium requires macOS or Linux with bubblewrap");
    };
    let mut profile = OsString::from("--user-data-dir=");
    profile.push(writable.join("profile"));
    // DevTools uses inherited FDs 3/4; no debug port or shared browser session.
    command
        .args([
            "-c",
            r#"exec "$@" 3<&0 4>&1 </dev/null >/dev/null"#,
            "covit-browser",
        ])
        .arg(chrome)
        .args([
            "--headless",
            "--remote-debugging-pipe",
            "--disable-background-networking",
            "--disable-extensions",
            "--disable-component-update",
            "--no-first-run",
            "--no-default-browser-check",
            "--disable-gpu",
            "--disable-dev-shm-usage",
            "--disable-quic",
            "--disable-background-timer-throttling",
            "--force-webrtc-ip-handling-policy=disable_non_proxied_udp",
            "--proxy-server=http://blocked.invalid:9",
            "--proxy-bypass-list=<-loopback>",
            "--host-resolver-rules=MAP * ~NOTFOUND",
        ])
        .arg(profile)
        .arg("about:blank")
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .env("HOME", writable)
        .env("TMPDIR", writable)
        .stdin(Stdio::piped())
        .stderr(Stdio::null())
        .stdout(Stdio::piped());
    Ok(command)
}

struct Browser {
    child: Child,
    input: ChildStdin,
    messages: Receiver<Value>,
    last_id: u64,
    deadline: Instant,
}

impl Browser {
    fn start(chrome: &Path, writable: &Path) -> Result<Self> {
        let mut child = browser_command(chrome, writable)?
            .spawn()
            .context("starting offline Chromium")?;
        let input = child.stdin.take().expect("piped browser input");
        let output = child.stdout.take().expect("piped browser output");
        let (send, messages) = sync_channel(8);
        thread::spawn(move || {
            let mut reader = BufReader::new(output);
            let mut bytes = Vec::new();
            loop {
                bytes.clear();
                if reader
                    .by_ref()
                    .take(16 * 1024 * 1024)
                    .read_until(0, &mut bytes)
                    .is_err()
                    || bytes.pop() != Some(0)
                {
                    break;
                }
                let Ok(message) = serde_json::from_slice(&bytes) else {
                    break;
                };
                if send.send(message).is_err() {
                    break;
                }
            }
        });
        Ok(Self {
            child,
            input,
            messages,
            last_id: 0,
            deadline: Instant::now() + Duration::from_secs(12),
        })
    }

    fn send(&mut self, method: &str, params: Value, session: Option<&str>) -> Result<u64> {
        self.last_id += 1;
        let mut request = json!({"id": self.last_id, "method": method, "params": params});
        if let Some(session) = session {
            request["sessionId"] = json!(session);
        }
        serde_json::to_writer(&mut self.input, &request)?;
        self.input.write_all(&[0])?;
        Ok(self.last_id)
    }

    fn call(&mut self, method: &str, params: Value, session: Option<&str>) -> Result<Value> {
        let id = self
            .send(method, params, session)
            .with_context(|| format!("Chromium {method}"))?;
        loop {
            let remaining = self
                .deadline
                .checked_duration_since(Instant::now())
                .context("offline Chromium timed out")?;
            let mut message = self
                .messages
                .recv_timeout(remaining)
                .with_context(|| format!("waiting for offline Chromium {method}"))?;
            if message["method"] == "Fetch.requestPaused" {
                let request = message["params"]["requestId"]
                    .as_str()
                    .context("missing request ID")?;
                self.send(
                    "Fetch.failRequest",
                    json!({"requestId": request, "errorReason": "BlockedByClient"}),
                    message["sessionId"].as_str(),
                )?;
            } else if message["id"] == id {
                ensure!(
                    message.get("error").is_none(),
                    "offline Chromium rejected {method}"
                );
                return Ok(message["result"].take());
            }
        }
    }
}

impl Drop for Browser {
    fn drop(&mut self) {
        let _ = self.send("Browser.close", json!({}), None);
        for _ in 0..10 {
            if self.child.try_wait().is_ok_and(|status| status.is_some()) {
                return;
            }
            thread::sleep(Duration::from_millis(20));
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn render(html: &str, chrome: &Path) -> Result<String> {
    let dir = tempfile::tempdir()?;
    let mut browser = Browser::start(chrome, &dir.path().canonicalize()?)?;
    let targets = browser.call("Target.getTargets", json!({}), None)?;
    let target = targets["targetInfos"]
        .as_array()
        .and_then(|list| {
            list.iter()
                .find(|t| t["type"] == "page" && t["url"] == "about:blank")
        })
        .and_then(|page| page["targetId"].as_str())
        .context("offline Chromium had no blank page")?;
    let attachment = browser.call(
        "Target.attachToTarget",
        json!({"targetId":target,"flatten":true}),
        None,
    )?;
    let session = Some(
        attachment["sessionId"]
            .as_str()
            .context("missing Chromium session ID")?,
    );
    // Install the deny-all interception before presenting any publisher-controlled data.
    browser.call("Fetch.enable", json!({}), session)?;
    browser.call(
        "Network.emulateNetworkConditions",
        json!({
            "offline": true, "latency": 0, "downloadThroughput": -1, "uploadThroughput": -1,
        }),
        session,
    )?;
    let bootstrap = r#"<!doctype html><meta charset=utf-8>
      <meta http-equiv="Content-Security-Policy"
            content="default-src 'none'; script-src 'unsafe-inline' data:; base-uri 'none'; form-action 'none'">
      <script>
      (() => {
        const report = () => {
          const targets = "script[type='application/ld+json' i],meta[content]";
          const metadata = Array.from(document.querySelectorAll(targets), node => node.outerHTML).join('\n');
          if (metadata.length <= 2097152) parent.postMessage(metadata, '*');
        };
        addEventListener('load', report);
        setInterval(report, 125);
      })();
      </script>"#;
    // Only this trusted outer page can access the DevTools response. The source runs in
    // an opaque-origin frame; it gets neither the real URL nor a file document.
    let script = r#"html => new Promise(resolve => {
        const frame = document.createElement('iframe');
        frame.setAttribute('sandbox', 'allow-scripts');
        let metadata = '';
        addEventListener('message', e => {
          if (e.source === frame.contentWindow && typeof e.data === 'string' && e.data.length <= 2097152)
            metadata = e.data;
        });
        frame.srcdoc = html;
        document.body.append(frame);
        setTimeout(() => resolve(metadata), 1500);
      })"#;
    let expression = format!("({script})({})", json!(format!("{bootstrap}{html}")));
    let mut response = browser.call(
        "Runtime.evaluate",
        json!({
            "expression": expression, "awaitPromise": true, "returnByValue": true,
        }),
        session,
    )?;
    ensure!(
        response.get("exceptionDetails").is_none(),
        "offline Chromium could not render the album document"
    );
    match response["result"]["value"].take() {
        Value::String(html) => Ok(html),
        _ => bail!("offline Chromium returned no metadata snapshot"),
    }
}

pub fn candidates(url: &str, browser: bool) -> Result<Vec<Value>> {
    let page_hosts = env::var("COVIT_PAGE_HOSTS").unwrap_or_default();
    let image_hosts = env::var("COVIT_IMAGE_HOSTS").unwrap_or_default();
    let origin = Url::parse(url)?;
    allowed_page(&origin, &page_hosts)?;
    let chrome = browser.then(browser_path).transpose()?;
    let robots = Robots::read(&origin)?;
    let (data, page) = net::get(origin.as_str(), PAGE_MAX, |next| {
        same_host(next, &origin)?;
        robots.check(next)
    })?;
    let mut doc = Html::parse_document(&String::from_utf8_lossy(&data));
    if let Some(chrome) = chrome {
        buffer_scripts(&mut doc, &page, &robots, |asset, max| {
            net::get(asset.as_str(), max, |next| {
                same_host(next, &page)?;
                robots.check(next)
            })
            .map(|(data, _)| data)
        });
        let rendered = render(&doc.html(), &chrome)?;
        // Retain static data when scripts produced no usable metadata.
        let rows = extract(&Html::parse_document(&rendered), &page, &image_hosts);
        if !rows.is_empty() {
            return Ok(rows);
        }
    }
    Ok(extract(&doc, &page, &image_hosts))
}

pub fn image_bytes(url: &str, page_url: &str) -> Result<Vec<u8>> {
    let page = Url::parse(page_url)?;
    let image = Url::parse(url)?;
    allowed_page(&page, &env::var("COVIT_PAGE_HOSTS").unwrap_or_default())?;
    allowed_image(
        &image,
        &page,
        &env::var("COVIT_IMAGE_HOSTS").unwrap_or_default(),
    )?;
    let robots = Robots::read(&image)?;
    net::get(image.as_str(), IMAGE_MAX, |next| {
        same_host(next, &image)?;
        robots.check(next)
    })
    .map(|(data, _)| data)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn album_graph_resolves_artist_and_image_and_preserves_explicit_release_id() {
        let page = Url::parse("https://label.example/music/record").unwrap();
        let html = r##"
          <meta property="og:image" content="/generic.jpg">
          <script type="application/ld+json">invalid JSON</script>
          <script type="application/ld+json">{
            "@context": "https://schema.org",
            "@graph": [
              {"@type":["Thing","https://schema.org/MusicAlbum"],"name":"Midnight (Live)",
               "byArtist":{"@id":"#artist"},"image":{"@id":"#cover"},
               "albumRelease":{"@type":"MusicRelease","@id":"#live-edition"}},
              {"@id":"#artist","@type":"MusicGroup","name":"The Ensemble"},
              {"@id":"#cover","@type":"ImageObject","contentUrl":"../art.jpg"}
            ]
          }</script>
        "##;
        let rows = extract(&Html::parse_document(html), &page, "");
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0]["url"], "https://label.example/art.jpg");
        assert_eq!(rows[0]["artist"], "The Ensemble");
        assert_eq!(rows[0]["album"], "Midnight (Live)");
        assert_eq!(
            rows[0]["release_id"],
            "https://label.example/music/record#live-edition"
        );
        assert_eq!(rows[0]["identity_verified"], true);
    }

    #[test]
    fn open_graph_is_never_strict_identity_even_with_artist_and_album_hints() {
        let page = Url::parse("https://label.example/album/a").unwrap();
        let html = r#"
          <meta property="og:title" content="A &amp; B">
          <meta property="music:musician" content="Singer">
          <meta property="og:image" content="https://unapproved.example/a.jpg">
          <meta property="og:image:secure_url" content="https://cdn.example/art.jpg">
        "#;
        let doc = Html::parse_document(html);
        assert!(extract(&doc, &page, "").is_empty());
        let rows = extract(&doc, &page, "cdn.example");
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0]["identity_verified"], false);
        assert_eq!(rows[0]["album"], "A & B");
        assert_eq!(rows[0]["artist"], "Singer");
        assert_eq!(rows[0]["url"], "https://cdn.example/art.jpg");
    }

    #[test]
    fn page_and_image_scope_never_permits_cov_or_local_hosts() {
        let page = Url::parse("https://label.example/record").unwrap();
        let configured =
            "label.example, cdn.example, covers.musichoarders.xyz, localhost, secret.local";
        for url in [
            "https://covers.musichoarders.xyz/",
            "https://127.0.0.1/",
            "https://localhost/",
            "https://secret.local/",
            "https://label.example:8443/",
            "https://user:secret@label.example/",
            "http://label.example/",
            "https://label.example.evil.test/",
        ] {
            let url = Url::parse(url).unwrap();
            assert!(allowed_page(&url, configured).is_err(), "{url}");
            assert!(allowed_image(&url, &page, configured).is_err(), "{url}");
        }
        assert!(allowed_page(&page, configured).is_ok());
        assert!(
            allowed_image(
                &Url::parse("https://cdn.example/a.jpg").unwrap(),
                &page,
                configured
            )
            .is_ok()
        );
    }

    #[test]
    fn robots_checks_queries_escapes_anchors_and_named_groups() {
        let robots = Robots::parse("User-agent: *\nDisallow: /ignored\n\nUser-agent: COVIT\nDisallow: /private/*\nAllow: /private/public$\nDisallow: /*?preview=*\n\nUser-agent: covit\nDisallow: /internal").unwrap();
        let allows = |path: &str| {
            robots.allows(&Url::parse(&format!("https://label.example{path}")).unwrap())
        };
        assert!(allows("/ignored"));
        assert!(allows("/private/public"));
        assert!(!allows("/%70rivate/publicity"));
        assert!(!allows("/album?preview=1"));
        assert!(!allows("/internal"));
        assert!(Robots::parse("<html>login required</html>").is_err());
    }

    #[test]
    fn browser_prefetches_only_same_origin_robots_allowed_scripts() {
        let page = Url::parse("https://label.example/record").unwrap();
        let robots = Robots::parse("User-agent: *\nDisallow: /secret.js").unwrap();
        let mut doc = Html::parse_document(
            r#"
          <script src="/bundle.js"></script>
          <script src="/secret.js"></script>
          <script src="https://other.example/asset.js"></script>
        "#,
        );
        buffer_scripts(&mut doc, &page, &robots, |url, _| {
            assert_eq!(url.as_str(), "https://label.example/bundle.js");
            Ok(b"document.title='album'".to_vec())
        });
        let doc = doc.html();
        assert!(doc.contains("data:text/javascript"));
        assert!(!doc.contains("bundle.js"));
    }

    #[test]
    #[ignore = "requires an installed Chromium"]
    fn chromium_executes_offline_fixture() {
        let chrome = browser_path().unwrap();
        let page = Url::parse("https://label.example/record").unwrap();
        let html = r#"
          <script>setTimeout(() => {
              const data = document.createElement('script');
              data.type = 'application/ld+json';
              data.textContent = JSON.stringify({'@type':'MusicAlbum', byArtist:{name:'Act'}, name:'Record', image:'/art.png'});
              document.head.append(data);
          }, 20);</script>
        "#;
        assert!(extract(&Html::parse_document(html), &page, "").is_empty());
        let rendered = render(html, &chrome).unwrap();
        let rows = extract(&Html::parse_document(&rendered), &page, "");
        assert_eq!(rows[0]["album"], "Record");
        assert_eq!(rows[0]["url"], "https://label.example/art.png");
    }
}
