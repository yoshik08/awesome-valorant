//! Records a window on a real Windows: a pretend game that draws Valorant's kill list, and flashes and beeps together once a
//! second. Needs a desktop, so it only runs when AV_RECORD is set: "processor" allows a machine without a video chip, as
//! GitHub's are, and "windows" leaves NVIDIA's own way out, as on AMD and Intel. The beeps are silent unless AV_RECORD_BEEP
//! says how loud (1500 is quiet): somebody may be sitting here.
//!
//! AV_CLIPS=<folder> looks at the clips in a folder the way the recorder did, and compares what it finds with the kills that
//! Riot's details say are in them. AV_CLIPS_OUT=<folder> gets a picture of each difference: they show other players' names,
//! so they never belong into this repository.
//!
//! AV_RECORD_COST=<seconds> records 1920x1080 at 60 instead and says what that takes. The game is a process of its own then.
#![cfg(windows)]

use std::io::{BufRead, BufReader, Read, Seek};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering::SeqCst};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use sv_recorder::{Done, Keeper, Options, Quality, Recorder, Sound};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Media::Audio::*;
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::ProcessStatus::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, w};

/// GitHub's monitors are 1024 wide, and nothing is drawn beyond their edge.
const SIZE: (i32, i32) = (960, 540);
type Row = (usize, f32);

/// What the list shows at each second: (row, how wide). All are your kills.
fn rows(second: f32) -> Vec<Row> {
    // Kills at 5, 8 and 11 seconds; a row stays for five.
    let kills = [(5.0, 455.0), (8.0, 420.0), (11.0, 480.0f32)];
    kills.iter().filter(|k| (k.0..k.0 + 5.0).contains(&second)).enumerate().map(|(i, k)| (i, k.1)).collect()
}

/// The flash and the beep last this long, at the start of each second.
const BEEP: f32 = 0.1;
/// Where it flashes, as parts of the picture: a corner that holds nothing else.
const FLASH: f32 = 0.125;

fn paint(px: &mut [u32], size: (i32, i32), rows: &[Row], second: f32, frame: u32) {
    let (w, h) = (size.0 as usize, size.1 as usize);
    let s = h as f32 / 1080.0;
    px.fill(0x6e5c46);
    // Something that moves, and a bar that tells the time.
    let x = frame as usize * 7 % (w - 60);
    for y in h * 5 / 9..h * 7 / 9 {
        px[y * w + x..][..60].fill(0x3060c0);
    }
    let light = if second.fract() < BEEP { 0xffffff } else { 0 };
    for y in 0..(h as f32 * FLASH) as usize {
        px[y * w..][..(w as f32 * FLASH) as usize].fill(light);
    }
    let mut fill = |from: f32, to: f32, top: f32, bottom: f32, c: u32| {
        let x = |v: f32| w - (v * s).round() as usize;
        for y in (top * s).round() as usize..((bottom * s).round() as usize).max((top * s).round() as usize + 1) {
            px[y * w + x(from)..y * w + x(to)].fill(c);
        }
    };
    for (n, wide) in rows {
        let top = 96.0 + 39.0 * *n as f32;
        fill(*wide, 190.0, top, top + 33.0, 0x5eb8a0);
        fill(190.0, 20.0, top, top + 33.0, 0xf05454);
        fill(*wide, wide - 54.0, top, top + 33.0, 0x3c323c);
        for (a, b) in [(top, top + 2.0), (top + 31.0, top + 33.0)] {
            fill(*wide, wide - 95.0, a, b, 0xeae782);
        }
        fill(*wide, wide - 3.0, top, top + 33.0, 0xeae782);
    }
}

unsafe extern "system" fn proc(w: HWND, m: u32, a: WPARAM, b: LPARAM) -> LRESULT {
    unsafe { DefWindowProcW(w, m, a, b) }
}

/// How loud the beeps are. At 0 a sound is played all the same, but it is silence.
fn loudness() -> f32 {
    std::env::var("AV_RECORD_BEEP").ok().and_then(|v| v.parse().ok()).unwrap_or(0.0)
}

