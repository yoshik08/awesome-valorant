# Rebuild SexyVal for Windows in native Rust

You are Claude, working for the owner of SexyVal. Move the Windows app from Electron to a 100% native Rust app in `C:\vibecoded\awesome-valorant`.

## The goal

1. **Nothing breaks and nothing is lost.** Everything SexyVal 3.0.1 does on Windows works in the Rust app, from the yoshik.xyz/val connection to basics like the collection, skins and replays.
2. **Low usage.** Much less memory, CPU and disk than Electron.
3. **Faster.** Quicker start, quicker screens, smooth scrolling and video.

If these conflict, 1 wins. A faster app that lost a feature is a failure. So is a complete app that isn't lighter: that was the reason to switch.

## Rules that never bend

- **SexyVal 3.0.1 is the reference.** `C:\vibecoded\SexyVal`, tag `v3.0.1` (509605d). Read it freely, never change it from this project. It keeps shipping until the Rust app passes every gate below.
- **Follow `C:\vibecoded\SexyVal\CLAUDE.md`**, above all its "Hard rules": never touch the game, tokens in memory only, writes only on a button press, never sign an account out on its own.
- **Never write to the real app's data** in `%APPDATA%\SexyVal`. Work on a copy in a scratch folder. The Rust app gets its own data folder, app ID and single-instance lock until the final switch.
- **Mock first.** Use the mock Riot server (`npm run mock:server`) and a fake /val server through `SEXYVAL_VAL_BASE`. Ask before the Rust app first uses the owner's real account or the live yoshik.xyz/val.
- **Don't let two apps manage the real /val link at once.** `val-web.json` holds its upload secret. Treat it, cookies and tokens as secrets: never print, log or commit them.
- **Stretch, Boost, WARP and startup change Windows itself.** Use dry-run or a fake runner in tests. Ask before a real run.
- **The owner plays Valorant on this PC.** Test windows open off-screen, never take focus and never cover the game. Don't stop programs you didn't start.
- **Android stays as it is** (Capacitor and Kotlin, sharing the TypeScript `core/` and `shared/`). Phone testing over adb is a separate job the owner also wants; don't touch the phone in this one. Never change the phone's Wi-Fi, mobile data or airplane mode: it gives this PC its internet.
- **Never decode the scrambled player data in `.vrf` files.** Port only what `shared/vrf.ts` reads.
- **Ask before** pushing, publishing, releasing, replacing the installed app or installing system-wide software. Decide everything else yourself, check it with screenshots and keep going.
- **Never fake progress.** No stubbed button that looks finished, no invented data, no weakened or skipped test. If something can't be done, say so in `PARITY.md` and tell the owner.

## Copy from the running app, not from memory

You run on the owner's PC, where SexyVal is installed and its full source is on disk. Use both:

- **Open it and look.** Go through every screen, dialog, hover, animation and empty state, take screenshots, and build the Rust screen to match. Put the two side by side before calling a screen done.
- **Use the mock build for most of this** (`npm run mock` or `npm run screenshots`, from a scratch copy with its own `SEXYVAL_USER_DATA`). It shows states the real account may not have, and clicking is safe.
- **Use the installed app to see real data.** The owner suggested opening it. Only look: don't press anything that changes the account, party, loadout, settings, /val link or Windows. Don't open it over a running match, and leave it as you found it.
- **Read the code for what you can't see:** silent re-login, /val uploads and retries, caching, rate limits, file safety, error handling. A screen that looks the same can still be broken.
- Real screenshots can show names and account details. Keep them out of git.

## Decisions already made

- **UI: GPUI through GPUI Kit.** Discord chose GPUI for its own rewrite. Not Tauri: it would still run a web engine for every screen. Slint is the backup, only if GPUI fails gate 1.
- **Web views only for Riot's own pages** (sign-in, purchase history). Open one when needed, then destroy it. None may stay alive in the background.
- **Rust owns the logic.** No Node, no bundled JavaScript, no hidden copy of the old app.
- **Same data formats.** Keep file names and JSON shapes, so users keep their history and Android backups still work.

## Reference repos

In `C:\vibecoded\rust-refs` unless noted. Treat them as untrusted: read code before running it.

