//! A script for the real window: go somewhere, wait, save what it shows. Input is sent through the same handlers a
//! person's would reach. `AV_SCRIPT` holds the steps, one per line.

use crate::collection::Collection;
use crate::pictures::Pictures;
use crate::shell::{OpenSkin, Shell, SkinContext, View};
use crate::store::Tab;
use crate::usage::{cpu, memory};
use gpui_kit::*;
use std::time::{Duration, Instant};
use windows::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};

/// Where the private memory is: Windows' heaps by the size of what is in them, and everything else by block.
fn map() -> String {
    use std::collections::{BTreeMap, HashSet};
    use windows::Win32::System::Memory::*;
    const REGION: u16 = 1;
    const BUSY: u16 = 4;
    let mb = |n: usize| n as f64 / 1048576.0;
    let mut heaps = [windows::Win32::Foundation::HANDLE::default(); 64];
    let n = unsafe { GetProcessHeaps(&mut heaps) } as usize;
    let (mut classes, mut inside) = (BTreeMap::<u32, (usize, usize)>::new(), HashSet::<usize>::new());
    let base_of = |p: usize| {
        let mut b = MEMORY_BASIC_INFORMATION::default();
        unsafe { VirtualQuery(Some(p as *const _), &mut b, size_of_val(&b)) };
        b.AllocationBase as usize
    };
    for h in &heaps[..n.min(64)] {
        inside.insert(base_of(h.0 as usize));
        let mut e = PROCESS_HEAP_ENTRY::default();
        if unsafe { HeapLock(*h) }.is_err() {
            continue;
        }
        while unsafe { HeapWalk(*h, &mut e) }.is_ok() {
            if e.wFlags & REGION != 0 || e.wFlags & BUSY != 0 && e.cbData > 500_000 {
                inside.insert(base_of(e.lpData as usize));
            }
            if e.wFlags & BUSY != 0 {
                let c = classes.entry((e.cbData.max(1)).ilog2()).or_default();
                *c = (c.0 + 1, c.1 + e.cbData as usize);
            }
        }
        _ = unsafe { HeapUnlock(*h) };
    }
    let mut blocks: BTreeMap<usize, usize> = BTreeMap::new();
    let (mut at, mut b) = (0usize, MEMORY_BASIC_INFORMATION::default());
    while unsafe { VirtualQuery(Some(at as *const _), &mut b, size_of_val(&b)) } > 0 {
        if b.State == MEM_COMMIT && b.Type == MEM_PRIVATE {
            *blocks.entry(b.AllocationBase as usize).or_default() += b.RegionSize;
        }
        at = b.BaseAddress as usize + b.RegionSize;
    }
    let of_heaps: usize = blocks.iter().filter(|x| inside.contains(x.0)).map(|x| x.1).sum();
    let mut rest: Vec<usize> = blocks.into_iter().filter(|x| !inside.contains(&x.0)).map(|x| x.1).collect();
    rest.sort_unstable_by(|a, b| b.cmp(a));
    let used: usize = classes.values().map(|c| c.1).sum();
    let by_size: Vec<String> = classes.iter().filter(|c| c.1.1 > 700_000).map(|(k, c)| format!("{}B×{} {:.1}", 1u64 << k, c.0, mb(c.1))).collect();
    let big: Vec<String> = rest.iter().take(12).map(|s| format!("{:.1}", mb(*s))).collect();
    format!("heaps {:.1} used of {:.1} [{}]; other {:.1} in {} blocks: {}", mb(used), mb(of_heaps), by_size.join(", "), mb(rest.iter().sum()), rest.len(), big.join(" "))
}

/// CPU seconds of every thread of this process, by name.
fn threads() -> Vec<(u32, String, f64)> {
    use windows::Win32::Foundation::{CloseHandle, FILETIME};
    use windows::Win32::System::Diagnostics::ToolHelp::*;
    use windows::Win32::System::Threading::*;
    let mut out = Vec::new();
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0) else { return out };
        let mut e = THREADENTRY32 { dwSize: size_of::<THREADENTRY32>() as u32, ..Default::default() };
        let mut more = Thread32First(snap, &mut e).is_ok();
        while more {
            if e.th32OwnerProcessID == GetCurrentProcessId()
                && let Ok(h) = OpenThread(THREAD_QUERY_LIMITED_INFORMATION, false, e.th32ThreadID)
            {
                let mut t = [FILETIME::default(); 4];
                let [a, b, k, u] = &mut t;
                _ = GetThreadTimes(h, a, b, k, u);
                let name = GetThreadDescription(h).ok().and_then(|n| n.to_string().ok()).unwrap_or_default();
                let s = [t[2], t[3]].iter().map(|f| ((u64::from(f.dwHighDateTime) << 32) | u64::from(f.dwLowDateTime)) as f64 / 1e7).sum();
                out.push((e.th32ThreadID, name, s));
                _ = CloseHandle(h);
            }
            more = Thread32Next(snap, &mut e).is_ok();
        }
        _ = CloseHandle(snap);
    }
    out
}

