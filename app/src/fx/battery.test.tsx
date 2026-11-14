import { act, render } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { ApiContext } from "../api";
import { unavailableApi } from "../api/unavailable";
import type { MothApi } from "../api";
import type { PlatformHints } from "../bindings/PlatformHints";
import { BATTERY_RECHECK_MS, swarmsOffOnBattery, useBatteryPower } from "./battery";
import { MothSwarm } from "./MothSwarm";
import { SparkBurst } from "./SparkBurst";
import { usePowerSaving } from "./perf";

const hints = (over: Partial<PlatformHints> = {}): PlatformHints => ({ deck: true, game_mode: true, on_battery: true, phone: false, ...over });
const root = document.documentElement;

function Probe({ effects }: { effects: string }) {
  useBatteryPower(effects);
  return <span data-testid="saving">{String(usePowerSaving())}</span>;
}

let current: PlatformHints;
const api = { ...unavailableApi, getPlatformHints: () => Promise.resolve(current) } as MothApi;
const mount = (effects = "auto") =>
  render(
    <ApiContext.Provider value={api}>
      <Probe effects={effects} />
    </ApiContext.Provider>,
  );
const settle = () => act(async () => void (await Promise.resolve()));

beforeEach(() => {
  vi.useFakeTimers();
  current = hints();
  root.removeAttribute("data-power");
});
afterEach(() => {
  vi.useRealTimers();
  vi.restoreAllMocks();
  root.removeAttribute("data-power");
});

describe("swarmsOffOnBattery", () => {
  it("is on only for a Deck on battery with Effects on Auto", () => {
    expect(swarmsOffOnBattery(hints(), "auto")).toBe(true);
    expect(swarmsOffOnBattery(hints({ game_mode: false }), "auto")).toBe(true);
    expect(swarmsOffOnBattery(hints({ on_battery: false }), "auto")).toBe(false);
    expect(swarmsOffOnBattery(hints({ on_battery: null }), "auto")).toBe(false);
    expect(swarmsOffOnBattery(hints({ deck: false }), "auto")).toBe(false);
    expect(swarmsOffOnBattery(null, "auto")).toBe(false);
  });

  it("an explicit Full, Balanced or Lite wins", () => {
    for (const e of ["full", "balanced", "lite"]) expect(swarmsOffOnBattery(hints(), e)).toBe(false);
  });
});

describe("data-power on the page", () => {
  it("is set on battery and the swarm hook sees it", async () => {
    const view = mount();
    await settle();
    expect(root.dataset.power).toBe("battery");
    expect(view.getByTestId("saving")).toHaveTextContent("true");
  });

  it("is not set when plugged in", async () => {
    current = hints({ on_battery: false });
    mount();
    await settle();
    expect(root.dataset.power).toBeUndefined();
  });

  it("is not set under an explicit Full", async () => {
    mount("full");
    await settle();
    expect(root.dataset.power).toBeUndefined();
  });

  it("is checked again every minute, so unplugging and plugging in follow", async () => {
    current = hints({ on_battery: false });
    mount();
    await settle();
    expect(root.dataset.power).toBeUndefined();
    current = hints({ on_battery: true });
    act(() => void vi.advanceTimersByTime(BATTERY_RECHECK_MS));
    await settle();
    expect(root.dataset.power).toBe("battery");
    current = hints({ on_battery: false });
    act(() => void vi.advanceTimersByTime(BATTERY_RECHECK_MS));
    await settle();
    expect(root.dataset.power).toBeUndefined();
  });

  it("is checked when the window gets the focus back", async () => {
    current = hints({ on_battery: false });
    mount();
    await settle();
    current = hints({ on_battery: true });
    act(() => void window.dispatchEvent(new Event("focus")));
    await settle();
    expect(root.dataset.power).toBe("battery");
  });

  it("is removed when the person picks an explicit setting", async () => {
    const view = mount();
    await settle();
    expect(root.dataset.power).toBe("battery");
    view.rerender(
      <ApiContext.Provider value={api}>
        <Probe effects="full" />
      </ApiContext.Provider>,
    );
    expect(root.dataset.power).toBeUndefined();
  });
});

describe("the swarm canvases", () => {
  const fakeCtx = new Proxy({}, { get: (_, k) => (k === "createRadialGradient" ? () => ({ addColorStop: () => undefined }) : () => undefined) });
  beforeEach(() => {
    vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockReturnValue(fakeCtx as unknown as CanvasRenderingContext2D);
    vi.stubGlobal("matchMedia", () => ({ matches: false, addEventListener: () => undefined, removeEventListener: () => undefined }));
    vi.stubGlobal("IntersectionObserver", class { observe() {} disconnect() {} });
    vi.stubGlobal("ResizeObserver", class { observe() {} disconnect() {} });
  });
  afterEach(() => vi.unstubAllGlobals());

  it("draw nothing on battery and draw again when plugged in", async () => {
    const view = render(
      <div>
        <MothSwarm />
        <SparkBurst />
      </div>,
    );
    expect(view.container.querySelectorAll("canvas").length).toBeGreaterThan(0);
    act(() => root.setAttribute("data-power", "battery"));
    await settle();
    expect(view.container.querySelectorAll("canvas").length).toBe(0);
    act(() => root.removeAttribute("data-power"));
    await settle();
    expect(view.container.querySelectorAll("canvas").length).toBeGreaterThan(0);
  });
});
