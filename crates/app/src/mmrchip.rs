//! The "Estimated MMR" chip (`MmrChip` in `components/lifetime.tsx`), on Career and in an opened row on Live.

use crate::shell::Shell;
use crate::theme::white;
use crate::theme::*;
use crate::ui::*;
use gpui_kit::*;
use sv_core::mmr::MmrView;
use sv_shared::career::tier_name;
use sv_shared::mmr::Confidence;

fn label(usable: usize, rank: &str) -> String {
    format!("Estimated MMR · {}", if usable > 0 { rank } else { "–" })
}

fn tip(found: Option<(Confidence, usize)>) -> String {
    let from = found.filter(|f| f.1 > 0).map(|(c, n)| format!(", {} confidence from {n} matches", format!("{c:?}").to_lowercase())).unwrap_or_default();
    format!("Our own estimate from RR changes and lobby ranks{from}. Riot doesn’t show real MMR.")
}

/// `v` is `None` while it loads. A click opens `who`'s MMR.
pub fn mmr_chip(v: Option<&MmrView>, icon: Option<String>, who: String, shell: WeakEntity<Shell>, window: &mut Window, cx: &mut App) -> Stateful<Div> {
    let said = match v {
        Some(v) => div().child(label(v.solo.usable, &tier_name(v.solo.est_tier as f64, false).to_uppercase())),
        None => div().w(px(96.0)).h(px(12.0)).child(skeleton(SharedString::from(format!("mmr-wait-{who}")), 6.0)),
    };
    div()
        .id(SharedString::from(format!("mmr-chip-{who}")))
        .flex()
        .h(px(28.0))
        .items_center()
        .gap(px(6.0))
        .rounded_full()
        .bg(white(0.08))
        .hover(|s| s.bg(white(0.14)))
        .cursor_pointer()
        .pl(px(6.0))
        .pr(px(10.0))
        .t_xs()
        .medium()
        .text_color(INK)
        .child(rank_icon(icon.as_ref(), 20.0, window, cx))
        .child(said)
        .tooltip(tooltip(tip(v.map(|v| (v.solo.confidence, v.solo.usable)))))
        .on_click(move |_, _, cx| {
            cx.stop_propagation();
            _ = shell.update(cx, |s, cx| s.open_mmr(who.clone(), cx));
        })
}

#[cfg(test)]
mod tests {
    use super::{label, tip};
    use sv_shared::mmr::Confidence;

    #[test]
    fn with_no_usable_match_the_chip_names_no_rank_and_claims_no_confidence() {
        assert_eq!(label(0, "Gold 1"), "Estimated MMR · –");
        assert_eq!(label(7, "Gold 1"), "Estimated MMR · Gold 1");
        assert_eq!(tip(Some((Confidence::Low, 0))), tip(None));
        assert!(tip(Some((Confidence::Medium, 7))).contains(", medium confidence from 7 matches."));
    }
}
