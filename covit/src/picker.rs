//! COV's public, human-operated picker protocol. This module never fetches artwork.

use anyhow::{Context, Result, bail};
use serde_json::Value;
use std::io::{self, Read, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};
use url::Url;

pub const COV_URL: &str = "https://covers.musichoarders.xyz/";
const ORIGIN: &str = "https://covers.musichoarders.xyz";
const MAX_HEADERS: usize = 8 * 1024;
const MAX_BODY: usize = 64 * 1024;
const MAX_CLIENTS: usize = 32;
const POLL_INTERVAL: Duration = Duration::from_millis(10);
const REQUEST_TIMEOUT: Duration = Duration::from_secs(2);

/// Open COV with an ephemeral loopback receiver and return the first valid user pick.
/// The selection timeout starts once `launch` returns.
pub fn pick(
    params: &[(String, String)],
    launch: impl FnOnce(&str) -> Result<()>,
    timeout: Duration,
) -> Result<Value> {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
        .context("could not start the local COV picker")?;
    listener.set_nonblocking(true)?;
    let port = listener.local_addr()?.port();
    let url = launch_url(params, port)?;
    let (events, selected) = mpsc::channel();
    let (stop, stopped) = mpsc::channel();
    let thread = thread::Builder::new()
        .name("cov-picker".into())
        .spawn(move || {
            if let Err(error) = listen(listener, port, &events, stopped) {
                let _ = events.send(Err(error));
            }
        })?;
    let _worker = Worker {
        stop,
        thread: Some(thread),
    };

    launch(url.as_str()).context("could not open the COV picker in a browser")?;
    match selected.recv_timeout(timeout) {
        Ok(event) => event,
        Err(RecvTimeoutError::Timeout) => bail!("timed out waiting for a COV cover selection"),
        Err(RecvTimeoutError::Disconnected) => bail!("the local COV picker stopped unexpectedly"),
    }
}

fn launch_url(params: &[(String, String)], port: u16) -> Result<Url> {
    let mut url = Url::parse(COV_URL)?;
    let mut query = url.query_pairs_mut();
    for (key, value) in params {
        if matches!(
            key.as_str(),
            "artist" | "album" | "identifier" | "country" | "resolution" | "sources" | "theme"
        ) {
            query.append_pair(key, value);
        }
    }
    let setting = |key: &str, default: &'static str| {
        params
            .iter()
            .rev()
            .find(|(k, v)| k.as_str() == key && !v.is_empty())
            .map_or(default, |(_, value)| value.as_str())
    };
    query.append_pair("remote.port", &port.to_string());
    query.append_pair(
        "remote.agent",
        setting("remote.agent", concat!("covit/", env!("CARGO_PKG_VERSION"))),
    );
    query.append_pair(
        "remote.text",
        setting(
            "remote.text",
            "Using COV — https://covers.musichoarders.xyz/ — click a cover to select it.",
        ),
    );
    drop(query);
    Ok(url)
}

struct Worker {
    stop: Sender<()>,
    thread: Option<JoinHandle<()>>,
}

