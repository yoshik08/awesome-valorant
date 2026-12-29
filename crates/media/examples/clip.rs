//! Plays, pauses, seeks and closes a real clip without a window or sound, then opens and closes it many times and
//! reports memory. `cargo run --release -p sv-media --example clip -- <file or https address> [opens]`
#![allow(clippy::print_stdout, reason = "a command-line check")]

use std::sync::mpsc::channel;
use std::time::{Duration, Instant};
use sv_media::{Player, PlayerOptions, VideoState, live_players, release_device};
use windows::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX};
use windows::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};

fn cpu() -> f64 {
    let mut t = [windows::Win32::Foundation::FILETIME::default(); 4];
    let [a, b, k, u] = &mut t;
    unsafe { GetProcessTimes(GetCurrentProcess(), a, b, k, u).expect("own process") };
    [t[2], t[3]].iter().map(|f| ((u64::from(f.dwHighDateTime) << 32) | u64::from(f.dwLowDateTime)) as f64 / 1e7).sum()
}

fn private_mb() -> f64 {
    let mut c = PROCESS_MEMORY_COUNTERS_EX::default();
    let size = size_of_val(&c) as u32;
    unsafe { GetProcessMemoryInfo(GetCurrentProcess(), (&raw mut c).cast(), size).expect("own process") };
    c.PrivateUsage as f64 / 1048576.0
}

fn main() {
    let mut args = std::env::args().skip(1);
    let source = args.next().expect("a clip");
    let opens: usize = args.next().and_then(|n| n.parse().ok()).unwrap_or(0);
    let options = || PlayerOptions { source: source.clone(), width: 832, height: 704, muted: true, looped: false, autoplay: true };
    println!("start: {:.0} MB", private_mb());
    let (tx, rx) = channel();
    let t0 = Instant::now();
    let p = Player::open(options(), move || _ = tx.send(()));
    let wait = |what: &str, ok: &dyn Fn() -> bool| {
        let t = Instant::now();
        while !ok() {
            assert!(t.elapsed() < Duration::from_secs(15), "{what}: {:?}", p.status());
            let _ = rx.recv_timeout(Duration::from_millis(50));
        }
        t.elapsed().as_millis()
    };
    wait("first frame", &|| p.status().started);
    println!("first frame after {} ms, {:?}", t0.elapsed().as_millis(), p.status());
    let first = p.take_frame().expect("a frame");
    let (mut frames, t, c) = (0, Instant::now(), cpu());
    while t.elapsed() < Duration::from_secs(3) {
        let _ = rx.recv_timeout(Duration::from_millis(50));
        frames += usize::from(p.take_frame().is_some());
    }
    println!("{:.1} frames a second at {first:?}, {:.0} MB while playing, {:.0} % of one core", frames as f64 / 3.0, private_mb(), (cpu() - c) / 3.0 * 100.0);
    p.pause();
    wait("pause", &|| p.status().state == VideoState::Paused);
    let _ = p.take_frame();
    let to = p.status().duration / 2.0;
    p.seek(to);
    let sought = std::cell::RefCell::new(None);
    let ms = wait("the frame after a seek while paused", &|| {
        let mut s = sought.borrow_mut();
        *s = p.take_frame().or(s.take());
        s.as_ref().is_some_and(|f| *f != first)
    });
    let sought = sought.take();
    println!("seek to {to:.1} s while paused: new frame in {ms} ms, different picture: {}", sought.is_some_and(|f| f != first));
    p.play();
    p.seek(p.status().duration - 0.4);
    wait("the end", &|| p.status().state == VideoState::Ended);
    p.play();
    wait("replay after the end", &|| p.status().state == VideoState::Playing && p.status().time < to);
    println!("end and replay fine");
    let t = Instant::now();
    drop(p);
    while live_players() > 0 {
        std::thread::sleep(Duration::from_millis(5));
    }
    println!("closed in {} ms, {:.0} MB", t.elapsed().as_millis(), private_mb());
    for n in 1..=opens {
        let t = Instant::now();
        let p = Player::open(options(), || {});
        while !p.status().started {
            assert_ne!(p.status().state, VideoState::Failed);
            std::thread::sleep(Duration::from_millis(5));
        }
        if n <= 3 {
            println!("open {n}: first frame after {} ms", t.elapsed().as_millis());
        }
        drop(p);
        while live_players() > 0 {
            std::thread::sleep(Duration::from_millis(5));
        }
        if n % 10 == 0 {
            println!("after {n} opens: {:.0} MB", private_mb());
        }
    }
    if opens > 0 {
        release_device();
        std::thread::sleep(Duration::from_secs(1));
        println!("device released: {:.0} MB", private_mb());
    }
}
