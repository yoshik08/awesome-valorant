# What’s new

Each version’s part is shown once inside the app after an update. Short and plain: what changed for you.

## 4.1.0

### Clips
- **Your best plays save themselves:** 3Ks, 4Ks, aces and clutches, and whatever else you tick. Each clip is one round and one life. After the match each clip is checked against Riot's match details and named.
- **F8 saves the last 30 seconds.** You can pick another key and another length.
- Your graphics card's video chip does the recording. Only the last seconds are kept in memory, and the disk is used only around your kills.
- Watch, rename, trim without losing quality, and copy a clip straight into Discord.
- Only Valorant's window and sound are recorded, only during a match, and nothing leaves your PC. To find your kills the app looks at the kill list in its own recording.
- It is off until you turn it on, under Clips.

### Lighter in the background
- **Less memory while you play:** the overlays stay loaded only while they draw, and what the app doesn’t need while you are in another program goes back to Windows.
- Holding Tab again shows the ranks at once, without drawing them again.

## 4.0.0

**SexyVal has been rebuilt from zero in Rust.** Same app, same screens, your data is all here. But the old one was a web browser dressed up as an app, and this one is a real Windows program.

### What Rust did to it
- **94 MB of memory instead of 360** with your store open. While a skin video plays, 204 instead of 534.
- **In the tray: about 40 MB**, and close to no processor time. Your game keeps the rest.
- **Your store is up in 0.45 seconds.** It used to take 1.3.
- **A 13 MB download instead of 108.** One program instead of four or five running at once.
- **Smooth at 180 Hz.** In all long lists together the slowest frame took 14 ms. The old one had some of 73.
- No browser engine, no garbage collector, no fans spinning up for a list of guns.

### Live and overlays
- **The enemy team’s overlay says far more**: ranks in their colours, the last five results, K/D, who queued together, whom you met before, and the team’s average rank.
- **Force close**: one button in Settings and in the tray menu takes every overlay off the screen at once.
- Try both overlays with a made-up match in Settings, without queueing.

### MMR
- **The estimate no longer lags behind when you climb or fall.** Each match now counts against the rank it was played at, and newer ones count more.
- **A likely range** instead of one bold number.
- **What climbing takes**: the win rate that holds your rank, RR for an average game, and your chance of the next rank within ten games.

### Lineups
- **All 2,700 at once.** Every agent, every map, or both, with a search over all of them.
- Lineups without a picture show the map with the spot on it.
- One click opens the same agent and map on two other large sites.

### Store and collection
- **Every skin’s picture is saved ahead of time**, so nothing pops in while you scroll.
- A fresh price list, read again for each new version of the game.
- Collection, store and career open from your PC first, also offline.

### Everywhere
- **The keyboard reaches everything**: Tab moves on, Enter presses, Ctrl+K jumps anywhere.
- Broken files, bad connections and a Riot that answers nonsense were tried on purpose. It keeps what it has and carries on.
- A PC whose clock was wrong no longer keeps an old store.

### Please read
- **Riot accounts you added in Settings need to sign in once more.** The old app’s sign-ins were locked away in its browser. Whoever only uses the Riot Client notices nothing.
- **Stretch and Boost are off, and your PC is back to normal.** Switch them on again in Settings if you want them.
- Your old data stays where it was. If something is wrong, SexyVal 3.0.1 can be installed again and finds everything.
- SexyVal for Android stays as it is.
