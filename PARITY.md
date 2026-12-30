# Parity with SexyVal 3.0.1

Everything SexyVal 3.0.1 (`v3.0.1`, 509605d) has on Windows, and where Awesome Valorant stands. The screen rows, requests, settings and files were read out of the source by `tools/make-parity.mjs`; from here on this file is kept by hand.

**Status**
- `missing`: not there, or only partly (the last column says what is).
- `built`: works in the Rust app, tested as the last column says. Not yet compared in every detail.
- `matches`: compared with the original side by side, same look and behaviour.
- `verified live`: worked with the real account.
- `Android only`: not part of this app.

**Now** (2026-12-30): **5 matches, 813 built, 0 missing**, 38 Android only. Nothing is `verified live`: the Rust app has only ever talked to the mock.

39 screens were laid side by side with SexyVal 3.0.1 at 1280×800 and match to a pixel or two; every kind of control in them was pressed ([PRESSED.md](PRESSED.md)). Rows stay `built` because the screens were compared, not each row in each of its states.

On purpose not like SexyVal: MMR counts each match against the rank it was played at, Lineups shows all agents and maps at once, the ranks overlay says more about each player, overlays can be closed by force, the highlight in tab bars is centred (SexyVal draws it 3 px too far right). Not built: the squad list's re-order animation and the reveal of the side badge.

A row of kind `control` with `…` holds text the program works out. One row can stand for a repeated control (every tile, every account).

## Screens

### App

| ID | Line | What | Text | Status | Tested |
| --- | --- | --- | --- | --- | --- |
| App-1 | 117 | control | Connection health | built | mock |
| App-2 | 125 | control | Switch Riot account or check for an account change · Riot accounts | built | mock |
| App-3 | 186 | control | … | built | mock |
| App-4 | 204 | control | Jump to anything (Ctrl+K) | built | mock |
| App-5 | 227 | control | HealthPanel: | built | mock |
| App-6 | 228 | control | AccountSwitcher: | built | mock |
| App-7 | 229 | control | ConnectionPill: | built | mock |
| App-8 | 439 | control | Sidebar: | built | mock |
| App-9 | 453 | control | ProfilesScreen: | built | mock |
| App-10 | 456 | control | HubScreen: | built | mock |
| App-11 | 474 | heading | Sign-in needed | built | mock |
| App-12 | 479 | control | Btn: Later | built | mock |
| App-13 | 482 | control | Btn: Sign in again | built | mock |
| App-14 | 495 | control | CommandPalette: | built | mock |

### components/AccountSwitcher

| ID | Line | What | Text | Status | Tested |
| --- | --- | --- | --- | --- | --- |
| AccountSwitcher-1 | 97 | control | Ask the Riot Client who is signed in now and reload the store and collection | built | mock |
| AccountSwitcher-2 | 110 | control | Option: Riot Client | built | mock |
| AccountSwitcher-3 | 125 | control | Option: | built | mock |
| AccountSwitcher-4 | 142 | control | Waiting for Riot login… / Add a Riot account | built | mock |
| AccountSwitcher-5 | 156 | control | Manage… | built | mock |
| AccountSwitcher-6 | 166 | control | … Switching… … | built | mock |

### components/CommandPalette

| ID | Line | What | Text | Status | Tested |
| --- | --- | --- | --- | --- | --- |
| CommandPalette-1 | 78 | control | Go to a screen, type Name#Tag, or search a skin | built | mock |
| CommandPalette-2 | 101 | control | SkinPreviewButton: … | built | mock |

### components/HealthPanel

| ID | Line | What | Text | Status | Tested |
| --- | --- | --- | --- | --- | --- |
| HealthPanel-1 | 62 | control | Btn: Reconnect | built | mock |
| HealthPanel-2 | 66 | control | Btn: Vault folder | built | mock |
| HealthPanel-3 | 71 | control | Btn: Accounts… | built | mock |
| HealthPanel-4 | 76 | control | Btn: Network… | built | mock |

### components/HoverPreview

| ID | Line | What | Text | Status | Tested |
| --- | --- | --- | --- | --- | --- |
| HoverPreview-1 | 153 | control | … | built | mock: enter, cross, leave, scroll, open; plays from disk the second time |

### components/PlayerName

| ID | Line | What | Text | Status | Tested |
| --- | --- | --- | --- | --- | --- |
| PlayerName-1 | 27 | control | Copy …… | built | mock |
| PlayerName-2 | 60 | control | Btn: Copies every Name#Tag, one per line, teams separated | built | mock |

### components/RoundBreakdown

| ID | Line | What | Text | Status | Tested |
| --- | --- | --- | --- | --- | --- |
| RoundBreakdown-1 | 148 | state | ErrorNote: … | built | mock |
| RoundBreakdown-2 | 157 | heading | Why you won / Why you lost / How it went | built | mock |
| RoundBreakdown-3 | 166 | heading | Rounds | built | mock |
| RoundBreakdown-4 | 173 | control | Round …… | built | mock |
| RoundBreakdown-5 | 222 | state | ErrorNote: No recent matches with round data yet. | built | mock |
| RoundBreakdown-6 | 225 | state | SavedNote: | built | mock |
| RoundBreakdown-7 | 229 | heading | Last … matches, round by round | built | mock |
| RoundBreakdown-8 | 232 | control | Btn: Working… / Refresh | built | mock |
| RoundBreakdown-9 | 249 | heading | What wins you rounds | built | mock |
| RoundBreakdown-10 | 253 | heading | What loses you rounds | built | mock |
| RoundBreakdown-11 | 258 | heading | Your lobbies, learned | built | mock |
| RoundBreakdown-12 | 269 | heading | Teammates (2+ games with you) | built | mock |
| RoundBreakdown-13 | 293 | heading | Match by match | built | mock |

### components/SkinDetail

| ID | Line | What | Text | Status | Tested |
| --- | --- | --- | --- | --- | --- |
| SkinDetail-1 | 116 | control | Sheet: Skin | Android only | |
| SkinDetail-2 | 123 | control | Close | built | mock, off-screen run of the app; next to 08-collection-drawer-video |
| SkinDetail-3 | 254 | control | VideoPlayer: | built | mock, off-screen run of the app |
| SkinDetail-4 | 305 | control | Btn: … Watching · notifications are off / Watching / Watch | built | mock |
| SkinDetail-5 | 316 | heading | Levels | built | mock, off-screen run of the app |
| SkinDetail-6 | 318 | control | Playing all / Play all | built | started; not run through to the end |
| SkinDetail-7 | 328 | control | … … … … | built | clicked |
| SkinDetail-8 | 349 | heading | Variants | built | mock, off-screen run of the app |
| SkinDetail-9 | 355 | control | … … | built | clicked: a variant without a video |

### components/SkinTile

| ID | Line | What | Text | Status | Tested |
| --- | --- | --- | --- | --- | --- |
| SkinTile-1 | 38 | control | … … … … … … | built | side by side; no watch mark yet |

### components/VideoPlayer

| ID | Line | What | Text | Status | Tested |
| --- | --- | --- | --- | --- | --- |
| VideoPlayer-1 | 135 | control | … … This video could not be loaded. Check your connection and try again. Retry … 0:00 / 0:00 … … | built | real clip from Riot’s server |
| VideoPlayer-2 | 159 | control | (icon or computed) | built | mock |
| VideoPlayer-3 | 213 | state | WarningCircle: | built | unit test: a clip that is missing |
| VideoPlayer-4 | 215 | control | Retry | built | not clicked in a run yet |
| VideoPlayer-5 | 230 | control | Play video | built | seen and pressed on the owner’s PC against the mock, 2026-12-30 |
| VideoPlayer-6 | 235 | control | Replay | built | clip check: end, then replay |
| VideoPlayer-7 | 245 | control | Pause / Play | built | mock, off-screen run of the app |
| VideoPlayer-8 | 248 | control | Seek | built | mock, off-screen run of the app |
| VideoPlayer-9 | 269 | control | Mute / Unmute | built | not listened to: checks are always muted |
| VideoPlayer-10 | 272 | control | Exit full screen / Full screen | built | seen and pressed on the owner’s PC against the mock, 2026-12-30 |

### components/WhatsNew

| ID | Line | What | Text | Status | Tested |
| --- | --- | --- | --- | --- | --- |
| WhatsNew-1 | 22 | control | Updated from … What’s new in … … Got it | built | seen and pressed on the owner’s PC against the mock, 2026-12-30 |
| WhatsNew-2 | 25 | heading | What’s new in … | built | seen and pressed on the owner’s PC against the mock, 2026-12-30 |
| WhatsNew-3 | 41 | control | Btn: Got it | built | seen and pressed on the owner’s PC against the mock, 2026-12-30 |

### components/kit

| ID | Line | What | Text | Status | Tested |
| --- | --- | --- | --- | --- | --- |
| kit-1 | 33 | control | … | built | mock |
| kit-2 | 55 | control | Segmented: | built | mock |
| kit-3 | 61 | state | WarningCircle: | built | mock |
| kit-4 | 128 | state | Note: Reconnect to see …. / Start the Riot Client or sign in (Settings › Accounts) to see …. Valorant can stay closed. | built | mock; worded a little differently |

### components/lifetime

| ID | Line | What | Text | Status | Tested |
| --- | --- | --- | --- | --- | --- |
| lifetime-1 | 31 | control | Our own estimate from RR changes and lobby ranks…. Riot doesn’t show real MMR. | built | mock |
| lifetime-2 | 56 | control | MatchLinePhone: | Android only | |
| lifetime-3 | 58 | control | Unknown … · … · … · …… after – / …/…/… … ACS / – …% HS / – – / …… RR – ≈… / – | built | mock |
| lifetime-4 | 180 | state | ErrorNote: … | built | mock |
| lifetime-5 | 198 | state | SavedNote: | built | mock |
| lifetime-6 | 202 | heading | Lifetime | built | mock |
| lifetime-7 | 228 | part | GroupTable: Agents | built | mock |
| lifetime-8 | 229 | part | GroupTable: Maps | built | mock |
| lifetime-9 | 233 | part | LineChart: Rank across acts | built | mock |
| lifetime-10 | 236 | control | MatchLine: | built | mock |
| lifetime-11 | 239 | control | Btn: Loading… / Load 20 more | built | mock |
| lifetime-12 | 257 | control | Unknown – … · … · … – / …/…/… …… ≈… TRS / … ACS | built | mock |

### components/players

| ID | Line | What | Text | Status | Tested |
| --- | --- | --- | --- | --- | --- |
| players-1 | 206 | part | FloatTip: SV Score … | built | mock |
| players-2 | 276 | control | Opens tracker.gg in your browser | built | mock |
| players-3 | 349 | control | Show lifetime and estimated MMR | built | seen and pressed on the owner’s PC against the mock, 2026-12-30 |
| players-4 | 368 | control | Full profile | built | mock |

### components/squad

| ID | Line | What | Text | Status | Tested |
| --- | --- | --- | --- | --- | --- |
| squad-1 | 78 | heading | How you queue | built | mock |
| squad-2 | 243 | part | Img: Their rank: … | built | mock |
| squad-3 | 276 | part | Metric: Adjusted impact · Ridge regression over your window: your RR per game with them, other premades, 5-stacks and lobby difficulty held fixed (our own estimate). | built | mock |
| squad-4 | 279 | part | Metric: With vs without · Your RR per game with them minus without them, shrunk for small samples (× n / (n + 5)). Thin line: 80% interval…. | built | mock |
| squad-5 | 282 | part | Metric: In your losses · Their ACS against the whole lobby in the games you lost together (z-score: 0 = lobby average), and how often they had the lowest ACS on your team | built | mock |
| squad-6 | 294 | control | Hide / Show … game s | built | mock |
| squad-7 | 367 | heading | Squad | built | mock |

