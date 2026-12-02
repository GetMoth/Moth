import { fireEvent, render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";
import { ApiContext, type MothApi } from "../../api";
import { fixtureApi } from "../../api/fixture";
import type { GoalsView } from "../../bindings/GoalsView";
import { ToastContext } from "../../components/toast-context";
import { ShellProvider } from "../../shell/ShellProvider";
import { Goals } from "./Goals";

const view: GoalsView = {
  full: {
    appid: "292030",
    title: "The Witcher 3, once more",
    subtitle: "before Songs of the Path · out 18 Mar 2027 · A new run · main story, 52h",
    stats: [
      { label: "until it's out", value: "143", tone: "plain" },
      { label: "to go of 52h", value: "44h", tone: "plain" },
      { label: "a week needed", value: "2.2h", tone: "good" },
    ],
    need_note: "about 19 min a day",
    fraction: 0.15,
    pace_mark: null,
    legend: ["8h played this run · since 2 Oct"],
    say: { lead: "On track, 8 weeks early.", rest: "You've played 3.1h a week this run; you need 2.2h.", tone: "good" },
    weeks: [{ label: "5 Oct", height: 0.5, now: false }, { label: "", height: 0.8, now: true }],
    need_line: 0.4,
    weeks_note: "Each week of this run. The dashed line is the 2.2h a week you need.",
    first_in_queue: false,
    live_note: "+1.5h tonight",
  },
  others: [{ appid: "99", name: "Pentiment", line: "12 Dec · On pace, just in time.", fraction: 0.4, tone: "good" }],
};

const NONE: GoalsView = { full: null, others: [] };
const PENTIMENT = "1205520";

function setup(goals: GoalsView = view, api: MothApi = fixtureApi()) {
  const on = { onPlay: vi.fn(), onOpen: vi.fn(), onPutFirst: vi.fn(), onStop: vi.fn() };
  render(
    <ApiContext.Provider value={api}>
      <ToastContext.Provider value={vi.fn()}>
        <ShellProvider initialScreen="tonight" captureKeys={false}>
          <Goals goals={goals} {...on} />
        </ShellProvider>
      </ToastContext.Provider>
    </ApiContext.Provider>,
  );
  return on;
}

afterEach(() => history.replaceState(null, "", "/"));

describe("Goals", () => {
  it("shows the goal in full with its sentence and the live hours", () => {
    setup();
    expect(screen.getByText("On track, 8 weeks early.")).toBeTruthy();
    expect(screen.getByText("+1.5h tonight")).toBeTruthy();
    expect(screen.getByText("about 19 min a day")).toBeTruthy();
  });

  it("plays, queues first and stops from the buttons", () => {
    const on = setup();
    fireEvent.click(screen.getByRole("button", { name: "Play now" }));
    fireEvent.click(screen.getByRole("button", { name: "Put it first in the queue" }));
    fireEvent.click(screen.getByRole("button", { name: "Remove goal" }));
    expect(on.onPlay).toHaveBeenCalledWith("292030");
    expect(on.onPutFirst).toHaveBeenCalledWith("292030");
    expect(on.onStop).toHaveBeenCalledWith("292030");
  });

  it("hides Put it first when the game already is first, and lists the other goals", () => {
    const on = setup({ ...view, full: { ...view.full!, first_in_queue: true } });
    expect(screen.queryByRole("button", { name: "Put it first in the queue" })).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: /Pentiment/ }));
    expect(on.onOpen).toHaveBeenCalledWith("99");
  });

  it("with no goals it says what a goal is, then asks for the release first and then the games", async () => {
    const base = fixtureApi();
    const api = { ...base, setGoalBefore: vi.fn(base.setGoalBefore.bind(base)) };
    const on = setup(NONE, api);
    expect(screen.getByText(/Pick a game and a date or a release/)).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Add a goal" })).toBeNull();
    await userEvent.click(screen.getByRole("button", { name: "Set a goal" }));
    const targets = await screen.findByRole("dialog", { name: "Set a goal" });
    const coming = await within(targets).findByRole("group", { name: "Coming out" });
    await userEvent.click(within(coming).getByRole("option", { name: /Slay the Spire 2/ }));
    const games = await screen.findByRole("dialog", { name: "Finish games before Slay the Spire 2" });
    await userEvent.click(await within(games).findByRole("option", { name: /Pentiment/ }));
    await userEvent.click(within(games).getByRole("button", { name: "Set goal for 1 game" }));
    expect(api.setGoalBefore).toHaveBeenCalledWith([PENTIMENT], "2868840");
    expect(on.onOpen).not.toHaveBeenCalled();
  });

  it("a DLC's base game comes first, and undated releases say so", async () => {
    setup(NONE, fixtureApi());
    await userEvent.click(screen.getByRole("button", { name: "Set a goal" }));
    const coming = await within(await screen.findByRole("dialog", { name: "Set a goal" })).findByRole("group", { name: "Coming out" });
    expect(within(coming).getByRole("option", { name: /Songs of the Past/ })).toHaveTextContent("No date yet");
    await userEvent.click(within(coming).getByRole("option", { name: /Silksong Sea of Sorrow/ }));
    const games = await screen.findByRole("dialog", { name: "Finish games before Silksong Sea of Sorrow" });
    const base = await within(games).findByRole("group", { name: "Base game" });
    expect(within(base).getAllByRole("option").map((o) => o.querySelector(".tn-gp-name")?.textContent)).toEqual(["Hollow Knight: Silksong"]);
    expect(within(within(games).getByRole("group", { name: "Queue" })).queryByRole("option", { name: /Hollow Knight: Silksong/ })).toBeNull();
  });

  it("A date picks one game and sets its goal in place", async () => {
    history.replaceState(null, "", "/?cardScene=release-pick");
    const base = fixtureApi();
    const api = { ...base, setPlanDueRelease: vi.fn(base.setPlanDueRelease.bind(base)) };
    setup(NONE, api);
    await userEvent.click(screen.getByRole("button", { name: "Set a goal" }));
    await userEvent.click(await within(await screen.findByRole("dialog", { name: "Set a goal" })).findByRole("option", { name: /A date/ }));
    const picker = await screen.findByRole("dialog", { name: "Set a goal for a game" });
    await userEvent.click(await within(picker).findByRole("option", { name: /Pentiment/ }));
    const goal = await screen.findByRole("group", { name: "Goal for Pentiment" });
    await userEvent.click(within(goal).getByRole("button", { name: "Done" }));
    expect(screen.queryByRole("group", { name: "Goal for Pentiment" })).toBeNull();
  });

  it("Change goal edits in the panel instead of opening the card, and Add a goal offers another", async () => {
    const base = fixtureApi();
    const api = { ...base, setGameGoal: vi.fn(base.setGameGoal.bind(base)) };
    const on = setup({ ...view, full: { ...view.full!, appid: PENTIMENT, title: "Pentiment" } }, api);
    expect(screen.getByRole("button", { name: "Add a goal" })).toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: "Change goal" }));
    const goal = await screen.findByRole("group", { name: "Goal for Pentiment" });
    expect(on.onOpen).not.toHaveBeenCalled();
    expect(screen.queryByRole("button", { name: "Play now" })).toBeNull();
    await userEvent.click(await within(goal).findByRole("radio", { name: "A new run" }));
    expect(api.setGameGoal).toHaveBeenCalledWith(PENTIMENT, "new_run", expect.any(String));
    await userEvent.click(within(goal).getByRole("button", { name: "Done" }));
    expect(screen.getByRole("button", { name: "Play now" })).toBeInTheDocument();
  });

  it("a game outside Up next is offered a place there before its goal", async () => {
    const base = fixtureApi();
    const card = await base.getGameCard(PENTIMENT);
    let planned = false;
    const api: MothApi = {
      ...base,
      getGameCard: () => Promise.resolve(planned ? card : { ...card, overview: { ...card.overview, plan: null } }),
      queueAdd: vi.fn((appid: string) => {
        planned = true;
        return base.queueAdd(appid);
      }),
    };
    setup(NONE, api);
    await userEvent.click(screen.getByRole("button", { name: "Set a goal" }));
    await userEvent.click(await screen.findByRole("option", { name: /A date/ }));
    await userEvent.click(await screen.findByRole("option", { name: /Pentiment/ }));
    const goal = await screen.findByRole("group", { name: "Goal for Pentiment" });
    expect(await within(goal).findByText(/A goal needs the game in the queue/)).toBeInTheDocument();
    await userEvent.click(within(goal).getByRole("button", { name: "Add to queue" }));
    expect(api.queueAdd).toHaveBeenCalledWith(PENTIMENT);
    expect(await within(goal).findByRole("radiogroup", { name: "How" })).toBeInTheDocument();
  });
});
