//! Settings › Data & Recovery (`screens/DataRecovery.tsx`), and the tip about a backup that comes about once a month.

use crate::backend::{Backend, Level, Model};
use crate::theme::white;
use crate::theme::*;
use crate::ui::*;
use crate::when;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use std::sync::Arc;
use sv_core::vault::{Condition, Reason, Status};
use sv_shared::format::{fmt_bytes, fmt_num};

#[derive(Clone, PartialEq)]
enum Ask {
    Restore(String, String),
    Import,
}

pub struct Recovery {
    model: Entity<Model>,
    status: Option<Status>,
    busy: bool,
    with_matches: bool,
    ask: Option<Ask>,
}

/// Everything is put back: this process ends without saving, and a new one starts on the restored files.
fn start_again(cx: &mut App) {
    log::info!("restored: starting again");
    cx.defer(crate::restart);
}

impl Recovery {
    pub fn new(model: Entity<Model>) -> Self {
        Self { model, status: None, busy: false, with_matches: false, ask: None }
    }

    pub fn close(&mut self, cx: &mut Context<Self>) {
        self.ask = None;
        cx.notify();
    }

    /// Runs a job on the vault, then reads its state again.
    fn run<T: Send + 'static>(&mut self, job: impl FnOnce(Arc<Backend>) -> T + Send + 'static, then: impl FnOnce(T, &Arc<Backend>, &mut App) + 'static, cx: &mut Context<Self>) {
        self.busy = true;
        cx.notify();
        let b = self.model.read(cx).backend.clone();
        let b2 = b.clone();
        let work = b.rt.spawn_blocking(move || {
            let r = job(b2.clone());
            (r, b2.vault.status())
        });
        cx.spawn(async move |this, cx| {
            let r = work.await;
            _ = this.update(cx, |s, cx| {
                s.busy = false;
                match r {
                    Ok((r, status)) => {
                        s.status = Some(status);
                        then(r, &b, cx);
                    }
                    Err(_) => b.toast(Level::Error, "Something went wrong. Try again."),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn read(&mut self, cx: &mut Context<Self>) {
        self.run(|_| (), |(), _, _| {}, cx);
    }

    pub fn snapshot(&mut self, cx: &mut Context<Self>) {
        self.run(
            |b| b.vault.snapshot(Reason::Auto),
            |r, b, _| match r {
                Ok(()) => b.toast(Level::Ok, "Snapshot saved"),
                Err(e) => b.toast(Level::Error, format!("No snapshot: {e}")),
            },
            cx,
        );
    }

    fn restored(r: Result<usize, String>, b: &Arc<Backend>, cx: &mut App) {
        match r {
            Ok(_) => start_again(cx),
            // Some of it is in place, and what this process holds would undo that: nothing is saved from here on.
            Err(e) if sv_core::files::is_frozen() => {
                log::error!("restore stopped halfway: {e}");
                b.toast(
                    Level::Error,
                    format!("The restore stopped halfway: {e}. Quit Awesome Valorant and start it again, nothing is saved until then. Your data from before is in the list as “Before a restore”."),
                );
            }
            Err(e) => b.toast(Level::Error, e),
        }
    }

    pub fn restore(&mut self, name: String, cx: &mut Context<Self>) {
        self.ask = None;
        self.run(move |b| b.vault.restore_version(&name), Self::restored, cx);
    }

    fn import(&mut self, cx: &mut Context<Self>) {
        self.ask = None;
        let picked = crate::out::choose(PathPromptOptions { files: true, directories: false, multiple: false, prompt: Some("Restore".into()) }, cx);
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(l))) = picked.await else { return };
            let Some(file) = l.into_iter().next() else { return };
            _ = this.update(cx, |s, cx| s.import_file(file, cx));
        })
        .detach();
        cx.notify();
    }

    pub fn import_file(&mut self, file: std::path::PathBuf, cx: &mut Context<Self>) {
        self.run(
            move |b| {
                let size = std::fs::metadata(&file).map_err(|e| e.to_string())?.len();
                if size > 600 * 1024 * 1024 {
                    return Err("File is too large".into());
                }
                b.vault.import(&std::fs::read(&file).map_err(|e| e.to_string())?)
            },
            Self::restored,
            cx,
        );
    }

    fn export(&mut self, cx: &mut Context<Self>) {
        let day = crate::date_field::today();
        let home = std::env::var_os("USERPROFILE").map(std::path::PathBuf::from).unwrap_or_default().join("Documents");
        let place = crate::out::save_as(&home, &format!("AwesomeValorant-{day}.sxyval"), cx);
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(file))) = place.await else { return };
            _ = this.update(cx, |s, cx| s.export_to(file, cx));
        })
        .detach();
    }

    pub fn export_to(&mut self, file: std::path::PathBuf, cx: &mut Context<Self>) {
        let all = self.with_matches;
        self.run(
            move |b| {
                let bytes = b.vault.export(all)?;
                sv_core::files::write_atomic(&file, &bytes).map_err(|e| e.to_string())?;
                Ok::<_, String>(bytes.len() as u64)
            },
            |r, b, _| match r {
                Ok(n) => b.toast(Level::Ok, format!("Exported {}", fmt_bytes(n))),
                Err(e) => b.toast(Level::Error, e),
            },
            cx,
        );
    }

    fn versions(&self, s: &Status, cx: &mut Context<Self>) -> Div {
        let me = cx.entity();
        let busy = self.busy;
        let rows_of: Vec<AnyElement> = s
            .versions
            .iter()
            .enumerate()
            .map(|(i, v)| {
                let date = when::moment(v.created_at);
                let line = match &v.made {
                    Ok((why, app)) => {
                        let why = match why.as_str() {
                            "auto" => "Automatic",
                            "quit" => "On exit",
                            "startup" => "On start",
                            "before-restore" => "Before a restore",
                            "export" => "Export",
                            other => other,
                        };
                        format!("{why} · {app} · {}", fmt_bytes(v.size))
                    }
                    Err(e) => format!("Can’t be used: {e}"),
                };
                let ask = (Ask::Restore(v.name.clone(), date.clone()), me.clone());
                div()
                    .flex()
                    .items_center()
                    .gap(px(16.0))
                    .py(px(12.0))
                    .child(dot(8.0, if v.made.is_ok() { WIN } else { LOSS }))
                    .child(
                        div()
                            .min_w_0()
                            .flex_1()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(8.0))
                                    .t_sm()
                                    .text_color(INK)
                                    .child(date)
                                    .when(i == 0 && v.made.is_ok(), |d| d.child(div().rounded_full().bg(white(0.12)).px(px(8.0)).py(px(2.0)).t_2xs().semibold().child("Latest"))),
                            )
                            .child(div().t_xs().text_color(MUTED).child(line)),
                    )
                    .when(v.made.is_ok(), |d| {
                        d.child(btn(("restore", i), "Restore").small().tone(Tone::Ghost).disabled(busy).on_click(move |_, cx| {
                            ask.1.update(cx, |s, cx| {
                                s.ask = Some(ask.0.clone());
                                cx.notify();
                            });
                        }))
                    })
                    .into_any_element()
            })
            .collect();
        div().child(heading("Versions")).child(if rows_of.is_empty() { rows([div().py(px(20.0)).t_sm().text_color(MUTED).child("No snapshots yet.").into_any_element()]) } else { rows(rows_of) })
    }

    fn question(&self, window: &Window, cx: &mut Context<Self>) -> Option<Deferred> {
        let ask = self.ask.clone()?;
        let (title, text, go) = match &ask {
            Ask::Restore(_, date) => (format!("Restore your data to {date}?"), "Your current data is snapshotted first, so you can undo this. Awesome Valorant restarts.", "Restore"),
            Ask::Import => (
                "Replace your data with a file’s?".into(),
                "Importing replaces your current Awesome Valorant data with the file’s. Your current data is snapshotted first. Awesome Valorant restarts.",
                "Choose a file…",
            ),
        };
        let (no, yes) = (cx.entity(), cx.entity());
        Some(
            deferred(
                // Over the whole window, the sidebar and title bar included.
                anchored().position_mode(AnchoredPositionMode::Window).position(point(px(0.0), px(0.0))).child(
                    div().occlude().w(window.viewport_size().width).h(window.viewport_size().height).flex().items_center().justify_center().bg(alpha(BLACK, 0.7)).child(
                        div()
                            .w(px(460.0))
                            .rounded(px(28.0))
                            .bg(SHEET)
                            .border_1()
                            .border_color(white(0.1))
                            .p(px(28.0))
                            .child(div().t_head(18.0).text_color(INK).child(title))
                            .child(div().mt(px(8.0)).t_sm().text_color(MUTED).child(text))
                            .child(
                                div()
                                    .mt(px(24.0))
                                    .flex()
                                    .justify_end()
                                    .gap(px(8.0))
                                    .child(btn("vault-no", "Cancel").tone(Tone::Ghost).on_click(move |_, cx| {
                                        no.update(cx, |s, cx| {
                                            s.ask = None;
                                            cx.notify();
                                        });
                                    }))
                                    .child(btn("vault-yes", go).tone(Tone::Primary).on_click(move |_, cx| {
                                        yes.update(cx, |s, cx| match ask.clone() {
                                            Ask::Restore(name, _) => s.restore(name, cx),
                                            Ask::Import => s.import(cx),
                                        });
                                    })),
                            ),
                    ),
                ),
            )
            .with_priority(3),
        )
    }
}

