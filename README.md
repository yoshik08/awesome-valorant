<p align="center"><img src="docs/readme/store.png" width="100%" alt="The daily store in Awesome Valorant: four skins with their prices, and the sidebar with every screen"></p>

# Awesome Valorant

**A free companion for Valorant on Windows, written in Rust.** Your store with the game closed, every skin as a video, a live view of your match with ranks and overlays, and your whole career. It is a 13 MB download and needs about 95 MB of memory.

**[Download for Windows](https://github.com/yoshik08/awesome-valorant/releases/latest)** · [What's new](CHANGELOG.md) · [Numbers](BASELINE.md)

Windows 10 or 11, 64-bit. The installer is for your user only and needs no administrator. It isn't code-signed, so Windows may warn: **More info**, then **Run anyway**. After that the app keeps itself up to date.

## What it does

- **Store:** daily store, bundles and Night Market without opening Valorant, a watchlist, and the history of every store it has seen.
- **Collection:** every skin with its price, levels and variants as videos. What you own, what it cost, and your loadout with presets.
- **Live match:** both teams with rank, peak, form, K/D and who queued together. Overlays show the map, your starting side and everyone's ranks. Set Valorant to Windowed Fullscreen for them.
- **Career:** matches, rounds, agents and acts for you and the players you meet, an estimated MMR with what climbing takes, and a replay of any match on the minimap.
- **Clips:** your 3Ks, 4Ks, aces and clutches saved by themselves, and F8 for the last 30 seconds. Recorded by your graphics card, kept on your PC.
- **Lineups:** about 2,700 from Blitz.gg, for every agent and map, with a search.
- **And:** missions and passes, agent mastery, party and friends, spending, backups.

<p align="center"><img src="docs/readme/live.png" width="100%" alt="A live match: both teams with agents, ranks, SV Score and the last five results"></p>

<p align="center"><img src="docs/readme/lineups.png" width="100%" alt="Lineups for all agents on Ascent, with the map and where each lands"></p>

*The pictures show a made-up account.*

## What it never does

- **It doesn't touch the game.** No injection, no memory reading, no automation, nothing near Vanguard. The overlays are ordinary windows that let every click through.
- **It records only when you switch Clips on**, only Valorant's window and sound, and only during a match. To find your kills it looks at the kill list in its own recording. Clips stay on your PC.
- **It never sees your password.** You sign in on Riot's own page, or it uses the Riot Client on your PC. Tokens stay in memory; sign-in cookies are encrypted for your Windows user.
- **It changes nothing on its own.** Party, loadout, Stretch and Boost act only when you press them.

It uses the same unofficial addresses as the Riot Client, so Riot can change them at any time. Use it at your own risk.

## SexyVal

This is also the Windows app behind [SexyVal](https://github.com/yoshik08/sexyval) 4: the same code with another name. Coming from SexyVal, your settings, history, watchlist, spending, presets and matches come along on the first start.

## Build it

Rust is pinned in `rust-toolchain.toml`; the installer needs NSIS.

```
cargo test --workspace        # everything runs against a pretend Riot and a pretend Windows
node tools/dist.mjs           # Awesome Valorant's installer, into scratch/dist
node tools/dist.mjs sexyval   # SexyVal 4's
```

[STATUS.md](STATUS.md) says what was tested and how, [DECISIONS.md](DECISIONS.md) why things are the way they are, and [THIRD_PARTY.md](THIRD_PARTY.md) what it is made with.

Not made or endorsed by Riot Games. Valorant and its pictures belong to Riot Games.