/// Beeps at the start of every second. Gives nothing on a machine without a sound device.
struct Beeps(HWAVEOUT, Box<WAVEHDR>, Vec<i16>);

impl Beeps {
    fn start() -> Option<Self> {
        let format = WAVEFORMATEX { wFormatTag: WAVE_FORMAT_PCM as u16, nChannels: 1, nSamplesPerSec: 48_000, nAvgBytesPerSec: 96_000, nBlockAlign: 2, wBitsPerSample: 16, cbSize: 0 };
        let (mut pcm, loud) = (vec![0i16; 48_000], loudness());
        for (i, s) in pcm.iter_mut().take((48_000.0 * BEEP) as usize).enumerate() {
            *s = ((i as f32 * 1000.0 * std::f32::consts::TAU / 48_000.0).sin() * loud) as i16;
        }
        unsafe {
            let mut out = HWAVEOUT::default();
            if waveOutOpen(Some(&mut out), WAVE_MAPPER, &format, None, None, CALLBACK_NULL) != 0 {
                return None;
            }
            let mut head =
                Box::new(WAVEHDR { lpData: windows::core::PSTR(pcm.as_mut_ptr().cast()), dwBufferLength: 96_000, dwFlags: WHDR_BEGINLOOP | WHDR_ENDLOOP, dwLoops: u32::MAX, ..Default::default() });
            assert_eq!(waveOutPrepareHeader(out, &mut *head, size_of::<WAVEHDR>() as u32), 0);
            assert_eq!(waveOutWrite(out, &mut *head, size_of::<WAVEHDR>() as u32), 0);
            Some(Self(out, head, pcm))
        }
    }
}

impl Drop for Beeps {
    fn drop(&mut self) {
        unsafe {
            _ = waveOutReset(self.0);
            _ = waveOutUnprepareHeader(self.0, &mut *self.1, size_of::<WAVEHDR>() as u32);
            _ = waveOutClose(self.0);
        }
        self.2.clear();
    }
}

/// The pretend game. It lies behind every other window and never takes the keyboard: somebody may be working here.
/// `busy`: a picture as hard to encode as a game's. `ready` gets the window, and whether it can be heard.
fn game(size: (i32, i32), busy: bool, ready: impl FnOnce(isize, bool), stop: &AtomicBool) {
    unsafe {
        // Else the window gets smaller on a monitor with enlarged text.
        _ = SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let class = WNDCLASSW { lpfnWndProc: Some(proc), lpszClassName: w!("PretendGame"), ..Default::default() };
        RegisterClassW(&class);
        let hwnd = CreateWindowExW(WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW, w!("PretendGame"), w!("Pretend game"), WS_POPUP, 0, 0, size.0, size.1, None, None, None, None).unwrap();
        SetWindowPos(hwnd, Some(HWND_BOTTOM), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW).unwrap();
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: size.0, biHeight: -size.1, biPlanes: 1, biBitCount: 32, ..Default::default() },
            ..Default::default()
        };
        let (w, h) = (size.0 as usize, size.1 as usize);
        let mut px = vec![0u32; w * h];
        // Coarse noise, twice as wide as the picture, so that it can pass by.
        let mut seed = 1u32;
        let mut noise = vec![0u32; if busy { 2 * w * h } else { 0 }];
        for y in 0..if busy { h } else { 0 } {
            for x in 0..2 * w {
                noise[y * 2 * w + x] = if y % 4 > 0 {
                    noise[(y - 1) * 2 * w + x]
                } else if x % 4 > 0 {
                    noise[y * 2 * w + x - 1]
                } else {
                    seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                    (seed >> 8) & 0x7f7f7f
                };
            }
        }
        let beeps = Beeps::start();
        let began = Instant::now();
        ready(hwnd.0 as isize, beeps.is_some() && loudness() > 0.0);
        for frame in 0.. {
            if stop.load(SeqCst) {
                break;
            }
            let mut m = MSG::default();
            while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                DispatchMessageW(&m);
            }
            let second = began.elapsed().as_secs_f32();
            if busy {
                let x = frame as usize * 5 % w;
                for y in 0..h {
                    px[y * w..][..w].copy_from_slice(&noise[y * 2 * w + x..][..w]);
                }
            } else {
                paint(&mut px, size, &rows(second), second, frame);
            }
            let dc = GetDC(Some(hwnd));
            StretchDIBits(dc, 0, 0, size.0, size.1, 0, 0, size.0, size.1, Some(px.as_ptr().cast()), &info, DIB_RGB_COLORS, SRCCOPY);
            ReleaseDC(Some(hwnd), dc);
            std::thread::sleep(Duration::from_millis(if busy { 4 } else { 12 }));
        }
        drop(beeps);
        _ = DestroyWindow(hwnd);
    }
}

