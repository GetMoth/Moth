import type { LibraryTile } from "../../bindings/LibraryTile";
import type { LibraryView } from "../../bindings/LibraryView";
import type { SortRanks } from "../../bindings/SortRanks";
import type { TimeBucket } from "../../bindings/TimeBucket";

/** Ticks per section. A game matches a section when it has any ticked value (none ticked: every game),
 *  and it shows when it matches every section. No status ticked is "All": games, not hidden or not-games. */
export type Filters = {
  statuses: string[];
  shelves: string[];
  times: TimeBucket[];
  stores: string[];
  platforms: string[];
  genres: string[];
  features: string[];
  query: string;
};

export type ListKey = Exclude<keyof Filters, "query">;

export const NO_FILTERS: Filters = { statuses: [], shelves: [], times: [], stores: [], platforms: [], genres: [], features: [], query: "" };

export type Chip = { key: keyof Filters; value: string; label: string };

/** Same rule as `moth_core::search`: a word is a substring, or from four letters up a near miss of one word (one slip for 4-7 letters, two for 8+, first letter right). */
export function matchesQuery(searchText: string, query: string): boolean {
  const words = query.toLowerCase().split(/\s+/).filter(Boolean);
  return words.every((w) => wordMatches(w, searchText));
}

function wordMatches(word: string, text: string): boolean {
  if (text.includes(word)) return true;
  const letters = Array.from(word);
  if (letters.length < 4) return false;
  const allowed = letters.length < 8 ? 1 : 2;
  return text.split(/[^\p{L}\p{N}]+/u).some((t) => t.startsWith(letters[0] ?? "") && slips(letters, Array.from(t), allowed) <= allowed);
}

let rowBuf = new Uint32Array(0);

export function slips(a: string[], b: string[], max: number): number {
  if (Math.abs(a.length - b.length) > max) return max + 1;
  const width = b.length + 1;
  if (rowBuf.length < width * 3) rowBuf = new Uint32Array(width * 3);
  let prev2 = 0;
  let prev = width;
  let cur = width * 2;
  const rows = rowBuf;
  for (let j = 0; j <= b.length; j++) rows[prev + j] = j;
  for (let i = 1; i <= a.length; i++) {
    rows[cur] = i;
    for (let j = 1; j <= b.length; j++) {
      let best = Math.min(rows[prev + j]! + 1, rows[cur + j - 1]! + 1, rows[prev + j - 1]! + (a[i - 1] === b[j - 1] ? 0 : 1));
      if (i > 1 && j > 1 && a[i - 1] === b[j - 2] && a[i - 2] === b[j - 1]) best = Math.min(best, rows[prev2 + j - 2]! + 1);
      rows[cur + j] = best;
    }
    const spare = prev2;
    prev2 = prev;
    prev = cur;
    cur = spare;
  }
  return rows[prev + b.length]!;
}

const anyOf = (ticked: ReadonlyArray<string>, has: ReadonlyArray<string>) => ticked.length === 0 || ticked.some((v) => has.includes(v));

/** The only status ticked, or null. Up next and Wishlist alone change the order and the footer. */
export const onlyStatus = (f: Filters): string | null => (f.statuses.length === 1 ? (f.statuses[0] ?? null) : null);

function matchesTile(t: LibraryTile, f: Filters): boolean {
  if (!anyOf(f.statuses.length ? f.statuses : ["all"], t.filter_keys)) return false;
  if (!anyOf(f.shelves, t.shelves) || !anyOf(f.stores, t.stores) || !anyOf(f.platforms, t.platforms)) return false;
  if (!anyOf(f.genres, t.genres) || !anyOf(f.features, t.features)) return false;
  // A wishlist game has no length for you yet, so the time filter leaves it be.
  if (f.times.length && !t.wishlist && !(t.time_bucket && f.times.includes(t.time_bucket))) return false;
  return matchesQuery(t.search_text, f.query);
}

function rankOf(t: LibraryTile, status: string | null, sort: keyof SortRanks): number {
  if (status === "queue") return t.up_next ?? 0;
  if (status === "wish") return t.ranks.release ?? 0;
  return t.ranks[sort] ?? 0;
}

export function visibleTiles(tiles: ReadonlyArray<LibraryTile>, f: Filters, sort: keyof SortRanks): LibraryTile[] {
  const only = onlyStatus(f);
  return tiles.filter((t) => matchesTile(t, f)).sort((a, b) => rankOf(a, only, sort) - rankOf(b, only, sort));
}

export function countTiles(tiles: ReadonlyArray<LibraryTile>, f: Filters): number {
  let n = 0;
  for (const t of tiles) if (matchesTile(t, f)) n++;
  return n;
}

/** Ticks or unticks one value. */
export function toggled<T extends string>(list: ReadonlyArray<T>, value: T): T[] {
  return list.includes(value) ? list.filter((v) => v !== value) : [...list, value];
}

export function activeChips(f: Filters, view: LibraryView): Chip[] {
  const chips: Chip[] = [];
  const statusLabel = (k: string) => view.filters.statuses.find((s) => s.key === k)?.label ?? (k === "phone" ? view.phone_elsewhere : k);
  const timeLabel = (b: string) => view.filters.time_for_you.find((x) => x.bucket === b)?.label ?? b;
  for (const v of f.statuses) chips.push({ key: "statuses", value: v, label: statusLabel(v) });
  for (const v of f.shelves) chips.push({ key: "shelves", value: v, label: v });
  for (const v of f.times) chips.push({ key: "times", value: v, label: timeLabel(v) });
  for (const key of ["stores", "platforms", "genres", "features"] as const) for (const v of f[key]) chips.push({ key, value: v, label: v });
  if (f.query.trim()) chips.push({ key: "query", value: f.query, label: `“${f.query.trim()}”` });
  return chips;
}

/** The change that takes one chip away. */
export function withoutChip(f: Filters, chip: Chip): Partial<Filters> {
  if (chip.key === "query") return { query: "" };
  return { [chip.key]: (f[chip.key] as string[]).filter((v) => v !== chip.value) };
}

export const fill = (template: string, values: Record<string, string | number>) => template.replace(/\{(\w+)\}/g, (m, k: string) => (k in values ? String(values[k]) : m));
