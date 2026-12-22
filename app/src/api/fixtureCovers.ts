import type { CoverControls } from "../bindings/CoverControls";
import type { CoverSearchView } from "../bindings/CoverSearchView";
import type { LibraryChange } from "../bindings/LibraryChange";
import type { PickerSource } from "../bindings/PickerSource";
import type { MothApi } from "./MothApi";

type Host = Pick<MothApi, "getLibraryView" | "getGameCard">;

/**
 * Cover controls for `npm run dev` without Tauri: a custom cover is a flag per game, the picker lists
 * canned results per source (slots are kept per source and a pick clears both sources' slots, like Rust), and no file dialog opens
 * (changing a cover just sets the flag). The words are the ones Rust writes in `moth_core::cover_view`; this file holds no logic beyond the flag.
 */
export function coversFixture(host: Host): { api: Pick<MothApi, "getArtReport" | "getCoverControls" | "changeCover" | "removeCustomCover" | "searchCoverOptions" | "searchSgdbCoverOptions" | "chooseCover">; owns: (token: string) => boolean; undo: (token: string) => Promise<void> } {
  const custom = new Set<string>(["local:zzz", "local:zenless-zone-zero"]);
  const undos = new Map<string, () => void>();
  let next = 0;

  const controls = (appid: string): CoverControls => ({
    title: "Cover",
    source_line: custom.has(appid) ? "Your own picture." : "From Steam.",
    change_label: "Change cover",
    remove_label: custom.has(appid) ? "Remove custom cover" : null,
    search_label: "Choose from search",
  });

  const done = async (appid: string, toast: (name: string) => string, mutate: (own: Set<string>) => void): Promise<LibraryChange> => {
    const was = custom.has(appid);
    mutate(custom);
    const token = `fixture-cover-${next++}`;
    undos.set(token, () => void (was ? custom.add(appid) : custom.delete(appid)));
    const library = await host.getLibraryView();
    const card = await host.getGameCard(appid).catch(() => null);
    return { library, card, toast: toast(card?.header.name ?? appid), undo: token };
  };
  const slots: Record<PickerSource, Map<string, string[]>> = { lutris: new Map(), sgdb: new Map() };
  const remember = (source: PickerSource, appid: string, view: CoverSearchView): CoverSearchView => {
    slots[source].set(appid, view.options.map((o) => o.title));
    return view;
  };
  const nameOf = async (appid: string) => (await host.getGameCard(appid).catch(() => null))?.header.name ?? appid;

  const search = (game: string): CoverSearchView => ({
    title: "Choose a cover",
    query: game,
    body: `Pictures from lutris.net for \u201c${game}\u201d. Only the game's name was sent.`,
    empty_text: `lutris.net has no cover for \u201c${game}\u201d. Use Change cover to pick a picture.`,
    options: [0, 1, 2].map((index) => ({ index, title: `Result ${index + 1}`, meta: "2024 · cover", url: "", wide: false })),
  });

  const sgdb = (game: string): CoverSearchView => ({
    title: "Choose a cover",
    query: game,
    body: `No clear match for \u201c${game}\u201d. These are the closest results, labelled by game. Searching sent the game's name and your key to steamgriddb.com, and nothing else.`,
    empty_text: `No usable cover for \u201c${game}\u201d. Try lutris.net, or use Change cover to pick a picture.`,
    options: ["Hades", "Hades II"].map((title, index) => ({ index, title, meta: "cover", url: "", wide: false })),
  });

  return {
    api: {
      getArtReport: () => Promise.resolve("Art: 880 of 902 games have covers · 22 use the generated placeholder"),
      getCoverControls: (appid) => Promise.resolve(controls(appid)),
      changeCover: (appid) => done(appid, (name) => `Changed the cover of ${name}.`, (own) => void own.add(appid)),
      removeCustomCover: (appid) => done(appid, (name) => `Removed the custom cover of ${name}.`, (own) => void own.delete(appid)),
      searchCoverOptions: (appid, query) => (query?.trim() ? Promise.resolve(query.trim()) : nameOf(appid)).then((name) => remember("lutris", appid, search(name))),
      searchSgdbCoverOptions: (appid, query) => (query?.trim() ? Promise.resolve(query.trim()) : nameOf(appid)).then((name) => remember("sgdb", appid, sgdb(name))),
      chooseCover: (appid, source, index) => {
        const title = slots[source].get(appid)?.[index];
        if (title === undefined) return Promise.reject(new Error("Picture unavailable. Search again."));
        slots.lutris.delete(appid);
        slots.sgdb.delete(appid);
        return done(appid, (name) => `Picked a cover for ${name}.`, (own) => void own.add(appid));
      },
    },
    owns: (token) => undos.has(token),
    undo: (token) => {
      undos.get(token)?.();
      undos.delete(token);
      return Promise.resolve();
    },
  };
}
