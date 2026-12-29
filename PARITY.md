# Parity with SexyVal 3.0.1

Everything SexyVal 3.0.1 (`v3.0.1`, 509605d) has on Windows, and where Awesome Valorant stands. The screen rows, requests, settings and files were read out of the source by `tools/make-parity.mjs`; from here on this file is kept by hand.

**Status**
- `missing`: not there, or only partly (the last column says what is).
- `built`: works in the Rust app, tested as the last column says. Not yet compared in every detail.
- `matches`: compared with the original side by side, same look and behaviour.
- `verified live`: worked with the real account.
- `Android only`: not part of this app.

After the cache, tray and first Live slices (2026-12-29): **5 matches, 140 built, 649 missing**, 34 Android only. At gate 1: 5, 106, 683. Nothing is `verified live`: the Rust app has only ever talked to the mock.

A row of kind `control` with `…` holds text the program works out. One row can stand for a repeated control (every tile, every account).

## Screens

### App

| ID | Line | What | Text | Status | Tested |
| --- | --- | --- | --- | --- | --- |
| App-1 | 117 | control | Connection health | missing | |
| App-2 | 125 | control | Switch Riot account or check for an account change · Riot accounts | missing | |
| App-3 | 186 | control | … | missing | |
| App-4 | 204 | control | Jump to anything (Ctrl+K) | missing | |
| App-5 | 227 | control | HealthPanel: | missing | |
| App-6 | 228 | control | AccountSwitcher: | missing | |
| App-7 | 229 | control | ConnectionPill: | missing | |
| App-8 | 439 | control | Sidebar: | missing | |
| App-9 | 453 | control | ProfilesScreen: | missing | |
| App-10 | 456 | control | HubScreen: | missing | |
| App-11 | 474 | heading | Sign-in needed | missing | |
| App-12 | 479 | control | Btn: Later | missing | |
| App-13 | 482 | control | Btn: Sign in again | missing | |
| App-14 | 495 | control | CommandPalette: | missing | |

### components/AccountSwitcher

| ID | Line | What | Text | Status | Tested |
| --- | --- | --- | --- | --- | --- |
| AccountSwitcher-1 | 97 | control | Ask the Riot Client who is signed in now and reload the store and collection | missing | |
| AccountSwitcher-2 | 110 | control | Option: Riot Client | missing | |
| AccountSwitcher-3 | 125 | control | Option: | missing | |
| AccountSwitcher-4 | 142 | control | Waiting for Riot login… / Add a Riot account | missing | |
| AccountSwitcher-5 | 156 | control | Manage… | missing | |
| AccountSwitcher-6 | 166 | control | … Switching… … | missing | |

### components/CommandPalette

| ID | Line | What | Text | Status | Tested |
| --- | --- | --- | --- | --- | --- |
| CommandPalette-1 | 78 | control | Go to a screen, type Name#Tag, or search a skin | missing | |
| CommandPalette-2 | 101 | control | SkinPreviewButton: … | missing | |

### components/HealthPanel

| ID | Line | What | Text | Status | Tested |
| --- | --- | --- | --- | --- | --- |
| HealthPanel-1 | 62 | control | Btn: Reconnect | missing | |
| HealthPanel-2 | 66 | control | Btn: Vault folder | missing | |
| HealthPanel-3 | 71 | control | Btn: Accounts… | missing | |
| HealthPanel-4 | 76 | control | Btn: Network… | missing | |

### components/HoverPreview

| ID | Line | What | Text | Status | Tested |
| --- | --- | --- | --- | --- | --- |
| HoverPreview-1 | 153 | control | … | built | mock: enter, cross, leave, scroll, open; plays from disk the second time |

### components/PlayerName

| ID | Line | What | Text | Status | Tested |
| --- | --- | --- | --- | --- | --- |
| PlayerName-1 | 27 | control | Copy …… | missing | |
| PlayerName-2 | 60 | control | Btn: Copies every Name#Tag, one per line, teams separated | missing | |

### components/RoundBreakdown

| ID | Line | What | Text | Status | Tested |
| --- | --- | --- | --- | --- | --- |
| RoundBreakdown-1 | 148 | state | ErrorNote: … | missing | |
| RoundBreakdown-2 | 157 | heading | Why you won / Why you lost / How it went | missing | |
| RoundBreakdown-3 | 166 | heading | Rounds | missing | |
| RoundBreakdown-4 | 173 | control | Round …… | missing | |
| RoundBreakdown-5 | 222 | state | ErrorNote: No recent matches with round data yet. | missing | |
| RoundBreakdown-6 | 225 | state | SavedNote: | missing | |
| RoundBreakdown-7 | 229 | heading | Last … matches, round by round | missing | |
| RoundBreakdown-8 | 232 | control | Btn: Working… / Refresh | missing | |
| RoundBreakdown-9 | 249 | heading | What wins you rounds | missing | |
| RoundBreakdown-10 | 253 | heading | What loses you rounds | missing | |
| RoundBreakdown-11 | 258 | heading | Your lobbies, learned | missing | |
| RoundBreakdown-12 | 269 | heading | Teammates (2+ games with you) | missing | |
| RoundBreakdown-13 | 293 | heading | Match by match | missing | |

### components/SkinDetail

| ID | Line | What | Text | Status | Tested |
| --- | --- | --- | --- | --- | --- |
| SkinDetail-1 | 116 | control | Sheet: Skin | Android only | |
| SkinDetail-2 | 123 | control | Close | built | mock, off-screen run of the app; next to 08-collection-drawer-video |
| SkinDetail-3 | 254 | control | VideoPlayer: | built | mock, off-screen run of the app |
| SkinDetail-4 | 305 | control | Btn: … Watching · notifications are off / Watching / Watch | missing | |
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
| VideoPlayer-2 | 159 | control | (icon or computed) | missing | |
| VideoPlayer-3 | 213 | state | WarningCircle: | built | unit test: a clip that is missing |
| VideoPlayer-4 | 215 | control | Retry | built | not clicked in a run yet |
| VideoPlayer-5 | 230 | control | Play video | missing | |
| VideoPlayer-6 | 235 | control | Replay | built | clip check: end, then replay |
| VideoPlayer-7 | 245 | control | Pause / Play | built | mock, off-screen run of the app |
| VideoPlayer-8 | 248 | control | Seek | built | mock, off-screen run of the app |
| VideoPlayer-9 | 269 | control | Mute / Unmute | built | not listened to: checks are always muted |
| VideoPlayer-10 | 272 | control | Exit full screen / Full screen | missing | |

### components/WhatsNew

| ID | Line | What | Text | Status | Tested |
| --- | --- | --- | --- | --- | --- |
| WhatsNew-1 | 22 | control | Updated from … What’s new in … … Got it | missing | |
| WhatsNew-2 | 25 | heading | What’s new in … | missing | |
| WhatsNew-3 | 41 | control | Btn: Got it | missing | |

### components/kit

| ID | Line | What | Text | Status | Tested |
| --- | --- | --- | --- | --- | --- |
| kit-1 | 33 | control | … | missing | |
| kit-2 | 55 | control | Segmented: | missing | |
| kit-3 | 61 | state | WarningCircle: | missing | |
| kit-4 | 128 | state | Note: Reconnect to see …. / Start the Riot Client or sign in (Settings › Accounts) to see …. Valorant can stay closed. | missing | |

### components/lifetime

| ID | Line | What | Text | Status | Tested |
| --- | --- | --- | --- | --- | --- |
| lifetime-1 | 31 | control | Our own estimate from RR changes and lobby ranks…. Riot doesn’t show real MMR. | missing | |
| lifetime-2 | 56 | control | MatchLinePhone: | Android only | |
| lifetime-3 | 58 | control | Unknown … · … · … · …… after – / …/…/… … ACS / – …% HS / – – / …… RR – ≈… / – | missing | |
| lifetime-4 | 180 | state | ErrorNote: … | missing | |
| lifetime-5 | 198 | state | SavedNote: | missing | |
| lifetime-6 | 202 | heading | Lifetime | missing | |
| lifetime-7 | 228 | part | GroupTable: Agents | missing | |
| lifetime-8 | 229 | part | GroupTable: Maps | missing | |
| lifetime-9 | 233 | part | LineChart: Rank across acts | missing | |
| lifetime-10 | 236 | control | MatchLine: | missing | |
| lifetime-11 | 239 | control | Btn: Loading… / Load 20 more | missing | |
| lifetime-12 | 257 | control | Unknown – … · … · … – / …/…/… …… ≈… TRS / … ACS | missing | |

### components/players

| ID | Line | What | Text | Status | Tested |
| --- | --- | --- | --- | --- | --- |
| players-1 | 206 | part | FloatTip: SV Score … | missing | |
| players-2 | 276 | control | Opens tracker.gg in your browser | missing | |
| players-3 | 349 | control | Show lifetime and estimated MMR | missing | |
| players-4 | 368 | control | Full profile | missing | |

