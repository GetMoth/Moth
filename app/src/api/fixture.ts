import type { LiveStatus } from "../bindings/LiveStatus";
import type { TonightChange } from "../bindings/TonightChange";
import { stressed } from "./fixtureStress";
import { inLang } from "./fixtureLang";
import { savedViewsFixture } from "./fixtureSavedViews";
import type { TonightView } from "../bindings/TonightView";
import type { PlanView } from "../bindings/PlanView";
import type { ComingUpView } from "../bindings/ComingUpView";
import { upcomingReleases } from "./fixtureUpcoming";
import comingUpFixture from "./fixtures/coming_up/view.json";
import type { UpNextItem } from "../bindings/UpNextItem";
import { coversFixture } from "./fixtureCovers";
import { dataFixture } from "./fixtureData";
import { wishPricesFixture } from "./fixtureWishPrices";
import { installedFixture } from "./fixtureInstalled";
import { PADDED_APPID_BASE, libraryFixture, paddedGames } from "./fixtureLibrary";
import { placementFixture } from "./fixturePlacement";
import { arrivalsFixture } from "./fixtureArrivals";
import { fillHoursFixture } from "./fixtureFillHours";
import { firstRunFixture, steamKeysRefused } from "./fixtureFirstRun";
import { choicesFixture } from "./fixtureChoices";
import { unmatchedFixture } from "./fixtureUnmatched";
import { comingBackFixture } from "./fixtureComingBack";
import { rewindFixture } from "./fixtureRewind";
import { fixturePhone, settingsFixture } from "./fixtureSettings";
import { labelled, yearFixture } from "./fixtureYear";
import type { MothApi } from "./MothApi";
import { MothError } from "./errors";
import { phoneFixture } from "./fixturePhone";
import { pairingFixture } from "./fixturePairing";
import { syncFixture } from "./fixtureSync";
import { cloudFixture, emulationFixture, experimentalFixture, launchersFixture, launchSetupFixture, protonFixture, remotePlayFixture, saveBackupFixture } from "./fixtureLaunch";

/**
 * In-memory MothApi for `npm run dev` without Tauri. It serves views that
 * `moth_core::tonight_view::build` generated (fixtures/tonight/*.json, written
 * by moth-core's `fixture_scenes` test), so it holds no plan or estimate
 * maths. Mutations only pick a scene or flip flags; the plan deliberately
 * does not follow Up next reorders. Only imported behind `import.meta.env.DEV`.
 */

const scenes = import.meta.glob<TonightView>("./fixtures/tonight/*.json", { eager: true, import: "default" });
const scene = (name: string): TonightView => {
  const view = inLang<TonightView>("tonight") ?? scenes[`./fixtures/tonight/${name}.json`];
  if (!view) throw new Error(`fixture scene ${name} is missing; run moth-core's tests`);
  return stressed(view);
};

type Live = "recording" | "paused" | "idle";

interface Model {
  live: Live;
  lanes: number;
  late: boolean;
  /** The paired device recording the hero game while this one is idle. */
  elsewhere?: string;
  noLength?: boolean;
  saved?: boolean;
  queue: string[];
  goal: number | null;
  reminders: Record<string, boolean>;
  alerts: Record<string, boolean>;
}

/** `?scene=paused|idle|elsewhere|elsewhere-long|lanes-1|lanes-3|lanes-4|deadline-late|no-length` starts on that scene; `elsewhere` is idle here with the same game recording on a paired PC (`elsewhere-long`: a long device name); `no-length` has two queued games with no length. */
function startScene(): Pick<Model, "live" | "lanes" | "late" | "elsewhere" | "noLength"> {
  const wanted = typeof location === "undefined" ? null : new URLSearchParams(location.search).get("scene");
  if (wanted === "no-length") return { live: "recording", lanes: 2, late: false, noLength: true };
  if (wanted === "elsewhere") return { live: "idle", lanes: 2, late: false, elsewhere: "Mira's PC" };
  if (wanted === "elsewhere-long") return { live: "idle", lanes: 2, late: false, elsewhere: "Mira's gaming PC in the living room" };
  if (wanted === "paused" || wanted === "idle") return { live: wanted, lanes: 2, late: false };
  if (wanted === "deadline-late") return { live: "recording", lanes: 2, late: true };
  const lanes = /^lanes-([1-4])$/.exec(wanted ?? "");
  return { live: "recording", lanes: lanes ? Number(lanes[1]) : 2, late: false };
}

