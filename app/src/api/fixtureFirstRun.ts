import type { FirstRunCopy } from "../bindings/FirstRunCopy";
import type { FirstRunEvenings } from "../bindings/FirstRunEvenings";
import type { FirstRunResume } from "../bindings/FirstRunResume";
import type { FirstRunView } from "../bindings/FirstRunView";
import type { SteamQrView } from "../bindings/SteamQrView";
import type { SteamLibraryRead } from "../bindings/SteamLibraryRead";
import type { LocalStore } from "../bindings/LocalStore";
import type { StoreLocalRead } from "../bindings/StoreLocalRead";
import type { StoreLocalSource } from "../bindings/StoreLocalSource";
import type { PlayResult } from "../bindings/PlayResult";
import type { SyncProgress } from "../bindings/SyncProgress";
import type { MothApi } from "./MothApi";

/**
 * First run for the dev fixture. Every view is `moth_core::first_run::build` generated
 * (fixtures/first_run/*.json, written by moth-core's `fixture_first_run` test), so no label or rule
 * lives here. `?firstrun=usual|huge|tiny|no_hours|no_stores|store_failed|estimates_loading` makes
 * first run due on that scene (`wall_reading|wall_covers|wall_done`: a 60-game library's import bar on Lighting), and `?firstrun=sources_idle|waiting|connected|importing|failed|locked|private|other_*` opens
 * the Stores or Sources screen on one of the v22 frames (`&firstrunstep=N` opens it at stored ordinal N, 8 for Profile, 9 for the phone's Sync, 10 for its phone games; `phone_paired|phone_syncing|phone_synced` are a phone paired with Mira's PC; `&land=MS` on `store_failed`
 * lets the failed store land after MS milliseconds, sending a sync-progress event, so the numbers can be watched updating in
 * place); without the parameter it is never due. Mutations only move the resume step and flip flags; a Steam key saved in
 * the key dialog (`steamConnected`) shows `sources_connected`. The desktop Steam library step reads
 * `fixtures/steam_library/<scene>.json`, chosen with `?steamlib=found|several|no_account|nothing|installed_only|keyed|private|key_refused`
 * (`found` by default; `key_refused` is `found` with every key refused, `&steamfolder=ok` makes Choose the Steam folder find one).
 * A key saved on the step counts nothing until a Steam refresh ends (`steamRefreshed`), as Rust's read does. `?platform=android`
 * stands in for the phone, which has no Steam library step: the step leaves the flow and the dots come from `shared_phone`.
 * The window's width never decides it, so a narrow desktop window keeps the step. Only imported behind `import.meta.env.DEV`.
 */

import { inLang } from "./fixtureLang";
import stepOrder from "./fixtures/first_run/step_order.json";
const files = import.meta.glob<unknown>("./fixtures/first_run/*.json", { eager: true, import: "default" });
const steamFiles = import.meta.glob<SteamLibraryRead>("./fixtures/steam_library/*.json", { eager: true, import: "default" });

export const STEAM_LIBRARY_SCENES = ["found", "several", "no_account", "nothing", "installed_only", "keyed", "private", "key_refused"] as const;
type SteamScene = (typeof STEAM_LIBRARY_SCENES)[number];

function steamScene(): SteamScene {
  const wanted = typeof location === "undefined" ? null : new URLSearchParams(location.search).get("steamlib");
  return (STEAM_LIBRARY_SCENES as readonly string[]).includes(wanted ?? "") ? (wanted as SteamScene) : "found";
}

/** `?steamlib=key_refused`: every key is refused, so the refused key box can be seen. */
export const steamKeysRefused = (): boolean => steamScene() === "key_refused";

