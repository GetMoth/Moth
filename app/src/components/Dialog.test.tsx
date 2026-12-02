import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { useState } from "react";
import { describe, expect, it, vi } from "vitest";
import { Dialog } from "./Dialog";

function Harness({ onClose }: { onClose: () => void }) {
  const [open, setOpen] = useState(false);
  return (
    <>
      <button onClick={() => setOpen(true)}>Open</button>
      {open && (
        <Dialog title="Fix hours" onClose={() => { onClose(); setOpen(false); }}>
          <input aria-label="Hours" />
          <button>Save</button>
        </Dialog>
      )}
    </>
  );
}

describe("Dialog", () => {
  it("answers Escape only in the newest of two stacked dialogs", async () => {
    const user = userEvent.setup();
    const outer = vi.fn();
    const inner = vi.fn();
    render(
      <>
        <Dialog title="Outer" onClose={outer} />
        <Dialog title="Inner" onClose={inner} />
      </>,
    );
    await user.keyboard("{Escape}");
    expect(inner).toHaveBeenCalledTimes(1);
    expect(outer).not.toHaveBeenCalled();
  });

  it("is a labelled modal dialog", async () => {
    const user = userEvent.setup();
    render(<Harness onClose={() => undefined} />);
    await user.click(screen.getByText("Open"));
    const d = screen.getByRole("dialog", { name: "Fix hours" });
    expect(d).toHaveAttribute("aria-modal", "true");
  });

  it("moves focus in, traps Tab, and closes on Escape returning focus", async () => {
    const onClose = vi.fn();
    const user = userEvent.setup();
    render(<Harness onClose={onClose} />);
    const opener = screen.getByText("Open");
    await user.click(opener);
    const hours = screen.getByLabelText("Hours");
    const save = screen.getByText("Save");
    expect(hours).toHaveFocus();
    await user.tab();
    expect(save).toHaveFocus();
    await user.tab();
    expect(hours).toHaveFocus();
    await user.tab({ shift: true });
    expect(save).toHaveFocus();
    await user.keyboard("{Escape}");
    expect(onClose).toHaveBeenCalledTimes(1);
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(opener).toHaveFocus();
  });

  it("closes when the backdrop is pressed", async () => {
    const onClose = vi.fn();
    const user = userEvent.setup();
    render(<Harness onClose={onClose} />);
    await user.click(screen.getByText("Open"));
    await user.pointer({ keys: "[MouseLeft]", target: document.querySelector(".dialog-backdrop")! });
    expect(onClose).toHaveBeenCalled();
  });

  it("keeps the focus a child asked for with autoFocus", () => {
    render(
      <Dialog title="Remove" onClose={() => undefined}>
        <button>Remove</button>
        <button autoFocus>Cancel</button>
      </Dialog>,
    );
    expect(screen.getByRole("button", { name: "Cancel" })).toHaveFocus();
  });
});
