//! H.264 on whatever this PC has: NVIDIA's driver directly, or any brand's chip through Windows. Never on the processor
//! while somebody plays: a PC without a chip for it makes no clips. (Checks may: a test machine has no graphics card.)
//!
//! The way through Windows follows Crust's (github.com/kleo6647/Crust, MIT, see THIRD_PARTY.md).

use crate::gpu::{self, Converter, Gpu};
use crate::mp4::SECOND;
use crate::nvidia::Live;
use crate::{Error, Result};
use std::mem::ManuallyDrop;
use std::time::{Duration, Instant};
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::System::Variant::VARIANT;
use windows::core::{GUID, Interface};

#[derive(Clone, Copy, Debug)]
pub struct Settings {
    pub size: (u32, u32),
    pub fps: u32,
    /// Bits a second.
    pub bitrate: u32,
    /// 0 is the quickest, 3 looks best.
    pub effort: usize,
    /// For checks.
    pub allow_processor: bool,
    /// For checks: as if there were no NVIDIA card.
    pub through_windows: bool,
}

pub enum Encoder {
    Nvidia(Live),
    Windows(Windows),
}

pub struct Windows {
    activate: IMFActivate,
    transform: IMFTransform,
    kind: Kind,
    frame_time: i64,
    name: String,
}

enum Kind {
    Chip {
        events: IMFMediaEventGenerator,
        textures: IMFVideoSampleAllocatorEx,
        /// How many pictures the encoder has asked for.
        wanted: u32,
        last: Option<IMFSample>,
    },
    Processor {
        gpu: Gpu,
        target: ID3D11Texture2D,
        copy: ID3D11Texture2D,
        size: (usize, usize),
        out_size: u32,
        done: Vec<(i64, bool, Vec<u8>)>,
    },
}

fn available(chip: bool) -> Result<Vec<IMFActivate>> {
    let of = |format| MFT_REGISTER_TYPE_INFO { guidMajorType: MFMediaType_Video, guidSubtype: format };
    let (input, output) = (of(MFVideoFormat_NV12), of(MFVideoFormat_H264));
    let kind = if chip { MFT_ENUM_FLAG_HARDWARE } else { MFT_ENUM_FLAG_SYNCMFT };
    let (mut found, mut n) = (std::ptr::null_mut(), 0);
    // SAFETY: Windows gives `n` activations in memory of its own, which is freed once they were taken out.
    unsafe {
        MFTEnumEx(MFT_CATEGORY_VIDEO_ENCODER, kind | MFT_ENUM_FLAG_SORTANDFILTER, Some(&input), Some(&output), &mut found, &mut n)?;
        let all = (0..n as usize).filter_map(|i| std::ptr::read(found.add(i))).collect();
        CoTaskMemFree(Some(found as _));
        Ok(all)
    }
}

/// Where a sample keeps the one whose texture it uses.
const KEPT: GUID = GUID::from_u128(0x6f0a2f0e_52f1_4a53_9d6f_7b8f3c1d9a24);

impl Encoder {
    pub fn new(gpu: &Gpu, s: Settings) -> Result<Self> {
        if !s.through_windows {
            match Live::new(&gpu.0, s.size.into(), s.fps, s.bitrate, s.effort) {
                Ok(l) => return Ok(Self::Nvidia(l)),
                // Usually this only says that there is no such card.
                Err(e) => log::debug!("clips: not NVIDIA’s own way ({e})"),
            }
        }
        let mut last = Error::Other("this PC has no video chip for clips");
        for chip in [true, false] {
            if !chip && !s.allow_processor {
                break;
            }
            // A PC with two graphics cards lists both, and only one fits our device.
            for activate in available(chip)? {
                match Windows::open(&activate, chip, gpu, s) {
                    Ok(w) => return Ok(Self::Windows(w)),
                    Err(e) => {
                        log::info!("clips: {} can’t be used ({e})", name(&activate));
                        _ = unsafe { activate.ShutdownObject() };
                        last = e;
                    }
                }
            }
        }
        Err(last)
    }