/// Milliseconds since this process was created.
fn age() -> f64 {
    use windows::Win32::System::SystemInformation::GetSystemTimePreciseAsFileTime;
    let mut t = [windows::Win32::Foundation::FILETIME::default(); 4];
    let [a, b, k, u] = &mut t;
    _ = unsafe { GetProcessTimes(GetCurrentProcess(), a, b, k, u) };
    let ticks = |f: windows::Win32::Foundation::FILETIME| ((u64::from(f.dwHighDateTime) << 32) | u64::from(f.dwLowDateTime)) as f64;
    (ticks(unsafe { GetSystemTimePreciseAsFileTime() }) - ticks(t[0])) / 1e4
}

fn say(s: String) {
    eprintln!("[shots] {s}");
}

pub fn run(shell: Entity<Shell>, window: &mut Window, cx: &mut App) {
    let Ok(script) = std::env::var("AV_SCRIPT") else { return };
    window
        .spawn(cx, async move |cx| {
            let started = Instant::now();
            let mut last = Instant::now();
            say(format!("pid {}", std::process::id()));
            for line in script.lines().map(str::trim).filter(|l| !l.is_empty()) {
                let (verb, arg) = line.split_once(' ').unwrap_or((line, ""));
                if verb == "wait" {
                    cx.background_executor().timer(Duration::from_millis(arg.parse().unwrap_or(500))).await;
                    continue;
                }
                // Waits for the store's or collection's pictures, then says how long that took since the process began.
                if verb == "settled" {
                    let from = Instant::now();
                    let drawn = cx.update(|_, cx| cx.global::<Pictures>().frames()).unwrap_or(0);
                    while from.elapsed() < Duration::from_secs(20) {
                        let ready = cx.update(|_, cx| {
                            let m = crate::backend::AppModel::global(cx).0.read(cx);
                            m.shop.status == sv_shared::types::ShopStatus::Done && cx.global::<Pictures>().is_settled() && cx.global::<Pictures>().frames() > drawn + 1
                        });
                        if ready.unwrap_or(true) {
                            break;
                        }
                        cx.background_executor().timer(Duration::from_millis(2)).await;
                    }
                    say(format!("settled {arg}: {:.0} ms after the process began, {} ms after the step", age(), from.elapsed().as_millis()));
                    continue;
                }
                if verb == "first-frame" {
                    while last.elapsed() < Duration::from_secs(15) {
                        let shown = cx.update(|_, cx| shell.read(cx).sheet.as_ref().and_then(|s| s.read(cx).player.clone()).is_some_and(|p| p.read(cx).status().started));
                        if shown.unwrap_or(true) {
                            break;
                        }
                        cx.background_executor().timer(Duration::from_millis(2)).await;
                    }
                    say(format!("first frame after {} ms", last.elapsed().as_millis()));
                    continue;
                }
                last = Instant::now();
                // The real way round: close, wait, ask for the window again as the tray icon does.
                if verb == "round-trip" {
                    _ = cx.update(|w, cx| {
                        w.remove_window();
                        cx.spawn(async move |cx| {
                            for n in 1..=3 {
                                cx.background_executor().timer(Duration::from_millis(5000)).await;
                                let (c, t) = (cpu(), Instant::now());
                                cx.background_executor().timer(Duration::from_secs(5)).await;
                                say(format!(
                                    "tray {n}: {} windows, {:.0} MB private, {:.2} % of one core",
                                    cx.update(|cx| cx.windows().len()),
                                    memory().0,
                                    (cpu() - c) / t.elapsed().as_secs_f64() * 100.0
                                ));
                                cx.update(crate::show);
                                cx.background_executor().timer(Duration::from_millis(2500)).await;
                                cx.update(|cx| {
                                    let v = cx.default_global::<crate::Main>().shell.clone().and_then(|s| s.upgrade()).map(|s| format!("{:?}", s.read(cx).view));
                                    say(format!("back {n}: {} windows on {v:?}, {:.0} MB private", cx.windows().len(), memory().0));
                                    if let Some(w) = cx.default_global::<crate::Main>().window {
                                        _ = w.update(cx, |_, w, cx| {
                                            if let Ok(i) = w.render_to_image() {
                                                _ = i.save(std::path::Path::new(&std::env::var("AV_SHOTS").unwrap_or_default()).join(format!("back-{n}.png")));
                                            }
                                            if n < 3 {
                                                w.remove_window();
                                            }
                                            _ = cx;
                                        });
                                    }
                                });
                            }
                            cx.update(|cx| cx.quit());
                        })
                        .detach();
                    });
                    return;
                }
                // What stays when the window goes to the tray.
                if verb == "tray" {
                    _ = cx.update(|w, cx| {
                        cx.set_quit_mode(QuitMode::Explicit);
                        crate::pictures::clear(cx);
                        sv_media::release_device();
                        w.remove_window();
                        let seconds = arg.parse().unwrap_or(5);
                        cx.spawn(async move |cx| {
                            cx.background_executor().timer(Duration::from_millis(500)).await;
                            if let Err(e) = cx.update(|cx| cx.request_windowing(WindowingRequest::Headless)).await {
                                say(format!("the graphics session stays: {e}"));
                            }
                            cx.background_executor().timer(Duration::from_secs(1)).await;
                            cx.background_executor().spawn(async { crate::pictures::give_back() }).await;
                            cx.background_executor().timer(Duration::from_secs(3)).await;
                            say(format!("in the tray: {:.0} MB private; {}", memory().0, map()));
                            say(format!("heap in the tray{}", crate::heap::report()));
                            crate::heap::forget();
                            let (c, t) = (cpu(), Instant::now());
                            cx.background_executor().timer(Duration::from_secs(seconds)).await;
                            say(format!("in the tray: {:.2} % of one core", (cpu() - c) / t.elapsed().as_secs_f64() * 100.0));
                            say(format!("heap made in the tray{}", crate::heap::made()));
                            say(format!("heap later in the tray{}", crate::heap::report()));
                            // And back, twice, the way a click on the tray icon does it.
                            for _ in 0..2 {
                                cx.update(crate::show);
                                cx.background_executor().timer(Duration::from_secs(3)).await;
                                say(format!("open again: {:.0} MB private", memory().0));
                                cx.update(|cx| {
                                    if let Some(w) = cx.default_global::<crate::Main>().window {
                                        _ = w.update(cx, |_, w, _| w.remove_window());
                                    }
                                });
                                cx.background_executor().timer(Duration::from_secs(4)).await;
                            }
                            cx.update(|cx| cx.quit());
                        })
                        .detach();
                    });
                    return;
                }
                if verb == "press" {
                    let mut a = arg.split(' ').filter_map(|n| n.parse().ok());
                    if let (Some(x), Some(y)) = (a.next(), a.next()) {
                        crate::scan::press(&shell, (x, y), cx).await;
                    }
                    continue;
                }
                // scan <name> [pages] [first page] [| step; step]: presses every control it finds on this screen, see scan.rs.
                if verb == "scan" {
                    let (what, open) = arg.split_once(" | ").unwrap_or((arg, ""));
                    let open: Vec<(String, String)> =
                        open.split(';').map(str::trim).filter(|s| !s.is_empty()).map(|s| s.split_once(' ').unwrap_or((s, ""))).map(|(v, a)| (v.into(), a.into())).collect();
                    let mut a = what.split(' ');
                    let name = a.next().unwrap_or("screen");
                    let mut n = || a.next().and_then(|n| n.parse().ok());
                    let (pages, first) = (n().unwrap_or(1), n().unwrap_or(0));
                    crate::scan::run(&shell, name, first, pages, &open, cx).await;
                    continue;
                }
                // monkey <presses> <seed>: anywhere, anything, as fast as a hand could.
                if verb == "monkey" {
                    let (n, seed) = arg.split_once(' ').unwrap_or((arg, "1"));
                    monkey(&shell, n.parse().unwrap_or(500), seed.parse().unwrap_or(1), cx).await;
                    continue;
                }
                // scroll <notches> [name]
                if verb == "scroll" {
                    let (n, what) = arg.split_once(' ').unwrap_or((arg, "scroll"));
                    scroll(what, n.parse().unwrap_or(20), cx).await;
                    continue;
                }
                // timed <step>: the frames of the half second after it
                if verb == "timed" {
                    let watch = Watch::start(cx);
                    cx.background_executor().timer(Duration::from_millis(60)).await;
                    let (v, a) = arg.split_once(' ').unwrap_or((arg, ""));
                    let t = Instant::now();
                    _ = cx.update(|w, cx| step(&shell, v, a, started, w, cx));
                    let took = t.elapsed().as_secs_f64() * 1000.0;
                    cx.background_executor().timer(Duration::from_millis(500)).await;
                    // The slow frames: when they came after the step, and how long each was.
                    let slow: Vec<String> = watch
                        .frames
                        .borrow()
                        .windows(2)
                        .filter(|w| w[1] > t && (w[1] - w[0]).as_millis() > 10)
                        .map(|w| format!("{:.0} ms at {:.0}", (w[1] - w[0]).as_secs_f64() * 1000.0, (w[1] - t).as_secs_f64() * 1000.0))
                        .collect();
                    watch.stop(&format!("{arg} (itself {took:.1} ms; {})", slow.join(", ")));
                    continue;
                }
                if verb == "idle" {
                    let (c, t, before) = (cpu(), Instant::now(), threads());
                    cx.background_executor().timer(Duration::from_millis(arg.parse().unwrap_or(5000))).await;
                    let wall = t.elapsed().as_secs_f64();
                    let mut busy: Vec<(f64, String)> = threads()
                        .into_iter()
                        .map(|(id, name, s)| ((s - before.iter().find(|b| b.0 == id).map_or(0.0, |b| b.2)) / wall * 100.0, if name.is_empty() { id.to_string() } else { name }))
                        .filter(|b| b.0 > 0.3)
                        .collect();
                    busy.sort_by(|a, b| b.0.total_cmp(&a.0));
                    let busy: Vec<String> = busy.iter().take(8).map(|(p, n)| format!("{n} {p:.1}")).collect();
                    say(format!("idle: {:.2} % of one core ({})", (cpu() - c) / wall * 100.0, busy.join(", ")));
                    continue;
                }
                let done = cx.update(|w, cx| step(&shell, verb, arg, started, w, cx));
                if let Err(e) = done {
                    say(format!("{line}: {e}"));
                }
            }
            _ = cx.update(|_, cx| cx.quit());
        })
        .detach();
}