impl Drop for Worker {
    fn drop(&mut self) {
        let _ = self.stop.send(());
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

struct Client {
    stream: TcpStream,
    request: Vec<u8>,
    opened: Instant,
}

enum Step {
    Pending,
    Close,
    Lifeline,
    Pick(Value),
}

fn listen(
    listener: TcpListener,
    port: u16,
    events: &Sender<Result<Value>>,
    stop: Receiver<()>,
) -> Result<()> {
    let hosts = [format!("localhost:{port}"), format!("127.0.0.1:{port}")];
    let mut pending: Vec<Client> = Vec::new();
    let mut lifelines: Vec<TcpStream> = Vec::new();
    let mut selected = false;
    loop {
        while pending.len() + lifelines.len() < MAX_CLIENTS {
            match listener.accept() {
                Ok((stream, _)) => {
                    stream.set_nonblocking(true)?;
                    pending.push(Client {
                        stream,
                        request: Vec::new(),
                        opened: Instant::now(),
                    });
                }
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => break,
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                Err(error) => return Err(error).context("could not accept a local COV callback"),
            }
        }
        let mut index = 0;
        while index < pending.len() {
            let step = pending[index].poll(&hosts, selected);
            match step {
                Step::Pending => index += 1,
                Step::Close => {
                    pending.swap_remove(index);
                }
                Step::Lifeline => lifelines.push(pending.swap_remove(index).stream),
                Step::Pick(event) => {
                    pending.swap_remove(index);
                    selected = true;
                    let _ = events.send(Ok(event));
                }
            }
        }
        lifelines.retain(|stream| matches!(
            stream.peek(&mut [0]),
            Err(error) if matches!(error.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted)
        ));
        if !matches!(
            stop.recv_timeout(POLL_INTERVAL),
            Err(RecvTimeoutError::Timeout)
        ) {
            // Dropping the open lifelines ends their close-delimited responses.
            return Ok(());
        }
    }
}

impl Client {
    fn poll(&mut self, hosts: &[String], selected: bool) -> Step {
        if self.opened.elapsed() >= REQUEST_TIMEOUT {
            return Step::Close;
        }
        let mut chunk = [0; 4096];
        let count = match self.stream.read(&mut chunk) {
            Ok(0) => return Step::Close,
            Ok(count) => count,
            Err(error)
                if matches!(
                    error.kind(),
                    io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted
                ) =>
            {
                return Step::Pending;
            }
            Err(_) => return Step::Close,
        };
        self.request.extend_from_slice(&chunk[..count]);
        handle_request(&mut self.stream, &self.request, hosts, selected)
    }
}

fn one_header<'a>(headers: &[httparse::Header<'a>], name: &str) -> Option<&'a [u8]> {
    let mut values = headers.iter().filter(|h| h.name.eq_ignore_ascii_case(name));
    let first = values.next()?;
    values.next().is_none().then_some(first.value)
}

fn reply(
    stream: &mut TcpStream,
    status: &str,
    cors: bool,
    extra: &str,
    body: Option<&str>,
) -> bool {
    let cors = if cors { ORIGIN } else { "" };
    let result = (|| -> io::Result<()> {
        write!(
            stream,
            "HTTP/1.1 {status}\r\nConnection: close\r\nCache-Control: no-store\r\n"
        )?;
        if !cors.is_empty() {
            write!(
                stream,
                "Access-Control-Allow-Origin: {cors}\r\nVary: Origin\r\n"
            )?;
        }
        stream.write_all(extra.as_bytes())?;
        if let Some(body) = body {
            write!(
                stream,
                "Content-Type: text/plain; charset=utf-8\r\nContent-Length: {}\r\n\r\n{body}",
                body.len()
            )
        } else {
            stream.write_all(b"\r\n")
        }
    })();
    result.is_ok()
}

fn reject(stream: &mut TcpStream, status: &str, cors: bool, message: &str) -> Step {
    reply(stream, status, cors, "", Some(message));
    Step::Close
}

