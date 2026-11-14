import { render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { fixtureApi } from "../../api/fixture";
import type { WindowView } from "../../bindings/WindowView";
import type { YearQuery } from "../../bindings/YearQuery";
import { DEFAULT_QUERY } from "./useYearData";
import { YearBar } from "./YearBar";

const monthWindow = (month: number): WindowView => ({ window: "month", month, has_data: true, prev_month_available: true });

function bar(month: number) {
  const onPatch = vi.fn();
  const query: YearQuery = { ...DEFAULT_QUERY, month };
  render(<YearBar tab="overview" onTab={() => {}} query={query} window={monthWindow(month)} onPatch={onPatch} onRewinds={() => {}} />);
  return onPatch;
}

describe("YearBar period", () => {
  it("has no month arrows, the Period control stays", () => {
    bar(0);
    expect(screen.queryByRole("button", { name: "Earlier month" })).toBeNull();
    expect(screen.queryByRole("button", { name: "Later month" })).toBeNull();
    expect(screen.getByRole("radio", { name: "This month" })).toBeInTheDocument();
  });

  it("the fixture echoes the requested month back in the window", async () => {
    const view = await fixtureApi().getYearView({ ...DEFAULT_QUERY, month: -3 });
    expect(view.window.month).toBe(-3);
  });
});
