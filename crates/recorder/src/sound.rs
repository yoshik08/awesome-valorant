//! The game's own sound, and the microphone if it is wanted. Windows gives a program's sound apart from all others, so
//! music and voice chat stay out of the clips; the game isn't touched for it.

use crate::encoder::{buffer_of, take_output};
use crate::mix::{CHANNELS, Mixer, RATE};
use crate::mp4::{AAC_FRAME, SECOND, SoundFormat};
use crate::{Error, Result, now};
use std::mem::ManuallyDrop;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::mpsc;
use std::time::Duration;
use windows::Win32::Foundation::PROPERTYKEY;
use windows::Win32::Media::Audio::*;
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::StructuredStorage::{PROPVARIANT, PropVariantToStringAlloc};
use windows::Win32::System::Com::*;
use windows::Win32::System::Variant::VT_BLOB;
use windows::core::{GUID, HRESULT, HSTRING, Interface, Ref, implement};

/// Bits a second for each track.
const BITRATE: u32 = 192_000;

#[derive(Clone, Debug)]
pub struct Options {
    /// The game.
    pub process: u32,
    /// Which one; empty for Windows' choice. `None`: no microphone.
    pub microphone: Option<String>,
    /// In percent.
    pub volume: i32,
}

pub fn formats(microphone: bool) -> Vec<SoundFormat> {
    let of = |name| SoundFormat { name, rate: RATE as u32, channels: CHANNELS as u16, bitrate: BITRATE };
    if microphone { vec![of("Game and microphone"), of("Game"), of("Microphone")] } else { vec![of("Game")] }
}

struct Device {
    client: IAudioClient,
    source: IAudioCaptureClient,
}

impl Device {
    /// Everything a program and what it started plays.
    fn of_program(process: u32) -> Result<Self> {
        let mut wanted = AUDIOCLIENT_ACTIVATION_PARAMS {
            ActivationType: AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK,
            Anonymous: AUDIOCLIENT_ACTIVATION_PARAMS_0 {
                ProcessLoopbackParams: AUDIOCLIENT_PROCESS_LOOPBACK_PARAMS { TargetProcessId: process, ProcessLoopbackMode: PROCESS_LOOPBACK_MODE_INCLUDE_TARGET_PROCESS_TREE },
            },
        };
        // Never dropped: that would free `wanted`, which lies on the stack.
        let mut blob = ManuallyDrop::new(PROPVARIANT::default());
        let (done, answer) = mpsc::channel();
        // SAFETY: the blob points to `wanted`, which lives until after Windows has answered.
        unsafe {
            let inner = &mut *blob.Anonymous.Anonymous;
            inner.vt = VT_BLOB;
            inner.Anonymous.blob = BLOB { cbSize: size_of_val(&wanted) as u32, pBlobData: (&raw mut wanted).cast() };
            let handler: IActivateAudioInterfaceCompletionHandler = Answered(done).into();
            let work = ActivateAudioInterfaceAsync(VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK, &IAudioClient::IID, Some(&*blob), &handler)?;
            answer.recv_timeout(Duration::from_secs(2)).map_err(|_| Error::Other("Windows didn't answer about the game's sound"))?;
            let (mut result, mut client) = (HRESULT(0), None);
            work.GetActivateResult(&mut result, &mut client)?;
            result.ok()?;
            Self::start(client.ok_or(Error::Other("no sound of the game"))?.cast()?, true)
        }
    }

    fn of_device(devices: &IMMDeviceEnumerator, kind: EDataFlow, wanted: &str) -> Result<Self> {
        unsafe {
            let chosen = (!wanted.is_empty()).then(|| devices.GetDevice(&HSTRING::from(wanted)).ok()).flatten().filter(|d| d.GetState().is_ok_and(|s| s == DEVICE_STATE_ACTIVE));
            let device = match chosen {
                Some(d) => d,
                None => devices.GetDefaultAudioEndpoint(kind, eConsole)?,
            };
            Self::start(device.Activate(CLSCTX_ALL, None)?, kind == eRender)
        }
    }

