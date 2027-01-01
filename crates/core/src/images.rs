//! `main/protocol.ts` (svasset) and `main/artGuard.ts`: game art from valorant-api.com, kept on disk under the same file
//! names as SexyVal, never Riot's grey X.

use crate::disk_cache::DiskCache;
use crate::files;
use crate::http::{Http, Request};
use futures::StreamExt;
use futures::future::{BoxFuture, FutureExt, Shared};
use sha1::{Digest, Sha1};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use sv_shared::skin_art::is_placeholder_art;
use url::Url;

/// Why there is no picture. `Refused` won't change by asking again; `Unavailable` might.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoPicture {
    Refused,
    Unavailable,
}

type Loading = Shared<BoxFuture<'static, Result<Arc<Vec<u8>>, NoPicture>>>;

pub struct ImageStore {
    dir: PathBuf,
    http: Arc<dyn Http>,
    index: Arc<DiskCache>,
    loading: Arc<Mutex<HashMap<String, Loading>>>,
    /// The pictures of your own lineups.
    own: Option<PathBuf>,
}

/// Game art, and Blitz's lineup thumbnails and map layouts.
fn allowed(u: &Url) -> bool {
    let host = u.host_str().unwrap_or_default();
    u.scheme() == "https" && (host == "valorant-api.com" || host.ends_with(".valorant-api.com") || host == "blitz-cdn.blitz.gg")
}

impl ImageStore {
    /// `dir`: `assets/img`.
    pub fn new(dir: PathBuf, http: Arc<dyn Http>, index: Arc<DiskCache>) -> Self {
        Self { dir, http, index, loading: Arc::default(), own: None }
    }

    /// Where `svlocal://img/…` pictures are.
    pub fn with_own(self, dir: PathBuf) -> Self {
        Self { own: Some(dir), ..self }
    }

    /// One file per URL: its SHA-1 and extension.
    fn file(&self, u: &Url) -> PathBuf {
        let key: String = Sha1::digest(u.as_str()).iter().map(|b| format!("{b:02x}")).collect();
        let ext = u.path().rsplit('/').next().and_then(|n| n.rsplit_once('.')).map_or("bin", |(_, e)| e);
        self.dir.join(format!("{key}.{ext}"))
    }

    /// Fetches what isn't on the disk yet, a few at a time, so it is there before anyone looks. Each entry is one
    /// thing's pictures, best first. `may_go_on` is asked before each. Says how many are new.
    pub async fn fill(&self, all: Vec<Vec<String>>, may_go_on: impl Fn() -> bool + Sync) -> usize {
        /// What one picture weighs, about: all 1,401 skins are 96 MB.
        const EACH: u64 = 72 * 1024;
        let here = |l: &[String]| l.iter().filter_map(|u| Url::parse(u).ok()).any(|u| self.file(&u).exists());
        let missing: Vec<_> = tokio::task::block_in_place(|| all.into_iter().filter(|l| !l.is_empty() && !here(l)).collect());
        // Pushing out what was looked at for what nobody asked for helps no one.
        if missing.is_empty() || !self.index.has_room(sv_shared::cache::Area::Images, missing.len() as u64 * EACH) {
            return 0;
        }
        let may_go_on = &may_go_on;
        let one = |l: Vec<String>| async move {
            for u in l {
                if !may_go_on() {
                    return Some(false);
                }
                match self.bytes(&u).await {
                    Ok(_) => return Some(true),
                    Err(NoPicture::Unavailable) => return None,
                    Err(NoPicture::Refused) => {}
                }
            }
            Some(false)
        };
        let mut done = futures::stream::iter(missing).map(one).buffer_unordered(4);
        let (mut new, mut failed) = (0, 0);
        while let Some(r) = done.next().await {
            new += usize::from(r == Some(true));
            failed = if r.is_none() { failed + 1 } else { 0 };
            // No connection: the next start tries again.
            if failed >= 8 {
                break;
            }
        }
        new
    }

