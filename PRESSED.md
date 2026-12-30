# Every control, pressed

On the owner's PC against the mock, 2026-12-30, window 1280×800 off-screen. `scan` (`crates/app/src/scan.rs`) finds what lights up under the pointer, presses it and writes down what changed; switches, which don't light up, were pressed by position. Of controls of the same size on one page (days, rows, cards) three were pressed. A first run of 2,400 presses anywhere (`monkey`) brought no crash and no error.

| Where | Pressed | Result |
| --- | --- | --- |
| Sidebar | search, all twelve screens, Settings, WARP on, health, accounts | right place each; WARP connects (pretend PC) |
| Account menu | Check now, follow the client, Add a Riot account, Manage | works; the sign-in page itself was not looked at in this run |
| Health | reconnect | "Reconnecting…" |
| Ctrl+K | five rows, Escape | opens the place, closes |
| Live, in game | copy names, density, three rows, a name | works |
| Store | refresh, six tabs, offers | works; an offer opens its skin |
| Past bundles, History | tabs, tiles, month back, today, next, a day | works |
| Spending | refresh, purchase history, Paste text and all in it, Add | works |
| Collection | five tabs, owned, filters, drop-downs, refresh, tiles | works |
| Skin | close, video, watch, play all, levels, variants, play, scrub, sound, full screen (button, F, Escape), space | works; first frame after 0.9 s |
| Loadout | weapons, watch, level, close, reload | works |
| Missions | refresh, date, Preview, Activate | works |
| Mastery | sort, refresh, cards, All agents, tabs | works |
| Career | name, tracker.gg, MMR, tabs, filters, date, rows, look-up with recent ones | works |
| Match | copy names, close, names, profile arrows | works |
| MMR | look up, me, graph, rows | works |
| Party | queue list, start, ready, access, pings, names, kick, leave, code, invite, decline | works |
| Hub | tabs, names, watch, profile, act list, look up, next page, agents, weapons | works |
| Lineups | all agents, all maps, search, agents, map, side, ability, favourites, refresh, cards, a clip, own lineup with all fields | works |
| Replays | folder, refresh, rows, viewer: rounds, players, map, play | works |
| Settings | nine tabs, every drop-down, switch and button in view | works |
| Tray icon | on the real taskbar: icon, menu, choosing it | works; dark menu |
| Overlay settings | both samples, Force close, Start again | works; nothing shows in a match until started again |
| Keyboard | Tab, Enter, Space, Escape on ten screens and in dialogs | reaches everything; the page scrolls along |
| Notifications | sent for real | Windows has them switched off on this PC, so only the app's own message shows |

Found by pressing, and fixed: Escape, arrows and Enter did nothing in menus and the calendar; going back to Career's first tab kept the other tab; the backup's file name had yesterday's date after midnight.

Not pressed here: restoring a backup to the end, signing in on Riot's real page, opening the replays folder (none in the mock).