const initial = (): Model => ({ ...startScene(), queue: scene("recording").up_next.items.map((i) => i.appid), goal: null, reminders: {}, alerts: {} });

const sceneName = (m: Model): string => {
  if (m.live === "idle" && m.saved) return "saved";
  if (m.live !== "recording") return m.live;
  if (m.late) return "deadline-late";
  if (m.noLength) return "no-length";
  return m.lanes === 2 ? "recording" : `lanes-${m.lanes}`;
};

function queuedItems(m: Model, view: TonightView): UpNextItem[] {
  const pool = new Map<string, UpNextItem>();
  for (const item of [...scene("recording").up_next.items, ...view.up_next.items]) pool.set(item.appid, item);
  return m.queue.flatMap((id, i) => {
    const item = pool.get(id);
    return item ? [{ ...item, position: i + 1 }] : [];
  });
}

type Pace = { plan: PlanView; estimate: NonNullable<TonightView["now"]["game"]>["estimate"]; week_note: string; week_of: string };
const paces = Object.values(import.meta.glob<Record<string, Record<string, Pace>>>("./fixtures/plan/paces.json", { eager: true, import: "default" }))[0] ?? {};

function paceOf(m: Pick<Model, "live" | "late" | "noLength">, hours: number, lanes: number): Pace | null {
  if (m.live === "idle" || m.late || m.noLength || inLang<TonightView>("tonight")) return null;
  return paces[String(lanes)]?.[String(hours)] ?? null;
}

function applyGoal(m: Model, view: TonightView) {
  const hours = m.goal ?? view.plan.weekly_hours;
  const pace = paceOf(m, hours, m.lanes);
  if (pace) {
    view.plan = structuredClone(pace.plan);
    if (view.now.game?.estimate && pace.estimate) view.now.game.estimate = structuredClone(pace.estimate);
    view.week.note = pace.week_note;
    view.week.of_label = pace.week_of;
  }
  if (m.goal === null || !view.week.goal) return;
  view.week.goal.hours = m.goal;
  view.week.goal.label = `${m.goal}h`;
}

const clampGoal = (hours: number): number => {
  const range = scene("recording").plan;
  return Math.max(range.min_hours, Math.min(range.max_hours, Math.round(hours)));
};

function applyFlags(m: Model, view: TonightView) {
  for (const tile of view.week.tiles) tile.reminder = m.reminders[tile.date] ?? tile.reminder;
  for (const item of view.radar.items) item.alert = m.alerts[item.appid] ?? item.alert;
}

function render(m: Model): TonightView {
  const view = structuredClone(scene(sceneName(m)));
  view.up_next.items = queuedItems(m, view);
  const n = view.up_next.items.length;
  view.up_next.summary = view.up_next.summary.replace(/^\d+ games?/, `${n} ${n === 1 ? "game" : "games"}`);
  applyGoal(m, view);
  applyFlags(m, view);
  if (m.elsewhere && view.now.state === "idle") view.now.elsewhere = view.now.game;
  return view;
}

function liveStatus(m: Model): LiveStatus {
  const view = scene(sceneName(m));
  const game = view.now.game;
  const live = m.live !== "idle" && game ? { appid: game.appid, name: game.name, start: "2026-09-26T20:14:00Z", source: "detected", paused: m.live === "paused", played_secs: view.now.played_secs ?? 0 } : null;
  const elsewhere = m.elsewhere && !live && game ? { appid: game.appid, name: game.name, start: new Date(Date.now() - 42 * 60_000).toISOString(), device: m.elsewhere } : null;
  return { alive: true, open_sessions: live ? [{ appid: live.appid, name: live.name, start: live.start }] : [], live, elsewhere, detection_paused_until: null };
}

