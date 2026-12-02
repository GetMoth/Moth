import type { UpcomingRelease } from "../bindings/UpcomingRelease";

/** What `get_upcoming_releases` answers for the fixture library: soonest first, undated last. */
export const upcomingReleasesFixture: UpcomingRelease[] = [
  {
    appid: "2868840",
    name: "Slay the Spire 2",
    store: "Steam",
    release_date: "2026-11-05",
    dlc: false,
    base_appid: null,
    base_name: null,
    base_library_appid: null,
    on_wishlist: true,
  },
  {
    appid: "2778800",
    name: "Hades II DLC",
    store: "Steam",
    release_date: "2027-01-12",
    dlc: true,
    base_appid: "1145350",
    base_name: "Hades II",
    base_library_appid: null,
    on_wishlist: true,
  },
  {
    appid: "3400010",
    name: "Silksong Sea of Sorrow",
    store: "Steam",
    release_date: null,
    dlc: true,
    base_appid: "1030300",
    base_name: "Hollow Knight: Silksong",
    base_library_appid: "1030300",
    on_wishlist: true,
  },
  {
    appid: "gog:1179418179",
    name: "The Witcher 3: Wild Hunt — Songs of the Past",
    store: "GOG",
    release_date: null,
    dlc: true,
    base_appid: "292030",
    base_name: "The Witcher 3: Wild Hunt — Remastered",
    base_library_appid: null,
    on_wishlist: true,
  },
];

/** A fresh copy each call, so a caller that sorts or edits it changes nothing here. */
export const upcomingReleases = (): Promise<UpcomingRelease[]> => Promise.resolve(structuredClone(upcomingReleasesFixture));
