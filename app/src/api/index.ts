import type { MothApi } from "./MothApi";
import { tauriApi, tauriAvailable } from "./tauri";
import { unavailableApi } from "./unavailable";

export type { MothApi } from "./MothApi";
export { ApiContext, useApi } from "./context";

/** Tauri when present; in `npm run dev` without it, the in-memory fixture. */
export async function detectApi(): Promise<MothApi> {
  if (tauriAvailable()) return tauriApi;
  if (import.meta.env.DEV) return withLatency((await import("./fixture")).fixtureApi());
  return unavailableApi;
}

/** DEV only: `?latency=20` delays every fixture call by that many milliseconds, the way a real IPC round trip would. */
function withLatency(api: MothApi): MothApi {
  const ms = Number(new URLSearchParams(location.search).get("latency"));
  if (!(ms > 0)) return api;
  return new Proxy(api, {
    get(target, key, receiver) {
      const value = Reflect.get(target, key, receiver) as unknown;
      if (typeof value !== "function" || /^on[A-Z]/.test(String(key))) return value;
      return (...args: unknown[]) => new Promise((resolve, reject) => setTimeout(() => Promise.resolve((value as (...a: unknown[]) => unknown).apply(target, args)).then(resolve, reject), ms));
    },
  });
}
