//! Clips as MP4 files: written while the fight still runs, and cut later without encoding anything again.
//!
//! What a player needs first (the index) goes to the front of the file, into room that was left for it, so a finished clip
//! was written to the disk once. Next to it lies what the app knows about the clip, with a small picture, in a box that
//! other players step over. So a clip that is moved, renamed or put back from a backup still knows what it is.

use std::io::{self, Read, Seek, SeekFrom, Write};

/// 100 ns, Windows' unit for the times of pictures and sound.
pub const SECOND: i64 = 10_000_000;
/// Pictures are timed in this. It divides evenly into every usual frame rate.
const VIDEO_SCALE: u32 = 90_000;
/// Samples in one AAC frame.
pub const AAC_FRAME: i64 = 1024;
/// Room for what the app knows, which grows when Riot's details or a name are added.
const NOTE_ROOM: usize = 8 * 1024;
const NOTE: [u8; 16] = *b"awesome-val-clip";

/// Where a clip is written to.
pub trait Out: Write + Seek {
    /// Cuts off what is behind the clip's end.
    fn shorten(&mut self, to: u64) -> io::Result<()>;
}

impl Out for std::fs::File {
    fn shorten(&mut self, to: u64) -> io::Result<()> {
        self.set_len(to)
    }
}

impl Out for io::BufWriter<std::fs::File> {
    fn shorten(&mut self, to: u64) -> io::Result<()> {
        self.flush()?;
        self.get_ref().set_len(to)
    }
}