impl Render for Recovery {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(s) = self.status.clone() else { return div().child(div().h(px(288.0)).child(skeleton("vault-wait", 20.0))) };
        let now = self.model.read(cx).backend.time.wall_ms();
        let (label, color, text) = match s.condition {
            Condition::Ok => ("Healthy", WIN, "Your latest snapshot is valid."),
            Condition::None => ("No snapshot yet", FAINT, "The first snapshot is taken shortly after Awesome Valorant starts."),
            Condition::Recovered => ("Recovered", WARN, "The newest snapshot was missing or damaged; an older valid one is in use."),
            Condition::Corrupt => ("Damaged", LOSS, "No valid snapshot was found. Your live data is untouched; a new snapshot will be taken."),
        };
        let me = cx.entity();
        let (snap, export, import, folder) = (me.clone(), me.clone(), me.clone(), s.location.clone());
        let facts = [
            ("Last snapshot", s.last.map_or("—".into(), |t| ago(t, now))),
            ("Size", s.size.map_or("—".into(), fmt_bytes)),
            ("Versions kept", s.versions.iter().filter(|v| v.made.is_ok()).count().to_string()),
            ("Matches kept", fmt_num(s.matches as i64)),
        ];
        let recovered = s
            .recovered
            .filter(|(t, _)| now - t < 7 * 86_400_000)
            .map(|(t, n)| div().mt(px(12.0)).t_xs().text_color(WIN).child(format!("Restored {n} missing item{} from the vault {}.", if n == 1 { "" } else { "s" }, ago(t, now))));
        let head = panel()
            .p(px(24.0))
            .child(
                div()
                    .flex()
                    .items_start()
                    .justify_between()
                    .gap(px(24.0))
                    .child(
                        div()
                            .min_w_0()
                            .child(div().flex().items_center().gap(px(10.0)).child(dot(10.0, color)).child(div().t_head(20.0).text_color(INK).child(format!("Vault · {label}"))))
                            .child(div().mt(px(4.0)).t_sm().text_color(MUTED).child(text))
                            .children(s.error.clone().map(|e| div().mt(px(4.0)).t_xs().text_color(WARN).child(e))),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_none()
                            .gap(px(8.0))
                            .child(btn("vault-now", "Snapshot now").small().disabled(self.busy).on_click(move |_, cx| snap.update(cx, |s, cx| s.snapshot(cx))))
                            .child(btn("vault-folder", "Open folder").small().tone(Tone::Ghost).icon("folder-open-regular", 14.0).on_click(move |_, cx| crate::out::folder(&folder, cx))),
                    ),
            )
            .child(div().mt(px(20.0)).flex().gap(px(24.0)).children(facts.map(|(k, v)| big_stat(k, v))))
            .child(
                div()
                    .mt(px(16.0))
                    .truncate()
                    .rounded(px(12.0))
                    .bg(white(0.04))
                    .px(px(12.0))
                    .py(px(8.0))
                    .font_family(MONO)
                    .text_size(px(12.0))
                    .line_height(px(16.0))
                    .text_color(MUTED)
                    .child(s.location.display().to_string()),
            )
            .children(recovered);
        let all = me.clone();
        let backup = div().child(heading("Back up somewhere safe")).child(
            panel()
                .p(px(24.0))
                .child(div().t_sm().text_color(MUTED).child("Export a single .sxyval file (checksummed) to keep on another drive or cloud folder. It holds your settings, saved account list, watchlist, store history, purchases, presets and MMR history. It never holds Riot logins: on a new PC you sign in again and everything else comes back. SexyVal’s own .sxyval files import here too."))
                .child(toggle("vault-matches", self.with_matches, "Include cached match details", format!("Larger file ({} matches), so replays and lifetime stats work offline right away.", fmt_num(s.matches as i64)), window, cx, move |v, _, cx| {
                    all.update(cx, |s, cx| {
                        s.with_matches = v;
                        cx.notify();
                    });
                }))
                .child(
                    div()
                        .flex()
                        .gap(px(8.0))
                        .child(btn("vault-export", "Export .sxyval…").tone(Tone::Primary).disabled(self.busy).on_click(move |_, cx| export.update(cx, |s, cx| s.export(cx))))
                        .child(btn("vault-import", "Import…").disabled(self.busy).on_click(move |_, cx| {
                            import.update(cx, |s, cx| {
                                s.ask = Some(Ask::Import);
                                cx.notify();
                            });
                        })),
                )
                .child(div().mt(px(12.0)).t_xs().text_color(FAINT).child("Old SexyVal 1.6 backup .json files import too.")),
        );
        let remind = rows([toggle("vault-remind", s.reminders, "Remind me to back up", "An occasional tip (about once a month).", window, cx, move |v, _, cx| {
            me.update(cx, |s, cx| s.run(move |b| b.vault.set_reminders(v), |(), _, _| {}, cx));
        })]);
        div()
            .flex()
            .flex_col()
            .gap(px(24.0))
            .child(head)
            .child(self.versions(&s, cx))
            .child(backup)
            .child(remind)
            .child(note("", "The vault lives outside the app’s folder, so removing or reinstalling the app keeps it, and a fresh install restores what’s missing on first start. It doesn’t survive deleting the folder, a disk failure or a Windows reinstall: that’s what the exported file is for."))
            .children(self.question(window, cx))
    }
}

