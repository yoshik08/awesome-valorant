//! `main/update.ts`: looks for a new version, downloads it in the background and checks every byte of it. Installing is
//! the app's last step, at a quiet moment or when asked.
//!
//! The list and the checksum come from the same place over HTTPS, as with SexyVal: that guards against a damaged file, not
//! against someone who controls the place itself.

use crate::clips::Cdn;
use crate::http::{Http, Request};
use crate::time::Time;
use base64::Engine;
use futures::StreamExt;
use sha2::{Digest, Sha512};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use sv_shared::update::{Release, is_newer, read_feed};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum State {
    #[default]
    Idle,
    Checking,
    UpToDate,
    /// How much of it is here, in percent.
    Downloading(u8),
    /// Checked, and waiting for a quiet moment.
    Ready,
    Failed(String),
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Status {
    pub state: State,
    /// The version that is on its way or ready.
    pub new: Option<String>,
    pub checked_at: Option<i64>,
}

pub struct Updater {
    http: Arc<dyn Http>,
    cdn: Arc<dyn Cdn>,
    time: Arc<dyn Time>,
    /// The folder with `latest.yml`. None: this build never updates itself.
    feed: Option<String>,
    dir: PathBuf,
    version: String,
    changed: Box<dyn Fn() + Send + Sync>,
    state: Mutex<Status>,
    ready: Mutex<Option<PathBuf>>,
    one: tokio::sync::Mutex<()>,
}

impl Updater {
    pub fn new(http: Arc<dyn Http>, cdn: Arc<dyn Cdn>, time: Arc<dyn Time>, feed: Option<String>, dir: PathBuf, version: &str, changed: Box<dyn Fn() + Send + Sync>) -> Self {
        Self { http, cdn, time, feed, dir, version: version.into(), changed, state: Mutex::default(), ready: Mutex::default(), one: tokio::sync::Mutex::default() }
    }

    /// Whether this build knows where updates come from.
    pub fn is_on(&self) -> bool {
        self.feed.is_some()
    }

    pub fn status(&self) -> Status {
        self.state.lock().unwrap().clone()
    }

    /// The installer, downloaded and checked.
    pub fn installer(&self) -> Option<PathBuf> {
        self.ready.lock().unwrap().clone()
    }

    fn put(&self, state: State) {
        let mut s = self.state.lock().unwrap();
        if s.state != state {
            s.state = state;
            drop(s);
            (self.changed)();
        }
    }

    /// Looks, and downloads what is newer. A version that is ready stays ready until a newer one is.
    pub async fn check(&self) {
        let Some(feed) = &self.feed else { return };
        let Ok(_one) = self.one.try_lock() else { return };
        let had = self.installer().is_some();
        if !had {
            self.put(State::Checking);
        }
        let next = match self.look(feed).await {
            Ok(None) if had => State::Ready,
            Ok(None) => State::UpToDate,
            Ok(Some(r)) => match self.fetch(feed, &r).await {
                Ok(file) => {
                    *self.ready.lock().unwrap() = Some(file);
                    State::Ready
                }
                Err(e) => State::Failed(e),
            },
            Err(_) if had => State::Ready,
            Err(e) => State::Failed(e),
        };
        if let State::Failed(e) = &next {
            log::warn!("update: {e}");
        }
        self.put(next);
    }

    /// The newest release, when it isn't this one or the one already waiting.
    async fn look(&self, feed: &str) -> Result<Option<Release>, String> {
        let r = self.http.send(Request::get(format!("{feed}/latest.yml")).header("Cache-Control", "no-cache")).await.map_err(|e| format!("The update server can’t be reached ({e})."))?;
        self.state.lock().unwrap().checked_at = Some(self.time.wall_ms());
        if r.status != 200 {
            return Err(format!("The update server answered HTTP {}.", r.status));
        }
        let new = read_feed(&String::from_utf8_lossy(&r.body)).ok_or("The update server’s answer can’t be read.")?;
        let waiting = self.status().new.filter(|_| self.installer().is_some());
        Ok(Some(new).filter(|n| is_newer(&n.version, waiting.as_ref().unwrap_or(&self.version))))
    }

    async fn fetch(&self, feed: &str, r: &Release) -> Result<PathBuf, String> {
        let file = self.dir.join(&r.file);
        {
            let mut s = self.state.lock().unwrap();
            (s.new, s.state) = (Some(r.version.clone()), State::Downloading(0));
        }
        (self.changed)();
        // From an earlier run, and whole.
        let (f, want) = (file.clone(), r.sha512.clone());
        if tokio::task::spawn_blocking(move || is_whole(&f, &want)).await.unwrap_or(false) {
            return Ok(file);
        }
        log::info!("update {}: downloading", r.version);
        let a = self.cdn.get(&format!("{feed}/{}", r.file.replace(' ', "%20")), None).await?;
        if a.status != 200 {
            return Err(format!("The download answered HTTP {}.", a.status));
        }
        let total = r.size.or(a.length).unwrap_or(0);
        _ = std::fs::create_dir_all(&self.dir);
        // Only this one stays: an older download is worth nothing.
        *self.ready.lock().unwrap() = None;
        for old in std::fs::read_dir(&self.dir).into_iter().flatten().flatten() {
            _ = std::fs::remove_file(old.path());
        }
        let part = self.dir.join(format!("{}.part", r.file));
        let done = self.save(a.body, &part, total, &r.sha512).await;
        if let Err(e) = done {
            _ = std::fs::remove_file(&part);
            return Err(e);
        }
        std::fs::rename(&part, &file).map_err(|e| format!("Couldn’t save the update: {e}"))?;
        Ok(file)
    }

    async fn save(&self, mut body: crate::clips::Body, part: &Path, total: u64, want: &str) -> Result<(), String> {
        use tokio::io::AsyncWriteExt;
        let failed = |e: std::io::Error| format!("Couldn’t save the update: {e}");
        let mut out = tokio::fs::File::create(part).await.map_err(failed)?;
        let (mut hash, mut got) = (Sha512::new(), 0u64);
        while let Some(chunk) = tokio::time::timeout(Duration::from_secs(60), body.next()).await.map_err(|_| "The download stopped arriving.")? {
            let chunk = chunk?;
            got += chunk.len() as u64;
            if total > 0 && got > total {
                return Err("The download is larger than announced. Stopped.".into());
            }
            hash.update(&chunk);
            out.write_all(&chunk).await.map_err(failed)?;
            if let Some(part) = (got * 100).checked_div(total) {
                self.put(State::Downloading(part as u8));
            }
        }
        out.sync_all().await.map_err(failed)?;
        if base64::engine::general_purpose::STANDARD.encode(hash.finalize()) == want { Ok(()) } else { Err("The download arrived damaged. It is tried again later.".into()) }
    }
}

fn is_whole(file: &Path, want: &str) -> bool {
    std::fs::read(file).is_ok_and(|b| base64::engine::general_purpose::STANDARD.encode(Sha512::digest(&b)) == want)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clips::Answer;
    use crate::http::{NoAnswer, Response};
    use crate::testing::TempDir;
    use crate::time::SystemTimes;
    use futures::future::{BoxFuture, FutureExt};
    use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};

    struct Server {
        version: Mutex<&'static str>,
        /// What the list promises, and what is really sent.
        good: Vec<u8>,
        sent: Mutex<Vec<u8>>,
        downloads: AtomicUsize,
        down: Mutex<bool>,
    }

    impl Server {
        fn new(version: &'static str) -> Arc<Self> {
            let good: Vec<u8> = (0..300_000u32).map(|i| (i * 7 + 3) as u8).collect();
            Arc::new(Self { version: Mutex::new(version), sent: Mutex::new(good.clone()), good, downloads: AtomicUsize::new(0), down: Mutex::new(false) })
        }
    }

    impl Http for Server {
        fn send(&self, r: Request) -> BoxFuture<'_, Result<Response, NoAnswer>> {
            assert_eq!(r.url, "https://feed.test/latest.yml");
            let sha = base64::engine::general_purpose::STANDARD.encode(Sha512::digest(&self.good));
            let (v, down) = (*self.version.lock().unwrap(), *self.down.lock().unwrap());
            let body = format!("version: {v}\nfiles:\n  - url: A-{v}.exe\n    sha512: {sha}\n    size: {}\npath: A-{v}.exe\nsha512: {sha}\n", self.good.len());
            async move { if down { Err(NoAnswer::Connect) } else { Ok(Response { status: 200, headers: vec![], body: body.into_bytes() }) } }.boxed()
        }
    }

    impl Cdn for Server {
        fn get(&self, url: &str, _: Option<String>) -> BoxFuture<'static, Result<Answer, String>> {
            assert!(url.starts_with("https://feed.test/A-"), "{url}");
            self.downloads.fetch_add(1, SeqCst);
            let sent = self.sent.lock().unwrap().clone();
            let body = futures::stream::iter(sent.chunks(5000).map(|c| Ok(c.to_vec())).collect::<Vec<_>>());
            async move { Ok(Answer { status: 200, length: None, content_range: None, body: Box::pin(body) }) }.boxed()
        }
    }

    fn updater(s: &Arc<Server>, dir: &TempDir) -> Updater {
        Updater::new(s.clone(), s.clone(), SystemTimes::new(), Some("https://feed.test".into()), dir.path().join("updates"), "1.0.0", Box::new(|| {}))
    }

    #[tokio::test]
    async fn a_new_version_is_fetched_once_checked_and_kept() {
        let (s, d) = (Server::new("1.1.0"), TempDir::new("update"));
        let u = updater(&s, &d);
        assert!(u.is_on() && u.installer().is_none());
        u.check().await;
        let st = u.status();
        assert_eq!((st.state, st.new.as_deref(), st.checked_at.is_some()), (State::Ready, Some("1.1.0"), true));
        assert_eq!(std::fs::read(u.installer().unwrap()).unwrap(), s.good);
        u.check().await;
        assert_eq!((u.status().state, s.downloads.load(SeqCst)), (State::Ready, 1));
        // The next run finds it on disk.
        let u = updater(&s, &d);
        u.check().await;
        assert_eq!((u.status().state, s.downloads.load(SeqCst)), (State::Ready, 1));
        // A newer one replaces it, and no old file is left.
        *s.version.lock().unwrap() = "1.2.0";
        u.check().await;
        assert_eq!((u.status().new.as_deref(), std::fs::read_dir(d.path().join("updates")).unwrap().count()), (Some("1.2.0"), 1));
        // The server gone: what is ready stays ready.
        *s.down.lock().unwrap() = true;
        u.check().await;
        assert_eq!(u.status().state, State::Ready);
    }

    #[tokio::test]
    async fn the_same_or_an_older_version_is_no_update() {
        for v in ["1.0.0", "0.9.0"] {
            let (s, d) = (Server::new(v), TempDir::new("update-old"));
            let u = updater(&s, &d);
            u.check().await;
            assert_eq!((u.status().state, u.installer(), s.downloads.load(SeqCst)), (State::UpToDate, None, 0));
        }
    }

    #[tokio::test]
    async fn a_damaged_or_oversized_download_is_thrown_away() {
        let (s, d) = (Server::new("2.0.0"), TempDir::new("update-bad"));
        s.sent.lock().unwrap()[1234] ^= 1;
        let u = updater(&s, &d);
        u.check().await;
        assert_eq!((u.status().state, u.installer()), (State::Failed("The download arrived damaged. It is tried again later.".into()), None));
        s.sent.lock().unwrap().extend([0; 10]);
        u.check().await;
        assert_eq!(u.status().state, State::Failed("The download is larger than announced. Stopped.".into()));
        assert_eq!(std::fs::read_dir(d.path().join("updates")).unwrap().count(), 0);
        // Whole again: it goes on by itself.
        *s.sent.lock().unwrap() = s.good.clone();
        u.check().await;
        assert_eq!(u.status().state, State::Ready);
        let off = Updater::new(s.clone(), s.clone(), SystemTimes::new(), None, d.path().join("x"), "1.0.0", Box::new(|| {}));
        off.check().await;
        assert_eq!((off.is_on(), off.status()), (false, Status::default()));
    }
}
