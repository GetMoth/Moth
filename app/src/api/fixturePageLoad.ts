import type { SyncProgress } from "../bindings/SyncProgress";
import type { SyncSummary } from "../bindings/SyncSummary";
import type { MothApi } from "./MothApi";

const PAGE_READS = new Set(["getLibraryView", "getTonightView", "getYearView"]);
const STEPS: Array<[number, SyncProgress]> = [
  [400, { store: "all", phase: "library", done: 0, total: 0, text: "Reading your stores", chip: "Refreshing…", line: ["Reading your games"] }],
  [2500, { store: "steam", phase: "library", done: 412, total: 0, text: "Reading Steam", chip: "Refreshing…", line: ["", "412", " games read from Steam"] }],
  ...Array.from({ length: 30 }, (_, i): [number, SyncProgress] => {
    const done = Math.round(((i + 1) / 30) * 412);
    return [4000 + i * 900, { store: "steam", phase: "art", done, total: 412, text: "Art", chip: "Refreshing…", line: ["", String(done), " / ", "412", " covers stored"] }];
  }),
];

/**
 * DEV only: `?pageload=stuck` keeps the Library, Plan and Stats reads waiting, `failed` makes them fail, and `import` keeps them
 * waiting while a Refresh started from the app sends a scripted import's progress (Steam's games, then its covers).
 */
export function withPageLoad(api: MothApi): MothApi {
  const mode = new URLSearchParams(location.search).get("pageload");
  if (!mode) return api;
  const listeners = new Set<(p: SyncProgress) => void>();
  const scripted = (summary: () => Promise<SyncSummary>) => () =>
    new Promise<SyncSummary>((resolve) => {
      for (const [at, p] of STEPS) setTimeout(() => listeners.forEach((cb) => cb(p)), at);
      setTimeout(() => void summary().then(resolve), 60_000);
    });
  return new Proxy(api, {
    get(target, key, receiver) {
      const value = Reflect.get(target, key, receiver) as unknown;
      if (key === "onSyncProgress")
        return (cb: (p: SyncProgress) => void) => {
          listeners.add(cb);
          const off = target.onSyncProgress(cb);
          return () => {
            listeners.delete(cb);
            off();
          };
        };
      if (mode === "import" && (key === "syncLibrary" || key === "syncStore")) return scripted(() => target.syncLibrary());
      if (typeof key === "string" && PAGE_READS.has(key)) return () => (mode === "failed" ? Promise.reject(new Error("Moth's data file didn't answer.")) : new Promise(() => undefined));
      return value;
    },
  });
}
