import { render } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { LogStrip } from "./LogStrip";
import { stripClearance } from "./stripClearance";

vi.mock("./context", () => ({ useShell: () => ({ openDialog: vi.fn() }) }));

describe("LogStrip toast lift", () => {
  it("scales the clearance with text scale and falls back to 1", () => {
    expect(stripClearance(1)).toBe("calc(108px + 22px + env(safe-area-inset-bottom))");
    expect(stripClearance(1.5)).toBe("calc(162px + 22px + env(safe-area-inset-bottom))");
    expect(stripClearance(Number.NaN)).toBe(stripClearance(1));
  });

  it("publishes the lift while mounted and removes it on unmount", () => {
    const { unmount } = render(
      <div className="m-shell" style={{ "--ts": 1.5 } as React.CSSProperties}>
        <LogStrip />
      </div>,
    );
    expect(document.documentElement.style.getPropertyValue("--toast-lift")).toBe(stripClearance(1.5));
    unmount();
    expect(document.documentElement.style.getPropertyValue("--toast-lift")).toBe("");
  });
});
