import { useCallback, useEffect, useRef, useState } from "react";
import { useApi } from "../../api";
import type { GameCardView } from "../../bindings/GameCardView";
import type { LibraryChange } from "../../bindings/LibraryChange";
import { useShell } from "../../shell/context";
import { VIEW_KEYS, cachedView, rememberView } from "../../shell/viewCache";
import { useSingleFlight } from "../../shell/useSingleFlight";
import { messageOf, useUndoable } from "../../shell/useUndoable";

export type Change = (run: () => Promise<LibraryChange>) => Promise<void>;

export type CardData = { card: GameCardView | null; error: string | null; change: Change };

/** Fetches the card on mount and whenever the shell's revision moves; a change applies its returned card first. */
export function useGameCard(appid: string): CardData {
  const api = useApi();
  const { revision } = useShell();
  const undoable = useUndoable();
  const { once } = useSingleFlight();
  const [state, setState] = useState<{ card: GameCardView | null; error: string | null }>(() => ({ card: cachedView<GameCardView>(api, VIEW_KEYS.card(appid))?.view ?? null, error: null }));

  const issued = useRef(0);
  const applied = useRef(0);

  useEffect(() => {
    let live = true;
    const id = ++issued.current;
    api.getGameCard(appid).then(
      (card) => {
        if (!live || id < applied.current) return;
        applied.current = id;
        rememberView(api, VIEW_KEYS.card(appid), card);
        setState({ card, error: null });
      },
      (e: unknown) => live && id >= applied.current && setState((s) => ({ ...s, error: messageOf(e) })),
    );
    return () => {
      live = false;
    };
  }, [api, appid, revision]);

  const change = useCallback<Change>(
    async (run) => {
      await once(async () => {
        const done = await undoable(run);
        if (done?.library) rememberView(api, VIEW_KEYS.library, done.library, undefined, revision + 1);
        if (done?.card) {
          applied.current = ++issued.current;
          rememberView(api, VIEW_KEYS.card(appid), done.card);
          setState({ card: done.card, error: null });
        }
      });
    },
    [api, appid, revision, undoable, once],
  );

  return { ...state, change };
}
