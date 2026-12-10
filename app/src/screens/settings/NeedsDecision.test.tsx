import { act, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import { ApiContext } from "../../api";
import { fixtureApi } from "../../api/fixture";
import { DisplayProvider } from "../../shell/DisplayProvider";
import { ShellProvider } from "../../shell/ShellProvider";
import { ShellProbe } from "../tonight/ShellProbe";
import { dispatchPad, escape } from "../../pad/padActions";
import { SideSheet } from "../../components/SideSheet";
import type { ShellApi } from "../../shell/context";
import { NeedsDecision } from "./NeedsDecision";

function setup() {
  render(
    <ApiContext.Provider value={fixtureApi()}>
      <NeedsDecision />
    </ApiContext.Provider>,
  );
  return userEvent.setup();
}

describe("NeedsDecision", () => {
  it("lists one row per moment with the count, the suggestion and what a merge keeps", async () => {
    setup();
    expect(await screen.findByText("Two devices recorded the same moment. Choose what to keep.")).toBeInTheDocument();
    const rows = screen.getAllByTestId("decision-row");
    expect(rows).toHaveLength(4);
    expect(within(rows[0]!).getByText("Session · Hades · 14 Oct, 21:02")).toBeInTheDocument();
    expect(within(rows[0]!).getByText("Suggested: merge")).toBeInTheDocument();
    expect(within(rows[0]!).getByText("Merging keeps the 1h 20m from Mira's PC.")).toBeInTheDocument();
    expect(screen.getByText("4")).toBeInTheDocument();
  });

  it("clears a row after Keep both and says both devices get the choice", async () => {
    const user = setup();
    await screen.findAllByTestId("decision-row");
    await user.click(screen.getAllByRole("button", { name: "Keep both" })[0]!);
    await waitFor(() => expect(screen.getAllByTestId("decision-row")).toHaveLength(3));
    expect(screen.getByRole("status")).toHaveTextContent("Done. Both devices will get this.");
  });

  it("offers Remove one only for different games and lists device, game and length", async () => {
    const user = setup();
    await screen.findAllByTestId("decision-row");
    expect(screen.getAllByRole("button", { name: "Remove one" })).toHaveLength(1);
    await user.click(screen.getByRole("button", { name: "Remove one" }));
    const list = screen.getByRole("button", { name: /Celeste/ }).parentElement!;
    expect(within(list).getByText("Balatro · 45m")).toBeInTheDocument();
    await user.click(within(list).getByRole("button", { name: /Celeste/ }));
    expect(screen.getAllByTestId("decision-row")).toHaveLength(4);
    await user.click(within(screen.getByRole("alertdialog")).getByRole("button", { name: "Remove" }));
    await waitFor(() => expect(screen.getAllByTestId("decision-row")).toHaveLength(3));
  });

  it("Escape closes the remove list and puts focus back on its button", async () => {
    const user = setup();
    await screen.findAllByTestId("decision-row");
    const open = screen.getByRole("button", { name: "Remove one" });
    await user.click(open);
    await user.keyboard("{Escape}");
    expect(open).toHaveAttribute("aria-expanded", "false");
    expect(open).toHaveFocus();
  });

  it("inside a side sheet, Escape and pad B close only the remove list", async () => {
    const onClose = vi.fn();
    render(
      <ApiContext.Provider value={fixtureApi()}>
        <SideSheet label="Game" onClose={onClose}>
          <NeedsDecision />
        </SideSheet>
      </ApiContext.Provider>,
    );
    const user = userEvent.setup();
    await screen.findAllByTestId("decision-row");
    const open = screen.getByRole("button", { name: "Remove one" });
    await user.click(open);
    await user.keyboard("{Escape}");
    expect(open).toHaveAttribute("aria-expanded", "false");
    expect(open).toHaveFocus();
    expect(onClose).not.toHaveBeenCalled();
    await user.click(open);
    act(() => escape({ doc: document, ctx: () => ({}) as never }));
    expect(open).toHaveAttribute("aria-expanded", "false");
    expect(onClose).not.toHaveBeenCalled();
    await user.keyboard("{Escape}");
    expect(onClose).toHaveBeenCalled();
  });

  it("on a TV both confirms start on Cancel", async () => {
    document.documentElement.dataset.tv = "1";
    try {
      const api = fixtureApi();
      render(
        <ApiContext.Provider value={{ ...api, getSessionTwins: () => api.getSessionTwins().then((v) => ({ ...v, merge_all: "Merge identical" })) }}>
          <NeedsDecision />
        </ApiContext.Provider>,
      );
      const user = userEvent.setup();
      await screen.findAllByTestId("decision-row");
      await user.click(screen.getByRole("button", { name: "Merge identical" }));
      expect(within(screen.getByRole("alertdialog")).getByRole("button", { name: "Cancel" })).toHaveFocus();
      await user.keyboard("{Escape}");
      await user.click(screen.getByRole("button", { name: "Remove one" }));
      await user.click(screen.getByRole("button", { name: /Celeste/ }));
      expect(within(screen.getByRole("alertdialog")).getByRole("button", { name: "Cancel" })).toHaveFocus();
    } finally {
      delete document.documentElement.dataset.tv;
    }
  });

  it("merging all asks first, and Cancel merges nothing", async () => {
    const api = fixtureApi();
    const merge = vi.fn(api.mergeIdenticalTwins);
    const label = "Merge identical";
    render(
      <ApiContext.Provider value={{ ...api, getSessionTwins: () => api.getSessionTwins().then((v) => ({ ...v, merge_all: label })), mergeIdenticalTwins: merge }}>
        <NeedsDecision />
      </ApiContext.Provider>,
    );
    const user = userEvent.setup();
    await screen.findAllByTestId("decision-row");
    await user.click(screen.getByRole("button", { name: label }));
    await user.click(within(screen.getByRole("alertdialog")).getByRole("button", { name: "Cancel" }));
    expect(merge).not.toHaveBeenCalled();
    await user.click(screen.getByRole("button", { name: label }));
    await user.click(within(screen.getByRole("alertdialog")).getByRole("button", { name: label }));
    expect(merge).toHaveBeenCalledTimes(1);
  });

  it("names every device in one row for three or more and words the buttons for all", async () => {
    setup();
    await screen.findAllByTestId("decision-row");
    expect(screen.getByRole("button", { name: "Merge all into one" })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Keep all" })).toBeInTheDocument();
  });

  it("a second press on the same row while it is resolving resolves it once", async () => {
    const api = fixtureApi();
    let finish: () => void = () => {};
    const resolve = vi.fn(() => new Promise<void>((res) => (finish = res)));
    render(
      <ApiContext.Provider value={{ ...api, resolveSessionTwins: resolve as never }}>
        <NeedsDecision />
      </ApiContext.Provider>,
    );
    const user = userEvent.setup();
    await screen.findAllByTestId("decision-row");
    const keep = screen.getAllByRole("button", { name: "Keep both" })[0]!;
    await user.click(keep);
    await user.click(keep);
    expect(resolve).toHaveBeenCalledTimes(1);
    finish();
  });

  it("a refused resolve shows the reason and lets the row be tried again", async () => {
    const api = fixtureApi();
    const resolve = vi.fn(() => Promise.reject(new Error("Not now.")));
    render(
      <ApiContext.Provider value={{ ...api, resolveSessionTwins: resolve as never }}>
        <NeedsDecision />
      </ApiContext.Provider>,
    );
    const user = userEvent.setup();
    await screen.findAllByTestId("decision-row");
    await user.click(screen.getAllByRole("button", { name: "Keep both" })[0]!);
    expect(await screen.findByText("Not now.")).toBeInTheDocument();
    await user.click(screen.getAllByRole("button", { name: "Keep both" })[0]!);
    expect(resolve).toHaveBeenCalledTimes(2);
  });

  it("Y on the pad resolves the row in focus, not the first", async () => {
    const api = fixtureApi();
    const resolve = vi.fn(() => Promise.resolve());
    let shell: ShellApi | null = null;
    render(
      <ApiContext.Provider value={{ ...api, resolveSessionTwins: resolve as never }}>
        <DisplayProvider search="?tv=1" ua="x" deck={false}>
          <ShellProvider initialScreen="settings" captureKeys={false}>
            <NeedsDecision />
            <ShellProbe onShell={(a) => (shell = a)} />
          </ShellProvider>
        </DisplayProvider>
      </ApiContext.Provider>,
    );
    const rows = await screen.findAllByTestId("decision-row");
    const second = (await api.getSessionTwins()).rows[1]!;
    act(() => within(rows[1]!).getAllByRole("button")[0]!.focus());
    act(() => void dispatchPad({ type: "button", pad: 0, button: "y", kind: "press" }, { ctx: () => shell!.keyCtx(), doc: document }));
    await waitFor(() => expect(resolve).toHaveBeenCalledTimes(1));
    expect((resolve.mock.calls[0] as unknown[])[0]).toEqual(second.sides.map((side) => side.event_id));
  });
});
