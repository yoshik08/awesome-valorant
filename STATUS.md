# Status

Newest first. What works, how it was tested, what failed, what's next.

## 2027-01-01, evening: clips on the owner's PC (branch `temp/clips`, not released)

Built in the cloud, now run on the owner's PC: RTX 3050 Laptop, driver 566.07, Windows 11. **Still never over the real game.**

| Piece | Tested |
| --- | --- |
| **NVIDIA's chip, asked directly** | on the owner's card with a pretend game: three kills became one clip of 10.6 s, the key's clip 5.7 s. No picture left out, none shown longer than 34 ms at 30 FPS |
| **The chip through Windows**, as AMD and Intel would | the same, on the same NVIDIA card. **AMD's and Intel's own chips: not run** |
| Colours in the file | right, and the recorder's test checks them now. Windows' own thumbnail maker shows the same file with more contrast on this PC; the app's player shows it right |
| Memory, processor and card while recording at 1080p60 | measured, see BASELINE.md: 172 MB, under 5 % of one core, 1 % of the card's 3D part |
| The Clips screen: play, copy, show in folder, favourite, rename, trim, delete | pressed off-screen against the mock with clips recorded today. Copy and Show in folder only write down what they would do there |
| Recording only during a match | the mock's match, with a pretend recorder |
| Finding your kills | **25 clips of the owner's own matches (5 Skirmish, 1 Deathmatch), compared with Riot's details and the game's log: all 61 kills found, none counted twice.** One more kill was from the warm-up of a Deathmatch. Before: 157 frames of somebody else's recording, 156 right |
| Sound: in time with the picture | a click through Windows' encoder and decoder comes out where it went in |
| MP4: parts, several sound tracks, trimming, notes inside | unit tests, and ffmpeg without a complaint |
| Riot's details: clutch, knife, first blood, clocks that are off, a teammate's kills | made-up details only |
| The game's own sound | is in every one of the 25 clips, loud. Whether it is in step with the picture nobody has said yet |
| **Valorant itself** | recorded on 2027-01-01 for 50 minutes: 60 FPS, 9 of 19,675 pictures late. The app took 261 MB instead of 88, and 12 % of one core instead of 4. **Valorant's FPS with clips on and off: not measured** |
| Round borders from the game's log | worked out on that day's log, and tested with a made-up one. **Not yet tried during a match**: whether the game writes its lines at once is unknown |
| Windows 10 (the monitor instead of the window) | not run |

Found and mended on the way: NVIDIA's "spatial AQ" took 126 MB and most of the 3D part, so only the quality "Best" has it. After renaming or trimming, Escape reached nobody.

Next: a few more Skirmish rounds and a normal match, for the round borders, clutches and aces. Settings › Diagnostics says how late the log's lines came ("round 3 ended 400 ms ago"). Settings › Clips shows the chip, the memory and what was left out. Compare Valorant's own FPS graph with Clips on and off.

**Less memory in the background** (same evening, mock and a pretend game only): numbers in BASELINE.md. On the way a crash turned up: a second after a recording the whole program could end, because Windows unloads its capture library while one of its threads still runs in it. In the recorder's test 3 of 3 times, 0 of 5 since the library is kept loaded; in the app it was never seen. Not tried yet: all of this during a real match.

When it is released: SexyVal's README still says "no screen reading", which is true for 4.0.0 and not for the version with clips.

## 2026-12-30, evening: 1.0.0, and SexyVal 4.0.0

Released: Awesome Valorant 1.0.0 here, and the same code as SexyVal 4.0.0 (`tools/edition.mjs`) for everyone who has SexyVal on Windows.

