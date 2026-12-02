import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";
import App, { type AppProps } from "./App";
import { liveLine } from "./live";
import { ApiContext, type MothApi } from "./api";
import { unavailableApi } from "./api/unavailable";
import type { LiveStatus } from "./bindings/LiveStatus";
import { ToastProvider } from "./components/Toast";

const idle: LiveStatus = { alive: true, open_sessions: [], live: null, elsewhere: null, detection_paused_until: null };
const recording: LiveStatus = {
  alive: true,
  open_sessions: [{ appid: "1", name: "Hades", start: "" }],
  live: { appid: "1", name: "Hades", start: "", source: "detected", paused: false, played_secs: 3725 },
  elsewhere: null, detection_paused_until: null,
};

const fakeApi = (status: LiveStatus): MothApi => ({ ...unavailableApi, platform: "test", getLiveStatus: () => Promise.resolve(status) });
const noBackend: MothApi = { ...unavailableApi, platform: "none", getLiveStatus: () => Promise.reject(new Error("No backend.")) };

function renderApp(api: MothApi, props: AppProps = {}) {
  return render(
    <ApiContext.Provider value={api}>
      <ToastProvider>
        <App showSplash={false} {...props} />
      </ToastProvider>
    </ApiContext.Provider>,
  );
}

describe("liveLine", () => {
  it("says when the watcher is down", () => {
    expect(liveLine({ alive: false, open_sessions: [], live: null, elsewhere: null, detection_paused_until: null })).toBe("Game detection isn't running.");
  });

  it("names what is recording", () => {
    expect(liveLine(recording)).toBe("Recording Hades.");
  });
});

describe("App", () => {
  it("lands on Tonight and shows the live status through MothApi", async () => {
    renderApp(fakeApi(idle));
    expect(screen.getByRole("heading", { name: "Plan" })).toBeInTheDocument();
    expect(await screen.findByText("Running. No game is being recorded.")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Plan" })).toHaveAttribute("aria-current", "page");
  });

  it("handles a missing backend quietly: a status line, no live pill", async () => {
    renderApp(noBackend, { initialScreen: "library" });
    expect(await screen.findByRole("heading", { name: "Library" })).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Live session" })).not.toBeInTheDocument();
  });

  it("shows the error text on the Tonight landing", async () => {
    renderApp(noBackend);
    expect(await screen.findByText("Live status unavailable. No backend.")).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Live session" })).not.toBeInTheDocument();
  });

  it("shows the live pill off Tonight, with the clock from played_secs", async () => {
    renderApp(fakeApi(recording), { initialScreen: "library" });
    expect(await screen.findByRole("button", { name: "Live session" })).toHaveTextContent("01:02:05");
  });

  it("hides the live pill on Tonight, where the live card is", async () => {
    renderApp(fakeApi(recording));
    expect(await screen.findByText("Recording Hades.")).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Live session" })).not.toBeInTheDocument();
  });

  it("navigates with the header tabs", async () => {
    renderApp(fakeApi(idle));
    await userEvent.click(screen.getByRole("button", { name: "Stats" }));
    expect(screen.getByRole("heading", { name: "Stats" })).toBeInTheDocument();
  });
});
