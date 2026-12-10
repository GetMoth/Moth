import { render, act } from "@testing-library/react";
import { useRef } from "react";
import { describe, expect, it } from "vitest";
import { rowWindow, useWindowed, WINDOW_FROM } from "./useWindowed";

describe("rowWindow", () => {
  it("mounts the rows on screen and one screen above and below", () => {
    // 100 rows of 200 px, an 800 px viewport (4 rows a screen), scrolled so row 20 is at the top.
    expect(rowWindow(100, 200, -4000, 800)).toEqual({ start: 16, end: 28 });
  });

  it("clamps at both ends and keeps at least a screen of rows", () => {
    expect(rowWindow(100, 200, 0, 800)).toEqual({ start: 0, end: 8 });
    expect(rowWindow(100, 200, -19_600, 800)).toEqual({ start: 94, end: 100 });
    // The grid is still far below the fold (shelves above it): its first screen of rows stays mounted for the D-pad.
    expect(rowWindow(100, 200, 5000, 800)).toEqual({ start: 0, end: 4 });
    expect(rowWindow(3, 200, 0, 800)).toEqual({ start: 0, end: 3 });
  });

  it("stretches to keep the row holding keyboard focus", () => {
    expect(rowWindow(100, 200, -4000, 800, 40)).toEqual({ start: 16, end: 41 });
    expect(rowWindow(100, 200, -4000, 800, 2)).toEqual({ start: 2, end: 28 });
  });

  it("mounts everything when there is no layout to read", () => {
    expect(rowWindow(50, 0, 0, 800)).toEqual({ start: 0, end: 50 });
  });
});

function Grid({ n }: { n: number }) {
  const ref = useRef<HTMLDivElement>(null);
  const items = Array.from({ length: n }, (_, i) => String(i));
  const { shown, style } = useWindowed(items, ref, ".it", (s) => s, "data-id");
  return (
    <div ref={ref} style={style}>
      {shown.map((s) => (
        <div key={s} className="it" data-id={s} />
      ))}
    </div>
  );
}

describe("useWindowed", () => {
  it("without layout (jsdom) mounts progressively, the first chunk at once, with no window padding", () => {
    const { container } = render(<Grid n={WINDOW_FROM * 3} />);
    expect(container.querySelectorAll(".it").length).toBe(48);
    expect((container.firstElementChild as HTMLElement).style.paddingTop).toBe("");
  });
});

describe("useWindowed reset", () => {
  it("drops the window when the list shrinks to the plain size, and mounts plainly", () => {
    const rect = (top: number) => ({ top, bottom: top + 100, left: 0, right: 0, width: 0, height: 100, x: 0, y: top, toJSON: () => ({}) }) as DOMRect;
    const original = HTMLElement.prototype.getBoundingClientRect;
    HTMLElement.prototype.getBoundingClientRect = function () {
      const i = Number((this as HTMLElement).dataset.id ?? 0);
      return rect(i * 100);
    };
    try {
      const { container, rerender } = render(<Grid n={WINDOW_FROM * 3} />);
      act(() => {
        window.dispatchEvent(new Event("scroll"));
      });
      rerender(<Grid n={10} />);
      expect(container.querySelectorAll(".it").length).toBe(10);
      expect((container.firstElementChild as HTMLElement).style.paddingTop).toBe("");
      rerender(<Grid n={WINDOW_FROM * 3} />);
      expect(container.querySelectorAll(".it").length).toBeLessThanOrEqual(WINDOW_FROM * 3);
    } finally {
      HTMLElement.prototype.getBoundingClientRect = original;
    }
  });
});
