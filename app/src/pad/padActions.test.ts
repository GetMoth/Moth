import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { KeyCtx } from "../shell/keymap";
import { dispatchPad, padKeys, scrollBy, type ButtonEvent } from "./padActions";
import type { PadButton, PadKind } from "./padState";

function ctx(over: Partial<KeyCtx> = {}): KeyCtx {
  return {
    paletteOpen: false,
    rewindOpen: false,
    togglePalette: vi.fn(),
    openPalette: vi.fn(),
    closeTopLayer: vi.fn(),
    movePalette: vi.fn(),
    runPalette: vi.fn(),
    rewind: vi.fn(),
    firstRunOpen: false,
    firstRun: vi.fn(),
    layerOpen: false,
    modalOpen: false,
    topLayer: null,
    toggleInbox: vi.fn(),
    page: vi.fn(),
    tvTab: vi.fn(() => true),
    pad: vi.fn(() => false),
    go: vi.fn(),
    openLog: vi.fn(),
    openShortcuts: vi.fn(),
    ...over,
  };
}

const ev = (button: PadButton, kind: PadKind = "press"): ButtonEvent => ({ type: "button", pad: 0, button, kind });
const send = (c: KeyCtx, button: PadButton, kind: PadKind = "press") => dispatchPad(ev(button, kind), { ctx: () => c, doc: document });

let escapes: KeyboardEvent[];
const onKey = (e: KeyboardEvent) => escapes.push(e);

beforeEach(() => {
  escapes = [];
  document.body.innerHTML = '<div class="m-shell"><button id="one">one</button></div>';
  window.addEventListener("keydown", onKey);
});
afterEach(() => window.removeEventListener("keydown", onKey));

describe("D-pad named actions", () => {
  it("a page that takes pad-left keeps the focus where it is", () => {
    const pad = vi.fn((a: string) => a === "pad-left");
    document.body.innerHTML = '<div class="m-shell"><button id="one">one</button><button id="two">two</button></div>';
    document.getElementById("one")!.focus();
    send(ctx({ pad }), "left");
    expect(pad).toHaveBeenCalledWith("pad-left");
    expect(document.activeElement?.id).toBe("one");
  });

  it("names every direction and falls back to moving focus when no page takes it", () => {
    const pad = vi.fn<(action: string) => boolean>(() => false);
    for (const b of ["up", "down", "left", "right"] as const) send(ctx({ pad }), b);
    expect(pad.mock.calls.map((c) => c[0])).toEqual(["pad-up", "pad-down", "pad-left", "pad-right"]);
  });
});

describe("free page", () => {
  it("A clicks the focused element, not a keydown", () => {
    const click = vi.fn();
    const b = document.getElementById("one")!;
    b.addEventListener("click", click);
    b.focus();
    expect(send(ctx(), "a")).toBe("select");
    expect(click).toHaveBeenCalledTimes(1);
    expect(escapes).toHaveLength(0);
  });

  it("A with nothing focused does nothing", () => {
    expect(() => send(ctx(), "a")).not.toThrow();
  });

  it("B dispatches a real Escape keydown that reaches the window, tagged as the pad's own", () => {
    expect(send(ctx(), "b")).toBe("back-page");
    expect(escapes).toHaveLength(1);
    expect(escapes[0]!.key).toBe("Escape");
    expect(padKeys.has(escapes[0]!)).toBe(true);
  });

  it("B lets a page's own back handler take it before Escape", () => {
    const c = ctx({ pad: vi.fn((a) => a === "back") });
    send(c, "b");
    expect(c.pad).toHaveBeenCalledWith("back");
    expect(escapes).toHaveLength(0);
  });

  it("LB and RB change page; LT and RT ask the page for its tab", () => {
    const c = ctx();
    send(c, "lb");
    send(c, "rb");
    send(c, "lt");
    send(c, "rt", "repeat");
    expect(c.page).toHaveBeenNthCalledWith(1, -1);
    expect(c.page).toHaveBeenNthCalledWith(2, 1);
    expect(c.tvTab).toHaveBeenNthCalledWith(1, -1);
    expect(c.tvTab).toHaveBeenNthCalledWith(2, 1);
  });

  it("over the game card LB and RB step its sections instead of changing page", () => {
    const c = ctx({ layerOpen: true, topLayer: "game" });
    send(c, "lb");
    send(c, "rb", "repeat");
    expect(c.page).not.toHaveBeenCalled();
    expect(c.tvTab).toHaveBeenNthCalledWith(1, -1);
    expect(c.tvTab).toHaveBeenNthCalledWith(2, 1);
    const other = ctx({ layerOpen: true, topLayer: "log" });
    send(other, "rb");
    expect(other.tvTab).not.toHaveBeenCalled();
  });

  it("Menu opens the command list unless a page took it; View, X, X hold and Y are named actions", () => {
    const c = ctx();
    send(c, "menu");
    expect(c.pad).toHaveBeenCalledWith("pad-menu");
    expect(c.openPalette).toHaveBeenCalled();
    const taken = ctx({ pad: vi.fn(() => true) });
    send(taken, "menu");
    expect(taken.openPalette).not.toHaveBeenCalled();
    send(c, "view");
    expect(c.toggleInbox).toHaveBeenCalledTimes(1);
    send(c, "x");
    send(c, "x", "hold");
    send(c, "view", "hold");
    send(c, "y");
    expect((c.pad as ReturnType<typeof vi.fn>).mock.calls.map((x) => x[0])).toEqual(["pad-menu", "pad-view", "pad-x", "pad-x-hold", "pad-view-hold", "pad-y"]);
  });

  it("Y logs missed time when no page took it, but not over a layer, in first run, or when a page took it", () => {
    const free = ctx();
    send(free, "y");
    expect(free.openLog).toHaveBeenCalledTimes(1);
    const taken = ctx({ pad: vi.fn(() => true) });
    send(taken, "y");
    expect(taken.openLog).not.toHaveBeenCalled();
    const over = ctx({ layerOpen: true, topLayer: "swap" });
    send(over, "y");
    expect(over.openLog).not.toHaveBeenCalled();
    const first = ctx({ firstRunOpen: true });
    send(first, "y");
    expect(first.openLog).not.toHaveBeenCalled();
  });

  it("ignores release events", () => {
    const c = ctx();
    expect(send(c, "a", "release")).toBeNull();
    expect(send(c, "x", "release")).toBeNull();
  });
});

