import { fireEvent, render, screen, within } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { mountPad } from "../pad/padHarness";
import { Select } from "./Input";

const OPTIONS = [
  { value: "pc", label: "PC" },
  { value: "deck", label: "Steam Deck" },
  { value: "switch", label: "Switch" },
];

describe("Select", () => {
  it("is the native select on the desktop, with the same DOM as before", () => {
    const { container } = render(<Select label="Played on" value="pc" onChange={() => {}} options={OPTIONS} />);
    expect(container.innerHTML).toBe(
      '<div class="field m-field"><label for="' +
        container.querySelector("select")!.id +
        '">Played on</label><select id="' +
        container.querySelector("select")!.id +
        '" class="input">' +
        '<option value="pc">PC</option><option value="deck">Steam Deck</option><option value="switch">Switch</option></select></div>',
    );
  });

  it("becomes a button that opens a ListChoice in TV mode, and answers onChange with the value", () => {
    const onChange = vi.fn();
    const { press } = mountPad(<Select label="Played on" value="pc" onChange={(e) => onChange(e.target.value)} options={OPTIONS} />);
    expect(document.querySelector("select")).toBeNull();
    const trigger = screen.getByRole("button", { name: "Played on" });
    expect(trigger).toHaveTextContent("PC");
    trigger.focus();
    fireEvent.click(trigger);
    const list = screen.getByRole("listbox", { name: "Played on" });
    expect(within(list).getByRole("option", { name: "PC" })).toHaveAttribute("aria-selected", "true");
    press("down");
    press("a");
    expect(onChange).toHaveBeenCalledWith("deck");
    expect(trigger).toHaveFocus();
  });
});
