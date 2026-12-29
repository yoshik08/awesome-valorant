# Baseline: SexyVal 3.0.1 (Electron) next to Awesome Valorant (Rust)

Measured on the owner's PC on 2026-12-29: Ryzen 7 7435HS, 17 GB, RTX 3050 Laptop (driver 566.07), 1920×1080 at 180 Hz, Windows 11, Valorant closed, the owner's own SexyVal running in the background.

Medians, with the lowest and highest in brackets. **Private memory of every process the app started**, read from outside. CPU is in % of *one* core (the PC has 16 threads: divide by 16 for Task Manager's number).

| | SexyVal 3.0.1 (5 runs) | Awesome Valorant (7 runs) | Target |
| --- | --- | --- | --- |
| Start until the store shows all its pictures | 1.60 s (1.57 to 1.62) | **0.56 s** (0.53 to 0.62) | faster |
| Store → Collection with pictures | 50 ms (43 to 61) | **27 ms** (22 to 30) | faster |
| Memory, store | 346 MB (320 to 356) | **96 MB** (92 to 97) | 120 |
| Memory, collection after scrolling | 355 MB (349 to 360) | **112 MB** (109 to 115) | 120 |
| Memory, skin video playing | 528 MB (504 to 551) | **212 MB** (211 to 217) | 200, **missed** |
| Memory, in the tray (after a video) | 480 MB (380 to 526) | **65 MB** (59 to 79) | 60, **missed after a video**; 57 without one (1 run) |
| CPU, store, nothing happening | 3.3 % (2.2 to 6.2) | 2.2 % (1.1 to 3.3) | |
| CPU, video playing | 43 % (36 to 51) | **28 %** (24 to 38) | |
| CPU, tray | 3.8 % (3.0 to 4.3) | **0.0 %** (0.0 to 0.3) | about 0 |
| Scrolling the collection: frame time, median / 95 % / worst | 5.6 / 10.8 / 16.8 ms | 5.6 / **6.0** / **7.7** ms | no visible stutter |
| First frame of a clip after opening a skin | **1.19 s** (1.06 to 1.77) | 1.68 s (1.21 to 1.87), **slower** | faster |
| Processes | 4 to 5 | 1 | |
| Installed size | 315 MB | 36 MB (one exe, no installer yet) | |
| Download | 108 MB | about 9 MB (exe compressed, no installer yet) | 40 |

The owner's installed SexyVal with the real account, looked at once (read only, Valorant closed): 394 MB across 6 processes.

## What the numbers don't say

- **Awesome Valorant does far less so far.** No live loop, no history, no other screens. Its memory will grow in phases 2 and 3; these numbers show how much room there is, not where it ends.
- Electron ran its mock server inside its own main process; ours ran apart and isn't counted. That is worth some megabytes in Electron's column.
- Electron's window was on screen by one pixel, ours off-screen. Both drew at full speed.
- "Start" for SexyVal includes one click from Live to Store: it opens on Live, we open on the store.
- The clip came from Riot's server over the owner's connection. Ours is slow only the first time after a start, while Windows loads its video parts (about 0.4 s): later clips show in about 0.2 s from disk and 0.6 s from Riot. SexyVal is warmed up by its hover previews, which we don't have yet.
- The tray was measured by closing the window from the check script. There is no tray icon yet.
- The Rust runs used the release build with the check hooks; the shipping build leaves those out.
- Two more Electron runs were thrown away: the harness asked for the store before the page was up.
- Not measured yet: the other main screens (ours don't exist), a clip in a maximized window (larger frames, more memory), anything while Valorant runs.

## How to repeat it

1. `.ref/sexyval-3.0.1`: clone at `v3.0.1`, `npm ci`, `npm run build`. Warm data: a profile from its mock screenshot run in `scratch/shot-a/profile`.
2. `cargo build --release -p awesome-valorant --features shots` and `cargo build --profile fast -p fake-val`.
3. `node tools/measure.mjs electron 1` and `node tools/measure.mjs rust 1 --exe <the release exe>`, in turns, at least 5 times, with nothing else running. Each run gets a fresh copy of the same data.
4. `node tools/summary.mjs <results.jsonl>`.

Each run: start, store with pictures, 3 s rest, 4 s of measuring; collection, 25 wheel notches 60 ms apart; search "Reaver Vandal", open it, wait for the first frame, 2.5 s, 4 s of measuring; close; to the tray, 4 to 6 s rest, 6 s of measuring.
