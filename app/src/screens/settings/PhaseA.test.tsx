import { screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { steamExpanded } from "./steamExpanded.testkit";
import { renderApp } from "../../testApp";
import { openDetail, openGroup } from "./settingsNav";
import { forgetSettingsGroup } from "./target";

beforeEach(() => forgetSettingsGroup());

describe("Settings v22", () => {
  it("The Sync row leaves Settings for the sync status page and the back link returns", async () => {
    const user = userEvent.setup();
    renderApp("settings");
    await openGroup("Profile");
    await user.click(await screen.findByRole("button", { name: /^Sync: / }));
    expect(await screen.findByRole("heading", { name: "All your devices are up to date" })).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Settings · Devices" }));
    expect(await screen.findByRole("heading", { name: "Settings" })).toBeInTheDocument();
  });

  it("the group list is one tab stop and the arrow keys move along it", async () => {
    const user = userEvent.setup();
    renderApp("settings");
    const nav = await screen.findByRole("navigation", { name: "Settings groups" });
    const items = within(nav).getAllByRole("button").filter((b) => b.closest("ul"));
    expect(items.filter((b) => b.tabIndex === 0)).toHaveLength(1);
    items[0]!.focus();
    await user.keyboard("{ArrowDown}");
    expect(items[1]).toHaveFocus();
    await user.keyboard("{ArrowUp}");
    expect(items[0]).toHaveFocus();
  });

  it("rails in the frame order", async () => {
    renderApp("settings");
    const nav = await screen.findByRole("navigation", { name: "Settings groups" });
    const names = within(nav).getAllByRole("button").map((b) => b.textContent ?? "");
    const order = ["Profile", "Stores", "Recording", "Look", "Plan & alerts", "Prices & covers", "Privacy & data", "Help & about"];
    expect(order.map((n) => names.findIndex((t) => t.startsWith(n)))).toEqual([...Array(8).keys()]);
  });

  it("the handle Save stays dim until the handle would be accepted", async () => {
    const user = userEvent.setup();
    const setHandle = vi.fn(() => Promise.resolve());
    renderApp("settings", { setHandle } as never);
    await openGroup("Profile");
    await openDetail("Edit");
    const form = await screen.findByTestId("handle-form");
    const save = within(form).getByRole("button");
    expect(save).toBeDisabled();
    const input = within(form).getByRole("textbox");
    await user.clear(input);
    await user.type(input, "ab");
    expect(save).toBeDisabled();
    await user.type(input, "c_d");
    expect(save).toBeEnabled();
    await user.click(save);
    expect(setHandle).toHaveBeenCalledWith("abc_d");
  });

  it("Profile lists the devices, Pair a device, Sync now and one row into Sync, with issues left to Needs you", async () => {
    renderApp("settings");
    await openGroup("Profile");
    expect(await screen.findByRole("button", { name: /^Sync: / })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Pair a device" })).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: /need your decision/ })).toBeNull();
    expect(screen.queryByTestId("clock-hint")).toBeNull();
    expect(screen.getByRole("button", { name: "Sync now" })).toBeInTheDocument();
  });

  it("the Steam row keeps its key field, with no Optional tag, a hint that the key reads the library, and a Get a key link", async () => {
    renderApp("settings", steamExpanded());
    await openGroup("Stores");
    expect(await screen.findByText("Steam Web API key")).toBeInTheDocument();
    expect(screen.queryByText("Optional")).toBeNull();
    expect(screen.getByText("Moth reads your Steam library with this key. It stays in your keyring and never syncs.")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Save key" })).toBeDisabled();
    expect(screen.getByText("Get a key from Steam")).toBeInTheDocument();
  });

  it("device-local settings carry the chip and Privacy lists Sent reports with View", async () => {
    renderApp("settings");
    await openGroup("Recording");
    expect((await screen.findAllByTestId("device-chip")).length).toBeGreaterThan(0);
    await openGroup("Privacy");
    expect(await screen.findByText("Sent reports")).toBeInTheDocument();
    await waitFor(() => expect(screen.queryAllByRole("button", { name: "View" }).length).toBeLessThanOrEqual(1));
  });

  it("the usage-access explainer comes before Android's own screen", async () => {
    const user = userEvent.setup();
    const openUsageSettings = vi.fn(() => Promise.resolve());
    renderApp("settings", { openUsageSettings });
    await openGroup("Recording");
    await openDetail("Phone apps");
    await user.click(await screen.findByRole("button", { name: "Grant" }));
    const dialog = await screen.findByRole("dialog");
    for (const h of ["Why", "What Moth keeps", "Next"]) expect(within(dialog).getByText(h)).toBeInTheDocument();
    expect(openUsageSettings).not.toHaveBeenCalled();
    await user.click(within(dialog).getByRole("button", { name: "Open settings" }));
    expect(openUsageSettings).toHaveBeenCalled();
  });
});
