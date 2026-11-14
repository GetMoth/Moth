import { act, render, screen } from "@testing-library/react";
import { useRef, useState, type MutableRefObject } from "react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { DisplayProvider } from "../shell/DisplayProvider";
import type { ShellApi } from "../shell/context";
import { ShellProbe } from "../screens/tonight/ShellProbe";
import { ShellProvider } from "../shell/ShellProvider";
import { Keyboard } from "./Keyboard";
import { forgetLastKey } from "./keyboardMemory";
import { dispatchPad } from "./padActions";
import type { PadButton } from "./padState";
import { useKeyboardFor } from "./useKeyboardFor";

beforeEach(forgetLastKey);
afterEach(() => {
  document.documentElement.removeAttribute("data-input");
});

function Host({ onShell, onSubmit, onClose, start = "" }: { onShell: (api: ShellApi) => void; onSubmit: () => void; onClose?: () => void; start?: string }) {
  const [value, setValue] = useState(start);
  return (
    <>
      <output aria-label="text">{value}</output>
      <Keyboard value={value} onChange={setValue} onSubmit={onSubmit} onClose={onClose} autoFocus />
      <ShellProbe onShell={onShell} />
    </>
  );
}

function mount(props: { onSubmit?: () => void; onClose?: () => void; start?: string } = {}) {
  const shell: MutableRefObject<ShellApi | null> = { current: null };
  const onSubmit = props.onSubmit ?? vi.fn();
  render(
    <DisplayProvider search="?tv=1" ua="x" deck={false}>
      <ShellProvider initialScreen="library" captureKeys={false}>
        <Host onShell={(api) => (shell.current = api)} onSubmit={onSubmit} onClose={props.onClose} start={props.start} />
      </ShellProvider>
    </DisplayProvider>,
  );
  const press = (button: PadButton) => act(() => void dispatchPad({ type: "button", pad: 0, button, kind: "press" }, { ctx: () => shell.current!.keyCtx(), doc: document }));
  return { press, onSubmit, text: () => screen.getByLabelText("text").textContent, key: () => (document.activeElement as HTMLElement).dataset.key };
}

describe("Keyboard", () => {
  it("opens with focus on a key and A types the focused one", () => {
    const k = mount();
    expect(k.key()).toBe("q");
    k.press("a");
    expect(k.text()).toBe("q");
    k.press("right");
    k.press("a");
    expect(k.text()).toBe("qw");
  });

  it("walks the grid with the D-pad: down is the row below, up from the top row is left to the page", () => {
    const k = mount();
    k.press("down");
    expect(k.key()).toBe("a");
    k.press("down");
    k.press("down");
    k.press("down");
    expect(k.key()).toBe("space");
    k.press("right");
    expect(k.key()).toBe("delete");
    k.press("up");
    expect(k.key()).toBe("n");
    k.press("up");
    k.press("up");
    k.press("up");
    expect(k.key()).toBe("6");
    k.press("up");
    expect(k.key()).toBe("6");
  });

  it("Y is a space, X deletes, and typing continues after both", () => {
    const k = mount({ start: "hol" });
    k.press("a");
    k.press("y");
    k.press("a");
    expect(k.text()).toBe("holq q");
    k.press("x");
    expect(k.text()).toBe("holq ");
    k.press("x");
    k.press("x");
    expect(k.text()).toBe("hol");
  });

  it("Menu and the Show results key submit, B closes", () => {
    const onClose = vi.fn();
    const k = mount({ onClose });
    k.press("menu");
    expect(k.onSubmit).toHaveBeenCalledTimes(1);
    k.press("down");
    k.press("down");
    k.press("down");
    k.press("down");
    k.press("right");
    k.press("right");
    k.press("right");
    expect(k.key()).toBe("submit");
    k.press("a");
    expect(k.onSubmit).toHaveBeenCalledTimes(2);
    k.press("b");
    expect(onClose).toHaveBeenCalledTimes(1);
  });

  it("comes back on the key that was last used", () => {
    const first = mount();
    first.press("right");
    first.press("right");
    expect(first.key()).toBe("e");
    document.body.innerHTML = "";
    const again = mount();
    expect(again.key()).toBe("e");
  });

  it("takes the arrow keys of a real keyboard the same way", () => {
    const k = mount();
    act(() => {
      document.activeElement!.dispatchEvent(new KeyboardEvent("keydown", { key: "ArrowRight", bubbles: true, cancelable: true }));
    });
    expect(k.key()).toBe("w");
  });
});

describe("useKeyboardFor", () => {
  function Field() {
    const input = useRef<HTMLInputElement>(null);
    const [name, setName] = useState("Sh");
    const keys = useKeyboardFor(input);
    return (
      <>
        <input ref={input} aria-label="Shelf name" value={name} onChange={(e) => setName(e.target.value)} inputMode="none" />
        <Keyboard {...keys} onSubmit={() => undefined} autoFocus />
      </>
    );
  }

  it("types into an ordinary controlled input through its own onChange", () => {
    render(
      <DisplayProvider search="?tv=1" ua="x" deck={false}>
        <ShellProvider initialScreen="library" captureKeys={false}>
          <Field />
        </ShellProvider>
      </DisplayProvider>,
    );
    act(() => screen.getByRole("button", { name: "o" }).click());
    act(() => screen.getByRole("button", { name: "Delete" }).click());
    act(() => screen.getByRole("button", { name: "t" }).click());
    expect(screen.getByLabelText("Shelf name")).toHaveValue("Sht");
    act(() => screen.getByRole("button", { name: "Clear" }).click());
    expect(screen.getByLabelText("Shelf name")).toHaveValue("");
  });
});
