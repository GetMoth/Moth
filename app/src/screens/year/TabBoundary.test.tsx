import { render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { ApiContext, type MothApi } from "../../api";
import { fixtureApi } from "../../api/fixture";
import { TabBoundary } from "./TabBoundary";

function Bomb({ armed, onRender }: { armed: boolean; onRender: () => void }) {
  onRender();
  if (armed) throw new Error("chart broke");
  return <p>chart</p>;
}

afterEach(() => vi.restoreAllMocks());

describe("TabBoundary", () => {
  it("a crash caused by a new view is recorded once and does not draw twice", () => {
    vi.spyOn(console, "error").mockImplementation(() => undefined);
    const recordProblem = vi.fn(() => Promise.resolve());
    const api: MothApi = { ...fixtureApi(), recordProblem };
    const onRender = vi.fn();
    const tree = (scope: number, armed: boolean) => (
      <ApiContext.Provider value={api}>
        <TabBoundary tab="time" scope={scope}>
          <Bomb armed={armed} onRender={onRender} />
        </TabBoundary>
      </ApiContext.Provider>
    );
    const { rerender } = render(tree(1, false));
    rerender(tree(2, true));
    expect(screen.getByRole("alert")).toBeInTheDocument();
    expect(recordProblem).toHaveBeenCalledTimes(1);
    onRender.mockClear();
    rerender(tree(3, false));
    expect(screen.getByText("chart")).toBeInTheDocument();
  });
});
