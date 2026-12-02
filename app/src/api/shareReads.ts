import type { MothApi } from "./MothApi";

/**
 * Reads several parts of the shell ask for at once (startup and every revision bump): the profile, sync, the connector and device
 * inboxes all read the Settings view; the display, the phone check and the battery check read the platform hints; the arrivals and
 * hours prompts both read arrivals. While one such call is in flight, a second caller gets the same answer instead of a second
 * backend build. Nothing is kept once it answers, so a later call always asks again.
 */
export const SHARED_READS = ["getSettingsView", "getPlatformHints", "getArrivals", "getLibraryView"] as const satisfies ReadonlyArray<keyof MothApi>;

const READ = /^(get|list|on)[A-Z]/;

/**
 * Any other call that is not a read (a change) forgets what is in flight once it answers, so a read asked for after a change has
 * answered never gets an answer that was built before it. (A read asked while the change is still running may see either state,
 * shared or not.)
 */
export function shareReads(api: MothApi): MothApi {
  const inflight = new Map<string, Promise<unknown>>();
  const shared = new Set<string>(SHARED_READS);
  return new Proxy(api, {
    get(target, key, receiver) {
      const value = Reflect.get(target, key, receiver) as unknown;
      if (typeof value !== "function" || typeof key !== "string") return value;
      const fn = value as (...a: unknown[]) => unknown;
      if (shared.has(key)) {
        return (...args: unknown[]) => {
          if (args.length > 0) return fn.apply(target, args);
          const hit = inflight.get(key);
          if (hit) return hit;
          const p = Promise.resolve(fn.apply(target, args)).finally(() => {
            if (inflight.get(key) === p) inflight.delete(key);
          });
          inflight.set(key, p);
          return p;
        };
      }
      if (READ.test(key)) return value;
      return (...args: unknown[]) => {
        const out = fn.apply(target, args);
        if (out instanceof Promise) return out.finally(() => inflight.clear());
        inflight.clear();
        return out;
      };
    },
  });
}
