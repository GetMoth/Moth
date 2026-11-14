const COPY = ["var(--k-c3aeff, #c3aeff)", "var(--k-7fd4c4, #7fd4c4)", "var(--k-e7a6d8, #e7a6d8)", "var(--k-8fb3ff, #8fb3ff)"];

const KEYED: Record<string, string> = {
  main: "var(--k-7fd4c4, #7fd4c4)",
  extras: "var(--k-8fb3ff, #8fb3ff)",
  full: "var(--k-e7a6d8, #e7a6d8)",
  pc: "var(--k-c3aeff, #c3aeff)",
  phone: "var(--k-e7a6d8, #e7a6d8)",
  steam_deck: "var(--k-8f6bff, #8f6bff)",
  switch: "var(--k-6d6786, #6d6786)",
  xbox_series_x: "var(--k-9d8fd6, #9d8fd6)",
  ps5: "var(--k-9d8fd6, #9d8fd6)",
  common: "var(--k-7fd4c4, #7fd4c4)",
  uncommon: "var(--k-8fb3ff, #8fb3ff)",
  rare: "var(--k-c3aeff, #c3aeff)",
  ultra_rare: "var(--k-e7a6d8, #e7a6d8)",
};

export function colourOf(key: string): string {
  const copy = /^copy_(\d+)$/.exec(key);
  if (copy) return COPY[Number(copy[1]) % COPY.length] ?? "var(--k-c3aeff, #c3aeff)";
  return KEYED[key] ?? "var(--k-a59fbc, #a59fbc)";
}

export const pct = (fraction: number) => `${Math.max(0, Math.min(1, fraction)) * 100}%`;