    pub fn name(&self) -> String {
        match self {
            Self::Nvidia(_) => "NVIDIA NVENC".into(),
            Self::Windows(w) => w.name.clone(),
        }
    }

    /// Hands over what is ready, as (time, whether a clip can start here, data). Never waits.
    pub fn poll(&mut self, out: impl FnMut(i64, bool, &[u8])) -> Result<()> {
        match self {
            Self::Nvidia(n) => n.poll(out),
            Self::Windows(w) => w.poll(out),
        }
    }

    /// `new`: without one the last picture is used again. Gives false when the encoder was too busy, and the picture is
    /// dropped: the game never waits for its clip.
    pub fn encode(&mut self, converter: &mut Converter, new: Option<&ID3D11Texture2D>, pts: i64) -> Result<bool> {
        match self {
            Self::Nvidia(n) => n.encode(pts, new.map(|from| move |to: &ID3D11Texture2D| converter.draw(from, to, 0))),
            Self::Windows(w) => w.encode(converter, new, pts),
        }
    }

    /// Hands over the pictures that are still in the encoder, waiting for them a moment.
    pub fn finish(&mut self, mut out: impl FnMut(i64, bool, &[u8])) -> Result<()> {
        match self {
            Self::Nvidia(n) => {
                for _ in 0..50 {
                    n.poll(&mut out)?;
                    if n.is_idle() {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(2));
                }
                Ok(())
            }
            Self::Windows(w) => w.drain(out),
        }
    }
}

fn name(a: &IMFActivate) -> String {
    let mut text = [0u16; 128];
    _ = unsafe { a.GetString(&MFT_FRIENDLY_NAME_Attribute, &mut text, None) };
    String::from_utf16_lossy(text.split(|c| *c == 0).next().unwrap_or_default())
}

fn video_type(format: &GUID, (width, height): (u32, u32), fps: u32) -> Result<IMFMediaType> {
    let pair = |a: u32, b: u32| u64::from(a) << 32 | u64::from(b);
    unsafe {
        let t = MFCreateMediaType()?;
        t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
        t.SetGUID(&MF_MT_SUBTYPE, format)?;
        t.SetUINT64(&MF_MT_FRAME_SIZE, pair(width, height))?;
        t.SetUINT64(&MF_MT_FRAME_RATE, pair(fps, 1))?;
        t.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, pair(1, 1))?;
        t.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
        t.SetUINT32(&MF_MT_VIDEO_PRIMARIES, MFVideoPrimaries_BT709.0 as u32)?;
        t.SetUINT32(&MF_MT_TRANSFER_FUNCTION, MFVideoTransFunc_709.0 as u32)?;
        t.SetUINT32(&MF_MT_YUV_MATRIX, MFVideoTransferMatrix_BT709.0 as u32)?;
        t.SetUINT32(&MF_MT_VIDEO_NOMINAL_RANGE, MFNominalRange_16_235.0 as u32)?;
        Ok(t)
    }
}

