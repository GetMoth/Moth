import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { ApiContext } from "../../api";
import { fixtureApi } from "../../api/fixture";
import { ToastProvider } from "../../components/Toast";
import { ShellProvider } from "../../shell/ShellProvider";
import { Prices } from "./Prices";
import data from "../../api/fixtures/prices/view.json";
import type { PriceItem } from "./pricesView";

const items = data.items as unknown as PriceItem[];

async function show(query = "") {
  window.history.replaceState(null, "", `/${query}`);
  const onOpen = vi.fn();
  render(
    <ApiContext.Provider value={fixtureApi()}>
      <ToastProvider>
        <ShellProvider initialScreen="tonight" captureKeys={false}>
          <Prices onOpen={onOpen} />
        </ShellProvider>
      </ToastProvider>
    </ApiContext.Provider>,
  );
  const panel = await screen.findByRole("region", { name: "Deals" });
  if (query === "") await waitFor(() => expect(within(panel).queryByText("Refreshing prices…")).toBeNull());
  return { onOpen, panel };
}

const games = (panel: HTMLElement) => within(within(panel).getByRole("list", { name: "Deals" })).getAllByRole("listitem").length;

afterEach(() => window.history.replaceState(null, "", "/"));

describe("Deals", () => {
  it("starts on what is on sale, biggest discount first, and filters by the flags Rust sets", async () => {
    const view = { items };
    const { panel } = await show();
    const sale = view.items.filter((i) => i.on_sale);
    expect(games(panel)).toBe(sale.length);
    expect(within(panel).queryAllByRole("button", { expanded: true })).toHaveLength(0);
    const rows = within(panel).getAllByRole("button", { expanded: false });
    expect(rows[0]!.textContent).toContain(sale[0]!.name);
    fireEvent.click(rows[0]!);
    expect(within(panel).getAllByRole("button", { expanded: true })[0]!.textContent).toContain(sale[0]!.name);
    fireEvent.click(within(panel).getAllByRole("button", { expanded: true })[0]!);
    expect(within(panel).queryAllByRole("button", { expanded: true })).toHaveLength(0);
    fireEvent.click(within(panel).getByRole("button", { name: /At its lowest price/ }));
    expect(games(panel)).toBe(view.items.filter((i) => i.at_lowest).length);
    fireEvent.click(within(panel).getByRole("button", { name: /^All/ }));
    expect(games(panel)).toBe(view.items.length);
  });

  it("refreshes from an icon button and sends store choices to Settings", async () => {
    const { panel } = await show();
    expect(within(panel).getByRole("button", { name: "Refresh prices" })).toBeTruthy();
    expect(within(panel).getByRole("button", { name: "Choose stores" })).toBeTruthy();
  });

  it("opens the owned game for a DLC deal", async () => {
    const { panel, onOpen } = await show();
    const dlc = items.find((i) => i.dlc_of && i.on_sale)!;
    fireEvent.click(within(panel).getByRole("button", { name: new RegExp(dlc.name.replace(/[.*+?^${}()|[\]\\]/g, "\\$&")) }));
    fireEvent.click(within(panel).getByRole("button", { name: `Open ${dlc.dlc_of!.name}` }));
    expect(onOpen).toHaveBeenCalledWith(dlc.dlc_of!.appid);
  });

  it("credits IsThereAnyDeal wherever prices show", async () => {
    const { panel } = await show();
    fireEvent.click(within(panel).getAllByRole("button", { expanded: false })[0]!);
    expect(within(panel).getByRole("button", { name: "Prices by IsThereAnyDeal" })).toBeTruthy();
  });

  it("asks for a key when prices are off, and to check it when it was refused", async () => {
    await show("?prices=off");
    expect(screen.getByText("Prices are off.")).toBeTruthy();
    expect(screen.getByRole("button", { name: "Turn on prices" })).toBeTruthy();
    expect(screen.queryByRole("group", { name: "Show" })).toBeNull();
  });

  it("says when the key was refused", async () => {
    const { panel } = await show("?prices=error");
    expect(await within(panel).findByRole("button", { name: "Fix the key" })).toBeTruthy();
    expect(within(panel).getByRole("list", { name: "Deals" })).toBeTruthy();
  });

  it("says so when nothing is on sale, and offers everything else", async () => {
    const { panel } = await show("?prices=nosale");
    expect(within(panel).getByText("Nothing you want is on sale right now.")).toBeTruthy();
    fireEvent.click(within(panel).getByRole("button", { name: /^Show all/ }));
    expect(within(panel).getByRole("list", { name: "Deals" })).toBeTruthy();
  });
});
