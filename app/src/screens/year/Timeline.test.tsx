import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import type { SessionItem } from "../../bindings/SessionItem";
import { Timeline } from "./Timeline";

const item = (id: number): SessionItem => ({ id, appid: "1", name: `G${id}`, start: "", end: "", minutes: 10, time_label: `t${id}`, length_label: "10m", device: "PC", device_icon: "desktop", kind: "manual", detail: "", edited: false, recovered: false, clock_off: null, live: false });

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
    merge.blur();
    release(true);
    await waitFor(() => expect(screen.queryByRole("button", { name: "Merge 2 sessions" })).toBeNull());
    expect(change).toHaveBeenCalledTimes(1);
    await waitFor(() => expect(document.activeElement).toBe(screen.getByLabelText("Pick G1 t1 to merge")));
  });

  it("Clear from the keyboard puts focus back on the first picked session, not the page", async () => {
    const user = userEvent.setup();
    render(<Timeline days={[{ date: "2026-10-01", label: "Today", total_label: "20m", items: [item(1), item(2), item(3)] } as never]} empty={null} change={vi.fn()} onOpen={vi.fn()} />);
    await user.click(screen.getByLabelText("Pick G2 t2 to merge"));
    await user.click(screen.getByLabelText("Pick G3 t3 to merge"));
    screen.getByRole("button", { name: "Clear" }).focus();
    await user.keyboard("{Enter}");
    expect(screen.queryByRole("button", { name: "Clear" })).toBeNull();
    expect(document.activeElement).toBe(screen.getByLabelText("Pick G2 t2 to merge"));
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

  it("labels a session whose clocks disagreed, words it neutrally, and keeps its times on request", async () => {
    const user = userEvent.setup();
    const change = vi.fn(() => Promise.resolve(true));
    const ahead = { ...item(1), kind: "auto", recovered: true, clock_off: { device: "Steam Deck", minutes: 125, seen_by: "Desktop" } };
    const legacy = { ...item(2), kind: "auto", clock_off: { device: "Pixel", minutes: 40 } };
    render(<Timeline days={[{ date: "2026-10-01", label: "Today", total_label: "20m", items: [ahead, legacy, item(3)] } as never]} empty={null} change={change} onOpen={vi.fn()} />);
    expect(screen.getByRole("button", { name: "Recovered after a crash" })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Typed by hand" })).toBeInTheDocument();
    const buttons = screen.getAllByRole("button", { name: "Clock looked wrong" });
    await user.click(buttons[0]!);
    expect(screen.getByText("The clocks on Steam Deck and Desktop were about 2 hours apart when this synced, so these times may be off.")).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Keep these times" }));
    expect(change).toHaveBeenCalledWith({ action: "keep_times", id: 1 });
    await user.click(buttons[1]!);
    expect(screen.getByText("The clock on Pixel and another device were about 40 minutes apart when this synced, so these times may be off.")).toBeInTheDocument();
  });
});