/** `?tiles=gog:galaxy,epic:installed` picks what each store's local read finds; nothing is found otherwise. */
export function storeLocalRead(store: LocalStore): StoreLocalRead {
  const params = typeof location === "undefined" ? null : new URLSearchParams(location.search);
  const wanted = (params?.get("tiles") ?? "").split(",").map((p) => p.split(":")).find(([s]) => s === store)?.[1];
  const source: StoreLocalSource = wanted === "galaxy" || wanted === "heroic" || wanted === "installed" ? wanted : "none";
  const found: Record<StoreLocalSource, Omit<StoreLocalRead, "store" | "source" | "signed_in">> = {
    galaxy: { games: store === "gog" ? 86 : 41, minutes: BigInt(store === "gog" ? 24_720 : 9_300), installed: 12 },
    heroic: { games: store === "gog" ? 64 : 37, minutes: BigInt(store === "gog" ? 18_000 : 7_800), installed: 9 },
    installed: { games: 5, minutes: null, installed: 5 },
    none: { games: 0, minutes: null, installed: 0 },
  };
  return { store, source, ...found[source], signed_in: params?.get(`${store}signedin`) === "1" };
}

function steamRead(name: string): SteamLibraryRead {
  const found = steamFiles[`./fixtures/steam_library/${name}.json`];
  if (!found) throw new Error(`fixture scene steam_library/${name} is missing`);
  return structuredClone(found);
}

const LAST_STEP = stepOrder.length - 1;

/** `?platform=android`: the preview runs first run as the Android build does. */
const android = (): boolean => typeof location !== "undefined" && new URLSearchParams(location.search).get("platform") === "android";

export const FIRST_RUN_SCENES = [
  "usual",
  "huge",
  "tiny",
  "no_hours",
  "no_stores",
  "store_failed",
  "estimates_loading",
  "wall_reading",
  "wall_covers",
  "wall_done",
  "sources_idle",
  "sources_waiting",
  "sources_connected",
  "sources_importing",
  "sources_failed",
  "sources_locked",
  "sources_private",
  "sources_other_connected",
  "sources_other_off",
  "sources_other_moth_off",
  "sources_other_folder",
  "sources_other_folder_chosen",
  "sources_other_nearby",
  "phone_paired",
  "phone_syncing",
  "phone_synced",
] as const;
type Scene = (typeof FIRST_RUN_SCENES)[number];

function load<T>(name: string): T {
  const found = inLang<unknown>(`first_run-${name}`) ?? files[`./fixtures/first_run/${name}.json`];
  if (!found) throw new Error(`fixture scene first_run/${name} is missing; run moth-core's tests`);
  return structuredClone(found) as T;
}

function sceneParam(): Scene | null {
  if (typeof location === "undefined") return null;
  const wanted = new URLSearchParams(location.search).get("firstrun");
  if (wanted === null) return null;
  return (FIRST_RUN_SCENES as readonly string[]).includes(wanted) ? (wanted as Scene) : "usual";
}

type Api = Pick<
  MothApi,
  "getFirstRunCopy" | "getFirstRunView" | "getFirstRunStep" | "getFirstRunEvenings" | "setFirstRunStep" | "steamLoginStart" | "steamLoginCancel" | "steamConnectProfile" | "steamQrStart" | "steamQrPoll" | "steamQrCancel" | "finishFirstRun" | "skipFirstRun"
  | "getSteamLibrary" | "rescanSteamLibrary" | "pickSteamAccount" | "chooseSteamFolder" | "acceptSteamLibrary" | "skipSteamLibrary" | "openSteamClient" | "getStoreLocalRead"
>;

const sceneStep = (scene: Scene | null): number => (scene?.startsWith("phone_") ? 9 : scene?.startsWith("sources_other_") ? 2 : scene?.startsWith("sources_") ? 1 : 0);

const LANDED_SCENE: Scene = "usual";

const STEAM_KEY_INTRO = "Moth reads your library with a Steam Web API key and your SteamID. The key stays on this device.";
const NO_SIGN_IN = "Moth doesn't sign in to your Steam account. Steam's security can treat third-party sign-ins as a stolen session.";

