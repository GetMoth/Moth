import type { ClockOff } from "../bindings/ClockOff";
import type { DayLog } from "../bindings/DayLog";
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

/** The day's own log when the scene has it; otherwise a recorded day's sessions shown under that date (the scenes log only a week). */
function daySessions(v: YearView, date: string): DayLog {
  const days = v.sessions.days;
  const own = days.find((d) => d.date === date);
  if (own) return own;
  const like = days[Number(date.slice(8)) % Math.max(1, days.length)];
  const label = new Date(`${date}T12:00`).toLocaleDateString("en-GB", { weekday: "short", day: "numeric", month: "short" });
  return { date, label, total_label: like?.total_label ?? "0m", items: like?.items ?? [] };
}

const LABELS = typeof location !== "undefined" && new URLSearchParams(location.search).get("scene") === "labels";
const kept = new Set<number>();

/** `?scene=labels`: the first three sessions wear the labels the backend sets: a clock that ran ahead (until its times are kept), a crash recovery, an edit. */
export function labelled(list: Array<{ id: number; edited: boolean; recovered: boolean; clock_off: ClockOff | null }>): void {
  if (!LABELS) return;
  const [a, b, c] = list;
  if (a && !kept.has(a.id)) a.clock_off = { device: "Steam Deck", minutes: 125 };
  if (b) b.recovered = true;
  if (c) c.edited = true;
}

type Api = Pick<MothApi, "getYearView" | "getNightsView" | "getDaySessions" | "editYearSession">;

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
    labelled(v.sessions.days.flatMap((d) => d.items));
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
      getDaySessions: (date) => Promise.resolve(daySessions(view(undefined), date)),
      editYearSession: (edit, query): Promise<YearChange> => {
        const token = `fixture-year-${++n}`;
        undos.set(token, new Set(gone));
        const item = view(query).sessions.days.flatMap((d) => d.items).find((i) => "id" in edit && i.id === edit.id);
        if (edit.action === "delete") gone.add(edit.id);
        if (edit.action === "keep_times") kept.add(edit.id);
        const toast = edit.action === "delete" && item ? `Deleted ${item.name} (${item.length_label}).` : "Updated.";
        return Promise.resolve({ view: view(query), toast, undo: token });
      },
    },
  };
}
