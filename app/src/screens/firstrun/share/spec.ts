import type { CoverRef } from "../../../bindings/CoverRef";
import type { FirstRunShareLine } from "../../../bindings/FirstRunShareLine";
import type { FirstRunShareShape } from "../../../bindings/FirstRunShareShape";
import type { FirstRunView } from "../../../bindings/FirstRunView";

/** The first-run share image (frames 1s and 1t): the numbers are the reveal's own, the covers are the person's own. */
export type FirstRunShareSpec = {
  kind: "firstrun";
  shape: FirstRunShareShape;
  name: string;
  handle: string | null;
  showName: boolean;
  title: string;
  bigNumber: string;
  bigUnit: string;
  sub: string;
  stats: FirstRunShareLine[];
  covers: CoverRef[];
};

/** Card size in CSS px and the PNG it is saved as: 1080 x 1350 portrait, 1920 x 1080 landscape. */
export const FIRST_RUN_SIZES: Record<FirstRunShareShape, { w: number; h: number; png: { w: number; h: number } }> = {
  portrait: { w: 360, h: 450, png: { w: 1080, h: 1350 } },
  landscape: { w: 640, h: 360, png: { w: 1920, h: 1080 } },
};

export const MOSAIC_COVERS = 9;

/** The most played game first, then the covers in the order the view lists them; never a game that is not in the person's library. */
export function ownCovers(view: FirstRunView, limit = MOSAIC_COVERS): CoverRef[] {
  const lit = view.reveal?.lit ?? null;
  const out: CoverRef[] = lit ? [{ appid: lit.appid, name: lit.name }] : [];
  for (const c of view.lighting?.covers ?? []) {
    if (out.length >= limit) break;
    if (!out.some((o) => o.appid === c.appid)) out.push({ appid: c.appid, name: c.appid });
  }
  return out.slice(0, limit);
}

export type Who = { name: string; handle: string | null };

/** Everything on the image comes from the view: `share` holds the stats each shape carries (moth-core `share_stats`). */
export function firstRunShareSpec(view: FirstRunView, who: Who, shape: FirstRunShareShape, showName: boolean): FirstRunShareSpec | null {
  const r = view.reveal;
  if (!r) return null;
  return {
    kind: "firstrun",
    shape,
    name: who.name,
    handle: who.handle,
    showName,
    title: r.title,
    bigNumber: r.big_number,
    bigUnit: r.big_unit,
    sub: r.sub,
    stats: shape === "portrait" ? r.share.portrait : r.share.landscape,
    covers: ownCovers(view),
  };
}
