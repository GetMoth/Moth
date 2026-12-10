import { useMemo } from "react";
import { useApi } from "../../api";
import type { GameCardView } from "../../bindings/GameCardView";
import type { FillHoursPrompt } from "../../bindings/FillHoursPrompt";
import type { HideReason } from "../../bindings/HideReason";
import type { HoursFix } from "../../bindings/HoursFix";
import type { CardAlert } from "../../bindings/CardAlert";
import type { Status } from "../../bindings/Status";
import { useToast } from "../../components/toast-context";
import { useShell } from "../../shell/context";
import { useDisplay } from "../../shell/display";
import { useOverlays } from "../../shell/overlayContext";
import { useSingleFlight } from "../../shell/useSingleFlight";
import { messageOf, useUndoToast } from "../../shell/useUndoable";
import { useLiveLoad } from "../../shell/liveState";
import { minutesLabel } from "../../pad/dates";
import { t } from "../../i18n/t";
import type { Change } from "./useGameCard";
import { usePlayGame } from "../../shell/usePlayGame";

export type CardMutations = {
  play: () => void;
  /** Stop and save the session recording this game, as Plan's button does. */
  stop: () => void;
  /** Resolves true only when the change was applied; a failure has already been toasted. */
  setStatus: (status: Status, beforeMoth?: boolean) => Promise<boolean>;
  hide: (reason: HideReason) => void;
  showAgain: () => void;
  /** The question to ask right after a game was marked finished: set when it has no hours at all. */
  askFillHours: () => Promise<FillHoursPrompt | null>;
  setFinishedBeforeMoth: (on: boolean) => void;
  toggleUpNext: () => void;
  toggleBell: () => void;
  logTime: () => void;
  setPin: (lane: number | null) => void;
  setDue: (due: string | null) => void;
  setGoal: (mode: string, length: string) => void;
  setRelease: (releaseAppid: string | null) => void;
  releaseSeen: () => void;
  moveToFront: () => void;
  fixHours: (fix: HoursFix) => void;
  /** The main-story hours the person typed for this game. */
  setMainTime: (hours: number) => void;
  /** Which HowLongToBeat length (`main`, `extras`, `complete`) this game's estimate counts. */
  setLengthChoice: (length: string) => void;
  ignoreStore: (alert: StoreHoursAlert) => void;
  fixStore: (alert: StoreHoursAlert) => void;
  setCopyOwnership: (copyAppid: string, kind: string) => void;
  addCopy: () => void;
  splitCopy: (copyAppid: string) => void;
};

function useStop(card: GameCardView) {
  const api = useApi();
  const toast = useToast();
  const showUndo = useUndoToast();
  const { bumpRevision } = useShell();
  const load = useLiveLoad();
  const secs = load.kind === "ready" ? (load.status.live?.played_secs ?? 0) : 0;
  const { name } = card.header;
  return useMemo(
    () => async () => {
      try {
        const done = await api.liveStop();
        bumpRevision();
        if (secs >= 60) showUndo(t("Saved {} of {}.", minutesLabel(Math.floor(secs / 60)), name), [done.undo]);
      } catch (e) {
        toast(messageOf(e));
      }
    },
    [api, bumpRevision, name, secs, showUndo, toast],
  );
}

function usePlay(card: GameCardView) {
  const api = useApi();
  const toast = useToast();
  const playGame = usePlayGame();
  const { bumpRevision } = useShell();
  const { appid, name } = card.header;
  const kind = card.actions.play?.kind;
  return useMemo(
    () => async () => {
      try {
        if (kind === "pause") await api.livePause();
        else if (kind === "resume") await api.liveResume();
        else if (kind) await playGame(appid, name);
        bumpRevision();
      } catch (e) {
        toast(messageOf(e));
      }
    },
    [api, appid, name, kind, toast, bumpRevision, playGame],
  );
}

type StoreHoursAlert = Extract<CardAlert, { kind: "store_hours" }>;

