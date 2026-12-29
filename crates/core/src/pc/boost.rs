//! `shared/boost.ts` (the engine) and `main/services/boost.ts`: switches Windows settings on and back. What a setting was
//! is written down before it is changed, so even a crash in the middle can be undone.

use super::{Wanted, Windows, game_settings, is_read_only, keep_original, set_read_only, write_game_settings};
use std::collections::BTreeMap;
use std::path::PathBuf;
use sv_shared::boost::*;
use sv_shared::stretch::{read_ini, set_ini};

/// SexyVal's name for it.
pub const BACKUP: &str = "GameUserSettings.sexyval-preset-backup.ini";

#[derive(Clone, Debug, Default, PartialEq)]
pub struct TweakStatus {
    pub on: bool,
    pub applied: bool,
    pub error: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct BoostStatus {
    pub tweaks: BTreeMap<Id, TweakStatus>,
    /// Hardware-accelerated GPU scheduling, as Windows says now.
    pub hags: Option<bool>,
    pub can_preset: bool,
    pub has_backup: bool,
}

pub struct Boost {
    journal: Journal,
    file: PathBuf,
    game_file: String,
    game_files: Option<PathBuf>,
    errors: BTreeMap<Id, String>,
    hags: Option<bool>,
    quiet: Box<dyn Fn(bool) + Send>,
}

fn one(w: &dyn Windows, c: Cmd) -> Answer {
    w.run(&[c]).pop().unwrap_or(Answer { code: -1, out: String::new() })
}

fn powercfg(w: &dyn Windows, args: &[&str]) -> Answer {
    one(w, cmd("powercfg.exe", args, false))
}

fn what_went_wrong(a: &Answer) -> String {
    let t: String = a.out.trim().chars().take(160).collect();
    if t.is_empty() { format!("exit {}", a.code) } else { t }
}

impl Boost {
    pub fn new(file: PathBuf, game_file: String, game_files: Option<PathBuf>, quiet: Box<dyn Fn(bool) + Send>) -> Self {
        let journal = crate::files::read_json::<Journal>(&file).ok().filter(|j| j.v == 1).unwrap_or_default();
        Self { journal, file, game_file, game_files, errors: BTreeMap::new(), hags: None, quiet }
    }

    pub fn is_applied(&self, id: Id) -> bool {
        self.journal.applied.contains_key(&id)
    }

    /// Written down first. When even that fails, nothing is changed.
    fn note(&mut self, id: Id, was: Original) -> Result<(), String> {
        self.journal.applied.insert(id, was);
        self.save().inspect_err(|_| _ = self.journal.applied.remove(&id))
    }

    fn save(&self) -> Result<(), String> {
        crate::files::write_json(&self.file, &self.journal).map_err(|e| format!("Couldn’t write down what it was: {e}"))
    }

    pub fn apply(&mut self, w: &dyn Windows, id: Id) -> Result<(), String> {
        if self.is_applied(id) {
            return Ok(());
        }
        if id == Id::Quiet {
            self.note(id, Original::Internal)?;
            (self.quiet)(true);
            return Ok(());
        }
        if id == Id::Power {
            let (active, _) = schemes(&powercfg(w, &["/getactivescheme"]).out).into_iter().next().ok_or("Couldn’t read the active power plan")?;
            self.note(id, Original::Power { scheme: active })?;
            let all = schemes(&powercfg(w, &["/list"]).out);
            let known = all.iter().find(|s| s.0 == ULTIMATE).or_else(|| all.iter().find(|s| s.1.to_lowercase().contains("ultimate"))).map(|s| s.0.clone());
            // Windows hides Ultimate Performance: a copy of its template makes it appear. High performance if it won't.
            let target = known.unwrap_or_else(|| {
                let made = powercfg(w, &["-duplicatescheme", ULTIMATE]);
                schemes(&made.out).into_iter().next().filter(|_| made.code == 0).map_or(HIGH.into(), |s| s.0)
            });
            if powercfg(w, &["/setactive", &target]).code != 0 && target != HIGH {
                powercfg(w, &["/setactive", HIGH]);
            }
            return Ok(());
        }
        if let Some(name) = service(id) {
            let was_running = is_running(&one(w, cmd("sc.exe", &["query", name], true)).out);
            self.note(id, Original::Service { name: name.into(), was_running })?;
            if was_running {
                one(w, cmd("sc.exe", &["stop", name], true));
            }
            return Ok(());
        }
        let mut was = wanted(id, &self.game_file, |_, _| None);
        let answers = w.run(&was.iter().map(|v| reg_query(&v.key, &v.name)).collect::<Vec<_>>());
        for (v, a) in was.iter_mut().zip(answers) {
            v.data = if a.code == 0 { read_reg(&a.out, &v.name) } else { None };
        }
        let new = wanted(id, &self.game_file, |k, n| was.iter().find(|v| v.key == k && v.name == n)?.data.clone());
        self.note(id, Original::Reg { values: was })?;
        match w.run(&new.iter().map(reg_set).collect::<Vec<_>>()).iter().find(|a| a.code != 0) {
            Some(a) => Err(format!("{}: {}", tweak(id).label, what_went_wrong(a))),
            None => Ok(()),
        }
    }