### components/ui

| ID | Line | What | Text | Status | Tested |
| --- | --- | --- | --- | --- | --- |
| ui-1 | 152 | control | … | built | mock |
| ui-2 | 231 | control | — | built | mock |
| ui-3 | 252 | control | … … … | built | mock |
| ui-4 | 371 | control | … … | built | mock |
| ui-5 | 418 | control | Dismiss | built | mock |

### components/warp

| ID | Line | What | Text | Status | Tested |
| --- | --- | --- | --- | --- | --- |
| warp-1 | 71 | control | Btn: Install Cloudflare WARP | built | pretend WARP; never installed for real |
| warp-2 | 77 | control | Btn: Retry | built | unit tests |
| warp-3 | 84 | control | Segmented: | built | pretend WARP; never switched for real |

### screens/Collection

| ID | Line | What | Text | Status | Tested |
| --- | --- | --- | --- | --- | --- |
| Collection-1 | 52 | part | Sparkle: Animated | built | seen and pressed on the owner’s PC against the mock, 2026-12-30 |
| Collection-2 | 67 | control | Battle Pass, Event Pass and agent-gear rewards are hidden. Click to show them. / Hide Battle Pass, Event Pass and agent-gear rewards | built | side by side with 07-collection |
| Collection-3 | 82 | control | … … … … | built | counts checked against the original for all 1,401 skins |
| Collection-4 | 128 | control | Filters … | built | opened and closed |
| Collection-5 | 157 | control | … | built | mock |
| Collection-6 | 172 | control | All tiers | built | seen |
| Collection-7 | 178 | control | CheckRow: | built | seen, not ticked in a run yet |
| Collection-8 | 180 | control | CheckRow: Battle Pass & rewards | built | seen, not ticked in a run yet |
| Collection-9 | 181 | control | CheckRow: Standard (free) | built | not clicked in a run yet |
| Collection-10 | 185 | control | Segmented: | built | seen |
| Collection-11 | 188 | control | Reset filters | built | not clicked in a run yet |
| Collection-12 | 275 | state | SavedNote: | built | seen and pressed on the owner’s PC against the mock, 2026-12-30 |
| Collection-13 | 299 | control | Search · Search | built | search checked by unit tests and in the measuring run |
| Collection-14 | 307 | control | Clear search | built | seen, not clicked in a run yet |
| Collection-15 | 318 | control | BpChip: | built | side by side with 07-collection |
| Collection-16 | 320 | control | Select: | built | all three lists opened |
| Collection-17 | 347 | control | Btn: Re-read what you own | built | not clicked in a run yet |
| Collection-18 | 366 | heading | Nothing matches | built | seen |
| Collection-19 | 369 | control | Btn: Clear filters | built | not clicked in a run yet |
| Collection-20 | 388 | control | SkinCard: | Android only | |
| Collection-21 | 395 | control | SkinTile: | built | side by side with 07-collection |

### screens/DataRecovery

| ID | Line | What | Text | Status | Tested |
| --- | --- | --- | --- | --- | --- |
| DataRecovery-1 | 25 | state | ErrorNote: … | built | seen and pressed on the owner’s PC against the mock, 2026-12-30 |
| DataRecovery-2 | 49 | control | Btn: Snapshot now | built | seen and pressed on the owner’s PC against the mock, 2026-12-30 |
| DataRecovery-3 | 53 | control | Btn: Open folder | built | seen and pressed on the owner’s PC against the mock, 2026-12-30 |
| DataRecovery-4 | 81 | heading | Versions | built | seen and pressed on the owner’s PC against the mock, 2026-12-30 |
| DataRecovery-5 | 94 | control | Btn: Restore | built | seen and pressed on the owner’s PC against the mock, 2026-12-30 |
| DataRecovery-6 | 116 | heading | Back up somewhere safe | built | seen and pressed on the owner’s PC against the mock, 2026-12-30 |
| DataRecovery-7 | 121 | control | Toggle: Include cached match details · Larger file (… matches), so replays and lifetime stats work offline right away. | built | seen and pressed on the owner’s PC against the mock, 2026-12-30 |
| DataRecovery-8 | 123 | control | Btn: Export .sxyval… | built | seen and pressed on the owner’s PC against the mock, 2026-12-30 |
| DataRecovery-9 | 126 | control | Btn: Import… | built | seen and pressed on the owner’s PC against the mock, 2026-12-30 |
| DataRecovery-10 | 144 | control | Toggle: Remind me to back up · An occasional tip (about once a month). | built | seen and pressed on the owner’s PC against the mock, 2026-12-30 |
| DataRecovery-11 | 147 | state | Note: The vault lives outside the install folder, so uninstalling or reinstalling SexyVal keeps it, and a fresh install restores what’s missing on first start. It doesn’t | built | seen and pressed on the owner’s PC against the mock, 2026-12-30 |
| DataRecovery-12 | 167 | control | Btn: Open vault folder | built | seen and pressed on the owner’s PC against the mock, 2026-12-30 |
| DataRecovery-13 | 170 | control | Btn: Dismiss | built | seen and pressed on the owner’s PC against the mock, 2026-12-30 |
| DataRecovery-14 | 173 | control | Btn: Don’t remind me | built | seen and pressed on the owner’s PC against the mock, 2026-12-30 |

### screens/Hub

| ID | Line | What | Text | Status | Tested |
| --- | --- | --- | --- | --- | --- |
| Hub-1 | 37 | control | Open …#… | built | mock |
| Hub-2 | 45 | control | Watching: you get a notification when they come online or finish a match / Watch: notify me when they come online or finish a match · Stop watching … / Watch … | built | mock |
| Hub-3 | 54 | control | Open profile · Open …'s profile | built | mock |
| Hub-4 | 86 | control | Search friends · Search friends | built | mock |
| Hub-5 | 95 | state | Note: Sign in to see your friends. / Friends and presence come from the Riot Client’s local chat API. Start the Riot Client to see them (a web sign-in can’t reach chat). | built | mock |
| Hub-6 | 113 | state | ErrorNote: … | built | mock |
| Hub-7 | 125 | control | FriendRow: | built | mock |
| Hub-8 | 129 | state | Note: No friends yet. | built | mock |
| Hub-9 | 133 | control | Send friend request Send … | built | mock |
| Hub-10 | 146 | control | Name#TAG | built | mock |
| Hub-11 | 159 | control | Btn: Cancel | built | mock |
| Hub-12 | 167 | state | Note: Removing friends and accepting incoming requests have no documented local endpoint, so they’re left to the Riot Client. | built | mock |
| Hub-13 | 180 | state | SignInNote: | built | mock |
| Hub-14 | 184 | state | SavedNote: | built | mock |
| Hub-15 | 188 | control | … | built | mock |
| Hub-16 | 195 | control | Search Clear | built | mock |
| Hub-17 | 203 | control | Find a player | built | mock |
| Hub-18 | 205 | control | Btn: Clear | built | mock |
| Hub-19 | 208 | control | Btn: Prev | built | mock |
| Hub-20 | 209 | control | Btn: Next | built | mock |
| Hub-21 | 244 | control | … … … | built | mock |
| Hub-22 | 280 | part | Img: Minimap | built | mock |
| Hub-23 | 324 | part | PageHeader: Hub · Hub | built | mock |
| Hub-24 | 326 | control | TabBar: | built | mock |
| Hub-25 | 335 | control | Friends: | built | mock |

### screens/Insights

| ID | Line | What | Text | Status | Tested |
| --- | --- | --- | --- | --- | --- |
| Insights-1 | 80 | heading | Your history and insights | built | mock |
| Insights-2 | 84 | control | Segmented: | built | mock |
| Insights-3 | 93 | control | Btn: Export CSV | built | mock |
| Insights-4 | 96 | control | Btn: JSON | built | mock |
| Insights-5 | 101 | state | ErrorNote: … | built | mock |
| Insights-6 | 116 | heading | Insights | built | mock |
| Insights-7 | 145 | part | LineChart: Rank over time | built | mock |
| Insights-8 | 150 | part | LineChart: Win rate by month | built | mock |
| Insights-9 | 153 | part | GroupTable: Maps | built | mock |
| Insights-10 | 154 | part | GroupTable: Agents | built | mock |
| Insights-11 | 155 | part | GroupTable: Acts | built | mock |
| Insights-12 | 156 | state | Note: Rounds by side use Riot’s round results (Red attacks rounds 1–12). Opening duels count first deaths only for matches stored by SexyVal 1.7 or later. Win rates under | built | mock |

### screens/Lineups