### components/squad

| ID | Line | What | Text | Status | Tested |
| --- | --- | --- | --- | --- | --- |
| squad-1 | 78 | heading | How you queue | missing | |
| squad-2 | 243 | part | Img: Their rank: … | missing | |
| squad-3 | 276 | part | Metric: Adjusted impact · Ridge regression over your window: your RR per game with them, other premades, 5-stacks and lobby difficulty held fixed (our own estimate). | missing | |
| squad-4 | 279 | part | Metric: With vs without · Your RR per game with them minus without them, shrunk for small samples (× n / (n + 5)). Thin line: 80% interval…. | missing | |
| squad-5 | 282 | part | Metric: In your losses · Their ACS against the whole lobby in the games you lost together (z-score: 0 = lobby average), and how often they had the lowest ACS on your team | missing | |
| squad-6 | 294 | control | Hide / Show … game s | missing | |
| squad-7 | 367 | heading | Squad | missing | |

### components/ui

| ID | Line | What | Text | Status | Tested |
| --- | --- | --- | --- | --- | --- |
| ui-1 | 152 | control | … | missing | |
| ui-2 | 231 | control | — | missing | |
| ui-3 | 252 | control | … … … | missing | |
| ui-4 | 371 | control | … … | missing | |
| ui-5 | 418 | control | Dismiss | missing | |

### components/warp

| ID | Line | What | Text | Status | Tested |
| --- | --- | --- | --- | --- | --- |
| warp-1 | 71 | control | Btn: Install Cloudflare WARP | missing | |
| warp-2 | 77 | control | Btn: Retry | missing | |
| warp-3 | 84 | control | Segmented: | missing | |

### screens/Collection

| ID | Line | What | Text | Status | Tested |
| --- | --- | --- | --- | --- | --- |
| Collection-1 | 52 | part | Sparkle: Animated | missing | |
| Collection-2 | 67 | control | Battle Pass, Event Pass and agent-gear rewards are hidden. Click to show them. / Hide Battle Pass, Event Pass and agent-gear rewards | built | side by side with 07-collection |
| Collection-3 | 82 | control | … … … … | built | counts checked against the original for all 1,401 skins |
| Collection-4 | 128 | control | Filters … | built | opened and closed |
| Collection-5 | 157 | control | … | missing | |
| Collection-6 | 172 | control | All tiers | built | seen |
| Collection-7 | 178 | control | CheckRow: | built | seen, not ticked in a run yet |
| Collection-8 | 180 | control | CheckRow: Battle Pass & rewards | built | seen, not ticked in a run yet |
| Collection-9 | 181 | control | CheckRow: Standard (free) | built | not clicked in a run yet |
| Collection-10 | 185 | control | Segmented: | built | seen |
| Collection-11 | 188 | control | Reset filters | built | not clicked in a run yet |
| Collection-12 | 275 | state | SavedNote: | missing | |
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
| DataRecovery-1 | 25 | state | ErrorNote: … | missing | |
| DataRecovery-2 | 49 | control | Btn: Snapshot now | missing | |
| DataRecovery-3 | 53 | control | Btn: Open folder | missing | |
| DataRecovery-4 | 81 | heading | Versions | missing | |
| DataRecovery-5 | 94 | control | Btn: Restore | missing | |
| DataRecovery-6 | 116 | heading | Back up somewhere safe | missing | |
| DataRecovery-7 | 121 | control | Toggle: Include cached match details · Larger file (… matches), so replays and lifetime stats work offline right away. | missing | |
| DataRecovery-8 | 123 | control | Btn: Export .sxyval… | missing | |
| DataRecovery-9 | 126 | control | Btn: Import… | missing | |
| DataRecovery-10 | 144 | control | Toggle: Remind me to back up · An occasional tip (about once a month). | missing | |
| DataRecovery-11 | 147 | state | Note: The vault lives outside the install folder, so uninstalling or reinstalling SexyVal keeps it, and a fresh install restores what’s missing on first start. It doesn’t | missing | |
| DataRecovery-12 | 167 | control | Btn: Open vault folder | missing | |
| DataRecovery-13 | 170 | control | Btn: Dismiss | missing | |
| DataRecovery-14 | 173 | control | Btn: Don’t remind me | missing | |

### screens/Hub

| ID | Line | What | Text | Status | Tested |
| --- | --- | --- | --- | --- | --- |
| Hub-1 | 37 | control | Open …#… | missing | |
| Hub-2 | 45 | control | Watching: you get a notification when they come online or finish a match / Watch: notify me when they come online or finish a match · Stop watching … / Watch … | missing | |
| Hub-3 | 54 | control | Open profile · Open …'s profile | missing | |
| Hub-4 | 86 | control | Search friends · Search friends | missing | |
| Hub-5 | 95 | state | Note: Sign in to see your friends. / Friends and presence come from the Riot Client’s local chat API. Start the Riot Client to see them (a web sign-in can’t reach chat). | missing | |
| Hub-6 | 113 | state | ErrorNote: … | missing | |
| Hub-7 | 125 | control | FriendRow: | missing | |
| Hub-8 | 129 | state | Note: No friends yet. | missing | |
| Hub-9 | 133 | control | Send friend request Send … | missing | |
| Hub-10 | 146 | control | Name#TAG | missing | |
| Hub-11 | 159 | control | Btn: Cancel | missing | |
| Hub-12 | 167 | state | Note: Removing friends and accepting incoming requests have no documented local endpoint, so they’re left to the Riot Client. | missing | |
| Hub-13 | 180 | state | SignInNote: | missing | |
| Hub-14 | 184 | state | SavedNote: | missing | |
| Hub-15 | 188 | control | … | missing | |
| Hub-16 | 195 | control | Search Clear | missing | |
| Hub-17 | 203 | control | Find a player | missing | |
| Hub-18 | 205 | control | Btn: Clear | missing | |
| Hub-19 | 208 | control | Btn: Prev | missing | |
| Hub-20 | 209 | control | Btn: Next | missing | |
| Hub-21 | 244 | control | … … … | missing | |
| Hub-22 | 280 | part | Img: Minimap | missing | |
| Hub-23 | 324 | part | PageHeader: Hub · Hub | missing | |
| Hub-24 | 326 | control | TabBar: | missing | |
| Hub-25 | 335 | control | Friends: | missing | |

### screens/Insights

| ID | Line | What | Text | Status | Tested |
| --- | --- | --- | --- | --- | --- |
| Insights-1 | 80 | heading | Your history and insights | missing | |
| Insights-2 | 84 | control | Segmented: | missing | |
| Insights-3 | 93 | control | Btn: Export CSV | missing | |
| Insights-4 | 96 | control | Btn: JSON | missing | |
| Insights-5 | 101 | state | ErrorNote: … | missing | |
| Insights-6 | 116 | heading | Insights | missing | |
| Insights-7 | 145 | part | LineChart: Rank over time | missing | |
| Insights-8 | 150 | part | LineChart: Win rate by month | missing | |
| Insights-9 | 153 | part | GroupTable: Maps | missing | |
| Insights-10 | 154 | part | GroupTable: Agents | missing | |
| Insights-11 | 155 | part | GroupTable: Acts | missing | |
| Insights-12 | 156 | state | Note: Rounds by side use Riot’s round results (Red attacks rounds 1–12). Opening duels count first deaths only for matches stored by SexyVal 1.7 or later. Win rates under | missing | |

### screens/Lineups