pub fn step(shell: &Entity<Shell>, verb: &str, arg: &str, started: Instant, window: &mut Window, cx: &mut App) {
    match verb {
        "go" => shell.update(cx, |s, cx| {
            let (view, sub) = arg.split_once(':').unwrap_or((arg, ""));
            match view {
                "store" => {
                    let tab = match sub {
                        "bundles" => Tab::Bundles,
                        "night" => Tab::Night,
                        "past" => Tab::Past,
                        "history" => Tab::History,
                        "spending" => Tab::Spending,
                        _ => Tab::Daily,
                    };
                    s.store.update(cx, |p, cx| p.show(tab, cx));
                    s.go(View::Store, cx);
                }
                "collection" => {
                    s.collection.update(cx, |c, cx| c.show(sub.parse().unwrap_or(0), cx));
                    s.go(View::Collection, cx);
                }
                "settings" => {
                    s.settings.update(cx, |p, cx| {
                        p.show(
                            match sub {
                                "general" => crate::settings::GENERAL,
                                "network" => crate::settings::NETWORK,
                                "overlays" => crate::settings::OVERLAYS,
                                "clips" => crate::settings::CLIPS,
                                "data" => crate::settings::DATA,
                                "performance" => crate::settings::PERFORMANCE,
                                "stretch" => crate::settings::STRETCH,
                                "boost" => crate::settings::BOOST,
                                "diagnostics" => crate::settings::DIAGNOSTICS,
                                _ => crate::settings::ACCOUNTS,
                            },
                            cx,
                        )
                    });
                    s.go(View::Settings, cx);
                }
                "mmr" => {
                    s.go(View::Mmr, cx);
                    s.mmr.update(cx, |m, cx| m.pick(sub == "team", cx));
                }
                "loadout" => s.go(View::Loadout, cx),
                "missions" => s.go(View::Missions, cx),
                "mastery" => s.go(View::Mastery, cx),
                "party" => s.go(View::Party, cx),
                "hub" => s.go(View::Hub, cx),
                "lineups" => s.go(View::Lineups, cx),
                "replays" => s.go(View::Replays, cx),
                "clips" => s.go(View::Clips, cx),
                "career" => {
                    s.go(View::Career, cx);
                    s.career.update(cx, |c, cx| c.tab(sub.parse().unwrap_or(0), cx));
                }
                _ => s.go(View::Live, cx),
            }
        }),
        // Types a HenrikDev key and saves it; "-" takes it away.
        "henrik" => shell.read(cx).settings.read(cx).prices.clone().update(cx, |p, cx| p.type_key(if arg == "-" { "" } else { arg }, window, cx)),
        "search" => shell.read(cx).collection.clone().update(cx, |c: &mut Collection, cx| c.set_search(arg, window, cx)),
        "skin" => shell.update(cx, |s, cx| {
            let m = crate::backend::AppModel::global(cx).0.read(cx);
            let Some(k) = m.catalog.skins.iter().find(|k| k.name == arg) else { return say(format!("no skin {arg}")) };
            let open = OpenSkin { skin: k.id.clone(), ctx: SkinContext::default() };
            s.open_skin(open, window, cx);
        }),
        "preview" => say(format!("preview {arg}: {}", crate::preview::state(cx))),
        "wheel" => {
            let at = window.mouse_position();
            window.dispatch_event(PlatformInput::Scroll(ScrollEvent { position: at, delta: ScrollDelta::Lines(point(0.0, -arg.parse().unwrap_or(3.0))), ..Default::default() }), cx);
        }
        // The mock's own switch: idle, queue, pregame, ingame, noval.
        "phase" => {
            let b = crate::backend::AppModel::global(cx).0.read(cx).backend.clone();
            let url = format!("{}/__mock/phase?set={arg}", b.config.mock.clone().unwrap_or_default());
            b.ask(url);
        }
        "fault" => {
            let b = crate::backend::AppModel::global(cx).0.read(cx).backend.clone();
            b.ask(format!("{}/__mock/fault?{arg}", b.config.mock.clone().unwrap_or_default()));
        }
        "live" => {
            let l = crate::backend::AppModel::global(cx).0.read(cx).live.clone();
            let count = |r: &[sv_shared::live::Row]| (r.len(), r.iter().filter(|r| r.name.is_some()).count(), r.iter().filter(|r| matches!(r.ranks, sv_shared::live::Ranks::Done { .. })).count());
            let rows = match &*l {
                sv_shared::live::Live::AgentSelect(a) => format!("allies {:?} enemies {:?} side {:?}", count(&a.allies), count(&a.enemies), a.side),
                sv_shared::live::Live::InGame(g) => format!("mine {:?} theirs {:?}", count(&g.mine), count(&g.theirs)),
                _ => String::new(),
            };
            say(format!("live {arg}: {} {rows} (players, named, ranked)", l.phase().label()));
        }
        "open-player" => shell.update(cx, |s, cx| s.open_player(arg.into(), cx)),
        "back" => shell.update(cx, |s, cx| s.back(cx)),
        // The newest match in Career.
        "open-match" => shell.update(cx, |s, cx| {
            if let Some(id) = s.career.read(cx).newest() {
                s.open_match(id, window, cx);
            }
        }),
        "match-round" => {
            let (n, top) = arg.split_once(' ').unwrap_or((arg, "0"));
            if let Some(m) = shell.read(cx).match_sheet.clone() {
                m.update(cx, |m, cx| m.show_round(n.parse().unwrap_or(0), top.parse().unwrap_or(0.0), cx));
            }
        }
        "scroll-store" => shell.read(cx).store.clone().update(cx, |s, cx| {
            s.scroll.jump(arg.parse().unwrap_or(0.0));
            cx.notify();
        }),
        "store" => {
            let s = shell.read(cx).store.read(cx);
            say(format!("store {arg}: {}; {}", s.past.read(cx).summary(cx), s.spending.read(cx).summary()));
        }
        "paste" => {
            let s = shell.read(cx).store.read(cx).spending.clone();
            s.update(cx, |s, cx| s.try_paste(&arg.replace('|', "\n"), window, cx));
        }
        "watch" => {
            let m = crate::backend::AppModel::global(cx).0.clone();
            let id = m.read(cx).shop.daily.get(arg.parse().unwrap_or(0)).and_then(|i| i.skin_id.clone());
            m.update(cx, |m, cx| m.toggle_watch(&id.unwrap_or_default(), cx));
        }
        "mmr" => say(format!("mmr {arg}: {}", shell.read(cx).mmr.read(cx).summary())),
        "scroll-mmr" => shell.read(cx).mmr.clone().update(cx, |m, cx| m.jump(arg.parse().unwrap_or(0.0), cx)),
        "career" => say(format!("career {arg}: {}", shell.read(cx).career.read(cx).summary())),
        "loadout" => {
            let l = shell.read(cx).loadout.clone();
            say(format!("loadout {arg}: {}", l.update(cx, |l, cx| l.try_out(arg, cx))));
        }
        "missions" => say(format!("missions {arg}: {}", shell.read(cx).missions.read(cx).summary())),
        "scroll-missions" => shell.read(cx).missions.clone().update(cx, |m, cx| m.jump(arg.parse().unwrap_or(0.0), cx)),
        "mastery" => {
            let l = shell.read(cx).mastery.clone();
            say(format!("mastery {arg}: {}", l.update(cx, |l, cx| l.try_out(arg, cx))));
        }
        "party" => {
            let l = shell.read(cx).party.clone();
            say(format!("party {arg}: {}", l.update(cx, |l, cx| l.try_out(arg, cx))));
        }
        "hub" => {
            let l = shell.read(cx).hub.clone();
            say(format!("hub {arg}: {}", l.update(cx, |l, cx| l.try_out(arg, cx))));
        }
        "lineups" => {
            let l = shell.read(cx).lineups.clone();
            say(format!("lineups {arg}: {}", l.update(cx, |l, cx| l.try_out(arg, window, cx))));
        }
        "clips" => {
            let l = shell.read(cx).clips.clone();
            say(format!("clips {arg}: {}", l.update(cx, |l, cx| l.try_out(arg, window, cx))));
        }
        "replays" => {
            let l = shell.read(cx).replays.clone();
            say(format!("replays {arg}: {}", l.update(cx, |l, cx| l.try_out(arg, window, cx))));
        }
        // A test window is never in front, and the app doesn't hear of it. `behind` tells it.
        "behind" => cx.default_global::<crate::Main>().left = Some(Instant::now()),
        "let-go" => {
            if arg == "heap" {
                crate::pictures::give_back();
            }
            crate::usage::let_go(true);
        }
        "front" => {
            cx.default_global::<crate::Main>().left = None;
            crate::usage::come_back();
        }
        "mark" => say(format!("mark {arg}")),
        "map" => say(format!("{arg}: {}", map())),
        "heap" => say(format!("heap {arg}{}", crate::heap::report())),
        "tell" => crate::tray::tell("Awesome Valorant", arg),
        "release-video" => sv_media::release_device(),
        "close" => shell.update(cx, |s, cx| s.close_skin(cx)),
        "video" => {
            let Some(p) = shell.read(cx).sheet.as_ref().and_then(|s| s.read(cx).player.clone()) else { return say("no player".into()) };
            let (verb, n) = arg.split_once(' ').unwrap_or((arg, ""));
            if verb == "full" {
                p.update(cx, |p, cx| p.toggle_full(window, cx));
            }
            p.update(cx, |p, cx| match verb {
                "toggle" => p.toggle(cx),
                "seek" => p.seek(n.parse().unwrap_or(0.0), cx),
                _ => {}
            });
            say(format!("video: {:?}", p.read(cx).status()));
        }
        "sign-in" => shell.read(cx).settings.clone().update(cx, |s, cx| s.sign_in(None, false, cx)),
        "consent" => shell.read(cx).settings.clone().update(cx, |s, cx| s.agree(cx)),
        "turn-on" => shell.read(cx).settings.clone().update(cx, |s, cx| s.turn_on(cx)),
        "turn-off" => shell.read(cx).settings.clone().update(cx, |s, cx| s.turn_off(cx)),
        "clear" => {
            let what = if arg == "all" { "all" } else { ["Videos", "Images", "Store", "Collection"].into_iter().find(|c| *c == arg).unwrap_or("Videos") };
            shell.read(cx).settings.clone().update(cx, |s, cx| s.read_cache(Some(what), cx));
        }
        "limit" => shell.read(cx).settings.clone().update(cx, |s, cx| s.set_limit(arg.parse().unwrap_or(512), cx)),
        "set" => {
            let (k, v) = arg.split_once(' ').unwrap_or((arg, "true"));
            crate::backend::AppModel::global(cx).0.read(cx).backend.settings.set(k, serde_json::from_str(v).unwrap_or(serde_json::Value::Null));
        }
        "confirm" => shell.read(cx).settings.clone().update(cx, |s, cx| s.confirmed(cx)),
        "overlay" => shell.read(cx).settings.clone().update(cx, |s, cx| s.sample_overlay(cx)),
        "palette" => {
            if shell.read(cx).palette.is_none() {
                shell.update(cx, |s, cx| s.toggle_palette(window, cx));
            }
            if let Some(p) = shell.read(cx).palette.clone() {
                p.update(cx, |p, cx| match arg.split_once(' ') {
                    Some(("step", n)) => p.step(n.parse().unwrap_or(1), cx),
                    Some(("open", n)) => p.open(n.parse().unwrap_or(0), window, cx),
                    _ => p.set(arg, window, cx),
                });
            }
        }
        "pill" => {
            let pill = shell.read(cx).pill.clone();
            pill.update(cx, |p, cx| match arg {
                "accounts" => p.toggle(crate::pill::Open::Accounts, cx),
                "health" => p.toggle(crate::pill::Open::Health, cx),
                "check" => p.recheck(cx),
                "follow" => p.switch(None, "the Riot Client account".into(), cx),
                _ => {
                    let id = p.first_account(cx);
                    p.switch(id, "it".into(), cx);
                }
            });
        }
        "vault" => {
            let r = shell.read(cx).settings.read(cx).recovery.clone();
            let (what, rest) = arg.split_once(' ').unwrap_or((arg, ""));
            match what {
                "snapshot" => r.update(cx, |r, cx| r.snapshot(cx)),
                "export" => r.update(cx, |r, cx| r.export_to(rest.into(), cx)),
                "import" => r.update(cx, |r, cx| r.import_file(rest.into(), cx)),
                "restore" => r.update(cx, |r, cx| r.restore(rest.into(), cx)),
                _ => crate::backend::AppModel::global(cx).0.clone().update(cx, |m, cx| {
                    m.vault_tip = true;
                    cx.notify();
                }),
            }
        }
        "expired" => crate::backend::AppModel::global(cx).0.clone().update(cx, |m, cx| {
            m.expired = Some(arg.into());
            cx.notify();
        }),
        "update" => {
            let b = crate::backend::AppModel::global(cx).0.read(cx).backend.clone();
            match arg {
                "check" => crate::updates::check(&b),
                "install" => cx.defer(crate::updates::install),
                _ => say(format!("update: {:?}", b.updater.status())),
            }
        }
        "place" => shell.update(cx, |s, cx| say(format!("place {arg}: {}", s.place(cx).write()))),
        "tab" => cx.global::<crate::overlays::TheOverlays>().0.clone().update(cx, |o, cx| o.set_tab(arg == "on", cx)),
        // What is over the game right now, saved as pictures.
        "over" => {
            let both = cx.global::<crate::overlays::TheOverlays>().0.read(cx).both();
            for (o, name) in both.into_iter().zip(["map", "ranks"]) {
                let Some(o) = o else {
                    say(format!("over {arg}: {name} not made"));
                    continue;
                };
                let s = o.state();
                say(format!("over {arg}: {name} visible {} at {:?}", s.visible, s.bounds));
                if let Some(b) = o.picture() {
                    let rgba = b.bgra.as_chunks::<4>().0.iter().flat_map(|p| [p[2], p[1], p[0], p[3]]).collect();
                    let file = std::path::Path::new(&std::env::var("AV_SHOTS").unwrap_or("scratch/shots".into())).join(format!("{arg}-{name}.png"));
                    _ = image::RgbaImage::from_raw(b.width, b.height, rgba).map(|i| i.save(file));
                }
            }
        }
        "overlay-state" => say(format!("overlay: {:?}", shell.read(cx).settings.read(cx).overlay_state().map(|s| (s.visible, s.bounds)))),
        "account" => {
            let m = crate::backend::AppModel::global(cx).0.read(cx);
            say(format!(
                "source {:?}, accounts {:?}, val linked {}, last upload {}, error {:?}",
                m.source(),
                m.accounts.iter().map(|a| a.status).collect::<Vec<_>>(),
                m.val.linked,
                m.val.last_snapshot_at.is_some(),
                m.val.last_error
            ));
        }
        "pin" => shell.read(cx).settings.clone().update(cx, |s, cx| s.start_device(arg.into(), cx)),
        "click" => {
            let p: Vec<f32> = arg.split_whitespace().filter_map(|n| n.parse().ok()).collect();
            let at = point(px(p[0]), px(p[1]));
            for e in [
                PlatformInput::MouseMove(MouseMoveEvent { position: at, ..Default::default() }),
                PlatformInput::MouseDown(MouseDownEvent { position: at, click_count: 1, ..Default::default() }),
                PlatformInput::MouseUp(MouseUpEvent { position: at, click_count: 1, ..Default::default() }),
            ] {
                window.dispatch_event(e, cx);
            }
        }
        // drag <x> <y> <to x> <to y>
        "drag" => {
            let p: Vec<f32> = arg.split_whitespace().filter_map(|n| n.parse().ok()).collect();
            let (from, to) = (point(px(p[0]), px(p[1])), point(px(p[2]), px(p[3])));
            let held = Some(MouseButton::Left);
            for e in [
                PlatformInput::MouseMove(MouseMoveEvent { position: from, ..Default::default() }),
                PlatformInput::MouseDown(MouseDownEvent { position: from, click_count: 1, ..Default::default() }),
                PlatformInput::MouseMove(MouseMoveEvent { position: point((from.x + to.x) / 2.0, (from.y + to.y) / 2.0), pressed_button: held, ..Default::default() }),
                PlatformInput::MouseMove(MouseMoveEvent { position: to, pressed_button: held, ..Default::default() }),
                PlatformInput::MouseUp(MouseUpEvent { position: to, click_count: 1, ..Default::default() }),
            ] {
                window.dispatch_event(e, cx);
            }
        }
        "hover" => {
            let p: Vec<f32> = arg.split_whitespace().filter_map(|n| n.parse().ok()).collect();
            window.dispatch_event(PlatformInput::MouseMove(MouseMoveEvent { position: point(px(p[0]), px(p[1])), ..Default::default() }), cx);
        }
        "key" => {
            if let Ok(k) = Keystroke::parse_with_os(arg, OperatingSystem::Windows) {
                window.dispatch_keystroke(k.clone(), cx);
                window.dispatch_event(PlatformInput::KeyUp(KeyUpEvent { keystroke: k }), cx);
                if arg.ends_with("tab") {
                    say(format!("tab: {} at {:?}", window.focused(cx).is_some(), crate::ui::reached()));
                }
            }
        }
        "shot" => {
            let file = std::path::Path::new(&std::env::var("AV_SHOTS").unwrap_or("scratch/shots".into())).join(format!("{arg}.png"));
            match window.render_to_image() {
                Ok(i) => _ = i.save(&file).inspect_err(|e| say(format!("{}: {e}", file.display()))),
                Err(e) => say(format!("shot: {e}")),
            }
        }
        "memory" => {
            let (private, working) = memory();
            say(format!(
                "{arg}: {private:.0} MB private, {working:.0} MB working set, {:.1} MB of pictures, {} players, {} ms since the window",
                cx.global::<Pictures>().held() as f64 / 1048576.0,
                sv_media::live_players(),
                started.elapsed().as_millis()
            ));
        }
        "shop" => {
            let m = crate::backend::AppModel::global(cx).0.read(cx);
            say(format!(
                "shop {:?} saved {:?} error {:?}, {} skins, owned {}, trouble {:?}, val linked {}",
                m.shop.status,
                m.shop.cached,
                m.shop.error,
                m.catalog.skins.len(),
                m.owned.as_ref().map_or(0, |o| o.sets.levels.len()),
                m.trouble,
                m.val.linked
            ));
        }
        _ => say(format!("unknown step {verb}")),
    }
}

