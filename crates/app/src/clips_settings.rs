//! Settings › Clips: what is saved by itself, the key, how it looks and sounds, and where it goes.

use crate::settings::{Settings, split, words};
use crate::theme::white;
use crate::theme::*;
use crate::ui::*;
use gpui_kit::*;
use serde_json::{Value, json};
use std::sync::Arc;
use std::time::Duration;
use sv_core::highlights::{Quality, microphones};
use sv_shared::format::fmt_bytes;
use sv_shared::highlights::{Event, wanted};

/// What the tab shows that isn't a setting.
#[derive(Default)]
pub struct Found {
    /// Plugged in: (id, name).
    microphones: Arc<Vec<(String, String)>>,
    /// Looks at the recorder once a second while the tab is open.
    tick: Option<Task<()>>,
}

fn names(all: &[(i64, &str)]) -> Vec<(Value, String)> {
    all.iter().map(|(v, n)| (json!(v), (*n).to_owned())).collect()
}

fn seconds(all: &[i64]) -> Vec<(Value, String)> {
    all.iter().map(|v| (json!(v), format!("{v} seconds"))).collect()
}

/// One typed into the file by hand stays selectable.
fn with(mut all: Vec<(Value, String)>, now: &Value, name: impl Fn(&Value) -> String) -> Vec<(Value, String)> {
    if !all.iter().any(|a| a.0 == *now) {
        all.push((now.clone(), name(now)));
    }
    all
}

impl Settings {
    pub(crate) fn show_clips(&mut self, cx: &mut Context<Self>) {
        let b = self.model.read(cx).backend.clone();
        let job = b.rt.spawn_blocking(microphones);
        self.clips.tick = Some(cx.spawn(async move |this, cx| {
            let found = Arc::new(job.await.unwrap_or_default());
            _ = this.update(cx, |s, cx| {
                s.clips.microphones = found;
                cx.notify();
            });
            loop {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                let looked = this.update(cx, |s, cx| {
                    if s.model.read(cx).backend.highlights.status().is_some() {
                        cx.notify();
                    }
                });
                if looked.is_err() {
                    return;
                }
            }
        }));
    }

    pub(crate) fn hide_clips(&mut self) {
        self.clips.tick = None;
    }

    fn clip_switch(&self, key: &'static str, on: bool, label: &'static str, hint: impl Into<SharedString>, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let me = cx.entity();
        toggle(key, on, label, hint, window, cx, move |v, _, cx| me.update(cx, |s, cx| s.set(key, json!(v), cx)))
    }

    /// What the recorder does right now, or why it can't.
    fn recorder_line(&self, cx: &Context<Self>) -> AnyElement {
        let Some(s) = self.model.read(cx).backend.highlights.status() else {
            return split(words("Recorder", "Waits for a match. Between matches nothing runs."), div()).into_any_element();
        };
        let text = match (&s.trouble, s.recording) {
            (Some(t), false) => format!("Can’t record: {t}"),
            (_, false) => "Starting…".into(),
            _ => {
                let lost = if s.pictures > 0 { s.dropped as f64 * 100.0 / (s.pictures + s.dropped) as f64 } else { 0.0 };
                let lost = if lost >= 1.0 { format!(" · {lost:.0} % of the pictures left out, the PC is busy") } else { String::new() };
                format!("{} × {} at {} FPS from the {} · {} · {} in memory{lost}", s.size.0, s.size.1, s.fps, s.source, s.encoder, fmt_bytes(s.memory as u64))
            }
        };
        let (color, said) = if s.recording { (LOSS, "Recording") } else { (WARN, "Not recording") };
        split(words("Recorder", text), div().flex().items_center().gap(px(8.0)).t_sm().text_color(MUTED).child(dot(8.0, color)).child(said)).into_any_element()
    }

