import { useMemo, useState } from "react";
import type { TonightView } from "../../bindings/TonightView";
import { usePadAction } from "../../pad/usePadAction";
import { focusedStop } from "../../pad/focusedStop";
import { useShell } from "../../shell/context";
import type { MoveMode } from "./useMoveMode";
import { useTonightNav } from "./useTonightNav";
import type { useTonightActions } from "./useTonightActions";

type Actions = ReturnType<typeof useTonightActions>;

export type QueueMenuState = { appid: string } | null;

/**
 * Tonight's controller actions (Phase 13d step 3): X toggles Up next on a pick or the hero game and opens the Move menu on a
 * queued cover, holding X carries the cover, Y logs missed time for the game under focus.
 */
export function useTonightPad(view: TonightView | null, actions: Actions, move: MoveMode) {
  const { openDialog } = useShell();
  const [menu, setMenu] = useState<QueueMenuState>(null);
  const queued = useMemo(() => new Set(view?.up_next.items.map((i) => i.appid) ?? []), [view]);
  const enabled = view !== null;
  useTonightNav(enabled && !move.active);

  usePadAction(
    "pad-x",
    () => {
      if (move.active) return true;
      const stop = focusedStop();
      if (!stop) return false;
      if (stop.slot === "up") setMenu({ appid: stop.appid });
      else if (queued.has(stop.appid)) void actions.remove(stop.appid);
      else void actions.enqueue(stop.appid);
      return true;
    },
    { enabled },
  );

  usePadAction(
    "pad-x-hold",
    () => {
      const stop = focusedStop();
      if (move.active || !stop) return false;
      if (stop.slot === "hero" && view?.now.state !== "idle") {
        void actions.discard();
        return true;
      }
      if (stop.slot !== "up") return false;
      move.start(stop.appid);
      return true;
    },
    { enabled },
  );

  usePadAction(
    "pad-y",
    () => {
      if (move.active) return true;
      const appid = focusedStop()?.appid ?? view?.now.game?.appid;
      openDialog(appid ? { kind: "log", appid } : { kind: "log" });
      return true;
    },
    { enabled },
  );

  return { menu, closeMenu: () => setMenu(null) };
}