    fn start(client: IAudioClient, loopback: bool) -> Result<Self> {
        let block = CHANNELS as u16 * 2;
        let format = WAVEFORMATEX {
            wFormatTag: WAVE_FORMAT_PCM as u16,
            nChannels: CHANNELS as u16,
            nSamplesPerSec: RATE as u32,
            nAvgBytesPerSec: RATE as u32 * u32::from(block),
            nBlockAlign: block,
            wBitsPerSample: 16,
            cbSize: 0,
        };
        unsafe {
            let flags = if loopback { AUDCLNT_STREAMFLAGS_LOOPBACK } else { 0 } | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY;
            // Windows keeps a second of it, so it is fetched only now and then.
            client.Initialize(AUDCLNT_SHAREMODE_SHARED, flags, SECOND, 0, &format, None)?;
            let source = client.GetService()?;
            client.Start()?;
            Ok(Self { client, source })
        }
    }

    fn read(&self, mut f: impl FnMut(Option<i64>, &[i16])) -> Result<()> {
        // SAFETY: Windows gives `frames` frames of the format asked for, valid until ReleaseBuffer.
        unsafe {
            while self.source.GetNextPacketSize()? > 0 {
                let (mut data, mut frames, mut flags, mut time) = (std::ptr::null_mut(), 0, 0, 0);
                self.source.GetBuffer(&mut data, &mut frames, &mut flags, None, Some(&mut time))?;
                let at = (flags & AUDCLNT_BUFFERFLAGS_TIMESTAMP_ERROR.0 as u32 == 0 && time != 0).then_some(time as i64);
                let n = frames as usize * CHANNELS;
                if flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0 || data.is_null() {
                    f(at, &vec![0; n]);
                } else {
                    f(at, std::slice::from_raw_parts(data.cast::<i16>(), n));
                }
                self.source.ReleaseBuffer(frames)?;
            }
        }
        Ok(())
    }
}

impl Drop for Device {
    fn drop(&mut self) {
        _ = unsafe { self.client.Stop() };
    }
}

#[implement(IActivateAudioInterfaceCompletionHandler)]
struct Answered(mpsc::Sender<()>);

impl IActivateAudioInterfaceCompletionHandler_Impl for Answered_Impl {
    fn ActivateCompleted(&self, _: Ref<IActivateAudioInterfaceAsyncOperation>) -> windows::core::Result<()> {
        _ = self.0.send(());
        Ok(())
    }
}

/// Windows' AAC encoder for one track.
struct Aac {
    transform: IMFTransform,
    size: u32,
}

impl Aac {
    fn new() -> Result<Self> {
        let of = |format: &GUID, bytes: u32| -> Result<IMFMediaType> {
            unsafe {
                let t = MFCreateMediaType()?;
                t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
                t.SetGUID(&MF_MT_SUBTYPE, format)?;
                t.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, CHANNELS as u32)?;
                t.SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, RATE as u32)?;
                t.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16)?;
                t.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, bytes)?;
                Ok(t)
            }
        };
        unsafe {
            let transform: IMFTransform = CoCreateInstance(&AACMFTEncoder, None, CLSCTX_INPROC_SERVER)?;
            let pcm = of(&MFAudioFormat_PCM, RATE as u32 * 4)?;
            pcm.SetUINT32(&MF_MT_AUDIO_BLOCK_ALIGNMENT, 4)?;
            transform.SetInputType(0, &pcm, 0)?;
            transform.SetOutputType(0, &of(&MFAudioFormat_AAC, BITRATE / 8)?, 0)?;
            transform.ProcessMessage(MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0)?;
            let size = transform.GetOutputStreamInfo(0)?.cbSize.max(4096);
            Ok(Self { transform, size })
        }
    }

    /// Gives the finished frames.
    fn encode(&self, at: i64, samples: &[i16], mut out: impl FnMut(&[u8])) -> Result<()> {
        // SAFETY: the samples' own bytes, only read.
        let bytes = unsafe { std::slice::from_raw_parts(samples.as_ptr().cast::<u8>(), size_of_val(samples)) };
        unsafe {
            let sample = MFCreateSample()?;
            sample.AddBuffer(&buffer_of(bytes)?)?;
            sample.SetSampleTime(at)?;
            sample.SetSampleDuration((samples.len() / CHANNELS) as i64 * SECOND / RATE)?;
            self.transform.ProcessInput(0, &sample, 0)?;
        }
        while take_output(&self.transform, Some(self.size), &mut |_, _, d: &[u8]| out(d))? {}
        Ok(())
    }
}