    fn events_row(&self, cx: &mut Context<Self>) -> AnyElement {
        let on = wanted(self.model.read(cx).backend.settings.value("clipEvents").as_ref());
        let chips = Event::ALL.iter().rev().map(|e| {
            let (e, ticked, all) = (*e, on.contains(e), on.clone());
            div()
                .id(ElementId::Name(format!("event-{}", e.key()).into()))
                .flex()
                .h(px(34.0))
                .items_center()
                .gap(px(6.0))
                .rounded_full()
                .px(px(14.0))
                .t_sm()
                .medium()
                .bg(if ticked { WHITE } else { white(0.08) })
                .text_color(if ticked { BLACK } else { MUTED })
                .hover(move |s| if ticked { s } else { s.text_color(INK) })
                .children(ticked.then(|| icon("check-bold", 12.0, BLACK)))
                .child(e.label())
                .press(cx.listener(move |s, _, _, cx| {
                    let mut all = all.clone();
                    if !all.remove(&e) {
                        all.insert(e);
                    }
                    s.set("clipEvents", json!(all.iter().map(|e| e.key()).collect::<Vec<_>>()), cx);
                }))
        });
        let chips: Vec<_> = chips.collect();
        div()
            .py(px(14.0))
            .child(words("Save by itself", "Clutch, First Blood, Knife Kill, Thrifty and Flawless are known from Riot’s match details, so those clips show up a minute or two after the match."))
            .child(div().mt(px(12.0)).flex().flex_wrap().gap(px(8.0)).children(chips))
            .into_any_element()
    }

