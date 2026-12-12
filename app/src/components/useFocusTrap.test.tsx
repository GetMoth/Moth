import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { useRef } from "react";
import { describe, expect, it, vi } from "vitest";
import { useFocusTrap } from "./useFocusTrap";

function Trap({ name, onEscape, rank }: { name: string; onEscape: () => void; rank?: number }) {
  const ref = useRef<HTMLDivElement>(null);
  useFocusTrap(ref, onEscape, rank);
  return (
    <div ref={ref} tabIndex={-1}>
      <button type="button">{name}</button>
    </div>
  );
}

function Folded() {
  const ref = useRef<HTMLDivElement>(null);
  useFocusTrap(ref, () => {});
  return (
    <div ref={ref} tabIndex={-1}>
      <button type="button">first</button>
      <details>
        <summary>last</summary>
      </details>
    </div>
  );
}

describe("useFocusTrap", () => {
  it("wraps from a fold's summary at the end back to the first control, never to the page", async () => {
    const user = userEvent.setup();
    render(
      <>
        <button type="button">outside</button>
        <Folded />
      </>,
    );
    screen.getByText("last").focus();
    await user.tab();
    expect(document.activeElement).toBe(screen.getByRole("button", { name: "first" }));
    await user.tab({ shift: true });
    expect(document.activeElement).toBe(screen.getByText("last"));
  });

  it("the newest trap answers Escape", async () => {
    const user = userEvent.setup();
    const first = vi.fn();
    const second = vi.fn();
    render(
      <>
        <Trap name="a" onEscape={first} />
        <Trap name="b" onEscape={second} />
      </>,
    );
    await user.keyboard("{Escape}");
    expect(second).toHaveBeenCalledTimes(1);
    expect(first).not.toHaveBeenCalled();
  });

  it("a sheet that opens under an open dialog leaves Escape and focus with the dialog", async () => {
    const user = userEvent.setup();
    const dialog = vi.fn();
    const sheet = vi.fn();
    const view = render(<Trap name="dialog" onEscape={dialog} />);
    expect(screen.getByRole("button", { name: "dialog" })).toHaveFocus();
    view.rerender(
      <>
        <Trap name="dialog" onEscape={dialog} />
        <Trap name="sheet" onEscape={sheet} rank={0} />
      </>,
    );
    expect(screen.getByRole("button", { name: "dialog" })).toHaveFocus();
    await user.keyboard("{Escape}");
    expect(dialog).toHaveBeenCalledTimes(1);
    expect(sheet).not.toHaveBeenCalled();
  });

  it("closing a dialog that sits over a sheet hands focus to the sheet, and Escape once more closes the sheet", async () => {
    const user = userEvent.setup();
    const sheet = vi.fn();
    const both = (dialog: boolean) => [dialog && <Trap key="d" name="dialog" onEscape={vi.fn()} />, <Trap key="s" name="sheet" onEscape={sheet} rank={0} />];
    const view = render(<>{both(true)}</>);
    view.rerender(<>{both(false)}</>);
    expect(screen.getByRole("button", { name: "sheet" }).parentElement).toHaveFocus();
    await user.keyboard("{Escape}");
    expect(sheet).toHaveBeenCalledTimes(1);
  });
});
