//! The picture on the graphics card: where it comes from, its size and colours for the encoder, and the two small pieces
//! that are read back: the kill list's corner and a clip's little picture. Nothing larger ever reaches the processor.
//!
//! The capture loop follows what Crust measured in Valorant (github.com/kleo6647/Crust, MIT): one copy of the picture per
//! frame of the video, no raised priority on the graphics card, and never a wait.

use crate::{Error, Result};
use std::mem::ManuallyDrop;
use windows::Foundation::TimeSpan;
use windows::Graphics::Capture::{Direct3D11CaptureFrame, Direct3D11CaptureFramePool, GraphicsCaptureItem, GraphicsCaptureSession};
use windows::Graphics::DirectX::Direct3D11::IDirect3DDevice;
use windows::Graphics::DirectX::DirectXPixelFormat;
use windows::Graphics::SizeInt32;
use windows::Win32::Foundation::{HMODULE, HWND, POINT, RECT};
use windows::Win32::Graphics::Direct3D::{D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_UNKNOWN, D3D_DRIVER_TYPE_WARP};
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dwm::{DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute};
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::*;
use windows::Win32::Graphics::Gdi::{ClientToScreen, HMONITOR, MONITOR_DEFAULTTONEAREST, MonitorFromWindow};
use windows::Win32::System::LibraryLoader::{GET_MODULE_HANDLE_EX_FLAG_PIN, GetModuleHandleExW};
use windows::Win32::System::WinRT::Direct3D11::{CreateDirect3D11DeviceFromDXGIDevice, IDirect3DDxgiInterfaceAccess};
use windows::Win32::System::WinRT::Graphics::Capture::IGraphicsCaptureItemInterop;
use windows::Win32::UI::WindowsAndMessaging::{GetClientRect, GetForegroundWindow, IsWindow};
use windows::core::{Interface, factory, w};

pub type Gpu = (ID3D11Device, ID3D11DeviceContext);

/// The card that the window's monitor hangs on. On any other one every picture would travel between the two.
fn card_of(monitor: HMONITOR) -> Option<IDXGIAdapter1> {
    unsafe {
        let all: IDXGIFactory1 = CreateDXGIFactory1().ok()?;
        (0..).map_while(|n| all.EnumAdapters1(n).ok()).find(|card| (0..).map_while(|m| card.EnumOutputs(m).ok()).any(|o| o.GetDesc().is_ok_and(|d| d.Monitor == monitor)))
    }
}

pub fn device(window: HWND, without_card: bool) -> Result<Gpu> {
    unsafe {
        let card = card_of(MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST)).and_then(|c| c.cast::<IDXGIAdapter>().ok());
        // The driver's helper thread costs more than this little work is worth.
        let flags = D3D11_CREATE_DEVICE_PREVENT_INTERNAL_THREADING_OPTIMIZATIONS | D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_VIDEO_SUPPORT;
        let mut tries = vec![(card.clone(), if card.is_some() { D3D_DRIVER_TYPE_UNKNOWN } else { D3D_DRIVER_TYPE_HARDWARE }, flags), (None, D3D_DRIVER_TYPE_HARDWARE, flags)];
        if without_card {
            tries.push((None, D3D_DRIVER_TYPE_WARP, D3D11_CREATE_DEVICE_BGRA_SUPPORT));
        }
        let mut last = None;
        for (card, kind, flags) in tries {
            let (mut device, mut context) = (None, None);
            match D3D11CreateDevice(card.as_ref(), kind, HMODULE::default(), flags, None, D3D11_SDK_VERSION, Some(&mut device), None, Some(&mut context)) {
                Ok(()) => {
                    let (device, context) = (device.expect("created"), context.expect("created"));
                    // The encoder uses the device from threads of its own.
                    _ = device.cast::<ID3D11Multithread>()?.SetMultithreadProtected(true);
                    return Ok((device, context));
                }
                Err(e) => last = Some(e),
            }
        }
        Err(last.expect("tried at least once").into())
    }
}

