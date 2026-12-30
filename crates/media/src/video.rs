//! Skin clips through Windows Media Foundation's media engine: it streams with range requests, decodes on the GPU, plays
//! the sound and scales each frame to the size on screen. Frames come out as plain pixels, so the player's own controls
//! draw over them.
//!
//! Each player has one thread that owns the engine. Dropping the `Player` shuts the engine down on that thread.

use crate::Bitmap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use windows::Win32::Foundation::{HMODULE, RECT, S_OK};
use windows::Win32::Graphics::Direct3D::{D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP};
use windows::Win32::Graphics::Direct3D10::ID3D10Multithread;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC};
use windows::Win32::Graphics::Dxgi::{DXGI_ERROR_WAS_STILL_DRAWING, IDXGIDevice3};
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize};
use windows::core::{BSTR, Interface, Result, implement};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum VideoState {
    #[default]
    Loading,
    Playing,
    Paused,
    Ended,
    /// The clip can't be played: offline, missing or damaged.
    Failed,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Status {
    pub state: VideoState,
    /// Waiting for more of the clip while playing.
    pub buffering: bool,
    /// A first frame has been shown.
    pub started: bool,
    pub time: f64,
    pub duration: f64,
    /// The clip's own size.
    pub size: (u32, u32),
}

#[derive(Clone, Debug)]
pub struct PlayerOptions {
    /// An https address or a file path.
    pub source: String,
    /// The box frames are scaled into, in device pixels.
    pub width: u32,
    pub height: u32,
    pub muted: bool,
    pub looped: bool,
    pub autoplay: bool,
}

enum Command {
    Play,
    Pause,
    Seek(f64),
    Mute(bool),
    Resize(u32, u32),
    Event(MF_MEDIA_ENGINE_EVENT),
    Stop,
}

#[derive(Default)]
struct Shared {
    status: Status,
    /// The newest frame not yet taken; an untaken one is replaced.
    frame: Option<Bitmap>,
}

pub struct Player {
    commands: Sender<Command>,
    shared: Arc<Mutex<Shared>>,
    closing: Closing,
}

static LIVE: AtomicUsize = AtomicUsize::new(0);
/// Players told to stop whose engine isn't down yet, and new ones waiting for those.
static CLOSING: AtomicUsize = AtomicUsize::new(0);
static WAITING: AtomicUsize = AtomicUsize::new(0);

/// A clip holds some 90 MB while it plays. One that follows another waits until that one has let go of its own, at most
/// this long: two at once took the app over 230 MB.
const PATIENCE: Duration = Duration::from_millis(300);

/// Counts one player in `CLOSING` from when it is dropped until its thread is through. One that never opened anything
/// holds nothing, and isn't counted.
#[derive(Clone, Default)]
struct Closing(Arc<Mutex<Stage>>);

#[derive(Default)]
struct Stage {
    dropped: bool,
    opened: bool,
    ended: bool,
}

impl Stage {
    fn counts(&self) -> bool {
        self.dropped && self.opened && !self.ended
    }
}

impl Closing {
    fn change(&self, f: impl FnOnce(&mut Stage)) {
        let mut s = self.0.lock().unwrap();
        let before = s.counts();
        f(&mut s);
        match (before, s.counts()) {
            (false, true) => _ = CLOSING.fetch_add(1, Ordering::SeqCst),
            (true, false) => _ = CLOSING.fetch_sub(1, Ordering::SeqCst),
            _ => {}
        }
    }
    fn is_dropped(&self) -> bool {
        self.0.lock().unwrap().dropped
    }
}

/// `false`: closed again before it began. A clip that still has to be downloaded needn't wait: the last one is gone
/// before its first bytes are here.
fn wait_for_the_last_one(me: &Closing, downloads: bool) -> bool {
    WAITING.fetch_add(1, Ordering::SeqCst);
    let from = std::time::Instant::now();
    while !downloads && !me.is_dropped() && CLOSING.load(Ordering::SeqCst) > 0 && from.elapsed() < PATIENCE {
        std::thread::sleep(Duration::from_millis(4));
    }
    WAITING.fetch_sub(1, Ordering::SeqCst);
    !me.is_dropped()
}

/// Players whose engine isn't fully shut down yet.
pub fn live_players() -> usize {
    LIVE.load(Ordering::SeqCst)
}

impl Player {
    /// `wake` is called from the player's thread when there is a new frame or status.
    pub fn open(o: PlayerOptions, wake: impl Fn() + Send + 'static) -> Self {
        let (commands, inbox) = channel();
        let shared = Arc::new(Mutex::new(Shared::default()));
        let (events, out) = (commands.clone(), shared.clone());
        LIVE.fetch_add(1, Ordering::SeqCst);
        let closing = Closing::default();
        let ended = closing.clone();
        let run = move || {
            let goes = wait_for_the_last_one(&ended, o.source.starts_with("http"));
            // SAFETY: this thread's own COM apartment, left again after every COM object below is gone.
            let com = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
            if goes {
                ended.change(|s| s.opened = true);
            }
            if goes && let Err(e) = play(&o, events, &inbox, &out, &wake) {
                log::warn!("video: {}", e.message());
                out.lock().unwrap().status.state = VideoState::Failed;
                wake();
            }
            if com.is_ok() {
                unsafe { CoUninitialize() };
            }
            // The last clip closed: its buffers go now, the device itself a little later. One that only waits has none yet.
            if LIVE.load(Ordering::SeqCst) == 1 + WAITING.load(Ordering::SeqCst)
                && let Some(gpu) = GPU.lock().unwrap_or_else(|e| e.into_inner()).as_ref()
            {
                give_back(gpu);
            }
            LIVE.fetch_sub(1, Ordering::SeqCst);
            ended.change(|s| s.ended = true);
        };
        if let Err(e) = std::thread::Builder::new().name("video".into()).spawn(run) {
            log::error!("video thread: {e}");
            LIVE.fetch_sub(1, Ordering::SeqCst);
            shared.lock().unwrap().status.state = VideoState::Failed;
        }
        Self { commands, shared, closing }
    }

    fn send(&self, c: Command) {
        // The thread is gone after a failure; its status already says so.
        let _ = self.commands.send(c);
    }
    pub fn play(&self) {
        self.send(Command::Play);
    }
    pub fn pause(&self) {
        self.send(Command::Pause);
    }
    pub fn seek(&self, seconds: f64) {
        self.send(Command::Seek(seconds));
    }
    pub fn set_muted(&self, muted: bool) {
        self.send(Command::Mute(muted));
    }
    pub fn resize(&self, width: u32, height: u32) {
        self.send(Command::Resize(width, height));
    }
    pub fn status(&self) -> Status {
        self.shared.lock().unwrap().status
    }
    pub fn take_frame(&self) -> Option<Bitmap> {
        self.shared.lock().unwrap().frame.take()
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        self.closing.change(|s| s.dropped = true);
        self.send(Command::Stop);
    }
}

#[implement(IMFMediaEngineNotify)]
struct Notify(Mutex<Sender<Command>>);

impl IMFMediaEngineNotify_Impl for Notify_Impl {
    fn EventNotify(&self, event: u32, _: usize, _: u32) -> Result<()> {
        if let Ok(to) = self.0.lock() {
            let _ = to.send(Command::Event(MF_MEDIA_ENGINE_EVENT(event as i32)));
        }
        Ok(())
    }
}

/// Media Foundation counts its starts; each player pairs one with a shutdown.
struct Mf;
impl Mf {
    fn start() -> Result<Self> {
        unsafe { MFStartup(MF_VERSION, MFSTARTUP_FULL)? };
        Ok(Self)
    }
}
impl Drop for Mf {
    fn drop(&mut self) {
        let _ = unsafe { MFShutdown() };
    }
}

struct Engine(IMFMediaEngine);
impl Drop for Engine {
    fn drop(&mut self) {
        // Breaks the engine's reference to its callback and closes the connection.
        let _ = unsafe { self.0.Shutdown() };
    }
}

type Gpu = (ID3D11Device, ID3D11DeviceContext);

/// The device clips are decoded with. Kept between clips: graphics drivers don't give back everything when a device goes
/// away, so one per clip grew by about half a megabyte each time.
static GPU: Mutex<Option<Gpu>> = Mutex::new(None);

/// Lets go of the video device (the window went to the tray). The next clip makes a new one.
pub fn release_device() {
    if let Some((device, context)) = GPU.lock().unwrap_or_else(|e| e.into_inner()).take() {
        give_back(&(device.clone(), context.clone()));
        drop(context);
        // SAFETY: one more reference and gone again; the count is only looked at.
        let left = unsafe {
            (Interface::vtable(&device).base__.AddRef)(device.as_raw());
            (Interface::vtable(&device).base__.Release)(device.as_raw())
        };
        log::info!("video: the device goes; {} others still hold it, {} players", left - 1, live_players());
    }
}

/// The driver frees nothing until it is told the work is over: without this, a clip's buffers outlived its device.
fn give_back((device, context): &Gpu) {
    unsafe {
        context.ClearState();
        context.Flush();
        if let Ok(d) = device.cast::<IDXGIDevice3>() {
            d.Trim();
        }
    }
}

fn device() -> Result<Gpu> {
    let mut kept = GPU.lock().unwrap_or_else(|e| e.into_inner());
    // A driver update or a GPU reset kills a device for good.
    if let Some(gpu) = kept.as_ref().filter(|g| unsafe { g.0.GetDeviceRemovedReason() }.is_ok()) {
        return Ok(gpu.clone());
    }
    let gpu = new_device()?;
    // The engine decodes on its own threads with this same device.
    unsafe { _ = gpu.0.cast::<ID3D10Multithread>()?.SetMultithreadProtected(true) };
    Ok(kept.insert(gpu).clone())
}

fn new_device() -> Result<Gpu> {
    let mut last = None;
    for (driver, flags) in [
        (D3D_DRIVER_TYPE_HARDWARE, D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_VIDEO_SUPPORT | D3D11_CREATE_DEVICE_PREVENT_INTERNAL_THREADING_OPTIMIZATIONS),
        (D3D_DRIVER_TYPE_WARP, D3D11_CREATE_DEVICE_BGRA_SUPPORT),
    ] {
        let (mut device, mut context) = (None, None);
        match unsafe { D3D11CreateDevice(None, driver, HMODULE::default(), flags, None, D3D11_SDK_VERSION, Some(&mut device), None, Some(&mut context)) } {
            Ok(()) => return Ok((device.expect("created"), context.expect("created"))),
            Err(e) => last = Some(e),
        }
    }
    Err(last.expect("two tries"))
}

/// The texture frames are drawn into, and the copy the CPU can read.
struct Target {
    width: u32,
    height: u32,
    gpu: ID3D11Texture2D,
    cpu: ID3D11Texture2D,
}

impl Target {
    fn new(device: &ID3D11Device, width: u32, height: u32) -> Result<Self> {
        let make = |usage, bind: D3D11_BIND_FLAG, access: D3D11_CPU_ACCESS_FLAG| {
            let desc = D3D11_TEXTURE2D_DESC {
                Width: width,
                Height: height,
                MipLevels: 1,
                ArraySize: 1,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                Usage: usage,
                BindFlags: bind.0 as u32,
                CPUAccessFlags: access.0 as u32,
                MiscFlags: 0,
            };
            let mut t = None;
            unsafe { device.CreateTexture2D(&desc, None, Some(&mut t))? };
            Ok::<_, windows::core::Error>(t.expect("created"))
        };
        Ok(Self { width, height, gpu: make(D3D11_USAGE_DEFAULT, D3D11_BIND_RENDER_TARGET, D3D11_CPU_ACCESS_FLAG(0))?, cpu: make(D3D11_USAGE_STAGING, D3D11_BIND_FLAG(0), D3D11_CPU_ACCESS_READ)? })
    }

    /// Asks the graphics card for the current frame. `read` picks it up when it's there.
    fn request(&self, engine: &IMFMediaEngine, context: &ID3D11DeviceContext) -> Result<()> {
        let all = RECT { left: 0, top: 0, right: self.width as i32, bottom: self.height as i32 };
        unsafe {
            engine.TransferVideoFrame(&self.gpu, None, &all, None)?;
            context.CopyResource(&self.cpu, &self.gpu);
            context.Flush();
        }
        Ok(())
    }

    /// The frame asked for, or nothing while the card is still at it. Never waits: the driver waits by spinning.
    fn read(&self, context: &ID3D11DeviceContext) -> Result<Option<Bitmap>> {
        let row = self.width as usize * 4;
        let mut bgra;
        // SAFETY: the mapping holds RowPitch * height readable bytes until Unmap, and RowPitch is at least one row.
        unsafe {
            let mut m = D3D11_MAPPED_SUBRESOURCE::default();
            match context.Map(&self.cpu, 0, D3D11_MAP_READ, D3D11_MAP_FLAG_DO_NOT_WAIT.0 as u32, Some(&mut m)) {
                Err(e) if e.code() == DXGI_ERROR_WAS_STILL_DRAWING => return Ok(None),
                r => r?,
            }
            bgra = vec![0; row * self.height as usize];
            for (y, line) in bgra.chunks_exact_mut(row).enumerate() {
                std::ptr::copy_nonoverlapping(m.pData.cast::<u8>().add(y * m.RowPitch as usize), line.as_mut_ptr(), row);
            }
            context.Unmap(&self.cpu, 0);
        }
        bgra.as_chunks_mut::<4>().0.iter_mut().for_each(|p| p[3] = 255);
        Ok(Some(Bitmap { width: self.width, height: self.height, bgra }))
    }
}

/// The clip's shape inside the box, never larger than the clip itself.
fn fit(clip: (u32, u32), w: u32, h: u32) -> (u32, u32) {
    let (cw, ch) = (f64::from(clip.0.max(1)), f64::from(clip.1.max(1)));
    let r = (f64::from(w) / cw).min(f64::from(h) / ch).min(1.0);
    (((cw * r).round() as u32).max(2), ((ch * r).round() as u32).max(2))
}

fn play(o: &PlayerOptions, events: Sender<Command>, inbox: &Receiver<Command>, shared: &Mutex<Shared>, wake: &dyn Fn()) -> Result<()> {
    let began = std::time::Instant::now();
    let ms = || began.elapsed().as_millis();
    let _mf = Mf::start()?;
    let mut steps = vec![format!("started {}", ms())];
    let (device, context) = device()?;
    steps.push(format!("device {}", ms()));
    let engine = unsafe {
        let (mut token, mut manager) = (0, None);
        MFCreateDXGIDeviceManager(&mut token, &mut manager)?;
        let manager = manager.expect("created");
        manager.ResetDevice(&device, token)?;
        let mut attributes = None;
        MFCreateAttributes(&mut attributes, 3)?;
        let attributes = attributes.expect("created");
        let notify: IMFMediaEngineNotify = Notify(Mutex::new(events)).into();
        attributes.SetUnknown(&MF_MEDIA_ENGINE_CALLBACK, &notify)?;
        attributes.SetUnknown(&MF_MEDIA_ENGINE_DXGI_MANAGER, &manager)?;
        attributes.SetUINT32(&MF_MEDIA_ENGINE_VIDEO_OUTPUT_FORMAT, DXGI_FORMAT_B8G8R8A8_UNORM.0 as u32)?;
        let factory: IMFMediaEngineClassFactory = CoCreateInstance(&CLSID_MFMediaEngineClassFactory, None, CLSCTX_INPROC_SERVER)?;
        Engine(factory.CreateInstance(0, &attributes)?)
    };
    let engine = &engine.0;
    unsafe {
        engine.SetMuted(o.muted)?;
        engine.SetLoop(o.looped)?;
        engine.SetAutoPlay(o.autoplay)?;
        engine.SetPreload(MF_MEDIA_ENGINE_PRELOAD_AUTOMATIC)?;
        engine.SetSource(&BSTR::from(o.source.as_str()))?;
        engine.Load()?;
    }
    steps.push(format!("engine {}", ms()));

    let mut room = (o.width.max(2), o.height.max(2));
    let mut clip = (0, 0);
    let mut target: Option<Target> = None;
    // After a seek or a resize while paused, the picture still has to change once.
    let mut redraw = false;
    // When the frame on its way from the graphics card was asked for.
    let mut coming = None;
    loop {
        let state = shared.lock().unwrap().status.state;
        let active = matches!(state, VideoState::Playing | VideoState::Loading) || redraw || coming.is_some();
        let mut next = if active { inbox.try_recv().ok() } else { inbox.recv().ok() };
        let mut changed = false;
        while let Some(c) = next {
            let set = |f: &dyn Fn(&mut Status)| f(&mut shared.lock().unwrap().status);
            changed = true;
            unsafe {
                match c {
                    Command::Stop => return Ok(()),
                    Command::Play => {
                        if engine.IsEnded().as_bool() {
                            engine.SetCurrentTime(0.0)?;
                        }
                        engine.Play()?;
                    }
                    Command::Pause => engine.Pause()?,
                    Command::Seek(t) => {
                        let end = engine.GetDuration();
                        let t = t.clamp(0.0, if end.is_finite() { end } else { 0.0 });
                        engine.SetCurrentTime(t)?;
                        // Where it's going, not where it was: fetching that part of the clip can take a second.
                        set(&|s| s.time = t);
                        redraw = true;
                    }
                    Command::Mute(m) => engine.SetMuted(m)?,
                    Command::Resize(w, h) => {
                        room = (w.max(2), h.max(2));
                        target = None;
                        coming = None;
                        redraw = true;
                    }
                    Command::Event(e) => match e {
                        MF_MEDIA_ENGINE_EVENT_LOADEDMETADATA => {
                            let (mut w, mut h) = (0, 0);
                            engine.GetNativeVideoSize(Some(&mut w), Some(&mut h))?;
                            clip = (w, h);
                            steps.push(format!("clip known {}", ms()));
                            let duration = engine.GetDuration();
                            set(&|s| {
                                s.size = clip;
                                s.duration = if duration.is_finite() { duration } else { 0.0 };
                                if !o.autoplay {
                                    s.state = VideoState::Paused;
                                }
                            });
                            redraw = !o.autoplay;
                        }
                        MF_MEDIA_ENGINE_EVENT_PLAYING => set(&|s| {
                            s.state = VideoState::Playing;
                            s.buffering = false;
                        }),
                        MF_MEDIA_ENGINE_EVENT_PAUSE if !engine.IsEnded().as_bool() => set(&|s| s.state = VideoState::Paused),
                        MF_MEDIA_ENGINE_EVENT_ENDED => set(&|s| {
                            s.state = VideoState::Ended;
                            s.time = s.duration;
                        }),
                        MF_MEDIA_ENGINE_EVENT_WAITING => set(&|s| s.buffering = true),
                        MF_MEDIA_ENGINE_EVENT_CANPLAY => set(&|s| s.buffering = false),
                        MF_MEDIA_ENGINE_EVENT_ERROR => {
                            log::warn!("video: the clip can’t be played");
                            set(&|s| s.state = VideoState::Failed);
                            wake();
                            // Nothing more will come: free the engine now, not when the view goes.
                            return Ok(());
                        }
                        _ => changed = false,
                    },
                }
            }
            next = inbox.try_recv().ok();
        }
        if let (Some(t), Some(time)) = (&target, coming)
            && let Some(frame) = t.read(&context)?
        {
            let mut s = shared.lock().unwrap();
            s.frame = Some(frame);
            if !s.status.started {
                log::debug!("video: first picture after {} ms ({})", ms(), steps.join(", "));
            }
            s.status.started = true;
            if let Some(time) = time {
                s.status.time = time;
                redraw = false;
            }
            coming = None;
            changed = true;
        }
        if clip.0 > 0 && coming.is_none() {
            let mut pts = 0;
            // SAFETY: a plain call on a live engine. Called through the table because S_OK (a new frame) and S_FALSE
            // (none) both count as success.
            let fresh = unsafe { (Interface::vtable(engine).OnVideoStreamTick)(engine.as_raw(), &mut pts) } == S_OK;
            if fresh {
                let (w, h) = fit(clip, room.0, room.1);
                let t = match &target {
                    Some(t) => t,
                    None => target.insert(Target::new(&device, w, h)?),
                };
                t.request(engine, &context)?;
                let (time, seeking) = unsafe { (engine.GetCurrentTime(), engine.IsSeeking().as_bool()) };
                coming = Some((!seeking).then_some(time));
            }
        }
        if changed {
            wake();
        }
        // Rust's sleep uses a high-resolution timer: about 200 looks a second, far under 1 % of a core.
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_player_that_opened_something_is_waited_for() {
        let n = || CLOSING.load(Ordering::SeqCst);
        let before = n();
        // Played, closed, through.
        let a = Closing::default();
        a.change(|s| s.opened = true);
        assert_eq!(n(), before);
        a.change(|s| s.dropped = true);
        assert_eq!(n(), before + 1);
        a.change(|s| s.ended = true);
        assert_eq!(n(), before);
        // Closed while it still waited, and one that failed by itself first.
        let b = Closing::default();
        b.change(|s| s.dropped = true);
        assert!(!wait_for_the_last_one(&b, false));
        b.change(|s| s.ended = true);
        let c = Closing::default();
        c.change(|s| (s.opened, s.ended) = (true, true));
        c.change(|s| s.dropped = true);
        assert_eq!(n(), before);
    }

    #[test]
    fn frames_keep_the_clips_shape_and_never_grow() {
        assert_eq!(fit((1920, 1080), 832, 704), (832, 468));
        assert_eq!(fit((1920, 1080), 1000, 300), (533, 300));
        assert_eq!(fit((640, 360), 1920, 1080), (640, 360));
        assert_eq!(fit((0, 0), 10, 10), (2, 2));
    }

    #[test]
    fn a_missing_file_fails_and_frees_the_engine() {
        let p = Player::open(PlayerOptions { source: "C:\\no\\such\\clip.mp4".into(), width: 100, height: 100, muted: true, looped: false, autoplay: true }, || {});
        for _ in 0..200 {
            if p.status().state == VideoState::Failed {
                return;
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        panic!("still {:?}", p.status());
    }
}
