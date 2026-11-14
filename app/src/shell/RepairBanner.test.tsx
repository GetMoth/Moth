import { act, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import type { MutableRefObject } from "react";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { ApiContext } from "../api";
import type { RepairBanner as BannerView } from "../bindings/RepairBanner";
import { ToastProvider } from "../components/Toast";
import { dispatchPad } from "../pad/padActions";
import type { PadButton, PadKind } from "../pad/padState";
import { renderApp, testApi } from "../testApp";
import { DisplayProvider } from "./DisplayProvider";
import { RepairBanner } from "./RepairBanner";
import { dismissal } from "./repairDismissal";
import { ShellProvider } from "./ShellProvider";
import { ShellProbe } from "../screens/tonight/ShellProbe";
import type { ShellApi } from "./context";

const banner: BannerView = {
  title: "Sync is paused",
  body: "Sync is paused until the data that doesn't add up is repaired.",
  send_cta: "Send a report",
  dismiss_cta: "Dismiss",
  more_cta: "More",
};

const wide = window.innerWidth;
const setWidth = (w: number) => Object.defineProperty(window, "innerWidth", { configurable: true, value: w });

beforeEach(() => {
  dismissal.hidden = false;
});
afterEach(() => setWidth(wide));

describe("RepairBanner on a desktop", () => {
  it("shows Rust's wording, opens the one report dialog with a lit Send a report, and Dismiss hides it", async () => {
    const user = userEvent.setup();
    renderApp("tonight", { getRepairBanner: () => Promise.resolve(banner) });
    await screen.findByText("Sync is paused");
    const send = screen.getByRole("button", { name: "Send a report" });
    expect(send.className).toContain("btn-primary");
    await user.click(send);
    await screen.findByTestId("report-sections");
    await user.keyboard("{Escape}");
    await user.click(screen.getByRole("button", { name: "Dismiss" }));
    await waitFor(() => expect(screen.queryByTestId("repair-banner")).toBeNull());
  });
});

describe("RepairBanner on a phone", () => {
  it("is one line above the Log strip and More opens the whole sentence in a sheet", async () => {
    setWidth(390);
    const user = userEvent.setup();
    renderApp("tonight", { getRepairBanner: () => Promise.resolve(banner) });
    const line = await screen.findByTestId("repair-banner");
    expect(line.dataset.variant).toBe("phone");
    expect(within(line).queryByText(banner.body)).toBeNull();
    await user.click(within(line).getByRole("button", { name: "More" }));
    expect(await screen.findByTestId("repair-more")).toHaveTextContent(banner.body);
    expect(screen.getByRole("button", { name: "Close" })).toBeInTheDocument();
    expect(screen.getAllByRole("button", { name: "Dismiss" })).toHaveLength(1);
    await user.click(screen.getByRole("button", { name: "Send a report" }));
    await screen.findByTestId("report-sections");
  });
});

describe("RepairBanner on the Deck", () => {
  function mount() {
    const shell: MutableRefObject<ShellApi | null> = { current: null };
    render(
      <ApiContext.Provider value={testApi({ getRepairBanner: () => Promise.resolve(banner) })}>
        <ToastProvider>
          <DisplayProvider search="?tv=1" ua="x" deck={false}>
            <ShellProvider initialScreen="tonight" captureKeys={false}>
              <RepairBanner />
              <ShellProbe onShell={(api) => (shell.current = api)} />
            </ShellProvider>
          </DisplayProvider>
        </ToastProvider>
      </ApiContext.Provider>,
    );
    const press = (button: PadButton, kind: PadKind = "press") => act(() => void dispatchPad({ type: "button", pad: 0, button, kind }, { ctx: () => shell.current!.keyCtx(), doc: document }));
    return { shell, press };
  }

  it("never takes focus; View sends a report and holding View dismisses", async () => {
    const { shell, press } = mount();
    const bar = await screen.findByTestId("repair-banner");
    for (const b of within(bar).getAllByRole("button")) expect(b.tabIndex).toBe(-1);
    press("view");
    await waitFor(() => expect(shell.current!.dialog).toEqual({ kind: "send-report" }));
    shell.current!.closeDialog();
    press("view", "hold");
    await waitFor(() => expect(screen.queryByTestId("repair-banner")).toBeNull());
  });
});
