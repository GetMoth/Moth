import type { DeleteResult } from "../bindings/DeleteResult";
import type { ExportOutcome } from "../bindings/ExportOutcome";
import type { ImportOutcome } from "../bindings/ImportOutcome";
import type { MothApi } from "./MothApi";

const files = import.meta.glob<unknown>("./fixtures/settings/*.json", { eager: true, import: "default" });

function load<T>(name: string): T {
  const found = files[`./fixtures/settings/${name}.json`];
  if (!found) throw new Error(`fixture scene settings/${name} is missing; run moth-core's tests`);
  return structuredClone(found) as T;
}

/**
 * Canned answers for "Data" in `npm run dev` without Tauri: the outcomes moth-core's
 * `fixture_settings` test generated (words and all), no logic and no files.
 */
export function dataFixture(): { api: Pick<MothApi, "importFile" | "resolveCsvImportMatch" | "exportFile" | "deleteAllData" | "restartApp">; owns: (token: string) => boolean; undo: (token: string) => Promise<void> } {
  const token = "fixture-import";
  return {
    api: {
      importFile: () => Promise.resolve<ImportOutcome>({ ...load<ImportOutcome>("import-outcome"), undo: token }),
      resolveCsvImportMatch: (_tok, _key, choice) => Promise.resolve({ applied: choice !== "skip", toast: choice === "skip" ? "Skipped" : "Added", undo: choice === "skip" ? null : `${token}:held` }),
      exportFile: (kind) => Promise.resolve(load<ExportOutcome>(`export-${kind}`)),
      deleteAllData: () => Promise.resolve(load<DeleteResult>("delete-result")),
      restartApp: () => Promise.resolve(),
    },
    owns: (t) => t === token || t.startsWith(`${token}:`),
    undo: () => Promise.resolve(),
  };
}