fn texture(device: &ID3D11Device, (width, height): (u32, u32), format: DXGI_FORMAT, bind: D3D11_BIND_FLAG, read: bool) -> Result<ID3D11Texture2D> {
    let desc = D3D11_TEXTURE2D_DESC {
        Width: width,
        Height: height,
        MipLevels: 1,
        ArraySize: 1,
        Format: format,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Usage: if read { D3D11_USAGE_STAGING } else { D3D11_USAGE_DEFAULT },
        BindFlags: bind.0 as u32,
        CPUAccessFlags: if read { D3D11_CPU_ACCESS_READ.0 as u32 } else { 0 },
        MiscFlags: 0,
    };
    let mut t = None;
    unsafe { device.CreateTexture2D(&desc, None, Some(&mut t))? };
    Ok(t.expect("created"))
}

/// What encoders take.
pub fn nv12(device: &ID3D11Device, size: (u32, u32)) -> Result<ID3D11Texture2D> {
    texture(device, size, DXGI_FORMAT_NV12, D3D11_BIND_RENDER_TARGET, false)
}

// ---------- where pictures come from ----------

pub enum Next {
    New,
    Same,
    /// Another size, or the window is gone: start over.
    Changed,
}

/// The game's picture inside the window: without a title bar when it isn't full screen. As left, top, width, height.
type Inside = (u32, u32, u32, u32);

fn inside(window: HWND, size: (u32, u32)) -> Inside {
    let (mut client, mut corner, mut frame) = (RECT::default(), POINT::default(), RECT::default());
    let all = (0, 0, size.0, size.1);
    unsafe {
        if GetClientRect(window, &mut client).is_err()
            || !ClientToScreen(window, &mut corner).as_bool()
            || DwmGetWindowAttribute(window, DWMWA_EXTENDED_FRAME_BOUNDS, (&raw mut frame).cast(), size_of::<RECT>() as u32).is_err()
        {
            return all;
        }
    }
    let (x, y) = ((corner.x - frame.left).max(0) as u32, (corner.y - frame.top).max(0) as u32);
    let (w, h) = (client.right as u32, client.bottom as u32);
    // Anything else is a window whose numbers belong to another display mode, as in full screen.
    if w >= 64 && h >= 64 && x + w <= size.0 && y + h <= size.1 { (x, y, w, h) } else { all }
}

/// Only the game's own window, whatever lies over it: no notification, no chat, nobody else's window.
struct FromWindow {
    window: HWND,
    pool: Direct3D11CaptureFramePool,
    session: GraphicsCaptureSession,
    size: SizeInt32,
    /// Kept until the next one is here. It fills one of the two buffers, so Windows copies the picture once for each frame
    /// of the video, however many the game draws.
    held: Option<Direct3D11CaptureFrame>,
}

impl FromWindow {
    fn new((device, _): &Gpu, window: HWND, fps: u32) -> Result<Self> {
        unsafe {
            let item: GraphicsCaptureItem = factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()?.CreateForWindow(window)?;
            let size = item.Size()?;
            let shared: IDirect3DDevice = CreateDirect3D11DeviceFromDXGIDevice(&device.cast::<IDXGIDevice>()?)?.cast()?;
            let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(&shared, DirectXPixelFormat::B8G8R8A8UIntNormalized, 2, size)?;
            let session = pool.CreateCaptureSession(&item)?;
            // Without this Windows draws a yellow frame around the game. Windows 10 can't leave it out.
            session.SetIsBorderRequired(false)?;
            _ = session.SetIsCursorCaptureEnabled(false);
            // Unasked, Windows waits for a whole refresh longer than it has to, and frames go missing at 144 Hz.
            _ = session.SetMinUpdateInterval(TimeSpan { Duration: crate::mp4::SECOND / i64::from(fps) / 2 });
            session.StartCapture()?;
            // One of its threads goes on for a second after the last recording. If Windows unloads the library meanwhile, as
            // it does once nobody uses COM any more, that thread takes the whole program down.
            _ = GetModuleHandleExW(GET_MODULE_HANDLE_EX_FLAG_PIN, w!("GraphicsCapture.dll"), &mut HMODULE::default());
            Ok(Self { window, pool, session, size, held: None })
        }
    }

