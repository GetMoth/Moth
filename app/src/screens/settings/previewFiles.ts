const files = import.meta.glob<string>("../../themes/cards/*.webp", { eager: true, query: "?url", import: "default" });
const pick = (loop: boolean): Record<string, string> =>
  Object.fromEntries(
    Object.entries(files)
      .map(([path, url]) => [path.replace(/^.*\//, "").replace(/\.webp$/, ""), url] as const)
      .filter(([name]) => name.endsWith(".loop") === loop)
      .map(([name, url]) => [name.replace(/\.loop$/, ""), url]),
  );
export const STILLS = pick(false);
export const LOOPS = pick(true);

export const hasPreview = (theme: string) => Object.hasOwn(STILLS, theme);
