import type { LicenceInfo } from "../bindings/LicenceInfo";
import type { PermissionAnswer } from "../bindings/PermissionAnswer";
import type { PermissionView } from "../bindings/PermissionView";
import type { PublicPageView } from "../bindings/PublicPageView";
import type { SettingsView } from "../bindings/SettingsView";
import type { StoreChange } from "../bindings/StoreChange";
import type { KeyStoreSetup } from "../bindings/KeyStoreSetup";
import type { SteamSetup } from "../bindings/SteamSetup";
import type { CrashOffer } from "../bindings/CrashOffer";
import type { SendOutcome } from "../bindings/SendOutcome";
import type { SentPreview } from "../bindings/SentPreview";
import type { AutoReportsView } from "../bindings/AutoReportsView";
import type { CheckView } from "../bindings/CheckView";
import type { TestingView } from "../bindings/TestingView";
import type { ProblemsView } from "../bindings/ProblemsView";
import type { RepairBanner } from "../bindings/RepairBanner";
import type { UpdateView } from "../bindings/UpdateView";
import type { ReleaseNotes } from "../bindings/ReleaseNotes";
import type { ReportPreview } from "../bindings/ReportPreview";
import type { SyncSummary } from "../bindings/SyncSummary";
import type { MothApi } from "./MothApi";

/**
 * The Phase 10 half of the dev fixture. Every view is one
 * `moth_core::{settings_view, profile, support, public_page,
 * permission}` generated (fixtures/settings/*.json, written by moth-core's
 * `fixture_settings` test), so no label or rule lives here. Mutations only flip
 * `on` flags on those views or switch between generated scenes. Start scenes:
 * `?scene=settings-denied|settings-differ`,
 * `public-page-private|public-page-no-handle`. Only imported behind
 * `import.meta.env.DEV`.
 */

import { inLang } from "./fixtureLang";
const files = import.meta.glob<unknown>("./fixtures/settings/*.json", { eager: true, import: "default" });

function load<T>(name: string): T {
  const found = (name === "settings" || name === "settings-phone" || name === "check-view" ? inLang<unknown>(name) : null) ?? files[`./fixtures/settings/${name}.json`];
  if (!found) throw new Error(`fixture scene settings/${name} is missing; run moth-core's tests`);
  return structuredClone(found) as T;
}

function sceneParam(): string | null {
  return typeof location === "undefined" ? null : new URLSearchParams(location.search).get("scene");
}

/** A dev sample shaped like a sectioned release, for previewing the What's new dialog; not shipped notes. */
const SAMPLE_SECTIONS: NonNullable<ReleaseNotes["sections"]> = [
  { title: "New theme: Reef", theme: "reef", changes: ["A clear, sunlit sea for your library: teal and coral, moving light, and reef fish round the game you're playing.", "Part of the paid theme pack. Try it on in Settings > Look."] },
  { title: "Steam", changes: ["The Steam key dialog walks you through getting a key, step by step.", "Steam asks you to reconnect when the saved key stops working, and says why."] },
  { title: "Game lengths", changes: ["Games with no length say why, and you can type the main-story hours yourself or add an IGDB key.", "The Plan says how many queued games have no length and helps you fill them in."] },
  { title: "Layout and themes", changes: ["On desktop, panels can be resized again from their right and bottom edges.", "Settings no longer draws boxes and decorations over text in any theme.", "The theme picker no longer shows a scroll bar over the theme names."] },
  { title: "First run", changes: ["First run fills the screen with your covers and shows a real progress bar while they arrive."] },
];

function sampleWhatsNew(): ReleaseNotes | null {
  const want = typeof location === "undefined" ? null : new URLSearchParams(location.search).get("whatsnew");
  if (want !== "1" && want !== "flat") return null;
  const notes: ReleaseNotes = { version: "0.1.1", date: "2026-12-05", summary: "Easier Steam setup, honest game lengths, and a livelier first run.", changes: SAMPLE_SECTIONS.flatMap((s) => s.changes) };
  return want === "1" ? { ...notes, sections: SAMPLE_SECTIONS } : notes;
}