    fn next(&mut self) -> Result<(Next, Option<ID3D11Texture2D>)> {
        let mut new = None;
        for _ in 0..3 {
            let Ok(f) = self.pool.TryGetNextFrame() else { break };
            if f.ContentSize()? != self.size {
                return Ok((Next::Changed, None));
            }
            let access: IDirect3DDxgiInterfaceAccess = f.Surface()?.cast()?;
            new = Some(unsafe { access.GetInterface::<ID3D11Texture2D>()? });
            if let Some(old) = self.held.replace(f) {
                old.Close()?;
            }
        }
        if new.is_none() && !unsafe { IsWindow(Some(self.window)) }.as_bool() {
            return Ok((Next::Changed, None));
        }
        Ok((if new.is_some() { Next::New } else { Next::Same }, new))
    }
}

impl Drop for FromWindow {
    fn drop(&mut self) {
        _ = self.session.Close();
        _ = self.pool.Close();
    }
}

/// For Windows 10, where the other way draws a frame around the game: the whole monitor, but only while the game is in front.
struct FromScreen {
    window: HWND,
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    output: IDXGIOutput1,
    source: Option<IDXGIOutputDuplication>,
    tries: u32,
    size: (u32, u32),
    picture: ID3D11Texture2D,
}

impl FromScreen {
    fn new((device, context): &Gpu, window: HWND) -> Result<Self> {
        unsafe {
            let monitor = MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST);
            let card = device.cast::<IDXGIDevice>()?.GetAdapter()?;
            let output = (0..).map_while(|n| card.EnumOutputs(n).ok()).find(|o| o.GetDesc().is_ok_and(|d| d.Monitor == monitor));
            let output: IDXGIOutput1 = output.ok_or(Error::Other("the game's monitor is on another graphics card"))?.cast()?;
            let source = output.DuplicateOutput(device)?;
            let d = source.GetDesc();
            if d.Rotation != DXGI_MODE_ROTATION_IDENTITY && d.Rotation != DXGI_MODE_ROTATION_UNSPECIFIED {
                return Err(Error::Other("a rotated monitor can't be recorded on this Windows"));
            }
            let size = (d.ModeDesc.Width, d.ModeDesc.Height);
            let picture = texture(device, size, DXGI_FORMAT_B8G8R8A8_UNORM, D3D11_BIND_RENDER_TARGET, false)?;
            Ok(Self { window, device: device.clone(), context: context.clone(), output, source: Some(source), tries: 0, size, picture })
        }
    }

    fn next(&mut self) -> Result<(Next, Option<ID3D11Texture2D>)> {
        let same = Ok((Next::Same, None));
        unsafe {
            // Lost access is normal: the display mode changed, or the PC was locked.
            let Some(source) = self.source.clone() else {
                self.tries += 1;
                if self.tries.is_multiple_of(15) {
                    self.source = self.output.DuplicateOutput(&self.device).ok();
                    if self.source.as_ref().is_some_and(|s| (s.GetDesc().ModeDesc.Width, s.GetDesc().ModeDesc.Height) != self.size) {
                        return Ok((Next::Changed, None));
                    }
                }
                return same;
            };
            let (mut info, mut screen) = (DXGI_OUTDUPL_FRAME_INFO::default(), None);
            match source.AcquireNextFrame(0, &mut info, &mut screen) {
                Ok(()) => {}
                Err(e) if e.code() == DXGI_ERROR_WAIT_TIMEOUT => return if IsWindow(Some(self.window)).as_bool() { same } else { Ok((Next::Changed, None)) },
                Err(e) if e.code() == DXGI_ERROR_ACCESS_LOST => {
                    (self.source, self.tries) = (None, 14);
                    return same;
                }
                Err(e) => return Err(e.into()),
            }
            let front = GetForegroundWindow() == self.window;
            let done = match screen.filter(|_| front && info.LastPresentTime != 0).map(|s| s.cast::<ID3D11Texture2D>()) {
                Some(Ok(t)) => {
                    self.context.CopyResource(&self.picture, &t);
                    Ok((Next::New, Some(self.picture.clone())))
                }
                Some(Err(e)) => Err(e.into()),
                None => same,
            };
            // Given back at once: asked for later, every second picture is missing.
            _ = source.ReleaseFrame();
            done
        }
    }
}

enum From {
    Window(FromWindow),
    Screen(FromScreen),
}

pub struct Source {
    from: From,
    pub inside: Inside,
    size: (u32, u32),
}

