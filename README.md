<p align="center">
  <img src="https://getmoth.app/moth-mark-lit.svg" alt="Moth logo" width="96">
</p>

<h1 align="center">Moth</h1>

<p align="center">
  Free game backlog and playtime tracker.<br>
  Play wherever you want. Moth keeps count.<br>
  Moth times your games in the background, brings in your past hours from Steam, GOG and Epic, and tells you when you'll finish the games you want to play next.<br>
  For Windows, Linux, Steam Deck and Android (no macOS or iPhone), in 27 languages.<br>
  There's no account, and paid themes only change the look.<br>
  <b>The beta is out: <a href="https://getmoth.app/download">download Moth</a>.</b>
</p>

<p align="center">
  <a href="https://getmoth.app">Website</a> ·
  <a href="https://getmoth.app/download">Download</a> ·
  <a href="https://discord.gg/VsFQhtpmTs">Discord</a> ·
  <a href="https://getmoth.app/#faq">FAQ</a>
</p>

<p align="center">
  <img src="https://getmoth.app/media/video/plan.webp" alt="Moth's main screen: the game being played with its timer and progress, a finish-by date, and the hours played this week" width="900">
</p>

## What it does

**Times your play by itself**
- Moth runs in the system tray. It notices when a game starts and times it until you quit. No stopwatch, no spreadsheet, no typing in hours.
- It finds the games installed through Steam, GOG Galaxy, Epic, the Xbox app, the itch.io app, Heroic and Lutris by itself.
- Anything else you add once, by picking its program or, for an emulated game, its ROM folder: games from Battle.net, EA or Ubisoft, DRM-free games, or your emulator ROMs.
- Once a game is added, Moth times it however you start it, including Windows games running through Proton or Wine on Linux.
- It checks which programs are running, the way Task Manager does, and never changes your games.
- With emulators it records the game, not the emulator, because it sees which ROM file the emulator opened.
- **Idle time.** After 45 minutes without keyboard or mouse input, Moth ends the session at your last input, so the time you were away isn't counted. When you're back, it starts timing again. You can set it to 15, 30, 45 or 60 minutes.
- **Controllers.** Whether controller input counts as activity depends on your system. If you play only with a controller and sessions end while you're still playing, set the idle time to 60 minutes.
- **Your past hours.** Moth brings in the play time Steam, GOG and Epic recorded for you, plus local play time from Steam shortcuts, Lutris, Heroic, RetroArch, Dolphin and PCSX2, so your totals include the years before Moth. Xbox adds play time only when the service returns it.
- **Missed hours.** Played somewhere Moth wasn't running? When a store shows more hours than Moth timed, Moth suggests days for them, when it wasn't running or saw no play. You confirm, change or skip them, and no hour is counted twice.
- **Add play by hand.** Log console or cloud play that no store reports, with its date and length. Settings also has experimental, unofficial PlayStation and Switch connectors that read your play time; they're off by default.

**Tells you when you'll finish**
- **Queue.** Your queue is the line of games you want to play next. Put them in order and set how many hours a week you play, and Moth gives each game a date you'll finish it. Finish one and the next moves up, and the dates update as you play.
- **Game lengths.** Moth takes each game's length from [HowLongToBeat](https://howlongtobeat.com) and [IGDB.com](https://www.igdb.com) and subtracts what you've already played. It uses the main story by default; on a game's card you can switch that game to Main + extras or Completionist. If neither has a time for your pick, Moth uses the next shorter one. If a game isn't listed, type its length on its card.
- **Games at once.** By default Moth plans two games side by side, sharing your hours evenly; you can set one to four on Plan. Finished, Dropped and Set aside games leave the queue, and Endless games get no finish date.
- If after four weeks you're playing much more or less than your hours a week, Plan offers to update the number. It never changes it by itself.
- **Finish by.** Have a sequel coming or a free week ahead? Pick a date on a game's card, and Moth tells you how many hours a week you need and whether you're keeping up.
- **Suggestions.** Not sure what to play? Tell Moth how long you can play, from 30 minutes to 3+ hours, and it suggests three games that fit, from your queue and the games you're playing, such as one you can finish today or one you haven't touched in a while.

