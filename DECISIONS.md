# Decisions

Newest first. Each one says why, so it isn't argued again next session.

## 2027-01-01: clips

- **"No screen reading" became "no memory reading", and says what Clips does** (owner's yes, 2027-01-01). Valorant tells no program about kills while you play, and [Riot blocks memory access for unknown apps](https://support.riotgames.com/en-us/riot/performance/game-memory-access-removed-for-third-party-apps) from October 6, 2026. So the recorder looks at the kill list in its own picture. Off until it is switched on. **Riot hasn't said this is fine:** that page wants the official API to be "the only allowed mechanism for retrieving game data" and doesn't mention recordings.
- **The yellow frame, not your name:** the game frames your own rows, in every language. 156 of 157 real frames were read right, with no false kill in them nor in 5,202 pictures of scenery. A look takes 0.08 ms, four times a second.
- **One clip is one round and one life** (the owner's words: rounds were mixed, and a kill before dying counted with those after). Valorant's own log (`ShooterGame.log`, a text file) says to the millisecond when a round begins and ends; the Riot Client's score comes 5 to 10 seconds later, and a Skirmish round is over by then. Your death ends a streak everywhere. What still got mixed is cut apart after the match by Riot's details, without encoding again. Twelve other open clippers were read: they go by the score, by pauses or by nothing; Segra reads the same log for menus.
- **The recorder runs at normal priority**, and before other programs only when one picture in ten is lost. Crust measured what raised priority takes in Valorant: 3 % of the FPS and 10 % of the slowest ones.
- **Rows of the kill list are matched all together.** Their width wobbles by up to 12 of 1080 lines, more for a single look, and taking each row alone counted one kill twice.
- **Riot's match details have the last word.** They bring clutch, first blood, knife, thrifty and flawless, and throw out a teammate's kills you watched while dead. The two clocks are lined up by the kills themselves. What lay in your folder already is never taken away, only renamed.
- **Nothing is written until a kill.** The last seconds lie in memory, encoded (75 MB for 30 seconds at 1080p60). Full-match recordings would be 6 GB each. Fights far apart in one round become one clip without the walking.
- **H.264, not HEVC or AV1:** Windows plays HEVC only with an add-on from its store, and Discord not everywhere.
- **NVIDIA's driver is asked directly**, as Crust does. On the owner's RTX 3050 that takes as much as the way through Windows, no less (BASELINE.md), so Crust's "a third less" doesn't hold here. It stays because it lets us choose what Windows' way hides, like the next point. Interface 12.2, because the owner's driver is 566.07 and newer ones still speak it.
- **NVIDIA's "spatial AQ" only at the quality "Best".** It gives calm areas more bits, and takes 126 MB of memory and 3.5 points more of the card's 3D part, which the game needs. Measured on the owner's PC, 2027-01-01.
- **No chip, no clips.** The processor never encodes while somebody plays; only GitHub's test machine does it that way.
- **Only the game's window and the game's sound.** No notification, no chat and no music can end up in a clip. On Windows 10 a window can't be recorded without a yellow border, so there it is the monitor, and only while the game is in front.
- **A clip knows what it is:** kills, map and agent lie in the MP4 itself, in a box that players skip. No list that can get lost, and both editions of the app read each other's clips.
- **The MP4 writer is our own**, 500 lines: the index in front without writing the file twice, parts, several sound tracks, and trimming without encoding again.
- **The key is asked for from Windows** (`RegisterHotKey`), during matches only. A hook would see every key you press.
- **Deaths and assists aren't offered.** Medal has them; they would be dozens of clips a match.

## 2026-12-30

- **The installer is NSIS, for this user only**, and takes the switches electron-builder's take (`/S`, `--updated`, `--force-run`), so the updater can start it. It never ends the app by force: it waits, then asks. A new program is put beside the old one first, so a full disk leaves the old one working.
- **Uninstalling puts the PC back first** (`--av-uninstall`): the native display, Valorant's own files, every Boost switch and the start with Windows. Your data stays unless you say otherwise.
- **A clip that is already saved waits for the last one to let go of its memory, one that is downloaded doesn't.** One byte asked from Riot's video server when the store or collection opens makes the connection ahead of the first clip; not with Data saver on.
- **The memory NVIDIA's driver keeps after a clip stays until the app ends** (some 25 MB; nothing of ours holds the device any more). Starting the app anew behind the owner's back in the tray would free it, and isn't worth the risk. Measured on 2027-01-01: the window then also takes 310 to 380 ms to come from the tray instead of 180 to 230, and a few seconds after the window is gone the driver has let go of most of it anyway.

- **Settings are written by a thread of their own**, several changes in a row as one write, and waited for when the app ends. A crash in the first 50 ms after a switch loses that one change.
- **Memory is given back only when nothing moves**: no hand on the app for 1.5 seconds and no video.
- **While nobody looks, Windows gets every page that isn't needed** (`usage::Rest`): 20 seconds after the window went to the tray, a minute after another program came in front of it, 10 seconds into a recording. Never while the window is in front. When it comes to the front again, a thread of its own fetches the pages before a screen wants them. This only moves what lies unused: the targets count private memory, where it changes nothing.

- **"200 OK" with a body that can't be read is an error**, tried again and then said. It used to look like an account without matches, missions or a party.
- **A damaged file the vault knows is kept as `*.corrupt-<time>.json` and comes back from the vault.** A settings file that is only locked is never written over: what was changed meanwhile goes on top of it once it can be read.

- **The tray icon speaks Windows' newer language** (`NOTIFYICON_VERSION_4`, said again after every add, as [Microsoft](https://learn.microsoft.com/windows/win32/api/shellapi/nf-shellapi-shell_notifyiconw) asks), so Enter and the menu key work and the menu opens at the icon. An icon Explorer didn't take at login is tried again for two minutes. A click puts the window away although the click itself just took the front from it: SexyVal can't.
- **The tray menu is dark** through a Windows call without a name or a document (uxtheme 135 and 136). It is asked for only from build 18362 on; without it the menu is white.
- **Notifications also show in the app**, as in SexyVal, and Settings says when Windows has them switched off for every app.
- **A menu has the keyboard while it is open**: Escape, arrows, Home, End, Enter. Afterwards it goes back to whoever had it.
- **Checks never open a browser, a folder or a file dialog and never touch the clipboard** (`out.rs`): they write down what would have happened.
- **`scan` finds the controls of a screen by itself** (what lights up under the pointer), presses each and lists what changed; `monkey` presses anywhere. Of controls of the same size it presses three.

- **Scroll bars can be dragged**, a click beside one turns a page, and they brighten under the pointer. Before, they were only drawn.
- **Dates are picked in a small calendar of our own** (Career's "Played since", future weeklies, a purchase): SexyVal has the browser's, and GPUI has none that looks like the app.
- **A match's score has your side first**, as the lists write it. SexyVal writes Riot's order, so a 13-3 win could read "3 – 13".
- **"Met 1× with" is not shown in the window of the very match it counts.**
- **The offline marks stay honest:** where SexyVal says "SexyVal", this app says its own name; the SV Score keeps SexyVal's.

- **Pictures are let go sooner, and come back without a fade.** 12 MB while a screen loads, 5 MB once it has settled; whatever is on screen always stays. GPUI keeps every picture twice (ours and the graphics card's), and a swap of ours for an empty one after the upload would show a wrong picture whenever GPUI drops its own copy.
- **GPUI's Direct3D part is a copy of our own with one addition: `IDXGIDevice3::Trim`** after uploads. On the owner's NVIDIA card a bare device costs 48 MB, and the driver keeps as much memory for uploads as the textures take until it is told to give it back ([Microsoft](https://learn.microsoft.com/en-us/windows/win32/api/dxgi1_3/nf-dxgi1_3-idxgidevice3-trim)).
- **Windows' heaps are asked to give back what is free** once a screen has settled (`HeapOptimizeResources`).
- **Lineup maps are drawn here, not by GPUI**, which draws an SVG at twice its size and keeps it: 15 MB for one map.
- **Something that is only on its way is no trouble.** SexyVal's connection line turns yellow for a first snapshot or a store being read; here it doesn't.
- **Checks never go full screen for real**: GPUI would move the off-screen window onto the display.

## 2026-12-29

- **The repo is public** (owner's words, 2026-12-29). Its whole history, the test data and the job logs that could be read were looked through first: no keys, no cookies, nothing from a real account. A push is now seen by everyone at once, so real screenshots, names and Riot's answers stay out, as before. No licence was chosen: others may read the code, not reuse it.
- **Stretch and Boost are in, and can't change anything yet.** One switch in the code, `sv_core::pc::REAL`, stands between them and Windows. It is flipped only after the owner's yes (PROMPT.md: "Ask before a real run").
- **No helper program.** SexyVal ships `stretch.exe`; here a second copy of the app itself guards the display (`--guard-display`) and runs the short list of administrator commands (`--run-for-boost`).
- **The administrator list is stricter than SexyVal's**: each command has to match as a whole. SexyVal's would let `reg delete <key> /f` through, which removes the entire key.
- **Three faults of SexyVal are not copied.** (1) After one alt-tab it forgets the native resolution, and the desktop stays stretched when the game ends. (2) A Boost setting the administrator refused shows as "Active" after the next game. (3) Stretch switched on during a match never reaches Valorant's file if the app closes first.
- **Without a copy of the original, Valorant's file isn't written.** SexyVal goes on when the copy fails.
- **Each store request chooses its way by itself**, not a whole refresh at once: a proxy that dies in the middle costs one request. What counts as "blocked" is silence; any answer from Riot, a refusal too, never starts the proxy.
- **WARP's installer is told apart by its first bytes**, not by the name Cloudflare sends. It is opened only with Cloudflare's own signature on it.
- **Lightweight mode is GPUI's own "reduce motion"** plus below-normal priority. The list in Settings names only what this app really does.
- **Diagnostics keeps answers as text, already without secrets**, at most 200 KB each and only in memory. Match details aren't among them: they are large and hold nothing new.
- **"Refresh now" asks Riot for the same five things as SexyVal** (profile, missions, loadout, store, collection) and says how many came.
- **Release notes come with the app**, from `CHANGELOG.md`, instead of from GitHub: always the right ones, without internet, and it works before there are any releases. A test fails when a version has none.
- **Updates speak SexyVal's language** (`latest.yml`, SHA-512, an NSIS installer run with `--updated /S --force-run`), so either app could update the other in phase 5. No address is built in: the owner decides where releases live.
- **"Check now" works with automatic updates switched off.** In SexyVal the button does nothing then. What it finds is downloaded and waits for "Update now".
- **The app opens on Live**, as SexyVal does. It opened on Store only because Live didn't exist yet; the start in `BASELINE.md` was measured that way.
- **HenrikDev is asked once a day, not at every start.** SexyVal promises the same in a comment, but takes the first look of every run for a changed key.
- **A row of the wiki that names no skin prices no skin.** SexyVal gives such a price to the first skin of that weapon.
- **The event socket is written by hand**, about 100 lines over the HTTP client that is already there, instead of one more library. It connects only to 127.0.0.1, sends nothing but the subscription, and a broken or huge message ends it.
- **Full screen shows the clip at the size it was opened with**, scaled up. Decoding it larger would mean opening it a second time.
- **Screens can be checked on Linux.** `tools/linux` builds for Windows with MinGW and runs under Wine, with two small changes to GPUI that only that build uses. It saves GitHub minutes; it doesn't replace a look on Windows.
- **Ranks live in `browse.json`** beside agents and maps, not in a `competitivetiers` file of their own. `checked.json` holds a number that forces a rebuild when that file gains a list.
- **A clip that is still arriving plays from an address on this PC** (`http://127.0.0.1:<port>/<secret>/<n>.mp4`), a whole one from its file. Windows' player can't read a growing file, and this way the preview, the big player and the saved copy share one download. The address holds a random secret, exists only while the clip plays, and only gives out clips from Riot's video hosts.
- **The catalog differs from SexyVal in three small ways, on purpose.** (1) "First seen" is stamped only for skins that are new. SexyVal stamps every old skin again on its second build, because it stores 0 and reads that as "never seen". (2) It really is rebuilt after three days; SexyVal resets that clock at every version check. (3) The version is also looked at while the app keeps running, not only at its start.
- **A store with an unknown skin is shown at once as "New skin"** and gets its names a moment later. SexyVal waits for the lookup first, which without internet takes many seconds.
- **`cacheVideos` and `cacheLimitMb` are decided when the settings are first read**, so changing another setting can't make a new profile look like an old one.
- **Clips are decoded by the graphics card, not the processor.** Windows' software decoder was tried: two full cores and 225 MB for one clip, against 8 % of a core and about 105 MB.
- **Video frames go to GPUI in pieces of at most 512 pixels.** Anything larger gets a texture of its own, 60 new ones a second; pieces share one that stays.
- **In the tray there is no window at all.** Closing it and asking GPUI to go "headless" stops its frame pump and frees the graphics session: 57 MB, 0.00 % of a core. It takes about 140 ms to come back. So everything worth keeping lives in the model, not in views.
- **A window that isn't active draws at 30 frames a second** (GPUI's default, kept). It is kind to the game. Checks lift it, to measure what an active window does.
- **Kerning is asked for explicitly.** DirectWrite leaves it off otherwise, and every line came out 2 % wider than in SexyVal.
- **Riot's sign-in page runs on a thread of its own.** Starting a web view runs a message loop, which GPUI must not be inside of. Its folder is thrown away afterwards; the app keeps only the sign-in cookies, encrypted for this Windows user.
- **The app talks to nothing but the mock until the owner says so.** Without `AV_MOCK` it never contacts Riot, and `SEXYVAL_VAL_BASE` only accepts this PC.
- **The Rust app is called Awesome Valorant** (owner's words, 2026-12-29). Window title, wordmark, executable, app ID, tray and data folder use it. SexyVal stays the name of the Electron app and of the Android app. File names and JSON shapes inside the data folder stay SexyVal's, so history and Android backups still work.
  - Package `awesome-valorant`, app ID `com.awesomevalorant.app`, data folder `%APPDATA%\Awesome Valorant`.
  - Open, for phase 5: whether the update from SexyVal 3.0.1 renames the installed app, and how that is said to users.
- **Rust 1.101.0, pinned in `rust-toolchain.toml` for this project only.** GPUI 0.3.0 uses `DropGuard`, still unstable in the PC's 1.99.1. The default toolchain is unchanged.
- **GPUI Kit 1.2.0 on GPUI 0.3.0**, exact versions from crates.io.
- **Display type is cut into static fonts** (`tools/make-fonts.py`). GPUI has no font width axis and no letter-spacing; SexyVal's titles are Archivo at 112 % and 122 % width with tight tracking. Families are renamed ("SV …") because they are modified OFL fonts.
- **Silent re-login is plain HTTP first**, with the rule the /val Worker and Android already share (`classifyAuthorize`). A web view opens only for Riot's own page, when the user asks.
- **The baseline is built from a clone at tag `v3.0.1`** in `.ref/` (git-ignored). The owner's checkout is one commit further and has untracked files; it is only read.
- **"Played since" in Career is a menu of ranges**, not a date field: the ranges are what one picks, and there is no date picker to maintain.
- **Notifications come from the tray icon** (`Shell_NotifyIcon`). Windows' newer kind needs a Start menu entry or registry keys for a program that isn't installed.
- **Replay files are read without their network stream**: the reader steps over it on disk instead of loading 40 to 70 MB.
- **Replays play at 60 frames a second** also on faster monitors; only the map and the time line are drawn for each.
- **The ranks overlay is a window as big as its panel**, not one over the whole display: less to compose while the game runs. Its software drawing never wakes the GPU.
- **The overlay's drawing library goes three seconds after the last drawing.** Direct2D's software renderer takes some 15 MB and used to stay for the whole match. The finished picture is kept, so holding Tab again shows it without drawing it again.
- **`overlayDisplay` is the display's Windows name** (`\\.\DISPLAY1`). SexyVal's number is Electron's own and means nothing here; it falls back to the primary display.
- **The vault is a folder of its own**, `%LOCALAPPDATA%\Awesome Valorant\Vault`. The file format is SexyVal's, so its `.sxyval` exports import here.
- **The vault is only read at the start when one of its files is missing** (SexyVal reads it every time), and saved matches come back only when their folder is empty: the cache limit removes matches on purpose.
- **After a restore nothing is written until the app has started again**: what it holds in memory is the old data.
- **SexyVal's data is copied, never moved** (`moving.rs`): only into an empty folder, `settings.json` last, matches and pictures afterwards on a thread of their own. Saved sign-ins stay behind: they lie encrypted in Electron's cookie store, and a program that decrypts another one's cookies looks like a thief to every antivirus.
- **Lineups come from Blitz.gg only.** strats.gg forbids any automated use in its terms, and LineupsValorant's robots.txt closes the addresses that hold its data. Both get a button that opens the same agent and map in the browser.
- **All skins' pictures are saved ahead of time** as valorant-api.com has them (512 px wide, there is nothing larger), only if they fit the cache without pushing anything out.
- **MMR: `Input::recent`** counts a match against the rank it was played at and halves its weight every 12 games. SexyVal's way stays in the code, because the tests compare it with SexyVal's own answers. The weights themselves are SexyVal's: Riot publishes no formula to fit them to.
- **"Force close" ends the overlays' windows** instead of hiding them, and keeps them closed until asked. The window goes off the screen first, from outside its own thread, so it also works when that hangs.
- **The focus ring is an inset shadow**, so nothing moves; picture cards draw it on top.
