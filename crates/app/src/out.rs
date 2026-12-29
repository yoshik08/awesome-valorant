//! Everything that leaves the window: links, folders, file dialogs and the clipboard. A check off-screen only writes down
//! what would have happened: no browser, no dialog over the owner's display, and their clipboard stays theirs.

use crate::is_off_screen;
use futures::channel::oneshot::{Receiver, channel};
use gpui_kit::*;
use std::path::{Path, PathBuf};

fn instead(what: &str, of: impl std::fmt::Display) -> bool {
    if is_off_screen() {
        eprintln!("[out] {what} {of}");
        #[cfg(feature = "shots")]
        crate::scan::OUT.lock().unwrap().push(format!("{what} {of}"));
    }
    is_off_screen()
}

pub fn web(url: &str, cx: &App) {
    if !instead("opens", url) {
        cx.open_url(url);
    }
}

pub fn folder(path: &Path, cx: &App) {
    if !instead("shows", path.display()) {
        cx.reveal_path(path);
    }
}

pub fn copy(text: String, cx: &App) {
    if !instead("copies", format_args!("{} characters", text.chars().count())) {
        cx.write_to_clipboard(ClipboardItem::new_string(text));
    }
}

/// What the dialog answers in a check: the paths in `AV_CHOOSE`, or nothing, as after "Cancel".
fn chosen() -> Option<Vec<PathBuf>> {
    std::env::var_os("AV_CHOOSE").map(|l| std::env::split_paths(&l).collect())
}

fn answered<T: 'static>(v: T) -> Receiver<Result<T>> {
    let (send, answer) = channel();
    _ = send.send(Ok(v));
    answer
}

pub fn choose(options: PathPromptOptions, cx: &App) -> Receiver<Result<Option<Vec<PathBuf>>>> {
    if instead("asks for", "files") { answered(chosen()) } else { cx.prompt_for_paths(options) }
}

pub fn save_as(folder: &Path, name: &str, cx: &App) -> Receiver<Result<Option<PathBuf>>> {
    if instead("asks where to save", name) { answered(chosen().and_then(|l| l.into_iter().next()).map(|d| d.join(name))) } else { cx.prompt_for_new_path(folder, Some(name)) }
}
