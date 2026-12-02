import { useCallback, useEffect } from "react";
import { useApi } from "../api";
import type { PlayResult } from "../bindings/PlayResult";
import { useToast } from "../components/toast-context";
import { useShell } from "./context";
import { messageOf } from "./useUndoable";
import { t } from "../i18n/t";

/** What to do with a Play answer: a program to confirm opens its question, a missing umu its card, a start Moth couldn't make
 *  offers a timer. Answers whether anything started; `started` overrides the success toast. */
export function usePlayOutcome() {
  const api = useApi();
  const toast = useToast();
  const { openDialog } = useShell();
  return useCallback(
    (result: PlayResult, appid: string, name: string, started?: string): boolean => {
      if (result.confirm) {
        openDialog({ kind: "start", appid, name, file: result.confirm.file, folder: result.confirm.folder });
        return false;
      }
      if (result.umu) {
        openDialog({ kind: "umu", help: result.umu });
        toast(result.message);
        return true;
      }
      if (result.problem) {
        const timer = () => api.playTimer(appid).then((r) => toast(r.message), (e: unknown) => toast(messageOf(e)));
        toast(result.problem, { action: { label: t("Use a timer instead"), run: () => void timer() } });
        return false;
      }
      toast(started ?? result.message);
      return true;
    },
    [api, toast, openDialog],
  );
}

/** Play from anywhere: Rust decides how the game starts. Answers whether anything started. */
export function usePlayGame() {
  const api = useApi();
  const outcome = usePlayOutcome();
  return useCallback(
    async (appid: string, name: string, confirmed?: boolean): Promise<boolean> => {
      const result = await api.play(appid, confirmed);
      return outcome(result, appid, name);
    },
    [api, outcome],
  );
}

/** A game Moth started that closed within seconds: the card says why and what to try (Phase 14c). */
export function useLaunchFailures() {
  const api = useApi();
  const { bumpRevision, openDialog } = useShell();
  useEffect(
    () =>
      api.onLaunchFailed((failure) => {
        bumpRevision();
        openDialog({ kind: "wontstart", failure });
      }),
    [api, bumpRevision, openDialog],
  );
}

/** The end of a cloud session: switching games inside the service can't be seen, so the note says
 *  which game got the time, with a way to change it (Phase 14f). */
export function useCloudSessionNotes() {
  const api = useApi();
  const toast = useToast();
  const { go } = useShell();
  useEffect(() => api.onCloudSessionEnded((e) => toast(e.note, { action: { label: t("Change"), run: () => go("tonight") } })), [api, toast, go]);
}
