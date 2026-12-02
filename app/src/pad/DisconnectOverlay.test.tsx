import { act, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { LiveStatus } from "../bindings/LiveStatus";
import { DisplayProvider } from "../shell/DisplayProvider";
import { LiveContext, type LiveLoad } from "../shell/liveState";
import { ShellProvider } from "../shell/ShellProvider";
import { ShellProbe } from "../screens/tonight/ShellProbe";
import type { ShellApi } from "../shell/context";
import { DISCONNECT_MS, DISCONNECTED_SENTENCE, DisconnectOverlay } from "./DisconnectOverlay";
import { dispatchPad } from "./padActions";
import { PadProvider } from "./PadProvider";
import type { PadSource } from "./padSource";
import type { PadSnapshot } from "./padState";

const XBOX = "Xbox 360 Controller (STANDARD GAMEPAD Vendor: 045e Product: 028e)";

function fakeSource() {
  let count = 0;
  let onCount: (n: number) => void = () => {};
  const read = vi.fn((): PadSnapshot[] => (count === 0 ? [] : [{ index: 0, id: XBOX, mapping: "standard", axes: [0, 0, 0, 0], buttons: Array.from({ length: 17 }, () => ({ pressed: false, value: 0 })) }]));
  const source: PadSource = { read, watch: (cb) => ((onCount = cb), () => {}) };
  return {
    source,
    connect: () => {
      count = 1;
      act(() => onCount(1));
      act(() => void vi.advanceTimersByTime(48));
    },
    disconnect: () => {
      count = 0;
      act(() => onCount(0));
    },
  };
}

const idle: LiveStatus = { alive: true, open_sessions: [], live: null, elsewhere: null, detection_paused_until: null };
const playing: LiveStatus = { alive: true, open_sessions: [{ appid: "1", name: "Hades", start: "2026-10-17T20:00:00Z" }], live: { appid: "1", name: "Hades", start: "2026-10-17T20:00:00Z", source: "detected", paused: false, played_secs: 60 }, elsewhere: null, detection_paused_until: null };

let shell: ShellApi | null = null;
function mount(source: PadSource, { tv = true, status = idle }: { tv?: boolean; status?: LiveStatus } = {}) {
  const load: LiveLoad = { kind: "ready", status, fetchedAt: 0 };
  return render(
    <DisplayProvider search={tv ? "?tv=1" : ""} ua="x" deck={false}>
      <ShellProvider initialScreen="library">
        <LiveContext.Provider value={load}>
          <PadProvider source={source}>
            <ShellProbe onShell={(api) => (shell = api)} />
            <DisconnectOverlay source={source} />
          </PadProvider>
        </LiveContext.Provider>
      </ShellProvider>
    </DisplayProvider>,
  );
}

const shown = () => screen.queryByRole("alertdialog", { name: "Controller disconnected" });
const wait = (ms: number) => act(() => void vi.advanceTimersByTime(ms));

beforeEach(() => {
  vi.useFakeTimers();
  vi.spyOn(document, "hasFocus").mockReturnValue(true);
});
afterEach(() => {
  vi.useRealTimers();
  vi.restoreAllMocks();
});

describe("Controller disconnected (frame 1u)", () => {
  it("appears after three seconds without a pad, with the sentence and no exclamation mark", () => {
    const pad = fakeSource();
    mount(pad.source);
    pad.connect();
    pad.disconnect();
    wait(DISCONNECT_MS - 1);
    expect(shown()).toBeNull();
    wait(1);
    expect(shown()).not.toBeNull();
    expect(screen.getByText(DISCONNECTED_SENTENCE)).toBeInTheDocument();
    expect(shown()!.textContent).not.toContain("!");
  });

  it("does not appear when the pad comes back inside three seconds", () => {
    const pad = fakeSource();
    mount(pad.source);
    pad.connect();
    pad.disconnect();
    wait(2000);
    pad.connect();
    wait(5000);
    expect(shown()).toBeNull();
  });

  it("never appears when no pad was ever used", () => {
    const pad = fakeSource();
    mount(pad.source);
    wait(10_000);
    expect(shown()).toBeNull();
  });

  it("never appears during a game", () => {
    const pad = fakeSource();
    mount(pad.source, { status: playing });
    pad.connect();
    pad.disconnect();
    wait(DISCONNECT_MS + 100);
    expect(shown()).toBeNull();
  });

  it("does not appear while another window has the focus", () => {
    vi.spyOn(document, "hasFocus").mockReturnValue(false);
    const pad = fakeSource();
    mount(pad.source);
    pad.connect();
    pad.disconnect();
    wait(DISCONNECT_MS + 100);
    expect(shown()).toBeNull();
  });

  it("does not appear after the mouse was the last input", () => {
    const pad = fakeSource();
    mount(pad.source);
    pad.connect();
    act(() => {
      const move = new Event("pointermove");
      Object.assign(move, { movementX: 4, movementY: 0 });
      window.dispatchEvent(move);
    });
    pad.disconnect();
    wait(DISCONNECT_MS + 100);
    expect(shown()).toBeNull();
  });

  it("is not drawn on the desktop", () => {
    const pad = fakeSource();
    mount(pad.source, { tv: false });
    pad.connect();
    pad.disconnect();
    wait(DISCONNECT_MS + 100);
    expect(shown()).toBeNull();
  });

  it("any pad button dismisses it (the press is swallowed), B and Escape too, and it returns only after a new disconnect", () => {
    const pad = fakeSource();
    mount(pad.source);
    pad.connect();
    pad.disconnect();
    wait(DISCONNECT_MS);
    expect(shell!.keyCtx().topLayer).toBe("padlost");
    const pressX = () => act(() => void dispatchPad({ type: "button", pad: 0, button: "x", kind: "press" }, { ctx: () => shell!.keyCtx(), doc: document }));
    pressX();
    expect(shown()).toBeNull();
    wait(10_000);
    expect(shown()).toBeNull();

    pad.connect();
    pad.disconnect();
    wait(DISCONNECT_MS);
    expect(shown()).not.toBeNull();
    act(() => void document.activeElement?.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true })));
    expect(shown()).toBeNull();
  });

  it("goes away by itself when the pad reconnects", () => {
    const pad = fakeSource();
    mount(pad.source);
    pad.connect();
    pad.disconnect();
    wait(DISCONNECT_MS);
    expect(shown()).not.toBeNull();
    pad.connect();
    expect(shown()).toBeNull();
  });
});
