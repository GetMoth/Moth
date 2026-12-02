import { slotOf } from "../shell/focusMemory";

export type Stop = { appid: string; slot: string };
export type StopPart = Stop & { part: string | undefined };

export const TIME_CHIPS = "tn-time-chips";
export const TIME_CHIPS_SELECTOR = `[role="radiogroup"].${TIME_CHIPS}`;

/** The slot, game and part of a focus stop element (`slot:appid[:part]`; an appid may hold colons itself). */
export function stopOfElement(el: Element | null): StopPart | null {
  if (el?.closest(TIME_CHIPS_SELECTOR)) return { slot: "chips", appid: "", part: undefined };
  const stop = el?.closest<HTMLElement>("[data-focus-key]");
  const key = stop?.getAttribute("data-focus-key");
  if (!stop || !key) return null;
  const slot = slotOf(key);
  const appid = stop.getAttribute("data-game") ?? "";
  const rest = key.slice(slot.length + 1);
  const part = appid && rest.startsWith(`${appid}:`) ? rest.slice(appid.length + 1) : appid ? undefined : rest;
  return { slot, appid, part: part || undefined };
}

/** The game stop that has focus now, read from the DOM so a re-render never changes the answer. */
export function focusedStop(doc: Document = document): Stop | null {
  const el = doc.activeElement?.closest<HTMLElement>("[data-focus-key][data-game]");
  const key = el?.getAttribute("data-focus-key");
  const appid = el?.getAttribute("data-game");
  return el && key && appid ? { appid, slot: slotOf(key) } : null;
}
