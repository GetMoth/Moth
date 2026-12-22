import type { DeviceSyncOutcome } from "../bindings/DeviceSyncOutcome";
import type { DecisionRow } from "../bindings/DecisionRow";
import type { DecisionsView } from "../bindings/DecisionsView";
import type { SyncStatusView } from "../bindings/SyncStatusView";
import type { SyncView } from "../bindings/SyncView";
import type { SyncFailureView } from "../bindings/SyncFailureView";
import type { MothApi } from "./MothApi";
import failures from "./fixtures/sync-failures.json";
import { inLang } from "./fixtureLang";
import { lastSyncProblems } from "./fixtureUxIdeas";

const CODE = "0a1b2c3d-4e5f6a7b-8c9d0e1f-2a3b4c5d-6e7f8091-a2b3c4d5-e6f70819-2a3b4c5d";

function scene(): string | null {
  return typeof location === "undefined" ? null : new URLSearchParams(location.search).get("scene");
}

/** `?syncfail=1` makes Sync now report every failed step; `?syncfail=reach|send|receive|merge` reports just that one. */
function failedSteps(): SyncFailureView[] {
  const wanted = typeof location === "undefined" ? null : new URLSearchParams(location.search).get("syncfail");
  const all = failures as SyncFailureView[];
  if (wanted === "problems") return lastSyncProblems()?.failures ?? [];
  return wanted === null ? [] : all.filter((f) => wanted === "1" || wanted === "all" || f.step === wanted);
}

const english = import.meta.glob<SyncStatusView>("./fixtures/sync-status/*.json", { eager: true, import: "default" });

/** The Sync status view moth-core's `write_sync_status_fixtures` built for `frame`, in the `?lang=` language when there is one. */
function frameView(frame: string): SyncStatusView {
  const view = inLang<SyncStatusView>(`sync-status-${frame}`) ?? english[`./fixtures/sync-status/${frame}.json`] ?? english["./fixtures/sync-status/ok.json"]!;
  return structuredClone(view);
}

function row(key: string, parts: Partial<DecisionRow> & { title: string; covers: string[] }): DecisionRow {
  return {
    key,
    sides: [],
    chip: null,
    suggest_merge: false,
    diff: "",
    keeps: null,
    can_merge: true,
    merge_label: "Merge into one session",
    keep_label: "Keep both",
    remove: null,
    offline: null,
    ...parts,
  };
}

function sampleRows(): DecisionRow[] {
  return [
    row("da:4|db:9", {
      title: "Session \u00b7 Hades \u00b7 14 Oct, 21:02",
      covers: ["1145360"],
      sides: [
        { event_id: "da:4", device: "Mira's PC", appid: "1145360", game: "Hades", length: "1h 20m" },
        { event_id: "db:9", device: "Mira's phone", appid: "1145360", game: "Hades", length: "1h 5m" },
      ],
      chip: "Suggested: merge",
      suggest_merge: true,
      diff: "Mira's PC says 1h 20m. Mira's phone says 1h 5m.",
      keeps: "Merging keeps the 1h 20m from Mira's PC.",
    }),
    row("da:7|db:12", {
      title: "Session \u00b7 Silksong \u00b7 15 Oct, 21:00",
      covers: ["1030300"],
      sides: [
        { event_id: "da:7", device: "Mira's PC", appid: "1030300", game: "Silksong", length: "40m" },
        { event_id: "db:12", device: "Mira's phone", appid: "1030300", game: "Silksong", length: "2h 10m" },
      ],
      chip: "Suggested: keep both",
      diff: "The lengths are far apart.",
      keeps: "Merging keeps the 40m from Mira's PC.",
    }),
    row("da:8|db:13", {
      title: "Session \u00b7 16 Oct, 19:30",
      covers: ["2379780", "504230"],
      sides: [
        { event_id: "da:8", device: "Mira's PC", appid: "2379780", game: "Balatro", length: "45m" },
        { event_id: "db:13", device: "Mira's phone", appid: "504230", game: "Celeste", length: "50m" },
      ],
      diff: "Two different games started at the same moment.",
      keeps: "Different games can't be merged.",
      can_merge: false,
      remove: {
        label: "Remove one",
        title: "Remove which session?",
        note: "It is deleted on every device.",
        options: [
          { event_id: "da:8", device: "Mira's PC", text: "Balatro \u00b7 45m" },
          { event_id: "db:13", device: "Mira's phone", text: "Celeste \u00b7 50m" },
        ],
      },
    }),
    row("da:9|db:14|dc:2", {
      title: "Session \u00b7 Hollow Knight \u00b7 17 Oct, 20:00",
      covers: ["367520"],
      sides: [
        { event_id: "da:9", device: "Mira's PC", appid: "367520", game: "Hollow Knight", length: "1h" },
        { event_id: "db:14", device: "Mira's phone", appid: "367520", game: "Hollow Knight", length: "1h" },
        { event_id: "dc:2", device: "Steam Deck", appid: "367520", game: "Hollow Knight", length: "58m" },
      ],
      chip: "Suggested: merge",
      suggest_merge: true,
      diff: "Three devices recorded this moment.",
      keeps: "Merging keeps the 1h from Mira's PC.",
      merge_label: "Merge all into one",
      keep_label: "Keep all",
    }),
  ];
}