/// Turns the wheel over the grid and times every frame.
type Times = std::rc::Rc<std::cell::RefCell<Vec<Instant>>>;

/// The moments at which frames were drawn, from now until it is stopped. Everything is drawn anew each time.
struct Watch {
    frames: Times,
    on: std::rc::Rc<std::cell::Cell<bool>>,
    from: (f64, Instant),
}

impl Watch {
    fn start(cx: &mut AsyncWindowContext) -> Self {
        fn next(frames: Times, on: std::rc::Rc<std::cell::Cell<bool>>, w: &mut Window) {
            w.on_next_frame(move |w, _| {
                frames.borrow_mut().push(Instant::now());
                if on.get() {
                    next(frames, on, w);
                }
            });
            w.refresh();
        }
        let s = Self { frames: Times::default(), on: std::rc::Rc::new(std::cell::Cell::new(true)), from: (cpu(), Instant::now()) };
        let (f, o) = (s.frames.clone(), s.on.clone());
        _ = cx.update(|w, _| next(f, o, w));
        s
    }

    fn stop(self, what: &str) {
        self.on.set(false);
        let (busy, wall) = (cpu() - self.from.0, self.from.1.elapsed().as_secs_f64());
        let f = self.frames.borrow();
        let mut ms: Vec<f64> = f.windows(2).map(|w| (w[1] - w[0]).as_secs_f64() * 1000.0).collect();
        ms.sort_by(f64::total_cmp);
        let at = |p: f64| ms.get(((ms.len() as f64 * p) as usize).min(ms.len().saturating_sub(1))).copied().unwrap_or(0.0);
        say(format!(
            "{what}: {} frames in {wall:.1} s, median {:.1} ms, 95 % {:.1} ms, worst {:.1} ms, over 16.7 ms: {}, {:.0} % of one core",
            ms.len(),
            at(0.5),
            at(0.95),
            at(1.0),
            ms.iter().filter(|m| **m > 16.7).count(),
            busy / wall * 100.0
        ));
    }
}

