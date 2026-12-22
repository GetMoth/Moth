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
  const cached = cachedView<LibraryView>(api, VIEW_KEYS.library);
  const fresh = cached !== null && (cached.revision !== undefined ? cached.revision === revision : revision === 0);
  const [loaded, setLoaded] = useState<{ revision: number; tiles: ReadonlyArray<LibraryTile> } | null>(null);
  useEffect(() => {
    if (fresh) return;
    let live = true;
    api.getLibraryView().then(
      (v) => {
        const current = cachedView<LibraryView>(api, VIEW_KEYS.library)?.revision;
        if (current === undefined || current <= revision) rememberView(api, VIEW_KEYS.library, v, undefined, revision);
        if (live) setLoaded({ revision, tiles: v.tiles });
      },
      () => undefined,
    );
    return () => {
      live = false;
    };
  }, [api, revision, fresh]);
  if (loaded && loaded.revision === revision) return loaded.tiles;
  return cached?.view.tiles ?? loaded?.tiles ?? [];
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
