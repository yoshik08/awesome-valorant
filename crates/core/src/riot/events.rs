//! `main/riot/events.ts`: the Riot Client's local event socket, so a popped queue shows at once. It only listens: the
//! subscription is all it ever says. Polling goes on underneath, so losing the socket only costs time.
//!
//! The WebSocket (RFC 6455) is done here over an upgraded request: little of it is needed.

use super::{Lockfile, parse_lockfile};
use crate::files;
use crate::http::Net;
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use std::path::Path;
use std::sync::Mutex;
use std::time::Duration;
use sv_shared::health::Events;
use sv_shared::phase_events::phase_event_uri;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::time::{Instant, sleep, timeout};

const CHECK: Duration = Duration::from_secs(2);
const MAX_TEXT: u64 = 16 * 1024 * 1024;
const TEXT: u8 = 1;
const BINARY: u8 = 2;
const CLOSE: u8 = 8;
const PING: u8 = 9;
const PONG: u8 = 10;

#[derive(Debug, PartialEq)]
enum Message {
    Text(String),
    Ping(Vec<u8>),
    Close,
}

/// The kind and the bytes so far of a message still arriving in fragments.
type Part = Option<(u8, Vec<u8>)>;

/// The next thing the server says; `None`: the connection is over or broken. A ping may arrive between two fragments,
/// so `whole` outlives the call.
async fn read(io: &mut (impl AsyncRead + Unpin), whole: &mut Part) -> Option<Message> {
    loop {
        let (first, second) = (io.read_u8().await.ok()?, io.read_u8().await.ok()?);
        let (fin, op) = (first & 0x80 != 0, first & 0x0f);
        // No extensions were asked for, and a server never masks.
        if first & 0x70 != 0 || second & 0x80 != 0 {
            return None;
        }
        let length = match second {
            126 => u64::from(io.read_u16().await.ok()?),
            127 => io.read_u64().await.ok()?,
            n => u64::from(n),
        };
        let so_far = whole.as_ref().map_or(0, |w| w.1.len() as u64);
        if op >= CLOSE && (!fin || length > 125) || length > MAX_TEXT.saturating_sub(so_far) {
            return None;
        }
        let mut body = Vec::new();
        (&mut *io).take(length).read_to_end(&mut body).await.ok()?;
        if body.len() as u64 != length {
            return None;
        }
        match op {
            CLOSE => return Some(Message::Close),
            PING => return Some(Message::Ping(body)),
            PONG => continue,
            TEXT | BINARY if whole.is_none() => *whole = Some((op, body)),
            0 => whole.as_mut()?.1.extend(body),
            _ => return None,
        }
        if fin {
            match whole.take()? {
                (TEXT, b) => return String::from_utf8(b).ok().map(Message::Text),
                _ => continue,
            }
        }
    }
}

/// One whole frame from this side, masked as a client's must be. Only short ones are ever sent.
async fn write(io: &mut (impl AsyncWrite + Unpin), op: u8, body: &[u8]) -> Option<()> {
    let mut mask = [0u8; 4];
    getrandom::fill(&mut mask).ok()?;
    let mut frame = vec![0x80 | op, 0x80 | u8::try_from(body.len()).ok().filter(|n| *n < 126)?];
    frame.extend(mask);
    frame.extend(body.iter().zip(mask.iter().cycle()).map(|(b, m)| b ^ m));
    io.write_all(&frame).await.ok()?;
    io.flush().await.ok()
}

fn lockfile(file: &Path) -> Option<Lockfile> {
    files::read_bytes(file).ok().and_then(|b| parse_lockfile(&String::from_utf8_lossy(&b)))
}

pub struct RiotEvents(Mutex<Events>);

impl Default for RiotEvents {
    fn default() -> Self {
        Self(Mutex::new(Events::Off))
    }
}

