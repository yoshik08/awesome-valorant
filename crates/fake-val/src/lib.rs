//! A stand-in for the yoshik.xyz/val Worker on 127.0.0.1, strict where the real one is (val-worker `src/index.ts`):
//! the bearer upload secret, no re-linking of a live account by a stranger, one Add device window at a time, five
//! wrong PINs. It keeps everything in memory and refuses a body with a password in it.

use serde_json::{Value, json};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use sv_shared::val_web::{is_valid_pin, normalize_riot_id};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::task::JoinHandle;

const WINDOW: Duration = Duration::from_secs(600);

#[derive(Default)]
struct Account {
    secret: String,
    /// Names of the cookies in the last key upload. Values are checked and dropped.
    key: Option<Vec<String>>,
    snapshot: Option<Value>,
    uploads: usize,
    epoch: u64,
}

struct Window {
    puuid: String,
    pin: String,
    opened: Instant,
    wrong: u32,
    claimed_at: Option<i64>,
}

#[derive(Default)]
struct State {
    accounts: HashMap<String, Account>,
    windows: HashMap<String, Window>,
    requests: Vec<String>,
    /// Answer the next requests with this status instead.
    failing: Option<u16>,
}

pub struct FakeVal {
    pub base: String,
    state: Arc<Mutex<State>>,
    server: JoinHandle<()>,
}

/// What the fake Worker holds for one account.
#[derive(Clone, Debug, PartialEq)]
pub struct Held {
    pub cookies: Vec<String>,
    pub uploads: usize,
    pub snapshot: Option<Value>,
}

impl FakeVal {
    pub async fn start(port: u16) -> std::io::Result<Self> {
        let listener = TcpListener::bind(("127.0.0.1", port)).await?;
        let base = format!("http://{}", listener.local_addr()?);
        let state = Arc::new(Mutex::new(State::default()));
        let shared = state.clone();
        let server = tokio::spawn(async move {
            while let Ok((socket, _)) = listener.accept().await {
                tokio::spawn(serve(socket, shared.clone()));
            }
        });
        Ok(Self { base, state, server })
    }

    pub fn held(&self, puuid: &str) -> Option<Held> {
        let s = self.state.lock().unwrap();
        s.accounts.get(puuid).map(|a| Held { cookies: a.key.clone().unwrap_or_default(), uploads: a.uploads, snapshot: a.snapshot.clone() })
    }

    pub fn requests(&self) -> Vec<String> {
        self.state.lock().unwrap().requests.clone()
    }

    pub fn fail_with(&self, status: Option<u16>) {
        self.state.lock().unwrap().failing = status;
    }
}

impl Drop for FakeVal {
    fn drop(&mut self) {
        self.server.abort();
    }
}

