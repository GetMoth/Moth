import type { Dir } from "../shell/tv";

export type KeyKind = "char" | "space" | "delete" | "clear" | "submit";

export type KeyDef = { id: string; label: string; kind: KeyKind; /** Width in the ten columns of a letter row. */ span: number; icon?: string };

export const COLUMNS = 10;

const chars = (row: string): KeyDef[] => Array.from(row).map((c) => ({ id: c, label: c, kind: "char", span: 1 }));

/** Frame 1k: four rows of ten, then Space, Delete, Clear and Show results across the same ten columns. */
export const ROWS: ReadonlyArray<ReadonlyArray<KeyDef>> = [
  chars("1234567890"),
  chars("qwertyuiop"),
  chars("asdfghjkl'"),
  chars("zxcvbnm,.-"),
  [
    { id: "space", label: "Space", kind: "space", span: 4, icon: "arrow-line-down" },
    { id: "delete", label: "Delete", kind: "delete", span: 2, icon: "backspace" },
    { id: "clear", label: "Clear", kind: "clear", span: 2 },
    { id: "submit", label: "Show results", kind: "submit", span: 2 },
  ],
];

export type KeyPos = { row: number; col: number };

export const DEFAULT_KEY = "q";

export function find(id: string, rows: ReadonlyArray<ReadonlyArray<KeyDef>> = ROWS): KeyPos | undefined {
  for (let row = 0; row < rows.length; row++) {
    const col = rows[row]!.findIndex((k) => k.id === id);
    if (col >= 0) return { row, col };
  }
  return undefined;
}

function startOf(row: ReadonlyArray<KeyDef>, col: number): number {
  return row.slice(0, col).reduce((n, k) => n + k.span, 0);
}

/** The text after pressing a key. Space never starts the text or doubles up; a long text loses one letter, not one code unit. */
export function applyKey(value: string, key: KeyDef): string {
  switch (key.kind) {
    case "char":
      return value + key.label;
    case "space":
      return value === "" || value.endsWith(" ") ? value : `${value} `;
    case "delete":
      return Array.from(value).slice(0, -1).join("");
    case "clear":
      return "";
    default:
      return value;
  }
}

/** One D-pad step on the keyboard, or the same place at an edge. Up and down keep the column the key's middle is over. */
export function stepKey(at: KeyPos, dir: Dir, rows: ReadonlyArray<ReadonlyArray<KeyDef>> = ROWS): KeyPos {
  const row = rows[at.row]!;
  if (dir[1] === 0) return { row: at.row, col: Math.max(0, Math.min(row.length - 1, at.col + dir[0])) };
  const next = at.row + dir[1];
  const target = rows[next];
  if (!target) return at;
  const middle = startOf(row, at.col) + row[at.col]!.span / 2;
  const col = target.findIndex((_, c) => startOf(target, c) <= middle && middle < startOf(target, c) + target[c]!.span);
  return { row: next, col: Math.max(0, col) };
}
