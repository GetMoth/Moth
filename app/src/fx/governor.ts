import type { PerfTier } from "./perf";
import { activeLoops } from "./loop";

/**
 * Settings → Display → Effects: Auto. Frame time on screens that animate decides the tier on this device. It only ever steps
 * down (Full → Balanced → Lite), one tier after several slow windows in a row, and the verdict is remembered on this device, so
 * the next start begins where the last one ended instead of learning again. Picking Auto again in Settings starts over.
 */
const KEY = "moth.effects.auto";
const ORDER: ReadonlyArray<PerfTier> = ["full", "balanced", "lite"];
/** A window whose median frame takes longer than this (under 25 fps) is slow: most frames, not one hitch while loading. */
export const SLOW_FRAME_MS = 40;
/** A remembered step down lasts this long; then Auto measures again from Full (a fixed driver, a new graphics card). */
export const MEMORY_MS = 30 * 24 * 3600 * 1000;
/** The first look, a few seconds after start (the splash and Tonight animate). */
export const WARMUP_MS = 4000;
export const SLOW_WINDOWS = 3;
/** A window needs this many frames to count; at 2 fps a 3 s window still has them. */
export const MIN_FRAMES = 5;
export const SAMPLE_MS = 3000;
/** When to look again: at once after a slow window, so "slow" means about ten seconds in a row; later otherwise. */
const AFTER_SLOW_MS = 100;
const AFTER_IDLE_MS = 5000;
const AFTER_FINE_MS = 20_000;

type Stored = { tier: PerfTier; at: number };

export function readStored(now = Date.now()): PerfTier {
  try {
    const raw = localStorage.getItem(KEY);
    if (!raw) return "full";
    const s = JSON.parse(raw) as Stored;
    if (now - s.at > MEMORY_MS || now < s.at) return "full";
    return ORDER.includes(s.tier) ? s.tier : "full";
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

/** Picking Auto again starts the measurement over: a tier remembered from an earlier slow run must not pin it. */
export function resetStored() {
  try {
    localStorage.removeItem(KEY);
  } catch {
    // Private storage off: nothing was remembered.
  }
}

export function median(frames: ReadonlyArray<number>): number {
  if (frames.length === 0) return 0;
  const sorted = [...frames].sort((a, b) => a - b);
  return sorted[Math.floor(sorted.length / 2)] ?? 0;
}

/** The next tier after the latest windows: one step down once `SLOW_WINDOWS` in a row were slow, otherwise unchanged. */
export function decide(tier: PerfTier, slowStreak: number): PerfTier {
  if (slowStreak < SLOW_WINDOWS) return tier;
  return ORDER[Math.min(ORDER.length - 1, ORDER.indexOf(tier) + 1)] ?? tier;
}

/** A window counts only when the page stayed visible and enough frames were drawn; otherwise it is ignored (null). */
export function judge(frames: ReadonlyArray<number>, hidden: boolean): boolean | null {
  if (hidden || frames.length < MIN_FRAMES) return null;
  return median(frames) > SLOW_FRAME_MS;
}

export type GovernorState = { tier: PerfTier; streak: number };

/** One measured window (frame times in ms) moves the state on; a fine window ends a slow streak, an ignored one does not. */
export function advance(s: GovernorState, frames: ReadonlyArray<number>, hidden: boolean): GovernorState {
  const slow = judge(frames, hidden);
  if (slow === null) return s;
  const streak = slow ? s.streak + 1 : 0;
  const tier = decide(s.tier, streak);
  return tier === s.tier ? { tier, streak } : { tier, streak: 0 };
}

/** Something is moving: an effects canvas loop or a CSS animation. A still screen says nothing about what effects cost. */
function animatingNow(): boolean {
  if (activeLoops() > 0) return true;
  return typeof document.getAnimations === "function" && document.getAnimations().some((a) => a.playState === "running");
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

/** Applies the remembered tier now; after a warm-up it measures while something animates. Returns stop. */
export function startGovernor(apply: (tier: PerfTier) => void, opts: { animating?: () => boolean } = {}): () => void {
  const animating = opts.animating ?? animatingNow;
  let state: GovernorState = { tier: readStored(), streak: 0 };
  let stopped = false;
  let timer = 0;
  apply(state.tier);
  const later = (ms: number) => {
    if (!stopped && state.tier !== ORDER[ORDER.length - 1]) timer = window.setTimeout(() => void tick(), ms);
  };
  const tick = async () => {
    const root = document.documentElement;
    if (document.hidden || root.hasAttribute("data-away") || root.dataset.motion === "reduce") return later(AFTER_FINE_MS);
    if (!animating()) return later(AFTER_IDLE_MS);
    const win = await sample(SAMPLE_MS);
    if (stopped) return;
    const next = advance(state, win.frames, win.hidden);
    const stepped = next.tier !== state.tier;
    if (stepped) {
      store(next.tier);
      apply(next.tier);
    }
    state = next;
    later(stepped ? AFTER_IDLE_MS : state.streak > 0 ? AFTER_SLOW_MS : AFTER_FINE_MS);
  };
  later(WARMUP_MS);
  return () => {
    stopped = true;
    window.clearTimeout(timer);
  };
}
