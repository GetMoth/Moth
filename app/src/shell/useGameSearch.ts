import { useEffect, useMemo, useState } from "react";
import { useApi } from "../api";
import type { LibraryTile } from "../bindings/LibraryTile";
import { matchesQuery } from "../screens/library/filtering";
import { useShell, type Command } from "./context";
import { t } from "../i18n/t";

/** Games the palette can open from any screen. Read when the palette opens and again after any change (the shell revision); a failed read just means no game rows. */
export function useGameTiles(): ReadonlyArray<LibraryTile> {
  const api = useApi();
  const { revision } = useShell();
  const [tiles, setTiles] = useState<ReadonlyArray<LibraryTile>>([]);
  useEffect(() => {
    let live = true;
    api.getLibraryView().then(
      (v) => live && setTiles(v.tiles),
      () => undefined,
    );
    return () => {
      live = false;
    };
  }, [api, revision]);
  return tiles;
}

/** "Open <game>" rows for the words typed; every word must appear in the tile's search text, a small typo allowed. Nothing shows for an empty query. */
export function gameCommands(tiles: ReadonlyArray<LibraryTile>, query: string, open: (appid: string) => void): Command[] {
  const words = query.trim().toLowerCase().split(/\s+/).filter(Boolean);
  if (words.length === 0) return [];
  return tiles
    .filter((tile) => !tile.hidden && !tile.not_game && matchesQuery(tile.search_text, query))
    .map((tile) => ({ id: `game-${tile.appid}`, label: t("Open {}", tile.name), sub: tile.status_label, icon: "arrow-square-out", run: () => open(tile.appid) }));
}

export function useGameCommands(query: string, open: (appid: string) => void): Command[] {
  const tiles = useGameTiles();
  return useMemo(() => gameCommands(tiles, query, open), [tiles, query, open]);
}
