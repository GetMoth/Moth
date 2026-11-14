import { render } from "@testing-library/react";
import { useRef } from "react";
import { describe, expect, it, vi } from "vitest";
import { useFlipList } from "./useFlipList";

function List({ ids }: { ids: string[] }) {
  const ref = useRef<HTMLDivElement>(null);
  useFlipList(ref);
  return (
    <div ref={ref}>
      {ids.map((id) => (
        <div key={id} data-flip={id} />
      ))}
    </div>
  );
}

describe("useFlipList", () => {
  it("animates a child whose place changed, and nothing on first paint", () => {
    const animate = vi.fn();
    (HTMLElement.prototype as { animate?: unknown }).animate = animate;
    let top = 0;
    vi.spyOn(HTMLElement.prototype, "getBoundingClientRect").mockImplementation(function (this: HTMLElement) {
      const n = this.dataset.flip === "a" ? top : 40;
      return { left: 0, top: n, width: 10, height: 10, right: 10, bottom: n + 10, x: 0, y: n, toJSON: () => ({}) } as DOMRect;
    });
    const { rerender } = render(<List ids={["a", "b"]} />);
    expect(animate).not.toHaveBeenCalled();
    top = 80;
    rerender(<List ids={["b", "a"]} />);
    expect(animate).toHaveBeenCalledTimes(1);
    expect(animate.mock.calls[0]?.[1]).toMatchObject({ duration: 240 });
  });
});
