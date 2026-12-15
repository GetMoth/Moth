import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { useEffect } from "react";
import { describe, expect, it, vi } from "vitest";
import { ApiContext, type MothApi } from "../../api";
import { fixtureApi } from "../../api/fixture";
import { ToastProvider } from "../../components/Toast";
import { useShell } from "../../shell/context";
import { ShellProvider } from "../../shell/ShellProvider";
import { SyncContext } from "../../shell/sync";
import { SyncProvider } from "../../shell/SyncProvider";
import { GameSheet } from "./GameSheet";
import { Dialogs } from "../../dialogs/Dialogs";

function Opener({ appid }: { appid: string }) {
  const { openGame } = useShell();
  useEffect(() => openGame(appid), [openGame, appid]);
  return null;
}

const HOUSE = { open_folder: { label: "Open install folder", note: null }, uninstall: { label: "Uninstall…", note: null }, store: { label: "Show in store", note: null }, remove_install: null, install: null, install_hint: null };

const IDLE_SYNC = { scope: null, progress: null, copy: null, start: () => undefined, cancel: () => undefined };

function setup(appid: string, overrides: Partial<MothApi> = {}, realSync = false) {
  const base = fixtureApi();
  const api: MothApi = {
    ...base,
    hideGame: vi.fn(base.hideGame.bind(base)),
    showGameAgain: vi.fn(base.showGameAgain.bind(base)),
    setCopyOwnership: vi.fn(base.setCopyOwnership.bind(base)),
    addCopy: vi.fn(base.addCopy.bind(base)),
    splitCopy: vi.fn(base.splitCopy.bind(base)),
    getHousekeeping: () => Promise.resolve(HOUSE),
    setGameStatus: vi.fn(base.setGameStatus.bind(base)),
    setFinishedBeforeMoth: vi.fn(base.setFinishedBeforeMoth.bind(base)),
    setGamePin: vi.fn(base.setGamePin.bind(base)),
    fixHours: vi.fn(base.fixHours.bind(base)),
    undo: vi.fn(base.undo.bind(base)),
    ...overrides,
  };
  render(
    <ApiContext.Provider value={api}>
      <ToastProvider>
        <ShellProvider initialScreen="tonight">
          {realSync ? (
            <SyncProvider>
              <Opener appid={appid} />
              <GameSheet />
            </SyncProvider>
          ) : (
            <SyncContext.Provider value={IDLE_SYNC}>
              <Opener appid={appid} />
              <GameSheet />
              <Dialogs />
            </SyncContext.Provider>
          )}
        </ShellProvider>
      </ToastProvider>
    </ApiContext.Provider>,
  );
  return api;
}

const chip = () => document.querySelector<HTMLButtonElement>(".cd-chip-status")!;
const menu = (name: string) => screen.findByRole("menu", { name });
const rowsOf = (m: HTMLElement) => Array.from(m.querySelectorAll('[role^="menuitem"]')).map((r) => r.querySelector(".cd-pop-text > span")?.textContent);

async function openStatus(user: ReturnType<typeof userEvent.setup>) {
  await screen.findByRole("heading", { level: 2 });
  await user.click(chip());
  return menu("Status");
}

const SCENES: Array<[string, string, string[]]> = [
  ["1030300", "Hollow Knight: Silksong", ["Stop and save", "Pause", "Queue · 1", "Time left", "How this is worked out"]],
  ["1145360", "Hades", ["2 copies · Steam, GOG", "Hours by source", "PC"]],
  ["1205520", "Pentiment", ["Queue", "Time left"]],
  ["2379780", "Balatro", ["Endless"]],
  ["588650", "Dead Cells", ["Dropped"]],
  ["1145350", "Hades II", ["Alert me on release"]],
];

