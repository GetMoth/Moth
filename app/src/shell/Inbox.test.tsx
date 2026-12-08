import { render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { InboxPanel } from "./Inbox";
import type { InboxItem } from "./context";

describe("InboxPanel", () => {
  it("shows every item, in order, beyond the sixth", () => {
    const items: InboxItem[] = Array.from({ length: 8 }, (_, i) => ({ id: `i${i}`, kind: "k", icon: "bell", title: `title ${i}`, actions: [] }));
    render(<InboxPanel items={items} />);
    expect([...document.querySelectorAll(".m-inbox-title")].map((e) => e.textContent)).toEqual(items.map((x) => x.title));
    expect(screen.getByText("title 7")).toBeInTheDocument();
  });
});

describe("InboxPanel rows", () => {
  it("lists each problem of a grouped item with its own fix button", async () => {
    const { default: userEvent } = await import("@testing-library/user-event");
    const pick = vi.fn();
    const item: InboxItem = {
      id: "sync-problems",
      kind: "Sync",
      icon: "warning-circle",
      title: "Last sync had 2 problems",
      sub: "Today, 21:04 · stays here until a sync goes through",
      actions: [],
      rows: [
        { id: "a", chip: "Couldn't reach", label: "Folder", text: "The sync folder isn't reachable.", action: { id: "pick_folder", label: "Choose the folder again", run: pick } },
        { id: "b", chip: "Couldn't reach", label: "Network", text: "It runs an older Moth. Update Moth on that device.", action: null },
      ],
    };
    render(<InboxPanel items={[item]} />);
    expect(screen.getByText("Last sync had 2 problems")).toBeInTheDocument();
    expect(screen.getAllByRole("button", { name: "Choose the folder again" })).toHaveLength(1);
    await userEvent.click(screen.getByRole("button", { name: "Choose the folder again" }));
    expect(pick).toHaveBeenCalledTimes(1);
  });
});
