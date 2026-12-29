//! Valorant's own replay files (`shared/vrf.ts`). Riot's anti-cheat scrambles the player data in them, and that part is
//! never decoded. What is read is the plain part: the header and Riot's events (round starts, deaths, ults, the spike),
//! each with its exact time. Lined up with match details they say when every ult and explosion was. Pure.

use crate::replay::ReplayRound;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct VrfEvent {
    /// roundStarted, characterDeath, characterUltimateUsed, spikeExploded…
    pub group: String,
    /// Milliseconds since the recording began.
    pub t: i64,
    pub meta: String,
    /// The killer, or who used the ult: a number that means the same player all match.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub a: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub b: Option<u32>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VrfFile {
    pub length_ms: u32,
    /// "release-13.11"
    #[serde(skip_serializing_if = "Option::is_none")]
    pub patch: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub map_path: Option<String>,
    pub events: Vec<VrfEvent>,
}

struct Reader<'a> {
    b: &'a [u8],
    o: usize,
}

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let s = self.b.get(self.o..self.o.checked_add(n)?)?;
        self.o += n;
        Some(s)
    }
    fn skip(&mut self, n: i64) -> Option<()> {
        self.take(usize::try_from(n).ok()?).map(|_| ())
    }
    fn u32(&mut self) -> Option<u32> {
        Some(u32::from_le_bytes(self.take(4)?.try_into().ok()?))
    }
    fn i32(&mut self) -> Option<i32> {
        self.u32().map(|v| v as i32)
    }
    /// Unreal's string: a length and a closing zero; a negative length is UTF-16.
    fn text(&mut self) -> Option<String> {
        match i64::from(self.i32()?) {
            0 => Some(String::new()),
            n @ ..0 => {
                let b = self.take(usize::try_from(-n * 2).ok()?)?;
                let units: Vec<u16> = b[..b.len() - 2].as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
                Some(String::from_utf16_lossy(&units))
            }
            n => {
                let b = self.take(n as usize)?;
                Some(b[..b.len() - 1].iter().map(|c| *c as char).collect())
            }
        }
    }
}

/// The run of `ok` characters after the first `lead`, with it.
fn find(text: &str, lead: &str, ok: impl Fn(char) -> bool) -> Option<String> {
    let at = text.find(lead)?;
    let rest = &text[at + lead.len()..];
    let end = rest.find(|c| !ok(c)).unwrap_or(rest.len());
    (end > 0).then(|| format!("{lead}{}", rest[..end].trim_end_matches('.')))
}

/// The part before the chunks. `None`: not a replay this reader understands.
fn head(r: &mut Reader<'_>) -> Option<VrfFile> {
    // Riot's own mark, or Unreal's.
    if !matches!(r.u32()?, 0x43f4_efdd | 0x1ca2_e27f) {
        return None;
    }
    let version = r.u32()?;
    if version >= 7 {
        let n = i64::from(r.i32()?);
        r.skip(n * 20)?;
    }
    let out = VrfFile { length_ms: r.u32()?, ..Default::default() };
    r.skip(8)?;
    r.text()?;
    r.u32()?;
    if version >= 3 {
        r.skip(8)?;
    }
    if version >= 2 {
        r.u32()?;
    }
    if version >= 6 {
        // Encrypted has never been seen here: not guessed at.
        if r.u32()? != 0 {
            return None;
        }
        let n = i64::from(r.i32()?);
        r.skip(n)?;
    }
    Some(out)
}

/// Where the chunks begin, from a file's first bytes. Each is its kind, its size (both 32-bit) and its content; only
/// kinds 0 and 3 are read, the rest is the game's network stream.
pub fn chunks_at(start: &[u8]) -> Option<usize> {
    let mut r = Reader { b: start, o: 0 };
    head(&mut r).map(|_| r.o)
}

