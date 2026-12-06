import type { FirstRunCopy } from "../bindings/FirstRunCopy";
import type { FirstRunEvenings } from "../bindings/FirstRunEvenings";
import type { FirstRunResume } from "../bindings/FirstRunResume";
import type { FirstRunView } from "../bindings/FirstRunView";
import type { SteamQrView } from "../bindings/SteamQrView";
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
 * the key dialog (`steamConnected`) shows `sources_connected`. Only imported behind `import.meta.env.DEV`.
 */

import { inLang } from "./fixtureLang";
const files = import.meta.glob<unknown>("./fixtures/first_run/*.json", { eager: true, import: "default" });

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
>;

const sceneStep = (scene: Scene | null): number => (scene?.startsWith("phone_") ? 9 : scene?.startsWith("sources_other_") ? 2 : scene?.startsWith("sources_") ? 1 : 0);

const LANDED_SCENE: Scene = "usual";

const STEAM_KEY_INTRO = "Moth reads your library with a Steam Web API key and your SteamID. The key stays on this device.";
const NO_SIGN_IN = "Moth doesn't sign in to your Steam account. Steam's security can treat third-party sign-ins as a stolen session.";

/** `steamConnected`: a Steam key was saved (the settings fixture's `setSteamCredentials`), so the screen shows Steam found. */
type Fixture = { api: Api; due(): boolean; replay(): void; owns(token: string): boolean; undo(token: string): Promise<void>; onProgress(cb: (p: SyncProgress) => void): () => void; land(): void; steamConnected(): void };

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

  const api: Api = {
    getFirstRunCopy: () => Promise.resolve(load<FirstRunCopy>("shared")),
    getFirstRunView: () => {
      const name = landed ? LANDED_SCENE : signedIn ? "sources_connected" : (scene ?? "usual");
      const view = name.startsWith("sources_") ? { ...load<FirstRunView>(LANDED_SCENE), ...load<Pick<FirstRunView, "stores" | "sources">>(name) } : load<FirstRunView>(name);
      if (hours !== view.evenings.stepper.hours) view.evenings = load<Record<string, FirstRunEvenings>>("evenings")[String(hours)] ?? view.evenings;
      for (const w of view.evenings.week) w.on = w.value === weekStart;
      return Promise.resolve(view);
    },
    getFirstRunEvenings: (hours, week) => {
      const view = load<Record<string, FirstRunEvenings>>("evenings")[String(hours)];
      if (!view) return Promise.reject(new Error(`${hours} hours a week is outside 2..=40`));
      return Promise.resolve({ ...view, week: view.week.map((w) => ({ ...w, on: w.value === week })) });
    },
    getFirstRunStep: () => Promise.resolve({ ...resume }),
    setFirstRunStep: (step, options) => {
      if (!Number.isInteger(step) || step < 0 || step > 10) return Promise.reject(new Error(`step ${step} is outside 0..=10`));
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
  };

  return {
    api,
    land,
    steamConnected: () => {
      signedIn = true;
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