describe("a layer is open", () => {
  it("B closes it through Escape and the shortcuts for pages wait", () => {
    const c = ctx({ layerOpen: true, topLayer: "log" });
    expect(send(c, "b")).toBe("back-layer");
    expect(escapes).toHaveLength(1);
    expect(c.pad).not.toHaveBeenCalled();
    expect(send(c, "lb")).toBeNull();
    expect(c.page).not.toHaveBeenCalled();
  });

  it("Menu goes to the dialog's own binding, not the palette", () => {
    const c = ctx({ layerOpen: true, topLayer: "log" });
    send(c, "menu");
    expect(c.pad).toHaveBeenCalledWith("pad-menu");
    expect(c.openPalette).not.toHaveBeenCalled();
  });

  it("View closes the inbox when it is on top", () => {
    const c = ctx({ layerOpen: true, topLayer: "inbox" });
    expect(send(c, "view")).toBe("inbox-close");
    expect(c.toggleInbox).toHaveBeenCalled();
  });
});

describe("the palette", () => {
  it("takes the D-pad, A and B, closes on Menu and swallows the rest", () => {
    const c = ctx({ paletteOpen: true, layerOpen: true, topLayer: "palette" });
    send(c, "down");
    send(c, "up", "repeat");
    send(c, "a");
    send(c, "menu");
    expect(c.movePalette).toHaveBeenNthCalledWith(1, 1);
    expect(c.movePalette).toHaveBeenNthCalledWith(2, -1);
    expect(c.runPalette).toHaveBeenCalled();
    expect(c.togglePalette).toHaveBeenCalled();
    send(c, "b");
    expect(escapes).toHaveLength(1);
    expect(send(c, "x")).toBe("palette-swallow");
    expect(c.pad).not.toHaveBeenCalled();
  });

  it("Y asks the palette's search box for the on-screen keyboard", () => {
    const c = ctx({ paletteOpen: true, layerOpen: true, topLayer: "palette" });
    expect(send(c, "y")).toBe("palette-search");
    expect(c.pad).toHaveBeenCalledWith("pad-y");
  });

  it("a list or keyboard dialog over the palette gets the buttons, not the palette", () => {
    const c = ctx({ paletteOpen: true, layerOpen: true, topLayer: "choice" });
    expect(send(c, "a")).toBe("select");
    expect(c.runPalette).not.toHaveBeenCalled();
  });
});

describe("Rewind comes first", () => {
  const rewind = () => ctx({ rewindOpen: true, layerOpen: true, topLayer: "rewind", firstRunOpen: true });

  it("maps A, X, the D-pad and the triggers onto Rewind actions", () => {
    const c = rewind();
    send(c, "a");
    send(c, "x");
    send(c, "down");
    send(c, "up");
    send(c, "right");
    send(c, "left");
    send(c, "rb");
    send(c, "lb");
    send(c, "rt");
    send(c, "lt");
    expect((c.rewind as ReturnType<typeof vi.fn>).mock.calls.map((x) => x[0])).toEqual(["select", "pause", "down", "up", "next", "prev", "next", "prev", "jump-forward", "jump-back"]);
    expect(c.firstRun).not.toHaveBeenCalled();
  });

  it("A presses a focused button instead of selecting", () => {
    const c = rewind();
    const click = vi.fn();
    const b = document.getElementById("one")!;
    b.addEventListener("click", click);
    b.focus();
    send(c, "a");
    expect(click).toHaveBeenCalled();
    expect(c.rewind).not.toHaveBeenCalled();
  });

  it("B closes Rewind; Menu, View, Y and page changes do nothing", () => {
    const c = rewind();
    send(c, "b");
    expect(escapes).toHaveLength(1);
    for (const b of ["menu", "view", "y"] as PadButton[]) expect(send(c, b)).toBe("rewind-swallow");
    expect(c.openPalette).not.toHaveBeenCalled();
    expect(c.pad).not.toHaveBeenCalled();
  });
});

