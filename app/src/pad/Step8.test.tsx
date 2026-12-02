// @ts-expect-error the project has no node types; vitest runs in node
import { readFileSync, readdirSync } from "node:fs";
import { act, screen, waitFor } from "@testing-library/react";
import { useState } from "react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { Dialog } from "../components/Dialog";
import { PlainInput, PlainTextarea } from "../components/Input";
import { renderApp } from "../testApp";
import { dispatchPad, type PadEnv } from "./padActions";
import { mountPad } from "./padHarness";
import { firstRunPrompts, promptsFor } from "./prompts";
import type { KeyCtx } from "../shell/keymap";

const labels = (list: ReadonlyArray<{ button: string; label: string }>) => list.map((p) => `${p.button}:${p.label}`);

afterEach(() => document.documentElement.removeAttribute("data-input"));

describe("a plain dialog is a layer on a TV", () => {
  it("the shell sees a dialog layer while it is open, and not once it closes", () => {
    const { shell } = mountPad(<Dialog title="Hello" onClose={() => {}}>body</Dialog>);
    expect(shell.current!.keyCtx().topLayer).toBe("dialog");
    expect(shell.current!.keyCtx().layerOpen).toBe(true);
  });

  it("two plain dialogs keep one layer until both are gone", () => {
    let set: (a: boolean, b: boolean) => void = () => {};
    function Both() {
      const [[a, b], setBoth] = useState([true, true]);
      set = (x, y) => setBoth([x, y]);
      return (
        <>
          {a && <Dialog title="A" onClose={() => {}} />}
          {b && <Dialog title="B" onClose={() => {}} />}
        </>
      );
    }
    const m = mountPad(<Both />);
    expect(m.shell.current!.keyCtx().topLayer).toBe("dialog");
    act(() => set(true, false));
    expect(m.shell.current!.keyCtx().topLayer).toBe("dialog");
    act(() => set(false, false));
    expect(m.shell.current!.keyCtx().topLayer).toBeNull();
  });

  it("the prompt list for it is Choose, Move, Cancel", () => {
    expect(labels(promptsFor("dialog"))).toEqual(["a:Choose", "dpad:Move", "b:Cancel"]);
  });

  it("on the desktop a dialog holds the layer too, so global shortcuts step aside", () => {
    const { shell } = mountPad(<Dialog title="Hello" onClose={() => {}} />, { tv: false });
    expect(shell.current!.keyCtx().layerOpen).toBe(true);
  });
});

describe("prompts added in step 8", () => {
  it("first run: A, X on First three, the D-pad, B and RB only where they exist", () => {
    expect(labels(firstRunPrompts("hello", { back: false, next: true }))).toEqual(["a:Choose", "dpad:Move", "rb:Next"]);
    expect(labels(firstRunPrompts("stores", { back: true, next: true }))).toEqual(["a:Connect", "x:Pair a device", "y:Skip for now", "dpad:Move", "b:Back"]);
    expect(labels(firstRunPrompts("stores", { back: false, next: true }))).toEqual(["a:Connect", "x:Pair a device", "y:Skip for now", "dpad:Move"]);
    expect(labels(firstRunPrompts("first_three", { back: true, next: false }))).toEqual(["a:Choose", "x:Swap pick", "dpad:Move", "b:Back"]);
  });

  it("Rewind on a chapter with a list says A brings a title to the lead", () => {
    expect(labels(promptsFor("rewind", { list: true }))[0]).toBe("a:Show first");
    expect(labels(promptsFor("rewind"))[0]).toBe("a:Next");
  });

  it("the keyboard says what Menu does where it is not a search", () => {
    expect(labels(promptsFor("keyboard"))).toContain("menu:Show results");
    expect(labels(promptsFor("keyboard", { submit: "Done" }))).toContain("menu:Done");
  });
});

describe("text fields open the keyboard on a pad", () => {
  it("A on a plain input opens it, and the desktop click does not", async () => {
    const m = mountPad(<PlainInput aria-label="Shelf" defaultValue="" />);
    const field = screen.getByLabelText("Shelf");
    field.focus();
    act(() => field.click());
    expect(screen.queryByRole("dialog", { name: "Shelf" })).toBeNull();
    document.documentElement.setAttribute("data-input", "pad");
    m.press("a");
    expect(await screen.findByRole("dialog", { name: "Shelf" })).toBeInTheDocument();
  });

  it("a textarea does the same, titled by its keyboard title", async () => {
    const m = mountPad(<PlainTextarea aria-label="Notes" keyboardTitle="What happened" />);
    screen.getByLabelText("Notes").focus();
    document.documentElement.setAttribute("data-input", "pad");
    m.press("a");
    expect(await screen.findByRole("dialog", { name: "What happened" })).toBeInTheDocument();
  });

  it("without TV mode the bare elements are untouched", () => {
    mountPad(<PlainInput aria-label="Shelf" />, { tv: false });
    expect(screen.getByLabelText("Shelf")).not.toHaveAttribute("inputmode");
  });
});