impl RiotEvents {
    pub fn state(&self) -> Events {
        *self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn set(&self, to: Events, told: &impl Fn()) {
        let before = std::mem::replace(&mut *self.0.lock().unwrap_or_else(|e| e.into_inner()), to);
        if before != to {
            told();
        }
    }

    /// Connects while there is a lockfile, again when it changes (the client restarted), and waits longer after each
    /// failure. `moved` hears of every event about the game, `told` of every change of state.
    pub async fn run(&self, file: &Path, net: &Net, moved: impl Fn(), told: impl Fn()) {
        let (mut known, mut retry, mut next) = (None::<Lockfile>, 0u32, Instant::now());
        loop {
            let lock = lockfile(file);
            if lock != known {
                (known, retry, next) = (lock.clone(), 0, Instant::now());
            }
            match lock {
                None => self.set(Events::Off, &told),
                Some(lock) if Instant::now() >= next => {
                    self.set(Events::Connecting, &told);
                    let replaced = async {
                        while lockfile(file) == known {
                            sleep(CHECK).await;
                        }
                    };
                    let talk = async {
                        let Some(mut io) = connect(net, &lock).await else { return };
                        retry = 0;
                        self.set(Events::Connected, &told);
                        log::info!("riot events: connected");
                        listen(&mut io, &moved).await;
                    };
                    tokio::select! {
                        () = replaced => continue,
                        () = talk => {}
                    }
                    next = Instant::now() + Duration::from_secs(1u64 << retry.min(5)).min(Duration::from_secs(30));
                    retry += 1;
                    self.set(Events::Connecting, &told);
                }
                Some(_) => {}
            }
            sleep(CHECK).await;
        }
    }
}

/// The upgraded connection, subscribed.
async fn connect(net: &Net, lock: &Lockfile) -> Option<reqwest::Upgraded> {
    let mut nonce = [0u8; 16];
    getrandom::fill(&mut nonce).ok()?;
    let key = STANDARD.encode(nonce);
    let url = format!("{}://127.0.0.1:{}/", if lock.https { "https" } else { "http" }, lock.port);
    let request = net.local_upgrade(&url)?.basic_auth("riot", Some(&lock.password));
    let request = request.header("Connection", "Upgrade").header("Upgrade", "websocket").header("Sec-WebSocket-Version", "13").header("Sec-WebSocket-Key", &key);
    let answer = timeout(Duration::from_secs(10), request.send()).await.ok()?.ok()?;
    let accept = STANDARD.encode(<sha1::Sha1 as sha1::Digest>::digest(format!("{key}258EAFA5-E914-47DA-95CA-C5AB0DC85B11")));
    if answer.status().as_u16() != 101 || answer.headers().get("sec-websocket-accept").is_none_or(|v| v.as_bytes() != accept.as_bytes()) {
        return None;
    }
    let mut io = answer.upgrade().await.ok()?;
    write(&mut io, TEXT, br#"[5,"OnJsonApiEvent"]"#).await?;
    Some(io)
}

/// Until the server closes or says something broken.
async fn listen(io: &mut (impl AsyncRead + AsyncWrite + Unpin), moved: &impl Fn()) {
    let mut whole = None;
    while let Some(message) = read(io, &mut whole).await {
        match message {
            Message::Text(t) => {
                if phase_event_uri(&t).is_some() {
                    moved();
                }
            }
            Message::Ping(body) => {
                if write(io, PONG, &body).await.is_none() {
                    return;
                }
            }
            Message::Close => {
                _ = write(io, CLOSE, &[]).await;
                return;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn first(bytes: &[u8]) -> Option<Message> {
        read(&mut &bytes[..], &mut None).await
    }

    #[tokio::test]
    async fn reads_whole_and_fragmented_messages_with_a_ping_between() {
        assert_eq!(first(b"\x81\x02hi").await, Some(Message::Text("hi".into())));
        let (mut io, mut whole): (&[u8], _) = (b"\x01\x02he\x89\x01p\x8a\x00\x80\x01y", None);
        assert_eq!(read(&mut io, &mut whole).await, Some(Message::Ping(b"p".to_vec())));
        assert_eq!(read(&mut io, &mut whole).await, Some(Message::Text("hey".into())));
        assert_eq!(first(b"\x88\x00").await, Some(Message::Close));
        let long = [&[0x81, 126, 1, 0][..], &[b'a'; 256]].concat();
        assert_eq!(first(&long).await, Some(Message::Text("a".repeat(256))));
    }

    #[tokio::test]
    async fn a_broken_or_oversized_frame_ends_the_connection() {
        let huge = [&[0x81, 127][..], &(MAX_TEXT + 1).to_be_bytes()].concat();
        for bad in [&b"\x81\x82\0\0\0\0hi"[..], b"\xc1\x00", b"\x80\x00", b"\x09\x00", b"\x81\x05hi", &huge] {
            assert_eq!(first(bad).await, None, "{bad:?}");
        }
    }

    #[tokio::test]
    async fn a_message_split_across_reads_arrives_whole_and_what_is_sent_is_masked() {
        let (mut ours, mut theirs) = tokio::io::duplex(3);
        let server = async {
            for part in [&b"\x81"[..], b"\x05he", b"llo"] {
                theirs.write_all(part).await.unwrap();
                tokio::task::yield_now().await;
            }
        };
        assert_eq!(tokio::join!(async { read(&mut ours, &mut None).await }, server).0, Some(Message::Text("hello".into())));
        let mut sent = [0u8; 8];
        let (wrote, got) = tokio::join!(write(&mut ours, PONG, b"ok"), theirs.read_exact(&mut sent));
        assert!(wrote.is_some() && got.is_ok() && sent[..2] == [0x8a, 0x82]);
        assert_eq!([sent[6] ^ sent[2], sent[7] ^ sent[3]], *b"ok");
    }
}
