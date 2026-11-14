import { describe, expect, it, vi } from "vitest";
import { KEY_TABLE, LAYER_ORDER, dispatchKey, isTyping, type KeyCtx } from "./keymap";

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
    tvTab: vi.fn(() => false),
    pad: vi.fn(() => false),
    go: vi.fn(),
    openLog: vi.fn(),
    openShortcuts: vi.fn(),
    ...over,
  };
}

function key(k: string, init: KeyboardEventInit = {}, target?: HTMLElement) {
  const e = new KeyboardEvent("keydown", { key: k, cancelable: true, bubbles: true, ...init });
  if (target) Object.defineProperty(e, "target", { value: target });
  return e;
}

describe("key table", () => {
  it("Ctrl+K and Cmd+K toggle the palette, even while typing", () => {
    const c = ctx();
    const input = document.createElement("input");
    expect(dispatchKey(key("k", { ctrlKey: true }, input), c)).toBe("palette-toggle");
    expect(dispatchKey(key("K", { metaKey: true }), c)).toBe("palette-toggle");
    expect(c.togglePalette).toHaveBeenCalledTimes(2);
  });

  it("Ctrl+K still works over popovers and the game card but waits for a modal dialog", () => {
    const over = ctx({ layerOpen: true, modalOpen: false, topLayer: "inbox" });
    expect(dispatchKey(key("k", { ctrlKey: true }), over)).toBe("palette-toggle");
    expect(over.togglePalette).toHaveBeenCalledOnce();
    const modal = ctx({ layerOpen: true, modalOpen: true, topLayer: "dialog" });
    expect(dispatchKey(key("k", { ctrlKey: true }), modal)).toBeNull();
    expect(modal.togglePalette).not.toHaveBeenCalled();
  });

  it("/ opens the palette unless typing or a modifier is held", () => {
    const c = ctx();
    expect(dispatchKey(key("/"), c)).toBe("palette-slash");
    expect(dispatchKey(key("/", {}, document.createElement("input")), c)).toBeNull();
    expect(dispatchKey(key("/", { ctrlKey: true }), c)).toBeNull();
    expect(c.openPalette).toHaveBeenCalledTimes(1);
    expect(dispatchKey(key("/"), ctx({ layerOpen: true }))).toBeNull();
  });

  it("Escape closes the topmost layer", () => {
    const c = ctx();
    dispatchKey(key("Escape"), c);
    expect(c.closeTopLayer).toHaveBeenCalled();
  });

  it("orders the Esc layers inbox, palette, log, swap, add, game, rewind, onboarding", () => {
    const seq = ["inbox", "palette", "log", "swap", "add", "game", "rewind", "onboarding"].map((l) => (LAYER_ORDER as ReadonlyArray<string>).indexOf(l));
    expect(seq.every((n) => n >= 0)).toBe(true);
    expect([...seq].sort((x, y) => x - y)).toEqual(seq);
  });

  it("palette open: arrows move, Enter runs, other keys are swallowed", () => {
    const c = ctx({ paletteOpen: true });
    const down = key("ArrowDown");
    expect(dispatchKey(down, c)).toBe("palette-down");
    expect(down.defaultPrevented).toBe(true);
    dispatchKey(key("ArrowUp"), c);
    dispatchKey(key("Enter"), c);
    expect(c.movePalette).toHaveBeenNthCalledWith(1, 1);
    expect(c.movePalette).toHaveBeenNthCalledWith(2, -1);
    expect(c.runPalette).toHaveBeenCalled();
    expect(dispatchKey(key("/"), c)).toBe("palette-swallow");
    expect(c.openPalette).not.toHaveBeenCalled();
  });

  it("Rewind keyboard keys map onto named actions", () => {
    const c = ctx({ rewindOpen: true });
    const cases: Array<[string, string, string]> = [
      ["ArrowRight", "rewind-next", "next"],
      ["PageDown", "rewind-next", "next"],
      ["ArrowLeft", "rewind-prev", "prev"],
      ["PageUp", "rewind-prev", "prev"],
      ["ArrowDown", "rewind-down", "down"],
      ["ArrowUp", "rewind-up", "up"],
      [" ", "rewind-pause", "pause"],
      ["x", "rewind-pause", "pause"],
      ["Enter", "rewind-select", "select"],
      ["Backspace", "rewind-back", "back"],
      ["]", "rewind-jump-forward", "jump-forward"],
      ["[", "rewind-jump-back", "jump-back"],
    ];
    for (const [k, id, action] of cases) {
      expect(dispatchKey(key(k), c)).toBe(id);
      expect(c.rewind).toHaveBeenLastCalledWith(action);
    }
  });

  it("Rewind: Space and Enter on a button stay with the button; Esc still closes", () => {
    const c = ctx({ rewindOpen: true });
    const button = document.createElement("button");
    expect(dispatchKey(key(" ", {}, button), c)).toBe("rewind-swallow");
    expect(dispatchKey(key("Enter", {}, button), c)).toBe("rewind-swallow");
    expect(c.rewind).not.toHaveBeenCalled();
    expect(dispatchKey(key("Escape"), c)).toBe("escape");
  });

  it("does nothing on plain keys", () => {
    expect(dispatchKey(key("a"), ctx())).toBeNull();
    expect(KEY_TABLE.map((b) => b.id)).toContain("palette-toggle");
  });

  it("Ctrl+1/2/3 and Ctrl+, switch screens, Ctrl+L logs missed time, ? lists the shortcuts", () => {
    const c = ctx();
    expect(dispatchKey(key("2", { ctrlKey: true }), c)).toBe("go-screen");
    expect(c.go).toHaveBeenLastCalledWith("library");
    dispatchKey(key(",", { metaKey: true }), c);
    expect(c.go).toHaveBeenLastCalledWith("settings");
    expect(dispatchKey(key("l", { ctrlKey: true }), c)).toBe("log-missed");
    expect(c.openLog).toHaveBeenCalledOnce();
    expect(dispatchKey(key("?", { shiftKey: true }), c)).toBe("shortcuts");
    expect(c.openShortcuts).toHaveBeenCalledOnce();
  });

  it("page shortcuts wait while a layer is open or a field has focus", () => {
    const open = ctx({ layerOpen: true });
    expect(dispatchKey(key("1", { ctrlKey: true }), open)).toBeNull();
    const c = ctx();
    expect(dispatchKey(key("?", {}, document.createElement("textarea")), c)).toBeNull();
    expect(c.openShortcuts).not.toHaveBeenCalled();
  });

  it("first run maps Enter to primary, Esc and Backspace to back, X to swap and PageDown to next, and leaves buttons and fields alone", () => {
    const c = ctx({ firstRunOpen: true });
    const button = document.createElement("button");
    const field = document.createElement("input");
    expect(dispatchKey(key("Enter"), c)).toBe("firstrun-primary");
    expect(dispatchKey(key("Enter", {}, button), c)).not.toBe("firstrun-primary");
    expect(dispatchKey(key("Escape"), c)).toBe("firstrun-back");
    expect(dispatchKey(key("Escape", {}, field), c)).toBe("firstrun-back");
    expect(dispatchKey(key("Backspace"), c)).toBe("firstrun-back");
    expect(dispatchKey(key("Backspace", {}, field), c)).not.toBe("firstrun-back");
    expect(dispatchKey(key("x"), c)).toBe("firstrun-swap");
    expect(dispatchKey(key("PageDown"), c)).toBe("firstrun-next");
    expect((c.firstRun as ReturnType<typeof vi.fn>).mock.calls.map((a) => a[0])).toEqual(["primary", "back", "back", "back", "swap", "next"]);
  });

  it("first run keys wait while a layer is open or first run is closed", () => {
    expect(dispatchKey(key("Enter"), ctx({ firstRunOpen: true, layerOpen: true }))).not.toBe("firstrun-primary");
    expect(dispatchKey(key("x"), ctx())).not.toBe("firstrun-swap");
    const closed = ctx();
    dispatchKey(key("Escape"), closed);
    expect(closed.closeTopLayer).toHaveBeenCalled();
  });

  describe("first run", () => {
    const globals: Array<[string, KeyboardEventInit]> = [
      ["k", { ctrlKey: true }],
      ["K", { metaKey: true }],
      ["/", {}],
      ["1", { ctrlKey: true }],
      ["2", { ctrlKey: true }],
      ["3", { ctrlKey: true }],
      [",", { ctrlKey: true }],
      ["l", { ctrlKey: true }],
      ["?", { shiftKey: true }],
    ];

    it("ignores every global shortcut while first run is open, with or without a dialog from it on top", () => {
      for (const layerOpen of [false, true]) {
        const c = ctx({ firstRunOpen: true, layerOpen });
        for (const [k, init] of globals) dispatchKey(key(k, init), c);
        expect(c.togglePalette).not.toHaveBeenCalled();
        expect(c.openPalette).not.toHaveBeenCalled();
        expect(c.go).not.toHaveBeenCalled();
        expect(c.openLog).not.toHaveBeenCalled();
        expect(c.openShortcuts).not.toHaveBeenCalled();
      }
    });

    it("still answers its own keys and lets a dialog from it handle Escape", () => {
      const c = ctx({ firstRunOpen: true });
      dispatchKey(key("Enter"), c);
      dispatchKey(key("PageDown"), c);
      dispatchKey(key("x"), c);
      expect((c.firstRun as ReturnType<typeof vi.fn>).mock.calls.map((a) => a[0])).toEqual(["primary", "next", "swap"]);
      const dialog = ctx({ firstRunOpen: true, layerOpen: true });
      dispatchKey(key("Escape"), dialog);
      expect(dialog.closeTopLayer).toHaveBeenCalledOnce();
    });

    it("does not swallow typing a slash into a field of a dialog opened from it", () => {
      const e = key("/", {}, document.createElement("input"));
      dispatchKey(e, ctx({ firstRunOpen: true, layerOpen: true }));
      expect(e.defaultPrevented).toBe(false);
    });

    it("gives the shortcuts back once first run is closed", () => {
      const c = ctx({ firstRunOpen: false });
      expect(dispatchKey(key("k", { ctrlKey: true }), c)).toBe("palette-toggle");
      expect(dispatchKey(key("/"), c)).toBe("palette-slash");
      expect(dispatchKey(key("2", { ctrlKey: true }), c)).toBe("go-screen");
      expect(dispatchKey(key("l", { ctrlKey: true }), c)).toBe("log-missed");
      expect(dispatchKey(key("?", { shiftKey: true }), c)).toBe("shortcuts");
    });
  });

  describe("typing detection", () => {
    const input = (type: string) => Object.assign(document.createElement("input"), { type });

    it("counts text-like fields as typing and radios, checkboxes and buttons as not", () => {
      for (const t of ["text", "search", "number", "datetime-local"]) expect(isTyping(input(t))).toBe(true);
      for (const t of ["checkbox", "radio", "button", "submit", "reset", "range", "color", "file", "image"]) expect(isTyping(input(t))).toBe(false);
      expect(isTyping(document.createElement("textarea"))).toBe(true);
      expect(isTyping(document.createElement("select"))).toBe(true);
    });

    it("Ctrl+1 works with a radio focused but not with a text input", () => {
      const c = ctx();
      expect(dispatchKey(key("1", { ctrlKey: true }, input("radio")), c)).toBe("go-screen");
      expect(dispatchKey(key("1", { ctrlKey: true }, input("text")), c)).toBeNull();
      expect(c.go).toHaveBeenCalledTimes(1);
    });

    it("Space and Enter on a focused checkbox or radio keep their native role in Rewind and first run", () => {
      const rewind = ctx({ rewindOpen: true });
      expect(dispatchKey(key(" ", {}, input("radio")), rewind)).toBe("rewind-swallow");
      expect(dispatchKey(key("Enter", {}, input("checkbox")), rewind)).toBe("rewind-swallow");
      const first = ctx({ firstRunOpen: true });
      expect(dispatchKey(key("Enter", {}, input("radio")), first)).not.toBe("firstrun-primary");
    });
  });
});
