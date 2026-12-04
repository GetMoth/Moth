import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import type { MainTimeEntry } from "../bindings/MainTimeEntry";
import type { TonightView } from "../bindings/TonightView";
import noLength from "../api/fixtures/tonight/no-length.json";
import { MainTime } from "../screens/card/OverviewTab";
import { OverlayContext, type Overlays } from "../shell/overlayContext";
import { renderApp } from "../testApp";

const view = noLength as unknown as TonightView;
const missing = view.plan.no_length_games;

async function queueStrip() {
  const strips = await screen.findAllByTestId("no-length");
  return strips[0]!;
}

describe("Plan's line for queued games with no length", () => {
  it("says how many games are off the timeline and offers Type lengths and the IGDB key", async () => {
    renderApp("tonight", { getTonightView: () => Promise.resolve(structuredClone(view)) });
    const strip = await queueStrip();
    expect(strip).toHaveTextContent("2 games have no length yet, so they aren't on the timeline.");
    expect(within(strip).getByRole("button", { name: "Type lengths" })).toBeInTheDocument();
    expect(within(strip).getByRole("button", { name: "Add an IGDB key" })).toBeInTheDocument();
  });

  it("Type lengths lists the queued games with no length and saves each typed main story time like the card", async () => {
    const user = userEvent.setup();
    const setMainTime = vi.fn(() => Promise.resolve({ toast: "Saved", undo: null } as never));
    renderApp("tonight", { getTonightView: () => Promise.resolve(structuredClone(view)), setMainTime });
    await user.click(within(await queueStrip()).getByRole("button", { name: "Type lengths" }));
    const dialog = await screen.findByRole("dialog", { name: "Type game lengths" });
    const rows = within(dialog).getAllByRole("listitem");
    expect(rows).toHaveLength(missing.length);
    expect(rows[0]).toHaveTextContent(missing[0]!.name);
    expect(rows[0]).toHaveTextContent(missing[0]!.sub);
    expect(missing[0]!.sub).toMatch(/^No length yet · /);
    const save = within(dialog).getByRole("button", { name: "Save 0 lengths" });
    expect(save).toBeDisabled();
    await user.type(within(dialog).getByLabelText(`${missing[1]!.name}, main story hours`), "28");
    expect(within(dialog).getByRole("button", { name: "Save 1 length" })).toBeEnabled();
    await user.type(within(dialog).getByLabelText(`${missing[0]!.name}, main story hours`), "abc");
    expect(within(dialog).getByRole("alert")).toHaveTextContent("That isn't a number of hours.");
    expect(within(dialog).getByRole("button", { name: "Save 1 length" })).toBeDisabled();
    await user.clear(within(dialog).getByLabelText(`${missing[0]!.name}, main story hours`));
    await user.type(within(dialog).getByLabelText(`${missing[0]!.name}, main story hours`), "12,5");
    await user.click(within(dialog).getByRole("button", { name: "Save 2 lengths" }));
    await waitFor(() => expect(setMainTime).toHaveBeenCalledTimes(2));
    expect(setMainTime).toHaveBeenCalledWith(missing[0]!.appid, 12.5);
    expect(setMainTime).toHaveBeenCalledWith(missing[1]!.appid, 28);
    await waitFor(() => expect(screen.queryByRole("dialog", { name: "Type game lengths" })).toBeNull());
  });

  it("Add an IGDB key shows the Twitch steps and saves the two fields through the same command as Settings", async () => {
    const user = userEvent.setup();
    const setIgdbKey = vi.fn(() => Promise.resolve(true));
    const openLink = vi.fn(() => Promise.resolve());
    renderApp("tonight", { getTonightView: () => Promise.resolve(structuredClone(view)), setIgdbKey, openLink, getIgdbKeySaved: () => Promise.resolve(false) });
    await user.click(within(await queueStrip()).getByRole("button", { name: "Add an IGDB key" }));
    const dialog = await screen.findByRole("dialog", { name: "Add an IGDB key" });
    expect(dialog).toHaveTextContent("Moth uses IGDB when HowLongToBeat refuses.");
    expect(dialog).toHaveTextContent("Twitch asks for two-factor sign-in.");
    expect(within(dialog).getByTestId("igdb-steps").querySelectorAll(":scope > li")).toHaveLength(5);
    expect(dialog).toHaveTextContent("Only the names of games with no length go to igdb.com. Without a key, nothing is sent.");
    await user.click(within(dialog).getByRole("button", { name: "Open dev.twitch.tv" }));
    expect(openLink).toHaveBeenCalledWith("https://dev.twitch.tv/console/apps");
    const save = within(dialog).getByRole("button", { name: "Save key" });
    expect(save).toBeDisabled();
    await user.type(within(dialog).getByLabelText("Client ID"), " abc123 ");
    expect(save).toBeDisabled();
    await user.type(within(dialog).getByLabelText("Client Secret"), "s3cret");
    await user.click(save);
    expect(setIgdbKey).toHaveBeenCalledWith("abc123", "s3cret");
    await waitFor(() => expect(screen.queryByRole("dialog", { name: "Add an IGDB key" })).toBeNull());
    expect(document.body.textContent).not.toContain("s3cret");
  });

  it("Cancel closes the IGDB dialog without saving", async () => {
    const user = userEvent.setup();
    const setIgdbKey = vi.fn(() => Promise.resolve(true));
    renderApp("tonight", { getTonightView: () => Promise.resolve(structuredClone(view)), setIgdbKey });
    await user.click(within(await queueStrip()).getByRole("button", { name: "Add an IGDB key" }));
    const dialog = await screen.findByRole("dialog", { name: "Add an IGDB key" });
    await user.click(within(dialog).getByRole("button", { name: "Cancel" }));
    await waitFor(() => expect(screen.queryByRole("dialog", { name: "Add an IGDB key" })).toBeNull());
    expect(setIgdbKey).not.toHaveBeenCalled();
  });
});

