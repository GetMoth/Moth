import { describe, expect, it, vi } from "vitest";
import { fixtureApi } from "../api/fixture";
import { gameCommands } from "./useGameSearch";

describe("gameCommands", () => {
  it("finds a game by its words on any screen and opens it", async () => {
    const view = await fixtureApi().getLibraryView();
    const tile = view.tiles.find((t) => !t.hidden && !t.not_game);
    if (!tile) throw new Error("fixture has no game");
    const open = vi.fn();
    const found = gameCommands(view.tiles, tile.name.toUpperCase(), open);
    expect(found.some((c) => c.label === `Open ${tile.name}`)).toBe(true);
    found.find((c) => c.id === `game-${tile.appid}`)?.run();
    expect(open).toHaveBeenCalledWith(tile.appid);
  });

  it("shows nothing for an empty query and skips hidden games and not-games", async () => {
    const view = await fixtureApi().getLibraryView();
    expect(gameCommands(view.tiles, "  ", vi.fn())).toEqual([]);
    const tile = view.tiles[0]!;
    const hidden = [{ ...tile, hidden: true }, { ...tile, appid: "x", not_game: true }];
    expect(gameCommands(hidden, tile.name, vi.fn())).toEqual([]);
  });
});
