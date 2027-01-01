//! The encoder in NVIDIA's driver, asked directly. Windows can use the same one, but takes a third more of the processor for
//! it, and can't be told to use its faster presets or to keep fewer old pictures in the card's memory.
//!
//! Taken over from Crust (github.com/kleo6647/Crust, MIT, see THIRD_PARTY.md), which measured all this in Valorant; changed
//! to H.264 only and to this recorder's types. The layouts and numbers are those of NVIDIA's nvEncodeAPI.h.

use crate::mp4::SECOND;
use crate::{Error as Trouble, Result, gpu};
use std::collections::VecDeque;
use std::ffi::c_void;
use std::mem::{size_of, transmute, zeroed};
use std::ptr::null_mut;
use windows::Win32::Foundation::{CloseHandle, E_FAIL, HANDLE, WAIT_OBJECT_0};
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::System::LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW};
use windows::Win32::System::Threading::{CreateEventW, WaitForSingleObject};
use windows::core::{Error, GUID, Interface, s, w};

/// 12.2, which drivers from 551.76 on speak; newer ones still do. Asking for more would leave out PCs for nothing.
const API: u32 = 12 | 2 << 24;

const fn version(n: u32) -> u32 {
    API | n << 16 | 7 << 28
}

/// Some structures also have this in their version.
const EXTENDED: u32 = 1 << 31;

const H264: GUID = GUID::from_u128(0x6bc82762_4e63_4ca4_aa85_1e50f321f6bf);
const H264_HIGH: GUID = GUID::from_u128(0xe7cbc309_4f7a_4b89_af2a_d537c92be310);
/// From the quickest to one that looks closer. P1 takes a third less of the chip than P3, and only at low bit rates does it
/// look a little worse.
const PRESETS: [GUID; 4] = [
    GUID::from_u128(0xfc0a8d3e_45f8_4cf8_80c7_298871590ebf),
    GUID::from_u128(0xf581cfb8_88d6_4381_93f0_df13f9c27dab),
    GUID::from_u128(0x36850110_3a07_441f_94d5_3670631f91f6),
    GUID::from_u128(0x90a7b826_df06_4862_b9d2_cd6d73a08681),
];
/// A tuning without pictures that wait for later ones.
const LOW_LATENCY: u32 = 2;
const VARIABLE_BITRATE: u32 = 1;
const NV12: u32 = 1;
const WHOLE_FRAME: u32 = 1;
const KEYFRAME: u32 = 3;
/// How many older pictures the encoder keeps, in `H264Config::planes_to_slices`.
const KEPT: usize = 12;
/// In `RateControl::switches`: gives flat parts, such as walls and sky, more of the bits, where the eye sees blocks first.
const SPATIAL_AQ: u32 = 1 << 3;

// Places in the driver's list of functions.
const INITIALIZE: usize = 11;
const CREATE_BITSTREAM: usize = 14;
const DESTROY_BITSTREAM: usize = 15;
const ENCODE_PICTURE: usize = 16;
const LOCK_BITSTREAM: usize = 17;
const UNLOCK_BITSTREAM: usize = 18;
const REGISTER_EVENT: usize = 23;
const UNREGISTER_EVENT: usize = 24;
const MAP_INPUT: usize = 25;
const UNMAP_INPUT: usize = 26;
const DESTROY_ENCODER: usize = 27;
const OPEN_SESSION: usize = 29;
const REGISTER_RESOURCE: usize = 30;
const UNREGISTER_RESOURCE: usize = 31;
const GET_PRESET_CONFIG: usize = 39;

type Pointer = *mut c_void;

#[repr(C)]
struct Functions {
    version: u32,
    reserved: u32,
    list: [Pointer; 318],
}

#[repr(C)]
struct OpenSession {
    version: u32,
    device_type: u32,
    device: Pointer,
    reserved: Pointer,
    api: u32,
    reserved1: [u32; 253],
    reserved2: [Pointer; 64],
}

#[repr(C)]
struct RateControl {
    version: u32,
    mode: u32,
    constant_qp: [u32; 3],
    average: u32,
    max: u32,
    buffer: u32,
    buffer_start: u32,
    switches: u32,
    rest: [u32; 22],
}

