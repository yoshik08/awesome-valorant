//! "Met 3× with · 1× vs": players you have been in a match with before (`components/Encounter.tsx`).

use crate::backend::AppModel;
use crate::theme::*;
use crate::ui::tooltip;
use crate::when;
use gpui_kit::*;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};
use sv_shared::career::Encounter;

/// Read again after this long: a match may have ended since. The service keeps its own copy for a while too.
const FRESH: Duration = Duration::from_secs(120);

#[derive(Default)]
struct Met {
    whose: Option<String>,
    all: Arc<HashMap<String, Encounter>>,
    read: Option<Instant>,
    task: Option<Task<()>>,
}
impl Global for Met {}

/// Everyone you met, as far as it is known now; asks for a newer list when this one is old.
fn known(cx: &mut App) -> Arc<HashMap<String, Encounter>> {
    let (backend, whose) = {
        let m = AppModel::global(cx).0.read(cx);
        (m.backend.clone(), m.whose())
    };
    let met = cx.default_global::<Met>();
    if met.whose != whose {
        *met = Met { whose: whose.clone(), ..Default::default() };
    }
    if whose.is_some() && met.task.is_none() && met.read.is_none_or(|t| t.elapsed() > FRESH) {
        let job = backend.rt.spawn({
            let b = backend.clone();
            async move { b.career.encounters().await }
        });
        let task = cx.spawn(async move |cx| {
            let got = job.await;
            cx.update(|cx| {
                let met = cx.default_global::<Met>();
                (met.read, met.task) = (Some(Instant::now()), None);
                // Another account was chosen while this was read: its list is not theirs.
                if met.whose == whose
                    && let Ok(all) = got
                {
                    met.all = all;
                    cx.refresh_windows();
                }
            });
        });
        cx.default_global::<Met>().task = Some(task);
    }
    cx.default_global::<Met>().all.clone()
}

fn words(e: &Encounter) -> Option<(String, String)> {
    let short: Vec<String> = [(e.with, "with"), (e.against, "vs")].into_iter().filter(|x| x.0 > 0).map(|(n, w)| format!("{n}× {w}")).collect();
    let side = |n: usize, won: usize, what: &str| (n > 0).then(|| format!("{what} {n}×: you went {won}–{}", n - won));
    let long: Vec<String> = [side(e.with, e.wins_with, "Teammates"), side(e.against, e.wins_against, "Opponents"), Some(format!("Last: {}", when::date(e.last_at)))].into_iter().flatten().collect();
    (!short.is_empty()).then(|| (format!("Met {}", short.join(" · ")), long.join("\n")))
}

/// The same in the window of a match you were in: that match alone is no meeting worth a mark.
pub fn chip_in(this: &str, who: &str, id: impl Into<ElementId>, cx: &mut App) -> Option<Stateful<Div>> {
    let only = known(cx).get(who).is_some_and(|e| e.with + e.against == 1 && e.last_match_id == this);
    if only { None } else { chip(who, id, cx) }
}

/// "Met 4×", for the panel over the game.
pub fn short(who: &str, cx: &mut App) -> Option<String> {
    let n = known(cx).get(who).map_or(0, |e| e.with + e.against);
    (n > 0).then(|| format!("Met {n}×"))
}

/// Nothing for strangers.
pub fn chip(who: &str, id: impl Into<ElementId>, cx: &mut App) -> Option<Stateful<Div>> {
    let (short, long) = words(known(cx).get(who)?)?;
    Some(
        div()
            .id(id)
            .flex_none()
            .rounded_full()
            .bg(alpha(rgb(0x5ab0ff), 0.13))
            .px(px(6.0))
            .py(px(1.0))
            .body(10.0, 14.0)
            .semibold()
            .tabular()
            .whitespace_nowrap()
            .text_color(rgb(0x8cc8ff))
            .child(short)
            .tooltip(tooltip(long)),
    )
}

#[cfg(test)]
mod tests {
    use super::words;
    use sv_shared::career::Encounter;

    #[test]
    fn someone_met_is_counted_by_side_and_a_stranger_gets_nothing() {
        let e = Encounter { with: 3, wins_with: 2, against: 1, ..Default::default() };
        let (short, long) = words(&e).expect("met before");
        assert_eq!(short, "Met 3× with · 1× vs");
        assert!(long.starts_with("Teammates 3×: you went 2–1\nOpponents 1×: you went 0–1\nLast: "));
        assert!(words(&Encounter::default()).is_none());
    }
}
