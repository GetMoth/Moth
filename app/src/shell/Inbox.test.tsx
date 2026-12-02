import { render, screen } from "@testing-library/react";
import { describe, expect, it } from "vitest";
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
