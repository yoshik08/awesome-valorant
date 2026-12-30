//! Lineups: Blitz.gg's public library (`core/services/lineupLibrary.ts`), one list when you open an agent on a map, kept
//! for a day; and your own (`core/services/hub.ts`), which stay on this PC.

use crate::disk_cache::DiskCache;
use crate::files::{self, Saved};
use crate::http::{Http, Request};
use crate::time::{Time, random_hex};
use futures::future::BoxFuture;
use futures::{FutureExt, StreamExt};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

const BASE: &str = "https://utils.iesdev.com/static/json/nexus/valorant";
const DAY: i64 = 86_400_000;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Tip {
    pub id: String,
    /// Blitz's names: "kayo", "ascent".
    pub agent: String,
    pub map: String,
    pub title: String,
    pub description: Option<String>,
    pub ability: Option<String>,
    /// easy, medium, hard
    pub difficulty: Option<String>,
    /// attack, defense
    pub side: Option<String>,
    pub video: Option<String>,
    pub thumbnail: Option<String>,
    /// Where it lands, in percent of the map's picture.
    pub x: Option<f64>,
    pub y: Option<f64>,
}

#[derive(Clone, Debug, Default)]
pub struct Library {
    pub tips: Vec<Tip>,
    pub source: String,
    pub fetched_at: Option<i64>,
    /// Blitz couldn't be reached: this is the last copy.
    pub stale: bool,
    /// Every map from above, by Blitz's name for it.
    pub layouts: Arc<HashMap<String, String>>,
}

#[derive(Default, Serialize, Deserialize)]
struct Kept<T> {
    at: i64,
    list: T,
}

/// "KAY/O" -> "kayo": Blitz's names.
pub fn key(name: &str) -> String {
    name.to_lowercase().chars().filter(char::is_ascii_alphanumeric).collect()
}

fn text(v: &Value) -> Option<String> {
    v.as_str().map(str::trim).filter(|s| !s.is_empty()).map(str::to_owned)
}

/// Only Blitz's own pictures and clips are ever loaded.
fn blitz(v: &Value) -> Option<String> {
    text(v).filter(|u| url::Url::parse(u).is_ok_and(|u| u.scheme() == "https" && matches!(u.host_str(), Some("blitz-cdn.blitz.gg" | "blitz-cdn-videos.blitz.gg"))))
}

fn entries(j: &Value) -> Vec<&Value> {
    match j {
        Value::Array(a) => a.iter().collect(),
        Value::Object(o) => o.values().collect(),
        _ => Vec::new(),
    }
}

/// One agent on one map; what Blitz adds about other maps is left out.
pub fn read_tips(j: &Value, agent: &str, map: &str) -> Vec<Tip> {
    let one = |t: &&Value| {
        let title = text(&t["title"]).filter(|_| t["agentKey"] == agent && t["mapKey"] == map)?;
        Some(Tip {
            id: match &t["id"] {
                Value::Null => title.clone(),
                Value::String(s) => s.clone(),
                v => v.to_string(),
            },
            title,
            agent: agent.into(),
            map: map.into(),
            description: text(&t["description"]),
            ability: text(&t["abilityKey"]),
            difficulty: text(&t["difficulty"]),
            side: match t["side"].as_str() {
                Some("attacking") => Some("attack".into()),
                Some("defending") => Some("defense".into()),
                _ => None,
            },
            video: blitz(&t["video"]),
            thumbnail: blitz(&t["thumbnail"]),
            x: t["locationX"].as_f64(),
            y: t["locationY"].as_f64(),
        })
    };
    entries(j).iter().filter_map(one).collect()
}

/// Lists saved before they said whose they are.
fn named(mut l: Vec<Tip>, agent: &str, map: &str) -> Vec<Tip> {
    l.iter_mut().for_each(|t| (t.agent, t.map) = (agent.into(), map.into()));
    l
}

/// The same agent and map on the two large sites that don't let programs read their lineups: they open in the browser.
pub fn elsewhere(agent: Option<&str>, map: Option<&str>) -> [(&'static str, String); 2] {
    let address = |base: &str, l: [(&str, Option<String>); 2]| {
        let l: Vec<_> = l.into_iter().filter_map(|(k, v)| Some((k, v?))).collect();
        if l.is_empty() { base.into() } else { url::Url::parse_with_params(base, l).map_or_else(|_| base.into(), String::from) }
    };
    [
        ("LineupsValorant", address("https://lineupsvalorant.com/", [("map", map.map(str::to_owned)), ("agent", agent.map(|a| a.replace('/', "")))])),
        ("Strats.gg", address("https://strats.gg/valorant/lineups", [("map", map.map(key)), ("agent", agent.map(key))])),
    ]
}

/// One of your own.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Lineup {
    pub id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub agent_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub map_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub site: Option<String>,
    pub title: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub notes: Option<String>,
    pub links: Vec<String>,
    /// `svlocal://img/<file>`
    pub images: Vec<String>,
    pub created_at: i64,
}

