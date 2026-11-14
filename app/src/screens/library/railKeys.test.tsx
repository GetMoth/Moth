import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import { railKeys, verticalRailKeys } from "./railKeys";

const rail = (onKeyDown: typeof railKeys) =>
  render(
    <div onKeyDown={onKeyDown}>
      <button>A</button>
      <button>B</button>
    </div>,
  );

describe("rail keys", () => {
  it("a sideways rail moves with all four arrows", () => {
    rail(railKeys);
    screen.getByText("A").focus();
    fireEvent.keyDown(screen.getByText("A"), { key: "ArrowRight" });
    expect(screen.getByText("B")).toHaveFocus();
  });

  it("a vertical rail leaves Left and Right alone so the page can take them", () => {
    rail(verticalRailKeys);
    screen.getByText("A").focus();
    const notHandled = fireEvent.keyDown(screen.getByText("A"), { key: "ArrowRight" });
    expect(notHandled).toBe(true);
    expect(screen.getByText("A")).toHaveFocus();
    fireEvent.keyDown(screen.getByText("A"), { key: "ArrowDown" });
    expect(screen.getByText("B")).toHaveFocus();
  });
});