const fixtureText = import.meta.glob<string>("./fixtures/**/*.json", { eager: true, query: "?raw", import: "default" });

/**
 * Art the real app finds by another path than the plain Steam CDN: Steam's hashed store art (newer listings), the GOG product
 * background (no GamesDB cover yet), and Zenless Zone Zero's custom cover, picked from lutris.net like a phone-game user would.
 */
const ZZZ_COVER = "https://lutris.net/media/igdb/18866458-zenless-zone-zero-windows-front-cover_pEwb7T6.jpg";
const KNOWN_ART: Record<string, string> = {
  "4124760": "https://shared.akamai.steamstatic.com/store_item_assets/steam/apps/4124760/d1675cb3d6d8baed9e6909612effaf3a3dae42e6/header.jpg?t=1796139000",
  "gog:1179418179": "https://images-1.gog-statics.com/d8657fc9df2405457052d4a0fe051b50bff36b0892a2509d9e72b58c0d0ee42e.jpg",
  "local:zzz": ZZZ_COVER,
  "local:zenless-zone-zero": ZZZ_COVER,
};

/** The dev fixture has no disk cache: every Steam appid it mentions points at the store's CDN. `?cover=<appid>~<url>` (repeatable) gives one game another cover, as a custom cover does in the app. */
function fixtureCoverUrls(): Record<string, string> {
  const urls: Record<string, string> = {};
  for (const text of Object.values(fixtureText)) {
    for (const [, id] of text.matchAll(/"appid":\s*"(\d+)"/g)) if (id) urls[id] = `https://cdn.cloudflare.steamstatic.com/steam/apps/${id}/library_600x900.jpg`;
  }
  Object.assign(urls, KNOWN_ART);
  if (typeof location !== "undefined") {
    for (const pair of new URLSearchParams(location.search).getAll("cover")) {
      const at = pair.indexOf("~");
      if (at > 0) urls[pair.slice(0, at)] = pair.slice(at + 1);
    }
  }
  for (let i = 0; i < paddedGames(); i++) urls[String(PADDED_APPID_BASE + i)] = `https://cdn.cloudflare.steamstatic.com/steam/apps/${PADDED_APPID_BASE + i}/library_600x900.jpg`;
  return urls;
}

