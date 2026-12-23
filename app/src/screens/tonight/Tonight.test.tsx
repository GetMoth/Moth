import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import App from "../../App";
import { ApiContext, type MothApi } from "../../api";
import { fixtureApi } from "../../api/fixture";
import type { LiveStatus } from "../../bindings/LiveStatus";
import type { NightsView } from "../../bindings/NightsView";
import { ToastProvider } from "../../components/Toast";
import idleView from "../../api/fixtures/tonight/idle.json";
import recordingView from "../../api/fixtures/tonight/recording.json";
import { paceAt } from "./paceScale";
import type { TonightView } from "../../bindings/TonightView";

function setup(overrides: Partial<MothApi> = {}) {
  const base = fixtureApi();
  const api: MothApi = {
    ...base,
    getLiveStatus: () => Promise.resolve({ alive: true, open_sessions: [], live: null, elsewhere: null, detection_paused_until: null }),
    getTonightView: vi.fn(base.getTonightView.bind(base)),
    queueMove: vi.fn(base.queueMove.bind(base)),
    undo: vi.fn(base.undo.bind(base)),
    setGamesAtOnce: vi.fn(base.setGamesAtOnce.bind(base)),
    setNightReminder: vi.fn(base.setNightReminder.bind(base)),
    ...overrides,
  };
  render(
    <ApiContext.Provider value={api}>
      <ToastProvider>
        <App showSplash={false} />
      </ToastProvider>
    </ApiContext.Provider>,
  );
  return api;
}

