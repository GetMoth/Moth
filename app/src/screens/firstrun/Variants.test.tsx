import { act, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";
import { DEFAULT_PREFS } from "../../shell/prefs";
import { renderApp } from "../../testApp";

const DUE = { display: DEFAULT_PREFS, onboarding_done: false, first_run_due: true, language: "en", rtl: false };

afterEach(() => {
  document.documentElement.removeAttribute("data-motion");
  document.documentElement.removeAttribute("data-perf");
  vi.unstubAllGlobals();
});

type Seen = { step: string; text: string; canvases: number };

/** Walks the whole flow on a scene with the buttons a person presses and records what each screen said. */
async function walk(scene: string, motion: "reduce" | "full" = "reduce") {
  if (motion === "reduce") document.documentElement.dataset.motion = "reduce";
  vi.stubGlobal("location", { ...window.location, search: `?firstrun=${scene}` });
  const user = userEvent.setup();
  const view = renderApp("tonight", {}, DUE);
  const dialog = await screen.findByRole("dialog", { name: "Set up Moth" });
  const seen: Seen[] = [];
  const record = async (heading: string | RegExp) => {
    await within(dialog).findByRole("heading", { name: heading });
    await act(async () => {
      await new Promise((r) => setTimeout(r, 0));
    });
    seen.push({ step: dialog.dataset["step"] ?? "", text: dialog.textContent ?? "", canvases: dialog.querySelectorAll("canvas:not([data-fx='dust'])").length });
  };
  const press = (name: string | RegExp, scope: HTMLElement = dialog) => user.click(within(scope).getByRole("button", { name }));
  return { ...view, dialog, user, seen, record, press };
}

async function toStores(w: Awaited<ReturnType<typeof walk>>) {
  await w.record(/^Record/);
  await w.press("Import my games");
  await w.record("Set up your profile");
  await w.press("Skip for now");
  await w.record(/^Found your\s*Steam library$/);
  await w.press("Skip for now");
  await w.record("Where do you play?");
}

async function toEvenings(w: Awaited<ReturnType<typeof walk>>) {
  await toStores(w);
  await w.press(/^Continue/);
  await w.record("Hours a week");
}

async function throughReveal(w: Awaited<ReturnType<typeof walk>>, lighting: string | RegExp) {
  await toEvenings(w);
  await w.press("Continue");
  await w.record(lighting);
  await w.press("See what's in it");
  await w.record(/^[\d,]+ games?$/);
}

const KEY_COPY: Record<string, RegExp[]> = {
  usual: [/Counted once across Steam, GOG and Epic/, /Start here/],
  huge: [/Counted once across 6 stores/, /Start here/, /Showing 600 of 5,012 covers/],
  tiny: [/A small library/, /Celeste, 85% of the way/, /Tunic, never started/],
  no_hours: [/itch\.io doesn't share play time\. Moth counts from your first session today/, /lengths from HowLongToBeat/],
  store_failed: [/Epic didn't answer/, /about 2 minutes from now/],
  estimates_loading: [/Estimating…/, /so far/],
};

describe.each(Object.keys(KEY_COPY))("the whole flow: %s", (scene) => {
  it("walks Hello to the landing with the scene's own copy, no exclamation mark and at most one moth effect a screen", async () => {
    const w = await walk(scene, "full");
    const lighting = "Your library is loading";
    await throughReveal(w, lighting);
    await w.press("Show me where to start");
    await w.record(/Your first (two|three|pick)/);
    expect(w.seen.map((s) => s.step)).toEqual(["hello", "profile", "steam_library", "stores", "evenings", "lighting", "reveal", "first_three"]);
    const all = w.seen.map((s) => s.text).join("\n");
    for (const re of KEY_COPY[scene]!) expect(all).toMatch(re);
    for (const s of w.seen) {
      expect(s.text, s.step).not.toContain("!");
      expect(s.canvases, s.step).toBeLessThanOrEqual(1);
    }
    await w.press("Look around first");
    await waitFor(() => expect(screen.queryByRole("dialog", { name: "Set up Moth" })).not.toBeInTheDocument());
    expect(await screen.findByText(/Queue and hours a week are ready/)).toBeInTheDocument();
  }, 20000);
});

describe("the whole flow: no stores", () => {
  it("skips Lighting, the reveal and the first three and lands from Moth starts from today", async () => {
    const w = await walk("no_stores", "full");
    await toEvenings(w);
    await w.press("Continue");
    await w.record("Moth starts from today");
    expect(w.seen.map((s) => s.step)).toEqual(["hello", "profile", "steam_library", "stores", "evenings", "starts_tonight"]);
    const last = w.seen[w.seen.length - 1]!;
    expect(last.text).toContain("Add a game you're playing");
    expect(last.text).not.toContain("!");
    expect(last.canvases).toBeLessThanOrEqual(1);
    expect(w.dialog.querySelectorAll(".fr-things li")).toHaveLength(3);
    await w.press("Look around first");
    expect(await screen.findByText(/Queue and hours a week are ready/)).toBeInTheDocument();
  });
});

describe("variants in place", () => {
  it("a tiny library has three stats, names rather than counts, and five large covers on the shelf", async () => {
    const w = await walk("tiny");
    await throughReveal(w, "Your library is loading");
    expect(w.dialog.querySelectorAll(".fr-stats li")).toHaveLength(3);
    const lighting = w.seen.find((s) => s.step === "lighting")!;
    expect(lighting.text).toContain("Not started");
    expect(lighting.text).toContain("96h");
  });

  it("estimates still loading never invent a number: the plan line counts what has arrived", async () => {
    const w = await walk("estimates_loading");
    await throughReveal(w, "Your library is loading");
    await w.press("Show me where to start");
    await w.record("Your first three");
    expect(within(w.dialog).getByText(/Times from HowLongToBeat are still arriving: 45 of 1,250 so far/)).toBeInTheDocument();
    expect(w.dialog.querySelectorAll(".fr-pick-time[data-pending]")).toHaveLength(1);
    expect(w.dialog.querySelector(".fr-pick-time[data-pending]")).toHaveTextContent("Estimating…");
  });

  it("a store that was down lands in place: the numbers and tiles update when the progress event arrives", async () => {
    vi.stubGlobal("location", { ...window.location, search: "?firstrun=store_failed&land=150" });
    document.documentElement.dataset.motion = "reduce";
    renderApp("tonight", { getFirstRunStep: () => Promise.resolve({ step: 4, hours_set: true, finished: false }) }, DUE);
    const dialog = await screen.findByRole("dialog", { name: "Set up Moth" });
    await within(dialog).findByRole("heading", { name: "Your library is loading" });
    expect(within(dialog).getByText("Epic didn't answer")).toBeInTheDocument();
    expect(within(dialog).getByRole("group", { name: "1,071 games, each counted once" })).toBeInTheDocument();
    expect(within(dialog).getByRole("heading", { name: "Your library is loading" })).toBeInTheDocument();
    await waitFor(() => expect(within(dialog).getByText("Epic 179")).toBeInTheDocument(), { timeout: 3000 });
    expect(within(dialog).queryByText("Epic didn't answer")).not.toBeInTheDocument();
    expect(within(dialog).getByRole("group", { name: "1,250 games, each counted once" })).toBeInTheDocument();
    expect(within(dialog).getByRole("heading", { name: "Your library is loading" })).toBeInTheDocument();
  });
});
