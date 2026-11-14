import { MKP } from "./mark";
import { t } from "../i18n/t";

/** The colours a theme gives the generated cover art (canvas-free SVG, so it cannot read CSS). */
export type ArtPalette = {
  /** Background pairs, light then deep; one is picked per game. */
  pairs: ReadonlyArray<readonly [string, string]>;
  ground: string;
  faint: string;
  light: string;
  wing: readonly [string, string, string];
  ink: string;
  flat: string;
  flatInk: string;
};

export const NIGHT_ART: ArtPalette = {
  pairs: [
    ["#7652e6", "#1a1240"],
    ["#a8407e", "#280c24"],
    ["#2f68a0", "#0c1830"],
    ["#277d72", "#0a1e1b"],
    ["#a63a4c", "#250b12"],
    ["#5a3db8", "#120e24"],
  ],
  ground: "#0b0a14",
  faint: "#0d0b16",
  light: "#ffb347",
  wing: ["#fff1d6", "#ffb347", "#e0602a"],
  ink: "#eeeaf7",
  flat: "#15131f",
  flatInk: "#c9c4da",
};

export const ART_COLORS = NIGHT_ART.pairs;

export function artHash(name: string): number {
  let h = 7;
  for (const ch of name) h = (h * 31 + ch.charCodeAt(0)) >>> 0;
  return h;
}

export function artStyle(name: string): 0 | 1 | 2 | 3 {
  return ((artHash(name) >> 3) % 4) as 0 | 1 | 2 | 3;
}

export function artColors(name: string, pal: ArtPalette = NIGHT_ART): readonly [string, string] {
  return pal.pairs[artHash(name) % pal.pairs.length] ?? pal.pairs[0]!;
}

export function artLines(name: string): string[] {
  const words = name.replace(/[:\-–]/g, " ").split(/\s+/).filter(Boolean);
  const lines: string[] = [];
  let cur = "";
  for (const w of words) {
    if ((cur + " " + w).trim().length > 11 && cur) {
      lines.push(cur);
      cur = w;
    } else cur = (cur + " " + w).trim();
  }
  if (cur) lines.push(cur);
  return lines.slice(0, 4);
}