const SAMPLE_UPDATE: UpdateView = {
  status: "up_to_date",
  current: "0.1.0",
  latest: null,
  title: "Moth 0.1.0 is up to date",
  sub: "Looked for updates just now.",
  check_label: "Look for updates",
  install_label: null,
  notes: null,
  notes_heading: "What's new",
  auto_check: true,
  count_me: true,
  count_note_seen: !(typeof location !== "undefined" && new URLSearchParams(location.search).get("scene") === "count-note"),
  auto_check_label: "Look for updates automatically",
  checked_line: "Looked for updates today, 09:12",
  inbox: null,
  sync_strip: null,
  auto_check_sub: "Looks on getmoth.app once a day for a new version. Installs only when you press Update.",
};

/** `?scene=update-ready` shows the Moth 0.4 inbox item; `?scene=sync-strip` the compatibility strip on the device that has to update, `?scene=sync-strip-peer` on the newer one (fixtured: no release feed is live yet). */
function sampleUpdate(): UpdateView {
  const scene = sceneParam();
  if (scene === "update-ready") {
    return { ...SAMPLE_UPDATE, status: "available", latest: "0.4.0", inbox: { retry: false, title: "Moth 0.4 is ready", sub: "Faster sync, a calmer Settings and fixes.", download: "Download", later: "Later" } };
  }
  if (scene === "sync-strip") return { ...SAMPLE_UPDATE, sync_strip: { text: "Update Moth to keep syncing with Steam Deck", sub: "Nothing is lost. What this Moth can't read yet waits until it's updated.", action: "Update Moth", update_here: true } };
  if (scene === "sync-strip-peer") return { ...SAMPLE_UPDATE, sync_strip: { text: "Steam Deck needs an update", sub: "Update Moth on that device to keep syncing with it.", action: null, update_here: false } };
  return SAMPLE_UPDATE;
}

type Api = Pick<
  MothApi,
  | "getSettingsView"
  | "setSetting"
  | "setDisplayName"
  | "setHandle"
  | "openLink"
  | "importLicence"
  | "listLicences"
  | "importThemePack"
  | "themePack"
  | "downloadThemePacks"
  | "deferUpdate"
  | "getCountRequest"
  | "answerCount"
  | "chooseAvatar"
  | "clearAvatar"
  | "getShellPrefs"
  | "uiCopy"
  | "setDeviceLocale"
  | "getDataCopyNotice"
  | "getHltbNotice"
  | "dismissDataCopyNotice"
  | "getStarNudge"
  | "starStart"
  | "starStatus"
  | "starCancel"
  | "dismissStarNudge"
  | "getWatcherNotice"
  | "restartWatcher"
  | "openSupportLink"
  | "recordProblem"
  | "getRepairBanner"
  | "getProblemsView"
  | "buildReportPreview"
  | "saveReportToFile"
  | "sendReport"
  | "getAutoReportsView"
  | "getSentReportPreview"
  | "saveSentReportToFile"
  | "clearReportHistory"
  | "getCrashOffer"
  | "getUpdateView"
  | "checkForUpdate"
  | "installUpdate"
  | "getWhatsNew"
  | "dismissWhatsNew"
  | "takeUpdateNotice"
  | "onUpdateFailed"
  | "openReportIssue"
  | "confirmAutoReports"
  | "getSelfCheckView"
  | "runSelfCheck"
  | "exportDeveloperBundle"
  | "getTestingView"
  | "setDeveloperTools"
  | "setTestLabel"
  | "markTest"
  | "answerCrashOffer"
  | "openFeatureRequest"
  | "getLongSessions"
  | "keepLongSession"
  | "setTonightBudget"
  | "getPublicPageView"
  | "replaySetup"
  | "getPermissionView"
  | "answerNotificationPermission"
  | "getStoreLoginUrl"
  | "openStoreLogin"
  | "connectStore"
  | "storeLoginStart"
  | "storeLoginCancel"
  | "disconnectStore"
  | "setSteamCredentials"
  | "getSteamSetup"
  | "getSgdbKeySaved"
  | "setSgdbKey"
  | "clearSgdbKey"
  | "getIgdbKeySaved"
  | "setIgdbKey"
  | "clearIgdbKey"
  | "setStoreKey"
  | "getStoreSetup"
  | "syncLibrary"
  | "syncStore"
  | "cancelSync"