| Piece | Tested |
| --- | --- |
| Real Riot account: store, wallet, collection, loadout, missions, mastery, career, MMR, friends | read on the owner's PC; a real Skirmish on Live, with ranks and form. Party actions, Apply and Activate were never pressed for real |
| SexyVal's real data comes along | on the owner's PC, SexyVal's files unchanged |
| SexyVal 3.0.1 updates itself to 4.0.0 | `.github/workflows/upgrade-test.yml`: the real 3.0.1 on a clean Windows, by its own updater and by hand |
| Installer | installed on the owner's PC |
| Overlays over the real game, Stretch, Boost, launch at startup, WARP, /val with a real account | **not confirmed yet**. All of these act only when switched on |

## 2026-12-30: on the owner's PC, against the mock

Everything here ran on Windows 11 on the owner's own PC, off-screen and muted, with the mock Riot server. This part was mock only.

| Piece | State | Tested |
| --- | --- | --- |
| Moving over from SexyVal: settings, accounts list, history, watchlist, spending, presets, /val link, backups' content, matches, pictures | works, **waits for the owner's yes on real data** (`sv_core::pc::REAL`) | 7 tests; a real start next to a mock SexyVal profile, whose folder stayed the same byte for byte. Saved Riot sign-ins don't come along |
| Tray: icon, dark menu, click, close to tray, start hidden | works | seen and used on the owner's taskbar |
| Keyboard: Tab reaches every control and scrolls it into sight, Enter and Space press it, dialogs keep it inside | works | walked through ten screens |
| Overlays: map and side, match found, ranks in agent select, on the loading screen and on Tab, samples, "Force close" | works | seen on the owner's screen without taking focus; **never over the real game** |
| Lineups: all 2,766 of Blitz.gg's, by agent, map, ability or word; links to two other sites | works | real lists. Blitz has none for Summit, Miks and Hush |
| Every skin's picture saved ahead of time (96 MB), price list of today (689 skins) | works | a fresh folder filled itself; waits while Valorant runs |
| MMR: right for players who climbed, a likely range, what climbing takes | works | 600 made-up careers; **never checked against real ones** |
| Installer (12.7 MB), and an uninstall that undoes Stretch and Boost | built by `node tools/dist.mjs` | **never installed** |
| Stretch, Boost, launch at startup, WARP | **dry run only** | tests against a pretend Windows |

Not built: Riot's hidden web page as a second way when the silent sign-in is answered with a check page.

## Stability, tried on the owner's PC against the mock (2026-12-30)

| What was broken on purpose | What happened |
| --- | --- |
| Every Riot answer: 401, 403, 429, 500, no answer, cut connection, empty, cut-off JSON | no crash; the saved store stays; each screen says what is wrong; all back within seconds once Riot answers again |
| All JSON files cut in half, or emptied | no crash; settings, store history, bundles and prices come back from the vault; the damaged files are kept |
| All files locked for the first 14 seconds; a data folder that can't be written (stands in for a full disk) | no crash; nothing lost; no half-written file left |
| 4,800 random presses, wheel turns and keys | no crash |
| Killed 8 times while saving | 0 of 3,352 files damaged |
| The Riot Client gone in the middle of a match | waits, and is back when it is |
| Frozen for 40 seconds in the middle of a clip (stands in for sleep) | goes on where it was |

Not tried yet: a real full disk, real sleep and wake, a real cut of the internet (not wanted on this PC), the real Riot Client.

## 2026-12-29, night: Linux session. Vault, Stretch and Boost

Worked on Linux. **The app also runs there under Wine** (`tools/linux/`: `setup.sh` once, then `lint.sh`, `test.sh`, `see.sh`), so screens could be looked at and clicked through against the mock. That isn't Windows: "seen in Wine" below still means **screen not seen yet** on the owner's PC.

