import type { MothApi } from "../api/MothApi";
import { registerPack } from "./packs";

/** Registers every pack the licences cover; a pack that is missing or refused leaves its theme on Night. */
export async function loadPacks(api: MothApi): Promise<void> {
  const licences = await api.listLicences().catch(() => []);
  const ids = [...new Set(licences.flatMap((l) => l.themes))];
  await Promise.all(
    ids.map(async (id) => {
      const view = await api.themePack(id).catch(() => null);
      if (view) registerPack(id, view);
    }),
  );
}
