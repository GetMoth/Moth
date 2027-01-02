# Changelog

## 0.1.7 (2027-01-02)

Happy New Year, everybody! This update fixes the GOG and Epic sign-in windows on Windows.

### Happy New Year

- Thank you for using Moth and for telling us what to fix. We wish you a great 2027, full of good games.
- Next comes 0.2.0, the biggest update Moth has had so far. And more big things go live in 2027.

### Windows

- The GOG and Epic sign-in windows on Windows no longer pass themselves off as Firefox, which could stop the "are you human" step from finishing ([#82](https://github.com/GetMoth/Moth/issues/82)).

### Linux

- Security updates for two libraries Moth uses on Linux.

## 0.1.6 (2026-12-23)

Game lengths from HowLongToBeat work again, setup with a second device is simpler, and Moth finds more games and emulators by itself.

### Game lengths

- Lengths from HowLongToBeat load again. GOG games can also get them from their GOG store page, and Steam games find the right entry more often.
- When HowLongToBeat has no length, Moth moves on to games it hasn't asked IGDB about yet instead of asking about the same ones.

### Sync and devices

- I already use Moth, on the welcome screen, now brings your library over from your other device and opens Moth.
- Plan stops saying Playing now as soon as your other device stops.
- The same game added on two devices becomes one, and you can undo it.
- On Android, Moth no longer syncs in the background on a metered connection.

### Library and Plan

- Play a game or add it to Queue straight from its cover in Library.
- Add games to Queue without leaving it.
- Search inside Settings, and use Ctrl+K to play, queue or log a game.

### Sessions and play time

- When imported hours overlap or could belong to more than one game, you choose what to keep.
- Every run of a program Moth doesn't recognise is kept, so none is lost when you name the game.
- Hours you played before Moth now also come in from DuckStation.

### Finding your games

- Moth finds game folders from Bottles, Faugus Launcher, RetroArch, EmuDeck and ES-DE without setup.

### Look

- The recap share card is a tilted wall of your covers.
- Moth has a larger, clearer logo.

## 0.1.5 (2026-12-17)

Fixes the empty Library, Stats and Plan after updating to 0.1.4, and brings everything that was new in 0.1.4.

### Fixed

- Libraries from 0.1.3 and earlier open again. After updating to 0.1.4, Library, Stats and Plan stayed empty and new sessions could not be saved.

### Sync and devices

- Devices that can't find each other can pair through a folder you already sync. One shows a code, the other types it.
- Your phone shows Recording on your PC while a paired PC plays, and Queue says Playing now.

### Plan and recaps

- Suggestions has new tabs: Short games, Stopped playing and Hidden gems.
- The recap of a whole year has its own wording, and recap hours are easier to read.

### Sessions and play time

- On Linux with Wayland, a session now ends when you step away, even if the game keeps the screen awake.
- Sessions say when you typed them by hand, when they were edited or recovered after a crash, and when a clock looked wrong.
- Times are quicker to set: type them, use the number pad or pick the hour from a list.
- Hours you played before Moth now also come in from PPSSPP and RPCS3.

### Themes, Steam Deck and Flatpak

- Theme effects now come in each theme's signed download. If Settings says a theme is out of date, press Download again.
- In the Flatpak, Moth finds emulators, streaming apps and game folders outside its sandbox. Plan and the recap fit better on Steam Deck.

### About Moth

- Moth adds one to an anonymous daily user count, with no ID. Moth tells you before the first one is sent, and you can turn it off in Settings.

## 0.1.4 (2026-12-17)

Pair devices through a shared folder, new ideas on Plan, clearer session times and sessions that end when you step away.

### Sync and devices

- Devices that can't find each other can pair through a folder you already sync. One shows a code, the other types it.
- Your phone shows Recording on your PC while a paired PC plays, and Queue says Playing now.

### Plan and recaps

- Suggestions has new tabs: Short games, Stopped playing and Hidden gems.
- The recap of a whole year has its own wording, and recap hours are easier to read.

### Sessions and play time

- On Linux with Wayland, a session now ends when you step away, even if the game keeps the screen awake.
- Sessions say when you typed them by hand, when they were edited or recovered after a crash, and when a clock looked wrong.
- Times are quicker to set: type them, use the number pad or pick the hour from a list.
- Hours you played before Moth now also come in from PPSSPP and RPCS3.

### Themes, Steam Deck and Flatpak

- Theme effects now come in each theme's signed download. If Settings says a theme is out of date, press Download again.
- In the Flatpak, Moth finds emulators, streaming apps and game folders outside its sandbox. Plan and the recap fit better on Steam Deck.

### About Moth

- Moth adds one to an anonymous daily user count, with no ID. Moth tells you before the first one is sent, and you can turn it off in Settings.
- You can star Moth on GitHub from inside the app.

## 0.1.3 (2026-12-12)

Game lengths without a key, play time from before Moth, a clearer import report and a recap card that leads with your finishes.

### Game lengths

- Game lengths come from IGDB.com through Moth's server when HowLongToBeat has none, so finish dates work without your own key.
- When HowLongToBeat blocks or slows Moth down, length lookups pause and start again by themselves, also during a Refresh.

### Play time and imports

- Hours you played before Moth now come in from Lutris, Heroic, Steam shortcuts, RetroArch, Dolphin and PCSX2.
- An import lists every game it added, matched or skipped, and each added or changed game has its own Undo.

### Monthly recap and Stats

- The recap share card leads with the games you finished, marks them on its covers and shows getmoth.app. Paid themes give it their own colours.
- On a phone, This month in Stats opens a calendar of the month. Tap a day to see its sessions.

### Steam Deck, TV and phone

- On Steam Deck and TV, the D-pad reaches every button on Plan, and long game names no longer push the controls down.
- Keyboard focus stays inside the game card and dialogs, and right-to-left languages mirror the theme picker and price meter.

### Speed and polish

- Plan redraws less while a game records, and What's new and your profile load only when you open them.
- Plan, Queue and the game card now show the same finish date, and Stop and save keeps the time you just recorded.
- Settings \> Help links to Moth's Discord, and What's new asks what felt rough. Built on Tauri 2.13 with updated libraries.

## 0.1.2 (2026-12-11)

Easier updates on Windows, a cleaner game card, pairing that always has a way through, and a faster Moth.

### Updates

- On Windows, Update installs in the background and Moth starts again by itself. If an update doesn't install, Moth says so and offers to try again.

### Game card and Stats

- The game card is simpler: a row of stats, a Plan tab, and a length switch that shows the hours.
- While a game records, its card leads with Stop and save. You can now edit, split, move and delete sessions from the card.
- Every time left says where it comes from, such as HowLongToBeat or your own estimate.
- Tap a day in Stats to see that day's sessions.
- Recent changes keeps your last five changes with Undo, and Ctrl+Z undoes the newest.
- Log missed play has a search box to pick the game.

### Pairing and sync

- When devices can't find each other, you can type the other device's address. Pairing fits on TV and Steam Deck screens.
- Sync problems stay in Notifications with a button to fix each one, until a sync goes through clean.
- Syncing keeps sessions and play time consistent across all ways of syncing, and store connections retry more gently.

### Speed and polish

- Game cards, Stats and Settings open faster, and Moth does less work in the background while you play.
- Pressing Play no longer flashes the screen, buttons are easier to tap on a phone, and new text is in all 26 languages.

## 0.1.1 (2026-12-09)

A new setup on computer and phone, prices without a key, and more of Moth in your language.

### First run

- Setup has a new step for your name, picture and language.
- Phone setup is four short steps: sync with another device, phone games, stores and your profile.
- On a computer, Moth finds your Steam library from Steam's own files and marks family-shared games Shared.
- GOG and Epic games found by GOG Galaxy or Heroic on this computer show up before you sign in.

### Prices and game lengths

- Deals and wishlist prices work without a key, from CheapShark. Converted prices say "about".
- A game without a length says why, with two ways to fix it. HowLongToBeat and IGDB are explained in one place.
- Game lengths now come over to your phone when it syncs with your computer.

### Languages and wording

- More of Moth speaks your language, including errors and notifications, with proper dates and plurals.
- Plainer wording: Test this device in Settings › Help & about, and errors that say what to do.

### Layout and fixes

- Desktop panels can be resized again, and rows in Settings no longer overlap.
- A synced profile picture now arrives sharp, and undoing setup keeps choices made on your other devices.
- Failed syncs and price loads now say so, and disconnecting a store or removing a key asks first.

## 0.1.0 (2026-10-22)

The first version of Moth.

- Your library from Steam, GOG, Epic, itch.io and Xbox, with play time kept on this device.
- Settings now stay on the device that set them; only your games, data and library plan sync between devices.
- GOG, Epic, PlayStation and Nintendo carry an Experimental label and a per-device off switch.