const DECISION_TEXT = { heading: "Needs your decision", intro: "Two devices recorded the same moment. Choose what to keep.", done: "Done. Both devices will get this.", empty: "Nothing needs your decision." };

export function syncFixture(): Pick<MothApi, "getSyncView" | "pickSyncFolder" | "clearSyncFolder" | "setSyncNetwork" | "connectDrive" | "disconnectDrive" | "syncDevicesNow" | "showSyncCode" | "enterSyncCode" | "rotateSyncCode" | "getSessionTwins" | "resolveSessionTwins" | "mergeIdenticalTwins" | "getSyncStatus" | "renameSyncDevice" | "forgetSyncDevice" | "syncUseDetectedFolder" | "syncNetworkToggle" | "askSyncResend"> {
  const wanted = scene();
  const frameName = wanted?.startsWith("sync-") ? wanted.slice(5) : "ok";
  const base = frameView(frameName);
  const translated = inLang<DecisionsView>("decisions");
  const text = translated ?? DECISION_TEXT;
  let rows = wanted === "decisions-empty" ? [] : (translated?.rows ?? sampleRows());
  let devices = base.devices;
  let network = base.ways.network.on;
  let chosen = false;
  let problems = lastSyncProblems();
  let code = CODE;
  const viewOf = (): DecisionsView => ({ heading: text.heading, intro: text.intro, done: text.done, empty: text.empty, rows: structuredClone(rows), merge_all: null });
  const statusOf = (): SyncStatusView => ({
    ...base,
    devices: structuredClone(devices),
    decisions: rows.length,
    last_problems: problems,
    ways: {
      ...base.ways,
      network: network === base.ways.network.on ? base.ways.network : frameView(network ? "ok" : "network-off").ways.network,
      folder: chosen ? frameView("ok").ways.folder : base.ways.folder,
    },
  });
  const view: SyncView = { folder: null, lan_listening: false, lan_peers: [], drive_available: true, drive_connected: false, drive_locked: false };
  const copy = () => Promise.resolve(structuredClone(view));
  return {
    getSyncStatus: () => Promise.resolve(statusOf()),
    renameSyncDevice: (id, name) => {
      if (!name.trim()) return Promise.reject(new Error("A device needs a name."));
      devices = devices.map((d) => (d.id === id || (id === "this" && d.this_device) ? { ...d, name: name.trim() } : d));
      return Promise.resolve(statusOf());
    },
    forgetSyncDevice: (id, rotate) => {
      if (rotate) code = `${CODE.slice(0, -4)}9Z9Z`;
      devices = devices.filter((d) => d.id !== id);
      return Promise.resolve(statusOf());
    },
    syncUseDetectedFolder: () => {
      chosen = true;
      return Promise.resolve(statusOf());
    },
    syncNetworkToggle: (on) => {
      network = on;
      return Promise.resolve(statusOf());
    },
    getSyncView: copy,
    pickSyncFolder: () => {
      view.folder = "/home/mira/Dropbox/Moth";
      return copy();
    },
    clearSyncFolder: () => {
      view.folder = null;
      return copy();
    },
    setSyncNetwork: (listen, peers) => {
      if (peers.some((p) => p.includes(" "))) return Promise.reject(new Error(`${peers.find((p) => p.includes(" "))} is not an address`));
      view.lan_listening = listen;
      view.lan_peers = peers;
      return copy();
    },
    connectDrive: () => {
      view.drive_connected = true;
      return copy();
    },
    disconnectDrive: () => {
      view.drive_connected = false;
      return copy();
    },
    syncDevicesNow: () => {
      const failed = failedSteps();
      if (failed.length === 0) problems = null;
      return Promise.resolve<DeviceSyncOutcome>({ exported: 0, imported: 0, rejected: 0, problems: failed.map((f) => `${f.via_label}: ${f.text}`), failures: failed });
    },
    getSessionTwins: () => Promise.resolve(viewOf()),
    resolveSessionTwins: (members, choice, remove) => {
      if (choice === "remove" && !remove) return Promise.reject(new Error("Choose which session to remove."));
      rows = rows.filter((r) => r.key !== members.join("|"));
      return Promise.resolve();
    },
    mergeIdenticalTwins: () => {
      const before = rows.length;
      rows = rows.filter((r) => !(r.suggest_merge && r.can_merge));
      return Promise.resolve(before === rows.length ? "Nothing was merged." : `Merged ${before - rows.length} pairs into single sessions.`);
    },
    askSyncResend: (device) => {
      const name = devices.find((d) => d.id === device)?.name ?? device;
      return Promise.resolve(`Asked ${name} to send again. Moth syncs when it answers.`);
    },
    showSyncCode: () => Promise.resolve(code),
    enterSyncCode: (next) => (next.trim().length < 8 ? Promise.reject(new Error("That code is not valid.")) : Promise.resolve()),
    rotateSyncCode: () => {
      code = `${CODE.slice(0, -4)}9Z9Z`;
      return Promise.resolve(code);
    },
  };
}
