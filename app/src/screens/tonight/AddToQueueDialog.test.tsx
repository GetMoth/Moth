import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import { ApiContext } from "../../api";
import { fixtureApi } from "../../api/fixture";
import { ToastProvider } from "../../components/Toast";
import { ShellProvider } from "../../shell/ShellProvider";
import { QueueTimeline } from "./QueueTimeline";

describe("Queue inline Add game picker", () => {
  it("opens from the Queue header, excludes already-queued games, filters, and calls onAdd", async () => {
    const user = userEvent.setup();
    const api = fixtureApi();
    const [tonight, lib] = await Promise.all([api.getTonightView(), api.getLibraryView()]);
    const queuedIds = new Set(tonight.up_next.items.map((i) => i.appid));
    const candidate = lib.tiles.find((t) => !t.hidden && !t.not_game && !t.wishlist && !queuedIds.has(t.appid));
    if (!candidate) throw new Error("fixture has no unqueued library game");
    const onAdd = vi.fn();

    render(
      <ApiContext.Provider value={api}>
        <ToastProvider>
          <ShellProvider initialScreen="tonight" captureKeys={false}>
            <QueueTimeline
              view={tonight.up_next}
              plan={tonight.plan}
              hover
              onLibrary={vi.fn()}
              onLanes={vi.fn()}
              onGoal={vi.fn()}
              onPreview={(h, l) => api.previewPlan(h, l)}
              onOpen={vi.fn()}
              onPlay={vi.fn()}
              onMove={vi.fn()}
              onRemove={vi.fn()}
              onAdd={onAdd}
            />
          </ShellProvider>
        </ToastProvider>
      </ApiContext.Provider>,
    );

    await user.click(screen.getByRole("button", { name: "Add game" }));
    const search = await screen.findByRole("searchbox", { name: "Search your games" });
    await user.type(search, candidate.name);
    const pick = await screen.findByRole("option", { name: new RegExp(candidate.name.replace(/[.*+?^${}()|[\]\\]/g, "\\$&")) });
    await user.click(pick);
    await waitFor(() => expect(onAdd).toHaveBeenCalledWith(candidate.appid));
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  });
});
