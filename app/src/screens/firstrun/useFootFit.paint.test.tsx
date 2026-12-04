import { act, render } from "@testing-library/react";
import { useRef } from "react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { FirstRunCounter } from "../../bindings/FirstRunCounter";
import { CounterLine } from "./Count";
import { lightingFit } from "./fieldLayout";
import { useFootFit } from "./useFootFit";

const COUNTERS: FirstRunCounter[] = [
  { text: "1.250 Spiele in deiner Bibliothek", count: 1250, number: "1.250", separator: ".", unit: "", label: "Spiele in deiner Bibliothek" },
  { text: "18.760 Std. gespielt", count: 18760, number: "18.760", separator: ".", unit: " Std.", label: "gespielt" },
  { text: "312 nie gestartet", count: 312, number: "312", separator: ".", unit: "", label: "nie gestartet" },
];
const W = 1400;
const H = 800;

function Foot() {
  const foot = useRef<HTMLDivElement>(null);
  const fit = useFootFit(foot, lightingFit(W, H), W, H, "de");
  return (
    <div className="fr-lfoot" data-fit={fit} ref={foot}>
      <div className="fr-counters">
        {COUNTERS.map((c, i) => (
          <CounterLine key={i} counter={c} />
        ))}
      </div>
      <div className="fr-lside" />
    </div>
  );
}

/**
 * jsdom draws nothing, so the foot is modelled: each counter cell is as wide as its widest child, the number shown or the hidden copy of
 * the final text (`data-final`, drawn by `::after` in the same grid cell), `perChar` page pixels a character at the full size and about half
 * at the compact one; then the gap and the side.
 */
function model(perChar: () => number) {
  const measure = (foot: Element) => {
    const compact = foot.getAttribute("data-fit") === "compact";
    const chars = [...foot.querySelectorAll(".fr-counter-n")].reduce((sum, n) => sum + Math.max([...(n.textContent ?? "")].length, [...(n.getAttribute("data-final") ?? "")].length), 0);
    const counters = chars * perChar() * (compact ? 0.52 : 1);
    const sideAt = counters + (compact ? 24 : 72);
    return { counters, sideAt, side: compact ? 396 : 416, box: W - (compact ? 48 : 192) };
  };
  const inFoot = (el: Element) => (el.parentElement?.classList.contains("fr-lfoot") ? el.parentElement : null);
  vi.spyOn(HTMLElement.prototype, "offsetLeft", "get").mockImplementation(function (this: HTMLElement) {
    const foot = inFoot(this);
    return foot && this.classList.contains("fr-lside") ? measure(foot).sideAt : 0;
  });
  vi.spyOn(HTMLElement.prototype, "offsetWidth", "get").mockImplementation(function (this: HTMLElement) {
    const foot = inFoot(this);
    return !foot ? 0 : this.classList.contains("fr-lside") ? measure(foot).side : measure(foot).counters;
  });
  vi.spyOn(Element.prototype, "clientWidth", "get").mockImplementation(function (this: Element) {
    return this.classList.contains("fr-lfoot") ? measure(this).box : 0;
  });
}

const observers = new Set<() => void>();
const resized = () => act(() => observers.forEach((cb) => cb()));

beforeEach(() => {
  vi.stubGlobal(
    "ResizeObserver",
    class {
      constructor(private cb: () => void) {}
      observe() {
        observers.add(this.cb);
      }
      disconnect() {
        observers.delete(this.cb);
      }
    },
  );
});

afterEach(() => {
  observers.clear();
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
  vi.useRealTimers();
  delete (document as { fonts?: unknown }).fonts;
});

describe("the lighting foot's first paint", () => {
  it("with motion on, picks the layout the final counters need in the first commit, before the count-up has drawn a digit, and keeps it", () => {
    vi.useFakeTimers({ toFake: ["requestAnimationFrame", "cancelAnimationFrame", "setTimeout", "clearTimeout", "performance"] });
    model(() => 40);
    const { container } = render(<Foot />);
    const foot = container.querySelector(".fr-lfoot")!;
    expect([...foot.querySelectorAll(".fr-counter-n")].map((n) => n.textContent)).toEqual(["0", "0 Std.", "0"]);
    const first = foot.getAttribute("data-fit");
    expect(first).toBe("compact");
    const seen = new Set<string | null>([first]);
    for (let i = 0; i < 100; i++) {
      act(() => void vi.advanceTimersByTime(16));
      resized();
      seen.add(foot.getAttribute("data-fit"));
    }
    expect([...foot.querySelectorAll(".fr-counter-n")].map((n) => n.textContent)).toEqual(["1.250", "18.760 Std.", "312"]);
    expect([...seen]).toEqual(["compact"]);
  });

  it("forgets a width learnt from a fallback font once the real fonts are in, and measures again", async () => {
    let perChar = 52;
    model(() => perChar);
    const fonts = Object.assign(new EventTarget(), { status: "loading" as FontFaceSetLoadStatus, ready: new Promise<never>(() => {}) });
    Object.defineProperty(document, "fonts", { configurable: true, value: fonts });
    document.documentElement.dataset.motion = "reduce";
    try {
      const { container } = render(<Foot />);
      const foot = container.querySelector(".fr-lfoot")!;
      expect(foot.getAttribute("data-fit"), "the fallback font spills past the full foot").toBe("compact");
      perChar = 36;
      fonts.status = "loaded";
      await act(async () => void fonts.dispatchEvent(new Event("loadingdone")));
      expect(foot.getAttribute("data-fit"), "the real font fits the full foot").toBeNull();
      resized();
      expect(foot.getAttribute("data-fit")).toBeNull();
    } finally {
      delete document.documentElement.dataset.motion;
    }
  });

  it("keeps what it learnt when the fonts were already in", async () => {
    model(() => 52);
    const fonts = Object.assign(new EventTarget(), { status: "loaded" as FontFaceSetLoadStatus, ready: Promise.resolve() });
    Object.defineProperty(document, "fonts", { configurable: true, value: fonts });
    document.documentElement.dataset.motion = "reduce";
    try {
      const { container } = render(<Foot />);
      const foot = container.querySelector(".fr-lfoot")!;
      expect(foot.getAttribute("data-fit")).toBe("compact");
      await act(async () => void fonts.dispatchEvent(new Event("loadingdone")));
      expect(foot.getAttribute("data-fit")).toBe("compact");
    } finally {
      delete document.documentElement.dataset.motion;
    }
  });
});
