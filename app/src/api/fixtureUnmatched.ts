import type { UnmatchedChange } from "../bindings/UnmatchedChange";
import type { UnmatchedView } from "../bindings/UnmatchedView";
import type { MothApi } from "./MothApi";
import { inLang } from "./fixtureLang";

/**
 * The unmatched-programs half of the dev fixture. The view is the one `moth_core::unmatched::view` generated
 * (fixtures/unmatched/view.json, written by moth-core's tests). Answering a question only removes it; the picker
 * approximates Rust's (name contains the typed words). Only imported behind `import.meta.env.DEV`.
 */

const files = import.meta.glob<UnmatchedView>("./fixtures/unmatched/view.json", { eager: true, import: "default" });

type Api = Pick<MothApi, "getUnmatched" | "getUnmatchedCandidates" | "resolveUnmatched" | "ignoreUnmatched">;

const GAMES = ["Hades", "Hades II", "Tunic", "Unpacking"];

export function unmatchedFixture(): { api: Api; owns(token: string): boolean; undo(token: string): Promise<void> } {
  let view = structuredClone(inLang<UnmatchedView>("unmatched") ?? (files["./fixtures/unmatched/view.json"] as UnmatchedView));
  const undos = new Map<string, UnmatchedView>();
  let n = 0;
  const answer = (id: string, toast: string): Promise<UnmatchedChange> => {
    const token = `fixture-unmatched-${++n}`;
    undos.set(token, view);
    view = { items: view.items.filter((i) => i.id !== id) };
    return Promise.resolve({ view: structuredClone(view), toast, undo: token });
  };
  return {
    api: {
      getUnmatched: () => Promise.resolve(structuredClone(view)),
      getUnmatchedCandidates: (id, query) => {
        const name = view.items.find((i) => i.id === id)?.name ?? "this program";
        const typed = query.trim();
        const words = typed.toLowerCase().split(/\s+/).filter(Boolean);
        const hits = words.length ? GAMES.filter((g) => words.every((w) => g.toLowerCase().includes(w))) : [];
        return Promise.resolve({
          title: `Which game is ${name}?`,
          body: "Moth will record it whenever it runs from now on, and keeps the time it already saw.",
          placeholder: "Search your games",
          query,
          hits: hits.map((g) => ({ appid: `local:${g.toLowerCase().replace(/\W+/g, "-")}`, name: g, note: null })),
          new_game_name: typed || null,
          new_game_label: typed ? `Add as new game: ${typed}` : null,
        });
      },
      resolveUnmatched: (id) => answer(id, "Added the game and saved the run."),
      ignoreUnmatched: (id) => answer(id, "Ignoring it."),
    },
    owns: (token) => undos.has(token),
    undo: (token) => {
      const before = undos.get(token);
      if (!before) return Promise.reject(new Error("Nothing to undo: that change is too old or was already undone."));
      undos.delete(token);
      view = before;
      return Promise.resolve();
    },
  };
}
