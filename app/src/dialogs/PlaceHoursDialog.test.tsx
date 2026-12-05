import { act, fireEvent, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { useEffect } from "react";
import { describe, expect, it, vi } from "vitest";
import { ApiContext, type MothApi } from "../api";
import { fixtureApi } from "../api/fixture";
import { ToastProvider } from "../components/Toast";
import { useShell } from "../shell/context";
import { ShellProvider } from "../shell/ShellProvider";
import { usePlacementInbox } from "../shell/usePlacementInbox";
import { useInboxList } from "../shell/inboxText";
import { Dialogs } from "./Dialogs";

const GROUP = "acct|2026-09-14|2026-09-24";

function Opener({ group }: { group: string }) {
  const { openDialog } = useShell();
  useEffect(() => openDialog({ kind: "place", group }), [openDialog, group]);
  return null;
}

function Bump() {
  const { bumpRevision } = useShell();
  return (
    <button type="button" onClick={bumpRevision}>
      Bump
    </button>
  );
}

function setup(extra: Partial<MothApi> = {}, group = GROUP) {
  const base = fixtureApi();
  const api: MothApi = {
    ...base,
    checkPlacement: vi.fn(base.checkPlacement.bind(base)),
    placeStoreHours: vi.fn(base.placeStoreHours.bind(base)),
    markNotPlay: vi.fn(base.markNotPlay.bind(base)),
    placeAllSuggested: vi.fn(base.placeAllSuggested.bind(base)),
    ...extra,
  };
  render(
    <ApiContext.Provider value={api}>
      <ToastProvider>
        <ShellProvider initialScreen="tonight">
          <Opener group={group} />
          <Bump />
          <Dialogs />
        </ShellProvider>
      </ToastProvider>
    </ApiContext.Provider>,
  );
  return api;
}

describe("PlaceHoursDialog loading", () => {
  it("toasts and closes when the first load fails", async () => {
    setup({ getPendingPlacements: () => Promise.reject(new Error("load failed")) });
    expect(await screen.findByText(/load failed/)).toBeInTheDocument();
    expect(screen.queryByRole("dialog", { name: "Place the missing hours" })).toBeNull();
  });

  it("a later failed reload keeps the dialog open with the edited rows", async () => {
    const user = userEvent.setup();
    const base = fixtureApi();
    let fail = false;
    setup({ getPendingPlacements: () => (fail ? Promise.reject(new Error("reload failed")) : base.getPendingPlacements()) });
    await screen.findByRole("dialog", { name: "Place the missing hours" });
    await user.click(await screen.findByRole("button", { name: "More time on Mon 14 Sep" }));
    expect(await screen.findByText(/don't add up/)).toBeInTheDocument();
    fail = true;
    await user.click(screen.getByRole("button", { name: "Bump" }));
    expect(await screen.findByText(/reload failed/)).toBeInTheDocument();
    expect(screen.getByRole("dialog", { name: "Place the missing hours" })).toBeInTheDocument();
    expect(screen.getByText(/don't add up/)).toBeInTheDocument();
  });
});

describe("PlaceHoursDialog", () => {
  it("shows Rust's question and sends the suggested days when placed", async () => {
    const user = userEvent.setup();
    const api = setup();
    await screen.findByRole("dialog", { name: "Place the missing hours" });
    expect(screen.getByText("Steam says 6h of Hollow Knight: Silksong between 14 and 24 Sep that Moth didn't see.")).toBeInTheDocument();
    await user.click(await screen.findByRole("button", { name: "Place the hours" }));
    const [id, days] = vi.mocked(api.placeStoreHours).mock.calls[0] ?? [];
    expect(id).toBe("acct|1030300|2026-09-14|2026-09-24");
    expect(days?.reduce((sum, d) => sum + d.minutes, 0)).toBe(360);
  });

  it("places the hours once even if Place is pressed twice while it is saving", async () => {
    const user = userEvent.setup();
    const base = fixtureApi();
    const placeStoreHours = vi.fn(() => new Promise<never>(() => undefined));
    setup({ placeStoreHours, checkPlacement: base.checkPlacement.bind(base) });
    const place = await screen.findByRole("button", { name: "Place the hours" });
    await waitFor(() => expect(place).toBeEnabled());
    await user.click(place);
    await user.click(place);
    expect(placeStoreHours).toHaveBeenCalledTimes(1);
    expect(place).toBeDisabled();
  });

  it("blocks saving when Rust says the days don't add up, and shows why", async () => {
    const user = userEvent.setup();
    setup();
    await screen.findByRole("dialog", { name: "Place the missing hours" });
    await user.click(await screen.findByRole("button", { name: "More time on Mon 14 Sep" }));
    expect(await screen.findByText(/don't add up/)).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Place the hours" })).toBeDisabled();
    await user.click(screen.getByRole("button", { name: "Reset to suggested" }));
    await waitFor(() => expect(screen.getByRole("button", { name: "Place the hours" })).toBeEnabled());
  });

  it("Not play counts nothing", async () => {
    const user = userEvent.setup();
    const api = setup();
    await user.click(await screen.findByRole("button", { name: "Not played" }));
    expect(api.markNotPlay).toHaveBeenCalledWith("acct|1030300|2026-09-14|2026-09-24");
  });

  it("moves on to the next game of the same sync, then closes", async () => {
    const user = userEvent.setup();
    setup();
    await user.click(await screen.findByRole("button", { name: "Not played" }));
    await screen.findByText(/hours of Outer Wilds|of Outer Wilds/);
    await user.click(await screen.findByRole("button", { name: "Not played" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  });

  it("offers the suggested days for every game of the sync", async () => {
    const user = userEvent.setup();
    const api = setup();
    await user.click(await screen.findByRole("button", { name: "Use suggested days for all games" }));
    expect(api.placeAllSuggested).toHaveBeenCalledWith(GROUP);
  });

  it("stays open with the form when placing all suggested days fails", async () => {
    const user = userEvent.setup();
    const api = setup({ placeAllSuggested: vi.fn(() => Promise.reject(new Error("Could not place."))) });
    await user.click(await screen.findByRole("button", { name: "Use suggested days for all games" }));
    await waitFor(() => expect(api.placeAllSuggested).toHaveBeenCalled());
    expect(await screen.findByText("Could not place.")).toBeInTheDocument();
    expect(screen.getByRole("dialog", { name: "Place the missing hours" })).toBeInTheDocument();
  });

  it("does not close mid-save when the suggested-days button is triggered again", async () => {
    const user = userEvent.setup();
    const api = setup({ placeAllSuggested: vi.fn(() => new Promise<never>(() => undefined)) });
    const all = await screen.findByRole("button", { name: "Use suggested days for all games" });
    await user.click(all);
    fireEvent.click(all);
    await act(async () => undefined);
    expect(api.placeAllSuggested).toHaveBeenCalledTimes(1);
    expect(screen.getByRole("dialog", { name: "Place the missing hours" })).toBeInTheDocument();
  });

  it("still says why placing failed when the question is gone and the dialog closes", async () => {
    const user = userEvent.setup();
    let gone = false;
    const base = fixtureApi();
    setup({
      placeStoreHours: vi.fn(() => {
        gone = true;
        return Promise.reject(new Error("That question was already answered."));
      }),
      getPendingPlacements: () => (gone ? Promise.resolve({ groups: [], pending: 0, notes: [] }) : base.getPendingPlacements()),
    });
    await user.click(await screen.findByRole("button", { name: "Place the hours" }));
    expect(await screen.findByText("That question was already answered.")).toBeInTheDocument();
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    expect(screen.getByText("That question was already answered.")).toBeInTheDocument();
  });

  it("shows a failure inside the dialog and does not toast it again after Cancel", async () => {
    const user = userEvent.setup();
    setup({ placeStoreHours: vi.fn(() => Promise.reject(new Error("Database busy."))) });
    await user.click(await screen.findByRole("button", { name: "Place the hours" }));
    expect(await screen.findByRole("alert")).toHaveTextContent("Database busy.");
    expect(screen.getAllByText("Database busy.")).toHaveLength(1);
    await user.click(screen.getByRole("button", { name: "Cancel" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    expect(screen.queryByText("Database busy.")).toBeNull();
  });

  it("closes itself when its sync has nothing left to place", async () => {
    setup({ getPendingPlacements: () => Promise.resolve({ groups: [], pending: 0, notes: [] }) });
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  });
});

function InboxProbe() {
  usePlacementInbox();
  const items = useInboxList();
  return (
    <ul>
      {items.map((i) => (
        <li key={i.id}>{`${i.kind}: ${i.title}`}</li>
      ))}
    </ul>
  );
}

describe("the Needs-you item", () => {
  it("is one item per sync, worded by Rust", async () => {
    render(
      <ApiContext.Provider value={fixtureApi()}>
        <ToastProvider>
          <ShellProvider initialScreen="tonight">
            <InboxProbe />
          </ShellProvider>
        </ToastProvider>
      </ApiContext.Provider>,
    );
    expect(await screen.findByText("Missed play: Steam says 7h 30m across 2 games between 14 and 24 Sep that Moth didn't see.")).toBeInTheDocument();
    expect(screen.getAllByRole("listitem")).toHaveLength(2);
  });
});