    /// The picture's bytes: from disk, else downloaded and kept. The same picture asked for twice is loaded once.
    pub fn bytes(&self, url: &str) -> Loading {
        if let Some(file) = url.strip_prefix("clip:") {
            let file = PathBuf::from(file);
            return async move { tokio::task::spawn_blocking(move || crate::highlights::picture(&file)).await.ok().flatten().map(Arc::new).ok_or(NoPicture::Refused) }.boxed().shared();
        }
        if let Some(name) = crate::lineups::picture_name(url) {
            let file = self.own.as_ref().map(|d| d.join(name));
            return async move { tokio::task::spawn_blocking(move || std::fs::read(file?).ok()).await.ok().flatten().map(Arc::new).ok_or(NoPicture::Refused) }.boxed().shared();
        }
        let Some(u) = Url::parse(url).ok().filter(allowed) else {
            return futures::future::ready(Err(NoPicture::Refused)).boxed().shared();
        };
        let mut loading = self.loading.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(l) = loading.get(u.as_str()) {
            return l.clone();
        }
        let (file, http, index, key, map) = (self.file(&u), self.http.clone(), self.index.clone(), u.as_str().to_owned(), self.loading.clone());
        let job = async move {
            let got = load(file, http, index, &key).await;
            map.lock().unwrap_or_else(|e| e.into_inner()).remove(&key);
            got
        }
        .boxed()
        .shared();
        loading.insert(u.into(), job.clone());
        job
    }
}

async fn load(file: PathBuf, http: Arc<dyn Http>, index: Arc<DiskCache>, url: &str) -> Result<Arc<Vec<u8>>, NoPicture> {
    let on_disk = file.clone();
    let cached = tokio::task::spawn_blocking(move || std::fs::read(on_disk).ok()).await.ok().flatten();
    // An empty file is a save cut short: downloaded again.
    if let Some(b) = cached.filter(|b| !b.is_empty()) {
        if !is_placeholder_art(&b) {
            index.touch(&file);
            return Ok(Arc::new(b));
        }
        let _ = std::fs::remove_file(&file);
        index.gone(&file);
        return Err(NoPicture::Refused);
    }
    let get = || http.send(Request::get(url).timeout(Duration::from_secs(20)));
    // One retry: the CDN sometimes resets a connection under a burst of thumbnails.
    let res = match get().await {
        Ok(r) if r.status < 500 => Ok(r),
        _ => get().await,
    };
    let r = res.map_err(|_| NoPicture::Unavailable)?;
    match r.status {
        200 if is_placeholder_art(&r.body) => Err(NoPicture::Refused),
        200 if !r.body.is_empty() => {
            let data = Arc::new(r.body);
            let copy = data.clone();
            // Saved behind the answer: a full disk must never cost the picture.
            tokio::task::spawn_blocking(move || match files::write_atomic(&file, &copy) {
                Ok(()) => index.wrote(&file, copy.len() as u64),
                Err(e) => log::warn!("picture not saved: {e}"),
            });
            Ok(data)
        }
        400..500 => Err(NoPicture::Refused),
        _ => Err(NoPicture::Unavailable),
    }
}

