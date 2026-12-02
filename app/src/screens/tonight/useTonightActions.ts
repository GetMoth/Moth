import { useCallback, useMemo, useRef } from "react";
import { useApi } from "../../api";
import type { RadarItem } from "../../bindings/RadarItem";
import type { TonightView } from "../../bindings/TonightView";
import type { WeekTile } from "../../bindings/WeekTile";
import { useToast } from "../../components/toast-context";
import { useShell } from "../../shell/context";
import { messageOf } from "../../shell/useUndoable";
import { useOverlays } from "../../shell/overlayContext";
import { useIgnite } from "../../fx/useIgnite";
import { usePlayGame } from "../../shell/usePlayGame";
import type { TonightData } from "./useTonightData";
import { t } from "../../i18n/t";

function upNextName(view: TonightView | null, appid: string): string {
  return view?.up_next.items.find((i) => i.appid === appid)?.name ?? t("That game");
}

function gameName(view: TonightView | null, appid: string): string {
  if (!view) return t("that game");
  if (view.now.game?.appid === appid) return view.now.game.name;
  const pick = view.picks.slots.flatMap((s) => s.picks).find((p) => p.appid === appid);
  return pick?.name ?? upNextName(view, appid);
}

type Mutate = TonightData["mutate"];

function usePlayback(view: TonightView | null, reload: () => Promise<unknown>, run: (job: () => Promise<unknown>) => Promise<boolean>) {
  const api = useApi();
  const toast = useToast();
  const playGame = usePlayGame();
  const { bumpRevision } = useShell();
  const { ignite, flash } = useIgnite();
  const stopping = useRef(false);
  return useMemo(() => {
    const play = async (appid: string) => {
      const name = gameName(view, appid);
      ignite();
      try {
        await playGame(appid, name);
      } catch (e) {
        toast(messageOf(e));
      }
      await reload();
    };
    const stop = async () => {
      if (stopping.current) return;
      stopping.current = true;
      try {
        await stopOnce();
      } finally {
        stopping.current = false;
      }
    };
    const discard = async () => {
      if (stopping.current) return;
      stopping.current = true;
      try {
        await stopOnce(true);
      } finally {
        stopping.current = false;
      }
    };
    const stopOnce = async (remove = false) => {
      const game = view?.now.game?.name ?? t("your game");
      const secs = view?.now.played_secs ?? 0;
      const saved = view?.now.played_label;
      const stopped: { undo: string | null } = { undo: null };
      const ok = await run(async () => {
        stopped.undo = (await (remove ? api.liveDiscard() : api.liveStop()))?.undo ?? null;
      });
      if (!ok) return;
      const token = stopped.undo;
      const undo = token ? () => void api.undo(token).then(() => {
            bumpRevision();
            return reload();
          }, (e: unknown) => toast(messageOf(e))) : undefined;
      if (remove) {
        if (undo) toast(t("Removed the session of {}.", game), { undo });
      } else if (secs >= 60 && saved) toast(t("Saved {} of {}.", saved, game), undo ? { undo } : undefined);
    };
    const togglePause = () => run(() => (view?.now.state === "paused" ? api.liveResume() : api.livePause()));
    return { flash, play, stop, discard, togglePause };
  }, [api, bumpRevision, flash, ignite, playGame, reload, run, toast, view]);
}

function useQueueActions(mutate: Mutate) {
  const api = useApi();
  const { ensureNotifications } = useOverlays();
  return useMemo(
    () => ({
      move: (appid: string, to: number) => mutate(() => api.queueMove(appid, to)),
      remove: (appid: string) => mutate(() => api.queueRemove(appid)),
      enqueue: (appid: string) => mutate(() => api.queueAdd(appid)),
      add: (item: RadarItem) => (item.in_up_next ? Promise.resolve() : mutate(() => api.queueAdd(item.appid))),
      goalBefore: (appids: string[], item: RadarItem) => mutate(() => api.setGoalBefore(appids, item.appid)),
      alert: async (item: RadarItem) => {
        if (!item.alert) await ensureNotifications({ kind: "release", appid: item.appid });
        return mutate(() => api.setReleaseAlert(item.appid, !item.alert));
      },
    }),
    [api, mutate, ensureNotifications],
  );
}

function usePlanActions(mutate: Mutate) {
  const api = useApi();
  const { ensureNotifications } = useOverlays();
  return useMemo(
    () => ({
      lanes: (n: number) => mutate(() => api.setGamesAtOnce(n)),
      goal: (hours: number) => mutate(() => api.setGoalHours(hours)),
      previewPlan: (hours: number, lanes: number) => api.previewPlan(hours, lanes),
      remind: async (tile: WeekTile) => {
        const game = tile.game;
        if (!game) return;
        if (!tile.reminder) await ensureNotifications({ kind: "night", day: tile.date });
        return mutate(() => api.setNightReminder(tile.date, tile.reminder ? null : game.appid));
      },
    }),
    [api, mutate, ensureNotifications],
  );
}

export function useTonightActions(data: TonightData, openLibrary: () => void, openWishlist: () => void) {
  const toast = useToast();
  const { openGame, openDialog } = useShell();
  const { view, reload, mutate } = data;

  const run = useCallback(
    async (job: () => Promise<unknown>) => {
      try {
        await job();
      } catch (e) {
        toast(messageOf(e));
        return false;
      }
      await reload();
      return true;
    },
    [reload, toast],
  );

  const api = useApi();
  const playback = usePlayback(view, reload, run);
  const queue = useQueueActions(mutate);
  const plan = usePlanActions(mutate);

  return useMemo(
    () => ({
      ...playback,
      ...queue,
      ...plan,
      /** Puts a goal's game at the front of Up next (the only bridge from a goal to the queue). */
      putFirst: async (appid: string) => {
        if (!(await mutate(() => api.queueAdd(appid)))) return false;
        return mutate(() => api.queueMove(appid, 0));
      },
      stopGoal: async (appid: string) => {
        try {
          const done = await api.setGameDue(appid, null);
          const undo = done.undo ? () => void api.undo(done.undo!).then(() => reload(), (e: unknown) => toast(messageOf(e))) : undefined;
          if (done.toast) toast(done.toast, undo ? { undo } : undefined);
        } catch (e) {
          toast(messageOf(e));
        }
        await reload();
      },
      openGame,
      swap: () => openDialog({ kind: "swap" }),
      log: () => openDialog({ kind: "log" }),
      openLibrary,
      openWishlist,
    }),
    [api, mutate, reload, toast, openLibrary, openWishlist, openGame, openDialog, plan, playback, queue],
  );
}
