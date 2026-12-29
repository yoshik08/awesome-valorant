//! `main/riot/netRoute.ts`: store requests can go directly, through a proxy on this PC, or through the proxy only when
//! the direct way looks blocked. The proxy sees an encrypted tunnel: certificates are checked as always. Sign-in and live
//! game data never come through here.

use crate::http::{Http, NoAnswer, Request, Response, through};
use crate::time::Time;
use futures::future::{BoxFuture, FutureExt};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use sv_shared::net_route::{NetMode, Proxy, Route, RouteStatus, parse_proxy};

/// After the direct way looked blocked, the proxy is asked first for this long.
const BLOCKED_MS: i64 = 15 * 60_000;
/// Needs no sign-in and says nothing about you.
const TEST_PAGE: &str = "https://valorant-api.com/v1/version";

pub type MakeProxy = Box<dyn Fn(&Proxy) -> Result<Arc<dyn Http>, NoAnswer> + Send + Sync>;

pub struct Router {
    direct: Arc<dyn Http>,
    make: MakeProxy,
    /// Read for every request: what Settings say now.
    wanted: Box<dyn Fn() -> (NetMode, String) + Send + Sync>,
    changed: Box<dyn Fn() + Send + Sync>,
    time: Arc<dyn Time>,
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    status: RouteStatus,
    blocked_until: i64,
}

impl Router {
    pub fn new(direct: Arc<dyn Http>, time: Arc<dyn Time>, wanted: Box<dyn Fn() -> (NetMode, String) + Send + Sync>, changed: Box<dyn Fn() + Send + Sync>) -> Self {
        Self::with(direct, time, wanted, changed, Box::new(through))
    }

    pub fn with(direct: Arc<dyn Http>, time: Arc<dyn Time>, wanted: Box<dyn Fn() -> (NetMode, String) + Send + Sync>, changed: Box<dyn Fn() + Send + Sync>, make: MakeProxy) -> Self {
        Self { direct, make, wanted, changed, time, state: Mutex::default() }
    }

    pub fn status(&self) -> RouteStatus {
        self.state.lock().unwrap().status.clone()
    }

    /// Settings changed: what was learned about the old way is worth nothing.
    pub fn forget(&self) {
        *self.state.lock().unwrap() = State::default();
        (self.changed)();
    }

    fn note(&self, change: impl FnOnce(&mut RouteStatus)) {
        let mut s = self.state.lock().unwrap();
        let before = s.status.clone();
        change(&mut s.status);
        // The time alone isn't news.
        let news = RouteStatus { ok_at: None, ..before } != RouteStatus { ok_at: None, ..s.status.clone() };
        drop(s);
        if news {
            (self.changed)();
        }
    }

    async fn directly(&self, r: Request) -> Result<Response, NoAnswer> {
        let got = self.direct.send(r).await;
        self.note(|s| match &got {
            Ok(_) => (s.last, s.ok_at, s.error, s.blocked) = (Some(Route::Direct), Some(self.time.wall_ms()), None, false),
            Err(e) => (s.error, s.blocked) = (Some(e.to_string()), true),
        });
        got
    }

    /// Any answer from Riot is an answer, a refusal too: only silence means the way is blocked.
    async fn by_proxy(&self, address: &str, r: Request) -> Result<Response, NoAnswer> {
        let p = parse_proxy(address).map_err(|e| {
            self.note(|s| (s.proxy_works, s.proxy_error) = (Some(false), Some(e.into())));
            NoAnswer::Other(format!("Proxy: {e}"))
        })?;
        let got = match (self.make)(&p) {
            Ok(h) => h.send(r).await,
            Err(e) => Err(e),
        };
        self.note(|s| match &got {
            Ok(_) => *s = RouteStatus { last: Some(Route::Proxy), ok_at: Some(self.time.wall_ms()), proxy_works: Some(true), ..Default::default() },
            Err(e) => {
                (s.error, s.blocked, s.proxy_works) = (Some(e.to_string()), true, Some(false));
                s.proxy_error = Some(format!("{e} (is the proxy running on {}:{}?)", p.host, p.port));
            }
        });
        got
    }

