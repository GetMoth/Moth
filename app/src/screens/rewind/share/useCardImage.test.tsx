import { renderHook, act } from "@testing-library/react";
import type { ReactNode } from "react";
import { describe, expect, it, vi } from "vitest";
import { ApiContext } from "../../../api";
import { fixtureApi } from "../../../api/fixture";
import { ToastProvider } from "../../../components/Toast";
import { useCardImage } from "./useShareImage";

const texts = { saved: "Saved", renderFailed: "x", noCanvas: "y" };

function setup(outcome: "shared" | "cancelled" | "unsupported") {
  const api = { ...fixtureApi(), shareShareImage: vi.fn().mockResolvedValue(outcome), saveShareImage: vi.fn().mockResolvedValue({ saved: true, path: "/p" }) };
  const wrapper = ({ children }: { children: ReactNode }) => (
    <ApiContext.Provider value={api}>
      <ToastProvider>{children}</ToastProvider>
    </ApiContext.Provider>
  );
  const { result } = renderHook(() => useCardImage(() => Promise.resolve(new Blob(["png"])), "moth-rewind-2026", texts), { wrapper });
  return { api, result };
}

describe("sharing a card from the phone", () => {
  it("opens the system share sheet and does not save", async () => {
    const { api, result } = setup("shared");
    await act(() => result.current.share());
    expect(api.shareShareImage).toHaveBeenCalledOnce();
    expect(api.saveShareImage).not.toHaveBeenCalled();
  });

  it("saves instead when the platform has no share sheet", async () => {
    const { api, result } = setup("unsupported");
    await act(() => result.current.share());
    expect(api.saveShareImage).toHaveBeenCalledOnce();
  });

  it("does nothing more when the share sheet is dismissed", async () => {
    const { api, result } = setup("cancelled");
    await act(() => result.current.share());
    expect(api.saveShareImage).not.toHaveBeenCalled();
  });
});
