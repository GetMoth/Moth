import { act, render } from "@testing-library/react";
import { useEffect, useRef, type ReactNode } from "react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { useFocusTrap } from "../components/useFocusTrap";
import { DisplayProvider } from "../shell/DisplayProvider";
import { useLayer, useShell, type ShellApi } from "../shell/context";
import { ShellProvider } from "../shell/ShellProvider";
import { PadProvider } from "./PadProvider";
import { usePad, type PadInfo } from "./padContext";
import type { PadSource } from "./padSource";
import { BUTTON_INDEX, type PadButton, type PadSnapshot } from "./padState";

const XBOX = "Xbox 360 Controller (STANDARD GAMEPAD Vendor: 045e Product: 028e)";

function fakeSource() {
  let down: PadButton[] = [];
  let count = 0;
  let onCount: (n: number) => void = () => {};
  const read = vi.fn((): PadSnapshot[] =>
    count === 0
      ? []
      : [{ index: 0, id: XBOX, mapping: "standard", axes: [0, 0, 0, 0], buttons: Array.from({ length: 17 }, (_, i) => ({ pressed: down.includes(BUTTON_INDEX[i]!), value: 0 })) }],
  );
  const watch = vi.fn((cb: (n: number) => void) => {
    onCount = cb;
    return () => {};
  });
  const source: PadSource = { read, watch };
  return {
    source,
    read,
    watch,
    connect: () => {
      count = 1;
      act(() => onCount(1));
      act(() => void vi.advanceTimersByTime(48));
    },
    disconnect: () => {
      count = 0;
      act(() => onCount(0));
    },
    hold: (...b: PadButton[]) => {
      down = b;
    },
  };
}

const seen: { shell?: ShellApi; info?: PadInfo } = {};
function Probe() {
  const s = useShell();
  const i = usePad();
  useEffect(() => {
    seen.shell = s;
    seen.info = i;
  });
  return null;
}
const shell = () => seen.shell!;
const info = () => seen.info!;

function mount(source: PadSource, tv = true, children: ReactNode = null) {
  return render(
    <DisplayProvider search={tv ? "?tv=1" : ""} ua="x" deck={false}>
      <ShellProvider initialScreen="library">
        <PadProvider source={source}>
          <Probe />
          <div className="m-shell">
            <button id="one">one</button>
            <button id="two">two</button>
          </div>
          {children}
        </PadProvider>
      </ShellProvider>
    </DisplayProvider>,
  );
}

const frames = (n = 2) => act(() => void vi.advanceTimersByTime(16 * n));
function tap(f: ReturnType<typeof fakeSource>, ...b: PadButton[]) {
  f.hold(...b);
  frames();
  f.hold();
  frames();
}
const input = () => document.documentElement.getAttribute("data-input");
const moveMouse = () => act(() => {
    const e = new MouseEvent("pointermove", { bubbles: true });
    Object.defineProperties(e, { movementX: { value: 4 }, movementY: { value: 2 } });
    window.dispatchEvent(e);
  });

let focus = true;
beforeEach(() => {
  vi.useFakeTimers();
  focus = true;
  vi.spyOn(document, "hasFocus").mockImplementation(() => focus);
  document.documentElement.removeAttribute("data-tv");
});
afterEach(() => {
  vi.useRealTimers();
  vi.restoreAllMocks();
});

describe("inert off TV", () => {
  it("adds no attribute, listeners or polling", () => {
    const f = fakeSource();
    mount(f.source, false);
    expect(f.watch).not.toHaveBeenCalled();
    f.connect();
    frames(5);
    expect(f.read).not.toHaveBeenCalled();
    expect(input()).toBeNull();
    expect(info()).toMatchObject({ active: false, connected: false, lastInput: "pointer" });
  });
});

describe("on TV", () => {
  it("starts in pad mode, follows a connected pad and its glyphs", () => {
    const f = fakeSource();
    mount(f.source);
    expect(input()).toBe("pad");
    expect(info()).toMatchObject({ active: true, connected: false, lastInput: "pad" });
    f.connect();
    expect(info()).toMatchObject({ connected: true, glyphs: "xbox" });
    f.disconnect();
    expect(info().connected).toBe(false);
  });

  it("removes the attribute on unmount", () => {
    const f = fakeSource();
    const { unmount } = mount(f.source);
    unmount();
    expect(input()).toBeNull();
  });

  it("A clicks the focused element", () => {
    const f = fakeSource();
    mount(f.source);
    f.connect();
    const click = vi.fn();
    const one = document.getElementById("one")!;
    one.addEventListener("click", click);
    one.focus();
    tap(f, "a");
    expect(click).toHaveBeenCalledTimes(1);
  });

  it("does not poll while the window lacks focus, and swallows what was held when it returns", () => {
    const f = fakeSource();
    mount(f.source);
    f.connect();
    const one = document.getElementById("one")!;
    const click = vi.fn();
    one.addEventListener("click", click);
    one.focus();
    focus = false;
    f.read.mockClear();
    f.hold("a");
    frames(10);
    expect(f.read).not.toHaveBeenCalled();
    focus = true;
    frames(3);
    f.hold();
    frames(2);
    expect(click).not.toHaveBeenCalled();
    tap(f, "a");
    expect(click).toHaveBeenCalledTimes(1);
  });

  it("stops the loop at the last disconnect", () => {
    const f = fakeSource();
    mount(f.source);
    f.connect();
    frames(2);
    f.disconnect();
    f.read.mockClear();
    frames(10);
    expect(f.read).not.toHaveBeenCalled();
  });
});

