# Third-party licences

Moth itself is GPL-3.0-only (see `LICENSE`). This file lists what it ships with. It was generated on 2026-11-19 from `Cargo.lock` and `app/package-lock.json`; regenerate it before each release.

## Rust crates (626 in the desktop and Android build)

Every crate is under a permissive licence, apart from the MPL-2.0 crates listed below, which stay under their own licence and are used unmodified. Where a crate offers a choice ("MIT OR Apache-2.0"), Moth takes the most permissive option. No crate is GPL-incompatible. `cargo deny` checks this against `deny.toml` in CI.

| Licence | Crates |
|---|---|
| MIT OR Apache-2.0 | 312 |
| MIT | 144 |
| Apache-2.0 OR MIT | 66 |
| Zlib OR Apache-2.0 OR MIT | 18 |
| Unicode-3.0 | 18 |
| Unlicense OR MIT | 11 |
| BSD-3-Clause | 5 |
| MPL-2.0 | 5 |
| Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT | 5 |
| MIT OR Apache-2.0 OR Zlib | 5 |
| Unlicense/MIT | 4 |
| Apache-2.0 | 3 |
| ISC | 3 |
| BSD-3-Clause OR Apache-2.0 | 2 |
| Zlib | 2 |
| BSD-3-Clause OR MIT OR Apache-2.0 | 2 |
| BSL-1.0 | 2 |
| BSD-2-Clause OR Apache-2.0 OR MIT | 2 |
| Apache-2.0 OR ISC OR MIT | 2 |
| MIT OR Apache-2.0 OR LGPL-2.1-or-later | 2 |
| 0BSD OR MIT OR Apache-2.0 | 1 |
| MIT OR BSD-3-Clause | 1 |
| MIT OR Zlib OR Apache-2.0 | 1 |
| CC0-1.0 OR MIT-0 OR Apache-2.0 | 1 |
| Apache-2.0 WITH LLVM-exception | 1 |
| Apache-2.0 AND MIT | 1 |
| (MIT OR Apache-2.0) AND Unicode-3.0 | 1 |
| Apache-2.0 OR BSL-1.0 | 1 |
| Apache-2.0 AND ISC | 1 |
| MIT OR Apache-2.0 OR BSD-1-Clause | 1 |
| BSD-3-Clause/MIT | 1 |
| BSD-3-Clause AND MIT | 1 |
| CDLA-Permissive-2.0 | 1 |

The crate names and versions behind each count are in `Cargo.lock`; the full licence text of any crate is in its own repository and in the crate download. To produce a file with every full text, run `cargo install cargo-about` and `cargo about generate` against `src-tauri/Cargo.toml`.

### MPL-2.0 crates (source stays available)

- cssparser 0.37.0
- cssparser-macros 0.7.1
- dtoa-short 0.3.5
- option-ext 0.2.0
- selectors 0.38.0

The source of these crates is available from crates.io under the names and versions above. Moth does not modify them.

## Web front end (npm, shipped in the app)

| Package | Licence |
|---|---|
| react, react-dom 19 | MIT |
| @tauri-apps/api 2 | Apache-2.0 OR MIT |
| qrcode-generator | MIT |
| @phosphor-icons/web 2.1.1 (icons) | MIT |

Build and test tools (Vite, TypeScript, Vitest, ESLint and others) are not shipped in the app.

## Fonts (bundled, never loaded from the internet)

All fonts are under the SIL Open Font Licence 1.1 and are shipped unmodified through the `@fontsource` packages.

| Font | Used for |
|---|---|
| Unbounded | Headings |
| Instrument Sans | Body text |
| Geist Mono | Numbers and code |
| Onest | Vietnamese and other Latin text |
| Noto Sans Arabic, Hebrew, Japanese, Korean, Simplified Chinese | Those scripts |

The OFL 1.1 text: https://openfontlicense.org/open-font-license-official-text/

## Game data and art

- Game covers, names and release dates come from the stores and services you connect (Steam, GOG, Epic, Xbox, PlayStation, Nintendo, EA, IGDB, SteamGridDB, HowLongToBeat and others). They belong to their owners, are fetched on your device and are shown only to you. Moth is not affiliated with or endorsed by any of them.
- Store and platform logos are trademarks of their owners and appear only to identify the service.

## Moth-owned material

The Moth name and logo are covered by `TRADEMARK.md`. Paid themes are covered by `THEME_LICENCE.md` and are not under GPL-3.0.
