//! `main/riot/http.ts`: one place every request goes through.
//!
//! Two TLS rules. The Riot Client on 127.0.0.1 has a self-signed certificate, so checks are off for exactly that
//! address. Every other host is always verified. Errors never carry a URL: Riot's hold tokens.

use futures::future::BoxFuture;
use reqwest::redirect::Policy;
use serde_json::Value;
use std::time::Duration;
use thiserror::Error;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Method {
    Get,
    Head,
    Post,
    Put,
    Delete,
}

/// No `Debug`: headers and bodies hold tokens and cookies.
#[derive(Clone)]
pub struct Request {
    pub method: Method,
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub body: Option<Value>,
    pub timeout: Duration,
    pub follow_redirects: bool,
}

impl Request {
    fn new(method: Method, url: impl Into<String>) -> Self {
        Self { method, url: url.into(), headers: Vec::new(), body: None, timeout: Duration::from_secs(12), follow_redirects: true }
    }
    pub fn get(url: impl Into<String>) -> Self {
        Self::new(Method::Get, url)
    }
    pub fn post(url: impl Into<String>, body: Value) -> Self {
        Self { body: Some(body), ..Self::new(Method::Post, url) }
    }
    pub fn put(url: impl Into<String>, body: Value) -> Self {
        Self { body: Some(body), ..Self::new(Method::Put, url) }
    }
    pub fn with(method: Method, url: impl Into<String>, body: Value) -> Self {
        Self { body: Some(body), ..Self::new(method, url) }
    }
    pub fn header(mut self, name: &str, value: impl Into<String>) -> Self {
        self.headers.push((name.into(), value.into()));
        self
    }
    pub fn headers<'a>(mut self, list: impl IntoIterator<Item = (&'a str, &'a str)>) -> Self {
        self.headers.extend(list.into_iter().map(|(k, v)| (k.to_owned(), v.to_owned())));
        self
    }
    pub fn bearer(self, token: &str) -> Self {
        self.header("Authorization", format!("Bearer {token}"))
    }
    pub fn timeout(self, timeout: Duration) -> Self {
        Self { timeout, ..self }
    }
    /// The redirect is the answer (Riot's authorize page).
    pub fn no_redirects(self) -> Self {
        Self { follow_redirects: false, ..self }
    }
}

/// No `Debug`: a redirect or a body can hold tokens.
#[derive(Clone, Default)]
pub struct Response {
    pub status: u16,
    /// Lower-case names; repeated headers (`set-cookie`) stay apart.
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl Response {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(k, _)| k == name).map(|(_, v)| v.as_str())
    }
    /// The body as JSON, or `null` when it isn't.
    pub fn json(&self) -> Value {
        serde_json::from_slice(&self.body).unwrap_or(Value::Null)
    }
    pub fn is_success(&self) -> bool {
        (200..300).contains(&self.status)
    }
}

/// No answer at all. An HTTP error status is a `Response`.
#[derive(Clone, Debug, Error, PartialEq, Eq)]
pub enum NoAnswer {
    #[error("timed out")]
    Timeout,
    #[error("couldn’t connect")]
    Connect,
    #[error("{0}")]
    Other(String),
}

pub trait Http: Send + Sync {
    fn send(&self, r: Request) -> BoxFuture<'_, Result<Response, NoAnswer>>;
}

pub struct Net {
    internet: reqwest::Client,
    internet_no_redirects: reqwest::Client,
    riot_client: reqwest::Client,
    /// The Riot Client's event socket: an upgrade needs HTTP/1.
    socket: reqwest::Client,
    /// Skin clips: no total time limit, only one on silence.
    clips: reqwest::Client,
}

impl Net {
    pub fn new() -> Result<Self, reqwest::Error> {
        let base = || reqwest::Client::builder().use_rustls_tls().connect_timeout(Duration::from_secs(10)).pool_idle_timeout(Duration::from_secs(30)).pool_max_idle_per_host(4);
        Ok(Self {
            internet: base().build()?,
            internet_no_redirects: base().redirect(Policy::none()).build()?,
            // Never follows a redirect either: that would take the "no checks" client off this PC.
            riot_client: base().no_proxy().danger_accept_invalid_certs(true).redirect(Policy::none()).build()?,
            socket: base().no_proxy().danger_accept_invalid_certs(true).redirect(Policy::none()).http1_only().build()?,
            clips: base().read_timeout(Duration::from_secs(30)).build()?,
        })
    }

    /// A request to upgrade, for the Riot Client on this PC only (the mock speaks plain `http`).
    pub fn local_upgrade(&self, url: &str) -> Option<reqwest::RequestBuilder> {
        is_this_pc(url).then(|| self.socket.get(url))
    }

    fn client_for(&self, r: &Request) -> &reqwest::Client {
        if is_local_riot_client(&r.url) {
            &self.riot_client
        } else if r.follow_redirects {
            &self.internet
        } else {
            &self.internet_no_redirects
        }
    }
}