const esc = (x: string) => x.toUpperCase().replace(/&/g, "and").replace(/[<>"#%]/g, "").replace(/'/g, "&apos;");
const FONT = "Arial Black,Arial,Helvetica,sans-serif";
const HEAD = "<svg xmlns='http://www.w3.org/2000/svg' width='600' height='900' viewBox='0 0 600 900'>";

const CACHE_CAP = 3000;

function remember(map: Map<string, string>, name: string, value: string) {
  map.delete(name);
  map.set(name, value);
  if (map.size > CACHE_CAP) map.delete(map.keys().next().value as string);
}

const caches = new Map<ArtPalette, Map<string, string>>();
const flatCaches = new Map<ArtPalette, Map<string, string>>();
const cacheFor = (all: Map<ArtPalette, Map<string, string>>, pal: ArtPalette) => {
  let m = all.get(pal);
  if (!m) all.set(pal, (m = new Map()));
  return m;
};

export function artSvg(name: string, pal: ArtPalette = NIGHT_ART): string {
  const h = artHash(name);
  const [c1, c2] = artColors(name, pal);
  const { ground, faint, light, wing, ink } = pal;
  const words = name.replace(/[:\-–]/g, " ").split(/\s+/).filter(Boolean);
  const L = artLines(name);
  const n = L.length;
  const cx = 150 + (h % 300);
  const cy = 180 + (h % 160);
  const text = (fn: (t: string, i: number) => string) => L.map(fn).join("");

  const moth =
    HEAD +
    "<defs><radialGradient id='g' cx='.5' cy='.3' r='.8'><stop offset='0' stop-color='" + c1 + "'/><stop offset='.6' stop-color='" + c2 + "'/><stop offset='1' stop-color='" + ground + "'/></radialGradient>" +
    "<radialGradient id='l' cx='.5' cy='.5' r='.5'><stop offset='0' stop-color='" + light + "' stop-opacity='.55'/><stop offset='1' stop-color='" + light + "' stop-opacity='0'/></radialGradient>" +
    "<linearGradient id='mw' x1='0' y1='0' x2='0' y2='1'><stop offset='0' stop-color='" + wing[0] + "'/><stop offset='.45' stop-color='" + wing[1] + "'/><stop offset='1' stop-color='" + wing[2] + "'/></linearGradient>" +
    "<pattern id='p' width='30' height='30' patternUnits='userSpaceOnUse'><path d='M30 0H0V30' fill='none' stroke='#ffffff' stroke-opacity='.05'/></pattern></defs>" +
    "<rect width='600' height='900' fill='url(#g)'/><rect width='600' height='900' fill='url(#p)'/>" +
    "<circle cx='" + cx + "' cy='" + cy + "' r='190' fill='url(#l)'/>" +
    "<g transform='translate(" + (cx - 96) + " " + (cy - 93) + ") scale(.2)'><path d='" + MKP.wings + "' fill='url(#mw)'/><path d='" + MKP.head + "' fill='" + wing[0] + "'/><path d='" + MKP.btns + "' fill='" + ground + "'/></g>";

  const title = text(
    (tt, i) => "<text x='44' y='" + (150 + i * 69) + "' text-anchor='start' font-family='" + FONT + "' font-weight='900' font-size='64' letter-spacing='-1' fill='" + ink + "'>" + esc(tt) + "</text>",
  );
  const ini = esc(words.slice(0, 2).map((w) => Array.from(w)[0] ?? "").join(""));

  switch (artStyle(name)) {
    case 0:
      return (
        moth +
        "<rect y='640' width='600' height='260' fill='" + ground + "' fill-opacity='.35'/>" +
        text((tt, i) => "<text x='44' y='" + (850 - (n - 1) * 46 + i * 46) + "' font-family='" + FONT + "' font-weight='900' font-size='42' letter-spacing='-1' fill='" + ink + "' fill-opacity='.92'>" + esc(tt) + "</text>") +
        "</svg>"
      );
    case 1:
      return (
        HEAD +
        "<rect width='600' height='900' fill='" + c2 + "'/><rect y='520' width='600' height='380' fill='" + c1 + "'/><rect y='520' width='600' height='8' fill='#ffffff' fill-opacity='.18'/>" +
        title +
        "<text x='44' y='840' font-family='Arial,Helvetica,sans-serif' font-weight='700' font-size='26' letter-spacing='4' fill='#ffffff' fill-opacity='.7'>" + esc(t("NO COVER YET")) + "</text></svg>"
      );
    case 2:
      return (
        HEAD +
        "<rect width='600' height='900' fill='" + faint + "'/>" +
        [0, 1, 2, 3, 4, 5].map((k) => "<circle cx='" + cx + "' cy='" + (cy + 260) + "' r='" + (90 + k * 70) + "' fill='none' stroke='" + c1 + "' stroke-opacity='" + (0.75 - k * 0.11).toFixed(2) + "' stroke-width='" + (18 - k * 2) + "'/>").join("") +
        "<text x='300' y='" + (cy + 300) + "' text-anchor='middle' font-family='" + FONT + "' font-weight='900' font-size='150' fill='" + ink + "'>" + ini + "</text>" +
        text((tt, i) => "<text x='44' y='" + (840 - (n - 1) * 43 + i * 43) + "' text-anchor='start' font-family='" + FONT + "' font-weight='900' font-size='40' letter-spacing='-1' fill='" + ink + "'>" + esc(tt) + "</text>") +
        "</svg>"
      );
    default:
      return (
        HEAD +
        "<defs><linearGradient id='s' x1='0' y1='0' x2='0' y2='1'><stop offset='0' stop-color='" + ground + "'/><stop offset='.55' stop-color='" + c2 + "'/><stop offset='1' stop-color='" + c1 + "'/></linearGradient></defs><rect width='600' height='900' fill='url(#s)'/>" +
        Array.from({ length: 9 }, (_, k) => "<rect x='0' y='" + (520 + k * 42) + "' width='600' height='" + (6 + k * 3) + "' fill='" + ground + "' fill-opacity='.55'/>").join("") +
        "<circle cx='300' cy='520' r='150' fill='" + wing[0] + "' fill-opacity='.14'/>" +
        text((tt, i) => "<text x='300' y='" + (110 + i * 63) + "' text-anchor='middle' font-family='" + FONT + "' font-weight='900' font-size='58' letter-spacing='-1' fill='" + ink + "'>" + esc(tt) + "</text>") +
        "</svg>"
      );
  }
}

export function art(name: string, pal: ArtPalette = NIGHT_ART): string {
  const cache = cacheFor(caches, pal);
  const hit = cache.get(name);
  if (hit) {
    remember(cache, name, hit);
    return hit;
  }
  const value = 'url("data:image/svg+xml,' + encodeURIComponent(artSvg(name, pal)) + '")';
  remember(cache, name, value);
  return value;
}

/** A missing cover on a TV: a flat surface tile with only the game's name, centred. */
export function flatArt(name: string, pal: ArtPalette = NIGHT_ART): string {
  const flatCache = cacheFor(flatCaches, pal);
  const hit = flatCache.get(name);
  if (hit) {
    remember(flatCache, name, hit);
    return hit;
  }
  const lines = artLines(name);
  const size = lines.length > 2 ? 52 : 64;
  const top = 450 - ((lines.length - 1) * size * 1.15) / 2 + size * 0.35;
  const svg =
    HEAD +
    "<rect width='600' height='900' fill='" + pal.flat + "'/>" +
    lines.map((line, i) => "<text x='300' y='" + (top + i * size * 1.15).toFixed(0) + "' text-anchor='middle' font-family='" + FONT + "' font-weight='900' font-size='" + size + "' letter-spacing='-1' fill='" + pal.flatInk + "'>" + esc(line) + "</text>").join("") +
    "</svg>";
  const value = 'url("data:image/svg+xml,' + encodeURIComponent(svg) + '")';
  remember(flatCache, name, value);
  return value;
}