describe("mixed input", () => {
  it("goes to pointer on a mouse move and a real key, and back on any pad event", () => {
    const f = fakeSource();
    mount(f.source);
    f.connect();
    moveMouse();
    expect(input()).toBe("pointer");
    expect(info().lastInput).toBe("pointer");
    tap(f, "y");
    expect(input()).toBe("pad");
    act(() => void window.dispatchEvent(new KeyboardEvent("keydown", { key: "a", bubbles: true })));
    expect(input()).toBe("pointer");
  });

  it("ignores a stationary pointer event and pointer moves right after a pad press", () => {
    const f = fakeSource();
    mount(f.source);
    f.connect();
    act(() => void window.dispatchEvent(new MouseEvent("pointermove", { bubbles: true })));
    expect(input()).toBe("pad");
    f.hold("y");
    frames(1);
    moveMouse();
    expect(input()).toBe("pad");
    act(() => void vi.advanceTimersByTime(200));
    moveMouse();
    expect(input()).toBe("pointer");
  });

  it("the first pad press after the mouse refocuses the last focused element and does nothing else", () => {
    const f = fakeSource();
    mount(f.source);
    f.connect();
    const two = document.getElementById("two")!;
    const click = vi.fn();
    two.addEventListener("click", click);
    two.focus();
    (document.activeElement as HTMLElement).blur();
    act(() => void vi.advanceTimersByTime(200));
    moveMouse();
    expect(document.activeElement).toBe(document.body);
    tap(f, "a");
    expect(input()).toBe("pad");
    expect(document.activeElement).toBe(two);
    expect(click).not.toHaveBeenCalled();
    tap(f, "a");
    expect(click).toHaveBeenCalledTimes(1);
  });

  it("falls back to the page's start target when the remembered element is gone", () => {
    const f = fakeSource();
    mount(f.source);
    f.connect();
    const gone = document.createElement("button");
    document.body.append(gone);
    gone.focus();
    gone.remove();
    act(() => void vi.advanceTimersByTime(200));
    moveMouse();
    tap(f, "y");
    expect(document.activeElement).toBe(document.getElementById("one"));
  });
});

describe("routing", () => {
  function Trapped({ onClose }: { onClose: () => void }) {
    const ref = useRef<HTMLDivElement>(null);
    useLayer("log", true, onClose);
    useFocusTrap(ref, onClose);
    return (
      <div ref={ref} role="dialog">
        <button id="inside">inside</button>
      </div>
    );
  }

  it("B closes the top layer exactly once, through the focus trap", () => {
    const f = fakeSource();
    const close = vi.fn();
    mount(f.source, true, <Trapped onClose={close} />);
    f.connect();
    tap(f, "b");
    expect(close).toHaveBeenCalledTimes(1);
  });

  it("B closes a layer with no trap through the key map", () => {
    const f = fakeSource();
    const close = vi.fn();
    function Bare() {
      useLayer("log", true, close);
      return null;
    }
    mount(f.source, true, <Bare />);
    f.connect();
    tap(f, "b");
    expect(close).toHaveBeenCalledTimes(1);
  });

  it("a button held while a layer opens stays silent until released", () => {
    const f = fakeSource();
    const close = vi.fn();
    function Late({ open }: { open: boolean }) {
      useLayer("log", open, close);
      return null;
    }
    const { rerender } = mount(f.source, true, <Late open={false} />);
    f.connect();
    f.hold("b");
    frames(1);
    close.mockClear();
    rerender(
      <DisplayProvider search="?tv=1" ua="x" deck={false}>
        <ShellProvider initialScreen="library">
          <PadProvider source={f.source}>
            <Probe />
            <Late open />
          </PadProvider>
        </ShellProvider>
      </DisplayProvider>,
    );
    f.hold();
    frames(3);
    expect(close).not.toHaveBeenCalled();
  });

  it("Rewind gets the pad before the page; first run too when no dialog is over it", () => {
    const f = fakeSource();
    const act1 = vi.fn();
    const first = vi.fn();
    function Layers() {
      const s = useShell();
      useLayer("rewind", true, () => {});
      s.rewind.setController({ act: act1 });
      s.firstRun.setController({ act: first });
      return null;
    }
    mount(f.source, true, <Layers />);
    f.connect();
    tap(f, "a");
    expect(act1).toHaveBeenCalledWith("select");
    expect(first).not.toHaveBeenCalled();
  });

  it("LB and RB change page, LT and RT reach the page's tab handler", () => {
    const f = fakeSource();
    mount(f.source);
    f.connect();
    const tabs = vi.fn();
    act(() => void shell().tvTabs.register(tabs));
    tap(f, "rb");
    expect(shell().screen).toBe("year");
    tap(f, "lb");
    expect(shell().screen).toBe("library");
    tap(f, "rt");
    expect(tabs).toHaveBeenCalledWith(1);
  });

  it("the D-pad moves focus inside the newest dialog only", () => {
    const f = fakeSource();
    mount(
      f.source,
      true,
      <>
        <div role="dialog" id="d1">
          <button id="a1">a1</button>
        </div>
        <div role="dialog" id="d2">
          <button id="b1">b1</button>
          <button id="b2">b2</button>
        </div>
      </>,
    );
    f.connect();
    const at = (id: string, x: number, y: number) => {
      document.getElementById(id)!.getBoundingClientRect = () => ({ left: x, top: y, width: 50, height: 20, right: x + 50, bottom: y + 20, x, y, toJSON: () => ({}) }) as DOMRect;
    };
    at("a1", 0, 0);
    at("b1", 0, 100);
    at("b2", 0, 200);
    document.getElementById("b1")!.focus();
    tap(f, "down");
    expect(document.activeElement?.id).toBe("b2");
    tap(f, "up");
    expect(document.activeElement?.id).toBe("b1");
  });
});
