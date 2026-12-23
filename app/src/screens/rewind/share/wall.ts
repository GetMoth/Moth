import type { Shape } from "./theme";

export const WALL_TILT = -10;
export const WALL_COVER_RATIO = 1.5;
export const WALL_WIDE_WIDTH = 326;
export const WALL_FADE: readonly (readonly [at: number, visible: number])[] = [[0.6, 1], [0.7, 0.82], [0.8, 0.5], [0.9, 0.18], [1, 0]];

const GAP = 7;
const COVER: Record<Shape, number> = { story: 80, square: 86, wide: 94 };
const COS = Math.cos((WALL_TILT * Math.PI) / 180);
const SIN = Math.sin((WALL_TILT * Math.PI) / 180);

/** The wall's region (its size, and whether the card reads right to left) and the shape it sits on. */
export type WallGeometry = { shape: Shape; w: number; h: number; rtl: boolean };

/** A cover's top-left corner in the tilted space centred on the region, the game it shows, and the corner a finished tick fits in (0 top right, 1 top left, 2 bottom right, 3 bottom left), if any. */
export type WallCell = { x: number; y: number; game: number; again: boolean; tick: number | null };

/** How visible the wall is at `p`, from its outer edge (0) to the text (1). */
export function fadeAt(p: number): number {
  if (p <= WALL_FADE[0]![0]) return 1;
  const i = WALL_FADE.findIndex(([at]) => at >= p);
  if (i < 0) return 0;
  const [a, va] = WALL_FADE[i - 1]!;
  const [b, vb] = WALL_FADE[i]!;
  return va + ((p - a) / (b - a)) * (vb - va);
}

function visibleAt({ shape, w, h, rtl }: WallGeometry, x: number, y: number): number {
  if (x < 0 || y < 0 || x > w || y > h) return 0;
  return fadeAt(shape === "wide" ? (rtl ? x / w : 1 - x / w) : y / h);
}

const SPOTS: readonly (readonly [number, number])[] = [[1, 0], [0, 0], [1, 1], [0, 1]];

type Candidate = { x: number; y: number; seen: number; tick: number | null };

function candidates(geo: WallGeometry, cover: number): Candidate[] {
  const { shape, w, h } = geo;
  const ch = cover * WALL_COVER_RATIO;
  const toRegion = (x: number, y: number): [number, number] => [w / 2 + x * COS - y * SIN, h / 2 + x * SIN + y * COS];
  const clear = (x: number, y: number, u: number, v: number) => {
    const [px, py] = toRegion(x + u * cover, y + v * ch);
    const corner = Math.min(px, w - px) + Math.min(py, shape === "wide" ? h - py : 999);
    return px > 3 && px < w - 3 && py > 3 && corner > 16 && visibleAt(geo, px, py) > 0.75;
  };
  const out: Candidate[] = [];
  const cols = Math.ceil((w + h) / cover) + 2;
  for (let c = -cols; c <= cols; c++)
    for (let k = -4; k <= 4; k++) {
      const x = (c - 0.5) * (cover + GAP);
      const y = (k - 0.5) * (ch + GAP) + (Math.abs(c) % 2) * ch * 0.3;
      let seen = 0;
      for (let i = 0; i < 100; i++) seen += visibleAt(geo, ...toRegion(x + (((i % 10) + 0.5) / 10) * cover, y + ((Math.floor(i / 10) + 0.5) / 10) * ch)) / 100;
      if (seen <= 0.01) continue;
      const tick = SPOTS.findIndex(([u, v]) => clear(x, y, u, v) && clear(x, y, u ? 1 - 18 / cover : 18 / cover, v) && clear(x, y, u, v ? 1 - 18 / ch : 18 / ch));
      out.push({ x, y, seen, tick: tick < 0 ? null : tick });
    }
  return out.sort((a, b) => b.seen - a.seen);
}

/** The cover width the wall uses for `games` covers: smaller walls of fewer games get larger covers. */
export const wallCoverWidth = (shape: Shape, games: number) => COVER[shape] * (games >= 7 ? 1 : games >= 4 ? 1.3 : games >= 2 ? 1.75 : 2.4);

/**
 * Places covers on the tilted wall, most visible places first. Games that are done come first, each game gets one place, and the places left repeat the game farthest from its own copies.
 * `done` has one flag per game, in the order of the covers; a cell's `game` indexes it.
 */
export function placeWall(geo: WallGeometry, done: readonly boolean[]): { cover: number; cells: WallCell[] } {
  const cover = wallCoverWidth(geo.shape, done.length);
  const order = [...done.keys()].sort((a, b) => Number(done[b]) - Number(done[a]));
  const placed: { x: number; y: number; game: number }[] = [];
  const cells = candidates(geo, cover).map((c, i): WallCell => {
    const far = (g: number) => Math.min(...placed.filter((p) => p.game === g).map((p) => Math.hypot(p.x - c.x, p.y - c.y)));
    const game = i < order.length ? order[i]! : [...order].sort((a, b) => far(b) - far(a))[0]!;
    placed.push({ x: c.x, y: c.y, game });
    return { x: c.x, y: c.y, game, again: i >= order.length, tick: c.tick };
  });
  return { cover, cells };
}