<table>
<tr>
<td width="34%"><img src="https://getmoth.app/media/video/phone.webp" alt="Moth on Android: the game being played and the queue, each game with its finish date" width="260"></td>
<td><b>On your phone</b><br><br>The Android app times your phone games in the background. It uses Android's Usage access permission to see which app is open, and you pick which apps are games. It works on its own or paired with your PC and Steam Deck, so your phone play joins the rest of your history.</td>
</tr>
</table>

**Library, wishlist, deals and stats**
- **One library.** Your Steam, GOG, Epic, itch.io and Xbox games in one place, plus DRM-free and emulated games you add yourself. Mark each one Playing, Finished, Never played, Set aside (paused for now), Dropped (not coming back) or Endless (no ending, like multiplayer). Start any game from Moth, and make your own lists, like "co-op with friends".
- **Wishlist.** Your Steam, GOG and Epic wishlists in one place: see when each game and DLC comes out, and get an alert on release day.
- **Deals.** Deals lists your released wishlist games you don't own and DLC for games you own, biggest discount first, with the cheapest store and the lowest price ever. It works with no key, using CheapShark; your own free IsThereAnyDeal key adds full price history and your local stores.
- **Stats.** See how much you really play, when you play and which games take your time, month by month and against last year.
- **Monthly recap.** When a month ends, Moth plays back your hours and top games, and each finished year gets its own recap. The last slide is a picture to save or share.

<p align="center">
  <img src="https://getmoth.app/media/img/app/library.webp" alt="Moth's Library: counts of games by status, filters, and a grid of game covers with the hours left on each" width="440">
  <img src="https://getmoth.app/media/img/app/stats.webp" alt="Moth's Stats: hours played this month compared with the same month last year, and play day by day" width="440">
</p>

## Your data