/** `steamConnected`: a Steam key was saved (the settings fixture's `setSteamCredentials`), so the screen shows Steam found. */
type Fixture = { api: Api; due(): boolean; replay(): void; owns(token: string): boolean; undo(token: string): Promise<void>; onProgress(cb: (p: SyncProgress) => void): () => void; land(): void; steamConnected(): void; steamRefreshed(): void };

export function firstRunFixture(play: (appid: string) => Promise<PlayResult>): Fixture {
  const scene = sceneParam();
  const at = typeof location === "undefined" ? null : new URLSearchParams(location.search).get("firstrunstep");
  let signedIn = false;
  let resume: FirstRunResume = { step: at === null ? sceneStep(scene) : Number(at) || 0, hours_set: false, finished: false };
  let weekStart: "monday" | "sunday" = "monday";
  let hours = 8;
  const tokens = new Set<string>();
  const listeners = new Set<(p: SyncProgress) => void>();
  let landed = false;
  const land = () => {
    if (landed || scene !== "store_failed") return;
    landed = true;
    for (const cb of listeners) cb({ store: "epic", phase: "library", done: 1, total: 1, text: "", chip: "", line: [] });
  };
  const landAfter = typeof location === "undefined" ? 0 : Number(new URLSearchParams(location.search).get("land"));
  if (scene === "store_failed" && landAfter > 0) setTimeout(land, landAfter);
  let n = 0;
  const steamBase = steamScene() === "key_refused" ? "found" : steamScene();
  let steam = steamRead(steamBase);
  let steamKeyed = false;
  let steamCounted = false;
  const steamNow = (): SteamLibraryRead => {
    if (steamKeyed && (steam.state === "found" || steam.state === "several_accounts")) {
      return { ...structuredClone(steam), key: steamCounted ? steamRead("keyed").key : { state: "added", owned: 0, shared: 0 } };
    }
    return structuredClone(steam);
  };

  const api: Api = {
    getFirstRunCopy: () => Promise.resolve(load<FirstRunCopy>(android() ? "shared_phone" : "shared")),
    getFirstRunView: () => {
      const name = landed ? LANDED_SCENE : signedIn ? "sources_connected" : (scene ?? "usual");
      const view = name.startsWith("sources_") ? { ...load<FirstRunView>(LANDED_SCENE), ...load<Pick<FirstRunView, "stores" | "sources">>(name) } : load<FirstRunView>(name);
      if (hours !== view.evenings.stepper.hours) view.evenings = load<Record<string, FirstRunEvenings>>("evenings")[String(hours)] ?? view.evenings;
      for (const w of view.evenings.week) w.on = w.value === weekStart;
      if (android()) view.steps = view.steps.filter((s) => s !== "steam_library");
      return Promise.resolve(view);
    },
    getFirstRunEvenings: (hours, week) => {
      const view = load<Record<string, FirstRunEvenings>>("evenings")[String(hours)];
      if (!view) return Promise.reject(new Error(`${hours} hours a week is outside 2..=40`));
      return Promise.resolve({ ...view, week: view.week.map((w) => ({ ...w, on: w.value === week })) });
    },
    getFirstRunStep: () => Promise.resolve({ ...resume }),
    setFirstRunStep: (step, options) => {
      if (!Number.isInteger(step) || step < 0 || step > LAST_STEP) return Promise.reject(new Error(`step ${step} is outside 0..=${LAST_STEP}`));
      if (!stepOrder[step]) return Promise.reject(new Error(`step ${step} is not a screen on this device`));
      const h = options?.hoursPerWeek;
      if (h !== undefined && (!Number.isInteger(h) || h < 2 || h > 40)) return Promise.reject(new Error(`${h} hours a week is outside 2..=40`));
      if (options?.weekStart) weekStart = options.weekStart;
      if (h !== undefined) hours = h;
      resume = { ...resume, step, hours_set: resume.hours_set || h !== undefined || (step >= 3 && step <= 7) };
      return Promise.resolve({ ...resume });
    },
    // The Steam window and the QR sign-in are off in Rust (STEAM_WINDOW_SHIPPED, STEAM_QR_SHIPPED): starting either is
    // refused and poll has nothing in flight, as the app's are. So is the profile name (STEAM_PROFILE_SHIPPED): Steam
    // connects with the key dialog only.
    steamLoginStart: () => Promise.reject(new Error(NO_SIGN_IN)),
    steamLoginCancel: () => Promise.resolve(),
    steamQrStart: () => Promise.reject(new Error(NO_SIGN_IN)),
    steamQrPoll: () => Promise.resolve(load<SteamQrView>("steam_qr_expired")),
    steamQrCancel: () => Promise.resolve(),
    steamConnectProfile: () => Promise.reject(new Error(STEAM_KEY_INTRO)),
    finishFirstRun: async (picks, startFirst, hoursPerWeek, week) => {
      if (picks.length > 3 || new Set(picks).size !== picks.length) throw new Error("first run starts with at most 3 different games");
      if (hoursPerWeek !== null && (!Number.isInteger(hoursPerWeek) || hoursPerWeek < 2 || hoursPerWeek > 40)) throw new Error(`${hoursPerWeek} hours a week is outside 2..=40`);
      if (startFirst && picks.length === 0) throw new Error("there is no game to start");
      if (week !== null) weekStart = week;
      if (hoursPerWeek !== null) hours = hoursPerWeek;
      resume = { ...resume, step: 6, hours_set: true, finished: true };
      const token = `firstrun-${++n}`;
      tokens.add(token);
      const first = picks[0];
      const result = startFirst && first ? await play(first) : null;
      return { toast: load<FirstRunCopy>("shared").landing_toast, undo: token, play: result, play_error: null };
    },
    skipFirstRun: () => {
      resume = { ...resume, hours_set: true, finished: true };
      return Promise.resolve();
    },
    getSteamLibrary: () => Promise.resolve(steamNow()),
    rescanSteamLibrary: () => Promise.resolve(steamNow()),
    pickSteamAccount: (accountId) => {
      if (!steam.accounts.some((a) => a.id === accountId)) return Promise.reject(new Error("not a Steam account"));
      steam = { ...steam, state: "found", chosen: accountId };
      return Promise.resolve(steamNow());
    },
    chooseSteamFolder: () => {
      if (typeof location === "undefined" || new URLSearchParams(location.search).get("steamfolder") !== "ok") return Promise.reject(new Error("That folder doesn't hold a Steam library."));
      steam = steamRead("folder");
      return Promise.resolve(steamNow());
    },
    acceptSteamLibrary: () => {
      if (!steam.chosen || steam.state !== "found") return Promise.reject(new Error("Steam has no library on this computer to add."));
      signedIn = true;
      return Promise.resolve(steamNow());
    },
    skipSteamLibrary: () => {
      if (steam.state === "found" && steamBase === "several") steam = steamRead("several");
      return Promise.resolve();
    },
    openSteamClient: () => Promise.resolve(),
    getStoreLocalRead: (store) => Promise.resolve(storeLocalRead(store)),
  };

  return {
    api,
    land,
    steamConnected: () => {
      signedIn = true;
      steamKeyed = true;
      steamCounted = false;
    },
    steamRefreshed: () => {
      if (steamKeyed) steamCounted = true;
    },
    onProgress: (cb) => {
      listeners.add(cb);
      return () => void listeners.delete(cb);
    },
    due: () => scene !== null && !resume.finished,
    replay: () => {
      resume = { step: 0, hours_set: true, finished: false };
    },
    owns: (token) => token.startsWith("firstrun-"),
    undo: (token) => {
      if (!tokens.delete(token)) return Promise.reject(new Error("Nothing to undo: that change is too old or was already undone."));
      resume = { ...resume, step: 6, finished: false };
      return Promise.resolve();
    },
  };
}
