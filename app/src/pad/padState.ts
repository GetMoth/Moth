export type PadButton = "a" | "b" | "x" | "y" | "lb" | "rb" | "lt" | "rt" | "view" | "menu" | "rs" | "up" | "down" | "left" | "right";
export type PadKind = "press" | "repeat" | "hold" | "release";

export type PadEvent = { type: "button"; pad: number; button: PadButton; kind: PadKind } | { type: "scroll"; pad: number; x: number; y: number; dt: number };

/** The slice of a `Gamepad` this layer reads, so tests and a Rust event source can supply the same shape. */
export type PadSnapshot = {
  index: number;
  id: string;
  mapping: string;
  buttons: ReadonlyArray<{ pressed: boolean; value: number }>;
  axes: ReadonlyArray<number>;
};

/** Standard-mapping indices. Positions, not labels: `a` is the bottom button until `swapAB` says otherwise. */
export const BUTTON_INDEX: Readonly<Record<number, PadButton>> = { 0: "a", 1: "b", 2: "x", 3: "y", 4: "lb", 5: "rb", 6: "lt", 7: "rt", 8: "view", 9: "menu", 11: "rs", 12: "up", 13: "down", 14: "left", 15: "right" };

export const DIRECTIONS = ["up", "down", "left", "right"] as const;
export type PadDirection = (typeof DIRECTIONS)[number];
export const isDirection = (b: PadButton): b is PadDirection => (DIRECTIONS as ReadonlyArray<string>).includes(b);

export const TIMING = { dirDelay: 400, dirRepeat: 110, dirFast: 70, dirFastAfter: 8, triggerRepeat: 250, hold: 450 } as const;
export const STICK = { press: 0.55, release: 0.35, scrollDeadzone: 0.15 } as const;

const ALL = Object.values(BUTTON_INDEX);
const HOLDS: ReadonlyArray<PadButton> = ["x", "view"];
const holdsByDefault = (button: PadButton) => HOLDS.includes(button);
const MAX_SCROLL_DT = 50;

type Slot = { down: boolean; since: number; next: number; repeats: number; held: boolean; swallowed: boolean; hold: boolean };
type Track = { slots: Map<PadButton, Slot>; stick: PadDirection | null; fresh: boolean; last: number };

function firstRepeat(button: PadButton): number {
  if (isDirection(button)) return TIMING.dirDelay;
  return button === "lt" || button === "rt" ? TIMING.triggerRepeat : Infinity;
}

function nextRepeat(button: PadButton, repeats: number): number {
  if (isDirection(button)) return repeats >= TIMING.dirFastAfter ? TIMING.dirFast : TIMING.dirRepeat;
  return TIMING.triggerRepeat;
}

function stickDirection(prev: PadDirection | null, x: number, y: number): PadDirection | null {
  if (prev) {
    const v = prev === "left" ? -x : prev === "right" ? x : prev === "up" ? -y : y;
    if (v >= STICK.release) return prev;
  }
  if (Math.max(Math.abs(x), Math.abs(y)) < STICK.press) return null;
  if (Math.abs(x) >= Math.abs(y)) return x > 0 ? "right" : "left";
  return y > 0 ? "down" : "up";
}

function deadzoned(v: number): number {
  const m = Math.abs(v);
  if (m <= STICK.scrollDeadzone) return 0;
  return Math.sign(v) * Math.min(1, (m - STICK.scrollDeadzone) / (1 - STICK.scrollDeadzone));
}

export type PadStateOptions = {
  /** True for a pad whose confirm button is the east one (Nintendo layout): `a` and `b` swap. */
  swapAB?: (padId: string) => boolean;
  /** Whether a button is a hold button right now (a short press then fires on release); asked once per press. Default: X and View. */
  holdable?: (button: PadButton) => boolean;
};

export type PadState = {
  update: (pads: ReadonlyArray<PadSnapshot>, now: number) => PadEvent[];
  /** Buttons held right now stay silent, release included, until they are let go. */
  swallowUntilRelease: () => void;
  /** Forgets every pad; the next update treats whatever is held as already swallowed. */
  resync: () => void;
  /** Replaces the options; the provider calls it when the glyph choice changes. */
  configure: (next: PadStateOptions) => void;
};

export function createPadState(initial: PadStateOptions = {}): PadState {
  let options = initial;
  const tracks = new Map<number, Track>();

  const slotOf = (t: Track, b: PadButton): Slot => {
    let s = t.slots.get(b);
    if (!s) {
      s = { down: false, since: 0, next: Infinity, repeats: 0, held: false, swallowed: false, hold: false };
      t.slots.set(b, s);
    }
    return s;
  };

  function step(pad: number, t: Track, button: PadButton, down: boolean, now: number, out: PadEvent[]) {
    const s = slotOf(t, button);
    const emit = (kind: PadKind) => out.push({ type: "button", pad, button, kind });
    if (down && !s.down) {
      Object.assign(s, { down: true, since: now, repeats: 0, held: false, swallowed: t.fresh, hold: (options.holdable ?? holdsByDefault)(button) });
      s.next = now + firstRepeat(button);
      if (s.swallowed || s.hold) return;
      emit("press");
    } else if (down) {
      if (s.swallowed) return;
      if (s.hold) {
        if (!s.held && now - s.since >= TIMING.hold) {
          s.held = true;
          emit("hold");
        }
      } else if (now >= s.next) {
        s.repeats += 1;
        s.next = Math.max(s.next + nextRepeat(button, s.repeats), now + 1);
        emit("repeat");
      }
    } else if (s.down) {
      s.down = false;
      if (s.swallowed) {
        s.swallowed = false;
        return;
      }
      if (s.hold && !s.held) emit("press");
      emit("release");
    }
  }

  function update(pads: ReadonlyArray<PadSnapshot>, now: number): PadEvent[] {
    const out: PadEvent[] = [];
    const seen = new Set<number>();
    for (const p of pads) {
      if (p.mapping !== "standard") continue;
      seen.add(p.index);
      let t = tracks.get(p.index);
      if (!t) {
        t = { slots: new Map(), stick: null, fresh: true, last: now };
        tracks.set(p.index, t);
      }
      const swap = options.swapAB?.(p.id) ?? false;
      const down = new Map<PadButton, boolean>();
      p.buttons.forEach((b, i) => {
        const name = BUTTON_INDEX[i];
        if (!name) return;
        const logical = swap && (name === "a" || name === "b") ? (name === "a" ? "b" : "a") : name;
        down.set(logical, b.pressed || b.value > 0.5);
      });
      t.stick = stickDirection(t.stick, p.axes[0] ?? 0, p.axes[1] ?? 0);
      if (t.stick) down.set(t.stick, true);
      for (const b of ALL) step(p.index, t, b, down.get(b) ?? false, now, out);
      const x = deadzoned(p.axes[2] ?? 0);
      const y = deadzoned(p.axes[3] ?? 0);
      if ((x !== 0 || y !== 0) && !t.fresh) out.push({ type: "scroll", pad: p.index, x, y, dt: Math.min(MAX_SCROLL_DT, Math.max(0, now - t.last)) });
      t.last = now;
      t.fresh = false;
    }
    for (const i of [...tracks.keys()]) if (!seen.has(i)) tracks.delete(i);
    return out;
  }

  return {
    update,
    swallowUntilRelease: () => {
      for (const t of tracks.values()) for (const s of t.slots.values()) if (s.down) s.swallowed = true;
    },
    resync: () => tracks.clear(),
    configure: (next) => {
      options = next;
    },
  };
}