/// Exactly `https://127.0.0.1`: the only place a self-signed certificate is accepted.
fn is_local_riot_client(url: &str) -> bool {
    url.starts_with("https:") && is_this_pc(url)
}

fn is_this_pc(url: &str) -> bool {
    url::Url::parse(url).is_ok_and(|u| matches!(u.scheme(), "http" | "https") && u.host() == Some(url::Host::Ipv4(std::net::Ipv4Addr::LOCALHOST)))
}

/// Everything through a proxy on this PC, names included, with a connection of its own that is closed afterwards.
/// Certificates are checked as always.
pub fn through(p: &sv_shared::net_route::Proxy) -> Result<std::sync::Arc<dyn Http>, NoAnswer> {
    let host = if p.host.contains(':') { format!("[{}]", p.host) } else { p.host.clone() };
    let proxy = reqwest::Proxy::all(format!("{}://{host}:{}", if p.socks { "socks5h" } else { "http" }, p.port)).map_err(no_answer)?;
    let c = reqwest::Client::builder().use_rustls_tls().connect_timeout(Duration::from_secs(8)).pool_max_idle_per_host(0).proxy(proxy).build().map_err(no_answer)?;
    Ok(std::sync::Arc::new(Through(c)))
}

struct Through(reqwest::Client);

impl Http for Through {
    fn send(&self, r: Request) -> BoxFuture<'_, Result<Response, NoAnswer>> {
        send_with(&self.0, r)
    }
}

impl Http for Net {
    fn send(&self, r: Request) -> BoxFuture<'_, Result<Response, NoAnswer>> {
        send_with(self.client_for(&r), r)
    }
}

fn send_with(client: &reqwest::Client, r: Request) -> BoxFuture<'static, Result<Response, NoAnswer>> {
    let mut req = match r.method {
        Method::Get => client.get(&r.url),
        Method::Head => client.head(&r.url),
        Method::Post => client.post(&r.url),
        Method::Put => client.put(&r.url),
        Method::Delete => client.delete(&r.url),
    }
    .timeout(r.timeout);
    for (k, v) in &r.headers {
        req = req.header(k, v);
    }
    if let Some(b) = &r.body {
        if !r.headers.iter().any(|(k, _)| k.eq_ignore_ascii_case("content-type")) {
            req = req.header("Content-Type", "application/json");
        }
        req = req.body(b.to_string());
    }
    Box::pin(async move {
        let res = req.send().await.map_err(no_answer)?;
        let status = res.status().as_u16();
        let headers = res.headers().iter().map(|(k, v)| (k.as_str().to_owned(), String::from_utf8_lossy(v.as_bytes()).into_owned())).collect();
        let body = res.bytes().await.map_err(no_answer)?.to_vec();
        Ok(Response { status, headers, body })
    })
}

impl crate::clips::Cdn for Net {
    fn get(&self, url: &str, range: Option<String>) -> BoxFuture<'static, Result<crate::clips::Answer, String>> {
        let mut r = self.clips.get(url);
        // Lengths must be the file's own: never a compressed answer.
        r = r.header("Accept-Encoding", "identity");
        if let Some(v) = range {
            r = r.header("Range", v);
        }
        Box::pin(async move {
            let res = r.send().await.map_err(|e| no_answer(e).to_string())?;
            let text = |k: &str| res.headers().get(k).and_then(|v| v.to_str().ok()).map(str::to_owned);
            let (status, length, content_range) = (res.status().as_u16(), text("content-length").and_then(|v| v.parse().ok()), text("content-range"));
            let body = futures::stream::unfold(Some(res), |res| async move {
                let mut res = res?;
                match res.chunk().await {
                    Ok(Some(b)) => Some((Ok(b.to_vec()), Some(res))),
                    Ok(None) => None,
                    Err(e) => Some((Err(no_answer(e).to_string()), None)),
                }
            });
            Ok(crate::clips::Answer { status, length, content_range, body: Box::pin(body) })
        })
    }
}

fn no_answer(e: reqwest::Error) -> NoAnswer {
    if e.is_timeout() {
        NoAnswer::Timeout
    } else if e.is_connect() {
        NoAnswer::Connect
    } else {
        NoAnswer::Other(e.without_url().to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn certificate_checks_are_off_for_the_riot_client_and_nothing_else() {
        assert!(is_local_riot_client("https://127.0.0.1:51234/entitlements/v1/token"));
        for url in [
            "https://auth.riotgames.com/authorize",
            "https://127.0.0.1.evil.example/",
            "https://127.0.0.1@evil.example/",
            "https://localhost:1234/",
            "https://127.0.0.2/",
            "http://127.0.0.1:1234/",
            "nonsense",
        ] {
            assert!(!is_local_riot_client(url), "{url}");
        }
    }
}