fn handle_request(stream: &mut TcpStream, input: &[u8], hosts: &[String], selected: bool) -> Step {
    let mut headers = [httparse::EMPTY_HEADER; 40];
    let mut request = httparse::Request::new(&mut headers);
    let offset = match request.parse(input) {
        Ok(httparse::Status::Complete(offset)) if offset <= MAX_HEADERS => offset,
        Ok(httparse::Status::Partial) if input.len() < MAX_HEADERS => return Step::Pending,
        Ok(_) | Err(httparse::Error::TooManyHeaders) => {
            return reject(
                stream,
                "431 Request Header Fields Too Large",
                false,
                "Request headers too large.",
            );
        }
        Err(_) => {
            return reject(
                stream,
                "400 Bad Request",
                false,
                "Malformed callback request.",
            );
        }
    };
    let headers = request.headers;
    if !one_header(headers, "Host").is_some_and(|value| {
        hosts
            .iter()
            .any(|host| value.eq_ignore_ascii_case(host.as_bytes()))
    }) {
        return reject(
            stream,
            "400 Bad Request",
            false,
            "Expected the picker loopback host and port.",
        );
    }
    if one_header(headers, "Origin") != Some(ORIGIN.as_bytes()) {
        return reject(
            stream,
            "403 Forbidden",
            false,
            "Only the official COV origin may send callbacks.",
        );
    }

    let expected = match request.path {
        Some("/lifeline") => "GET",
        Some("/remote/pick") => "POST",
        _ => return reject(stream, "404 Not Found", true, "Unknown COV callback."),
    };
    if request.method == Some("OPTIONS") {
        return preflight(stream, headers, expected);
    }
    if request.method != Some(expected) {
        return reject(
            stream,
            "405 Method Not Allowed",
            true,
            "Unexpected callback method.",
        );
    }
    if expected == "GET" {
        // COV waits for this response body to finish; picks use a separate connection.
        return if reply(stream, "200 OK", true, "", None) {
            Step::Lifeline
        } else {
            Step::Close
        };
    }
    if headers
        .iter()
        .any(|h| h.name.eq_ignore_ascii_case("Transfer-Encoding"))
    {
        return reject(
            stream,
            "400 Bad Request",
            true,
            "Expected a fixed-length JSON body.",
        );
    }
    let Some(length) = one_header(headers, "Content-Length")
        .filter(|value| !value.is_empty() && value.iter().all(u8::is_ascii_digit))
    else {
        return reject(
            stream,
            "400 Bad Request",
            true,
            "Expected a valid Content-Length.",
        );
    };
    let length = length.iter().fold(0usize, |n, digit| {
        n.saturating_mul(10)
            .saturating_add(usize::from(digit - b'0'))
    });
    if length > MAX_BODY {
        return reject(
            stream,
            "413 Content Too Large",
            true,
            "COV callback body is too large.",
        );
    }
    if !one_header(headers, "Content-Type").is_some_and(|value| {
        value
            .split(|b| *b == b';')
            .next()
            .is_some_and(|mime| mime.trim_ascii().eq_ignore_ascii_case(b"application/json"))
    }) {
        return reject(
            stream,
            "415 Unsupported Media Type",
            true,
            "Expected application/json.",
        );
    }
    let Some(body) = input.get(offset..offset + length) else {
        return Step::Pending;
    };
    if input.len() != offset + length {
        return reject(
            stream,
            "400 Bad Request",
            true,
            "Unexpected bytes after the COV callback body.",
        );
    }
    let Some(event) = serde_json::from_slice::<Value>(body)
        .ok()
        .filter(valid_pick)
    else {
        return reject(
            stream,
            "400 Bad Request",
            true,
            "Expected a primary or secondary pick of a public HTTPS cover URL.",
        );
    };
    if selected {
        return reject(
            stream,
            "409 Conflict",
            true,
            "A cover has already been selected.",
        );
    }
    reply(stream, "200 OK", true, "", Some(""));
    Step::Pick(event)
}

