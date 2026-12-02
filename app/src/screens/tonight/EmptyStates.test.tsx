import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { ApiContext } from "../../api";
import { fixtureApi } from "../../api/fixture";
import type { MothApi } from "../../api/MothApi";
import type { DealsView } from "../../bindings/DealsView";
import type { NowView } from "../../bindings/NowView";
import { ToastProvider } from "../../components/Toast";
import { layoutFor } from "../../shell/layout";
import { LayoutContext } from "../../shell/layoutContext";
import type { ShellApi } from "../../shell/context";
import { ShellProvider } from "../../shell/ShellProvider";
import { NowCard } from "./NowCard";
import { Prices } from "./Prices";
import { Radar } from "./Radar";
import { ShellProbe } from "./ShellProbe";

type Setup = { stores: boolean; phone?: boolean };

let width = 1280;
afterEach(() => {
  width = 1280;
});

async function apiWith({ stores, phone = false }: Setup): Promise<MothApi> {
  width = phone ? 390 : 1280;
  const api = fixtureApi();
  const settings = await api.getSettingsView();
  const rows = settings.stores.rows.map((r) => ({ ...r, connected: stores }));
  return {
    ...api,
    getSettingsView: () => Promise.resolve({ ...settings, stores: { ...settings.stores, rows } }),
    getPlatformHints: () => Promise.resolve({ deck: false, game_mode: false, on_battery: null, phone }),
  } as MothApi;
}

function shown(api: MothApi, children: React.ReactNode) {
  let shell: ShellApi | null = null;
  render(
    <ApiContext.Provider value={api}>
      <ToastProvider>
        <LayoutContext.Provider value={layoutFor(width)}>
          <ShellProvider initialScreen="tonight" captureKeys={false}>
            <ShellProbe onShell={(s) => (shell = s)} />
            {children}
          </ShellProvider>
        </LayoutContext.Provider>
      </ToastProvider>
    </ApiContext.Provider>,
  );
  return () => shell!;
}

async function emptyRadar(api: MothApi) {
  const { radar } = await api.getTonightView();
  return { ...radar, items: [], more: [] };
}

const noGame: NowView = { state: "idle", game: null, since: null, source_label: null, played_secs: null, played_label: null, last_played_ago: null, elsewhere: null };
const nowActions = { onOpen() {}, onPlay() {}, onStop() {}, onTogglePause() {}, onSwap() {}, onDiscard() {}, onLog() {} };

describe("Empty Wishlist", () => {
  it("shows the empty state for a radar with nothing on it and sends a desktop without stores to Stores", async () => {
    const api = await apiWith({ stores: false });
    const radar = await emptyRadar(api);
    const shell = shown(api, <Radar radar={radar} onOpen={() => {}} onAdd={() => {}} onAlert={() => {}} onAll={() => {}} onWishlist={() => {}} onGoal={() => {}} />);
    expect(screen.getByText(/Wishlist games on Steam, GOG or Epic/)).toBeTruthy();
    fireEvent.click(await screen.findByRole("button", { name: "Connect a store" }));
    expect(shell().screen).toBe("settings");
    expect(shell().requestedTab("settings")).toBe("stores");
  });

  it("sends a phone without stores to Devices", async () => {
    const api = await apiWith({ stores: false, phone: true });
    const radar = await emptyRadar(api);
    const shell = shown(api, <Radar radar={radar} onOpen={() => {}} onAdd={() => {}} onAlert={() => {}} onAll={() => {}} onWishlist={() => {}} onGoal={() => {}} />);
    await waitFor(() => expect(screen.getByRole("button", { name: "Pair your computer" })).toBeTruthy());
    fireEvent.click(screen.getByRole("button", { name: "Pair your computer" }));
    expect(shell().requestedTab("settings")).toBe("devices");
  });

  it("shows the text only once a store is connected", async () => {
    const api = await apiWith({ stores: true });
    const radar = await emptyRadar(api);
    shown(api, <Radar radar={radar} onOpen={() => {}} onAdd={() => {}} onAlert={() => {}} onAll={() => {}} onWishlist={() => {}} onGoal={() => {}} />);
    expect(screen.getByText(/Wishlist games on Steam, GOG or Epic/)).toBeTruthy();
    await new Promise((r) => setTimeout(r, 20));
    expect(screen.queryByRole("button", { name: "Connect a store" })).toBeNull();
    expect(screen.queryByRole("button", { name: "Pair your computer" })).toBeNull();
    expect(screen.getByRole("button", { name: /Open wishlist/ })).toBeTruthy();
  });
});

describe("Empty Now card", () => {
  it("offers Open Library when a store is connected", async () => {
    const api = await apiWith({ stores: true });
    const shell = shown(api, <NowCard now={noGame} fetchedAt={0} actions={nowActions} />);
    fireEvent.click(await screen.findByRole("button", { name: "Open Library" }));
    expect(shell().screen).toBe("library");
  });

  it("asks to connect a store when none is connected", async () => {
    const api = await apiWith({ stores: false });
    const shell = shown(api, <NowCard now={noGame} fetchedAt={0} actions={nowActions} />);
    expect(await screen.findByText("Connect a store and your games show here.")).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Connect a store" }));
    expect(shell().requestedTab("settings")).toBe("stores");
  });

  it("asks a phone to pair a computer", async () => {
    const api = await apiWith({ stores: false, phone: true });
    const shell = shown(api, <NowCard now={noGame} fetchedAt={0} actions={nowActions} />);
    await waitFor(() => expect(screen.getByRole("button", { name: "Pair your computer" })).toBeTruthy());
    fireEvent.click(screen.getByRole("button", { name: "Pair your computer" }));
    expect(shell().requestedTab("settings")).toBe("devices");
  });
});

describe("Empty Deals", () => {
  const ready = async (api: MothApi): Promise<MothApi> => {
    const deals = await api.getDeals();
    return { ...api, getDeals: () => Promise.resolve<DealsView>({ ...deals, state: "ready", items: [], filters: [] }) } as MothApi;
  };

  it("says the wishlist is empty and opens it", async () => {
    const onWishlist = vi.fn();
    const api = await ready(await apiWith({ stores: true }));
    shown(api, <Prices onOpen={() => {}} onWishlist={onWishlist} wishlistEmpty />);
    const panel = await screen.findByRole("region", { name: "Deals" });
    await waitFor(() => expect(within(panel).getByText("Your wishlist is empty, so there is nothing to price yet.")).toBeTruthy());
    fireEvent.click(within(panel).getByRole("button", { name: "Open wishlist" }));
    expect(onWishlist).toHaveBeenCalled();
  });

  it("says nothing on the wishlist is out yet", async () => {
    const api = await ready(await apiWith({ stores: true }));
    shown(api, <Prices onOpen={() => {}} onWishlist={() => {}} />);
    expect(await screen.findByText("Nothing on your wishlist is out yet.")).toBeTruthy();
  });
});
