import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { useState } from "react";
import { describe, expect, it, vi } from "vitest";
import { Switch } from "./Switch";

function Harness({ spy }: { spy?: (v: boolean) => void }) {
  const [on, setOn] = useState(false);
  return <Switch label="Goals" checked={on} onChange={(v) => { spy?.(v); setOn(v); }} />;
}

describe("Switch", () => {
  it("toggles aria-checked on click and keyboard", async () => {
    const spy = vi.fn();
    const user = userEvent.setup();
    render(<Harness spy={spy} />);
    const sw = screen.getByRole("switch", { name: "Goals" });
    expect(sw).toHaveAttribute("aria-checked", "false");
    await user.click(sw);
    expect(sw).toHaveAttribute("aria-checked", "true");
    await user.keyboard("{Enter}");
    expect(sw).toHaveAttribute("aria-checked", "false");
    expect(spy.mock.calls).toEqual([[true], [false]]);
  });

  it("does nothing when disabled", async () => {
    const onChange = vi.fn();
    render(<Switch label="Locked" checked={false} onChange={onChange} disabled />);
    await userEvent.setup().click(screen.getByRole("switch"));
    expect(onChange).not.toHaveBeenCalled();
  });
});
