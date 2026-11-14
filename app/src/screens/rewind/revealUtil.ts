import { useEffect, useState, type CSSProperties } from "react";
import { cx } from "../../components/cx";
import { COUNT_UP_MS, useReducedMotion } from "../../fx";

/** The entrance vocabulary of Rewind v4 (README "Animation"). Each plays once when its slide mounts. */
export type RevealKind = "rise" | "bigRise" | "pop" | "growX" | "growY" | "sticker" | "tilt" | "slide" | "fade";

/** About .12 s between siblings. */
export const REVEAL_STEP = 0.12;
/** Podium blocks: third, second, first. */
export const PODIUM_DELAYS = [0, 0.3, 0.6] as const;
/** Hero numbers count up over this long (`<CountUp dur={COUNT_UP_MS} />`). */
export { COUNT_UP_MS };

/** Delay for the i-th sibling after `base` seconds. */
export const staggerAt = (base: number, i: number, step: number = REVEAL_STEP) => base + i * step;

export type RevealAttrs = { className: string; style: CSSProperties; "data-rv": RevealKind; "data-still"?: true };

/** The class and style that play `kind`; with `still` (reduced motion) the element simply sits in its final state. */
export function revealAttrs(kind: RevealKind, delay: number, still: boolean, extra?: CSSProperties): RevealAttrs {
  const style = { ...extra, "--d": `${delay.toFixed(2)}s` } as CSSProperties;
  return still ? { className: "rv", style, "data-rv": kind, "data-still": true } : { className: cx("rv", `rv-${kind}`), style, "data-rv": kind };
}

/** Attributes for an element that is already rendered by another component: spread them onto it. */
export function useReveal(kind: RevealKind = "rise", delay = 0, extra?: CSSProperties): RevealAttrs {
  return revealAttrs(kind, delay, useReducedMotion(), extra);
}

/** False until `seconds` have passed: a moth swarm should appear once the thing it circles is lit. */
export function useAfter(seconds: number): boolean {
  const [on, setOn] = useState(seconds <= 0);
  useEffect(() => {
    if (seconds <= 0) return;
    const id = window.setTimeout(() => setOn(true), seconds * 1000);
    return () => window.clearTimeout(id);
  }, [seconds]);
  return on;
}