    /// One harmless request through the proxy; no Riot sign-in goes with it. How long it took, or what went wrong.
    pub async fn test(&self, address: &str) -> Result<i64, String> {
        let p = parse_proxy(address)?;
        let from = self.time.wall_ms();
        let got = match (self.make)(&p) {
            Ok(h) => h.send(Request::get(TEST_PAGE).timeout(Duration::from_secs(10))).await.map_err(|e| e.to_string()),
            Err(e) => Err(e.to_string()),
        };
        let done = got.and_then(|r| if r.status == 200 { Ok(self.time.wall_ms() - from) } else { Err(format!("HTTP {}", r.status)) });
        self.note(|s| (s.proxy_works, s.proxy_error) = (Some(done.is_ok()), done.as_ref().err().cloned()));
        done
    }
}

impl Http for Router {
    fn send(&self, r: Request) -> BoxFuture<'_, Result<Response, NoAnswer>> {
        async move {
            let (mode, address) = (self.wanted)();
            // Without a proxy there is nothing to go through, whatever is chosen.
            if mode == NetMode::Direct || address.trim().is_empty() {
                return self.directly(r).await;
            }
            if mode == NetMode::Proxy {
                return self.by_proxy(&address, r).await;
            }
            if self.time.wall_ms() < self.state.lock().unwrap().blocked_until {
                if let Ok(a) = self.by_proxy(&address, r.clone()).await {
                    return Ok(a);
                }
                // The proxy is down too: once more the direct way.
                self.state.lock().unwrap().blocked_until = 0;
            }
            match self.directly(r.clone()).await {
                Ok(a) => Ok(a),
                Err(e) => {
                    log::info!("store: the direct way failed ({e}), trying the proxy");
                    self.state.lock().unwrap().blocked_until = self.time.wall_ms() + BLOCKED_MS;
                    self.by_proxy(&address, r).await
                }
            }
        }
        .boxed()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::http::Net;
    use crate::time::SystemTimes;
    use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::{TcpListener, TcpStream};

    /// A web server with one answer.
    async fn server(status: &'static str) -> (String, Arc<AtomicUsize>) {
        let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let (url, hits) = (format!("http://{}/", l.local_addr().unwrap()), Arc::new(AtomicUsize::new(0)));
        let n = hits.clone();
        tokio::spawn(async move {
            while let Ok((mut c, _)) = l.accept().await {
                n.fetch_add(1, SeqCst);
                tokio::spawn(async move {
                    let mut b = [0; 2048];
                    _ = c.read(&mut b).await;
                    _ = c.write_all(format!("HTTP/1.1 {status}\r\nContent-Length: 5\r\nConnection: close\r\n\r\nstore").as_bytes()).await;
                });
            }
        });
        (url, hits)
    }

    /// The smallest SOCKS5 proxy: no login, CONNECT only.
    async fn socks() -> (String, Arc<AtomicUsize>) {
        let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let (url, tunnels) = (format!("socks5://{}", l.local_addr().unwrap()), Arc::new(AtomicUsize::new(0)));
        let n = tunnels.clone();
        tokio::spawn(async move {
            while let Ok((mut c, _)) = l.accept().await {
                let n = n.clone();
                tokio::spawn(async move {
                    let mut b = [0; 300];
                    c.read_exact(&mut b[..2]).await?;
                    let methods = usize::from(b[1]);
                    c.read_exact(&mut b[..methods]).await?;
                    c.write_all(&[5, 0]).await?;
                    c.read_exact(&mut b[..4]).await?;
                    let host = if b[3] == 1 {
                        c.read_exact(&mut b[..4]).await?;
                        format!("{}.{}.{}.{}", b[0], b[1], b[2], b[3])
                    } else {
                        let len = usize::from(c.read_u8().await?);
                        c.read_exact(&mut b[..len]).await?;
                        String::from_utf8_lossy(&b[..len]).into_owned()
                    };
                    let port = c.read_u16().await?;
                    let mut up = TcpStream::connect((host.as_str(), port)).await?;
                    c.write_all(&[5, 0, 0, 1, 127, 0, 0, 1, 0, 0]).await?;
                    n.fetch_add(1, SeqCst);
                    tokio::io::copy_bidirectional(&mut c, &mut up).await?;
                    Ok::<_, std::io::Error>(())
                });
            }
        });
        (url, tunnels)
    }

