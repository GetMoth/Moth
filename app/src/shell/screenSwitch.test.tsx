import { act, fireEvent, render, screen, within } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { ApiContext, type MothApi } from "../api";
import { fixtureApi } from "../api/fixture";
import { ToastProvider } from "../components/Toast";
import { forgetSettingsGroup, peekSection, wantSection } from "../screens/settings/target";
import { renderApp } from "../testApp";
import { LiveProvider } from "./LiveProvider";
import { Shell } from "./Shell";
import { ShellProvider } from "./ShellProvider";
import type { Screen } from "./screens";
import { forgetScroll, rememberScroll, scrollWhenReachable } from "./scrollMemory";

// The Library's chunk arrives only when a test says so (`slow.arrive`); Year and Settings are the real chunks, preloaded by the
// test setup like the idle preload does in the app. A switch to Settings also waits for `slow.arrive` (`settingsWaits`).
const slow = vi.hoisted(() => {
  const SlowLibrary = () => "slow library";
  type Ready = Promise<typeof SlowLibrary> & { status?: "fulfilled"; value?: typeof SlowLibrary };
  const state = { ready: Promise.resolve(SlowLibrary) as Ready, arrive: () => {} };
  const hold = () => {
    let arrive: () => void = () => {};
    const ready: Ready = new Promise<void>((resolve) => (arrive = resolve)).then(() => {
      ready.status = "fulfilled";
      ready.value = SlowLibrary;
      return SlowLibrary;
    });
    state.ready = ready;
    state.arrive = arrive;
  };
  return { state, hold, settingsWaits: { on: false } };
});

vi.mock("./screenParts", async (importOriginal) => {
  const real = await importOriginal<typeof import("./screenParts")>();
  const { createElement, use } = await import("react");
  const Library = Object.assign(() => createElement(use(slow.state.ready as Promise<() => string>)), { preload: () => slow.state.ready });
  const gate = { preload: () => slow.state.ready };
  const screenParts = (s: Screen) => (s === "library" ? [Library] : s === "settings" && slow.settingsWaits.on ? [...real.screenParts(s), gate] : real.screenParts(s));
  return { ...real, Library, screenParts };
});

vi.mock("./scrollMemory", async (importOriginal) => {
  const real = await importOriginal<typeof import("./scrollMemory")>();
  return { ...real, scrollWhenReachable: vi.fn(real.scrollWhenReachable) };
});

function renderShell() {
  const api: MothApi = { ...fixtureApi(), getLiveStatus: () => Promise.reject(new Error("No backend.")) };
  return render(
    <ApiContext.Provider value={api}>
      <ToastProvider>
        <ShellProvider initialScreen="tonight" captureKeys={false}>
          <LiveProvider>
            <Shell showSplash={false} layoutWidth={1200} />
          </LiveProvider>
        </ShellProvider>
      </ToastProvider>
    </ApiContext.Provider>,
  );
}

const tab = (name: string) => within(screen.getByRole("navigation", { name: "Main navigation" })).getByRole("button", { name });
const current = () => within(screen.getByRole("navigation", { name: "Main navigation" })).getByRole("button", { current: "page" }).textContent;
// The Shell's placeholder is the empty busy page; a screen's own loading skeleton has its heading.
const busyPage = () => document.querySelector('section.m-page[aria-busy="true"]:empty');

