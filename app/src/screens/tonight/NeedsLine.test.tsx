import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { inboxSig, ShellContext, type InboxItem, type ShellApi } from "../../shell/context";
import { Registry } from "../../shell/store";
import { NeedsLine } from "./NeedsLine";

function mount(items: InboxItem[]) {
  const reg = new Registry<InboxItem>(inboxSig);
  reg.set("t", items);
  const toggle = vi.fn();
  render(
    <ShellContext.Provider value={{ inboxItems: reg, inbox: { toggle } } as unknown as ShellApi}>
      <NeedsLine />
    </ShellContext.Provider>,
  );
  return toggle;
}

const need: InboxItem = { id: "a", kind: "K", icon: "bell", title: "T", actions: [] };

describe("NeedsLine", () => {
  it("is absent while nothing waits, and information alone does not count", () => {
    mount([{ ...need, info: true }]);
    expect(screen.queryByRole("button")).toBeNull();
  });

  it("says how many and opens the bell", () => {
    const toggle = mount([need, { ...need, id: "b" }]);
    fireEvent.click(screen.getByRole("button", { name: "2 things need you" }));
    expect(toggle).toHaveBeenCalled();
  });
});