impl Source {
    pub fn new(gpu: &Gpu, window: HWND, fps: u32) -> Result<Self> {
        let (from, size) = match FromWindow::new(gpu, window, fps) {
            Ok(w) => {
                let size = (w.size.Width as u32, w.size.Height as u32);
                (From::Window(w), size)
            }
            Err(e) => {
                log::info!("clips: recording the monitor, the window alone doesn’t work here ({e})");
                let s = FromScreen::new(gpu, window)?;
                let size = s.size;
                (From::Screen(s), size)
            }
        };
        let inside = if matches!(from, From::Window(_)) { inside(window, size) } else { (0, 0, size.0, size.1) };
        if inside.2 < 64 || inside.3 < 64 {
            return Err(Error::Other("the game's window is too small"));
        }
        Ok(Self { from, inside, size })
    }

    pub fn next(&mut self) -> Result<(Next, Option<ID3D11Texture2D>)> {
        match &mut self.from {
            From::Window(w) => w.next(),
            From::Screen(s) => s.next(),
        }
    }

    pub fn name(&self) -> &'static str {
        if matches!(self.from, From::Window(_)) { "window" } else { "monitor" }
    }
}

// ---------- sizes and colours ----------

/// More textures than Windows should ever rotate through.
const VIEWS: usize = 16;

/// Scales the game's picture to the video's size, in the colours that encoders take, on the graphics card's own unit for
/// that.
pub struct Converter {
    video: ID3D11VideoDevice,
    context: ID3D11VideoContext1,
    list: ID3D11VideoProcessorEnumerator,
    processor: ID3D11VideoProcessor,
    inputs: Vec<(ID3D11Texture2D, ID3D11VideoProcessorInputView)>,
    outputs: Vec<(ID3D11Texture2D, u32, ID3D11VideoProcessorOutputView)>,
}

impl Converter {
    /// The picture fills the whole of `to`, also when its shape is another one: that is how a stretched game looks.
    /// `pixels`: for a small picture instead of a video.
    pub fn new((device, context): &Gpu, source: &Source, to: (u32, u32), pixels: bool) -> Result<Self> {
        unsafe {
            let video: ID3D11VideoDevice = device.cast()?;
            let context: ID3D11VideoContext1 = context.cast()?;
            let rate = DXGI_RATIONAL { Numerator: 60, Denominator: 1 };
            let list = video.CreateVideoProcessorEnumerator(&D3D11_VIDEO_PROCESSOR_CONTENT_DESC {
                InputFrameFormat: D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE,
                InputFrameRate: rate,
                InputWidth: source.size.0,
                InputHeight: source.size.1,
                OutputFrameRate: rate,
                OutputWidth: to.0,
                OutputHeight: to.1,
                Usage: D3D11_VIDEO_USAGE_OPTIMAL_SPEED,
            })?;
            let processor = video.CreateVideoProcessor(&list, 0)?;
            // No "enhancements": they cost time and change the picture.
            context.VideoProcessorSetStreamAutoProcessingMode(&processor, 0, false);
            let (x, y, w, h) = source.inside;
            let from = RECT { left: x as i32, top: y as i32, right: (x + w) as i32, bottom: (y + h) as i32 };
            context.VideoProcessorSetStreamSourceRect(&processor, 0, true, Some(&from));
            context.VideoProcessorSetStreamColorSpace1(&processor, 0, DXGI_COLOR_SPACE_RGB_FULL_G22_NONE_P709);
            let out = if pixels { DXGI_COLOR_SPACE_RGB_FULL_G22_NONE_P709 } else { DXGI_COLOR_SPACE_YCBCR_STUDIO_G22_LEFT_P709 };
            context.VideoProcessorSetOutputColorSpace1(&processor, out);
            Ok(Self { video, context, list, processor, inputs: Vec::new(), outputs: Vec::new() })
        }
    }

    fn input(&mut self, t: &ID3D11Texture2D) -> Result<ID3D11VideoProcessorInputView> {
        if let Some((_, v)) = self.inputs.iter().find(|(known, _)| known == t) {
            return Ok(v.clone());
        }
        let desc = D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC { ViewDimension: D3D11_VPIV_DIMENSION_TEXTURE2D, ..Default::default() };
        let mut view = None;
        unsafe { self.video.CreateVideoProcessorInputView(t, &self.list, &desc, Some(&mut view))? };
        let view = view.expect("created");
        if self.inputs.len() == VIEWS {
            self.inputs.clear();
        }
        self.inputs.push((t.clone(), view.clone()));
        Ok(view)
    }