impl Out for io::Cursor<Vec<u8>> {
    fn shorten(&mut self, to: u64) -> io::Result<()> {
        self.get_mut().truncate(to as usize);
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VideoFormat {
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    /// The encoder's parameter sets, as it sends them (with start codes).
    pub header: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SoundFormat {
    pub name: &'static str,
    pub rate: u32,
    pub channels: u16,
    /// Bits a second.
    pub bitrate: u32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Sample {
    at: u64,
    size: u32,
    /// Where it starts in the clip, in the track's own unit.
    time: i64,
    key: bool,
}

#[derive(Clone, Debug, Default)]
struct Track {
    samples: Vec<Sample>,
    end: i64,
}

/// The pieces between start codes.
pub fn units(data: &[u8]) -> impl Iterator<Item = &[u8]> {
    let mut starts = Vec::new();
    let mut i = 0;
    while i + 3 <= data.len() {
        // Most bytes rule out three places at once.
        match data[i + 2] {
            0 => i += 1,
            1 if data[i] == 0 && data[i + 1] == 0 => {
                starts.push(i);
                i += 3;
            }
            _ => i += 3,
        }
    }
    let ends: Vec<usize> = starts.iter().skip(1).copied().chain([data.len()]).collect();
    starts.into_iter().zip(ends).map(move |(a, b)| {
        let u = &data[a + 3..b];
        // The next start code may be the longer one, and padding may follow.
        &u[..u.iter().rposition(|x| *x != 0).map_or(0, |p| p + 1)]
    })
}

/// The parameter sets of a picture that can be started from, with start codes.
pub fn header_of(data: &[u8]) -> Vec<u8> {
    units(data).filter(|u| u.first().is_some_and(|b| matches!(b & 31, 7 | 8))).flat_map(|u| [0, 0, 0, 1].into_iter().chain(u.iter().copied())).collect()
}

fn boxed(name: &[u8; 4], parts: &[&[u8]]) -> Vec<u8> {
    let size = 8 + parts.iter().map(|p| p.len()).sum::<usize>();
    let mut b = Vec::with_capacity(size);
    b.extend((size as u32).to_be_bytes());
    b.extend(name);
    parts.iter().for_each(|p| b.extend(*p));
    b
}

/// Big-endian numbers after one another.
macro_rules! bytes {
    ($($x:expr),* $(,)?) => {{ let mut v: Vec<u8> = Vec::new(); $(v.extend($x.to_be_bytes());)* v }};
}

const MATRIX: [u32; 9] = [0x10000, 0, 0, 0, 0x10000, 0, 0, 0, 0x4000_0000];

fn matrix() -> Vec<u8> {
    MATRIX.iter().flat_map(|m| m.to_be_bytes()).collect()
}

/// Equal neighbours as (how many, value).
fn runs(values: impl Iterator<Item = u32>) -> Vec<u8> {
    let mut all: Vec<(u32, u32)> = Vec::new();
    for v in values {
        match all.last_mut() {
            Some(l) if l.1 == v => l.0 += 1,
            _ => all.push((1, v)),
        }
    }
    let mut b = bytes!(0u32, all.len() as u32);
    all.iter().for_each(|(n, v)| b.extend(bytes!(*n, *v)));
    b
}

fn avc_config(header: &[u8]) -> Option<Vec<u8>> {
    let of = |kind: u8| -> Vec<&[u8]> { units(header).filter(|u| u.first().is_some_and(|b| b & 31 == kind)).collect() };
    let (sps, pps) = (of(7), of(8));
    let first = sps.first().filter(|s| s.len() > 3)?;
    let mut b = vec![1, first[1], first[2], first[3], 0xff, 0xe0 | sps.len() as u8];
    for s in &sps {
        b.extend(bytes!(s.len() as u16));
        b.extend(*s);
    }
    b.push(pps.len() as u8);
    for p in &pps {
        b.extend(bytes!(p.len() as u16));
        b.extend(*p);
    }
    if matches!(first[1], 100 | 110 | 122 | 144) {
        // 4:2:0 with 8 bits, which is all this recorder makes.
        b.extend([0xfd, 0xf8, 0xf8, 0]);
    }
    Some(b)
}

/// What an AAC decoder has to know: AAC-LC, the rate and the channels.
fn aac_config(f: &SoundFormat) -> [u8; 2] {
    const RATES: [u32; 12] = [96_000, 88_200, 64_000, 48_000, 44_100, 32_000, 24_000, 22_050, 16_000, 12_000, 11_025, 8000];
    let rate = RATES.iter().position(|r| *r == f.rate).unwrap_or(3) as u16;
    (2u16 << 11 | rate << 7 | f.channels << 3).to_be_bytes()
}

fn video_entry(f: &VideoFormat) -> Option<Vec<u8>> {
    let mut e = vec![0; 6];
    e.extend(bytes!(1u16, 0u16, 0u16, 0u32, 0u32, 0u32, f.width as u16, f.height as u16, 0x48_0000u32, 0x48_0000u32, 0u32, 1u16));
    e.extend([0; 32]);
    e.extend(bytes!(24u16, -1i16));
    // BT.709 in the usual limited range, said aloud: players guess otherwise, and washed-out colours are the result.
    let colour = boxed(b"colr", &[b"nclx", &bytes!(1u16, 1u16, 1u16), &[0]]);
    let square = boxed(b"pasp", &[&bytes!(1u32, 1u32)]);
    Some(boxed(b"avc1", &[&e, &boxed(b"avcC", &[&avc_config(&f.header)?]), &colour, &square]))
}

fn sound_entry(f: &SoundFormat) -> Vec<u8> {
    let config = aac_config(f);
    let tag = |t: u8, parts: &[&[u8]]| -> Vec<u8> {
        let n = parts.iter().map(|p| p.len()).sum::<usize>();
        [t, n as u8].into_iter().chain(parts.iter().flat_map(|p| p.iter().copied())).collect()
    };
    let decoder = tag(4, &[&[0x40, 0x15, 0, 0, 0], &bytes!(f.bitrate, f.bitrate), &tag(5, &[&config])]);
    let es = boxed(b"esds", &[&[0; 4], &tag(3, &[&[0, 0, 0], &decoder, &tag(6, &[&[2]])])]);
    let mut e = vec![0; 6];
    e.extend(bytes!(1u16, 0u32, 0u32, f.channels, 16u16, 0u32, f.rate << 16));
    boxed(b"mp4a", &[&e, &es])
}

/// What the index says about a track before its samples. The first track is the picture.
#[derive(Clone, Debug)]
struct Stream {
    scale: u32,
    entry: Vec<u8>,
    name: String,
    size: (u32, u32),
}

/// Samples that lie next to each other in the file are one chunk, which keeps the index small.
fn chunks(samples: &[Sample]) -> Vec<(u64, u32)> {
    let mut all: Vec<(u64, u32)> = Vec::new();
    let mut end = None;
    for s in samples {
        match all.last_mut() {
            Some(c) if end == Some(s.at) => c.1 += 1,
            _ => all.push((s.at, 1)),
        }
        end = Some(s.at + u64::from(s.size));
    }
    all
}

fn trak(t: &Track, a: &Stream, id: u32) -> Vec<u8> {
    let length = t.end;
    let in_ms = (length * 1000 / i64::from(a.scale)) as u32;
    let is_video = id == 1;
    // Only the first sound track plays by itself. The others are for editors.
    let on = if id <= 2 { 3u32 } else { 2 };
    let volume = if is_video { 0u16 } else { 0x100 };
    let group = if is_video { 0u16 } else { 1 };
    let tkhd = boxed(b"tkhd", &[&bytes!(on, 0u32, 0u32, id, 0u32, in_ms, 0u64, 0u16, group, volume, 0u16), &matrix(), &bytes!(a.size.0 << 16, a.size.1 << 16)]);
    let mdhd = boxed(b"mdhd", &[&bytes!(0u32, 0u32, 0u32, a.scale, length as u32, 0x55c4u16, 0u16)]);
    let hdlr = boxed(b"hdlr", &[&bytes!(0u32, 0u32), if is_video { b"vide" } else { b"soun" }, &[0; 12], a.name.as_bytes(), &[0]]);
    let head = if is_video { boxed(b"vmhd", &[&bytes!(1u32, 0u64)]) } else { boxed(b"smhd", &[&bytes!(0u32, 0u32)]) };
    let dinf = boxed(b"dinf", &[&boxed(b"dref", &[&bytes!(0u32, 1u32), &boxed(b"url ", &[&bytes!(1u32)])])]);

    let s = &t.samples;
    let next = s.iter().skip(1).map(|n| n.time).chain([t.end]);
    let stts = boxed(b"stts", &[&runs(s.iter().zip(next).map(|(a, b)| (b - a.time).max(0) as u32))]);
    let chunks = chunks(s);
    let mut stsc: Vec<(u32, u32)> = Vec::new();
    for (i, c) in chunks.iter().enumerate() {
        if stsc.last().is_none_or(|l| l.1 != c.1) {
            stsc.push((i as u32 + 1, c.1));
        }
    }
    let stsc = boxed(b"stsc", &[&bytes!(0u32, stsc.len() as u32), &stsc.iter().flat_map(|(at, n)| bytes!(*at, *n, 1u32)).collect::<Vec<u8>>()]);
    let stsz = boxed(b"stsz", &[&bytes!(0u32, 0u32, s.len() as u32), &s.iter().flat_map(|s| s.size.to_be_bytes()).collect::<Vec<u8>>()]);
    let co64 = boxed(b"co64", &[&bytes!(0u32, chunks.len() as u32), &chunks.iter().flat_map(|c| c.0.to_be_bytes()).collect::<Vec<u8>>()]);
    let keys: Vec<u32> = s.iter().zip(1..).filter(|(s, _)| s.key).map(|(_, n)| n).collect();
    let stss = if is_video { boxed(b"stss", &[&bytes!(0u32, keys.len() as u32), &keys.iter().flat_map(|k| k.to_be_bytes()).collect::<Vec<u8>>()]) } else { Vec::new() };
    let stsd = boxed(b"stsd", &[&bytes!(0u32, 1u32), &a.entry]);
    let stbl = boxed(b"stbl", &[&stsd, &stts, &stss, &stsc, &stsz, &co64]);
    let minf = boxed(b"minf", &[&head, &dinf, &stbl]);
    boxed(b"trak", &[&tkhd, &boxed(b"mdia", &[&mdhd, &hdlr, &minf])])
}

/// What lies in front of the index: the file's kind, and the app's own box with room to grow.
fn front(note: &[u8], picture: &[u8]) -> io::Result<Vec<u8>> {
    if note.len() > NOTE_ROOM {
        return Err(io::Error::other("too much to remember about a clip"));
    }
    let mut room = vec![b' '; NOTE_ROOM];
    room[..note.len()].copy_from_slice(note);
    let kind = boxed(b"ftyp", &[b"isom", &bytes!(0x200u32), b"isomiso2avc1mp41"]);
    Ok([kind, boxed(b"uuid", &[&NOTE, &room, picture])].concat())
}

/// Writes one clip. Times come in as they were recorded; each part starts where the one before it ended.
pub struct Writer<W> {
    out: W,
    streams: Vec<Stream>,
    tracks: Vec<Track>,
    /// How long the last picture stays, in 100 ns.
    frame: i64,
    /// Where the index goes, and where pictures and sound begin.
    index_at: u64,
    data_at: u64,
    at: u64,
    /// Of the current part: its first picture's time, and where it begins in the clip (100 ns).
    part: Option<(i64, i64)>,
    small: Vec<u8>,
}

/// Where a part begins in the clip, and when it was recorded, in 100 ns.
pub type Part = (i64, i64);

impl<W: Out> Writer<W> {
    /// `longest`: no clip gets longer than this many seconds; it decides the room for the index. `picture`: this many bytes
    /// may be given to `finish`.
    pub fn new(out: W, video: &VideoFormat, sounds: &[SoundFormat], longest: u32, picture: usize) -> io::Result<Self> {
        let entry = video_entry(video).ok_or_else(|| io::Error::other("the encoder sent no parameter sets"))?;
        let mut streams = vec![Stream { scale: VIDEO_SCALE, entry, name: "Video".into(), size: (video.width, video.height) }];
        streams.extend(sounds.iter().map(|f| Stream { scale: f.rate, entry: sound_entry(f), name: f.name.into(), size: (0, 0) }));
        Self::of(out, streams, SECOND / i64::from(video.fps.max(1)), longest, picture)
    }

    fn of(mut out: W, streams: Vec<Stream>, frame: i64, longest: u32, picture: usize) -> io::Result<Self> {
        let index_at = (front(&[], &[])?.len() + picture) as u64;
        // 4 bytes a picture for its size and, when every one lasts differently, 8 for that; 4 a sound frame; 12 a chunk.
        let pictures = i64::from(longest) * SECOND / frame.max(1) * 12;
        let sound = streams[1..].iter().map(|s| u64::from(longest) * u64::from(s.scale) / AAC_FRAME as u64 * 4).sum::<u64>();
        let room = 8192 + pictures as u64 + sound + u64::from(longest) * 4 * 24 * streams.len() as u64;
        let data_at = index_at + room;
        out.seek(SeekFrom::Start(data_at + 16))?;
        let tracks = vec![Track::default(); streams.len()];
        Ok(Self { out, streams, tracks, frame, index_at, data_at, at: data_at + 16, part: None, small: Vec::new() })
    }

    /// Everything from now on follows what is there, whatever its times say.
    pub fn cut(&mut self) {
        self.part = None;
    }

    /// Bytes on the disk so far.
    pub fn size(&self) -> u64 {
        self.at
    }

    /// Length so far, in 100 ns.
    pub fn length(&self) -> i64 {
        self.tracks[0].samples.last().map_or(0, |s| s.time * SECOND / i64::from(self.streams[0].scale) + self.frame)
    }

    /// A picture as the encoder sent it. A part starts with one that can be started from; others before that are skipped.
    /// Gives the part that it began.
    pub fn video(&mut self, pts: i64, key: bool, data: &[u8]) -> io::Result<Option<Part>> {
        let mut new = None;
        let (from, at) = match self.part {
            Some(p) => p,
            None if !key => return Ok(None),
            None => {
                let p = (pts, self.length());
                new = Some((p.1, p.0));
                *self.part.insert(p)
            }
        };
        let mut small = std::mem::take(&mut self.small);
        small.clear();
        for u in units(data) {
            // The index holds the parameter sets, and nothing needs the marks between pictures.
            if u.first().is_some_and(|b| !matches!(b & 31, 7..=9 | 12)) {
                small.extend((u.len() as u32).to_be_bytes());
                small.extend(u);
            }
        }
        let time = ((pts - from + at) * i64::from(VIDEO_SCALE) + SECOND / 2) / SECOND;
        let done = if small.is_empty() { Ok(()) } else { self.push(0, time, key, &small) };
        self.small = small;
        done.map(|()| new)
    }

    /// One AAC frame. Frames all last the same, so each part takes the ones that keep sound and picture closest together.
    pub fn sound(&mut self, n: usize, pts: i64, data: &[u8]) -> io::Result<()> {
        let Some((from, at)) = self.part else { return Ok(()) };
        let rate = i64::from(self.streams[1 + n].scale);
        let here = self.tracks[1 + n].samples.len() as i64 * AAC_FRAME;
        let wanted = (pts - from + at) * rate / SECOND;
        if wanted < here - AAC_FRAME / 2 {
            return Ok(());
        }
        self.push(1 + n, here, true, data)
    }

    fn push(&mut self, track: usize, time: i64, key: bool, data: &[u8]) -> io::Result<()> {
        // Two pictures at one time would stop some players.
        let t = &mut self.tracks[track];
        let time = t.samples.last().map_or(time, |l| time.max(l.time + 1));
        self.out.write_all(data)?;
        t.samples.push(Sample { at: self.at, size: data.len() as u32, time, key });
        self.at += data.len() as u64;
        Ok(())
    }

    /// Writes the index, and the clip is complete. `length`: what is after it is left out (100 ns).
    pub fn finish(mut self, length: Option<i64>, note: &[u8], picture: &[u8]) -> io::Result<W> {
        let length = length.unwrap_or(i64::MAX).min(self.length());
        for (n, (t, s)) in self.tracks.iter_mut().zip(&self.streams).enumerate() {
            let end = (i128::from(length) * i128::from(s.scale) / i128::from(SECOND)) as i64;
            t.samples.retain(|s| s.time < end);
            t.end = if n == 0 { end } else { t.samples.len() as i64 * AAC_FRAME };
        }
        if self.tracks[0].samples.is_empty() {
            return Err(io::Error::other("nothing was recorded"));
        }
        let end = self.tracks.iter().flat_map(|t| &t.samples).map(|s| s.at + u64::from(s.size)).max().unwrap_or(self.at);

        let index = self.index();
        let room = self.data_at - self.index_at;
        let fits = index.len() as u64 + 8 <= room;
        let front = front(note, picture)?;
        self.out.seek(SeekFrom::Start(0))?;
        self.out.write_all(&front)?;
        if fits {
            self.out.write_all(&index)?;
        }
        // A box that means nothing, up to where the pictures begin.
        let used = front.len() as u64 + if fits { index.len() as u64 } else { 0 };
        self.out.write_all(&bytes!((self.data_at - used) as u32))?;
        self.out.write_all(b"free")?;
        self.out.seek(SeekFrom::Start(self.data_at))?;
        self.out.write_all(&bytes!(1u32))?;
        self.out.write_all(b"mdat")?;
        self.out.write_all(&(end - self.data_at).to_be_bytes())?;
        self.out.seek(SeekFrom::Start(end))?;
        if !fits {
            self.out.write_all(&index)?;
        }
        self.out.flush()?;
        self.out.shorten(end + if fits { 0 } else { index.len() as u64 })?;
        Ok(self.out)
    }

    fn index(&self) -> Vec<u8> {
        let all = self.tracks.iter().zip(&self.streams).zip(1..).filter(|((t, _), _)| !t.samples.is_empty());
        let traks: Vec<u8> = all.flat_map(|((t, s), id)| trak(t, s, id)).collect();
        let ms = (self.tracks[0].end * 1000 / i64::from(self.streams[0].scale)) as u32;
        let mvhd = boxed(b"mvhd", &[&bytes!(0u32, 0u32, 0u32, 1000u32, ms, 0x10000u32, 0x100u16, 0u16, 0u64), &matrix(), &[0; 24], &bytes!(self.tracks.len() as u32 + 1)]);
        boxed(b"moov", &[&mvhd, &traks])
    }
}

// ---------- reading our own clips ----------

/// The first boxes of a file: name, where its inside begins, where it ends.
fn boxes(f: &mut (impl Read + Seek), from: u64, to: u64) -> io::Result<Vec<([u8; 4], u64, u64)>> {
    let (mut all, mut at) = (Vec::new(), from);
    while at + 8 <= to {
        let mut head = [0; 16];
        f.seek(SeekFrom::Start(at))?;
        f.read_exact(&mut head[..8])?;
        let (mut size, mut inside) = (u64::from(u32::from_be_bytes(head[..4].try_into().unwrap())), 8);
        if size == 1 {
            f.read_exact(&mut head[8..])?;
            (size, inside) = (u64::from_be_bytes(head[8..].try_into().unwrap()), 16);
        } else if size == 0 {
            size = to - at;
        }
        if size < inside || size > to - at {
            return Err(io::Error::other("a broken box"));
        }
        all.push((head[4..8].try_into().unwrap(), at + inside, at + size));
        at += size;
    }
    Ok(all)
}

fn note_box(f: &mut (impl Read + Seek)) -> io::Result<(u64, u64)> {
    let end = f.seek(SeekFrom::End(0))?;
    // It is the second box. Looking further would read a file of somebody else's from end to end.
    let mut head = [0; 4];
    f.seek(SeekFrom::Start(0))?;
    f.read_exact(&mut head)?;
    let at = u64::from(u32::from_be_bytes(head));
    let mut own = [0; 24];
    f.seek(SeekFrom::Start(at))?;
    f.read_exact(&mut own)?;
    let size = u64::from(u32::from_be_bytes(own[..4].try_into().unwrap()));
    if &own[4..8] != b"uuid" || own[8..] != NOTE || size < 24 + NOTE_ROOM as u64 || at + size > end {
        return Err(io::Error::other("not one of our clips"));
    }
    Ok((at + 24, at + size))
}

/// What the app knows about a clip, without its picture: for going through a whole folder.
pub fn read_words(f: &mut (impl Read + Seek)) -> io::Result<Vec<u8>> {
    let (at, _) = note_box(f)?;
    let mut all = vec![0; NOTE_ROOM];
    f.seek(SeekFrom::Start(at))?;
    f.read_exact(&mut all)?;
    all.truncate(all.iter().rposition(|b| *b != b' ').map_or(0, |p| p + 1));
    Ok(all)
}

/// What the app knows about a clip, and its picture.
pub fn read_note(f: &mut (impl Read + Seek)) -> io::Result<(Vec<u8>, Vec<u8>)> {
    let (at, end) = note_box(f)?;
    let mut all = vec![0; (end - at).min(4 << 20) as usize];
    f.seek(SeekFrom::Start(at))?;
    f.read_exact(&mut all)?;
    let picture = all.split_off(NOTE_ROOM);
    let used = all.iter().rposition(|b| *b != b' ').map_or(0, |p| p + 1);
    all.truncate(used);
    Ok((all, picture))
}

/// Changes what is known, in place: nothing else of the file is touched.
pub fn write_note(f: &mut (impl Read + Write + Seek), note: &[u8]) -> io::Result<()> {
    let (at, _) = note_box(f)?;
    if note.len() > NOTE_ROOM {
        return Err(io::Error::other("too much to remember about a clip"));
    }
    let mut room = vec![b' '; NOTE_ROOM];
    room[..note.len()].copy_from_slice(note);
    f.seek(SeekFrom::Start(at))?;
    f.write_all(&room)?;
    f.flush()
}

fn number(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_be_bytes(b.get(at..at + 4)?.try_into().ok()?))
}

/// The numbers of a table, from byte 8 on, when it holds as many as it says.
fn table(b: &[u8], each: usize) -> Option<impl Iterator<Item = &[u8]>> {
    let n = number(b, 4)? as usize;
    Some(b.get(8..8 + n.checked_mul(each)?)?.chunks_exact(each))
}

fn read_trak(f: &mut (impl Read + Seek), from: u64, to: u64) -> io::Result<Option<(bool, Stream, Track)>> {
    let mut parts: std::collections::HashMap<[u8; 4], Vec<u8>> = Default::default();
    let mut look = vec![(from, to)];
    while let Some((from, to)) = look.pop() {
        for (name, a, b) in boxes(f, from, to)? {
            match &name {
                b"mdia" | b"minf" | b"stbl" => look.push((a, b)),
                b"tkhd" | b"mdhd" | b"hdlr" | b"stsd" | b"stts" | b"stss" | b"stsc" | b"stsz" | b"co64" if b - a < 64 << 20 => {
                    let mut v = vec![0; (b - a) as usize];
                    f.seek(SeekFrom::Start(a))?;
                    f.read_exact(&mut v)?;
                    parts.insert(name, v);
                }
                _ => {}
            }
        }
    }
    Ok(track_of(&parts))
}

/// Only what `Writer` writes: no other program's files are read here.
fn track_of(parts: &std::collections::HashMap<[u8; 4], Vec<u8>>) -> Option<(bool, Stream, Track)> {
    let of = |n: &[u8; 4]| parts.get(n).map(Vec::as_slice);
    let (tkhd, hdlr) = (of(b"tkhd")?, of(b"hdlr")?);
    let is_video = hdlr.get(8..12)? == b"vide";
    let name = String::from_utf8_lossy(hdlr.get(24..)?).trim_end_matches('\0').to_owned();
    let size = (number(tkhd, 76)? >> 16, number(tkhd, 80)? >> 16);
    let stream = Stream { scale: number(of(b"mdhd")?, 12)?, entry: of(b"stsd")?.get(8..)?.to_vec(), name, size };
    let times = table(of(b"stts")?, 8)?.flat_map(|r| std::iter::repeat_n(number(r, 4).unwrap_or(0), number(r, 0).unwrap_or(0).min(1 << 24) as usize));
    let keys: std::collections::HashSet<u32> = of(b"stss").and_then(|b| Some(table(b, 4)?.filter_map(|r| number(r, 0)).collect())).unwrap_or_default();
    let stsz = of(b"stsz")?;
    let sizes: Vec<u32> = stsz.get(12..)?.as_chunks::<4>().0.iter().map(|c| u32::from_be_bytes(*c)).collect();
    let chunks: Vec<u64> = table(of(b"co64")?, 8)?.map(|c| u64::from_be_bytes(c.try_into().unwrap())).collect();
    let groups: Vec<(u32, u32)> = table(of(b"stsc")?, 12)?.filter_map(|r| Some((number(r, 0)?, number(r, 4)?))).collect();
    let (mut samples, mut time, mut times) = (Vec::with_capacity(sizes.len()), 0, times);
    let mut sizes = sizes.into_iter();
    for (i, at) in chunks.iter().enumerate() {
        let n = groups.iter().rev().find(|g| g.0 <= i as u32 + 1)?.1;
        let mut at = *at;
        for size in sizes.by_ref().take(n as usize) {
            samples.push(Sample { at, size, time, key: !is_video || keys.contains(&(samples.len() as u32 + 1)) });
            at += u64::from(size);
            time += i64::from(times.next()?);
        }
    }
    Some((is_video, stream, Track { samples, end: time }))
}

/// Copies a part of one of our clips into `out`, without encoding anything again. It starts with the last picture before
/// `from` that can be started from. Gives where that is, and the new length; all in 100 ns. `note` gets both and says what
/// the new clip knows.
pub fn trim<W: Out>(f: &mut (impl Read + Seek), out: W, from: i64, to: i64, note: impl FnOnce(i64, i64) -> Vec<u8>) -> io::Result<(W, i64, i64)> {
    let (_, picture) = read_note(f)?;
    let end = f.seek(SeekFrom::End(0))?;
    let moov = boxes(f, 0, end)?.into_iter().find(|b| &b.0 == b"moov").ok_or_else(|| io::Error::other("the clip has no index"))?;
    let mut all = Vec::new();
    for (name, a, b) in boxes(f, moov.1, moov.2)? {
        if &name == b"trak" {
            all.extend(read_trak(f, a, b)?);
        }
    }
    // The picture first. Sound tracks stay in their order.
    all.sort_by_key(|t| !t.0);
    let (video, scale) = match all.first() {
        Some((true, s, t)) if !t.samples.is_empty() && s.scale > 0 => (t, i64::from(s.scale)),
        _ => return Err(io::Error::other("the clip has no pictures")),
    };
    let in_track = |t: i64, scale: i64| (i128::from(t) * i128::from(scale) / i128::from(SECOND)) as i64;
    let first = video.samples.iter().rev().find(|s| s.key && s.time <= in_track(from, scale)).unwrap_or(&video.samples[0]).time;
    let start = first * SECOND / scale;
    let to = to.min(video.end * SECOND / scale).max(start + 1);
    let each = video.end * SECOND / scale / video.samples.len() as i64;
    let mut w = Writer::of(out, all.iter().map(|t| t.1.clone()).collect(), each.max(1), ((to - start) / SECOND) as u32 + 2, picture.len())?;

    // In the order they lie in the file, so the disk reads it once from front to back.
    let mut order: Vec<(usize, Sample)> = Vec::new();
    for (n, (_, s, t)) in all.iter().enumerate() {
        let (a, b) = (in_track(start, s.scale.into()) - if n == 0 { 0 } else { AAC_FRAME / 2 }, in_track(to, s.scale.into()));
        order.extend(t.samples.iter().filter(|s| s.time >= a && s.time < b).map(|s| (n, *s)));
    }
    order.sort_by_key(|o| o.1.at);
    let mut data = Vec::new();
    for (n, s) in order {
        data.resize(s.size as usize, 0);
        f.seek(SeekFrom::Start(s.at))?;
        f.read_exact(&mut data)?;
        let time = if n == 0 { s.time - first } else { w.tracks[n].samples.len() as i64 * AAC_FRAME };
        w.push(n, time, s.key, &data)?;
    }
    let length = to - start;
    let note = note(start, length);
    Ok((w.finish(Some(length), &note, &picture)?, start, length))
}
