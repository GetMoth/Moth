import { render, screen } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import type { TimeBasis } from "../bindings/TimeBasis";
import { TimeSource } from "./TimeSource";

const basis: TimeBasis = { hours: 45, length: "extras", kind: "hltb", label: "45h main + extras · HowLongToBeat", length_label: "45h main + extras", source: "HowLongToBeat" };

describe("TimeSource", () => {
  it("always names the hours, the length that counts and the source", () => {
    render(<TimeSource basis={basis} />);
    const chip = screen.getByText("45h main + extras · HowLongToBeat");
    expect(chip).toHaveAttribute("title", "45h main + extras · HowLongToBeat");
    expect(chip).toHaveAttribute("data-kind", "hltb");
  });
});
