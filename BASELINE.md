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

## Again with everything built (2026-12-30, 5 runs each, median with lowest and highest)

| | SexyVal 3.0.1 | Awesome Valorant | Target |
| --- | --- | --- | --- |
| Start until the store shows its pictures | 1.30 s (1.29 to 1.48) | **0.45 s** (0.43 to 0.46) | faster |
| Store → Collection | 42 ms (42 to 61) | **31 ms** | faster |
| Memory, store | 360 MB | **94 MB** | 120 |
| Memory, collection after scrolling | 366 MB | **107 MB** | 120 |
| Memory, skin video playing | 534 MB | **204 MB** (198 to 205) | 200, **missed by a hair** |
| Memory, in the tray after a video | 487 MB | **85 MB** | 60, **missed**; 40 without a video |
| CPU, video playing | 38.4 % | **28.6 %** | |
| CPU, tray | 3.0 % | **0.8 %** | about 0 |
| First frame of a clip | **0.65 s** (0.62 to 0.94) | 1.06 s (0.92 to 1.92), before the fixes below | faster |
| Installer | 108 MB | **12.7 MB** | 40 |

- After these runs clips were made to start sooner: a saved one shows after 0.2 s, a new one after 0.3 to 0.5 s, the first one after a start after 0.8 to 1.1 s, while Windows loads its video parts.
- About 25 MB of the memory after a clip are the graphics driver's. It keeps them until the program ends, whatever the program lets go of.
- 52 clips opened and closed: levels off at 128 to 131 MB between clips, 205 to 219 while switching once a second. Six walks through every screen: level at 131 MB.

## Recording clips (2027-01-01)

Same PC, on mains power, Valorant closed. A pretend game of 1920x1080 in a process of its own, with moving noise that is as hard to encode as a game. Recorded at 1080p and 60 FPS, quality High (20 Mbit/s), looking for kills four times a second, silence as its sound. Measured for 16 to 20 seconds after the last 30 seconds lay in memory. Only the recorder counts here: in the app it comes on top. Median of 3 runs, with lowest and highest.

| | NVIDIA's driver directly (the default here) | Through Windows (AMD's and Intel's way, on this NVIDIA card) |
| --- | --- | --- |
| Memory, private | 172 MB (171 to 177), about 76 of it the clip | 172 MB (172 to 172), about 76 of it the clip |
| Processor, % of one core | 4.7 % (3.3 to 4.9) | 4.4 % (3.3 to 4.9) |
| Card, 3D part, this process | 1.0 % (0.9 to 1.0) | 0.9 % (0.9 to 1.0) |
| Card, video encoder, this process | 17.8 % (17.4 to 18.1) | 17.4 % (17.2 to 18.2) |
| Pictures a second / left out | 60.0 / 0 | 60.0 / 0 |

- With "spatial AQ", as it was at first (1 run): 296 MB, 5.9 % of one core, 4.5 % of the 3D part. Now only the quality "Best" has it.
- The card ran at 600 to 1,200 MHz, as it does when nothing is played. With a game it runs faster, so the parts in % are smaller then.
- **Not measured: anything while Valorant runs**, its FPS above all. AMD's and Intel's own chips neither.
- Again: `AV_RECORD=1 AV_RECORD_COST=16 cargo test --release -p sv-recorder --test record -- what_recording_takes --exact --nocapture` (`AV_RECORD=windows` for the other way). The card's parts come from Windows' counter `\GPU Engine(pid_*)\Utilization Percentage`.

## In the background (2027-01-01, evening)

The same PC, the mock, Valorant closed, the window at 1280x800. "In RAM" is what Task Manager shows (the private part of the working set); "private" is everything the program has reserved, and the number the targets are about.

| | Private, before | Private, now | In RAM, before | In RAM, now |
| --- | --- | --- | --- | --- |
| In the tray during a match, both overlays used | 43 MB (1 run) | **28 MB** (3 runs, 28 each) | 20 MB | **11 MB** (11 to 12) |
| In the tray after every screen was open, 70 s later (before: 17 s later) | 48 MB | 44 MB | 37 MB | **16 to 19 MB** |
| In the tray after two skin videos, 25 s later | not measured again | 30 MB | not measured again | **6 MB** |
| Window open behind another program for over a minute | 113 to 116 MB (2 runs) | 114 MB (5 runs) | 47 to 48 MB | **6 to 11 MB** |
| Only the recorder, a pretend game, its 30 seconds full | 172 MB | 175 MB (1 run) | 112 MB | **89 MB**, 78 of it the clip |

