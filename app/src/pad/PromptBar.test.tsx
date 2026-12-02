import { act, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { DisplayProvider } from "../shell/DisplayProvider";
import { useLayer } from "../shell/context";
import { ShellProvider } from "../shell/ShellProvider";
import { PadProvider } from "./PadProvider";
import { PadContext, type PadInfo } from "./padContext";
import type { PadSource } from "./padSource";
import { BUTTON_INDEX, type PadButton, type PadSnapshot } from "./padState";
import { PromptBar } from "./PromptBar";
import { promptsFor } from "./prompts";
import { usePrompts } from "./usePrompts";
import type { GlyphSet } from "./identify";

const XBOX = "Xbox 360 Controller (STANDARD GAMEPAD Vendor: 045e Product: 028e)";

function fakeSource() {
  let down: PadButton[] = [];
  let onCount: (n: number) => void = () => {};
  const source: PadSource = {
    read: (): PadSnapshot[] => [{ index: 0, id: XBOX, mapping: "standard", axes: [0, 0, 0, 0], buttons: Array.from({ length: 17 }, (_, i) => ({ pressed: down.includes(BUTTON_INDEX[i]!), value: 0 })) }],
    watch: (cb) => {
      onCount = cb;
      return () => {};
    },
  };
  return {
    source,
    connect: () => {
      act(() => onCount(1));
      act(() => void vi.advanceTimersByTime(48));
    },
    hold: (...b: PadButton[]) => {
      down = b;
    },
  };
}

function Page() {
  usePrompts("page", promptsFor("library"));
  return null;
}
function Dialogish() {
  useLayer("swap", true, () => {});
  return null;
}

function mount(tv: boolean, extra: React.ReactNode = null, source?: PadSource) {
  return render(
    <DisplayProvider search={tv ? "?tv=1" : ""} ua="x" deck={false}>
      <ShellProvider initialScreen="library">
        <PadProvider source={source}>
          <Page />
          {extra}
          <PromptBar />
        </PadProvider>
      </ShellProvider>
    </DisplayProvider>,
  );
}

const frames = (n = 2) => act(() => void vi.advanceTimersByTime(16 * n));
const moveMouse = () =>
  act(() => {
    const e = new MouseEvent("pointermove", { bubbles: true });
    Object.defineProperties(e, { movementX: { value: 4 }, movementY: { value: 2 } });
    window.dispatchEvent(e);
  });

beforeEach(() => {
  vi.useFakeTimers();
  vi.spyOn(document, "hasFocus").mockImplementation(() => true);
  document.documentElement.removeAttribute("data-tv");
});
afterEach(() => {
  vi.useRealTimers();
  vi.restoreAllMocks();
});

describe("PromptBar visibility", () => {
  it("is not drawn outside TV mode", () => {
    mount(false);
    expect(screen.queryByRole("navigation", { name: "Controller buttons" })).toBeNull();
  });

  it("lists the registered page prompts in TV mode with their labels", () => {
    mount(true);
    const bar = screen.getByRole("navigation", { name: "Controller buttons" });
    expect(Array.from(bar.querySelectorAll("li > span:not(.pad-glyph)")).map((n) => n.textContent)).toEqual(promptsFor("library").map((q) => q.label));
    expect(bar.textContent).toContain("Open");
    expect(bar.textContent).toContain("Notifications");
  });

  it("hides on a pointer move and returns on the next pad press", () => {
    const f = fakeSource();
    mount(true, null, f.source);
    f.connect();
    expect(screen.queryByRole("navigation", { name: "Controller buttons" })).not.toBeNull();
    moveMouse();
    expect(screen.queryByRole("navigation", { name: "Controller buttons" })).toBeNull();
    f.hold("down");
    frames();
    f.hold();
    frames();
    expect(screen.queryByRole("navigation", { name: "Controller buttons" })).not.toBeNull();
  });

  it("shows the dialog list while a dialog is open and the page list again after", () => {
    const { rerender } = mount(true, <Dialogish />);
    expect(screen.getByRole("navigation", { name: "Controller buttons" }).textContent).toContain("Cancel");
    rerender(
      <DisplayProvider search="?tv=1" ua="x" deck={false}>
        <ShellProvider initialScreen="library">
          <PadProvider>
            <Page />
            <PromptBar />
          </PadProvider>
        </ShellProvider>
      </DisplayProvider>,
    );
    expect(screen.getByRole("navigation", { name: "Controller buttons" }).textContent).not.toContain("Cancel");
  });
});

describe("PromptBar glyph sets", () => {
  const info = (glyphs: GlyphSet): PadInfo => ({ connected: true, glyphs, lastInput: "pad", active: true });

  it.each<[GlyphSet, string]>([["xbox", "A"], ["playstation", ""], ["deck", "A"], ["switch", "A"]])("draws the %s set", (set, a) => {
    render(
      <DisplayProvider search="?tv=1" ua="x" deck={false}>
        <ShellProvider initialScreen="library">
          <PadContext.Provider value={info(set)}>
            <Page />
            <PromptBar />
          </PadContext.Provider>
        </ShellProvider>
      </DisplayProvider>,
    );
    const bar = screen.getByRole("navigation", { name: "Controller buttons" });
    expect(bar.getAttribute("data-set")).toBe(set);
    const first = bar.querySelector(".pad-glyph")!;
    expect(first.getAttribute("data-set")).toBe(set);
    expect(first.textContent).toBe(a);
    if (set === "playstation") expect(first.querySelector("svg")).not.toBeNull();
  });
});
