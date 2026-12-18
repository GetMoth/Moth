import { useEffect, useMemo, useState } from "react";
import { useApi } from "../api";
import type { LibraryTile } from "../bindings/LibraryTile";
import type { LibraryView } from "../bindings/LibraryView";
import { matchesQuery } from "../screens/library/filtering";
import { useShell, type Command } from "./context";
import { VIEW_KEYS, cachedView, rememberView } from "./viewCache";
import { t } from "../i18n/t";

export type GameCommand = Command & { tile: LibraryTile };

export function useGameTiles(): ReadonlyArray<LibraryTile> {
  const api = useApi();
  const { revision } = useShell();
  const cached = cachedView<LibraryView>(api, VIEW_KEYS.library)?.view.tiles;
  const [loaded, setLoaded] = useState<ReadonlyArray<LibraryTile>>([]);
  useEffect(() => {
    if (cached) return;
    let live = true;
    api.getLibraryView().then(
      (v) => {
        rememberView(api, VIEW_KEYS.library, v);
        if (live) setLoaded(v.tiles);
      },
      () => undefined,
    );
    return () => {
      live = false;
    };
  }, [api, revision, cached]);
  return cached ?? loaded;
}

export function gameCommands(tiles: ReadonlyArray<LibraryTile>, query: string, open: (appid: string) => void): GameCommand[] {
  const words = query.trim().toLowerCase().split(/\s+/).filter(Boolean);
  if (words.length === 0) return [];
  return tiles
    .filter((tile) => !tile.hidden && !tile.not_game && matchesQuery(tile.search_text, query))
    .map((tile) => ({ id: `game-${tile.appid}`, label: t("Open {}", tile.name), sub: tile.status_label, icon: "arrow-square-out", tile, run: () => open(tile.appid) }));
}

export function useGameCommands(query: string, open: (appid: string) => void): GameCommand[] {
  const tiles = useGameTiles();
  return useMemo(() => gameCommands(tiles, query, open), [tiles, query, open]);
}
