import { act, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { wantSection } from "../screens/settings/target";
import { FOCUSABLE } from "./spatialNav";
import { renderApp } from "../testApp";

const wide = window.innerWidth;
const setWidth = (w: number) => Object.defineProperty(window, "innerWidth", { configurable: true, value: w });

describe("phone companion layout", () => {
  beforeEach(() => setWidth(390));
  afterEach(() => setWidth(wide));

  it("Tonight keeps the plan and the week, and leaves the radar and nights panels to the computer", async () => {
    renderApp("tonight");
    expect(await screen.findByRole("region", { name: "Up next" })).toBeInTheDocument();
    expect(screen.queryByRole("region", { name: /radar/i })).toBeNull();
    expect(document.querySelector(".tn[data-phone-plan]")).not.toBeNull();
  });

  it("the compact recording card keeps Not this game and Remove session behind More", async () => {
    const user = userEvent.setup();
    renderApp("tonight");
    const now = await screen.findByRole("region", { name: "Now" });
    expect(now).toHaveAttribute("data-compact", "true");
    expect(within(now).queryByRole("button", { name: "Remove session" })).toBeNull();
    const more = within(now).getByRole("button", { name: "More" });
    expect(more).toHaveAttribute("aria-haspopup", "menu");
    await user.click(more);
    expect(await screen.findByRole("menuitem", { name: "Not this game?" })).toBeInTheDocument();
    await user.keyboard("{Escape}");
    await waitFor(() => expect(screen.queryByRole("menuitem", { name: "Remove session" })).toBeNull());
  });

  it("Remove session in the More menu discards the live session", async () => {
    const user = userEvent.setup();
    const liveDiscard = vi.fn(() => Promise.resolve({ undo: null } as never));
    renderApp("tonight", { liveDiscard } as never);
    const now = await screen.findByRole("region", { name: "Now" });
    await user.click(within(now).getByRole("button", { name: "More" }));
    await user.click(await screen.findByRole("menuitem", { name: "Remove session" }));
    await waitFor(() => expect(liveDiscard).toHaveBeenCalledTimes(1));
  });

  it("Back from a group opened by a deep link returns to the list", async () => {
    const user = userEvent.setup();
    wantSection("share");
    renderApp("settings");
    await screen.findByRole("heading", { name: "Shared in your Rewind" });
    await user.click(screen.getByRole("button", { name: "You" }));
    expect(await screen.findByRole("navigation", { name: "Settings" })).toBeInTheDocument();
  });

  it("You opens a settings group straight from its list", async () => {
    const user = userEvent.setup();
    renderApp("you");
    const settings = await screen.findByRole("navigation", { name: "Settings" });
    await user.click(within(settings).getByRole("button", { name: /^Display/ }));
    expect(await screen.findByRole("heading", { name: "Display" })).toBeInTheDocument();
  });

  it("the pad can reach the folds in Help", () => {
    expect(FOCUSABLE.split(",")).toContain("summary");
  });

  it("Settings on the phone lives on You: a group opens with a way back, and computer-only rows are hidden", async () => {
    const user = userEvent.setup();
    renderApp("settings");
    const list = await screen.findByRole("navigation", { name: "Settings" });
    expect(screen.getByText(/More settings on your computer/)).toBeInTheDocument();
    await user.click(within(list).getByRole("button", { name: /^Tracking/ }));
    await screen.findByRole("heading", { name: "Tracking" });
    expect(screen.queryByText("Start Moth when you log in")).toBeNull();
    expect(screen.queryByText("Detect games automatically")).toBeNull();
    await user.click(screen.getByRole("button", { name: "You" }));
    await waitFor(() => expect(screen.getByRole("navigation", { name: "Settings" })).toBeInTheDocument());
  });

  it("desktop Settings still shows every row", async () => {
    setWidth(1280);
    renderApp("settings");
    const nav = await screen.findByRole("navigation", { name: "Settings groups" });
    await userEvent.setup().click(within(nav).getByRole("button", { name: /^Tracking/ }));
    expect(await screen.findByText("Start Moth when you log in")).toBeInTheDocument();
  });

  it("a narrow window on a computer keeps Tonight's desktop panels", async () => {
    renderApp("tonight", { getPlatformHints: () => Promise.resolve({ deck: false, game_mode: false, on_battery: null, phone: false }) } as never);
    await screen.findByRole("region", { name: "Up next" });
    await waitFor(() => expect(document.querySelector(".tn[data-phone-plan]")).toBeNull());
  });

  it("every phone screen keeps exactly one reachable page heading", async () => {
    for (const s of ["tonight", "library", "year", "you"] as const) {
      const { unmount } = renderApp(s);
      await waitFor(() => expect(screen.getAllByRole("heading", { level: 1 })).toHaveLength(1));
      unmount();
    }
  });

  it("a Year chart on the phone is a plain section: no expand toggle, no hidden open state", async () => {
    const user = userEvent.setup();
    renderApp("year");
    await user.click(await screen.findByRole("button", { name: "Time" }));
    const section = await screen.findByRole("region", { name: "Hours by month" });
    expect(within(section).queryByRole("button", { name: "Hours by month" })).toBeNull();
    expect(section).not.toHaveAttribute("data-panel");
  });

  it("the period switch comes before the year card", async () => {
    renderApp("year");
    const period = await screen.findByRole("radiogroup", { name: "Period" });
    const card = document.querySelector(".fx-year")!;
    expect(period.compareDocumentPosition(card) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
  });
});

describe("first run and Year outside the phone shell", () => {
  beforeEach(() => setWidth(390));
  afterEach(() => setWidth(wide));

  it("first run on a phone opens with pairing", async () => {
    const { api } = renderApp("tonight", {}, { first_run_due: true, onboarding_done: false } as never);
    const copy = await api.getFirstRunCopy();
    const dialog = await screen.findByRole("dialog", { name: "Set up Moth" });
    expect(await within(dialog).findByRole("heading", { level: 1 })).toHaveTextContent(copy.hello.pair_title);
  });

  it("first run follows a rotation from portrait to a wide window", async () => {
    const { api } = renderApp("tonight", { getPlatformHints: () => Promise.resolve({ deck: false, game_mode: false, on_battery: null, phone: true }) } as never, { first_run_due: true, onboarding_done: false } as never);
    const copy = await api.getFirstRunCopy();
    const dialog = await screen.findByRole("dialog", { name: "Set up Moth" });
    expect(await within(dialog).findByRole("heading", { level: 1 })).toHaveTextContent(copy.hello.pair_title);
    act(() => {
      setWidth(1280);
      window.dispatchEvent(new Event("resize"));
    });
    await waitFor(() => expect(within(dialog).getByRole("heading", { level: 1 })).toHaveTextContent(copy.hello.headline_top));
  });

  it("first run in a narrow window on a computer is the desktop version", async () => {
    const { api } = renderApp("tonight", { getPlatformHints: () => Promise.resolve({ deck: false, game_mode: false, on_battery: null, phone: false }) } as never, { first_run_due: true, onboarding_done: false } as never);
    const copy = await api.getFirstRunCopy();
    const dialog = await screen.findByRole("dialog", { name: "Set up Moth" });
    await waitFor(() => expect(within(dialog).getByRole("heading", { level: 1 })).toHaveTextContent(copy.hello.headline_top));
  });

  it("a narrow window on a computer still has the Year period switch", async () => {
    renderApp("year", { getPlatformHints: () => Promise.resolve({ deck: false, game_mode: false, on_battery: null, phone: false }) } as never);
    await waitFor(() => expect(screen.getAllByRole("radiogroup", { name: "Period" })).toHaveLength(1));
  });
});

describe("games found on this phone", () => {
  beforeEach(() => setWidth(390));
  afterEach(() => setWidth(wide));

  it("Library lists them, the sheet keeps a matched game as the same game unless Separate is picked, and adds the ticked ones", async () => {
    const user = userEvent.setup();
    const { api } = renderApp("library");
    const add = vi.spyOn(api, "addPhoneGames");
    await user.click(await screen.findByRole("button", { name: /^Found on this phone/ }));
    const sheet = await screen.findByRole("dialog", { name: "Games on this phone" });
    expect(within(sheet).getByRole("radio", { name: "Same game" })).toHaveAttribute("aria-checked", "true");
    await user.click(within(sheet).getByRole("button", { name: "Add 2 games" }));
    await waitFor(() => expect(add).toHaveBeenCalledWith([
      { package: "com.example.hollow", label: "Hollow Knight", choice: { kind: "same_game", appid: "local:hollow" } },
      { package: "com.example.new", label: "Brand New", choice: { kind: "new_game" } },
    ]));
  });

  it("Not games dismisses the unticked games, never the apps it didn't suggest, and offers Undo", async () => {
    const user = userEvent.setup();
    const { api } = renderApp("library");
    const dismiss = vi.spyOn(api, "dismissPhoneApps");
    await user.click(await screen.findByRole("button", { name: /^Found on this phone/ }));
    const sheet = await screen.findByRole("dialog", { name: "Games on this phone" });
    expect(within(sheet).queryByText("Maps")).toBeNull();
    await user.click(within(sheet).getByRole("checkbox", { name: "Add Brand New" }));
    await user.click(within(sheet).getByRole("button", { name: "Not games" }));
    await waitFor(() => expect(dismiss).toHaveBeenCalledWith(["com.example.new"]));
    expect(await screen.findByRole("button", { name: "Undo" })).toBeInTheDocument();
  });

  it("Year shows Where you played under Time and not on Stores", async () => {
    const user = userEvent.setup();
    renderApp("year");
    await user.click(await screen.findByRole("button", { name: "Time" }));
    expect(await screen.findByRole("region", { name: "Where you played" })).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Stores" }));
    await waitFor(() => expect(screen.queryByRole("region", { name: "Where you played" })).toBeNull());
  });
});
