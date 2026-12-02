import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import type { SessionItem } from "../../bindings/SessionItem";
import { Timeline } from "./Timeline";

const item = (id: number): SessionItem => ({ id, appid: "1", name: `G${id}`, start: "", end: "", minutes: 10, time_label: `t${id}`, length_label: "10m", device: "PC", device_icon: "desktop", kind: "manual", detail: "", edited: false, live: false });

describe("Timeline single flight", () => {
  it("a second merge click while the first is pending is ignored", async () => {
    const user = userEvent.setup();
    let release: (v: boolean) => void = () => {};
    const change = vi.fn(() => new Promise<boolean>((r) => (release = r)));
    render(<Timeline days={[{ date: "2026-10-01", label: "Today", total_label: "20m", items: [item(1), item(2)] } as never]} empty={null} change={change} onOpen={vi.fn()} />);
    await user.click(screen.getByLabelText("Pick G1 t1 to merge"));
    await user.click(screen.getByLabelText("Pick G2 t2 to merge"));
    const merge = screen.getByRole("button", { name: "Merge 2 sessions" });
    await user.click(merge);
    await user.click(merge);
    expect(change).toHaveBeenCalledTimes(1);
    release(true);
    await waitFor(() => expect(screen.queryByRole("button", { name: "Merge 2 sessions" })).toBeNull());
    expect(change).toHaveBeenCalledTimes(1);
  });

  it("forgets picked sessions that are no longer in the list", async () => {
    const user = userEvent.setup();
    const day = (items: SessionItem[]) => [{ date: "2026-10-01", label: "Today", total_label: "20m", items } as never];
    const { rerender } = render(<Timeline days={day([item(1), item(2)])} empty={null} change={vi.fn()} onOpen={vi.fn()} />);
    await user.click(screen.getByLabelText("Pick G1 t1 to merge"));
    await user.click(screen.getByLabelText("Pick G2 t2 to merge"));
    expect(screen.getByRole("button", { name: "Merge 2 sessions" })).toBeInTheDocument();
    rerender(<Timeline days={day([item(1)])} empty={null} change={vi.fn()} onOpen={vi.fn()} />);
    expect(screen.queryByRole("button", { name: /^Merge/ })).toBeNull();
  });
});