function useAlertMutations(card: GameCardView, change: Change) {
  const api = useApi();
  const { appid } = card.header;
  return useMemo(() => {
    const resolve = (action: "ignore" | "fix") => (alert: StoreHoursAlert) => {
      void change(() => api.resolveStoreHours(appid, alert.appid, alert.store, Number(alert.store_minutes), action));
    };
    return { ignoreStore: resolve("ignore"), fixStore: resolve("fix") };
  }, [api, appid, change]);
}

function usePlanMutations(card: GameCardView, change: Change) {
  const api = useApi();
  const { appid } = card.header;
  return useMemo(
    () => ({
      setPin: (lane: number | null) => void change(() => api.setGamePin(appid, lane)),
      setDue: (due: string | null) => void change(() => api.setGameDue(appid, due)),
      setGoal: (mode: string, length: string) => void change(() => api.setGameGoal(appid, mode, length)),
      setRelease: (releaseAppid: string | null) =>
        void change(async () => {
          const done = await api.setPlanDueRelease(appid, releaseAppid);
          const [library, fresh] = await Promise.all([api.getLibraryView(), api.getGameCard(appid)]);
          return { library, card: fresh, toast: done.toast, undo: done.undo };
        }),
      releaseSeen: () => void api.releaseMovedSeen(appid).catch(() => {}),
      moveToFront: () => void change(() => api.moveToFront(appid)),
      fixHours: (fix: HoursFix) => void change(() => api.fixHours(appid, fix)),
      setMainTime: (hours: number) => void change(() => api.setMainTime(appid, hours)),
      setLengthChoice: (length: string) => void change(() => api.setLengthChoice(appid, length)),
    }),
    [api, appid, change],
  );
}

export function useCardMutations(card: GameCardView, change: Change): CardMutations {
  const api = useApi();
  const { openDialog, closeGame } = useShell();
  const { tv } = useDisplay();
  const { ensureNotifications } = useOverlays();
  const { appid } = card.header;
  const play = usePlay(card);
  const stop = useStop(card);
  const alerts = useAlertMutations(card, change);
  const plan = usePlanMutations(card, change);
  const { once: onceBell } = useSingleFlight();
  const upNextOn = card.actions.up_next?.on ?? false;
  const bellOn = card.actions.extra.kind === "bell" && card.actions.extra.on;

  return useMemo(
    () => ({
      ...alerts,
      ...plan,
      play: () => void play(),
      stop: () => void stop(),
      setStatus: async (status, beforeMoth) => {
        let applied = false;
        await change(async () => {
          const done = await (beforeMoth ? api.setGameStatus(appid, status, true) : api.setGameStatus(appid, status));
          applied = true;
          return done;
        });
        return applied;
      },
      hide: (reason) => void change(() => api.hideGame(appid, reason)),
      showAgain: () => void change(() => api.showGameAgain(appid)),
      askFillHours: () => api.getFillHours(appid).then((v) => v.prompts[0] ?? null, () => null),
      setFinishedBeforeMoth: (on) => void change(() => api.setFinishedBeforeMoth(appid, on)),
      toggleUpNext: () => void change(() => api.setUpNext(appid, !upNextOn)),
      toggleBell: () =>
        void onceBell(async () => {
          if (!bellOn) await ensureNotifications({ kind: "release", appid });
          await change(() => api.setGameAlert(appid, !bellOn));
        }),
      logTime: () => {
        if (!tv) closeGame();
        openDialog({ kind: "log", appid });
      },
      setCopyOwnership: (copyAppid, kind) => void change(() => api.setCopyOwnership(appid, copyAppid, kind)),
      addCopy: () => openDialog({ kind: "same", appid }),
      splitCopy: (copyAppid) => void change(() => api.splitCopy(appid, copyAppid)),
    }),
    [alerts, plan, play, stop, change, api, appid, upNextOn, bellOn, onceBell, closeGame, tv, openDialog, ensureNotifications],
  );
}
