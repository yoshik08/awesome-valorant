//! Agent select on a large window: your team as portrait cards (`AllyCard` in `screens/Live.tsx`).

use super::*;

/// The box a portrait is drawn in.
const WIDE: f32 = 420.0;
const TALL: f32 = 310.0;

impl LiveScreen {
    pub(super) fn ally_cards(&self, rows: &[Row], detailed: bool, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let cards: Vec<_> = rows.iter().enumerate().map(|(i, r)| self.ally_card(r, detailed, window, cx).map(|d| self.coming_in(d, i, rows.len(), window, cx))).collect();
        div().flex().items_start().gap(px(16.0)).children(cards)
    }

    fn ally_card(&self, r: &Row, detailed: bool, window: &mut Window, cx: &mut Context<Self>) -> Stateful<Div> {
        let id = |k: &str| SharedString::from(format!("{k}-card-{}", r.puuid));
        let open = if detailed { !self.closed.contains(&r.puuid) } else { self.open[0].as_deref() == Some(&r.puuid) };
        let locked = r.picking.as_deref() == Some("locked");
        // Locked in just now, before one's eyes: the card flashes and the agent settles into it.
        let lock = window.use_keyed_state(id("lock"), cx, |_, _| (locked, None::<Instant>));
        lock.update(cx, |l, _| {
            if locked && !l.0 {
                l.1 = Some(Instant::now());
            }
            l.0 = locked;
        });
        let since = lock.read(cx).1;
        let settled = since.map_or(1.0, |s| entered(s, 500, ease_out, window, cx));
        let flash = since.map_or(1.0, |s| entered(s, 500, fade_out, window, cx));
        let raised = since.map_or(1.0, |s| entered(s, 300, ease_out, window, cx));
        let (state, fg, bg) = match r.picking.as_deref() {
            Some("locked") => ("Locked", BLACK, WHITE),
            Some("selected") => ("Picking", INK, white(0.15)),
            _ => ("Waiting", FAINT, alpha(BLACK, 0.4)),
        };
        // The catalog's full portrait lies beside its icon. The icon stands in if it does not.
        let portrait = r
            .agent
            .as_ref()
            .and_then(|a| a.1.as_ref())
            .and_then(|i| art(&[i.replace("displayicon.png", "fullportrait.png"), i.clone()], WIDE, TALL, Look::Contain, 0.0, 1.06 - 0.06 * settled, 0.0, window, cx));
        let pill = |t: &'static str, fg: Rgba, bg: Rgba| div().absolute().top(px(14.0)).rounded_full().bg(bg).px(px(10.0)).py(px(4.0)).t_xs().semibold().text_color(fg).child(t);
        let party = r.party.map(|(n, size)| (rgb(PARTIES[n % PARTIES.len()]), format!("Party {} · {size}", (b'A' + (n % 26) as u8) as char)));
        let top = div()
            .relative()
            .h(px(208.0))
            .rounded_t(px(19.0))
            .overflow_hidden()
            .bg(if locked { alpha(DEF, 0.12) } else { white(0.03) })
            .child(div().size_full().relative().flex().items_center().justify_center().opacity(if locked { 1.0 } else { 0.6 }).map(|d| match r.agent {
                // Larger than the card, from the head down: the rest is cut off.
                Some(_) => d.child(div().absolute().top(px(8.0)).left(relative(0.5)).ml(px(-WIDE / 2.0)).w(px(WIDE)).h(px(TALL)).children(portrait)),
                None => d.t_sm().text_color(FAINT).child("Choosing…"),
            }))
            .when(flash < 1.0, |d| d.child(div().absolute().size_full().bg(alpha(DEF, 0.55 * (1.0 - flash)))))
            .child(pill(state, fg, bg).left(px(14.0)))
            .when(r.is_me, |d| d.child(pill("You", INK, white(0.15)).right(px(14.0))))
            .children(party.as_ref().map(|p| div().absolute().left_0().top_0().bottom_0().w(px(3.0)).bg(p.0)));
        let who = div()
            .min_w_0()
            .child(div().truncate().t_head(19.0).text_color(INK).child(r.agent.as_ref().map_or_else(|| "—".to_owned(), |a| a.0.clone())))
            .child(div().t_sm().text_color(MUTED).child(self.name(r, id("name"))))
            .children(r.level.filter(|_| r.name.is_none()).map(|l| div().t_xs().text_color(FAINT).child(format!("Level {l}"))))
            .children((!r.is_me).then(|| crate::met::chip(&r.puuid, id("met"), cx)).flatten().map(|c| div().flex().mt(px(4.0)).child(c)))
            .children(party.map(|(c, t)| div().flex().mt(px(6.0)).child(div().rounded_full().bg(alpha(c, 0.12)).px(px(8.0)).py(px(2.0)).t_2xs().semibold().text_color(c).child(t))));
        let facts = div()
            .flex()
            .flex_col()
            .gap(px(10.0))
            .pt(px(12.0))
            .border_t_1()
            .border_color(white(0.07))
            .child(div().flex().items_center().justify_between().child(self.ranks(r, id("rank"), window, cx)).child(Self::score(r, id("score"))))
            .child(div().flex().items_center().justify_between().child(Self::pips(r, &id("pip"))).children(self.mains(r, id("mains"), window, cx)));
        let detail = open.then(|| self.detail(r, true, window, cx));
        let (me, puuid) = (cx.entity(), r.puuid.clone());
        panel()
            .id(id("ally"))
            .relative()
            .when(raised < 1.0, |d| d.top(px(-2.0 * (1.0 - raised))))
            .flex_1()
            .min_w_0()
            .overflow_hidden()
            .border_1()
            .border_color(if locked {
                alpha(DEF, 0.45)
            } else if r.is_me {
                white(0.28)
            } else {
                white(0.07)
            })
            .cursor_pointer()
            .child(top)
            .child(div().flex().flex_col().gap(px(10.0)).px(px(16.0)).py(px(16.0)).child(who).child(facts).children(detail))
            .press_card(id("ring"), (26.0, 0.0), window, cx, move |_, _, cx| me.update(cx, |s, cx| s.toggle(&puuid, false, detailed, cx)))
    }
}