impl Windows {
    fn open(activate: &IMFActivate, chip: bool, gpu: &Gpu, s: Settings) -> Result<Self> {
        let Settings { size, fps, bitrate, effort, .. } = s;
        unsafe {
            let transform: IMFTransform = activate.ActivateObject()?;
            let (mut token, mut manager) = (0, None);
            if chip {
                MFCreateDXGIDeviceManager(&mut token, &mut manager)?;
                manager.as_ref().expect("created").ResetDevice(&gpu.0, token)?;
                transform.GetAttributes()?.SetUINT32(&MF_TRANSFORM_ASYNC_UNLOCK, 1)?;
                transform.ProcessMessage(MFT_MESSAGE_SET_D3D_MANAGER, manager.as_ref().expect("created").as_raw() as usize)?;
            }
            // Brands support different settings, so one that isn't known is skipped.
            let codec: ICodecAPI = transform.cast()?;
            let set = |key: &GUID, v: VARIANT| codec.SetValue(key, &v).is_ok();
            _ = [eAVEncCommonRateControlMode_PeakConstrainedVBR, eAVEncCommonRateControlMode_UnconstrainedVBR].iter().any(|m| set(&CODECAPI_AVEncCommonRateControlMode, (m.0 as u32).into()));
            set(&CODECAPI_AVEncCommonMeanBitRate, bitrate.into());
            set(&CODECAPI_AVEncCommonMaxBitRate, bitrate.into());
            set(&CODECAPI_AVEncMPVGOPSize, fps.into());
            set(&CODECAPI_AVEncMPVDefaultBPictureCount, 0u32.into());
            set(&CODECAPI_AVLowLatencyMode, chip.into());
            set(&CODECAPI_AVEncCommonQualityVsSpeed, if chip { effort as u32 * 25 } else { 0 }.into());

            let output = video_type(&MFVideoFormat_H264, size, fps)?;
            output.SetUINT32(&MF_MT_AVG_BITRATE, bitrate)?;
            // Main looks a little worse, but some chips refuse High.
            let mut accepted = Ok(());
            for profile in [eAVEncH264VProfile_High, eAVEncH264VProfile_Main] {
                output.SetUINT32(&MF_MT_MPEG2_PROFILE, profile.0 as u32)?;
                accepted = transform.SetOutputType(0, &output, 0);
                if accepted.is_ok() {
                    break;
                }
            }
            accepted?;
            let input = video_type(&MFVideoFormat_NV12, size, fps)?;
            transform.SetInputType(0, &input, 0)?;

            let kind = if chip {
                // Hands out textures that the encoder is done with, so none is overwritten in use.
                let mut raw = std::ptr::null_mut();
                MFCreateVideoSampleAllocatorEx(&IMFVideoSampleAllocatorEx::IID, &mut raw)?;
                let textures = IMFVideoSampleAllocatorEx::from_raw(raw);
                textures.SetDirectXManager(manager.as_ref().expect("created"))?;
                let mut a = None;
                MFCreateAttributes(&mut a, 1)?;
                let a = a.expect("created");
                a.SetUINT32(&MF_SA_D3D11_BINDFLAGS, D3D11_BIND_RENDER_TARGET.0 as u32)?;
                textures.InitializeSampleAllocatorEx(2, 10, &a, &input)?;
                Kind::Chip { events: transform.cast()?, textures, wanted: 0, last: None }
            } else {
                let out_size = transform.GetOutputStreamInfo(0)?.cbSize.max(size.0 * size.1 * 3 / 2);
                Kind::Processor { gpu: gpu.clone(), target: gpu::nv12(&gpu.0, size)?, copy: gpu::nv12_readable(&gpu.0, size)?, size: (size.0 as usize, size.1 as usize), out_size, done: Vec::new() }
            };
            transform.ProcessMessage(MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, 0)?;
            transform.ProcessMessage(MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0)?;
            Ok(Self { activate: activate.clone(), transform, kind, frame_time: SECOND / i64::from(fps), name: name(activate) })
        }
    }

    fn poll(&mut self, mut out: impl FnMut(i64, bool, &[u8])) -> Result<()> {
        let (events, wanted) = match &mut self.kind {
            Kind::Chip { events, wanted, .. } => (events, wanted),
            Kind::Processor { done, .. } => {
                done.drain(..).for_each(|(t, key, d)| out(t, key, &d));
                return Ok(());
            }
        };
        loop {
            let event = match unsafe { events.GetEvent(MF_EVENT_FLAG_NO_WAIT) } {
                Ok(e) => e,
                Err(e) if e.code() == MF_E_NO_EVENTS_AVAILABLE => return Ok(()),
                Err(e) => return Err(e.into()),
            };
            unsafe {
                event.GetStatus()?.ok()?;
                let kind = MF_EVENT_TYPE(event.GetType()? as i32);
                if kind == METransformNeedInput {
                    *wanted += 1;
                } else if kind == METransformHaveOutput {
                    take_output(&self.transform, None, &mut out)?;
                }
            }
        }
    }

