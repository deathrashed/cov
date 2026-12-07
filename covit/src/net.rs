use anyhow::{Context, Result, bail, ensure};
use reqwest::{blocking::Client, header::LOCATION, redirect::Policy};
use std::io::Read;
use std::net::{IpAddr, SocketAddr, ToSocketAddrs};
use std::time::{Duration, Instant};
use url::Url;

fn public(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(a) => {
            let [x, y, z, _] = a.octets();
            !matches!(x, 0 | 10 | 127 | 224..=255)
                && !(x == 100 && (64..128).contains(&y)
                    || x == 169 && y == 254
                    || x == 172 && (16..32).contains(&y)
                    || x == 192 && (y == 168 || y == 0 || (y, z) == (88, 99))
                    || x == 198 && (y == 18 || y == 19 || (y, z) == (51, 100))
                    || (x, y, z) == (203, 0, 113))
        }
        IpAddr::V6(a) => {
            let s = a.segments();
            s[0] >> 13 == 1
                && s[0] != 0x2002
                && !(s[0] == 0x2001 && (s[1] < 0x200 || s[1] == 0xdb8))
                && s[0] != 0x3fff
        }
    }
}

/// Resolve, check and pin every hop; do not follow a redirect using a previous host's policy.
pub fn get(
    url: &str,
    max_bytes: usize,
    allowed: impl Fn(&Url) -> Result<()>,
) -> Result<(Vec<u8>, Url)> {
    let mut url = Url::parse(url)?;
    let started = Instant::now();
    for _ in 0..6 {
        ensure!(
            url.scheme() == "https"
                && url.port_or_known_default() == Some(443)
                && url.username().is_empty()
                && url.password().is_none(),
            "public HTTPS required"
        );
        allowed(&url)?;
        let host = url.domain().context("expected a public DNS hostname")?;
        let addrs: Vec<SocketAddr> = (host, 443).to_socket_addrs()?.collect();
        ensure!(
            !addrs.is_empty() && addrs.iter().all(|a| public(a.ip())),
            "non-public address rejected"
        );
        let remaining = Duration::from_secs(30)
            .checked_sub(started.elapsed())
            .context("download timed out")?;
        let client = Client::builder()
            .no_proxy()
            .redirect(Policy::none())
            .user_agent("covit/0.1")
            .connect_timeout(Duration::from_secs(5))
            .timeout(remaining)
            .resolve_to_addrs(host, &addrs)
            .build()?;
        let r = client
            .get(url.clone())
            .send()
            .map_err(|e| e.without_url())?;
        if r.status().is_redirection() {
            url = url.join(
                r.headers()
                    .get(LOCATION)
                    .context("missing redirect location")?
                    .to_str()?,
            )?;
            continue;
        }
        let r = r.error_for_status().map_err(|e| e.without_url())?;
        ensure!(
            r.content_length().unwrap_or(0) <= max_bytes as u64,
            "download too large"
        );
        let mut buf = Vec::new();
        r.take(max_bytes as u64 + 1).read_to_end(&mut buf)?;
        ensure!(buf.len() <= max_bytes, "download too large");
        return Ok((buf, url));
    }
    bail!("too many redirects")
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_local_and_transition_addresses() {
        for s in [
            "127.0.0.1",
            "192.168.1.1",
            "100.64.0.1",
            "::ffff:127.0.0.1",
            "2002:7f00:1::",
            "::1",
            "fe80::1",
        ] {
            assert!(!public(s.parse().unwrap()), "{s}");
        }
        assert!(public("1.1.1.1".parse().unwrap()));
    }
}