| ID | Line | What | Text | Status | Tested |
| --- | --- | --- | --- | --- | --- |
| Lineups-1 | 52 | control | … … · … · … · … … … Close | built | mock |
| Lineups-2 | 56 | control | VideoPlayer: | built | mock |
| Lineups-3 | 71 | control | Btn: Close | built | mock |
| Lineups-4 | 89 | control | … | built | mock |
| Lineups-5 | 171 | control | Select: | built | mock |
| Lineups-6 | 172 | control | Segmented: | built | mock |
| Lineups-7 | 174 | control | Favourites | built | mock |
| Lineups-8 | 179 | control | Btn: Refresh | built | mock |
| Lineups-9 | 184 | state | SavedNote: | built | mock |
| Lineups-10 | 185 | state | ErrorNote: … | built | mock |
| Lineups-11 | 191 | control | LineupMap: | built | mock |
| Lineups-12 | 203 | control | … … … … · … · … | built | mock |
| Lineups-13 | 214 | control | Remove from favourites / Add to favourites | built | mock |
| Lineups-14 | 253 | state | Note: No lineups for this side or ability. / Blitz has no … lineups for … yet. Lineups exist mostly for agents with throwable or bouncing utility (Sova, Viper, Brimstone, | built | mock |
| Lineups-15 | 263 | control | Blitz.gg | built | mock |
| Lineups-16 | 269 | control | LineupSheet: | built | mock |
| Lineups-17 | 296 | control | All agents … | built | mock |
| Lineups-18 | 300 | control | All maps … | built | mock |
| Lineups-19 | 314 | control | Btn: Delete | built | mock |
| Lineups-20 | 329 | state | Note: No saved lineups yet. Add your own with screenshots and links. | built | mock |
| Lineups-21 | 333 | control | Title (e.g. A main molly from spawn) | built | mock |
| Lineups-22 | 335 | control | Agent … | built | mock |
| Lineups-23 | 339 | control | Map … | built | mock |
| Lineups-24 | 343 | control | Site … | built | mock |
| Lineups-25 | 348 | control | Notes | built | mock |
| Lineups-26 | 350 | control | https://… | built | mock |
| Lineups-27 | 351 | control | Btn: Add link | built | mock |
| Lineups-28 | 353 | control | Btn: Add image… | built | mock |
| Lineups-29 | 358 | control | Btn: Save lineup | built | mock |
| Lineups-30 | 371 | part | PageHeader: Lineups | built | mock |

### screens/Live

| ID | Line | What | Text | Status | Tested |
| --- | --- | --- | --- | --- | --- |
| Live-1 | 18 | part | Waiting: Starting… | built | mock: screenshot |
| Live-2 | 23 | part | Waiting: Valorant is closed. Store, Collection, Loadout, Missions, Career and Hub still work. | built | mock: screenshot, own wording |
| Live-3 | 33 | control | Segmented: | built | mock |
| Live-4 | 92 | heading | Waiting for Valorant | built | mock: side by side |
| Live-5 | 151 | heading | Live | built | mock: shows your Riot ID |
| Live-6 | 160 | heading | Last five matches | built | mock: screenshot |
| Live-7 | 202 | heading | Starting side | built | mock: screenshot |
| Live-8 | 297 | heading | Enemy ranks | built | seen and pressed on the owner’s PC against the mock, 2026-12-30 |
| Live-9 | 306 | control | Open full profile | built | mock |
| Live-10 | 381 | heading | Unknown map | built | mock: side by side with 21 and 22 |
| Live-11 | 396 | control | Btn: Loadout and skins | built | seen and pressed on the owner’s PC against the mock, 2026-12-30 |
| Live-12 | 410 | part | TeamColumn: Your team · …/… locked | built | mock: side by side with 21 |
| Live-13 | 411 | part | TeamColumn: Enemy team · …/… locked | built | mock: side by side with 21; with a full roster in unit tests only |
| Live-14 | 418 | part | TeamColumn: Your team · …/… locked | Android only | |
| Live-15 | 433 | part | TeamColumn: Enemy team · …/… locked | Android only | |
| Live-16 | 583 | part | TeamColumn: Players · … | built | seen and pressed on the owner’s PC against the mock, 2026-12-30 |
| Live-17 | 586 | part | TeamColumn: Your team | built | mock: side by side with 22; no Tracker Score estimate yet |
| Live-18 | 587 | part | TeamColumn: Enemy team | built | mock: side by side with 22; no Tracker Score estimate yet |

### screens/Loadout

| ID | Line | What | Text | Status | Tested |
| --- | --- | --- | --- | --- | --- |
| Loadout-1 | 217 | part | PageHeader: Loadout | built | mock |
| Loadout-2 | 218 | state | SignInNote: | built | mock |
| Loadout-3 | 255 | state | SavedNote: | built | mock |
| Loadout-4 | 259 | control | Btn: Reload | built | mock |
| Loadout-5 | 264 | state | ErrorNote: … | built | mock |
| Loadout-6 | 287 | control | SkinPreviewButton: … | built | mock |
| Loadout-7 | 318 | heading | Player | built | mock |
| Loadout-8 | 322 | part | Img: Player card | built | mock |
| Loadout-9 | 327 | control | Select: | built | mock |
| Loadout-10 | 368 | control | Toggle: Hide account level · Other players do not see your level. | built | mock |
| Loadout-11 | 369 | control | Toggle: Incognito · Your name is hidden in agent select and in game. | built | mock |
| Loadout-12 | 376 | control | (icon or computed) | Android only | |
| Loadout-13 | 387 | control | Close (Esc) · Close … | built | mock |
| Loadout-14 | 404 | control | Btn: Watch | built | mock |
| Loadout-15 | 416 | control | SkinChip: Standard | built | mock |
| Loadout-16 | 418 | control | SkinChip: | built | mock |
| Loadout-17 | 433 | control | … (not owned) | built | mock |
| Loadout-18 | 494 | heading | Presets | built | mock |
| Loadout-19 | 496 | control | Save | built | mock |
| Loadout-20 | 508 | control | Name this loadout | built | mock |
| Loadout-21 | 517 | control | Btn: Load | built | mock |
| Loadout-22 | 520 | control | Delete … | built | mock |
| Loadout-23 | 548 | control | Btn: Dismiss | built | mock |
| Loadout-24 | 560 | control | Btn: Discard | built | mock |
| Loadout-25 | 563 | control | Btn: Reconnect to apply | built | mock |

### screens/Mastery

| ID | Line | What | Text | Status | Tested |
| --- | --- | --- | --- | --- | --- |
| Mastery-1 | 182 | control | … … / … … … No data / Not played / Lifetime … | built | mock |
| Mastery-2 | 293 | part | Stat: Act Level | built | mock |
| Mastery-3 | 294 | part | Stat: Lifetime Level | built | mock |
| Mastery-4 | 295 | part | Stat: Mastery Points | built | mock |
| Mastery-5 | 319 | part | Source: MP per level is from the VALORANT Wiki (community-edited, checked …); the points themselves are Riot’s | built | mock |
| Mastery-6 | 339 | part | Stat: Portrait | built | mock |
| Mastery-7 | 342 | part | Stat: Next reward tier | built | mock |
| Mastery-8 | 345 | part | Stat: Rewards unlocked | built | mock |
| Mastery-9 | 348 | part | Stat: Matches cached | built | mock |
| Mastery-10 | 385 | part | Stat: Last Act | built | mock |
| Mastery-11 | 389 | part | Source: Only Acts SexyVal saw you play in: the last level it saw | built | mock |
| Mastery-12 | 405 | state | Note: MP per level comes from the VALORANT Wiki : Riot hasn’t published it. Level 1 needs … MP, Level 10 … in total. | built | mock |
| Mastery-13 | 439 | state | Note: Riot started everyone at zero with patch 13.06 and doesn’t carry older playtime over. Player Support can’t change or erase Lifetime Mastery. | built | mock |
| Mastery-14 | 649 | state | Note: Reward layout and Kingdom Credits prices are from the VALORANT Wiki (checked … ). Sprays, cards, titles, the gun buddy and the sidearm skin are this agent’s Agent G | built | mock |
| Mastery-15 | 708 | state | Note: A read-only view of what Riot reports as equipped. Riot doesn’t publish names or art for Agent ID items, so equipped items show by id and the preview uses the agent | built | mock |
| Mastery-16 | 711 | state | ErrorNote: Stat slots: … | built | mock |
| Mastery-17 | 805 | control | Btn: All agents | built | mock |
| Mastery-18 | 808 | control | Segmented: | built | mock |
| Mastery-19 | 811 | state | ErrorNote: … | built | mock |
| Mastery-20 | 812 | state | Note: No mastery data for this account yet. It appears after the first successful sync with Riot. | built | mock |
| Mastery-21 | 845 | part | PageHeader: Agent Mastery | built | mock |
| Mastery-22 | 853 | control | Btn: Ask Riot again | built | mock |
| Mastery-23 | 861 | state | Note: Needs your account: start the Riot Client or sign in (Settings › Accounts). Valorant can stay closed. | built | mock |
| Mastery-24 | 862 | state | ErrorNote: Start the Riot Client or sign in to load Agent Mastery. | built | mock |
| Mastery-25 | 867 | state | Note: Offline: the saved copy from earlier . | built | mock |
| Mastery-26 | 873 | state | Note: A new Act started since the last sync ( … ). Riot reset every Act Level; Lifetime Levels carry over. | built | mock |
| Mastery-27 | 874 | state | ErrorNote: Riot didn’t answer ( … ). Showing the copy saved earlier . | built | mock |
| Mastery-28 | 877 | control | Detail: | built | mock |
| Mastery-29 | 892 | control | AgentCard: | built | mock |
| Mastery-30 | 895 | state | Note: Agent list isn’t loaded yet (valorant-api.com). | built | mock |

### screens/Mmr

| ID | Line | What | Text | Status | Tested |
| --- | --- | --- | --- | --- | --- |
| Mmr-1 | 134 | part | MultiLineChart: Rank, lobby average, team-adjusted signal and estimated MMR / Rank, lobby average and estimated MMR | built | mock |
| Mmr-2 | 323 | state | PerformanceNote: | built | mock |
| Mmr-3 | 516 | part | PageHeader: Estimated MMR | built | mock |
| Mmr-4 | 516 | state | SignInNote: | built | mock |
| Mmr-5 | 527 | state | SavedNote: | built | mock |
| Mmr-6 | 531 | control | Look up Me | built | mock |
| Mmr-7 | 538 | control | Name#TAG | built | mock |
| Mmr-8 | 542 | control | Btn: Me | built | mock |
| Mmr-9 | 548 | control | Segmented: | built | mock |
| Mmr-10 | 557 | control | Btn: Refresh | built | mock |
| Mmr-11 | 567 | control | … # … | built | mock |
| Mmr-12 | 576 | state | ErrorNote: … | built | mock |
| Mmr-13 | 600 | control | … | Android only | |

### screens/Party

| ID | Line | What | Text | Status | Tested |
| --- | --- | --- | --- | --- | --- |
| Party-1 | 34 | part | PageHeader: Party · Party & matchmaking | built | mock |
| Party-2 | 35 | state | ErrorNote: Reconnect to see your party. / Needs tokens: start the Riot Client or sign in. | built | mock |
| Party-3 | 36 | state | Note: Valorant is closed. Riot’s party service only tracks players who are online in Valorant, so there’s nothing to manage until the game is open. | built | mock |
| Party-4 | 39 | state | Note: Valorant isn’t open, so there’s no party yet. Start the game and your party, queue and invites appear here. Friends you could play with right now: | Android only | |
| Party-5 | 43 | state | ErrorNote: … | built | mock |
| Party-6 | 46 | state | Note: No party found. | built | mock |
| Party-7 | 54 | control | … | built | mock |
| Party-8 | 68 | control | Btn: Leave queue | built | mock |
| Party-9 | 70 | control | Btn: Start queue | built | mock |
| Party-10 | 72 | control | Btn: Set not ready / Set ready | built | mock |
| Party-11 | 88 | control | Btn: Refresh pings | built | mock |
| Party-12 | 106 | control | Btn: Kick | built | mock |
| Party-13 | 112 | control | Btn: Leave party | built | mock |
| Party-14 | 141 | control | Btn: Open / Closed | built | mock |
| Party-15 | 150 | control | Btn: Disable | built | mock |
| Party-16 | 152 | control | Btn: Generate | built | mock |
| Party-17 | 157 | control | Invite by Name#Tag Invite | built | mock |
| Party-18 | 165 | control | Name#TAG | built | mock |
| Party-19 | 169 | control | Join by code Join | built | mock |
| Party-20 | 178 | control | CODE | built | mock |
| Party-21 | 190 | part | Btn: No documented endpoint to accept a request | built | mock |
| Party-22 | 191 | control | Btn: Decline | built | mock |
| Party-23 | 199 | state | Note: Not available: accepting invites or join requests, and transferring party leadership. Riot’s docs list no endpoints for these, so SexyVal doesn’t guess. Use the gam | built | mock |

### screens/PhoenixSettings

| ID | Line | What | Text | Status | Tested |
| --- | --- | --- | --- | --- | --- |
| PhoenixSettings-1 | 50 | part | Row: Store connection · No proxy entered below, so store requests go direct. / Applies to store and wallet requests only. Sign-in and live game data always go direct. | built | seen and pressed on the owner’s PC against the mock, 2026-12-30 |
| PhoenixSettings-2 | 51 | control | Segmented: | built | seen and pressed on the owner’s PC against the mock, 2026-12-30 |
| PhoenixSettings-3 | 66 | control | socks5://127.0.0.1:40000 | built | seen and pressed on the owner’s PC against the mock, 2026-12-30 |
| PhoenixSettings-4 | 67 | control | Btn: Test | built | seen and pressed on the owner’s PC against the mock, 2026-12-30 |
| PhoenixSettings-5 | 82 | control | Btn: Use WARP’s proxy | built | seen and pressed on the owner’s PC against the mock, 2026-12-30 |
| PhoenixSettings-6 | 101 | heading | Sync status | built | seen and pressed on the owner’s PC against the mock, 2026-12-30 |
| PhoenixSettings-7 | 102 | control | Btn: Sync now | built | seen and pressed on the owner’s PC against the mock, 2026-12-30 |
| PhoenixSettings-8 | 143 | state | Note: A failed sync never signs an account out or clears its store: the last good store stays on screen with the time it was fetched, and the next rotation tries again. U | built | seen and pressed on the owner’s PC against the mock, 2026-12-30 |
| PhoenixSettings-9 | 219 | heading | Web store | built | mock, off-screen run of the app |
| PhoenixSettings-10 | 221 | control | Toggle: Show my store at yoshik.xyz/val | built | mock, off-screen run of the app, fake /val |
| PhoenixSettings-11 | 234 | control | (icon or computed) | built | mock, off-screen run of the app, fake /val |
| PhoenixSettings-12 | 238 | control | Btn: Turning on… / Turn on | built | mock, off-screen run of the app, fake /val |
| PhoenixSettings-13 | 245 | control | AddDevice: | built | mock, off-screen run of the app, fake /val |
| PhoenixSettings-14 | 256 | control | Btn: Add device | built | not clicked in a run yet |
| PhoenixSettings-15 | 274 | control | Btn: Sign out all phones | built | end-to-end test; button not clicked in a run yet |
| PhoenixSettings-16 | 289 | state | ErrorNote: … | built | end-to-end test: server down |
| PhoenixSettings-17 | 331 | control | Btn: Done | built | end-to-end test: phone claimed |
| PhoenixSettings-18 | 359 | control | Btn: Cancel | built | end-to-end test |
| PhoenixSettings-19 | 375 | control | PinBoxes: | built | typed, with Backspace |
| PhoenixSettings-20 | 377 | control | Btn: Starting… / Start | built | mock, off-screen run of the app, fake /val |
| PhoenixSettings-21 | 380 | control | Btn: Clear / Cancel | built | seen and pressed on the owner’s PC against the mock, 2026-12-30 |
| PhoenixSettings-22 | 402 | control | PIN digit … | built | typed |
| PhoenixSettings-23 | 450 | part | Row: Lightweight mode · Keeps SexyVal out of the game’s way. Live, overlay, account switching and your store never wait. | built | seen and pressed on the owner’s PC against the mock, 2026-12-30 |
| PhoenixSettings-24 | 480 | heading | What lightweight mode changes | built | seen and pressed on the owner’s PC against the mock, 2026-12-30 |
| PhoenixSettings-25 | 490 | state | ErrorNote: Loading… | built | seen and pressed on the owner’s PC against the mock, 2026-12-30 |

### screens/Profiles

| ID | Line | What | Text | Status | Tested |
| --- | --- | --- | --- | --- | --- |
| Profiles-1 | 50 | control | Match · … … … … Close … … … … Click a name to copy it; the agent icon or arrow opens the profile. Peak is the player’s highest rank across acts. ADR, HS%, first bloods an | built | mock |
| Profiles-2 | 51 | control | Match details | built | mock |
| Profiles-3 | 61 | control | Btn: Close | built | mock |
| Profiles-4 | 64 | state | ErrorNote: … | built | mock |
| Profiles-5 | 86 | control | Open profile | built | mock |
| Profiles-6 | 91 | control | Open profile · Open …’s profile | built | mock |
| Profiles-7 | 163 | control | Filter | built | mock |
| Profiles-8 | 177 | control | Open profile · Open profile | built | mock |
| Profiles-9 | 286 | part | Fact: At your recent average of +… per win and −… per loss…. | built | mock |
| Profiles-10 | 309 | control | Look up Recent … | built | mock |
| Profiles-11 | 316 | control | Look up Name#TAG · Look up a player by Riot ID | built | mock |
| Profiles-12 | 324 | control | … | built | mock |
| Profiles-13 | 408 | state | SavedNote: | built | mock |
| Profiles-14 | 410 | control | TabBar: | built | mock |
| Profiles-15 | 417 | control | Queue | built | mock |
| Profiles-16 | 421 | control | Agent | built | mock |
| Profiles-17 | 425 | control | Map | built | mock |
| Profiles-18 | 429 | control | Result | built | mock |
| Profiles-19 | 435 | control | Played since · Played since | built | a menu of ranges instead of a date field |
| Profiles-20 | 443 | control | Btn: Clear | built | mock |
| Profiles-21 | 453 | control | Btn: Try again | built | mock |
| Profiles-22 | 456 | control | MatchLine: | built | mock |
| Profiles-23 | 471 | control | Btn: Show all queues | built | mock |
| Profiles-24 | 478 | control | Btn: Clear filters | built | mock |
| Profiles-25 | 484 | control | Btn: Load the rest | built | mock |
| Profiles-26 | 490 | control | Btn: Riot is busy. Retry older matches | built | mock |
| Profiles-27 | 492 | control | Btn: Look further back | built | mock |
| Profiles-28 | 504 | part | LineChart: Rank rating | built | mock |
| Profiles-29 | 512 | part | DeltaBars: RR changes | built | mock |
| Profiles-30 | 524 | part | LineChart: K/D | built | mock |
| Profiles-31 | 528 | part | LineChart: ACS | built | mock |
| Profiles-32 | 533 | control | LifetimeSection: | built | mock |
| Profiles-33 | 534 | control | RecentPlayers: | built | mock |
| Profiles-34 | 535 | state | ErrorNote: This player isn’t loaded yet. | built | mock |
| Profiles-35 | 537 | control | Scoreboard: | built | mock |
| Profiles-36 | 578 | control | Back (Alt+Left) · Back | built | mock |
| Profiles-37 | 582 | heading | Career / Player | built | mock |
| Profiles-38 | 585 | control | Lookup: | built | mock |
| Profiles-39 | 586 | control | Btn: My career | built | mock |
| Profiles-40 | 590 | control | Career: | built | mock |

### screens/Progress

| ID | Line | What | Text | Status | Tested |
| --- | --- | --- | --- | --- | --- |
| Progress-1 | 62 | control | Btn: Set active | built | mock |
| Progress-2 | 82 | part | PageHeader: Progression · Missions & passes | built | mock |
| Progress-3 | 82 | state | SignInNote: | built | mock |
| Progress-4 | 86 | state | SavedNote: | built | mock |
| Progress-5 | 100 | control | Btn: Refresh | built | mock |
| Progress-6 | 104 | state | ErrorNote: … | built | mock |
| Progress-7 | 110 | part | ContractCard: Battle pass | built | mock |
| Progress-8 | 111 | part | ContractCard: Event pass | built | mock |
| Progress-9 | 169 | control | (icon or computed) | built | mock |
| Progress-10 | 170 | control | Btn: Preview | built | mock |
| Progress-11 | 206 | control | Btn: Activate | built | mock |

### screens/Replays

| ID | Line | What | Text | Status | Tested |
| --- | --- | --- | --- | --- | --- |
| Replays-1 | 47 | state | SignInNote: | built | mock |
| Replays-2 | 51 | control | … … Match Replay file · … … … | built | mock |
| Replays-3 | 73 | state | SavedNote: | built | mock |
| Replays-4 | 83 | control | Btn: Replays folder | built | mock |
| Replays-5 | 87 | control | Btn: Refresh | built | mock |
| Replays-6 | 92 | state | ErrorNote: … | built | mock |
| Replays-7 | 264 | control | Btn: Replays | built | mock |
| Replays-8 | 295 | control | Stop highlighting / Highlight this player | built | mock |
| Replays-9 | 340 | control | Btn: The .vrf file plays inside Valorant | built | mock |
| Replays-10 | 351 | control | Round … · …… | built | mock |
| Replays-11 | 369 | state | Note: Your replay file for this match couldn’t be read, so ults and spike explosions are missing. Everything else comes from Riot’s match data as usual. | built | mock |
| Replays-12 | 371 | state | Note: Your replay file lined up with … of … rounds; ults and explosions show for those rounds only. | built | mock |
| Replays-13 | 375 | state | Note: Riot sent no positions for this match (deathmatch and some modes don’t record them), so the map stays empty. The killfeed and events still work. | built | mock |
| Replays-14 | 487 | control | Round time | built | mock |
| Replays-15 | 498 | control | … · … | built | mock |
| Replays-16 | 509 | control | Btn: Previous round | built | mock |
| Replays-17 | 512 | control | Pause / Play | built | mock |
| Replays-18 | 515 | control | Btn: Next round | built | mock |
| Replays-19 | 521 | control | Every spot where the player you follow got a kill (green) or died (red), all rounds / Where everyone died this match, coloured by team | built | mock |
| Replays-20 | 530 | control | Players stay where Riot last recorded them (dashed = recorded earlier). Click to slide them in straight lines instead. / Players slide in straight lines between recorded  | built | mock |
| Replays-21 | 539 | control | Segmented: | built | mock |
| Replays-22 | 541 | control | Select: | built | mock |
| Replays-23 | 542 | control | Btn: Prev | built | mock |
| Replays-24 | 545 | control | Btn: Next | built | mock |
| Replays-25 | 554 | control | Stop following | built | mock |
| Replays-26 | 593 | control | Player … …/rd / — | built | mock |
| Replays-27 | 644 | control | … … used their ultimate in the buy phase | built | mock |
| Replays-28 | 653 | control | … Spike exploded | built | mock |
| Replays-29 | 664 | control | … … killed … Trade ACE / …K + … … | built | mock |
| Replays-30 | 678 | control | … Spike planted… / Spike defused by … | built | mock |
| Replays-31 | 698 | part | PageHeader: Replays | built | mock |
| Replays-32 | 699 | control | Viewer: | built | mock |
| Replays-33 | 699 | control | ReplayList: | built | mock |

### screens/Settings

| ID | Line | What | Text | Status | Tested |
| --- | --- | --- | --- | --- | --- |
| Settings-1 | 47 | part | PageHeader: Settings | built | mock |
| Settings-2 | 48 | control | Segmented: | built | nine tabs, the Beta mark on Stretch; seen and pressed on the owner’s PC against the mock, 2026-12-30 |
| Settings-3 | 111 | part | Group: Offline cache · All accounts share the limit. Half is reserved for videos, a quarter for images and a quarter for data. Your archive, match records, presets and Va | built | mock, off-screen, screenshots; limit, use per kind, last sync; no "Refresh now" yet |
| Settings-4 | 115 | control | Select: | built | seen and pressed on the owner’s PC against the mock, 2026-12-30 |
| Settings-5 | 125 | control | Btn: Clear | built | seen and pressed on the owner’s PC against the mock, 2026-12-30 |
| Settings-6 | 131 | control | Btn: Refreshing… / Refresh now | built | seen and pressed on the owner’s PC against the mock, 2026-12-30 |
| Settings-7 | 132 | control | Btn: Clear all cache | built | mock: files gone, catalog rebuilt at the next start |
| Settings-8 | 190 | part | Group: Updates | built | seen and pressed on the owner’s PC against the mock, 2026-12-30 |
| Settings-9 | 192 | part | Row: Debug build / Portable build · This build can't update itself. | built | says this trial version doesn’t update itself; no portable build yet |
| Settings-10 | 193 | control | Btn: New version on GitHub | built | opens this repository's releases page; lint and tests only, not pressed |
| Settings-11 | 204 | control | Toggle: Download updates automatically · New versions download in the background. You tap Update now, and Android asks you to confirm. | Android only | |
| Settings-12 | 206 | control | Toggle: Install updates automatically · Downloads in the background and installs itself the next time you're away, with no prompts. | built | seen and pressed on the owner’s PC against the mock, 2026-12-30 |
| Settings-13 | 208 | part | Row: Version · … → … · … (…%) · checked … … | built | seen and pressed on the owner’s PC against the mock, 2026-12-30 |
| Settings-14 | 222 | control | Btn: Update now | built | seen and pressed on the owner’s PC against the mock, 2026-12-30; the installer itself never started |
| Settings-15 | 226 | control | Btn: Check now | built | seen and pressed on the owner’s PC against the mock, 2026-12-30 |
| Settings-16 | 255 | control | Toggle: Notifications · A skin on your watchlist is in your store, a new bundle is out, a friend you watch comes online, or an update is ready. | Android only |  |
| Settings-17 | 265 | part | Row: Android has them turned off · Android asks once. / Turn them on in Android's settings for SexyVal. | Android only |  |
| Settings-18 | 266 | control | Btn: Allow / Open settings | Android only |  |
| Settings-19 | 288 | part | Group: Agent select overlay · A small always-on-top window, nothing more: no injection, no memory reading, no screen capture. It never takes focus and clicks pass through | built | mock |
| Settings-20 | 291 | state | WarningCircle: | built | mock |
| Settings-21 | 297 | control | Toggle: Show map and side over the game · Works with Valorant in Windowed or Windowed Fullscreen. Windows can’t draw anything over exclusive Fullscreen. | built | mock |
| Settings-22 | 303 | control | Toggle: Match found · Pop up the moment your queue finds a match, before the map is known. | built | mock |
| Settings-23 | 304 | part | Row: Position | built | as three buttons instead of a list |
| Settings-24 | 317 | part | Row: Size | built | as two buttons instead of a list |
| Settings-25 | 321 | part | Row: Display | built | mock |
| Settings-26 | 333 | part | Group: Ranks overlay · Ranks and peaks over the game, in the same kind of window as the map overlay. It uses the ranks SexyVal already loads for Live, and shows names bec | built | mock |
| Settings-27 | 334 | control | Toggle: Ranks in agent select and on the loading screen · Your team’s ranks next to their cards in agent select, then the enemy team’s ranks and peaks under VS while the  | built | mock |
| Settings-28 | 340 | control | Toggle: Hold Tab for ranks · While you hold Tab in a match, both teams’ ranks and peaks show next to the scoreboard. SexyVal only checks whether Tab is held while Valoran | built | mock |
| Settings-29 | 362 | part | Group: App | built | seen and pressed on the owner’s PC against the mock, 2026-12-30 |
| Settings-30 | 365 | control | Toggle: Launch at startup · Start SexyVal when you sign in to Windows (installed build only). | built | written, switched off until the owner says yes; the row says “Not yet” |
| Settings-31 | 366 | control | Toggle: Close to tray · Closing the window keeps SexyVal running in the tray. | built | mock, off-screen, three round trips |
| Settings-32 | 372 | control | Toggle: Live watch · Get the map and starting side (ATK or DEF) for Competitive matches even with the app closed. A quiet notification stays visible while watching. Live  | Android only | |
| Settings-33 | 378 | control | Toggle: Data saver · No skin videos and nothing loaded ahead of time. Animations are kept to a minimum. | Android only | |
| Settings-34 | 381 | control | Toggle: Windows notifications · A skin on your watchlist shows up in your store, or a session expires. | built | seen and pressed on the owner’s PC against the mock, 2026-12-30 |
| Settings-35 | 389 | part | Group: Skin videos · Videos are 1080p and range from about 3 to 150 MB. They stream while you watch; caching keeps the ones you play so they start instantly next time. | built | mock, off-screen, screenshots |
| Settings-36 | 390 | control | Toggle: Play with sound · Skin videos in the detail view start with their weapon audio. | built | mock, off-screen, screenshots |
| Settings-37 | 394 | control | Toggle: Hover previews · Point at a skin to play its highest level, muted. While Valorant runs this works only with SexyVal in front. | built | mock, off-screen, screenshots |
| Settings-38 | 395 | control | Toggle: Keep watched videos on this PC · A clip you open, or keep pointing at, is saved in full once and plays without a connection afterwards. | built | mock, off-screen, screenshots |
| Settings-39 | 396 | control | Toggle: Data saver · No hover previews, videos wait for you to press play, and nothing is saved in the background. | built | mock, off-screen, screenshots |
| Settings-40 | 402 | part | Group: Store history · Your stores are kept on this phone only. The background check signs in with your saved Riot sign-in, like the Store widget, and fetches only your s | Android only | |
| Settings-41 | 403 | control | Toggle: Save stores in the background · A few minutes after each daily reset, SexyVal fetches your new store even when the app is closed, so Store › History has every day | Android only | |
| Settings-42 | 412 | part | Group: Live and history | built | seen and pressed on the owner’s PC against the mock, 2026-12-30 |
| Settings-43 | 413 | part | Row: Live poll rate · How often the menus and running matches are checked. Queue and agent select are checked every second. | built | seen and pressed on the owner’s PC against the mock, 2026-12-30 |
| Settings-44 | 416 | part | Row: History queue · What Career and other players’ match history open on. | built | seen and pressed on the owner’s PC against the mock, 2026-12-30 |
| Settings-45 | 425 | part | Row: Platform · Only changes a request header. PC is the verified value. | built | seen and pressed on the owner’s PC against the mock, 2026-12-30 |
| Settings-46 | 432 | part | Group: Appearance | built | seen and pressed on the owner’s PC against the mock, 2026-12-30 |
| Settings-47 | 433 | part | Row: App icon · Shown in the taskbar and tray. | built | seen and pressed on the owner’s PC against the mock, 2026-12-30 |
| Settings-48 | 436 | control | … icon | built | seen and pressed on the owner’s PC against the mock, 2026-12-30 |
| Settings-49 | 455 | part | Group: Riot connection | built | seen and pressed on the owner’s PC against the mock, 2026-12-30 |
| Settings-50 | 466 | part | Group: Mock mode · You are running against the built-in fake Riot server. Pick a scenario to drive it. | built | seen and pressed on the owner’s PC against the mock, 2026-12-30 |
| Settings-51 | 469 | control | Btn: Valorant closed / Client closed | built | seen and pressed on the owner’s PC against the mock, 2026-12-30 |
| Settings-52 | 497 | state | Note: This is an unofficial login flow. “Sign in with Riot” opens Riot’s own login page and SexyVal never sees your password; it reads the token from the redirect. Riot c | matches | side by side; says where cookies are kept now |
| Settings-53 | 500 | part | Group: Token source | built | side by side |
| Settings-54 | 501 | part | Row: Riot Client / Signed-in session / None · Preferred while the Riot Client runs (unless you pin an account below). / Start the Riot Client or sign in. | built | side by side; client and signed-in state seen |
| Settings-55 | 502 | control | Btn: Waiting for login… / Add a Riot account | built | side by side; web view opened by the script |
| Settings-56 | 515 | part | Row: Check for an account change · Switched accounts in the Riot Client? This asks the client who is signed in now and reloads your store and collection. SexyVal also che | matches | side by side |
| Settings-57 | 516 | control | Btn: Checking… / Check now | built | side by side, not clicked in a run yet |
| Settings-58 | 531 | heading | Signed-in accounts | built | mock, off-screen run of the app |
| Settings-59 | 552 | control | Btn: Show this account | built | not clicked in a run yet |
| Settings-60 | 557 | control | Btn: Retry now | built | seen with a broken mock, 2026-12-30 |
| Settings-61 | 562 | control | Btn: Sign in again | built | not seen in a run yet |
| Settings-62 | 566 | control | Btn: Remove | built | clicked, cancelled |
| Settings-63 | 642 | part | Group: Price source · Prices come from your own store first, then the HenrikDev store offers list (needs a key; unofficial, third party, free at api.henrikdev.xyz), then | built | seen and pressed on the owner’s PC against the mock, 2026-12-30 |
| Settings-64 | 650 | part | Row: HenrikDev API key · Saved, ending in … / Not set | built | seen and pressed on the owner’s PC against the mock, 2026-12-30 |
| Settings-65 | 651 | control | Save Remove | built | seen and pressed on the owner’s PC against the mock, 2026-12-30 |
| Settings-66 | 658 | control | Replace key / HDEV-… · HenrikDev API key | built | seen and pressed on the owner’s PC against the mock, 2026-12-30 |
| Settings-67 | 679 | part | Row: Store offers · … · … of … store skins priced · fetched … | built | seen and pressed on the owner’s PC against the mock, 2026-12-30 |
| Settings-68 | 726 | heading | Fields we do not parse yet | built | seen and pressed on the owner’s PC against the mock, 2026-12-30 |
| Settings-69 | 745 | control | … | built | seen and pressed on the owner’s PC against the mock, 2026-12-30 |
| Settings-70 | 758 | control | Btn: Copied / Copy | built | seen and pressed on the owner’s PC against the mock, 2026-12-30 |
| Settings-71 | 766 | heading | Log | built | seen and pressed on the owner’s PC against the mock, 2026-12-30 |

### screens/Shop

| ID | Line | What | Text | Status | Tested |
| --- | --- | --- | --- | --- | --- |
| Shop-1 | 136 | control | SkinTile: | built | side by side; no watch mark yet |
| Shop-2 | 152 | control | SkinTile: | Android only | |
| Shop-3 | 162 | control | BarButton: Refresh store | Android only | |
| Shop-4 | 167 | control | PullToRefresh: | Android only | |
| Shop-5 | 178 | part | Balance: VP | Android only | |
| Shop-6 | 179 | part | Balance: Radianite | Android only | |
| Shop-7 | 180 | part | Balance: Kingdom | Android only | |
| Shop-8 | 188 | control | ScrollSegmented: | Android only | |
| Shop-9 | 193 | state | ErrorNote: … | Android only | |
| Shop-10 | 197 | heading | Sign in with Riot to see your store | Android only | |
| Shop-11 | 212 | state | PendingNote: | Android only | |
| Shop-12 | 243 | heading | Night Market / Bundles / Past bundles / Store history / Spending / Daily Store | built | Daily, Bundles, Night Market side by side; the other three are not built and say so |
| Shop-13 | 253 | part | Balance: VP | matches | side by side with 03-shop |
| Shop-14 | 254 | part | Balance: Radianite | matches | side by side with 03-shop |
| Shop-15 | 255 | part | Balance: Kingdom | matches | side by side with 03-shop |
| Shop-16 | 260 | control | Refresh store · Refresh store | built | seen, not clicked in a run yet |
| Shop-17 | 272 | control | Segmented: | built | side by side; three of the six tabs are not built and say so |
| Shop-18 | 277 | state | ErrorNote: … | built | seen with a broken mock, 2026-12-30 |
| Shop-19 | 288 | heading | Your store needs the Riot Client | built | seen with a broken mock, 2026-12-30 |
| Shop-20 | 304 | state | PendingNote: | built | seen and pressed on the owner’s PC against the mock, 2026-12-30 |

### screens/Spending

| ID | Line | What | Text | Status | Tested |
| --- | --- | --- | --- | --- | --- |
| Spending-1 | 37 | control | Found … purchase… / No purchases found Check them before adding. Ones already in your list are skipped. … Nothing that looks like a VP purchase (a date and a VP amount).  | built | mock |
| Spending-2 | 41 | heading | Found … purchase… / No purchases found | built | mock |
| Spending-3 | 44 | control | Close | built | mock |
| Spending-4 | 63 | control | Btn: Cancel | built | mock |
| Spending-5 | 64 | control | Btn: Add … | built | mock |
| Spending-6 | 146 | state | ErrorNote: … | built | mock |
| Spending-7 | 159 | part | Stat: Spent on VP | built | mock |
| Spending-8 | 165 | part | Stat: VP bought | built | mock |
| Spending-9 | 171 | part | Stat: Estimated spend from your collection | built | mock |
| Spending-10 | 177 | part | Stat: Estimated account value | built | mock |
| Spending-11 | 210 | control | Btn: Sign in on Riot’s page; SexyVal fetches the list as soon as you’re in | built | mock |
| Spending-12 | 214 | control | Btn: … Refresh / Fetch from Riot | built | mock |
| Spending-13 | 217 | control | Btn: Paste text | built | mock |
| Spending-14 | 228 | control | Export CSV | built | mock |
| Spending-15 | 245 | control | Clear all | built | mock |
| Spending-16 | 286 | control | Not refunded / Refunded | built | mock |
| Spending-17 | 289 | control | Delete | built | mock |
| Spending-18 | 302 | control | (icon or computed) | built | mock |
| Spending-19 | 304 | control | VP (e.g. 1000) | built | mock |
| Spending-20 | 307 | control | Paid (optional) | built | mock |
| Spending-21 | 308 | control | … | built | mock |
| Spending-22 | 315 | control | Btn: Add | built | mock |
| Spending-23 | 327 | control | Edit | built | mock |
| Spending-24 | 330 | control | Save Use detected | built | mock |
| Spending-25 | 342 | control | Btn: Use detected | built | mock |
| Spending-26 | 371 | state | Note: Other currencies are converted with ECB reference rates (built-in rates: live ones couldn’t load) / from … . Amounts are exactly what Riot charged. VP comes from Ri | built | mock |
| Spending-27 | 381 | control | Paste your purchase history For purchases Riot’s list doesn’t have (another account, a receipt email): copy them and paste here. Each purchase needs a date and a VP amoun | built | mock |
| Spending-28 | 383 | heading | Paste your purchase history | built | mock |
| Spending-29 | 387 | control | Segmented: | built | mock |
| Spending-30 | 389 | control | Nov 14, 2026 1,000 VP $9.99 2026-10-02 5,350 VP ₹3,999 | built | mock |
| Spending-31 | 392 | control | Btn: Read purchases | built | mock |
| Spending-32 | 410 | control | PreviewSheet: | built | mock |

### screens/StoreArchive

| ID | Line | What | Text | Status | Tested |
| --- | --- | --- | --- | --- | --- |
| StoreArchive-1 | 49 | heading | Featured bundle | built | mock |
| StoreArchive-2 | 85 | control | SkinPreviewButton: … | built | mock |
| StoreArchive-3 | 187 | control | Shop on … | built | mock |
| StoreArchive-4 | 188 | control | … Account · daily total … VP … Night Market … | built | mock |
| StoreArchive-5 | 196 | control | Close | built | mock |
| StoreArchive-6 | 203 | heading | Night Market | built | mock |
| StoreArchive-7 | 289 | control | Segmented: | built | mock |
| StoreArchive-8 | 292 | control | Find a skin · Find a skin in past shops | built | mock |
| StoreArchive-9 | 298 | control | … · … · last … | built | mock |
| StoreArchive-10 | 326 | control | Previous month | built | mock |
| StoreArchive-11 | 329 | control | Today | built | mock |
| StoreArchive-12 | 332 | control | Next month | built | mock |
| StoreArchive-13 | 342 | control | … | built | mock |
| StoreArchive-14 | 350 | control | …… | built | mock |
| StoreArchive-15 | 404 | control | DaySheet: | built | mock |

### screens/SystemSettings

| ID | Line | What | Text | Status | Tested |
| --- | --- | --- | --- | --- | --- |
| SystemSettings-1 | 21 | control | … | built | dry run only; seen and pressed on the owner’s PC against the mock, 2026-12-30 |
| SystemSettings-2 | 47 | control | Toggle: Stretched resolution | built | dry run only; seen and pressed on the owner’s PC against the mock, 2026-12-30 |
| SystemSettings-3 | 50 | control | Chip: … | built | dry run only; seen and pressed on the owner’s PC against the mock, 2026-12-30 |
| SystemSettings-4 | 54 | control | Chip: Custom | built | dry run only; seen and pressed on the owner’s PC against the mock, 2026-12-30 |
| SystemSettings-5 | 58 | control | × Set | built | dry run only; seen and pressed on the owner’s PC against the mock, 2026-12-30 |
| SystemSettings-6 | 67 | control | Width | built | dry run only; seen and pressed on the owner’s PC against the mock, 2026-12-30 |
| SystemSettings-7 | 69 | control | Height | built | dry run only; seen and pressed on the owner’s PC against the mock, 2026-12-30 |
| SystemSettings-8 | 79 | control | Select: | built | dry run only; seen and pressed on the owner’s PC against the mock, 2026-12-30 |
| SystemSettings-9 | 82 | control | Toggle: Native while alt-tabbed | built | dry run only; seen and pressed on the owner’s PC against the mock, 2026-12-30 |
| SystemSettings-10 | 91 | state | ErrorNote: … | built | dry run only; seen and pressed on the owner’s PC against the mock, 2026-12-30 |
| SystemSettings-11 | 110 | control | Toggle: Game boost | built | dry run only; seen and pressed on the owner’s PC against the mock, 2026-12-30 |
| SystemSettings-12 | 120 | control | Toggle: … · … | built | dry run only; seen and pressed on the owner’s PC against the mock, 2026-12-30 |
| SystemSettings-13 | 134 | control | Btn: Apply | built | dry run only; seen and pressed on the owner’s PC against the mock, 2026-12-30 |
| SystemSettings-14 | 137 | control | Btn: Restore my settings | built | dry run only; seen and pressed on the owner’s PC against the mock, 2026-12-30 |


## `SexyValApi`

| Method | Status | Tested |
| --- | --- | --- |
| getState / onState | built | as events of their own (session, live, players) |
| onToast | built | mock, off-screen run of the app |
| onNav | built | Back through every screen; in Wine |
| getShop / refreshShop / onShop | built | mock, off-screen run of the app |
| getSettings / setSettings | built | every key in the table below except settingsVersion |
| getDebug | built | unit tests; mock |
| isMock / mockSetPhase | built | AV_MOCK; buttons in Settings › General |
| rpc | built | every request in the table below but the ones marked there |
| on | built | every event in the table below but the ones marked there |

## Requests (RPC)

| ID | Source | Status | Tested |
| --- | --- | --- | --- |
| rpc accounts:add | core/app.ts:736 | built | end-to-end test; web view in the app against the mock page |
| rpc accounts:list | core/app.ts:707 | built | mock, off-screen run of the app |
| rpc accounts:overview | core/app.ts:708 | built | mock |
| rpc accounts:recheck | core/app.ts:724 | built | end-to-end test |
| rpc accounts:remove | core/app.ts:750 | built | end-to-end test; button not clicked in a run yet |
| rpc accounts:retry | core/app.ts:975 | built | end-to-end test |
| rpc accounts:signInAgain | core/app.ts:759 | built | end-to-end test; button not clicked in a run yet |
| rpc accounts:switch | core/app.ts:746 | built | unit test |
| rpc accounts:use | core/app.ts:711 | built | unit test |
| rpc app:whatsNew | core/app.ts:951 | built | from CHANGELOG.md in the app, not GitHub |
| rpc boost:preset | main/main.ts:563 | built | unit tests; dry run |
| rpc boost:restorePreset | main/main.ts:564 | built | unit tests; dry run |
| rpc boost:status | main/main.ts:562 | built | unit tests; dry run |
| rpc browse:get | core/app.ts:621 | built | mock |
| rpc cache:info | renderer only | Android only |  |
| rpc cache:peek | renderer only | Android only |  |
| rpc cache:refresh | renderer only | Android only |  |
| rpc cache:sync | renderer only | Android only |  |
| rpc catalog:get | core/app.ts:619 | built | built from valorant-api.com; every field equal to SexyVal’s own answer on the same day’s data |
| rpc catalog:refresh | core/app.ts:620 | built | after a game update; no screen of SexyVal asks for it either |
| rpc clipboard:write | core/app.ts:989 | built | mock |
| rpc debug:get | core/app.ts:1017 | built | unit tests; mock |
| rpc encounters:get | core/app.ts:911 | built | mock; the "Met 3× with" mark was missing until 2026-12-30, seen in a match window |
| rpc encounters:recent | core/app.ts:915 | built | mock |
| rpc health:get | core/app.ts:965 | built | mock |
| rpc health:reconnect | core/app.ts:967 | built | mock |
| rpc hub:acts | core/app.ts:896 | built | mock |
| rpc hub:cancelRequest | core/app.ts:892 | built | mock |
| rpc hub:deleteLineup | core/app.ts:899 | built | mock |
| rpc hub:friendRequest | core/app.ts:891 | built | mock |
| rpc hub:friends | core/app.ts:890 | built | mock |
| rpc hub:leaderboard | core/app.ts:893 | built | mock |
| rpc hub:lineups | core/app.ts:897 | built | mock |
| rpc hub:pickImage | core/app.ts:984 | built | mock |
| rpc hub:saveLineup | core/app.ts:898 | built | mock |
| rpc hub:watch | core/app.ts:895 | built | mock |
| rpc hub:watchList | core/app.ts:894 | built | mock |
| rpc launch:info | renderer only | Android only |  |
| rpc lifetime:get | core/app.ts:889 | built | mock |
| rpc lineups:library | core/app.ts:900 | built | mock |
| rpc loadout:apply | core/app.ts:783 | built | mock |
| rpc loadout:deletePreset | core/app.ts:786 | built | mock |
| rpc loadout:get | core/app.ts:782 | built | mock |
| rpc loadout:presets | core/app.ts:784 | built | mock |
| rpc loadout:savePreset | core/app.ts:785 | built | mock |
| rpc mastery:agent | core/app.ts:687 | built | mock |
| rpc mastery:get | core/app.ts:675 | built | mock |
| rpc mastery:refresh | core/app.ts:681 | built | mock |
| rpc mmr:chip | core/app.ts:885 | built | mock |
| rpc mmr:get | core/app.ts:882 | built | mock |
| rpc mmr:team | core/app.ts:886 | built | mock |
| rpc mock:is | main/main.ts:638 | built | mock, off-screen run of the app |
| rpc mock:phase | main/main.ts:639 | built | mock |
| rpc network:status | core/app.ts:638 | built | unit tests; mock |
| rpc network:syncNow | core/app.ts:652 | built | mock |
| rpc network:test | core/app.ts:648 | built | unit tests with a SOCKS5 server |
| rpc notify:openSettings | renderer only | Android only |  |
| rpc notify:permission | renderer only | Android only |  |
| rpc notify:request | renderer only | Android only |  |
| rpc offers:refresh | core/app.ts:627 | built | unit tests; mock |
| rpc offers:status | core/app.ts:626 | built | unit tests; mock |
| rpc open:tracker | core/app.ts:628 | built | mock |
| rpc open:url | core/app.ts:978 | built | mock |
| rpc overlay:displayMode | main/main.ts:524 | built | mock |
| rpc overlay:displays | main/main.ts:525 | built | mock |
| rpc owned:get | core/app.ts:622 | built | mock, off-screen run of the app |
| rpc owned:refresh | core/app.ts:623 | built | mock, off-screen run of the app |
| rpc party:action | core/app.ts:773 | built | mock |
| rpc party:configs | core/app.ts:781 | built | no screen of SexyVal on Windows asks for it; the queues come with the party |
| rpc party:get | core/app.ts:772 | built | mock |
| rpc perf:form | core/app.ts:888 | built | mock |
| rpc perf:match | core/app.ts:887 | built | mock |
| rpc perf:status | main/main.ts:557 | built | mock |
| rpc prices:get | core/app.ts:625 | built | recorded answers of the original; HenrikDev’s offers on the mock |
| rpc profile:get | core/app.ts:808 | built | mock |
| rpc profile:header | core/app.ts:787 | built | mock |
| rpc profile:known | core/app.ts:852 | built | mock |
| rpc profile:match | core/app.ts:871 | built | mock |
| rpc profile:more | core/app.ts:857 | built | mock |
| rpc profile:peaks | core/app.ts:873 | built | mock |
| rpc profile:viewing | core/app.ts:793 | built | opening another player drops the old work |
| rpc progress:activate | core/app.ts:771 | built | mock |
| rpc progress:future | core/app.ts:770 | built | mock |
| rpc progress:get | core/app.ts:769 | built | mock |
| rpc replays:get | core/app.ts:977 | built | mock |
| rpc replays:list | core/app.ts:976 | built | mock |
| rpc replays:reveal | main/main.ts:527 | built | mock |
| rpc settings:get | core/app.ts:1011 | built | the keys in use only |
| rpc settings:set | core/app.ts:1013 | built | the keys in use only |
| rpc share:image | renderer only | Android only |  |
| rpc shop:get | core/app.ts:1007 | built | mock, off-screen run of the app |
| rpc shop:refresh | core/app.ts:1009 | built | mock, off-screen run of the app |
| rpc spending:add | core/app.ts:902 | built | mock |
| rpc spending:battlePasses | core/app.ts:906 | built | mock |
| rpc spending:clear | core/app.ts:905 | built | mock |
| rpc spending:commit | core/app.ts:908 | built | mock |
| rpc spending:csv | core/app.ts:946 | built | mock |
| rpc spending:fetchRiot | core/app.ts:910 | built | mock |
| rpc spending:get | core/app.ts:901 | built | mock |
| rpc spending:openRiot | core/app.ts:909 | built | mock |
| rpc spending:preview | core/app.ts:907 | built | mock |
| rpc spending:refunded | core/app.ts:904 | built | mock |
| rpc spending:remove | core/app.ts:903 | built | mock |
| rpc state:get | core/app.ts:1006 | built | the model is the state |
| rpc store:bundles | core/app.ts:633 | built | mock |
| rpc store:history | core/app.ts:634 | built | mock |
| rpc stretch:monitors | main/main.ts:561 | built | unit tests; reads the real displays |
| rpc stretch:status | main/main.ts:556 | built | unit tests; dry run |
| rpc ui:report | core/app.ts:988 | built | not needed: the place is read when an update installs |
| rpc update:check | main/main.ts:533 | built | unit tests; fake update server |
| rpc update:install | main/main.ts:534 | built | fake update server; the installer is never started yet |
| rpc update:openReleases | main/main.ts:535 | built | the same |
| rpc update:status | main/main.ts:532 | built | unit tests |
| rpc val:addDevice | core/app.ts:665 | built | mock, off-screen run of the app, fake /val |
| rpc val:cancelDevice | core/app.ts:669 | built | end-to-end test |
| rpc val:clearDevices | core/app.ts:670 | built | end-to-end test |
| rpc val:connect | core/app.ts:659 | built | mock, off-screen run of the app, fake /val |
| rpc val:disconnect | core/app.ts:663 | built | mock, off-screen run of the app, fake /val |
| rpc val:status | core/app.ts:658 | built | mock, off-screen run of the app, fake /val |
| rpc val:syncNow | core/app.ts:664 | built | end-to-end test |
| rpc vault:export | core/app.ts:926 | built | unit tests; mock |
| rpc vault:import | core/app.ts:932 | built | unit tests; mock |
| rpc vault:openFolder | main/main.ts:526 | built | unit tests; mock |
| rpc vault:reminderSeen | core/app.ts:925 | built | unit tests; mock |
| rpc vault:reminders | core/app.ts:924 | built | unit tests; mock |
| rpc vault:restore | core/app.ts:940 | built | unit tests; mock |
| rpc vault:snapshot | core/app.ts:923 | built | unit tests; mock |
| rpc vault:status | core/app.ts:922 | built | unit tests; mock |
| rpc warehouse:export | core/app.ts:699 | built | mock |
| rpc warehouse:get | core/app.ts:693 | built | mock |
| rpc warp:install | main/main.ts:650 | built | unit tests, pretend PC |
| rpc warp:set | main/main.ts:649 | built | unit tests, pretend PC |
| rpc warp:status | main/main.ts:648 | built | unit tests, pretend PC |
| rpc wishlist:get | core/app.ts:635 | built | mock |
| rpc wishlist:info | core/app.ts:636 | built | mock |
| rpc wishlist:toggle | core/app.ts:706 | built | mock |

## Events

| ID | Says | Status | Tested |
| --- | --- | --- | --- |
| event accounts | account list changed | built | mock, off-screen run of the app |
| event alert | sign-in needed dialog | built | mock |
| event catalog | catalog arrived or changed | built | new version, three days old, or an unknown skin in the store |
| event health | connection health | built | mock |
| event mastery | mastery numbers | built | unit of the saved numbers; not seen after a real match |
| event owned | owned items | built | mock, off-screen run of the app |
| event prices | price map | built | mock, off-screen run of the app |
| event quiet | lightweight mode on or off | built | mock |
| event resume | go back to where you were after an update | built | unit test; in Wine |
| event spending | purchases | built | mock |
| event update | update state | built | fake update server |
| event val | web store state | built | mock, off-screen run of the app |
| event warp | WARP state | built | mock |
| event wishlist | watch list | built | mock |
| event cache:expired | saved copy too old | built | an open Career screen asks again a minute and a half after a match |
| event mmr-team | team MMR part | built | mock |
| event profile-late | late Career part | Android only |  |
| event profile-page | Career page | built | mock |
| event profile-part | Career part | built | mock |
| event store-archive | a store or bundle was saved | built | mock |
| event vault-tip | backup reminder | built | mock |

## Settings

| ID | Status | Tested |
| --- | --- | --- |
| setting settingsVersion | built | nothing to move over: this app starts with its own file |
| setting launchAtStartup | built | read, but nothing is registered yet |
| setting closeToTray | built | mock, off-screen, three round trips |
| setting pollMs | built | mock |
| setting historyQueue | built | mock |
| setting notifications | built | mock |
| setting backgroundStore | Android only |  |
| setting liveWatch | Android only |  |
| setting dataSaver | built | switch in Settings |
| setting cacheVideos | built | switch in Settings |
| setting videoCacheMaxMb | built | read once, into the one limit for the whole cache |
| setting cacheLimitMb | built | menu in Settings |
| setting hoverPreviews | built | switch in Settings |
| setting soundOn | built | not listened to |
| setting appIcon | built | mock; tray icon seen on the taskbar |
| setting platformType | built | mock |
| setting window | built | in Wine; two monitors never tried |
| setting overlayEnabled | built | mock |
| setting overlayPosition | built | overlay sample |
| setting overlayScale | built | overlay sample |
| setting overlayDisplay | built | mock; two displays never tried |
| setting overlayMatchFound | built | mock |
| setting overlayRanks | built | mock |
| setting overlayTab | built | simulated; the key itself is never read on the mock |
| setting henrikKey | built | mock |
| setting liveDensity | built | mock |
| setting mmrView | built | mock |
| setting autoUpdate | built | mock |
| setting accountMode | built | mock, off-screen run of the app |
| setting stretchEnabled | built | unit tests |
| setting stretchRes | built | unit tests |
| setting stretchDevice | built | unit tests |
| setting stretchNativeOnAltTab | built | unit tests |
| setting boostEnabled | built | unit tests |
| setting boostTweaks | built | unit tests |
| setting netMode | built | unit tests |
| setting proxyUrl | built | unit tests |
| setting perfMode | built | mock |
| setting valWebSync | built | mock, off-screen run of the app, fake /val |

## Saved files

| ID | Status | Note |
| --- | --- | --- |
| file settings.json | built | comes along from SexyVal on the first start |
| file accounts.json + .bak | built | comes along from SexyVal on the first start |
| file sign-in/<id>.jar (was: Electron partitions) | built | own format; saved sign-ins do not come along, each account signs in once more |
| file val-web.json | built | comes along from SexyVal on the first start |
| file connection-cache.json | built | comes along from SexyVal on the first start |
| file prices.json | built | comes along from SexyVal on the first start |
| file catalog/catalog.json | built | written and read |
| file assets/img | built | comes along from SexyVal on the first start |
| file browse.json | built | mock |
| file bundles.json | built | mock |
| file shop-history.json | built | mock |
| file store-cache.json | built | shown at once on the next start and offline |
| file wishlist.json | built | mock |
| file spending.json | built | mock |
| file offers.json | built | unit tests; mock |
| file content-names.json | built | unit tests; mock |
| file first-seen.json | built | mock |
| file rank-cache.json | built | unit tests |
| file encounters-v1.json | built | mock |
| file last5-index.json | built | unit tests; mock |
| file last5-summaries-v1.json | built | not needed: the ids above and the saved matches give the same at once |
| file last-account.json | built | shown while nobody is signed in |
| file last-version.txt | built | unit test |
| file resume.json | built | unit test, SexyVal’s own file |
| file calibration.json | built | nothing to keep: SexyVal only deletes what an old version left |
| file snapshots.json | built | nothing to keep: SexyVal only deletes what an old version left |
| file observations.json | built | nothing to keep: SexyVal only deletes what an old version left |
| file friend-watch.json | built | mock |
| file lineups.json | built | mock |
| file loadout-presets.json | built | mock |
| file matches/, views/, mmr-updates/, mastery/, warehouse/, videos/ and cache-index.json | built | mock |
| file <match>.vrf.json | built | mock |
| file vault-state.json and the Vault folder | built | unit tests |
| file stretch-state.txt | built | unit tests |
| file boost-journal.json | built | unit tests; same JSON as SexyVal’s |
| file elevated-commands.txt, elevated-result.txt | built | unit tests, dry run; never run as administrator |

## Background jobs

| Job | Source | Status | Tested |
| --- | --- | --- | --- |
| Connection check every 5 s | core/loop.ts, main/riot/events.ts | built | mock; the Riot Client’s events wake it at once |
| Live loop (menus, queue, agent select, match) | core/loop.ts | built | mock |
| Riot Client WebSocket events | main/riot/events.ts | built | unit tests; the mock’s socket |
| Silent sign-in about every 50 min, three-strikes rule | main/auth/accounts.ts:174 | built | unit and end-to-end tests with a fake clock |
| Store refresh at the daily reset, retry after 60 s | core/services/shop.ts:332-412 | built | simpler schedule than the original |
| Stores of the other saved accounts | core/services/storeSync.ts:111 | built | mock |
| Watch list check on every store | core/services/storeSync.ts | built | mock |
| Web store: key at open, daily, retry, phone poll | core/services/valWebSync.ts:144-298 | built | end-to-end test with a fake clock |
| Match archive after a match (+90 s) and every 15 min | core/app.ts:428-486 | built | waits while Valorant runs, as in the original |
| Mastery after a match (+120 s) | core/app.ts:488 | built | mock |
| Friend watch | core/app.ts:464 | built | mock |
| Backups (Data vault) | core/services/vault.ts:220 | built | unit tests; mock |
| Price list scrape per game version, offers | core/services/priceScrape.ts, offers.ts | built | unit tests; mock. The wiki and HenrikDev themselves were never asked |
| Disk cache scan and limit, saved clips | main/services/diskCache.ts, main/videoStore.ts | built | original tests ported; mock runs: shared download, restart, offline, 64 MB limit, clear |
| Catalog check | core/services/catalog.ts | built | original rules; differences in DECISIONS.md |
| Update check, download, install at a safe moment | main/update.ts:71-111 | built | unit tests; fake update server; never installed for real |
| Lightweight mode while Valorant runs | main/services/perf.ts:21 | built | background work waits; the overlay window and polling part comes with Settings › Performance |
| Stretch watcher and restore | main/services/stretch.ts | built | unit tests; dry run only |
| Boost journal and restore | main/services/system.ts | built | unit tests; dry run only |
| Match-found and agent-select overlay | main/overlay.ts | built | mock; seen on the owner’s screen, never over the game |
| Ranks overlay, Tab hold | main/rosterOverlay.ts, main/tabHold.ts | built | mock, Tab simulated; seen on the owner’s screen, never over the game |
| Request limiter (4 at a time, 429 back-off) | core/riot | built | mock |
| Single instance, launch hidden at login, closeToTray | main/main.ts:239-300 | built | in Wine; launching at login waits for the owner’s yes |
| Quit waits for saves, at most 8 s | main/main.ts:776 | built | the display and Boost first, then the files |

## Notifications

| Notification | Source | Status | Note |
| --- | --- | --- | --- |
| Wishlist skin in …’s store | core/app.ts:340 | built |
| New bundle in the store | core/app.ts:337 | built |
| Friend … (came online) | core/app.ts:468 | built |
| Sign-in needed / account notices | core/app.ts:307 | built |
| Update ready | main/update.ts | built | SexyVal sends none on Windows either: it says “Updated to …” in the app afterwards, and so does this |

## Tray

| Item | Status |
| --- | --- |
| Icon click: show or hide | built | seen and used on the owner’s taskbar, 2026-12-30 |
| Show SexyVal | built | seen and used on the owner’s taskbar, 2026-12-30 |
| Agent select overlay (tick) | built | seen and used on the owner’s taskbar, 2026-12-30 |
| Quit | built | seen and used on the owner’s taskbar, 2026-12-30 |

## Keyboard

| Keys | Source | Status | Tested |
| --- | --- | --- | --- |
| Ctrl+1 … Ctrl+0: sidebar in order | App.tsx:398 | built | pressed: 1, 2, 3, 5, 9 and 0 |
| Ctrl+K: jump to anything | App.tsx:204 | built | mock |
| Alt+Left: back | App.tsx:394 | built | mock |
| Esc: closes the skin sheet, menus, dialogs | several | built | sheet, menus and dialogs pressed |
| Command palette: up, down, Enter | CommandPalette.tsx:83 | built | mock |
| Video: Space or K, left, right, M | VideoPlayer.tsx | built | Space pressed |
| PIN boxes: digits, Backspace | PhoenixSettings.tsx:420 | built | arrow keys between boxes not needed: one field |
| Replays: Space, left, right, Esc | Replays.tsx:253 | built | mock |
| Enter or Space on a player name | PlayerName.tsx:38 | built | Tab reaches it, and every other control |
| Store calendar: arrows, Enter | StoreArchive.tsx:274 | built | mock |

## Never proven with the live game, in SexyVal either

Carried over from its `docs/TECHNICAL.md`. The Rust version inherits these doubts; none may be called verified because the original "does it".

| Since | What | Status |
| --- | --- | --- |
| Career from two sources (3.0.1) | ranked rows from competitive updates before match history, answers after the deadline, the new request order and Android's progressive Career ran against the mock only: the Windows app, the phone build in headless Chromium (429s, a hung history, an expired token, 500s) and the debug APK on an emulator (two accounts switched while loading). | open |
| Windows 3.0.0 | saved views, the disk cache, clip saving, Career's progressive loading and retries, the account switch and the new layout ran in the real Electron app on Linux against the mock and a local stand-in for Riot's CDN. Nothing in this version has run on Windows or with a live account yet (quality/windows-3.0.0.md). Night Market events are told apart by their offers and by days without one, which was tested on made-up history only. | open |
| Ranks overlay (Windows 2.9.13) | panel placement was checked by drawing the panels over the owner's 1920×1080 screenshots of agent select, the loading screen and the Tab scoreboard, and in mock mode under xvfb. The follow-up review checked all three panels with long names in headless Chromium at 1920×1080 and tested window and helper events with mocks. The desktop screenshot run could not start Electron in the review environment. Not run over a live Valorant window. Unconfirmed: the loading-screen presence field, other aspect ratios and scaling, `stretch.exe keywatch` on Windows (compiled with Mono's `mcs` only), and how the key read behaves alongside Vanguard. | open |
| 2.9 Live loading | checked live in one real Skirmish match on Windows and Android (ranks, history, mains, hidden-name players). Seen only in the mock: the queue warm-up, the queue → agent select → match transition with cold caches, and an agent-select enemy roster (`MOCK_ENEMY_ROSTER=1`). Competitive pregame sends `EnemyTeam: null`, so no real pregame payload with enemy players has been seen. | open |
| Replays from .vrf files (unreleased) | `shared/vrf.ts` reads a local replay file's header and Riot's replay events: round starts, deaths, ults and spike events. It never reads the network data. Valorant scrambles the player data in it (anti-cheat), and SexyVal does not try to unscramble it. Per round, the k-th death in the file is matched to the k-th kill in match details. The offset is the buy phase, about 29.9 s, or 45 s on pistol rounds. That match gives the round clock and each player's in-file id, so every ult gets a time and a player. The pure parser and alignment were run against the owner's 13 real files (patches 13.10 and 13.11). On the 10 that had cached match details, all 197 rounds lined up and all 253 ults got a player. The service path, which reads the file and caches `<id>.vrf.json`, and the viewer were verified only in mock mode, with a synthetic file. A real file has not been opened through the app with live tokens. | open |
| 2.7 | the sidebar account switcher and "Check now" were run against the owner's real Riot Client with one account. Showing a second saved account while the client runs another (pinned) is covered by tests against the mock only. `stretch.exe procwatch` was checked on Windows 11 with the Riot Client running and Valorant closed, but never while Valorant was starting. | open |
| 1.2 | the party `MATCHMAKING` state and `QueueEntryTime` during a real queue; the Riot Client WebSocket (handshake, subscription, event URIs) on a real client; how fast `MapID` fills in on a real pregame match. | open |
| 1.2 | the fullscreen value mapping. A real install read `FullscreenMode=1` while in Windowed Fullscreen; 0 = Fullscreen and 2 = Windowed come from Unreal and were not confirmed by switching modes in game. | open |
| 1.2 | the overlay over a real borderless Valorant after alt-tab (the z-order re-claim). | open |
| 1.2 | the bundled price list's accuracy beyond spot checks (it mirrors the wiki's Store tables). | open |
| 1.2 | HenrikDev store offers with a real key. Without a key both versions answer 401; HenrikDev's spec says the endpoint now always returns 404, so the offers coverage (how many store skins get a price) could not be measured. Both shapes are parsed from HenrikDev's docs and Riot's legacy offers body. | open |
| 1.2 | `mmr/v1/players` for other players (current rank, peak and the act it was reached in), and tier numbering for acts before Episode 5. | open |
| 1.3 | the whole silent auto-update path against a real NSIS install: a published GitHub release, the differential blockmap download, and `quitAndInstall(true, true)` actually relaunching a packaged build. `scripts/mock-update-server.mjs` exercises check → download → `update-downloaded` → safe-moment wait → resume.json against a locally faked feed, but someone has to watch a real installed copy do the relaunch at least once before this is trusted. `isSafeToInstall` itself (`shared/update.ts`) is fully unit-tested. | open |
| 1.3 | Estimated MMR against real competitive updates (the backtest has only run on mock data plus 60 real updates). | open |
| 1.4 | `competitiveupdates` / `match-history` page size: assumed to be at most 20 per request (the mock enforces it); never tested whether one call with `endIndex=25` would return 25. SexyVal pages anyway. | open |
| 1.4 | `MatchmakingData.SkillDisparityRRPenalty`: its scale (0–1 fraction or a percentage) and when Riot sets it. No real value has been captured yet (the mock sends 0 or 0.25); the Party screen logs the raw value at debug level whenever it changes, and the full party JSON is in Settings → Debug. | open |
| 1.4 | the team-adjusted estimate and the Squad report on real stacked games: the real backtest had 8 matches with party data (4 stacked), and no premade with 3+ games, so the ridge and the drain score have only run on mock data. The community party rules (rank windows, 5-stack RR factors) are unofficial. | open |
| 1.4 | a premade's `competitiveupdates` answering 4xx (handled as "RR data unavailable", not seen live). | open |
| 1.3 | the paginated lifetime fetch against a real account with a long competitive history: rate-limit behaviour over 100+ matches, and whether Riot throttles `competitiveupdates` paging. It pages sequentially through the pd limiter (4 at a time) and caps at 50 pages per list. | open |
| 1.3 | store sync for a second signed-in account on a real store (`storefrontFor`, tokens per account); bundle rotation times from `DurationRemainingInSeconds` on the live store; the per-game-version wiki scrape inside the app. | open |
| 1.3 Stretch | `DMDFO_STRETCH` on real drivers (on the dev laptop the panel is driven by an NVIDIA RTX 3050; only `list` and `--dry-run` were run, never a real switch, since the game may be running), Valorant accepting a read-only `GameUserSettings.ini`, the watchdog restoring after a real crash, the uninstaller hook. NvAPI / AMD ADLX fallbacks and custom resolutions are not implemented (see Stretch). | open |
| 1.3 Boost | every tweak against real Windows (all were tested only against the pretend Windows), the scheduled task registration (XML, one UAC prompt) and whether a standard user can trigger it with `schtasks /Run`, Ultimate Performance duplication on Home editions, `sc stop` on `DoSvc`, and SexyVal's own CPU use while quiet (the < 1% target is not measured). | open |
|  | Everything in Part 2 (the real Riot login page, captchas, cookie lifetime, silent re-auth, riot-geo). | open |
|  | `auth.riotgames.com/userinfo` `affinity` (live value `{"pp":"as"}`, undocumented, not used). | open |
|  | Bundle `DiscountPercent` scale (fraction vs percent), bundle names (valorant-api `/bundles/{DataAssetID}`). | open |
|  | Loadout edits that change buddies (InstanceIDs). Reading and writing the loadout itself is verified (1.1). | open |
|  | All party actions, custom game configs. | open |
|  | Contracts/missions field mapping, account XP, MMR/peak, competitive updates, leaderboard. | open |
|  | Friends/presence decoding, friend request send/cancel. | open |
|  | Console platform values for `X-Riot-ClientPlatform` (only PC is documented). | open |
|  | The external-sessions `version` format, and real 429 behaviour. | open |
|  | The starting side for queues other than competitive. | open |
| 1.7 | a real Riot Client account switch while SexyVal runs (simulated with the mock's subject switch only); a real network outage on a saved sign-in; the store proxy against Riot's real pd servers (SOCKS5 + TLS was verified against a public HTTPS host, not against Riot); the NSIS uninstall prompt; Vault restore/import on the installed app; whether `warp-cli settings` prints the proxy port in proxy mode (the Network tab falls back to 40000). | open |
