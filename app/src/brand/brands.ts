import { t } from "../i18n/t";
import { themed } from "../components/themed";
const logoFiles = import.meta.glob<string>("./logos/*.svg", { query: "?url", import: "default", eager: true });

export type LogoName = "windows" | "steam" | "steamdeck" | "switch" | "playstation" | "xbox" | "gog" | "epic" | "android" | "google-play" | "hand" | "generic";
export type BrandId = "pc" | "steam_deck" | "switch" | "playstation" | "xbox" | "android" | "google_play" | "steam" | "gog" | "epic" | "itch" | "manual" | "before_moth" | "battlenet" | "ea" | "ubisoft" | "generic";

export type Brand = { id: BrandId; label: string; color: string; logo: LogoName | null };

const NEUTRAL = "#857f9d";
export const BEFORE_MOTH_BACKGROUND = "repeating-linear-gradient(135deg,rgba(195,174,255,.55) 0 3px,rgba(195,174,255,.15) 3px 7px)";

export const BRANDS: Record<BrandId, Brand> = {
  pc: { id: "pc", label: "PC", color: "#ffb347", logo: "windows" },
  steam_deck: { id: "steam_deck", label: "Steam Deck", color: "#66c0f4", logo: "steamdeck" },
  switch: { id: "switch", label: "Switch", color: "#f2716b", logo: "switch" },
  playstation: { id: "playstation", label: "PlayStation", color: "#6b95f2", logo: "playstation" },
  xbox: { id: "xbox", label: "Xbox", color: "#5dc21e", logo: "xbox" },
  android: { id: "android", get label() { return t("Phone"); }, color: "#c9d2e3", logo: "android" },
  google_play: { id: "google_play", label: "Google Play", color: "#c9d2e3", logo: "google-play" },
  steam: { id: "steam", label: "Steam", color: "#66c0f4", logo: "steam" },
  gog: { id: "gog", label: "GOG", color: "#b07ce0", logo: "gog" },
  epic: { id: "epic", label: "Epic", color: "#e9e4f5", logo: "epic" },
  itch: { id: "itch", label: "itch.io", color: "#fa5c5c", logo: null },
  battlenet: { id: "battlenet", label: "Battle.net", color: "#4fb2e8", logo: null },
  ea: { id: "ea", label: "EA app", color: "#ff4747", logo: null },
  ubisoft: { id: "ubisoft", label: "Ubisoft Connect", color: "#7aa6ff", logo: null },
  manual: { id: "manual", get label() { return t("Logged by hand"); }, color: "#6d6786", logo: "hand" },
  before_moth: { id: "before_moth", get label() { return t("Before Moth"); }, color: "#c3aeff", logo: null },
  generic: { id: "generic", get label() { return t("Other"); }, color: NEUTRAL, logo: null },
};


const ALIASES: Record<string, BrandId> = {
  pc: "pc", windows: "pc", desktop: "pc", "this pc": "pc",
  "steam deck": "steam_deck", steam_deck: "steam_deck", steamdeck: "steam_deck",
  switch: "switch", nintendo: "switch", "nintendo switch": "switch", "switch 2": "switch",
  playstation: "playstation", ps: "playstation", psn: "playstation",
  xbox: "xbox", "xbox series x": "xbox", "xbox series s": "xbox", "xbox one": "xbox", "xbox 360": "xbox",
  android: "android", phone: "android",
  "google play": "google_play", google_play: "google_play", googleplay: "google_play",
  steam: "steam", gog: "gog", epic: "epic", "epic games": "epic",
  itch: "itch", "itch.io": "itch", itchio: "itch",
  battlenet: "battlenet", "battle.net": "battlenet", ea: "ea", "ea app": "ea", ubisoft: "ubisoft", "ubisoft connect": "ubisoft",
  manual: "manual", "logged by hand": "manual", "by hand": "manual", hand: "manual",
  "before moth": "before_moth", before_moth: "before_moth",
};

/** A device or store name, id or logo key from anywhere in the app (PS4 and PS5 are both PlayStation); null when the map does not know it. */
export function brandIdOf(raw: string): BrandId | null {
  const key = raw.trim().toLowerCase();
  if (key in ALIASES) return ALIASES[key]!;
  if (/^ps\d/.test(key)) return "playstation";
  if (key === "generic") return "generic";
  return null;
}

/** Never null: anything unknown (Heroic, Lutris, HoYoverse, ...) is a neutral tile that reads as its initial. */
export function brandOf(raw: string): Brand {
  const id = brandIdOf(raw);
  if (id) return BRANDS[id];
  return { ...BRANDS.generic, label: raw.trim() || BRANDS.generic.label };
}

/** Moth's own PC colour is the lamp, so a theme may restyle it (`--brand-pc`); Epic is near-white and needs ink contrast on light themes (`--brand-epic`). */
const OWN: Partial<Record<BrandId, string>> = { pc: "pc", epic: "epic", manual: "manual", generic: "neutral" };
export const brandColor = (raw: string): string => {
  const b = brandOf(raw);
  const own = OWN[b.id];
  return own ? `var(--brand-${own}, ${b.color})` : b.color;
};
/** The same colour for a consumer that wrapped it in `themed()`: the maker's hex stays a `--k-` variable a theme may redefine. */
export const brandThemed = (raw: string): string => {
  const b = brandOf(raw);
  const own = OWN[b.id];
  if (b.id === "pc") return brandColor(raw);
  return own ? `var(--brand-${own}, ${themed(b.color)})` : themed(b.color);
};
export const brandLabel = (raw: string): string => brandOf(raw).label;
export const brandInitial = (raw: string): string => (Array.from(brandOf(raw).label.trim())[0] || "?").toUpperCase();

export function logoUrl(name: LogoName): string {
  return logoFiles[`./logos/${name}.svg`] ?? "";
}

/** Light fills take dark ink; the neutral greys take cream. */
export const brandInk = (raw: string): string => (["generic", "manual"].includes(brandIdOf(raw) ?? "generic") ? "#eeeaf7" : "#0b0a12");

/** Library tile order: Steam, GOG, Epic, Xbox, PlayStation, Google Play, then the rest in the order given. */
const STORE_ORDER: BrandId[] = ["steam", "gog", "epic", "xbox", "playstation", "google_play"];

export function orderStores(stores: ReadonlyArray<string>): string[] {
  const rank = (s: string) => {
    const at = STORE_ORDER.indexOf(brandIdOf(s) ?? "generic");
    return at < 0 ? STORE_ORDER.length : at;
  };
  return stores.map((s, i) => ({ s, i, r: rank(s) })).sort((a, b) => a.r - b.r || a.i - b.i).map((x) => x.s);
}

/** "On Steam · GOG": the store bar's name and tooltip. */
export const storeBarLabel = (stores: ReadonlyArray<string>): string => t("On {}", stores.map(brandLabel).join(" · "));
