//! Records a window on a real Windows: a pretend game that draws Valorant's kill list and plays a tone. Needs a desktop, so
//! it only runs when AV_RECORD is set ("processor" allows a machine without a video chip, as GitHub's are).
#![cfg(windows)]

use std::io::{Read, Seek};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering::SeqCst};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use sv_recorder::{Done, Keeper, Options, Quality, Recorder, Sound};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::*;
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

fn paint(px: &mut [u32], rows: &[Row], frame: u32) {
    let (w, h) = (SIZE.0 as usize, SIZE.1 as usize);
    let s = h as f32 / 1080.0;
    px.fill(0x6e5c46);
    // Something that moves, and a bar that tells the time.
    let x = frame as usize * 7 % (w - 60);
    for y in 300..420 {
        px[y * w + x..][..60].fill(0x3060c0);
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

/// The pretend game. `began`: when it drew its first picture.
fn game(window: &AtomicI64, stop: &AtomicBool) {
    unsafe {
        let class = WNDCLASSW { lpfnWndProc: Some(proc), lpszClassName: w!("PretendGame"), ..Default::default() };
        RegisterClassW(&class);
        let hwnd = CreateWindowExW(WINDOW_EX_STYLE(0), w!("PretendGame"), w!("Pretend game"), WS_POPUP | WS_VISIBLE, 0, 0, SIZE.0, SIZE.1, None, None, None, None).unwrap();
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: SIZE.0, biHeight: -SIZE.1, biPlanes: 1, biBitCount: 32, ..Default::default() },
            ..Default::default()
        };
        let mut px = vec![0u32; (SIZE.0 * SIZE.1) as usize];
        let began = Instant::now();
        window.store(hwnd.0 as i64, SeqCst);
        for frame in 0.. {
            if stop.load(SeqCst) {
                break;
            }
            let mut m = MSG::default();
            while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                DispatchMessageW(&m);
            }
            paint(&mut px, &rows(began.elapsed().as_secs_f32()), frame);
            let dc = GetDC(Some(hwnd));
            StretchDIBits(dc, 0, 0, SIZE.0, SIZE.1, 0, 0, SIZE.0, SIZE.1, Some(px.as_ptr().cast()), &info, DIB_RGB_COLORS, SRCCOPY);
            ReleaseDC(Some(hwnd), dc);
            std::thread::sleep(Duration::from_millis(12));
        }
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

/// Plays a file through Windows' own decoder: pictures, their last time in ms, sound frames.
fn decoded(file: &std::path::Path) -> (usize, i64, usize) {
    unsafe {
        let reader = MFCreateSourceReaderFromURL(&HSTRING::from(file), None).unwrap();
        let (mut out, mut last) = ((0, 0), -1);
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
                if sample.is_some() && video {
                    assert!(time > last, "pictures go forward");
                    (out.0, last) = (out.0 + 1, time);
                } else if let Some(s) = sample {
                    out.1 += s.GetTotalLength().unwrap() as usize / 4;
                }
                if flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 {
                    break;
                }
            }
        }
        (out.0, last / 10_000, out.1)
    }
}

#[test]
fn a_pretend_match_becomes_clips() {
    let Some(mode) = std::env::var_os("AV_RECORD") else { return eprintln!("AV_RECORD isn’t set") };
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
    unsafe {
        _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        MFStartup(MF_VERSION, MFSTARTUP_FULL).unwrap();
    }
    let dir = std::env::var_os("AV_RECORD_TO").map(PathBuf::from).unwrap_or_else(|| std::env::temp_dir().join(format!("av-record-{}", std::process::id())));
    std::fs::create_dir_all(&dir).unwrap();
    let (window, stop) = (Arc::new(AtomicI64::new(0)), Arc::new(AtomicBool::new(false)));
    let (w, s) = (window.clone(), stop.clone());
    let game = std::thread::spawn(move || game(&w, &s));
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
        quiet: 110,
        allow_processor: mode == "processor",
        through_windows: false,
    };
    let r = Recorder::start(o, shelf.clone()).unwrap();
    r.round(0);
    let mut most = 0;
    for second in 1..=17 {
        std::thread::sleep(Duration::from_secs(second).saturating_sub(began.elapsed()));
        let s = r.status();
        most = most.max(s.memory);
        eprintln!("{second} s: {s:?}");
        match second {
            14 => r.round(1),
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
        eprintln!("{} {} bytes {d:?} decoded {:?}", f.display(), std::fs::metadata(f).unwrap().len(), decoded(f));
    }
    // What the recorder saw, for whoever reads the log of a machine far away.
    if let Some((f, _)) = saved.first() {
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
        let (pictures, last, _) = decoded(f);
        // GitHub's machines are slow, so not every picture makes it.
        assert!(pictures as i64 > d.length * 30 / 1000 / 2 && (last - d.length).abs() < 1000, "{pictures} pictures, {last} ms");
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