    pub fn revert(&mut self, w: &dyn Windows, id: Id) -> Result<(), String> {
        let Some(was) = self.journal.applied.get(&id).cloned() else { return Ok(()) };
        match was {
            Original::Internal => (self.quiet)(false),
            Original::Power { scheme } => _ = powercfg(w, &["/setactive", &scheme]),
            Original::Service { name, was_running: true } if service(id) == Some(name.as_str()) => _ = one(w, cmd("sc.exe", &["start", &name], true)),
            Original::Service { .. } => {}
            Original::Reg { values } => {
                let missing = |a: &Answer| a.out.to_lowercase().contains("unable to find");
                if let Some(a) = w.run(&values.iter().map(reg_set).collect::<Vec<_>>()).iter().find(|a| a.code != 0 && !missing(a)) {
                    return Err(format!("Couldn’t undo “{}”: {}", tweak(id).label, what_went_wrong(a)));
                }
            }
        }
        self.journal.applied.remove(&id);
        self.save()
    }

    /// Everything back; `session`: only what is meant for the game.
    pub fn revert_all(&mut self, w: &dyn Windows, session: bool) -> Vec<String> {
        let ids: Vec<Id> = self.journal.applied.keys().copied().filter(|id| !session || tweak(*id).session).collect();
        ids.into_iter().filter_map(|id| self.revert(w, id).err()).collect()
    }

    pub fn start(&mut self, w: &dyn Windows, s: &Wanted, game: bool) {
        // Left over from a crash: the game is gone, so what was for the game goes back.
        if !game {
            self.revert_all(w, true).iter().for_each(|e| log::warn!("boost: {e}"));
        } else if self.is_applied(Id::Quiet) {
            (self.quiet)(true);
        }
        self.sync(w, s, game);
    }

    fn is_on(s: &Wanted, t: &Tweak) -> bool {
        s.tweaks.get(&t.id).copied().unwrap_or(t.on)
    }

    /// Makes what is applied match what is wanted.
    pub fn sync(&mut self, w: &dyn Windows, s: &Wanted, game: bool) {
        for t in &TWEAKS {
            let want = s.boost && Self::is_on(s, t) && (!t.session || game);
            let done = match (want, self.is_applied(t.id)) {
                (true, false) => self.apply(w, t.id),
                (false, true) => self.revert(w, t.id),
                // Refused before, and still wanted: it stays an error, it isn't "Active". (SexyVal forgets it here.)
                (true, true) => continue,
                (false, false) => Ok(()),
            };
            match done {
                Ok(()) => _ = self.errors.remove(&t.id),
                Err(e) => {
                    log::warn!("boost: {e}");
                    self.errors.insert(t.id, e);
                }
            }
        }
    }

    /// Reading this needs no administrator.
    pub fn read_hags(&mut self, w: &dyn Windows) {
        let a = one(w, Cmd { admin: false, ..reg_query(HAGS_KEY, "HwSchMode") });
        self.hags = match read_reg(&a.out, "HwSchMode").as_deref() {
            Some("2") if a.code == 0 => Some(true),
            Some("1") if a.code == 0 => Some(false),
            _ => None,
        };
    }

    pub fn status(&self, s: &Wanted, game: bool) -> BoostStatus {
        let files = game_settings(self.game_files.as_deref());
        BoostStatus {
            tweaks: TWEAKS.iter().map(|t| (t.id, TweakStatus { on: Self::is_on(s, t), applied: self.is_applied(t.id), error: self.errors.get(&t.id).cloned() })).collect(),
            hags: self.hags,
            can_preset: !game && !files.is_empty(),
            has_backup: files.iter().any(|f| f.with_file_name(BACKUP).exists()),
        }
    }

    /// Valorant's graphics settings, only while it is closed. Back: only these settings, so a stretched size written
    /// since stays.
    pub fn preset(&self, on: bool, game: bool) -> Result<(), String> {
        if game {
            return Err("Close Valorant first".into());
        }
        let files = game_settings(self.game_files.as_deref());
        if files.is_empty() {
            return Err("Valorant’s settings file wasn’t found".into());
        }
        for f in files {
            let copy = f.with_file_name(BACKUP);
            if !on && !copy.exists() {
                continue;
            }
            let locked = is_read_only(&f);
            let one = || {
                let keys = if on {
                    keep_original(&f, BACKUP)?;
                    PRESET.map(|k| (k.to_owned(), "0".to_owned())).to_vec()
                } else {
                    read_ini(&std::fs::read_to_string(&copy)?, PRESET_SECTION)
                };
                let keys: Vec<(&str, String)> = keys.iter().map(|(k, v)| (k.as_str(), v.clone())).collect();
                write_game_settings(&f, &set_ini(&std::fs::read_to_string(&f)?, PRESET_SECTION, &keys))?;
                if !on {
                    std::fs::remove_file(&copy)?;
                }
                Ok::<_, std::io::Error>(())
            };
            let done = one();
            if locked {
                set_read_only(&f, true).unwrap_or_else(|e| log::warn!("boost: {e}"));
            }
            done.map_err(|e| format!("Couldn’t write Valorant’s settings file: {e}"))?;
        }
        Ok(())
    }

    /// Quitting.
    pub fn stop(&mut self, w: &dyn Windows) {
        self.revert_all(w, true).iter().for_each(|e| log::warn!("boost: {e}"));
    }
}