pub fn is_link(s: &str) -> bool {
    url::Url::parse(s).is_ok_and(|u| matches!(u.scheme(), "http" | "https") && u.host_str().is_some())
}

pub struct LineupService {
    http: Arc<dyn Http>,
    time: Arc<dyn Time>,
    index: Arc<DiskCache>,
    library: PathBuf,
    mine: PathBuf,
    pictures: PathBuf,
}

impl LineupService {
    pub fn new(http: Arc<dyn Http>, time: Arc<dyn Time>, index: Arc<DiskCache>, data: &Path) -> Self {
        Self { http, time, index, library: data.join("lineup-library"), mine: data.join("lineups.json"), pictures: data.join("lineups") }
    }

    async fn saved<T: serde::de::DeserializeOwned + Send + 'static>(&self, name: &str) -> Option<Kept<T>> {
        let f = self.library.join(format!("{name}.json"));
        self.index.touch(&f);
        tokio::task::spawn_blocking(move || files::read_json(&f).ok()).await.ok().flatten()
    }

    async fn keep<T: Serialize>(&self, name: &str, v: &Kept<T>) {
        let (f, index) = (self.library.join(format!("{name}.json")), self.index.clone());
        let Ok(b) = serde_json::to_vec(v) else { return };
        _ = tokio::task::spawn_blocking(move || match files::write_atomic(&f, &b) {
            Ok(()) => index.wrote(&f, b.len() as u64),
            Err(e) => log::warn!("lineups not saved: {e}"),
        })
        .await;
    }

    async fn ask(&self, path: &str) -> Result<(u16, Value), String> {
        let r = self.http.send(Request::get(format!("{BASE}/{path}")).timeout(Duration::from_secs(15))).await.map_err(|_| "no connection".to_owned())?;
        Ok((r.status, r.json()))
    }

    /// Every map's top-down picture.
    async fn layouts(&self) -> HashMap<String, String> {
        let now = self.time.wall_ms();
        let saved = self.saved::<HashMap<String, String>>("maps").await;
        if let Some(s) = saved.as_ref().filter(|s| crate::time::age(now, s.at) < DAY) {
            return s.list.clone();
        }
        match self.ask("maps").await {
            Ok((200, j)) => {
                let list: HashMap<String, String> = entries(&j).iter().filter_map(|m| Some((text(&m["key"])?, blitz(&m["layoutImage"])?))).collect();
                if !list.is_empty() {
                    let k = Kept { at: now, list };
                    self.keep("maps", &k).await;
                    return k.list;
                }
            }
            r => log::warn!("lineup maps: {:?}", r.map(|r| r.0)),
        }
        saved.map(|s| s.list).unwrap_or_default()
    }

    /// `again`: also when today's copy is there. A failed look keeps the last copy.
    pub async fn library(&self, agent_name: &str, map_name: &str, again: bool) -> Result<Library, String> {
        let (agent, map, now) = (key(agent_name), key(map_name), self.time.wall_ms());
        let name = format!("{agent}-{map}");
        let (layouts, saved) = tokio::join!(self.layouts(), self.saved::<Vec<Tip>>(&name));
        let layouts = Arc::new(layouts);
        let made = |tips: Vec<Tip>, at: i64, stale: bool| Library {
            tips: named(tips, &agent, &map),
            fetched_at: Some(at),
            stale,
            layouts: layouts.clone(),
            source: format!("https://blitz.gg/valorant/lineups/{agent}/{map}"),
        };
        if let Some(s) = saved.as_ref().filter(|s| !again && crate::time::age(now, s.at) < DAY) {
            return Ok(made(s.list.clone(), s.at, false));
        }
        let had = saved.as_ref().is_some_and(|s| !s.list.is_empty());
        let got = match self.ask(&format!("tips/{name}")).await {
            Ok((404, _)) if !had => return Ok(made(Vec::new(), now, false)),
            Ok((200, j)) => Ok(read_tips(&j, &agent, &map)).and_then(|l| if l.is_empty() && had { Err("an empty list".to_owned()) } else { Ok(l) }),
            Ok((s, _)) => Err(format!("error {s}")),
            Err(e) => Err(e),
        };
        match (got, saved) {
            (Ok(list), _) => {
                let k = Kept { at: now, list };
                self.keep(&name, &k).await;
                Ok(made(k.list, now, false))
            }
            (Err(e), Some(s)) => {
                log::warn!("lineups: {e}");
                Ok(made(s.list, s.at, true))
            }
            (Err(e), None) => Err(format!("Couldn’t reach Blitz.gg ({e}). Try again in a moment.")),
        }
    }

    /// One of many: today's or this week's copy, else Blitz's, else whatever copy there is.
    async fn one(&self, a: String, m: String, again: bool, now: i64) -> Result<Kept<Vec<Tip>>, String> {
        let name = format!("{a}-{m}");
        let saved = self.saved::<Vec<Tip>>(&name).await.map(|s| Kept { at: s.at, list: named(s.list, &a, &m) });
        if let Some(s) = saved.as_ref().filter(|s| !again && crate::time::age(now, s.at) < 7 * DAY) {
            return Ok(Kept { at: s.at, list: s.list.clone() });
        }
        let got = match self.ask(&format!("tips/{name}")).await {
            Ok((200, j)) => Ok(read_tips(&j, &a, &m)),
            Ok((404, _)) => Ok(Vec::new()),
            Ok((s, _)) => Err(format!("error {s}")),
            Err(e) => Err(e),
        };
        match (got, saved.filter(|s| !s.list.is_empty())) {
            // An empty list doesn't replace one that had something.
            (Ok(list), Some(had)) if list.is_empty() => Ok(had),
            (Ok(list), _) => {
                let k = Kept { at: now, list };
                self.keep(&name, &k).await;
                Ok(k)
            }
            (Err(_), Some(had)) => Ok(had),
            (Err(e), None) => Err(e),
        }
    }

    /// Many lists at once: every agent on a map, an agent on every map, or all there are. `show` hears of them as they
    /// come. A few at a time, and one that is here already is good for a week: this is somebody else's server.
    pub async fn many(&self, agents: &[String], maps: &[String], again: bool, show: impl Fn(Library)) -> Result<(), String> {
        let (agents, maps): (Vec<_>, Vec<_>) = (agents.iter().map(|a| key(a)).collect(), maps.iter().map(|m| key(m)).collect());
        let now = self.time.wall_ms();
        let layouts = self.layouts().await;
        let mut lib = Library { layouts: Arc::new(layouts.clone()), fetched_at: Some(now), source: "https://blitz.gg/valorant/lineups".into(), ..Default::default() };
        // A map Blitz doesn't know has no lists either. Boxed, or the compiler can't tell that the whole is `Send`.
        let mut lists: Vec<BoxFuture<'_, Result<Kept<Vec<Tip>>, String>>> = Vec::new();
        for a in &agents {
            lists.extend(maps.iter().filter(|m| layouts.is_empty() || layouts.contains_key(*m)).map(|m| self.one(a.clone(), m.clone(), again, now).boxed()));
        }
        let mut lists = futures::stream::iter(lists.into_iter().enumerate().map(|(i, l)| l.map(move |l| (i, l)).boxed()).collect::<Vec<_>>()).buffer_unordered(4);
        let (mut parts, mut failed, mut failures, mut told) = (std::collections::BTreeMap::new(), None, 0, std::time::Instant::now());
        while let Some((i, r)) = lists.next().await {
            match r {
                Ok(k) => {
                    lib.fetched_at = lib.fetched_at.min(Some(k.at));
                    parts.insert(i, k.list);
                }
                // Without a connection there is no point in asking three hundred times.
                Err(e) => {
                    failures += 1;
                    if failures >= 5 && parts.is_empty() {
                        return Err(format!("Couldn’t reach Blitz.gg ({e}). Try again in a moment."));
                    }
                    failed = Some(e);
                }
            }
            if told.elapsed() > Duration::from_millis(400) {
                told = std::time::Instant::now();
                show(Library { tips: parts.values().flatten().cloned().collect(), ..lib.clone() });
            }
        }
        if let Some(e) = failed {
            if parts.is_empty() {
                return Err(format!("Couldn’t reach Blitz.gg ({e}). Try again in a moment."));
            }
            log::warn!("lineups: some lists are missing: {e}");
            lib.stale = true;
        }
        show(Library { tips: parts.into_values().flatten().collect(), ..lib });
        Ok(())
    }

    // ---------- your own ----------

    /// Blocking, like the rest: a small file.
    pub fn mine(&self) -> Result<Vec<Lineup>, String> {
        match files::read_json(&self.mine) {
            Saved::Ok(l) => Ok(l),
            Saved::Missing => Ok(Vec::new()),
            Saved::Unreadable(e) => Err(format!("Your lineups can’t be read: {e}")),
        }
    }

    fn write(&self, l: Vec<Lineup>) -> Result<Vec<Lineup>, String> {
        files::write_json_with_backup(&self.mine, &l).map_err(|e| format!("Not saved: {e}"))?;
        Ok(l)
    }

    pub fn save(&self, mut l: Lineup) -> Result<Vec<Lineup>, String> {
        let mut all = self.mine()?;
        l.title = l.title.trim().chars().take(120).collect();
        if l.title.is_empty() {
            l.title = "Untitled lineup".into();
        }
        l.notes = l.notes.map(|n| n.trim().chars().take(4000).collect::<String>()).filter(|n| !n.is_empty());
        l.links.retain(|x| is_link(x));
        l.links.truncate(20);
        l.images.truncate(20);
        (l.id, l.created_at) = (random_hex(16), self.time.wall_ms());
        all.insert(0, l);
        self.write(all)
    }

    pub fn delete(&self, id: &str) -> Result<Vec<Lineup>, String> {
        let mut all = self.mine()?;
        let gone = all.iter().position(|l| l.id == id).map(|i| all.remove(i));
        let all = self.write(all)?;
        for i in gone.into_iter().flat_map(|l| l.images) {
            self.drop_picture(&i);
        }
        Ok(all)
    }

    /// Copies a picture of yours beside the lineups; its address.
    pub fn add_picture(&self, from: &Path) -> Result<String, String> {
        let ext = from.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
        if !["png", "jpg", "jpeg", "gif", "webp"].contains(&ext.as_str()) {
            return Err("Only PNG, JPG, GIF and WebP pictures work.".into());
        }
        let size = std::fs::metadata(from).map_err(|e| e.to_string())?.len();
        if size > 15 << 20 {
            return Err("That picture is larger than 15 MB.".into());
        }
        let name = format!("{}.{ext}", random_hex(16));
        std::fs::create_dir_all(&self.pictures).and_then(|()| std::fs::copy(from, self.pictures.join(&name))).map_err(|e| format!("Not copied: {e}"))?;
        Ok(format!("{PICTURE}{name}"))
    }

    /// One that was added and not kept.
    pub fn drop_picture(&self, address: &str) {
        if let Some(n) = picture_name(address) {
            _ = std::fs::remove_file(self.pictures.join(n));
        }
    }
}