/// The monthly tip, in the corner.
pub fn tip(model: &Entity<Model>, left: f32) -> Div {
    let close = |id: &'static str, label: &'static str, never: bool, open: bool| {
        let model = model.clone();
        btn(id, label).small().tone(if open { Tone::Default } else { Tone::Ghost }).on_click(move |_, cx| {
            model.update(cx, |m, cx| {
                m.vault_tip = false;
                let b = m.backend.clone();
                if open {
                    crate::out::folder(b.vault.root(), cx);
                }
                m.backend.rt.spawn_blocking(move || b.vault.reminder_seen(never));
                cx.notify();
            });
        })
    };
    div()
        .absolute()
        .bottom(px(20.0))
        .left(px(left))
        .w(px(400.0))
        .occlude()
        .rounded(px(24.0))
        .bg(MENU)
        .border_1()
        .border_color(white(0.1))
        .p(px(16.0))
        .child(
            div()
                .t_sm()
                .text_color(alpha(INK, 0.9))
                .child("Your Awesome Valorant data is saved locally in a .sxyval vault. Back it up somewhere safe if you want to preserve your accounts, settings, and history."),
        )
        .child(div().mt(px(12.0)).flex().gap(px(8.0)).child(close("tip-open", "Open vault folder", false, true)).child(close("tip-close", "Dismiss", false, false)).child(close(
            "tip-never",
            "Don’t remind me",
            true,
            false,
        )))
}