    fn output(&mut self, t: &ID3D11Texture2D, slice: u32) -> Result<ID3D11VideoProcessorOutputView> {
        if let Some((.., v)) = self.outputs.iter().find(|(known, s, _)| known == t && *s == slice) {
            return Ok(v.clone());
        }
        let mut desc = D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC { ViewDimension: D3D11_VPOV_DIMENSION_TEXTURE2D, ..Default::default() };
        if slice > 0 {
            desc.ViewDimension = D3D11_VPOV_DIMENSION_TEXTURE2DARRAY;
            desc.Anonymous.Texture2DArray = D3D11_TEX2D_ARRAY_VPOV { MipSlice: 0, FirstArraySlice: slice, ArraySize: 1 };
        }
        let mut view = None;
        unsafe { self.video.CreateVideoProcessorOutputView(t, &self.list, &desc, Some(&mut view))? };
        let view = view.expect("created");
        if self.outputs.len() == VIEWS {
            self.outputs.clear();
        }
        self.outputs.push((t.clone(), slice, view.clone()));
        Ok(view)
    }

    pub fn draw(&mut self, from: &ID3D11Texture2D, to: &ID3D11Texture2D, slice: u32) -> Result<()> {
        let (input, output) = (self.input(from)?, self.output(to, slice)?);
        let mut stream = D3D11_VIDEO_PROCESSOR_STREAM { Enable: true.into(), pInputSurface: ManuallyDrop::new(Some(input)), ..Default::default() };
        // SAFETY: the view outlives the call and is let go right after it, exactly once.
        unsafe {
            let done = self.context.VideoProcessorBlt(&self.processor, &output, 0, std::slice::from_ref(&stream));
            ManuallyDrop::drop(&mut stream.pInputSurface);
            Ok(done?)
        }
    }
}

// ---------- the two pieces that are read back ----------

/// A small picture on its way from the graphics card. It is asked for, and picked up at a later frame: waiting would stop
/// the recording.
pub struct Small {
    copy: ID3D11Texture2D,
    pub size: (u32, u32),
    asked: bool,
}

impl Small {
    pub fn new((device, _): &Gpu, size: (u32, u32)) -> Result<Self> {
        Ok(Self { copy: texture(device, size, DXGI_FORMAT_B8G8R8A8_UNORM, D3D11_BIND_FLAG(0), true)?, size, asked: false })
    }

    /// From this corner of a picture.
    pub fn ask(&mut self, (_, context): &Gpu, from: &ID3D11Texture2D, (x, y): (u32, u32)) {
        let area = D3D11_BOX { left: x, top: y, front: 0, right: x + self.size.0, bottom: y + self.size.1, back: 1 };
        unsafe {
            context.CopySubresourceRegion(&self.copy, 0, 0, 0, 0, from, 0, Some(&area));
            context.Flush();
        }
        self.asked = true;
    }

    pub fn is_asked(&self) -> bool {
        self.asked
    }

    /// Gives the pixels and the bytes from one line to the next, when they are there.
    pub fn read<T>(&mut self, (_, context): &Gpu, f: impl FnOnce(&[u8], usize) -> T) -> Result<Option<T>> {
        if !self.asked {
            return Ok(None);
        }
        let mut m = D3D11_MAPPED_SUBRESOURCE::default();
        // SAFETY: the mapping holds RowPitch * height readable bytes until Unmap, and nothing keeps them longer.
        unsafe {
            match context.Map(&self.copy, 0, D3D11_MAP_READ, D3D11_MAP_FLAG_DO_NOT_WAIT.0 as u32, Some(&mut m)) {
                Err(e) if e.code() == DXGI_ERROR_WAS_STILL_DRAWING => return Ok(None),
                r => r?,
            }
            let out = f(std::slice::from_raw_parts(m.pData.cast::<u8>(), m.RowPitch as usize * self.size.1 as usize), m.RowPitch as usize);
            context.Unmap(&self.copy, 0);
            self.asked = false;
            Ok(Some(out))
        }
    }
}

