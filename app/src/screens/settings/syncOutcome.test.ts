import { renderHook, act } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import { fixtureApi } from "../../api/fixture";
import type { SyncFailureView } from "../../bindings/SyncFailureView";
import { clearSync, dropFailures, recordSync, useFailedSync } from "./syncOutcome";

const failure = (via: SyncFailureView["via"], device: string): SyncFailureView =>
  ({ step: "reach", reason: "unknown", via, via_label: via, device, detail: null, chip: "failed", text: device }) as unknown as SyncFailureView;

describe("dropFailures", () => {
  it("drops only what the action was about", () => {
    const api = fixtureApi();
    const seen = renderHook(() => useFailedSync(api));
    act(() => recordSync(api, { failures: [failure("network", "a"), failure("folder", "b")], problems: [], thrown: null }));
    act(() => dropFailures(api, (f) => f.via === "network"));
    expect(seen.result.current?.failures.map((f) => f.device)).toEqual(["b"]);
    act(() => dropFailures(api, (f) => f.device === "b"));
    expect(seen.result.current).toBeNull();
    act(() => clearSync(api));
  });
});
