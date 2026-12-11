import type { MothApi } from "./MothApi";
import { tauriApi, tauriAvailable } from "./tauri";
import { shareReads } from "./shareReads";

export type { MothApi } from "./MothApi";
export { ApiContext, useApi } from "./context";

/** Tauri when present; in `npm run dev` without it, the in-memory fixture. Reads several parts ask for at once go out once. */
export async function detectApi(): Promise<MothApi> {
  if (tauriAvailable()) return shareReads(tauriApi);
  if (import.meta.env.DEV) (await import("./fixtureUxIdeas")).seedRecentChanges((await import("../shell/recentChangesState")).rememberChange);
  if (import.meta.env.DEV || import.meta.env.VITE_BENCH === "1") return shareReads(withLatency((await import("./fixturePageLoad")).withPageLoad((await import("./fixture")).fixtureApi())));
  return (await import("./unavailable")).unavailableApi;
}

/**
 * DEV only: `?latency=20` delays every fixture call by that many milliseconds, the way a real IPC round trip would, and records each
 * call as `[name, start, end]` (ms since navigation) in `window.__mothIpc` for `scripts/perf/startup.js`; `?latency=0` only records.
 */
function withLatency(api: MothApi): MothApi {
  const q = new URLSearchParams(location.search);
  if (!q.has("latency")) return api;
  const ms = Number(q.get("latency")) || 0;
  const trace: [string, number, number][] = ((window as unknown as { __mothIpc: [string, number, number][] }).__mothIpc = []);
  return new Proxy(api, {
    get(target, key, receiver) {
      const value = Reflect.get(target, key, receiver) as unknown;
      if (typeof value !== "function" || /^on[A-Z]/.test(String(key))) return value;
      return (...args: unknown[]) => {
        const start = performance.now();
        const call = () => (value as (...a: unknown[]) => unknown).apply(target, args);
        const wait = ms > 0 ? new Promise((resolve) => setTimeout(resolve, ms)) : Promise.resolve();
        return wait.then(call).finally(() => trace.push([String(key), start, performance.now()]));
      };
    },
  });
}
