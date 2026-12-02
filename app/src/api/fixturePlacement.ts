import type { PlacementChange } from "../bindings/PlacementChange";
import type { PlacementView } from "../bindings/PlacementView";
import type { MothApi } from "./MothApi";
import { inLang } from "./fixtureLang";

/**
 * The store-hours half of the dev fixture. The pending view is the one
 * `moth_core::placement::view` generated (fixtures/placement/pending.json,
 * written by moth-core's tests). Answering a question only removes it from
 * the view; the check approximates Rust's (sums only). Only imported behind
 * `import.meta.env.DEV`.
 */

const files = import.meta.glob<PlacementView>("./fixtures/placement/pending.json", { eager: true, import: "default" });

type Api = Pick<MothApi, "getPendingPlacements" | "checkPlacement" | "placeStoreHours" | "markNotPlay" | "placeAllSuggested">;

function withoutQuestions(view: PlacementView, gone: (id: string, group: string) => boolean): PlacementView {
  const groups = view.groups
    .map((g) => ({ ...g, questions: g.questions.filter((q) => !gone(q.id, g.key)) }))
    .filter((g) => g.questions.length > 0);
  return { groups, pending: groups.reduce((n, g) => n + g.questions.length, 0), notes: view.notes };
}

export function placementFixture(): { api: Api; owns(token: string): boolean; undo(token: string): Promise<void> } {
  const initial = inLang<PlacementView>("placement") ?? structuredClone(files["./fixtures/placement/pending.json"] as PlacementView);
  let view = initial;
  const undos = new Map<string, PlacementView>();
  let n = 0;
  const answer = (summary: string, gone: (id: string, group: string) => boolean): Promise<PlacementChange> => {
    const token = `fixture-placement-${++n}`;
    undos.set(token, view);
    view = withoutQuestions(view, gone);
    return Promise.resolve({ view: structuredClone(view), summary, undo: token });
  };
  const question = (id: string) => view.groups.flatMap((g) => g.questions).find((q) => q.id === id);
  return {
    api: {
      getPendingPlacements: () => Promise.resolve(structuredClone(view)),
      checkPlacement: (id, days) => {
        const total = days.reduce((sum, d) => sum + d.minutes, 0);
        const ok = total === question(id)?.minutes;
        return Promise.resolve({ ok, message: ok ? null : "These days don't add up to the hours the store reported.", total_label: `${total}m` });
      },
      placeStoreHours: (id) => answer("Placed the hours.", (q) => q === id),
      markNotPlay: (id) => answer("Left the hours out.", (q) => q === id),
      placeAllSuggested: (group) => answer("Placed the hours on the suggested days.", (_q, g) => group === null || g === group),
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
