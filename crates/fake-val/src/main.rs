//! `fake-val [port]`: the stand-in /val server for running the app by hand. Prints where it listens, then every request.

use std::io::Write;
use std::time::Duration;

#[tokio::main(flavor = "current_thread")]
async fn main() -> std::io::Result<()> {
    let port = std::env::args().nth(1).and_then(|p| p.parse().ok()).unwrap_or(0);
    let server = fake_val::FakeVal::start(port).await?;
    let mut out = std::io::stdout();
    _ = writeln!(out, "fake-val: {}", server.base);
    let mut seen = 0;
    loop {
        tokio::time::sleep(Duration::from_millis(100)).await;
        let all = server.requests();
        for r in &all[seen.min(all.len())..] {
            _ = writeln!(out, "{r}");
        }
        seen = all.len();
    }
}