const PICTURE: &str = "svlocal://img/";

/// The file's name in such an address: never a path.
pub fn picture_name(address: &str) -> Option<&str> {
    address.strip_prefix(PICTURE).filter(|n| !n.is_empty() && !n.starts_with('.') && n.bytes().all(|c| c.is_ascii_alphanumeric() || b".-_".contains(&c)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::http::Net;
    use crate::testing::TempDir;
    use crate::time::SystemTimes;
    use serde_json::json;

    fn service(d: &TempDir) -> LineupService {
        LineupService::new(Arc::new(Net::new().unwrap()), SystemTimes::new(), DiskCache::load(d.path().into(), SystemTimes::new(), || 512), d.path())
    }

    #[test]
    fn blitz_tips_for_one_agent_on_one_map() {
        let j = json!([
            { "id": 7, "title": " Dart ", "agentKey": "sova", "mapKey": "ascent", "side": "attacking", "video": "https://blitz-cdn-videos.blitz.gg/a.mp4", "thumbnail": "https://elsewhere.example/a.jpg", "locationX": 49.2, "locationY": 18 },
            { "id": 8, "title": "Other map", "agentKey": "sova", "mapKey": "bind" }, { "id": 9, "agentKey": "sova", "mapKey": "ascent" }, null
        ]);
        let l = read_tips(&j, "sova", "ascent");
        assert_eq!((l.len(), l[0].id.as_str(), l[0].title.as_str(), l[0].side.as_deref(), l[0].thumbnail.as_ref(), l[0].y), (1, "7", "Dart", Some("attack"), None, Some(18.0)));
        assert_eq!((l[0].video.is_some(), key("KAY/O")), (true, "kayo".into()));
    }

    /// Answers like Blitz: a list for three agents on two maps, and a server error for one.
    struct Blitz(std::sync::atomic::AtomicUsize);
    impl Http for Blitz {
        fn send(&self, r: Request) -> futures::future::BoxFuture<'_, Result<crate::http::Response, crate::http::NoAnswer>> {
            self.0.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            let name = r.url.rsplit('/').next().unwrap_or_default().to_owned();
            let (status, j) = match name.as_str() {
                "maps" => (200, json!([{ "key": "ascent", "layoutImage": "https://blitz-cdn.blitz.gg/a.svg" }, { "key": "bind", "layoutImage": "https://blitz-cdn.blitz.gg/b.svg" }])),
                "sova-bind" => (503, Value::Null),
                "hush-ascent" => (404, Value::Null),
                n => {
                    let (a, m) = n.split_once('-').unwrap();
                    (200, json!([{ "id": n, "title": n, "agentKey": a, "mapKey": m }]))
                }
            };
            Box::pin(async move { Ok(crate::http::Response { status, body: j.to_string().into_bytes(), ..Default::default() }) })
        }
    }

    #[tokio::test]
    async fn all_agents_on_all_maps_in_order_and_asked_once_a_week() {
        let d = TempDir::new("lineups-many");
        let web = Arc::new(Blitz(Default::default()));
        let s = LineupService::new(web.clone(), SystemTimes::new(), DiskCache::load(d.path().into(), SystemTimes::new(), || 512), d.path());
        let words = |l: &[&str]| l.iter().map(|x| (*x).to_owned()).collect::<Vec<_>>();
        let last = std::sync::Mutex::new(Library::default());
        let (agents, maps) = (words(&["KAY/O", "Sova", "Hush"]), words(&["Ascent", "Bind", "Summit"]));
        s.many(&agents, &maps, false, |l| *last.lock().unwrap() = l).await.unwrap();
        let l = last.lock().unwrap().clone();
        assert_eq!(l.tips.iter().map(|t| t.id.as_str()).collect::<Vec<_>>(), ["kayo-ascent", "kayo-bind", "sova-ascent", "hush-bind"]);
        assert!(l.stale && l.layouts.len() == 2 && l.tips[1].agent == "kayo" && l.tips[1].map == "bind");
        let asked = web.0.load(std::sync::atomic::Ordering::SeqCst);
        assert_eq!(asked, 7, "the maps and six lists; none for a map Blitz doesn't know");
        s.many(&agents[..1], &maps[..1], false, |l| *last.lock().unwrap() = l).await.unwrap();
        assert_eq!((last.lock().unwrap().tips.len(), web.0.load(std::sync::atomic::Ordering::SeqCst)), (1, asked));
    }

    #[test]
    fn the_same_agent_and_map_elsewhere() {
        assert_eq!(elsewhere(Some("KAY/O"), Some("Summit")).map(|x| x.1), ["https://lineupsvalorant.com/?map=Summit&agent=KAYO", "https://strats.gg/valorant/lineups?map=summit&agent=kayo"]);
        assert_eq!(elsewhere(None, None).map(|x| x.1), ["https://lineupsvalorant.com/", "https://strats.gg/valorant/lineups"]);
    }

    #[test]
    fn your_own_are_kept_and_go_with_their_pictures() {
        let d = TempDir::new("lineups");
        let s = service(&d);
        let shot = d.path().join("shot.PNG");
        std::fs::write(&shot, "png").unwrap();
        let image = s.add_picture(&shot).unwrap();
        let file = d.path().join("lineups").join(picture_name(&image).unwrap());
        assert!(file.exists() && s.add_picture(&d.path().join("a.exe")).is_err());
        let l = s.save(Lineup { title: "  ".into(), links: vec!["https://a.example/x".into(), "javascript:1".into()], images: vec![image], ..Default::default() }).unwrap();
        assert_eq!((l[0].title.as_str(), l[0].links.len()), ("Untitled lineup", 1));
        assert_eq!(s.mine().unwrap(), l);
        assert!(s.delete(&l[0].id).unwrap().is_empty() && !file.exists());
        assert_eq!([picture_name("svlocal://img/../x"), picture_name("svlocal://img/a/b"), picture_name("https://x")], [None; 3]);
    }
}
