/**
 * D-pad movement over the Library on a TV, as pure functions over focus keys so it does not depend on layout: shelves are
 * rows that scroll sideways (focus sits in the second slot), the All games grid is rows of `columns` covers.
 */

export type NavRow = {
  /** Focus keys in order (a shelf's "See all" stop is its last key). */
  keys: ReadonlyArray<string>;
  /** A grid's width; `null` for a shelf. */
  columns: number | null;
};

export type NavPos = { row: number; index: number };

/** What a press did: moved, stayed (an edge), left the top of the page for the bar above, or ran off the bottom. */
export type NavResult = NavPos | "stay" | "top" | "end";

/** Grid rows a page jump skips. */
export const PAGE_ROWS = 3;

/** The first slot a shelf shows when `index` has focus: focus sits in the second slot, so the item before it leads. */
export const rowStart = (index: number): number => Math.max(0, index - 1);

/** 0 for the first item of a shelf, 1 for every other (the second slot). */
export const slotOf = (index: number): number => index - rowStart(index);

export function locate(rows: ReadonlyArray<NavRow>, key: string | null | undefined): NavPos | null {
  if (!key) return null;
  for (let row = 0; row < rows.length; row++) {
    const index = rows[row]!.keys.indexOf(key);
    if (index >= 0) return { row, index };
  }
  return null;
}

const colOf = (r: NavRow, index: number): number => (r.columns ? index % r.columns : slotOf(index));

/** Where to land in `target` when coming from a place in `slot`: the same slot in a shelf, the same column (capped at the second) in a grid. */
function land(target: NavRow, slot: number, start: number): number {
  const index = target.columns ? slot : start + slot;
  return Math.max(0, Math.min(target.keys.length - 1, index));
}

/** `starts(row)` is the first item a shelf currently shows. */
export function step(rows: ReadonlyArray<NavRow>, at: NavPos, dir: "left" | "right" | "up" | "down", starts: (row: number) => number): NavResult {
  const r = rows[at.row]!;
  const last = r.keys.length - 1;
  if (dir === "left" || dir === "right") {
    const d = dir === "left" ? -1 : 1;
    const next = at.index + d;
    if (next < 0 || next > last) return "stay";
    if (r.columns && Math.floor(next / r.columns) !== Math.floor(at.index / r.columns)) return "stay";
    return { row: at.row, index: next };
  }
  const d = dir === "up" ? -1 : 1;
  if (r.columns) {
    const gridRow = Math.floor(at.index / r.columns);
    const lastRow = Math.floor(last / r.columns);
    if (gridRow + d >= 0 && gridRow + d <= lastRow) return { row: at.row, index: Math.min(at.index + d * r.columns, last) };
    if (d < 0 && at.row > 0) return { row: at.row - 1, index: land(rows[at.row - 1]!, Math.min(colOf(r, at.index), 1), starts(at.row - 1)) };
    return d < 0 ? "top" : "end";
  }
  const to = at.row + d;
  if (to < 0) return "top";
  if (to >= rows.length) return "end";
  return { row: to, index: land(rows[to]!, slotOf(at.index), starts(to)) };
}

/** LT / RT on a shelf: the whole previous or next shelf (the grid counts as the last one). */
export function shelfJump(rows: ReadonlyArray<NavRow>, at: NavPos, d: 1 | -1, starts: (row: number) => number): NavPos | null {
  const to = at.row + d;
  if (to < 0 || to >= rows.length) return null;
  const from = rows[at.row]!;
  return { row: to, index: land(rows[to]!, Math.min(colOf(from, at.index), 1), starts(to)) };
}

/** LT / RT in the grid: a page of rows. Before the first row it hands over to the shelf above, after the last it stops on the last cover. */
export function pageJump(rows: ReadonlyArray<NavRow>, at: NavPos, d: 1 | -1, starts: (row: number) => number): NavPos | null {
  const r = rows[at.row]!;
  if (!r.columns) return shelfJump(rows, at, d, starts);
  const gridRow = Math.floor(at.index / r.columns);
  const lastRow = Math.floor((r.keys.length - 1) / r.columns);
  const target = gridRow + d * PAGE_ROWS;
  if (target < 0) return gridRow === 0 ? shelfJump(rows, at, -1, starts) : { row: at.row, index: at.index % r.columns };
  if (target > lastRow) return gridRow === lastRow ? null : { row: at.row, index: r.keys.length - 1 };
  return { row: at.row, index: Math.min(target * r.columns + (at.index % r.columns), r.keys.length - 1) };
}

export const LETTERS: ReadonlyArray<string> = Array.from("ABCDEFGHIJKLMNOPQRSTUVWXYZ");

/** A game's place in the A to Z strip. */
export function letterOf(name: string): string {
  const first = name.trim().charAt(0).toUpperCase();
  return first >= "A" && first <= "Z" ? first : "#";
}

/** The first index whose name starts at or after `letter`, for a list sorted A to Z; the last when none does. */
export function indexForLetter(names: ReadonlyArray<string>, letter: string): number {
  const i = names.findIndex((n) => {
    const l = letterOf(n);
    return l !== "#" && l >= letter;
  });
  return i >= 0 ? i : Math.max(0, names.length - 1);
}
