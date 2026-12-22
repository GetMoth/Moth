import { useCallback, useEffect, useRef, useState } from "react";
import { useApi } from "../../api";
import { followCoverProgress, onCoverUrlsRefreshed } from "../../api/covers";
import type { FirstRunFinished } from "../../bindings/FirstRunFinished";
import type { FirstRunCopy } from "../../bindings/FirstRunCopy";
import type { FirstRunStep } from "../../bindings/FirstRunStep";
import type { FirstRunView } from "../../bindings/FirstRunView";
import type { SyncScope } from "../../bindings/SyncScope";
import { useToast } from "../../components/toast-context";
import { useShell } from "../../shell/context";
import { useSync } from "../../shell/sync";
import { messageOf, useUndoable } from "../../shell/useUndoable";
import { clearDraft } from "./profileDraft";
import { CASE_STEPS, PHONE_ONLY, STEP_ORDER, neighbour, ordinalOf, resumeStep } from "./steps";

export type Evenings = { hours: number; weekStart: "monday" | "sunday" };

const PROGRESS_REFETCH_MS = 400;
const SCOPES: readonly SyncScope[] = ["all", "steam", "gog", "epic", "itch", "xbox", "local"];

/**
 * Step and view for the first-run flow. Every screen entered is recorded with `setFirstRunStep` (Hello included), the
 * view is read again when the step changes, a sync starts or ends, progress arrives, or (on Lighting) more covers are stored, and a store that connects
 * starts the import at once, whichever screen the person is on.
 */