    fn router(mode: NetMode, proxy: &str) -> Router {
        let proxy = proxy.to_owned();
        Router::new(Arc::new(Net::new().unwrap()), SystemTimes::new(), Box::new(move || (mode, proxy.clone())), Box::new(|| {}))
    }

    /// An address nobody listens on.
    async fn dead() -> String {
        let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
        format!("{}", l.local_addr().unwrap())
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn proxy_only_goes_through_the_proxy() {
        let ((url, hits), (proxy, tunnels)) = (server("200 OK").await, socks().await);
        let r = router(NetMode::Proxy, &proxy);
        assert_eq!(r.send(Request::get(&url)).await.ok().map(|a| a.body), Some(b"store".to_vec()));
        assert_eq!((hits.load(SeqCst), tunnels.load(SeqCst), r.status().last, r.status().proxy_works), (1, 1, Some(Route::Proxy), Some(true)));
        // Nothing stays open: the next request makes its own tunnel.
        r.send(Request::get(&url)).await.ok().unwrap();
        assert_eq!(tunnels.load(SeqCst), 2);
    }

    /// A network that lets nothing out by itself.
    struct Blocked(AtomicUsize);
    impl Http for Blocked {
        fn send(&self, _: Request) -> BoxFuture<'_, Result<Response, NoAnswer>> {
            self.0.fetch_add(1, SeqCst);
            async { Err(NoAnswer::Connect) }.boxed()
        }
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_blocked_way_falls_back_and_then_starts_with_the_proxy() {
        let ((url, _), (proxy, tunnels)) = (server("200 OK").await, socks().await);
        let blocked = Arc::new(Blocked(AtomicUsize::new(0)));
        let r = Router::new(blocked.clone(), SystemTimes::new(), Box::new(move || (NetMode::Fallback, proxy.clone())), Box::new(|| {}));
        assert_eq!(r.send(Request::get(&url)).await.ok().map(|a| a.status), Some(200));
        assert_eq!((blocked.0.load(SeqCst), tunnels.load(SeqCst)), (1, 1));
        r.send(Request::get(&url)).await.ok().unwrap();
        assert_eq!((blocked.0.load(SeqCst), tunnels.load(SeqCst)), (1, 2), "the blocked way isn't tried every time");
        r.forget();
        assert_eq!(r.status(), RouteStatus::default());
        r.send(Request::get(&url)).await.ok().unwrap();
        assert_eq!(blocked.0.load(SeqCst), 2);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn an_answer_from_riot_never_starts_the_proxy() {
        let ((url, _), (proxy, tunnels)) = (server("403 Forbidden").await, socks().await);
        let r = router(NetMode::Fallback, &proxy);
        assert_eq!(r.send(Request::get(&url)).await.ok().map(|a| a.status), Some(403));
        assert_eq!((tunnels.load(SeqCst), r.status().last, r.status().blocked), (0, Some(Route::Direct), false));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_proxy_that_is_down_wrong_or_missing_is_said() {
        let (url, _) = server("200 OK").await;
        let gone = dead().await;
        let r = router(NetMode::Proxy, &format!("socks5://{gone}"));
        assert!(r.send(Request::get(&url)).await.is_err());
        assert_eq!(r.status().proxy_error.as_deref(), Some(format!("couldn’t connect (is the proxy running on {gone}?)").as_str()));
        let r = router(NetMode::Proxy, "socks5://192.168.1.2:1080");
        assert_eq!(r.send(Request::get(&url)).await.err(), Some(NoAnswer::Other("Proxy: Only a proxy running on this PC (127.0.0.1) is allowed".into())));
        // Chosen, but no address: directly, as if nothing was chosen.
        for mode in [NetMode::Proxy, NetMode::Fallback] {
            let r = router(mode, "  ");
            assert_eq!(r.send(Request::get(&url)).await.ok().map(|a| a.status), Some(200));
            assert_eq!((r.status().last, r.status().proxy_error), (Some(Route::Direct), None));
        }
        assert!(router(NetMode::Direct, "").test("nonsense").await.is_err());
        assert_eq!(router(NetMode::Direct, "").test(&format!("socks5://{gone}")).await, Err("couldn’t connect".into()));
    }
}