    fn encode(&mut self, converter: &mut Converter, new: Option<&ID3D11Texture2D>, pts: i64) -> Result<bool> {
        let frame_time = self.frame_time;
        unsafe {
            match &mut self.kind {
                Kind::Chip { textures, wanted, last, .. } => {
                    if *wanted == 0 {
                        return Ok(false);
                    }
                    let sample = match (new, &*last) {
                        (None, None) => return Ok(false),
                        (None, Some(last)) => {
                            let again = MFCreateSample()?;
                            again.AddBuffer(&last.GetBufferByIndex(0)?)?;
                            // Its texture is free for another picture only when the encoder is done with this one too.
                            again.SetUnknown(&KEPT, last)?;
                            again
                        }
                        (Some(from), _) => {
                            let sample = match textures.AllocateSample() {
                                Ok(s) => s,
                                Err(e) if e.code() == MF_E_SAMPLEALLOCATOR_EMPTY => return Ok(false),
                                Err(e) => return Err(e.into()),
                            };
                            let buffer: IMFDXGIBuffer = sample.GetBufferByIndex(0)?.cast()?;
                            let mut raw = std::ptr::null_mut();
                            buffer.GetResource(&ID3D11Texture2D::IID, &mut raw)?;
                            converter.draw(from, &ID3D11Texture2D::from_raw(raw), buffer.GetSubresourceIndex()?)?;
                            last.insert(sample).clone()
                        }
                    };
                    sample.SetSampleTime(pts)?;
                    sample.SetSampleDuration(frame_time)?;
                    self.transform.ProcessInput(0, &sample, 0)?;
                    *wanted -= 1;
                }
                Kind::Processor { gpu, target, copy, size, out_size, done } => {
                    if let Some(from) = new {
                        converter.draw(from, target, 0)?;
                    }
                    gpu.1.CopyResource(&*copy, &*target);
                    let sample = MFCreateSample()?;
                    sample.AddBuffer(&read_nv12(&gpu.1, copy, *size)?)?;
                    sample.SetSampleTime(pts)?;
                    sample.SetSampleDuration(frame_time)?;
                    self.transform.ProcessInput(0, &sample, 0)?;
                    while take_output(&self.transform, Some(*out_size), &mut |t, key, d: &[u8]| done.push((t, key, d.to_vec())))? {}
                }
            }
        }
        Ok(true)
    }

    /// A chip works on threads of its own. Closing it under them crashes the program, so it is asked to come to an end.
    fn drain(&mut self, mut out: impl FnMut(i64, bool, &[u8])) -> Result<()> {
        unsafe { self.transform.ProcessMessage(MFT_MESSAGE_COMMAND_DRAIN, 0)? };
        let (until, transform) = (Instant::now() + Duration::from_secs(2), &self.transform);
        match &mut self.kind {
            Kind::Chip { events, wanted, .. } => {
                *wanted = 0;
                // A broken driver may never answer.
                while Instant::now() < until {
                    match unsafe { events.GetEvent(MF_EVENT_FLAG_NO_WAIT) } {
                        Ok(e) => {
                            let kind = MF_EVENT_TYPE(unsafe { e.GetType()? } as i32);
                            if kind == METransformDrainComplete {
                                return Ok(());
                            } else if kind == METransformHaveOutput {
                                take_output(transform, None, &mut out)?;
                            }
                        }
                        Err(e) if e.code() == MF_E_NO_EVENTS_AVAILABLE => std::thread::sleep(Duration::from_millis(1)),
                        Err(e) => return Err(e.into()),
                    }
                }
                log::warn!("clips: the video chip didn’t finish in time");
            }
            Kind::Processor { out_size, done, .. } => {
                done.drain(..).for_each(|(t, key, d)| out(t, key, &d));
                while take_output(transform, Some(*out_size), &mut out)? {}
            }
        }
        Ok(())
    }
}