/// The first of a skin's pictures that is a real image. Pictures that can't be checked (offline) are kept, so a network
/// blink never strips the art.
pub async fn pick_real_art(store: &ImageStore, candidates: &[String]) -> Option<String> {
    let mut unknown = None;
    for u in candidates {
        match store.bytes(u).await {
            Ok(_) => return Some(u.clone()),
            Err(NoPicture::Unavailable) => unknown = unknown.or(Some(u.clone())),
            Err(NoPicture::Refused) => {}
        }
    }
    unknown
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::http::{NoAnswer, Response};
    use crate::testing::TempDir;
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct Cdn(AtomicUsize);
    impl Http for Cdn {
        fn send(&self, r: Request) -> BoxFuture<'_, Result<Response, NoAnswer>> {
            let n = self.0.fetch_add(1, Ordering::SeqCst);
            let ok = |b: &[u8]| Ok(Response { status: 200, body: b.to_vec(), ..Default::default() });
            let res = match r.url.rsplit('/').next().unwrap_or_default() {
                "flaky.png" if n == 0 => Err(NoAnswer::Connect),
                "gone.png" => Ok(Response { status: 404, ..Default::default() }),
                "down.png" => Err(NoAnswer::Timeout),
                _ => ok(b"picture"),
            };
            futures::future::ready(res).boxed()
        }
    }
    fn index(d: &TempDir) -> Arc<DiskCache> {
        DiskCache::load(d.path().into(), crate::time::SystemTimes::new(), || 512)
    }
    const HOST: &str = "https://media.valorant-api.com";
    /// `sha1("https://media.valorant-api.com/flaky.png")`
    const EXPECTED: &str = "e3e8081ed92abca8c32d0e2120379c65122e8d31.png";

    #[tokio::test(flavor = "multi_thread")]
    async fn fills_the_gaps_once_and_never_more_than_fits() {
        let d = TempDir::new("images-fill");
        let cdn = Arc::new(Cdn(AtomicUsize::new(1)));
        let all: Vec<Vec<String>> = (0..30).map(|i| if i == 3 { vec![format!("{HOST}/gone.png"), format!("{HOST}/second.png")] } else { vec![format!("{HOST}/{i}.png")] }).collect();
        let s = ImageStore::new(d.path().join("assets").join("img"), cdn.clone(), index(&d));
        assert_eq!(s.fill(all.clone(), || false).await, 0);
        assert_eq!((s.fill(all.clone(), || true).await, cdn.0.load(Ordering::SeqCst)), (30, 32));
        // Saved behind the answer, and on a busy disk that takes a while.
        let saved = || std::fs::read_dir(d.path().join("assets").join("img")).into_iter().flatten().flatten().filter(|f| f.file_name().to_string_lossy().ends_with(".png")).count();
        for _ in 0..200 {
            if saved() == 30 {
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        assert_eq!(saved(), 30);
        assert_eq!((s.fill(all.clone(), || true).await, cdn.0.load(Ordering::SeqCst)), (0, 32));
        let small = ImageStore::new(d.path().join("small").join("img"), cdn.clone(), DiskCache::load(d.path().join("small"), crate::time::SystemTimes::new(), || 1));
        assert_eq!((small.fill(all, || true).await, cdn.0.load(Ordering::SeqCst)), (0, 32));
    }

    #[tokio::test]
    async fn downloads_once_retries_a_reset_and_answers_from_disk() {
        let d = TempDir::new("images");
        let cdn = Arc::new(Cdn(AtomicUsize::new(0)));
        let s = ImageStore::new(d.path().into(), cdn.clone(), index(&d));
        let url = format!("{HOST}/flaky.png");
        let (a, b) = tokio::join!(s.bytes(&url), s.bytes(&url));
        assert!(a.unwrap() == b.unwrap());
        assert_eq!(cdn.0.load(Ordering::SeqCst), 2);
        // Saved in the background under SexyVal's own file name for this URL (sha1 of it, then the extension).
        let saved = || std::fs::read_dir(d.path()).unwrap().flatten().map(|f| f.file_name().to_string_lossy().into_owned()).find(|n| n.ends_with(".png"));
        while saved().is_none() {
            tokio::task::yield_now().await;
        }
        assert_eq!(saved().unwrap(), EXPECTED);
        assert!(ImageStore::new(d.path().into(), cdn.clone(), index(&d)).bytes(&url).await.is_ok());
        assert_eq!(cdn.0.load(Ordering::SeqCst), 2);
    }

    #[tokio::test]
    async fn refuses_other_hosts_and_falls_back_to_the_next_picture() {
        let d = TempDir::new("images");
        let s = ImageStore::new(d.path().into(), Arc::new(Cdn(AtomicUsize::new(9))), index(&d));
        for bad in ["https://evil.example/a.png", "http://media.valorant-api.com/a.png", "https://valorant-api.com.evil.example/a.png", "file:///c:/x", ""] {
            assert_eq!(s.bytes(bad).await.err(), Some(NoPicture::Refused), "{bad}");
        }
        let u = |n: &str| format!("{HOST}/{n}");
        assert_eq!(pick_real_art(&s, &[u("gone.png"), u("a.png")]).await, Some(u("a.png")));
        assert_eq!(pick_real_art(&s, &[u("gone.png"), u("down.png")]).await, Some(u("down.png")));
        assert_eq!(pick_real_art(&s, &[u("gone.png")]).await, None);
    }
}
