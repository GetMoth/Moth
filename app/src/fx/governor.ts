import type { PerfTier } from "./perf";

/** Settings → Display → Effects: Auto. Frame time decides the tier on this computer; it never goes below Balanced. */
const KEY = "moth.effects.auto";
const ORDER: ReadonlyArray<PerfTier> = ["full", "balanced"];
/** p95 frame time above this (under about 25 fps) counts as a slow window. */
export const SLOW_P95_MS = 40;
/** A remembered step down expires after this, so a calmer machine or a fixed driver gets full effects back. */
export const MEMORY_MS = 3600 * 1000;
export const WARMUP_MS = 12_000;
export const SLOW_WINDOWS = 3;
export const MIN_FRAMES = 30;
const SAMPLE_MS = 3000;
const EVERY_MS = 20_000;

type Stored = { tier: PerfTier; at: number };

export function readStored(now = Date.now()): PerfTier {
  try {
    const raw = localStorage.getItem(KEY);
    if (!raw) return "full";
    const s = JSON.parse(raw) as Stored;
    if (now - s.at > MEMORY_MS || now < s.at) return "full";
    return s.tier === "balanced" || s.tier === "lite" ? "balanced" : "full";
  } catch {
    return "full";
  }
}

function store(tier: PerfTier) {
  try {
    localStorage.setItem(KEY, JSON.stringify({ tier, at: Date.now() } satisfies Stored));
  } catch {
    // Private storage off: Auto still works for this run.
  }
}

/** Picking Auto again starts the measurement over: a tier remembered from an earlier slow window must not pin it. */
export function resetStored() {
  try {
    localStorage.removeItem(KEY);
  } catch {
    // Private storage off: nothing was remembered.
  }
}

export function p95(frames: ReadonlyArray<number>): number {
  if (frames.length === 0) return 0;
  const sorted = [...frames].sort((a, b) => a - b);
  return sorted[Math.min(sorted.length - 1, Math.floor(sorted.length * 0.95))] ?? 0;
}

/** The next tier after the latest windows: one step down once `SLOW_WINDOWS` in a row were slow, otherwise unchanged. */
export function decide(tier: PerfTier, slowStreak: number): PerfTier {
  if (slowStreak < SLOW_WINDOWS) return tier;
  return ORDER[Math.min(ORDER.length - 1, ORDER.indexOf(tier) + 1)] ?? tier;
}

/** A window counts only when the page stayed visible and enough frames were drawn; otherwise it is ignored (null). */
export function judge(frames: ReadonlyArray<number>, hidden: boolean): boolean | null {
  if (hidden || frames.length < MIN_FRAMES) return null;
  return p95(frames) > SLOW_P95_MS;
}

function sample(ms: number): Promise<{ frames: number[]; hidden: boolean }> {
  return new Promise((resolve) => {
    const frames: number[] = [];
    let hidden = document.hidden;
    let last = performance.now();
    const until = last + ms;
    const step = (t: number) => {
      frames.push(t - last);
      last = t;
      hidden ||= document.hidden;
      if (t < until && !hidden) requestAnimationFrame(step);
      else resolve({ frames: frames.slice(1), hidden });
    };
    requestAnimationFrame(step);
  });
}

/** Applies the remembered tier now; after a warm-up it measures while the window is visible. Returns stop. */
export function startGovernor(apply: (tier: PerfTier) => void): () => void {
  let tier = readStored();
  let streak = 0;
  let stopped = false;
  apply(tier);
  const tick = async () => {
    if (stopped || document.hidden || document.documentElement.hasAttribute("data-away") || document.documentElement.dataset.motion === "reduce") return;
    const win = await sample(SAMPLE_MS);
    if (stopped) return;
    const slow = judge(win.frames, win.hidden);
    if (slow === null) return;
    streak = slow ? streak + 1 : 0;
    const next = decide(tier, streak);
    if (next === tier) return;
    streak = 0;
    tier = next;
    store(tier);
    apply(tier);
  };
  const first = setTimeout(() => void tick(), WARMUP_MS);
  const timer = setInterval(() => void tick(), EVERY_MS);
  return () => {
    stopped = true;
    clearTimeout(first);
    clearInterval(timer);
  };
}