    pub(crate) fn clips_tab(&self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let b = self.model.read(cx).backend.clone();
        let (s, w) = (b.settings.clone(), b.settings.clip_wishes(&b.config.clips));
        let mut what = vec![self.clip_switch(
            "clipsOn",
            w.on,
            "Clips",
            "Records Valorant’s window and sound during matches, keeps only the last seconds in memory, and saves what you ticked below. To find your kills the app looks at the kill list in its own recording. Nothing is sent anywhere, and the game isn’t touched.",
            window,
            cx,
        )];
        if w.on {
            what.push(self.recorder_line(cx));
        }
        what.push(self.events_row(cx));
        what.push(self.clip_switch("clipDeathmatch", w.endless, "Deathmatch modes too", "Off because kills never stop there. The key works in every mode.", window, cx));

        let key = json!(s.text("clipKey").unwrap_or("F8".into()));
        let keys = (5..=11).map(|n| (json!(format!("F{n}")), format!("F{n}"))).chain([(json!("off"), "No key".to_owned())]).collect();
        let key = self.choice("clipKey", &key, with(keys, &key, |v| v.as_str().unwrap_or("?").to_owned()), cx);
        let long = json!(w.key.map_or(30, |k| k.1));
        let long = self.choice("clipKeySeconds", &long, with(seconds(&[15, 30, 45, 60, 90, 120]), &long, |v| format!("{v} seconds")), cx);
        let by_key = [
            split(words("Key", "Works while the game is in front, during matches."), key).into_any_element(),
            split(words("It saves the last", "Longer needs more memory: about 2.5 MB for each second at 1080p and 60 FPS."), long).into_any_element(),
            self.clip_switch("clipChirp", w.chirp, "Quiet sound when it was heard", "It isn’t in the clip.", window, cx),
        ];

        let lines = json!(w.lines);
        let lines = self.choice("clipLines", &lines, with(names(&[(720, "720p"), (1080, "1080p"), (1440, "1440p"), (0, "As the game draws it")]), &lines, |v| format!("{v}p")), cx);
        let fps = json!(w.fps);
        let fps = self.choice("clipFps", &fps, with(names(&[(30, "30 FPS"), (60, "60 FPS"), (120, "120 FPS")]), &fps, |v| format!("{v} FPS")), cx);
        let quality = json!(match w.quality {
            Quality::Light => "light",
            Quality::High => "high",
            Quality::Best => "best",
        });
        let qualities = [("light", "Light, for weak PCs"), ("high", "High"), ("best", "Best")].map(|(v, n)| (json!(v), n.to_owned()));
        let quality = self.choice("clipQuality", &quality, qualities.into(), cx);
        let size = if w.lines == 0 { (2560, 1440) } else { (w.lines * 16 / 9, w.lines) };
        let each = u64::from(sv_core::highlights::bitrate(size, w.fps, w.quality)) * 30 / 8;
        let picture = [
            split(words("Resolution", "Never larger than the game draws. A stretched game looks stretched, as you see it."), lines).into_any_element(),
            split(words("Frames", "60 is smooth everywhere. 120 is twice the work for the video chip."), fps).into_any_element(),
            split(words("Quality", format!("About {} for 30 seconds.", fmt_bytes(each))), quality).into_any_element(),
        ];

        let microphone = s.text("clipMicrophone").map_or(Value::Null, |m| json!(m));
        let mut all = vec![(Value::Null, "Off".to_owned()), (json!(""), "Windows’ choice".to_owned())];
        all.extend(self.clips.microphones.iter().map(|(id, name)| (json!(id), name.clone())));
        let microphone = self.choice("clipMicrophone", &microphone, with(all, &microphone, |_| "Not plugged in".into()), cx);
        let mut sound = vec![
            self.clip_switch("clipSound", w.sound, "Valorant’s sound", "Only the game’s own: no music, no Discord.", window, cx),
            split(words("Microphone", "Mixed in, and on a track of its own for editing."), microphone).into_any_element(),
        ];
        if w.microphone.is_some() {
            let voice = json!(w.voice);
            let voices = [50, 75, 100, 150, 200, 300].map(|v| (json!(v), format!("{v} %"))).into();
            sound.push(split(words("Microphone volume", ""), self.choice("clipVoice", &voice, with(voices, &voice, |v| format!("{v} %")), cx)).into_any_element());
        }

        let (before, after) = (json!(w.before), json!(w.after));
        let around = [
            split(words("Before the first kill", ""), self.choice("clipBefore", &before, with(seconds(&[4, 6, 8, 10, 15]), &before, |v| format!("{v} seconds")), cx)).into_any_element(),
            split(
                words("After the last kill", "Kills far apart in one round become one clip without the walking in between."),
                self.choice("clipAfter", &after, with(seconds(&[2, 4, 6, 8, 10]), &after, |v| format!("{v} seconds")), cx),
            )
            .into_any_element(),
        ];

        let limit = json!(w.limit >> 30);
        let limits = [(0, "No limit"), (10, "10 GB"), (25, "25 GB"), (50, "50 GB"), (100, "100 GB"), (250, "250 GB")];
        let limit = self.choice("clipLimitGb", &limit, with(names(&limits), &limit, |v| format!("{v} GB")), cx);
        let (folder, me) = (w.folder.clone(), cx.entity());
        let buttons = div().flex().gap(px(8.0)).child(btn("clip-folder-change", "Change").small().on_click(move |_, cx| me.update(cx, |s, cx| s.pick_clip_folder(cx)))).child(
            btn("clip-folder-open", "Open").small().tone(Tone::Ghost).on_click(move |_, cx| {
                _ = std::fs::create_dir_all(&folder);
                crate::out::folder(&folder, cx);
            }),
        );
        let place = [
            split(words("Folder", w.folder.display().to_string()), buttons).into_any_element(),
            split(words("Most it may take", "The oldest clips go to the recycle bin first. Favourites always stay."), limit).into_any_element(),
        ];
        let group = |title: &'static str, all: Vec<AnyElement>| div().child(heading(title)).child(rows(all));
        div()
            .flex()
            .flex_col()
            .gap(px(28.0))
            .child(group("What is saved", what))
            .child(group("Your key", by_key.into()))
            .child(group("Around your kills", around.into()))
            .child(group("Picture", picture.into()))
            .child(group("Sound", sound))
            .child(group("Folder", place.into()))
    }

    fn pick_clip_folder(&mut self, cx: &mut Context<Self>) {
        let picked = crate::out::choose(PathPromptOptions { files: false, directories: true, multiple: false, prompt: Some("Use this folder".into()) }, cx);
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = picked.await else { return };
            let Some(p) = paths.into_iter().next() else { return };
            _ = this.update(cx, |s, cx| s.set("clipFolder", json!(p.to_string_lossy()), cx));
        })
        .detach();
    }
}