| ID | Line | What | Text | Status | Tested |
| --- | --- | --- | --- | --- | --- |
| Lineups-1 | 52 | control | … … · … · … · … … … Close | missing | |
| Lineups-2 | 56 | control | VideoPlayer: | missing | |
| Lineups-3 | 71 | control | Btn: Close | missing | |
| Lineups-4 | 89 | control | … | missing | |
| Lineups-5 | 171 | control | Select: | missing | |
| Lineups-6 | 172 | control | Segmented: | missing | |
| Lineups-7 | 174 | control | Favourites | missing | |
| Lineups-8 | 179 | control | Btn: Refresh | missing | |
| Lineups-9 | 184 | state | SavedNote: | missing | |
| Lineups-10 | 185 | state | ErrorNote: … | missing | |
| Lineups-11 | 191 | control | LineupMap: | missing | |
| Lineups-12 | 203 | control | … … … … · … · … | missing | |
| Lineups-13 | 214 | control | Remove from favourites / Add to favourites | missing | |
| Lineups-14 | 253 | state | Note: No lineups for this side or ability. / Blitz has no … lineups for … yet. Lineups exist mostly for agents with throwable or bouncing utility (Sova, Viper, Brimstone, | missing | |
| Lineups-15 | 263 | control | Blitz.gg | missing | |
| Lineups-16 | 269 | control | LineupSheet: | missing | |
| Lineups-17 | 296 | control | All agents … | missing | |
| Lineups-18 | 300 | control | All maps … | missing | |
| Lineups-19 | 314 | control | Btn: Delete | missing | |
| Lineups-20 | 329 | state | Note: No saved lineups yet. Add your own with screenshots and links. | missing | |
| Lineups-21 | 333 | control | Title (e.g. A main molly from spawn) | missing | |
| Lineups-22 | 335 | control | Agent … | missing | |
| Lineups-23 | 339 | control | Map … | missing | |
| Lineups-24 | 343 | control | Site … | missing | |
| Lineups-25 | 348 | control | Notes | missing | |
| Lineups-26 | 350 | control | https://… | missing | |
| Lineups-27 | 351 | control | Btn: Add link | missing | |
| Lineups-28 | 353 | control | Btn: Add image… | missing | |
| Lineups-29 | 358 | control | Btn: Save lineup | missing | |
| Lineups-30 | 371 | part | PageHeader: Lineups | missing | |

### screens/Live

| ID | Line | What | Text | Status | Tested |
| --- | --- | --- | --- | --- | --- |
| Live-1 | 18 | part | Waiting: Starting… | built | mock: screenshot |
| Live-2 | 23 | part | Waiting: Valorant is closed. Store, Collection, Loadout, Missions, Career and Hub still work. | built | mock: screenshot, own wording |
| Live-3 | 33 | control | Segmented: | missing | |
| Live-4 | 92 | heading | Waiting for Valorant | built | mock: side by side |
| Live-5 | 151 | heading | Live | built | mock: shows your Riot ID |
| Live-6 | 160 | heading | Last five matches | built | mock: screenshot |
| Live-7 | 202 | heading | Starting side | built | mock: screenshot |
| Live-8 | 297 | heading | Enemy ranks | missing | |
| Live-9 | 306 | control | Open full profile | missing | |
| Live-10 | 381 | heading | Unknown map | built | mock: side by side with 21 and 22 |
| Live-11 | 396 | control | Btn: Loadout and skins | missing | |
| Live-12 | 410 | part | TeamColumn: Your team · …/… locked | built | mock: side by side with 21 |
| Live-13 | 411 | part | TeamColumn: Enemy team · …/… locked | built | mock: side by side with 21; with a full roster in unit tests only |
| Live-14 | 418 | part | TeamColumn: Your team · …/… locked | Android only | |
| Live-15 | 433 | part | TeamColumn: Enemy team · …/… locked | Android only | |
| Live-16 | 583 | part | TeamColumn: Players · … | built | mock: not seen yet, unit test only |
| Live-17 | 586 | part | TeamColumn: Your team | built | mock: side by side with 22; no Tracker Score estimate yet |
| Live-18 | 587 | part | TeamColumn: Enemy team | built | mock: side by side with 22; no Tracker Score estimate yet |

### screens/Loadout

| ID | Line | What | Text | Status | Tested |
| --- | --- | --- | --- | --- | --- |
| Loadout-1 | 217 | part | PageHeader: Loadout | missing | |
| Loadout-2 | 218 | state | SignInNote: | missing | |
| Loadout-3 | 255 | state | SavedNote: | missing | |
| Loadout-4 | 259 | control | Btn: Reload | missing | |
| Loadout-5 | 264 | state | ErrorNote: … | missing | |
| Loadout-6 | 287 | control | SkinPreviewButton: … | missing | |
| Loadout-7 | 318 | heading | Player | missing | |
| Loadout-8 | 322 | part | Img: Player card | missing | |
| Loadout-9 | 327 | control | Select: | missing | |
| Loadout-10 | 368 | control | Toggle: Hide account level · Other players do not see your level. | missing | |
| Loadout-11 | 369 | control | Toggle: Incognito · Your name is hidden in agent select and in game. | missing | |
| Loadout-12 | 376 | control | (icon or computed) | Android only | |
| Loadout-13 | 387 | control | Close (Esc) · Close … | missing | |
| Loadout-14 | 404 | control | Btn: Watch | missing | |
| Loadout-15 | 416 | control | SkinChip: Standard | missing | |
| Loadout-16 | 418 | control | SkinChip: | missing | |
| Loadout-17 | 433 | control | … (not owned) | missing | |
| Loadout-18 | 494 | heading | Presets | missing | |
| Loadout-19 | 496 | control | Save | missing | |
| Loadout-20 | 508 | control | Name this loadout | missing | |
| Loadout-21 | 517 | control | Btn: Load | missing | |
| Loadout-22 | 520 | control | Delete … | missing | |
| Loadout-23 | 548 | control | Btn: Dismiss | missing | |
| Loadout-24 | 560 | control | Btn: Discard | missing | |
| Loadout-25 | 563 | control | Btn: Reconnect to apply | missing | |

### screens/Mastery

| ID | Line | What | Text | Status | Tested |
| --- | --- | --- | --- | --- | --- |
| Mastery-1 | 182 | control | … … / … … … No data / Not played / Lifetime … | missing | |
| Mastery-2 | 293 | part | Stat: Act Level | missing | |
| Mastery-3 | 294 | part | Stat: Lifetime Level | missing | |
| Mastery-4 | 295 | part | Stat: Mastery Points | missing | |
| Mastery-5 | 319 | part | Source: MP per level is from the VALORANT Wiki (community-edited, checked …); the points themselves are Riot’s | missing | |
| Mastery-6 | 339 | part | Stat: Portrait | missing | |
| Mastery-7 | 342 | part | Stat: Next reward tier | missing | |
| Mastery-8 | 345 | part | Stat: Rewards unlocked | missing | |
| Mastery-9 | 348 | part | Stat: Matches cached | missing | |
| Mastery-10 | 385 | part | Stat: Last Act | missing | |
| Mastery-11 | 389 | part | Source: Only Acts SexyVal saw you play in: the last level it saw | missing | |
| Mastery-12 | 405 | state | Note: MP per level comes from the VALORANT Wiki : Riot hasn’t published it. Level 1 needs … MP, Level 10 … in total. | missing | |
| Mastery-13 | 439 | state | Note: Riot started everyone at zero with patch 13.06 and doesn’t carry older playtime over. Player Support can’t change or erase Lifetime Mastery. | missing | |
| Mastery-14 | 649 | state | Note: Reward layout and Kingdom Credits prices are from the VALORANT Wiki (checked … ). Sprays, cards, titles, the gun buddy and the sidearm skin are this agent’s Agent G | missing | |
| Mastery-15 | 708 | state | Note: A read-only view of what Riot reports as equipped. Riot doesn’t publish names or art for Agent ID items, so equipped items show by id and the preview uses the agent | missing | |
| Mastery-16 | 711 | state | ErrorNote: Stat slots: … | missing | |
| Mastery-17 | 805 | control | Btn: All agents | missing | |
| Mastery-18 | 808 | control | Segmented: | missing | |
| Mastery-19 | 811 | state | ErrorNote: … | missing | |
| Mastery-20 | 812 | state | Note: No mastery data for this account yet. It appears after the first successful sync with Riot. | missing | |
| Mastery-21 | 845 | part | PageHeader: Agent Mastery | missing | |
| Mastery-22 | 853 | control | Btn: Ask Riot again | missing | |
| Mastery-23 | 861 | state | Note: Needs your account: start the Riot Client or sign in (Settings › Accounts). Valorant can stay closed. | missing | |
| Mastery-24 | 862 | state | ErrorNote: Start the Riot Client or sign in to load Agent Mastery. | missing | |
| Mastery-25 | 867 | state | Note: Offline: the saved copy from earlier . | missing | |
| Mastery-26 | 873 | state | Note: A new Act started since the last sync ( … ). Riot reset every Act Level; Lifetime Levels carry over. | missing | |
| Mastery-27 | 874 | state | ErrorNote: Riot didn’t answer ( … ). Showing the copy saved earlier . | missing | |
| Mastery-28 | 877 | control | Detail: | missing | |
| Mastery-29 | 892 | control | AgentCard: | missing | |
| Mastery-30 | 895 | state | Note: Agent list isn’t loaded yet (valorant-api.com). | missing | |

### screens/Mmr

| ID | Line | What | Text | Status | Tested |
| --- | --- | --- | --- | --- | --- |
| Mmr-1 | 134 | part | MultiLineChart: Rank, lobby average, team-adjusted signal and estimated MMR / Rank, lobby average and estimated MMR | missing | |
| Mmr-2 | 323 | state | PerformanceNote: | missing | |
| Mmr-3 | 516 | part | PageHeader: Estimated MMR | missing | |
| Mmr-4 | 516 | state | SignInNote: | missing | |
| Mmr-5 | 527 | state | SavedNote: | missing | |
| Mmr-6 | 531 | control | Look up Me | missing | |
| Mmr-7 | 538 | control | Name#TAG | missing | |
| Mmr-8 | 542 | control | Btn: Me | missing | |
| Mmr-9 | 548 | control | Segmented: | missing | |
| Mmr-10 | 557 | control | Btn: Refresh | missing | |
| Mmr-11 | 567 | control | … # … | missing | |
| Mmr-12 | 576 | state | ErrorNote: … | missing | |
| Mmr-13 | 600 | control | … | Android only | |

### screens/Party

| ID | Line | What | Text | Status | Tested |
| --- | --- | --- | --- | --- | --- |
| Party-1 | 34 | part | PageHeader: Party · Party & matchmaking | missing | |
| Party-2 | 35 | state | ErrorNote: Reconnect to see your party. / Needs tokens: start the Riot Client or sign in. | missing | |
| Party-3 | 36 | state | Note: Valorant is closed. Riot’s party service only tracks players who are online in Valorant, so there’s nothing to manage until the game is open. | missing | |
| Party-4 | 39 | state | Note: Valorant isn’t open, so there’s no party yet. Start the game and your party, queue and invites appear here. Friends you could play with right now: | Android only | |
| Party-5 | 43 | state | ErrorNote: … | missing | |
| Party-6 | 46 | state | Note: No party found. | missing | |
| Party-7 | 54 | control | … | missing | |
| Party-8 | 68 | control | Btn: Leave queue | missing | |
| Party-9 | 70 | control | Btn: Start queue | missing | |
| Party-10 | 72 | control | Btn: Set not ready / Set ready | missing | |
| Party-11 | 88 | control | Btn: Refresh pings | missing | |
| Party-12 | 106 | control | Btn: Kick | missing | |
| Party-13 | 112 | control | Btn: Leave party | missing | |
| Party-14 | 141 | control | Btn: Open / Closed | missing | |
| Party-15 | 150 | control | Btn: Disable | missing | |
| Party-16 | 152 | control | Btn: Generate | missing | |
| Party-17 | 157 | control | Invite by Name#Tag Invite | missing | |
| Party-18 | 165 | control | Name#TAG | missing | |
| Party-19 | 169 | control | Join by code Join | missing | |
| Party-20 | 178 | control | CODE | missing | |
| Party-21 | 190 | part | Btn: No documented endpoint to accept a request | missing | |
| Party-22 | 191 | control | Btn: Decline | missing | |
| Party-23 | 199 | state | Note: Not available: accepting invites or join requests, and transferring party leadership. Riot’s docs list no endpoints for these, so SexyVal doesn’t guess. Use the gam | missing | |

### screens/PhoenixSettings

| ID | Line | What | Text | Status | Tested |
| --- | --- | --- | --- | --- | --- |
| PhoenixSettings-1 | 50 | part | Row: Store connection · No proxy entered below, so store requests go direct. / Applies to store and wallet requests only. Sign-in and live game data always go direct. | missing | |
| PhoenixSettings-2 | 51 | control | Segmented: | missing | |
| PhoenixSettings-3 | 66 | control | socks5://127.0.0.1:40000 | missing | |
| PhoenixSettings-4 | 67 | control | Btn: Test | missing | |
| PhoenixSettings-5 | 82 | control | Btn: Use WARP’s proxy | missing | |
| PhoenixSettings-6 | 101 | heading | Sync status | missing | |
| PhoenixSettings-7 | 102 | control | Btn: Sync now | missing | |
| PhoenixSettings-8 | 143 | state | Note: A failed sync never signs an account out or clears its store: the last good store stays on screen with the time it was fetched, and the next rotation tries again. U | missing | |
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
| PhoenixSettings-21 | 380 | control | Btn: Clear / Cancel | missing | |
| PhoenixSettings-22 | 402 | control | PIN digit … | built | typed |
| PhoenixSettings-23 | 450 | part | Row: Lightweight mode · Keeps SexyVal out of the game’s way. Live, overlay, account switching and your store never wait. | missing | |
| PhoenixSettings-24 | 480 | heading | What lightweight mode changes | missing | |
| PhoenixSettings-25 | 490 | state | ErrorNote: Loading… | missing | |

### screens/Profiles

| ID | Line | What | Text | Status | Tested |
| --- | --- | --- | --- | --- | --- |
| Profiles-1 | 50 | control | Match · … … … … Close … … … … Click a name to copy it; the agent icon or arrow opens the profile. Peak is the player’s highest rank across acts. ADR, HS%, first bloods an | missing | |
| Profiles-2 | 51 | control | Match details | missing | |
| Profiles-3 | 61 | control | Btn: Close | missing | |
| Profiles-4 | 64 | state | ErrorNote: … | missing | |
| Profiles-5 | 86 | control | Open profile | missing | |
| Profiles-6 | 91 | control | Open profile · Open …’s profile | missing | |
| Profiles-7 | 163 | control | Filter | missing | |
| Profiles-8 | 177 | control | Open profile · Open profile | missing | |
| Profiles-9 | 286 | part | Fact: At your recent average of +… per win and −… per loss…. | missing | |
| Profiles-10 | 309 | control | Look up Recent … | missing | |
| Profiles-11 | 316 | control | Look up Name#TAG · Look up a player by Riot ID | missing | |
| Profiles-12 | 324 | control | … | missing | |
| Profiles-13 | 408 | state | SavedNote: | missing | |
| Profiles-14 | 410 | control | TabBar: | missing | |
| Profiles-15 | 417 | control | Queue | missing | |
| Profiles-16 | 421 | control | Agent | missing | |
| Profiles-17 | 425 | control | Map | missing | |
| Profiles-18 | 429 | control | Result | missing | |
| Profiles-19 | 435 | control | Played since · Played since | missing | |
| Profiles-20 | 443 | control | Btn: Clear | missing | |
| Profiles-21 | 453 | control | Btn: Try again | missing | |
| Profiles-22 | 456 | control | MatchLine: | missing | |
| Profiles-23 | 471 | control | Btn: Show all queues | missing | |
| Profiles-24 | 478 | control | Btn: Clear filters | missing | |
| Profiles-25 | 484 | control | Btn: Load the rest | missing | |
| Profiles-26 | 490 | control | Btn: Riot is busy. Retry older matches | missing | |
| Profiles-27 | 492 | control | Btn: Look further back | missing | |
| Profiles-28 | 504 | part | LineChart: Rank rating | missing | |
| Profiles-29 | 512 | part | DeltaBars: RR changes | missing | |
| Profiles-30 | 524 | part | LineChart: K/D | missing | |
| Profiles-31 | 528 | part | LineChart: ACS | missing | |
| Profiles-32 | 533 | control | LifetimeSection: | missing | |
| Profiles-33 | 534 | control | RecentPlayers: | missing | |
| Profiles-34 | 535 | state | ErrorNote: This player isn’t loaded yet. | missing | |
| Profiles-35 | 537 | control | Scoreboard: | missing | |
| Profiles-36 | 578 | control | Back (Alt+Left) · Back | missing | |
| Profiles-37 | 582 | heading | Career / Player | missing | |
| Profiles-38 | 585 | control | Lookup: | missing | |
| Profiles-39 | 586 | control | Btn: My career | missing | |
| Profiles-40 | 590 | control | Career: | missing | |

### screens/Progress

| ID | Line | What | Text | Status | Tested |
| --- | --- | --- | --- | --- | --- |
| Progress-1 | 62 | control | Btn: Set active | missing | |
| Progress-2 | 82 | part | PageHeader: Progression · Missions & passes | missing | |
| Progress-3 | 82 | state | SignInNote: | missing | |
| Progress-4 | 86 | state | SavedNote: | missing | |
| Progress-5 | 100 | control | Btn: Refresh | missing | |
| Progress-6 | 104 | state | ErrorNote: … | missing | |
| Progress-7 | 110 | part | ContractCard: Battle pass | missing | |
| Progress-8 | 111 | part | ContractCard: Event pass | missing | |
| Progress-9 | 169 | control | (icon or computed) | missing | |
| Progress-10 | 170 | control | Btn: Preview | missing | |
| Progress-11 | 206 | control | Btn: Activate | missing | |

### screens/Replays

| ID | Line | What | Text | Status | Tested |
| --- | --- | --- | --- | --- | --- |
| Replays-1 | 47 | state | SignInNote: | missing | |
| Replays-2 | 51 | control | … … Match Replay file · … … … | missing | |
| Replays-3 | 73 | state | SavedNote: | missing | |
| Replays-4 | 83 | control | Btn: Replays folder | missing | |
| Replays-5 | 87 | control | Btn: Refresh | missing | |
| Replays-6 | 92 | state | ErrorNote: … | missing | |
| Replays-7 | 264 | control | Btn: Replays | missing | |
| Replays-8 | 295 | control | Stop highlighting / Highlight this player | missing | |
| Replays-9 | 340 | control | Btn: The .vrf file plays inside Valorant | missing | |
| Replays-10 | 351 | control | Round … · …… | missing | |
| Replays-11 | 369 | state | Note: Your replay file for this match couldn’t be read, so ults and spike explosions are missing. Everything else comes from Riot’s match data as usual. | missing | |
| Replays-12 | 371 | state | Note: Your replay file lined up with … of … rounds; ults and explosions show for those rounds only. | missing | |
| Replays-13 | 375 | state | Note: Riot sent no positions for this match (deathmatch and some modes don’t record them), so the map stays empty. The killfeed and events still work. | missing | |
| Replays-14 | 487 | control | Round time | missing | |
| Replays-15 | 498 | control | … · … | missing | |
| Replays-16 | 509 | control | Btn: Previous round | missing | |
| Replays-17 | 512 | control | Pause / Play | missing | |
| Replays-18 | 515 | control | Btn: Next round | missing | |
| Replays-19 | 521 | control | Every spot where the player you follow got a kill (green) or died (red), all rounds / Where everyone died this match, coloured by team | missing | |
| Replays-20 | 530 | control | Players stay where Riot last recorded them (dashed = recorded earlier). Click to slide them in straight lines instead. / Players slide in straight lines between recorded  | missing | |
| Replays-21 | 539 | control | Segmented: | missing | |
| Replays-22 | 541 | control | Select: | missing | |
| Replays-23 | 542 | control | Btn: Prev | missing | |
| Replays-24 | 545 | control | Btn: Next | missing | |
| Replays-25 | 554 | control | Stop following | missing | |
| Replays-26 | 593 | control | Player … …/rd / — | missing | |
| Replays-27 | 644 | control | … … used their ultimate in the buy phase | missing | |
| Replays-28 | 653 | control | … Spike exploded | missing | |
| Replays-29 | 664 | control | … … killed … Trade ACE / …K + … … | missing | |
| Replays-30 | 678 | control | … Spike planted… / Spike defused by … | missing | |
| Replays-31 | 698 | part | PageHeader: Replays | missing | |
| Replays-32 | 699 | control | Viewer: | missing | |
| Replays-33 | 699 | control | ReplayList: | missing | |

### screens/Settings

| ID | Line | What | Text | Status | Tested |
| --- | --- | --- | --- | --- | --- |
| Settings-1 | 47 | part | PageHeader: Settings | missing | |
| Settings-2 | 48 | control | Segmented: | built | side by side with 24-settings-accounts; six of nine tabs are not built and say so, no Beta mark |
| Settings-3 | 111 | part | Group: Offline cache · All accounts share the limit. Half is reserved for videos, a quarter for images and a quarter for data. Your archive, match records, presets and Va | built | mock, off-screen, screenshots; limit, use per kind, last sync; no "Refresh now" yet |
| Settings-4 | 115 | control | Select: | missing | |
| Settings-5 | 125 | control | Btn: Clear | missing | |
| Settings-6 | 131 | control | Btn: Refreshing… / Refresh now | missing | |
| Settings-7 | 132 | control | Btn: Clear all cache | built | mock: files gone, catalog rebuilt at the next start |
| Settings-8 | 190 | part | Group: Updates | missing | |
| Settings-9 | 192 | part | Row: Debug build / Portable build · This build can't update itself. | missing | |
| Settings-10 | 193 | control | Btn: New version on GitHub | missing | |
| Settings-11 | 204 | control | Toggle: Download updates automatically · New versions download in the background. You tap Update now, and Android asks you to confirm. | Android only | |
| Settings-12 | 206 | control | Toggle: Install updates automatically · Downloads in the background and installs itself the next time you're away, with no prompts. | missing | |
| Settings-13 | 208 | part | Row: Version · … → … · … (…%) · checked … … | missing | |
| Settings-14 | 222 | control | Btn: Update now | missing | |
| Settings-15 | 226 | control | Btn: Check now | missing | |
| Settings-16 | 255 | control | Toggle: Notifications · A skin on your watchlist is in your store, a new bundle is out, a friend you watch comes online, or an update is ready. | missing | |
| Settings-17 | 265 | part | Row: Android has them turned off · Android asks once. / Turn them on in Android's settings for SexyVal. | missing | |
| Settings-18 | 266 | control | Btn: Allow / Open settings | missing | |
| Settings-19 | 288 | part | Group: Agent select overlay · A small always-on-top window, nothing more: no injection, no memory reading, no screen capture. It never takes focus and clicks pass through | missing | |
| Settings-20 | 291 | state | WarningCircle: | missing | |
| Settings-21 | 297 | control | Toggle: Show map and side over the game · Works with Valorant in Windowed or Windowed Fullscreen. Windows can’t draw anything over exclusive Fullscreen. | missing | |
| Settings-22 | 303 | control | Toggle: Match found · Pop up the moment your queue finds a match, before the map is known. | missing | |
| Settings-23 | 304 | part | Row: Position | built | as three buttons instead of a list |
| Settings-24 | 317 | part | Row: Size | built | as two buttons instead of a list |
| Settings-25 | 321 | part | Row: Display | missing | |
| Settings-26 | 333 | part | Group: Ranks overlay · Ranks and peaks over the game, in the same kind of window as the map overlay. It uses the ranks SexyVal already loads for Live, and shows names bec | missing | |
| Settings-27 | 334 | control | Toggle: Ranks in agent select and on the loading screen · Your team’s ranks next to their cards in agent select, then the enemy team’s ranks and peaks under VS while the  | missing | |
| Settings-28 | 340 | control | Toggle: Hold Tab for ranks · While you hold Tab in a match, both teams’ ranks and peaks show next to the scoreboard. SexyVal only checks whether Tab is held while Valoran | missing | |
| Settings-29 | 362 | part | Group: App | missing | |
| Settings-30 | 365 | control | Toggle: Launch at startup · Start SexyVal when you sign in to Windows (installed build only). | missing | |
| Settings-31 | 366 | control | Toggle: Close to tray · Closing the window keeps SexyVal running in the tray. | built | mock, off-screen, three round trips |
| Settings-32 | 372 | control | Toggle: Live watch · Get the map and starting side (ATK or DEF) for Competitive matches even with the app closed. A quiet notification stays visible while watching. Live  | Android only | |
| Settings-33 | 378 | control | Toggle: Data saver · No skin videos and nothing loaded ahead of time. Animations are kept to a minimum. | Android only | |
| Settings-34 | 381 | control | Toggle: Windows notifications · A skin on your watchlist shows up in your store, or a session expires. | missing | |
| Settings-35 | 389 | part | Group: Skin videos · Videos are 1080p and range from about 3 to 150 MB. They stream while you watch; caching keeps the ones you play so they start instantly next time. | built | mock, off-screen, screenshots |
| Settings-36 | 390 | control | Toggle: Play with sound · Skin videos in the detail view start with their weapon audio. | built | mock, off-screen, screenshots |
| Settings-37 | 394 | control | Toggle: Hover previews · Point at a skin to play its highest level, muted. While Valorant runs this works only with SexyVal in front. | built | mock, off-screen, screenshots |
| Settings-38 | 395 | control | Toggle: Keep watched videos on this PC · A clip you open, or keep pointing at, is saved in full once and plays without a connection afterwards. | built | mock, off-screen, screenshots |
| Settings-39 | 396 | control | Toggle: Data saver · No hover previews, videos wait for you to press play, and nothing is saved in the background. | built | mock, off-screen, screenshots |
| Settings-40 | 402 | part | Group: Store history · Your stores are kept on this phone only. The background check signs in with your saved Riot sign-in, like the Store widget, and fetches only your s | Android only | |
| Settings-41 | 403 | control | Toggle: Save stores in the background · A few minutes after each daily reset, SexyVal fetches your new store even when the app is closed, so Store › History has every day | Android only | |
| Settings-42 | 412 | part | Group: Live and history | missing | |
| Settings-43 | 413 | part | Row: Live poll rate · How often the menus and running matches are checked. Queue and agent select are checked every second. | missing | |
| Settings-44 | 416 | part | Row: History queue · What Career and other players’ match history open on. | missing | |
| Settings-45 | 425 | part | Row: Platform · Only changes a request header. PC is the verified value. | missing | |
| Settings-46 | 432 | part | Group: Appearance | missing | |
| Settings-47 | 433 | part | Row: App icon · Shown in the taskbar and tray. | missing | |
| Settings-48 | 436 | control | … icon | missing | |
| Settings-49 | 455 | part | Group: Riot connection | missing | |
| Settings-50 | 466 | part | Group: Mock mode · You are running against the built-in fake Riot server. Pick a scenario to drive it. | missing | |
| Settings-51 | 469 | control | Btn: Valorant closed / Client closed | missing | |
| Settings-52 | 497 | state | Note: This is an unofficial login flow. “Sign in with Riot” opens Riot’s own login page and SexyVal never sees your password; it reads the token from the redirect. Riot c | matches | side by side; says where cookies are kept now |
| Settings-53 | 500 | part | Group: Token source | built | side by side |
| Settings-54 | 501 | part | Row: Riot Client / Signed-in session / None · Preferred while the Riot Client runs (unless you pin an account below). / Start the Riot Client or sign in. | built | side by side; client and signed-in state seen |
| Settings-55 | 502 | control | Btn: Waiting for login… / Add a Riot account | built | side by side; web view opened by the script |
| Settings-56 | 515 | part | Row: Check for an account change · Switched accounts in the Riot Client? This asks the client who is signed in now and reloads your store and collection. SexyVal also che | matches | side by side |
| Settings-57 | 516 | control | Btn: Checking… / Check now | built | side by side, not clicked in a run yet |
| Settings-58 | 531 | heading | Signed-in accounts | built | mock, off-screen run of the app |
| Settings-59 | 552 | control | Btn: Show this account | built | not clicked in a run yet |
| Settings-60 | 557 | control | Btn: Retry now | built | not seen in a run yet |
| Settings-61 | 562 | control | Btn: Sign in again | built | not seen in a run yet |
| Settings-62 | 566 | control | Btn: Remove | built | clicked, cancelled |
| Settings-63 | 642 | part | Group: Price source · Prices come from your own store first, then the HenrikDev store offers list (needs a key; unofficial, third party, free at api.henrikdev.xyz), then  | missing | |
| Settings-64 | 650 | part | Row: HenrikDev API key · Saved, ending in … / Not set | missing | |
| Settings-65 | 651 | control | Save Remove | missing | |
| Settings-66 | 658 | control | Replace key / HDEV-… · HenrikDev API key | missing | |
| Settings-67 | 679 | part | Row: Store offers · … · … of … store skins priced · fetched … | missing | |
| Settings-68 | 726 | heading | Fields we do not parse yet | missing | |
| Settings-69 | 745 | control | … | missing | |
| Settings-70 | 758 | control | Btn: Copied / Copy | missing | |
| Settings-71 | 766 | heading | Log | missing | |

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
| Shop-18 | 277 | state | ErrorNote: … | built | not seen in a run yet |
| Shop-19 | 288 | heading | Your store needs the Riot Client | built | not seen in a run yet |
| Shop-20 | 304 | state | PendingNote: | missing | |

### screens/Spending

| ID | Line | What | Text | Status | Tested |
| --- | --- | --- | --- | --- | --- |
| Spending-1 | 37 | control | Found … purchase… / No purchases found Check them before adding. Ones already in your list are skipped. … Nothing that looks like a VP purchase (a date and a VP amount).  | missing | |
| Spending-2 | 41 | heading | Found … purchase… / No purchases found | missing | |
| Spending-3 | 44 | control | Close | missing | |
| Spending-4 | 63 | control | Btn: Cancel | missing | |
| Spending-5 | 64 | control | Btn: Add … | missing | |
| Spending-6 | 146 | state | ErrorNote: … | missing | |
| Spending-7 | 159 | part | Stat: Spent on VP | missing | |
| Spending-8 | 165 | part | Stat: VP bought | missing | |
| Spending-9 | 171 | part | Stat: Estimated spend from your collection | missing | |
| Spending-10 | 177 | part | Stat: Estimated account value | missing | |
| Spending-11 | 210 | control | Btn: Sign in on Riot’s page; SexyVal fetches the list as soon as you’re in | missing | |
| Spending-12 | 214 | control | Btn: … Refresh / Fetch from Riot | missing | |
| Spending-13 | 217 | control | Btn: Paste text | missing | |
| Spending-14 | 228 | control | Export CSV | missing | |
| Spending-15 | 245 | control | Clear all | missing | |
| Spending-16 | 286 | control | Not refunded / Refunded | missing | |
| Spending-17 | 289 | control | Delete | missing | |
| Spending-18 | 302 | control | (icon or computed) | missing | |
| Spending-19 | 304 | control | VP (e.g. 1000) | missing | |
| Spending-20 | 307 | control | Paid (optional) | missing | |
| Spending-21 | 308 | control | … | missing | |
| Spending-22 | 315 | control | Btn: Add | missing | |
| Spending-23 | 327 | control | Edit | missing | |
| Spending-24 | 330 | control | Save Use detected | missing | |
| Spending-25 | 342 | control | Btn: Use detected | missing | |
| Spending-26 | 371 | state | Note: Other currencies are converted with ECB reference rates (built-in rates: live ones couldn’t load) / from … . Amounts are exactly what Riot charged. VP comes from Ri | missing | |
| Spending-27 | 381 | control | Paste your purchase history For purchases Riot’s list doesn’t have (another account, a receipt email): copy them and paste here. Each purchase needs a date and a VP amoun | missing | |
| Spending-28 | 383 | heading | Paste your purchase history | missing | |
| Spending-29 | 387 | control | Segmented: | missing | |
| Spending-30 | 389 | control | Nov 14, 2026 1,000 VP $9.99 2026-10-02 5,350 VP ₹3,999 | missing | |
| Spending-31 | 392 | control | Btn: Read purchases | missing | |
| Spending-32 | 410 | control | PreviewSheet: | missing | |

### screens/StoreArchive

| ID | Line | What | Text | Status | Tested |
| --- | --- | --- | --- | --- | --- |
| StoreArchive-1 | 49 | heading | Featured bundle | missing | |
| StoreArchive-2 | 85 | control | SkinPreviewButton: … | missing | |
| StoreArchive-3 | 187 | control | Shop on … | missing | |
| StoreArchive-4 | 188 | control | … Account · daily total … VP … Night Market … | missing | |
| StoreArchive-5 | 196 | control | Close | missing | |
| StoreArchive-6 | 203 | heading | Night Market | missing | |
| StoreArchive-7 | 289 | control | Segmented: | missing | |
| StoreArchive-8 | 292 | control | Find a skin · Find a skin in past shops | missing | |
| StoreArchive-9 | 298 | control | … · … · last … | missing | |
| StoreArchive-10 | 326 | control | Previous month | missing | |
| StoreArchive-11 | 329 | control | Today | missing | |
| StoreArchive-12 | 332 | control | Next month | missing | |
| StoreArchive-13 | 342 | control | … | missing | |
| StoreArchive-14 | 350 | control | …… | missing | |
| StoreArchive-15 | 404 | control | DaySheet: | missing | |

### screens/SystemSettings

| ID | Line | What | Text | Status | Tested |
| --- | --- | --- | --- | --- | --- |
| SystemSettings-1 | 21 | control | … | missing | |
| SystemSettings-2 | 47 | control | Toggle: Stretched resolution | missing | |
| SystemSettings-3 | 50 | control | Chip: … | missing | |
| SystemSettings-4 | 54 | control | Chip: Custom | missing | |
| SystemSettings-5 | 58 | control | × Set | missing | |
| SystemSettings-6 | 67 | control | Width | missing | |
| SystemSettings-7 | 69 | control | Height | missing | |
| SystemSettings-8 | 79 | control | Select: | missing | |
| SystemSettings-9 | 82 | control | Toggle: Native while alt-tabbed | missing | |
| SystemSettings-10 | 91 | state | ErrorNote: … | missing | |
| SystemSettings-11 | 110 | control | Toggle: Game boost | missing | |
| SystemSettings-12 | 120 | control | Toggle: … · … | missing | |
| SystemSettings-13 | 134 | control | Btn: Apply | missing | |
| SystemSettings-14 | 137 | control | Btn: Restore my settings | missing | |


## `SexyValApi`

| Method | Status | Tested |
| --- | --- | --- |
| getState / onState | missing | account and store part only |
| onToast | built | mock, off-screen run of the app |
| onNav | missing |  |
| getShop / refreshShop / onShop | built | mock, off-screen run of the app |
| getSettings / setSettings | missing | the keys in use only |
| getDebug | missing |  |
| isMock / mockSetPhase | missing | the mock is chosen with AV_MOCK |
| rpc | missing | see the requests below |
| on | missing | see the events below |

## Requests (RPC)

| ID | Source | Status | Tested |
| --- | --- | --- | --- |
| rpc accounts:add | core/app.ts:736 | built | end-to-end test; web view in the app against the mock page |
| rpc accounts:list | core/app.ts:707 | built | mock, off-screen run of the app |
| rpc accounts:overview | core/app.ts:708 | missing |  |
| rpc accounts:recheck | core/app.ts:724 | built | end-to-end test |
| rpc accounts:remove | core/app.ts:750 | built | end-to-end test; button not clicked in a run yet |
| rpc accounts:retry | core/app.ts:975 | built | end-to-end test |
| rpc accounts:signInAgain | core/app.ts:759 | built | end-to-end test; button not clicked in a run yet |
| rpc accounts:switch | core/app.ts:746 | built | unit test |
| rpc accounts:use | core/app.ts:711 | built | unit test |
| rpc app:whatsNew | core/app.ts:951 | missing |  |
| rpc boost:preset | main/main.ts:563 | missing |  |
| rpc boost:restorePreset | main/main.ts:564 | missing |  |
| rpc boost:status | main/main.ts:562 | missing |  |
| rpc browse:get | core/app.ts:621 | missing |  |
| rpc cache:info | renderer only | Android only |  |
| rpc cache:peek | renderer only | Android only |  |
| rpc cache:refresh | renderer only | Android only |  |
| rpc cache:sync | renderer only | Android only |  |
| rpc catalog:get | core/app.ts:619 | built | built from valorant-api.com; every field equal to SexyVal’s own answer on the same day’s data |
| rpc catalog:refresh | core/app.ts:620 | missing |  |
| rpc clipboard:write | core/app.ts:989 | missing |  |
| rpc debug:get | core/app.ts:1017 | missing |  |
| rpc encounters:get | core/app.ts:911 | missing |  |
| rpc encounters:recent | core/app.ts:915 | missing |  |
| rpc health:get | core/app.ts:965 | missing |  |
| rpc health:reconnect | core/app.ts:967 | missing |  |
| rpc hub:acts | core/app.ts:896 | missing |  |
| rpc hub:cancelRequest | core/app.ts:892 | missing |  |
| rpc hub:deleteLineup | core/app.ts:899 | missing |  |
| rpc hub:friendRequest | core/app.ts:891 | missing |  |
| rpc hub:friends | core/app.ts:890 | missing |  |
| rpc hub:leaderboard | core/app.ts:893 | missing |  |
| rpc hub:lineups | core/app.ts:897 | missing |  |
| rpc hub:pickImage | core/app.ts:984 | missing |  |
| rpc hub:saveLineup | core/app.ts:898 | missing |  |
| rpc hub:watch | core/app.ts:895 | missing |  |
| rpc hub:watchList | core/app.ts:894 | missing |  |
| rpc launch:info | renderer only | Android only |  |
| rpc lifetime:get | core/app.ts:889 | missing |  |
| rpc lineups:library | core/app.ts:900 | missing |  |
| rpc loadout:apply | core/app.ts:783 | missing |  |
| rpc loadout:deletePreset | core/app.ts:786 | missing |  |
| rpc loadout:get | core/app.ts:782 | missing |  |
| rpc loadout:presets | core/app.ts:784 | missing |  |
| rpc loadout:savePreset | core/app.ts:785 | missing |  |
| rpc mastery:agent | core/app.ts:687 | missing |  |
| rpc mastery:get | core/app.ts:675 | missing |  |
| rpc mastery:refresh | core/app.ts:681 | missing |  |
| rpc mmr:chip | core/app.ts:885 | missing |  |
| rpc mmr:get | core/app.ts:882 | missing |  |
| rpc mmr:team | core/app.ts:886 | missing |  |
| rpc mock:is | main/main.ts:638 | built | mock, off-screen run of the app |
| rpc mock:phase | main/main.ts:639 | missing |  |
| rpc network:status | core/app.ts:638 | missing |  |
| rpc network:syncNow | core/app.ts:652 | missing |  |
| rpc network:test | core/app.ts:648 | missing |  |
| rpc notify:openSettings | renderer only | Android only |  |
| rpc notify:permission | renderer only | Android only |  |
| rpc notify:request | renderer only | Android only |  |
| rpc offers:refresh | core/app.ts:627 | missing |  |
| rpc offers:status | core/app.ts:626 | missing |  |
| rpc open:tracker | core/app.ts:628 | missing |  |
| rpc open:url | core/app.ts:978 | missing |  |
| rpc overlay:displayMode | main/main.ts:524 | missing |  |
| rpc overlay:displays | main/main.ts:525 | missing |  |
| rpc owned:get | core/app.ts:622 | built | mock, off-screen run of the app |
| rpc owned:refresh | core/app.ts:623 | built | mock, off-screen run of the app |
| rpc party:action | core/app.ts:773 | missing |  |
| rpc party:configs | core/app.ts:781 | missing |  |
| rpc party:get | core/app.ts:772 | missing |  |
| rpc perf:form | core/app.ts:888 | missing |  |
| rpc perf:match | core/app.ts:887 | missing |  |
| rpc perf:status | main/main.ts:557 | missing |  |
| rpc prices:get | core/app.ts:625 | built | recorded answers of the original; no HenrikDev offers |
| rpc profile:get | core/app.ts:808 | missing |  |
| rpc profile:header | core/app.ts:787 | missing |  |
| rpc profile:known | core/app.ts:852 | missing |  |
| rpc profile:match | core/app.ts:871 | missing |  |
| rpc profile:more | core/app.ts:857 | missing |  |
| rpc profile:peaks | core/app.ts:873 | missing |  |
| rpc profile:viewing | core/app.ts:793 | missing |  |
| rpc progress:activate | core/app.ts:771 | missing |  |
| rpc progress:future | core/app.ts:770 | missing |  |
| rpc progress:get | core/app.ts:769 | missing |  |
| rpc replays:get | core/app.ts:977 | missing |  |
| rpc replays:list | core/app.ts:976 | missing |  |
| rpc replays:reveal | main/main.ts:527 | missing |  |
| rpc settings:get | core/app.ts:1011 | built | the keys in use only |
| rpc settings:set | core/app.ts:1013 | built | the keys in use only |
| rpc share:image | renderer only | Android only |  |
| rpc shop:get | core/app.ts:1007 | built | mock, off-screen run of the app |
| rpc shop:refresh | core/app.ts:1009 | built | mock, off-screen run of the app |
| rpc spending:add | core/app.ts:902 | missing |  |
| rpc spending:battlePasses | core/app.ts:906 | missing |  |
| rpc spending:clear | core/app.ts:905 | missing |  |
| rpc spending:commit | core/app.ts:908 | missing |  |
| rpc spending:csv | core/app.ts:946 | missing |  |
| rpc spending:fetchRiot | core/app.ts:910 | missing |  |
| rpc spending:get | core/app.ts:901 | missing |  |
| rpc spending:openRiot | core/app.ts:909 | missing |  |
| rpc spending:preview | core/app.ts:907 | missing |  |
| rpc spending:refunded | core/app.ts:904 | missing |  |
| rpc spending:remove | core/app.ts:903 | missing |  |
| rpc state:get | core/app.ts:1006 | missing | the account and store part only |
| rpc store:bundles | core/app.ts:633 | missing |  |
| rpc store:history | core/app.ts:634 | missing |  |
| rpc stretch:monitors | main/main.ts:561 | missing |  |
| rpc stretch:status | main/main.ts:556 | missing |  |
| rpc ui:report | core/app.ts:988 | missing |  |
| rpc update:check | main/main.ts:533 | missing |  |
| rpc update:install | main/main.ts:534 | missing |  |
| rpc update:openReleases | main/main.ts:535 | missing |  |
| rpc update:status | main/main.ts:532 | missing |  |
| rpc val:addDevice | core/app.ts:665 | built | mock, off-screen run of the app, fake /val |
| rpc val:cancelDevice | core/app.ts:669 | built | end-to-end test |
| rpc val:clearDevices | core/app.ts:670 | built | end-to-end test |
| rpc val:connect | core/app.ts:659 | built | mock, off-screen run of the app, fake /val |
| rpc val:disconnect | core/app.ts:663 | built | mock, off-screen run of the app, fake /val |
| rpc val:status | core/app.ts:658 | built | mock, off-screen run of the app, fake /val |
| rpc val:syncNow | core/app.ts:664 | built | end-to-end test |
| rpc vault:export | core/app.ts:926 | missing |  |
| rpc vault:import | core/app.ts:932 | missing |  |
| rpc vault:openFolder | main/main.ts:526 | missing |  |
| rpc vault:reminderSeen | core/app.ts:925 | missing |  |
| rpc vault:reminders | core/app.ts:924 | missing |  |
| rpc vault:restore | core/app.ts:940 | missing |  |
| rpc vault:snapshot | core/app.ts:923 | missing |  |
| rpc vault:status | core/app.ts:922 | missing |  |
| rpc warehouse:export | core/app.ts:699 | missing |  |
| rpc warehouse:get | core/app.ts:693 | missing |  |
| rpc warp:install | main/main.ts:650 | missing |  |
| rpc warp:set | main/main.ts:649 | missing |  |
| rpc warp:status | main/main.ts:648 | missing |  |
| rpc wishlist:get | core/app.ts:635 | missing |  |
| rpc wishlist:info | core/app.ts:636 | missing |  |
| rpc wishlist:toggle | core/app.ts:706 | missing |  |

## Events

| ID | Says | Status | Tested |
| --- | --- | --- | --- |
| event accounts | account list changed | built | mock, off-screen run of the app |
| event alert | sign-in needed dialog | missing |  |
| event catalog | catalog arrived or changed | built | new version, three days old, or an unknown skin in the store |
| event health | connection health | missing |  |
| event mastery | mastery numbers | missing |  |
| event owned | owned items | built | mock, off-screen run of the app |
| event prices | price map | built | mock, off-screen run of the app |
| event quiet | lightweight mode on or off | missing |  |
| event resume | go back to where you were after an update | missing |  |
| event spending | purchases | missing |  |
| event update | update state | missing |  |
| event val | web store state | built | mock, off-screen run of the app |
| event warp | WARP state | missing |  |
| event wishlist | watch list | missing |  |
| event cache:expired | saved copy too old | missing |  |
| event mmr-team | team MMR part | missing |  |
| event profile-late | late Career part | missing |  |
| event profile-page | Career page | missing |  |
| event profile-part | Career part | missing |  |
| event store-archive | a store or bundle was saved | missing |  |
| event vault-tip | backup reminder | missing |  |

## Settings

| ID | Status | Tested |
| --- | --- | --- |
| setting settingsVersion | missing |  |
| setting launchAtStartup | missing |  |
| setting closeToTray | built | mock, off-screen, three round trips |
| setting pollMs | missing |  |
| setting historyQueue | missing |  |
| setting notifications | missing |  |
| setting backgroundStore | Android only |  |
| setting liveWatch | Android only |  |
| setting dataSaver | built | switch in Settings |
| setting cacheVideos | built | switch in Settings |
| setting videoCacheMaxMb | missing |  |
| setting cacheLimitMb | built | menu in Settings |
| setting hoverPreviews | built | switch in Settings |
| setting soundOn | built | not listened to |
| setting appIcon | missing |  |
| setting platformType | missing |  |
| setting window | missing |  |
| setting overlayEnabled | missing |  |
| setting overlayPosition | built | overlay sample |
| setting overlayScale | built | overlay sample |
| setting overlayDisplay | missing |  |
| setting overlayMatchFound | missing |  |
| setting overlayRanks | missing |  |
| setting overlayTab | missing |  |
| setting henrikKey | missing |  |
| setting liveDensity | missing |  |
| setting mmrView | missing |  |
| setting autoUpdate | missing |  |
| setting accountMode | built | mock, off-screen run of the app |
| setting stretchEnabled | missing |  |
| setting stretchRes | missing |  |
| setting stretchDevice | missing |  |
| setting stretchNativeOnAltTab | missing |  |
| setting boostEnabled | missing |  |
| setting boostTweaks | missing |  |
| setting netMode | missing |  |
| setting proxyUrl | missing |  |
| setting perfMode | missing |  |
| setting valWebSync | built | mock, off-screen run of the app, fake /val |

## Saved files

| ID | Status | Note |
| --- | --- | --- |
| file settings.json | built | own format; importing SexyVal’s data is phase 4 |
| file accounts.json + .bak | built | own format; importing SexyVal’s data is phase 4 |
| file sign-in/<id>.jar (was: Electron partitions) | built | own format; importing SexyVal’s data is phase 4 |
| file val-web.json | built | own format; importing SexyVal’s data is phase 4 |
| file connection-cache.json | built | own format; importing SexyVal’s data is phase 4 |
| file prices.json | built | own format; importing SexyVal’s data is phase 4 |
| file catalog/catalog.json | built | written and read |
| file assets/img | built | own format; importing SexyVal’s data is phase 4 |
| file browse.json | missing |  |
| file bundles.json | missing |  |
| file shop-history.json | missing |  |
| file store-cache.json | built | shown at once on the next start and offline |
| file wishlist.json | missing |  |
| file spending.json | missing |  |
| file offers.json | missing |  |
| file content-names.json | missing |  |
| file first-seen.json | missing |  |
| file rank-cache.json | missing |  |
| file encounters-v1.json | missing |  |
| file last5-index.json | missing |  |
| file last5-summaries-v1.json | missing |  |
| file last-account.json | built | shown while nobody is signed in |
| file last-version.txt | missing |  |
| file resume.json | missing |  |
| file calibration.json | missing |  |
| file snapshots.json | missing |  |
| file observations.json | missing |  |
| file friend-watch.json | missing |  |
| file lineups.json | missing |  |
| file loadout-presets.json | missing |  |
| file matches/, views/, mmr-updates/, mastery/, warehouse/, videos/ and cache-index.json | missing | videos/, cache-index.json and views/Collection (what you own) work; the rest comes with its screens |
| file <match>.vrf.json | missing |  |
| file vault-state.json and the Vault folder | missing |  |
| file stretch-state.txt | missing |  |
| file boost-journal.json | missing |  |
| file elevated-commands.txt, elevated-result.txt | missing |  |

## Background jobs

| Job | Source | Status | Tested |
| --- | --- | --- | --- |
| Connection check every 5 s | core/loop.ts, main/riot/events.ts | built | polls; the Riot Client’s own events are not used yet |
| Live loop (menus, queue, agent select, match) | core/loop.ts | missing |  |
| Riot Client WebSocket events | main/riot/events.ts | missing |  |
| Silent sign-in about every 50 min, three-strikes rule | main/auth/accounts.ts:174 | built | unit and end-to-end tests with a fake clock |
| Store refresh at the daily reset, retry after 60 s | core/services/shop.ts:332-412 | built | simpler schedule than the original |
| Stores of the other saved accounts | core/services/storeSync.ts:111 | missing |  |
| Watch list check on every store | core/services/storeSync.ts | missing |  |
| Web store: key at open, daily, retry, phone poll | core/services/valWebSync.ts:144-298 | built | end-to-end test with a fake clock |
| Match archive after a match (+90 s) and every 15 min | core/app.ts:428-486 | missing |  |
| Mastery after a match (+120 s) | core/app.ts:488 | missing |  |
| Friend watch | core/app.ts:464 | missing |  |
| Backups (Data vault) | core/services/vault.ts:220 | missing |  |
| Price list scrape per game version, offers | core/services/priceScrape.ts, offers.ts | missing |  |
| Disk cache scan and limit, saved clips | main/services/diskCache.ts, main/videoStore.ts | built | original tests ported; mock runs: shared download, restart, offline, 64 MB limit, clear |
| Catalog check | core/services/catalog.ts | built | original rules; differences in DECISIONS.md |
| Update check, download, install at a safe moment | main/update.ts:71-111 | missing |  |
| Lightweight mode while Valorant runs | main/services/perf.ts:21 | missing |  |
| Stretch watcher and restore | main/services/stretch.ts | missing |  |
| Boost journal and restore | main/services/system.ts | missing |  |
| Match-found and agent-select overlay | main/overlay.ts | missing | the panel itself is built and tested; nothing triggers it yet |
| Ranks overlay, Tab hold | main/rosterOverlay.ts, main/tabHold.ts | missing |  |
| Request limiter (4 at a time, 429 back-off) | core/riot | missing |  |
| Single instance, launch hidden at login, closeToTray | main/main.ts:239-300 | missing | single instance and close to tray work (21 MB, mock); launch hidden at login does not exist yet |
| Quit waits for saves, at most 8 s | main/main.ts:776 | missing |  |

## Notifications

| Notification | Source | Status |
| --- | --- | --- |
| Wishlist skin in …’s store | core/app.ts:340 | missing |
| New bundle in the store | core/app.ts:337 | missing |
| Friend … (came online) | core/app.ts:468 | missing |
| Sign-in needed / account notices | core/app.ts:307 | missing |
| Update ready | main/update.ts | missing |

## Tray

| Item | Status |
| --- | --- |
| Icon click: show or hide | missing |
| Show SexyVal | missing |
| Agent select overlay (tick) | missing |
| Quit | missing |

## Keyboard

| Keys | Source | Status | Tested |
| --- | --- | --- | --- |
| Ctrl+1 … Ctrl+0: sidebar in order | App.tsx:398 | built | pressed: 1 and 3 |
| Ctrl+K: jump to anything | App.tsx:204 | missing |  |
| Alt+Left: back | App.tsx:394 | missing |  |
| Esc: closes the skin sheet, menus, dialogs | several | built | sheet and menus pressed; dialogs not yet |
| Command palette: up, down, Enter | CommandPalette.tsx:83 | missing |  |
| Video: Space or K, left, right, M | VideoPlayer.tsx | built | Space pressed |
| PIN boxes: digits, Backspace | PhoenixSettings.tsx:420 | built | arrow keys between boxes not needed: one field |
| Replays: Space, left, right, Esc | Replays.tsx:253 | missing |  |
| Enter or Space on a player name | PlayerName.tsx:38 | missing |  |
| Store calendar: arrows, Enter | StoreArchive.tsx:274 | missing |  |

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