struct Shelf {
    dir: PathBuf,
    saved: Mutex<Vec<(PathBuf, Done)>>,
    trouble: Mutex<Vec<String>>,
}

impl Keeper for Shelf {
    fn file(&self, id: u64) -> PathBuf {
        self.dir.join(format!("{id}.mp4"))
    }
    fn keep(&self, done: &Done) -> Option<Vec<u8>> {
        Some(format!("{{\"id\":{}}}", done.id).into_bytes())
    }
    fn saved(&self, file: PathBuf, done: &Done) {
        self.saved.lock().unwrap().push((file, done.clone()));
    }
    fn trouble(&self, text: &str) {
        eprintln!("trouble: {text}");
        self.trouble.lock().unwrap().push(text.into());
    }
}

/// What Windows' own decoder makes of a clip.
#[derive(Debug, Default)]
struct Seen {
    /// When each picture is shown, in ms.
    pictures: Vec<i64>,
    /// When the flashes and the beeps begin, in ms.
    flashes: Vec<i64>,
    beeps: Vec<i64>,
    /// The background's colour in the video: brightness, and the two others.
    colour: [u8; 3],
}

impl Seen {
    /// The longest time that one picture stays.
    fn longest(&self) -> i64 {
        self.pictures.windows(2).map(|p| p[1] - p[0]).max().unwrap_or(0)
    }
    /// How much later than its flash each beep is heard.
    fn late(&self) -> Vec<i64> {
        self.flashes.iter().filter_map(|f| self.beeps.iter().map(|b| b - f).min_by_key(|d| d.abs())).filter(|d| d.abs() < 500).collect()
    }
}

/// The moments where something begins that wasn't there before.
fn begins(all: impl Iterator<Item = (i64, bool)>) -> Vec<i64> {
    let mut before = true;
    all.filter_map(|(t, on)| (!std::mem::replace(&mut before, on) && on).then_some(t)).collect()
}

