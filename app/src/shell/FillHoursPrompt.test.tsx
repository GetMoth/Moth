import { act, render, waitFor } from "@testing-library/react";
import { useEffect } from "react";
import { describe, expect, it, vi } from "vitest";
import { ApiContext } from "../api";
import { fixtureApi } from "../api/fixture";
import { ToastProvider } from "../components/Toast";
import { FillHoursPrompt } from "./FillHoursPrompt";
import { useShell } from "./context";
import { ShellProvider } from "./ShellProvider";

function Bump() {
  const { bumpRevision } = useShell();
  useEffect(() => bumpRevision(), [bumpRevision]);
  return null;
}

describe("FillHoursPrompt", () => {
  it("asks once on mount even while the arrivals question blocks it", async () => {
    const arrival = { appid: "1", title: "A" };
    const api = { ...fixtureApi(), getArrivals: vi.fn(() => Promise.resolve({ prompts: [arrival] } as never)), getFillHours: vi.fn(() => Promise.resolve({ prompts: [] })) };
    const tree = (show: boolean) => (
      <ApiContext.Provider value={api}>
        <ToastProvider>
          <ShellProvider initialScreen="year">
            <Bump />
            {show && <FillHoursPrompt scope={null} />}
          </ShellProvider>
        </ToastProvider>
      </ApiContext.Provider>
    );
    const view = render(tree(false));
    await act(async () => undefined);
    view.rerender(tree(true));
    await waitFor(() => expect(api.getArrivals).toHaveBeenCalled());
    await new Promise((r) => setTimeout(r, 50));
    expect(api.getArrivals).toHaveBeenCalledTimes(1);
  });
});
