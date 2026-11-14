import { act, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import { ApiContext, type MothApi } from "../api";
import { fixtureApi } from "../api/fixture";
import type { FillHoursEntry } from "../bindings/FillHoursEntry";
import type { FillHoursPrompt as Prompt } from "../bindings/FillHoursPrompt";
import { ToastProvider } from "../components/Toast";
import { FillHoursPrompt } from "../shell/FillHoursPrompt";
import { useShell } from "../shell/context";
import { ShellProvider } from "../shell/ShellProvider";
import { FillHoursDialog, type Refusal } from "./FillHoursDialog";
import parity from "../../../moth-core/testdata/text_parity.json";
import { parseHours } from "./fillHoursParse";

const prompt = (appid: string, name: string, hltb: number | null, store = "Steam"): Prompt => ({
  appid,
  name,
  store,
  title: "Finished, with no hours",
  body: `${name} is marked finished but has no hours.`,
  hltb_main: hltb,
  use_label: hltb === null ? null : `Use ${hltb}h`,
  hint: hltb === null ? "No How Long to Beat time yet" : null,
});

const racer = prompt("1", "Old Racer", 12);
const quest = prompt("2", "Backyard Quest", null, "GOG");
const farm = prompt("3", "Dusty Farm", 7.5);

function grid(prompts: Prompt[], props: { busy?: boolean; refused?: Record<string, Refusal>; error?: string | null } = {}) {
  const handlers = { onSave: vi.fn(), onNever: vi.fn(), onLater: vi.fn() };
  const tree = (list: Prompt[], p = props) => (
    <ShellProvider initialScreen="library" captureKeys={false}>
      <FillHoursDialog prompts={list} busy={p.busy ?? false} refused={p.refused} error={p.error} {...handlers} />
    </ShellProvider>
  );
  const view = render(tree(prompts));
  return { ...handlers, rerender: (list: Prompt[], p?: typeof props) => view.rerender(tree(list, p)) };
}

const hours = (name: string) => screen.getByRole("textbox", { name: `Hours for ${name}` });

describe("parseHours", () => {
  it("takes decimals with a comma or a dot and nothing else", () => {
    expect([parseHours("12"), parseHours(" 7,5 "), parseHours("0.5"), parseHours(",5"), parseHours("10000")]).toEqual([12, 7.5, 0.5, 0.5, 10000]);
    for (const bad of ["", "0", "-3", "10001", "abc", "1e3", "0x10", "1,2,3", "Infinity"]) expect(parseHours(bad), bad).toBeNull();
  });

  it("gives the same answers as fill_hours::typed_hours", () => {
    for (const [text, want] of parity.hours) expect(parseHours(text as string), text as string).toBe(want);
  });
});

describe("FillHoursDialog", () => {
  it("lists every game with its cover, store, How Long to Beat time and an hours box, prefilled when the time is known", () => {
    grid([quest, racer, farm]);
    const dialog = screen.getByRole("dialog", { name: "Finished, with no hours" });
    expect(within(dialog).getAllByRole("row")).toHaveLength(4);
    expect(within(dialog).getByText("GOG")).toBeInTheDocument();
    expect(within(dialog).getByRole("img", { name: "Old Racer" })).toBeInTheDocument();
    expect(within(dialog).getByText("12h")).toBeInTheDocument();
    expect(within(dialog).getByText("7.5h")).toBeInTheDocument();
    expect(within(dialog).getByLabelText("No How Long to Beat time yet")).toHaveTextContent("—");
    expect(hours("Old Racer")).toHaveValue("12");
    expect(hours("Dusty Farm")).toHaveValue("7.5");
    expect(hours("Backyard Quest")).toHaveValue("");
    expect(screen.getByRole("button", { name: "Save 2 games" })).toBeEnabled();
    expect(screen.getByText("2 of 3 games to save.")).toBeInTheDocument();
  });

  it("saves only the rows with valid values, in one call", async () => {
    const user = userEvent.setup();
    const h = grid([quest, racer, farm]);
    await user.type(hours("Backyard Quest"), "4,5");
    await user.clear(hours("Dusty Farm"));
    await user.click(screen.getByRole("button", { name: "Save 2 games" }));
    expect(h.onSave).toHaveBeenCalledTimes(1);
    expect(h.onSave).toHaveBeenCalledWith([
      { appid: "2", hours: 4.5 },
      { appid: "1", hours: 12 },
    ] satisfies FillHoursEntry[]);
  });

  it("Fill all from How Long to Beat fills empty boxes only, and Clear all empties them", async () => {
    const user = userEvent.setup();
    grid([quest, racer, farm]);
    await user.clear(hours("Old Racer"));
    await user.clear(hours("Dusty Farm"));
    await user.type(hours("Dusty Farm"), "3");
    await user.click(screen.getByRole("button", { name: "Fill all from How Long to Beat" }));
    expect(hours("Old Racer")).toHaveValue("12");
    expect(hours("Dusty Farm")).toHaveValue("3");
    expect(hours("Backyard Quest")).toHaveValue("");
    await user.click(screen.getByRole("button", { name: "Clear all" }));
    for (const n of ["Old Racer", "Dusty Farm", "Backyard Quest"]) expect(hours(n)).toHaveValue("");
    expect(screen.getByRole("button", { name: "Save 0 games" })).toBeDisabled();
  });

  it("Skip leaves a row out (and Include brings it back); Never ask reports the game", async () => {
    const user = userEvent.setup();
    const h = grid([racer, farm]);
    await user.click(screen.getByRole("button", { name: "Skip Old Racer" }));
    expect(hours("Old Racer")).toBeDisabled();
    expect(screen.getByRole("button", { name: "Save 1 game" })).toBeEnabled();
    await user.click(screen.getByRole("button", { name: "Save 1 game" }));
    expect(h.onSave).toHaveBeenCalledWith([{ appid: "3", hours: 7.5 }]);
    await user.click(screen.getByRole("button", { name: "Include Old Racer" }));
    expect(screen.getByRole("button", { name: "Save 2 games" })).toBeEnabled();
    await user.click(screen.getByRole("button", { name: "Never ask about Dusty Farm" }));
    expect(h.onNever).toHaveBeenCalledWith("3");
    expect(h.onSave).toHaveBeenCalledTimes(1);
  });

  it("shows an inline error for text that is not hours and holds Save until it is fixed", async () => {
    const user = userEvent.setup();
    const h = grid([racer, farm]);
    await user.clear(hours("Old Racer"));
    for (const bad of ["abc", "0", "-3", "10001"]) {
      await user.clear(hours("Old Racer"));
      await user.type(hours("Old Racer"), bad);
      expect(await screen.findByRole("alert")).toHaveTextContent(/Enter hours above 0/);
      expect(hours("Old Racer")).toHaveAttribute("aria-invalid", "true");
      expect(screen.getByRole("button", { name: "Save 1 game" })).toBeDisabled();
      expect(screen.getByText(/1 row needs fixing first/)).toBeInTheDocument();
    }
    await user.keyboard("{Enter}");
    expect(h.onSave).not.toHaveBeenCalled();
    await user.clear(hours("Old Racer"));
    expect(screen.queryByRole("alert")).toBeNull();
    expect(screen.getByRole("button", { name: "Save 1 game" })).toBeEnabled();
  });

  it("Enter moves to the next row and saves from the last one", async () => {
    const user = userEvent.setup();
    const h = grid([racer, quest, farm]);
    hours("Old Racer").focus();
    await user.keyboard("{Enter}");
    expect(hours("Backyard Quest")).toHaveFocus();
    await user.type(hours("Backyard Quest"), "5{Enter}");
    expect(hours("Dusty Farm")).toHaveFocus();
    expect(h.onSave).not.toHaveBeenCalled();
    await user.keyboard("{Enter}");
    expect(h.onSave).toHaveBeenCalledWith([
      { appid: "1", hours: 12 },
      { appid: "2", hours: 5 },
      { appid: "3", hours: 7.5 },
    ]);
  });

  it("Enter skips a skipped row", async () => {
    const user = userEvent.setup();
    grid([racer, quest, farm]);
    await user.click(screen.getByRole("button", { name: "Skip Backyard Quest" }));
    hours("Old Racer").focus();
    await user.keyboard("{Enter}");
    expect(hours("Dusty Farm")).toHaveFocus();
  });

  it("Not now and Escape both close without saving", async () => {
    const user = userEvent.setup();
    const h = grid([racer]);
    await user.click(screen.getByRole("button", { name: "Not now" }));
    await user.keyboard("{Escape}");
    expect(h.onLater).toHaveBeenCalledTimes(2);
    expect(h.onSave).not.toHaveBeenCalled();
  });

  it("with one game shows its sentence and no bulk controls", () => {
    grid([racer]);
    expect(screen.getByText("Old Racer is marked finished but has no hours.")).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Clear all" })).toBeNull();
    expect(screen.getByRole("button", { name: "Save 1 game" })).toBeEnabled();
  });

  it("keeps what was typed when the list is refreshed, adds new games and drops finished ones", async () => {
    const user = userEvent.setup();
    const h = grid([racer, quest]);
    await user.type(hours("Backyard Quest"), "9");
    await user.clear(hours("Old Racer"));
    act(() => h.rerender([quest, farm]));
    expect(screen.queryByRole("textbox", { name: "Hours for Old Racer" })).toBeNull();
    expect(hours("Backyard Quest")).toHaveValue("9");
    expect(hours("Dusty Farm")).toHaveValue("7.5");
    expect(screen.getByRole("button", { name: "Save 2 games" })).toBeEnabled();
  });

  it("shows a refusal on its row, leaves that row out of Save, and takes it back once edited", async () => {
    const user = userEvent.setup();
    const h = grid([racer, farm], { refused: { "1": { message: "Old Racer already has hours" } } });
    expect(await within(screen.getByRole("table")).findByRole("alert")).toHaveTextContent("Old Racer already has hours");
    expect(screen.getByRole("button", { name: "Save 1 game" })).toBeEnabled();
    await user.type(hours("Old Racer"), "1");
    expect(screen.queryByRole("alert")).toBeNull();
    expect(screen.getByRole("button", { name: "Save 2 games" })).toBeEnabled();
    h.rerender([racer, farm], { refused: { "1": { message: "Old Racer already has hours" } } });
    expect(await screen.findByRole("alert")).toHaveTextContent("Old Racer already has hours");
  });

  it("disables the buttons while saving and shows a failure", () => {
    grid([racer], { busy: true, error: "Moth is busy" });
    expect(screen.getByRole("button", { name: "Save 1 game" })).toBeDisabled();
    expect(screen.getByRole("button", { name: "Not now" })).toBeDisabled();
    expect(screen.getByText("Moth is busy")).toBeInTheDocument();
  });

  it("renders 300 games quickly and keeps typing local to the row", async () => {
    const many = Array.from({ length: 300 }, (_, i) => prompt(`g${i}`, `Game ${String(i).padStart(3, "0")}`, i % 2 ? 10 : null));
    const t0 = performance.now();
    grid(many);
    expect(performance.now() - t0).toBeLessThan(5000);
    expect(screen.getAllByRole("row")).toHaveLength(301);
    expect(screen.getByRole("button", { name: "Save 150 games" })).toBeEnabled();
    const user = userEvent.setup({ delay: null });
    await user.type(hours("Game 000"), "12");
    expect(screen.getByRole("button", { name: "Save 151 games" })).toBeEnabled();
  }, 20000);
});

function mount(api: MothApi, scope: string | null = null) {
  const tree = (s: string | null) => (
    <ApiContext.Provider value={api}>
      <ToastProvider>
        <ShellProvider initialScreen="year">
          <FillHoursPrompt scope={s} />
        </ShellProvider>
      </ToastProvider>
    </ApiContext.Provider>
  );
  const view = render(tree(scope));
  return { again: (s: string | null) => view.rerender(tree(s)) };
}

function quiet(overrides: Partial<MothApi> = {}): MothApi {
  const base = fixtureApi();
  return { ...base, getArrivals: () => Promise.resolve({ prompts: [] }), answerFillHoursBatch: vi.fn(base.answerFillHoursBatch.bind(base)), dismissFillHours: vi.fn(base.dismissFillHours.bind(base)), getFillHours: vi.fn(base.getFillHours.bind(base)), ...overrides };
}

describe("FillHoursPrompt", () => {
  it("opens one grid with every game and writes them in one call", async () => {
    const user = userEvent.setup();
    const api = quiet();
    mount(api);
    await screen.findByRole("dialog");
    expect(screen.getAllByRole("row")).toHaveLength(3);
    expect(hours("Old Racer")).toHaveValue("12");
    await user.type(hours("Backyard Quest"), "3");
    await user.click(screen.getByRole("button", { name: "Save 2 games" }));
    expect(api.answerFillHoursBatch).toHaveBeenCalledTimes(1);
    expect(api.answerFillHoursBatch).toHaveBeenCalledWith([
      { appid: "fx-2", hours: 3 },
      { appid: "fx-1", hours: 12 },
    ]);
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    expect(await screen.findByText("Added hours to 2 games.")).toBeInTheDocument();
  });

  it("Never ask is remembered through the api, drops that row and keeps the rest", async () => {
    const user = userEvent.setup();
    const api = quiet();
    mount(api);
    await screen.findByRole("dialog");
    await user.type(hours("Backyard Quest"), "2");
    await user.click(screen.getByRole("button", { name: "Never ask about Old Racer" }));
    expect(api.dismissFillHours).toHaveBeenCalledWith("fx-1");
    await waitFor(() => expect(screen.queryByRole("textbox", { name: "Hours for Old Racer" })).toBeNull());
    expect(hours("Backyard Quest")).toHaveValue("2");
  });

  it("Not now hides the grid until the next sync ends, and it stays hidden while one runs", async () => {
    const user = userEvent.setup();
    const api = quiet();
    const { again } = mount(api);
    await user.click(await screen.findByRole("button", { name: "Not now" }));
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(api.answerFillHoursBatch).not.toHaveBeenCalled();
    again("all");
    expect(screen.queryByRole("dialog")).toBeNull();
    again(null);
    expect(await screen.findByRole("dialog")).toBeInTheDocument();
  });

  it("waits while a bundle question is open, and stays quiet when nothing is waiting", async () => {
    const waiting = quiet({ getArrivals: () => Promise.resolve({ prompts: [{ id: "x", title: "", body: "", bought_label: "", before_label: "", later_label: "" }] }) });
    mount(waiting);
    await waitFor(() => expect(waiting.getArrivals).toBeDefined());
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(waiting.getFillHours).not.toHaveBeenCalled();
  });

  it("shows nothing when the list is empty", async () => {
    const api = quiet({ getFillHours: vi.fn(() => Promise.resolve({ prompts: [] })) });
    mount(api);
    await waitFor(() => expect(api.getFillHours).toHaveBeenCalled());
    expect(screen.queryByRole("dialog")).toBeNull();
  });

  it("saves what it can, keeps the refused rows with their reason, and lets the person try again", async () => {
    const user = userEvent.setup();
    const answer = vi
      .fn()
      .mockResolvedValueOnce({ change: { library: {}, card: null, toast: "Added hours to 1 game.", undo: null }, refused: [{ appid: "fx-1", message: "Old Racer already has hours. Change them on its card." }] })
      .mockResolvedValue({ change: null, refused: [] });
    mount(quiet({ answerFillHoursBatch: answer }));
    await user.type(await screen.findByRole("textbox", { name: "Hours for Backyard Quest" }), "3");
    await user.click(screen.getByRole("button", { name: "Save 2 games" }));
    expect(await within(screen.getByRole("dialog")).findByRole("alert")).toHaveTextContent("Old Racer already has hours");
    expect(screen.queryByRole("textbox", { name: "Hours for Backyard Quest" })).toBeNull();
    expect(hours("Old Racer")).toHaveValue("12");
    expect(screen.getByRole("button", { name: "Save 0 games" })).toBeDisabled();
    await user.clear(hours("Old Racer"));
    await user.type(hours("Old Racer"), "13");
    await user.click(screen.getByRole("button", { name: "Save 1 game" }));
    await waitFor(() => expect(answer).toHaveBeenCalledTimes(2));
    expect(answer).toHaveBeenLastCalledWith([{ appid: "fx-1", hours: 13 }]);
  });

  it("keeps the grid, and the typed hours, when the whole save fails", async () => {
    const user = userEvent.setup();
    mount(quiet({ answerFillHoursBatch: vi.fn(() => Promise.reject(new Error("Moth can't write right now"))) }));
    await user.type(await screen.findByRole("textbox", { name: "Hours for Backyard Quest" }), "3");
    await user.click(screen.getByRole("button", { name: "Save 2 games" }));
    expect(await within(screen.getByRole("dialog")).findByRole("alert")).toHaveTextContent("Moth can't write right now");
    expect(hours("Backyard Quest")).toHaveValue("3");
    expect(screen.getByRole("button", { name: "Save 2 games" })).toBeEnabled();
  });

  it("keeps an open grid, and what was typed, while a sync runs and when the fresh list comes in", async () => {
    const user = userEvent.setup();
    let list = [prompt("fx-2", "Backyard Quest", null), prompt("fx-1", "Old Racer", 12)];
    const api = quiet({ getFillHours: vi.fn(() => Promise.resolve({ prompts: list })) });
    const { again } = mount(api);
    await user.type(await screen.findByRole("textbox", { name: "Hours for Backyard Quest" }), "7");
    again("all");
    expect(hours("Backyard Quest")).toHaveValue("7");
    list = [prompt("fx-2", "Backyard Quest", null), prompt("fx-1", "Old Racer", 12), prompt("fx-9", "Zeta Run", 4)];
    again(null);
    expect(await screen.findByRole("textbox", { name: "Hours for Zeta Run" })).toHaveValue("4");
    expect(hours("Backyard Quest")).toHaveValue("7");
  });

  it("asks again once the arrivals question has been answered", async () => {
    let waiting = true;
    const api = quiet({ getArrivals: vi.fn(() => Promise.resolve({ prompts: waiting ? [{ id: "x" } as never] : [] })) });
    function Answer() {
      const { bumpRevision } = useShell();
      return (
        <button
          onClick={() => {
            waiting = false;
            bumpRevision();
          }}
        >
          answered
        </button>
      );
    }
    render(
      <ApiContext.Provider value={api}>
        <ToastProvider>
          <ShellProvider initialScreen="year">
            <FillHoursPrompt scope={null} />
            <Answer />
          </ShellProvider>
        </ToastProvider>
      </ApiContext.Provider>,
    );
    await waitFor(() => expect(api.getArrivals).toHaveBeenCalled());
    expect(screen.queryByRole("dialog")).toBeNull();
    await userEvent.setup().click(screen.getByRole("button", { name: "answered" }));
    expect(await screen.findByRole("dialog")).toBeInTheDocument();
  });
});