describe("first run: A on a text field presses it", () => {
  it("clicks the field instead of asking the screen for a primary action", () => {
    const input = document.createElement("input");
    document.body.append(input);
    input.focus();
    const click = vi.spyOn(input, "click");
    const primary = vi.fn();
    const ctx = { firstRunOpen: true, layerOpen: false, firstRun: primary } as unknown as KeyCtx;
    const env: PadEnv = { ctx: () => ctx, doc: document };
    expect(dispatchPad({ type: "button", pad: 0, button: "a", kind: "press" }, env)).toBe("firstrun-primary");
    expect(click).toHaveBeenCalled();
    expect(primary).not.toHaveBeenCalled();
    input.remove();
  });
});

describe("first run: A on a radio presses it", () => {
  it("clicks the focused radio instead of the screen's primary action", () => {
    const radio = document.createElement("input");
    radio.type = "radio";
    document.body.append(radio);
    radio.focus();
    const click = vi.spyOn(radio, "click");
    const primary = vi.fn();
    const ctx = { firstRunOpen: true, layerOpen: false, firstRun: primary } as unknown as KeyCtx;
    const env: PadEnv = { ctx: () => ctx, doc: document };
    dispatchPad({ type: "button", pad: 0, button: "a", kind: "press" }, env);
    expect(click).toHaveBeenCalled();
    expect(primary).not.toHaveBeenCalled();
    radio.remove();
  });
});

describe("the desktop shows nothing of TV mode", () => {
  const TV_ONLY = [".tvbar", ".pad-bar", "[data-tv]", "[data-input]", ".pad-select", ".lbtv-cover", ".lbtv-panel", ".kb", ".cb-layer", ".pl-card", "[data-pad-skip]", "[data-focus-key]", "[data-pad-start]"];

  it.each(["tonight", "library", "year", "settings"] as const)("%s has no TV element, class or attribute", async (screenName) => {
    const { container } = renderApp(screenName);
    await waitFor(() => expect(container.querySelector(".m-main")?.textContent?.length ?? 0).toBeGreaterThan(20));
    expect(document.documentElement.getAttribute("data-tv")).toBeNull();
    for (const selector of TV_ONLY) expect(document.querySelector(selector), selector).toBeNull();
    expect(document.querySelector("header")).not.toBeNull();
  });
});

describe("tv-floor.css", () => {
  const join = (...parts: string[]) => parts.join("/");
  const root = join((import.meta as unknown as { dirname: string }).dirname, "..");
  const walk = (d: string): string[] => (readdirSync(d, { withFileTypes: true }) as Array<{ name: string; isDirectory: () => boolean }>).flatMap((e) => (e.isDirectory() ? walk(join(d, e.name)) : [join(d, e.name)]));
  const files = walk(root).filter((f) => /\.(css|tsx)$/.test(f) && !f.endsWith(".test.tsx"));
  const floor = String(readFileSync(join(root, "styles", "tv-floor.css"), "utf8"));
  const others = files.filter((f) => !f.endsWith("tv-floor.css")).map((f) => String(readFileSync(f, "utf8"))).join("\n");

  it("exists", () => {
    expect(floor.length).toBeGreaterThan(100);
  });

  it("every class it names exists in a stylesheet or component (a rename cannot leave it dead)", () => {
    const names = new Set(Array.from(floor.matchAll(/\.([a-z][a-z0-9-]*)/g), (m) => m[1]!));
    expect([...names].filter((n) => !others.includes(n))).toEqual([]);
  });

  it("every rule sits under html[data-tv] so the desktop never reads it", () => {
    const rules = floor.replace(/\/\*[\s\S]*?\*\//g, "").split("{").slice(0, -1).map((chunk) => chunk.split("}").pop()!.trim()).filter(Boolean);
    expect(rules.length).toBeGreaterThan(3);
    expect(rules.every((r) => r.startsWith('html[data-tv="1"]'))).toBe(true);
  });
});
