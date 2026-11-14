import { fireEvent, screen, within } from "@testing-library/react";
import { useState } from "react";
import { describe, expect, it, vi } from "vitest";
import { ListChoice, type ListOption } from "./ListChoice";
import { mountPad } from "./padHarness";

const OPTIONS: ListOption[] = [
  { value: "a", label: "Alpha" },
  { value: "b", label: "Beta", hint: "The second" },
  { value: "c", label: "Gamma", disabled: true },
  { value: "d", label: "Delta" },
];

function Host({ onPick }: { onPick: (v: string) => void }) {
  const [open, setOpen] = useState(false);
  return (
    <>
      <button onClick={() => setOpen(true)}>Open</button>
      {open && <ListChoice title="Pick one" options={OPTIONS} value="b" onPick={onPick} onClose={() => setOpen(false)} />}
    </>
  );
}

function open(onPick = vi.fn()) {
  const view = mountPad(<Host onPick={onPick} />);
  const opener = screen.getByRole("button", { name: "Open" });
  opener.focus();
  fireEvent.click(opener);
  return { ...view, onPick, opener };
}

describe("ListChoice", () => {
  it("opens with the current value marked and focused", () => {
    open();
    const list = screen.getByRole("listbox", { name: "Pick one" });
    const rows = within(list).getAllByRole("option");
    expect(rows.map((r) => r.getAttribute("aria-selected"))).toEqual(["false", "true", "false", "false"]);
    expect(rows[1]).toHaveFocus();
    expect(rows[1]!.querySelector(".pad-choice-mark")).not.toBeNull();
    expect(within(list).getByText("The second")).toBeInTheDocument();
  });

  it("down and up move between rows, skip a disabled one and stop at the ends", () => {
    const { press } = open();
    const rows = screen.getAllByRole("option");
    press("down");
    expect(rows[3]).toHaveFocus();
    press("down");
    expect(rows[3]).toHaveFocus();
    press("up");
    expect(rows[1]).toHaveFocus();
    press("up");
    expect(rows[0]).toHaveFocus();
    press("up");
    expect(rows[0]).toHaveFocus();
  });

  it("A picks the focused row, closes the list and returns focus to the opener", () => {
    const { press, onPick, opener } = open();
    press("down");
    press("a");
    expect(onPick).toHaveBeenCalledWith("d");
    expect(screen.queryByRole("listbox")).toBeNull();
    expect(opener).toHaveFocus();
  });

  it("B closes without picking and returns focus to the opener", () => {
    const { press, onPick, opener } = open();
    press("b");
    expect(screen.queryByRole("listbox")).toBeNull();
    expect(onPick).not.toHaveBeenCalled();
    expect(opener).toHaveFocus();
  });

  it("Menu does not open the command list over it", () => {
    const { press, shell } = open();
    press("menu");
    expect(shell.current!.palette.open).toBe(false);
    expect(screen.getByRole("listbox")).toBeInTheDocument();
  });

  it("is the top layer while open", () => {
    const { shell } = open();
    expect(shell.current!.keyCtx().topLayer).toBe("choice");
  });

  it("shows the choose, move and close prompts", () => {
    const { shell } = open();
    const own = shell.current!.prompts.snapshot();
    expect(own?.prompts.map((p) => p.label)).toEqual(["Choose", "Move", "Close"]);
  });
});
