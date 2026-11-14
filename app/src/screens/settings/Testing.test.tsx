import { screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import { renderApp } from "../../testApp";

async function openHelp() {
  const nav = await screen.findByRole("navigation", { name: "Settings groups" });
  await userEvent.setup().click(within(nav).getByRole("button", { name: /^Help/ }));
}

describe("Settings → Help → Testing", () => {
  it("hides the label and Mark until the developer switch is on, then stamps and marks", async () => {
    const user = userEvent.setup();
    const markTest = vi.fn(() => Promise.resolve());
    const { api } = renderApp("settings", { markTest });
    const setTestLabel = vi.spyOn(api, "setTestLabel");
    await openHelp();
    const sw = await screen.findByRole("switch", { name: "Testing tools" });
    expect(sw).toHaveAttribute("aria-checked", "false");
    expect(screen.queryByLabelText("Current test")).toBeNull();
    await user.click(sw);
    await user.type(await screen.findByLabelText("Current test"), " W5 ");
    await user.click(screen.getByRole("button", { name: "Set" }));
    expect(setTestLabel).toHaveBeenCalledWith(" W5 ");
    await user.type(await screen.findByLabelText("Mark"), "froze");
    await user.click(screen.getAllByRole("button", { name: "Mark" })[0]!);
    expect(markTest).toHaveBeenCalledWith("froze");
  });

  it("saves the developer export with the titles switch as chosen", async () => {
    const user = userEvent.setup();
    const exportDeveloperBundle = vi.fn(() => Promise.resolve("Developer export saved to /tmp/x.zip."));
    renderApp("settings", { exportDeveloperBundle });
    await openHelp();
    await user.click(await screen.findByRole("switch", { name: "Testing tools" }));
    await user.click(await screen.findByRole("switch", { name: "Include game titles" }));
    await user.click(screen.getByRole("button", { name: "Save export" }));
    expect(exportDeveloperBundle).toHaveBeenCalledWith(false);
  });

  it("saving a test label keeps the titles switch as chosen", async () => {
    const user = userEvent.setup();
    renderApp("settings");
    await openHelp();
    await user.click(await screen.findByRole("switch", { name: "Testing tools" }));
    await user.click(await screen.findByRole("switch", { name: "Include game titles" }));
    await user.type(screen.getByLabelText("Current test"), "W5");
    await user.click(screen.getByRole("button", { name: "Set" }));
    await screen.findByRole("button", { name: /Clear/ });
    expect(screen.getByRole("switch", { name: "Include game titles" })).toHaveAttribute("aria-checked", "false");
  });

  it("shows the last device check and runs a new one with or without the online calls", async () => {
    const user = userEvent.setup();
    const { api } = renderApp("settings");
    const runSelfCheck = vi.spyOn(api, "runSelfCheck");
    await openHelp();
    expect(await screen.findByText("Database opens")).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Check with online checks" }));
    expect(runSelfCheck).toHaveBeenCalledWith(true);
    await user.click(screen.getByRole("button", { name: "Check" }));
    expect(runSelfCheck).toHaveBeenLastCalledWith(false);
  });
});
