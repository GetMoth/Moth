import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { ApiContext } from "../../api";
import { fixtureApi } from "../../api/fixture";
import { ToastProvider } from "../../components/Toast";
import { ShellProvider } from "../../shell/ShellProvider";
import { TileCard } from "./TileCard";

describe("TileCard quick Play and Queue actions", () => {
  it("plays and toggles queue without opening the card", async () => {
    const api = fixtureApi();
    const view = await api.getLibraryView();
    const tile = view.tiles.find((t) => !t.hidden && !t.not_game && !t.wishlist && t.up_next === null);
    if (!tile) throw new Error("fixture has no unqueued playable game");
    const play = vi.spyOn(api, "play");
    const setUpNext = vi.spyOn(api, "setUpNext");
    const onOpen = vi.fn();

    render(
      <ApiContext.Provider value={api}>
        <ToastProvider>
          <ShellProvider initialScreen="library" captureKeys={false}>
            <TileCard tile={tile} selected={false} anySelected={false} onOpen={onOpen} onToggle={vi.fn()} />
          </ShellProvider>
        </ToastProvider>
      </ApiContext.Provider>,
    );

    fireEvent.click(screen.getByRole("button", { name: `Play ${tile.name}` }));
    await waitFor(() => expect(play).toHaveBeenCalledWith(tile.appid, undefined));
    fireEvent.click(screen.getByRole("button", { name: `Add ${tile.name} to queue` }));
    await waitFor(() => expect(setUpNext).toHaveBeenCalledWith(tile.appid, true));
    expect(onOpen).not.toHaveBeenCalled();
  });

  it("hides Play and Queue buttons in selection mode and on wishlist or hidden tiles", async () => {
    const api = fixtureApi();
    const view = await api.getLibraryView();
    const tile = view.tiles.find((t) => !t.hidden && !t.not_game && !t.wishlist);
    if (!tile) throw new Error("fixture has no playable game");

    const { rerender } = render(
      <ApiContext.Provider value={api}>
        <ToastProvider>
          <ShellProvider initialScreen="library" captureKeys={false}>
            <TileCard tile={tile} selected={false} anySelected={true} onOpen={vi.fn()} onToggle={vi.fn()} />
          </ShellProvider>
        </ToastProvider>
      </ApiContext.Provider>,
    );
    expect(screen.queryByRole("button", { name: `Play ${tile.name}` })).toBeNull();

    rerender(
      <ApiContext.Provider value={api}>
        <ToastProvider>
          <ShellProvider initialScreen="library" captureKeys={false}>
            <TileCard tile={tile} selected={true} anySelected={false} onOpen={vi.fn()} onToggle={vi.fn()} />
          </ShellProvider>
        </ToastProvider>
      </ApiContext.Provider>,
    );
    expect(screen.queryByRole("button", { name: `Play ${tile.name}` })).toBeNull();

    rerender(
      <ApiContext.Provider value={api}>
        <ToastProvider>
          <ShellProvider initialScreen="library" captureKeys={false}>
            <TileCard tile={{ ...tile, wishlist: true }} selected={false} anySelected={false} onOpen={vi.fn()} onToggle={vi.fn()} />
          </ShellProvider>
        </ToastProvider>
      </ApiContext.Provider>,
    );
    expect(screen.queryByRole("button", { name: `Play ${tile.name}` })).toBeNull();

    rerender(
      <ApiContext.Provider value={api}>
        <ToastProvider>
          <ShellProvider initialScreen="library" captureKeys={false}>
            <TileCard tile={{ ...tile, hidden: true }} selected={false} anySelected={false} onOpen={vi.fn()} onToggle={vi.fn()} />
          </ShellProvider>
        </ToastProvider>
      </ApiContext.Provider>,
    );
    expect(screen.queryByRole("button", { name: `Play ${tile.name}` })).toBeNull();
  });
});
