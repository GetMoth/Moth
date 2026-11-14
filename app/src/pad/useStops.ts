import { useMemo } from "react";
import { focusKey } from "../shell/focusMemory";
import { useDisplay } from "../shell/display";

type Attrs = Record<string, string | undefined>;

/** The attributes a page puts on its focus stops in TV mode (none on the desktop, which stays as it was). */
export function useStops() {
  const { tv } = useDisplay();
  return useMemo(
    () => ({
      tv,
      /** `data-focus-key` (slot, game, part), `data-game` for X and Y, `data-pad-start` on the page's start target ("group": the other stops in its slot hand focus to it when they leave). */
      stop: (slot: string, appid: string, part?: string, start: boolean | "group" = false): Attrs => (tv ? { "data-focus-key": focusKey(slot, appid, part), "data-game": appid, "data-pad-start": start === "group" ? "group" : start ? "" : undefined } : {}),
      /** A focus key for a stop that is not a game (a chart bar, a button): `start` marks the page start target. */
      key: (key: string, start = false): Attrs => (tv ? { "data-focus-key": key, "data-pad-start": start ? "" : undefined } : {}),
      /** Present for the mouse, not a D-pad stop: another control on the same thing does the work. */
      skip: (tv ? { "data-pad-skip": "" } : {}) as Attrs,
    }),
    [tv],
  );
}

/** A on a cover plays it when the pad pressed it; a mouse click still opens the card. */
export const pressedByPad = (doc: Document = document) => doc.documentElement.getAttribute("data-input") === "pad";
