import { t } from "../../i18n/t";
/** Autoplay time per chapter; the progress fill, the clock and the tests all read this one constant. */
export const CHAPTER_MS = 9000;
export const TICK_MS = 120;
export const TICKS_PER_CHAPTER = CHAPTER_MS / TICK_MS;
/** Holding a press this long pauses until it is released; a shorter press is a tap. */
export const HOLD_MS = 250;
/** Share (16) and End (17) wait for the person: autoplay never advances from them. */
export const STOP_CHAPTER_IDS: ReadonlySet<number> = new Set([16, 17]);

export type PlayerState = { current: number; paused: boolean; held: boolean; epoch: number };

export type PlayerAction = { type: "to"; index: number } | { type: "toggle" } | { type: "hold"; on: boolean } | { type: "restart" };

export const initialPlayer: PlayerState = { current: 0, paused: false, held: false, epoch: 0 };

export function reducePlayer(state: PlayerState, action: PlayerAction): PlayerState {
  switch (action.type) {
    case "toggle":
      return { ...state, paused: !state.paused };
    case "hold":
      return state.held === action.on ? state : { ...state, held: action.on };
    case "restart":
      return { ...initialPlayer, epoch: state.epoch + 1 };
    case "to":
      return { ...state, current: action.index, epoch: state.epoch + 1 };
  }
}

export const clampIndex = (index: number, count: number) => Math.min(count - 1, Math.max(0, index));

export const stopsAt = (chapterId: number | undefined) => chapterId !== undefined && STOP_CHAPTER_IDS.has(chapterId);

/** True while the clock runs: not paused by the person, not held, and not on a chapter that waits. */
export const isRunning = (state: PlayerState, chapterId: number | undefined) => !state.paused && !state.held && !stopsAt(chapterId);

/** "Top three · 03 / 15": the number counts chapters that play, so the total shrinks when chapters skip. */
export function progressLabel(label: string, index: number, total: number): string {
  const pad = (n: number) => String(n).padStart(2, "0");
  return t("{} · {} / {}", label, pad(index), pad(total));
}

/** Whether a press landed on the right half (next) rather than the left (back). */
export const isRightHalf = (x: number, left: number, width: number) => x >= left + width / 2;

/** Right to left, the story runs the other way: the left half and the left arrow move forward. */
export const isRtl = (): boolean => typeof document !== "undefined" && document.documentElement.dir === "rtl";
