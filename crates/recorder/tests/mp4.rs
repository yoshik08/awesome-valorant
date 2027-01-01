//! A whole clip from a real H.264 and AAC stream (drawn and played by ffmpeg: colour bars and a tone).

use std::io::Cursor;
use sv_recorder::mp4::*;

const VIDEO: &[u8] = include_bytes!("data/tiny.h264");
const SOUND: &[u8] = include_bytes!("data/tiny.aac");
/// A PC that has been on for a day.
const START: i64 = 86_400 * SECOND;

/// (can be started from, data) for each picture.
fn pictures() -> Vec<(bool, Vec<u8>)> {
    let (mut all, mut now): (Vec<(bool, Vec<u8>)>, Vec<u8>) = Default::default();
    for u in units(VIDEO) {
        now.extend([0, 0, 0, 1]);
        now.extend(u);
        if matches!(u[0] & 31, 1 | 5) {
            all.push((u[0] & 31 == 5, std::mem::take(&mut now)));
        }
    }
    all
}

fn frames() -> Vec<&'static [u8]> {
    let (mut all, mut at) = (Vec::new(), 0);
    while at + 7 < SOUND.len() {
        let size = (usize::from(SOUND[at + 3] & 3) << 11) | (usize::from(SOUND[at + 4]) << 3) | usize::from(SOUND[at + 5] >> 5);
        all.push(&SOUND[at + 7..at + size]);
        at += size;
    }
    all
}

fn formats(tracks: usize) -> (VideoFormat, Vec<SoundFormat>) {
    let header = header_of(&pictures()[0].1);
    let sound = |name| SoundFormat { name, rate: 48_000, channels: 2, bitrate: 48_000 };
    (VideoFormat { width: 192, height: 108, fps: 30, header }, [sound("Game and microphone"), sound("Game"), sound("Microphone")][..tracks].to_vec())
}

