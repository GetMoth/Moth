import type { FolderChange } from "../bindings/FolderChange";
import type { InstalledView } from "../bindings/InstalledView";
import type { ScanSummary } from "../bindings/ScanSummary";
import type { MothApi } from "./MothApi";

const files = import.meta.glob<unknown>("./fixtures/settings/*.json", { eager: true, import: "default" });

function load<T>(name: string): T {
  const found = files[`./fixtures/settings/${name}.json`];
  if (!found) throw new Error(`fixture scene settings/${name} is missing; run moth-core's tests`);
  return structuredClone(found) as T;
}

/**
 * Canned installed-games answers for `npm run dev` without Tauri: the view and summary moth-core's
 * `installed::fixture` test generated (words and all). Folder changes edit the list only.
 */
export function installedFixture(): { api: Pick<MothApi, "scanInstalled" | "getGameFolders" | "addGameFolder" | "removeGameFolder" | "onInstalledChanged" | "pickGameLocation" | "clearGameLocation"> } {
  let view = load<InstalledView>("installed-view");
  return {
    api: {
      scanInstalled: () => Promise.resolve<ScanSummary>(load("scan-summary")),
      getGameFolders: () => Promise.resolve(structuredClone(view)),
      addGameFolder: () => {
        view = { ...view, folders: [...view.folders, { path: "/home/mira/Games/New", label: "New", remove_label: "Remove" }] };
        return Promise.resolve<FolderChange>({ view: structuredClone(view), toast: "Added New to your game folders." });
      },
      removeGameFolder: (path) => {
        view = { ...view, folders: view.folders.filter((f) => f.path !== path) };
        return Promise.resolve<FolderChange>({ view: structuredClone(view), toast: "Removed the folder from your game folders." });
      },
      onInstalledChanged: () => () => {},
      pickGameLocation: () => Promise.resolve({ label: "dwarf-fortress", program: false }),
      clearGameLocation: () => Promise.resolve(),
    },
  };
}
