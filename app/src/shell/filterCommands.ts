import type { Command } from "./context";

export const PALETTE_MAX = 10;

export function filterCommands(all: ReadonlyArray<Command>, query: string): Command[] {
  const q = query.trim().toLowerCase();
  const hit = (c: Command) => !q || c.label.toLowerCase().includes(q) || (c.keywords ?? []).some((k) => k.toLowerCase().includes(q));
  return all.filter(hit).slice(0, PALETTE_MAX);
}
