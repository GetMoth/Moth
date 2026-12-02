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
      stores: ["Steam"],
      year: "",
      added_text: "",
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
    expect(onGoal).toHaveBeenCalledWith(["p1"], dlc);
  });

  it("lets any wishlist release be raced with several unfinished games, the queue first, found by search", async () => {
    const api = fixtureApi();
    const { radar } = await api.getTonightView();
    const { tiles } = await api.getLibraryView();
    const game = radar.items.find((i) => !i.out && !i.dlc_of);
    if (!game) throw new Error("fixture has no upcoming wishlist release");
    const owned = tiles.filter((g) => !g.wishlist && !g.hidden && !g.not_game && !["finished", "dropped", "endless"].includes(g.status));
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
    const upNext = within(within(list).getByRole("group", { name: "Queue" })).getAllByRole("option");
    expect(upNext.map((o) => o.querySelector(".tn-gp-name")?.textContent)).toEqual(queued.map((g) => g.name));
    fireEvent.change(screen.getByRole("searchbox", { name: "Search your games" }), { target: { value: other.name } });
    fireEvent.click(within(list).getByRole("option", { name: new RegExp(other.name.replace(/[.*+?^${}()|[\]\\]/g, "\\$&")) }));
    fireEvent.change(screen.getByRole("searchbox", { name: "Search your games" }), { target: { value: "" } });
    const first = within(list).getAllByRole("option")[0];
    if (!first || !queued[0]) throw new Error("fixture needs a queued game");
    fireEvent.click(first);
    fireEvent.click(screen.getByRole("button", { name: "Set goals for 2 games" }));
    expect(onGoal).toHaveBeenCalledExactlyOnceWith([other.appid, queued[0]!.appid], game);
    expect(screen.queryByRole("listbox", { name: "Your games" })).toBeNull();
  });
  it("shows every wishlist game with its stores, sorted by release date, A to Z or date added in the order Rust gives", async () => {
    const api = fixtureApi();
    const { radar } = await api.getTonightView();
    const orders = (radar as typeof radar & { orders: Record<"release" | "name" | "added", string[]> }).orders;
    render(
      <ApiContext.Provider value={api}>
        <ToastProvider>
          <ShellProvider initialScreen="tonight" captureKeys={false}>
            <Radar radar={radar} onOpen={() => {}} onAdd={() => {}} onAlert={() => {}} onAll={() => {}} onWishlist={() => {}} onGoal={() => {}} />
          </ShellProvider>
        </ToastProvider>
      </ApiContext.Provider>,
    );
    const names = () => [...document.querySelectorAll(".tn-radar-list .tn-radar-name")].map((e) => e.textContent);
    const named = (ids: string[]) => ids.map((id) => radar.items.find((i) => i.appid === id)!.name);
    expect(names()).toEqual(named(orders.release));
    expect(screen.getAllByText("Steam · GOG").length).toBeGreaterThan(0);
    fireEvent.click(screen.getByRole("button", { name: "A to Z" }));
    expect(names()).toEqual(named(orders.name));
    fireEvent.click(screen.getByRole("button", { name: "Date added" }));
    expect(names()).toEqual(named(orders.added));
    expect(screen.getAllByText(/^Added /).length).toBe(radar.items.length);
  });
});