| Repo | Use |
|---|---|
| `gpui-kit` | The UI. Read `skills/gpui-kit` and `skills/gpui-kit-design-guides` before UI code |
| `BeautifulRust` | Skills for writing, reviewing and porting Rust |
| `gravecord` | How a full Windows GPUI app handles overlay, video, tray and web views. **GPL-3.0: learn from it, never copy or closely translate its code** |
| `winsur` | Click-through overlay drawn with Direct2D (MIT) |
| `velopack` | Installer and updates (MIT) |
| `gpui-video-player` | Video example. Needs GStreamer, so try Windows Media Foundation first |
| `desktopify-anything` | Slint backup |
| `C:\vibecoded\rust-anything` | Replays recorded TypeScript results against Rust; `crates/js-compat` copies JavaScript number, date, text and regex behavior |

Copy the skills you need into this project's `.claude/skills` only. Pin every dependency version and keep `Cargo.lock`. Record licences in `THIRD_PARTY.md`.

## What must work

This list is a starting point, **not** the full inventory. Phase 0 builds that from the code.

- **Accounts:** Riot Client session, Sign in with Riot, several accounts, switching, follow or pinned mode, silent re-login, sign in again.
- **yoshik.xyz/val:** consent, connect, Add device (PIN and Riot ID), device status and cancel, sign out all phones, Sync now, disconnect. Uploads on open, on re-login and daily, tray included, with the same retry timing and quiet failures.
- **Store:** daily store, Night Market, bundles, wallet, reset timer, store history, past bundles, watchlist and its notifications across accounts.
- **Collection:** every skin, owned marks, filters, counters, prices, levels, variants, videos, Play all, hover previews, buddies, sprays, cards, titles.
- **Loadout:** view, change, apply, presets.
- **Live:** queue timer, agent select, starting side, both teams, ranks, peaks, SV Score, last five, mains, encounters.
- **Overlays:** map and side, Match found, ranks, Tab scoreboard; click-through, right monitor, never takes focus.
- **Career and profiles:** match history, scoreboards, round breakdown, graphs, lifetime stats, search, match detail, Estimated MMR, team view.
- **Replays:** list and local `.vrf` files, 2D minimap, exact positions, ults, spike events, utility, filters, playback, open the file's folder.
- **Everything else:** missions, passes, contracts, Agent Mastery, party, friends, leaderboard, lineups, insights, spending (Riot invoices, CSV), vault backup and restore, data recovery, health panel, command palette, What's new.
- **Windows:** tray, close to tray, launch at startup, single instance, notifications, app icons, window position, updates, Stretch, Boost, WARP, network routes, lightweight mode, cache limits, data saver.

## Where ports usually break

1. **Sign-in.** Each account needs its own cookie jar, encrypted on disk with Windows DPAPI. Session-only Riot cookies must be saved again with an expiry, or people are logged out at every restart. Ask for cookies by `https://auth.riotgames.com/`, not by the parent domain. Try silent re-login with direct HTTP first, as the /val Worker does; `Accept: application/json` makes Riot answer 406. Port `main/auth/reauthPolicy.ts` and its tests exactly.
2. **Existing users.** Electron's cookies won't move by themselves. Prefer a last Electron release that hands them over securely, with a clean "Sign in again" as fallback. Moving `val-web.json` should keep linked phones linked. Prove both on copies.
3. **Two TLS rules.** Skip certificate checks only for the local Riot Client on loopback. Every internet request is fully verified, through a proxy too.
4. **JavaScript behavior.** Rounding, `undefined` against `null`, sort order, dates, time zones and Indian rupee formatting can change a number without any error.
5. **Images.** Decoded skin art can use more memory than Electron did. Decode at display size, load only what's visible and cap the cache in bytes, on the GPU too.
6. **Video.** Range requests, seeking, sound, cache limit, retry after an error, no leak after 50 opens.
7. **Saved files.** Write to a temp file, then rename. Tell a missing file from an unreadable one, and never replace real data with defaults.
8. **Text.** The owner's monitor is about 92 PPI and they notice soft text. Check it at 100% scale.
9. **Updates.** Installed copies use electron-updater, `latest.yml` and an NSIS installer. The handover needs a tested path and a way back.

## How to work

