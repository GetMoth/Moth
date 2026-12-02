import type { ComingBackView } from "../bindings/ComingBackView";

const files = import.meta.glob<ComingBackView>("./fixtures/coming_back/*.json", { eager: true, import: "default" });

/** `far` (27h left) or `near` (within an hour of the estimate, so Mark finished is first). */
export function comingBackFixture(which: string | null): ComingBackView {
  const found = files[`./fixtures/coming_back/${which === "near" ? "near" : "far"}.json`];
  if (!found) throw new Error("fixture coming_back missing: run the moth-core tests");
  return found;
}
