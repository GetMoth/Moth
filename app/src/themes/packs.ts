import type { ThemePackView } from "../bindings/ThemePackView";
import { rampOf } from "../fx/markSprites";
import { THEMES, themesChanged } from ".";
import type { ThemeSpec } from "./types";

type Rgb = [number, number, number];
type PackMark = { ramp: Array<[number, Rgb]>; btn: Rgb };
type PackSpec = Omit<ThemeSpec, "mark"> & { mark: PackMark };

const EFFECT_NAME = /^[a-z]{1,24}$/;
const DUSTS = ["drift", "pull", "snow", "none"];
const isRgb = (v: unknown): v is Rgb => Array.isArray(v) && v.length === 3 && v.every((n) => typeof n === "number" && n >= 0 && n <= 255);
const isStrings = (v: unknown): v is string[] => Array.isArray(v) && v.length > 0 && v.every((s) => typeof s === "string");
const isStops = (v: unknown) => Array.isArray(v) && v.length >= 2 && v.every((s) => Array.isArray(s) && typeof s[0] === "string" && typeof s[1] === "number");
const hasStrings = (o: unknown, keys: string[]) => !!o && typeof o === "object" && keys.every((k) => typeof (o as Record<string, unknown>)[k] === "string");
const isLook = (v: unknown) => hasStrings(v, ["base", "glowA", "glowB", "shadow", "swatch"]) && isStops((v as Record<string, unknown>).border) && isStops((v as Record<string, unknown>).text);

function isCard(card: unknown): boolean {
  if (!card || typeof card !== "object") return false;
  const c = card as Record<string, unknown>;
  const looks = c.looks as Record<string, unknown> | undefined;
  return !!looks && ["dusk", "ember", "aurora"].every((k) => isLook(looks[k])) && hasStrings(c.ink, ["text", "dim", "faint", "line", "accent"]) && typeof c.radius === "number" && c.radius >= 0 && c.radius <= 48 && isStops(c.mark);
}

/** A pack's spec is plain data, so the mark ramp ships as stops; anything malformed is refused whole. */
export function specFromPack(json: string, id: string): ThemeSpec | null {
  let raw: Partial<PackSpec>;
  try {
    raw = JSON.parse(json) as Partial<PackSpec>;
  } catch {
    return null;
  }
  const { mark, art, backdrop } = raw;
  const ok =
    raw.id === id &&
    EFFECT_NAME.test(raw.effect ?? "") &&
    DUSTS.includes(raw.dust ?? "") &&
    typeof raw.glow === "string" &&
    typeof raw.speck === "string" &&
    isStrings(raw.sparks) &&
    isStrings(raw.bokeh) &&
    !!mark &&
    isRgb(mark.btn) &&
    Array.isArray(mark.ramp) &&
    mark.ramp.length >= 2 &&
    mark.ramp.every((s) => Array.isArray(s) && typeof s[0] === "number" && isRgb(s[1])) &&
    !!art &&
    !!backdrop &&
    (backdrop.kind === "aurora" || backdrop.kind === "none" || (backdrop.kind === "stars" && isStrings(backdrop.colors))) &&
    (raw.card === undefined || isCard(raw.card));
  if (!ok) return null;
  return { ...(raw as PackSpec), mark: { colour: rampOf(mark!.ramp), btn: mark!.btn } };
}

const registry = THEMES as Record<string, ThemeSpec>;
const injected = new Map<string, HTMLStyleElement>();

/** Puts a decrypted pack on the page: its CSS as a style element, its spec in the registry. Returns whether it took. */
export function registerPack(id: string, view: ThemePackView): boolean {
  const spec = specFromPack(view.spec, id);
  if (!spec) return false;
  unregisterPack(id);
  const el = document.createElement("style");
  el.dataset.themePack = id;
  el.textContent = view.css;
  document.head.append(el);
  injected.set(id, el);
  registry[id] = view.effect ? { ...spec, fxSource: view.effect } : spec;
  themesChanged();
  return true;
}

/** Removes a pack's CSS and spec; the page falls back to Night through `themeSpec`. */
export function unregisterPack(id: string): void {
  injected.get(id)?.remove();
  injected.delete(id);
  if (id !== "night") delete registry[id];
  themesChanged();
}
