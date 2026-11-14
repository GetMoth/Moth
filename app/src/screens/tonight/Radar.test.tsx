import { fireEvent, render, screen, within } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import type { RadarItem } from "../../bindings/RadarItem";
import { ApiContext } from "../../api";
import { fixtureApi } from "../../api/fixture";
import { ToastProvider } from "../../components/Toast";
import { ShellProvider } from "../../shell/ShellProvider";
import { Radar } from "./Radar";

describe("Radar", () => {
  it("names the game a DLC belongs to and opens that game instead of offering an alert", async () => {
    const api = fixtureApi();
    const { radar } = await api.getTonightView();
    const glow = { brightness: 1, saturate: 1, ring: "none", pool: 0, pull: 0.5, moths: [] } as unknown as RadarItem["glow"];
    const dlc: RadarItem = {
      appid: "d1",
      name: "Expansion",
      glow,
      date: "2027-03-12",
      day_of_month: 12,
      month: "MAR",
      out: false,
      days_until: 30,
      when: "In 30 days",
      line: "",
      in_up_next: false,
      alert: false,
      dlc_of: { appid: "p1", name: "Parent" },
    };
    const onOpen = vi.fn();
    const onAlert = vi.fn();
    const onGoal = vi.fn();
    render(
      <ApiContext.Provider value={api}>
        <ToastProvider>
          <ShellProvider initialScreen="tonight" captureKeys={false}>
            <Radar radar={{ ...radar, items: [dlc] }} onOpen={onOpen} onAdd={() => {}} onAlert={onAlert} onAll={() => {}} onWishlist={() => {}} onGoal={onGoal} />
          </ShellProvider>
        </ToastProvider>
      </ApiContext.Provider>,
    );
    expect(screen.getByText("DLC for Parent")).toBeTruthy();
    expect(screen.queryByRole("button", { name: /Alert me/ })).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "Open game" }));
    expect(onOpen).toHaveBeenCalledWith("p1");
    expect(onAlert).not.toHaveBeenCalled();
    fireEvent.click(screen.getByRole("button", { name: "Set a goal" }));
    expect(onGoal).toHaveBeenCalledWith("p1", dlc);
  });

  it("lets any wishlist release be raced with any owned game, Up next first, found by search", async () => {
    const api = fixtureApi();
    const { radar } = await api.getTonightView();
    const { tiles } = await api.getLibraryView();
    const game = radar.items.find((i) => !i.out && !i.dlc_of);
    if (!game) throw new Error("fixture has no upcoming wishlist release");
    const owned = tiles.filter((g) => !g.wishlist && !g.hidden && !g.not_game);
    const queued = owned.filter((g) => g.up_next !== null).sort((a, b) => a.up_next! - b.up_next!);
    const other = owned.find((g) => g.up_next === null);
    if (!queued.length || !other) throw new Error("fixture needs queued and unqueued games");
    const onGoal = vi.fn();
    render(
      <ApiContext.Provider value={api}>
        <ToastProvider>
          <ShellProvider initialScreen="tonight" captureKeys={false}>
            <Radar radar={{ ...radar, items: [game] }} onOpen={() => {}} onAdd={() => {}} onAlert={() => {}} onAll={() => {}} onWishlist={() => {}} onGoal={onGoal} />
          </ShellProvider>
        </ToastProvider>
      </ApiContext.Provider>,
    );
    fireEvent.click(screen.getByRole("button", { name: "Set a goal" }));
    const list = await screen.findByRole("listbox", { name: "Your games" });
    await within(list).findByRole("group", { name: "Library" });
    const upNext = within(within(list).getByRole("group", { name: "Up next" })).getAllByRole("option");
    expect(upNext.map((o) => o.querySelector(".tn-gp-name")?.textContent)).toEqual(queued.map((g) => g.name));
    fireEvent.change(screen.getByRole("searchbox", { name: "Search your games" }), { target: { value: other.name } });
    fireEvent.click(within(list).getByRole("option", { name: new RegExp(other.name.replace(/[.*+?^${}()|[\]\\]/g, "\\$&")) }));
    expect(onGoal).toHaveBeenCalledWith(other.appid, game);
    expect(screen.queryByRole("listbox", { name: "Your games" })).toBeNull();
  });
});