describe("Game card", () => {
  it.each(SCENES)("renders %s with its key text", async (appid, name, texts) => {
    setup(appid);
    await screen.findByRole("heading", { name });
    for (const t of texts) expect(screen.getAllByText(new RegExp(t.replace(/[.*+?^${}()|[\]\\]/g, "\\$&"))).length).toBeGreaterThan(0);
  });

  it("has five tabs: Overview, Plan, Sessions, Achievements, Details", async () => {
    setup("1030300");
    await screen.findByRole("heading", { name: "Hollow Knight: Silksong" });
    expect(within(screen.getByRole("tablist")).getAllByRole("tab").map((t) => t.textContent?.replace(/\d+$/, ""))).toEqual(["Overview", "Plan", "Sessions", "Achievements", "Details"]);
  });

  it("has no Plan tab on a wishlist game", async () => {
    setup("1145350");
    await screen.findByRole("heading", { name: "Hades II" });
    expect(screen.queryByRole("tab", { name: "Plan" })).toBeNull();
  });

  it.each([
    [1, "Sessions, 1 needs your decision"],
    [2, "Sessions, 2 need your decision"],
  ])("a Sessions tab with %i pending decisions carries a count badge and says so in its name", async (n, name) => {
    const user = userEvent.setup();
    const base = fixtureApi();
    const getSessionTwins = async () => {
      const view = await base.getSessionTwins();
      return { ...view, rows: view.rows.slice(0, n).map((r) => ({ ...r, covers: ["1030300"] })) };
    };
    setup("1030300", { getSessionTwins });
    const tab = await screen.findByRole("tab", { name });
    expect(tab).toHaveTextContent(`Sessions${n}`);
    expect(screen.queryByRole("tab", { name: /^Sessions \(/ })).toBeNull();
    await user.click(tab);
    expect((await screen.findAllByTestId("decision-row")).length).toBe(n);
  });

  it("the Plan tab holds the queue slot, the goal and Finish by, fully open", async () => {
    const user = userEvent.setup();
    setup("1030300");
    await user.click(await screen.findByRole("tab", { name: "Plan" }));
    expect(screen.getByText("In queue")).toBeInTheDocument();
    expect(screen.getByRole("group", { name: "Plan slot" })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Set a goal" })).toBeInTheDocument();
    expect(document.querySelector("details")).toBeNull();
  });

  it("the Plan tab shows the late warning with Move to the front", async () => {
    const user = userEvent.setup();
    setup("1205520");
    await user.click(await screen.findByRole("tab", { name: "Plan" }));
    expect(screen.getByText(/Late by/)).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Move to the front" })).toBeInTheDocument();
  });

  it("the Overview stat row ends with an Achievements button that opens the Achievements tab", async () => {
    const user = userEvent.setup();
    setup("1030300");
    const button = await screen.findByRole("button", { name: "Achievements, 23 of 46. Open" });
    expect(button).toHaveTextContent("23/46");
    await user.click(button);
    expect(screen.getByRole("tab", { name: "Achievements" })).toHaveAttribute("aria-selected", "true");
    expect(screen.getByRole("button", { name: "See all 46" })).toBeInTheDocument();
  });

  it("the length switch names each length with its hours and the Time left chip follows the choice", async () => {
    const user = userEvent.setup();
    setup("1030300");
    await screen.findByRole("heading", { name: "Hollow Knight: Silksong" });
    const group = screen.getByRole("radiogroup", { name: "Length that counts" });
    expect(within(group).getAllByRole("radio").map((r) => r.closest("label")?.textContent)).toEqual(["Main story 32h", "Main + extras 45h", "Completionist 62h"]);
    expect(document.querySelector(".cd-stat .m-source")).toHaveTextContent("32h main story · HowLongToBeat");
    await user.click(within(group).getByRole("radio", { name: "Main + extras 45h" }));
    await waitFor(() => expect(document.querySelector(".cd-stat .m-source")).toHaveTextContent("45h main + extras · HowLongToBeat"));
  });

  it("colours the stats, draws one bar of played against the chosen length, and keeps the plan off the Overview", async () => {
    setup("1030300");
    await screen.findByRole("heading", { name: "Hollow Knight: Silksong" });
    const stats = document.querySelectorAll(".cd-stat-v");
    expect([...stats].map((s) => s.getAttribute("data-tone"))).toEqual(["pink", "amber", "lavender", "lavender"]);
    expect(screen.getByRole("img", { name: /played of 32h main story/ })).toBeInTheDocument();
    expect(document.querySelector(".cd-mark")).toBeNull();
    expect(screen.queryByText(/Time left ·/)).toBeNull();
    expect(document.querySelectorAll(".cd-plan")).toHaveLength(0);
  });

  it("shows the store logos with the copies in the header", async () => {
    setup("1145360");
    await screen.findByRole("heading", { name: "Hades" });
    expect(document.querySelectorAll(".cd-copies .m-brand-logo, .cd-copies .m-brand-initial")).toHaveLength(2);
  });

  it("keeps Log time off wishlist games, shows the bell, and has nothing to hide or set aside", async () => {
    setup("1145350");
    await screen.findByRole("heading", { name: "Hades II" });
    expect(screen.queryByRole("button", { name: "Log missed play" })).toBeNull();
    expect(screen.getByRole("button", { name: "Alert me on release" })).toBeInTheDocument();
    expect(chip()).toHaveAttribute("data-static");
    expect(screen.queryByRole("button", { name: "More" })).toBeNull();
    expect(screen.getAllByRole("tab").map((t) => t.textContent)).toEqual(["Overview", "Details"]);
  });

  it("offers a goal on a wishlist game not out yet: pick unfinished games to beat before it", async () => {
    const base = fixtureApi();
    const setGoalBefore = vi.fn(base.setGoalBefore.bind(base));
    setup("1663850", { setGoalBefore });
    await screen.findByRole("heading", { name: "Replaced" });
    fireEvent.click(screen.getByRole("button", { name: "Set a goal" }));
    const list = await screen.findByRole("listbox", { name: "Your games" });
    fireEvent.click(await within(list).findByRole("option", { name: /Hollow Knight: Silksong/ }));
    fireEvent.click(screen.getByRole("button", { name: "Set goal for 1 game" }));
    await waitFor(() => expect(setGoalBefore).toHaveBeenCalledWith(["1030300"], "1663850"));
  });

  it("offers no goal on a wishlist game that is already out", async () => {
    setup("1145350");
    await screen.findByRole("heading", { name: "Hades II" });
    expect(screen.queryByRole("button", { name: "Set a goal" })).toBeNull();
  });

  it("shows the position in Up next on the button", async () => {
    setup("1030300");
    expect(await screen.findByRole("button", { name: /^Queue · 1$/ })).toHaveAttribute("aria-pressed", "true");
  });

  it("leads with Stop and save while the game records, Pause beside it, as Plan does", async () => {
    const user = userEvent.setup();
    const liveStop = vi.fn(async () => ({ undo: null }) as unknown as Awaited<ReturnType<MothApi["liveStop"]>>);
    setup("1030300", { liveStop });
    const stop = await screen.findByRole("button", { name: "Stop and save" });
    expect(stop).toHaveClass("btn-primary");
    expect(screen.getByRole("button", { name: "Pause" })).not.toHaveClass("btn-primary");
    await user.click(stop);
    await waitFor(() => expect(liveStop).toHaveBeenCalledTimes(1));
  });

  it("changes status from the chip's menu, toasts and undoes through api.undo", async () => {
    const user = userEvent.setup();
    const api = setup("1205520");
    const m = await openStatus(user);
    expect(rowsOf(m)).toEqual(["Playing", "Finished", "Set aside", "Endless", "Dropped"]);
    expect(within(m).getByRole("menuitemradio", { name: /Playing/ })).toHaveAttribute("aria-checked", "true");
    expect(within(m).getByText("Paused.")).toBeInTheDocument();
    expect(screen.queryByRole("combobox")).toBeNull();
    await user.click(within(m).getByRole("menuitemradio", { name: /Set aside/ }));
    expect(api.setGameStatus).toHaveBeenCalledWith("1205520", "aside");
    expect(screen.queryByRole("menu")).toBeNull();
    const toast = await screen.findByRole("status");
    expect(toast).toHaveTextContent("Set aside");
    await user.click(within(toast).getByRole("button", { name: "Undo" }));
    await waitFor(() => expect(api.undo).toHaveBeenCalledTimes(1));
    await waitFor(() => expect(chip()).toHaveTextContent("Playing"));
  });

  it("has no separate Set aside, Bring back, Remove from library or Not a game button", async () => {
    setup("1205520");
    await screen.findByRole("heading", { name: "Pentiment" });
    for (const name of ["Set aside", "Bring back", "Remove from library", "Not a game", "Show in Library"]) expect(screen.queryByRole("button", { name })).toBeNull();
  });

  it("Escape closes the menu first, then the card", async () => {
    const user = userEvent.setup();
    setup("1205520");
    await openStatus(user);
    await user.keyboard("{Escape}");
    expect(screen.queryByRole("menu")).toBeNull();
    expect(screen.getByRole("dialog", { name: "Pentiment" })).toBeInTheDocument();
    expect(chip()).toHaveFocus();
    await user.keyboard("{Escape}");
    expect(screen.queryByRole("dialog")).toBeNull();
  });

  it("moves through the menu with the arrow keys", async () => {
    const user = userEvent.setup();
    setup("1205520");
    await openStatus(user);
    await user.keyboard("{ArrowDown}");
    expect(screen.getByRole("menuitemradio", { name: /Finished/ })).toHaveFocus();
    await user.keyboard("{ArrowUp}{ArrowUp}");
    expect(screen.getByRole("menuitemradio", { name: /Dropped/ })).toHaveFocus();
  });

  it("asks when a game was finished, and Escape or Cancel changes nothing", async () => {
    const user = userEvent.setup();
    const api = setup("1205520");
    await user.click(within(await openStatus(user)).getByRole("menuitemradio", { name: /Finished/ }));
    expect(await screen.findByRole("dialog", { name: "When did you finish?" })).toBeInTheDocument();
    await user.keyboard("{Escape}");
    expect(screen.queryByRole("dialog", { name: "When did you finish?" })).toBeNull();
    await user.click(within(await openStatus(user)).getByRole("menuitemradio", { name: /Finished/ }));
    await user.click(await screen.findByRole("button", { name: "Cancel" }));
    expect(api.setGameStatus).not.toHaveBeenCalled();
    expect(chip()).toHaveTextContent("Playing");
  });

  it("finishes now, then 'Finished before Moth' is a switch at the foot of the menu", async () => {
    const user = userEvent.setup();
    const api = setup("1205520");
    expect(within(await openStatus(user)).queryByRole("switch", { name: "Finished before Moth" })).toBeNull();
    await user.click(within(screen.getByRole("menu", { name: "Status" })).getByRole("menuitemradio", { name: /Finished/ }));
    await user.click(await screen.findByRole("button", { name: "Finished now" }));
    expect(api.setGameStatus).toHaveBeenCalledWith("1205520", "finished");
    await waitFor(() => expect(chip()).toHaveTextContent("Finished"));
    const m = await openStatus(user);
    const toggle = within(m).getByRole("switch", { name: "Finished before Moth" });
    expect(toggle).toHaveAttribute("aria-checked", "false");
    await user.click(toggle);
    expect(api.setFinishedBeforeMoth).toHaveBeenCalledWith("1205520", true);
    await waitFor(() => expect(screen.getByRole("switch", { name: "Finished before Moth" })).toHaveAttribute("aria-checked", "true"));
    await user.click(screen.getByRole("switch", { name: "Finished before Moth" }));
    expect(api.setFinishedBeforeMoth).toHaveBeenLastCalledWith("1205520", false);
  });

  it("finishes before Moth straight from the dialog, and un-finishing takes the switch away", async () => {
    const user = userEvent.setup();
    const api = setup("1205520");
    await user.click(within(await openStatus(user)).getByRole("menuitemradio", { name: /Finished/ }));
    await user.click(await screen.findByRole("button", { name: "Finished before Moth" }));
    expect(api.setGameStatus).toHaveBeenCalledWith("1205520", "finished", true);
    await waitFor(() => expect(chip()).toHaveTextContent("Finished"));
    await user.click(chip());
    expect(within(await menu("Status")).getByRole("switch", { name: "Finished before Moth" })).toHaveAttribute("aria-checked", "true");
    await user.click(screen.getByRole("menuitemradio", { name: /Set aside/ }));
    await user.click(chip());
    expect(within(await menu("Status")).queryByRole("switch", { name: "Finished before Moth" })).toBeNull();
  });

  it("brings a set-aside game back with the Playing row", async () => {
    const user = userEvent.setup();
    const api = setup("1205520");
    await user.click(within(await openStatus(user)).getByRole("menuitemradio", { name: /Set aside/ }));
    await waitFor(() => expect(chip()).toHaveTextContent("Set aside"));
    await user.click(chip());
    await user.click(within(await menu("Status")).getByRole("menuitemradio", { name: /Playing/ }));
    expect(api.setGameStatus).toHaveBeenLastCalledWith("1205520", "playing");
  });

  it("the ··· menu lists the rare things and puts the destructive ones last, under a divider, in coral", async () => {
    const user = userEvent.setup();
    setup("1205520");
    await screen.findByRole("heading", { name: "Pentiment" });
    await user.click(screen.getByRole("button", { name: "More" }));
    const m = await menu("More");
    expect(rowsOf(m)).toEqual(["Show in store", "Open install folder", "Add a cloud link", "Hide from library", "Uninstall…"]);
    const items = within(m).getAllByRole("menuitem");
    expect(items.slice(-2).map((i) => i.hasAttribute("data-danger"))).toEqual([true, true]);
    expect(items.filter((i) => i.hasAttribute("data-danger") && i.hasAttribute("data-divided"))).toHaveLength(1);
    expect(items[3]).toHaveAttribute("data-divided");
  });

  it("Remove from installed toasts with Undo, and Undo hands its token to api.undo", async () => {
    const user = userEvent.setup();
    const removeFromInstalled = vi.fn(() => Promise.resolve({ toast: "Pentiment is no longer listed as installed. Moth keeps its play history.", undo: "tok-remove" }));
    const undo = vi.fn(() => Promise.resolve());
    const house = { ...HOUSE, open_folder: null, uninstall: null, remove_install: { label: "Remove from installed", note: "Pentiment is no longer listed as installed. Moth keeps its play history." } };
    setup("1205520", { getHousekeeping: () => Promise.resolve(house), removeFromInstalled, undo });
    await screen.findByRole("heading", { name: "Pentiment" });
    await user.click(screen.getByRole("button", { name: "More" }));
    await user.click(await screen.findByRole("menuitem", { name: "Remove from installed" }));
    expect(removeFromInstalled).toHaveBeenCalledWith("1205520");
    const toast = await screen.findByRole("status");
    expect(toast).toHaveTextContent("Pentiment is no longer listed as installed. Moth keeps its play history.");
    await user.click(within(toast).getByRole("button", { name: "Undo" }));
    await waitFor(() => expect(undo).toHaveBeenCalledWith("tok-remove"));
  });

  it("Hide from library asks why: Cancel hides nothing, each reason is its own call", async () => {
    const user = userEvent.setup();
    const api = setup("1205520");
    await screen.findByRole("heading", { name: "Pentiment" });
    await user.click(screen.getByRole("button", { name: "More" }));
    await user.click(await screen.findByRole("menuitem", { name: "Hide from library" }));
    const ask = await screen.findByRole("dialog", { name: /Hide .* from your Library\?/ });
    expect(ask).toHaveTextContent("Not a game");
    expect(ask).toHaveTextContent("Hide game");
    await user.click(within(ask).getByRole("button", { name: "Cancel" }));
    expect(api.hideGame).not.toHaveBeenCalled();

    await user.click(screen.getByRole("button", { name: "More" }));
    await user.click(await screen.findByRole("menuitem", { name: "Hide from library" }));
    await user.click(within(await screen.findByRole("dialog", { name: /Hide/ })).getByRole("button", { name: "Hide game" }));
    expect(api.hideGame).toHaveBeenCalledWith("1205520", "dont_want");
    expect(await screen.findByText(/Hidden from Library\. Stats still counts it\./)).toBeInTheDocument();
  });

  it("a hidden game says so above the tabs and Show again brings it back; as a not-game it names the statistics", async () => {
    const user = userEvent.setup();
    const api = setup("1205520");
    await screen.findByRole("heading", { name: "Pentiment" });
    await user.click(screen.getByRole("button", { name: "More" }));
    await user.click(await screen.findByRole("menuitem", { name: "Hide from library" }));
    await user.click(within(await screen.findByRole("dialog", { name: /Hide/ })).getByRole("button", { name: "Not a game" }));
    expect(api.hideGame).toHaveBeenCalledWith("1205520", "not_a_game");
    expect(await screen.findByText(/Hidden from Library and Stats/)).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "More" }));
    expect(screen.queryByRole("menuitem", { name: "Hide from library" })).toBeNull();
    await user.click(screen.getByRole("menuitem", { name: "Show again" }));
    expect(api.showGameAgain).toHaveBeenCalledWith("1205520");
    await waitFor(() => expect(screen.queryByText(/left out of your statistics/)).toBeNull());
  });

  it("shows the achievements in their own tab, with See all opening the full list as a sheet", async () => {
    const user = userEvent.setup();
    setup("1030300");
    await user.click(await screen.findByRole("tab", { name: "Achievements" }));
    await user.click(await screen.findByRole("button", { name: "See all 46" }));
    const sheet = await screen.findByRole("dialog", { name: "Achievements for Hollow Knight: Silksong" });
    expect(within(sheet).getAllByRole("listitem").length).toBe(46);
    await user.keyboard("{Escape}");
    expect(screen.queryByRole("dialog", { name: /Achievements for/ })).toBeNull();
    expect(screen.getByRole("dialog", { name: "Hollow Knight: Silksong" })).toBeInTheDocument();
  });

  it("hides the achievements section entirely when the store has none", async () => {
    setup("2379780");
    await screen.findByRole("heading", { name: "Balatro" });
    expect(screen.queryByRole("region", { name: "Achievements" })).toBeNull();
    expect(screen.queryByRole("button", { name: /^Achievements, / })).toBeNull();
  });

  it("draws where the hours come from as one bar of devices, with Before Moth hatched", async () => {
    setup("1030300");
    await screen.findByRole("heading", { name: "Hollow Knight: Silksong" });
    const bar = screen.getByRole("img", { name: /Before Moth .*PC .*Steam Deck/ });
    expect(bar.children.length).toBe(3);
    expect((bar.children[0] as HTMLElement).style.background).toContain("repeating-linear-gradient");
  });

  it.each([
    ["1030300", "Installed", "Steam"],
    ["588650", "Not installed", null],
  ])("tells %s's install state on the Details tab", async (appid, title, sub) => {
    const user = userEvent.setup();
    setup(appid);
    await user.click(await screen.findByRole("tab", { name: "Details" }));
    const section = screen.getByRole("region", { name: "On this computer" });
    expect(within(section).getByText(title)).toBeInTheDocument();
    if (sub) expect(section).toHaveTextContent(sub);
  });

  it("offers Install for a game that isn't installed, or says where to get it when nothing here can install it", async () => {
    const user = userEvent.setup();
    const install = { label: "Install", note: "Steam asks where to install it." };
    const hint = "Install it from Steam. Moth can't find Steam on this computer.";
    setup("588650", { getHousekeeping: () => Promise.resolve({ ...HOUSE, install, install_hint: null }) });
    await user.click(await screen.findByRole("tab", { name: "Details" }));
    let section = screen.getByRole("region", { name: "On this computer" });
    expect(await within(section).findByRole("button", { name: "Install" })).toBeInTheDocument();
    expect(section).not.toHaveTextContent(hint);
    cleanup();

    setup("588650", { getHousekeeping: () => Promise.resolve({ ...HOUSE, install: null, install_hint: hint }) });
    await user.click(await screen.findByRole("tab", { name: "Details" }));
    section = screen.getByRole("region", { name: "On this computer" });
    expect(await within(section).findByText(hint)).toBeInTheDocument();
    expect(within(section).queryByRole("button", { name: "Install" })).toBeNull();
  });

  it("Details is four divided sections, each copy has its own ownership menu, and the 'Same game as…' button is gone", async () => {
    const user = userEvent.setup();
    const api = setup("1145360");
    await user.click(await screen.findByRole("tab", { name: "Details" }));
    for (const n of ["On this computer", "Copies", "About the game", "In Moth"]) expect(screen.getByRole("region", { name: n })).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: /Same game as/ })).toBeNull();
    const own = screen.getByRole("button", { name: "Digital, GOG copy" });
    await user.click(own);
    const m = await menu("How you own the GOG copy");
    expect(rowsOf(m)).toEqual(["Digital", "Physical", "Game Pass", "PS Plus", "Borrowed"]);
    await user.click(within(m).getByRole("menuitemradio", { name: /Physical/ }));
    expect(api.setCopyOwnership).toHaveBeenCalledWith("1145360", "gog:1207658924", "physical");
    await waitFor(() => expect(screen.getByRole("button", { name: "Physical, GOG copy" })).toBeInTheDocument());
    expect(screen.getByRole("button", { name: "Digital, Steam copy" })).toBeInTheDocument();
  });

  it("with two copies it says Moth counts them as one game, splits one off and adds another", async () => {
    const user = userEvent.setup();
    const api = setup("1145360");
    await user.click(await screen.findByRole("tab", { name: "Details" }));
    expect(screen.getByText(/Moth counts these as one game/)).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Split the GOG copy off" }));
    expect(api.splitCopy).toHaveBeenCalledWith("1145360", "gog:1207658924");
  });

  it("Add another copy searches your games and links the pick", async () => {
    const user = userEvent.setup();
    const api = setup("1030300");
    await user.click(await screen.findByRole("tab", { name: "Details" }));
    await user.click(screen.getByRole("button", { name: "Add another copy of this game" }));
    await user.type(await screen.findByRole("textbox", { name: "Search your games" }, { timeout: 4000 }), "hades");
    await user.click(await screen.findByRole("button", { name: /^Hades, Steam/ }));
    expect(api.addCopy).toHaveBeenCalledWith("1030300", "1145360");
  });

  it("a single copy has no merge line or Split", async () => {
    const user = userEvent.setup();
    setup("1030300");
    await user.click(await screen.findByRole("tab", { name: "Details" }));
    expect(screen.queryByText(/Moth counts these as one game/)).toBeNull();
    expect(screen.queryByRole("button", { name: /Split/ })).toBeNull();
  });

  it("About the game shows only the filled rows and its source, or one line and Look it up", async () => {
    const user = userEvent.setup();
    const base = fixtureApi();
    const emptied = async (appid: string) => {
      const card = await base.getGameCard(appid);
      card.details.sections.about = { source_label: null, rows: [], empty_line: "Epic doesn't share developer, genres or release date for this game.", can_look_up: true };
      return card;
    };
    setup("1030300", { getGameCard: emptied });
    await user.click(await screen.findByRole("tab", { name: "Details" }));
    const about = screen.getByRole("region", { name: "About the game" });
    expect(within(about).getByText("No details yet")).toBeInTheDocument();
    expect(about).toHaveTextContent("Epic doesn't share developer");
    expect(within(about).getByRole("button", { name: "Look it up" })).toBeInTheDocument();
  });

  it("Look it up goes through the one sync gate, says Rust's words and is off while a sync runs", async () => {
    const user = userEvent.setup();
    const base = fixtureApi();
    const emptied = async (appid: string) => {
      const card = await base.getGameCard(appid);
      card.details.sections.about = { source_label: null, rows: [], empty_line: "Nothing yet.", can_look_up: true };
      return card;
    };
    let finish: (s: Awaited<ReturnType<MothApi["syncLibrary"]>>) => void = () => undefined;
    const syncLibrary = vi.fn(() => new Promise<Awaited<ReturnType<MothApi["syncLibrary"]>>>((r) => (finish = r)));
    setup("1030300", { getGameCard: emptied, syncLibrary, getArrivals: () => Promise.resolve({ prompts: [] }), getFillHours: () => Promise.resolve({ prompts: [] }) }, true);
    await user.click(await screen.findByRole("tab", { name: "Details" }));
    const look = within(screen.getByRole("region", { name: "About the game" })).getByRole("button", { name: "Look it up" });
    await user.click(look);
    expect(syncLibrary).toHaveBeenCalledTimes(1);
    await waitFor(() => expect(look).toBeDisabled());
    finish({ toast: "Sync was cancelled.", notes: [], failures: [] } as never);
    expect(await screen.findByText("Sync was cancelled.")).toBeInTheDocument();
    expect(screen.queryByText(/Looked it up/)).toBeNull();
    await waitFor(() => expect(look).toBeEnabled());
  });

  it("Details shows the source on the About header and the filled rows", async () => {
    const user = userEvent.setup();
    const base = fixtureApi();
    setup("1030300", {
      getGameCard: async (appid) => {
        const card = await base.getGameCard(appid);
        card.details.sections.about.source_label = "Details from Steam";
        return card;
      },
    });
    await user.click(await screen.findByRole("tab", { name: "Details" }));
    const about = screen.getByRole("region", { name: "About the game" });
    expect(about).toHaveTextContent("Details from Steam");
    expect(within(about).getByText("Team Cherry")).toBeInTheDocument();
    expect(within(about).queryByRole("button", { name: "Look it up" })).toBeNull();
  });

  it("Add a cloud link in the ··· menu opens the Details tab with the add form", async () => {
    const user = userEvent.setup();
    setup("1205520");
    await screen.findByRole("heading", { name: "Pentiment" });
    await user.click(screen.getByRole("button", { name: "More" }));
    await user.click(await screen.findByRole("menuitem", { name: "Add a cloud link" }));
    expect(await screen.findByRole("tab", { name: "Details", selected: true })).toBeInTheDocument();
    expect(await screen.findByPlaceholderText("https://")).toBeInTheDocument();
  });

  it("Sessions groups by day with device logos, type badges and lengths, and lights the busiest month", async () => {
    const user = userEvent.setup();
    setup("1030300");
    await user.click(await screen.findByRole("tab", { name: "Sessions" }));
    expect(screen.getByText("13 sessions")).toBeInTheDocument();
    expect(document.querySelectorAll(".cd-month")).toHaveLength(12);
    expect(document.querySelectorAll('.cd-month[data-busiest="true"]')).toHaveLength(1);
    expect(screen.getByRole("img", { name: /^Sessions by month\. .+ · / })).toBeInTheDocument();
    const day = screen.getByRole("region", { name: "Sat 12 Sep" });
    expect(within(day).getByText("Recorded")).toBeInTheDocument();
    expect(day.querySelector(".m-brand-tile")).not.toBeNull();
  });

  it("Log missed play on Sessions opens the log dialog for this game", async () => {
    const user = userEvent.setup();
    setup("1030300");
    await user.click(await screen.findByRole("tab", { name: "Sessions" }));
    await user.click(screen.getAllByRole("button", { name: "Log missed play" })[0]!);
    expect(await screen.findByRole("dialog", { name: "Log a session" }, { timeout: 4000 })).toBeInTheDocument();
  });

  it("asks to fill the hours right after a zero-hour game is marked finished", async () => {
    const user = userEvent.setup();
    const prompt = { appid: "1205520", name: "Pentiment", store: "Steam", title: "Finished, with no hours", body: "Pentiment is marked finished but has no hours. HowLongToBeat says 18h (main story).", hltb_main: 18, use_label: "Use 18h", hint: null };
    const getFillHours = vi.fn(() => Promise.resolve({ prompts: [prompt] }));
    const answerFillHoursBatch = vi.fn(fixtureApi().answerFillHoursBatch);
    setup("1205520", { getFillHours, answerFillHoursBatch });
    await user.click(within(await openStatus(user)).getByRole("menuitemradio", { name: /Finished/ }));
    await user.click(await screen.findByRole("button", { name: "Finished before Moth" }));
    const dialog = await screen.findByRole("dialog", { name: "Finished, with no hours" });
    expect(getFillHours).toHaveBeenCalledWith("1205520");
    await user.click(within(dialog).getByRole("button", { name: "Not now" }));
    await waitFor(() => expect(screen.queryByRole("dialog", { name: "Finished, with no hours" })).toBeNull());
    expect(answerFillHoursBatch).not.toHaveBeenCalled();
  });

  it("does not ask to fill the hours when marking the game finished failed", async () => {
    const user = userEvent.setup();
    const getFillHours = vi.fn(() => Promise.resolve({ prompts: [] }));
    const setGameStatus = vi.fn(() => Promise.reject(new Error("The library is busy.")));
    setup("1205520", { getFillHours, setGameStatus });
    await user.click(within(await openStatus(user)).getByRole("menuitemradio", { name: /Finished/ }));
    await user.click(await screen.findByRole("button", { name: "Finished before Moth" }));
    await waitFor(() => expect(setGameStatus).toHaveBeenCalled());
    await screen.findByText("The library is busy.");
    expect(getFillHours).not.toHaveBeenCalled();
  });

  it("opens the same grid with just that game, hours prefilled from HowLongToBeat", async () => {
    const user = userEvent.setup();
    const prompt = { appid: "1205520", name: "Pentiment", store: "Steam", title: "Finished, with no hours", body: "Pentiment is marked finished but has no hours.", hltb_main: 18, use_label: "Use 18h", hint: null };
    const answerFillHoursBatch = vi.fn(() => Promise.resolve({ change: null, refused: [] }));
    setup("1205520", { getFillHours: () => Promise.resolve({ prompts: [prompt] }), answerFillHoursBatch });
    await user.click(within(await openStatus(user)).getByRole("menuitemradio", { name: /Finished/ }));
    await user.click(await screen.findByRole("button", { name: "Finished now" }));
    const dialog = await screen.findByRole("dialog", { name: "Finished, with no hours" });
    expect(within(dialog).getAllByRole("row")).toHaveLength(2);
    expect(within(dialog).getByRole("textbox", { name: "Hours for Pentiment" })).toHaveValue("18");
    await user.click(within(dialog).getByRole("button", { name: "Save 1 game" }));
    expect(answerFillHoursBatch).toHaveBeenCalledWith([{ appid: "1205520", hours: 18 }]);
    await waitFor(() => expect(screen.queryByRole("dialog", { name: "Finished, with no hours" })).toBeNull());
  });

  it("does not ask when the finished game has hours", async () => {
    const user = userEvent.setup();
    const getFillHours = vi.fn(() => Promise.resolve({ prompts: [] }));
    setup("1205520", { getFillHours });
    await user.click(within(await openStatus(user)).getByRole("menuitemradio", { name: /Finished/ }));
    await user.click(await screen.findByRole("button", { name: "Finished now" }));
    await waitFor(() => expect(getFillHours).toHaveBeenCalledWith("1205520"));
    expect(screen.queryByRole("dialog", { name: "Finished, with no hours" })).toBeNull();
  });

  it("pins a slot with the segment", async () => {
    const user = userEvent.setup();
    const api = setup("1030300");
    await user.click(await screen.findByRole("tab", { name: "Plan" }));
    await user.click(await screen.findByRole("button", { name: "2" }));
    expect(api.setGamePin).toHaveBeenCalledWith("1030300", 1);
  });

  it("the Sessions tab says when idleness ends a session", async () => {
    const user = userEvent.setup();
    setup("1030300");
    await user.click(await screen.findByRole("tab", { name: "Sessions" }));
    expect(await screen.findByText("A session ends after 45 min with no input.")).toBeInTheDocument();
  });

  it("'Total looks wrong?' opens the fix box: add time before Moth or as a dated missed session", async () => {
    const user = userEvent.setup();
    const api = setup("1030300");
    const log = vi.spyOn(api, "logSession");
    await user.click(await screen.findByRole("tab", { name: "Sessions" }));
    expect(screen.queryByRole("radiogroup", { name: "Add time as" })).toBeNull();
    await user.click(screen.getByRole("button", { name: "Total looks wrong?" }));
    const mode = screen.getByRole("radiogroup", { name: "Add time as" });
    expect(within(mode).getByLabelText("Before Moth")).toBeChecked();
    expect(screen.getByText(/not to any month or year/)).toBeInTheDocument();
    await user.click(within(mode).getByLabelText("A missed session"));
    expect(screen.getByText(/Counts like a recorded session/)).toBeInTheDocument();
    const form = await screen.findByTestId("missed-session");
    fireEvent.change(within(form).getByLabelText("Day"), { target: { value: "2026-09-01" } });
    const hour = within(form).getByRole("textbox", { name: "hours" });
    fireEvent.keyDown(hour, { key: "9", code: "Numpad9" });
    for (const key of ["0", "0"]) fireEvent.keyDown(within(form).getByRole("textbox", { name: "minutes" }), { key });
    await user.click(within(form).getByRole("radio", { name: "PM" }));
    fireEvent.change(within(form).getByRole("spinbutton", { name: "Minutes" }), { target: { value: "95" } });
    await user.click(within(form).getByRole("button", { name: /^Log/ }));
    expect(log).toHaveBeenCalledWith(expect.objectContaining({ appid: "1030300", day: "2026-09-01", from: "21:00", minutes: 95 }));
  });

  it("saves a missed session once however many times Log is pressed, then clears the form", async () => {
    const user = userEvent.setup();
    let release: () => void = () => undefined;
    const base = fixtureApi();
    const logSession = vi.fn(async (entry: Parameters<MothApi["logSession"]>[0]) => {
      await new Promise<void>((done) => {
        release = done;
      });
      return base.logSession(entry);
    });
    setup("1030300", { logSession });
    await user.click(await screen.findByRole("tab", { name: "Sessions" }));
    await user.click(screen.getByRole("button", { name: "Total looks wrong?" }));
    await user.click(within(screen.getByRole("radiogroup", { name: "Add time as" })).getByLabelText("A missed session"));
    const form = await screen.findByTestId("missed-session");
    fireEvent.change(within(form).getByRole("spinbutton", { name: "Minutes" }), { target: { value: "95" } });
    const save = within(form).getByRole("button", { name: /^Log/ });
    await user.click(save);
    await user.click(save);
    expect(logSession).toHaveBeenCalledTimes(1);
    release();
    await waitFor(() => expect(within(screen.getByTestId("missed-session")).getByRole("spinbutton", { name: "Minutes" })).not.toHaveValue(95));
  });

  it("offers 'A missed session' only for items the log form can name", async () => {
    const base = fixtureApi();
    const view = await base.getLogSessionView();
    setup("1030300", { getLogSessionView: () => Promise.resolve({ ...view, games: view.games.filter((g) => g.appid !== "1030300") }) });
    const user = userEvent.setup();
    await user.click(await screen.findByRole("tab", { name: "Sessions" }));
    await user.click(screen.getByRole("button", { name: "Total looks wrong?" }));
    await user.click(within(screen.getByRole("radiogroup", { name: "Add time as" })).getByLabelText("A missed session"));
    await waitFor(() => expect(screen.queryByRole("radiogroup", { name: "Add time as" })).toBeNull());
    expect(screen.queryByText("A missed session")).toBeNull();
    expect(screen.getByRole("textbox", { name: "Hours played" })).toBeInTheDocument();
  });

  it("steps and sets total hours", async () => {
    const user = userEvent.setup();
    const api = setup("1030300");
    await user.click(await screen.findByRole("tab", { name: "Sessions" }));
    await user.click(screen.getByRole("button", { name: "Total looks wrong?" }));
    await user.click(screen.getByRole("button", { name: "Add half an hour" }));
    expect(api.fixHours).toHaveBeenLastCalledWith("1030300", { kind: "step", hours: 0.5 });
    await user.click(screen.getByRole("button", { name: "Remove half an hour" }));
    expect(api.fixHours).toHaveBeenLastCalledWith("1030300", { kind: "step", hours: -0.5 });
    await user.click(within(screen.getByRole("radiogroup", { name: "Add time as" })).getByLabelText("Before Moth"));
    const input = screen.getByRole("textbox", { name: "Hours played" });
    await user.clear(input);
    await user.type(input, "30{Enter}");
    expect(api.fixHours).toHaveBeenLastCalledWith("1030300", { kind: "total", hours: 30 });
  });

  it("reads a comma decimal as hours and tells the user when the text is not a number", async () => {
    const user = userEvent.setup();
    const api = setup("1030300");
    await user.click(await screen.findByRole("tab", { name: "Sessions" }));
    await user.click(screen.getByRole("button", { name: "Total looks wrong?" }));
    await user.click(within(screen.getByRole("radiogroup", { name: "Add time as" })).getByLabelText("Before Moth"));
    const input = screen.getByRole("textbox", { name: "Hours played" });
    await user.clear(input);
    await user.type(input, "7,5{Enter}");
    expect(api.fixHours).toHaveBeenLastCalledWith("1030300", { kind: "total", hours: 7.5 });
    vi.mocked(api.fixHours).mockClear();
    await user.clear(input);
    await user.type(input, "lots{Enter}");
    expect(api.fixHours).not.toHaveBeenCalled();
    expect(screen.getByRole("alert")).toHaveTextContent(/isn't a number of hours/);
  });

  it("closes on Escape", async () => {
    const user = userEvent.setup();
    setup("1030300");
    await screen.findByRole("heading", { name: "Hollow Knight: Silksong" });
    await user.keyboard("{Escape}");
    expect(screen.queryByRole("dialog")).toBeNull();
  });
});