>;

/** `?scene=problems-fixed|problems-empty` swap the Help list; `?scene=send-offline|send-too-large|send-rate-limited|send-failed|send-with-id` pick what Send answers. */
const PROBLEM_SCENES: Record<string, string> = { "problems-fixed": "problems-view-fixed", "problems-empty": "problems-view-empty" };
const SEND_SCENES: Record<string, string> = {
  "send-offline": "send-result-offline",
  "send-too-large": "send-result-too-large",
  "send-rate-limited": "send-result-rate-limited",
  "send-failed": "send-result-failed",
  "send-with-id": "send-result-sent-with-id",
};
const STEAM_SCENES: Record<string, string> = { "steam-private": "steam-setup-private", "steam-reconnect": "steam-setup-reconnect" };
const SETTINGS_SCENES = ["settings", "settings-denied", "settings-differ", "settings-phone"];

/** The browser preview stands in for the Android build with `?platform=android`, or below 720px when no `?platform=` is given; `?platform=desktop` keeps a narrow window a desktop. */
export function fixturePhone(): boolean {
  const platform = typeof location === "undefined" ? null : new URLSearchParams(location.search).get("platform");
  if (platform) return platform === "android";
  return typeof window !== "undefined" && window.innerWidth < 720;
}
/** A synthetic 1x1 picture standing in for the one the native dialog would pick. */
const SAMPLE_PICTURE = "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==";

function flip(view: SettingsView, key: string, value: string) {
  for (const group of view.groups) {
    for (const row of group.rows) if (row.key === key) for (const o of row.options) o.on = o.value === value;
  }
  for (const t of view.share.toggles) if (t.key === key) t.on = value === "on";
  const d = view.display;
  if (key === "reduce_motion") d.reduce_motion = value === "on";
  if (key === "high_contrast") d.high_contrast = value === "on";
  if (key === "show_covers") d.show_covers = value === "on";
  if (key === "lit_by_play") d.lit_by_play = value === "on";
  if (key === "screen") d.screen = value;
  if (key === "theme") d.theme = value;
  if (key === "text_scale") d.text_scale = Number(value);
  if (key === "effects") d.effects = value;
  if (key === "button_prompts") d.button_prompts = value;
}

function setConnected(view: SettingsView, id: string, connected: boolean) {
  const row = view.stores.rows.find((r) => r.id === id);
  if (!row) return;
  row.connected = connected;
  row.sub = connected ? "0 games · refreshed just now" : "Not connected";
  row.health = connected ? { label: "Up to date", tone: "good" } : null;
  row.line = row.line && (connected
    ? { state: "connected", icon: "check-circle", tone: "good", text: "0 games · Refreshed just now", action: null, sync_now: false, why: null, inbox: null }
    : { state: "not_connected", icon: null, tone: "plain", text: "Not connected", action: null, sync_now: false, why: null, inbox: null });
  const keyAction = ["steam", "itch", "xbox"].includes(id) ? [{ kind: "change_key" as const, label: "Change key" }] : [];
  const pause = row.experimental ? [{ kind: "turn_off" as const, label: "Stop refreshing" }] : [];
  row.actions = connected ? [{ kind: "sync", label: `Refresh ${row.name}` }, ...keyAction, ...pause, { kind: "disconnect", label: "Disconnect" }] : [...pause, { kind: "connect", label: "Connect" }];
}

/** `?scene=packs`: a member whose Void pack is format 1, CRT's is newer than this app, Polar's fails its signature and Reef's won't open. */
const PACK_SCENE: LicenceInfo = { kind: "member", holder: "Mira Kovač", until: "2027-03-12", themes: ["all"], packs: ["void", "crt", "polar", "reef", "arctic"], pack_status: ["outdated", "newer", "unverified", "refused", "ready"] };

