import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { ApiContext } from "../../api";
import { fixtureApi } from "../../api/fixture";
import { ToastProvider } from "../../components/Toast";
import { CommandPalette } from "../../shell/CommandPalette";
import { useShell } from "../../shell/context";
import { ShellProvider } from "../../shell/ShellProvider";
import { renderApp } from "../../testApp";
import { Settings } from "./Settings";
import { forgetSettingsGroup } from "./target";

function PaletteWithScreen() {
  const { screen: cur } = useShell();
  return (
    <>
      <span data-testid="cur-screen">{cur}</span>
      {cur === "settings" ? <Settings /> : null}
      <CommandPalette />
    </>
  );
}

beforeEach(() => forgetSettingsGroup());
afterEach(() => forgetSettingsGroup());

describe("Settings search and Ctrl+K integration", () => {
  it("filters settings in Settings and jumps to the matching detail page", async () => {
    const user = userEvent.setup();
    renderApp("settings");
    const input = await screen.findByRole("searchbox", { name: "Search" });
    await user.type(input, "Playnite");
    const hit = await screen.findByRole("option", { name: /Import/i });
    await user.click(hit);
    expect(await screen.findByRole("heading", { level: 2, name: "Back up, export or import" })).toBeTruthy();
  });

  it("finds Settings entries from CommandPalette (Ctrl+K) and opens that Settings page", async () => {
    const user = userEvent.setup();
    const api = fixtureApi();
    render(
      <ApiContext.Provider value={api}>
        <ToastProvider>
          <ShellProvider initialScreen="tonight" captureKeys={false}>
            <PaletteWithScreen />
          </ShellProvider>
        </ToastProvider>
      </ApiContext.Provider>,
    );
    const input = screen.getByRole("combobox", { name: "Search games and actions" });
    await user.type(input, "Playnite");
    const option = await screen.findByRole("option", { name: /Import/i });
    await user.click(option);
    await waitFor(() => expect(screen.getByTestId("cur-screen").textContent).toBe("settings"));
    expect(await screen.findByRole("heading", { level: 2, name: "Back up, export or import" })).toBeTruthy();
  });
});
