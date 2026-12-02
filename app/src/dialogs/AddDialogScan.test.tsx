import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { ApiContext, type MothApi } from "../api";
import { fixtureApi } from "../api/fixture";
import type { PhoneFoundView } from "../bindings/PhoneFoundView";
import { ToastContext } from "../components/toast-context";
import { ShellContext, type ShellApi } from "../shell/context";
import { LayoutContext } from "../shell/layoutContext";
import type { Layout } from "../shell/layout";
import { AddDialog } from "./AddDialog";

const scanRow = () => screen.findByRole("button", { name: /Scan games automatically/ });
const phoneView = (over: Partial<PhoneFoundView>): PhoneFoundView => ({ available: true, usage_access: true, count: 0, count_label: "", apps: [], dismissed: [], ...over });

function show(over: Partial<MothApi>, phone = true) {
  const api = fixtureApi();
  const hints = api.getPlatformHints;
  const layout = { mobile: phone } as unknown as Layout;
  render(
    <ApiContext.Provider value={{ ...api, getPlatformHints: () => hints().then((h) => ({ ...h, phone })), ...over }}>
      <LayoutContext.Provider value={layout}>
      <ToastContext.Provider value={vi.fn()}>
        <ShellContext.Provider value={{ revision: 0, bumpRevision: vi.fn(), layers: { register: () => () => undefined } } as unknown as ShellApi}>
          <AddDialog onClose={vi.fn()} />
        </ShellContext.Provider>
      </ToastContext.Provider>
      </LayoutContext.Provider>
    </ApiContext.Provider>,
  );
}

describe("Scan games automatically in Add a game", () => {
  it("on a computer runs the installed scan and says what it found, keeping the other controls", async () => {
    const scanInstalled = vi.fn().mockResolvedValue({ outcome: "scanned", found: 31, matched: 31, unmatched: [], sources: [], took_ms: 1, line: "31 installed games found" });
    show({ scanInstalled }, false);
    fireEvent.click(await scanRow());
    await screen.findByText(/31 installed games found/);
    expect(scanInstalled).toHaveBeenCalledOnce();
    for (const name of [/Choose folder/, /Choose program/, /Add to wishlist/, /Add to Library/, "Cancel"]) expect(screen.getByRole("button", { name })).toBeInTheDocument();
    expect(screen.getByRole("textbox", { name: "Game name" })).toBeInTheDocument();
  });

  it("on a phone opens the Games on this phone sheet", async () => {
    const base = await fixtureApi().getPhoneFound();
    const scanInstalled = vi.fn();
    show({ getPhoneFound: () => Promise.resolve({ ...base, available: true }), scanInstalled });
    await screen.findByText("Finds games installed on this phone");
    fireEvent.click(await scanRow());
    await screen.findByRole("heading", { name: "Games on this phone" });
    expect(scanInstalled).not.toHaveBeenCalled();
  });

  it("on a phone with nothing to add says so and keeps adding by name", async () => {
    show({ getPhoneFound: () => Promise.resolve(phoneView({})) });
    await screen.findByText("Finds games installed on this phone");
    fireEvent.click(await scanRow());
    await screen.findByText("Nothing new on this phone");
    expect(screen.getByRole("textbox", { name: "Game name" })).toBeInTheDocument();
  });

  it("on a phone without usage access says where to allow it", async () => {
    show({ getPhoneFound: () => Promise.resolve(phoneView({ usage_access: false })) });
    await screen.findByText("Finds games installed on this phone");
    fireEvent.click(await scanRow());
    await waitFor(() => expect(screen.getByRole("status")).toHaveTextContent("under Recording"));
  });

  it("does not raise the phone keyboard over the scan row", async () => {
    show({ getPhoneFound: () => Promise.resolve(phoneView({})) });
    await screen.findByText("Finds games installed on this phone");
    expect(screen.getByRole("textbox", { name: "Game name" })).not.toHaveFocus();
    expect(document.activeElement).not.toBe(document.body);
  });
});
