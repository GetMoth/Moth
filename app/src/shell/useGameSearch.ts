import { useCallback, useEffect, useMemo, useState } from "react";
import { useApi } from "../api";
import type { LibraryTile } from "../bindings/LibraryTile";
import type { LibraryView } from "../bindings/LibraryView";
import { matchesQuery } from "../screens/library/filtering";
import { useShell, type Command } from "./context";
import { messageOf } from "./useUndoable";
import { VIEW_KEYS, cachedView, rememberView } from "./viewCache";
import { t } from "../i18n/t";

export type GameCommand = Command & { tile: LibraryTile };

export type GameTilesState = {
  tiles: ReadonlyArray<LibraryTile>;
  loading: boolean;
  error: string | null;
  retry: () => void;
};

export function useGameTilesState(): GameTilesState {
  const api = useApi();
  const { revision } = useShell();
  const cached = cachedView<LibraryView>(api, VIEW_KEYS.library);
  const fresh = cached !== null && (cached.revision !== undefined ? cached.revision === revision : revision === 0);
  const [loaded, setLoaded] = useState<{ revision: number; tiles: ReadonlyArray<LibraryTile> } | null>(null);
  const [failed, setFailed] = useState<{ revision: number; attempt: number; message: string } | null>(null);
  const [attempt, setAttempt] = useState(0);
  useEffect(() => {
    if (fresh) return;
    let live = true;
    api.getLibraryView().then(
      (v) => {
        const current = cachedView<LibraryView>(api, VIEW_KEYS.library)?.revision;
        if (current === undefined || current <= revision) rememberView(api, VIEW_KEYS.library, v, undefined, revision);
        if (live) {
          setFailed(null);
          setLoaded({ revision, tiles: v.tiles });
        }
      },
      (e: unknown) => {
        if (live) setFailed({ revision, attempt, message: messageOf(e) });
      },
    );
    return () => {
      live = false;
    };
  }, [api, revision, fresh, attempt]);
  const retry = useCallback(() => {
    setFailed(null);
    setAttempt((n) => n + 1);
  }, []);
  const tiles = loaded && loaded.revision === revision ? loaded.tiles : (cached?.view.tiles ?? loaded?.tiles ?? []);
  const error = !fresh && failed && failed.revision === revision && failed.attempt === attempt ? failed.message : null;
  const loading = !fresh && cached === null && (loaded === null || loaded.revision !== revision) && error === null;
  return { tiles, loading, error, retry };
}

export function useGameTiles(): ReadonlyArray<LibraryTile> {
  return useGameTilesState().tiles;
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
