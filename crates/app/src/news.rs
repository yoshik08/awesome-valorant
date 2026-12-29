//! "What's new" (`components/WhatsNew.tsx`), once after an update. The notes come with the app itself, so they are always
//! the right ones and need no internet.

use crate::modal::Frame;
use crate::shell::Shell;
use crate::theme::white;
use crate::theme::*;
use crate::ui::*;
use gpui_kit::*;
use std::path::Path;
use std::time::Instant;
use sv_shared::update::{Note, Run, notes_of};

const CHANGELOG: &str = include_str!("../../../CHANGELOG.md");
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// The version that ran before this one, when it was another. `last-version.txt` says so, and from now on this one.
pub fn updated_from(data: &Path) -> Option<String> {
    let file = data.join("last-version.txt");
    let before = std::fs::read_to_string(&file).unwrap_or_default().trim().to_owned();
    if before != VERSION
        && let Err(e) = sv_core::files::write_atomic(&file, VERSION.as_bytes())
    {
        log::warn!("last-version.txt: {e}");
    }
    (!before.is_empty() && before != VERSION).then_some(before)
}

pub struct News {
    from: String,
    notes: Vec<Note>,
    shell: WeakEntity<Shell>,
    pub focus: FocusHandle,
    since: Instant,
}

impl News {
    /// None: this version has nothing to say.
    pub fn new(from: String, shell: WeakEntity<Shell>, cx: &mut App) -> Option<Entity<Self>> {
        let notes = notes_of(CHANGELOG, VERSION);
        (!notes.is_empty()).then(|| cx.new(|cx| Self { from, notes, shell, focus: cx.focus_handle(), since: Instant::now() }))
    }
}

/// One line with its bold parts.
fn line(runs: &[Run]) -> StyledText {
    let mut at = 0;
    let mut bold = Vec::new();
    for r in runs {
        if r.bold {
            bold.push((at..at + r.text.len(), HighlightStyle { color: Some(crate::theme::hsla(INK)), font_weight: Some(FontWeight::SEMIBOLD), ..Default::default() }));
        }
        at += r.text.len();
    }
    StyledText::new(runs.iter().map(|r| r.text.as_str()).collect::<String>()).with_highlights(bold)
}

impl Render for News {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let notes = self.notes.iter().map(|n| match n {
            Note::Heading(t) => div().mt(px(8.0)).t_head(16.0).text_color(INK).child(t.clone()),
            Note::Point(r) => div().flex().gap(px(10.0)).child(dot(4.0, white(0.5)).mt(px(8.0))).child(div().min_w_0().flex_1().child(line(r))),
            Note::Text(r) => div().child(line(r)),
        });
        let shell = self.shell.clone();
        let body = div()
            .p(px(28.0))
            .child(div().t_xs().text_color(MUTED).child(format!("Updated from {}", self.from)))
            .child(div().mt(px(4.0)).t_title(28.0).text_color(INK).child(format!("What’s new in {VERSION}")))
            .child(div().mt(px(16.0)).flex().flex_col().gap(px(8.0)).body(13.0, 21.0).text_color(alpha(INK, 0.8)).children(notes))
            .child(div().mt(px(24.0)).flex().justify_end().child(btn("news-ok", "Got it").tone(Tone::Primary).on_click(move |_, cx| _ = shell.update(cx, |s, cx| s.close_over(cx)))));
        Frame { id: "news", focus: self.focus.clone(), since: self.since, width: 560.0, shell: self.shell.clone() }.show(body, |_, _, _| {}, window, cx)
    }
}

#[cfg(test)]
mod tests {
    use super::{CHANGELOG, VERSION, updated_from};
    use sv_shared::update::notes_of;

    #[test]
    fn every_version_says_what_is_new() {
        assert!(!notes_of(CHANGELOG, VERSION).is_empty(), "CHANGELOG.md has nothing under “## {VERSION}”");
    }

    #[test]
    fn an_update_is_noticed_once() {
        let d = std::env::temp_dir().join(format!("av-news-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        // The very first start isn't an update.
        assert_eq!(updated_from(&d), None);
        assert_eq!(std::fs::read_to_string(d.join("last-version.txt")).unwrap(), VERSION);
        std::fs::write(d.join("last-version.txt"), "0.0.9\r\n").unwrap();
        assert_eq!((updated_from(&d).as_deref(), updated_from(&d)), (Some("0.0.9"), None));
        std::fs::remove_dir_all(d).unwrap();
    }
}
