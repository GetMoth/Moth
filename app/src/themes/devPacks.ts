import { registerPack } from "./packs";

export function registerDevPacks(): void {
  const css = import.meta.glob<string>("../../../../moth-themes/themes/*/theme.css", { eager: true, query: "?raw", import: "default" });
  const spec = import.meta.glob<string>("../../../../moth-themes/themes/*/spec.json", { eager: true, query: "?raw", import: "default" });
  const effect = import.meta.glob<string>("../../../../moth-themes/themes/*/effect.js", { eager: true, query: "?raw", import: "default" });
  for (const [path, text] of Object.entries(css)) {
    const id = /themes\/([^/]+)\/theme\.css$/.exec(path)?.[1];
    const json = id ? spec[path.replace("theme.css", "spec.json")] : undefined;
    if (id && json) registerPack(id, { css: text, spec: json, effect: effect[path.replace("theme.css", "effect.js")] ?? null });
  }
}
