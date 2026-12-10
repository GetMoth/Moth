import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";
import { Input } from "../components/Input";
import { Tabs } from "../components/Tabs";
import { renderApp } from "../testApp";
import { dispatchKey } from "./keymap";

afterEach(() => document.documentElement.removeAttribute("dir"));

describe("UX audit", () => {
  it("leaves keys to an input method that is composing", () => {
    const run = vi.fn();
    const table = [{ id: "x", match: () => true, run }];
    expect(dispatchKey(new KeyboardEvent("keydown", { key: "Enter", isComposing: true }), {} as never, table)).toBeNull();
    expect(run).not.toHaveBeenCalled();
  });

  it("keeps the caller's description next to the field hint", () => {
    render(<Input id="f" label="Name" hint="Hint" aria-describedby="other" />);
    expect(screen.getByRole("textbox", { name: "Name" })).toHaveAttribute("aria-describedby", "f-hint other");
  });

  it("mirrors the tab arrows right to left", () => {
    document.documentElement.dir = "rtl";
    const onChange = vi.fn();
    render(<Tabs variant="sheet" label="T" value="a" onChange={onChange} items={[{ id: "a", label: "A" }, { id: "b", label: "B" }, { id: "c", label: "C" }]} />);
    fireEvent.keyDown(screen.getByRole("tab", { name: "A" }), { key: "ArrowLeft" });
    expect(onChange).toHaveBeenCalledWith("b");
  });

  it("gives focus back to the bell when the inbox closes", async () => {
    renderApp("tonight");
    const user = userEvent.setup();
    const bell = await waitFor(() => {
      const el = document.querySelector<HTMLButtonElement>(".m-bell");
      expect(el).not.toBeNull();
      return el!;
    });
    await user.click(bell);
    await user.keyboard("{Escape}");
    await waitFor(() => expect(bell).toHaveFocus());
  });
});