describe("switching to a lazy screen", () => {
  beforeEach(() => slow.hold());

  it("keeps the current screen until the chunk is in, never shows the busy page, then switches", async () => {
    renderShell();
    expect(await screen.findByRole("region", { name: "Queue" })).toBeInTheDocument();
    fireEvent.click(tab("Library"));
    // Longer than the 150 ms after which the old switch showed the empty busy page.
    await act(() => new Promise((resolve) => setTimeout(resolve, 250)));
    expect(busyPage()).toBeNull();
    expect(screen.getByRole("region", { name: "Queue" })).toBeInTheDocument();
    expect(current()).toBe("Plan");
    await act(async () => {
      slow.state.arrive();
      await slow.state.ready;
    });
    expect(screen.getByText("slow library")).toBeInTheDocument();
    expect(screen.queryByRole("region", { name: "Queue" })).toBeNull();
    expect(current()).toBe("Library");
    expect(busyPage()).toBeNull();
  });

  it("switches in the same event once the chunk is loaded", async () => {
    renderShell();
    expect(await screen.findByRole("region", { name: "Queue" })).toBeInTheDocument();
    fireEvent.click(tab("Stats"));
    expect(current()).toBe("Stats");
    expect(screen.queryByRole("region", { name: "Queue" })).toBeNull();
    expect(busyPage()).toBeNull();
    expect(await screen.findByRole("navigation", { name: "Stats sections" })).toBeInTheDocument();

    await act(async () => {
      slow.state.arrive();
      await slow.state.ready;
    });
    fireEvent.click(tab("Library"));
    expect(current()).toBe("Library");
    expect(screen.getByText("slow library")).toBeInTheDocument();
  });

  it("goes where the latest click asked when an earlier switch is still waiting for its chunk", async () => {
    renderShell();
    expect(await screen.findByRole("region", { name: "Queue" })).toBeInTheDocument();
    fireEvent.click(tab("Library"));
    fireEvent.click(tab("Stats"));
    expect(current()).toBe("Stats");
    await act(async () => {
      slow.state.arrive();
      await slow.state.ready;
    });
    expect(current()).toBe("Stats");
    expect(screen.queryByText("slow library")).toBeNull();
  });
});

describe("a Settings switch overridden while its chunk is loading", () => {
  beforeEach(() => {
    slow.hold();
    slow.settingsWaits.on = true;
    forgetSettingsGroup();
    forgetScroll();
    vi.mocked(scrollWhenReachable).mockClear();
    return () => {
      slow.settingsWaits.on = false;
      wantSection(null);
    };
  });

  it("leaves no section: the next screen restores its scroll and the next Settings visit opens on the remembered group", async () => {
    renderApp("tonight");
    expect(await screen.findByRole("region", { name: "Queue" })).toBeInTheDocument();
    rememberScroll("year", 400);
    wantSection("devices");
    fireEvent.click(screen.getByRole("button", { name: "Settings" }));
    expect(current()).toBe("Plan");
    fireEvent.click(tab("Stats"));
    expect(current()).toBe("Stats");
    expect(scrollWhenReachable).toHaveBeenCalledWith(400, window, document);
    expect(peekSection()).toBeNull();
    await act(async () => {
      slow.state.arrive();
      await slow.state.ready;
    });
    expect(current()).toBe("Stats");
    fireEvent.click(screen.getByRole("button", { name: "Settings" }));
    await within(await screen.findByRole("navigation", { name: "Settings groups" })).findByRole("button", { name: /^Stores/, current: "page" });
  });

  it("is dropped when the shell goes away before the chunk arrives", async () => {
    const { unmount } = renderApp("tonight");
    expect(await screen.findByRole("region", { name: "Queue" })).toBeInTheDocument();
    wantSection("devices");
    fireEvent.click(screen.getByRole("button", { name: "Settings" }));
    unmount();
    expect(peekSection()).toBeNull();
  });

  it("still opens Settings on the wanted section when nothing overrides it", async () => {
    renderApp("tonight");
    expect(await screen.findByRole("region", { name: "Queue" })).toBeInTheDocument();
    wantSection("devices");
    fireEvent.click(screen.getByRole("button", { name: "Settings" }));
    await act(async () => {
      slow.state.arrive();
      await slow.state.ready;
    });
    await within(await screen.findByRole("navigation", { name: "Settings groups" })).findByRole("button", { name: /^Profile/, current: "page" });
  });
});