/// Writes the pictures of `parts` (in seconds) as one clip.
fn clip(tracks: usize, parts: &[(f64, f64)], length: Option<i64>, longest: u32) -> Vec<u8> {
    let (v, s) = formats(tracks);
    let mut w = Writer::new(Cursor::new(Vec::new()), &v, &s, longest, 5).unwrap();
    for (from, to) in parts {
        w.cut();
        let (from, to) = (START + (from * SECOND as f64) as i64, START + (to * SECOND as f64) as i64);
        // Both arrive in turn, as they would from the encoders.
        let mut all: Vec<(i64, Option<usize>, bool, Vec<u8>)> = pictures().into_iter().enumerate().map(|(i, (k, d))| (START + i as i64 * SECOND / 30, None, k, d)).collect();
        for n in 0..tracks {
            all.extend(frames().into_iter().enumerate().map(|(i, d)| (START + i as i64 * AAC_FRAME * SECOND / 48_000, Some(n), true, d.to_vec())));
        }
        all.sort_by_key(|a| a.0);
        for (pts, track, key, data) in all.into_iter().filter(|a| a.0 >= from && a.0 < to) {
            match track {
                None => _ = w.video(pts, key, &data).unwrap(),
                Some(n) => w.sound(n, pts, &data).unwrap(),
            }
        }
    }
    w.finish(length, br#"{"a":1}"#, b"photo").unwrap().into_inner()
}

fn save(name: &str, data: &[u8]) {
    // For looking at the files with other programs: MP4_OUT=<folder>.
    if let Some(d) = std::env::var_os("MP4_OUT") {
        std::fs::write(std::path::Path::new(&d).join(name), data).unwrap();
    }
}

#[test]
fn a_clip_is_whole_and_knows_what_it_is() {
    for (tracks, parts, name) in [(1, vec![(0.0, 4.0)], "one.mp4"), (3, vec![(0.0, 1.5), (3.0, 4.0)], "parts.mp4"), (0, vec![(1.0, 2.0)], "silent.mp4")] {
        let data = clip(tracks, &parts, None, 60);
        save(name, &data);
        assert!(data.windows(4).position(|w| w == b"moov").unwrap() < 9000, "the index is in front");
        let mut f = Cursor::new(data);
        assert_eq!(read_note(&mut f).unwrap(), (br#"{"a":1}"#.to_vec(), b"photo".to_vec()));
        write_note(&mut f, br#"{"a":1,"b":"longer"}"#).unwrap();
        assert_eq!(read_note(&mut f).unwrap(), (br#"{"a":1,"b":"longer"}"#.to_vec(), b"photo".to_vec()));
        assert_eq!(read_words(&mut f).unwrap(), br#"{"a":1,"b":"longer"}"#);
        assert!(write_note(&mut f, &[b'x'; 9000]).is_err());
    }
}

#[test]
fn a_part_starts_with_a_picture_that_can_be_started_from() {
    let (v, _) = formats(0);
    let mut w = Writer::new(Cursor::new(Vec::new()), &v, &[], 10, 0).unwrap();
    let p = pictures();
    let at = |i: usize| START + i as i64 * SECOND / 30;
    assert_eq!(w.video(at(29), p[29].0, &p[29].1).unwrap(), None);
    assert_eq!(w.length(), 0);
    assert_eq!(w.video(at(30), p[30].0, &p[30].1).unwrap(), Some((0, at(30))));
    assert_eq!(w.video(at(31), p[31].0, &p[31].1).unwrap(), None);
    w.cut();
    let (begins, recorded) = w.video(at(60), p[60].0, &p[60].1).unwrap().expect("a new part");
    assert!((begins - SECOND / 15).abs() < SECOND / 10_000 && recorded == at(60), "{begins}");
    assert!(Writer::new(Cursor::new(Vec::new()), &v, &[], 10, 0).unwrap().finish(None, b"", b"").is_err(), "nothing recorded");
}

#[test]
fn trimming_copies_pictures_and_sound() {
    let data = clip(3, &[(0.0, 4.0)], None, 60);
    let mut f = Cursor::new(data);
    let (out, start, length) = trim(&mut f, Cursor::new(Vec::new()), SECOND * 5 / 2, SECOND * 7 / 2, |at, length| format!("{at} {length}").into_bytes()).unwrap();
    assert_eq!((start, length), (2 * SECOND, SECOND * 3 / 2));
    save("trimmed.mp4", out.get_ref());
    let mut out = Cursor::new(out.into_inner());
    assert_eq!(read_note(&mut out).unwrap(), (format!("{} {}", 2 * SECOND, SECOND * 3 / 2).into_bytes(), b"photo".to_vec()));
    // A trimmed clip can be trimmed again, and a wish outside of it gives what there is.
    let (again, start, length) = trim(&mut out, Cursor::new(Vec::new()), SECOND, 99 * SECOND, |_, _| Vec::new()).unwrap();
    assert!(start == SECOND && (length - SECOND / 2).abs() < SECOND / 1000, "{start} {length}");
    save("again.mp4", again.get_ref());
}

#[test]
fn what_comes_after_the_end_is_left_out() {
    let data = clip(1, &[(0.0, 4.0)], Some(SECOND * 5 / 2), 60);
    assert!(data.len() < clip(1, &[(0.0, 4.0)], None, 60).len());
    save("short.mp4", &data);
}

#[test]
fn an_index_that_grew_too_large_goes_to_the_end() {
    // Room for a clip of no length at all, and so many parts that every one needs its own entries.
    let parts: Vec<(f64, f64)> = (0..200).map(|i| (f64::from(i % 3), f64::from(i % 3) + 0.2)).collect();
    let data = clip(1, &parts, None, 0);
    save("late.mp4", &data);
    let (_, start, length) = trim(&mut Cursor::new(data), Cursor::new(Vec::new()), 0, i64::MAX, |_, _| Vec::new()).unwrap();
    assert_eq!(start, 0);
    assert!((length - 40 * SECOND).abs() < SECOND, "{length}");
}

#[test]
fn files_of_others_are_left_alone() {
    for data in [&b""[..], b"\0\0\0\x18ftypisom", &[0; 4000], VIDEO, &[0xff; 4000]] {
        let mut f = Cursor::new(data.to_vec());
        assert!(read_note(&mut f).is_err());
        assert!(write_note(&mut f, b"x").is_err());
        assert!(trim(&mut f, Cursor::new(Vec::new()), 0, SECOND, |_, _| Vec::new()).is_err());
        assert_eq!(f.into_inner(), data);
    }
    // Ours, but cut off in the middle.
    let data = clip(1, &[(0.0, 4.0)], None, 60);
    for cut in [30, 9000, 20_000, data.len() / 2, data.len() - 10] {
        _ = trim(&mut Cursor::new(data[..cut].to_vec()), Cursor::new(Vec::new()), 0, SECOND, |_, _| Vec::new());
    }
}