#[repr(C)]
struct Colors {
    overscan: [u32; 2],
    signal_present: u32,
    format: u32,
    full_range: u32,
    description_present: u32,
    primaries: u32,
    transfer: u32,
    matrix: u32,
    rest: [u32; 19],
}

#[repr(C)]
struct H264Config {
    switches_to_level: [u32; 2],
    keyframe_period: u32,
    planes_to_slices: [u32; 15],
    colors: Colors,
    rest: [u32; 216],
    // The driver's structure is a union, and another codec needs the most room.
    reserved: [Pointer; 93],
}

#[repr(C)]
struct Config {
    version: u32,
    profile: GUID,
    gop: u32,
    /// 1 without B-frames, 2 with one between the others, and so on.
    interval: i32,
    monochrome: u32,
    field_mode: u32,
    motion_precision: u32,
    rate: RateControl,
    h264: H264Config,
    reserved: [u32; 278],
    reserved2: [Pointer; 64],
}

#[repr(C)]
struct PresetConfig {
    version: u32,
    reserved: u32,
    config: Config,
    reserved1: [u32; 256],
    reserved2: [Pointer; 64],
}

#[repr(C)]
struct Initialize {
    version: u32,
    codec: GUID,
    preset: GUID,
    size: [u32; 2],
    shape: [u32; 2],
    fps: [u32; 2],
    asynchronous: u32,
    /// The driver decides which frames become B-frames.
    decides_types: u32,
    switches: u32,
    private_size: u32,
    reserved: u32,
    private: Pointer,
    config: *mut Config,
    max_size: [u32; 2],
    hints: [u32; 8],
    tuning: u32,
    rest: [u32; 287],
    reserved2: [Pointer; 64],
}

#[repr(C)]
struct CreateBitstream {
    version: u32,
    old: [u32; 3],
    bitstream: Pointer,
    old_pointer: Pointer,
    reserved: [u32; 58],
    reserved2: [Pointer; 64],
}

#[repr(C)]
struct Event {
    version: u32,
    reserved: u32,
    event: HANDLE,
    rest: [u32; 254],
    reserved2: [Pointer; 64],
}

#[repr(C)]
struct Register {
    version: u32,
    kind: u32,
    size: [u32; 2],
    pitch: u32,
    slice: u32,
    resource: Pointer,
    registered: Pointer,
    format: u32,
    usage: u32,
    fence: Pointer,
    reserved: [u32; 248],
    reserved2: [Pointer; 61],
}

#[repr(C)]
struct Map {
    version: u32,
    slice: u32,
    old: Pointer,
    registered: Pointer,
    mapped: Pointer,
    format: u32,
    reserved: [u32; 251],
    reserved2: [Pointer; 63],
}

#[repr(C)]
struct Picture {
    version: u32,
    size: [u32; 2],
    pitch: u32,
    flags: u32,
    index: u32,
    time: u64,
    duration: u64,
    input: Pointer,
    output: Pointer,
    event: Pointer,
    format: u32,
    structure: u32,
    kind: u32,
    rest: [u64; 410],
}

#[repr(C)]
struct Lock {
    version: u32,
    switches: u32,
    bitstream: Pointer,
    slices: Pointer,
    index_to_slices: [u32; 3],
    length: u32,
    time: u64,
    duration: u64,
    data: *const u8,
    kind: u32,
    rest: [u32; 13],
    stats: Pointer,
    reserved: [u32; 220],
    reserved2: [Pointer; 63],
    reserved3: [u32; 8],
}

