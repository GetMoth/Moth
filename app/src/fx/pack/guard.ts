export type Css = Partial<Record<"dataFx" | "left" | "top" | "width" | "height" | "zIndex" | "transform" | "transformOrigin" | "filter" | "opacity" | "transition" | "visibility", string>>;

export type Box = { x: number; y: number; w: number; h: number };

export type FromWorker =
  | { k: "ready"; slots: string[] }
  | { k: "restart" | "done" | "none"; id: number }
  | { k: "dropsubs"; id: number; subs: number[] | null }
  | { k: "style"; id: number; sub: number; css: Css }
  | { k: "watch"; id: number; root: string | null }
  | { k: "ask"; id: number; q: number; kind: string; args: Record<string, unknown> }
  | { k: "error"; id: number; message: string };

const NUM = String.raw`-?\d*\.?\d+(?:e-?\d+)?`;
const SIZE = new RegExp(`^(?:${NUM}px|calc\\(100% \\+ ${NUM}px\\))$`);

/** Every style an effect may set, each with the only values it may take. Positioning, pointer events and anything that loads a URL stay the page's. */
const RULES: Record<keyof Css, RegExp> = {
  dataFx: /^[a-z][a-z-]{0,23}$/,
  left: SIZE,
  top: SIZE,
  width: SIZE,
  height: SIZE,
  zIndex: /^(?:-1|0|1|2|3)$/,
  transform: new RegExp(`^(?:|none|rotate\\(${NUM}(?:rad|deg)\\))$`),
  transformOrigin: new RegExp(`^${NUM}px ${NUM}px$`),
  filter: new RegExp(`^(?:|none|(?:(?:grayscale|brightness|saturate|contrast|opacity)\\(${NUM}\\)|blur\\(${NUM}px\\))(?: (?:(?:grayscale|brightness|saturate|contrast|opacity)\\(${NUM}\\)|blur\\(${NUM}px\\)))*)$`),
  opacity: new RegExp(`^(?:|${NUM})$`),
  transition: new RegExp(`^(?:|(?:opacity|filter|transform) ${NUM}m?s(?: (?:ease|ease-in|ease-out|ease-in-out|linear))?)$`),
  visibility: /^(?:|hidden|visible)$/,
};

const isNum = (v: unknown): v is number => typeof v === "number" && Number.isFinite(v);
const isId = (v: unknown): v is number => isNum(v) && Number.isInteger(v) && v >= 0;
const isRecord = (v: unknown): v is Record<string, unknown> => typeof v === "object" && v !== null && !Array.isArray(v);

/** The style a worker asked for with every key or value outside `RULES` dropped; null when nothing is left. */
export function cleanCss(raw: unknown): Css | null {
  if (!isRecord(raw)) return null;
  const out: Css = {};
  for (const [key, value] of Object.entries(raw)) {
    const rule = Object.hasOwn(RULES, key) ? RULES[key as keyof Css] : null;
    if (rule && typeof value === "string" && value.length <= 120 && rule.test(value)) out[key as keyof Css] = value;
  }
  return Object.keys(out).length ? out : null;
}

/** A sub-canvas box in host pixels, kept within a size a screen could need. */
export function cleanBox(raw: unknown): Box | null {
  if (!isRecord(raw)) return null;
  const { x, y, w, h } = raw;
  if (!isNum(x) || !isNum(y) || !isNum(w) || !isNum(h)) return null;
  const limit = 16384;
  if (Math.abs(x) > limit || Math.abs(y) > limit || w <= 0 || h <= 0 || w > limit || h > limit) return null;
  return { x, y, w, h };
}

/** A message from the worker in one of the shapes the page handles, or null. The worker runs pack code, so nothing from it is trusted. */
export function readMessage(raw: unknown): FromWorker | null {
  if (!isRecord(raw)) return null;
  const { k, id } = raw;
  if (k === "ready") return Array.isArray(raw.slots) && raw.slots.every((s) => typeof s === "string") ? { k, slots: raw.slots as string[] } : null;
  if (!isId(id)) return null;
  switch (k) {
    case "restart":
    case "done":
    case "none":
      return { k, id };
    case "dropsubs":
      if (raw.subs === null) return { k, id, subs: null };
      return Array.isArray(raw.subs) && raw.subs.every(isId) ? { k, id, subs: raw.subs as number[] } : null;
    case "style": {
      const css = cleanCss(raw.css);
      return isId(raw.sub) && css ? { k, id, sub: raw.sub, css } : null;
    }
    case "watch":
      return raw.root === null || (typeof raw.root === "string" && raw.root.length <= 200) ? { k, id, root: raw.root as string | null } : null;
    case "ask":
      return isId(raw.q) && typeof raw.kind === "string" && isRecord(raw.args) ? { k, id, q: raw.q, kind: raw.kind, args: raw.args } : null;
    case "error":
      return { k, id, message: String(raw.message).slice(0, 2000) };
    default:
      return null;
  }
}
