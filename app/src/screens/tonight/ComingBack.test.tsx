import { act, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { MothApi } from "../../api";
import { fixtureApi } from "../../api/fixture";
import { comingBackFixture } from "../../api/fixtureComingBack";
import type { ComingBackView } from "../../bindings/ComingBackView";
import type { LiveStatus } from "../../bindings/LiveStatus";
import { forgetFocus } from "../../shell/focusMemory";
import { renderApp } from "../../testApp";
import { renderTv } from "./tvHarness";

const APPID = "1145360";
const idle: LiveStatus = { alive: true, open_sessions: [], live: null, elsewhere: null, detection_paused_until: null };
const playing: LiveStatus = {
  alive: true,
  open_sessions: [{ appid: APPID, name: "Hades: Complete", start: "2026-10-17T20:00:00Z" }],
  live: { appid: APPID, name: "Hades: Complete", start: "2026-10-17T20:00:00Z", source: "detected", paused: false, played_secs: 3600 },
  elsewhere: null, detection_paused_until: null,
};

let focus = true;
beforeEach(() => {
  forgetFocus();
  focus = true;
  window.history.replaceState({}, "", "/?tv=1");
  vi.spyOn(document, "hasFocus").mockImplementation(() => focus);
});
afterEach(() => {
  vi.restoreAllMocks();
  document.documentElement.removeAttribute("data-tv");
  document.documentElement.removeAttribute("data-input");
});

function game(view: ComingBackView | null = comingBackFixture("far"), extra: Partial<MothApi> = {}) {
  let status = idle;
  const base = fixtureApi();
  const spies = {
    getComingBack: vi.fn(() => Promise.resolve(view)),
    queueAdd: vi.fn((a: string) => base.queueAdd(a)),
    setGameStatus: vi.fn((...args: Parameters<MothApi["setGameStatus"]>) => base.setGameStatus(...args)),
    editYearSession: vi.fn((...args: Parameters<MothApi["editYearSession"]>) => base.editYearSession(...args)),
    getLiveStatus: vi.fn(() => Promise.resolve(status)),
    getArrivals: () => Promise.resolve({ prompts: [] }),
    getFillHours: () => Promise.resolve({ prompts: [] } as never),
  };
  const poll = () => act(async () => void document.dispatchEvent(new Event("visibilitychange")));
  const set = async (next: LiveStatus) => {
    status = next;
    await poll();
  };
  return { api: { ...base, ...spies, ...extra } as MothApi, spies, set };
}

const layer = () => screen.queryByRole("dialog", { name: /of Hades\./ });

/** The game runs while Moth is not the focused window, then ends and Moth has the focus back. */
async function playAndReturn(g: ReturnType<typeof game>) {
  focus = false;
  await g.set(playing);
  await g.set(idle);
  expect(g.spies.getComingBack).not.toHaveBeenCalled();
  focus = true;
  await act(async () => void window.dispatchEvent(new Event("focus")));
}

describe("Coming back from a game (frame 1s)", () => {
  it("asks once Moth regains the focus after the recording ended, with the likeliest answer focused", async () => {
    const g = game();
    renderTv(g.api);
    await playAndReturn(g);
    await waitFor(() => expect(layer()).not.toBeNull());
    expect(g.spies.getComingBack).toHaveBeenCalledWith(APPID);
    expect(screen.getByText("Welcome back")).toBeInTheDocument();
    expect(document.activeElement).toHaveTextContent("Keep it in Up next");
    const names = within(layer()!).getAllByRole("button").map((b) => b.textContent);
    expect(names).toEqual(["Keep it in Up next", "Mark finished", "That wasn't Hades"]);
  });

  it("puts Mark finished first and focuses it when the game is near its estimate", async () => {
    const g = game(comingBackFixture("near"));
    renderTv(g.api);
    await playAndReturn(g);
    await waitFor(() => expect(layer()).not.toBeNull());
    expect(document.activeElement).toHaveTextContent("Mark finished");
    expect(within(layer()!).getAllByRole("button")[0]).toHaveTextContent("Mark finished");
  });

  it("is quiet when the backend says the session was too short", async () => {
    const g = game(null);
    renderTv(g.api);
    await playAndReturn(g);
    await waitFor(() => expect(g.spies.getComingBack).toHaveBeenCalled());
    expect(layer()).toBeNull();
  });

  it("does not ask when Moth never lost the focus (Stop and save in Moth)", async () => {
    const g = game();
    renderTv(g.api);
    await g.set(playing);
    await g.set(idle);
    expect(g.spies.getComingBack).not.toHaveBeenCalled();
  });

  it("waits for the focus: nothing is asked while another window has it", async () => {
    const g = game();
    renderTv(g.api);
    focus = false;
    await g.set(playing);
    await g.set(idle);
    await act(async () => void window.dispatchEvent(new Event("blur")));
    expect(g.spies.getComingBack).not.toHaveBeenCalled();
    expect(layer()).toBeNull();
  });

  it("never shows during a game: starting again hides the question", async () => {
    const g = game();
    renderTv(g.api);
    await playAndReturn(g);
    await waitFor(() => expect(layer()).not.toBeNull());
    await g.set(playing);
    expect(layer()).toBeNull();
  });

  it("does nothing on the desktop", async () => {
    window.history.replaceState({}, "", "/");
    const g = game();
    renderApp("tonight", g.api);
    await playAndReturn(g);
    await act(async () => void (await Promise.resolve()));
    expect(g.spies.getComingBack).not.toHaveBeenCalled();
    expect(screen.queryByText("Welcome back")).toBeNull();
  });

  it("B (Escape) answers Not now and goes to Tonight", async () => {
    const g = game();
    const { press, shell } = renderTv(g.api, "library");
    await playAndReturn(g);
    await waitFor(() => expect(layer()).not.toBeNull());
    expect(shell.current!.keyCtx().topLayer).toBe("comingback");
    press("b");
    await waitFor(() => expect(layer()).toBeNull());
    expect(shell.current!.screen).toBe("tonight");
  });

  it("Keep it in Up next changes nothing", async () => {
    const g = game();
    const { press } = renderTv(g.api);
    await playAndReturn(g);
    await waitFor(() => expect(layer()).not.toBeNull());
    press("a");
    await waitFor(() => expect(layer()).toBeNull());
    expect(g.spies.queueAdd).not.toHaveBeenCalled();
    expect(g.spies.setGameStatus).not.toHaveBeenCalled();
  });

  it("Add to Up next puts the game in the queue with an Undo toast", async () => {
    const view = comingBackFixture("far");
    const add = { ...view, actions: view.actions.map((a) => (a.key === "keep" ? { ...a, key: "add" as const, label: "Add to Up next" } : a)), focus: "add" as const };
    const g = game(add);
    const { press } = renderTv(g.api);
    await playAndReturn(g);
    await waitFor(() => expect(layer()).not.toBeNull());
    expect(document.activeElement).toHaveTextContent("Add to Up next");
    press("a");
    await waitFor(() => expect(g.spies.queueAdd).toHaveBeenCalledWith(APPID));
    expect(await screen.findByRole("button", { name: "Undo" })).toBeInTheDocument();
    expect(layer()).toBeNull();
  });

  it("Add to Up next is single-flight: a second press while the first is pending adds once", async () => {
    const view = comingBackFixture("far");
    const add = { ...view, actions: view.actions.map((a) => (a.key === "keep" ? { ...a, key: "add" as const, label: "Add to Up next" } : a)), focus: "add" as const };
    let finish: () => void = () => undefined;
    const base = fixtureApi();
    const slow = vi.fn((a: string) => new Promise<Awaited<ReturnType<MothApi["queueAdd"]>>>((r) => (finish = () => void base.queueAdd(a).then(r))));
    const g = game(add, { queueAdd: slow });
    const { press } = renderTv(g.api);
    await playAndReturn(g);
    await waitFor(() => expect(layer()).not.toBeNull());
    press("a");
    press("a");
    await waitFor(() => expect(slow).toHaveBeenCalledTimes(1));
    await act(async () => finish());
    expect(slow).toHaveBeenCalledTimes(1);
  });

  it("Mark finished asks when, then finishes the game with an Undo toast; X is the same button", async () => {
    const g = game();
    const { press } = renderTv(g.api);
    await playAndReturn(g);
    await waitFor(() => expect(layer()).not.toBeNull());
    press("x");
    expect(await screen.findByText("When did you finish?")).toBeInTheDocument();
    act(() => void within(screen.getByRole("dialog", { name: "When did you finish?" })).getByRole("button", { name: "Finished now" }).click());
    await waitFor(() => expect(g.spies.setGameStatus).toHaveBeenCalledWith(APPID, "finished", false));
    expect(await screen.findByRole("button", { name: "Undo" })).toBeInTheDocument();
    await waitFor(() => expect(layer()).toBeNull());
  });

  it("That wasn't it lists other games and moves the session to the one picked, with Undo", async () => {
    const g = game();
    renderTv(g.api);
    await playAndReturn(g);
    await waitFor(() => expect(layer()).not.toBeNull());
    act(() => void screen.getByRole("button", { name: "That wasn't Hades" }).click());
    const list = await screen.findByRole("listbox");
    const options = within(list).getAllByRole("option");
    expect(options.length).toBeGreaterThan(0);
    expect(options.some((o) => o.textContent?.includes("Hades: Complete"))).toBe(false);
    act(() => void options[0]!.click());
    await waitFor(() => expect(g.spies.editYearSession).toHaveBeenCalledWith({ action: "move", id: 7, appid: expect.any(String) }));
    expect(await screen.findByRole("button", { name: "Undo" })).toBeInTheDocument();
  });

  it("a game that is already finished is not offered Mark finished and X does nothing", async () => {
    const view = comingBackFixture("far");
    const g = game({ ...view, actions: view.actions.filter((a) => a.key !== "finish") });
    const { press } = renderTv(g.api);
    await playAndReturn(g);
    await waitFor(() => expect(layer()).not.toBeNull());
    expect(screen.queryByRole("button", { name: "Mark finished" })).toBeNull();
    press("x");
    expect(screen.queryByText("When did you finish?")).toBeNull();
  });

  it("the prompt bar names A Choose and B Not now", async () => {
    const g = game();
    const { press } = renderTv(g.api);
    await playAndReturn(g);
    await waitFor(() => expect(layer()).not.toBeNull());
    press("down");
    const bar = screen.getByRole("navigation", { name: "Controller buttons" }).textContent ?? "";
    expect(bar).toContain("Choose");
    expect(bar).toContain("Not now");
  });
});
