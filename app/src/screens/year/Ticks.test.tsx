import { render } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { Ticks } from "./parts";

afterEach(() => vi.restoreAllMocks());

describe("Ticks", () => {
  it("drops stale repeated labels when the window shrinks, without duplicate-key warnings", () => {
    const error = vi.spyOn(console, "error").mockImplementation(() => undefined);
    const months = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    const many = [...months, ...months].map((label, i) => ({ label, x: i / 24 }));
    const few = months.slice(2, 12).map((label, i) => ({ label, x: i / 10 }));
    const view = render(<Ticks ticks={many} />);
    expect(view.container.querySelectorAll("span")).toHaveLength(24);
    view.rerender(<Ticks ticks={few} />);
    expect(view.container.querySelectorAll("span")).toHaveLength(10);
    expect(error).not.toHaveBeenCalled();
  });
});
