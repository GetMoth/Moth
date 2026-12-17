import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { useState, type ReactNode } from "react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { ApiContext, type MothApi } from "../../api";
import { fixtureApi } from "../../api/fixture";
import { dispatchPad, padKeys } from "../../pad/padActions";
import type { PadButton } from "../../pad/padState";
import { ShellProbe } from "../tonight/ShellProbe";
import type { ShellApi } from "../../shell/context";
import { DisplayProvider } from "../../shell/DisplayProvider";
import { LayoutContext } from "../../shell/layoutContext";
import { layoutFor } from "../../shell/layout";
import { ShellProvider } from "../../shell/ShellProvider";
import { ToastProvider } from "../../components/Toast";
import { PairFlow } from "./PairFlow";

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

function stage(scene: string | null, ui: ReactNode, over: Partial<MothApi> = {}, opts: { tv?: boolean; deck?: boolean; width?: number } = {}) {
  vi.stubGlobal("location", { ...window.location, search: scene ? `?scene=${scene}${opts.tv ? "&tv=1" : ""}` : opts.tv ? "?tv=1" : "" });
  const phone = (opts.width ?? 1280) < 720;
  const api = { ...fixtureApi(), getPlatformHints: () => Promise.resolve({ deck: false, game_mode: false, on_battery: null, phone }), ...over };
  const shell: { current: ShellApi | null } = { current: null };
  render(
    <ApiContext.Provider value={api}>
      <ToastProvider>
        <LayoutContext.Provider value={layoutFor(opts.width ?? 1280)}>
          <DisplayProvider search={opts.tv ? "?tv=1" : ""} ua="x" deck={opts.deck ?? false} applyToDocument={false}>
            <ShellProvider initialScreen="settings" captureKeys={false}>
              <ShellProbe onShell={(s) => (shell.current = s)} />
              {ui}
            </ShellProvider>
          </DisplayProvider>
        </LayoutContext.Provider>
      </ToastProvider>
    </ApiContext.Provider>,
  );
  const press = (button: PadButton) => act(() => void dispatchPad({ type: "button", pad: 0, button, kind: "press" }, { ctx: () => shell.current!.keyCtx(), doc: document }));
  return { api, press };
}

const flow = (onClose = () => {}, start: "choose" | "show" = "choose") => <PairFlow start={start} onClose={onClose} />;
const dialog = () => screen.findByRole("dialog");