export function fixtureApi(): MothApi {
  let m = initial();
  const library = libraryFixture();
  const placement = placementFixture();
  const unmatched = unmatchedFixture();
  const arrivals = arrivalsFixture();
  const fillHours = fillHoursFixture(library.api);
  const year = yearFixture();
  const rewind = rewindFixture();
  const settings = settingsFixture();
  const data = dataFixture();
  const wishPrices = wishPricesFixture();
  const installed = installedFixture();
  const covers = coversFixture(library.api);
  const undos = new Map<string, Model>();
  let n = 0;
  const clone = (x: Model): Model => ({ ...x, queue: [...x.queue], reminders: { ...x.reminders }, alerts: { ...x.alerts } });
  const nameOf = (appid: string): string => {
    const view = render(m);
    const all = [...view.up_next.items, ...view.picks.slots.flatMap((s) => s.picks), ...(view.now.game ? [view.now.game] : [])];
    return all.find((g) => g.appid === appid)?.name ?? "That game";
  };
  const change = (edit: (next: Model) => void, toast = "Updated."): Promise<TonightChange> => {
    const token = `fixture-${++n}`;
    undos.set(token, clone(m));
    const next = clone(m);
    edit(next);
    m = next;
    return Promise.resolve({ view: render(m), toast, undo: token });
  };
  const status = () => Promise.resolve(liveStatus(m));
  const playGame = () => {
    m.live = "recording";
    return Promise.resolve({ launched: false, started: false, timer: true, confirm: null, problem: null, umu: null, message: "Recording the game.", status: liveStatus(m) });
  };
  const firstRun = firstRunFixture(playGame);
  const endLive = async (saved: boolean) => {
    if (m.live === "idle") return { ...(await status()), undo: null };
    const token = `fixture-${++n}`;
    undos.set(token, clone(m));
    m.live = "idle";
    m.saved = saved;
    return { ...(await status()), undo: token };
  };
  const setLive = (live: Live) => {
    m.live = live;
    return status();
  };
  return {
    platform: "fixture",
    onTrayAction: () => () => {},
    onLiveChanged: () => () => {},
    onFileDrag: () => () => {},
    loadLicenceFile: () => Promise.resolve(null),
    importDroppedLicence: () => Promise.resolve(null),
    getLiveStatus: status,
    play: playGame,
    playTimer: () => {
      m.live = "recording";
      return Promise.resolve({ launched: false, started: false, timer: true, confirm: null, problem: null, umu: null, message: "Recording the game.", status: liveStatus(m) });
    },
    playWithProton: () => {
      m.live = "recording";
      return Promise.resolve({ launched: true, started: true, timer: false, confirm: null, problem: null, umu: null, message: "Recording the game.", status: liveStatus(m) });
    },
    onLaunchFailed: () => () => {},
    ...launchSetupFixture(),
    ...launchersFixture(),
    ...protonFixture(),
    ...saveBackupFixture(),
    ...syncFixture(),
    ...pairingFixture(),
    ...phoneFixture(library.api),
    ...emulationFixture(),
    ...cloudFixture(),
    ...remotePlayFixture(),
    ...experimentalFixture(),
    playCloud: () => {
      m.live = "recording";
      return Promise.resolve({ launched: true, started: false, timer: true, confirm: null, problem: null, umu: null, message: "Recording the game.", status: liveStatus(m) });
    },
    livePause: () => setLive("paused"),
    liveResume: () => setLive("recording"),
    liveStop: () => endLive(true),
    liveDiscard: () => endLive(false),
    liveSwap: status,
    ...library.api,
    getGameCard: async (appid) => {
      const card = await library.api.getGameCard(appid);
      labelled(card.sessions?.days.flatMap((d) => d.sessions) ?? []);
      if (m.live !== "idle" || !card.header.live) return card;
      const status = card.actions.status_options.find((o) => o.status === card.header.status)?.label ?? card.header.status_label;
      return { ...card, header: { ...card.header, live: false, status_label: status }, actions: { ...card.actions, play: card.actions.play && { kind: "start", label: "Start session", icon: "play" } } };
    },
    ...placement.api,
    ...arrivals,
    ...fillHours.api,
    ...unmatched.api,
    ...choicesFixture(),
    ...year.api,
    ...rewind,
    ...settings.api,
    ...firstRun.api,
    setSteamCredentials: (apiKey, steamId) =>
      (steamKeysRefused() ? Promise.reject(new MothError({ code: "invalid", message: "Steam refused this key." })) : settings.api.setSteamCredentials(apiKey, steamId)).then((setup) => {
        firstRun.steamConnected();
        return setup;
      }),
    syncStore: (store) =>
      settings.api.syncStore(store).then((summary) => {
        if (store === "steam") firstRun.steamRefreshed();
        return summary;
      }),
    syncLibrary: () =>
      settings.api.syncLibrary().then((summary) => {
        firstRun.steamRefreshed();
        return summary;
      }),
    getComingBack: () => Promise.resolve(structuredClone(comingBackFixture(new URLSearchParams(globalThis.location?.search).get("coming")))),
    getPlatformHints: () => Promise.resolve({ deck: false, game_mode: false, on_battery: null, phone: fixturePhone() }),
    getShellPrefs: async () => ({ ...(await settings.api.getShellPrefs()), first_run_due: firstRun.due() }),
    replaySetup: async () => {
      await settings.api.replaySetup();
      firstRun.replay();
    },
    ...data.api,
    ...wishPrices.api,
    ...installed.api,
    ...covers.api,
    addManualGame: (name) => library.api.addGame(name, null, "library"),
    getCoverUrls: () => Promise.resolve(fixtureCoverUrls()),
    onCoversChanged: () => () => {},
    onCoversProgress: () => () => {},
    onDataChanged: () => () => {},
    onStoreConnected: () => () => {},
    onSyncProgress: firstRun.onProgress,
    saveShareImage: () => Promise.resolve({ saved: true, path: "/fixture/moth-share.png" }),
    shareShareImage: () => Promise.resolve("shared"),
    copyShareImage: () => Promise.resolve(),
    keepUndoTokens: () => Promise.resolve(),
    undo: (token) => {
      if (library.owns(token)) return library.undo(token);
      if (placement.owns(token)) return placement.undo(token);
      if (unmatched.owns(token)) return unmatched.undo(token);
      if (year.owns(token)) return year.undo(token);
      if (settings.owns(token)) return settings.undo(token);
      if (firstRun.owns(token)) return firstRun.undo(token);
      if (data.owns(token)) return data.undo(token);
      if (covers.owns(token)) return covers.undo(token);
      if (fillHours.owns(token)) return fillHours.undo(token);
      const before = undos.get(token);
      if (!before) return Promise.reject(new Error("Nothing to undo: that change is too old or was already undone."));
      undos.delete(token);
      m = before;
      return Promise.resolve();
    },
    getTonightView: () => Promise.resolve(render(m)),
    getComingUp: () => Promise.resolve(inLang<ComingUpView>("coming-up") ?? (structuredClone(comingUpFixture) as ComingUpView)),
    getUpcomingReleases: upcomingReleases,
    queueMove: (appid, toIndex) => {
      if (!m.queue.includes(appid)) return Promise.resolve({ view: render(m), toast: "", undo: "" });
      return change((x) => {
        const rest = x.queue.filter((a) => a !== appid);
        rest.splice(Math.min(toIndex, rest.length), 0, appid);
        x.queue = rest;
      });
    },
    queueAdd: (appid) => change((x) => void (x.queue.includes(appid) || x.queue.push(appid)), `${nameOf(appid)} added to the queue.`),
    queueRemove: (appid) => change((x) => void (x.queue = x.queue.filter((a) => a !== appid)), `${nameOf(appid)} removed from the queue.`),
    setGamesAtOnce: (count) => change((x) => void (x.lanes = Math.max(1, Math.min(4, Math.round(count))))),
    setPlanPin: () => change(() => undefined),
    setPlanDue: (_appid, due) => change((x) => void (x.late = due !== null)),
    ...savedViewsFixture(),
    getReleaseMoved: () =>
      Promise.resolve(
        typeof location !== "undefined" && new URLSearchParams(location.search).get("cardScene") === "release-moved"
          ? [{ appid: "1205520", title: "Pentiment", kind: "Release date moved", text: "Fable moved from 14 Oct to 5 Nov. Finish by moved with it.", source: "From Steam" }]
          : [],
      ),
    releaseMovedSeen: () => Promise.resolve(),
    setPlanDueRelease: (appid, release) => {
      library.setRelease(appid, release);
      return change((x) => void (x.late = release !== null));
    },
    setGoalBefore: () => change(() => undefined),
    setGoalHours: (hours) => change((x) => void (x.goal = clampGoal(hours))),
    previewPlan: (hours, lanes) => {
      const now = render(m);
      return Promise.resolve(structuredClone(paceOf(m, clampGoal(hours), Math.max(1, Math.min(4, Math.round(lanes))))?.plan ?? now.plan));
    },
    setNightReminder: (day, appid) => change((x) => void (x.reminders[day] = appid !== null)),
    setReleaseAlert: (appid, on) => change((x) => void (x.alerts[appid] = on)),
  };
}