/// Collects sound until told to stop, and hands over (track, time, AAC frame). Trouble with a device is no reason to stop:
/// the track goes on in silence, and the device is tried again.
pub fn run(o: &Options, stop: &AtomicBool, mut out: impl FnMut(usize, i64, &[u8]), trouble: impl Fn(&str)) -> Result<()> {
    let devices: IMMDeviceEnumerator = unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)? };
    let (mut game, mut voice): (Option<Device>, Option<Device>) = (None, None);
    let mut told = [false; 2];
    let tracks = formats(o.microphone.is_some()).len();
    while !stop.load(Relaxed) {
        let mut mixer = Mixer::new(now(), o.microphone.is_some(), o.volume);
        let encoders = (0..tracks).map(|_| Aac::new()).collect::<Result<Vec<_>>>()?;
        // The time each encoder's next frame belongs to. They all get the same pieces.
        let mut frames = vec![0i64; tracks];
        let mut begin = None;
        let mut turn = 0u32;
        while !stop.load(Relaxed) && !mixer.is_lost(now()) {
            // Once a second: a device that was missing may be back, and one that was unplugged has to be let go.
            if turn.is_multiple_of(10) {
                if game.is_none() {
                    game = Device::of_program(o.process)
                        .inspect_err(|e| {
                            if !std::mem::replace(&mut told[0], true) {
                                log::warn!("clips: no sound of the game alone ({e})");
                                trouble("Windows can’t record the game’s sound by itself here, so clips have no game sound.");
                            }
                        })
                        .ok();
                }
                if let (None, Some(wanted)) = (&voice, &o.microphone) {
                    voice = Device::of_device(&devices, eCapture, wanted)
                        .inspect_err(|e| {
                            if !std::mem::replace(&mut told[1], true) {
                                log::warn!("clips: no microphone ({e})");
                                trouble("The microphone can’t be used. Check that it is plugged in and that Windows lets apps use it.");
                            }
                        })
                        .ok();
                }
            }
            turn = turn.wrapping_add(1);
            std::thread::sleep(Duration::from_millis(100));
            let listen = |device: &mut Option<Device>, line: &mut crate::mix::Line| {
                if device.as_ref().is_some_and(|d| d.read(|at, s| line.sound(at, now(), s)).is_err()) {
                    *device = None;
                }
                line.quiet(now());
            };
            listen(&mut game, &mut mixer.game);
            if let Some(line) = &mut mixer.voice {
                listen(&mut voice, line);
            }
            while let Some((at, pieces)) = mixer.take(AAC_FRAME as usize) {
                let begin = *begin.get_or_insert(at);
                for (n, (encoder, samples)) in encoders.iter().zip(&pieces).enumerate() {
                    encoder.encode(at, samples, |data| {
                        // Windows' encoder puts no silence in front: the first frame is the first sound. A test watches that.
                        out(n, begin + frames[n] * AAC_FRAME * SECOND / RATE, data);
                        frames[n] += 1;
                    })?;
                }
            }
        }
    }
    Ok(())
}