const overlays = (openIgdbKey = vi.fn()): Overlays => ({
  openSupport: vi.fn(),
  openPublicPage: vi.fn(),
  openRewinds: vi.fn(),
  ensureNotifications: () => Promise.resolve(),
  takeDeclinedNote: () => null,
  replaySetup: () => Promise.resolve(),
  openIgdbKey,
  openTypeLengths: vi.fn(),
});

describe("the card's main story box", () => {
  const empty: MainTimeEntry = { label: "Main story", hours: null, hint: "HowLongToBeat refused the request. Moth tries again by itself." };

  it("with no length is its own box: why, the hours with h and Save, and the IGDB key for every game", async () => {
    const user = userEvent.setup();
    const onSave = vi.fn();
    const openIgdbKey = vi.fn();
    render(
      <OverlayContext.Provider value={overlays(openIgdbKey)}>
        <MainTime entry={empty} onSave={onSave} />
      </OverlayContext.Provider>,
    );
    const box = screen.getByTestId("main-time");
    expect(box).toHaveAttribute("data-empty", "true");
    expect(within(box).getByText("No length yet")).toBeInTheDocument();
    expect(within(box).getByText(empty.hint!)).toBeInTheDocument();
    expect(within(box).getByText("h")).toBeInTheDocument();
    expect(within(box).getByTestId("main-time-igdb")).toHaveTextContent("Or add an IGDB key to fill in lengths for every game.");
    await user.click(within(box).getByRole("button", { name: "add an IGDB key" }));
    expect(openIgdbKey).toHaveBeenCalledTimes(1);
    await user.type(within(box).getByLabelText("Main story"), "14");
    await user.click(within(box).getByRole("button", { name: "Save" }));
    expect(onSave).toHaveBeenCalledWith(14);
  });

  it("with a typed length keeps today's one-line layout", () => {
    render(
      <OverlayContext.Provider value={overlays()}>
        <MainTime entry={{ label: "Main story", hours: 12, hint: null }} onSave={vi.fn()} />
      </OverlayContext.Provider>,
    );
    const box = screen.getByTestId("main-time");
    expect(box).not.toHaveAttribute("data-empty");
    expect(screen.queryByText("No length yet")).toBeNull();
    expect(screen.queryByRole("button", { name: "add an IGDB key" })).toBeNull();
    expect(screen.getByLabelText("Main story")).toHaveValue("12");
  });
});
