import { render, screen } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import { ApiContext, type MothApi } from "../api";
import { fixtureApi } from "../api/fixture";
import { ToastProvider } from "../components/Toast";
import { LiveProvider } from "./LiveProvider";
import { Shell } from "./Shell";
import { ShellProvider } from "./ShellProvider";
import type { Screen } from "./screens";

function renderShell(screenName: Screen) {
  const api: MothApi = { ...fixtureApi(), getLiveStatus: () => Promise.reject(new Error("No backend.")) };
  return render(
    <ApiContext.Provider value={api}>
      <ToastProvider>
        <ShellProvider initialScreen={screenName} captureKeys={false}>
          <LiveProvider>
            <Shell showSplash={false} layoutWidth={1200} />
          </LiveProvider>
        </ShellProvider>
      </ToastProvider>
    </ApiContext.Provider>,
  );
}

describe("Shell routing", () => {
  it("shows Tonight", async () => {
    renderShell("tonight");
    expect(await screen.findByRole("region", { name: "Queue" })).toBeInTheDocument();
  });

  it("shows the Library", async () => {
    renderShell("library");
    expect(await screen.findByRole("button", { name: "Pentiment" })).toBeInTheDocument();
  });

  it("shows the Year", async () => {
    renderShell("year");
    expect(await screen.findByRole("navigation", { name: "Stats sections" })).toBeInTheDocument();
  });

  it("shows a placeholder for Settings", () => {
    renderShell("settings");
    expect(screen.queryByRole("navigation", { name: "Stats sections" })).toBeNull();
    expect(screen.queryByRole("region", { name: "Hours a week" })).toBeNull();
    expect(screen.getByRole("main")).toBeInTheDocument();
  });
});