/// The wheel over the middle of the page: down, and back up.
async fn scroll(what: &str, notches: usize, cx: &mut AsyncWindowContext) {
    let watch = Watch::start(cx);
    for i in 0..notches {
        let by = if i < notches * 2 / 3 { -3.0 } else { 3.0 };
        _ = cx.update(|w, cx| {
            let size = w.viewport_size();
            let at = point(size.width * 0.6, size.height * 0.6);
            w.dispatch_event(PlatformInput::Scroll(ScrollEvent { position: at, delta: ScrollDelta::Lines(point(0.0, by)), ..Default::default() }), cx);
        });
        cx.background_executor().timer(Duration::from_millis(60)).await;
    }
    watch.stop(what);
}

/// Presses, wheels and types wherever it lands. It proves nothing about what a button does, only that nothing falls over.
async fn monkey(shell: &Entity<Shell>, presses: u32, seed: u64, cx: &mut AsyncWindowContext) {
    const KEYS: [&str; 26] = [
        "escape",
        "enter",
        "space",
        "tab",
        "up",
        "down",
        "left",
        "right",
        "ctrl-1",
        "ctrl-2",
        "ctrl-3",
        "ctrl-5",
        "ctrl-6",
        "ctrl-7",
        "ctrl-8",
        "ctrl-9",
        "ctrl-0",
        "ctrl-k",
        "alt-left",
        "pageup",
        "pagedown",
        "backspace",
        "a",
        "7",
        "#",
        "f",
    ];
    let mut x = seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1;
    let mut dice = move |n: u64| {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        x % n
    };
    let mut seen = std::collections::BTreeMap::<String, u32>::new();
    for i in 0..presses {
        let (what, a, b) = (dice(20), dice(10_000) as f32 / 10_000.0, dice(10_000) as f32 / 10_000.0);
        let key = KEYS[dice(KEYS.len() as u64) as usize];
        let up = dice(2) == 0;
        let went = cx.update(|w, cx| {
            let size = w.viewport_size();
            let at = point(size.width * a, size.height * b);
            match what {
                0..=13 => step(shell, "click", &format!("{} {}", f32::from(at.x), f32::from(at.y)), Instant::now(), w, cx),
                14..=16 => {
                    w.dispatch_event(PlatformInput::Scroll(ScrollEvent { position: at, delta: ScrollDelta::Lines(point(0.0, if up { 3.0 } else { -3.0 })), ..Default::default() }), cx);
                }
                _ => step(shell, "key", key, Instant::now(), w, cx),
            }
            format!("{:?}", shell.read(cx).view)
        });
        match went {
            Ok(v) => *seen.entry(v).or_default() += 1,
            Err(e) => return say(format!("monkey {seed}: the window went after {i} presses: {e}")),
        }
        cx.background_executor().timer(Duration::from_millis(30 + dice(120))).await;
    }
    say(format!("monkey {seed}: {presses} presses, {:.0} MB private; {}", memory().0, seen.iter().map(|(v, n)| format!("{v} {n}")).collect::<Vec<_>>().join(", ")));
}
