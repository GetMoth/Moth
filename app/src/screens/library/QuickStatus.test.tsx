import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { ApiContext } from "../../api";
import { fixtureApi } from "../../api/fixture";
import { ToastProvider } from "../../components/Toast";
import { ShellProvider } from "../../shell/ShellProvider";
import { ListRow } from "./ListRow";
import { TileCard } from "./TileCard";

async function setup(kind: "tile" | "row") {
  const api = fixtureApi();
  const view = await api.getLibraryView();
  const tile = view.tiles.find((t) => t.status === "playing" && !t.hidden && !t.not_game);
  if (!tile) throw new Error("fixture has no playing game");
  const setGameStatus = vi.spyOn(api, "setGameStatus");
  const props = { tile, selected: false, anySelected: false, onOpen: vi.fn(), onToggle: vi.fn() };
  render(
    <ApiContext.Provider value={api}>
      <ToastProvider>
        <ShellProvider initialScreen="library" captureKeys={false}>
          {kind === "tile" ? <TileCard {...props} /> : <ListRow {...props} />}
        </ShellProvider>
      </ToastProvider>
    </ApiContext.Provider>,
  );
  return { tile, setGameStatus, onOpen: props.onOpen };
}

describe.each(["tile", "row"] as const)("quick status on a %s", (kind) => {
  it("changes the status in two clicks without opening the card", async () => {
    const { tile, setGameStatus, onOpen } = await setup(kind);
    fireEvent.click(screen.getByRole("button", { name: /Change status/ }));
    fireEvent.click(screen.getByRole("menuitemradio", { name: /Set aside/ }));
    await vi.waitFor(() => expect(setGameStatus).toHaveBeenCalledWith(tile.appid, "aside", undefined));
    expect(onOpen).not.toHaveBeenCalled();
  });

  it("opens from the keyboard's click, marks the current state, and Escape returns focus to the button", async () => {
    await setup(kind);
    const button = screen.getByRole("button", { name: /Change status/ });
    button.focus();
    fireEvent.click(button);
    expect(button).toHaveAttribute("aria-expanded", "true");
    expect(screen.getByRole("menuitemradio", { name: /Playing/ })).toHaveAttribute("aria-checked", "true");
    expect(screen.getByRole("menu")).toContainElement(document.activeElement as HTMLElement);
    fireEvent.keyDown(document.activeElement ?? document.body, { key: "Escape" });
    await vi.waitFor(() => expect(screen.queryByRole("menu")).toBeNull());
    expect(button).toHaveFocus();
  });

  it("asks when you finished before marking Finished", async () => {
    const { setGameStatus } = await setup(kind);
    fireEvent.click(screen.getByRole("button", { name: /Change status/ }));
    fireEvent.click(screen.getByRole("menuitemradio", { name: /Finished/ }));
    expect(screen.getByText(/When did you finish/)).toBeInTheDocument();
    expect(setGameStatus).not.toHaveBeenCalled();
  });
});

describe("bulk bar status menu", () => {
  it("offers every state and sends the chosen one", async () => {
    const { LibraryBulkBar } = await import("./LibraryBulkBar");
    const onAction = vi.fn();
    render(
      <ApiContext.Provider value={fixtureApi()}>
        <ToastProvider>
          <ShellProvider initialScreen="library" captureKeys={false}>
            <LibraryBulkBar count={2} shelves={[]} notGames={false} onClear={() => undefined} onAction={onAction} />
          </ShellProvider>
        </ToastProvider>
      </ApiContext.Provider>,
    );
    fireEvent.click(screen.getByRole("button", { name: /Set status/ }));
    expect(screen.getAllByRole("menuitem")).toHaveLength(6);
    fireEvent.click(screen.getByRole("menuitem", { name: /Endless/ }));
    expect(onAction).toHaveBeenCalledWith({ kind: "endless" });
  });
});