describe("Goal editor", () => {
  it("closes on one Done click while the typed date still has focus, and saves the date", async () => {
    const base = fixtureApi();
    const setGameDue = vi.fn(base.setGameDue.bind(base));
    setup("1030300", { setGameDue });
    await screen.findByRole("heading", { name: "Hollow Knight: Silksong" });
    fireEvent.click(screen.getByRole("tab", { name: "Plan" }));
    fireEvent.click(screen.getByRole("button", { name: "Set a goal" }));
    const input = await screen.findByLabelText("Finish by");
    input.focus();
    fireEvent.change(input, { target: { value: "2026-10-24" } });
    const done = screen.getByRole("button", { name: "Done" });
    expect(fireEvent.mouseDown(done)).toBe(false);
    expect(document.activeElement).toBe(input);
    expect(setGameDue).not.toHaveBeenCalled();
    fireEvent.click(done);
    expect(setGameDue).toHaveBeenCalledWith("1030300", "2026-10-24");
    await waitFor(() => expect(screen.queryByText("How far")).toBeNull());
  });
  it("keeps the same Done button while the date saves", async () => {
    setup("1030300");
    await screen.findByRole("heading", { name: "Hollow Knight: Silksong" });
    fireEvent.click(screen.getByRole("tab", { name: "Plan" }));
    fireEvent.click(screen.getByRole("button", { name: "Set a goal" }));
    const input = await screen.findByLabelText("Finish by");
    fireEvent.change(input, { target: { value: "2026-10-24" } });
    fireEvent.blur(input);
    const done = await screen.findByRole("button", { name: "Done" });
    await screen.findByText("a week needed", { exact: false });
    expect(done.isConnected).toBe(true);
  });
});
