import type { ArrivalsView } from "../bindings/ArrivalsView";
import type { MothApi } from "./MothApi";

/**
 * The arrivals half of the dev fixture. The view is the one `moth_core::arrivals::view` generated
 * (fixtures/arrivals/view.json, written by moth-core's tests). Answering removes the prompt.
 * Only imported behind `import.meta.env.DEV`.
 */

const files = import.meta.glob<ArrivalsView>("./fixtures/arrivals/view.json", { eager: true, import: "default" });

export function arrivalsFixture(): Pick<MothApi, "getArrivals" | "answerArrivals"> {
  let view = structuredClone(files["./fixtures/arrivals/view.json"] as ArrivalsView);
  return {
    getArrivals: () => Promise.resolve(structuredClone(view)),
    answerArrivals: (id, verdict) => {
      if (!view.prompts.some((p) => p.id === id)) return Promise.reject(new Error("That question is already answered."));
      view = { prompts: view.prompts.filter((p) => p.id !== id) };
      return Promise.resolve(verdict === "bought" ? "Counted 3 games as bought now." : "Counted 3 games as owned before.");
    },
  };
}