pub fn parse(bytes: &[u8]) -> Option<VrfFile> {
    let mut r = Reader { b: bytes, o: 0 };
    let mut out = head(&mut r)?;
    while bytes.len() - r.o >= 8 {
        let (kind, size) = (r.u32()?, r.i32()?);
        let start = r.o;
        let Some(end) = usize::try_from(size).ok().and_then(|s| start.checked_add(s)).filter(|e| *e <= bytes.len()) else { break };
        if kind == 0 {
            let head: String = bytes[start..end.min(start + 4096)].iter().map(|c| *c as char).collect();
            out.patch = find(&head, "release-", |c| c.is_ascii_digit() || c == '.').filter(|p| p.contains('.'));
            out.map_path = find(&head, "/Game/Maps/", |c| c.is_ascii_alphanumeric() || c == '_');
        } else if kind == 3 {
            r.text()?;
            let (group, meta) = (r.text()?, r.text()?);
            let t = i64::from(r.u32()?);
            r.u32()?;
            let len = i64::from(r.i32()?).max(0) as usize;
            let body = &bytes[r.o.min(end)..end.min(r.o.saturating_add(len))];
            let id = |at: usize| Some(u32::from_le_bytes(body.get(at..at + 4)?.try_into().ok()?));
            let (a, b) = match group.as_str() {
                "characterDeath" if body.len() >= 12 => (id(4), id(8)),
                "characterUltimateUsed" => (id(4), None),
                _ => (None, None),
            };
            out.events.push(VrfEvent { group, t, meta, a, b });
        }
        r.o = end;
    }
    out.events.sort_by_key(|e| e.t);
    Some(out)
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Ult {
    pub round: i64,
    pub t: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub player: Option<String>,
    /// Used before the round's clock began; `t` is 0 then.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub buy: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Timeline {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub patch: Option<String>,
    /// Rounds whose deaths are Riot's kills one for one. Only those get events.
    pub aligned: Vec<i64>,
    pub rounds_in_file: usize,
    pub ults: Vec<Ult>,
    pub explosions: Vec<Ult>,
}

/// The two sources may disagree by a few milliseconds; by more than this the round isn't trusted.
const SLACK: i64 = 250;

/// Lines the file up with match details. In each round the k-th death here is the k-th kill there (the same number of
/// them, one constant offset: the buy phase). That turns file time into round time and says whose number is whose.
pub fn align(f: &VrfFile, rounds: &[ReplayRound]) -> Timeline {
    let starts: Vec<(i64, i64)> = f.events.iter().filter(|e| e.group == "roundStarted").filter_map(|e| Some((if e.meta.trim().is_empty() { 0 } else { e.meta.trim().parse().ok()? }, e.t))).collect();
    let window = |n: i64| {
        let i = starts.iter().position(|s| s.0 == n)?;
        let start = starts[i].1;
        Some((start, starts[i + 1..].iter().find(|s| s.1 > start).map_or(i64::MAX, |s| s.1)))
    };
    let vote = |id: Option<u32>, who: Option<&str>, all: &mut HashMap<u32, Vec<(String, usize)>>| {
        if let (Some(id), Some(who)) = (id.filter(|i| *i != 0), who) {
            let l = all.entry(id).or_default();
            match l.iter_mut().find(|v| v.0 == who) {
                Some(v) => v.1 += 1,
                None => l.push((who.to_owned(), 1)),
            }
        }
    };
    let mut all: HashMap<u32, Vec<(String, usize)>> = HashMap::new();
    let mut known: Vec<(i64, i64, i64, i64)> = Vec::new();
    for r in rounds {
        let Some((start, end)) = window(r.n) else { continue };
        let deaths: Vec<&VrfEvent> = f.events.iter().filter(|e| e.group == "characterDeath" && e.t >= start && e.t < end).collect();
        let mut kills: Vec<_> = r.kills.iter().collect();
        kills.sort_by_key(|k| k.t);
        if kills.is_empty() || deaths.len() != kills.len() {
            continue;
        }
        let diffs: Vec<i64> = deaths.iter().zip(&kills).map(|(d, k)| d.t - start - k.t).collect();
        let mut sorted = diffs.clone();
        sorted.sort_unstable();
        let offset = sorted[sorted.len() / 2];
        if diffs.iter().any(|d| (d - offset).abs() > SLACK) {
            continue;
        }
        known.push((r.n, start, end, offset));
        for (d, k) in deaths.iter().zip(&kills) {
            vote(d.a, k.killer.as_deref(), &mut all);
            vote(d.b, Some(&k.victim), &mut all);
        }
    }
    let player = |id: u32| {
        let l = all.get(&id)?;
        let most = l.iter().map(|v| v.1).max()?;
        l.iter().find(|v| v.1 == most).map(|v| v.0.clone())
    };
    let placed = |group: &str| -> Vec<Ult> {
        f.events
            .iter()
            .filter(|e| e.group == group)
            .filter_map(|e| {
                let (round, start, _, offset) = *known.iter().find(|w| e.t >= w.1 && e.t < w.2)?;
                let t = e.t - start - offset;
                Some(Ult { round, t: t.max(0), player: e.a.filter(|a| *a != 0).and_then(player), buy: t < 0 })
            })
            .collect()
    };
    let mut aligned: Vec<i64> = known.iter().map(|k| k.0).collect();
    aligned.sort_unstable();
    Timeline {
        patch: f.patch.clone(),
        aligned,
        rounds_in_file: starts.len(),
        ults: placed("characterUltimateUsed"),
        explosions: placed("spikeExploded").into_iter().map(|e| Ult { buy: false, ..e }).collect(),
    }
}
