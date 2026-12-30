//! Settings › Accounts, "Price source" (`Settings.tsx`): your HenrikDev key, and what its list of offers says.

use crate::backend::Model;
use crate::theme::white;
use crate::theme::*;
use crate::ui::*;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::*;
use serde_json::json;
use sv_core::henrik::State;
use sv_shared::format::fmt_num;

/// No key is longer.
const LONGEST: usize = 200;

pub struct PriceSource {
    model: Entity<Model>,
    typed: Entity<InputState>,
    _subs: [Subscription; 2],
}

fn state_text(s: State) -> (&'static str, Rgba) {
    match s {
        State::NoKey => ("No key: prices come from your store and the bundled price list.", MUTED),
        State::Asking => ("Checking…", MUTED),
        State::Ok => ("Connected", MUTED),
        State::BadKey => ("HenrikDev rejected this key.", LOSS),
        State::Removed => ("HenrikDev reports that Riot removed store offers. Prices come from your store and the bundled price list.", WARN),
        State::TooOften => ("Rate limited; Awesome Valorant tries again later.", WARN),
        State::Failed => ("Could not reach HenrikDev.", LOSS),
    }
}

fn hint_of(has_key: bool) -> &'static str {
    if has_key { "Replace key" } else { "HDEV-…" }
}

/// What is shown of a saved key: enough to tell two apart.
fn ending(key: &str) -> String {
    key.chars().rev().take(4).collect::<Vec<_>>().into_iter().rev().collect()
}

impl PriceSource {
    pub fn new(model: Entity<Model>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let has = model.read(cx).backend.settings.text("henrikKey").is_some_and(|k| !k.is_empty());
        let typed = cx.new(|cx| InputState::new(window, cx).placeholder(hint_of(has)).masked(true));
        let _subs = [
            cx.observe(&model, |_, _, cx| cx.notify()),
            cx.subscribe_in(&typed, window, |s: &mut Self, _, e: &InputEvent, w, cx| match e {
                InputEvent::PressEnter { .. } => s.save(w, cx),
                _ => cx.notify(),
            }),
        ];
        Self { model, typed, _subs }
    }

    fn draft(&self, cx: &App) -> String {
        self.typed.read(cx).value().trim().to_owned()
    }

    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let key = self.draft(cx);
        if !key.is_empty() && key.len() <= LONGEST {
            self.keep(key, window, cx);
        }
    }

    /// Writing the setting is what starts the look (`Backend::another_key`).
    fn keep(&mut self, key: String, window: &mut Window, cx: &mut Context<Self>) {
        self.typed.update(cx, |i, cx| {
            i.set_value("", window, cx);
            i.set_placeholder(hint_of(!key.is_empty()), window, cx);
        });
        self.model.read(cx).backend.settings.set("henrikKey", json!(key));
        cx.notify();
    }

    /// An empty one is "Remove".
    #[cfg(feature = "shots")]
    pub fn type_key(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.keep(key.to_owned(), window, cx);
    }
}

impl Render for PriceSource {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let b = self.model.read(cx).backend.clone();
        let saved = b.settings.text("henrikKey").filter(|k| !k.is_empty());
        let draft = self.draft(cx);
        let s = b.henrik.status();
        let busy = s.state == State::Asking;
        let line = |title: &'static str, color: Rgba, hint: String| div().child(div().t_base().text_color(INK).child(title)).child(div().mt(px(2.0)).t_sm().text_color(color).child(hint));

        let field =
            div().flex().w(px(220.0)).h(px(36.0)).items_center().rounded_full().bg(white(0.08)).px(px(14.0)).reached().child(Input::new(&self.typed).text_size(px(13.0)).px_0().appearance(false));
        let (save, remove) = (cx.entity(), cx.entity());
        let key = div()
            .flex()
            .items_center()
            .gap(px(8.0))
            .child(field)
            .child(btn("henrik-save", "Save").small().tone(Tone::Primary).disabled(busy || draft.is_empty() || draft.len() > LONGEST).on_click(move |w, cx| save.update(cx, |s, cx| s.save(w, cx))))
            .children(saved.is_some().then(|| btn("henrik-remove", "Remove").small().tone(Tone::Ghost).disabled(busy).on_click(move |w, cx| remove.update(cx, |s, cx| s.keep(String::new(), w, cx)))));

        let (state, color) = state_text(s.state);
        let mut said = state.to_owned();
        if let Some((priced, total)) = s.priced {
            said += &format!(" · {} of {} store skins priced", fmt_num(priced as i64), fmt_num(total as i64));
        }
        if let Some(at) = s.fetched_at {
            said += &format!(" · fetched {}", ago(at, b.time.wall_ms()));
        }
        let look = b.clone();
        let check = saved.is_some().then(|| btn("henrik-check", "Check now").small().disabled(busy).on_click(move |_, _| look.look_for_offers(true)));
        let hint = saved.map_or("Not set".into(), |k| format!("Saved, ending in {}", ending(&k)));
        div()
            .child(heading("Price source"))
            .child(rows([
                crate::settings::split(line("HenrikDev API key", MUTED, hint), key).into_any_element(),
                crate::settings::split(line("Store offers", color, said), div().children(check)).into_any_element(),
            ]))
            .child(div().mt(px(10.0)).px(px(4.0)).t_xs().text_color(FAINT).child(
                "Prices come from your own store first, then the HenrikDev store offers list (needs a key; unofficial, third party, free at api.henrikdev.xyz), then the price list bundled with Awesome Valorant. Skins newer than all of these show an approximate price (≈) until they appear in your store. The key also names skins released after valorant-api.com’s last update (from Riot’s content list). The key is stored in settings.json on this PC, sent only to api.henrikdev.xyz and never logged.",
            ))
    }
}

#[cfg(test)]
mod tests {
    use super::ending;

    #[test]
    fn a_key_is_known_by_its_last_four_signs() {
        assert_eq!([ending("HDEV-1234-é5678"), ending("ab"), ending("")], ["5678", "ab", ""]);
    }
}
