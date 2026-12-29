# Status

Newest first. What works, how it was tested, what failed, what's next.

## 2026-12-29: phases 0 and 1 done, waiting at gate 1

**Stopped here on purpose: phase 2 starts when the owner has seen gate 1 and says go.**

### The five pieces

| Piece | Works | Tested |
| --- | --- | --- |
| Store with real skin pictures, Collection with every skin (1,401), buddies, sprays, cards, titles | yes | mock; side by side with SexyVal; order, counts and prices of all skins equal to the original's own answers |
| Skin video: play, seek, close, levels, variants, play all | yes | real clips from Riot's server; 20 clips opened and closed in a row without memory growing |
| Hover previews: best level over the card, muted, looping, one at a time | yes | real pointer events off-screen on the mock: enter, cross, leave, scroll, open a skin; memory back to 134 MB after 20 hovers |
| Click-through overlay | yes, as a sample from Settings › Overlays | the real window, off-screen: takes no focus, hands clicks on. **Not yet clicked through on a real screen**, not over Valorant |
| Riot sign-in, restart, silent sign-in | yes | mock page in a real web view, then a restart of the app |
| /val connect, upload, phone PIN, disconnect | yes | fake /val server |

121 tests pass, lint is clean. Numbers: `BASELINE.md`. List of everything: `PARITY.md`.

### Never done yet
- **Nothing has touched the real account, the real Riot Client or the live yoshik.xyz/val.** The app refuses to without the owner's word.
- The owner's SexyVal data has no saved sign-in (Riot Client only), so silent sign-in can't be proven on real data until they sign in once.
- If Riot answers the silent sign-in with a check page, the account is kept and retried. SexyVal then tries a hidden web page; that fallback isn't built.

### Not good enough yet
- Hover previews stream every time: the first frame took 1 to 2 s, one clip more than 2.5 s. SexyVal keeps watched clips on disk; that clip store isn't built. The `hoverPreviews` and `dataSaver` settings are obeyed but have no switch yet.
- Video: 212 MB against a target of 200, and the first clip after a start takes about half a second longer than in SexyVal.
- Tray after a video: 65 MB against 60.

### Missing on the screens that exist
Watch button, full-screen video, the picture growing out of its tile, Past bundles, History, Spending, Ctrl+K search, the WARP row, account switcher, the Beta mark, price source settings. The app never pretends: unbuilt screens say so.

### Next (phase 2, after the owner's go)
Port the logic by area with the original's tests: catalog building, request limiter, live loop, history, store sync, archive, vault. Tray, single instance and close-to-tray early, since the memory gain depends on them.

## How to run it

Mock only: `node tools/run.mjs --show` (needs `cargo build --release -p awesome-valorant`, `cargo build --profile fast -p fake-val` and the reference build in `.ref`). Without `--show` it stays off-screen. Steps for scripts are listed in `crates/app/src/shots.rs`.
