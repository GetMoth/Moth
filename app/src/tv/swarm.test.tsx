import { render } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { Cover } from "../components/Cover";
import { TvSwarm } from "./swarm";
import { TV_SWARM, TV_SWARM_RECORDING } from "./swarmSpec";

beforeEach(() => {
  vi.stubGlobal("matchMedia", (query: string) => ({ matches: false, media: query, addEventListener: () => undefined, removeEventListener: () => undefined }));
  vi.stubGlobal("ResizeObserver", class { observe() {} disconnect() {} });
  vi.stubGlobal("IntersectionObserver", class { observe() {} disconnect() {} });
  vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockReturnValue(null);
});
afterEach(() => {
  document.documentElement.removeAttribute("data-motion");
  document.documentElement.removeAttribute("data-power");
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
});

describe("moths on the TV's lit card", () => {
  it("uses the frame's counts: 13 to 16 moths, size 2, a 70 px margin", () => {
    expect(TV_SWARM).toEqual({ n: 14, size: 2, pad: 70 });
    expect(TV_SWARM_RECORDING.n).toBe(16);
    expect(TV_SWARM_RECORDING.size).toBe(2);
    expect(TV_SWARM_RECORDING.pad).toBe(70);
  });

  it("draws a canvas behind the lit element, 70 px beyond its edge", () => {
    const { container } = render(<div><TvSwarm /></div>);
    const cv = container.querySelector<HTMLCanvasElement>("canvas")!;
    expect(cv).not.toBeNull();
    expect(cv.style.left).toBe("-70px");
    expect(cv.style.pointerEvents).toBe("none");
    expect(cv.style.zIndex).toBe("-1");
  });

  it("is off when reduced motion is on, and the cover keeps its glow", () => {
    document.documentElement.dataset.motion = "reduce";
    const { container } = render(<Cover name="Hades" tvSwarm glow={{ pull: 1, moths: [], brightness: 1, saturate: 1, ring: "strong", pool: 1 }} />);
    expect(container.querySelector("canvas")).toBeNull();
    expect(container.querySelector(".m-cover-pool")).not.toBeNull();
  });

  it("is off on battery (a Deck on its battery sets data-power) and back on at the mains", () => {
    document.documentElement.dataset.power = "battery";
    const { container, rerender } = render(<Cover name="Hades" tvSwarm />);
    expect(container.querySelector("canvas")).toBeNull();
    delete document.documentElement.dataset.power;
    rerender(<Cover name="Hades" tvSwarm key="again" />);
    expect(container.querySelector("canvas")).not.toBeNull();
  });

  it("a cover without the flag never draws one when it is not live", () => {
    const { container } = render(<Cover name="Hades" />);
    expect(container.querySelector("canvas")).toBeNull();
  });
});