fn decoded(file: &std::path::Path) -> Seen {
    unsafe {
        let reader = MFCreateSourceReaderFromURL(&HSTRING::from(file), None).unwrap();
        let (mut light, mut loud, mut colour) = (Vec::new(), Vec::new(), [0; 3]);
        for (stream, format) in [(MF_SOURCE_READER_FIRST_VIDEO_STREAM, MFVideoFormat_NV12), (MF_SOURCE_READER_FIRST_AUDIO_STREAM, MFAudioFormat_PCM)] {
            let video = stream == MF_SOURCE_READER_FIRST_VIDEO_STREAM;
            let t = MFCreateMediaType().unwrap();
            t.SetGUID(&MF_MT_MAJOR_TYPE, if video { &MFMediaType_Video } else { &MFMediaType_Audio }).unwrap();
            t.SetGUID(&MF_MT_SUBTYPE, &format).unwrap();
            if reader.SetCurrentMediaType(stream.0 as u32, None, &t).is_err() {
                continue;
            }
            loop {
                let (mut flags, mut time, mut sample) = (0, 0, None);
                reader.ReadSample(stream.0 as u32, 0, None, Some(&mut flags), Some(&mut time), Some(&mut sample)).unwrap();
                if let Some(s) = sample {
                    let b = s.ConvertToContiguousBuffer().unwrap();
                    let (mut at, mut n) = (std::ptr::null_mut(), 0);
                    b.Lock(&mut at, None, Some(&mut n)).unwrap();
                    let data = std::slice::from_raw_parts(at, n as usize);
                    if video {
                        assert!(light.last().is_none_or(|l: &(i64, bool)| time / 10_000 > l.0), "pictures go forward");
                        // A place in the middle, above the moving bar, where nothing else is.
                        let (w, h) = (SIZE.0 as usize, SIZE.1 as usize);
                        let (x, y) = (w / 2, (h / 4) & !1);
                        // The decoder adds lines below until the height divides by 16.
                        let lines = data.len() * 2 / 3 / w;
                        colour = [data[y * w + x], data[lines * w + y / 2 * w + x], data[lines * w + y / 2 * w + x + 1]];
                        // The flash is in the upper left corner, and this pixel well inside it.
                        light.push((time / 10_000, data[20 * SIZE.0 as usize + 20] > 128));
                    } else {
                        // Of every 5 ms, whether anything is heard. Two channels of 16 bits.
                        for (i, piece) in data.chunks(240 * 4).enumerate() {
                            let peak = piece.as_chunks::<2>().0.iter().map(|s| i16::from_le_bytes(*s).unsigned_abs()).max().unwrap_or(0);
                            loud.push((time / 10_000 + i as i64 * 5, peak > 200));
                        }
                    }
                    b.Unlock().unwrap();
                }
                if flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 {
                    break;
                }
            }
        }
        Seen { pictures: light.iter().map(|l| l.0).collect(), flashes: begins(light.into_iter()), beeps: begins(loud.into_iter()), colour }
    }
}

/// The recorder's own words, for whoever reads them.
fn listen() {
    struct Print;
    impl log::Log for Print {
        fn enabled(&self, _: &log::Metadata) -> bool {
            true
        }
        fn log(&self, r: &log::Record) {
            eprintln!("{}: {}", r.level(), r.args());
        }
        fn flush(&self) {}
    }
    _ = log::set_logger(&Print);
    log::set_max_level(log::LevelFilter::Debug);
}