- Only the first row is memory that is really gone: the overlays' drawing library. The others hand unused pages back to Windows, which the target doesn't count.
- Nothing is slower for it. The window comes from the tray in 190 to 260 ms (180 to 230 before). Back in front, its pages are there after 42 to 47 ms, and the slowest frame of a screen change stays within 1 ms: 26 rounds each, without and with, on four screens (collection, career, store and MMR; medians of the slowest frames 7 to 11 ms, MMR 18 to 19). One single frame took 365 ms, while another check ran at the same time in the same folder; it didn't come back in the 18 rounds after that.
- The recorder left out no picture, and wrote 60.0 a second.
- A program started anew in the tray takes 20 MB private and 15 in RAM, but its window then needs 310 to 380 ms.
- **Not measured: any of this during a real match.**

## What the numbers don't say (first runs, 2026-12-29)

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

## Frame times on every screen (2026-12-30, 180 Hz, 1280×800, mock)

One run each, on the same PC, the same steps: `scratch` scripts drive `timed` and `scroll` (`crates/app/src/shots.rs`), `tools/measure-turns.mjs` does the same to SexyVal 3.0.1. Ours redraws everything on every frame while it is measured, which is harder than normal use. All in ms; the median is 5.5 to 5.7 everywhere in both.

25 wheel notches, 60 ms apart (ours: a `fast` build before the last fixes below, which only made it lighter):

| List | Electron 95 % / worst / frames over 16.7 | Rust 95 % / worst / over 16.7 |
| --- | --- | --- |
| Skins | 15.3 / 26.4 / 10 | 5.8 / 7.5 / 0 |
| Loadout | 16.1 / 72.7 / 9 | 5.9 / 10.4 / 0 |
| Mastery | 12.6 / 47.8 / 3 | 6.0 / 13.7 / 0 |
| Career | 11.3 / 22.5 / 3 | 5.9 / 8.1 / 0 |
| MMR | 10.6 / 22.1 / 3 | 6.0 / 7.5 / 0 |
| Hub | 10.6 / 13.6 / 0 | 5.8 / 6.7 / 0 |
| Lineups | 9.0 / 11.7 / 0 | 6.4 / 12.0 / 0 |
| Replays | 10.2 / 73.4 / 3 | 5.8 / 9.4 / 0 |
| Settings | 10.9 / 23.5 / 1 | 5.8 / 9.0 / 0 |
| Cards, past bundles, lifetime, a match | not measured | 5.9 / 11.0 / 0, 5.9 / 6.4 / 0, 5.8 / 7.3 / 0, 7.9 / 9.7 / 0 |

The half second after a screen change, first visit / second visit, slowest frame:

| Screen | Electron | Rust |
| --- | --- | --- |
| Store | 240.9 / 41.2 | under 16.7 / under 16.7 |
| Collection | 96.2 / 29.3 | 18.0 / under 16.7 |
| Loadout | 71.7 / 20.4 | under 16.7 / under 16.7 |
| Missions | 73.5 / 22.5 | under 16.7 / under 16.7 |
| Mastery | 125.9 / 121.5 | 20.5 / 31.6 |
| Career | 110.4 / 35.5 | under 16.7 / under 16.7 |
| MMR | 104.3 / 57.9 | 24.0 / 36.8 |
| Lineups | 67.1 / 37.1 | under 16.7 / 24.7 |
| Replays | 14.5 / 21.7 | under 16.7 / under 16.7 |
| Settings | 50.0 / 15.5 | under 16.7 / under 16.7 |

Opening a skin 28 ms the first time and 6 the second, a match 44 and 17, Ctrl+K 6, full screen video 6, a menu 7. What is left is one frame at the moment of opening; from then on it runs at the display's rate.

Fixed on the way: settings were written on the drawing thread (34 to 62 ms per switch), the collection was sorted anew whenever anything in the app changed (22 ms), and giving memory back could stop the picture for 55 ms while someone was using the app.