async fn serve(mut socket: TcpStream, state: Arc<Mutex<State>>) {
    let mut buf = Vec::new();
    let head_end = loop {
        let mut chunk = [0; 8192];
        match socket.read(&mut chunk).await {
            Ok(n) if n > 0 => buf.extend_from_slice(&chunk[..n]),
            _ => return,
        }
        if let Some(i) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            break i + 4;
        }
    };
    let head = String::from_utf8_lossy(&buf[..head_end]).into_owned();
    let header = |name: &str| head.lines().find_map(|l| l.split_once(':').filter(|(k, _)| k.eq_ignore_ascii_case(name)).map(|(_, v)| v.trim().to_owned()));
    let length = header("content-length").and_then(|l| l.parse().ok()).unwrap_or(0);
    while buf.len() < head_end + length {
        let mut chunk = [0; 8192];
        match socket.read(&mut chunk).await {
            Ok(n) if n > 0 => buf.extend_from_slice(&chunk[..n]),
            _ => return,
        }
    }
    let mut first = head.split_whitespace();
    let (method, target) = (first.next().unwrap_or_default(), first.next().unwrap_or("/"));
    let body = serde_json::from_slice(&buf[head_end..]).unwrap_or(Value::Null);
    let secret = header("authorization").and_then(|a| a.strip_prefix("Bearer ").map(str::to_owned)).unwrap_or_default();
    // Riot's support page, for the purchase history.
    let site = if target.starts_with("/en-us/valorant/billing/") {
        let state = if header("cookie").is_some_and(|c| c.contains("ssid=")) { "set" } else { "login_required" };
        Some(("text/html", 200, format!("<title>Purchase history</title><script>window.xsso = {{ state: () => '{state}' }}</script><p>Fake Riot support</p>")))
    } else if target == "/api/v2/auth/login" {
        let signed_in = header("cookie").is_some_and(|c| c.contains("ssid="));
        let who = std::env::var("FAKE_PUUID").unwrap_or("a1b2c3d4-5e6f-4a1b-8c2d-0000000000aa".into());
        Some(if signed_in { ("application/json", 200, json!({ "jwt": "made-up", "user": { "puuid": who } }).to_string()) } else { ("application/json", 401, "{}".into()) })
    } else if target == "/api/v1/sspd/valorant_purchase_history" {
        let ok = header("x-riot-support-token").is_some_and(|t| t == "made-up");
        Some(("application/json", if ok { 200 } else { 401 }, if ok { include_str!("purchases.json").to_owned() } else { "{}".into() }))
    } else {
        None
    };
    if let Some((kind, status, body)) = site {
        state.lock().unwrap().requests.push(format!("{method} {target}"));
        _ = socket.write_all(format!("HTTP/1.1 {status} X\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).as_bytes()).await;
        _ = socket.shutdown().await;
        return;
    }
    let (status, answer) = route(&state, method, target, &body, &secret);
    let answer = answer.to_string();
    let _ = socket.write_all(format!("HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{answer}", answer.len()).as_bytes()).await;
    let _ = socket.shutdown().await;
}

fn has_password(v: &Value) -> bool {
    match v {
        Value::Object(o) => o.iter().any(|(k, v)| k.eq_ignore_ascii_case("password") || has_password(v)),
        Value::Array(a) => a.iter().any(has_password),
        _ => false,
    }
}

fn no(status: u16, error: &str) -> (u16, Value) {
    (status, json!({ "error": error }))
}

fn route(state: &Mutex<State>, method: &str, target: &str, body: &Value, secret: &str) -> (u16, Value) {
    let Ok(u) = url::Url::parse(&format!("http://fake{target}")) else {
        return no(400, "bad request");
    };
    let mut s = state.lock().unwrap();
    s.requests.push(format!("{method} {}", u.path()));
    if let Some(f) = s.failing {
        return no(f, "injected");
    }
    if has_password(body) {
        return no(400, "contains a password field");
    }
    let query = |k: &str| u.query_pairs().find(|(q, _)| q == k).map(|(_, v)| v.into_owned()).unwrap_or_default();
    let puuid = body["puuid"].as_str().map_or_else(|| query("puuid"), str::to_owned);
    let known = s.accounts.get(&puuid).is_some_and(|a| a.secret == secret);
    let ok = json!({ "ok": true });
    match (method, u.path()) {
        ("POST", "/api/link") => {
            let new = body["uploadSecret"].as_str().unwrap_or_default();
            if puuid.is_empty() || new.is_empty() || body["region"].as_str().is_none_or(str::is_empty) {
                return no(400, "bad request");
            }
            if s.accounts.get(&puuid).is_some_and(|a| a.key.is_some()) && !known {
                return no(409, "already linked");
            }
            s.accounts.entry(puuid).or_default().secret = new.into();
            (200, ok)
        }
        // A phone's side of Add device: Riot ID and PIN.
        ("POST", "/api/claim") => {
            let Some(riot) = body["riotId"].as_str().and_then(normalize_riot_id) else {
                return no(400, "Enter your Riot ID like Name#TAG.");
            };
            let pin = body["pin"].as_str().unwrap_or_default();
            let Some(w) = s.windows.get_mut(&riot).filter(|w| w.opened.elapsed() < WINDOW && w.claimed_at.is_none()) else {
                return no(404, "Nothing is waiting for that Riot ID.");
            };
            if w.wrong >= 5 {
                return no(429, "Too many wrong PINs, so that Add device was cancelled.");
            }
            if w.pin != pin {
                w.wrong += 1;
                return no(401, "Wrong PIN.");
            }
            w.claimed_at = Some(1);
            (200, ok)
        }
        _ if !known => no(401, "unauthorized"),
        ("POST", "/api/key") => {
            let names: Vec<String> =
                body["cookies"].as_array().into_iter().flatten().filter(|c| c["value"].as_str().is_some_and(|v| !v.is_empty())).filter_map(|c| c["name"].as_str().map(str::to_owned)).collect();
            if !names.iter().any(|n| n == "ssid") {
                return no(400, "no session cookie");
            }
            let a = s.accounts.entry(puuid).or_default();
            a.key = Some(names);
            a.uploads += 1;
            (
                200,
                json!({ "ok": true, "kept": "desktop", "keyValidUntil": "2027-01-28", "server": { "at": std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64 - 3_600_000), "outcome": "ok", "detail": "fake" } }),
            )
        }
        ("POST", "/api/snapshot") => {
            let snap = &body["snapshot"];
            if snap["puuid"] != puuid.as_str() || !snap["daily"].is_array() || snap["shopDate"].as_str().is_none_or(|d| d.len() != 10) {
                return no(400, "bad snapshot");
            }
            s.accounts.entry(puuid).or_default().snapshot = Some(snap.clone());
            (200, ok)
        }
        ("POST", "/api/device") => {
            let Some(riot) = body["riotId"].as_str().and_then(normalize_riot_id) else {
                return no(400, "That isn’t a Riot ID (Name#Tag).");
            };
            let pin = body["pin"].as_str().unwrap_or_default();
            if !is_valid_pin(pin) {
                return no(400, "The PIN must be 4 digits.");
            }
            if s.windows.get(&riot).is_some_and(|w| w.puuid != puuid && w.claimed_at.is_none()) {
                return no(409, "Another Add device is already open for that Riot ID.");
            }
            s.windows.insert(riot, Window { puuid, pin: pin.into(), opened: Instant::now(), wrong: 0, claimed_at: None });
            (200, ok)
        }
        ("GET", "/api/device") => {
            let w = normalize_riot_id(&query("riotId")).and_then(|r| s.windows.get(&r)).filter(|w| w.puuid == puuid);
            (200, json!({ "pending": w.is_some_and(|w| w.claimed_at.is_none() && w.wrong < 5), "expiresAt": null, "claimedAt": w.and_then(|w| w.claimed_at) }))
        }
        ("POST", "/api/device/cancel") => {
            s.windows.retain(|_, w| w.puuid != puuid);
            (200, ok)
        }
        ("POST", "/api/devices/clear") => {
            s.windows.retain(|_, w| w.puuid != puuid);
            let a = s.accounts.entry(puuid).or_default();
            a.epoch += 1;
            (200, json!({ "ok": true, "sessionEpoch": a.epoch }))
        }
        ("POST", "/api/revoke") => {
            s.accounts.remove(&puuid);
            (200, ok)
        }
        _ => no(404, "not found"),
    }
}