| Piece | Built | Tested |
| --- | --- | --- |
| Data & Recovery: vault, versions, restore, export, import, monthly tip | yes | unit tests on Windows (GitHub) and Wine; every button on the mock in Wine. **Screen not seen yet** |
| Stretch: display mode while Valorant runs, Valorant's settings file, native while alt-tabbed, back after a crash | yes, **dry run only** | 10 tests against a pretend Windows; on the mock in Wine. **Screen not seen yet**. Never changed a real display |
| Boost: ten Windows settings with a journal, the elevated task, the graphics preset | yes, **dry run only** | 8 tests against a pretend Windows. **Screen not seen yet**. Never changed a real setting, never asked for an administrator |
| Network: store proxy (direct, fallback, proxy only), test, sync status of every account, Sync now | yes | tests with a small SOCKS5 proxy of their own; on the mock in Wine. **Screen not seen yet** |
| Cloudflare WARP in the sidebar: state, on and off, its installer | yes, **only its state** outside the mock | 6 tests against a pretend PC. **Row not seen yet**. Never touched a real WARP |
| Performance: lightweight mode (animations off, lower priority, background work waits), this app's processor and memory | yes | on the mock in Wine. **Screen not seen yet**. The effect on a real game was never measured |
| General: notifications, poll rate, history queue, platform, app icon (tray and window), Riot connection facts, Refresh now, mock controls | yes | every menu clicked on the mock in Wine. **Screen not seen yet** |
| Launch at startup | written, **switched off** until the owner's yes: the row says "Not yet" | a test that it leaves Windows' list alone |
| Diagnostics: Riot's last answers, new fields, the log, all without secrets | yes | unit tests; on the mock in Wine. **Screen not seen yet** |
| Tray menu: the overlay's switch, connection in the tip, a click shows or hides | yes | **never seen**: checks run without an icon |
| Updates: looks every four hours, downloads, checks every byte, installs at a quiet moment or when asked, comes back to the same place | yes, **no place to get updates from yet** and the installer is never started: that waits for the first release | 4 + 3 tests; the whole way with SexyVal's fake update server in Wine |
| What's new, once after an update | yes, from `CHANGELOG.md` inside the app | tests; seen in Wine. **Screen not seen yet** |
| Start hidden in the tray, without touching the graphics card (`--hidden`, or an update that found it there) | yes | in Wine; a second copy brings the window up |
| The window remembers its place and size; Back goes through every screen, to the same tab and position; the app opens on Live as SexyVal does | yes | in Wine; position on two monitors never tried |
| Price source: your HenrikDev key and its store offers, names for skins valorant-api.com doesn't know yet, the wiki's prices read again for each game version | yes | unit tests; no key, a refused one, a good one and a brand-new bundle on the mock in Wine. **Screen not seen yet**. The real HenrikDev and the wiki were never asked |
| Your match history grows by itself: a minute and a half after a match and every quarter of an hour, once Valorant is closed | yes | on the mock |
| "Instant updates": the Riot Client's own event socket wakes the Live screen; polling stays underneath | yes | frame tests; connected to the mock's socket. The real Riot Client was never asked |
| Live: "Estimated MMR" in an opened row, "Enemy ranks" on a window from 1500 × 860, "Loadout and skins" | yes | unit tests; on the mock in Wine. **Not seen yet** |
| Skin videos in full screen (button or F, Esc leaves), the big play button while Data saver holds a clip back | yes | unit test only: videos don't play in Wine. **Not seen yet** |
| A click on a name copies it on every screen; Collection says how old a saved copy is; "Clear" after a phone wasn't added | yes | on the mock. **Not seen yet** |
| Agent select on a window from 1500 × 860: your team as portrait cards | yes | on the mock in Wine; the portraits come from valorant-api.com and were never seen. The lock-in animation isn't there. **Not seen yet** |
| Ranks and last five of players seen before show at once after a start; older matches in Career appear one after another; an open Career or Agent Mastery screen updates by itself after a match | yes | unit tests; on the mock in Wine; never after a real match |

**Still missing** (2 rows in `PARITY.md`, one thing): the "New version on GitHub" button. There is no place for versions yet.