fn preflight(stream: &mut TcpStream, headers: &[httparse::Header<'_>], expected: &str) -> Step {
    let allowed_headers = expected == "POST";
    if one_header(headers, "Access-Control-Request-Method") != Some(expected.as_bytes())
        || one_header(headers, "Access-Control-Request-Headers").is_some_and(|names| {
            !names.is_empty()
                && !names.split(|b| *b == b',').all(|name| {
                    allowed_headers && name.trim_ascii().eq_ignore_ascii_case(b"content-type")
                })
        })
    {
        return reject(
            stream,
            "403 Forbidden",
            true,
            "Unexpected COV preflight method or headers.",
        );
    }
    let private = if one_header(headers, "Access-Control-Request-Private-Network") == Some(b"true")
    {
        "Access-Control-Allow-Private-Network: true\r\n"
    } else {
        ""
    };
    let content_type = if allowed_headers {
        "Access-Control-Allow-Headers: Content-Type\r\n"
    } else {
        ""
    };
    let extra = format!("Access-Control-Allow-Methods: {expected}\r\n{content_type}{private}");
    reply(stream, "204 No Content", true, &extra, None);
    Step::Close
}

fn valid_pick(event: &Value) -> bool {
    event.get("type").and_then(Value::as_str) == Some("pick")
        && matches!(
            event.get("action").and_then(Value::as_str),
            Some("primary" | "secondary")
        )
        && event
            .get("bigCoverUrl")
            .and_then(Value::as_str)
            .is_some_and(public_https)
}

// This is a format check, not an assertion that DNS or redirects are safe to fetch.
fn public_https(value: &str) -> bool {
    if !value
        .get(..8)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case("https://"))
        || value
            .chars()
            .any(|ch| ch.is_whitespace() || ch.is_control() || ch == '\\')
    {
        return false;
    }
    let authority = value[8..].split(['/', '?', '#']).next().unwrap_or_default();
    if authority.is_empty() || authority.contains('@') || authority.ends_with(':') {
        return false;
    }
    let Ok(url) = Url::parse(value) else {
        return false;
    };
    let Some(host) = url.domain() else {
        return false;
    };
    let host = host.strip_suffix('.').unwrap_or(host);
    let Some((_, suffix)) = host.rsplit_once('.') else {
        return false;
    };
    host.len() <= 253
        && url.port() != Some(0)
        && !matches!(
            suffix,
            "localhost"
                | "localdomain"
                | "local"
                | "lan"
                | "internal"
                | "home"
                | "corp"
                | "arpa"
                | "test"
                | "invalid"
                | "example"
                | "onion"
                | "alt"
        )
        && host.split('.').all(|label| {
            let label = label.as_bytes();
            label.len() <= 63
                && label.first().is_some_and(u8::is_ascii_alphanumeric)
                && label.last().is_some_and(u8::is_ascii_alphanumeric)
                && label
                    .iter()
                    .all(|b| *b == b'-' || b.is_ascii_alphanumeric())
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::io::{BufRead, BufReader};

    const TEST_TIMEOUT: Duration = Duration::from_secs(2);
    const GOOD: &str = r#"{"type":"pick","action":"secondary","bigCoverUrl":"https://images.example.org/cover.jpg","coverInfo":{"width":1200}}"#;

    fn port(url: &str) -> u16 {
        Url::parse(url)
            .unwrap()
            .query_pairs()
            .find(|(name, _)| name == "remote.port")
            .unwrap()
            .1
            .parse()
            .unwrap()
    }

    fn connect(port: u16) -> TcpStream {
        let stream = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).unwrap();
        stream.set_read_timeout(Some(TEST_TIMEOUT)).unwrap();
        stream
    }

    fn request(port: u16, method: &str, path: &str, headers: &str, body: &str) -> String {
        let mut stream = connect(port);
        write!(stream, "{method} {path} HTTP/1.1\r\n{headers}\r\n{body}").unwrap();
        let mut response = String::new();
        stream.read_to_string(&mut response).unwrap();
        response
    }

    fn post(port: u16, event: &str) -> String {
        request(
            port,
            "POST",
            "/remote/pick",
            &format!(
                "Host: localhost:{port}\r\nOrigin: https://covers.musichoarders.xyz\r\nContent-Type: application/json\r\nContent-Length: {}\r\n",
                event.len()
            ),
            event,
        )
    }

    fn lifeline(port: u16) -> BufReader<TcpStream> {
        let mut stream = connect(port);
        write!(stream, "GET /lifeline HTTP/1.1\r\nHost: localhost:{port}\r\nOrigin: https://covers.musichoarders.xyz\r\n\r\n").unwrap();
        let mut reader = BufReader::new(stream);
        let mut line = String::new();
        reader.read_line(&mut line).unwrap();
        assert!(line.starts_with("HTTP/1.1 200 "), "{line:?}");
        let mut cors = false;
        loop {
            line.clear();
            assert_ne!(reader.read_line(&mut line).unwrap(), 0);
            if line == "\r\n" {
                break;
            }
            cors |= line == "Access-Control-Allow-Origin: https://covers.musichoarders.xyz\r\n";
        }
        assert!(cors);
        reader
    }

    #[test]
    fn pick_replies_while_lifeline_is_pending() -> Result<()> {
        let pairs = [
            ("artist".into(), "Sigur Rós & friends".into()),
            ("remote.port".into(), "1".into()),
        ];
        let mut life = None;
        let event = pick(
            &pairs,
            |url| {
                let parsed = Url::parse(url)?;
                assert_eq!(
                    (parsed.scheme(), parsed.host_str(), parsed.path()),
                    ("https", Some("covers.musichoarders.xyz"), "/")
                );
                let pairs: std::collections::HashMap<_, _> = parsed.query_pairs().collect();
                assert_eq!(pairs["artist"], "Sigur Rós & friends");
                assert!(pairs["remote.text"].contains("https://covers.musichoarders.xyz/"));
                assert!(!pairs["remote.agent"].is_empty());
                let port = port(url);
                assert!(port > 1024);
                let pending = lifeline(port);
                for (path, method, extra) in [
                    ("/lifeline", "GET", ""),
                    (
                        "/remote/pick",
                        "POST",
                        "Access-Control-Request-Headers: content-type\r\n",
                    ),
                ] {
                    let preflight = request(
                        port,
                        "OPTIONS",
                        path,
                        &format!(
                            "Host: localhost:{port}\r\nOrigin: https://covers.musichoarders.xyz\r\nAccess-Control-Request-Method: {method}\r\nAccess-Control-Request-Private-Network: true\r\n{extra}"
                        ),
                        "",
                    );
                    assert!(preflight.starts_with("HTTP/1.1 204 "), "{preflight:?}");
                    assert!(preflight.contains(
                        "Access-Control-Allow-Origin: https://covers.musichoarders.xyz\r\n"
                    ));
                    assert!(
                        preflight.contains(&format!("Access-Control-Allow-Methods: {method}\r\n"))
                    );
                    assert!(preflight.contains("Access-Control-Allow-Private-Network: true\r\n"));
                    if method == "POST" {
                        assert!(
                            preflight
                                .to_ascii_lowercase()
                                .contains("access-control-allow-headers: content-type\r\n")
                        );
                    }
                }
                pending.get_ref().set_nonblocking(true)?;
                assert_eq!(
                    pending.get_ref().peek(&mut [0]).unwrap_err().kind(),
                    io::ErrorKind::WouldBlock
                );
                pending.get_ref().set_nonblocking(false)?;
                life = Some(pending);
                let response = post(port, GOOD);
                assert!(response.starts_with("HTTP/1.1 200 "), "{response:?}");
                assert!(
                    response.contains(
                        "Access-Control-Allow-Origin: https://covers.musichoarders.xyz\r\n"
                    )
                );
                let second = GOOD.replace("secondary", "primary");
                assert!(post(port, &second).starts_with("HTTP/1.1 409 "));
                Ok(())
            },
            TEST_TIMEOUT,
        )?;
        assert_eq!(event, serde_json::from_str::<Value>(GOOD)?);
        assert_eq!(life.unwrap().read(&mut [0])?, 0);
        Ok(())
    }

    #[test]
    fn invalid_callbacks_do_not_consume_the_pick() -> Result<()> {
        let event = pick(
            &[],
            |url| {
                let port = port(url);
                for (headers, status, no_cors) in [
                (format!("Host: localhost:{port}\r\nOrigin: https://covers.musichoarders.xyz.example.org\r\nContent-Length: 1\r\n"), "403", true),
                ("Host: public.example.org\r\nOrigin: https://covers.musichoarders.xyz\r\nContent-Length: 1\r\n".into(), "400", true),
                ("Host: localhost\r\nOrigin: https://covers.musichoarders.xyz\r\nContent-Length: 1\r\n".into(), "400", true),
                (format!("Host: localhost:{port}\r\nOrigin: https://covers.musichoarders.xyz\r\nOrigin: https://example.org\r\nContent-Length: 1\r\n"), "403", true),
                (format!("Host: localhost:{port}\r\nOrigin: https://covers.musichoarders.xyz\r\nContent-Type: application/json\r\nContent-Length: 9999999999999999999999\r\n"), "413", false),
                (format!("Host: localhost:{port}\r\nOrigin: https://covers.musichoarders.xyz\r\nContent-Type: application/json\r\nContent-Length: 32\r\nTransfer-Encoding: chunked\r\n"), "400", false),
            ] {
                let response = request(port, "POST", "/remote/pick", &headers, "");
                assert!(response.starts_with(&format!("HTTP/1.1 {status} ")), "{response:?}");
                assert_eq!(!response.contains("Access-Control-Allow-Origin:"), no_cors);
            }
                for (action, url) in [
                    ("delete", "https://images.example.org/cover.jpg"),
                    ("primary", "http://images.example.org/cover.jpg"),
                    ("primary", "https://localhost/cover.jpg"),
                    ("primary", "https://foo.localhost/cover.jpg"),
                    ("primary", "https://0x7f000001/cover.jpg"),
                    ("primary", "https://[::1]/cover.jpg"),
                    ("primary", "https://user@images.example.org/cover.jpg"),
                    (
                        "primary",
                        "https://images.example.org\\@localhost/cover.jpg",
                    ),
                ] {
                    let invalid = json!({"type":"pick", "action":action, "bigCoverUrl":url});
                    assert!(
                        post(port, &invalid.to_string()).starts_with("HTTP/1.1 400 "),
                        "{invalid}"
                    );
                }
                assert!(post(port, "{").starts_with("HTTP/1.1 400 "));
                assert!(post(port, GOOD).starts_with("HTTP/1.1 200 "));
                Ok(())
            },
            TEST_TIMEOUT,
        )?;
        assert_eq!(event, serde_json::from_str::<Value>(GOOD)?);
        Ok(())
    }

    #[test]
    fn timeout_and_launch_failure_release_listener_and_partial_request() -> Result<()> {
        for fail_launch in [false, true] {
            let (mut life, mut partial, mut bound_port) = (None, None, 0);
            let failure = pick(
                &[],
                |url| {
                    bound_port = port(url);
                    life = Some(lifeline(bound_port));
                    let mut stream = connect(bound_port);
                    write!(stream, "POST /remote/pick HTTP/1.1\r\nHost:")?;
                    partial = Some(stream);
                    if fail_launch {
                        bail!("browser refused");
                    }
                    Ok(())
                },
                Duration::from_millis(30),
            )
            .unwrap_err();
            let message = format!("{failure:#}");
            assert!(
                if fail_launch {
                    message.contains("browser refused")
                } else {
                    message.contains("timed out")
                },
                "{message}"
            );
            assert_eq!(life.unwrap().read(&mut [0])?, 0);
            match partial.unwrap().read(&mut [0]) {
                Ok(0) => (),
                Err(error) if error.kind() == io::ErrorKind::ConnectionReset => (),
                other => panic!("partial request was not closed: {other:?}"),
            }
            let error = TcpStream::connect((Ipv4Addr::LOCALHOST, bound_port)).unwrap_err();
            assert_eq!(error.kind(), io::ErrorKind::ConnectionRefused);
        }
        Ok(())
    }
}
