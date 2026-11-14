import { forgetScroll } from "./scrollMemory";

type Entry = { view: unknown; at: number };

const caches = new WeakMap<object, Map<string, Entry>>();

function of(api: object): Map<string, Entry> {
  let cache = caches.get(api);
  if (!cache) {
    cache = new Map();
    caches.set(api, cache);
  }
  return cache;
}

/** The last view a screen showed, so coming back to it draws at once while a fresh one is fetched. */
export function cachedView<T>(api: object, key: string): { view: T; at: number } | null {
  const hit = of(api).get(key);
  return hit ? { view: hit.view as T, at: hit.at } : null;
}

let stamp = 0;
const stamps = new WeakMap<object, Map<string, number>>();

function stampOf(api: object): Map<string, number> {
  let m = stamps.get(api);
  if (!m) {
    m = new Map();
    stamps.set(api, m);
  }
  return m;
}

export function rememberView(api: object, key: string, view: unknown, at: number = Date.now()): void {
  of(api).set(key, { view, at });
  stampOf(api).set(key, ++stamp);
}

const floors = new WeakMap<object, number>();
const inflight = new WeakMap<object, Map<string, number>>();

export function forgetViews(api: object): void {
  caches.delete(api);
  stamps.delete(api);
  floors.set(api, ++stamp);
  inflight.get(api)?.clear();
  forgetScroll();
}

/** Fetches `key` ahead of a click unless it is cached within `maxAgeMs` or already on its way. */
export function prefetchView(api: object, key: string, load: () => Promise<unknown>, maxAgeMs = 15_000, now: number = Date.now()): void {
  const hit = of(api).get(key);
  if (hit && now - hit.at < maxAgeMs) return;
  let busy = inflight.get(api);
  if (!busy) {
    busy = new Map();
    inflight.set(api, busy);
  }
  if (busy.has(key)) return;
  const started = ++stamp;
  busy.set(key, started);
  const waiting = busy;
  load().then(
    (view) => {
      if (Math.max(stampOf(api).get(key) ?? 0, floors.get(api) ?? 0) < started) rememberView(api, key, view);
    },
    () => undefined,
  ).finally(() => {
    if (waiting.get(key) === started) waiting.delete(key);
  });
}

export const VIEW_KEYS = {
  tonight: "tonight",
  library: "library",
  settings: "settings",
  year: (query: unknown) => `year:${JSON.stringify(query)}`,
  nights: (week: number) => `nights:${week}`,
  card: (appid: string) => `card:${appid}`,
};

/** A refetch that returned the same view changes nothing, so the hooks keep their state and the screen does not re-render. */
export function sameView(a: unknown, b: unknown): boolean {
  return a === b || (a != null && b != null && JSON.stringify(a) === JSON.stringify(b));
}
