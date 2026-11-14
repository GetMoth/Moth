export type GlyphSet = "xbox" | "playstation" | "deck" | "switch";
export type ButtonPrompts = "auto" | GlyphSet;

export const GLYPH_SETS: ReadonlyArray<GlyphSet> = ["xbox", "playstation", "deck", "switch"];

const VENDOR_SET: Readonly<Record<string, GlyphSet>> = { "045e": "xbox", "054c": "playstation", "057e": "switch", "28de": "deck" };

/** Chrome writes `(… Vendor: 045e Product: 028e)`, Firefox `045e-028e-Xbox 360 Controller`. */
export function padIds(id: string): { vendor: string; product: string } | null {
  const chrome = /vendor:\s*([0-9a-f]{4}).*?product:\s*([0-9a-f]{4})/i.exec(id);
  if (chrome) return { vendor: chrome[1]!.toLowerCase(), product: chrome[2]!.toLowerCase() };
  const firefox = /^([0-9a-f]{4})-([0-9a-f]{4})-/i.exec(id);
  return firefox ? { vendor: firefox[1]!.toLowerCase(), product: firefox[2]!.toLowerCase() } : null;
}

/** What Steam presents for every pad it wraps: an Xbox 360 controller. */
const STEAM_VIRTUAL = { vendor: "045e", product: "028e" };

export function isPrompts(v: string): v is ButtonPrompts {
  return v === "auto" || (GLYPH_SETS as ReadonlyArray<string>).includes(v);
}

/**
 * Which glyphs to show. A chosen set wins. Auto reads the vendor from the pad id; a Steam virtual pad (Xbox 360 ids) on a
 * Deck shows Deck glyphs, because Steam hides the real hardware and the Deck is the only thing it is wrapping there.
 */
export function identify(id: string, prompts: string = "auto", deck = false): GlyphSet {
  if (isPrompts(prompts) && prompts !== "auto") return prompts;
  const ids = padIds(id);
  if (deck && ids?.vendor === STEAM_VIRTUAL.vendor && ids.product === STEAM_VIRTUAL.product) return "deck";
  return (ids && VENDOR_SET[ids.vendor]) || (deck ? "deck" : "xbox");
}

/**
 * Nintendo puts its confirm label A on the east button, where Xbox puts B. The press positions (standard indices 0 bottom,
 * 1 right) stay put; for this glyph set the shell reads the right-hand button as confirm and the bottom one as back, so
 * the glyph under "Select" is the A the player sees. X and Y stay on the west and north positions, which Nintendo labels Y and X.
 */
export const confirmIsEast = (set: GlyphSet): boolean => set === "switch";

export type Labels = Readonly<Record<"a" | "b" | "x" | "y" | "lb" | "rb" | "lt" | "rt" | "view" | "menu" | "rs", string>>;

/** Keyed by the logical button: `a` confirm, `b` back, `x` west, `y` north. */
export const LABELS: Readonly<Record<GlyphSet, Labels>> = {
  xbox: { a: "A", b: "B", x: "X", y: "Y", lb: "LB", rb: "RB", lt: "LT", rt: "RT", view: "View", menu: "Menu", rs: "RS" },
  deck: { a: "A", b: "B", x: "X", y: "Y", lb: "L1", rb: "R1", lt: "L2", rt: "R2", view: "View", menu: "Menu", rs: "R3" },
  playstation: { a: "Cross", b: "Circle", x: "Square", y: "Triangle", lb: "L1", rb: "R1", lt: "L2", rt: "R2", view: "Create", menu: "Options", rs: "R3" },
  switch: { a: "A", b: "B", x: "Y", y: "X", lb: "L", rb: "R", lt: "ZL", rt: "ZR", view: "-", menu: "+", rs: "R3" },
};

