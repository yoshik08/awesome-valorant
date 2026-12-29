# Decisions

Newest first. Each one says why, so it isn't argued again next session.

## 2026-12-29

- **The Rust app is called Awesome Valorant** (owner's words, 2026-12-29). Window title, wordmark, executable, app ID, tray and data folder use it. SexyVal stays the name of the Electron app and of the Android app. File names and JSON shapes inside the data folder stay SexyVal's, so history and Android backups still work.
  - Package `awesome-valorant`, app ID `com.awesomevalorant.app`, data folder `%APPDATA%\Awesome Valorant`.
  - Open, for phase 5: whether the update from SexyVal 3.0.1 renames the installed app, and how that is said to users.
- **Rust 1.101.0, pinned in `rust-toolchain.toml` for this project only.** GPUI 0.3.0 uses `DropGuard`, still unstable in the PC's 1.99.1. The default toolchain is unchanged.
- **GPUI Kit 1.2.0 on GPUI 0.3.0**, exact versions from crates.io.
- **Display type is cut into static fonts** (`tools/make-fonts.py`). GPUI has no font width axis and no letter-spacing; SexyVal's titles are Archivo at 112 % and 122 % width with tight tracking. Families are renamed ("SV …") because they are modified OFL fonts.
- **Silent re-login is plain HTTP first**, with the rule the /val Worker and Android already share (`classifyAuthorize`). A web view opens only for Riot's own page, when the user asks.
- **The baseline is built from a clone at tag `v3.0.1`** in `.ref/` (git-ignored). The owner's checkout is one commit further and has untracked files; it is only read.