describe("the pairing flow, desktop", () => {
  it("says so when the status keeps failing, and Close still leaves when cancel fails too", async () => {
    const onClose = vi.fn();
    const user = userEvent.setup();
    const gone = () => Promise.reject(new Error("gone"));
    stage(null, flow(onClose), { pairingStatus: gone, pairingAct: gone });
    expect(await screen.findByRole("alert", {}, { timeout: 4500 })).toHaveTextContent("Pairing stopped answering.");
    await user.click(screen.getByRole("button", { name: "Close" }));
    expect(onClose).toHaveBeenCalled();
  }, 8000);

  it("Choose offers both ways; showing a code gives the code, the QR and the countdown", async () => {
    const user = userEvent.setup();
    stage(null, flow());
    const d = await dialog();
    expect(await within(d).findByText("Pair another device", { selector: ".dialog-title" })).toBeInTheDocument();
    await user.click(within(d).getByRole("button", { name: /^Show a code on this device/ }));
    expect(await within(d).findByTestId("pair-code")).toHaveTextContent("K7QM-2XDF");
    expect(within(d).getByText("Expires in 9:41")).toBeInTheDocument();
    expect(within(d).getByRole("img", { name: "QR code to pair" })).toBeInTheDocument();
  });

  it("typing the code joins, shows both devices, then the numbers first, and Combine reaches Paired", async () => {
    const user = userEvent.setup();
    const onClose = vi.fn();
    stage(null, flow(onClose));
    const d = await dialog();
    await user.click(await within(d).findByRole("button", { name: /^Enter a code from another device/ }));
    await user.type(within(d).getByLabelText("Enter the code"), "k7qm2xdf");
    await user.click(within(d).getByRole("button", { name: "Join" }));
    expect(await within(d).findByText("Finding Mira's phone on this network")).toBeInTheDocument();
    expect(await within(d).findByTestId("pair-mine", {}, { timeout: 3000 })).toHaveTextContent("1,250");
    expect(within(d).getByTestId("pair-theirs")).toHaveTextContent("311");
    expect(within(d).getByText("games on Mira's phone")).toBeInTheDocument();
    await user.click(within(d).getByRole("button", { name: "Combine" }));
    expect(await within(d).findByText("Paired with Mira's phone")).toBeInTheDocument();
    expect(within(d).getByText("Matching your library. This can take a few minutes.")).toBeInTheDocument();
    await user.click(within(d).getByRole("button", { name: "Done" }));
    await waitFor(() => expect(onClose).toHaveBeenCalled());
  });

  it("Cancel on the merge preview ends the session and shares nothing", async () => {
    const user = userEvent.setup();
    const onClose = vi.fn();
    const { api } = stage("pair-merge", flow(onClose));
    const act = vi.spyOn(api, "pairingAct");
    const d = await dialog();
    await user.click(await within(d).findByRole("button", { name: "Cancel" }));
    expect(act).toHaveBeenCalledWith("cancel");
    expect(act).not.toHaveBeenCalledWith("combine");
    await waitFor(() => expect(onClose).toHaveBeenCalled());
  });

  it("Combine waits while the other device has not answered", async () => {
    stage("pair-merge-waiting", flow());
    const d = await dialog();
    expect(await within(d).findByText("Waiting for Mira's phone")).toBeInTheDocument();
    expect(within(d).getByRole("button", { name: "Combine" })).toBeDisabled();
  });

  it.each([
    ["pair-wrong", "The code didn't work or has expired. Ask the other device for a new one.", "Type it again"],
    ["pair-expired", null, "Show a new code"],
    ["pair-unreachable", "Can't reach Mira's phone. Use the same Wi-Fi, or pick a shared folder.", "Try again"],
    ["pair-already-paired", "You're already paired with Mira's phone. Nothing to do.", "Done"],
    ["pair-self-scan", "That's this device's own code. Enter it on your other device instead.", "Back to my code"],
    ["pair-too-many-tries", "It was typed wrong too many times. Show a new code to try again.", "Show a new code"],
    ["pair-cancelled", "Mira's phone cancelled pairing.", "Done"],
    ["pair-dropped", "Lost the connection to Mira's phone. Show a new code to try again.", "Show a new code"],
  ])("%s reads like its frame", async (scene, sentence, button) => {
    stage(scene, flow());
    const d = await dialog();
    if (sentence) expect(await within(d).findByText(sentence)).toBeInTheDocument();
    expect(await within(d).findByRole("button", { name: button })).toBeInTheDocument();
  });

  it("an unreachable device offers Pick a folder, which goes on to pair through that folder", async () => {
    const user = userEvent.setup();
    const onClose = vi.fn();
    const pick = vi.fn(() => Promise.resolve({ folder: "/home/mira/Dropbox/Moth" } as never));
    stage("pair-unreachable", flow(onClose), { pickSyncFolder: pick, getSyncView: () => Promise.resolve({ folder: null } as never) });
    const d = await dialog();
    await user.click(await within(d).findByRole("button", { name: "Pick a folder" }));
    await waitFor(() => expect(pick).toHaveBeenCalled());
    expect(await within(d).findByText("Dropbox › Moth")).toBeInTheDocument();
    expect(within(d).getByText("Kept in step by Dropbox")).toBeInTheDocument();
    expect(onClose).not.toHaveBeenCalled();
  });

  it("pairs through a folder: shows the folder, the steps and the code, and joins with a typed code", async () => {
    const user = userEvent.setup();
    const onClose = vi.fn();
    stage(null, <PairFlow mode="folder" onClose={onClose} />, { getSyncView: () => Promise.resolve({ folder: "/home/mira/Dropbox/Moth" } as never) });
    const d = await dialog();
    expect(await within(d).findByText("Dropbox › Moth")).toBeInTheDocument();
    await user.click(within(d).getByRole("button", { name: /Enter a code from another device/ }));
    await user.type(within(d).getByLabelText("Code"), "K7QM2XDF");
    await user.click(within(d).getByRole("button", { name: "Join" }));
    expect(await within(d).findByText(/now uses the same folder as Mira's PC/, {}, { timeout: 3000 })).toBeInTheDocument();
  });

  it("a shown code gives this device's address only when asked", async () => {
    const user = userEvent.setup();
    stage("pair-showing", flow());
    const d = await dialog();
    await user.click(await within(d).findByRole("button", { name: "Show this device's address" }));
    expect(within(d).getByText("This device's address: 192.168.1.20")).toBeInTheDocument();
  });

  it("an unreachable device can be reached by typing its address, and a bad one says so and keeps the form", async () => {
    const user = userEvent.setup();
    const { api } = stage("pair-unreachable", flow());
    const act = vi.spyOn(api, "pairingAct");
    const d = await dialog();
    await user.click(await within(d).findByRole("button", { name: "Type its address" }));
    expect(within(d).getByText("It's shown under the code on the other device.")).toBeInTheDocument();
    const field = within(d).getByLabelText("Address");
    await user.type(field, "8.8.8.8");
    await user.click(within(d).getByRole("button", { name: "Try this address" }));
    expect(await within(d).findByRole("alert")).toHaveTextContent("That isn't a local address. Type the one shown under the code on the other device.");
    expect(within(d).getByLabelText("Address")).toBeInTheDocument();
    await user.clear(field);
    await user.type(field, " 192.168.1.20 ");
    await user.click(within(d).getByRole("button", { name: "Try this address" }));
    expect(act).toHaveBeenLastCalledWith("address:192.168.1.20");
    expect(await within(d).findByTestId("pair-mine", {}, { timeout: 3000 })).toHaveTextContent("1,250");
  });

  it("a first load that fails offers Try again", async () => {
    const user = userEvent.setup();
    let calls = 0;
    const base = fixtureApi();
    stage(null, flow(), { pairingOpen: (mode) => (++calls === 1 ? Promise.reject(new Error("Port busy")) : base.pairingOpen(mode)) });
    const d = await dialog();
    expect(await within(d).findByRole("alert")).toHaveTextContent("Port busy");
    await user.click(within(d).getByRole("button", { name: "Try again" }));
    expect(await within(d).findByRole("button", { name: /^Show a code on this device/ })).toBeInTheDocument();
  });

  it("a wrong code can be typed again from the same dialog", async () => {
    const user = userEvent.setup();
    stage("pair-wrong", flow());
    const d = await dialog();
    await user.click(await within(d).findByRole("button", { name: "Type it again" }));
    expect(within(d).getByLabelText("Enter the code")).toBeInTheDocument();
  });

  it("no screen puts the key or a full address in the text", async () => {
    stage("pair-showing", flow());
    const d = await dialog();
    await within(d).findByTestId("pair-code");
    expect(d.textContent).not.toMatch(/moth-key|192\.168/);
  });
});

describe("the pairing flow, phone", () => {
  it("an unreachable device on a phone offers no folder picker, which a phone cannot open", async () => {
    stage("pair-unreachable", flow(), {}, { width: 390 });
    const d = await dialog();
    expect(await within(d).findByRole("button", { name: "Type its address" })).toBeInTheDocument();
    await waitFor(() => expect(within(d).queryByRole("button", { name: "Pick a folder" })).toBeNull());
  });

  it("the join side opens the camera and a scan joins", async () => {
    const user = userEvent.setup();
    const { api } = stage(null, flow(), {}, { width: 390 });
    const join = vi.spyOn(api, "pairingJoin");
    const d = await dialog();
    await user.click(await within(d).findByRole("button", { name: /^Enter a code from another device/ }));
    await waitFor(() => expect(join).toHaveBeenCalledWith(expect.stringMatching(/^moth-pair:/)));
  });

  it("a camera that did not start says so, offers trying again and typing instead", async () => {
    const user = userEvent.setup();
    const { api } = stage("pair-denied", flow(), {}, { width: 390 });
    const scanning = vi.spyOn(api, "scanPairingCode");
    const d = await dialog();
    expect(await within(d).findByText("The camera couldn't be used. Try again, or type the code from your other device.")).toBeInTheDocument();
    await user.click(within(d).getByRole("button", { name: "Try again" }));
    expect(scanning).toHaveBeenCalled();
    await user.click(within(d).getByRole("button", { name: "Enter the code instead" }));
    expect(within(d).getByLabelText("Enter the code")).toBeInTheDocument();
  });

  it("a phone that is not on Wi-Fi says so before pairing, opens the Wi-Fi settings or lets you try anyway", async () => {
    const user = userEvent.setup();
    const { api } = stage("pair-nowifi", flow(), {}, { width: 390 });
    const opened = vi.spyOn(api, "openWifiSettings");
    const d = await dialog();
    expect(await within(d).findByText(/Pairing needs the same Wi-Fi/)).toBeInTheDocument();
    await user.click(within(d).getByRole("button", { name: "Open Wi-Fi settings" }));
    expect(opened).toHaveBeenCalled();
    await user.click(within(d).getByRole("button", { name: "Try anyway" }));
    expect(await within(d).findByRole("button", { name: /^Enter a code from another device/ })).toBeInTheDocument();
  });

  it("a narrow window on a computer types the code instead of opening the camera", async () => {
    const user = userEvent.setup();
    const scan = vi.fn(() => Promise.resolve({ available: true, text: null, denied: false }));
    stage(null, flow(), { scanPairingCode: scan, getPlatformHints: () => Promise.resolve({ deck: false, game_mode: false, on_battery: null, phone: false }) }, { width: 390 });
    const d = await dialog();
    await user.click(await within(d).findByRole("button", { name: /^Enter a code from another device/ }));
    expect(await within(d).findByLabelText("Enter the code")).toBeInTheDocument();
    expect(scan).not.toHaveBeenCalled();
  });

  it("with no camera on the device the typed screen opens", async () => {
    const user = userEvent.setup();
    stage(null, flow(), { scanPairingCode: () => Promise.resolve({ available: false, text: null, denied: false }) }, { width: 390 });
    const d = await dialog();
    await user.click(await within(d).findByRole("button", { name: /^Enter a code from another device/ }));
    expect(await within(d).findByLabelText("Enter the code")).toBeInTheDocument();
  });

  it("the camera frame shows the scan sentence", async () => {
    stage("pair-camera", flow(), {}, { width: 390 });
    const d = await dialog();
    expect(await within(d).findByText("Point the camera at the code on your other device.")).toBeInTheDocument();
    expect(within(d).getByTestId("pair-camera")).toBeInTheDocument();
  });
});

describe("the pairing flow, Deck and TV", () => {
  it("the keypad types with A, deletes with B, joins with Y", async () => {
    const user = userEvent.setup();
    const { api, press } = stage("pair-typed", flow(), {}, { tv: true, deck: true });
    const join = vi.spyOn(api, "pairingJoin");
    const d = await dialog();
    const keys = await within(d).findByRole("group", { name: "Characters" });
    for (const c of "K7QM2XD") await user.click(within(keys).getByRole("button", { name: c }));
    expect(within(d).getByTestId("pair-slots")).toHaveTextContent("K7QM2XD");
    const esc = new KeyboardEvent("keydown", { key: "Escape", bubbles: true, cancelable: true });
    padKeys.add(esc);
    act(() => void (document.activeElement ?? document.body).dispatchEvent(esc));
    expect(within(d).getByTestId("pair-slots")).toHaveTextContent("K7QM2X");
    await user.click(within(keys).getByRole("button", { name: "D" }));
    await user.click(within(keys).getByRole("button", { name: "F" }));
    press("y");
    await waitFor(() => expect(join).toHaveBeenCalledWith("K7QM2XDF"));
  });

  it("the TV shows the big code and its own sentence", async () => {
    stage("pair-showing", flow(), {}, { tv: true });
    const d = await dialog();
    expect(await within(d).findByText("Or type")).toBeInTheDocument();
    expect(within(d).getByTestId("pair-code")).toHaveTextContent("K7QM-2XDF");
  });

  it.each([
    ["TV", { tv: true }, "tv"],
    ["Deck", { tv: true, deck: true }, "deck"],
  ] as const)("on the %s the QR comes first and the code, expiry and address button share the column beside it", async (_, opts, layout) => {
    stage("pair-showing", flow(), {}, opts);
    const d = await dialog();
    const code = await within(d).findByTestId("pair-code");
    expect(d.querySelector(".pair")).toHaveAttribute("data-layout", layout);
    const row = code.closest(".pair-show")!;
    expect(row.firstElementChild).toBe(within(d).getByRole("img", { name: "QR code to pair" }));
    const column = code.closest(".pair-show-text")!;
    expect(column.parentElement).toBe(row);
    expect(within(column as HTMLElement).getByRole("timer")).toHaveTextContent("Expires in 9:41");
    expect(within(column as HTMLElement).getByRole("button", { name: "Show this device's address" })).toBeInTheDocument();
  });

  it("the TV shows its address only once asked", async () => {
    const user = userEvent.setup();
    stage("pair-showing", flow(), {}, { tv: true });
    const d = await dialog();
    await within(d).findByTestId("pair-code");
    expect(within(d).queryByText(/192\.168\.1\.20/)).toBeNull();
    await user.click(within(d).getByRole("button", { name: "Show this device's address" }));
    expect(within(d).getByText("This device's address: 192.168.1.20")).toHaveFocus();
  });
});

describe("the pairing flow, lifetime", () => {
  it("closing the page while a code is showing cancels the pairing", async () => {
    const { api } = stage("pair-showing", flow());
    const act = vi.spyOn(api, "pairingAct");
    await dialog();
    await screen.findByTestId("pair-code");
    cleanup();
    expect(act).toHaveBeenCalledWith("cancel");
  });

  it("a parent that renders again with a new onClose keeps the code on screen and opens the session once", async () => {
    const user = userEvent.setup();
    function Parent() {
      const [n, setN] = useState(0);
      return (
        <>
          <button type="button" onClick={() => setN(n + 1)}>again {n}</button>
          <PairFlow start="choose" onClose={() => void n} />
        </>
      );
    }
    const { api } = stage(null, <Parent />);
    const open = vi.spyOn(api, "pairingOpen");
    const d = await dialog();
    await user.click(await within(d).findByRole("button", { name: /^Show a code on this device/ }));
    await within(d).findByTestId("pair-code");
    const calls = open.mock.calls.length;
    fireEvent.click(screen.getByText(/^again/));
    await screen.findByText("again 1");
    expect(open.mock.calls.length).toBe(calls);
    expect(within(d).getByTestId("pair-code")).toHaveTextContent("K7QM-2XDF");
  });

  it("unmounting after Paired does not cancel", async () => {
    const { api } = stage("pair-paired", flow());
    const act = vi.spyOn(api, "pairingAct");
    const d = await dialog();
    await within(d).findByRole("button", { name: "Done" });
    cleanup();
    expect(act).not.toHaveBeenCalledWith("cancel");
  });

  it("a slow status poll is never overlapped by the next one", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    try {
      let calls = 0;
      const never = new Promise<never>(() => {});
      stage("pair-showing", flow(), { pairingStatus: () => (calls++, never) });
      await screen.findByTestId("pair-code");
      await act(async () => void (await vi.advanceTimersByTimeAsync(4000)));
      expect(calls).toBe(1);
    } finally {
      vi.useRealTimers();
    }
  });
});
