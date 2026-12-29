//! Something a screen loads from the services: what is there, whether more is on its way, and why not.

use crate::backend::Backend;
use futures::StreamExt;
use futures::channel::mpsc::unbounded;
use gpui_kit::*;
use std::sync::Arc;

pub struct Load<T> {
    pub v: Option<T>,
    pub busy: bool,
    pub err: Option<String>,
    pub job: Task<()>,
}

impl<T> Default for Load<T> {
    fn default() -> Self {
        Self { v: None, busy: false, err: None, job: Task::ready(()) }
    }
}

/// Leaving a page ends its job, and with it what still waits its turn at Riot.
struct Guard(tokio::task::AbortHandle);
impl Drop for Guard {
    fn drop(&mut self) {
        self.0.abort();
    }
}

pub type Show<T> = Box<dyn Fn(T) + Send + Sync>;

/// Runs a job on the services' threads and brings everything it shows back to the screen: `Ok` for each thing shown,
/// `Err` once at the end, with the reason when it failed.
pub fn run<E: 'static, T: Send + 'static, F>(
    b: Arc<Backend>,
    cx: &mut Context<E>,
    job: impl FnOnce(Arc<Backend>, Show<T>) -> F,
    got: impl Fn(&mut E, Result<T, Option<String>>, &mut Context<E>) + 'static,
) -> Task<()>
where
    F: Future<Output = Result<(), String>> + Send + 'static,
{
    let (tx, mut rx) = unbounded();
    let done = b.rt.spawn(job(b.clone(), Box::new(move |v| _ = tx.unbounded_send(v))));
    let guard = Guard(done.abort_handle());
    cx.spawn(async move |this, cx| {
        let _guard = guard;
        while let Some(mut v) = rx.next().await {
            // Only the newest is worth drawing.
            while let Ok(newer) = rx.try_recv() {
                v = newer;
            }
            if this.update(cx, |s, cx| got(s, Ok(v), cx)).is_err() {
                return;
            }
        }
        let end = match done.await {
            Ok(Ok(())) => None,
            Ok(Err(e)) => Some(e),
            Err(_) => Some("Something went wrong. Try again.".into()),
        };
        _ = this.update(cx, |s, cx| {
            got(s, Err(end), cx);
            crate::pictures::settled(cx);
        });
    })
}

/// `run` for something that lives in a `Load` of the screen.
pub fn into<E: 'static, T: Send + 'static, F>(b: Arc<Backend>, e: &mut E, cx: &mut Context<E>, place: fn(&mut E) -> &mut Load<T>, job: impl FnOnce(Arc<Backend>, Show<T>) -> F)
where
    F: Future<Output = Result<(), String>> + Send + 'static,
{
    let task = run(b, cx, job, move |s, r, cx| {
        let l = place(s);
        match r {
            Ok(v) => l.v = Some(v),
            Err(e) => (l.busy, l.err) = (false, e),
        }
        cx.notify();
    });
    let l = place(e);
    (l.busy, l.err, l.job) = (true, None, task);
    cx.notify();
}
