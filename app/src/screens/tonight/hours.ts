export function hoursOf(label: string): number | null {
  const h = /^(\d+(?:\.\d+)?)h$/.exec(label);
  if (h) return Number(h[1]);
  const m = /^(\d+)m$/.exec(label);
  return m ? Number(m[1]) / 60 : null;
}

export function fractionsOf(labels: ReadonlyArray<string>): Array<number | null> {
  const hours = labels.map(hoursOf);
  const max = Math.max(0.01, ...hours.map((h) => h ?? 0));
  return hours.map((h) => (h == null ? null : h / max));
}