**The Windows job is green** since 5be6545, the last time for 75c7c4d: format, lint and 314 tests on a real Windows machine; one test is skipped there because it needs that day's lists from valorant-api.com (`tools/record-catalog.mjs`), as it always said.

`sv_core::pc::REAL` is `false`: until the owner says yes, displays are only read, Boost's commands go to a pretend Windows and Valorant's own files are left alone. The tabs say so.

## 2026-12-29, evening: overlays and search done; vault, Stretch and Boost half done

Committed and tested on the mock (227 tests at ee6ffe3): the overlays (map and side, match found, ranks in agent select, while loading and on Tab), Ctrl+K, the account switcher, connection health, the "Sign-in needed" box. Hold Tab was only simulated: the key is never read on the mock. Nobody has seen an overlay over the real game.

**In the tree, but never compiled as a whole** (work stopped because the owner was playing):

- Data vault: `crates/core/src/vault.rs` (its 6 tests passed), `crates/core/tests/vault_restore.rs` (never run), `crates/app/src/recovery.rs` and its hooks in `backend.rs`, `main.rs`, `settings.rs`, `shell.rs`, `pill.rs`, `shots.rs` (never compiled, screen never seen).
- Stretch and Boost: only the rules, `crates/shared/src/stretch.rs` and `boost.rs` (never compiled). Missing: the runner in sv-core (display modes, registry, services, elevated task, watchdog), always dry-run on the mock, and both Settings tabs.

Next: compile and test the above, then Settings › Performance, Stretch, Boost, Network (store proxy, sync status, WARP), Diagnostics, the rest of General, updates and What's new, price sources, the Riot Client's event socket, hidden start, the match archive after a match, the MMR chip on Live, full-screen video.

## 2026-12-29, late: every sidebar screen exists

All **mock only**. The logic of each was compared with SexyVal's own code on the same data (`tools/record-*.mjs`, `crates/shared/tests`), the screens looked at in screenshots.

| Screen | Built | Notes |
| --- | --- | --- |
| Career, players, match details, rounds, lifetime, people you met | yes | opens from Live too |
| MMR: solo, team, squad, insights, export | yes | same numbers as SexyVal on 60 matches |
| Store: past bundles, history calendar, watchlist, spending, other accounts' stores | yes | Riot's own purchase page only against a stand-in |
| Loadout: skins, levels, variants, buddies, player, presets, Apply | yes | Apply written to the mock only |
| Missions and passes, Agent Mastery | yes | |
| Party and queue, friends, leaderboard, agents, maps, weapons | yes | |
| Lineups: Blitz library with clips, your own | yes | Blitz's public files are read for real |
| Replays on the minimap, ults from `.vrf` files | yes | the file reader was tried on a made-up file only; playback takes about 31 % of one core |

Windows notifications (watchlist, new bundle, friends) are sent from the tray icon. **Nobody has seen one yet**: checks run without an icon.

Not built: the overlays (agent select, match found, ranks, hold Tab), Ctrl+K, account switcher, connection health, What's new, updates, Settings › Data & Recovery, Performance, Stretch, Boost, Diagnostics and part of Overlays and Network, the match archive, price list updates and HenrikDev prices, the Riot Client's event socket, starting hidden at login, the MMR chip on Live, full-screen video.

## 2026-12-29, night: the Live screen, first part

| Piece | Built | Tested on the mock |
| --- | --- | --- |
| Follows the game: closed, menus, queue, agent select, match; one look a second in queue and agent select | yes | a whole mock match, off-screen |
| Both teams: agent, Riot ID, level, picking or locked, rank, peak with its act, parties | yes | 10 of 10 named and ranked 2.5 s into the match; side by side with 21 and 22 |
| Map, mode, queue, timer, starting side, opponents' locks until Riot gives their ids, RR penalty | yes | same; the penalty and party marks in unit tests only |
| "Too many requests" and Riot being down: what is known stays, retried later, said once | yes | faults injected in the mock: all 10 ranks there afterwards |
| Last five matches (menus and every row) and most-played agents; matches kept on disk, about 4 KB each | yes | side by side with 22; a 429 in the middle fills in afterwards |
| SV Score with its parts in a tooltip | yes | equal to SexyVal’s own code on the same matches for all 8 players that had all five loaded |
| Click a name or Copy names | yes | not clicked in a check yet |