const LICENCE_STATUS: Record<string, string | null> = { owned: null, locked: "Supporter theme", ending: "Ends on 22 Nov", expired: "Expired on 8 Nov. Renew to use it again" };

/** `?licence=owned|locked|ending|expired` gives Void that licence state, until moth-core reports real ones. */
function licenceScene(view: SettingsView) {
  const state = typeof location === "undefined" ? null : new URLSearchParams(location.search).get("licence");
  if (!state || !(state in LICENCE_STATUS)) return;
  for (const row of view.groups.flatMap((g) => g.rows)) {
    if (row.key !== "theme") continue;
    for (const o of row.options) {
      if (o.value === "void") Object.assign(o, { licence: { state, date: state === "ending" ? "2026-11-22" : state === "expired" ? "2026-11-08" : null }, status: LICENCE_STATUS[state] });
      if (o.value === "void" && (state === "locked" || state === "expired") && o.on) {
        o.on = false;
        const night = row.options.find((x) => x.value === "night");
        if (night) night.on = true;
      }
    }
  }
}

export function settingsFixture(): { api: Api; owns(token: string): boolean; undo(token: string): Promise<void> } {
  const wanted = sceneParam();
  let kept = false;
  let sgdbKeySaved = false;
  let igdbKeySaved = false;
  let settings = load<SettingsView>(wanted && SETTINGS_SCENES.includes(wanted) ? wanted : fixturePhone() ? "settings-phone" : "settings");
  licenceScene(settings);
  const themeParam = typeof location === "undefined" ? null : new URLSearchParams(location.search).get("theme");
  if (themeParam) settings.display.theme = themeParam;
  const effectsParam = typeof location === "undefined" ? null : new URLSearchParams(location.search).get("effects");
  if (effectsParam) flip(settings, "effects", effectsParam);
  if (typeof location !== "undefined" && new URLSearchParams(location.search).get("hc")) settings.display.high_contrast = true;
  let onboardingDone = true;
  let autoReportsOn = false;
  let historyCleared = false;
  const testing = load<TestingView>("testing");
  const publicScene = wanted === "public-page-private" || wanted === "public-page-no-handle" ? wanted : "public-page";
  const undos = new Map<string, SettingsView>();
  let n = 0;
  const remember = () => {
    const token = `settings-${++n}`;
    undos.set(token, structuredClone(settings));
    return token;
  };
  const change = (toast: string, edit: () => void) => {
    const undo = remember();
    edit();
    return Promise.resolve({ view: structuredClone(settings), toast, undo });
  };
  const api: Api = {
    getSettingsView: () => Promise.resolve(structuredClone(settings)),
    setSetting: (key, value) => change("Saved.", () => flip(settings, key, value)),
    setDisplayName: (name) => change("Saved.", () => void (settings.profile.name.value = name.trim())),
    setHandle: (handle) => change("Handle saved.", () => void (settings.profile.handle_field.value = handle.trim())),
    openLink: () => Promise.resolve(),
    listLicences: () => Promise.resolve(sceneParam() === "packs" ? [PACK_SCENE] : []),
    importThemePack: () => Promise.reject(new Error("Not a Moth theme pack.")),
    themePack: () => Promise.resolve(null),
    downloadThemePacks: () => Promise.resolve({ added: [], failed: [], message: null }),
    importLicence: () => Promise.reject(new Error("Not a Moth key. Paste the whole text from the email.")),
    deferUpdate: () => Promise.resolve(),
    getCountRequest: () => Promise.resolve(SAMPLE_UPDATE.count_me ? "https://updates.getmoth.app/v1/manifest.json?p=appimage&d=1&w=1&m=1&n=0&g=2" : null),
    answerCount: (on) => {
      SAMPLE_UPDATE.count_me = on;
      SAMPLE_UPDATE.count_note_seen = true;
      return Promise.resolve();
    },
    chooseAvatar: () => change("Profile picture changed.", () => void (settings.profile.avatar_url = SAMPLE_PICTURE)),
    clearAvatar: () => change("Profile picture removed.", () => void (settings.profile.avatar_url = null)),
    getShellPrefs: () => Promise.resolve({ display: structuredClone(settings.display), onboarding_done: onboardingDone, first_run_due: false, language: "en", rtl: false }),
    uiCopy: () => Promise.resolve({}),
    setDeviceLocale: () => Promise.resolve(),
    getDataCopyNotice: () => Promise.resolve(null),
    getHltbNotice: () => Promise.resolve(null),
    dismissDataCopyNotice: () => Promise.resolve(),
    getStarNudge: () => Promise.resolve(sceneParam()?.startsWith("star") ? { show: true, available: true } : { show: false, available: false }),
    starStart: () => Promise.resolve({ state: "waiting", user_code: "WDJB-MJHT", verification_uri: "https://github.com/login/device", expires_in: 900 }),
    starStatus: () => {
      const end = sceneParam()?.match(/^star-(done|expired|denied|refused|offline)$/)?.[1] as "done" | "expired" | "denied" | "refused" | "offline" | undefined;
      return Promise.resolve(end ? { state: end } : { state: "idle" });
    },
    starCancel: () => Promise.resolve(),
    dismissStarNudge: () => Promise.resolve(),
    getWatcherNotice: () => Promise.resolve(null),
    restartWatcher: () => Promise.resolve(null),
    openSupportLink: () => Promise.resolve(),
    recordProblem: () => Promise.resolve(),
    getUpdateView: () => Promise.resolve(sampleUpdate()),
    checkForUpdate: () => Promise.resolve(sampleUpdate()),
    installUpdate: () => Promise.resolve({ toast: "Updated. Restart Moth to use the new version.", quitting: false, restart_pending: true }),
    getWhatsNew: () => Promise.resolve(sampleWhatsNew()),
    dismissWhatsNew: () => Promise.resolve(),
    takeUpdateNotice: () => Promise.resolve(null),
    onUpdateFailed: () => () => {},
    getRepairBanner: () => Promise.resolve(sceneParam() === "repair" ? load<RepairBanner>("repair-banner") : null),
    getProblemsView: () => Promise.resolve(load<ProblemsView>(PROBLEM_SCENES[sceneParam() ?? ""] ?? "problems-view")),
    buildReportPreview: (note, problem) => {
      const preview = load<ReportPreview>(problem === "crash" ? "send-report-crash" : problem ? "send-report" : "send-report-manual");
      if (!note) return Promise.resolve(preview);
      return Promise.resolve({ ...preview, sections: preview.sections.map((s) => (s.id === "summary" ? { ...s, lines: [...s.lines, `note: ${note}`], count: `${s.lines.length + 1} lines` } : s)) });
    },
    saveReportToFile: () => Promise.resolve("Report saved to /home/mira/moth-report-2026-10-22.txt."),
    sendReport: () => Promise.resolve(load<SendOutcome>(SEND_SCENES[sceneParam() ?? ""] ?? "send-result-sent")),
    openReportIssue: () => Promise.resolve(),
    getAutoReportsView: () => {
      const view = load<AutoReportsView>("auto-reports");
      view.enabled = autoReportsOn;
      view.confirmed = autoReportsOn;
      if (historyCleared) view.history = [];
      return Promise.resolve(view);
    },
    getSentReportPreview: () => Promise.resolve(load<SentPreview>("sent-preview")),
    saveSentReportToFile: () => Promise.resolve("Report saved to /home/mira/moth-report-2026-10-22.txt."),
    getSelfCheckView: () => Promise.resolve(load<CheckView>("check-view")),
    runSelfCheck: () => Promise.resolve(load<CheckView>("check-view")),
    exportDeveloperBundle: () => Promise.resolve("Developer export saved to /home/mira/moth-dev-1a2b-linux-20261022-0930.zip."),
    getTestingView: () => Promise.resolve(structuredClone(testing)),
    setDeveloperTools: (on) => {
      testing.developer = on;
      if (!on) testing.label = null;
      return Promise.resolve(structuredClone(testing));
    },
    setTestLabel: (label) => {
      testing.label = label.trim().slice(0, testing.label_max) || null;
      return Promise.resolve(structuredClone(testing));
    },
    markTest: () => Promise.resolve(),
    confirmAutoReports: () => {
      autoReportsOn = true;
      return Promise.resolve();
    },
    clearReportHistory: () => {
      historyCleared = true;
      return Promise.resolve();
    },
    getCrashOffer: () => Promise.resolve(sceneParam() === "crash" ? load<CrashOffer>("crash-offer") : null),
    answerCrashOffer: () => Promise.resolve(),
    openFeatureRequest: () => Promise.resolve(),
    getLongSessions: () => Promise.resolve(kept ? [] : [{ id: 1, start: "2026-10-14T20:00:00+02:00", title: "Was all of that play?", sub: "Hollow Knight · 9h 12m on Wed 14 Oct", keep: "Keep it", review: "Fix in Stats" }]),
    setTonightBudget: () => Promise.resolve(),
    keepLongSession: () => {
      kept = true;
      return Promise.resolve();
    },
    getPublicPageView: () => Promise.resolve(load<PublicPageView>(publicScene)),
    replaySetup: () => {
      onboardingDone = false;
      return Promise.resolve();
    },
    getPermissionView: (request) => Promise.resolve(load<PermissionView>(request.kind === "release" ? "permission-release" : "permission-settings")),
    getStoreLoginUrl: (store) => Promise.resolve({ url: `https://login.example.invalid/${store}` }),
    openStoreLogin: () => Promise.resolve(),
    storeLoginStart: () => Promise.reject(new Error("The sign-in window needs the Moth app.")),
    storeLoginCancel: () => Promise.resolve(),
    connectStore: (store, code) => {
      if (!code.trim()) return Promise.reject(new Error("Paste the code from the sign-in page."));
      setConnected(settings, store, true);
      return Promise.resolve();
    },
    disconnectStore: (store) => {
      setConnected(settings, store, false);
      const toasts = load<Record<string, string>>("disconnect-toasts");
      return Promise.resolve<StoreChange>({ view: structuredClone(settings), toast: toasts[store] ?? "Disconnected." });
    },
    getSgdbKeySaved: () => Promise.resolve(sgdbKeySaved),
    setSgdbKey: () => {
      sgdbKeySaved = true;
      return Promise.resolve(true);
    },
    clearSgdbKey: () => {
      sgdbKeySaved = false;
      return Promise.resolve(false);
    },
    getIgdbKeySaved: () => Promise.resolve(igdbKeySaved),
    setIgdbKey: () => {
      igdbKeySaved = true;
      return Promise.resolve(true);
    },
    clearIgdbKey: () => {
      igdbKeySaved = false;
      return Promise.resolve(false);
    },
    getSteamSetup: () => Promise.resolve(load<SteamSetup>(STEAM_SCENES[sceneParam() ?? ""] ?? (settings.stores.rows.find((r) => r.id === "steam")?.connected ? "steam-setup" : "steam-setup-idle"))),
    setSteamCredentials: () => {
      setConnected(settings, "steam", true);
      return Promise.resolve(load<SteamSetup>("steam-setup"));
    },
    getStoreSetup: (store) => Promise.resolve(load<KeyStoreSetup>(`key-setup-${store}${settings.stores.rows.find((r) => r.id === store)?.connected ? "" : "-idle"}`)),
    setStoreKey: (store, key) => {
      if (!key.trim()) return Promise.reject(new Error("That does not look like a key."));
      setConnected(settings, store, true);
      return Promise.resolve(load<KeyStoreSetup>(`key-setup-${store}`));
    },
    syncLibrary: () => Promise.resolve(load<SyncSummary>("sync-summary")),
    syncStore: () => Promise.resolve(load<SyncSummary>("sync-summary")),
    cancelSync: () => Promise.resolve(false),
    answerNotificationPermission: () => Promise.resolve<PermissionAnswer>({ state: "granted", toast: "Notifications are on." }),
  };
  return {
    api,
    owns: (token) => undos.has(token),
    undo: (token) => {
      const before = undos.get(token);
      if (!before) return Promise.reject(new Error("Nothing to undo: that change is too old or was already undone."));
      undos.delete(token);
      settings = before;
      return Promise.resolve();
    },
  };
}
