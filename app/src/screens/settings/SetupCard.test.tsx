import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import { setupItems, type SetupInput } from "./setupItems";
import { SetupCard } from "./SetupCard";
import { peekSection, takeSection } from "./target";
import { ApiContext } from "../../api";
import { fixtureApi } from "../../api/fixture";
import { ShellContext, type ShellApi } from "../../shell/context";
import type { SettingsView } from "../../bindings/SettingsView";
import type { MothApi } from "../../api/MothApi";

const done: SetupInput = {
  phone: false,
  bannerShown: false,
  stores: [{ id: "steam", connected: true, key_field: { saved: true } as never }],
  devices: [{ label: "This device" }, { label: "" }],
  folderMissing: false,
  notifications: "granted",
  priceKeySaved: true,
};
const ids = (i: SetupInput) => setupItems(i).map((x) => x.id);

describe("setupItems", () => {
  it("is empty when everything is set up", () => expect(ids(done)).toEqual([]));
  it("lists each missing item in order", () => {
    const all: SetupInput = { ...done, stores: [{ id: "steam", connected: false, key_field: null }], devices: [{ label: "This device" }], folderMissing: true, notifications: "unasked", priceKeySaved: false };
    expect(ids(all)).toEqual(["store", "device", "folder", "notifications", "price-key"]);
    expect(setupItems(all).find((x) => x.id === "price-key")?.optional).toBe(true);
  });
  it("asks for the Steam key only when Steam is connected without one", () => {
    expect(ids({ ...done, stores: [{ id: "steam", connected: true, key_field: { saved: false } as never }] })).toEqual(["steam-key"]);
  });
  it("leaves denied notifications to the banner", () => {
    expect(ids({ ...done, notifications: "denied", bannerShown: true })).toEqual([]);
    expect(ids({ ...done, notifications: "unasked", bannerShown: true })).toEqual([]);
  });
  it("on a phone asks to pair a computer and skips stores and prices", () => {
    expect(ids({ ...done, phone: true, stores: [], devices: [{ label: "This device" }], priceKeySaved: false })).toEqual(["computer"]);
  });
  it("ignores values that have not loaded", () => {
    expect(ids({ ...done, folderMissing: null, notifications: null, priceKeySaved: null })).toEqual([]);
  });
});

async function view(patch: Partial<SettingsView>): Promise<SettingsView> {
  return { ...(await fixtureApi().getSettingsView()), ...patch };
}

function mount(v: SettingsView, api: Partial<MothApi>, go = vi.fn()) {
  const base = fixtureApi();
  const merged = { ...base, ...api } as MothApi;
  const shell = { go, revision: 0 } as unknown as ShellApi;
  render(
    <ApiContext.Provider value={merged}>
      <ShellContext.Provider value={shell}>
        <SetupCard view={v} onChanged={() => undefined} />
      </ShellContext.Provider>
    </ApiContext.Provider>,
  );
  return go;
}

describe("SetupCard", () => {
  it("renders nothing when nothing is missing", async () => {
    const v = await view({});
    const base = fixtureApi();
    const stores = { ...v.stores, rows: v.stores.rows.map((r) => (r.key_field ? { ...r, key_field: { ...r.key_field, saved: true } } : r)) };
    mount({ ...v, banner: null, stores, devices: { ...v.devices, rows: [...v.devices.rows, { id: "x", name: "Phone", icon: "phone", sub: "", label: "", inert: false, clock_hint: null }] } }, {
      getPermissionView: async (r) => ({ ...(await base.getPermissionView(r)), state: "granted" }),
      getPricesSetup: async () => ({ ...(await base.getPricesSetup()), key_saved: true }),
    });
    await new Promise((r) => setTimeout(r, 30));
    expect(Array.from(document.querySelectorAll("[data-setup]")).map((e) => e.getAttribute("data-setup"))).toEqual([]);
  });
  it("buttons open the right tab and section", async () => {
    const v = await view({});
    const stores = { ...v.stores, rows: v.stores.rows.map((r) => ({ ...r, connected: false })) };
    const go = mount({ ...v, stores }, { getPricesSetup: async () => ({ ...(await fixtureApi().getPricesSetup()), key_saved: false }) });
    await userEvent.click(await screen.findByRole("button", { name: "Connect a store" }));
    expect(go).toHaveBeenCalledWith("settings", { tab: "stores" });
    expect(peekSection()).toBe("stores");
    takeSection();
    await userEvent.click(await screen.findByRole("button", { name: "Add a price key" }));
    expect(go).toHaveBeenLastCalledWith("settings", { tab: "stores" });
    expect(takeSection()).toBe("prices");
    expect(screen.getByText("Optional")).toBeInTheDocument();
  });
});
