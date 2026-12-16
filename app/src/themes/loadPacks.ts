import type { MothApi, Unsubscribe } from "../api/MothApi";
import { registerPack } from "./packs";

/** Registers every pack the licences carry a key for (a membership's `themes` is just "all"); a pack that is missing or refused leaves its theme on Night. */
export async function loadPacks(api: MothApi): Promise<void> {
  const licences = await api.listLicences().catch(() => []);
  const ids = [...new Set(licences.flatMap((l) => l.packs))];
  await Promise.all(
    ids.map(async (id) => {
      const view = await api.themePack(id).catch(() => null);
      if (view) registerPack(id, view);
    }),
  );
}

/** Registers the packs again whenever the backend says themes changed: a pack downloaded in the background, or a key that arrived over sync. */
export function watchPacks(api: MothApi): Unsubscribe {
  return api.onDataChanged((change) => {
    if (change.areas.includes("themes")) void loadPacks(api);
  });
}

/** Dev only: a sibling `moth-themes` checkout is registered as if every pack were unlocked, so `?theme=void` works. */
export async function loadDevPacks(): Promise<void> {
  if (!import.meta.env.DEV && import.meta.env.VITE_BENCH !== "1") return;
  const css = import.meta.glob<string>("../../../../moth-themes/themes/*/theme.css", { eager: true, query: "?raw", import: "default" });
  const spec = import.meta.glob<string>("../../../../moth-themes/themes/*/spec.json", { eager: true, query: "?raw", import: "default" });
  const effect = import.meta.glob<string>("../../../../moth-themes/themes/*/effect.js", { eager: true, query: "?raw", import: "default" });
  for (const [path, text] of Object.entries(css)) {
    const id = /themes\/([^/]+)\/theme\.css$/.exec(path)?.[1];
    const json = id ? spec[path.replace("theme.css", "spec.json")] : undefined;
    if (id && json) registerPack(id, { css: text, spec: json, effect: effect[path.replace("theme.css", "effect.js")] ?? null });
  }
}
