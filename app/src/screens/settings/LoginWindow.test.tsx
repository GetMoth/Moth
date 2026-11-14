import { screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { act } from "react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { StoreConnected } from "../../bindings/StoreConnected";
import type { MothApi } from "../../api";
import { renderApp, testApi } from "../../testApp";
import { forgetSettingsGroup } from "./target";

beforeEach(() => forgetSettingsGroup());

async function loginApi(extra: Partial<MothApi> = {}) {
  const base = testApi();
  await base.disconnectStore("gog");
  await base.disconnectStore("epic");
  let emit: (r: StoreConnected) => void = () => undefined;
  const storeLoginStart = vi.fn(() => Promise.resolve());
  const storeLoginCancel = vi.fn(() => Promise.resolve());
  const overrides: Partial<MothApi> = {
    getSettingsView: base.getSettingsView,
    connectStore: base.connectStore,
    storeLoginStart,
    storeLoginCancel,
    onStoreConnected: (cb) => {
      emit = cb;
      return () => undefined;
    },
    ...extra,
  };
  return { overrides, storeLoginStart, storeLoginCancel, emit: (r: StoreConnected) => act(() => emit(r)) };
}

async function connect(name: string) {
  const user = userEvent.setup();
  const row = (await screen.findByText(name, { selector: ".st-row-label" })).closest<HTMLElement>(".st-row")!;
  await user.click(within(row).getByRole("button", { name: "Connect" }));
  return { user, row };
}

describe("the store login window flow", () => {
  it("Connect on GOG starts the window and shows a waiting card with Cancel", async () => {
    const t = await loginApi();
    renderApp("settings", t.overrides);
    await connect("GOG");
    expect(t.storeLoginStart).toHaveBeenCalledWith("gog");
    expect(await screen.findByText("Waiting for GOG login…")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Cancel" })).toBeInTheDocument();
    expect(screen.queryByRole("dialog")).toBeNull();
  });

  it("Epic uses the same flow", async () => {
    const t = await loginApi();
    renderApp("settings", t.overrides);
    await connect("Epic");
    expect(t.storeLoginStart).toHaveBeenCalledWith("epic");
    expect(await screen.findByText("Waiting for Epic login…")).toBeInTheDocument();
  });

  it("store-connected refreshes the view and shows Rust's toast", async () => {
    const t = await loginApi();
    const { api } = renderApp("settings", t.overrides);
    await connect("GOG");
    await screen.findByText("Waiting for GOG login…");
    await api.connectStore("gog", "stand-in");
    await t.emit({ store: "gog", ok: true, message: "GOG connected." });
    expect(await screen.findByText("GOG connected.")).toBeInTheDocument();
    expect(screen.queryByText("Waiting for GOG login…")).toBeNull();
    const row = screen.getByText("GOG", { selector: ".st-row-label" }).closest<HTMLElement>(".st-row")!;
    expect(await within(row).findByRole("button", { name: "Disconnect" })).toBeInTheDocument();
  });

  it("a failure shows Rust's message and leaves GOG unconnected", async () => {
    const t = await loginApi();
    renderApp("settings", t.overrides);
    await connect("GOG");
    await screen.findByText("Waiting for GOG login…");
    await t.emit({ store: "gog", ok: false, message: "GOG sign-in failed: nope" });
    expect(await screen.findByText("GOG sign-in failed: nope")).toBeInTheDocument();
    expect(screen.queryByText("Waiting for GOG login…")).toBeNull();
    const row = screen.getByText("GOG", { selector: ".st-row-label" }).closest<HTMLElement>(".st-row")!;
    expect(within(row).queryByRole("button", { name: "Disconnect" })).toBeNull();
  });

  it("ignores another store's result", async () => {
    const t = await loginApi();
    renderApp("settings", t.overrides);
    await connect("GOG");
    await screen.findByText("Waiting for GOG login…");
    await t.emit({ store: "epic", ok: true, message: "Epic connected." });
    expect(screen.getByText("Waiting for GOG login…")).toBeInTheDocument();
  });

  it("Cancel closes the window call and the card", async () => {
    const t = await loginApi();
    renderApp("settings", t.overrides);
    const { user } = await connect("GOG");
    await user.click(await screen.findByRole("button", { name: "Cancel" }));
    expect(t.storeLoginCancel).toHaveBeenCalledTimes(1);
    expect(screen.queryByText("Waiting for GOG login…")).toBeNull();
  });

  it("the fallback link closes the window and opens the paste dialog", async () => {
    const t = await loginApi();
    const { api } = renderApp("settings", t.overrides);
    const connectStore = vi.spyOn(api, "connectStore");
    const { user } = await connect("GOG");
    await user.click(await screen.findByRole("button", { name: "Trouble signing in? Paste a code instead" }));
    expect(t.storeLoginCancel).toHaveBeenCalledTimes(1);
    const dialog = await screen.findByRole("dialog", { name: "Connect GOG" });
    await user.type(within(dialog).getByLabelText("Code"), "abc");
    await user.click(within(dialog).getByRole("button", { name: "Connect" }));
    expect(connectStore).toHaveBeenCalledWith("gog", "abc");
  });

  it("a start that fails toasts the reason and closes the card", async () => {
    const t = await loginApi({ storeLoginStart: () => Promise.reject(new Error("Finish or cancel the Epic sign-in first.")) });
    renderApp("settings", t.overrides);
    await connect("GOG");
    expect(await screen.findByText("Finish or cancel the Epic sign-in first.")).toBeInTheDocument();
    expect(screen.queryByText("Waiting for GOG login…")).toBeNull();
  });
});

describe("the store login window flow, leaving without Cancel", () => {
  it("a tile Cancel (the card unmounting while still waiting) closes the sign-in window", async () => {
    const t = await loginApi();
    const { unmount } = renderApp("settings", t.overrides);
    await connect("GOG");
    await screen.findByText("Waiting for GOG login…");
    expect(t.storeLoginCancel).not.toHaveBeenCalled();
    unmount();
    expect(t.storeLoginCancel).toHaveBeenCalledTimes(1);
  });

  it("after the window answered, closing does not cancel again", async () => {
    const t = await loginApi();
    const { unmount } = renderApp("settings", t.overrides);
    await connect("GOG");
    await screen.findByText("Waiting for GOG login…");
    await t.emit({ store: "gog", ok: false, message: "No luck." });
    unmount();
    expect(t.storeLoginCancel).not.toHaveBeenCalled();
  });
});
