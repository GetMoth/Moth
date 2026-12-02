import { MKP } from "./mark";
import { t } from "../i18n/t";

/** The colours a theme gives the generated cover art (inline CSS layers, and the share canvas's SVG): plain values, not CSS variables. */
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
const cacheFor = (all: Map<ArtPalette, Map<string, string>>, pal: ArtPalette) => {
  let m = all.get(pal);
  if (!m) all.set(pal, (m = new Map()));
  return m;
};

/** The placeholder as a 600x900 SVG, for the share canvas only (a canvas needs an image); pages draw `art()`, which is CSS. */
export function artSvg(name: string, pal: ArtPalette = NIGHT_ART): string {
  const h = artHash(name);
  const [c1, c2] = artColors(name, pal);
  const { ground, faint, light, wing, ink } = pal;
  const L = artLines(name);
  const n = L.length;
  const cx = 150 + (h % 300);
  const cy = 180 + (h % 160);
  const text =(fn: (t: string, i: number) => string) => L.map(fn).join("");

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
  const ini = esc(artInitials(name));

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
        "<text x='44' y='840' font-family='Arial,Helvetica,sans-serif' font-weight='700' font-size='26' letter-spacing='4' fill='#ffffff' fill-opacity='.7'>" + esc(t("No cover yet")) + "</text></svg>"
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

/** A palette colour as it may go into inline CSS: a pack is data, so anything but a plain colour becomes transparent. */
export function artColour(c: string): string {
  return /^#[0-9a-f]{3,8}$/i.test(c) || /^[a-z]{3,20}$/i.test(c) || /^(rgb|hsl)a?\([\d\s.,%/+-]*\)$/i.test(c) ? c : "transparent";
}

const fade = (c: string, pct: number) => `color-mix(in srgb, ${artColour(c)} ${pct}%, transparent)`;
/** `n` of `of` (the 600x900 drawing) as a CSS percentage. */
const pc = (n: number, of: number) => `${+((n / of) * 100).toFixed(3)}%`;

/** The style 2 initials: the first code point of the first two words. */
export function artInitials(name: string): string {
  const words = name.replace(/[:\-–]/g, " ").split(/\s+/).filter(Boolean);
  return words.slice(0, 2).map((w) => Array.from(w)[0] ?? "").join("");
}

/**
 * The generated placeholder as CSS background layers: the same four styles, colours and shapes as `artSvg` drawn with gradients only,
 * so a missing cover costs no image document. The lettering is not part of it: `CoverArt` draws it as text over these layers.
 */
export function artLayers(name: string, pal: ArtPalette = NIGHT_ART): string {
  const h = artHash(name);
  const [c1, c2] = artColors(name, pal).map(artColour) as [string, string];
  const ground = artColour(pal.ground);
  const cx = 150 + (h % 300);
  const cy = 180 + (h % 160);
  switch (artStyle(name)) {
    case 0:
      return [
        `linear-gradient(transparent ${pc(640, 900)}, ${fade(pal.ground, 35)} 0)`,
        `radial-gradient(${pc(190, 600)} ${pc(190, 900)} at ${pc(cx, 600)} ${pc(cy, 900)}, ${fade(pal.light, 55)}, transparent)`,
        `repeating-linear-gradient(90deg, rgb(255 255 255 / 0.02) 0 1px, transparent 1px ${pc(30, 600)})`,
        `repeating-linear-gradient(rgb(255 255 255 / 0.02) 0 1px, transparent 1px ${pc(30, 900)})`,
        `radial-gradient(80% 80% at 50% 30%, ${c1}, ${c2} 60%, ${ground})`,
      ].join(", ");
    case 1:
      return `linear-gradient(${c2} ${pc(520, 900)}, color-mix(in srgb, #ffffff 18%, ${c1}) 0 ${pc(528, 900)}, ${c1} 0)`;
    case 2: {
      const rings = [0, 1, 2, 3, 4, 5].map((k) => {
        const r = 90 + k * 70;
        const w = 18 - k * 2;
        const a = pc(r - w / 2, 600);
        const b = pc(r + w / 2, 600);
        return `transparent ${a}, ${fade(c1, Math.round((75 - k * 11) * 10) / 10)} ${a} ${b}, transparent ${b}`;
      });
      return `radial-gradient(100% ${pc(600, 900)} at ${pc(cx, 600)} ${pc(cy + 260, 900)}, ${rings.join(", ")}), linear-gradient(${artColour(pal.faint)}, ${artColour(pal.faint)})`;
    }
    default: {
      const band = fade(pal.ground, 55);
      const stripes = Array.from({ length: 9 }, (_, k) => {
        const y = 520 + k * 42;
        return `transparent ${pc(y, 900)}, ${band} ${pc(y, 900)} ${pc(y + 6 + k * 3, 900)}, transparent ${pc(y + 6 + k * 3, 900)}`;
      });
      return [
        `radial-gradient(${pc(150, 600)} ${pc(150, 900)} at 50% ${pc(520, 900)}, ${fade(pal.wing[0], 14)} 100%, transparent 0)`,
        `linear-gradient(${stripes.join(", ")})`,
        `linear-gradient(${ground}, ${c2} 55%, ${c1})`,
      ].join(", ");
    }
  }
}

/** The placeholder's CSS background layers for `name`, cached per palette (`artLayers`). No image document, so it is cheap to draw. */
export function art(name: string, pal: ArtPalette = NIGHT_ART): string {
  const cache = cacheFor(caches, pal);
  const hit = cache.get(name);
  if (hit) {
    remember(cache, name, hit);
    return hit;
  }
  const value = artLayers(name, pal);
  remember(cache, name, value);
  return value;
}

/** A missing cover on a TV: a flat surface colour (the name is text the cover draws over it, `.m-cover-name`). */
export function flatArt(pal: ArtPalette = NIGHT_ART): string {
  const c = artColour(pal.flat);
  return `linear-gradient(${c}, ${c})`;
}