#[test]
fn a_pretend_match_becomes_clips() {
    let Some(mode) = std::env::var_os("AV_RECORD") else { return eprintln!("AV_RECORD isn’t set") };
    listen();
    unsafe {
        _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        MFStartup(MF_VERSION, MFSTARTUP_FULL).unwrap();
    }
    let dir = std::env::var_os("AV_RECORD_TO").map(PathBuf::from).unwrap_or_else(|| std::env::temp_dir().join(format!("av-record-{}", std::process::id())));
    std::fs::create_dir_all(&dir).unwrap();
    let (window, stop) = (Arc::new(AtomicI64::new(0)), Arc::new(AtomicBool::new(false)));
    let heard = Arc::new(AtomicBool::new(false));
    let (w, s, h) = (window.clone(), stop.clone(), heard.clone());
    let ready = move |hwnd: isize, sound: bool| {
        h.store(sound, SeqCst);
        w.store(hwnd as i64, SeqCst);
    };
    let game = std::thread::spawn(move || game(SIZE, false, ready, &s));
    while window.load(SeqCst) == 0 {
        std::thread::sleep(Duration::from_millis(5));
    }
    let began = Instant::now();
    let shelf = Arc::new(Shelf { dir: dir.clone(), saved: Mutex::default(), trouble: Mutex::default() });
    let o = Options {
        window: window.load(SeqCst) as isize,
        panel: None,
        lines: 720,
        fps: 30,
        quality: Quality::Light,
        sound: Some(Sound { process: std::process::id(), microphone: None, volume: 100 }),
        key: 5,
        before: 2,
        after: 2,
        watch: true,
        comes_back: false,
        quiet: 110,
        allow_processor: mode == "processor",
        through_windows: mode == "windows",
    };
    let r = Recorder::start(o, shelf.clone()).unwrap();
    r.round(0, 0);
    let mut most = 0;
    for second in 1..=17 {
        std::thread::sleep(Duration::from_secs(second).saturating_sub(began.elapsed()));
        let s = r.status();
        most = most.max(s.memory);
        eprintln!("{second} s: {s:?}");
        match second {
            14 => r.round(1, 0),
            15 => r.save(),
            _ => {}
        }
    }
    let status = r.status();
    r.stop();
    stop.store(true, SeqCst);
    game.join().unwrap();

    let saved = shelf.saved.lock().unwrap().clone();
    for (f, d) in &saved {
        let seen = decoded(f);
        eprintln!("{} {} bytes {d:?}", f.display(), std::fs::metadata(f).unwrap().len());
        eprintln!("  {} pictures, the longest stays {} ms; beeps come {:?} ms after their flashes; the background is {:?}", seen.pictures.len(), seen.longest(), seen.late(), seen.colour);
    }
    // What the recorder saw, for whoever reads the log of a machine far away.
    if let Some((f, _)) = saved.first().filter(|_| mode == "processor") {
        let photo = sv_recorder::mp4::read_note(&mut std::fs::File::open(f).unwrap()).unwrap().1;
        eprintln!("PHOTO {}", photo.iter().map(|b| format!("{b:02x}")).collect::<String>());
    }
    assert!(status.recording && status.trouble.is_none(), "{status:?}");
    assert_eq!(saved.len(), 2, "the round and the key");
    let (fight, key) = (saved.iter().find(|s| !s.1.manual).unwrap(), saved.iter().find(|s| s.1.manual).unwrap());
    // One piece: each fight's 2 + 2 seconds touch the next one's.
    assert_eq!((fight.1.kills.len(), fight.1.parts.len(), fight.1.round), (3, 1, Some(0)));
    let gaps: Vec<i64> = fight.1.kills.windows(2).map(|k| k[1].0 - k[0].0).collect();
    assert!(gaps.iter().all(|g| (g - 3000).abs() < 600), "{gaps:?}");
    assert!((9500..12_500).contains(&fight.1.length), "{}", fight.1.length);
    assert!((4500..7000).contains(&key.1.length), "{}", key.1.length);
    for (f, d) in &saved {
        let seen = decoded(f);
        // 0x6e5c46 in the video's colours. A player's driver may still change them on the way to the screen.
        assert!(seen.colour.iter().zip([97i32, 117, 137]).all(|(c, should)| (i32::from(*c) - should).abs() <= 3), "the background is {:?}", seen.colour);
        let (pictures, last) = (seen.pictures.len() as i64, *seen.pictures.last().unwrap());
        // GitHub's machines are slow, so not every picture makes it. With a video chip there is no such excuse.
        let (least, longest) = if mode == "processor" { (50, 1000) } else { (97, 70) };
        assert!(pictures > d.length * 30 / 1000 * least / 100 && (last - d.length).abs() < 1000, "{pictures} pictures, {last} ms");
        assert!(seen.longest() <= longest, "one picture stays {} ms", seen.longest());
        if heard.load(SeqCst) {
            let late = seen.late();
            assert!(late.len() + 1 >= seen.flashes.len() && late.iter().all(|l| l.abs() < 120), "heard {late:?} ms after {:?}", seen.flashes);
        } else {
            eprintln!("silent, or no sound device: whether the game can be heard wasn't tried");
        }
        let mut file = std::fs::File::open(f).unwrap();
        let (note, photo) = sv_recorder::mp4::read_note(&mut file).unwrap();
        assert_eq!(note, format!("{{\"id\":{}}}", d.id).into_bytes());
        assert!(photo.starts_with(&[0xff, 0xd8]), "a little picture");
        file.rewind().unwrap();
        file.read_exact(&mut [0; 8]).unwrap();
    }
    assert!(most < 30 << 20, "{most} bytes in memory");
    if std::env::var_os("AV_RECORD_TO").is_none() {
        _ = std::fs::remove_dir_all(dir);
    }
}

