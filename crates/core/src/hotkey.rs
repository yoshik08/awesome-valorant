//! One key that works while the game is in front, asked for from Windows itself (`RegisterHotKey`): no hook that sees every
//! key you press. It exists only while a match is being recorded.

use std::sync::Arc;
use std::sync::mpsc::channel;
use std::thread::JoinHandle;
use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::Media::Audio::{PlaySoundW, SND_ASYNC, SND_MEMORY, SND_NODEFAULT};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Input::KeyboardAndMouse::{MOD_NOREPEAT, RegisterHotKey, UnregisterHotKey};
use windows::Win32::UI::WindowsAndMessaging::{GetMessageW, MSG, PostThreadMessageW, WM_HOTKEY, WM_QUIT};
use windows::core::PCWSTR;

pub struct HotKey {
    thread: u32,
    join: Option<JoinHandle<()>>,
}

impl HotKey {
    /// `None`: another program has this key.
    pub fn new(key: u32, pressed: Arc<dyn Fn() + Send + Sync>) -> Option<Self> {
        let (say, answer) = channel();
        let run = move || unsafe {
            let got = RegisterHotKey(None, 1, MOD_NOREPEAT, key).is_ok();
            _ = say.send(got.then(|| GetCurrentThreadId()));
            if !got {
                return;
            }
            let mut m = MSG::default();
            while GetMessageW(&mut m, None, 0, 0).as_bool() {
                if m.message == WM_HOTKEY {
                    pressed();
                }
            }
            _ = UnregisterHotKey(None, 1);
        };
        let join = std::thread::Builder::new().name("clips: key".into()).stack_size(256 * 1024).spawn(run).ok()?;
        let thread = answer.recv().ok()??;
        Some(Self { thread, join: Some(join) })
    }
}

impl Drop for HotKey {
    fn drop(&mut self) {
        unsafe { _ = PostThreadMessageW(self.thread, WM_QUIT, WPARAM(0), LPARAM(0)) };
        if let Some(j) = self.join.take() {
            _ = j.join();
        }
    }
}

/// Two short, quiet notes, as a WAV: "got it", without a window over the game. Clips hold only the game's sound, so it isn't
/// in them.
fn chirp() -> Vec<u8> {
    const RATE: u32 = 24_000;
    let note = |hz: f32, ms: u32| {
        let n = RATE * ms / 1000;
        (0..n).map(move |i| {
            let (t, fade) = (i as f32 / RATE as f32, 1.0 - i as f32 / n as f32);
            ((t * hz * std::f32::consts::TAU).sin() * fade * fade * 3600.0) as i16
        })
    };
    let samples: Vec<u8> = note(880.0, 60).chain(note(1320.0, 130)).flat_map(i16::to_le_bytes).collect();
    let mut w = Vec::with_capacity(44 + samples.len());
    w.extend(b"RIFF");
    w.extend((36 + samples.len() as u32).to_le_bytes());
    w.extend(b"WAVEfmt ");
    for v in [16u32, 1 | 1 << 16, RATE, RATE * 2, 2 | 16 << 16] {
        w.extend(v.to_le_bytes());
    }
    w.extend(b"data");
    w.extend((samples.len() as u32).to_le_bytes());
    w.extend(samples);
    w
}

pub fn play_chirp() {
    static SOUND: std::sync::LazyLock<Vec<u8>> = std::sync::LazyLock::new(chirp);
    // SAFETY: the bytes live as long as the program, as SND_ASYNC needs.
    unsafe { _ = PlaySoundW(PCWSTR(SOUND.as_ptr().cast()), None, SND_MEMORY | SND_ASYNC | SND_NODEFAULT) };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_chirp_is_a_whole_wav() {
        let w = chirp();
        assert_eq!((&w[..4], &w[8..16], &w[36..40]), (&b"RIFF"[..], &b"WAVEfmt "[..], &b"data"[..]));
        assert_eq!(u32::from_le_bytes(w[4..8].try_into().unwrap()) as usize, w.len() - 8);
        assert_eq!(u32::from_le_bytes(w[40..44].try_into().unwrap()) as usize, w.len() - 44);
        // 24 kHz, 16 bits, one channel: bytes a second and bytes a sample.
        assert_eq!((u32::from_le_bytes(w[24..28].try_into().unwrap()), u32::from_le_bytes(w[28..32].try_into().unwrap()), w[32], w[34]), (24_000, 48_000, 2, 16));
    }
}
