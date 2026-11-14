import { render } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { ApiContext } from "../api";
import { unavailableApi } from "../api/unavailable";
import { reportProblem, useProblemCapture } from "./problems";

function Capture() {
  useProblemCapture();
  return null;
}

describe("problem recording", () => {
  it("swallows a rejected or throwing recorder", async () => {
    reportProblem({ recordProblem: () => Promise.reject(new Error("down")) }, "a");
    reportProblem(
      {
        recordProblem: () => {
          throw new Error("sync");
        },
      },
      "b",
    );
    await new Promise((r) => setTimeout(r, 10));
  });

  it("does not record the failure of recording itself", () => {
    const recordProblem = vi.fn(() => Promise.resolve());
    const api = { ...unavailableApi, recordProblem };
    render(
      <ApiContext.Provider value={api}>
        <Capture />
      </ApiContext.Provider>,
    );
    const failed = Promise.reject(new Error("record failed"));
    failed.catch(() => undefined);
    reportProblem({ recordProblem: () => failed }, "x");
    const own = new Event("unhandledrejection") as PromiseRejectionEvent;
    Object.assign(own, { promise: failed, reason: new Error("record failed") });
    window.dispatchEvent(own);
    expect(recordProblem).not.toHaveBeenCalled();
    const other = new Event("unhandledrejection") as PromiseRejectionEvent;
    Object.assign(other, { promise: Promise.resolve(), reason: new Error("boom") });
    window.dispatchEvent(other);
    expect(recordProblem).toHaveBeenCalledOnce();
  });
});
