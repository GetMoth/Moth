import { describe, expect, it } from "vitest";
import { fixtureApi } from "./fixture";

const SILKSONG = "1030300";
const HADES_II = "1145350";

describe("library fixture", () => {
  it("serves the generated Library and cards", async () => {
    const api = fixtureApi();
    const library = await api.getLibraryView();
    expect(library.tiles.find((t) => t.appid === SILKSONG)?.up_next_label).toBe("#1");
    const card = await api.getGameCard(SILKSONG);
    expect(card.header.status_label).toBe("Recording now");
    expect(card.achievements?.line).toBe("23 of 46");
    await expect(api.getGameCard("nope")).rejects.toThrow();
  });

  it("serves the Library home's shelves, and Up next changes reach the covers' place numbers", async () => {
    const api = fixtureApi();
    const home = await api.getLibraryShelves();
    expect(home.shelves.map((s) => s.key)).toEqual(["playing", "queue", "installed", "shelf:Couch co-op", "shelf:Short evenings", "recent", "never"]);
    expect(home.all_count).toBe((await api.getLibraryView()).total);
    expect(home.shelves.find((s) => s.key === "recent")?.see_all).toBe("See all 22");
    await api.setUpNext(SILKSONG, false);
    const after = await api.getLibraryShelves();
    expect(after.shelves.find((s) => s.key === "playing")?.covers.find((c) => c.appid === SILKSONG)?.up_next_label).toBeNull();
  });

  it("a status change updates the tile and the card, and undoes", async () => {
    const api = fixtureApi();
    const changed = await api.setGameStatus(SILKSONG, "dropped");
    const tile = changed.library.tiles.find((t) => t.appid === SILKSONG);
    expect([tile?.status, tile?.up_next, tile?.filter_keys.includes("queue")]).toEqual(["dropped", null, false]);
    expect(changed.card?.actions.status_options.find((o) => o.current)?.status).toBe("dropped");
    await api.undo(changed.undo);
    expect((await api.getLibraryView()).tiles.find((t) => t.appid === SILKSONG)?.status).toBe("playing");
  });

  it("Up next, hide and the release alert flip flags", async () => {
    const api = fixtureApi();
    const off = await api.setUpNext(SILKSONG, false);
    expect(off.card?.actions.up_next?.on).toBe(false);
    expect(off.library.tiles.find((t) => t.appid === SILKSONG)?.up_next_label).toBeNull();
    const hidden = await api.hideGame(SILKSONG, "dont_want");
    expect(hidden.library.tiles.find((t) => t.appid === SILKSONG)?.filter_keys).toEqual(["hidden"]);
    const alert = await api.setGameAlert(HADES_II, true);
    expect(alert.card?.actions.extra).toMatchObject({ kind: "bell", on: true });
  });

  it("shelves are made, filled and deleted", async () => {
    const api = fixtureApi();
    await api.createShelf("Rainy");
    const filled = await api.addToShelf("Rainy", [SILKSONG]);
    expect(filled.library.filters.shelves.find((s) => s.value === "Rainy")?.count).toBe(1);
    const bulk = await api.bulkUpdate([SILKSONG], { kind: "aside" });
    expect(bulk.library.tiles.find((t) => t.appid === SILKSONG)?.status).toBe("aside");
    const gone = await api.deleteShelf("Rainy");
    expect(gone.library.tiles.every((t) => !t.shelves.includes("Rainy"))).toBe(true);
  });

  it("the dialogs come from generated views", async () => {
    const api = fixtureApi();
    expect((await api.getSwapView()).candidates.length).toBeGreaterThan(0);
    expect((await api.getLogSessionView()).days).toHaveLength(14);
    expect((await api.getAddGameView("")).hits).toHaveLength(0);
    expect((await api.getAddGameView("hades")).hits[0]?.name).toBe("Hades II");
  });

  it("Add another copy lists name matches and answers with a toast and an undo", async () => {
    const api = fixtureApi();
    expect((await api.getAddCopyCandidates(SILKSONG, "")).results).toEqual([]);
    const found = await api.getAddCopyCandidates(SILKSONG, "hades");
    expect(found.results.length).toBeGreaterThan(0);
    expect(found.results.length).toBeLessThanOrEqual(8);
    const changed = await api.addCopy(SILKSONG, found.results[0]?.appid ?? "");
    expect(changed.undo).toBeTruthy();
  });
});