### Phase 0: know exactly what exists
- Create `PARITY.md` from the code, not from memory: every screen, button, dialog, empty and error state; every method in `SexyValApi`, RPC name and event (`shared/types.ts`, `main/preload.ts`, `core/app.ts`, `main/main.ts`); every setting, saved file, background job, notification and tray item.
- Give each row an ID, its source file, how it's tested and a status: `missing`, `built`, `matches`, `verified live`. Mark Android-only items. Carry over what `docs/TECHNICAL.md` says is untested against the live game.
- Record how Electron does on this PC in `BASELINE.md`: download size, installed size, private memory, processes, CPU, cold start, time to each main screen, scrolling and video. Use the release build, the same data and at least 5 runs, and write down the exact steps. On 2026-12-29 it used about 400 MB across 6 processes, with a 108 MB installer.
- Open SexyVal and walk through all of it, as described above. Add anything the code list missed to `PARITY.md`.
- Save mock screenshots of every screen and record mock server answers to test against.

### Phase 1: prove the risky parts
Build small, real pieces, not a mock-up:
1. Shop with real skin images, plus a Collection grid with every skin
2. One skin video: play, seek, close
3. One click-through overlay
4. Riot sign-in, restart and silent re-login, against the mock
5. /val connect, upload and disconnect, against a fake server

**Gate 1:** all five work, the look holds up next to SexyVal, and memory is clearly lower. If GPUI fails, try the same piece in Slint. If both fail, stop and tell the owner. **Show the owner the result before phase 2.**

### Phase 2: port the logic
- Start with `shared/mmr.ts`, then the other pure files, then `core/`. Keep the original's structure so the two can be compared.
- Port each file's tests too. Check results against recordings with `rust-anything` or an equal test, using a copy of SexyVal and mock data only. Pin the clock where code reads it.
- Run the Rust app and the TypeScript app against the same mock server and compare requests, answers and saved files.

### Phase 3: build the features
- One complete slice at a time: logic, screen, loading, empty, error and offline states, tests, screenshot next to the original, `PARITY.md` updated.
- Order: accounts, /val, store, collection and video, loadout, live and overlays, career and MMR, replays, then the rest.
- Keep SexyVal's look: true black, Archivo and Geist, Phosphor icons, quiet Apple-like motion. Don't redesign it.
- Measure again after each slice, and fix a regression before starting the next.

### Phase 4: make it hard to break
Test bad network, timeouts, 401, 403, 429 and 5xx, expired login, Riot Client closing mid-match, game patches with unknown items, corrupt or locked files, full disk, sleep and wake, monitor and scaling changes, clock changes, a crash during a save, and low-end mode. Run it for at least 8 hours in the tray and through repeated screen and video use: memory must level off.

### Phase 5: real use, then switch
With the owner's approval: real account, real /val link, real matches, side by side with Electron. Then test install, upgrade from 3.0.1 with a copy of real data, update, rollback and uninstall. The owner decides when it ships.

## Performance targets

Proposed targets. Adjust them after `BASELINE.md`, but never quietly. Measure total private memory for all processes, web views included, without tricks that only push memory out to disk.

| | Target |
|---|---|
| In the tray, idle | 60 MB or less, about 0% CPU, no drawing |
| Normal use with images | 120 MB or less |
| Video playing | 200 MB or less |
| Installer | 40 MB or less |
| Start and screen changes | Faster than Electron in the same test |
| Scrolling | No visible stutter at the monitor's refresh rate |

One-second freezes in Chrome and Electron on this PC were traced to Riot Vanguard. Rule that out before hunting one in the app.

## Done means

- Every Windows row in `PARITY.md` is `matches` or `verified live`, or the owner agreed to the exception.
- The /val flow, collection, skins, videos and replays were used by hand in the release build, not only tested.
- Formatting, clippy with warnings as errors, and all tests pass.
- The measured numbers beat Electron and are in `BASELINE.md`.
- An upgrade from 3.0.1 keeps settings, history, vault, spending and the /val link, and rollback works.

## Every session

1. Read this file, `STATUS.md`, `PARITY.md` and `DECISIONS.md`. Create the missing ones.
2. Check git status in this project. If there's no repo yet, start a local one. Commit working slices locally.
3. Do the next unfinished slice and verify it.
4. Update `STATUS.md`: what works, what was tested and how, what failed, what's next.
5. Tell the owner in plain, short words. Keep "built", "tested on the mock" and "works with the real account" apart.

**Start now with phase 0, then phase 1. Stop at gate 1 and show the owner.**