describe("Plan", () => {
  it("shows the loading mark and one line while the first load runs", async () => {
    setup({ getTonightView: () => new Promise(() => undefined) });
    const heading = await screen.findByRole("heading", { name: "Plan", level: 1 });
    const page = heading.closest("section")!;
    expect(page).not.toHaveAttribute("aria-busy");
    expect(within(page).getByRole("heading", { name: "Loading your plan" })).toHaveAttribute("aria-live", "polite");
    expect(within(page).getByRole("img", { name: "Loading your plan" })).toBeInTheDocument();
  });

  it("says Plan couldn't load, as an alert, and Retry loads it again", async () => {
    const base = fixtureApi();
    let fail = true;
    setup({ getTonightView: vi.fn((...a: Parameters<MothApi["getTonightView"]>) => (fail ? Promise.reject(new Error("Disk busy.")) : base.getTonightView(...a))) });
    const alert = await screen.findByRole("alert");
    expect(alert).toHaveTextContent("Your plan didn't load");
    expect(alert).toHaveTextContent("Disk busy.");
    fail = false;
    await userEvent.click(within(alert).getByRole("button", { name: "Retry" }));
    expect(await screen.findByRole("heading", { name: "Saturday" })).toBeInTheDocument();
  });

  it("renders the recording scene", async () => {
    setup();
    expect(await screen.findByRole("heading", { name: "Saturday" })).toBeInTheDocument();
    expect(screen.getAllByText("Recording")).toHaveLength(2);
    expect(screen.getByRole("button", { name: "Stop and save" })).toBeInTheDocument();
    const goals = screen.getByRole("region", { name: "Finish before a release" });
    expect(within(goals).getByText("Recording")).toBeInTheDocument();
    expect(within(goals).queryByRole("button", { name: "Play now" })).toBeNull();
    expect(screen.getByText("Suggestions")).toBeInTheDocument();
    expect(within(screen.getByRole("region", { name: "Queue" })).getByRole("button", { name: "Pace" })).toBeInTheDocument();
    expect(screen.getByRole("region", { name: "Wishlist" })).toBeInTheDocument();
    expect(screen.getByText("Also played lately")).toBeInTheDocument();
  });

  it("renders the paused and idle scenes", async () => {
    const user = userEvent.setup();
    setup();
    await user.click(await screen.findByRole("button", { name: "Pause" }));
    expect(await screen.findByText("Paused")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Resume" })).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Stop and save" }));
    expect(await screen.findByText(/Last played/)).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Log a session" })).toBeInTheDocument();
    expect(screen.getByText("Suggestions")).toBeInTheDocument();
  });

  it("shows a game a paired device is recording, ticking from its start, with Game card and no Stop", async () => {
    const start = new Date(Date.now() - 42 * 60_000);
    setup({
      getTonightView: () => {
        const v = structuredClone(idleView) as unknown as TonightView;
        v.now.elsewhere = v.now.game;
        v.up_next.items[0]!.elsewhere = true;
        return Promise.resolve(v);
      },
      getLiveStatus: () => Promise.resolve({ alive: true, open_sessions: [], live: null, elsewhere: { appid: "1030300", name: "Hollow Knight: Silksong", start: start.toISOString(), device: "Mira's PC" }, detection_paused_until: null }),
    });
    const now = await screen.findByRole("region", { name: "Now" });
    await waitFor(() => expect(now).toHaveAttribute("data-elsewhere", "true"));
    const hhmm = `${String(start.getHours()).padStart(2, "0")}:${String(start.getMinutes()).padStart(2, "0")}`;
    expect(within(now).getByText("Recording")).toBeInTheDocument();
    expect(within(now).getByText((_, el) => el?.className === "tn-kicker-since" && el.textContent === `on Mira's PC · since ${hhmm}`)).toBeInTheDocument();
    expect(within(now).getByLabelText("Session time")).toHaveTextContent(/^00:4[23]:\d\d$/);
    expect(within(now).getByText("27.3h played over 13 sessions")).toBeInTheDocument();
    expect(within(now).queryByRole("button", { name: "Stop and save" })).toBeNull();
    expect(within(now).queryByRole("button", { name: "Pause" })).toBeNull();
    expect(within(now).getByRole("button", { name: "Game card" })).toBeInTheDocument();
    expect(screen.getAllByText("Playing now").length).toBeGreaterThan(0);
  });

  it("loads the plan again when a paired device's recording ends", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    try {
      const status = { alive: true, open_sessions: [], live: null, detection_paused_until: null };
      let elsewhere: LiveStatus["elsewhere"] = { appid: "1030300", name: "Hollow Knight: Silksong", start: new Date(Date.now() - 42 * 60_000).toISOString(), device: "Mira's PC" };
      setup({
        getTonightView: () => {
          const v = structuredClone(idleView) as unknown as TonightView;
          if (elsewhere) v.up_next.items[0]!.elsewhere = true;
          return Promise.resolve(v);
        },
        getLiveStatus: () => Promise.resolve({ ...status, elsewhere }),
      });
      await waitFor(() => expect(screen.getAllByText("Playing now").length).toBeGreaterThan(0));
      elsewhere = null;
      await act(() => vi.advanceTimersByTimeAsync(30_000));
      await waitFor(() => expect(screen.queryByText("Playing now")).toBeNull());
    } finally {
      vi.useRealTimers();
    }
  });

  it("the game card of a game a paired device is recording says where and for how long, with no controls for that device", async () => {
    const user = userEvent.setup();
    window.history.replaceState({}, "", "/?scene=elsewhere");
    try {
      const base = fixtureApi();
      setup({ getLiveStatus: base.getLiveStatus, getTonightView: base.getTonightView, getGameCard: base.getGameCard });
      const now = await screen.findByRole("region", { name: "Now" });
      await waitFor(() => expect(now).toHaveAttribute("data-elsewhere", "true"));
      await user.click(within(now).getByRole("button", { name: "Game card" }));
      const card = await screen.findByRole("dialog", { name: "Hollow Knight: Silksong" });
      const line = await waitFor(() => {
        const el = card.querySelector<HTMLElement>(".cd-elsewhere");
        expect(el).not.toBeNull();
        return el!;
      });
      expect(line).toHaveTextContent(/^Recording on Mira's PC00:4[23]:\d\d$/);
      expect(within(card).getByRole("button", { name: /Start session/ })).toBeInTheDocument();
      expect(within(card).queryByRole("button", { name: /Stop and save/ })).toBeNull();
      expect(within(card).queryByRole("button", { name: /^Pause/ })).toBeNull();
    } finally {
      window.history.replaceState({}, "", "/");
    }
  });

  it("asks for the plan again once a paired device starts recording", async () => {
    const view = vi.fn(() => Promise.resolve(structuredClone(idleView) as unknown as TonightView));
    setup({
      getTonightView: view,
      getLiveStatus: () => Promise.resolve({ alive: true, open_sessions: [], live: null, elsewhere: { appid: "1030300", name: "Hollow Knight: Silksong", start: new Date().toISOString(), device: "Mira's PC" }, detection_paused_until: null }),
    });
    await screen.findByRole("region", { name: "Now" });
    await waitFor(() => expect(view.mock.calls.length).toBeGreaterThanOrEqual(2));
  });

  it("Remove session works while paused and leaves the idle scene", async () => {
    const user = userEvent.setup();
    setup();
    await user.click(await screen.findByRole("button", { name: "Pause" }));
    await user.click(await screen.findByRole("button", { name: "Remove session" }));
    expect(await screen.findByText(/Last played/)).toBeInTheDocument();
    expect(await screen.findByText(/^Removed the session of /)).toBeInTheDocument();
  });

  it("switches pick slots without refetching", async () => {
    const user = userEvent.setup();
    const api = setup();
    const group = await screen.findByRole("radiogroup", { name: "Time you have today" });
    const calls = vi.mocked(api.getTonightView).mock.calls.length;
    await user.click(within(group).getByLabelText("30 min"));
    expect(within(group).getByLabelText("30 min")).toBeChecked();
    expect(vi.mocked(api.getTonightView).mock.calls.length).toBe(calls);
  });

  it("offers the real weekly hours under the plan when they are far off, and Use sets them", async () => {
    const user = userEvent.setup();
    const base = fixtureApi();
    const setGoalHours = vi.fn(base.setGoalHours.bind(base));
    setup({
      setGoalHours,
      getTonightView: async () => {
        const v = await base.getTonightView();
        return { ...v, plan: { ...v.plan, reality: { text: "Your plan uses 14h a week. The last 4 weeks averaged 6h.", action: "Use 6h", hours: 6 } } };
      },
    });
    const line = await screen.findByTestId("plan-reality");
    expect(line).toHaveTextContent("The last 4 weeks averaged 6h.");
    await user.click(within(line).getByRole("button", { name: "Use 6h" }));
    expect(setGoalHours).toHaveBeenCalledWith(6);
  });

  it("tells Rust the length picked for the Time's up note, and 3+ hours asks for none", async () => {
    const user = userEvent.setup();
    const setTonightBudget = vi.fn(() => Promise.resolve());
    setup({ setTonightBudget });
    const group = await screen.findByRole("radiogroup", { name: "Time you have today" });
    expect(setTonightBudget).not.toHaveBeenCalled();
    await user.click(within(group).getByLabelText("2 hours"));
    expect(setTonightBudget).toHaveBeenLastCalledWith(2, "2 hours");
    await user.click(within(group).getByLabelText("3+ hours"));
    expect(setTonightBudget).toHaveBeenLastCalledWith(0, "3+ hours");
  });

  it("reorders Up next with the buttons and Undo calls api.undo", async () => {
    const user = userEvent.setup();
    const api = setup();
    await user.click(await screen.findByRole("button", { name: "Reorder" }));
    await user.click((await screen.findAllByRole("button", { name: /Move .* later/ }))[0]!);
    await waitFor(() => expect(api.queueMove).toHaveBeenCalledWith(expect.any(String), 1));
    await user.click(await screen.findByRole("button", { name: "Undo" }));
    await waitFor(() => expect(api.undo).toHaveBeenCalledTimes(1));
  });

  it("Move earlier on the first and Move later on the last stay focusable and do nothing", async () => {
    const user = userEvent.setup();
    const api = setup();
    await user.click(await screen.findByRole("button", { name: "Reorder" }));
    const earlier = (await screen.findAllByRole("button", { name: /Move .* earlier/ }))[0]!;
    const later = screen.getAllByRole("button", { name: /Move .* later/ }).at(-1)!;
    for (const button of [earlier, later]) {
      expect(button).not.toBeDisabled();
      expect(button).toHaveAttribute("aria-disabled", "true");
      act(() => button.focus());
      await user.click(button);
      expect(document.activeElement).toBe(button);
    }
    expect(api.queueMove).not.toHaveBeenCalled();
    expect(screen.getAllByRole("button", { name: /Move .* later/ })[0]).not.toHaveAttribute("aria-disabled");
  });

  it("a move the app answers with no undo token shows no toast", async () => {
    const user = userEvent.setup();
    const base = fixtureApi();
    const api = setup({ queueMove: vi.fn(async (a: string, i: number) => ({ ...(await base.queueMove(a, i)), toast: "", undo: "" })) });
    await user.click(await screen.findByRole("button", { name: "Reorder" }));
    await user.click((await screen.findAllByRole("button", { name: /Move .* later/ }))[0]!);
    await waitFor(() => expect(api.queueMove).toHaveBeenCalled());
    expect(screen.queryByRole("button", { name: "Undo" })).not.toBeInTheDocument();
  });

  it("keeps games at once within 1 to 4", async () => {
    const user = userEvent.setup();
    const api = setup();
    await user.click(within(await screen.findByRole("region", { name: "Queue" })).getByRole("button", { name: "Pace" }));
    const more = await screen.findByRole("button", { name: "More games at once" });
    await user.click(more);
    await waitFor(() => expect(api.setGamesAtOnce).toHaveBeenCalledWith(3));
    await user.click(await screen.findByRole("button", { name: "More games at once" }));
    await waitFor(() => expect(api.setGamesAtOnce).toHaveBeenCalledWith(4));
    await waitFor(() => expect(screen.getByRole("button", { name: "More games at once" })).toBeDisabled());
    for (const n of [3, 2, 1]) {
      await user.click(screen.getByRole("button", { name: "Fewer games at once" }));
      await waitFor(() => expect(api.setGamesAtOnce).toHaveBeenLastCalledWith(n));
    }
    await waitFor(() => expect(screen.getByRole("button", { name: "Fewer games at once" })).toBeDisabled());
  });

  it("the pace slider previews the plan while it moves and saves once when let go", async () => {
    const base = fixtureApi();
    const api = setup({ previewPlan: vi.fn(base.previewPlan.bind(base)), setGoalHours: vi.fn(base.setGoalHours.bind(base)) });
    const up = await screen.findByRole("region", { name: "Queue" });
    await userEvent.click(within(up).getByRole("button", { name: "Pace" }));
    const slider = within(up).getByRole("slider", { name: "Hours a week" });
    const range = { min: recordingView.plan.min_hours, max: recordingView.plan.max_hours };
    const at = (hours: number) => String(Math.round(paceAt(hours, range) * 1000));
    expect(slider).toHaveValue(at(14));
    expect(slider).toHaveAttribute("aria-valuetext", "14h");
    fireEvent.input(slider, { target: { value: at(30) } });
    expect(api.previewPlan).toHaveBeenLastCalledWith(30, 2);
    expect(await within(up).findByText(/at 30h a week, 2 games side by side$/)).toBeInTheDocument();
    expect(api.setGoalHours).not.toHaveBeenCalled();
    expect(within(screen.getByRole("group", { name: "Hours a week" })).getByText("14h")).toBeInTheDocument();
    fireEvent.change(slider, { target: { value: at(30) } });
    expect(api.setGoalHours).toHaveBeenCalledExactlyOnceWith(30);
    expect(await within(screen.getByRole("group", { name: "Hours a week" })).findByText("30h")).toBeInTheDocument();
    expect(within(up).getByText(/at 30h a week, 2 games side by side$/)).toBeInTheDocument();
  });

  it("the slider's marks set the pace they name, and the arrow keys move one hour", async () => {
    const base = fixtureApi();
    const api = setup({ setGoalHours: vi.fn(base.setGoalHours.bind(base)) });
    const up = await screen.findByRole("region", { name: "Queue" });
    await userEvent.click(within(up).getByRole("button", { name: "Pace" }));
    await userEvent.click(within(up).getByRole("button", { name: "Every goal on time · 6h" }));
    expect(api.setGoalHours).toHaveBeenLastCalledWith(6);
    expect(await within(up).findByText(/at 6h a week/)).toBeInTheDocument();
    expect(within(up).getByRole("button", { name: "Last 4 weeks · 9h" })).toHaveAttribute("aria-pressed", "false");
    const slider = within(up).getByRole("slider", { name: "Hours a week" });
    slider.focus();
    await userEvent.keyboard("{ArrowRight}");
    await waitFor(() => expect(api.setGoalHours).toHaveBeenLastCalledWith(7));
    expect(await within(up).findByText(/at 7h a week/)).toBeInTheDocument();
  });

  it("shows the offline banner on the offline event", async () => {
    setup();
    await screen.findByRole("heading", { name: "Saturday" });
    expect(screen.queryByText(/You're offline/)).not.toBeInTheDocument();
    act(() => {
      window.dispatchEvent(new Event("offline"));
    });
    expect(screen.getByText(/You're offline/)).toBeInTheDocument();
  });

  it("toggles a night reminder", async () => {
    const user = userEvent.setup();
    const api = setup();
    const bell = await screen.findByRole("button", { name: /Remind me on/ });
    await user.click(bell);
    await user.click(await screen.findByRole("button", { name: "Allow" }));
    await waitFor(() => expect(api.setNightReminder).toHaveBeenCalledWith(expect.any(String), expect.any(String)));
    await waitFor(() => expect(screen.getByRole("button", { name: /Remind me on/ })).toHaveAttribute("aria-pressed", "true"));
    await user.click(screen.getByRole("button", { name: /Remind me on/ }));
    await waitFor(() => expect(api.setNightReminder).toHaveBeenLastCalledWith(expect.any(String), null));
  });

  it("says Not installed in a pick's reason and on a quiet Up next chip, and nowhere on installed games", async () => {
    setup();
    const upNext = await screen.findByRole("region", { name: "Queue" });
    await waitFor(() => expect(within(upNext).getAllByText("Not installed")).toHaveLength(2));
    const picks = screen.getByRole("region", { name: "Suggestions" });
    expect(within(picks).queryByText(/Not installed\./)).toBeNull();
  });

  it("refetches Tonight when the installed list changes", async () => {
    const listeners = new Set<() => void>();
    const base = fixtureApi();
    const api = setup({
      getTonightView: vi.fn(base.getTonightView.bind(base)),
      onInstalledChanged: (cb) => {
        listeners.add(cb);
        return () => void listeners.delete(cb);
      },
    });
    await screen.findByRole("heading", { name: "Saturday" });
    const before = vi.mocked(api.getTonightView).mock.calls.length;
    act(() => listeners.forEach((cb) => cb()));
    await waitFor(() => expect(vi.mocked(api.getTonightView).mock.calls.length).toBeGreaterThan(before));
  });
});

describe("Last 7 days", () => {
  function nights(patch: (view: NightsView) => NightsView = (v) => v) {
    const base = fixtureApi();
    const api = setup({
      getNightsView: vi.fn((week) => base.getNightsView(week).then(patch)),
      editYearSession: vi.fn(base.editYearSession.bind(base)),
      getPendingPlacements: vi.fn(base.getPendingPlacements.bind(base)),
    });
    return api;
  }
  const panel = async () => within(await screen.findByRole("region", { name: "Last 7 days" }));

  it("deleting a session toasts and Undo calls api.undo", async () => {
    const user = userEvent.setup();
    const api = nights();
    const del = (await (await panel()).findAllByRole("button", { name: /^Delete .* session$/ }))[0];
    if (!del) throw new Error("no session rows");
    await user.click(del);
    expect(api.editYearSession).toHaveBeenCalledWith(expect.objectContaining({ action: "delete" }), expect.anything());
    const toast = await screen.findByText(/^Deleted .+ \(.+\)\.$/);
    await user.click(within(toast.parentElement!).getByRole("button", { name: "Undo" }));
    expect(api.undo).toHaveBeenCalled();
  });

  it("opens the placement dialog of an untracked row, and shows answered rows as info", async () => {
    const user = userEvent.setup();
    const api = nights();
    const p = await panel();
    const { untracked } = (await api.getNightsView()).sessions;
    const pending = untracked.find((r) => r.status === "pending");
    const placed = untracked.find((r) => r.status === "placed");
    if (!pending || !placed) throw new Error("the fixture week needs a pending and a placed row");
    expect(await p.findAllByRole("button", { name: pending.action ?? "" })).toHaveLength(1);
    expect(p.getByText(placed.line)).toBeInTheDocument();
    await user.click(p.getByRole("button", { name: pending.action ?? "" }));
    expect(await screen.findByRole("button", { name: "Place the hours" })).toBeInTheDocument();
  });

  it("shows the running session in the timeline without edit tools", async () => {
    nights((v) => {
      const item = v.sessions.days[0]?.items[0];
      if (item) v.sessions.days[0]!.items[0] = { ...item, id: -1, live: true, time_label: "20:00 – now", name: "Running now" };
      return v;
    });
    const p = await panel();
    await p.findByText("Running now");
    expect(p.queryByRole("button", { name: "Edit Running now session" })).toBeNull();
    expect(p.queryByRole("button", { name: "Delete Running now session" })).toBeNull();
    expect(p.getAllByRole("button", { name: /^Delete .* session$/ }).length).toBeGreaterThan(0);
  });

  it("splits a session by id", async () => {
    const user = userEvent.setup();
    const api = nights();
    const p = await panel();
    await user.click((await p.findAllByRole("button", { name: /^Split .* session$/ }))[0]!);
    await user.click(screen.getByRole("button", { name: "Save" }));
    expect(api.editYearSession).toHaveBeenCalledWith(expect.objectContaining({ action: "split", id: expect.any(Number) }), expect.anything());
  });

  it("merges the picked sessions by their ids", async () => {
    const user = userEvent.setup();
    const api = nights();
    const p = await panel();
    const boxes = await p.findAllByRole("checkbox");
    await user.click(boxes[0]!);
    await user.click(boxes[1]!);
    await user.click(p.getByRole("button", { name: /^Merge 2 sessions/ }));
    expect(api.editYearSession).toHaveBeenCalledWith({ action: "merge", ids: [expect.any(Number), expect.any(Number)] }, expect.anything());
  });

  it("drops the picked sessions when the week changes, so Merge cannot take rows from another week", async () => {
    const user = userEvent.setup();
    nights((v) => ({ ...v, sessions: { ...v.sessions, week: { ...v.sessions.week, has_prev: true } } }));
    const p = await panel();
    const boxes = await p.findAllByRole("checkbox");
    await user.click(boxes[0]!);
    await user.click(boxes[1]!);
    expect(p.getByRole("button", { name: /^Merge 2 sessions/ })).toBeInTheDocument();
    await user.click(p.getByRole("button", { name: "Previous week" }));
    await waitFor(() => expect(p.queryByRole("button", { name: /^Merge \d+ sessions/ })).toBeNull());
    for (const box of await p.findAllByRole("checkbox")) expect(box).not.toBeChecked();
  });
});