169 tests pass, lint is clean. 90 MB private with a match open, 3.4 % of one core while it is on screen.

Not built: the estimated Tracker Score, opening a player, Compact/Detailed, "met before", the five cards of agent select on tall windows, the Riot Client's event socket (a match is found by looking, within a second in queue), the full request limiter (rank reads are limited to four at once and pause for 10 s after a 429). The Tracker Score estimate needs the kills of every round, which saved matches leave out.

## 2026-12-29, evening: tray, close to tray, one copy

Built, tested on the mock off-screen: closing the window keeps the app in the tray at **21 MB private and 0.00 % of a core** (three trips there and back; 109 to 114 MB with the window, same screen as before). A second copy on the same data asks the first to show itself and leaves. Switch in Settings › General. 157 tests pass, lint is clean.

**Not seen by anyone yet:** the real icon beside the clock, its menu (Show, Quit) and a click on it; checks run without an icon. Not built: the menu's overlay switch (the overlay doesn't work by itself yet), connection text in the tooltip, starting hidden at login. A window opened from the tray keeps its screen, not its scroll position or filters.

Next: opening a player, Career, round analysis (estimated Tracker Score); then store sync, archive, vault.

## 2026-12-29, later: phase 2 started, the cache is in

The owner said go ("copy the whole cache over, start with saved clips, slowly go over and complete the port"). Still **mock only**: nothing has touched the real account.

| Piece | Built | Tested on the mock |
| --- | --- | --- |
| Saved clips: hover and big player share one download, kept only when whole | yes | first frame 1.1 to 1.3 s from the internet, 0.2 to 0.25 s again, 0.4 s right after a start, 0.14 s in the sheet; plays with the internet cut |
| One size limit: half videos, a quarter pictures, a quarter data; oldest use goes first | yes | 64 MB limit, four clips watched: 31 MB of videos kept |
| Last store and what you own, shown at once and offline ("Saved store, fetched …") | yes | restart with nobody signed in and no internet: there in 0.45 s |
| A half answer from Riot never replaces a good store; failures in plain words, said once | yes | unit tests |
| Settings › General: Offline cache, Skin videos | yes | screenshots; clear one, clear all |
| Catalog built from valorant-api.com, checked every six hours, rebuilt on a new version, after three days, or when the store sells an unknown skin | yes | **every field of all 1,401 skins and the rest equal to SexyVal's own code on the same data**; brand-new folder to a full store in 1.1 s; cleared and rebuilt |

155 tests pass (one more needs `node tools/record-catalog.mjs` first), lint is clean.

Not done in this slice: "Refresh now" (it refreshes profile, missions and loadout, which don't exist here yet), saved Career, match and player data (come with their screens), the wait for the Riot Client's account is tested only on the mock.

## 2026-12-29: phases 0 and 1 done, gate 1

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
- Hover previews streamed every time. Solved by the clip store above.
- Video: 212 MB against a target of 200, and the first clip after a start takes about half a second longer than in SexyVal.
- Tray after a video: 65 MB against 60.

### Missing on the screens that exist
Watch button, full-screen video, the picture growing out of its tile, Past bundles, History, Spending, Ctrl+K search, the WARP row, account switcher, the Beta mark, price source settings. The app never pretends: unbuilt screens say so.

## How to run it

Mock only: `node tools/run.mjs --show` (needs `cargo build --release -p awesome-valorant`, `cargo build --profile fast -p fake-val` and the reference build in `.ref`). Without `--show` it stays off-screen. Steps for scripts are listed in `crates/app/src/shots.rs`.
