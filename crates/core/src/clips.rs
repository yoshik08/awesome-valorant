//! `main/videoStore.ts`: skin clips, watched while they download and kept once they are whole.
//!
//! They are 1080p H.264, 3-147 MB, and many keep their index at the end, so a first play makes a few requests. One
//! download per clip fills a `.part` file from byte 0, and everyone watching reads from it as it grows: the hover
//! preview, the detail view it opens into and a replay share that one transfer. Seeking past what has arrived asks the
//! CDN for just that part, while the download goes on. When nobody watches any more it finishes in the background, at
//! most two at a time, so sweeping the pointer over a grid can't fetch every clip.
//!
//! Rules: never hold a whole file in memory; never keep an incomplete one; a disk problem never stops playback.
//!
//! Windows' player reads a finished clip from disk, and one still arriving from an address on 127.0.0.1 that only
//! exists while it plays and can't be guessed.

use crate::disk_cache::{DiskCache, Hold};
use crate::time::random_hex;
use futures::future::BoxFuture;
use futures::{Stream, StreamExt};
use sha1::{Digest, Sha1};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, Weak};
use std::time::{Duration, Instant, SystemTime};
use sv_shared::cache::parse_range;
use tokio::io::{AsyncReadExt, AsyncSeekExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::runtime::Handle;
use tokio::sync::watch;

/// Clips finishing with nobody watching.
const DETACHED_MAX: usize = 2;
/// Previews streamed straight through (saving off) at once.
const PREVIEW_MAX: usize = 2;
/// A clip nobody watches steps aside for one somebody waits for, but not so long that the CDN hangs up.
const YIELD: Duration = Duration::from_secs(15);
/// A read this far past what has arrived waits for the download; further is a seek and gets its own request.
const NEAR: u64 = 3 * 1024 * 1024;
const CHUNK: u64 = 256 * 1024;

pub type Body = Pin<Box<dyn Stream<Item = Result<Vec<u8>, String>> + Send>>;

pub struct Answer {
    pub status: u16,
    pub length: Option<u64>,
    pub content_range: Option<String>,
    pub body: Body,
}

/// Where clips come from. Dropping an answer's body ends the transfer.
pub trait Cdn: Send + Sync {
    fn get(&self, url: &str, range: Option<String>) -> BoxFuture<'static, Result<Answer, String>>;
}

type Ask<T> = Box<dyn Fn() -> T + Send + Sync>;

pub struct ClipOptions {
    /// `videos`
    pub dir: PathBuf,
    pub cdn: Arc<dyn Cdn>,
    /// Keep what is watched (the setting, unless Data saver is on).
    pub saving: Ask<bool>,
    /// Clips may be finished with nobody watching (not while Valorant runs).
    pub background: Ask<bool>,
    /// The video half of the cache limit.
    pub max_bytes: Ask<u64>,
    pub index: Option<Arc<DiskCache>>,
    /// A preview has to be watched this long before its clip is finished in the background.
    pub linger: Duration,
    /// Between a preview closing and the detail view it opened asking for the same clip.
    pub handoff: Duration,
}

impl ClipOptions {
    pub const LINGER: Duration = Duration::from_millis(1200);
    pub const HANDOFF: Duration = Duration::from_millis(1500);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stage {
    Starting,
    Running,
    Done,
    Failed,
}

#[derive(Clone, Copy)]
struct Progress {
    stage: Stage,
    received: u64,
}

#[derive(Default)]
struct Watchers {
    readers: usize,
    /// Opened in the detail view, or a preview watched long enough: worth finishing.
    wanted: bool,
    first: Option<Instant>,
    /// When the last reader left.
    left: Option<Instant>,
}

struct Download {
    href: String,
    file: PathBuf,
    total: OnceLock<u64>,
    progress: watch::Sender<Progress>,
    watchers: Mutex<Watchers>,
}

fn part_of(file: &Path) -> PathBuf {
    file.with_extension("mp4.part")
}

impl Download {
    fn now(&self) -> Progress {
        *self.progress.borrow()
    }
    fn watchers(&self) -> MutexGuard<'_, Watchers> {
        self.watchers.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The clip's size once it is known to be one that can be saved; `None`: play it straight through.
    async fn ready(&self) -> Option<u64> {
        _ = self.progress.subscribe().wait_for(|p| p.stage != Stage::Starting).await;
        self.total.get().copied()
    }

    /// Stops it and takes the unfinished file along.
    fn fail(&self) {
        let stopped = self.progress.send_if_modified(|p| {
            let live = !matches!(p.stage, Stage::Done | Stage::Failed);
            if live {
                p.stage = Stage::Failed;
            }
            live
        });
        if stopped {
            _ = std::fs::remove_file(part_of(&self.file));
        }
    }

    /// Opened per read: a finished clip has another name.
    async fn slice(&self, at: u64, n: u64) -> std::io::Result<Vec<u8>> {
        let mut f = match tokio::fs::File::open(part_of(&self.file)).await {
            Ok(f) => f,
            Err(_) => tokio::fs::File::open(&self.file).await?,
        };
        f.seek(std::io::SeekFrom::Start(at)).await?;
        let mut out = Vec::with_capacity(n as usize);
        f.take(n).read_to_end(&mut out).await?;
        Ok(out)
    }
}

/// One reader of a download; dropping it is leaving.
struct Reading(Arc<Clips>, Arc<Download>);

impl Drop for Reading {
    fn drop(&mut self) {
        let (store, d) = (&self.0, &self.1);
        {
            let mut w = d.watchers();
            w.readers -= 1;
            if w.readers > 0 {
                return;
            }
            w.wanted |= w.first.is_some_and(|t| t.elapsed() >= store.o.linger);
            w.left = Some(Instant::now());
        }
        let (weak, d) = (store.me.clone(), d.clone());
        store.rt.spawn(async move {
            let Some(wait) = weak.upgrade().map(|s| s.o.handoff) else { return };
            tokio::time::sleep(wait).await;
            let Some(s) = weak.upgrade() else { return };
            let unwanted = {
                let w = d.watchers();
                w.readers == 0 && (!w.wanted || !(s.o.background)())
            };
            if unwanted {
                s.stop_one(&d);
            }
            s.sweep();
        });
        store.sweep();
    }
}

#[derive(Clone, Debug, Default)]
pub struct ClipRequest {
    pub range: Option<String>,
    /// A muted hover preview.
    pub preview: bool,
    /// Retry after a playback error: the saved copy is suspect.
    pub fresh: bool,
}

pub struct Served {
    pub status: u16,
    /// First byte, last byte, whole size.
    pub range: Option<(u64, u64, u64)>,
    pub length: Option<u64>,
    pub body: Body,
}

impl Served {
    fn empty(status: u16) -> Self {
        Self { status, range: None, length: Some(0), body: futures::stream::empty().boxed() }
    }
    fn part(body: Body, (start, end): (u64, u64), size: u64, partial: bool) -> Self {
        Self { status: if partial { 206 } else { 200 }, range: partial.then_some((start, end, size)), length: Some(end - start + 1), body }
    }
}

struct Preview {
    id: u64,
    href: String,
    stop: watch::Sender<bool>,
}

struct Listed {
    href: String,
    preview: bool,
    fresh: bool,
    closed: watch::Receiver<()>,
}

pub struct Clips {
    me: Weak<Self>,
    o: ClipOptions,
    rt: Handle,
    downloads: Mutex<HashMap<String, Arc<Download>>>,
    previews: Mutex<Vec<Preview>>,
    /// What is being played over 127.0.0.1, by the last part of its address.
    listed: Mutex<HashMap<u64, Listed>>,
    port: OnceLock<Option<u16>>,
    secret: String,
    next: AtomicU64,
    hello: Mutex<Option<std::time::Instant>>,
}

/// What Windows' player opens. Keep it as long as the clip plays.
pub struct ClipSource {
    pub address: String,
    _hold: Option<Hold>,
    _listed: Option<Unlist>,
}

struct Unlist(Weak<Clips>, u64, #[allow(dead_code, reason = "dropping it ends the clip's connections")] watch::Sender<()>);

impl Drop for Unlist {
    fn drop(&mut self) {
        if let Some(s) = self.0.upgrade() {
            lock(&s.listed).remove(&self.1);
        }
    }
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Riot's CDN, valorant-api.com, and Blitz's lineup clips.
fn allowed(href: &str) -> bool {
    url::Url::parse(href).is_ok_and(|u| {
        let h = u.host_str().unwrap_or_default();
        u.scheme() == "https" && (h == "valorant.dyn.riotcdn.net" || h == "valorant-api.com" || h.ends_with(".valorant-api.com") || h == "blitz-cdn-videos.blitz.gg")
    })
}

/// Whole size from a 200, or a 206 that covers the file; `None` when the answer isn't the whole file from the start.
fn whole_size(a: &Answer) -> Option<u64> {
    match a.status {
        200 => a.length,
        206 => {
            let (range, size) = a.content_range.as_deref()?.strip_prefix("bytes ")?.split_once('/')?;
            let (start, end) = range.split_once('-')?;
            let (start, end, size): (u64, u64, u64) = (start.parse().ok()?, end.parse().ok()?, size.parse().ok()?);
            (start == 0 && end + 1 == size).then_some(size)
        }
        _ => None,
    }
    .filter(|n| *n > 0)
}

/// A GET with retries for network errors, 5xx and 429 before the first byte.
async fn upstream(cdn: &dyn Cdn, href: &str, range: Option<String>) -> Result<Answer, String> {
    let mut last = String::new();
    for attempt in 1..=3u64 {
        match cdn.get(href, range.clone()).await {
            Ok(a) if a.status < 500 && a.status != 429 => return Ok(a),
            Ok(a) => last = format!("HTTP {}", a.status),
            Err(e) => last = e,
        }
        if attempt < 3 {
            tokio::time::sleep(Duration::from_millis(300 * attempt * attempt)).await;
        }
    }
    Err(last)
}

impl Clips {
    pub fn new(o: ClipOptions, rt: Handle) -> Arc<Self> {
        Arc::new_cyclic(|me| Self {
            me: me.clone(),
            o,
            rt,
            downloads: Mutex::default(),
            previews: Mutex::default(),
            listed: Mutex::default(),
            port: OnceLock::new(),
            secret: random_hex(16),
            next: AtomicU64::new(1),
            hello: Mutex::default(),
        })
    }

    pub fn file(&self, href: &str) -> PathBuf {
        let key: String = Sha1::digest(href).iter().map(|b| format!("{b:02x}")).collect();
        self.o.dir.join(key + ".mp4")
    }

    /// Transfers running now.
    pub fn active(&self) -> usize {
        lock(&self.downloads).len()
    }

    /// Skins are on screen, so a clip is likely next. Making the connection to Riot's video server takes up to half a
    /// second: one byte of any clip does it beforehand. Once a minute at most, and not when nothing may be saved.
    pub fn say_hello(&self, href: &str) {
        let mut last = lock(&self.hello);
        if !allowed(href) || !(self.o.saving)() || last.is_some_and(|t| t.elapsed() < Duration::from_secs(60)) {
            return;
        }
        *last = Some(std::time::Instant::now());
        let get = self.o.cdn.get(href, Some("bytes=0-0".into()));
        self.rt.spawn(async move {
            if let Ok(a) = get.await {
                // Read to its end: only then the connection is free for the next one. A server that sends all of it instead is left.
                if a.status == 206 {
                    _ = a.body.count().await;
                }
            }
        });
    }

    /// Where the player finds this clip. `None`: not a clip we play.
    pub fn open(&self, href: &str, preview: bool, fresh: bool) -> Option<ClipSource> {
        if !allowed(href) {
            log::warn!("clip from an unexpected host refused");
            return None;
        }
        if preview {
            self.drop_skimmed(href);
        }
        let file = self.file(href);
        if !fresh && self.saved_size(&file).is_some() {
            return Some(ClipSource { address: file.to_string_lossy().into_owned(), _hold: self.o.index.as_ref().map(|i| i.hold(&file)), _listed: None });
        }
        let Some(port) = *self.port.get_or_init(|| self.listen().inspect_err(|e| log::error!("clips: {e}")).ok()) else {
            // Not even an address on this PC: played straight from the CDN, not kept.
            return Some(ClipSource { address: href.into(), _hold: None, _listed: None });
        };
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        let (close, closed) = watch::channel(());
        lock(&self.listed).insert(id, Listed { href: href.into(), preview, fresh, closed });
        Some(ClipSource { address: format!("http://127.0.0.1:{port}/{}/{id}.mp4", self.secret), _hold: None, _listed: Some(Unlist(self.me.clone(), id, close)) })
    }

    /// The size of a whole saved clip, now the most recently used one. One cut short outside the app is removed.
    fn saved_size(&self, file: &Path) -> Option<u64> {
        let size = std::fs::metadata(file).ok()?.len();
        if size == 0 || self.o.index.as_ref().and_then(|i| i.size(file)).is_some_and(|n| n != size) {
            _ = std::fs::remove_file(file);
            return None;
        }
        if let Some(i) = &self.o.index {
            i.touch(file);
        }
        // The index is rebuilt from this if it's lost.
        _ = std::fs::File::options().append(true).open(file).and_then(|f| f.set_modified(SystemTime::now()));
        Some(size)
    }

    fn someone_waits(&self, than: &Arc<Download>) -> bool {
        lock(&self.downloads).values().any(|d| !Arc::ptr_eq(d, than) && d.now().stage != Stage::Done && d.watchers().readers > 0)
    }

    fn stop_one(&self, d: &Arc<Download>) {
        d.fail();
        self.forget(d);
    }

    fn forget(&self, d: &Arc<Download>) {
        let mut all = lock(&self.downloads);
        if all.get(&d.href).is_some_and(|x| Arc::ptr_eq(x, d)) {
            all.remove(&d.href);
        }
    }

    /// The pointer is on another skin now: previews nobody lingered on stop at once instead of after the handoff.
    fn drop_skimmed(&self, href: &str) {
        let skimmed: Vec<_> = lock(&self.downloads)
            .values()
            .filter(|d| {
                d.href != href && {
                    let w = d.watchers();
                    w.readers == 0 && !w.wanted
                }
            })
            .cloned()
            .collect();
        skimmed.iter().for_each(|d| self.stop_one(d));
        lock(&self.previews).retain(|p| {
            p.href == href || {
                _ = p.stop.send(true);
                false
            }
        });
    }

    /// Too many clips finishing unseen: the ones left longest ago stop.
    fn sweep(&self) {
        let mut idle: Vec<_> = lock(&self.downloads)
            .values()
            .filter_map(|d| {
                let w = d.watchers();
                (w.readers == 0).then_some(w.left?).map(|t| (t, d.clone()))
            })
            .collect();
        idle.sort_by_key(|i| i.0);
        let extra = idle.len().saturating_sub(DETACHED_MAX);
        idle.iter().take(extra).for_each(|(_, d)| self.stop_one(d));
    }

    /// Clear cache, quit: unfinished downloads stop and take their files with them.
    pub fn stop(&self) {
        let all: Vec<_> = lock(&self.downloads).drain().map(|(_, d)| d).collect();
        all.iter().for_each(|d| d.fail());
    }

    fn begin(self: &Arc<Self>, href: &str) -> Arc<Download> {
        let d = Arc::new(Download {
            href: href.into(),
            file: self.file(href),
            total: OnceLock::new(),
            progress: watch::Sender::new(Progress { stage: Stage::Starting, received: 0 }),
            watchers: Mutex::default(),
        });
        let (s, job) = (self.clone(), d.clone());
        self.rt.spawn(async move {
            let mut stopped = job.progress.subscribe();
            let done = tokio::select! {
                r = s.fill(&job) => r,
                _ = stopped.wait_for(|p| p.stage == Stage::Failed) => Ok(false),
            };
            match done {
                Ok(true) => {
                    if let (Some(i), Some(total)) = (&s.o.index, job.total.get()) {
                        i.wrote(&job.file, *total);
                    }
                }
                Ok(false) => {}
                Err(e) => log::warn!("clip not saved: {e}"),
            }
            job.fail();
            if job.now().stage == Stage::Failed {
                // Again, now that nothing writes to it any more.
                _ = tokio::fs::remove_file(part_of(&job.file)).await;
            }
            s.forget(&job);
        });
        d
    }

    /// Downloads the clip. `Ok(false)`: it can't be saved (unknown or too large size, not an MP4).
    async fn fill(self: &Arc<Self>, d: &Arc<Download>) -> Result<bool, String> {
        let mut a = upstream(&*self.o.cdn, &d.href, Some("bytes=0-".into())).await?;
        let Some(total) = whole_size(&a).filter(|n| *n <= (self.o.max_bytes)()) else { return Ok(false) };
        let first = a.body.next().await.unwrap_or_else(|| Err("nothing came".into()))?;
        // An MP4 starts with a box named ftyp: an error page answered with 200 must never become a saved clip.
        if first.get(4..8) != Some(b"ftyp") {
            return Ok(false);
        }
        let disk = |e: std::io::Error| e.to_string();
        tokio::fs::create_dir_all(&self.o.dir).await.map_err(disk)?;
        let part = part_of(&d.file);
        let mut f = tokio::fs::File::create(&part).await.map_err(disk)?;
        let mut next = Some(first);
        let mut received = 0;
        while let Some(chunk) = next {
            f.write_all(&chunk).await.map_err(disk)?;
            f.flush().await.map_err(disk)?;
            received += chunk.len() as u64;
            _ = d.total.set(total);
            d.progress.send_modify(|p| {
                if p.stage != Stage::Failed {
                    *p = Progress { stage: Stage::Running, received };
                }
            });
            // Not reading makes the CDN pause, so the clip under the pointer gets the whole connection.
            let from = Instant::now();
            while d.watchers().readers == 0 && self.someone_waits(d) && from.elapsed() < YIELD {
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
            next = a.body.next().await.transpose()?;
        }
        if received != total {
            return Err(format!("got {received} of {total} bytes"));
        }
        drop(f);
        // Every byte is there. Windows may refuse for a moment while someone reads it.
        let mut attempt = 0;
        while let Err(e) = tokio::fs::rename(&part, &d.file).await {
            attempt += 1;
            if attempt > 20 {
                return Err(e.to_string());
            }
            tokio::time::sleep(Duration::from_millis(100 * attempt)).await;
        }
        d.progress.send_modify(|p| p.stage = Stage::Done);
        Ok(true)
    }

    /// Answers a player's request, like the CDN would.
    pub async fn serve(self: &Arc<Self>, href: &str, r: ClipRequest) -> Served {
        let file = self.file(href);
        if r.preview {
            self.drop_skimmed(href);
        }
        if r.fresh {
            let s = self.direct(href, &r, None).await;
            if s.status >= 300 {
                return self.saved(&file, r.range.as_deref()).await.unwrap_or(s);
            }
            // The suspect copy goes only once the CDN has answered.
            if std::fs::remove_file(&file).is_ok()
                && let Some(i) = &self.o.index
            {
                i.gone(&file);
            }
            return s;
        }
        if let Some(s) = self.saved(&file, r.range.as_deref()).await {
            return s;
        }
        let from_start = r.range.as_deref().is_none_or(|r| r.starts_with("bytes=0-"));
        let (d, new) = {
            let mut all = lock(&self.downloads);
            match all.get(href) {
                Some(d) => (Some(d.clone()), false),
                None if from_start && (self.o.saving)() => {
                    let d = self.begin(href);
                    all.insert(href.into(), d.clone());
                    (Some(d), true)
                }
                None => (None, false),
            }
        };
        if let Some(d) = d {
            {
                let mut w = d.watchers();
                w.readers += 1;
                w.wanted |= !r.preview;
                w.first.get_or_insert_with(Instant::now);
                w.left = None;
            }
            let reading = Reading(self.clone(), d.clone());
            if new {
                self.sweep();
            }
            if let Some(total) = d.ready().await {
                let want = match &r.range {
                    None => Some((0, total - 1)),
                    Some(v) => parse_range(v, total),
                };
                let Some(want) = want else { return Served { range: Some((0, 0, total)), ..Served::empty(416) } };
                let p = d.now();
                if p.stage == Stage::Done || want.0 <= p.received + NEAR {
                    return Served::part(self.follow(reading, want), want, total, r.range.is_some());
                }
                // A seek ahead of the download: just that part, while the clip keeps arriving.
                return self.direct(href, &r, Some(reading)).await;
            }
        }
        self.direct(href, &r, None).await
    }

    async fn saved(&self, file: &Path, range: Option<&str>) -> Option<Served> {
        let size = self.saved_size(file)?;
        let want = match range {
            None => (0, size - 1),
            Some(r) => match parse_range(r, size) {
                Some(w) => w,
                None => return Some(Served { range: Some((0, 0, size)), ..Served::empty(416) }),
            },
        };
        let hold = self.o.index.as_ref().map(|i| i.hold(file));
        let mut f = tokio::fs::File::open(file).await.ok()?;
        f.seek(std::io::SeekFrom::Start(want.0)).await.ok()?;
        let body = futures::stream::unfold((f.take(want.1 - want.0 + 1), hold), |(mut f, hold)| async move {
            let mut b = Vec::with_capacity(CHUNK as usize);
            match (&mut f).take(CHUNK).read_to_end(&mut b).await {
                Ok(0) => None,
                Ok(_) => Some((Ok(b), (f, hold))),
                Err(e) => Some((Err(e.to_string()), (f, hold))),
            }
        });
        Some(Served::part(body.boxed(), want, size, range.is_some()))
    }

    /// Reads the growing file. If saving breaks (a full disk), the rest comes from the CDN and the player never notices.
    fn follow(&self, reading: Reading, (start, end): (u64, u64)) -> Body {
        struct Follow {
            reading: Reading,
            cdn: Arc<dyn Cdn>,
            at: u64,
            end: u64,
            rest: Option<Body>,
            broken: bool,
        }
        let f = Follow { reading, cdn: self.o.cdn.clone(), at: start, end, rest: None, broken: false };
        futures::stream::unfold(f, |mut f| async move {
            let d = f.reading.1.clone();
            let mut news = d.progress.subscribe();
            while !f.broken && f.at <= f.end {
                if let Some(rest) = &mut f.rest {
                    let got = rest.next().await.unwrap_or_else(|| Err("clip ended early".into()));
                    f.broken = got.is_err();
                    f.at += got.as_ref().map_or(0, |b| b.len() as u64);
                    return Some((got, f));
                }
                let p = *news.borrow_and_update();
                let ready = p.received.min(f.end + 1).saturating_sub(f.at);
                if ready > 0 && p.stage != Stage::Failed {
                    let got = d.slice(f.at, ready.min(CHUNK)).await.unwrap_or_default();
                    if !got.is_empty() {
                        f.at += got.len() as u64;
                        return Some((Ok(got), f));
                    }
                }
                if p.stage == Stage::Failed || (p.stage == Stage::Done && ready > 0) {
                    match upstream(&*f.cdn, &d.href, Some(format!("bytes={}-{}", f.at, f.end))).await {
                        Ok(a) if a.status == 206 || (a.status == 200 && f.at == 0) => f.rest = Some(a.body),
                        Ok(a) => {
                            f.broken = true;
                            return Some((Err(format!("HTTP {}", a.status)), f));
                        }
                        Err(e) => {
                            f.broken = true;
                            return Some((Err(e), f));
                        }
                    }
                } else if ready == 0 {
                    _ = news.changed().await;
                } else {
                    // The file was just renamed: look again.
                    tokio::time::sleep(Duration::from_millis(10)).await;
                }
            }
            None
        })
        .boxed()
    }

    /// Straight through: saving is off, the clip is too big to keep, or a seek past the download.
    async fn direct(&self, href: &str, r: &ClipRequest, reading: Option<Reading>) -> Served {
        struct Listing(Weak<Clips>, u64);
        impl Drop for Listing {
            fn drop(&mut self) {
                if let Some(s) = self.0.upgrade() {
                    lock(&s.previews).retain(|p| p.id != self.1);
                }
            }
        }
        let (stop, mut stopped) = watch::channel(false);
        let mut own = Some(stop);
        let listing = (r.preview && reading.is_none()).then(|| {
            let id = self.next.fetch_add(1, Ordering::Relaxed);
            let mut all = lock(&self.previews);
            // A preview already hovered away from must not hog the connection.
            while all.len() >= PREVIEW_MAX {
                _ = all.remove(0).stop.send(true);
            }
            all.push(Preview { id, href: href.into(), stop: own.take().expect("just made") });
            Listing(self.me.clone(), id)
        });
        let up = tokio::select! {
            a = upstream(&*self.o.cdn, href, r.range.clone()) => a,
            _ = stopped.wait_for(|s| *s) => return Served::empty(499),
        };
        let a = match up {
            Ok(a) if (200..300).contains(&a.status) => a,
            Ok(a) => return Served::empty(if a.status == 404 { 404 } else { 502 }),
            Err(e) => {
                log::warn!("clip stream failed: {e}");
                return Served::empty(502);
            }
        };
        let range = a.content_range.as_deref().and_then(|c| {
            let (r, size) = c.strip_prefix("bytes ")?.split_once('/')?;
            let (s, e) = r.split_once('-')?;
            Some((s.parse().ok()?, e.parse().ok()?, size.parse().ok()?))
        });
        // The guards live as long as the body.
        let body = futures::stream::unfold((a.body, stopped, (own, listing, reading)), |(mut body, mut stopped, guards)| async move {
            let next = tokio::select! {
                n = body.next() => n?,
                _ = stopped.wait_for(|s| *s) => return None,
            };
            Some((next, (body, stopped, guards)))
        });
        Served { status: a.status, range, length: a.length, body: body.boxed() }
    }

    // ---- the address on 127.0.0.1 ----

    fn listen(&self) -> std::io::Result<u16> {
        let l = std::net::TcpListener::bind(("127.0.0.1", 0))?;
        l.set_nonblocking(true)?;
        let port = l.local_addr()?.port();
        let _in = self.rt.enter();
        let l = TcpListener::from_std(l)?;
        let weak = self.me.clone();
        self.rt.spawn(async move {
            loop {
                let Ok((c, _)) = l.accept().await else {
                    tokio::time::sleep(Duration::from_millis(50)).await;
                    continue;
                };
                let Some(s) = weak.upgrade() else { return };
                tokio::spawn(async move {
                    // The player hangs up whenever it likes.
                    _ = s.answer(c).await;
                });
            }
        });
        Ok(port)
    }

    async fn answer(self: Arc<Self>, mut c: TcpStream) -> std::io::Result<()> {
        let mut head = Vec::new();
        while !head.windows(4).any(|w| w == b"\r\n\r\n") {
            if head.len() > 16 * 1024 || (&mut c).take(4096).read_buf(&mut head).await? == 0 {
                return Ok(());
            }
        }
        let head = String::from_utf8_lossy(&head).into_owned();
        let mut lines = head.split("\r\n");
        let mut first = lines.next().unwrap_or_default().split(' ');
        let (method, path) = (first.next().unwrap_or_default(), first.next().unwrap_or_default());
        let range = lines.filter_map(|l| l.split_once(':')).find(|(k, _)| k.eq_ignore_ascii_case("range")).map(|(_, v)| v.trim().to_owned());
        let id = path.strip_prefix('/').and_then(|p| p.strip_prefix(self.secret.as_str())).and_then(|p| p.strip_prefix('/')?.strip_suffix(".mp4")?.parse::<u64>().ok());
        let found = id.and_then(|id| lock(&self.listed).get(&id).map(|l| (l.href.clone(), ClipRequest { range, preview: l.preview, fresh: l.fresh }, l.closed.clone())));
        let Some((href, ask, mut closed)) = found.filter(|_| matches!(method, "GET" | "HEAD")) else {
            return c.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").await;
        };
        let play = async {
            let mut s = self.serve(&href, ask).await;
            let mut out = format!("HTTP/1.1 {} -\r\nContent-Type: video/mp4\r\nAccept-Ranges: bytes\r\nConnection: close\r\n", s.status);
            if let Some(n) = s.length {
                out += &format!("Content-Length: {n}\r\n");
            }
            match s.range {
                Some((_, _, size)) if s.status == 416 => out += &format!("Content-Range: bytes */{size}\r\n"),
                Some((a, b, size)) => out += &format!("Content-Range: bytes {a}-{b}/{size}\r\n"),
                None => {}
            }
            c.write_all((out + "\r\n").as_bytes()).await?;
            if method == "GET" {
                while let Some(b) = s.body.next().await {
                    c.write_all(&b.map_err(std::io::Error::other)?).await?;
                }
            }
            c.shutdown().await
        };
        tokio::select! {
            r = play => r,
            // The clip was closed.
            _ = closed.changed() => Ok(()),
        }
    }
}

/// `tests/videoStore.test.ts`
#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::TempDir;

    const SIZE: usize = 900_000;
    fn clip() -> Vec<u8> {
        let mut c: Vec<u8> = (0..SIZE).map(|i| ((i * 31) % 251) as u8).collect();
        c[..8].copy_from_slice(b"\0\0\0\x18ftyp");
        c
    }
    fn url(n: usize) -> String {
        format!("https://valorant.dyn.riotcdn.net/x/{n}.mp4")
    }

    #[derive(Clone, Copy, PartialEq)]
    enum Mode {
        Ok,
        /// Breaks off half way when asked for the whole clip.
        Cut,
        Html,
        Down,
        Gone,
    }

    struct Fake {
        clip: Vec<u8>,
        hits: Mutex<Vec<String>>,
        mode: Mutex<Mode>,
        pace: Duration,
    }

    impl Fake {
        fn new(clip: Vec<u8>, pace_ms: u64) -> Arc<Self> {
            Arc::new(Self { clip, hits: Mutex::default(), mode: Mutex::new(Mode::Ok), pace: Duration::from_millis(pace_ms) })
        }
        fn is(&self, m: Mode) {
            *self.mode.lock().unwrap() = m;
        }
        fn hits(&self) -> Vec<String> {
            self.hits.lock().unwrap().clone()
        }
    }

    impl Cdn for Fake {
        fn get(&self, _: &str, range: Option<String>) -> BoxFuture<'static, Result<Answer, String>> {
            let range = range.unwrap_or_default();
            self.hits.lock().unwrap().push(range.clone());
            let mode = *self.mode.lock().unwrap();
            let plain = |status, b: Vec<u8>| Ok(Answer { status, length: Some(b.len() as u64), content_range: None, body: futures::stream::iter([Ok(b)]).boxed() });
            let r = match mode {
                Mode::Down => Err("offline".into()),
                Mode::Gone => plain(404, vec![]),
                Mode::Html => plain(200, b"<html>captive portal</html>".repeat(20)),
                _ => {
                    let size = self.clip.len() as u64;
                    let (a, b) = parse_range(&range, size).unwrap_or((0, size - 1));
                    let stop = if mode == Mode::Cut && range == "bytes=0-" { size / 2 } else { b + 1 };
                    let pieces: Vec<Vec<u8>> = self.clip[a as usize..stop as usize].chunks(60_000.max(self.clip.len() / 40)).map(<[u8]>::to_vec).collect();
                    let pace = self.pace;
                    let body = futures::stream::iter(pieces).then(move |p| async move {
                        tokio::time::sleep(pace).await;
                        Ok(p)
                    });
                    Ok(Answer { status: 206, length: Some(b - a + 1), content_range: Some(format!("bytes {a}-{b}/{size}")), body: body.boxed() })
                }
            };
            Box::pin(futures::future::ready(r))
        }
    }

    fn store(d: &TempDir, cdn: &Arc<Fake>, change: impl FnOnce(&mut ClipOptions)) -> Arc<Clips> {
        let ms = Duration::from_millis;
        let mut o = ClipOptions {
            dir: d.path().join("videos"),
            cdn: cdn.clone(),
            saving: Box::new(|| true),
            background: Box::new(|| true),
            max_bytes: Box::new(|| 1 << 30),
            index: None,
            linger: ms(60),
            handoff: ms(60),
        };
        change(&mut o);
        Clips::new(o, Handle::current())
    }
    fn ask(range: &str, preview: bool) -> ClipRequest {
        ClipRequest { range: Some(range.into()), preview, fresh: false }
    }
    async fn bytes(mut s: Served) -> Vec<u8> {
        let mut out = Vec::new();
        while let Some(b) = s.body.next().await {
            out.extend(b.expect("every byte arrives"));
        }
        out
    }
    fn files(d: &TempDir) -> Vec<String> {
        let mut f: Vec<_> = std::fs::read_dir(d.path().join("videos")).into_iter().flatten().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        f.sort();
        f
    }
    async fn until(what: &str, f: impl Fn() -> bool) {
        for _ in 0..500 {
            if f() {
                return;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("never: {what}");
    }

    #[tokio::test]
    async fn plays_and_keeps_the_whole_clip_then_asks_the_cdn_for_nothing() {
        let (d, cdn) = (TempDir::new("clips"), Fake::new(clip(), 0));
        let s = store(&d, &cdn, |_| {});
        let r = s.serve(&url(1), ask("bytes=0-", false)).await;
        assert_eq!((r.status, r.range), (206, Some((0, SIZE as u64 - 1, SIZE as u64))));
        assert!(bytes(r).await == clip());
        let name = s.file(&url(1)).file_name().unwrap().to_string_lossy().into_owned();
        until("saved", || files(&d) == [name.clone()]).await;
        // A new process, no network at all.
        cdn.is(Mode::Down);
        let n = cdn.hits().len();
        let s = store(&d, &cdn, |_| {});
        assert!(bytes(s.serve(&url(1), ask("bytes=0-", true)).await).await == clip());
        let seek = s.serve(&url(1), ask("bytes=500000-500099", false)).await;
        assert!(seek.status == 206 && bytes(seek).await == clip()[500_000..500_100]);
        assert_eq!(cdn.hits().len(), n);
        // The player gets the file itself.
        assert!(s.open(&url(1), true, false).unwrap().address.ends_with(&name));
    }

    #[tokio::test]
    async fn a_preview_and_the_detail_view_it_opens_share_one_transfer() {
        let (d, cdn) = (TempDir::new("clips"), Fake::new(clip(), 5));
        let s = store(&d, &cdn, |_| {});
        let mut preview = s.serve(&url(1), ask("bytes=0-", true)).await;
        preview.body.next().await;
        let detail = s.serve(&url(1), ask("bytes=0-", false)).await;
        drop(preview);
        assert!(bytes(detail).await == clip());
        assert_eq!(cdn.hits().len(), 1);
    }

    #[tokio::test]
    async fn sweeping_over_a_grid_saves_nothing_and_leaves_no_transfer() {
        let (d, cdn) = (TempDir::new("clips"), Fake::new(clip(), 20));
        let s = store(&d, &cdn, |o| o.linger = Duration::from_secs(5));
        for i in 0..12 {
            let mut r = s.serve(&url(i), ask("bytes=0-", true)).await;
            r.body.next().await;
            drop(r);
            assert!(s.active() <= 3);
        }
        until("all stopped", || s.active() == 0).await;
        until("no files", || files(&d).is_empty()).await;
    }

    #[tokio::test]
    async fn a_preview_watched_for_a_moment_is_finished_at_most_two_at_a_time() {
        let (d, cdn) = (TempDir::new("clips"), Fake::new(clip(), 25));
        let s = store(&d, &cdn, |_| {});
        for i in 0..4 {
            let mut r = s.serve(&url(i), ask("bytes=0-", true)).await;
            r.body.next().await;
            tokio::time::sleep(Duration::from_millis(80)).await;
            drop(r);
            assert!(s.active() <= 2);
        }
        until("two saved", || files(&d).iter().filter(|f| f.ends_with(".mp4")).count() == 2).await;
        until("no leftovers", || files(&d).len() == 2).await;
        // While Valorant runs nothing is finished unseen.
        let (d, cdn) = (TempDir::new("clips"), Fake::new(clip(), 25));
        let s = store(&d, &cdn, |o| o.background = Box::new(|| false));
        let mut r = s.serve(&url(1), ask("bytes=0-", false)).await;
        r.body.next().await;
        drop(r);
        until("stopped", || s.active() == 0 && files(&d).is_empty()).await;
    }

    #[tokio::test]
    async fn seeking_ahead_gets_just_that_part_while_the_clip_keeps_arriving() {
        let mut big = vec![0; 8 * 1024 * 1024];
        big[..8].copy_from_slice(&clip()[..8]);
        let (d, cdn) = (TempDir::new("clips"), Fake::new(big.clone(), 5));
        let s = store(&d, &cdn, |_| {});
        let first = s.serve(&url(1), ask("bytes=0-", false)).await;
        assert_eq!(bytes(s.serve(&url(1), ask("bytes=7000000-7000999", false)).await).await.len(), 1000);
        assert_eq!(cdn.hits(), ["bytes=0-", "bytes=7000000-7000999"]);
        assert!(bytes(first).await == big);
        until("saved", || files(&d).len() == 1 && files(&d)[0].ends_with(".mp4")).await;
    }

    #[tokio::test]
    async fn a_transfer_cut_short_is_never_kept_and_the_viewer_still_gets_every_byte() {
        let (d, cdn) = (TempDir::new("clips"), Fake::new(clip(), 0));
        cdn.is(Mode::Cut);
        let s = store(&d, &cdn, |_| {});
        assert!(bytes(s.serve(&url(1), ask("bytes=0-", false)).await).await == clip());
        assert!(cdn.hits()[1] != "bytes=0-", "continued from where it broke: {:?}", cdn.hits());
        until("no files", || files(&d).is_empty()).await;
    }

    #[tokio::test]
    async fn error_pages_and_too_large_clips_are_not_kept_and_no_disk_still_plays() {
        let (d, cdn) = (TempDir::new("clips"), Fake::new(clip(), 0));
        let s = store(&d, &cdn, |o| o.max_bytes = Box::new(|| 1000));
        assert!(bytes(s.serve(&url(1), ask("bytes=0-", false)).await).await == clip());
        assert!(files(&d).is_empty());
        cdn.is(Mode::Html);
        bytes(store(&d, &cdn, |_| {}).serve(&url(2), ask("bytes=0-", false)).await).await;
        assert!(files(&d).is_empty());
        cdn.is(Mode::Ok);
        std::fs::write(d.path().join("videos"), "a file where the folder should be").unwrap();
        assert!(bytes(store(&d, &cdn, |_| {}).serve(&url(1), ask("bytes=0-", false)).await).await == clip());
    }

    #[tokio::test]
    async fn a_retry_replaces_a_suspect_copy_but_not_when_the_cdn_is_down() {
        let (d, cdn) = (TempDir::new("clips"), Fake::new(clip(), 0));
        let s = store(&d, &cdn, |_| {});
        std::fs::create_dir_all(d.path().join("videos")).unwrap();
        std::fs::write(s.file(&url(1)), "damaged").unwrap();
        let again = || ClipRequest { fresh: true, ..ask("bytes=0-", false) };
        cdn.is(Mode::Gone);
        assert!(bytes(s.serve(&url(1), again()).await).await == b"damaged");
        assert_eq!(s.serve(&url(2), ask("bytes=0-", false)).await.status, 404);
        cdn.is(Mode::Ok);
        assert!(bytes(s.serve(&url(1), again()).await).await == clip());
        assert!(!s.file(&url(1)).exists());
    }

    #[tokio::test]
    async fn saving_off_streams_and_keeps_nothing_and_quitting_takes_the_part_along() {
        let (d, cdn) = (TempDir::new("clips"), Fake::new(clip(), 10));
        let s = store(&d, &cdn, |o| o.saving = Box::new(|| false));
        assert!(bytes(s.serve(&url(1), ask("bytes=0-", false)).await).await == clip());
        assert!(files(&d).is_empty());
        let s = store(&d, &cdn, |_| {});
        let mut r = s.serve(&url(1), ask("bytes=0-", false)).await;
        r.body.next().await;
        s.stop();
        drop(r);
        until("no files", || files(&d).is_empty()).await;
    }

    async fn http(address: &str, range: &str) -> (String, Vec<u8>) {
        let u = url::Url::parse(address).unwrap();
        let mut c = TcpStream::connect(("127.0.0.1", u.port().unwrap())).await.unwrap();
        c.write_all(format!("GET {} HTTP/1.1\r\nHost: x\r\nRange: {range}\r\n\r\n", u.path()).as_bytes()).await.unwrap();
        let mut all = Vec::new();
        _ = c.read_to_end(&mut all).await;
        let at = all.windows(4).position(|w| w == b"\r\n\r\n").map_or(all.len(), |i| i + 4);
        (String::from_utf8_lossy(&all[..at]).into_owned(), all[at..].to_vec())
    }

    #[tokio::test]
    async fn the_players_address_works_while_it_plays_and_only_with_its_secret() {
        let (d, cdn) = (TempDir::new("clips"), Fake::new(clip(), 0));
        let s = store(&d, &cdn, |o| o.saving = Box::new(|| false));
        let src = s.open(&url(1), false, false).unwrap();
        let (head, body) = http(&src.address, "bytes=100-199").await;
        assert!(head.starts_with("HTTP/1.1 206") && head.contains("Content-Range: bytes 100-199/900000") && body == clip()[100..200], "{head}");
        let guess = src.address.replace(&s.secret, &"0".repeat(32));
        assert!(http(&guess, "bytes=0-").await.0.starts_with("HTTP/1.1 404"));
        let address = src.address.clone();
        drop(src);
        assert!(http(&address, "bytes=0-").await.0.starts_with("HTTP/1.1 404"));
        for bad in ["https://evil.example/a.mp4", "http://valorant.dyn.riotcdn.net/a.mp4", "C:\\clip.mp4"] {
            assert!(s.open(bad, false, false).is_none(), "{bad}");
        }
    }
}