- **Your library stays on your devices.** No Moth server stores your games or your play.
- **Syncing your devices.** Pair your PC, Steam Deck and phone once, with a QR code or a short code. After that, whenever they're on the same Wi-Fi with Moth running, they swap whatever changed, so play recorded away from home syncs when you're back. On a phone, Moth has to be open on screen to sync. A PC and Deck that never share a network can sync through the cloud instead (below).
- **Syncing through the cloud.** On PC and Steam Deck you can also sync through a folder you already sync, such as Dropbox, OneDrive, Google Drive or Syncthing. Moth encrypts what it puts there, so the cloud service can't read it. Phones can't sync this way.
- **Error reports.** When something breaks, you can send a report from the app to Moth's report server (reports.getmoth.app). Before anything is sent, you see what it holds, with no game titles, file paths, names, email addresses, keys or tokens. Automatic reports are off unless you turn them on.
- **Game length lookups.** When you haven't added your own IGDB key, Moth sends game titles through Moth's relay (`reports.getmoth.app`) to [IGDB.com](https://www.igdb.com) to fetch game lengths. It keeps no list of your games.
- **Export and import.** Export everything to a Moth backup file, bring your play history with you from a CSV file or another app's export, or delete everything from a device in one go.
- **No ads and no tracking.** Moth adds one to an anonymous daily user count, which you can turn off in Settings.

## Connecting your stores

Steam, GOG, Epic, itch.io and Xbox connect in Settings, Stores; PlayStation, Switch and the EA app are experimental connectors you turn on there. Steam connects with your own free Steam Web API key; Moth never signs in to your Steam account. Moth only reads: it never buys, changes or posts anything. Some connections are unofficial and could, at worst, get an account banned. How to connect each one, and what each needs, is in the [guide](https://getmoth.app/guide#stores).

## Data sources

What Moth reads from each service. The same list is at [getmoth.app/data-sources](https://getmoth.app/data-sources).

| Source | How | What Moth takes |
|---|---|---|
| [Steam](https://store.steampowered.com) | Your own key | Library, play time, wishlist, covers and release dates. Connect with a free key. Your profile's game details must be public. Covers and release dates need no key. |
| [GOG](https://www.gog.com) | Unofficial, experimental | Library, play time and wishlist. |
| [Epic Games Store](https://store.epicgames.com) | Unofficial, experimental | Library, play time and wishlist. |
| [Xbox](https://www.xbox.com) | Experimental | Library and achievements, plus play time when the service returns it. Connects through Microsoft sign-in or [OpenXBL](https://xbl.io), a third-party service with its own terms. |
| [PlayStation](https://www.playstation.com) | Experimental | Library and play time. |
| [Nintendo](https://www.nintendo.com) | Experimental | Play time. |
| [EA app](https://www.ea.com/ea-app) | Experimental | Play time. |
| [itch.io](https://itch.io) | Your own key | Library. itch.io shares no play time, so these games start at zero hours and Moth times them from then on. |
| [HowLongToBeat](https://howlongtobeat.com) | On by default | Game lengths from HowLongToBeat.com, which Moth uses for finish dates. For GOG games Moth reads the HowLongToBeat times on GOG's store page. |
| [PCGamingWiki](https://www.pcgamingwiki.com) | On by default | Finds the right HowLongToBeat page for a Steam game. |
| [IGDB](https://www.igdb.com) | On by default | Game lengths and info from IGDB.com, through Moth's relay (or your own free Twitch developer key if you add one). |
| [SteamGridDB](https://www.steamgriddb.com) | Your own key | Covers for games that are missing one, and more covers to pick from when you change one. |
| [IsThereAnyDeal](https://isthereanydeal.com) | Your own key | Prices for your wishlist games and DLC, shown in Deals, from IsThereAnyDeal.com. Moth is not affiliated with IsThereAnyDeal. |
| [CheapShark](https://www.cheapshark.com) | On by default | Prices for your wishlist games and DLC, in US dollars, with no key. Moth sends it their ids and titles. |
| [ExchangeRate-API](https://www.exchangerate-api.com) | On by default | Exchange rates from open.er-api.com, to show CheapShark's prices in your currency. |

- **Your own key.** You create a key on that service's site and paste it into Moth. Moth reads nothing that needs the key until you add it.
- **Unofficial.** Moth reads your own account using your sign-in. The company doesn't provide or approve this. It can stop working at any time, and the company could block the app or, at worst, ban your account. Don't connect it if you'd rather not take that chance.
- **Experimental.** Unofficial, newer and less tested. GOG and Epic carry this tag. PlayStation, Switch, the EA app and Microsoft sign-in for Xbox stay hidden until you turn on Show experimental connectors in Settings, Stores.
- **On by default.** HowLongToBeat, PCGamingWiki, GOG's store, IGDB (via Moth's relay), Steam and CheapShark see the games Moth looks up.

Steam and the Steam logo are trademarks and/or registered trademarks of Valve Corporation.

Moth is an independent app. It is not made by, connected to, or endorsed by Valve, Steam, GOG, Epic Games, Microsoft, Xbox, Sony Interactive Entertainment, PlayStation, Nintendo, Electronic Arts, EA, IsThereAnyDeal, CheapShark, ExchangeRate-API, HowLongToBeat, PCGamingWiki, IGDB, Twitch or SteamGridDB. All product names, logos and brands belong to their respective owners and are used only to say which service a game came from.

## Getting Moth

The beta is out. Download it from [getmoth.app/download](https://getmoth.app/download) or the [Releases](../../releases) page.

| You have | You'll download |
|---|---|
| Windows 10 or 11 | `.exe` installer |
| Ubuntu, Debian, Mint | `.deb` |
| Fedora, openSUSE | `.rpm` |
| Steam Deck or another Linux | `.AppImage` |
| Android 7 or newer | `.apk` |

Moth updates itself in-app on Windows, Linux and Android. Android phones can also get updates through [Obtainium](https://github.com/ImranR98/Obtainium): add `https://github.com/GetMoth/Moth`, or import `packaging/android/obtainium.json`. Packages for the AUR and Flathub are being prepared in [`packaging/`](packaging/README.md).

The Windows installer isn't signed yet, so Windows may warn you about it; choose More info, then Run anyway. All the code is here if you'd like to check it or build it yourself.

## Themes

Every feature is free. Moth comes with a free theme, Night; ten paid themes bring their own colours and animated effects, and help pay for Moth's development. Themes only change how Moth looks. Theme sales aren't open yet.

- One theme: €3.
- A pack: €10 for five themes. Pack 1 is Void, Arctic, Sweetheart, Christmas and Coffee; Pack 2 is Paper, Cassette, Polar, CRT and Reef.
- Membership: €20 a year for all ten and every new theme.

Themes you buy are yours to keep. Membership renews by itself, with no new key to paste; if you cancel, membership themes lock. A key works on all your paired devices.

Prices and details are at [getmoth.app/support](https://getmoth.app/support). Paid themes aren't in this repository; their terms are in [`THEME_LICENCE.md`](THEME_LICENCE.md).

## Layout

| Path | What it is |
|---|---|
| `moth-core/` | Pure Rust logic (plan, stats, estimates, sync rules). No Tauri, SQLite, network or clock; builds for `wasm32`. |
| `src-tauri/` | The app: SQLite storage, session recording, store connectors, Tauri commands. |
| `app/` | React + TypeScript + Vite frontend. |
| `scripts/` | Build, update, perf and visual-check tooling. |
| `worker/` | Cloudflare Worker for error reports and the IGDB lengths relay. |
| `packaging/` | AUR, Flatpak and Obtainium packaging files. |
| `release-notes/` | Notes for each release. |

## Source canary

`node scripts/source_canary.mjs` asks HowLongToBeat, Steam's store and cover addresses, CheapShark and ExchangeRate-API about one known game (Hades) and exits 1 when an answer no longer holds the fields Moth reads. It needs no keys and sends no user data; `--json` prints the result for a scheduler. The saved-answer tests cannot see a live change, which is what this is for.

Each failure has a kind: `shape` means the answer changed; `http`, `network`, `timeout`, `rate-limited` and `blocked` (a bot check page) mean it could not be read, and `skipped` follows a failed CheapShark lookup. Each endpoint is asked once, with no retries. HowLongToBeat is the exception to one request per source: as in the app, it takes the home page, scripts until the search address is found, a token, then one search.

The script repeats the app's addresses and fields, so change it together with the parser that reads them.

## Develop

```
nix develop            # or install Rust (see rust-toolchain.toml), Node 22 and the Tauri Linux libraries
npm --prefix app ci
cargo test --manifest-path moth-core/Cargo.toml
cargo test --manifest-path src-tauri/Cargo.toml --lib
npm --prefix app run typecheck && npm --prefix app test
```

If you use Nix, you can run Moth without installing: `nix run github:GetMoth/Moth`.

Xbox sign-in needs a Microsoft app client ID in `src-tauri/xbox_client_id.txt`. The file is empty in this repository, so builds made from it don't show that sign-in; release builds include it.

Text in the app follows [`COPY_GUIDE.md`](COPY_GUIDE.md). Before contributing, read [`CONTRIBUTING.md`](CONTRIBUTING.md); every contributor signs the [CLA](CLA.md) once.

## Licence

- Code: GPL-3.0 ([`LICENSE`](LICENSE)).
- The name Moth and the logo aren't covered by the code licence; see [`TRADEMARK.md`](TRADEMARK.md).
- Third-party licences: [`THIRD_PARTY_NOTICES.md`](THIRD_PARTY_NOTICES.md).
- Security problems: report them privately as described in [`SECURITY.md`](SECURITY.md).
- Questions and help: [Discord](https://discord.gg/VsFQhtpmTs) or mothtracker@gmail.com