/// The game of the test below. That starts it.
#[test]
fn only_the_game() {
    if std::env::var_os("AV_RECORD_GAME").is_none() {
        return;
    }
    let stop = Arc::new(AtomicBool::new(false));
    let s = stop.clone();
    // It ends with whoever started it.
    std::thread::spawn(move || {
        _ = std::io::stdin().read(&mut [0]);
        s.store(true, SeqCst);
    });
    game((1920, 1080), true, |hwnd, _| eprintln!("WINDOW {hwnd}"), &stop);
}

/// This process so far: processor time in 100 ns, and its private memory.
fn used() -> (i64, usize) {
    unsafe {
        let me = GetCurrentProcess();
        let (mut a, mut b, mut kernel, mut user) = Default::default();
        GetProcessTimes(me, &mut a, &mut b, &mut kernel, &mut user).unwrap();
        let time = |t: FILETIME| i64::from(t.dwHighDateTime) << 32 | i64::from(t.dwLowDateTime);
        let mut m = PROCESS_MEMORY_COUNTERS_EX { cb: size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32, ..Default::default() };
        K32GetProcessMemoryInfo(me, (&raw mut m).cast(), m.cb).unwrap();
        (time(kernel) + time(user), m.PrivateUsage)
    }
}

/// What the app's defaults take: 1080p at 60, the last 30 seconds in memory, looking for kills.
#[test]
fn what_recording_takes() {
    let Some(seconds) = std::env::var("AV_RECORD_COST").ok().and_then(|s| s.parse::<u64>().ok()) else { return };
    listen();
    let mut child = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["only_the_game", "--exact", "--nocapture"])
        .env("AV_RECORD_GAME", "1")
        .env_remove("AV_RECORD_COST")
        .stdin(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let window = BufReader::new(child.stderr.take().unwrap()).lines().map_while(Result::ok).find_map(|l| l.strip_prefix("WINDOW ")?.parse::<isize>().ok()).unwrap();
    let dir = std::env::temp_dir().join(format!("av-cost-{}", std::process::id()));
    let shelf = Arc::new(Shelf { dir: dir.clone(), saved: Mutex::default(), trouble: Mutex::default() });
    let before = used().1;
    let o = Options {
        window,
        panel: None,
        lines: 1080,
        fps: 60,
        quality: Quality::High,
        sound: Some(Sound { process: child.id(), microphone: None, volume: 100 }),
        key: 30,
        before: 8,
        after: 4,
        watch: true,
        comes_back: false,
        quiet: 110,
        allow_processor: false,
        through_windows: std::env::var_os("AV_RECORD").is_some_and(|m| m == "windows"),
    };
    let r = Recorder::start(o, shelf).unwrap();
    // The memory is full by then.
    let full = std::env::var("AV_RECORD_WARM").ok().and_then(|s| s.parse().ok()).unwrap_or(35);
    std::thread::sleep(Duration::from_secs(full));
    eprintln!("MEASURE {}", std::process::id());
    let (began, from, first) = (Instant::now(), used(), r.status());
    std::thread::sleep(Duration::from_secs(seconds));
    let (to, last, took) = (used(), r.status(), began.elapsed().as_secs_f64());
    eprintln!("DONE");
    r.stop();
    drop(child.stdin.take());
    _ = child.wait();
    _ = std::fs::remove_dir_all(dir);
    // The app goes on after a match. Once this crashed a second later, in a library that Windows had unloaded.
    eprintln!("GONE");
    std::thread::sleep(Duration::from_secs(std::env::var("AV_RECORD_REST").ok().and_then(|s| s.parse().ok()).unwrap_or(3)));
    eprintln!("{last:?}");
    eprintln!(
        "{}: {:.1} % of one core, {:.0} MB private ({:.0} before, {:.0} of it pictures and sound), {:.1} pictures a second, {} left out",
        last.encoder,
        (to.0 - from.0) as f64 / 1e5 / took,
        to.1 as f64 / 1048576.0,
        before as f64 / 1048576.0,
        last.memory as f64 / 1048576.0,
        (last.pictures - first.pictures) as f64 / took,
        last.dropped - first.dropped
    );
    assert!(last.recording && last.trouble.is_none(), "{last:?}");
}