/// For checks on machines without a graphics card: the whole picture is fetched and scaled by the processor.
pub struct Plain {
    gpu: Gpu,
    copy: ID3D11Texture2D,
    inside: Inside,
}

impl Plain {
    pub fn new(gpu: &Gpu, source: &Source) -> Result<Self> {
        Ok(Self { gpu: gpu.clone(), copy: texture(&gpu.0, source.size, DXGI_FORMAT_B8G8R8A8_UNORM, D3D11_BIND_FLAG(0), true)?, inside: source.inside })
    }

    /// BGRA at this size.
    pub fn scaled(&self, from: &ID3D11Texture2D, (w, h): (u32, u32)) -> Result<Vec<u8>> {
        let (x0, y0, iw, ih) = self.inside;
        let mut m = D3D11_MAPPED_SUBRESOURCE::default();
        let mut out = Vec::with_capacity((w * h * 4) as usize);
        // SAFETY: as in `Small::read`; `inside` lies within the picture.
        unsafe {
            self.gpu.1.CopyResource(&self.copy, from);
            self.gpu.1.Map(&self.copy, 0, D3D11_MAP_READ, 0, Some(&mut m))?;
            for y in 0..h {
                let line = m.pData.cast::<u8>().add(((y0 + y * ih / h) * m.RowPitch) as usize);
                for x in 0..w {
                    out.extend_from_slice(std::slice::from_raw_parts(line.add((x0 + x * iw / w) as usize * 4), 4));
                }
            }
            self.gpu.1.Unmap(&self.copy, 0);
        }
        Ok(out)
    }

    /// The colours encoders take (BT.709).
    pub fn nv12(&self, from: &ID3D11Texture2D, size: (u32, u32)) -> Result<Vec<u8>> {
        let bgra = self.scaled(from, size)?;
        let (w, h) = (size.0 as usize, size.1 as usize);
        let at = |x: usize, y: usize| {
            let p = &bgra[(y * w + x) * 4..];
            (f32::from(p[2]), f32::from(p[1]), f32::from(p[0]))
        };
        let mut out: Vec<u8> = (0..w * h).map(|i| at(i % w, i / w)).map(|(r, g, b)| (16.5 + 0.1826 * r + 0.6142 * g + 0.0620 * b) as u8).collect();
        for y in (0..h).step_by(2) {
            for x in (0..w).step_by(2) {
                let (r, g, b) = at(x, y);
                out.extend([(128.5 - 0.1006 * r - 0.3386 * g + 0.4392 * b) as u8, (128.5 + 0.4392 * r - 0.3989 * g - 0.0403 * b) as u8]);
            }
        }
        Ok(out)
    }
}

/// A clip's little picture.
pub enum Photo {
    Card {
        converter: Converter,
        target: ID3D11Texture2D,
        small: Small,
    },
    /// For checks.
    Plain(Plain, (u32, u32), Option<Vec<u8>>),
}

impl Photo {
    pub fn new(gpu: &Gpu, source: &Source, size: (u32, u32), plain: bool) -> Result<Self> {
        if plain {
            return Ok(Self::Plain(Plain::new(gpu, source)?, size, None));
        }
        let target = texture(&gpu.0, size, DXGI_FORMAT_B8G8R8A8_UNORM, D3D11_BIND_RENDER_TARGET, false)?;
        Ok(Self::Card { converter: Converter::new(gpu, source, size, true)?, target, small: Small::new(gpu, size)? })
    }

    pub fn take(&mut self, gpu: &Gpu, from: &ID3D11Texture2D) -> Result<()> {
        match self {
            Self::Card { converter, target, small } => {
                converter.draw(from, target, 0)?;
                small.ask(gpu, target, (0, 0));
            }
            Self::Plain(p, size, done) => *done = Some(p.scaled(from, *size)?),
        }
        Ok(())
    }

    /// BGRA without gaps between lines.
    pub fn read(&mut self, gpu: &Gpu) -> Result<Option<Vec<u8>>> {
        match self {
            Self::Card { small, .. } => {
                let (w, h) = (small.size.0 as usize * 4, small.size.1 as usize);
                small.read(gpu, |b, pitch| (0..h).flat_map(|y| &b[y * pitch..][..w]).copied().collect())
            }
            Self::Plain(_, _, done) => Ok(done.take()),
        }
    }
}
