# Packaging

Files for installing Moth from places other than the GitHub release page. Each one repackages the files a
release already publishes (`Moth_<version>_amd64.deb`, `Moth_<version>_android.apk`); nothing here builds Moth.

| Folder | For | What it is |
|---|---|---|
| `linux/` | every Linux package | `app.getmoth.moth.desktop`: the menu entry, with the category and keywords the Tauri `.deb` leaves empty |
| `flatpak/` | Flathub | `app.getmoth.moth.yml` (manifest) and `app.getmoth.moth.metainfo.xml` (AppStream: summary, description, screenshots, releases) |
| `aur/` | Arch, CachyOS, SteamOS desktop mode | `PKGBUILD` and `.SRCINFO` for `moth-bin` |
| `android/` | Obtainium | `obtainium.json`: the GitHub source with the APK filter |

## App ID

Every package uses `app.getmoth.moth`, the Tauri `identifier` and the Android `applicationId`, so the window class,
the desktop file, the icon and the AppStream ID agree. Flathub asks for proof of the `getmoth.app` domain for it.

## Each release

1. `flatpak/app.getmoth.moth.metainfo.xml`: add a `<release>` line at the top of `<releases>`.
2. `aur/PKGBUILD`: set `pkgver`, `pkgrel=1`, and the `.deb` checksum from the release's `SHA256SUMS.txt`. If the
   desktop file or the metainfo changed, their checksums too (`sha256sum`). Then regenerate `.SRCINFO`
   (`makepkg --printsrcinfo > .SRCINFO`).
3. `flatpak/app.getmoth.moth.yml`: the `.deb` URL and checksum (Flathub's `x-checker-data` opens a pull request
   for this by itself once the app is on Flathub).
4. Obtainium needs nothing: it reads the latest GitHub release and picks the file ending in `_android.apk`.

## Checked

- `appstreamcli validate --pedantic` passes on the metainfo, with the screenshot URLs fetched.
- `desktop-file-validate` passes on the desktop file.
- The `PKGBUILD`'s `prepare` and `package` were run against the real 0.1.1 `.deb`: the checksums match and the
  binary, three icons, desktop file and metainfo land in `/usr`.
- Not run: `flatpak-builder` (not installed here) and `makepkg`/`namcap` on Arch.

## Before submitting to Flathub

- **Recording and starting games go through the host.** Inside the sandbox Moth reads the host's processes with one
  `flatpak-spawn --host` call per watcher poll and starts games Moth runs itself through `flatpak-spawn --host`
  (`src-tauri/src/flatpak.rs`, src-tauri/README.md "Flatpak: host processes and starts"). That needs
  `--talk-name=org.freedesktop.Flatpak`, which Flathub reviews by hand. Store starts (`steam://` and other links)
  go through the desktop's link handler as before. Still sandbox-bound: `umu-run`, emulators and streaming apps
  are looked up on the sandbox's `PATH` and Flatpak folders, and a game folder outside the read-only folders
  above fails the folder check, so those starts are not offered or fail. Not yet run inside a real Flatpak.
- The manifest repackages the release `.deb`, the way Tauri's Flathub guide does. Flathub reviewers may ask for
  a build from source instead (offline Cargo and npm sources from `flatpak-builder-tools`).
- The tray needs `libayatana-appindicator` from Flathub's `shared-modules` (a git submodule of the Flathub repo).
- The manifest reads `app.getmoth.moth.desktop` from its own folder, as the Flathub repo holds only that folder: copy
  `linux/app.getmoth.moth.desktop` next to it before a local `flatpak-builder` run (the `flatpak` workflow does).
- The runtime (`org.gnome.Platform` 51) has to ship `webkit2gtk-4.1`; confirm with a local `flatpak-builder` run.
- Read-only access is given to the Steam, Heroic and Lutris folders (native and Flatpak installs); GOG Galaxy,
  Epic and itch.io are Windows-only readers and need nothing.