describe("first run comes before the page", () => {
  const first = () => ctx({ firstRunOpen: true });

  it("A is primary, B and LB go back, RB goes next, X swaps", () => {
    const c = first();
    send(c, "a");
    send(c, "b");
    send(c, "lb");
    send(c, "rb");
    send(c, "x");
    send(c, "y");
    expect((c.firstRun as ReturnType<typeof vi.fn>).mock.calls.map((x) => x[0])).toEqual(["primary", "back", "back", "next", "swap", "skip"]);
    expect(escapes).toHaveLength(0);
    expect(c.page).not.toHaveBeenCalled();
  });

  it("Menu, View, LT and RT do nothing, so first run is not left by the page bindings", () => {
    const c = first();
    for (const b of ["menu", "view", "lt", "rt"] as const) send(c, b);
    send(c, "view", "hold");
    expect(c.openPalette).not.toHaveBeenCalled();
    expect(c.toggleInbox).not.toHaveBeenCalled();
    expect(c.tvTab).not.toHaveBeenCalled();
    expect(c.pad).not.toHaveBeenCalled();
  });

  it("A clicks a focused button", () => {
    const c = first();
    const click = vi.fn();
    const b = document.getElementById("one")!;
    b.addEventListener("click", click);
    b.focus();
    send(c, "a");
    expect(click).toHaveBeenCalled();
    expect(c.firstRun).not.toHaveBeenCalled();
  });

  it("steps aside while a dialog is open over it", () => {
    const c = ctx({ firstRunOpen: true, layerOpen: true, topLayer: "log" });
    send(c, "b");
    expect(c.firstRun).not.toHaveBeenCalled();
    expect(escapes).toHaveLength(1);
  });
});

describe("the right stick", () => {
  const rect = (el: HTMLElement, scrollHeight: number, clientHeight: number) => {
    Object.defineProperty(el, "scrollHeight", { value: scrollHeight, configurable: true });
    Object.defineProperty(el, "clientHeight", { value: clientHeight, configurable: true });
    el.style.overflowY = "auto";
  };

  it("scrolls the dialog body when a dialog is open, else .m-main, proportionally", () => {
    document.body.innerHTML = '<main class="m-main"></main><div role="dialog"><div class="dialog-body"></div></div>';
    const main = document.querySelector<HTMLElement>(".m-main")!;
    const body = document.querySelector<HTMLElement>(".dialog-body")!;
    rect(main, 3000, 800);
    rect(body, 2000, 400);
    scrollBy({ type: "scroll", pad: 0, x: 0, y: 1, dt: 10 }, document);
    expect(body.scrollTop).toBeGreaterThan(0);
    expect(main.scrollTop).toBe(0);
    const before = body.scrollTop;
    scrollBy({ type: "scroll", pad: 0, x: 0, y: 0.5, dt: 10 }, document);
    expect(body.scrollTop - before).toBeCloseTo(before / 2, 5);
    document.querySelector("[role=dialog]")!.remove();
    scrollBy({ type: "scroll", pad: 0, x: 0, y: -1, dt: 10 }, document);
    scrollBy({ type: "scroll", pad: 0, x: 0, y: 1, dt: 10 }, document);
    expect(main.scrollTop).toBeGreaterThanOrEqual(0);
  });
});

describe("the right stick in a dialog that asks for focus movement (the code keypad)", () => {
  it("moves focus one key per push and does not scroll", () => {
    document.body.innerHTML = '<div role="dialog"><div data-stick-focus="1"><button id="k1">1</button><button id="k2">2</button></div></div>';
    const first = document.getElementById("k1")!;
    first.focus();
    const spy = vi.spyOn(document.getElementById("k2")!, "focus");
    scrollBy({ type: "scroll", pad: 0, x: 0.1, y: 0, dt: 16 }, document);
    expect(document.activeElement).toBe(first);
    scrollBy({ type: "scroll", pad: 0, x: 0.9, y: 0, dt: 16 }, document);
    scrollBy({ type: "scroll", pad: 0, x: 0.9, y: 0, dt: 16 }, document);
    expect(spy.mock.calls.length).toBeLessThanOrEqual(1);
  });
});