// The driver trusts these sizes. Compared with NVIDIA's header of 12.2, as were the places of the fields used here.
const _: () = {
    use std::mem::offset_of;
    assert!(size_of::<Functions>() == 2552);
    assert!(size_of::<OpenSession>() == 1552);
    assert!(size_of::<RateControl>() == 128);
    assert!(size_of::<Colors>() == 112);
    assert!(size_of::<H264Config>() == 1792);
    assert!(size_of::<Config>() == 3584);
    assert!(size_of::<PresetConfig>() == 5128);
    assert!(size_of::<Initialize>() == 1800);
    assert!(size_of::<CreateBitstream>() == 776);
    assert!(size_of::<Event>() == 1544);
    assert!(size_of::<Register>() == 1536);
    assert!(size_of::<Map>() == 1544);
    assert!(size_of::<Picture>() == 3360);
    assert!(size_of::<Lock>() == 1544);
    assert!(offset_of!(Config, rate) == 40 && offset_of!(Config, h264) == 168);
    assert!(offset_of!(H264Config, planes_to_slices) + 4 * KEPT == 60 && offset_of!(H264Config, colors) == 72);
    assert!(offset_of!(RateControl, average) == 20 && offset_of!(RateControl, switches) == 36);
    assert!(offset_of!(Initialize, asynchronous) == 60 && offset_of!(Initialize, config) == 88 && offset_of!(Initialize, tuning) == 136);
    assert!(offset_of!(Picture, input) == 40 && offset_of!(Picture, event) == 56 && offset_of!(Picture, format) == 64);
    assert!(offset_of!(Lock, length) == 36 && offset_of!(Lock, data) == 56 && offset_of!(Lock, kind) == 64);
};

/// An open encoder. Closes when dropped, so whoever owns it lets go of its own things first.
struct Session {
    functions: Box<Functions>,
    pointer: Pointer,
}

fn check(status: i32, what: usize) -> Result<()> {
    if status == 0 { Ok(()) } else { Err(Trouble::Windows(Error::new(E_FAIL, format!("NVIDIA encoder error {status} in step {what}")))) }
}