export function useFirstRun(onDone: () => void, phone = false) {
  const api = useApi();
  const toast = useToast();
  const sync = useSync();
  const undoable = useUndoable();
  const [copy, setCopy] = useState<FirstRunCopy | null>(null);
  const [view, setView] = useState<FirstRunView | null>(null);
  const [chosen, setStep] = useState<FirstRunStep | null>(null);
  const [evenings, setEveningsState] = useState<Evenings | null>(null);
  const touched = useRef(false);
  const setEvenings = useCallback((e: Evenings) => {
    touched.current = true;
    setEveningsState(e);
  }, []);
  const fromView = useCallback((v: FirstRunView) => setEveningsState({ hours: v.evenings.stepper.hours, weekStart: v.evenings.week.find((w) => w.on)?.value === "sunday" ? "sunday" : "monday" }), []);
  const [busy, setBusy] = useState(false);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [attempt, setAttempt] = useState(0);
  const retry = useCallback(() => {
    setLoadError(null);
    setAttempt((n) => n + 1);
  }, []);
  const [hidden, setHidden] = useState<ReadonlySet<string>>(new Set());
  const hide = useCallback((id: string) => setHidden((h) => new Set(h).add(id)), []);

  const fail = useCallback((e: unknown) => toast(messageOf(e)), [toast]);
  const steps = (phone ? view?.phone_steps : view?.steps) ?? STEP_ORDER;
  const vanished = !!chosen && !!view && (phone ? !view.phone_steps.includes(chosen) : [...CASE_STEPS, ...PHONE_ONLY].includes(chosen) && !view.steps.includes(chosen));
  const step = chosen && view && vanished ? resumeStep(ordinalOf(chosen), steps, copy?.phone_resume) : chosen;

  const onPhone = useRef(phone);
  useEffect(() => {
    onPhone.current = phone;
  }, [phone]);

  useEffect(() => {
    let live = true;
    const load = async () => {
      const [c, resume] = await Promise.all([api.getFirstRunCopy(), api.getFirstRunStep()]);
      const v = await api.getFirstRunView();
      if (!live) return;
      const at = resumeStep(resume.step, onPhone.current ? v.phone_steps : v.steps, c.phone_resume);
      setCopy(c);
      setView(v);
      fromView(v);
      setStep(at);
      api.setFirstRunStep(ordinalOf(at)).catch(fail);
    };
    load().catch((e: unknown) => live && setLoadError(messageOf(e)));
    return () => {
      live = false;
    };
  }, [api, fail, attempt, fromView]);

  const requested = useRef(0);
  const reloadFailed = useRef(false);
  const reload = useCallback(() => {
    const mine = ++requested.current;
    return api.getFirstRunView().then(
      (v) => {
        if (mine !== requested.current) return;
        reloadFailed.current = false;
        setView(v);
        if (!touched.current) fromView(v);
      },
      (e: unknown) => {
        if (mine !== requested.current || reloadFailed.current) return;
        reloadFailed.current = true;
        fail(e);
      },
    );
  }, [api, fail, fromView]);

  const { scope, progress } = sync;
  const { revision } = useShell();
  useEffect(() => {
    if (step) void reload();
  }, [reload, step, scope, revision]);
  const firstProgress = useRef(true);
  const progressTimer = useRef<number | null>(null);
  useEffect(() => {
    if (firstProgress.current) {
      firstProgress.current = false;
      return;
    }
    if (!step || !progress || progressTimer.current !== null) return;
    progressTimer.current = window.setTimeout(() => {
      progressTimer.current = null;
      void reload();
    }, PROGRESS_REFETCH_MS);
  }, [progress, reload, step]);
  useEffect(
    () => () => {
      if (progressTimer.current !== null) window.clearTimeout(progressTimer.current);
    },
    [],
  );

  const lampOn = step === "lighting" || !!view?.lamp;
  useEffect(() => {
    if (!lampOn) return;
    const offDone = onCoverUrlsRefreshed(() => void reload());
    const offProgress = followCoverProgress(api, () => void reload());
    return () => {
      offDone();
      offProgress();
    };
  }, [api, reload, lampOn]);

  useEffect(() => {
    if (vanished && step) api.setFirstRunStep(ordinalOf(step)).catch(fail);
  }, [vanished, step, api, fail]);

  const enter = useCallback(
    (to: FirstRunStep, options?: { hoursPerWeek?: number; weekStart?: "monday" | "sunday" }) => {
      setStep(to);
      api.setFirstRunStep(ordinalOf(to), options).catch(fail);
    },
    [api, fail],
  );

  /** Moves one step. Leaving Evenings forwards confirms it: `answer` (Skip) overrides what the stepper holds. */
  const go = useCallback(
    (by: 1 | -1, answer?: Evenings) => {
      if (!step) return;
      const to = neighbour(steps, step, by);
      if (!to) return;
      const confirmed = step === "evenings" && by === 1 ? (answer ?? evenings) : null;
      if (answer) setEvenings(answer);
      enter(to, confirmed ? { hoursPerWeek: confirmed.hours, weekStart: confirmed.weekStart } : undefined);
    },
    [step, steps, enter, evenings, setEvenings],
  );

  const seen = useRef(new Set<string>());
  const queued = useRef(false);
  const running = useRef(false);
  const startImport = sync.start;
  useEffect(() => {
    if (scope !== null) return;
    running.current = false;
    if (!queued.current) return;
    queued.current = false;
    running.current = true;
    startImport("all");
  }, [scope, startImport]);

  /** A store connected: its library is imported in the background, once per store, from any screen. */
  const connected = useCallback(
    (store: string) => {
      if (seen.current.has(store)) return;
      seen.current.add(store);
      if (running.current || scope !== null) {
        queued.current = true;
        return;
      }
      running.current = true;
      startImport("all");
    },
    [scope, startImport],
  );

  /** `given: null` sends no hours or week start. `countShown`: the count line was on screen, so finishing answers the count question as the line stands. */
  const finish = useCallback(
    async (picks: string[] = [], startFirst = false, given?: Evenings | null, countShown = false) => {
      if (busy) return;
      setBusy(true);
      const e = given === null ? null : (given ?? evenings ?? { hours: 8, weekStart: "monday" as const });
      const why = (d: FirstRunFinished) => d.play_error ?? d.play?.problem ?? null;
      const done = await undoable(
        () => api.finishFirstRun(picks, startFirst, e?.hours ?? null, e?.weekStart ?? null),
        (d) => (why(d) ? `${d.toast} ${why(d)}` : d.toast),
      );
      setBusy(false);
      if (!done) return;
      if (countShown) await api.getUpdateView().then((v) => api.answerCount(v.count_me)).catch(() => undefined);
      clearDraft();
      onDone();
    },
    [api, busy, evenings, onDone, undoable],
  );

  /** The phone's Finish (and the Skip on its last step): no picks and no hours. */
  const finishPhone = useCallback(() => finish([], false, null, true), [finish]);

  /** Open Moth after "I already use Moth": the hours and week start that came over stay. */
  const finishJoined = useCallback((countShown: boolean) => finish([], false, null, countShown), [finish]);

  const skip = useCallback(async () => {
    try {
      await api.skipFirstRun();
      clearDraft();
      onDone();
    } catch (e) {
      fail(e);
    }
  }, [api, onDone, fail]);

  const retryImport = useCallback((store: string) => startImport(SCOPES.includes(store as SyncScope) ? (store as SyncScope) : "all"), [startImport]);
  const [lampSeen, setLampSeen] = useState(false);
  const live = !!view?.lamp && view.lamp.state !== "done";
  if (live && !lampSeen) setLampSeen(true);
  const lamp = view?.lamp && (view.lamp.state !== "done" || lampSeen) ? view.lamp : null;

  return { loadError, retry, copy, view, step, steps, hidden, hide, evenings, setEvenings, busy, enter, go, connected, finish, finishPhone, finishJoined, skip, fail, reload, lamp, importing: scope !== null, retryImport };
}