impl Drop for Windows {
    fn drop(&mut self) {
        unsafe {
            _ = self.transform.ProcessMessage(MFT_MESSAGE_NOTIFY_END_OF_STREAM, 0);
            _ = self.drain(|_, _, _| {});
            _ = self.transform.ProcessMessage(MFT_MESSAGE_NOTIFY_END_STREAMING, 0);
            _ = self.activate.ShutdownObject();
        }
    }
}

/// Without the padding that the graphics card adds to each line.
fn read_nv12(context: &ID3D11DeviceContext, copy: &ID3D11Texture2D, (width, height): (usize, usize)) -> Result<IMFMediaBuffer> {
    // Full height for brightness, then half as many lines for colour.
    let lines = height * 3 / 2;
    // SAFETY: the buffer was made for width * lines bytes, and the mapping holds RowPitch * lines until Unmap.
    unsafe {
        let buffer = MFCreateMemoryBuffer((width * lines) as u32)?;
        let mut to = std::ptr::null_mut();
        buffer.Lock(&mut to, None, None)?;
        let mut from = D3D11_MAPPED_SUBRESOURCE::default();
        context.Map(copy, 0, D3D11_MAP_READ, 0, Some(&mut from))?;
        for y in 0..lines {
            std::ptr::copy_nonoverlapping(from.pData.cast::<u8>().add(y * from.RowPitch as usize), to.add(y * width), width);
        }
        context.Unmap(copy, 0);
        buffer.Unlock()?;
        buffer.SetCurrentLength((width * lines) as u32)?;
        Ok(buffer)
    }
}

/// Takes one piece of output, if there is one. `size`: Windows' own encoders want a buffer to write into.
pub(crate) fn take_output(transform: &IMFTransform, size: Option<u32>, out: &mut impl FnMut(i64, bool, &[u8])) -> Result<bool> {
    // SAFETY: both pointers in the structure are ours to let go after the call, whatever it says; the lock's bytes are only
    // used until the unlock.
    unsafe {
        let mut output = [MFT_OUTPUT_DATA_BUFFER::default()];
        if let Some(size) = size {
            let sample = MFCreateSample()?;
            sample.AddBuffer(&MFCreateMemoryBuffer(size)?)?;
            output[0].pSample = ManuallyDrop::new(Some(sample));
        }
        let mut status = 0;
        let result = transform.ProcessOutput(0, &mut output, &mut status);
        let sample = ManuallyDrop::take(&mut output[0].pSample);
        ManuallyDrop::drop(&mut output[0].pEvents);
        match result {
            Err(e) if e.code() == MF_E_TRANSFORM_NEED_MORE_INPUT => return Ok(false),
            Err(e) if e.code() == MF_E_TRANSFORM_STREAM_CHANGE => {
                transform.SetOutputType(0, &transform.GetOutputAvailableType(0, 0)?, 0)?;
                return Ok(true);
            }
            r => r?,
        }
        let Some(sample) = sample else { return Ok(false) };
        let buffer = sample.ConvertToContiguousBuffer()?;
        let (mut data, mut n) = (std::ptr::null_mut(), 0);
        buffer.Lock(&mut data, None, Some(&mut n))?;
        let key = sample.GetUINT32(&MFSampleExtension_CleanPoint).unwrap_or(0) != 0;
        out(sample.GetSampleTime().unwrap_or(0), key, std::slice::from_raw_parts(data, n as usize));
        buffer.Unlock()?;
        Ok(true)
    }
}