/// The corner of a picture in the video's colours, as the graphics card would have given it. `lines`: how many the decoder
/// gives, `h` how many of them are picture.
fn corner_of(nv12: &[u8], (w, h): (usize, usize), lines: usize) -> (Vec<u8>, (usize, usize)) {
    let (x0, y0, cw, ch) = sv_shared::killfeed::corner(w as u32, h as u32);
    let mut out = Vec::with_capacity((cw * ch * 4) as usize);
    for y in y0 as usize..(y0 + ch) as usize {
        for x in x0 as usize..(x0 + cw) as usize {
            let l = 1.1644 * (f32::from(nv12[y * w + x]) - 16.0);
            let c = lines * w + y / 2 * w + x / 2 * 2;
            let (u, v) = (f32::from(nv12[c]) - 128.0, f32::from(nv12[c + 1]) - 128.0);
            out.extend([l + 2.1124 * u, l - 0.2132 * u - 0.5329 * v, l + 1.7927 * v, 255.0].map(|c| c.clamp(0.0, 255.0) as u8));
        }
    }
    (out, (cw as usize, ch as usize))
}

#[test]
fn what_real_clips_show() {
    use sv_shared::highlights::{Info, Moment, Tracker};
    use sv_shared::killfeed::Corner;
    let Some(folder) = std::env::var_os("AV_CLIPS") else { return };
    let out = std::env::var_os("AV_CLIPS_OUT").map(PathBuf::from);
    let say = std::env::var_os("AV_CLIPS_ROWS").is_some();
    unsafe {
        _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        MFStartup(MF_VERSION, MFSTARTUP_FULL).unwrap();
    }
    let mut files: Vec<PathBuf> = std::fs::read_dir(folder).unwrap().flatten().map(|f| f.path()).filter(|f| f.extension().is_some_and(|e| e == "mp4")).collect();
    files.sort();
    let (files, sums) = (Mutex::new(files), Mutex::new((0, 0, 0)));
    let work = || {
        unsafe { _ = CoInitializeEx(None, COINIT_MULTITHREADED) };
        loop {
            let Some(f) = files.lock().unwrap().pop() else { return };
            // The app may give it another name meanwhile.
            let Some(words) = std::fs::File::open(&f).ok().and_then(|mut f| sv_recorder::mp4::read_words(&mut f).ok()) else { continue };
            let info: Info = serde_json::from_slice(&words).unwrap();
            let (mut tracker, mut found, mut deaths, mut covered, mut looks) = (Tracker::default(), Vec::new(), Vec::new(), 0, 0);
            let mut corners: Vec<(i64, Vec<u8>, (usize, usize))> = Vec::new();
            let (mut loudest, mut heard, mut pieces) = (0u16, 0usize, 0usize);
            unsafe {
                let reader = MFCreateSourceReaderFromURL(&HSTRING::from(f.as_path()), None).unwrap();
                for (stream, kind, format) in
                    [(MF_SOURCE_READER_FIRST_VIDEO_STREAM, MFMediaType_Video, MFVideoFormat_NV12), (MF_SOURCE_READER_FIRST_AUDIO_STREAM, MFMediaType_Audio, MFAudioFormat_PCM)]
                {
                    let stream = stream.0 as u32;
                    let t = MFCreateMediaType().unwrap();
                    t.SetGUID(&MF_MT_MAJOR_TYPE, &kind).unwrap();
                    t.SetGUID(&MF_MT_SUBTYPE, &format).unwrap();
                    if reader.SetCurrentMediaType(stream, None, &t).is_err() {
                        continue;
                    }
                    let size = reader.GetNativeMediaType(stream, 0).unwrap().GetUINT64(&MF_MT_FRAME_SIZE).unwrap_or(0);
                    let (w, h) = ((size >> 32) as usize, (size & 0xffff_ffff) as usize);
                    let mut next = 0;
                    loop {
                        let (mut flags, mut time, mut sample) = (0, 0, None);
                        reader.ReadSample(stream, 0, None, Some(&mut flags), Some(&mut time), Some(&mut sample)).unwrap();
                        let at = time / 10_000;
                        if let Some(s) = sample.filter(|_| w == 0 || at >= next) {
                            let b = s.ConvertToContiguousBuffer().unwrap();
                            let (mut p, mut n) = (std::ptr::null_mut(), 0);
                            b.Lock(&mut p, None, Some(&mut n)).unwrap();
                            let data = std::slice::from_raw_parts(p, n as usize);
                            if w > 0 {
                                // Four looks a second, as while recording.
                                next = at + 250;
                                let (bgra, (cw, ch)) = corner_of(data, (w, h), data.len() * 2 / 3 / w);
                                let seen = Corner { bgra: &bgra, pitch: cw * 4, width: cw, lines: ch, height: h as u32 }.look();
                                (looks, covered) = (looks + 1, covered + u32::from(seen.is_none()));
                                if let Some(rows) = seen.filter(|r| say && r.iter().any(Option::is_some)) {
                                    eprintln!("ROW {} {at} {rows:?}", f.file_stem().unwrap().display());
                                }
                                for m in tracker.look(&seen, at) {
                                    match m {
                                        Moment::Kill(t) => found.push(t),
                                        Moment::Death(t) => deaths.push(t),
                                    }
                                }
                                corners.push((at, bgra, (cw, ch)));
                            } else {
                                for piece in data.chunks(19_200) {
                                    let peak = piece.as_chunks::<2>().0.iter().map(|s| i16::from_le_bytes(*s).unsigned_abs()).max().unwrap_or(0);
                                    (loudest, heard, pieces) = (loudest.max(peak), heard + usize::from(peak > 100), pieces + 1);
                                }
                            }
                            b.Unlock().unwrap();
                        }
                        if flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 {
                            break;
                        }
                    }
                }
            }
            // A kill just before the clip begins is still in the list, so only what is well inside is compared.
            let inside = |t: &&i64| (600..info.length - 900).contains(*t);
            // One kill seen for each of Riot's, the nearest first.
            let mut free = found.clone();
            let mut lost = Vec::new();
            for k in &info.kills {
                match (0..free.len()).min_by_key(|i| (free[*i] - k).abs()).filter(|i| (free[*i] - k).abs() <= 1000) {
                    Some(i) => _ = free.remove(i),
                    None if inside(&k) => lost.push(*k),
                    None => {}
                }
            }
            let more: Vec<i64> = free.iter().filter(inside).copied().collect();
            if info.checked {
                let mut s = sums.lock().unwrap();
                *s = (s.0 + info.kills.iter().filter(inside).count() - lost.len(), s.1 + lost.len(), s.2 + more.len());
            }
            let name = f.file_stem().unwrap().to_string_lossy().into_owned();
            eprintln!(
                "{name}: Riot {:?}, seen {found:?}, deaths {deaths:?}; missed {lost:?}, extra {more:?}{}; {covered} of {looks} looks covered; loudest {loudest}, sound in {heard} of {pieces} pieces",
                info.kills,
                if info.checked { "" } else { " (not checked by Riot)" }
            );
            for (what, t) in lost.iter().map(|t| ("missed", t)).chain(more.iter().map(|t| ("extra", t))) {
                let (Some(dir), Some((at, bgra, (cw, ch)))) = (&out, corners.iter().find(|c| c.0 >= t + 900)) else { continue };
                let rgb: Vec<u8> = bgra.as_chunks::<4>().0.iter().flat_map(|p| [p[2], p[1], p[0]]).collect();
                _ = std::fs::create_dir_all(dir);
                _ = image::RgbImage::from_raw(*cw as u32, *ch as u32, rgb).map(|i| i.save(dir.join(format!("{what} {name} {at}.png"))));
            }
        }
    };
    std::thread::scope(|s| (0..5).for_each(|_| _ = s.spawn(work)));
    let (right, missed, extra) = *sums.lock().unwrap();
    eprintln!("ALL: {right} right, {missed} missed, {extra} extra");
}
