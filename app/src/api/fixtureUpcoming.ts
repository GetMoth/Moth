import type { UpcomingRelease } from "../bindings/UpcomingRelease";

/** What `get_upcoming_releases` answers for the fixture library: soonest first, undated last. */
export const upcomingReleasesFixture: UpcomingRelease[] = [
  {
    appid: "4124760",
    name: "Frostpunk 2: The Surge",
    store: "Steam",
    release_date: "2026-12-14",
    dlc: true,
    base_appid: "1601580",
    base_name: "Frostpunk 2",
    base_library_appid: null,
    on_wishlist: true,
  },
  {
    appid: "2769570",
    name: "Fable",
    store: "Steam",
    release_date: "2027-02-23",
    dlc: false,
    base_appid: null,
    base_name: null,
    base_library_appid: null,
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
    base_library_appid: "292030",
    on_wishlist: true,
  },
];

/** A fresh copy each call, so a caller that sorts or edits it changes nothing here. */
export const upcomingReleases = (): Promise<UpcomingRelease[]> => Promise.resolve(structuredClone(upcomingReleasesFixture));