impl Session {
    fn open(device: &ID3D11Device) -> Result<Self> {
        unsafe {
            let library = LoadLibraryExW(w!("nvEncodeAPI64.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32)?;
            let create = GetProcAddress(library, s!("NvEncodeAPICreateInstance")).ok_or_else(Error::from_thread)?;
            let create: unsafe extern "system" fn(*mut Functions) -> i32 = transmute(create);
            let mut functions: Box<Functions> = Box::new(zeroed());
            functions.version = version(2);
            check(create(&mut *functions), 0)?;

            let mut open: OpenSession = zeroed();
            (open.version, open.device, open.api) = (version(1), device.as_raw(), API);
            let start: unsafe extern "system" fn(*mut OpenSession, *mut Pointer) -> i32 = transmute(functions.list[OPEN_SESSION]);
            let mut pointer = null_mut();
            let status = start(&mut open, &mut pointer);
            // From here on, dropping it closes the encoder.
            let session = Session { functions, pointer };
            check(status, OPEN_SESSION)?;
            Ok(session)
        }
    }

    /// For the functions that take the session and one pointer.
    unsafe fn call<T>(&self, function: usize, data: *mut T) -> i32 {
        unsafe {
            let f: unsafe extern "system" fn(Pointer, Pointer) -> i32 = transmute(self.functions.list[function]);
            f(self.pointer, data as Pointer)
        }
    }

    fn preset(&self, preset: GUID) -> Result<Box<PresetConfig>> {
        unsafe {
            let mut config: Box<PresetConfig> = Box::new(zeroed());
            (config.version, config.config.version) = (version(5) | EXTENDED, version(9) | EXTENDED);
            let get: unsafe extern "system" fn(Pointer, GUID, GUID, u32, *mut PresetConfig) -> i32 = transmute(self.functions.list[GET_PRESET_CONFIG]);
            check(get(self.pointer, H264, preset, LOW_LATENCY, &mut *config), GET_PRESET_CONFIG)?;
            Ok(config)
        }
    }

    fn start(&self, preset: GUID, size: [u32; 2], fps: u32, config: &mut Config) -> Result<()> {
        unsafe {
            let mut first: Box<Initialize> = Box::new(zeroed());
            first.version = version(7) | EXTENDED;
            (first.codec, first.preset, first.tuning) = (H264, preset, LOW_LATENCY);
            (first.size, first.shape, first.max_size) = (size, size, size);
            (first.fps, first.decides_types, first.config) = ([fps, 1], 1, config);
            first.asynchronous = 1;
            check(self.call(INITIALIZE, &mut *first), INITIALIZE)
        }
    }

    fn register(&self, texture: &ID3D11Texture2D, size: [u32; 2]) -> Result<Pointer> {
        unsafe {
            let mut register: Register = zeroed();
            (register.version, register.size, register.format) = (version(5), size, NV12);
            register.resource = texture.as_raw();
            check(self.call(REGISTER_RESOURCE, &mut register), REGISTER_RESOURCE)?;
            Ok(register.registered)
        }
    }

    /// Makes the encoder wait for what the graphics card still draws on it.
    fn map(&self, registered: Pointer) -> Result<Pointer> {
        unsafe {
            let mut map: Map = zeroed();
            (map.version, map.registered) = (version(4), registered);
            check(self.call(MAP_INPUT, &mut map), MAP_INPUT)?;
            Ok(map.mapped)
        }
    }

    fn event(&self, function: usize, event: HANDLE) -> i32 {
        unsafe {
            let mut about: Event = zeroed();
            (about.version, about.event) = (version(2), event);
            self.call(function, &mut about)
        }
    }

    fn bitstream(&self) -> Result<Pointer> {
        unsafe {
            let mut bitstream: CreateBitstream = zeroed();
            bitstream.version = version(1);
            check(self.call(CREATE_BITSTREAM, &mut bitstream), CREATE_BITSTREAM)?;
            Ok(bitstream.bitstream)
        }
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        if !self.pointer.is_null() {
            unsafe { self.call::<c_void>(DESTROY_ENCODER, null_mut()) };
        }
    }
}

impl Colors {
    fn set(&mut self) {
        (self.signal_present, self.format, self.full_range) = (1, 5, 0);
        (self.description_present, self.primaries, self.transfer, self.matrix) = (1, 1, 1, 1); // BT.709
    }
}

/// A picture for `Live`.
struct Input {
    texture: ID3D11Texture2D,
    registered: Pointer,
    /// Stays until another picture is drawn on it, so a still screen can be encoded again.
    mapped: Pointer,
}

/// Where the driver puts a frame, and what it sets when the frame is there.
#[derive(Clone, Copy)]
struct Output {
    bitstream: Pointer,
    event: HANDLE,
}

/// For recording: every frame comes out as soon as it is ready, and nothing ever waits.
pub struct Live {
    session: Session,
    device: ID3D11Device,
    size: [u32; 2],
    frame_time: i64,
    inputs: Vec<Input>,
    /// The input with the newest picture.
    last: Option<usize>,
    free: Vec<Output>,
    /// The input and the output of frames that have not come out yet, oldest first.
    busy: VecDeque<(usize, Output)>,
    count: u32,
}

/// Frames in the encoder at once. More means that the graphics card can't keep up.
const ROOM: usize = 8;

impl Live {
    /// Fails on other cards and with old drivers. `effort`: 0 is the quickest, 3 looks best.
    pub fn new(device: &ID3D11Device, size: [u32; 2], fps: u32, bitrate: u32, effort: usize) -> Result<Self> {
        let session = Session::open(device)?;
        let preset = PRESETS[effort.min(PRESETS.len() - 1)];
        let mut found = session.preset(preset)?;
        let config = &mut found.config;
        // A picture that a clip can start from every second, and none that wait for later ones.
        (config.profile, config.gop, config.interval) = (H264_HIGH, fps, 1);
        // With a higher limit than the mean, a match after a calm menu uses it all the time.
        (config.rate.mode, config.rate.average, config.rate.max) = (VARIABLE_BITRATE, bitrate, bitrate);
        // More bits for calm areas. It takes 126 MB of memory (RTX 3050, driver 566.07), so only who asks for the best gets it.
        config.rate.switches |= if effort > 1 { SPATIAL_AQ } else { 0 };
        // One older picture looks the same as the driver's own number and takes 70 MB less of the card's memory at 1440p.
        config.h264.planes_to_slices[KEPT] = 1;
        config.h264.keyframe_period = fps;
        config.h264.colors.set();
        session.start(preset, size, fps, config)?;
        let mut live = Live { session, device: device.clone(), size, frame_time: SECOND / i64::from(fps), inputs: Vec::new(), last: None, free: Vec::new(), busy: VecDeque::new(), count: 0 };
        // Whatever this card can't do shows up here, while Windows' way can still be used.
        live.add_output()?;
        live.add_input()?;
        Ok(live)
    }

    /// Each takes 5 MB, so there are only as many as were needed at once.
    fn add_output(&mut self) -> Result<()> {
        let (bitstream, event) = unsafe { (self.session.bitstream()?, CreateEventW(None, false, false, None)?) };
        self.free.push(Output { bitstream, event });
        check(self.session.event(REGISTER_EVENT, event), REGISTER_EVENT)
    }

    fn add_input(&mut self) -> Result<usize> {
        let texture = gpu::nv12(&self.device, self.size.into())?;
        let registered = self.session.register(&texture, self.size)?;
        self.inputs.push(Input { texture, registered, mapped: null_mut() });
        Ok(self.inputs.len() - 1)
    }

    /// Hands over every finished frame, without waiting for more.
    /// As (time, whether a clip can start here, data).
    pub fn poll(&mut self, mut out: impl FnMut(i64, bool, &[u8])) -> Result<()> {
        while let Some(&(_, output)) = self.busy.front() {
            unsafe {
                if WaitForSingleObject(output.event, 0) != WAIT_OBJECT_0 {
                    return Ok(());
                }
                self.busy.pop_front();
                self.free.push(output);
                let mut lock: Lock = zeroed();
                (lock.version, lock.bitstream) = (version(2) | EXTENDED, output.bitstream);
                check(self.session.call(LOCK_BITSTREAM, &mut lock), LOCK_BITSTREAM)?;
                out(lock.time as i64, lock.kind == KEYFRAME, std::slice::from_raw_parts(lock.data, lock.length as usize));
                self.session.call(UNLOCK_BITSTREAM, output.bitstream);
            }
        }
        Ok(())
    }

    pub fn is_idle(&self) -> bool {
        self.busy.is_empty()
    }

    /// False when the encoder was too busy and the frame was dropped. `draw` puts a new picture on a texture.
    /// Without it the last one is used again.
    pub fn encode(&mut self, pts: i64, draw: Option<impl FnOnce(&ID3D11Texture2D) -> Result<()>>) -> Result<bool> {
        if self.free.is_empty() && self.busy.len() < ROOM {
            self.add_output()?;
        }
        let Some(&output) = self.free.last() else { return Ok(false) };
        let n = match (draw, self.last) {
            (None, Some(last)) => last,
            (None, None) => return Ok(false),
            (Some(draw), last) => {
                let unused = |n: &usize| Some(*n) != last && self.busy.iter().all(|b| b.0 != *n);
                let n = match (0..self.inputs.len()).find(unused) {
                    Some(n) => n,
                    None => self.add_input()?,
                };
                let mapped = std::mem::replace(&mut self.inputs[n].mapped, null_mut());
                if !mapped.is_null() {
                    unsafe { self.session.call(UNMAP_INPUT, mapped) };
                }
                draw(&self.inputs[n].texture)?;
                self.inputs[n].mapped = self.session.map(self.inputs[n].registered)?;
                self.last = Some(n);
                n
            }
        };
        unsafe {
            let mut picture: Picture = zeroed();
            (picture.version, picture.size, picture.pitch) = (version(7) | EXTENDED, self.size, self.size[0]);
            (picture.index, picture.time, picture.duration) = (self.count, pts as u64, self.frame_time as u64);
            (picture.input, picture.output) = (self.inputs[n].mapped, output.bitstream);
            picture.event = output.event.0;
            (picture.format, picture.structure) = (NV12, WHOLE_FRAME);
            check(self.session.call(ENCODE_PICTURE, &mut picture), ENCODE_PICTURE)?;
        }
        self.count += 1;
        self.free.pop();
        self.busy.push_back((n, output));
        Ok(true)
    }
}

impl Drop for Live {
    fn drop(&mut self) {
        unsafe {
            // The encoder may still work on these. A broken driver may never answer.
            for (_, output) in self.busy.drain(..) {
                WaitForSingleObject(output.event, 500);
                self.free.push(output);
            }
            for i in &self.inputs {
                if !i.mapped.is_null() {
                    self.session.call(UNMAP_INPUT, i.mapped);
                }
                self.session.call(UNREGISTER_RESOURCE, i.registered);
            }
            for output in &self.free {
                self.session.call(DESTROY_BITSTREAM, output.bitstream);
                self.session.event(UNREGISTER_EVENT, output.event);
                let _ = CloseHandle(output.event);
            }
        }
    }
}
