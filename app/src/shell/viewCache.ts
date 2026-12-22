import { forgetScroll } from "./scrollMemory";

type Entry = { view: unknown; at: number; revision?: number };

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
export function cachedView<T>(api: object, key: string): { view: T; at: number; revision?: number } | null {
  const hit = of(api).get(key);
  return hit ? { view: hit.view as T, at: hit.at, revision: hit.revision } : null;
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

export function rememberView(api: object, key: string, view: unknown, at: number = Date.now(), revision?: number): void {
  of(api).set(key, { view, at, revision });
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

export function forgetMatching(api: object, matches: (key: string) => boolean): void {
  const cache = of(api);
  const marks = stampOf(api);
  for (const key of [...cache.keys(), ...(inflight.get(api)?.keys() ?? [])]) {
    if (!matches(key)) continue;
    cache.delete(key);
    marks.set(key, ++stamp);
  }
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
  if (a === b) return true;
  if (a == null || b == null) return false;
  if (!plainShapesMayMatch(a, b)) return false;
  return JSON.stringify(a) === JSON.stringify(b);
}

const isPlain = (v: unknown): v is Record<string, unknown> => {
  if (typeof v !== "object" || v === null || "toJSON" in v) return false;
  const proto = Object.getPrototypeOf(v) as unknown;
  return proto === Object.prototype || proto === Array.prototype;
};

const written = (v: unknown) => v !== undefined && typeof v !== "function" && typeof v !== "symbol";

function plainShapesMayMatch(a: unknown, b: unknown): boolean {
  if (!isPlain(a) || !isPlain(b)) return true;
  const arrays = Array.isArray(a);
  if (arrays !== Array.isArray(b)) return true;
  if (arrays) return (a as unknown as unknown[]).length === (b as unknown as unknown[]).length;
  const ka = Object.keys(a).filter((k) => written(a[k]));
  const kb = Object.keys(b).filter((k) => written(b[k]));
  return ka.length === kb.length && ka.every((k) => k in b && written(b[k]));
}
