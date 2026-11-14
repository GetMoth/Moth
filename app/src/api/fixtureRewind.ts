import type { RewindMonth } from "../bindings/RewindMonth";
import type { RewindNudge } from "../bindings/RewindNudge";
import type { RewindView } from "../bindings/RewindView";
import type { MothApi } from "./MothApi";

/**
 * The Rewind half of the dev fixture. Views are the ones
 * `moth_core::rewind_view::build` generated (fixtures/rewind/*.json, written
 * by moth-core's `fixture_rewind` test), so nothing here computes a chapter,
 * a label or a skip. A month scope answers with the generated August; the
 * start scene picks the full year, the thin one or the sparse one
 * (`?scene=rewind-thin`, `rewind-sparse`, or Year's `year-thin`/`year-empty`).
 * Only imported behind `import.meta.env.DEV`.
 */

import { inLang } from "./fixtureLang";
const files = import.meta.glob<unknown>("./fixtures/rewind/*.json", { eager: true, import: "default" });

function load<T>(name: string): T {
  const found = (name === "year" ? inLang<unknown>("rewind") : name === "month" ? inLang<unknown>("rewind-month") : null) ?? files[`./fixtures/rewind/${name}.json`];
  if (!found) throw new Error(`fixture scene rewind/${name} is missing; run moth-core's tests`);
  return structuredClone(found) as T;
}

function startScene(): "year" | "thin" | "sparse" {
  const wanted = typeof location === "undefined" ? null : new URLSearchParams(location.search).get("scene");
  if (wanted === "rewind-thin" || wanted === "year-thin") return "thin";
  if (wanted === "rewind-sparse" || wanted === "year-empty") return "sparse";
  return "year";
}

type Api = Pick<MothApi, "getRewindView" | "getRewindMonths" | "getRewindNudges" | "dismissRewindNudge" | "onDayChanged" | "listSavedRewinds" | "rebuildRewind">;

export function rewindFixture(): Api {
  const start = startScene();
  const dismissed = new Set<string>();
  return {
    getRewindView: (scope) => Promise.resolve(load<RewindView>(scope.kind === "month" ? "month" : start)),
    getRewindMonths: () => Promise.resolve(load<RewindMonth[]>("months")),
    getRewindNudges: () => Promise.resolve(load<RewindNudge[]>("nudges").filter((n) => !dismissed.has(n.key))),
    dismissRewindNudge: (key) => {
      dismissed.add(key);
      return Promise.resolve();
    },
    listSavedRewinds: () => Promise.resolve([]),
    rebuildRewind: (scope) =>
      Promise.resolve({
        view: load<RewindView>(scope.kind === "month" ? "month" : start),
        toast: "Rewind rebuilt",
        undo: "fixture",
      }),
    onDayChanged: () => () => {},
  };
}