/// The microphones that are plugged in, as (id, name).
pub fn microphones() -> Vec<(String, String)> {
    // PKEY_Device_FriendlyName
    const NAME: PROPERTYKEY = PROPERTYKEY { fmtid: GUID::from_u128(0xa45c254e_df1c_4efd_8020_67d146a850e0), pid: 14 };
    // SAFETY: strings that Windows allocates are copied and then freed, once each.
    let all = || -> windows::core::Result<Vec<(String, String)>> {
        unsafe {
            let devices: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            let list = devices.EnumAudioEndpoints(eCapture, DEVICE_STATE_ACTIVE)?;
            let text = |p: windows::core::PWSTR| {
                let s = p.to_string().unwrap_or_default();
                CoTaskMemFree(Some(p.0 as _));
                s
            };
            (0..list.GetCount()?)
                .map(|n| {
                    let d = list.Item(n)?;
                    let name = text(PropVariantToStringAlloc(&d.OpenPropertyStore(STGM_READ)?.GetValue(&NAME)?)?);
                    Ok((text(d.GetId()?), name))
                })
                .collect()
        }
    };
    let com = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
    let found = all().unwrap_or_default();
    if com.is_ok() {
        unsafe { CoUninitialize() };
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mp4::{VideoFormat, Writer, header_of, units};
    use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};

    /// A click at half a second, through Windows' encoder, our file and Windows' decoder. It has to come out where it went in.
    #[test]
    fn sound_stays_where_it_was() {
        let wine = unsafe { GetModuleHandleW(windows::core::w!("ntdll.dll")) }.is_ok_and(|m| unsafe { GetProcAddress(m, windows::core::s!("wine_get_version")) }.is_some());
        if wine {
            return; // It has no such encoder.
        }
        unsafe {
            _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            MFStartup(MF_VERSION, MFSTARTUP_FULL).unwrap();
        }
        let mut pcm = vec![0i16; 48 * AAC_FRAME as usize * CHANNELS];
        pcm[24_000 * CHANNELS..24_016 * CHANNELS].fill(30_000);
        let aac = Aac::new().unwrap();
        let mut frames = Vec::new();
        for (n, piece) in pcm.chunks(AAC_FRAME as usize * CHANNELS).enumerate() {
            aac.encode(n as i64 * AAC_FRAME * SECOND / RATE, piece, |d| frames.push(d.to_vec())).unwrap();
        }
        assert!((40..=48).contains(&frames.len()), "{} frames", frames.len());

        let (mut pictures, mut now) = (Vec::new(), Vec::new());
        for u in units(include_bytes!("../tests/data/tiny.h264")) {
            now.extend([0, 0, 0, 1]);
            now.extend(u);
            if matches!(u[0] & 31, 1 | 5) {
                pictures.push((u[0] & 31 == 5, std::mem::take(&mut now)));
            }
        }
        let file = std::env::temp_dir().join(format!("sv-click-{}.mp4", std::process::id()));
        let video = VideoFormat { width: 192, height: 108, fps: 30, header: header_of(&pictures[0].1) };
        let mut w = Writer::new(std::fs::File::create(&file).unwrap(), &video, &formats(false), 10, 0).unwrap();
        for (i, (key, data)) in pictures.iter().enumerate() {
            w.video(i as i64 * SECOND / 30, *key, data).unwrap();
        }
        for (i, f) in frames.iter().enumerate() {
            w.sound(0, i as i64 * AAC_FRAME * SECOND / RATE, f).unwrap();
        }
        w.finish(None, b"", b"").unwrap();

        let mut heard: Vec<i16> = Vec::new();
        let mut begin = None;
        unsafe {
            let reader = MFCreateSourceReaderFromURL(&HSTRING::from(file.as_path()), None).unwrap();
            let stream = MF_SOURCE_READER_FIRST_AUDIO_STREAM.0 as u32;
            let t = MFCreateMediaType().unwrap();
            t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio).unwrap();
            t.SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_PCM).unwrap();
            reader.SetCurrentMediaType(stream, None, &t).unwrap();
            loop {
                let (mut flags, mut time, mut sample) = (0, 0, None);
                reader.ReadSample(stream, 0, None, Some(&mut flags), Some(&mut time), Some(&mut sample)).unwrap();
                if let Some(s) = sample {
                    begin.get_or_insert(time);
                    let (b, mut at, mut n) = (s.ConvertToContiguousBuffer().unwrap(), std::ptr::null_mut(), 0);
                    b.Lock(&mut at, None, Some(&mut n)).unwrap();
                    heard.extend(std::slice::from_raw_parts(at.cast::<i16>(), n as usize / 2));
                    b.Unlock().unwrap();
                }
                if flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 {
                    break;
                }
            }
        }
        _ = std::fs::remove_file(&file);
        let loudest = heard.iter().step_by(CHANNELS).enumerate().max_by_key(|s| s.1.unsigned_abs()).unwrap().0 as i64;
        let at = begin.unwrap() * RATE / SECOND + loudest;
        eprintln!("the click went in at 24000 and came out at {at}");
        assert!((at - 24_008).abs() < 96, "2 ms at most, but it is at {at}");
    }
}
