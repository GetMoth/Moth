import { describe, expect, it } from "vitest";
import type { FirstRunStep } from "../../bindings/FirstRunStep";
import stepOrder from "../../api/fixtures/first_run/step_order.json";
import { STEP_ORDER, ordinalOf, resumeStep } from "./steps";

const DESKTOP: FirstRunStep[] = ["hello", "profile", "steam_library", "stores", "evenings", "lighting", "reveal", "first_three"];
const PHONE: FirstRunStep[] = DESKTOP.filter((s) => s !== "steam_library");

describe("stored step ordinals", () => {
  it("match Rust's Step::BY_ORDINAL, gaps included, so a merge cannot order the two lists differently", () => {
    expect(STEP_ORDER).toEqual(stepOrder);
  });

  it("store the Steam library step as 11 and leave 9 and 10 to the phone's steps", () => {
    expect(ordinalOf("steam_library")).toBe(11);
    expect([STEP_ORDER[9], STEP_ORDER[10]]).toEqual([null, null]);
  });

  it("resume a stored 11 on the Steam library step on a desktop and on Stores on a phone", () => {
    expect(resumeStep(11, DESKTOP)).toBe("steam_library");
    expect(resumeStep(11, PHONE)).toBe("stores");
  });
});
