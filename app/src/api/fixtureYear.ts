import type { YearChange } from "../bindings/YearChange";
import type { YearQuery } from "../bindings/YearQuery";
import type { YearView } from "../bindings/YearView";
import { stressed } from "./fixtureStress";
import type { MothApi } from "./MothApi";

/**
 * The Year half of the dev fixture. Views are the ones
 * `moth_core::year_view::build` generated (fixtures/year/*.json, written by
 * moth-core's `fixture_year` test), so nothing here computes a total, a label
 * or a chart. A query picks the nearest scene (`?scene=year-thin` or
 * `year-empty` start on those); deleting a session only removes its row from
 * the timeline, and the other edits answer with the view unchanged. Only
 * imported behind `import.meta.env.DEV`.
 */

import { inLang } from "./fixtureLang";
const scenes = import.meta.glob<YearView>("./fixtures/year/*.json", { eager: true, import: "default" });

function scene(name: string): YearView {
  const view = (name === "default" ? inLang<YearView>("year") : name === "month" ? inLang<YearView>("year-month") : null) ?? scenes[`./fixtures/year/${name}.json`];
  if (!view) throw new Error(`fixture scene year/${name} is missing; run moth-core's tests`);
  return stressed(structuredClone(view));
}

function startScene(): "thin" | "empty" | null {
  const wanted = typeof location === "undefined" ? null : new URLSearchParams(location.search).get("scene");
  return wanted === "year-thin" ? "thin" : wanted === "year-empty" ? "empty" : null;
}

function sceneFor(query: Partial<YearQuery> | undefined, fixed: "thin" | "empty" | null): string {
  if (fixed) return fixed;
  if (query?.window === "all") return "all";
  if (query?.chapter === 2) return "chapter-2";
  if (query?.week === 1) return "week-1";
  if (query?.window === "month") return "month";
  return "default";
}

type Api = Pick<MothApi, "getYearView" | "getNightsView" | "editYearSession">;

export function yearFixture(): { api: Api; owns(token: string): boolean; undo(token: string): Promise<void> } {
  const fixed = startScene();
  const gone = new Set<number>();
  const undos = new Map<string, Set<number>>();
  let n = 0;
  const view = (query: Partial<YearQuery> | undefined): YearView => {
    const v = scene(sceneFor(query, fixed));
    v.window.month = Math.min(query?.month ?? 0, 0);
    for (const day of v.sessions.days) day.items = day.items.filter((i) => !gone.has(i.id));
    v.sessions.days = v.sessions.days.filter((d) => d.items.length > 0);
    return v;
  };
  return {
    owns: (token) => undos.has(token),
    undo: (token) => {
      const before = undos.get(token);
      if (!before) return Promise.reject(new Error("Nothing to undo: that change is too old or was already undone."));
      undos.delete(token);
      gone.clear();
      before.forEach((id) => gone.add(id));
      return Promise.resolve();
    },
    api: {
      getYearView: (query) => Promise.resolve(view(query)),
      getNightsView: (week) => {
        const { sessions } = view({ week });
        return Promise.resolve({ sessions, top: view({ week: 0 }).sessions.week.palette });
      },
      editYearSession: (edit, query): Promise<YearChange> => {
        const token = `fixture-year-${++n}`;
        undos.set(token, new Set(gone));
        const item = view(query).sessions.days.flatMap((d) => d.items).find((i) => "id" in edit && i.id === edit.id);
        if (edit.action === "delete") gone.add(edit.id);
        const toast = edit.action === "delete" && item ? `Deleted ${item.name} (${item.length_label}).` : "Updated.";
        return Promise.resolve({ view: view(query), toast, undo: token });
      },
    },
  };
}
